mod api;
mod db;
mod json;
mod queue;
mod rvc;

use db::Db;
use json::{J, obj};
use std::ffi::{CString, c_char, c_int, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Condvar, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub static APP: OnceLock<App> = OnceLock::new();
static SHUTDOWN: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn studio_http_start(fd: c_int) -> *mut c_void;
    fn studio_http_stop(server: *mut c_void);
    fn studio_window(url: *const c_char, storage: *const c_char, icon: *const c_char) -> c_int;
    fn flock(fd: c_int, operation: c_int) -> c_int;
    fn signal(sig: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn umask(mask: u32) -> u32;
}

extern "C" fn shutdown(_: c_int) {
    SHUTDOWN.store(true, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
extern "C" fn studio_desktop_should_quit() -> c_int {
    i32::from(SHUTDOWN.load(Ordering::Relaxed))
}

#[derive(Default)]
pub struct WorkerState {
    pub active: Option<String>,
    pub model: Option<String>,
    pub rvc_model: Option<String>,
    pub pid: Option<u32>,
    pub audio_pid: Option<u32>,
    pub unload: bool,
}

pub struct App {
    pub root: PathBuf,
    pub data: PathBuf,
    pub python: PathBuf,
    pub models_json: String,
    pub state: Mutex<WorkerState>,
    pub wake: Condvar,
    pub port: u16,
    pub idle: Duration,
    pub closing: AtomicBool,
}

impl App {
    pub fn db(&self) -> Result<Db, String> {
        Db::open(&self.data.join("studio.sqlite3"))
    }

    pub fn models(&self) -> Result<Vec<J>, String> {
        Ok(J::parse(self.models_json.as_bytes())?.items())
    }

    pub fn snapshot(&self) -> Result<J, String> {
        let jobs = self.db()?.query("SELECT id,kind,title,status,stage,completed,total,created,started,ended,error,             mix IS NOT NULL AS has_mix FROM jobs ORDER BY (status='running') DESC,(status='queued') DESC,created DESC LIMIT 100", &[])?;
        let state = self.state.lock().unwrap();
        Ok(
            obj!("jobs": jobs, "worker": obj!("model": state.model.as_deref().map(J::from).unwrap_or_else(J::null), "rvc_model":state.rvc_model.as_deref().map(J::from).unwrap_or_else(J::null))),
        )
    }

    pub fn audio(
        &self,
        action: &str,
        paths: &[&Path],
        extra: &[String],
        stdin: Option<J>,
    ) -> Result<J, String> {
        self.audio_command(None, action, paths, extra, stdin)
    }

    pub fn audio_job(
        &self,
        job: &str,
        action: &str,
        paths: &[&Path],
        extra: &[String],
        stdin: Option<J>,
    ) -> Result<J, String> {
        self.audio_command(Some(job), action, paths, extra, stdin)
    }

    fn audio_command(
        &self,
        job: Option<&str>,
        action: &str,
        paths: &[&Path],
        extra: &[String],
        stdin: Option<J>,
    ) -> Result<J, String> {
        let mut command = Command::new(&self.python);
        command
            .current_dir(&self.root)
            .args(["-m", "studio.audio", action])
            .args(paths)
            .args(extra)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if stdin.is_some() {
            command.stdin(Stdio::piped());
        }
        let mut child = if let Some(job) = job {
            let mut state = self.state.lock().unwrap();
            let running = self
                .db()?
                .one("SELECT status FROM jobs WHERE id=?", &[job.into()])?
                .is_some_and(|row| row.str("status") == "running");
            if self.closing.load(Ordering::Relaxed) || !running {
                return Err(queue::CANCELLED.into());
            }
            command.process_group(0);
            let child = command.spawn().map_err(|e| e.to_string())?;
            state.audio_pid = Some(child.id());
            child
        } else {
            command.spawn().map_err(|e| e.to_string())?
        };
        let written = if let Some(data) = stdin {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(data.encoded().as_bytes())
        } else {
            Ok(())
        };
        let output = child.wait_with_output();
        if let Some(job) = job {
            self.state.lock().unwrap().audio_pid = None;
            let running = self
                .db()?
                .one("SELECT status FROM jobs WHERE id=?", &[job.into()])?
                .is_some_and(|row| row.str("status") == "running");
            if self.closing.load(Ordering::Relaxed) || !running {
                return Err(queue::CANCELLED.into());
            }
        }
        written.map_err(|e| e.to_string())?;
        let output = output.map_err(|e| e.to_string())?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr);
            return Err(if detail.trim().is_empty() {
                format!("Процесс обработки аудио завершился ({}).", output.status)
            } else {
                detail.trim().to_owned()
            });
        }
        J::parse(&output.stdout)
    }
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

fn cover_weights() -> PathBuf {
    rvc::local().join("cover-models/hdemucs_high_trained.pt")
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut random = [0; N];
    File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut random))
        .expect("/dev/urandom");
    random
}

pub fn id() -> String {
    random::<16>()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn model_public(model: &J) -> J {
    let mut result = J::object();
    for key in [
        "id",
        "name",
        "available",
        "license",
        "link",
        "languages",
        "parameters",
        "description",
        "disk_bytes",
        "similarity",
    ] {
        result.set(key, model.get(key));
    }
    result
}

fn start() -> Result<(), String> {
    unsafe {
        umask(0o077);
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let data = std::env::var_os("VOICE_STUDIO_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("data"));
    for subdir in ["references", "audio", "cache", "logs"] {
        fs::create_dir_all(data.join(subdir)).map_err(|e| e.to_string())?;
    }
    let data = data.canonicalize().map_err(|e| e.to_string())?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("studio.lock"))
        .map_err(|e| e.to_string())?;
    if unsafe { flock(lock.as_raw_fd(), 2 | 4) } != 0 {
        return Err("Студия уже использует этот каталог данных.".into());
    }
    let local = std::env::var_os("VOICE_STUDIO_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("local-tts")
        });
    let python = std::env::var_os("VOICE_STUDIO_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| local.join(".qwen/bin/python"));
    let catalog = Command::new(&python)
        .current_dir(&root)
        .args(["-m", "studio.catalog"])
        .output()
        .map_err(|e| format!("{}: {e}", python.display()))?;
    if !catalog.status.success() {
        return Err(String::from_utf8_lossy(&catalog.stderr).into_owned());
    }
    let models_json = String::from_utf8(catalog.stdout).map_err(|e| e.to_string())?;
    let port = std::env::var("VOICE_STUDIO_PORT")
        .unwrap_or_else(|_| "8765".into())
        .parse()
        .map_err(|_| "Некорректный порт.")?;
    let idle = Duration::from_secs(
        std::env::var("VOICE_STUDIO_IDLE_SECONDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(600),
    );
    let app = App {
        root,
        data,
        python,
        models_json,
        port,
        idle,
        state: Mutex::default(),
        wake: Condvar::new(),
        closing: AtomicBool::new(false),
    };
    let db = app.db()?;
    db.initialize()?;
    rvc::register_local(&app, &db)?;
    db.execute(
        "UPDATE jobs SET status='failed',stage=NULL,ended=?,error=? WHERE status='running'",
        &[
            now().into(),
            "Студия завершилась во время работы. Готовые дубли сохранены.".into(),
        ],
    )?;
    let unix = std::env::var_os("VOICE_STUDIO_SOCKET").map(PathBuf::from);
    let listener = if let Some(path) = &unix {
        let socket = UnixListener::bind(path).map_err(|e| format!("{}: {e}", path.display()))?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        socket.into_raw_fd()
    } else {
        TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("127.0.0.1:{port}: {e}"))?
            .into_raw_fd()
    };
    APP.set(app).ok().unwrap();
    let app = APP.get().unwrap();
    let server = unsafe { studio_http_start(listener) };
    if server.is_null() {
        return Err("Не удалось запустить HTTP-сервер.".into());
    }
    unsafe {
        signal(2, shutdown);
        signal(15, shutdown);
    }
    let thread = std::thread::spawn(move || queue::work(app));
    if let Some(path) = &unix {
        println!("Voice Studio · {}", path.display());
    } else {
        println!("Voice Studio · http://127.0.0.1:{port}");
    }
    let headless = std::env::args().any(|arg| arg == "--server") || unix.is_some();
    if headless {
        while !SHUTDOWN.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(150));
        }
    } else {
        let url = CString::new(format!("http://127.0.0.1:{port}/")).unwrap();
        let storage =
            CString::new(app.data.join("desktop").as_os_str().as_encoded_bytes()).unwrap();
        let icon = CString::new(
            app.root
                .join("web/studio.svg")
                .as_os_str()
                .as_encoded_bytes(),
        )
        .unwrap();
        unsafe {
            studio_window(url.as_ptr(), storage.as_ptr(), icon.as_ptr());
        }
    }
    app.closing.store(true, Ordering::Relaxed);
    {
        let state = app.state.lock().unwrap();
        queue::kill_worker(&state);
        app.wake.notify_all();
    }
    unsafe {
        studio_http_stop(server);
    }
    thread.join().map_err(|_| "Очередь завершилась аварийно.")?;
    if let Some(path) = unix {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

fn main() {
    if let Err(error) = start() {
        eprintln!("Voice Studio: {error}");
        std::process::exit(1);
    }
}
