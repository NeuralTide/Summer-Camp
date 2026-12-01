//! Audio in and out, behind traits so nothing above this needs hardware.
//!
//! - [`AudioSource`] delivers 16 kHz mono capture blocks.
//! - [`AudioSink`] drives a [`Player`]: a queue of clips the device pulls
//!   from, which can be appended to while playing, interrupted at once (with
//!   a 10 ms fade, no click), and reports when each clip starts and ends.
//! - [`cpal_backend`] implements both on real devices (feature `device`);
//!   [`PushSource`] and [`VirtualSink`] implement them in memory for tests.

use crate::error::Result;
use crate::wav::{AudioClip, resample};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type SampleCallback = Box<dyn FnMut(&[f32]) + Send + 'static>;

pub trait AudioSource: Send {
    /// Start capturing. `on_samples` runs on the audio thread with 16 kHz
    /// mono blocks; it must not block.
    fn start(&mut self, on_samples: SampleCallback) -> Result<()>;
    fn stop(&mut self);
}

pub trait AudioSink: Send {
    /// Start pulling audio from `player` until [`AudioSink::stop`].
    fn start(&mut self, player: Player) -> Result<()>;
    fn stop(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEvent {
    /// The first sample of clip `id` reached the device.
    Started(u64),
    /// The last sample of clip `id` reached the device.
    Finished(u64),
    /// The queue ran dry after playing something.
    Drained,
}

struct Segment {
    id: u64,
    samples: Vec<f32>,
    pos: usize,
    started: bool,
}

struct Inner {
    queue: VecDeque<Segment>,
    rate: u32,
    volume: f32,
    /// Samples left in an interrupt fade-out, and its length.
    fade: Option<(usize, usize)>,
    was_playing: bool,
    events: Option<flume::Sender<PlaybackEvent>>,
}

/// A playback queue shared between the session and the device callback.
#[derive(Clone)]
pub struct Player {
    inner: Arc<Mutex<Inner>>,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                queue: VecDeque::new(),
                rate: 48_000,
                volume: 1.0,
                fade: None,
                was_playing: false,
                events: None,
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where to send [`PlaybackEvent`]s.
    pub fn set_event_sender(&self, tx: flume::Sender<PlaybackEvent>) {
        self.lock().events = Some(tx);
    }

    /// Set by the sink when it opens the device. Clips appended later are
    /// resampled to this rate.
    pub fn set_output_rate(&self, rate: u32) {
        self.lock().rate = rate.max(1);
    }

    pub fn output_rate(&self) -> u32 {
        self.lock().rate
    }

    pub fn set_volume(&self, volume: f32) {
        self.lock().volume = volume.clamp(0.0, 1.0);
    }

    pub fn volume(&self) -> f32 {
        self.lock().volume
    }

    /// Queue a clip behind whatever is playing.
    pub fn append(&self, id: u64, clip: &AudioClip) {
        let rate = self.output_rate();
        let samples = resample(&clip.samples, clip.sample_rate.max(1), rate);
        self.lock().queue.push_back(Segment {
            id,
            samples,
            pos: 0,
            started: false,
        });
    }

    pub fn is_playing(&self) -> bool {
        let g = self.lock();
        !g.queue.is_empty()
    }

    /// Queued audio not yet played, in milliseconds.
    pub fn queued_ms(&self) -> u64 {
        let g = self.lock();
        let n: usize = g.queue.iter().map(|s| s.samples.len() - s.pos).sum();
        n as u64 * 1000 / g.rate as u64
    }

    /// Stop now: fade the current clip out over 10 ms and drop the rest.
    /// Returns whether anything was playing.
    pub fn interrupt(&self) -> bool {
        let mut g = self.lock();
        if g.queue.is_empty() {
            return false;
        }
        let fade_len = (g.rate / 100) as usize;
        let mut current = g.queue.pop_front().expect("checked non-empty");
        g.queue.clear();
        if current.started {
            let end = (current.pos + fade_len).min(current.samples.len());
            current.samples.truncate(end);
            g.fade = Some((end - current.pos, end - current.pos));
            g.queue.push_back(current);
        }
        true
    }

    /// Fill an interleaved device buffer. Called from the audio thread.
    pub fn fill(&self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let mut g = self.lock();
        let volume = g.volume;
        let mut events = Vec::new();
        for frame in out.chunks_mut(channels) {
            let mut sample = 0.0;
            while let Some(seg) = g.queue.front_mut() {
                if !seg.started {
                    seg.started = true;
                    events.push(PlaybackEvent::Started(seg.id));
                }
                if seg.pos < seg.samples.len() {
                    sample = seg.samples[seg.pos];
                    seg.pos += 1;
                    break;
                }
                let id = seg.id;
                g.queue.pop_front();
                events.push(PlaybackEvent::Finished(id));
            }
            if let Some((left, len)) = g.fade.as_mut() {
                sample *= *left as f32 / *len as f32;
                *left = left.saturating_sub(1);
                if *left == 0 {
                    g.fade = None;
                }
            }
            let v = sample * volume;
            for s in frame.iter_mut() {
                *s = v;
            }
        }
        // A clip that ended exactly at the buffer edge.
        while g
            .queue
            .front()
            .is_some_and(|s| s.started && s.pos >= s.samples.len())
        {
            let id = g.queue.pop_front().expect("checked").id;
            events.push(PlaybackEvent::Finished(id));
        }
        let playing = !g.queue.is_empty();
        if g.was_playing && !playing {
            events.push(PlaybackEvent::Drained);
        }
        g.was_playing = playing;
        if let Some(tx) = &g.events {
            for e in events {
                let _ = tx.send(e);
            }
        }
    }
}

/// An in-memory microphone: whatever is pushed through its handle is
/// delivered as capture.
pub struct PushSource {
    callback: Arc<Mutex<Option<SampleCallback>>>,
}

#[derive(Clone)]
pub struct PushSourceHandle {
    callback: Arc<Mutex<Option<SampleCallback>>>,
}

impl PushSource {
    pub fn new() -> (Self, PushSourceHandle) {
        let callback = Arc::new(Mutex::new(None));
        (
            Self {
                callback: callback.clone(),
            },
            PushSourceHandle { callback },
        )
    }
}

impl PushSourceHandle {
    /// Deliver 16 kHz mono samples. Returns false when capture is stopped.
    pub fn push(&self, samples: &[f32]) -> bool {
        let mut g = self.callback.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_mut() {
            Some(cb) => {
                for block in samples.chunks(320) {
                    cb(block);
                }
                true
            }
            None => false,
        }
    }
}

impl AudioSource for PushSource {
    fn start(&mut self, on_samples: SampleCallback) -> Result<()> {
        *self.callback.lock().unwrap_or_else(|e| e.into_inner()) = Some(on_samples);
        Ok(())
    }
    fn stop(&mut self) {
        *self.callback.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// A speaker that plays into nowhere on a timer thread, `speed` times faster
/// than real time. Everything it played is kept for inspection.
pub struct VirtualSink {
    rate: u32,
    speed: f32,
    stop: Option<flume::Sender<()>>,
    played: Arc<Mutex<Vec<f32>>>,
}

impl VirtualSink {
    pub fn new(rate: u32, speed: f32) -> Self {
        Self {
            rate,
            speed: speed.max(0.01),
            stop: None,
            played: Default::default(),
        }
    }

    /// Shared buffer of everything played so far (silence included).
    pub fn played(&self) -> Arc<Mutex<Vec<f32>>> {
        self.played.clone()
    }
}

impl AudioSink for VirtualSink {
    fn start(&mut self, player: Player) -> Result<()> {
        player.set_output_rate(self.rate);
        let (tx, rx) = flume::bounded::<()>(1);
        self.stop = Some(tx);
        let block = (self.rate / 100) as usize; // 10 ms
        let tick = Duration::from_secs_f32(0.01 / self.speed);
        let played = self.played.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0.0; block];
            while let Err(flume::RecvTimeoutError::Timeout) = rx.recv_timeout(tick) {
                player.fill(&mut buf, 1);
                played
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend_from_slice(&buf);
            }
        });
        Ok(())
    }

    fn stop(&mut self) {
        self.stop.take();
    }
}

impl Drop for VirtualSink {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(feature = "device")]
pub mod cpal_backend {
    //! Real microphones and speakers via cpal (ALSA/PulseAudio/PipeWire on
    //! Linux, WASAPI on Windows, CoreAudio on macOS).
    //!
    //! cpal streams are not `Send` on every platform, so each one lives on
    //! its own thread and is dropped there when stopped.

    use super::{AudioSink, AudioSource, Player, SampleCallback};
    use crate::error::{Result, VoiceError};
    use crate::vad::SAMPLE_RATE;
    use crate::wav::Resampler;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    fn audio_err(e: impl std::fmt::Display) -> VoiceError {
        VoiceError::Audio(e.to_string())
    }

    pub fn input_device_names() -> Vec<String> {
        cpal::default_host()
            .input_devices()
            .map(|it| {
                it.filter_map(|d| {
                    d.description()
                        .ok()
                        .map(|description| description.name().to_owned())
                })
                .collect()
            })
            .unwrap_or_default()
    }

    pub fn output_device_names() -> Vec<String> {
        cpal::default_host()
            .output_devices()
            .map(|it| {
                it.filter_map(|d| {
                    d.description()
                        .ok()
                        .map(|description| description.name().to_owned())
                })
                .collect()
            })
            .unwrap_or_default()
    }

    fn find_device(input: bool, name: Option<&str>) -> Result<cpal::Device> {
        let host = cpal::default_host();
        if let Some(name) = name {
            let mut devices = if input {
                host.input_devices()
            } else {
                host.output_devices()
            }
            .map_err(audio_err)?;
            if let Some(d) = devices.find(|d| {
                d.description()
                    .is_ok_and(|description| description.name() == name)
            }) {
                return Ok(d);
            }
        }
        let d = if input {
            host.default_input_device()
        } else {
            host.default_output_device()
        };
        d.ok_or_else(|| {
            VoiceError::Audio(format!(
                "no default {} device",
                if input { "input" } else { "output" }
            ))
        })
    }

    /// Runs `build` on a fresh thread, keeps the stream alive there until
    /// `stop` fires, and reports whether it started.
    fn spawn_stream<F>(build: F) -> Result<flume::Sender<()>>
    where
        F: FnOnce() -> Result<cpal::Stream> + Send + 'static,
    {
        let (ready_tx, ready_rx) = flume::bounded::<Result<()>>(1);
        let (stop_tx, stop_rx) = flume::bounded::<()>(1);
        std::thread::Builder::new()
            .name("camp-voice-audio".into())
            .spawn(move || {
                let stream = match build().and_then(|s| s.play().map(|_| s).map_err(audio_err)) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv();
                drop(stream);
            })
            .map_err(audio_err)?;
        ready_rx.recv().map_err(audio_err)??;
        Ok(stop_tx)
    }

    pub struct CpalSource {
        device: Option<String>,
        stop: Option<flume::Sender<()>>,
    }

    impl CpalSource {
        pub fn new(device: Option<String>) -> Self {
            Self { device, stop: None }
        }
    }

    impl AudioSource for CpalSource {
        fn start(&mut self, mut on_samples: SampleCallback) -> Result<()> {
            self.stop();
            let name = self.device.clone();
            let stop = spawn_stream(move || {
                let device = find_device(true, name.as_deref())?;
                let config = device.default_input_config().map_err(audio_err)?;
                let channels = config.channels() as usize;
                let mut resampler = Resampler::new(config.sample_rate(), SAMPLE_RATE);
                let mut mono = Vec::new();
                let mut out = Vec::new();
                let mut deliver = move |frames: &mut dyn Iterator<Item = f32>| {
                    mono.clear();
                    let mut acc = 0.0;
                    for (i, s) in frames.enumerate() {
                        acc += s;
                        if i % channels == channels - 1 {
                            mono.push(acc / channels as f32);
                            acc = 0.0;
                        }
                    }
                    out.clear();
                    resampler.process(&mono, &mut out);
                    if !out.is_empty() {
                        on_samples(&out);
                    }
                };
                let err = |e| eprintln!("camp-voice: input stream error: {e}");
                let stream_config: cpal::StreamConfig = config.into();
                let stream = match config.sample_format() {
                    cpal::SampleFormat::F32 => device.build_input_stream(
                        stream_config,
                        move |d: &[f32], _: &_| deliver(&mut d.iter().copied()),
                        err,
                        None,
                    ),
                    cpal::SampleFormat::I16 => device.build_input_stream(
                        stream_config,
                        move |d: &[i16], _: &_| deliver(&mut d.iter().map(|s| *s as f32 / 32768.0)),
                        err,
                        None,
                    ),
                    cpal::SampleFormat::U16 => device.build_input_stream(
                        stream_config,
                        move |d: &[u16], _: &_| {
                            deliver(&mut d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0))
                        },
                        err,
                        None,
                    ),
                    cpal::SampleFormat::I32 => device.build_input_stream(
                        stream_config,
                        move |d: &[i32], _: &_| {
                            deliver(&mut d.iter().map(|s| *s as f32 / 2_147_483_648.0))
                        },
                        err,
                        None,
                    ),
                    other => {
                        return Err(VoiceError::Audio(format!(
                            "unsupported input format {other}"
                        )));
                    }
                };
                stream.map_err(audio_err)
            })?;
            self.stop = Some(stop);
            Ok(())
        }

        fn stop(&mut self) {
            if let Some(tx) = self.stop.take() {
                let _ = tx.send(());
            }
        }
    }

    impl Drop for CpalSource {
        fn drop(&mut self) {
            self.stop();
        }
    }

    pub struct CpalSink {
        device: Option<String>,
        stop: Option<flume::Sender<()>>,
    }

    impl CpalSink {
        pub fn new(device: Option<String>) -> Self {
            Self { device, stop: None }
        }
    }

    impl AudioSink for CpalSink {
        fn start(&mut self, player: Player) -> Result<()> {
            self.stop();
            let name = self.device.clone();
            let stop = spawn_stream(move || {
                let device = find_device(false, name.as_deref())?;
                let config = device.default_output_config().map_err(audio_err)?;
                let channels = config.channels() as usize;
                player.set_output_rate(config.sample_rate());
                let err = |e| eprintln!("camp-voice: output stream error: {e}");
                let stream_config: cpal::StreamConfig = config.into();
                let mut scratch: Vec<f32> = Vec::new();
                let stream = match config.sample_format() {
                    cpal::SampleFormat::F32 => device.build_output_stream(
                        stream_config,
                        move |d: &mut [f32], _: &_| player.fill(d, channels),
                        err,
                        None,
                    ),
                    cpal::SampleFormat::I16 => device.build_output_stream(
                        stream_config,
                        move |d: &mut [i16], _: &_| {
                            scratch.resize(d.len(), 0.0);
                            player.fill(&mut scratch, channels);
                            for (o, s) in d.iter_mut().zip(&scratch) {
                                *o = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                            }
                        },
                        err,
                        None,
                    ),
                    cpal::SampleFormat::U16 => device.build_output_stream(
                        stream_config,
                        move |d: &mut [u16], _: &_| {
                            scratch.resize(d.len(), 0.0);
                            player.fill(&mut scratch, channels);
                            for (o, s) in d.iter_mut().zip(&scratch) {
                                *o = ((s.clamp(-1.0, 1.0) + 1.0) * 32767.5) as u16;
                            }
                        },
                        err,
                        None,
                    ),
                    other => {
                        return Err(VoiceError::Audio(format!(
                            "unsupported output format {other}"
                        )));
                    }
                };
                stream.map_err(audio_err)
            })?;
            self.stop = Some(stop);
            Ok(())
        }

        fn stop(&mut self) {
            if let Some(tx) = self.stop.take() {
                let _ = tx.send(());
            }
        }
    }

    impl Drop for CpalSink {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(n: usize, v: f32, rate: u32) -> AudioClip {
        AudioClip {
            samples: vec![v; n],
            sample_rate: rate,
        }
    }

    #[test]
    fn plays_clips_in_order_with_events() {
        let p = Player::new();
        p.set_output_rate(1000);
        let (tx, rx) = flume::unbounded();
        p.set_event_sender(tx);
        p.append(1, &clip(5, 0.5, 1000));
        p.append(2, &clip(5, 0.25, 1000));
        let mut out = vec![0.0; 8];
        p.fill(&mut out, 1);
        assert_eq!(out, vec![0.5, 0.5, 0.5, 0.5, 0.5, 0.25, 0.25, 0.25]);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                PlaybackEvent::Started(1),
                PlaybackEvent::Finished(1),
                PlaybackEvent::Started(2)
            ]
        );
        let mut out = vec![0.0; 4];
        p.fill(&mut out, 1);
        assert_eq!(out, vec![0.25, 0.25, 0.0, 0.0]);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![PlaybackEvent::Finished(2), PlaybackEvent::Drained]
        );
    }

    #[test]
    fn volume_and_stereo() {
        let p = Player::new();
        p.set_output_rate(100);
        p.set_volume(0.5);
        p.append(1, &clip(2, 1.0, 100));
        let mut out = vec![0.0; 4];
        p.fill(&mut out, 2);
        assert_eq!(out, vec![0.5; 4]);
    }

    #[test]
    fn interrupt_fades_and_clears() {
        let p = Player::new();
        p.set_output_rate(1000); // fade = 10 samples
        p.append(1, &clip(100, 1.0, 1000));
        p.append(2, &clip(100, 1.0, 1000));
        let mut out = vec![0.0; 10];
        p.fill(&mut out, 1);
        assert!(p.interrupt());
        let mut out = vec![0.0; 20];
        p.fill(&mut out, 1);
        assert!(out[0] > 0.8 && out[0] <= 1.0);
        assert!(out[1..10].windows(2).all(|w| w[1] <= w[0]));
        assert!(out[10..].iter().all(|s| *s == 0.0));
        assert!(!p.is_playing());
        assert!(!p.interrupt());
    }

    #[test]
    fn appended_clips_are_resampled_to_the_device_rate() {
        let p = Player::new();
        p.set_output_rate(48_000);
        p.append(1, &clip(24_000, 0.1, 24_000));
        let ms = p.queued_ms();
        assert!((999..=1001).contains(&ms), "{ms}");
    }
}
