use crate::json::{J, obj};
use crate::{App, WorkerState, db::Db, id, now, random};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
    fn prctl(option: i32, ...) -> i32;
}

pub fn kill_worker(state: &WorkerState) {
    for pid in [state.pid, state.audio_pid].into_iter().flatten() {
        unsafe {
            kill(-(pid as i32), 9);
        }
    }
}

struct Worker {
    child: Child,
    reader: BufReader<ChildStdout>,
    model: String,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(base: &Path) -> Result<Self, String> {
        let dir = base.join(format!(".tmp-{}", id()));
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub const CANCELLED: &str = "Задание отменено.";
fn running(app: &App, db: &Db, job: &str) -> Result<(), String> {
    if app.closing.load(Ordering::Relaxed)
        || db
            .one("SELECT status FROM jobs WHERE id=?", &[job.into()])?
            .is_none_or(|row| row.str("status") != "running")
    {
        return Err(CANCELLED.into());
    }
    Ok(())
}

fn stage(db: &Db, job: &str, value: &str) -> Result<(), String> {
    db.execute(
        "UPDATE jobs SET stage=? WHERE id=? AND status='running'",
        &[value.into(), job.into()],
    )?;
    Ok(())
}

fn unload(app: &App, worker: &mut Option<Worker>) {
    let mut state = app.state.lock().unwrap();
    kill_worker(&state);
    *worker = None;
    state.pid = None;
    state.model = None;
    state.rvc_model = None;
    state.unload = false;
}

fn read(app: &App, db: &Db, job: &str, worker: &mut Worker) -> Result<J, String> {
    let mut line = String::new();
    let count = worker
        .reader
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    running(app, db, job)?;
    if count == 0 {
        let code = worker.child.wait().map_err(|e| e.to_string())?;
        return Err(format!(
            "Процесс модели завершился ({code}). Подробности в logs/{}.",
            if worker.model == "rvc" {
                "rvc.log"
            } else {
                "worker.log"
            },
        ));
    }
    let event = J::parse(line.as_bytes())?;
    if event.has("error") {
        return Err(event.str("error"));
    }
    Ok(event)
}

fn ready(
    app: &App,
    db: &Db,
    job: &str,
    worker: &mut Option<Worker>,
    config: &J,
) -> Result<(), String> {
    let model_id = config.str("model");
    if worker.as_ref().is_some_and(|w| w.model == model_id) {
        return Ok(());
    }
    unload(app, worker);
    let conversion = model_id == "rvc";
    let threads = config.get("params").get("threads").int().to_string();
    let mut command = if conversion {
        let mut command = Command::new(crate::rvc::python());
        command
            .args(["-m", "studio.rvc", "worker", &threads])
            .env("TORCH_FORCE_WEIGHTS_ONLY_LOAD", "1")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env_remove("TORCH_FORCE_NO_WEIGHTS_ONLY_LOAD");
        command
    } else {
        let model = app
            .models()?
            .into_iter()
            .find(|m| m.str("id") == model_id)
            .ok_or("Модель отсутствует.")?;
        if !model.get("available").flag() {
            return Err("Локальные веса модели отсутствуют.".into());
        }
        let mut command = Command::new(model.str("python"));
        command
            .args(["-m", "studio.worker"])
            .arg(model.str("adapter"))
            .arg(model.str("weights"))
            .arg(app.data.join("cache/embeddings"))
            .arg(&threads);
        command
    };
    stage(db, job, if conversion { "rvc_loading" } else { "loading" })?;
    let mut state = app.state.lock().unwrap();
    running(app, db, job)?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(app.data.join(if conversion {
            "logs/rvc.log"
        } else {
            "logs/worker.log"
        }))
        .map_err(|e| e.to_string())?;
    command
        .current_dir(&app.root)
        .envs([
            ("HF_HUB_OFFLINE", "1"),
            ("TRANSFORMERS_OFFLINE", "1"),
            ("CUDA_VISIBLE_DEVICES", ""),
            ("OPENBLAS_NUM_THREADS", "1"),
            ("TOKENIZERS_PARALLELISM", "false"),
            ("HF_HUB_DISABLE_TELEMETRY", "1"),
            ("OMP_NUM_THREADS", &threads),
            ("MKL_NUM_THREADS", &threads),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(log)
        .process_group(0);
    let parent = std::process::id();
    unsafe {
        command.pre_exec(move || {
            // Linux PR_SET_PDEATHSIG ensures a crashed host does not leave a resident model.
            if prctl(1, 9_i32, 0_i32, 0_i32, 0_i32) != 0
                || std::os::unix::process::parent_id() != parent
            {
                return Err(std::io::Error::other("Процесс студии завершился."));
            }
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let reader = BufReader::new(child.stdout.take().unwrap());
    state.pid = Some(child.id());
    state.model = Some(model_id.clone());
    *worker = Some(Worker {
        child,
        reader,
        model: model_id,
    });
    drop(state);
    if !read(app, db, job, worker.as_mut().unwrap())?
        .get("ready")
        .flag()
    {
        return Err("Не удалось инициализировать модель.".into());
    }
    Ok(())
}

fn generate(
    app: &App,
    db: &Db,
    job: &str,
    worker: &mut Option<Worker>,
    config: &J,
    path: &Path,
) -> Result<J, String> {
    ready(app, db, job, worker, config)?;
    let key = config.str("audio_key");
    let reference = app.data.join("cache").join(format!("{key}.wav"));
    if !reference.exists() {
        stage(db, job, "converting")?;
        let temp = Scratch::new(&app.data.join("cache"))?;
        let clip = temp.0.join("clip.wav");
        let source = app.data.join("references").join(config.str("source_id"));
        let start = config.get("clip_start").num();
        let length = config.get("clip_end").num() - start;
        app.audio_job(
            job,
            "convert",
            &[&source, &clip],
            &[start.to_string(), length.to_string()],
            None,
        )?;
        fs::rename(clip, &reference).map_err(|e| e.to_string())?;
    }
    running(app, db, job)?;
    let mut request = J::parse(config.encoded().as_bytes())?;
    request.set("reference", reference.to_string_lossy().as_ref());
    request.set("output", path.to_string_lossy().as_ref());
    let mut event = infer(app, db, job, worker.as_mut().unwrap(), &request)?;
    if event.get("sample_rate").int() != 24000 {
        let converted = path.with_extension("converted.wav");
        app.audio_job(job, "convert", &[path, &converted], &["0".into()], None)?;
        fs::rename(converted, path).map_err(|e| e.to_string())?;
        event.set("sample_rate", 24000);
    }
    event.set(
        "rtf",
        event.get("elapsed").num() / event.get("duration").num(),
    );
    Ok(event)
}

fn infer(app: &App, db: &Db, job: &str, worker: &mut Worker, request: &J) -> Result<J, String> {
    let pipe = worker.child.stdin.as_mut().unwrap();
    writeln!(pipe, "{}", request.encoded()).map_err(|e| e.to_string())?;
    loop {
        let event = read(app, db, job, worker)?;
        if event.get("done").flag() {
            return Ok(event);
        }
        stage(db, job, &event.str("stage"))?;
    }
}

fn transform(
    app: &App,
    db: &Db,
    job: &str,
    worker: &mut Option<Worker>,
    options: &J,
    paths: (&Path, &Path),
) -> Result<J, String> {
    ready(
        app,
        db,
        job,
        worker,
        &obj!("model":"rvc","params":options.get("params")),
    )?;
    {
        let mut state = app.state.lock().unwrap();
        running(app, db, job)?;
        state.rvc_model = Some(options.str("model_id"));
    }
    infer(
        app,
        db,
        job,
        worker.as_mut().unwrap(),
        &obj!(
            "rvc":options.clone(),"input":paths.0.to_string_lossy().as_ref(),"output":paths.1.to_string_lossy().as_ref(),
        ),
    )
}

fn link_audio(source: &Path, target: &Path) -> Result<(), String> {
    fs::hard_link(source, target)
        .or_else(|_| fs::copy(source, target).map(|_| ()))
        .map_err(|e| e.to_string())
}

fn prepare_source(
    app: &App,
    db: &Db,
    job: &str,
    temp: &Path,
    sources: &mut HashMap<String, (PathBuf, J)>,
    source: &J,
) -> Result<(PathBuf, J), String> {
    let raw = PathBuf::from(source.str("path"));
    if source.str("kind") == "result" {
        return Ok((raw, source.get("info")));
    }
    let key = source.encoded();
    if let Some(item) = sources.get(&key) {
        return Ok(item.clone());
    }
    stage(db, job, "converting")?;
    let target = temp.join(format!("input-{}.wav", sources.len()));
    let start = source.get("start").num();
    let end = source.get("end").num();
    let mut extra = vec![start.to_string()];
    if end > start {
        extra.push((end - start).to_string());
    }
    app.audio_job(job, "source", &[&raw, &target], &extra, None)?;
    let info = app.audio_job(job, "inspect", &[&target], &[], None)?;
    if info.get("duration").num() < 0.20 {
        return Err("Исходный фрагмент слишком короткий для RVC.".into());
    }
    sources.insert(key, (target.clone(), info.clone()));
    Ok((target, info))
}

fn fill_seed(config: &J) {
    let mut params = config.get("params");
    if params.is_object() && params.get("seed").is_null() {
        params.set("seed", u32::from_ne_bytes(random()) as i64);
    }
}

fn save_result(
    db: &Db,
    job: &str,
    index: usize,
    result: &str,
    config: &J,
    info: &J,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO results VALUES(?,?,?,?,?,?,0,NULL)",
        &[
            result.into(),
            job.into(),
            index.into(),
            config.encoded().into(),
            info.encoded().into(),
            now().into(),
        ],
    )?;
    Ok(())
}

fn run(app: &App, db: &Db, row: &J, worker: &mut Option<Worker>) -> Result<(), String> {
    let job = row.str("id");
    let root = app.data.join("audio");
    let payload = J::parse(row.str("request").as_bytes())?;
    let temp = Scratch::new(&root)?;
    let mut parts = J::array();
    let mut sources = HashMap::new();
    let mut synthesized = HashMap::new();
    let items = payload.get("items").items();
    // Complete TTS first in mixed jobs. The resident Qwen process is dropped
    // before RVC starts regardless of the number of takes.
    if items
        .iter()
        .any(|config| config.has("rvc") && !config.has("reuse"))
    {
        for (index, config) in items.iter().enumerate() {
            if config.has("source") || config.has("reuse") {
                continue;
            }
            running(app, db, &job)?;
            fill_seed(config);
            let path = temp.0.join(format!("tts-{index}.wav"));
            let info = generate(app, db, &job, worker, config, &path)?;
            synthesized.insert(index, (path, info));
        }
    }
    for (index, mut config) in items.into_iter().enumerate() {
        running(app, db, &job)?;
        let mut result_id = config.str("reuse");
        if result_id.is_empty() {
            result_id = format!("{job}-{:03}", index + 1);
            let target = temp.0.join("generated.wav");
            let options = config.get("rvc");
            let previous = if config.has("source") {
                Some(prepare_source(
                    app,
                    db,
                    &job,
                    &temp.0,
                    &mut sources,
                    &config.get("source"),
                )?)
            } else {
                synthesized.remove(&index)
            };
            let info = if let Some((original, original_info)) = previous {
                if options.is_null() {
                    link_audio(&original, &target)?;
                    original_info
                } else {
                    let result = transform(app, db, &job, worker, &options, (&original, &target));
                    let mut converted = match result {
                        Ok(info) => info,
                        Err(error) => {
                            // Make the completed TTS take usable even if conversion failed.
                            if !config.has("source") && error != CANCELLED {
                                let _guard = app.state.lock().unwrap();
                                running(app, db, &job)?;
                                link_audio(&original, &root.join(format!("{result_id}.wav")))?;
                                config.set("rvc", J::null());
                                let mut info = original_info;
                                info.set("rvc_error", error.as_str());
                                save_result(db, &job, index, &result_id, &config, &info)?;
                            }
                            return Err(error);
                        }
                    };
                    let _guard = app.state.lock().unwrap();
                    running(app, db, &job)?;
                    link_audio(&original, &root.join(format!("{result_id}-source.wav")))?;
                    converted.set("original", original_info);
                    converted
                }
            } else {
                fill_seed(&config);
                generate(app, db, &job, worker, &config, &target)?
            };
            let _guard = app.state.lock().unwrap();
            running(app, db, &job)?;
            fs::rename(&target, root.join(format!("{result_id}.wav")))
                .map_err(|e| e.to_string())?;
            save_result(db, &job, index, &result_id, &config, &info)?;
        }
        db.execute(
            "UPDATE jobs SET completed=? WHERE id=? AND status='running'",
            &[(index + 1).into(), job.as_str().into()],
        )?;
        if row.str("kind") == "script" {
            parts.push(J::from(vec![
                config,
                root.join(format!("{result_id}.wav"))
                    .to_string_lossy()
                    .as_ref()
                    .into(),
                result_id.into(),
            ]));
        }
    }
    let mix = if payload.get("mix").flag() {
        running(app, db, &job)?;
        stage(db, &job, "mixing")?;
        let temp_path = temp.0.join("mix.wav");
        let value = app.audio_job(
            &job,
            "mix",
            &[&temp_path],
            &[],
            Some(obj!("parts": parts,
                         "normalize": payload.get("normalize"), "fps": payload.get("fps"))),
        )?;
        let _guard = app.state.lock().unwrap();
        running(app, db, &job)?;
        fs::rename(temp_path, root.join(format!("{job}-mix.wav"))).map_err(|e| e.to_string())?;
        value.encoded().into()
    } else {
        J::null()
    };
    db.execute(
        "UPDATE jobs SET status='done',stage=NULL,ended=?,mix=? WHERE id=? AND status='running'",
        &[now().into(), mix, job.into()],
    )?;
    Ok(())
}

pub fn work(app: &App) {
    let db = app.db().expect("SQLite");
    let mut worker = None;
    let mut idle = Instant::now();
    loop {
        let mut state = app.state.lock().unwrap();
        if app.closing.load(Ordering::Relaxed) {
            break;
        }
        if state.unload || (worker.is_some() && idle.elapsed() >= app.idle) {
            drop(state);
            unload(app, &mut worker);
            continue;
        }
        let row = db.one(
            "SELECT * FROM jobs WHERE status='queued' ORDER BY created,id LIMIT 1",
            &[],
        );
        let Ok(Some(row)) = row else {
            let _unused = app
                .wake
                .wait_timeout(state, Duration::from_millis(600))
                .unwrap();
            continue;
        };
        let job = row.str("id");
        match db.execute(
            "UPDATE jobs SET status='running',started=? WHERE id=? AND status='queued'",
            &[now().into(), job.as_str().into()],
        ) {
            Ok(1) => state.active = Some(job.clone()),
            _ => continue,
        }
        drop(state);
        if let Err(error) = run(app, &db, &row, &mut worker) {
            let cancelled = error == CANCELLED || app.closing.load(Ordering::Relaxed);
            if !cancelled {
                eprintln!("Задание {job}: {error}");
            }
            let _ = db.execute("UPDATE jobs SET status=?,stage=NULL,ended=?,error=? WHERE id=? AND status='running'",
                               &[if cancelled { "cancelled" } else { "failed" }.into(),now().into(),error.into(),job.into()]);
            unload(app, &mut worker);
        }
        app.state.lock().unwrap().active = None;
        idle = Instant::now();
    }
    unload(app, &mut worker);
}
