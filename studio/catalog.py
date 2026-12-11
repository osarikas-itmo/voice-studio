import os
from dataclasses import dataclass
from pathlib import Path

LOCAL = Path(os.environ.get("VOICE_STUDIO_MODELS", Path.home() / "local-tts"))
HF = Path(os.environ.get("HF_HUB_CACHE", Path(os.environ.get("HF_HOME", Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "huggingface")) / "hub"))
THREADS = min(32, len(os.sched_getaffinity(0)))


def number(default, minimum, maximum, step=1, **extra):
    return {"default": default, "min": minimum, "max": maximum, "step": step, **extra}


def snapshot(name, required):
    base = HF / f"models--{name.replace('/', '--')}"
    branch = base / "refs/main"
    dirs = sorted((base / "snapshots").glob("*"))
    if branch.is_file():
        dirs.insert(0, base / "snapshots" / branch.read_text().strip())
    return next((d for d in dirs if all((d / f).is_file() for f in required)), None)


COMMON = {"threads": number(min(4, THREADS), 1, THREADS), "seed": number(None, 0, 4294967295)}
SAMPLING = {
    "temperature": number(.5, .05, 2, .01), "top_p": number(.9, .01, 1, .01),
    "top_k": number(50, 0, 200), "repetition_penalty": number(1.05, 1, 15, .01),
}
QWEN_PARAMS = {
    **SAMPLING, **COMMON,
    "mode": {"default": "x-vector", "choices": ["x-vector", "ICL"]},
    "max_new_tokens": number(2048, 32, 8192),
    "do_sample": {"default": True},
    "subtalker_dosample": {"default": True},
    "subtalker_temperature": number(.9, .05, 2, .01),
    "subtalker_top_p": number(1., .01, 1, .01),
    "subtalker_top_k": number(50, 0, 200),
}
QWEN_LANG = "Auto Russian English Chinese Japanese Korean German French Spanish Portuguese Italian".split()
CHAT_LANG = "ru en ar da de el es fi fr he hi it ja ko ms nl no pl pt sv sw tr zh".split()
XTTS_LANG = "ru en es fr de it pt pl tr zh-cn nl cs ar hu ko ja hi".split()


@dataclass(frozen=True)
class Model:
    id: str
    name: str
    adapter: str
    python: Path
    weights: Path | None
    files: tuple
    license: str
    link: str
    languages: list
    parameters: dict
    description: str
    similarity: bool = False

    @property
    def available(self):
        return self.python.is_file() and self.weights is not None and all((self.weights / f).is_file() for f in self.files)

    def public(self):
        return {
            "id": self.id, "name": self.name, "available": self.available,
            "license": self.license, "link": self.link, "languages": self.languages,
            "parameters": self.parameters, "description": self.description,
            "disk_bytes": sum((self.weights / f).stat().st_size for f in self.files) if self.available else None,
            "similarity": self.similarity,
        }


def qwen(size):
    repo = f"Qwen/Qwen3-TTS-12Hz-{size}-Base"
    files = ("model.safetensors", "speech_tokenizer/model.safetensors", "config.json", "generation_config.json")
    return Model(f"qwen-{size.lower()}", f"Qwen3-TTS {size}", "qwen", LOCAL / ".qwen/bin/python",
                 snapshot(repo, files), files, "Apache-2.0", f"https://huggingface.co/{repo}",
                 QWEN_LANG, QWEN_PARAMS, "CPU · float32 · x-vector / ICL", True)


def qwen_voice_design():
    repo = "Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign"
    files = ("model.safetensors", "speech_tokenizer/model.safetensors", "config.json", "generation_config.json")
    params = {**SAMPLING, **COMMON, "max_new_tokens": number(2048, 32, 8192), "do_sample": {"default": True}}
    return Model("qwen-voice-design", "Qwen3-TTS 1.7B VoiceDesign", "voice_design", LOCAL / ".qwen/bin/python",
                 snapshot(repo, files), files, "Apache-2.0", f"https://huggingface.co/{repo}",
                 QWEN_LANG, params, "CPU · создание голоса по текстовому описанию", False)


CHAT_FILES = ("ve.pt", "s3gen.pt", "t3_mtl23ls_v2.safetensors", "grapheme_mtl_merged_expanded_v1.json")
MODELS = {model.id: model for model in (
    qwen("1.7B"), qwen("0.6B"),
    qwen_voice_design(),
    Model("chatterbox", "Chatterbox Multilingual", "chatterbox", LOCAL / ".venv/bin/python",
          snapshot("ResembleAI/chatterbox", CHAT_FILES), CHAT_FILES, "MIT", "https://github.com/resemble-ai/chatterbox",
          CHAT_LANG, {**COMMON, "temperature": number(.8, .05, 2, .01), "top_p": number(1., .01, 1, .01),
                      "min_p": number(.05, 0, 1, .01), "repetition_penalty": number(2., 1, 15, .01),
                      "exaggeration": number(.5, .25, 2, .01), "cfg_weight": number(.5, 0, 1, .01)},
          "CPU · 23 языка · клонирование по референсу"),
    Model("xtts", "XTTS v2", "xtts", LOCAL / ".xtts/bin/python",
          Path(os.environ.get("TTS_HOME", Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))) ) / "tts/tts_models--multilingual--multi-dataset--xtts_v2",
          ("model.pth", "config.json", "vocab.json"), "Coqui Public Model License",
          "https://huggingface.co/coqui/XTTS-v2", XTTS_LANG,
          {**SAMPLING, **COMMON, "temperature": number(.75, .05, 2, .01),
           "top_p": number(.85, .01, 1, .01), "repetition_penalty": number(10., 1, 15, .01),
           "speed": number(1., .5, 2, .01), "length_penalty": number(1., .1, 3, .01),
           "do_sample": {"default": True}},
          "CPU · 17 языков · клонирование по референсу"),
)}


if __name__ == "__main__":
    import json
    print(json.dumps([
        dict(model.public(), adapter=model.adapter, python=str(model.python),
             weights=str(model.weights) if model.weights else None)
        for model in MODELS.values()
    ]))
