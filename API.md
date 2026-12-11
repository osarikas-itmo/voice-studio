# Локальный REST API

Базовый адрес `http://127.0.0.1:8765/api`. Для методов с объектами JSON передайте `Content-Type: application/json`. Ошибки возвращают `{"detail":"…"}`. Создание задания возвращает HTTP 202 и идентификатор. Файловые ответы поддерживают одиночный HTTP Range и флаг `download=1`.

## Основные маршруты

| Метод | Путь | Назначение |
|---|---|---|
| GET | `/health` | Доступность API |
| GET | `/models` | Модели, параметры, язык, доступность, лицензия и размер локальных весов |
| POST | `/models/unload` | Выгрузить резидентную модель во время простоя |
| GET / POST | `/voices` | Список профилей / создание с `name`, `notes` |
| PATCH / DELETE | `/voices/{voice}` | Изменение имени и заметок / удаление профиля |
| POST | `/voices/{voice}/references?name=voice.ogg` | Импорт байтов аудио с `Content-Type: application/octet-stream` |
| PATCH / DELETE | `/references/{ref}` | Обновление `name`, `start`, `end`, `transcript` / удаление записи из профиля |
| GET | `/references/{ref}/original` | Скачать исходный файл побайтно |
| GET | `/references/{ref}/audio?clip=1` | WAV для прослушивания. Без запроса `clip=1` возвращается полный трек |
| POST | `/estimate` | Оценка по предыдущим измерениям |
| POST | `/tts` | Синтез набора дублей |
| POST | `/experiments` | Декартово произведение диапазонов |
| POST | `/benchmarks` | Серия с отдельным типом для бенчмарков |
| GET / POST | `/projects` | Сохранённые сценарии / создание черновика |
| PUT / DELETE | `/projects/{id}` | Замена черновика / удаление сценария |
| GET | `/projects/{id}/jobs` | Рендеры сценария |
| POST | `/scripts` | Синтез реплик и сборка дорожки |
| GET | `/jobs` и `/jobs/{id}` | Очередь и детальное состояние |
| POST | `/jobs/{id}/cancel` | Отмена |
| GET | `/events` | SSE `snapshot` при изменении, `heartbeat` при простое |
| GET | `/results?job={id}&favorite=1&limit=100&offset=0` | История с необязательными фильтрами |
| PATCH | `/results/{id}` | `favorite` и оценка `rating` от 1 до 5 или `null` |
| GET | `/results/{id}/audio/wav`, `/results/{id}/audio/mp3` | Аудиофайл дубля |
| GET | `/jobs/{id}/audio/wav`, `/jobs/{id}/audio/mp3` | Сведённая дорожка сценария |
| GET | `/jobs/{id}/segments` | ZIP с отдельными репликами WAV и JSON |
| GET | `/jobs/{id}/timings` | Remotion JSON с таймингами |
| GET / POST | `/presets` | Список пресетов / запись `{name,config}` |
| DELETE | `/presets/{id}` | Удалить пресет |

## Синтез

В поле `model` используется идентификатор модели, например `qwen-1.7b`. Поддерживаемые языки и диапазоны доступны в `GET /models`. Поля `voice_id` и `reference_id` берутся из `GET /voices`. Отправьте `transcript` для разового переопределения транскрипции референса в ICL. Seed `null` получает случайное значение и сохраняется в результате.

```json
{
  "model": "qwen-1.7b",
  "text": "Первая реплика сценария.",
  "language": "Russian",
  "voice_id": "<идентификатор голоса>",
  "reference_id": "<идентификатор записи>",
  "params": {
    "mode": "x-vector",
    "temperature": 0.5,
    "top_p": 0.9,
    "top_k": 50,
    "threads": 4,
    "seed": 42
  },
  "takes": 2,
  "similarity": true
}
```

Для `POST /experiments` добавьте поле `"ranges": [{"parameter":"temperature","start":0.2,"end":0.8,"step":0.1}]`. Для CPU-бенчмарка передайте такой диапазон с `parameter: "threads"` и одинаковым seed. Значение `end` входит в ряд, если совпадает с одним из шагов.

Состояния задания: `queued`, `running`, `done`, `failed`, `cancelled`. При выполнении `completed/total` — количество подготовленных дублей или реплик. `elapsed` и `duration` результата измеряются в секундах. `similarity` — косинус Qwen или `null`.

## Сценарий и экспорт

`POST /projects` принимает `{"title":"…","lines":[],"settings":{"fps":30,"normalize":true}}`. Для начала работы передайте в `POST /scripts` поля `title`, `project_id` при наличии черновика, `fps`, `normalize` и массив `lines`. Каждая строка — объект настроек TTS с уникальным `id` и `pause_ms` после реплики. Поле `result_id` позволяет повторно использовать совместимый дубль. `regenerate:true` форсирует повтор. Для рендера одной реплики отправьте одноэлементный массив и `"mix":false`.

`GET /jobs/{id}/timings` возвращает общую длительность, FPS и список реплик. У элемента есть `start`, `end`, `duration`, `pauseAfter`, `startFrame`, `durationInFrames` и `result_id`. В Remotion с общей аудиодорожкой используйте WAV и располагайте визуальные фрагменты на `startFrame`. Если нужны отдельные аудиофайлы, возьмите соответствующие WAV из `/results/{result_id}/audio/wav`.

```sh
curl -sS http://127.0.0.1:8765/api/models
curl -sS -N http://127.0.0.1:8765/api/events
```

## Преобразование голоса RVC

| Метод | Путь | Назначение |
|---|---|---|
| GET | `/rvc/models` | Доступность окружения, методы F0, лимит потоков и реестр RVC |
| POST | `/rvc/models/import?name=model.pth&title=Голос&source=...` | Импорт байтов `.pth` или ZIP с `.pth` и необязательным `.index` |
| POST | `/rvc/models/{id}/index?name=voice.index` | Добавление или замена индекса в реестре. Снимки ранее поставленных задач сохраняют предыдущий индекс |
| GET | `/rvc/inputs` | Последние загруженные исходники |
| POST | `/rvc/inputs?name=sample.ogg` | Загрузка байтов исходной записи |
| GET | `/rvc/inputs/{id}/audio` | Предпрослушивание в WAV |
| GET | `/rvc/inputs/{id}/original` | Скачать байты загруженного файла |
| POST | `/rvc/convert` | Обработать запись из файла, референса или истории |
| POST | `/rvc/experiments` | Общий исходник, декартово произведение параметров, моделей и методов F0 |
| POST | `/results/{id}/rvc` | Новый дубль RVC из результата по ID |
| GET | `/results/{id}/original/wav`, `/results/{id}/original/mp3` | Исходная дорожка дубля. Итог находится в `/results/{id}/audio/{format}` |

Файловые POST используют `Content-Type: application/octet-stream`. Параметры имен файлов и названия передавайте через URL encoding. Комбинированный TTS использует обычный `POST /tts` с полем `rvc`. В отдельном преобразовании укажите `source`.

```json
{
  "source": {"kind": "result", "id": "<result_id>", "track": "original"},
  "rvc": {
    "enabled": true,
    "model_id": "mita",
    "params": {
      "f0method": "rmvpe",
      "f0up_key": 0,
      "index_rate": 0,
      "protect": 0.33,
      "rms_mix_rate": 1,
      "filter_radius": 3,
      "resample_sr": 0,
      "threads": 4
    }
  }
}
```

Другие значения `source.kind` — `upload` с ID из `/rvc/inputs` и `reference` с ID референса. Для результата дорожка `original` берёт чистый исходник, `output` — текущий результат. `POST /results/{id}/rvc` принимает `rvc` и необязательный `track`, по умолчанию `original`.

Для серии укажите `model_ids`, `f0_methods` и до трёх диапазонов `ranges` по `f0up_key`, `protect` и `index_rate`. Например, `"ranges":[{"parameter":"f0up_key","start":-2,"end":2,"step":2}]`. Перебор `index_rate` требует индекс у каждой выбранной модели. Обычная конвертация через модель без индекса автоматически получает `index_rate:0`. Методы определяются по локальному окружению. `filter_radius` включает медианный фильтр Harvest при значении 3. `resample_sr:0` сохраняет выходную частоту модели.

В `POST /scripts` верхнеуровневый объект `rvc` задаёт настройки сценария. Реплика наследует их, может переопределить объект или передать `"rvc":null` для отключения. `reconvert:true` с `result_id` требует совместимый готовый дубль и включённый RVC. В `POST /projects` общая настройка хранится в `settings.rvc`.

Для результата RVC объект `info.original` содержит характеристики источника. `info.elapsed`, `info.rtf` и `info.peak_rss_mib` измеряются в рабочем процессе RVC. Детали настроек хранятся в `config.rvc`. Очередь и SSE показывают `rvc_loading` и `rvc_converting`.

## AI-каверы

`GET /api/cover/status` сообщает, найдены ли локальные веса Hybrid Demucs. Сначала загрузите песню или готовые дорожки через `POST /api/rvc/inputs?name=...` с `Content-Type: application/octet-stream`. Затем вызовите `POST /api/cover`:

```json
{
  "mode": "song",
  "song_id": "<id загруженной песни>",
  "rvc": {"model_id": "mita", "params": {"f0method": "rmvpe", "f0up_key": 0, "threads": 4}},
  "mix": {"vocal_db": 0, "instrumental_db": -3}
}
```

Для `mode: "stems"` передайте `vocals_id` и `instrumental_id` вместо `song_id`. Их аудио должно начинаться с одной точки на таймлайне. Оба регулятора принимают значения от −30 до +12 дБ, по умолчанию 0. Повторный запуск с тем же `song_id` переиспользует сохранённое разделение и заново выполняет RVC и сведение.

Отслеживайте ID задания через `/api/jobs/{id}` и `/api/events`. Отмена доступна через `POST /api/jobs/{id}/cancel`. Завершённый результат находится в `/api/results?job={id}`. `GET /api/results/{result}/cover/{track}/{format}` отдаёт `song` (только для режима `song`), `vocals`, `converted`, `instrumental` или `mix` в формате `wav` или `mp3`. `?download=1` включает выдачу как вложение. В `info.cover` сохранены характеристики отдельных дорожек, время и RSS RVC и Hybrid Demucs либо признак повторного использования стемов. `info.rtf` для кавера учитывает весь конвейер.

## VoiceDesign

`POST /api/voice-design` принимает `description`, `text`, `language`, `takes` и параметры сэмплирования. Результаты доступны через `GET /api/results?job={id}` и обычные маршруты аудио. Для сохранения выбранного результата вызовите `POST /api/results/{result}/voice-profile` с JSON `{"name":"Нора","transcript":"Точная транскрипция референса"}`. Новый профиль появится в `GET /api/voices`.
