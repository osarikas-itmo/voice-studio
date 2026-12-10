use super::*;
use crate::rvc::{self, Staging};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};

pub(super) fn runtime(app: &App) -> J {
    match rvc::helper(app, "runtime", &[], &[]) {
        Ok(mut data) => {
            data.set("available", true);
            data
        }
        Err(error) => obj!("available": false, "error": error, "methods": J::array()),
    }
}

pub(super) fn settings(db: &Db, runtime: &J, input: &J) -> Outcome<J> {
    if input.is_null()
        || (input.is_object() && input.get("enabled").is_bool() && !input.get("enabled").flag())
    {
        return Ok(J::null());
    }
    if !input.is_object() {
        return Err(invalid("Ожидается объект настроек RVC."));
    }
    let id = string(input, "model_id", 64, true)?;
    let model =
        rvc::find(db, &id)?.ok_or_else(|| invalid("Выберите зарегистрированную модель RVC."))?;
    let meta = model.get("meta");
    if !runtime.get("available").flag() {
        return Err(invalid(runtime.str("error")));
    }
    if meta.has("error") || !Path::new(&model.str("weights")).is_file() {
        return Err(invalid("Модель RVC недоступна или не прошла проверку."));
    }
    let p = input.get("params");
    let params = [
        "f0method",
        "f0up_key",
        "index_rate",
        "protect",
        "rms_mix_rate",
        "filter_radius",
        "resample_sr",
        "threads",
    ];
    if (!p.is_null() && !p.is_object())
        || p.keys().iter().any(|key| !params.contains(&key.as_str()))
    {
        return Err(invalid("Передан неподдерживаемый параметр RVC."));
    }
    let method = if p.has("f0method") {
        string(&p, "f0method", 16, true)?
    } else {
        "rmvpe".into()
    };
    if !runtime
        .get("methods")
        .items()
        .iter()
        .any(|entry| entry.text() == method)
    {
        return Err(invalid("Выбранный метод определения F0 недоступен."));
    }
    let max_threads = runtime.get("threads").int();
    let pitch = integer(&p, "f0up_key", 0, -24, 24)?;
    let resample = integer(&p, "resample_sr", 0, 0, 48000)?;
    if resample != 0 && resample < 16000 {
        return Err(invalid(
            "Частота RVC должна быть 0 или от 16000 до 48000 Гц.",
        ));
    }
    let radius = integer(&p, "filter_radius", 3, 0, 3)?;
    if radius != 0 && radius != 3 {
        return Err(invalid("Для Harvest поддерживаются режимы фильтра 0 и 3."));
    }
    let index = model.str("index_path");
    let has_index = Path::new(&index).is_file();
    let index_rate = if has_index {
        number(&p, "index_rate", 0.0, 0.0, 1.0)?
    } else {
        0.0
    };
    Ok(
        obj!("model_id":id, "name":model.get("name"), "weights":model.get("weights"),
        "version":meta.get("version"),"index":if has_index { J::from(index) } else { J::null() },
        "params":obj!("threads":integer(&p,"threads",4_i64.min(max_threads),1,max_threads)?,
            "f0method":method, "f0up_key":if meta.get("f0").flag() { pitch } else { 0 },
            "index_rate":index_rate, "protect":number(&p,"protect",0.33,0.,0.5)?,
            "rms_mix_rate":number(&p,"rms_mix_rate",1.,0.,1.)?,
            "filter_radius":radius,"resample_sr":resample)),
    )
}

pub(super) fn source(app: &App, db: &Db, input: &J) -> Outcome<J> {
    let source_id = input.str("id");
    let kind = input.str("kind");
    let (path, title, info, start, end) = match kind.as_str() {
        "result" if valid_result(&source_id) => {
            let item = result_row(row(
                db,
                "SELECT * FROM results WHERE id=?",
                &[source_id.as_str().into()],
            )?)?;
            let track = input.str("track");
            if !matches!(track.as_str(), "" | "output" | "original") {
                return Err(invalid("Дорожка должна быть output или original."));
            }
            let info = item.get("info");
            let original = info.get("original");
            let (suffix, stats) = if track == "original" && !original.is_null() {
                ("-source", original)
            } else {
                ("", info)
            };
            (
                app.data
                    .join("audio")
                    .join(format!("{source_id}{suffix}.wav")),
                item.get("config").str("text"),
                stats,
                0.,
                0.,
            )
        }
        "reference" if valid_id(&source_id) => {
            let stats = visual_ref(row(
                db,
                "SELECT * FROM refs WHERE id=?",
                &[source_id.as_str().into()],
            )?)?;
            (
                app.data.join("references").join(&source_id),
                stats.str("name"),
                stats.get("info"),
                stats.get("start").num(),
                stats.get("end").num(),
            )
        }
        "upload" if valid_id(&source_id) => {
            let record = decode(
                row(
                    db,
                    "SELECT * FROM conversion_inputs WHERE id=?",
                    &[source_id.as_str().into()],
                )?,
                &["info"],
            )?;
            (
                app.data.join("conversion-inputs").join(&source_id),
                record.str("name"),
                record.get("info"),
                0.,
                0.,
            )
        }
        _ => {
            return Err(invalid(
                "Выберите исходную дорожку или загрузите аудиофайл.",
            ));
        }
    };
    if !path.is_file() {
        return Err(missing());
    }
    Ok(
        obj!("kind":kind,"id":source_id,"path":path.to_string_lossy().as_ref(),"title":title,"info":info,"start":start,"end":end),
    )
}

pub(super) fn configurations(
    app: &App,
    db: &Db,
    input: &J,
    experiment: bool,
) -> Outcome<(String, Vec<J>)> {
    let origin = source(app, db, &input.get("source"))?;
    let title: String = origin.str("title").chars().take(120).collect();
    let runtime = runtime(app);
    let supplied = input.get("rvc");
    if !experiment {
        let options = settings(db, &runtime, &supplied)?;
        if options.is_null() {
            return Err(invalid("Выберите модель преобразования RVC."));
        }
        return Ok((
            title.clone(),
            vec![obj!("model":"rvc","text":title,"source":origin,"rvc":options,"take":1)],
        ));
    }
    let models = input.get("model_ids");
    let methods = input.get("f0_methods");
    let models = if models.is_null() {
        vec![supplied.get("model_id")]
    } else {
        models.items()
    };
    let methods = if methods.is_null() {
        vec![supplied.get("params").get("f0method")]
    } else {
        methods.items()
    };
    let mut keys = std::collections::HashSet::new();
    let mut combinations: Vec<Vec<(&str, f64)>> = vec![vec![]];
    let ranges = input.get("ranges").items();
    if models.is_empty() || methods.is_empty() || ranges.len() > 3 {
        return Err(invalid("Выберите модели, методы F0 и до трёх диапазонов."));
    }
    for range in &ranges {
        let parameter = range.str("parameter");
        let (key, min, max, step) = match parameter.as_str() {
            "f0up_key" => ("f0up_key", -24., 24., 1.),
            "protect" => ("protect", 0., 0.5, 0.01),
            "index_rate" => ("index_rate", 0., 1., 0.01),
            _ => {
                return Err(invalid(
                    "Перебор поддерживает Pitch Shift, Protect и Index Rate.",
                ));
            }
        };
        if !keys.insert(key) {
            return Err(invalid("Параметр диапазона указан дважды."));
        }
        let start = number(range, "start", min, min, max)?;
        let end = number(range, "end", max, start, max)?;
        let step = number(range, "step", step, step, max - min)?;
        let count = ((end - start) / step + 1e-8).floor() as usize + 1;
        if count
            .saturating_mul(combinations.len())
            .saturating_mul(models.len())
            .saturating_mul(methods.len())
            > 96
        {
            return Err(invalid("Серия ограничена 96 вариантами."));
        }
        if key == "f0up_key"
            && [start, end, step]
                .into_iter()
                .any(|value| value.fract() != 0.)
        {
            return Err(invalid("Pitch Shift задаётся целыми полутонами."));
        }
        let mut next = Vec::new();
        for previous in combinations {
            for i in 0..count {
                let mut combination = previous.clone();
                combination.push((key, ((start + i as f64 * step) * 1e8).round() / 1e8));
                next.push(combination);
            }
        }
        combinations = next;
    }
    if models
        .len()
        .saturating_mul(methods.len())
        .saturating_mul(combinations.len())
        > 96
    {
        return Err(invalid("Серия ограничена 96 вариантами."));
    }
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for model in models {
        for method in &methods {
            for combination in &combinations {
                let mut p = J::object();
                for key in supplied.get("params").keys() {
                    p.set(&key, supplied.get("params").get(&key));
                }
                if !method.is_null() {
                    p.set("f0method", method.clone());
                }
                for &(key, value) in combination {
                    p.set(key, value);
                }
                let options = settings(db, &runtime, &obj!("model_id":model.clone(),"params":p))?;
                if keys.contains("index_rate") && options.get("index").is_null() {
                    return Err(invalid(
                        "Перебор Index Rate требует индекса у каждой выбранной модели.",
                    ));
                }
                let params = options.get("params");
                let signature = format!("{}:{}", options.str("model_id"), params.encoded());
                if !seen.insert(signature) {
                    continue;
                }
                let mut variation = obj!("Модель":options.get("name"),"F0":params.get("f0method"));
                for &(key, _) in combination {
                    variation.set(key, params.get(key));
                }
                items.push(
                    obj!("model":"rvc","text":title.as_str(),"source":origin.clone(),
                    "rvc":options,"variation":variation,"take":items.len()+1),
                );
            }
        }
    }
    Ok((title, items))
}

fn receive_upload(req: &Request, path: &Path, limit: u64) -> Outcome<()> {
    if req.header("Content-Type").split(';').next() != Some("application/octet-stream") {
        return Err(Error(
            415,
            "Загружайте исходные байты с Content-Type application/octet-stream.".into(),
        ));
    }
    let size = if req.upload_fd < 0 {
        req.body.len() as u64
    } else {
        req.upload_size as u64
    };
    if size == 0 {
        return Err(invalid("Файл пуст."));
    }
    if size > limit {
        return Err(Error(
            413,
            format!("Лимит файла: {} МиБ.", limit / (1024 * 1024)),
        ));
    }
    let mut target = File::create_new(path)?;
    if req.upload_fd >= 0 {
        // libmicrohttpd owns the original descriptor for the callback lifetime.
        let fd = unsafe { BorrowedFd::borrow_raw(req.upload_fd) };
        let mut source = File::from(fd.as_fd().try_clone_to_owned()?);
        if io::copy(&mut (&mut source).take(limit + 1), &mut target)? != size {
            return Err(invalid("Не удалось прочитать загруженный файл целиком."));
        }
    } else {
        target.write_all(req.body)?;
    }
    Ok(())
}

pub(super) fn models(app: &App, db: &Db) -> Outcome<J> {
    rvc::register_local(app, db)?;
    let rows = db.query("SELECT * FROM rvc_models ORDER BY created,id", &[])?;
    let mut models = Vec::new();
    for row in rows {
        models.push(rvc::public(app, decode(row, &["meta"])?));
    }
    let mut report = runtime(app);
    report.set("models", models);
    Ok(report)
}

fn file_name(req: &Request) -> String {
    let supplied = req.query("name");
    supplied
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(220)
        .collect()
}

pub(super) fn model_upload(req: &Request, app: &App, db: &Db) -> Outcome<J> {
    let filename = file_name(req);
    let path = Path::new(&filename);
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let limit = match extension.as_str() {
        "pth" => 256,
        "zip" => 384,
        _ => return Err(invalid("Выберите .pth или ZIP с моделью.")),
    };
    let raw = req.query("title");
    let title: String = if raw.trim().is_empty() {
        path.file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or("Голос RVC")
    } else {
        raw.trim()
    }
    .chars()
    .take(100)
    .collect();
    let origin: String = req.query("source").trim().chars().take(500).collect();
    let staged = Staging::new(&app.data.join("rvc-models"))?;
    let file = staged.0.join("upload");
    receive_upload(req, &file, limit * 1024 * 1024)?;
    let item = rvc::add(app, db, &file, &title, &origin, &extension).map_err(invalid)?;
    Ok(rvc::public(app, item))
}

pub(super) fn index_upload(req: &Request, app: &App, db: &Db, id: &str) -> Outcome<J> {
    if !file_name(req).to_ascii_lowercase().ends_with(".index") {
        return Err(invalid("Выберите файл .index."));
    }
    let model = rvc::find(db, id)?.ok_or_else(missing)?;
    if model.get("meta").has("error") {
        return Err(invalid("Сначала необходима совместимая модель."));
    }
    let staged = Staging::new(&app.data.join("rvc-models"))?;
    let file = staged.0.join("upload.index");
    receive_upload(req, &file, 128 * 1024 * 1024)?;
    let item = rvc::add_index(app, db, &model, &file).map_err(invalid)?;
    Ok(rvc::public(app, item))
}

pub(super) fn audio_upload(req: &Request, app: &App, db: &Db) -> Outcome<J> {
    let name = file_name(req);
    if name.is_empty() {
        return Err(invalid("Укажите имя входного файла."));
    }
    let base = app.data.join("conversion-inputs");
    let staged = Staging::new(&base)?;
    let source = staged.0.join("audio");
    receive_upload(req, &source, 64 * 1024 * 1024)?;
    let info = app
        .audio("inspect", &[&source], &[], None)
        .map_err(invalid)?;
    if !(0.25..=900.).contains(&info.get("duration").num()) {
        return Err(invalid(
            "Исходник должен длиться от 0,25 секунды до 15 минут.",
        ));
    }
    let new_id = id();
    let target = base.join(&new_id);
    fs::rename(source, &target)?;
    let created = now();
    if let Err(error) = db.execute(
        "INSERT INTO conversion_inputs VALUES(?,?,?,?)",
        &[
            new_id.as_str().into(),
            name.as_str().into(),
            info.encoded().into(),
            created.into(),
        ],
    ) {
        let _ = fs::remove_file(target);
        return Err(error.into());
    }
    Ok(obj!("id":new_id,"name":name,"info":info,"created":created))
}
