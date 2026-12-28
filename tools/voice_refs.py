"""Reference vowels from Qwen3-TTS, to compare the calculated voice with: one designed voice per speaker, then every vowel cloned in that voice.
Needs qwen-tts and both 1.7B models (VoiceDesign, Base). python tools/voice_refs.py out/refs"""
import gc, os, sys
import soundfile as sf
import torch
from qwen_tts import Qwen3TTSModel

out = sys.argv[1] if len(sys.argv) > 1 else "out/refs"
os.makedirs(out, exist_ok=True)
who = {"man": ("An adult man of 35 with a natural, relaxed, medium-low chest voice, calm and clear. Dry close studio recording without music or echo.",
               "Сегодня утром я спокойно вышел из дома, купил хлеба и молока, а потом долго сидел у окна и смотрел на улицу."),
       "woman": ("An adult woman of 30 with a natural, relaxed, clear medium voice, calm. Dry close studio recording without music or echo.",
                 "Сегодня утром я спокойно вышла из дома, купила хлеба и молока, а потом долго сидела у окна и смотрела на улицу.")}
held = {"A": "А-а-а-а-а-а-а.", "O": "О-о-о-о-о-о-о.", "U": "У-у-у-у-у-у-у.", "E": "Э-э-э-э-э-э-э.", "I": "И-и-и-и-и-и-и."}
load = lambda kind: Qwen3TTSModel.from_pretrained("Qwen/Qwen3-TTS-12Hz-1.7B-" + kind, device_map="cuda:0" if torch.cuda.is_available() else "cpu", dtype=torch.bfloat16)
m, voice = load("VoiceDesign"), {}
for n, (how, text) in who.items():
    torch.manual_seed(3)
    w, rate = m.generate_voice_design(text=[text], language=["Russian"], instruct=[how], max_new_tokens=250)
    voice[n] = (w[0], rate, text)
del m
gc.collect()
torch.cuda.empty_cache()
m = load("Base")
for n, (w, rate, text) in voice.items():
    p = m.create_voice_clone_prompt(ref_audio=(w, rate), ref_text=text)
    for s in range(3):
        torch.manual_seed(11 + s)
        W, r = m.generate_voice_clone(text=list(held.values()), language=["Russian"] * 5, voice_clone_prompt=p * 5 if isinstance(p, list) else p, max_new_tokens=90)
        for v, x in zip(held, W): sf.write(f"{out}/{n}_{v}_held{s}.wav", x, r)
