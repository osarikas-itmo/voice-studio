import json
import math
import shutil
import subprocess
import tempfile
import wave
from pathlib import Path

RATE = 24000
PROTOCOL = ["-protocol_whitelist", "file,pipe"]


def run(program, *args, timeout=600):
    command = [program, "-v", "error", *map(str, args)]
    if program == "ffmpeg":
        command[1:1] = ["-nostdin", "-y"]
    try:
        return subprocess.run(command, capture_output=True, check=True, timeout=timeout).stdout
    except subprocess.CalledProcessError:
        raise ValueError("FFmpeg не смог прочитать или обработать аудио.") from None
    except subprocess.TimeoutExpired:
        raise ValueError("Обработка аудио FFmpeg превысила лимит времени.") from None


def inspect(path):
    data = json.loads(run("ffprobe", *PROTOCOL, "-select_streams", "a:0", "-show_streams", "-show_format",
                          "-of", "json", path, timeout=30))
    if not data.get("streams"):
        raise ValueError("В файле нет аудиодорожки.")
    stream = data["streams"][0]
    duration = float(stream.get("duration") or data["format"].get("duration") or 0)
    if not math.isfinite(duration) or duration <= 0:
        raise ValueError("Не удалось измерить длительность аудиодорожки.")
    return {"duration": duration, "sample_rate": int(stream["sample_rate"]),
            "channels": stream["channels"], "codec": stream["codec_name"],
            "bit_rate": int(stream.get("bit_rate") or data["format"].get("bit_rate") or 0)}


def convert(source, dest, start=0, duration=None, native=False):
    trim = ("-t", f"{duration:.6f}") if duration is not None else ()
    channels, rate = 1, RATE
    if native:
        metadata = inspect(source)
        channels = min(2,metadata["channels"])
        rate = min(48000,metadata["sample_rate"])
    run("ffmpeg", *PROTOCOL, "-ss", f"{start:.6f}", "-i", source, *trim,
        "-map", "0:a:0", "-map_metadata", "-1", "-ac", channels, "-ar", rate, "-c:a", "pcm_s16le", dest)


def mp3(source, target):
    run("ffmpeg", *PROTOCOL, "-i", source, "-map", "0:a:0", "-map_metadata", "-1",
        "-c:a", "libmp3lame", "-q:a", 2, target)


def assemble(parts, target, normalize, fps):
    timings = []
    position = 0

    def seconds(samples):
        return round(samples / RATE, 6)

    def frames(samples):
        return round(samples * fps / RATE)

    with tempfile.TemporaryDirectory(dir=target.parent) as temp:
        raw = Path(temp) / "raw.wav"
        with wave.open(str(raw), "wb") as track:
            track.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
            for line, source, result_id in parts:
                with wave.open(str(source), "rb") as original_clip:
                    needs_conversion = (original_clip.getnchannels(), original_clip.getsampwidth(),
                                        original_clip.getframerate()) != (1, 2, RATE)
                if needs_conversion:
                    prepared = Path(temp) / "converted.wav"
                    convert(source, prepared)
                    source = prepared
                with wave.open(str(source), "rb") as clip:
                    length = clip.getnframes()
                    data = clip.readframes(length)
                pause = round(line["pause_ms"] * RATE / 1000)
                offset = position + length
                timings.append({
                    "id": line["line_id"], "text": line["text"], "result_id": result_id,
                    "start": seconds(position), "end": seconds(offset), "duration": seconds(length),
                    "pauseAfter": seconds(pause), "startFrame": frames(position),
                    "durationInFrames": frames(offset) - frames(position),
                })
                track.writeframesraw(data)
                track.writeframesraw(bytes(pause * 2))
                position = offset + pause
        if normalize:
            run("ffmpeg", "-i", raw, "-af", "loudnorm=I=-16:TP=-1.5:LRA=11",
                "-ar", RATE, "-ac", 1, "-c:a", "pcm_s16le", target)
        else:
            shutil.move(raw, target)
    return {"fps": fps, "duration": seconds(position), "durationInFrames": frames(position),
            "normalized": normalize, "lines": timings}


def main():
    import sys

    action, *args = sys.argv[1:]
    if action == "inspect":
        result = inspect(Path(args[0]))
    elif action in ("convert","source"):
        convert(Path(args[0]),Path(args[1]),float(args[2]),float(args[3]) if len(args)>3 else None,native=action=="source")
        result = None
    elif action == "mp3":
        mp3(Path(args[0]), Path(args[1]))
        result = None
    elif action == "segments":
        from zipfile import ZipFile
        options = json.load(sys.stdin)
        with ZipFile(args[0], "w") as archive:
            for index, source in enumerate(options["paths"], 1):
                archive.write(source, f"{index:03d}.wav")
            archive.writestr("timings.json", json.dumps(options["timings"], ensure_ascii=False, indent=2))
        result = None
    elif action == "mix":
        options = json.load(sys.stdin)
        parts = [(line, Path(source), result_id) for line, source, result_id in options["parts"]]
        result = assemble(parts, Path(args[0]), options["normalize"], options["fps"])
    elif action == "cover-prepare":
        from .cover import prepare

        result = prepare(Path(args[0]), Path(args[1]), stereo=args[2] == "stereo")
    elif action == "cover-separate":
        from .cover import separate

        result = separate(*(Path(value) for value in args[:4]), int(args[4]))
    elif action == "cover-mix":
        from .cover import mix

        mix(*(Path(value) for value in args[:3]), float(args[3]), float(args[4]), args[5] == "fixed")
        result = inspect(Path(args[2]))
    else:
        raise ValueError("Неизвестная операция FFmpeg.")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as exc:
        import sys
        print(str(exc), file=sys.stderr)
        sys.exit(1)
