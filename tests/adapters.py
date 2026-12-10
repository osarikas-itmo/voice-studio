"""Offline smoke tests for the installed model environments."""
import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from studio.catalog import MODELS  # noqa: E402


def check(model, reference, output, transcript):
    params = {name: spec["default"] for name, spec in model.parameters.items()}
    params.update(seed=42)
    if transcript:
        params["mode"] = "ICL"
    params["threads"] = min(4, params["threads"])
    target = output / f"{model.id}.wav"
    log_path = output / f"{model.id}.log"
    job = dict(params=params, reference=str(reference), transcript=transcript,
               audio_key=reference.name, text="Проверка голоса.", language="Russian" if model.adapter == "qwen" else "ru",
               similarity=model.similarity, output=str(target))
    started = time.monotonic()
    env = dict(os.environ, HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1", HF_HUB_DISABLE_TELEMETRY="1",
               OPENBLAS_NUM_THREADS="1", OMP_NUM_THREADS="4", CUDA_VISIBLE_DEVICES="")
    with log_path.open("w") as log:
        proc = subprocess.run([model.python, "-m", "studio.worker", model.adapter, model.weights,
                               output / "cache", str(params["threads"])], input=json.dumps(job) + "\n",
                              stdout=subprocess.PIPE, stderr=log, cwd=ROOT, env=env, text=True, timeout=360)
    events = [json.loads(line) for line in proc.stdout.splitlines()]
    result = events[-1] if events else {}
    if proc.returncode or not result.get("done") or target.stat().st_size <= 44:
        raise RuntimeError(f"{model.id}: {result.get('error', proc.returncode)} ({log_path})")
    result["wall_seconds"] = round(time.monotonic() - started, 2)
    print(model.id, json.dumps(result, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("reference", type=Path)
    parser.add_argument("models", nargs="+", choices=list(MODELS))
    parser.add_argument("--transcript", default="")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="voice-adapters-") as directory:
        folder = Path(directory)
        wav = folder / "reference.wav"
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", args.reference, "-ar", "24000", "-ac", "1", wav], check=True)
        for key in args.models:
            try:
                check(MODELS[key], wav, folder, args.transcript if MODELS[key].adapter == "qwen" else "")
            except RuntimeError as error:
                print(error, file=sys.stderr)
                path = folder / (key + ".log")
                if path.exists():
                    print(path.read_text()[:7500], file=sys.stderr)
                sys.exit(1)
