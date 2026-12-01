"""The soundtrack: ElevenLabs sound effects (sfx/*.wav, prepared by
prep-sfx.py) placed on the frames in src/story.json, over a quiet synthesized
pulse. Deterministic; rerun after any timing change."""
import json, math, wave, array
from pathlib import Path
root = Path(__file__).resolve().parents[1]
story = json.loads((root / 'src/story.json').read_text())
meta = json.loads((root / 'sfx/sfx.json').read_text())
fps, rate = story['fps'], 48000
out = [0.0] * round(story['duration'] / fps * rate)

def load(name):
    with wave.open(str(root / 'sfx' / f'{name}.wav')) as w:
        a = array.array('h'); a.frombytes(w.readframes(w.getnframes()))
    return [x / 32768 for x in a]
clips = {name: load(name) for name in meta}

def place(name, frame, gain, align='hit'):
    """Lands the clip's loudest moment on `frame` (or its start, align='start')."""
    clip = clips[name]
    start = round(frame / fps * rate) - (round(meta[name]['hit'] * rate) if align == 'hit' else 0)
    for i, x in enumerate(clip):
        p = start + i
        if 0 <= p < len(out): out[p] += x * gain

def tone(at, freq, duration, gain, decay):
    for i in range(round(duration * rate)):
        p = round(at * rate) + i
        if 0 <= p < len(out):
            t = i / rate; env = min(1, t / .002) * math.exp(-t * decay)
            out[p] += gain * env * (math.sin(2 * math.pi * freq * t) + .22 * math.sin(2 * math.pi * freq * 2.71 * t))

S, sec = story['scenes'], story['sections']
# A warm pulse under the app part, so the camera moves have a spine.
for beat in range(200):
    at = 1.6 + beat * .5
    if at > story['closeAt'] / fps: break
    tone(at, [261.63, 329.63, 392, 329.63, 293.66, 349.23, 440, 349.23][beat % 8], .24, .018, 18)
    if beat % 2 == 0: tone(at, 130.81, .12, .025, 30)

place('launch', 33, .55)                                  # icon pressed
place('whoosh', story['openAt'] + 6, .35)                 # window springs open
sends = {story['clicks'][i][0] for i, c in enumerate(story['clicks']) if c[1] in ('send', 'askSend')}
for at, target in story['clicks']:
    place('click', at, .5)
    if at in sends: place('send', at + 1, .5)
for ty in (story['typing'], story['tutor']['typing']):
    n = len(ty['text'])
    for i, ch in enumerate(ty['text']):
        if ch == ' ': continue
        place('key-a' if i % 2 else 'key-b', ty['start'] + (ty['end'] - ty['start']) * (i + 1) / n, .22 + .06 * ((i * 7) % 3) / 2)
for at in (S['course'], S['notes'], S['results']): place('whoosh', at + 3, .22)
for at in (story['citation']['openAt'], story['citation']['closeAt'], story['tutor']['openAt'], story['tutor']['closeAt']):
    place('whoosh', at + 4, .3)
for at in story['chimes']:
    place('wrong' if at in story['wrong'] else 'correct', at, .5)
place('success', S['results'] + 4, .55)
place('confetti', S['results'] + 2, .45)
place('whoosh', story['closeAt'] - 2, .35)                # window leaves
# Harness orbit: one soft pop per agent as it joins the orbit.
for i in range(5): place('send', sec['harness'] + 14 + i * 7, .28)
place('whoosh', sec['rust'], .35)
for i in range(3): place('click', sec['rust'] + 22 + i * 12, .45)
place('sting', sec['end'] + 4, .6)

# Gentle compression (3:1 above -24 dBFS, fast attack, 120 ms release) lifts the
# small clicks and key taps toward the chimes, then make-up gain to -0.5 dBFS.
thr, ratio = 10 ** (-24 / 20), 3.0
att, rel = math.exp(-1 / (0.002 * rate)), math.exp(-1 / (0.12 * rate))
env = 0.0
for i, x in enumerate(out):
    a = abs(x)
    env = att * env + (1 - att) * a if a > env else rel * env + (1 - rel) * a
    if env > thr: out[i] = x * (thr * (env / thr) ** (1 / ratio)) / env
peak = max(abs(x) for x in out)
out = [x * 0.944 / peak for x in out]
with wave.open(str(root / 'public/tactile.wav'), 'wb') as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate)
    w.writeframes(array.array('h', (round(max(-1, min(1, s)) * 32767) for s in out)).tobytes())
print(f'Soundtrack: {len(out)/rate:.1f}s, normalised to -0.5 dBFS')
