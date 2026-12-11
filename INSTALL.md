# Установка на CachyOS

## 1. Системные зависимости

Открой терминал в каталоге проекта. На CachyOS или Arch установи недостающие пакеты через `pacman`. Для установки системных пакетов нужны права администратора.

```sh
sudo pacman -S --needed rust gcc binutils pkgconf qt6-webengine libmicrohttpd json-c sqlite ffmpeg uv
```

Команда сборки работает офлайн. Первый запуск модели требует заранее подготовленных весов и Python-окружения. Установочные команды ниже задают отдельные виртуальные окружения и работают в Fish и Bash.

## 2. Qwen — минимальная рабочая установка

Если `~/local-tts/.qwen` уже настроено, пропусти установку пакетов. Иначе создай окружение Python 3.12:

```sh
mkdir -p ~/local-tts
uv venv --python 3.12 ~/local-tts/.qwen
uv pip install --python ~/local-tts/.qwen/bin/python --index-url https://download.pytorch.org/whl/cpu torch torchaudio
uv pip install --python ~/local-tts/.qwen/bin/python 'qwen-tts==0.1.1'
```

Загрузи одну модель в стандартный кэш Hugging Face. Для первого прогона на CPU достаточно 0.6B:

```sh
~/local-tts/.qwen/bin/hf download Qwen/Qwen3-TTS-12Hz-0.6B-Base
```

Вариант 1.7B можно добавить позже. На исходном ThinkBook его процесс достигал около 11 ГиБ RSS:

```sh
~/local-tts/.qwen/bin/hf download Qwen/Qwen3-TTS-12Hz-1.7B-Base
```

Веса обнаруживаются в локальном HF-кэше. Стандартный путь — `~/.cache/huggingface/hub`. Существующие загрузки можно использовать повторно. [Документация Qwen3-TTS](https://github.com/QwenLM/Qwen3-TTS)

## 3. RVC — по желанию

Если `~/local-tts/.rvc` уже работает и содержит HuBERT и RMVPE, используй это окружение. На новом компьютере ориентируйся на Python 3.10, CPU-сборку PyTorch и версии, проверенные в студии. pip 24.0 нужен для метаданных OmegaConf 2.0.6, setuptools 80.9.0 предоставляет `pkg_resources` для pyworld.

```sh
uv venv --seed --python 3.10 ~/local-tts/.rvc
~/local-tts/.rvc/bin/python -m pip install 'pip==24.0' 'setuptools==80.9.0'
~/local-tts/.rvc/bin/python -m pip install --index-url https://download.pytorch.org/whl/cpu 'torch==2.5.1' 'torchaudio==2.5.1'
~/local-tts/.rvc/bin/python -m pip install 'rvc-python==0.1.5'
```

Для созданного через uv окружения стандартный путь к локальным вспомогательным весам показан ниже. Скачай только отсутствующие файлы.

```sh
~/local-tts/.qwen/bin/hf download Daswer123/RVC_Base hubert_base.pt rmvpe.pt --local-dir ~/local-tts/.rvc/lib/python3.10/site-packages/rvc_python/base_model
```

Открой **Модели → Голосовые модели RVC** и импортируй лицензированный или свой файл голосовой модели `.pth` либо ZIP. Целевой голос требуется отдельно. Мита регистрируется автоматически только при наличии прежнего локального файла `~/local-tts/rvc-models/mita/mi-test.pth`. [rvc-python 0.1.5](https://github.com/daswer123/rvc-python/releases/tag/0.1.5) · [Базовые файлы RVC](https://huggingface.co/Daswer123/RVC_Base)

Chatterbox Multilingual и XTTS v2 опциональны. Студия подхватывает существующие окружения `~/local-tts/.venv` и `~/local-tts/.xtts` с их весами. Для обычного Qwen и для RVC они не нужны.

Для разделения песен на вокал и инструментал выполни `./install-cover` один раз. Скрипт проверяет веса и помещает их в `~/local-tts/cover-models/hdemucs_high_trained.pt`. Рабочий режим с готовыми дорожками требует только RVC.

## 4. Запуск

В каталоге клонированного или распакованного проекта:

```sh
./run
```

Чтобы добавить **Voice Studio** в меню приложений:

```sh
./install-launcher
```

Для первого теста создай профиль в **Голосах**, загрузи собственную речь и озвучь короткую фразу в Qwen. Для теста RVC выбери свою конверсионную модель и файл на странице **Преобразование голоса**. Рабочие данные формируются в локальной папке `data/`.

Если установку выполняет Codex в ограниченной песочнице, сборку можно проверить командой `cargo build --release --offline`. Первое открытие окна и локального порта проверь обычным терминалом. Подробности работы — в [README.md](README.md), структура проекта для Codex — в [AGENTS.md](AGENTS.md).
