"""Offline RVC validation and the resident conversion worker."""
import importlib.util
import contextlib
import math
from types import SimpleNamespace
import json
import os
import resource
import shutil
import stat
import sys
import time
import traceback
import warnings
import zipfile
from pathlib import Path, PurePosixPath

from studio.rvc_index import load_index

MIB = 1024 ** 2
LIMITS = {".pth": 256 * MIB, ".index": 128 * MIB}
RATES = (32000, 40000, 48000)


def runtime():
    package = importlib.util.find_spec("rvc_python")
    if package is None or package.origin is None:
        raise ValueError("В окружении .rvc отсутствует rvc-python.")
    path = Path(package.origin).parent / "base_model"
    for name in ("hubert_base.pt", "rmvpe.pt"):
        if not (path / name).is_file():
            raise ValueError(f"В локальном окружении RVC отсутствует {name}.")
    crepe = importlib.util.find_spec("torchcrepe")
    methods = ["rmvpe", "pm", "harvest"]
    if crepe and crepe.origin and (Path(crepe.origin).parent / "assets/full.pth").is_file():
        methods.append("crepe")
    return {"methods": methods, "threads": min(32, len(os.sched_getaffinity(0)))}


def guard_validation_memory():
    # Bound native allocations while parsing uploaded artifacts. Account for
    # already mapped shared objects rather than limiting total RSS to this delta.
    virtual = int(Path("/proc/self/statm").read_text().split()[0]) * os.sysconf("SC_PAGE_SIZE")
    soft, hard = resource.getrlimit(resource.RLIMIT_AS)
    limit = virtual + 1152 * MIB
    if soft != resource.RLIM_INFINITY:
        limit = min(limit, soft)
    resource.setrlimit(resource.RLIMIT_AS, (limit, hard))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def read_weights(path, check_shapes=False):
    import torch

    if not path.is_file() or not 0 < path.stat().st_size <= LIMITS[".pth"]:
        raise ValueError("Размер .pth должен быть от 1 байта до 256 МиБ.")
    with warnings.catch_warnings():
        warnings.filterwarnings("ignore", message=".*Detected pickle protocol.*")
        try:
            model = torch.load(path, map_location="cpu", weights_only=True, mmap=True)
        except RuntimeError as error:
            if "mmap can only be used" not in str(error):
                raise
            model = torch.load(path, map_location="cpu", weights_only=True)
    if not isinstance(model, dict) or not isinstance(model.get("weight"), dict):
        raise ValueError("Ожидается экспорт RVC для инференса с полем weight.")
    config = model.get("config")
    version = model.get("version", "v1")
    f0 = model.get("f0", 1)
    if version not in ("v1", "v2") or f0 not in (0, 1) or not isinstance(config, (tuple, list)) or len(config) != 18:
        raise ValueError("Неподдерживаемая конфигурация RVC v1/v2.")
    rate = config[-1]
    if type(rate) is not int or rate not in RATES:
        raise ValueError("Ожидается модель RVC с частотой 32, 40 или 48 кГц.")
    dimension = 768 if version == "v2" else 256
    phone = model["weight"].get("enc_p.emb_phone.weight")
    speakers = model["weight"].get("emb_g.weight")
    upsamples, kernels = config[12], config[14]
    res_kernels, res_dilations = config[10], config[11]
    if (not isinstance(phone, torch.Tensor) or phone.ndim != 2 or phone.shape[1] != dimension
            or not isinstance(speakers, torch.Tensor) or speakers.ndim != 2 or not 1 <= speakers.shape[0] <= 4096
            or not isinstance(upsamples, (tuple, list)) or not isinstance(kernels, (tuple, list))
            or not 1 <= len(upsamples) == len(kernels) <= 6
            or any(type(v) is not int or not 1 <= v <= 64 for v in [*upsamples, *kernels])
            or math.prod(upsamples) != rate // 100
            or not isinstance(res_kernels,(tuple,list)) or not isinstance(res_dilations,(tuple,list))
            or not 1 <= len(res_kernels) == len(res_dilations) <= 6
            or any(type(v) is not int or not 1 <= v <= 31 for v in res_kernels)
            or any(not isinstance(group,(tuple,list)) or not 1 <= len(group) <= 6 or
                   any(type(v) is not int or not 1 <= v <= 32 for v in group) for group in res_dilations)
            or any(type(config[i]) is not int or not 1 <= config[i] <= bound
                   for i, bound in ((0, 2048), (1, 128), (2, 512), (3, 512), (4, 2048), (5, 16),
                                    (6, 24), (7, 31), (13, 1024), (16, 512)))):
        raise ValueError("Размеры слоёв RVC не соответствуют поддерживаемой архитектуре.")
    # Every checkpoint must be an inference tensor mapping, not a training object.
    if any(not isinstance(value, torch.Tensor) or value.layout != torch.strided for value in model["weight"].values()):
        raise ValueError("В секции weight ожидались обычные тензоры.")
    if check_shapes:
        from rvc_python.lib.infer_pack import models
        names = {("v1", True): models.SynthesizerTrnMs256NSFsid,
                 ("v1", False): models.SynthesizerTrnMs256NSFsid_nono,
                 ("v2", True): models.SynthesizerTrnMs768NSFsid,
                 ("v2", False): models.SynthesizerTrnMs768NSFsid_nono}
        arguments = list(config)
        arguments[-3] = speakers.shape[0]
        with contextlib.redirect_stdout(sys.stderr), torch.device("meta"):
            shape_model = names[(version, bool(f0))](*arguments, is_half=False)
        del shape_model.enc_q
        provided = model["weight"]
        for key,tensor in shape_model.state_dict().items():
            if key not in provided or provided[key].shape != tensor.shape:
                raise ValueError(f"В checkpoint отсутствуют совместимые веса слоя {key}.")
    return {"version": version, "sample_rate": rate, "f0": bool(f0), "bytes": path.stat().st_size}


def unpack(archive, weights, index):
    with zipfile.ZipFile(archive) as source:
        entries = source.infolist()
        if len(entries) > 1024:
            raise ValueError("В ZIP допускается не более 1024 записей.")
        candidates = {}
        for entry in entries:
            name = PurePosixPath(entry.filename)
            kind = stat.S_IFMT(entry.external_attr >> 16)
            if (not name.parts or name.is_absolute() or ".." in name.parts or "\\" in entry.filename
                    or ":" in entry.filename or kind not in (0, stat.S_IFREG, stat.S_IFDIR)
                    or entry.flag_bits & 1):
                raise ValueError("ZIP содержит небезопасный путь, ссылку или зашифрованную запись.")
            ext = name.suffix.lower()
            if entry.is_dir() or ext not in LIMITS:
                continue
            if ext in candidates or not 0 < entry.file_size <= LIMITS[ext]:
                raise ValueError("В ZIP ожидается один .pth и до одного .index допустимого размера.")
            candidates[ext] = entry
        if ".pth" not in candidates:
            raise ValueError("В архиве отсутствует .pth.")
        for ext, target in ((".pth", weights), (".index", index)):
            if entry := candidates.get(ext):
                with source.open(entry) as src, target.open("xb") as dest:
                    shutil.copyfileobj(src, dest, length=MIB)


def verify(weights, index=None, version=None):
    import torch

    torch.serialization.clear_safe_globals()
    guard_validation_memory()
    metadata = read_weights(weights, check_shapes=True) if weights else {"version": version}
    if index is not None:
        load_index(index, metadata["version"])
    return metadata


def worker(threads):
    wire = os.fdopen(os.dup(sys.stdout.fileno()), "w", buffering=1)
    os.dup2(sys.stderr.fileno(), sys.stdout.fileno())

    def send(**event):
        print(json.dumps(event, allow_nan=False), file=wire, flush=True)

    import gc
    import numpy as np
    import soundfile as sf
    import torch
    from fairseq.data.dictionary import Dictionary
    from rvc_python import infer
    from rvc_python.modules.vc import pipeline
    from rvc_python.modules.vc.utils import load_hubert

    torch.serialization.clear_safe_globals()
    torch.set_num_threads(threads)
    torch.set_num_interop_threads(1)
    # 0.1.5 calls its downloader unconditionally. Require local assets instead.
    infer.download_rvc_models = lambda _: runtime()
    # The upstream CPU setup rewrites package training files. Its inference
    # objects only need device, precision, and the four window lengths.
    infer.Config = lambda *_: SimpleNamespace(device="cpu", is_half=False,
                                              x_pad=1, x_query=6, x_center=38, x_max=41)
    converter = infer.RVCInference(models_dir="", device="cpu")
    active = None
    local_index = None
    original_read_index = pipeline.faiss.read_index

    def index_for_voice(path):
        if local_index is not None and path == active[1]:
            return local_index
        raise ValueError("Индекс не прошёл локальную проверку.")

    try:
        pipeline.faiss.read_index = index_for_voice
        send(ready=True)
        for line in sys.stdin:
            try:
                request = json.loads(line)
                model, params = request["rvc"], request["rvc"]["params"]
                torch.set_num_threads(params["threads"])
                weights, index = model["weights"], model["index"] or ""
                desired = (weights, index)
                hit = active == desired
                if not hit:
                    send(stage="rvc_loading")
                    vc = converter.vc
                    auxiliary = vc.hubert_model
                    rmvpe = getattr(vc.pipeline, "model_rmvpe", None)
                    vc.net_g = vc.cpt = vc.pipeline = None
                    local_index = None
                    gc.collect()
                    if read_weights(Path(weights))["version"] != model["version"]:
                        raise ValueError("Версия весов RVC изменилась после регистрации.")
                    converter.load_model(weights, version=model["version"], index_path=index)
                    vc.cpt = None
                    # These auxiliaries depend on the input audio, not on the target voice.
                    vc.hubert_model = auxiliary
                    if rmvpe is not None:
                        vc.pipeline.model_rmvpe = rmvpe
                    active = desired
                if converter.vc.hubert_model is None:
                    send(stage="rvc_loading")
                    with torch.serialization.safe_globals([Dictionary]):
                        converter.vc.hubert_model = load_hubert(converter.config, converter.lib_dir)
                if params["index_rate"] and local_index is None:
                    send(stage="rvc_loading")
                    local_index = load_index(Path(index), model["version"])
                    if isinstance(local_index, pipeline.faiss.IndexIVFFlat):
                        local_index.nprobe = min(8, local_index.nlist)
                options = {k: v for k, v in params.items() if k != "threads"}
                converter.set_params(**options)
                # vc_single returns only samples; infer_file in 0.1.5 writes the
                # native header even when its samples were resampled.
                send(stage="rvc_converting")
                start = time.perf_counter()
                with torch.inference_mode():
                    audio = converter.vc.vc_single(
                        sid=0, input_audio_path=request["input"], f0_up_key=converter.f0up_key,
                        f0_file="", f0_method=converter.f0method, file_index="", file_index2=index,
                        index_rate=converter.index_rate, filter_radius=converter.filter_radius,
                        resample_sr=converter.resample_sr, rms_mix_rate=converter.rms_mix_rate,
                        protect=converter.protect,
                    )
                elapsed = time.perf_counter() - start
                if not isinstance(audio, np.ndarray) or audio.ndim != 1 or not audio.size:
                    raise ValueError("RVC не вернул аудио. Подробности в logs/rvc.log.")
                rate = converter.resample_sr or converter.vc.tgt_sr
                sf.write(request["output"], audio, rate, subtype="PCM_16")
                send(done=True, elapsed=elapsed, duration=len(audio) / rate, sample_rate=rate,
                     rtf=elapsed / (len(audio) / rate), similarity=None, cache_hit=hit,
                     peak_rss_mib=round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1))
            except Exception as error:
                traceback.print_exc()
                send(error=str(error))
            finally:
                # The upstream Harvest cache retains complete inputs globally.
                pipeline.input_audio_path2wav.clear()
                pipeline.cache_harvest_f0.cache_clear()
    finally:
        pipeline.faiss.read_index = original_read_index


def main():
    os.environ["TORCH_FORCE_WEIGHTS_ONLY_LOAD"] = "1"
    os.environ.pop("TORCH_FORCE_NO_WEIGHTS_ONLY_LOAD", None)
    action, *args = sys.argv[1:]
    if action == "runtime":
        result = runtime()
    elif action == "verify":
        weights, index = args
        result = verify(Path(weights), Path(index) if index else None)
    elif action == "index":
        result = verify(None, Path(args[0]), args[1])
    elif action == "unpack":
        unpack(*(Path(arg) for arg in args))
        result = {}
    elif action == "worker":
        worker(int(args[0]))
        return
    else:
        raise ValueError("Неизвестная операция RVC.")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        print(str(exc), file=sys.stderr)
        sys.exit(1)
