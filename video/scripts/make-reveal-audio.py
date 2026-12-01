"""Soundtrack for the reveal cut: the ElevenLabs music bed (public/music.mp3)
with the UI sound effects placed where the replayed app moments land.
Segment timing is read from src/reveal.json, exactly as reveal.tsx reads it."""
import array, json, math, subprocess, wave
from pathlib import Path
root = Path(__file__).resolve().parents[1]
story = json.loads((root / 'src/story.json').read_text())
rv = json.loads((root / 'src/reveal.json').read_text())
meta = json.loads((root / 'sfx/sfx.json').read_text())
fps, rate = story['fps'], 48000
bpm, first = rv['music']['bpm'], rv['music']['firstBeat']
beat_frame = lambda b: round((first + b * 60 / bpm) * fps)

segs, beat = [], 0
for s in rv['segments']:
    segs.append({**s, 'from': beat_frame(beat), 'to': beat_frame(beat + s['beats'])}); beat += s['beats']
total = round(rv['duration'] * rate)

raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(root / 'public' / rv['music']['file']), '-ac', '2', '-ar', str(rate), '-f', 'f32le', '-'], capture_output=True, check=True).stdout
music = array.array('f'); music.frombytes(raw)
out = [0.0] * (total * 2)  # interleaved stereo
for i in range(min(total * 2, len(music))): out[i] = music[i] * 0.8

def load(name):
    with wave.open(str(root / 'sfx' / f'{name}.wav')) as w:
        a = array.array('h'); a.frombytes(w.readframes(w.getnframes()))
    return [x / 32768 for x in a]
clips = {name: load(name) for name in meta}
def place(name, frame, gain):
    start = round(frame / fps * rate) - round(meta[name]['hit'] * rate)
    for i, x in enumerate(clips[name]):
        if 0 <= start + i < total:
            out[2 * (start + i)] += x * gain; out[2 * (start + i) + 1] += x * gain

TITLE_BEATS = 2  # as in reveal.tsx
beat_of = {}
b = 0
for s in rv['segments']: beat_of[s['name']] = b; b += s['beats']
def app_from(s):
    return beat_frame(beat_of[s['name']] + s.get('titleBeats', TITLE_BEATS)) if s.get('caption') else s['from']
def to_reveal(s, g):
    """Reveal frame at which story frame g plays inside segment s, or None."""
    g0, g1 = s['g']
    if g1 == g0 or not (g0 <= g <= g1): return None
    start = app_from(s)
    return start + (g - g0) / (g1 - g0) * (s['to'] - start)

for s in segs:
    if s['from'] > 0 and s['name'] != 'logo': place('whoosh', s['from'] - 2, .22)
    if 'g' in s:
        for at, _ in story['clicks']:
            r = to_reveal(s, at)
            if r is not None: place('click', r, .5)
        for at in story['chimes']:
            r = to_reveal(s, at)
            if r is not None: place('wrong' if at in story['wrong'] else 'correct', r, .5)
    if s['name'] == 'intro':
        ty = story['typing']; n = len(ty['text'])
        for i, ch in enumerate(ty['text']):
            r = to_reveal(s, ty['start'] + (ty['end'] - ty['start']) * (i + 1) / n)
            if ch != ' ' and r is not None: place('key-a' if i % 2 else 'key-b', r, .3)
    if s.get('caption'): place('whoosh', app_from(s) - 2, .2)   # title card to app
    if s['name'] == 'reveal':
        for k in range(6): place('send', app_from(s) + 8 + (k // 3) * 16 + (k % 3) * 6, .22)
    if s['name'] == 'earn':
        place('confetti', app_from(s) + 2, .4); place('success', app_from(s) + 4, .45)
    if s['name'] == 'agents':
        span = s['to'] - s['from']; sec = story['sections']; L = sec['rust'] - sec['harness']
        for i in range(5): place('send', s['from'] + (14 + i * 7) / L * span, .25)
    if s['name'] == 'native':
        span = s['to'] - s['from']; sec = story['sections']; L = sec['end'] - sec['rust']
        for i in range(3): place('click', s['from'] + (22 + i * 12) / L * span, .45)

peak = max(abs(x) for x in out)
out = [x * 0.944 / peak for x in out]
with wave.open(str(root / 'public/reveal-mix.wav'), 'wb') as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(rate)
    w.writeframes(array.array('h', (round(max(-1, min(1, x)) * 32767) for x in out)).tobytes())
print('Reveal soundtrack', len(out) / 2 / rate, 's; cuts at frames', [s['from'] for s in segs])
