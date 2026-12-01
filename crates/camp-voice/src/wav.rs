//! Just enough WAV and resampling for talking to speech servers.

use crate::error::{Result, VoiceError};

/// Mono audio at a known sample rate, samples in -1.0..=1.0.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioClip {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl AudioClip {
    pub fn duration_ms(&self) -> u64 {
        if self.sample_rate == 0 {
            return 0;
        }
        self.samples.len() as u64 * 1000 / self.sample_rate as u64
    }
}

/// 16-bit PCM mono WAV, the format every transcription server accepts.
pub fn encode_wav_i16(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Decode a WAV file to mono. Accepts 8/16/24/32-bit integer PCM and 32/64-bit
/// float, any channel count (averaged), and the bogus `data` sizes streaming
/// servers write (0 or 0xFFFFFFFF), in which case the rest of the file is data.
pub fn decode_wav(bytes: &[u8]) -> Result<AudioClip> {
    let bad = |m: &str| VoiceError::Protocol(format!("not a WAV file the player understands: {m}"));
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(bad("missing RIFF/WAVE header"));
    }
    let mut pos = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = pos + 8;
        if id == b"fmt " {
            if body + 16 > bytes.len() {
                return Err(bad("short fmt chunk"));
            }
            let b = &bytes[body..];
            let mut format = u16::from_le_bytes([b[0], b[1]]);
            let channels = u16::from_le_bytes([b[2], b[3]]);
            let rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            let bits = u16::from_le_bytes([b[14], b[15]]);
            if format == 0xFFFE && size >= 26 && body + 26 <= bytes.len() {
                // WAVE_FORMAT_EXTENSIBLE: the real format is the subformat GUID's first two bytes.
                format = u16::from_le_bytes([b[24], b[25]]);
            }
            fmt = Some((format, channels, rate, bits));
        } else if id == b"data" {
            let (format, channels, rate, bits) = fmt.ok_or_else(|| bad("data before fmt"))?;
            let end = if size == 0 || size == u32::MAX as usize || body + size > bytes.len() {
                bytes.len()
            } else {
                body + size
            };
            let samples = decode_samples(&bytes[body..end], format, channels.max(1), bits)
                .ok_or_else(|| bad(&format!("format {format}, {bits}-bit")))?;
            return Ok(AudioClip {
                samples,
                sample_rate: rate,
            });
        }
        pos = body + size + (size & 1);
    }
    Err(bad("no data chunk"))
}

fn decode_samples(data: &[u8], format: u16, channels: u16, bits: u16) -> Option<Vec<f32>> {
    let width = (bits as usize).div_ceil(8);
    let frame = width * channels as usize;
    if width == 0 || frame == 0 {
        return None;
    }
    let read = |s: &[u8]| -> Option<f32> {
        Some(match (format, bits) {
            (1, 8) => (s[0] as f32 - 128.0) / 128.0,
            (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
            (1, 32) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
            (3, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            (3, 64) => f64::from_le_bytes(s[..8].try_into().ok()?) as f32,
            _ => return None,
        })
    };
    let mut out = Vec::with_capacity(data.len() / frame);
    for f in data.chunks_exact(frame) {
        let mut acc = 0.0;
        for c in f.chunks_exact(width) {
            acc += read(c)?;
        }
        out.push(acc / channels as f32);
    }
    Some(out)
}

/// Raw little-endian signed 16-bit mono PCM, as `response_format: "pcm"` returns.
pub fn decode_pcm_i16(bytes: &[u8], sample_rate: u32) -> AudioClip {
    AudioClip {
        samples: bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
            .collect(),
        sample_rate,
    }
}

/// Linear-interpolation resampler that keeps its phase across calls, so a
/// capture stream can be converted block by block without clicks.
#[derive(Debug, Clone)]
pub struct Resampler {
    from: u32,
    to: u32,
    /// Position of the next output sample, in input samples, relative to `last`.
    pos: f64,
    last: Option<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            from,
            to,
            pos: 0.0,
            last: None,
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.from == self.to {
            out.extend_from_slice(input);
            return;
        }
        if input.is_empty() {
            return;
        }
        let step = self.from as f64 / self.to as f64;
        // Virtual buffer: [last, input...]; index 0 is `last` when present.
        let offset = if self.last.is_some() { 1.0 } else { 0.0 };
        let at = |i: usize| -> f32 {
            match self.last {
                Some(l) if i == 0 => l,
                Some(_) => input[i - 1],
                None => input[i],
            }
        };
        let len = input.len() + offset as usize;
        let mut p = self.pos;
        while p + 1.0 < len as f64 {
            let i = p.floor() as usize;
            let frac = (p - i as f64) as f32;
            out.push(at(i) + (at(i + 1) - at(i)) * frac);
            p += step;
        }
        // Rebase so the last input sample becomes index 0 next time.
        self.pos = p - (len - 1) as f64;
        self.last = input.last().copied();
    }
}

/// Resample a whole clip at once.
pub fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    let mut r = Resampler::new(from, to);
    let mut out = Vec::with_capacity(samples.len() * to as usize / from.max(1) as usize + 1);
    r.process(samples, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip() {
        let s: Vec<f32> = (0..160).map(|i| (i as f32 / 10.0).sin() * 0.5).collect();
        let clip = decode_wav(&encode_wav_i16(&s, 16_000)).unwrap();
        assert_eq!(clip.sample_rate, 16_000);
        assert_eq!(clip.samples.len(), 160);
        for (a, b) in s.iter().zip(&clip.samples) {
            assert!((a - b).abs() < 1e-3);
        }
    }

    #[test]
    fn streaming_wav_with_bogus_size() {
        let mut bytes = encode_wav_i16(&[0.25; 100], 24_000);
        bytes[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode_wav(&bytes).unwrap().samples.len(), 100);
    }

    #[test]
    fn resampler_is_continuous_across_blocks() {
        let input: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.01).sin()).collect();
        let whole = resample(&input, 48_000, 16_000);
        let mut r = Resampler::new(48_000, 16_000);
        let mut blocks = vec![];
        for c in input.chunks(333) {
            r.process(c, &mut blocks);
        }
        assert!((whole.len() as i64 - 1600).abs() <= 1);
        assert!((blocks.len() as i64 - whole.len() as i64).abs() <= 1);
        for (a, b) in whole.iter().zip(&blocks) {
            assert!((a - b).abs() < 1e-4);
        }
    }
}
