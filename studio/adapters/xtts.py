import torchaudio
from TTS.tts.configs.xtts_config import XttsConfig
from TTS.tts.models import xtts


def load_reference(path, sample_rate):
    # The SoX backend in the existing torchaudio 2.5.1 environment crashes
    # when opening this PCM WAV. Select libsndfile inside this worker only.
    audio, original_rate = torchaudio.load(path, backend="soundfile")
    if audio.shape[0] != 1:
        audio = audio.mean(dim=0, keepdim=True)
    if original_rate != sample_rate:
        audio = torchaudio.functional.resample(audio, original_rate, sample_rate)
    return audio.clamp(-1, 1)


class Adapter:
    def __init__(self, path):
        xtts.load_audio = load_reference
        config = XttsConfig()
        config.load_json(str(path / "config.json"))
        self.model = xtts.Xtts.init_from_config(config)
        self.model.load_checkpoint(config, checkpoint_dir=str(path), eval=True)
        self.model.to("cpu")

    def conditioning_key(self, params, transcript):
        return []

    def condition(self, reference, transcript, params):
        return self.model.get_conditioning_latents(audio_path=[str(reference)])

    def generate(self, text, language, cond, params):
        latent, speaker = cond
        result = self.model.inference(text, language, latent, speaker, enable_text_splitting=True, **params)
        return result["wav"], 24000
