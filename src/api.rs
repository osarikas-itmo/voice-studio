#[path = "rvc_api.rs"]
mod conversion;

use crate::db::{Db, decode};
use crate::json::{J, obj};
use crate::{APP, App, id, model_public, now, queue};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::{self, File};
use std::os::fd::IntoRawFd;
use std::path::Path;
use std::process::Command;

unsafe extern "C" {
    fn studio_events(c: *mut c_void) -> c_int;
    fn studio_header(c: *mut c_void, name: *const c_char) -> *const c_char;
    fn studio_query(c: *mut c_void, name: *const c_char) -> *const c_char;
    fn studio_text(
        c: *mut c_void,
        status: u32,
        kind: *const c_char,
        data: *const u8,
        size: usize,
        extra_name: *const c_char,
        extra_value: *const c_char,
    ) -> c_int;
    fn studio_file(
        c: *mut c_void,
        status: u32,
        kind: *const c_char,
        fd: c_int,
        size: u64,
        offset: u64,
        range: *const c_char,
        disposition: *const c_char,
    ) -> c_int;
}

type Outcome<T> = Result<T, Error>;
#[derive(Debug)]
struct Error(u32, String);
impl From<String> for Error {
    fn from(value: String) -> Self {
        Self(500, value)
    }
}
impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        value.to_string().into()
    }
}
fn invalid(message: impl Into<String>) -> Error {
    Error(422, message.into())
}
fn missing() -> Error {
    Error(404, "Запись не найдена.".into())
}

struct Request<'a> {
    raw: *mut c_void,
    method: &'a str,
    body: &'a [u8],
    upload_fd: c_int,
    upload_size: usize,
    #[cfg(test)]
    fake: Option<&'a TestTransport>,
}
impl Request<'_> {
    fn value(
        &self,
        key: &str,
        getter: unsafe extern "C" fn(*mut c_void, *const c_char) -> *const c_char,
    ) -> String {
        let key = CString::new(key).unwrap();
        let pointer = unsafe { getter(self.raw, key.as_ptr()) };
        if pointer.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(pointer) }
                .to_string_lossy()
                .into_owned()
        }
    }
    fn header(&self, key: &str) -> String {
        #[cfg(test)]
        if let Some(fake) = self.fake {
            return fake.headers.get(key).cloned().unwrap_or_default();
        }
        self.value(key, studio_header)
    }
    fn query(&self, key: &str) -> String {
        #[cfg(test)]
        if let Some(fake) = self.fake {
            return fake.query.get(key).cloned().unwrap_or_default();
        }
        self.value(key, studio_query)
    }
    fn json(&self) -> Outcome<J> {
        if self.body.len() > 2 * 1024 * 1024 {
            return Err(invalid("JSON превышает 2 МиБ."));
        }
        if !self
            .header("Content-Type")
            .split(';')
            .next()
            .is_some_and(|kind| kind.trim() == "application/json")
        {
            return Err(Error(
                415,
                "Ожидается Content-Type application/json.".into(),
            ));
        }
        let value = J::parse(self.body).map_err(invalid)?;
        if !value.is_object() {
            return Err(invalid("Ожидается JSON-объект."));
        }
        Ok(value)
    }
    fn text(&self, status: u32, typ: &CStr, data: &[u8], attachment: Option<&CStr>) -> c_int {
        #[cfg(test)]
        if let Some(fake) = self.fake {
            fake.bytes.replace(data.to_vec());
            return status as c_int;
        }
        unsafe {
            studio_text(
                self.raw,
                status,
                typ.as_ptr(),
                data.as_ptr(),
                data.len(),
                if attachment.is_some() {
                    c"Content-Disposition".as_ptr()
                } else {
                    std::ptr::null()
                },
                attachment.map_or(std::ptr::null(), CStr::as_ptr),
            )
        }
    }
    fn json_response(&self, status: u32, body: J) -> c_int {
        self.text(
            status,
            c"application/json; charset=utf-8",
            body.encoded().as_bytes(),
            None,
        )
    }
    fn file(&self, path: &Path, mime: &CStr, attachment: Option<&str>) -> Outcome<c_int> {
        #[cfg(test)]
        if let Some(fake) = self.fake {
            fake.bytes.replace(fs::read(path)?);
            return Ok(200);
        }

        let file = File::open(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                missing()
            } else {
                e.into()
            }
        })?;
        let size = file.metadata()?.len();
        let header = self.header("Range");
        let disposition =
            attachment.map(|a| CString::new(format!("attachment; filename=\"{a}\"")).unwrap());
        let mut start = 0;
        let mut end = size.saturating_sub(1);
        let mut range = None;
        if !header.is_empty() {
            if let Some((a, b)) = header
                .strip_prefix("bytes=")
                .and_then(|value| value.split_once('-'))
            {
                if a.is_empty() {
                    start = b
                        .parse::<u64>()
                        .ok()
                        .filter(|n| *n > 0)
                        .map(|n| size.saturating_sub(n))
                        .unwrap_or(size);
                } else {
                    start = a.parse().unwrap_or(size);
                    if !b.is_empty() {
                        end = b.parse::<u64>().map(|n| n.min(end)).unwrap_or(0);
                    }
                }
                if size > 0 && start <= end && start < size {
                    range = Some(CString::new(format!("bytes {start}-{end}/{size}")).unwrap());
                }
            }
            if range.is_none() {
                let info = CString::new(format!("bytes */{size}")).unwrap();
                return Ok(unsafe {
                    studio_text(
                        self.raw,
                        416,
                        c"text/plain".as_ptr(),
                        b"".as_ptr(),
                        0,
                        c"Content-Range".as_ptr(),
                        info.as_ptr(),
                    )
                });
            }
        }
        let length = if range.is_some() {
            end - start + 1
        } else {
            size
        };
        Ok(unsafe {
            studio_file(
                self.raw,
                if range.is_some() { 206 } else { 200 },
                mime.as_ptr(),
                file.into_raw_fd(),
                length,
                start,
                range.as_deref().map_or(std::ptr::null(), CStr::as_ptr),
                disposition
                    .as_deref()
                    .map_or(std::ptr::null(), CStr::as_ptr),
            )
        })
    }
}

fn string(data: &J, key: &str, max: usize, required: bool) -> Outcome<String> {
    let val = data.get(key);
    let value = val.text().trim();
    if (!val.is_str() && (required || data.has(key)))
        || (required && value.is_empty())
        || value.chars().count() > max
        || value.contains('\0')
    {
        return Err(invalid(format!(
            "Проверьте поле «{key}» (до {max} символов)."
        )));
    }
    Ok(value.into())
}
fn number(data: &J, key: &str, fallback: f64, min: f64, max: f64) -> Outcome<f64> {
    let value = data.get(key);
    if value.is_null() {
        return Ok(fallback);
    }
    if !value.is_number() || !(min..=max).contains(&value.num()) {
        return Err(invalid(format!(
            "Параметр {key} должен быть от {min} до {max}."
        )));
    }
    Ok(value.num())
}
fn integer(data: &J, key: &str, fallback: i64, min: i64, max: i64) -> Outcome<i64> {
    let value = number(data, key, fallback as f64, min as f64, max as f64)?;
    if value.fract() != 0. {
        return Err(invalid(format!("Параметр {key} должен быть целым.")));
    }
    Ok(value as i64)
}
fn row(db: &Db, sql: &str, values: &[J]) -> Outcome<J> {
    db.one(sql, values)?.ok_or_else(missing)
}
fn flag(data: &J, key: &str, fallback: bool) -> bool {
    if data.has(key) {
        data.get(key).flag()
    } else {
        fallback
    }
}
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn valid_result(id: &str) -> bool {
    id.split_once('-').is_some_and(|(job, index)| {
        valid_id(job) && index.len() == 3 && index.bytes().all(|b| b.is_ascii_digit())
    })
}
fn visual_ref(value: J) -> Outcome<J> {
    Ok(decode(value, &["info"])?)
}

fn config(db: &Db, models: &[J], input: &J) -> Outcome<J> {
    let text = string(input, "text", 3600, true)?;
    let model_id = input.str("model");
    let model = models
        .iter()
        .find(|m| m.str("id") == model_id)
        .ok_or_else(|| invalid("Выберите модель."))?;
    if !model.get("available").flag() {
        return Err(invalid("Веса или окружение модели отсутствуют."));
    }
    let voice = input.str("voice_id");
    let reference = input.str("reference_id");
    if voice.is_empty() || reference.is_empty() {
        return Err(invalid("Выберите голос и референс."));
    }
    let record = db.one("SELECT r.*,v.name AS voice_name FROM refs r JOIN voices v ON r.voice_id=v.id WHERE r.id=? AND r.voice_id=?",
                         &[reference.as_str().into(),voice.as_str().into()])?.ok_or_else(|| invalid("Референс удалён или принадлежит другому голосу."))?;
    let language = input.str("language");
    if !model
        .get("languages")
        .items()
        .iter()
        .any(|entry| entry.text() == language)
    {
        return Err(invalid("Выберите язык, поддерживаемый моделью."));
    }
    let specs = model.get("parameters");
    let supplied = input.get("params");
    if !supplied.is_object() && !supplied.is_null() {
        return Err(invalid("Ожидается объект params."));
    }
    for key in supplied.keys() {
        if !specs.has(&key) {
            return Err(invalid(format!("Модель не поддерживает {key}.")));
        }
    }
    let mut params = J::object();
    for key in specs.keys() {
        let spec = specs.get(&key);
        let default = spec.get("default");
        let value = if supplied.has(&key) {
            supplied.get(&key)
        } else {
            default.clone()
        };
        let choices = spec.get("choices");
        let valid = if choices.is_array() {
            value.is_str()
                && choices
                    .items()
                    .iter()
                    .any(|choice| choice.text() == value.text())
        } else if default.is_bool() {
            value.is_bool()
        } else if key == "seed" && value.is_null() {
            true
        } else {
            value.is_number()
                && (spec.get("min").num()..=spec.get("max").num()).contains(&value.num())
                && (spec.get("step").num() != 1. || value.num().fract() == 0.)
        };
        if !valid {
            return Err(invalid(format!("Недопустимое значение параметра {key}.")));
        }
        if spec.get("step").num() == 1. && !value.is_null() {
            params.set(&key, value.int());
        } else {
            params.set(&key, value);
        }
    }
    let supplied_transcript = string(input, "transcript", 16000, false)?;
    let transcript = if supplied_transcript.is_empty() {
        record.str("transcript")
    } else {
        supplied_transcript
    };
    if params.str("mode") == "ICL" && transcript.is_empty() {
        return Err(invalid(
            "Для режима ICL нужна транскрипция выбранного фрагмента.",
        ));
    }
    let start = record.get("start").num();
    let end = record.get("end").num();
    let audio_key = format!("{}-{:.0}-{:.0}", record.str("sha"), start * 1e6, end * 1e6);
    Ok(
        obj!("model":model_id, "voice_id":voice,"voice_name":record.get("voice_name"), "reference_id":reference,
            "source_id":record.get("id"),"reference_name":record.get("name"),"audio_key":audio_key,
            "clip_start":start,"clip_end":end,"text":text,"language":language,"params":params,"transcript":transcript,
            "similarity":model.get("similarity").flag() && flag(input,"similarity",false)),
    )
}

fn canonical_signature(config: &J) -> Vec<String> {
    let params = config.get("params");
    let mut keys = params.keys();
    keys.sort();
    let mut keys: Vec<String> = keys
        .into_iter()
        .map(|key| format!("{key}={}", params.get(&key).encoded()))
        .collect();
    keys.extend(
        ["text", "model", "language", "audio_key", "transcript"]
            .iter()
            .map(|key| config.get(key).encoded()),
    );
    keys
}
fn scenario_items(app: &App, db: &Db, models: &[J], input: &J) -> Outcome<Vec<J>> {
    let lines = input.get("lines").items();
    if lines.is_empty() || lines.len() > 96 {
        return Err(invalid("В сценарии должно быть от 1 до 96 реплик."));
    }
    let mut ids = std::collections::HashSet::new();
    let global = input.get("rvc");
    let configured = !global.is_null() || lines.iter().any(|line| !line.get("rvc").is_null());
    let runtime = if configured {
        conversion::runtime(app)
    } else {
        J::null()
    };
    lines
        .into_iter()
        .map(|line| {
            let line_id = string(&line, "id", 80, true)?;
            if !ids.insert(line_id.clone()) {
                return Err(invalid("Идентификаторы реплик должны быть уникальными."));
            }
            let mut built = config(db, models, &line)?;
            let transform = if line.has("rvc") {
                line.get("rvc")
            } else {
                global.clone()
            };
            let options = conversion::settings(db, &runtime, &transform)?;
            if !options.is_null() {
                built.set("rvc", options);
            }
            built.set("line_id", line_id);
            built.set("pause_ms", integer(&line, "pause_ms", 300, 0, 30000)?);
            if !flag(&line, "regenerate", false) {
                let previous = line.str("result_id");
                if valid_result(&previous)
                    && let Some(old) = db.one(
                        "SELECT config FROM results WHERE id=?",
                        &[previous.as_str().into()],
                    )?
                {
                    let old = J::parse(old.str("config").as_bytes())?;
                    if built.get("params").get("seed").is_null() {
                        let mut params = built.get("params");
                        params.set("seed", old.get("params").get("seed"));
                    }
                    if canonical_signature(&built) == canonical_signature(&old) {
                        if built.get("rvc").encoded() == old.get("rvc").encoded()
                            && !flag(&line, "reconvert", false)
                        {
                            built.set("reuse", previous);
                        } else {
                            let source = conversion::source(
                                app,
                                db,
                                &obj!("kind":"result","id":previous,"track":"original"),
                            )?;
                            built.set("source", source);
                        }
                    } else if line.get("params").get("seed").is_null() {
                        let mut params = built.get("params");
                        params.set("seed", J::null());
                    }
                }
            }
            if flag(&line,"reconvert",false) && (!built.has("source") || !built.has("rvc")) {
                return Err(invalid("Для повторного RVC нужна готовая реплика с теми же настройками синтеза и включённым RVC."));
            }
            Ok(built)
        })
        .collect()
}

fn experiment_items(base: &J, input: &J, model: &J, takes: usize) -> Outcome<Vec<J>> {
    let ranges = input.get("ranges").items();
    if ranges.is_empty() || ranges.len() > 3 {
        return Err(invalid("Укажите 1–3 диапазона параметров."));
    }
    let mut combinations = vec![vec![]];
    let mut keys = std::collections::HashSet::new();
    for range in ranges {
        let key = range.str("parameter");
        let spec = model.get("parameters").get(&key);
        if !spec.has("min") || key == "seed" || !keys.insert(key.clone()) {
            return Err(invalid(format!("Для {key} нельзя построить диапазон.")));
        }
        let min = spec.get("min").num();
        let max = spec.get("max").num();
        let start = number(&range, "start", min, min, max)?;
        let end = number(&range, "end", max, start, max)?;
        let step = number(&range, "step", spec.get("step").num(), 0.000001, max - min)?;
        let count = ((end - start) / step + 1e-8).floor() as usize + 1;
        if count
            .saturating_mul(takes)
            .saturating_mul(combinations.len())
            > 96
        {
            return Err(invalid(
                "Серия ограничена 96 дублями. Увеличьте шаг или сократите диапазон.",
            ));
        }
        let integer = spec.get("step").num() == 1.;
        if integer && [start, end, step].into_iter().any(|x| x.fract() != 0.) {
            return Err(invalid(format!(
                "Диапазон {key} должен содержать целые числа."
            )));
        }
        let mut next = Vec::new();
        for combination in &combinations {
            for index in 0..count {
                let mut new = combination.clone();
                let value = ((start + step * index as f64) * 1e8).round() / 1e8;
                new.push((
                    key.clone(),
                    if integer {
                        J::from(value as i64)
                    } else {
                        J::from(value)
                    },
                ));
                next.push(new);
            }
        }
        combinations = next;
    }
    let fixed_seed = base.get("params").get("seed");
    let paired_seed = if fixed_seed.is_null() {
        u32::from_ne_bytes(crate::random()) as i64
    } else {
        fixed_seed.int()
    };
    let mut items = Vec::new();
    for combination in combinations {
        for take in 0..takes {
            let mut item = J::parse(base.encoded().as_bytes())?;
            let mut params = item.get("params");
            let mut variation = J::object();
            for (key, value) in &combination {
                params.set(key, value.clone());
                variation.set(key, value.clone());
            }
            params.set("seed", (paired_seed + take as i64) & 0xFFFF_FFFF);
            item.set("variation", variation);
            item.set("take", take + 1);
            items.push(item);
        }
    }
    Ok(items)
}

fn estimate(db: &Db, built: &J) -> Outcome<J> {
    let params = built.get("params");
    let threads = params.get("threads").int();
    let mode = params.str("mode");
    let rows = db.query(
        "SELECT config,info FROM results ORDER BY created DESC LIMIT 300",
        &[],
    )?;
    let mut samples = Vec::new();
    for entry in rows {
        let old = J::parse(entry.str("config").as_bytes())?;
        if !old.has("source")
            && old.str("model") == built.str("model")
            && old.str("language") == built.str("language")
            && old.get("params").get("threads").int() == threads
            && old.get("params").str("mode") == mode
        {
            let info = J::parse(entry.str("info").as_bytes())?;
            let original = info.get("original");
            let elapsed = if original.has("elapsed") {
                original.get("elapsed").num()
            } else {
                info.get("elapsed").num()
            };
            samples.push(elapsed / old.str("text").chars().count().max(1) as f64);
        }
    }
    samples.sort_by(f64::total_cmp);
    Ok(
        obj!("samples":samples.len(),"seconds":samples.get(samples.len()/2)
        .map(|rate| J::from(rate*built.str("text").chars().count() as f64)).unwrap_or_else(J::null)),
    )
}

fn enqueue(req: &Request, app: &App, db: &Db, input: &J, kind: &str) -> Outcome<c_int> {
    let models = app.models()?;
    let mut payload = J::object();
    let title;
    let items = if kind.starts_with("rvc") {
        let result = conversion::configurations(app, db, input, kind == "rvc_experiment")?;
        title = result.0;
        result.1
    } else if kind == "script" {
        title = string(input, "title", 120, true)?;
        payload.set("mix", flag(input, "mix", true));
        payload.set("normalize", flag(input, "normalize", true));
        payload.set("fps", integer(input, "fps", 30, 1, 120)?);
        payload.set("project_id", input.str("project_id"));
        scenario_items(app, db, &models, input)?
    } else {
        let takes = integer(input, "takes", 1, 1, 12)? as usize;
        let mut built = config(db, &models, input)?;
        if !input.get("rvc").is_null() {
            let options = conversion::settings(db, &conversion::runtime(app), &input.get("rvc"))?;
            if !options.is_null() {
                built.set("rvc", options);
            }
        }
        title = built.str("text").chars().take(90).collect();
        if kind == "tts" {
            (0..takes)
                .map(|take| -> Outcome<J> {
                    let mut result = J::parse(built.encoded().as_bytes())?;
                    result.set("take", take + 1);
                    let mut params = result.get("params");
                    let seed = params.get("seed");
                    if !seed.is_null() {
                        params.set("seed", (seed.int() + take as i64) & 0xFFFF_FFFF);
                    }
                    Ok(result)
                })
                .collect::<Outcome<Vec<_>>>()?
        } else {
            let model = models
                .iter()
                .find(|model| model.str("id") == built.str("model"))
                .unwrap();
            experiment_items(&built, input, model, takes)?
        }
    };
    let count = items.len();
    let mut eta = Some(0.);
    for item in &items {
        if item.has("reuse") {
            continue;
        }
        if item.has("rvc") || item.has("source") {
            eta = None;
            break;
        }
        let sample = estimate(db, item)?.get("seconds");
        eta = eta.and_then(|total| (!sample.is_null()).then_some(total + sample.num()));
        if eta.is_none() {
            break;
        }
    }
    payload.set("items", items);
    enqueue_payload(req, app, db, (kind, &title), count, &payload, eta)
}

fn enqueue_payload(
    req: &Request,
    app: &App,
    db: &Db,
    description: (&str, &str),
    count: usize,
    payload: &J,
    eta: Option<f64>,
) -> Outcome<c_int> {
    let (kind, title) = description;
    let job = id();
    {
        let _guard = app.state.lock().unwrap();
        db.execute("INSERT INTO jobs(id,kind,title,status,completed,total,request,created) VALUES(?,?,?,'queued',0,?,?,?)",
                   &[job.as_str().into(),kind.into(),title.into(),count.into(),payload.encoded().into(),now().into()])?;
        app.wake.notify_all();
    }
    Ok(req.json_response(202,obj!("id":job,"status":"queued","total":count,"eta":eta.map(J::from).unwrap_or_else(J::null))))
}

fn enqueue_cover(req: &Request, app: &App, db: &Db) -> Outcome<c_int> {
    let input = req.json()?;
    let mode = input.str("mode");
    let file = |key| {
        conversion::source(
            app,
            db,
            &obj!("kind":"upload","id":string(&input,key,32,true)?),
        )
    };
    let (source, instrumental) = match mode.as_str() {
        "song" => {
            let source = file("song_id")?;
            if !crate::cover_weights().is_file()
                && !queue::cover_cache(app, &source.str("id")).is_dir()
            {
                return Err(invalid(
                    "Для разделения установите Hybrid Demucs через ./install-cover.",
                ));
            }
            (source, J::null())
        }
        "stems" => {
            let vocals = file("vocals_id")?;
            let instrumental = file("instrumental_id")?;
            if vocals.str("id") == instrumental.str("id") {
                return Err(invalid("Выберите разные файлы для вокала и инструментала."));
            }
            (vocals, instrumental)
        }
        _ => return Err(invalid("Укажите режим song или stems.")),
    };
    let rvc = conversion::settings(db, &conversion::runtime(app), &input.get("rvc"))?;
    if rvc.is_null() {
        return Err(invalid("Выберите модель RVC для вокала."));
    }
    let title: String = source.str("title").chars().take(120).collect();
    let mix = input.get("mix");
    if !mix.is_null() && !mix.is_object() {
        return Err(invalid("Настройки сведения должны быть объектом."));
    }
    let payload = obj!("model":"cover","text":title.as_str(),"mode":mode,"source":source,
    "instrumental":instrumental,"rvc":rvc,"mix":obj!(
        "vocal_db":number(&mix,"vocal_db",0.,-30.,12.)?,
        "instrumental_db":number(&mix,"instrumental_db",0.,-30.,12.)?,
    ));
    enqueue_payload(req, app, db, ("cover", &title), 3, &payload, None)
}

fn enqueue_voice_design(req: &Request, app: &App, db: &Db) -> Outcome<c_int> {
    let input = req.json()?;
    let text = string(&input, "text", 3600, true)?;
    let description = string(&input, "description", 4000, true)?;
    let language = string(&input, "language", 32, true)?;
    let model = app
        .models()?
        .into_iter()
        .find(|m| m.str("id") == "qwen-voice-design")
        .ok_or_else(|| invalid("VoiceDesign отсутствует в каталоге."))?;
    if !model.get("available").flag() {
        return Err(invalid(
            "Скачайте веса Qwen VoiceDesign в локальный HF-кэш.",
        ));
    }
    let specs = model.get("parameters");
    let supplied = input.get("params");
    let mut params = J::object();
    for key in specs.keys() {
        let spec = specs.get(&key);
        let value = if supplied.has(&key) {
            supplied.get(&key)
        } else {
            spec.get("default")
        };
        if key == "seed" && value.is_null() {
            params.set(&key, J::null());
            continue;
        }
        params.set(&key, value);
    }
    let takes = integer(&input, "takes", 1, 1, 12)? as usize;
    let mut items = Vec::new();
    for take in 0..takes {
        let item = obj!("model":"qwen-voice-design","text":text.as_str(),"description":description.as_str(),"language":language.as_str(),"params":params.clone(),"take":take+1);
        if !params.get("seed").is_null() {
            item.get("params")
                .set("seed", params.get("seed").int() + take as i64);
        }
        items.push(item);
    }
    let payload = obj!("items":items);
    enqueue_payload(
        req,
        app,
        db,
        ("voice_design", &text.chars().take(90).collect::<String>()),
        takes,
        &payload,
        None,
    )
}

fn reference_upload(req: &Request, app: &App, db: &Db, voice: &str) -> Outcome<c_int> {
    row(db, "SELECT id FROM voices WHERE id=?", &[voice.into()])?;
    if req.header("Content-Type").split(';').next() != Some("application/octet-stream") {
        return Err(Error(
            415,
            "Загружайте исходные байты с Content-Type application/octet-stream.".into(),
        ));
    }
    let name = req.query("name");
    let name: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(240)
        .collect();
    if name.is_empty() || req.body.is_empty() {
        return Err(invalid("Выберите непустой аудиофайл."));
    }
    let rid = id();
    let target = app.data.join("references").join(&rid);
    let response = (|| {
        fs::write(&target, req.body)?;
        let info = app
            .audio("inspect", &[&target], &[], None)
            .map_err(invalid)?;
        let duration = info.get("duration").num();
        if !(0.25..=900.).contains(&duration) {
            return Err(invalid(
                "Длительность исходника должна быть от 0,25 секунды до 15 минут.",
            ));
        }
        let hash = Command::new("sha256sum").arg(&target).output()?;
        if !hash.status.success() {
            return Err(Error(500, "Не удалось вычислить хеш аудиофайла.".into()));
        }
        let sha = String::from_utf8_lossy(&hash.stdout)
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_owned();
        if sha.len() != 64 {
            return Err(Error(500, "Некорректный хеш аудиофайла.".into()));
        }
        db.execute(
            "INSERT INTO refs VALUES(?,?,?,'',?,0,?,?,?)",
            &[
                rid.as_str().into(),
                voice.into(),
                name.into(),
                info.encoded().into(),
                duration.into(),
                sha.into(),
                now().into(),
            ],
        )?;
        Ok(req.json_response(
            201,
            visual_ref(row(
                db,
                "SELECT * FROM refs WHERE id=?",
                &[rid.as_str().into()],
            )?)?,
        ))
    })();
    if response.is_err() {
        let _ = fs::remove_file(target);
    }
    response
}

fn reference_patch(req: &Request, db: &Db, rid: &str) -> Outcome<c_int> {
    let old = visual_ref(row(db, "SELECT * FROM refs WHERE id=?", &[rid.into()])?)?;
    let input = req.json()?;
    let max = old.get("info").get("duration").num();
    let start = number(&input, "start", old.get("start").num(), 0., max)?;
    let end = number(&input, "end", old.get("end").num(), 0., max)?;
    if end - start < 0.25 {
        return Err(invalid("Фрагмент должен длиться не менее 0,25 секунды."));
    }
    let text = if input.has("transcript") {
        string(&input, "transcript", 16000, false)?
    } else {
        old.str("transcript")
    };
    let name = if input.has("name") {
        string(&input, "name", 240, true)?
    } else {
        old.str("name")
    };
    db.execute(
        "UPDATE refs SET name=?,transcript=?,start=?,end=? WHERE id=?",
        &[
            name.into(),
            text.into(),
            start.into(),
            end.into(),
            rid.into(),
        ],
    )?;
    Ok(req.json_response(
        200,
        visual_ref(row(db, "SELECT * FROM refs WHERE id=?", &[rid.into()])?)?,
    ))
}

fn cached_media(
    app: &App,
    source: &Path,
    target: &Path,
    action: &str,
    extra: &[String],
) -> Outcome<()> {
    if target.is_file() {
        return Ok(());
    }
    let temporary = target.with_file_name(format!(
        ".{}-{}",
        id(),
        target.file_name().unwrap().to_string_lossy()
    ));
    let response = app
        .audio(action, &[source, &temporary], extra, None)
        .map_err(Error::from)
        .and_then(|_| fs::rename(&temporary, target).map_err(Error::from));
    if response.is_err() {
        let _ = fs::remove_file(temporary);
    }
    response
}

fn result_row(result: J) -> Outcome<J> {
    let mut result = decode(result, &["config", "info"])?;
    result.set("favorite", result.get("favorite").flag());
    Ok(result)
}
fn result_media(req: &Request, app: &App, stem: &str, format: &str) -> Outcome<c_int> {
    let wav = app.data.join("audio").join(format!("{stem}.wav"));
    let download = req.query("download") == "1";
    match format {
        "wav" => req.file(
            &wav,
            c"audio/wav",
            download.then_some(format!("{stem}.wav")).as_deref(),
        ),
        "mp3" => {
            if !wav.is_file() {
                return Err(missing());
            }
            let target = wav.with_extension("mp3");
            cached_media(app, &wav, &target, "mp3", &[])?;
            req.file(
                &target,
                c"audio/mpeg",
                download.then_some(format!("{stem}.mp3")).as_deref(),
            )
        }
        _ => Err(missing()),
    }
}

fn route(req: &Request, app: &App, path: &str) -> Outcome<c_int> {
    let host = req.header("Host").to_ascii_lowercase();
    let origin = req.header("Origin");
    let valid_host = host == "localhost"
        || host == "127.0.0.1"
        || host == format!("localhost:{}", app.port)
        || host == format!("127.0.0.1:{}", app.port);
    if !valid_host
        || (!origin.is_empty() && origin != format!("http://{host}"))
        || req.header("Sec-Fetch-Site") == "cross-site"
    {
        return Err(Error(
            403,
            "Доступ разрешён только из локальной студии.".into(),
        ));
    }

    let method = if req.method == "HEAD" {
        "GET"
    } else {
        req.method
    };
    if !path.starts_with("/api/") {
        if method != "GET" {
            return Err(missing());
        }
        let (file, mime) = match path {
            "/" => ("index.html", c"text/html; charset=utf-8"),
            "/style.css" => ("style.css", c"text/css; charset=utf-8"),
            "/app.js" => ("app.js", c"application/javascript; charset=utf-8"),
            "/icons.js" => ("icons.js", c"application/javascript; charset=utf-8"),
            "/rvc.js" => ("rvc.js", c"application/javascript; charset=utf-8"),
            "/player.js" => ("player.js", c"application/javascript; charset=utf-8"),
            "/studio.svg" => ("studio.svg", c"image/svg+xml"),
            _ => return Err(missing()),
        };
        return req.file(&app.root.join("web").join(file), mime, None);
    }
    let db = app.db()?;
    let segments: Vec<_> = path.trim_start_matches("/api/").split('/').collect();
    let output = match (method, segments.as_slice()) {
        ("GET",["health"]) => obj!("status":"ok"),
        ("GET",["models"]) => J::from(app.models()?.iter().map(model_public).collect::<Vec<_>>()),
        ("POST",["models","unload"]) => {
            let mut state = app.state.lock().unwrap();
            if state.active.is_some() { return Err(Error(409,"Сначала дождитесь окончания или отмените текущее задание.".into())) }
            state.unload = true;
            app.wake.notify_all();
            obj!("unloading":true)
        }
        ("GET",["events"]) => {
            #[cfg(test)]
            if req.fake.is_some() {
                let data = format!("event: snapshot\ndata: {}\n\n",app.snapshot()?.encoded());
                return Ok(req.text(200,c"text/event-stream; charset=utf-8",data.as_bytes(),None));
            }
            return Ok(unsafe { studio_events(req.raw) })
        }
        ("GET",["jobs"]) => app.snapshot()?.get("jobs"),
        ("GET",["jobs",job]) => decode(row(&db,"SELECT * FROM jobs WHERE id=?",&[(*job).into()])?,&["request","mix"])?,
        ("POST",["jobs",job,"cancel"]) => {
            let state = app.state.lock().unwrap();
            let count = db.execute("UPDATE jobs SET status='cancelled',stage=NULL,ended=? WHERE id=? AND status IN ('queued','running')",
                          &[now().into(),(*job).into()])?;
            if count!=1 { return Err(Error(409,"Это задание уже завершено или отсутствует.".into())) }
            if state.active.as_deref()==Some(*job) { queue::kill_worker(&state); }
            app.wake.notify_all();
            obj!("status":"cancelled")
        }
        ("GET",["jobs",job,"timings"]) => {
            let value = row(&db,"SELECT mix FROM jobs WHERE id=? AND mix IS NOT NULL",&[(*job).into()])?;
            return Ok(req.text(200,c"application/json; charset=utf-8",value.str("mix").as_bytes(),
                               Some(c"attachment; filename=\"remotion-timings.json\"")))
        }
        ("GET",["jobs",job,"segments"]) if valid_id(job) => {
            let item = row(&db,"SELECT mix FROM jobs WHERE id=? AND mix IS NOT NULL",&[(*job).into()])?;
            let timings = J::parse(item.str("mix").as_bytes())?;
            let audio_dir = app.data.join("audio");
            let mut paths = Vec::new();
            for line in timings.get("lines").items() {
                let rid = line.str("result_id");
                if !valid_result(&rid) { return Err(invalid("Некорректный идентификатор реплики.")) }
                paths.push(J::from(audio_dir.join(format!("{rid}.wav")).to_string_lossy().as_ref()));
            }
            let target = audio_dir.join(format!("{job}-segments.zip"));
            if !target.is_file() {
                let temporary = audio_dir.join(format!(".{}-segments.zip",id()));
                let created = app.audio("segments",&[&temporary],&[],Some(obj!("paths":paths,"timings":timings)))
                    .and_then(|_| fs::rename(&temporary,&target).map_err(|e| e.to_string()));
                if created.is_err() { let _ = fs::remove_file(temporary); }
                created?;
            }
            return req.file(&target,c"application/zip",Some("segments.zip"))
        }
        ("GET",["jobs",job,"audio",format]) if valid_id(job) => {
            row(&db,"SELECT id FROM jobs WHERE id=? AND mix IS NOT NULL",&[(*job).into()])?;
            return result_media(req,app,&format!("{job}-mix"),format)
        }
        ("GET",["voices"]) => {
            let voices = db.query("SELECT * FROM voices ORDER BY name,id",&[])?;
            let mut refs = db.query("SELECT * FROM refs ORDER BY created,id",&[])?
                .into_iter().map(visual_ref).collect::<Outcome<Vec<_>>>()?;
            let mut list = Vec::new();
            for mut voice in voices {
                let voice_id = voice.str("id");
                let (selected, rest): (Vec<_>,Vec<_>) = refs.into_iter().partition(|r| r.str("voice_id")==voice_id);
                voice.set("references",selected);
                list.push(voice);
                refs = rest;
            }
            J::from(list)
        }
        ("POST",["voices"]) | ("PATCH",["voices",_]) => {
            let input = req.json()?;
            let name = string(&input,"name",100,true)?;
            let notes = string(&input,"notes",2000,false)?;
            let voice = if segments.len()==2 { segments[1].into() } else { id() };
            if method=="POST" {
                db.execute("INSERT INTO voices VALUES(?,?,?,?)",&[voice.as_str().into(),name.into(),notes.into(),now().into()])?;
            } else {
                if db.execute("UPDATE voices SET name=?,notes=? WHERE id=?",&[name.into(),notes.into(),voice.as_str().into()])?==0 {
                    return Err(missing())
                }
            }
            row(&db,"SELECT * FROM voices WHERE id=?",&[voice.into()])?
        }
        ("DELETE",["voices",voice]) => {
            if db.execute("DELETE FROM voices WHERE id=?",&[(*voice).into()])?==0 { return Err(missing()) }
            obj!("deleted":true)
        }
        ("POST",["voices",voice,"references"]) => return reference_upload(req,app,&db,voice),
        ("PATCH",["references",rid]) => return reference_patch(req,&db,rid),
        ("DELETE",["references",rid]) => {
            if db.execute("DELETE FROM refs WHERE id=?",&[(*rid).into()])?==0 { return Err(missing()) }
            obj!("deleted":true)
        }
        ("GET",["references",rid,"original"]) if valid_id(rid) => {
            let item = row(&db,"SELECT name FROM refs WHERE id=?",&[(*rid).into()])?;
            let name = item.str("name");
            let suffix = Path::new(&name).extension().and_then(|s| s.to_str())
                .filter(|s| s.len() <= 8 && s.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("audio");
            return req.file(&app.data.join("references").join(rid),c"application/octet-stream",Some(&format!("reference.{suffix}")))
        }
        ("GET",["references",rid,"audio"]) if valid_id(rid) => {
            let reference = visual_ref(row(&db,"SELECT * FROM refs WHERE id=?",&[(*rid).into()])?)?;
            let source = app.data.join("references").join(rid);
            let clipped = req.query("clip")=="1";
            let start = if clipped { reference.get("start").num() } else { 0. };
            let end = if clipped { reference.get("end").num() } else { reference.get("info").get("duration").num() };
            let target = app.data.join("cache").join(format!("preview-{rid}-{start:.6}-{end:.6}.wav"));
            cached_media(app,&source,&target,"convert",&[start.to_string(),(end-start).to_string()])?;
            return req.file(&target,c"audio/wav",None)
        }
        ("POST",["estimate"]) => estimate(&db,&config(&db,&app.models()?,&req.json()?)?)?,
        ("GET",["rvc","models"]) => conversion::models(app,&db)?,
        ("GET",["cover","status"]) => {
            let weights=crate::cover_weights();
            obj!("available":weights.is_file(),"model":"Hybrid Demucs", "size_bytes":fs::metadata(weights).map(|file|file.len() as i64).ok().map(J::from).unwrap_or_else(J::null))
        }
        ("POST",["cover"]) => return enqueue_cover(req,app,&db),
        ("POST",["voice-design"]) => return enqueue_voice_design(req,app,&db),
        ("POST",["rvc","models","import"]) => {
            let model=conversion::model_upload(req,app,&db)?;
            return Ok(req.json_response(201,model));
        }
        ("POST",["rvc","models",rid,"index"]) => return Ok(req.json_response(201,conversion::index_upload(req,app,&db,rid)?)),
        ("POST",["rvc","inputs"]) => return Ok(req.json_response(201,conversion::audio_upload(req,app,&db)?)),
        ("GET",["rvc","inputs"]) => J::from(db.query("SELECT * FROM conversion_inputs ORDER BY created DESC LIMIT 100",&[])?
            .into_iter().map(|item| decode(item,&["info"])).collect::<Result<Vec<_>,_>>()?),
        ("GET",["rvc","inputs",source,"original"]) if valid_id(source) => {
            let item=row(&db,"SELECT name FROM conversion_inputs WHERE id=?",&[(*source).into()])?;
            let name=item.str("name");
            let extension=Path::new(&name).extension().and_then(|ext|ext.to_str())
                .filter(|ext|ext.len()<=8 && ext.bytes().all(|b|b.is_ascii_alphanumeric())).unwrap_or("audio");
            return req.file(&app.data.join("conversion-inputs").join(source),c"application/octet-stream",Some(&format!("input.{extension}")));
        }
        ("GET",["rvc","inputs",source,"audio"]) if valid_id(source) => {
            row(&db,"SELECT id FROM conversion_inputs WHERE id=?",&[(*source).into()])?;
            let input=app.data.join("conversion-inputs").join(source);
            let cache=app.data.join("cache").join(format!("rvc-preview-{source}.wav"));
            cached_media(app,&input,&cache,"source",&["0".into()])?;
            return req.file(&cache,c"audio/wav",None);
        }
        ("POST",["rvc","convert"]) => return enqueue(req,app,&db,&req.json()?,"rvc"),
        ("POST",["rvc","experiments"]) => return enqueue(req,app,&db,&req.json()?,"rvc_experiment"),
        ("POST",["results",result,"rvc"]) if valid_result(result) => {
            let mut input=req.json()?;
            let track=if input.str("track")=="output" {"output"} else {"original"};
            input.set("source",obj!("kind":"result","id":*result,"track":track));
            return enqueue(req,app,&db,&input,"rvc");
        }
        ("GET",["results",result,"original",format]) if valid_result(result) => {
            let value=result_row(row(&db,"SELECT * FROM results WHERE id=?",&[(*result).into()])?)?;
            let stem=if value.get("info").has("original") {format!("{result}-source")} else {result.to_string()};
            return result_media(req,app,&stem,format)
        }
        ("POST",["tts"]) => return enqueue(req,app,&db,&req.json()?,"tts"),
        ("POST",["experiments"]) => return enqueue(req,app,&db,&req.json()?,"experiment"),
        ("POST",["benchmarks"]) => return enqueue(req,app,&db,&req.json()?,"benchmark"),
        ("POST",["scripts"]) => return enqueue(req,app,&db,&req.json()?,"script"),
        ("GET",["results"]) => {
            let job = req.query("job");
            let favorite = i32::from(req.query("favorite")=="1");
            let limit = req.query("limit").parse::<i64>().ok().unwrap_or(100).clamp(1,200);
            let offset = req.query("offset").parse::<i64>().ok().unwrap_or(0).max(0);
            let results = db.query("SELECT r.*,j.kind,j.title FROM results r JOIN jobs j ON j.id=r.job_id                WHERE (?='' OR r.job_id=?) AND (?=0 OR r.favorite=1)                ORDER BY CASE WHEN ?='' THEN -r.created ELSE r.idx END ASC,r.id LIMIT ? OFFSET ?",
                &[job.as_str().into(),job.as_str().into(),favorite.into(),job.as_str().into(),limit.into(),offset.into()])?;
            result_values(results)?
        }
        ("PATCH",["results",result]) => {
            let input = req.json()?;
            let current = row(&db,"SELECT * FROM results WHERE id=?",&[(*result).into()])?;
            let favorite = if input.has("favorite") {
                if !input.get("favorite").is_bool() { return Err(invalid("Поле favorite должно быть логическим.")) }
                input.get("favorite")
            } else { current.get("favorite") };
            let rating = if input.has("rating") {
                if input.get("rating").is_null() { J::null() } else { integer(&input,"rating",1,1,5)?.into() }
            } else { current.get("rating") };
            db.execute("UPDATE results SET favorite=?,rating=? WHERE id=?",&[favorite,rating,(*result).into()])?;
            result_row(row(&db,"SELECT * FROM results WHERE id=?",&[(*result).into()])?)?
        }
        ("GET",["results",result,"audio",format]) if valid_result(result) => {
            row(&db,"SELECT id FROM results WHERE id=?",&[(*result).into()])?;
            return result_media(req,app,result,format)
        }
        ("POST",["results",result,"voice-profile"]) if valid_result(result) => {
            let input=req.json()?;
            let name=string(&input,"name",100,true)?;
            let transcript=string(&input,"transcript",16000,true)?;
            let item=result_row(row(&db,"SELECT * FROM results WHERE id=?",&[(*result).into()])?)?;
            if item.get("config").str("model")!="qwen-voice-design" { return Err(invalid("Профиль можно создать только из VoiceDesign.")); }
            let voice=id(); let reference=id();
            db.execute("INSERT INTO voices VALUES(?,?,?,?)",&[voice.as_str().into(),name.into(),"VoiceDesign".into(),now().into()])?;
            let source=app.data.join("audio").join(format!("{result}.wav"));
            let target=app.data.join("references").join(&reference);
            fs::copy(&source,&target)?;
            let info=app.audio("inspect",&[&target],&[],None).map_err(invalid)?;
            db.execute("INSERT INTO refs VALUES(?,?,?,?,?,?,?,?)",&[reference.as_str().into(),voice.as_str().into(),"VoiceDesign reference.wav".into(),transcript.into(),info.encoded().into(),0.into(),info.get("duration").num().into(),reference.as_str().into(),now().into()])?;
            return Ok(req.json_response(201,row(&db,"SELECT * FROM voices WHERE id=?",&[voice.into()])?));
        }
        ("GET",["results",result,"cover",track,format]) if valid_result(result)
            && matches!(*track,"vocals"|"instrumental"|"converted"|"song"|"mix") => {
            row(&db,"SELECT r.id FROM results r JOIN jobs j ON j.id=r.job_id WHERE r.id=? AND j.kind='cover'",&[(*result).into()])?;
            let stem=match *track {
                "song"=>format!("{result}-source"),
                "mix"=>result.to_string(),
                _=>format!("{result}-cover-{track}"),
            };
            return result_media(req,app,&stem,format)
        }
        ("GET",["projects"]) => J::from(db.query("SELECT * FROM projects ORDER BY updated DESC",&[])?
                                       .into_iter().map(|r| decode(r,&["lines","settings"])).collect::<Result<Vec<_>,_>>()?),
        ("POST",["projects"]) | ("PUT",["projects",_]) => {
            let input = req.json()?;
            let title = string(&input,"title",120,true)?;
            let lines = input.get("lines");
            if !lines.is_array() || lines.items().len()>96 { return Err(invalid("Ожидается массив из 0–96 реплик.")) }
            let settings = input.get("settings");
            let options = obj!("fps":integer(&settings,"fps",30,1,120)?, "normalize":flag(&settings,"normalize",true), "rvc":settings.get("rvc"));
            let project = if method=="POST" { id() } else { segments[1].to_owned() };
            if method=="POST" {
                db.execute("INSERT INTO projects(id,title,lines,updated,settings) VALUES(?,?,?,?,?)",&[project.as_str().into(),title.into(),lines.encoded().into(),now().into(),options.encoded().into()])?;
            } else {
                if db.execute("UPDATE projects SET title=?,lines=?,updated=?,settings=? WHERE id=?",
                              &[title.into(),lines.encoded().into(),now().into(),options.encoded().into(),project.as_str().into()])?==0 { return Err(missing()) }
            }
            decode(row(&db,"SELECT * FROM projects WHERE id=?",&[project.into()])?,&["lines","settings"])?
        }
        ("DELETE",["projects",project]) => {
            if db.execute("DELETE FROM projects WHERE id=?",&[(*project).into()])?==0 { return Err(missing()) }
            obj!("deleted":true)
        }
        ("GET",["projects",project,"jobs"]) => J::from(db.query(
            "SELECT id,kind,title,status,stage,completed,total,created,started,ended,error,mix IS NOT NULL AS has_mix              FROM jobs WHERE kind='script' AND json_extract(request,'$.project_id')=? ORDER BY created DESC LIMIT 100",
            &[(*project).into()])?),
        ("GET",["presets"]) => J::from(db.query("SELECT * FROM presets ORDER BY created DESC",&[])?
                                      .into_iter().map(|r| decode(r,&["config"])).collect::<Result<Vec<_>,_>>()?),
        ("POST",["presets"]) => {
            let input = req.json()?;
            let name = string(&input,"name",80,true)?;
            let supplied = input.get("config");
            if !supplied.is_object() || supplied.str("model").is_empty() {
                return Err(invalid("Для пресета укажите модель и параметры."))
            }
            let preset = id();
            db.execute("INSERT INTO presets VALUES(?,?,?,?)",
                       &[preset.as_str().into(),name.into(),supplied.encoded().into(),now().into()])?;
            decode(row(&db,"SELECT * FROM presets WHERE id=?",&[preset.into()])?,&["config"])?
        }
        ("DELETE",["presets",preset]) => {
            if db.execute("DELETE FROM presets WHERE id=?",&[(*preset).into()])?==0 { return Err(missing()) }
            obj!("deleted":true)
        }
        _ => return Err(missing()),
    };
    Ok(req.json_response(200, output))
}

fn result_values(results: Vec<J>) -> Outcome<J> {
    Ok(J::from(
        results
            .into_iter()
            .map(result_row)
            .collect::<Outcome<Vec<_>>>()?,
    ))
}

#[unsafe(no_mangle)]
extern "C" fn studio_route(
    raw: *mut c_void,
    method: *const c_char,
    path: *const c_char,
    body: *const u8,
    size: usize,
    upload_fd: c_int,
) -> c_int {
    let method = unsafe { CStr::from_ptr(method) }.to_str().unwrap_or("");
    let path = unsafe { CStr::from_ptr(path) }.to_str().unwrap_or("");
    let body = if size == 0 || upload_fd >= 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(body, size) }
    };
    let request = Request {
        raw,
        method,
        body,
        upload_fd,
        upload_size: size,
        #[cfg(test)]
        fake: None,
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        route(&request, APP.get().unwrap(), path)
    })) {
        Ok(Ok(response)) => response,
        Ok(Err(Error(status, message))) => {
            if status >= 500 {
                eprintln!("HTTP {status} {method} {path}: {message}");
            }
            request.json_response(status, obj!("detail":message))
        }
        Err(_) => request.json_response(500, obj!("detail":"Внутренняя ошибка студии.")),
    }
}

#[derive(Default)]
struct EventStream {
    previous: Option<String>,
    pending: Vec<u8>,
    offset: usize,
}

#[unsafe(no_mangle)]
extern "C" fn studio_events_open() -> *mut c_void {
    Box::into_raw(Box::new(EventStream::default())).cast()
}

#[unsafe(no_mangle)]
extern "C" fn studio_events_read(
    state: *mut c_void,
    _: u64,
    buffer: *mut u8,
    size: usize,
) -> isize {
    let read = std::panic::catch_unwind(|| {
        let state = unsafe { &mut *state.cast::<EventStream>() };
        let app = APP.get().unwrap();
        if state.offset == state.pending.len() {
            if state.previous.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(950));
            }
            if app.closing.load(std::sync::atomic::Ordering::Relaxed) {
                return -1;
            }
            let Ok(snapshot) = app.snapshot() else {
                return -2;
            };
            let encoded = snapshot.encoded();
            state.pending = if state.previous.as_ref() == Some(&encoded) {
                b"event: heartbeat\ndata: ready\n\n".to_vec()
            } else {
                let data = format!("retry: 1000\nevent: snapshot\ndata: {encoded}\n\n");
                state.previous = Some(encoded);
                data.into_bytes()
            };
            state.offset = 0;
        }
        let count = size.min(state.pending.len() - state.offset);
        unsafe {
            std::ptr::copy_nonoverlapping(state.pending.as_ptr().add(state.offset), buffer, count);
        }
        state.offset += count;
        count as isize
    });
    read.unwrap_or(-2)
}

#[unsafe(no_mangle)]
extern "C" fn studio_events_close(state: *mut c_void) {
    drop(unsafe { Box::from_raw(state.cast::<EventStream>()) });
}

#[cfg(test)]
#[derive(Default)]
struct TestTransport {
    headers: std::collections::HashMap<String, String>,
    query: std::collections::HashMap<String, String>,
    bytes: std::cell::RefCell<Vec<u8>>,
}

#[cfg(test)]
mod tests {
    include!("cover_integration.rs");
    include!("rvc_integration.rs");

    use super::*;
    use std::{
        sync::{
            Condvar, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    struct Integration(App);

    impl Drop for Integration {
        fn drop(&mut self) {
            self.0.closing.store(true, Ordering::Relaxed);
            queue::kill_worker(&self.0.state.lock().unwrap());
            self.0.wake.notify_all();
        }
    }

    fn call(
        app: &App,
        method: &str,
        path: &str,
        body: &[u8],
        headers: &[(&str, &str)],
        query: &[(&str, &str)],
    ) -> (u32, Vec<u8>) {
        let mut transport = TestTransport::default();
        transport.headers.insert("Host".into(), "localhost".into());
        transport
            .headers
            .insert("Content-Type".into(), "application/json".into());
        transport.headers.extend(
            headers
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        );
        transport.query.extend(
            query
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        );
        let req = Request {
            raw: std::ptr::null_mut(),
            method,
            body,
            upload_fd: -1,
            upload_size: 0,
            fake: Some(&transport),
        };
        let status = match route(&req, app, path) {
            Ok(status) => status as u32,
            Err(Error(code, detail)) => {
                transport
                    .bytes
                    .replace(obj!("detail":detail).encoded().into_bytes());
                code
            }
        };
        (status, transport.bytes.into_inner())
    }

    fn json(app: &App, method: &str, path: &str, body: J, query: &[(&str, &str)]) -> J {
        let (status, bytes) = call(app, method, path, body.encoded().as_bytes(), &[], query);
        assert!(
            status < 300,
            "{method} {path}: {status} {}",
            String::from_utf8_lossy(&bytes)
        );
        J::parse(&bytes).unwrap()
    }

    fn wait(app: &App, id: &str) -> J {
        let begin = Instant::now();
        loop {
            let job = json(app, "GET", &format!("/api/jobs/{id}"), J::null(), &[]);
            match job.str("status").as_str() {
                "done" => return job,
                "cancelled" | "failed" => panic!("Job {}: {}", id, job.encoded()),
                _ => (),
            }
            assert!(
                begin.elapsed() < Duration::from_secs(400),
                "{} {}",
                id,
                job.encoded()
            );
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn get_results(app: &App, id: &str) -> Vec<J> {
        json(app, "GET", "/api/results", J::null(), &[("job", id)]).items()
    }

    #[test]
    #[ignore = "Requires local model weights and a reference OGG; see README"]
    fn real_local_production_loop() {
        let local = std::env::var("HOME").unwrap();
        let file =
            std::env::var("VOICE_TEST_OGG").unwrap_or(format!("{local}/Downloads/voice.ogg"));
        let python = Path::new(&local).join("local-tts/.qwen/bin/python");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).to_owned();
        let data = std::env::var("VOICE_TEST_DATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join(format!("voice-studio-test-{}", id())));
        for dir in ["references", "audio", "logs", "cache"] {
            fs::create_dir_all(data.join(dir)).unwrap();
        }
        let output = Command::new(&python)
            .current_dir(&root)
            .args(["-m", "studio.catalog"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let harness = Integration(App {
            root,
            data: data.clone(),
            python,
            models_json: String::from_utf8(output.stdout).unwrap(),
            state: Mutex::default(),
            wake: Condvar::new(),
            port: 8765,
            idle: Duration::from_secs(600),
            closing: AtomicBool::new(false),
        });
        let app = &harness.0;
        app.db().unwrap().initialize().unwrap();
        let (status, _) = call(
            app,
            "GET",
            "/api/health",
            &[],
            &[("Host", "remote.invalid")],
            &[],
        );
        assert_eq!(status, 403);
        std::thread::scope(|scope| {
            scope.spawn(|| queue::work(app));
            let finished = std::panic::catch_unwind(|| {
                let voice = json(
                    app,
                    "POST",
                    "/api/voices",
                    obj!("name":"Тестовый голос"),
                    &[],
                )
                .str("id");
                let ogg = fs::read(file).unwrap();
                let (status, bytes) = call(
                    app,
                    "POST",
                    &format!("/api/voices/{voice}/references"),
                    &ogg,
                    &[("Content-Type", "application/octet-stream")],
                    &[("name", "reference.ogg")],
                );
                assert_eq!(status, 201, "{}", String::from_utf8_lossy(&bytes));
                let reference = J::parse(&bytes).unwrap().str("id");
                assert_eq!(
                    fs::read(app.data.join("references").join(&reference)).unwrap(),
                    ogg
                );
                json(
                    app,
                    "PATCH",
                    &format!("/api/references/{reference}"),
                    obj!("start":0.0,"end":7.0,"transcript":""),
                    &[],
                );
                let base = || {
                    obj!("model":"qwen-1.7b","voice_id":voice.as_str(),"reference_id":reference.as_str(),
                    "text":"Проверка голоса.","language":"Russian","params":obj!("seed":42),"similarity":true)
                };
                let mut invalid_settings = base();
                invalid_settings.set("params", obj!("nonexistent":0));
                assert_eq!(
                    call(
                        app,
                        "POST",
                        "/api/tts",
                        invalid_settings.encoded().as_bytes(),
                        &[],
                        &[]
                    )
                    .0,
                    422
                );
                let submitted = json(app, "POST", "/api/tts", base(), &[]).str("id");
                wait(app, &submitted);
                let first = get_results(app, &submitted).remove(0);
                assert!(first.get("info").get("duration").num() > 0.0);
                assert!(first.get("info").get("similarity").is_number());
                eprintln!("Qwen 1.7B · {}", first.get("info").encoded());
                let result = first.str("id");
                let (status, mp3) = call(
                    app,
                    "GET",
                    &format!("/api/results/{result}/audio/mp3"),
                    &[],
                    &[],
                    &[],
                );
                assert_eq!(status, 200);
                assert!(mp3.len() > 1000);
                json(
                    app,
                    "PATCH",
                    &format!("/api/results/{result}"),
                    obj!("favorite":true,"rating":5),
                    &[],
                );
                let mut series = base();
                series.set(
                    "ranges",
                    vec![obj!("parameter":"temperature","start":0.2,"end":0.5,"step":0.3)],
                );
                let experiment = json(app, "POST", "/api/experiments", series, &[]).str("id");
                wait(app, &experiment);
                let variants = get_results(app, &experiment);
                assert_eq!(variants.len(), 2);
                assert_eq!(
                    variants[0].get("config").get("params").get("seed").int(),
                    42
                );
                assert!(variants[1].get("info").get("cache_hit").flag());
                let script = json(
                    app,
                    "POST",
                    "/api/projects",
                    obj!("title":"Сценарий проверки","lines":J::array()),
                    &[],
                )
                .str("id");
                let mut line_a = base();
                line_a.set("id", "a");
                line_a.set("result_id", result);
                line_a.set("pause_ms", 300);
                let mut line_b = base();
                line_b.set("id", "b");
                line_b.set("text", "Готово.");
                line_b.set("pause_ms", 400);
                let script_job = json(
                    app,
                    "POST",
                    "/api/scripts",
                    obj!("title":"Две реплики","project_id":script,
                    "fps":30,"normalize":true,"lines":vec![line_a,line_b]),
                    &[],
                )
                .str("id");
                let job = wait(app, &script_job);
                assert_eq!(job.get("mix").get("lines").items().len(), 2);
                let (status, bytes) = call(
                    app,
                    "GET",
                    &format!("/api/jobs/{script_job}/timings"),
                    &[],
                    &[],
                    &[],
                );
                assert_eq!(status, 200);
                let timings = J::parse(&bytes).unwrap();
                assert!(
                    (timings.get("lines").items()[1].get("start").num()
                        - first.get("info").get("duration").num()
                        - 0.3)
                        .abs()
                        < 0.0001
                );
                assert_eq!(
                    call(
                        app,
                        "GET",
                        &format!("/api/jobs/{script_job}/audio/mp3"),
                        &[],
                        &[],
                        &[]
                    )
                    .0,
                    200
                );
                let (archive_status, archive) = call(
                    app,
                    "GET",
                    &format!("/api/jobs/{script_job}/segments"),
                    &[],
                    &[],
                    &[],
                );
                assert_eq!(archive_status, 200);
                assert!(archive.starts_with(b"PK"));
                let (source_status, source) = call(
                    app,
                    "GET",
                    &format!("/api/references/{reference}/original"),
                    &[],
                    &[],
                    &[],
                );
                assert_eq!(source_status, 200);
                assert_eq!(source, ogg);
                let (event_status, event) = call(app, "GET", "/api/events", &[], &[], &[]);
                assert_eq!(event_status, 200);
                assert!(event.starts_with(b"event: snapshot"));
                let mut benchmark = base();
                benchmark.set(
                    "ranges",
                    vec![obj!("parameter":"threads","start":2,"end":6,"step":2)],
                );
                let bench = json(app, "POST", "/api/benchmarks", benchmark, &[]).str("id");
                wait(app, &bench);
                for r in get_results(app, &bench) {
                    eprintln!(
                        "Потоки {} · {}",
                        r.get("config").get("params").get("threads").int(),
                        r.get("info").encoded()
                    );
                }
                let pending = json(app, "POST", "/api/tts", base(), &[]).str("id");
                json(
                    app,
                    "POST",
                    &format!("/api/jobs/{pending}/cancel"),
                    J::null(),
                    &[],
                );
                assert_eq!(
                    json(app, "GET", &format!("/api/jobs/{pending}"), J::null(), &[]).str("status"),
                    "cancelled"
                );
                let reopened = Db::open(&app.data.join("studio.sqlite3")).unwrap();
                assert_eq!(
                    reopened
                        .one("SELECT count(*) AS n FROM voices", &[])
                        .unwrap()
                        .unwrap()
                        .get("n")
                        .int(),
                    1
                );
                assert_eq!(
                    reopened
                        .one(
                            "SELECT count(*) AS n FROM results WHERE favorite=1 AND rating=5",
                            &[]
                        )
                        .unwrap()
                        .unwrap()
                        .get("n")
                        .int(),
                    1
                );
                eprintln!("Проверочная база: {}", data.display());
            });
            app.closing.store(true, Ordering::Relaxed);
            queue::kill_worker(&app.state.lock().unwrap());
            app.wake.notify_all();
            if let Err(panic) = finished {
                std::panic::resume_unwind(panic);
            }
        });
    }
}
