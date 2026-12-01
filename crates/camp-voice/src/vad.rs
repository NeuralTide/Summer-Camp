//! Voice activity detection and end-of-utterance detection.
//!
//! [`EnergyVad`] classifies 20 ms frames by loudness against an adaptive
//! noise floor, with the zero-crossing rate used to demand more energy from
//! hiss-like frames. [`UtteranceDetector`] adds onset debouncing, pre-roll,
//! a silence hangover to find the end of a turn, and a length cap.
//!
//! Why not Silero or WebRTC VAD: Silero needs an ONNX runtime (`ort` ships
//! native binaries per platform, tens of MB, and its build downloads them),
//! and the `webrtc-vad` crate wraps unmaintained C. Both are better in heavy
//! noise; for a learner at a desk with a headset this detector is enough,
//! and [`FrameClassifier`] is the seam to swap one in later.

/// Capture rate everything in this module assumes.
pub const SAMPLE_RATE: u32 = 16_000;
/// 20 ms at 16 kHz.
pub const FRAME_SAMPLES: usize = 320;
const FRAME_MS: u32 = 20;

/// Decides whether one 20 ms frame holds speech.
pub trait FrameClassifier: Send {
    fn is_speech(&mut self, frame: &[f32]) -> bool;
    /// Raise (or, with 0, restore) the bar for speech, e.g. while the
    /// teacher's voice is playing and may bleed into the microphone.
    fn set_extra_margin_db(&mut self, db: f32);
}

#[derive(Debug, Clone)]
pub struct EnergyVad {
    threshold_db: f32,
    extra_margin_db: f32,
    noise_db: f32,
    calibrating_frames: u32,
    /// Absolute floor: quieter than this is never speech.
    pub min_level_db: f32,
}

impl EnergyVad {
    pub fn new(threshold_db: f32) -> Self {
        Self {
            threshold_db,
            extra_margin_db: 0.0,
            noise_db: -60.0,
            calibrating_frames: 10, // 200 ms
            min_level_db: -50.0,
        }
    }

    pub fn noise_floor_db(&self) -> f32 {
        self.noise_db
    }
}

/// RMS level in dBFS.
pub fn level_db(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return -100.0;
    }
    let mean_sq = frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32;
    10.0 * (mean_sq + 1e-12).log10()
}

/// Fraction of adjacent samples that change sign.
pub fn zero_crossing_rate(frame: &[f32]) -> f32 {
    if frame.len() < 2 {
        return 0.0;
    }
    let crossings = frame
        .windows(2)
        .filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0))
        .count();
    crossings as f32 / (frame.len() - 1) as f32
}

impl FrameClassifier for EnergyVad {
    fn is_speech(&mut self, frame: &[f32]) -> bool {
        let level = level_db(frame);
        if self.calibrating_frames > 0 {
            self.calibrating_frames -= 1;
            // Track the floor quickly while calibrating.
            self.noise_db = if self.calibrating_frames == 9 {
                level
            } else {
                0.6 * self.noise_db + 0.4 * level
            };
            return false;
        }
        let zcr = zero_crossing_rate(frame);
        // Voiced speech sits well under 0.25; broadband hiss near 0.5.
        let hiss_penalty = if zcr > 0.3 { 6.0 } else { 0.0 };
        let needed = self.noise_db + self.threshold_db + self.extra_margin_db + hiss_penalty;
        let speech = level > needed && level > self.min_level_db;
        // Adapt: fast toward quieter levels, slow toward louder ones, and
        // only slightly while speech is present so a long turn does not
        // become the new floor.
        let alpha = if speech {
            0.002
        } else if level < self.noise_db {
            0.2
        } else {
            0.03
        };
        self.noise_db += alpha * (level - self.noise_db);
        self.noise_db = self.noise_db.max(-90.0);
        speech
    }

    fn set_extra_margin_db(&mut self, db: f32) {
        self.extra_margin_db = db.max(0.0);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum VadEvent {
    SpeechStarted,
    /// The utterance ended; `audio` is 16 kHz mono including pre-roll.
    SpeechEnded {
        audio: Vec<f32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UtteranceParams {
    pub min_speech_ms: u32,
    pub end_silence_ms: u32,
    pub pre_roll_ms: u32,
    pub max_utterance_ms: u32,
}

impl From<&crate::config::TurnConfig> for UtteranceParams {
    fn from(t: &crate::config::TurnConfig) -> Self {
        Self {
            min_speech_ms: t.min_speech_ms,
            end_silence_ms: t.end_silence_ms,
            pre_roll_ms: t.pre_roll_ms,
            max_utterance_ms: t.max_utterance_ms,
        }
    }
}

enum State {
    Silence,
    /// Consecutive speech frames seen so far, and how many quiet frames
    /// interrupted them (one short gap is tolerated).
    Onset {
        speech: u32,
        gaps: u32,
    },
    Speaking {
        silent: u32,
    },
}

/// Feeds 16 kHz audio through a [`FrameClassifier`] and reports turns.
pub struct UtteranceDetector {
    classifier: Box<dyn FrameClassifier>,
    params: UtteranceParams,
    state: State,
    pending: Vec<f32>,
    /// Recent frames kept for pre-roll.
    history: std::collections::VecDeque<Vec<f32>>,
    utterance: Vec<f32>,
}

impl UtteranceDetector {
    pub fn new(classifier: Box<dyn FrameClassifier>, params: UtteranceParams) -> Self {
        Self {
            classifier,
            params,
            state: State::Silence,
            pending: Vec::new(),
            history: Default::default(),
            utterance: Vec::new(),
        }
    }

    pub fn energy(threshold_db: f32, params: UtteranceParams) -> Self {
        Self::new(Box::new(EnergyVad::new(threshold_db)), params)
    }

    pub fn set_extra_margin_db(&mut self, db: f32) {
        self.classifier.set_extra_margin_db(db);
    }

    pub fn in_speech(&self) -> bool {
        matches!(self.state, State::Speaking { .. })
    }

    /// Drop any utterance in progress.
    pub fn reset(&mut self) {
        self.state = State::Silence;
        self.utterance.clear();
        self.pending.clear();
    }

    fn frames(ms: u32) -> u32 {
        ms.div_ceil(FRAME_MS)
    }

    /// Feed captured samples; returns any turn events they complete.
    pub fn push(&mut self, samples: &[f32]) -> Vec<VadEvent> {
        self.pending.extend_from_slice(samples);
        let mut events = Vec::new();
        let mut offset = 0;
        while self.pending.len() - offset >= FRAME_SAMPLES {
            let frame = self.pending[offset..offset + FRAME_SAMPLES].to_vec();
            offset += FRAME_SAMPLES;
            if let Some(ev) = self.frame(frame) {
                events.push(ev);
            }
        }
        self.pending.drain(..offset);
        events
    }

    fn frame(&mut self, frame: Vec<f32>) -> Option<VadEvent> {
        let speech = self.classifier.is_speech(&frame);
        let p = self.params;
        match &mut self.state {
            State::Silence => {
                if speech {
                    self.state = State::Onset { speech: 1, gaps: 0 };
                }
            }
            State::Onset { speech: n, gaps } => {
                if speech {
                    *n += 1;
                } else {
                    *gaps += 1;
                }
                if *gaps > 1 {
                    self.state = State::Silence;
                } else if *n >= Self::frames(p.min_speech_ms).max(1) {
                    // Speech confirmed: start from the pre-roll.
                    self.utterance.clear();
                    for f in &self.history {
                        self.utterance.extend_from_slice(f);
                    }
                    self.utterance.extend_from_slice(&frame);
                    self.history.clear();
                    self.state = State::Speaking { silent: 0 };
                    return Some(VadEvent::SpeechStarted);
                }
            }
            State::Speaking { silent } => {
                self.utterance.extend_from_slice(&frame);
                *silent = if speech { 0 } else { *silent + 1 };
                let too_long = self.utterance.len() as u64 * 1000 / SAMPLE_RATE as u64
                    >= p.max_utterance_ms as u64;
                if *silent >= Self::frames(p.end_silence_ms) || too_long {
                    // Keep ~200 ms of the trailing silence; drop the rest.
                    let trailing = (*silent as usize).saturating_sub(10) * FRAME_SAMPLES;
                    let keep = self.utterance.len().saturating_sub(trailing);
                    self.utterance.truncate(keep);
                    self.state = State::Silence;
                    return Some(VadEvent::SpeechEnded {
                        audio: std::mem::take(&mut self.utterance),
                    });
                }
                return None;
            }
        }
        // Not speaking: remember the frame for pre-roll.
        self.history.push_back(frame);
        let keep = Self::frames(p.pre_roll_ms).max(1) as usize
            + Self::frames(p.min_speech_ms) as usize
            + 2;
        while self.history.len() > keep {
            self.history.pop_front();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> UtteranceParams {
        UtteranceParams {
            min_speech_ms: 100,
            end_silence_ms: 500,
            pre_roll_ms: 200,
            max_utterance_ms: 10_000,
        }
    }

    /// Deterministic pseudo-random noise in -amp..amp.
    fn noise(n: usize, amp: f32, seed: &mut u32) -> Vec<f32> {
        (0..n)
            .map(|_| {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                (*seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
            })
            .collect()
    }

    /// A vowel-like signal: 150 Hz fundamental plus harmonics.
    fn voiced(n: usize, amp: f32) -> Vec<f32> {
        (0..n)
            .map(|i| {
                let t = i as f32 / SAMPLE_RATE as f32;
                let f = 150.0 * std::f32::consts::TAU * t;
                amp * (f.sin() + 0.5 * (2.0 * f).sin() + 0.25 * (3.0 * f).sin()) / 1.75
            })
            .collect()
    }

    fn ms(n: u32) -> usize {
        (SAMPLE_RATE * n / 1000) as usize
    }

    #[test]
    fn detects_one_utterance_in_noise() {
        let mut seed = 7;
        let mut d = UtteranceDetector::energy(12.0, params());
        let mut signal = noise(ms(1000), 0.003, &mut seed);
        let speech = voiced(ms(1200), 0.3);
        for (i, s) in speech.iter().enumerate() {
            signal.push(s + noise(1, 0.003, &mut seed)[0] * (i % 2) as f32);
        }
        signal.extend(noise(ms(1500), 0.003, &mut seed));
        let mut events = vec![];
        for block in signal.chunks(512) {
            events.extend(d.push(block));
        }
        assert_eq!(
            events.len(),
            2,
            "{:?}",
            events
                .iter()
                .map(|e| matches!(e, VadEvent::SpeechStarted))
                .collect::<Vec<_>>()
        );
        assert_eq!(events[0], VadEvent::SpeechStarted);
        let VadEvent::SpeechEnded { audio } = &events[1] else {
            panic!()
        };
        let dur = audio.len() as u32 * 1000 / SAMPLE_RATE;
        // 1200 ms of speech, plus pre-roll and ~200 ms of kept tail.
        assert!((1200..=1800).contains(&dur), "utterance was {dur} ms");
    }

    #[test]
    fn steady_noise_and_clicks_are_not_speech() {
        let mut seed = 42;
        let mut d = UtteranceDetector::energy(12.0, params());
        let mut signal = noise(ms(3000), 0.05, &mut seed);
        // A 20 ms click is shorter than min_speech_ms.
        for s in &mut signal[ms(1500)..ms(1520)] {
            *s = 0.8;
        }
        let events: Vec<_> = signal.chunks(320).flat_map(|b| d.push(b)).collect();
        assert!(events.is_empty(), "{events:?}");
    }

    #[test]
    fn short_pause_does_not_end_the_turn() {
        let mut d = UtteranceDetector::energy(12.0, params());
        let mut signal = vec![0.0; ms(500)];
        signal.extend(voiced(ms(600), 0.3));
        signal.extend(vec![0.0; ms(300)]); // under end_silence_ms
        signal.extend(voiced(ms(600), 0.3));
        signal.extend(vec![0.0; ms(800)]);
        let events: Vec<_> = signal.chunks(160).flat_map(|b| d.push(b)).collect();
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn barge_in_margin_ignores_quiet_bleed() {
        let mut d = UtteranceDetector::energy(12.0, params());
        d.push(&noise(ms(500), 0.002, &mut 3));
        d.set_extra_margin_db(15.0);
        // Speaker bleed ~16 dB over the floor: ignored with the margin.
        let quiet = voiced(ms(800), 0.02);
        assert!(d.push(&quiet).is_empty());
        // The learner talking over it is far louder.
        let events = d.push(&voiced(ms(400), 0.5));
        assert_eq!(events, vec![VadEvent::SpeechStarted]);
    }

    #[test]
    fn max_length_cuts_a_turn() {
        let p = UtteranceParams {
            max_utterance_ms: 1000,
            ..params()
        };
        let mut d = UtteranceDetector::energy(12.0, p);
        let mut signal = vec![0.0; ms(300)];
        signal.extend(voiced(ms(3000), 0.3));
        let events: Vec<_> = signal.chunks(320).flat_map(|b| d.push(b)).collect();
        assert!(
            events
                .iter()
                .filter(|e| matches!(e, VadEvent::SpeechEnded { .. }))
                .count()
                >= 2
        );
    }
}
