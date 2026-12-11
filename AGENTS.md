# Voice Studio

- Локальное настольное приложение для CachyOS и Arch Linux. Rust управляет очередью, SQLite и REST. Qt WebEngine открывает отдельное окно. Фронтенд состоит из браузерных ES-модулей и CSS. Для сборки достаточно системных библиотек и Cargo, зависимости crates.io отсутствуют.
- При установке на новый ноутбук начни с [INSTALL.md](INSTALL.md). Веса и отдельные Python-окружения лежат в `~/local-tts`. Базовый путь меняется через `VOICE_STUDIO_MODELS`; путь к Python для служебных команд через `VOICE_STUDIO_PYTHON`.
- Рабочий запуск — `./run`. Режим REST — `./run --server`. Сборка — `cargo build --release --offline`. Сетевой адрес по умолчанию — `127.0.0.1:8765`.
- Сначала проверь `cargo clippy --offline --all-targets -- -D warnings`. Локальные интеграционные тесты `real_local_production_loop` и `real_rvc_pipeline` помечены `#[ignore]` из-за требований к моделям и аудио. Передай свой OGG через `VOICE_TEST_OGG` и отдельную временную папку через `VOICE_TEST_DATA`.
- Приватные файлы живут в `data/`. Береги SQLite, оригиналы, историю и существующие окружения. Для тестов используй отдельные данные. Для публикации проверяй список файлов Git и исключай аудио, веса, базу, кэш и результаты.
- Одновременно резидентен один тяжёлый воркер. При переключении TTS и RVC освобождай старый процесс первым. Сохраняй безопасную загрузку RVC через `weights_only`. Разрешение `Dictionary` действует только вокруг локального HuBERT.
- AI-кавер работает как один job `cover`. Hybrid Demucs завершается до запуска RVC. Веса устанавливаются отдельно через `./install-cover`. Для интеграционного теста передай `VOICE_TEST_SONG`.

| Задача | Куда смотреть |
|---|---|
| Окно и точка входа | `src/main.rs`, `src/desktop.cpp`, `run` |
| REST, SSE, схема данных | `src/api.rs`, `src/http.c`, `src/schema.sql`, [API.md](API.md) |
| Очередь и отмена | `src/queue.rs` |
| TTS и параметризация | `studio/catalog.py`, `studio/worker.py`, `studio/adapters/` |
| RVC и импорт | `src/rvc.rs`, `src/rvc_api.rs`, `studio/rvc.py`, `studio/rvc_index.py` |
| AI-кавер | `studio/cover.py`, `src/queue.rs` (`run_cover`), `src/api.rs` (`enqueue_cover`), `install-cover` |
| FFmpeg и тайминги | `studio/audio.py` |
| Интерфейс и общий плеер | `web/app.js`, `web/rvc.js`, `web/player.js`, `web/style.css` |
