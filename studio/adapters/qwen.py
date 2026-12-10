from dataclasses import asdict

import soundfile as sf
import torch
from qwen_tts import Qwen3TTSModel
from qwen_tts.inference.qwen3_tts_model import VoiceClonePromptItem


class Adapter:
    def __init__(self, path):
        self.model = Qwen3TTSModel.from_pretrained(
            str(path), device_map="cpu", dtype=torch.float32, attn_implementation="eager",
            local_files_only=True,
        )

    def conditioning_key(self, params, transcript):
        return [params["mode"], transcript if params["mode"] == "ICL" else ""]

    def embedding(self, audio, rate):
        if rate != 24000:
            import librosa
            audio = librosa.resample(audio, orig_sr=rate, target_sr=24000)
        return self.model.model.extract_speaker_embedding(audio=audio, sr=24000)

    def condition(self, reference, transcript, params):
        if params["mode"] == "x-vector":
            # The x-vector path does not consume codec tokens.
            audio, rate = sf.read(reference, dtype="float32")
            return [asdict(VoiceClonePromptItem(None, self.embedding(audio, rate), True, False, None))]
        items = self.model.create_voice_clone_prompt(
            ref_audio=str(reference), ref_text=transcript, x_vector_only_mode=False,
        )
        return [asdict(item) for item in items]

    def generate(self, text, language, cond, params):
        options = {k: v for k, v in params.items() if k != "mode"}
        wavs, rate = self.model.generate_voice_clone(
            text=text, language=language, voice_clone_prompt=[VoiceClonePromptItem(**item) for item in cond],
            **options,
        )
        return wavs[0], rate

    def similarity(self, waveform, rate, condition):
        generated = self.embedding(waveform, rate).flatten().float()
        reference = condition[0]["ref_spk_embedding"].flatten().float()
        return float(torch.nn.functional.cosine_similarity(generated, reference, dim=0))
