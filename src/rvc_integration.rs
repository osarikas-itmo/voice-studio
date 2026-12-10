#[test]
#[ignore = "Requires the installed .rvc, local Mita model, Qwen weights, and reference OGG"]
fn real_rvc_pipeline() {
    let local = crate::rvc::local();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).to_owned();
    let python = local.join(".qwen/bin/python");
    let data = std::env::var("VOICE_TEST_DATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join(format!("voice-rvc-test-{}", id())));
    fs::create_dir_all(&data).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    for dir in ["audio", "references", "cache", "logs"] {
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
    let models = json(app, "GET", "/api/rvc/models", J::null(), &[]);
    assert!(models.get("available").flag());
    let mita = models.get("models").items().remove(0);
    assert_eq!(mita.str("id"), "mita");
    assert_eq!(mita.get("meta").get("sample_rate").int(), 40000);
    assert!(!mita.get("has_index").flag());
    let transfer = [("Content-Type", "application/octet-stream")];
    let bytes = fs::read(local.join("rvc-models/mita/mi-test.pth")).unwrap();
    let (status, model) = call(
        app,
        "POST",
        "/api/rvc/models/import",
        &bytes,
        &transfer,
        &[("name", "mita-copy.pth"), ("title", "Мита · импорт")],
    );
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&model));
    let imported = J::parse(&model).unwrap().str("id");
    assert!(!J::parse(&model).unwrap().get("has_index").flag());
    assert_eq!(
        call(
            app,
            "POST",
            "/api/rvc/models/import",
            b"not a checkpoint",
            &transfer,
            &[("name", "invalid.pth")]
        )
        .0,
        422
    );
    let status = Command::new(crate::rvc::python())
        .current_dir(&app.root)
        .env("OMP_NUM_THREADS", "1")
        .env("OPENBLAS_NUM_THREADS", "1")
        .args(["-m", "tests.rvc_artifacts", "--target"])
        .arg(&data)
        .arg("--weights")
        .arg(local.join("rvc-models/mita/mi-test.pth"))
        .status()
        .unwrap();
    assert!(status.success());
    let archive = fs::read(data.join("valid.zip")).unwrap();
    let (status, indexed) = call(
        app,
        "POST",
        "/api/rvc/models/import",
        &archive,
        &transfer,
        &[("name", "zip-model.zip")],
    );
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&indexed));
    let indexed = J::parse(&indexed).unwrap();
    assert!(indexed.get("has_index").flag());
    let indexed = indexed.str("id");
    let archive = fs::read(data.join("unsafe.zip")).unwrap();
    assert_eq!(
        call(
            app,
            "POST",
            "/api/rvc/models/import",
            &archive,
            &transfer,
            &[("name", "unsafe.zip")]
        )
        .0,
        422
    );
    let index = fs::read(data.join("flat.index")).unwrap();
    let (status, body) = call(
        app,
        "POST",
        &format!("/api/rvc/models/{indexed}/index"),
        &index,
        &transfer,
        &[("name", "replacement.index")],
    );
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&body));
    assert!(J::parse(&body).unwrap().get("has_index").flag());
    let load = |file: &Path, name: &str| {
        let bytes = fs::read(file).unwrap();
        let (status, body) = call(
            app,
            "POST",
            "/api/rvc/inputs",
            &bytes,
            &transfer,
            &[("name", name)],
        );
        assert_eq!(status, 201, "{}", String::from_utf8_lossy(&body));
        J::parse(&body).unwrap()
    };
    let clip = load(&local.join("test_0.5.wav"), "test_0.5.wav");
    let ogg = std::env::var_os("VOICE_TEST_OGG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(&std::env::var("HOME").unwrap()).join("Downloads/voice.ogg"));
    let ogg_bytes = fs::read(&ogg).unwrap();
    let voice = json(
        app,
        "POST",
        "/api/voices",
        obj!("name":"Тестовый голос"),
        &[],
    )
    .str("id");
    let (status, reference) = call(
        app,
        "POST",
        &format!("/api/voices/{voice}/references"),
        &ogg_bytes,
        &transfer,
        &[("name", "reference.ogg")],
    );
    assert_eq!(status, 201);
    let reference = J::parse(&reference).unwrap().str("id");
    json(
        app,
        "PATCH",
        &format!("/api/references/{reference}"),
        obj!("start":0.0,"end":7.0),
        &[],
    );
    let compressed_path = data.join("sample.mp3");
    app.audio(
        "mp3",
        &[&local.join("test_0.5.wav"), &compressed_path],
        &[],
        None,
    )
    .unwrap();
    let mp3 = load(&compressed_path, "sample.mp3");
    let opts = |model: &str, shift: i32| obj!("model_id":model,"params":obj!("f0up_key":shift,"index_rate":0.75));
    let tts = || {
        obj!("text":"Проверка голоса.","language":"Russian","model":"qwen-1.7b",
        "voice_id":voice.as_str(),"reference_id":reference.as_str(),"params":obj!("seed":42))
    };
    std::thread::scope(|scope| {
        scope.spawn(|| queue::work(app));
        let result = std::panic::catch_unwind(|| {
            let source = obj!("kind":"upload","id":clip.str("id"));
            let job = json(
                app,
                "POST",
                "/api/rvc/convert",
                obj!("source":source.clone(),"rvc":opts("mita",0)),
                &[],
            )
            .str("id");
            wait(app, &job);
            let audio = get_results(app, &job).remove(0);
            let id = audio.str("id");
            let info = audio.get("info");
            assert_eq!(info.get("sample_rate").int(), 40000);
            assert!(info.get("duration").num() > 7.);
            assert_eq!(
                audio
                    .get("config")
                    .get("rvc")
                    .get("params")
                    .get("index_rate")
                    .num(),
                0.
            );
            eprintln!("Mita WAV: {}", info.encoded());
            for format in ["wav", "mp3"] {
                for track in ["audio", "original"] {
                    let (status, bytes) = call(
                        app,
                        "GET",
                        &format!("/api/results/{id}/{track}/{format}"),
                        &[],
                        &[],
                        &[],
                    );
                    assert_eq!(status, 200);
                    assert!(bytes.len() > 1000);
                }
            }
            let mut combined = tts();
            combined.set("rvc", opts("mita", 0));
            let mixed = json(app, "POST", "/api/tts", combined, &[]).str("id");
            wait(app, &mixed);
            let mixed_result = get_results(app, &mixed).remove(0);
            let mixed_id = mixed_result.str("id");
            assert_eq!(
                mixed_result
                    .get("info")
                    .get("original")
                    .get("sample_rate")
                    .int(),
                24000
            );
            assert_eq!(mixed_result.get("info").get("sample_rate").int(), 40000);
            let rpt = json(
                app,
                "POST",
                &format!("/api/results/{mixed_id}/rvc"),
                obj!("rvc":opts(&imported,2)),
                &[],
            )
            .str("id");
            wait(app, &rpt);
            let rerun = get_results(app, &rpt).remove(0);
            assert_eq!(rerun.get("config").get("source").str("id"), mixed_id);
            assert_eq!(rerun.get("config").get("rvc").str("model_id"), imported);
            let (before, _) = call(
                app,
                "GET",
                &format!("/api/results/{mixed_id}/original/wav"),
                &[],
                &[],
                &[],
            );
            assert_eq!(before, 200);
            assert_eq!(
                fs::read(data.join("audio").join(format!("{mixed_id}-source.wav"))).unwrap(),
                fs::read(
                    data.join("audio")
                        .join(format!("{}-source.wav", rerun.str("id")))
                )
                .unwrap()
            );
            let indexed_job = json(
                app,
                "POST",
                "/api/rvc/convert",
                obj!("source":obj!("kind":"result","id":mixed_id.as_str(),
                "track":"original"),"rvc":opts(&indexed,0)),
                &[],
            )
            .str("id");
            wait(app, &indexed_job);
            let indexed_output = get_results(app, &indexed_job).remove(0);
            assert_eq!(
                indexed_output
                    .get("config")
                    .get("rvc")
                    .get("params")
                    .get("index_rate")
                    .num(),
                0.75
            );
            let experiment=json(app,"POST","/api/rvc/experiments",obj!("source":obj!("kind":"upload","id":mp3.str("id")),
                "rvc":opts(&imported,0),"ranges":vec![obj!("parameter":"f0up_key","start":0,"end":2,"step":2)]),&[]).str("id");
            wait(app, &experiment);
            let variants = get_results(app, &experiment);
            assert_eq!(variants.len(), 2);
            assert_ne!(
                fs::read(data.join("audio").join(variants[0].str("id") + ".wav")).unwrap(),
                fs::read(data.join("audio").join(variants[1].str("id") + ".wav")).unwrap()
            );
            assert!(variants[1].get("info").get("cache_hit").flag());
            eprintln!("Mita warm series: {}", variants[1].get("info").encoded());
            let mut line_a = tts();
            line_a.set("id", "a");
            line_a.set("result_id", mixed_id.as_str());
            line_a.set("pause_ms", 300);
            line_a.set("reconvert", true);
            let mut line_b = tts();
            line_b.set("id", "b");
            line_b.set("result_id", mixed_id.as_str());
            line_b.set("rvc", J::null());
            line_b.set("pause_ms", 100);
            let project = json(
                app,
                "POST",
                "/api/projects",
                obj!("title":"Сцена RVC","lines":vec![line_a.clone(),line_b.clone()],
                  "settings":obj!("rvc":opts("mita",0))),
                &[],
            )
            .str("id");
            let scene = json(
                app,
                "POST",
                "/api/scripts",
                obj!("title":"Сцена RVC","project_id":project,"rvc":opts("mita",1),
                       "lines":vec![line_a,line_b]),
                &[],
            )
            .str("id");
            let scene_job = wait(app, &scene);
            let timings = scene_job.get("mix").get("lines").items();
            assert_eq!(timings.len(), 2);
            let output = get_results(app, &scene);
            assert_eq!(output[0].get("info").get("sample_rate").int(), 40000);
            assert_eq!(output[1].get("info").get("sample_rate").int(), 24000);
            assert!(
                (timings[1].get("start").num() - output[0].get("info").get("duration").num() - 0.3)
                    .abs()
                    < 0.00005
            );
            let cancellable = json(
                app,
                "POST",
                "/api/rvc/convert",
                obj!("source":source,"rvc":opts("mita",3)),
                &[],
            )
            .str("id");
            let begin = Instant::now();
            loop {
                let item = json(
                    app,
                    "GET",
                    &format!("/api/jobs/{cancellable}"),
                    J::null(),
                    &[],
                );
                if item.str("stage") == "rvc_converting" {
                    break;
                }
                assert!(
                    begin.elapsed() < Duration::from_secs(25),
                    "{}",
                    item.encoded()
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            json(
                app,
                "POST",
                &format!("/api/jobs/{cancellable}/cancel"),
                J::null(),
                &[],
            );
            let plain = tts();
            let plain_job = json(app, "POST", "/api/tts", plain, &[]).str("id");
            wait(app, &plain_job);
            assert!(!get_results(app, &plain_job)[0].get("info").has("original"));
            assert_eq!(app.state.lock().unwrap().rvc_model, None);
            json(app, "POST", "/api/models/unload", J::null(), &[]);
            let start = Instant::now();
            while app.state.lock().unwrap().pid.is_some() {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(60));
            }
        });
        app.closing.store(true, Ordering::Relaxed);
        queue::kill_worker(&app.state.lock().unwrap());
        app.wake.notify_all();
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    });
    let restarted = App {
        root: app.root.clone(),
        data: app.data.clone(),
        python: app.python.clone(),
        models_json: app.models_json.clone(),
        state: Mutex::default(),
        wake: Condvar::new(),
        port: app.port,
        idle: app.idle,
        closing: AtomicBool::new(false),
    };
    restarted.db().unwrap().initialize().unwrap();
    let history = json(&restarted, "GET", "/api/results", J::null(), &[]).items();
    assert!(
        history
            .iter()
            .any(|entry| entry.str("kind") == "tts" && entry.get("info").has("original"))
    );
    assert_eq!(
        json(&restarted, "GET", "/api/rvc/models", J::null(), &[])
            .get("models")
            .items()
            .len(),
        3
    );
    assert_eq!(
        json(&restarted, "GET", "/api/projects", J::null(), &[]).items()[0]
            .get("settings")
            .get("rvc")
            .str("model_id"),
        "mita"
    );
    assert_eq!(restarted.state.lock().unwrap().pid, None);
    eprintln!("Проверочная база: {}", data.display());
}
