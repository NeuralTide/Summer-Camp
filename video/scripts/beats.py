"""Tempo, beat phase and the drop for a music file: onset-strength envelope,
autocorrelation for the period, then the phase that best lines up with it."""
import array, math, subprocess, sys
RATE, HOP = 22050, 256
def analyse(path):
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', path, '-ac', '1', '-ar', str(RATE), '-f', 'f32le', '-'], capture_output=True, check=True).stdout
    a = array.array('f'); a.frombytes(raw)
    frames = len(a) // HOP
    energy = [math.sqrt(sum(x * x for x in a[i * HOP:(i + 1) * HOP]) / HOP) for i in range(frames)]
    loud = [math.log1p(1000 * e) for e in energy]
    onset = [max(0.0, loud[i] - loud[i - 1]) for i in range(1, frames)]
    fr = RATE / HOP
    best = max(((sum(onset[i] * onset[i + lag] for i in range(len(onset) - lag)), lag) for lag in range(int(fr * 60 / 160), int(fr * 60 / 80))))
    lag = best[1]
    # refine to fractional lag via neighbours
    def ac(l): return sum(onset[i] * onset[i + l] for i in range(len(onset) - l))
    y0, y1, y2 = ac(lag - 1), ac(lag), ac(lag + 1)
    period = lag + 0.5 * (y0 - y2) / (y0 - 2 * y1 + y2 or 1)
    bpm = 60 * fr / period
    phase = max(((sum(onset[int(p + k * period)] for k in range(int((len(onset) - p) / period))), p) for p in [i * 0.25 for i in range(int(period * 4))]))[1]
    # Drop: first one-second window whose loudness reaches 70% of the track's typical full level.
    win = int(fr)
    levels = [sum(energy[i:i + win]) / win for i in range(0, frames - win)]
    full = sorted(levels)[int(len(levels) * 0.7)]
    drop = next(i for i, v in enumerate(levels) if v >= 0.7 * full) / fr
    return bpm, (phase + 1) / fr, drop, len(a) / RATE
if __name__ == '__main__':
    for p in sys.argv[1:]:
        bpm, first, drop, dur = analyse(p)
        print(f'{p}: {bpm:6.2f} BPM, first beat {first:5.3f}s, drop ~{drop:4.1f}s, {dur:4.1f}s')
