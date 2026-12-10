use crate::{
    App,
    db::{Db, decode},
    id,
    json::{J, obj},
    now,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static VALIDATING: Mutex<()> = Mutex::new(());

pub fn local() -> PathBuf {
    std::env::var_os("VOICE_STUDIO_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("local-tts")
        })
}

pub fn python() -> PathBuf {
    local().join(".rvc/bin/python")
}

pub fn helper(app: &App, command: &str, paths: &[&Path], extra: &[&str]) -> Result<J, String> {
    let output = Command::new(python())
        .current_dir(&app.root)
        .args(["-m", "studio.rvc", command])
        .args(paths)
        .args(extra)
        .envs([
            ("TORCH_FORCE_WEIGHTS_ONLY_LOAD", "1"),
            ("CUDA_VISIBLE_DEVICES", ""),
            ("OPENBLAS_NUM_THREADS", "1"),
            ("OMP_NUM_THREADS", "1"),
            ("PYTHONDONTWRITEBYTECODE", "1"),
            ("MKL_NUM_THREADS", "1"),
        ])
        .env_remove("TORCH_FORCE_NO_WEIGHTS_ONLY_LOAD")
        .output()
        .map_err(|error| format!("Окружение .rvc недоступно: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail.trim();
        return Err(if detail.is_empty() {
            format!("Проверка RVC завершилась с ошибкой ({}).", output.status)
        } else {
            detail.chars().take(3600).collect()
        });
    }
    J::parse(&output.stdout)
}

pub struct Staging(pub PathBuf);
impl Staging {
    pub fn new(base: &Path) -> Result<Self, std::io::Error> {
        fs::create_dir_all(base)?;
        let dir = base.join(format!(".stage-{}", id()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn add(
    app: &App,
    db: &Db,
    upload: &Path,
    name: &str,
    source: &str,
    kind: &str,
) -> Result<J, String> {
    let _guard = VALIDATING.lock().unwrap();
    let root = app.data.join("rvc-models");
    let staging = Staging::new(&root).map_err(|e| e.to_string())?;
    let weights = staging.0.join("model.pth");
    let index = staging.0.join("model.index");
    if kind == "zip" {
        helper(app, "unpack", &[upload, &weights, &index], &[])?;
    } else {
        fs::rename(upload, &weights).map_err(|e| e.to_string())?;
    }
    let has_index = index.is_file();
    let metadata = helper(
        app,
        "verify",
        &[&weights, if has_index { &index } else { Path::new("") }],
        &[],
    )?;
    let model_id = id();
    let target = root.join(&model_id);
    fs::rename(&staging.0, &target).map_err(|e| e.to_string())?;
    let weights = target.join("model.pth");
    let index = target.join("model.index");
    let result = db.execute("INSERT INTO rvc_models(id,name,source,weights,index_path,meta,created) VALUES(?,?,?,?,?,?,?)",
        &[model_id.as_str().into(),name.into(),source.into(),weights.to_string_lossy().as_ref().into(),
          if has_index { index.to_string_lossy().as_ref().into() } else { J::null() },metadata.encoded().into(), now().into()]);
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&target);
        return Err(error);
    }
    find(db, &model_id)?.ok_or("Модель не записана.".into())
}

pub fn add_index(app: &App, db: &Db, model: &J, upload: &Path) -> Result<J, String> {
    let _guard = VALIDATING.lock().unwrap();
    let model_id = model.str("id");
    helper(
        app,
        "index",
        &[upload],
        &[&model.get("meta").str("version")],
    )?;
    // Each revision has its own file so pending jobs keep the same index.
    let target = app
        .data
        .join("rvc-models")
        .join(format!("index-{}.index", id()));
    fs::rename(upload, &target).map_err(|e| e.to_string())?;
    if let Err(error) = db.execute(
        "UPDATE rvc_models SET index_path=? WHERE id=?",
        &[
            target.to_string_lossy().as_ref().into(),
            model_id.as_str().into(),
        ],
    ) {
        let _ = fs::remove_file(&target);
        return Err(error);
    }
    find(db, &model_id)?.ok_or("Модель не найдена.".into())
}

pub fn register_local(app: &App, db: &Db) -> Result<(), String> {
    let weights = local().join("rvc-models/mita/mi-test.pth");
    if !weights.is_file() || !python().is_file() {
        return Ok(());
    }
    let _guard = VALIDATING.lock().unwrap();
    if find(db, "mita")?.is_some() {
        return Ok(());
    }
    let metadata = match helper(app, "verify", &[&weights, Path::new("")], &[]) {
        Ok(meta) => meta,
        Err(error) => {
            obj!("error": error, "bytes": fs::metadata(&weights).map(|v| v.len() as i64).unwrap_or(0))
        }
    };
    db.execute("INSERT OR IGNORE INTO rvc_models(id,name,source,weights,index_path,meta,created) VALUES('mita',?,?,?,NULL,?,?)",
        &["Мита · MiSide (RU)".into(),"Установленная локальная модель MiSide".into(),
          weights.to_string_lossy().as_ref().into(),metadata.encoded().into(),now().into()])?;
    Ok(())
}

pub fn find(db: &Db, model: &str) -> Result<Option<J>, String> {
    db.one("SELECT * FROM rvc_models WHERE id=?", &[model.into()])?
        .map(|row| decode(row, &["meta"]))
        .transpose()
}

pub fn public(app: &App, mut model: J) -> J {
    let state = app.state.lock().unwrap();
    let meta = model.get("meta");
    let weights_valid = Path::new(&model.str("weights")).is_file();
    let index_valid = Path::new(&model.str("index_path")).is_file();
    model.set("compatible", weights_valid && !meta.has("error"));
    model.set("has_index", index_valid);
    model.set(
        "loaded",
        state.rvc_model.as_deref() == Some(model.str("id").as_str()),
    );
    model
}
