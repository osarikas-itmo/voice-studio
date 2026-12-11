"""CPU source separation using the TorchAudio Hybrid Demucs architecture."""

import math
import os
import resource
import sys
import tempfile
from pathlib import Path
from time import perf_counter
from urllib.request import urlopen

from .audio import PROTOCOL, run

RATE = 44100
MAX_SECONDS = 900
MODEL_URL = "https://download.pytorch.org/torchaudio/models/hdemucs_high_trained.pt"
MODEL_LIMIT = 400 * 1024 * 1024
SOURCES = ("drums", "bass", "other", "vocals")


def load_model(weights):
    import torch
    from torchaudio.models import hdemucs_high

    if not weights.is_file():
        raise ValueError("Веса Hybrid Demucs отсутствуют. Запустите ./install-cover.")
    if not 0 < weights.stat().st_size <= MODEL_LIMIT:
        raise ValueError("Недопустимый размер файла Hybrid Demucs.")
    torch.serialization.clear_safe_globals()
    model = hdemucs_high(list(SOURCES))
    model.load_state_dict(torch.load(weights, map_location="cpu", weights_only=True))
    return model.eval()


def install(weights):
    import torch

    torch.set_num_threads(2)
    if weights.is_file():
        load_model(weights)
        print(f"Hybrid Demucs готов: {weights}")
        return
    weights.parent.mkdir(parents=True, exist_ok=True)
    print("Загрузка весов Hybrid Demucs с download.pytorch.org…", flush=True)
    fd, filename = tempfile.mkstemp(dir=weights.parent, suffix=".part")
    temporary = Path(filename)
    try:
        with os.fdopen(fd, "wb") as target, urlopen(MODEL_URL, timeout=30) as source:
            total = 0
            while chunk := source.read(1024 * 1024):
                total += len(chunk)
                if total > MODEL_LIMIT:
                    raise ValueError("Размер загрузки Hybrid Demucs превышает 400 МиБ.")
                target.write(chunk)
        load_model(temporary)
        try:
            os.link(temporary, weights)
        except FileExistsError:
            load_model(weights)
        print(f"Hybrid Demucs готов: {weights}")
    finally:
        temporary.unlink(missing_ok=True)


def prepare(source, target, stereo=True):
    # One extra second distinguishes an over-limit decode from an exact fit.
    run("ffmpeg", *PROTOCOL, "-i", source, "-map", "0:a:0", "-map_metadata", "-1",
        "-t", MAX_SECONDS + 1, "-ar", RATE, "-ac", 2 if stereo else 1,
        "-c:a", "pcm_s16le", target)
    import wave

    with wave.open(str(target), "rb") as track:
        frames = track.getnframes()
    if not RATE // 4 <= frames <= RATE * MAX_SECONDS:
        raise ValueError("Дорожка кавера должна длиться от 0,25 секунды до 15 минут.")
    return {"duration": frames / RATE, "sample_rate": RATE}


def separate(source, vocals, instrumental, weights, threads):
    import numpy as np
    import soundfile as sf
    import torch

    start = perf_counter()
    torch.set_num_threads(threads)
    torch.set_num_interop_threads(1)
    model = load_model(weights)
    window, overlap = 8 * RATE, RATE
    fade = np.linspace(0, 1, overlap, dtype=np.float32)[:, None]
    tail = None
    with (sf.SoundFile(source) as song,
          sf.SoundFile(vocals, "w", RATE, 2, "PCM_16") as voice,
          sf.SoundFile(instrumental, "w", RATE, 2, "PCM_16") as backing,
          torch.inference_mode()):
        if song.samplerate != RATE or song.channels != 2:
            raise ValueError("Для разделения требуется стерео 44,1 кГц.")
        while True:
            audio = song.read(window, dtype="float32", always_2d=True)
            last = song.tell() == song.frames
            # A fixed minimum context keeps the spectrogram branch valid for short clips.
            tensor = torch.from_numpy(audio.T.copy())
            tensor = torch.nn.functional.pad(tensor, (0, max(0, 2 * RATE - len(audio))))
            estimate = model(tensor[None])[0, SOURCES.index("vocals"), :, :len(audio)].T.numpy()
            if tail is not None:
                estimate[:overlap] = tail * (1 - fade) + estimate[:overlap] * fade
            end = len(audio) if last else len(audio) - overlap
            voice.write(estimate[:end])
            # Residual preserves stereo and keeps the stems aligned to the decoded song.
            backing.write(audio[:end] - estimate[:end])
            if last:
                break
            tail = estimate[-overlap:].copy()
            song.seek(-overlap, sf.SEEK_CUR)
    elapsed = perf_counter() - start
    return {"elapsed": elapsed, "peak_rss_mib": round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1)}


def mix(vocals, instrumental, target, vocal_db, instrumental_db, fixed_length):
    if not all(math.isfinite(gain) and -30 <= gain <= 12 for gain in (vocal_db, instrumental_db)):
        raise ValueError("Уровни сведения должны быть от −30 до +12 дБ.")
    length = "first" if fixed_length else "longest"
    filters = (f"[0:a]aresample={RATE},aformat=channel_layouts=stereo,volume={instrumental_db}dB[back];"
               f"[1:a]aresample={RATE},aformat=channel_layouts=mono,pan=stereo|c0=c0|c1=c0,volume={vocal_db}dB[voice];"
               f"[back][voice]amix=inputs=2:duration={length}:normalize=0,"
               "alimiter=limit=0.707946:level=false:latency=true[out]")
    run("ffmpeg", *PROTOCOL, "-i", instrumental, *PROTOCOL, "-i", vocals,
        "-filter_complex", filters, "-map", "[out]", "-map_metadata", "-1", "-c:a", "pcm_s16le", target)


if __name__ == "__main__":
    try:
        if len(sys.argv) != 3 or sys.argv[1] != "install":
            raise ValueError("Для установки запустите ./install-cover.")
        install(Path(sys.argv[2]))
    except Exception as error:
        print(f"Hybrid Demucs: {error}", file=sys.stderr)
        sys.exit(1)
