"""Persistent Qwen VoiceDesign worker using the official generate_voice_design API."""
import json, os, random, resource, sys, time
from pathlib import Path

def main():
    wire = os.fdopen(os.dup(sys.stdout.fileno()), "w", buffering=1)
    os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
    import numpy as np
    import soundfile as sf
    import torch
    from qwen_tts import Qwen3TTSModel
    model_path, threads = sys.argv[1:]
    torch.set_num_threads(int(threads)); torch.set_num_interop_threads(1)
    model = Qwen3TTSModel.from_pretrained(model_path, device_map="cpu", dtype=torch.float32,
                                          attn_implementation="eager", local_files_only=True)
    def send(**event): print(json.dumps(event, allow_nan=False), file=wire, flush=True)
    send(ready=True)
    for line in sys.stdin:
        try:
            request=json.loads(line); params=request["params"]
            torch.set_num_threads(int(params.pop("threads")))
            seed=params.pop("seed")
            if seed is not None:
                random.seed(seed); np.random.seed(seed); torch.manual_seed(seed)
            send(stage="generating")
            start=time.perf_counter()
            with torch.inference_mode():
                wavs, rate=model.generate_voice_design(text=request["text"], language=request["language"],
                    instruct=request["description"], **params)
            audio=np.asarray(wavs[0],dtype=np.float32).reshape(-1)
            if not len(audio) or not np.isfinite(audio).all(): raise ValueError("VoiceDesign вернул пустой или некорректный звук.")
            sf.write(request["output"],audio,rate,subtype="PCM_16")
            elapsed=time.perf_counter()-start
            send(done=True,elapsed=elapsed,duration=len(audio)/rate,sample_rate=rate,
                 rtf=elapsed/(len(audio)/rate),similarity=None,cache_hit=False,
                 peak_rss_mib=round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss/1024,1))
        except Exception as error:
            import traceback; traceback.print_exc(); send(error=str(error) or type(error).__name__)
if __name__ == "__main__": main()
