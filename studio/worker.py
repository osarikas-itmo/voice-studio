"""One model process. JSON lines go over a dedicated pipe; library logs go to stderr."""
import contextlib
import hashlib
import importlib
import json
import os
import random
import resource
import sys
import time
from collections import OrderedDict
from pathlib import Path


def main():
    wire = os.fdopen(os.dup(sys.stdout.fileno()), "w", buffering=1)
    os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
    os.environ.setdefault("MPLBACKEND", "Agg")

    def send(**event):
        print(json.dumps(event, allow_nan=False), file=wire, flush=True)

    def stage(name):
        send(stage=name)

    with contextlib.redirect_stdout(sys.stderr):
        import numpy as np
        import soundfile as sf
        import torch

        adapter_name, model_path, cache_path, threads = sys.argv[1:]
        path = Path(model_path)
        torch.set_num_interop_threads(1)
        torch.set_num_threads(int(threads))
        adapter_module = importlib.import_module(f"studio.adapters.{adapter_name}")
        adapter = adapter_module.Adapter(path)
        memory = OrderedDict()
        cache = Path(cache_path)
        cache.mkdir(parents=True, exist_ok=True)
        send(ready=True)
        for line in sys.stdin:
            try:
                request = json.loads(line)
                params = request["params"].copy()
                torch.set_num_threads(params.pop("threads"))
                seed = params.pop("seed")
                reference = Path(request["reference"])
                transcript = request["transcript"]
                key = hashlib.sha256(json.dumps([
                    "v1", adapter_name, str(path), request["audio_key"],
                    adapter.conditioning_key(params, transcript),
                ], ensure_ascii=False).encode()).hexdigest()
                cached = memory.get(key)
                cache_file = cache / f"{key}.pt"
                cache_hit = cached is not None or cache_file.is_file()
                stage("conditioning")
                with torch.inference_mode():
                    if cached is None:
                        if cache_file.is_file():
                            try:
                                cached = torch.load(cache_file, map_location="cpu", weights_only=True)
                            except Exception:
                                cache_hit = False
                        if cached is None:
                            cached = adapter.condition(reference, transcript, params)
                            temporary = cache_file.with_suffix(".tmp")
                            torch.save(cached, temporary)
                            temporary.replace(cache_file)
                        memory[key] = cached
                    memory.move_to_end(key)
                    if len(memory) > 24:
                        memory.popitem(last=False)
                    random.seed(seed)
                    np.random.seed(seed)
                    torch.manual_seed(seed)
                    stage("generating")
                    start = time.perf_counter()
                    audio, rate = adapter.generate(request["text"], request["language"], cached, params)
                    seconds = time.perf_counter() - start
                    audio = np.asarray(audio, dtype=np.float32).reshape(-1)
                    if not len(audio) or not np.isfinite(audio).all():
                        raise ValueError("Модель вернула пустой или некорректный звук.")
                    sf.write(request["output"], audio, rate, subtype="PCM_16")
                    similarity = None
                    if request["similarity"] and len(audio) / rate >= .25:
                        stage("scoring")
                        similarity = adapter.similarity(audio, rate, cached)
                        if not np.isfinite(similarity):
                            similarity = None
                send(done=True, elapsed=seconds, duration=len(audio) / rate, sample_rate=rate,
                     similarity=similarity, cache_hit=cache_hit,
                     peak_rss_mib=round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1))
            except Exception as error:
                import traceback
                traceback.print_exc()
                send(error=str(error) or type(error).__name__)


if __name__ == "__main__":
    main()
