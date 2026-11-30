"""Turn the raw ElevenLabs downloads into the shipped clips and manifest.

Usage: python3 -I process.py <raw_dir> <prompts.json> <assets_dir>

<raw_dir> holds one <cue>.mp3 per cue as downloaded. For each cue in
prompts.json this writes <assets_dir>/sfx/<cue>.ogg, then
<assets_dir>/manifest.json. Needs ffmpeg (with libvorbis) and numpy.

Per clip:
  1. decode to mono 44.1 kHz with a 60 Hz high-pass (removes rumble/DC);
  2. trim leading audio below -40 dB of peak and trailing audio below -50 dB
     of peak, keeping 3 ms before the onset and 10 ms after the tail;
  3. 2 ms fade-in, 20 ms raised-cosine fade-out;
  4. one gain: integrated loudness to -16 LUFS, unless that would put true
     peak above -1.2 dBTP, in which case the clip is peak-limited instead
     (short percussive clips end up quieter than -16 LUFS by design);
  5. encode OGG Vorbis q5, decode it again and, if the codec pushed true peak
     above -1 dBTP, lower the gain and re-encode.
Loudness is measured with ffmpeg's ebur128 filter on the clip padded with
0.5 s of silence either side, since EBU R128 blocks are 400 ms long.
"""
import json, os, re, subprocess, sys
import numpy as np

SR = 44100
TARGET_LUFS = -16.0
CEIL_DBTP = -1.2
MAX_DBTP = -1.0


def decode(path, highpass=True):
    af = ["-af", "highpass=f=60"] if highpass else []
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-ac", "1", "-ar", str(SR), *af,
                          "-f", "f32le", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, dtype=np.float32).astype(np.float64)


def measure(x):
    pad = np.zeros(int(0.5 * SR))
    y = np.concatenate([pad, x, pad]).astype(np.float32)
    p = subprocess.run(["ffmpeg", "-hide_banner", "-nostats", "-f", "f32le", "-ar", str(SR), "-ac", "1", "-i", "-",
                        "-af", "ebur128=peak=true", "-f", "null", "-"], input=y.tobytes(), capture_output=True, check=True)
    err = p.stderr.decode()
    summary = err[err.rfind("Summary:"):]
    i = float(re.search(r"I:\s+(-?[\d.]+|-inf) LUFS", summary).group(1))
    tp = float(re.search(r"Peak:\s+(-?[\d.]+|-inf) dBFS", summary).group(1))
    return i, tp


def trim(x):
    a = np.abs(x)
    peak = a.max()
    start = int(np.argmax(a > peak * 10 ** (-40 / 20)))
    end = len(a) - int(np.argmax(a[::-1] > peak * 10 ** (-50 / 20)))
    start = max(0, start - int(0.003 * SR))
    end = min(len(x), end + int(0.010 * SR))
    y = x[start:end].copy()
    fi, fo = int(0.002 * SR), min(int(0.020 * SR), len(y) // 4)
    y[:fi] *= np.linspace(0, 1, fi)
    y[-fo:] *= 0.5 * (1 + np.cos(np.linspace(0, np.pi, fo)))
    return y


def encode(x, gain, ogg):
    wav = ogg + ".tmp.wav"
    pcm = (np.clip(x * 10 ** (gain / 20), -1, 1) * 32767).astype("<i2")
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ar", str(SR), "-ac", "1", "-i", "-", wav],
                   input=pcm.tobytes(), check=True)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", wav, "-c:a", "libvorbis", "-q:a", "5",
                    "-map_metadata", "-1", ogg], check=True)
    os.remove(wav)


def main():
    raw_dir, prompts_path, assets_dir = sys.argv[1:4]
    with open(prompts_path) as f:
        prompts = json.load(f)
    os.makedirs(os.path.join(assets_dir, "sfx"), exist_ok=True)
    cues = []
    for p in prompts["cues"]:
        cue = p["id"]
        x = trim(decode(os.path.join(raw_dir, cue + ".mp3")))
        i, tp = measure(x)
        gain = min(TARGET_LUFS - i, CEIL_DBTP - tp)
        ogg = os.path.join(assets_dir, "sfx", cue + ".ogg")
        for _ in range(4):
            encode(x, gain, ogg)
            out_i, out_tp = measure(decode(ogg, highpass=False))
            if out_tp <= MAX_DBTP:
                break
            gain -= out_tp - MAX_DBTP + 0.2
        entry = {
            "id": cue,
            "file": "sfx/" + cue + ".ogg",
            "prompt": p["prompt"],
            "duration_s": round(len(x) / SR, 3),
            "loudness_lufs": round(out_i, 1),
            "true_peak_dbtp": round(out_tp, 1),
            "source": {
                "provider": "ElevenLabs",
                "model": prompts["model"],
                "generation_id": p["generation_id"],
                "requested_duration_s": p["requested_duration_s"],
                "prompt_influence": p["prompt_influence"],
            },
            "generated_at": p["generated_at"],
        }
        if "note" in p:
            entry["note"] = p["note"]
        cues.append(entry)
        print(cue, entry["duration_s"], entry["loudness_lufs"], entry["true_peak_dbtp"])
    manifest = {
        "about": "Summer Camp UI sound effects. Generated once with ElevenLabs Sound Effects and processed by "
                 "crates/camp-sfx/tools/process.py (mono 44.1 kHz, trimmed, -16 LUFS or peak-limited to -1 dBTP, "
                 "OGG Vorbis q5). See LICENSE-NOTES.md before reusing these files.",
        "license": "See LICENSE-NOTES.md. Not covered by the repository's MIT licence.",
        "cues": cues,
    }
    with open(os.path.join(assets_dir, "manifest.json"), "w") as f:
        json.dump(manifest, f, indent=2)
        f.write("\n")


main()
