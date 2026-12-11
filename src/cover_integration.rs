#[test]
#[ignore = "Requires local Hybrid Demucs weights, RVC/Mita, and a song in VOICE_TEST_SONG"]
fn real_cover_pipeline() {
    let data = std::env::var_os("VOICE_TEST_DATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("voice-cover-test-{}", id())));
    for folder in ["audio", "cache", "logs"] {
        fs::create_dir_all(data.join(folder)).unwrap();
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).to_owned();
    let python = crate::rvc::local().join(".qwen/bin/python");
    let harness = Integration(App {
        root,
        data: data.clone(),
        python,
        models_json: "[]".into(),
        state: Mutex::default(),
        wake: Condvar::new(),
        port: 8765,
        idle: Duration::from_secs(600),
        closing: AtomicBool::new(false),
    });
    let app = &harness.0;
    app.db().unwrap().initialize().unwrap();
    assert!(json(app, "GET", "/api/cover/status", J::null(), &[]).get("available").flag());
    json(app, "GET", "/api/rvc/models", J::null(), &[]);
    let upload = |name: &str, bytes: &[u8]| {
        let (status, data) = call(app, "POST", "/api/rvc/inputs", bytes,
            &[("Content-Type", "application/octet-stream")], &[("name", name)]);
        assert_eq!(status, 201, "{}", String::from_utf8_lossy(&data));
        J::parse(&data).unwrap().str("id")
    };
    let path = std::path::PathBuf::from(std::env::var_os("VOICE_TEST_SONG").expect("VOICE_TEST_SONG"));
    let song = upload(path.file_name().unwrap().to_string_lossy().as_ref(), &fs::read(&path).unwrap());
    let submit = |pitch| obj!("mode":"song","song_id":song.as_str(),"rvc":obj!("model_id":"mita",
             "params":obj!("threads":4,"f0method":"rmvpe","f0up_key":pitch)),"mix":obj!("vocal_db":0,"instrumental_db":0));
    let cancelled = json(app, "POST", "/api/cover", submit(0), &[]).str("id");
    json(app, "POST", &format!("/api/jobs/{cancelled}/cancel"), J::null(), &[]);
    assert!(get_results(app, &cancelled).is_empty());
    std::thread::scope(|scope| {
        scope.spawn(|| queue::work(app));
        let outcome = std::panic::catch_unwind(|| {
            let active = json(app, "POST", "/api/cover", submit(0), &[]).str("id");
            let started = Instant::now();
            loop {
                let job = json(app, "GET", &format!("/api/jobs/{active}"), J::null(), &[]);
                if job.str("stage") == "cover_separating" && app.state.lock().unwrap().audio_pid.is_some() {
                    break;
                }
                assert!(started.elapsed() < Duration::from_secs(10), "{}", job.encoded());
                std::thread::sleep(Duration::from_millis(20));
            }
            json(app, "POST", &format!("/api/jobs/{active}/cancel"), J::null(), &[]);
            assert!(get_results(app, &active).is_empty());
            let job = json(app, "POST", "/api/cover", submit(0), &[]).str("id");
            eprintln!("Cover job {job}");
            assert_eq!(wait(app, &job).get("completed").int(), 3);
            let result = get_results(app, &job).remove(0);
            let info = result.get("info");
            assert_eq!(info.get("channels").int(), 2);
            assert_eq!(info.get("sample_rate").int(), 44100);
            assert!((info.get("duration").num() - info.get("original").get("duration").num()).abs() < 0.001);
            assert!(info.get("cover").get("separation").get("elapsed").num() > 0.);
            let result_id = result.str("id");
            for track in ["mix", "song", "vocals", "instrumental", "converted"] {
                let (status, body) = call(app, "GET", &format!("/api/results/{result_id}/cover/{track}/wav"), &[], &[], &[]);
                assert_eq!(status, 200);
                assert!(body.starts_with(b"RIFF"));
            }
            let (status, body) = call(app, "GET", &format!("/api/results/{result_id}/cover/mix/mp3"), &[], &[], &[]);
            assert_eq!(status, 200);
            assert!(body.starts_with(b"ID3"));
            eprintln!("Cover result {result_id}: {}", info.encoded());

            let repeated = json(app, "POST", "/api/cover", submit(2), &[]).str("id");
            wait(app, &repeated);
            let variant = get_results(app, &repeated).remove(0);
            assert!(variant.get("info").get("cover").get("separation_cached").flag());
            assert_eq!(variant.get("config").get("rvc").get("params").get("f0up_key").int(), 2);

            let local = crate::rvc::local();
            let vocals = upload("voice.wav", &fs::read(local.join("test_0.5.wav")).unwrap());
            let backing = data.join("instrumental.wav");
            assert!(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "sine=frequency=220:duration=1"])
                .arg(&backing).status().unwrap().success());
            let instrumental = upload("instrumental.wav", &fs::read(backing).unwrap());
            let job = json(app, "POST", "/api/cover", obj!("mode":"stems","vocals_id":vocals,
                "instrumental_id":instrumental,"rvc":obj!("model_id":"mita")), &[]).str("id");
            wait(app,&job);
            let stems = get_results(app,&job).remove(0);
            assert!(stems.get("info").get("original").is_null());
            assert_eq!(stems.get("info").get("channels").int(),2);
        });
        app.closing.store(true, Ordering::Relaxed);
        queue::kill_worker(&app.state.lock().unwrap());
        app.wake.notify_all();
        if let Err(panic) = outcome {
            std::panic::resume_unwind(panic);
        }
    });
    assert_eq!(json(app, "GET", "/api/results", J::null(), &[]).items().len(), 3);
    eprintln!("Cover files: {}", data.display());
}
