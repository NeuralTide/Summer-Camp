"""Trims the chosen ElevenLabs takes (sfx/takes/) to start at their attack,
levels them, fades their tails, and records where each one's peak falls so the
mix can land that peak on the frame it belongs to. Writes sfx/<name>.wav and
sfx/sfx.json."""
import array, json, math, subprocess, wave
from pathlib import Path
root = Path(__file__).resolve().parents[1]
takes = root / 'sfx' / 'takes'
PICKS = {
    'click': 'click2-2', 'key-a': 'key-3', 'key-b': 'key-4', 'whoosh': 'whoosh-3',
    'launch': 'launch-2', 'send': 'send-3', 'correct': 'correct-3', 'wrong': 'wrong-3',
    'success': 'success-2', 'confetti': 'confetti-3', 'sting': 'sting-4',
}
RATE = 48000
meta = {}
for name, take in PICKS.items():
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(takes / f'{take}.mp3'), '-ac', '1', '-ar', str(RATE), '-f', 'f32le', '-'], capture_output=True, check=True).stdout
    a = array.array('f'); a.frombytes(raw)
    peak = max(abs(x) for x in a)
    onset = next(i for i, x in enumerate(a) if abs(x) >= peak * 0.1)
    end = len(a) - next(i for i, x in enumerate(reversed(a)) if abs(x) >= peak * 0.02)
    start = max(0, onset - int(0.006 * RATE))
    end = min(len(a), end + int(0.08 * RATE))
    clip = [x / peak * 0.7 for x in a[start:end]]          # level to about -3 dBFS
    fade = min(len(clip) // 3, int(0.12 * RATE))
    for i in range(fade):                                   # soft tail, no click at the cut
        clip[len(clip) - fade + i] *= 0.5 * (1 + math.cos(math.pi * i / fade))
    hit = max(range(len(clip)), key=lambda i: abs(clip[i]))
    with wave.open(str(root / 'sfx' / f'{name}.wav'), 'wb') as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(RATE)
        w.writeframes(b''.join(int(max(-1, min(1, x)) * 32767).to_bytes(2, 'little', signed=True) for x in clip))
    meta[name] = {'take': take, 'seconds': round(len(clip) / RATE, 3), 'hit': round(hit / RATE, 3)}
    print(f'{name:9} {take:11} {len(clip)/RATE:5.2f}s hit {hit/RATE*1000:4.0f}ms')
(root / 'sfx' / 'sfx.json').write_text(json.dumps(meta, indent=1) + '\n')
