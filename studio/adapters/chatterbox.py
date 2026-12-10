from chatterbox.mtl_tts import ChatterboxMultilingualTTS


class Adapter:
    def __init__(self, path):
        self.model = ChatterboxMultilingualTTS.from_local(path, "cpu")

    def conditioning_key(self, params, transcript):
        return []

    def condition(self, reference, transcript, params):
        self.model.prepare_conditionals(str(reference))
        return {"t3": dict(self.model.conds.t3.__dict__), "gen": self.model.conds.gen}

    def generate(self, text, language, cond, params):
        from chatterbox.mtl_tts import Conditionals, T3Cond
        self.model.conds = Conditionals(T3Cond(**cond["t3"]), cond["gen"])
        return self.model.generate(text, language, **params).squeeze(0).numpy(), self.model.sr
