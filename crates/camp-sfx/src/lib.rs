//! Summer Camp's UI sound effects.
//!
//! A fixed set of short cues ([`Cue`]) is compiled into the binary, and a
//! small player ([`Sfx`]) plays them through the default output device with a
//! master volume, a mute switch and a per-cue cooldown, so a burst of events
//! (ten taps in a row, a crown and a level-up landing together) does not
//! stack into noise.
//!
//! The player never panics and never fails: with no audio device, or with
//! `CAMP_SFX_DISABLE` set in the environment, it stays silent and
//! [`Sfx::play`] returns [`PlayOutcome::Unavailable`].
//!
//! The clips were generated with ElevenLabs and are **not** under the
//! repository's MIT licence; see `assets/LICENSE-NOTES.md`.

use std::io::Cursor;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};

/// Declares the cue list once, so the enum, its ids, its embedded clip and its
/// playback settings cannot drift apart. The id is also the clip's file stem
/// in `assets/sfx/` and its `id` in `assets/manifest.json`.
macro_rules! cues {
    ($(
        $(#[$doc:meta])*
        $variant:ident = $id:literal, cooldown_ms: $cooldown:literal, gain_db: $gain:literal;
    )*) => {
        /// One sound effect from the shipped set.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Cue {
            $( $(#[$doc])* $variant, )*
        }

        impl Cue {
            /// Every cue, in declaration order (the same order as the manifest).
            pub const ALL: &'static [Cue] = &[$(Cue::$variant),*];

            /// Stable snake_case id: the clip's file stem and its manifest id.
            pub const fn id(self) -> &'static str {
                match self { $(Cue::$variant => $id,)* }
            }

            /// The embedded OGG Vorbis clip.
            pub fn bytes(self) -> &'static [u8] {
                match self {
                    $(Cue::$variant => include_bytes!(concat!("../assets/sfx/", $id, ".ogg")),)*
                }
            }

            /// Minimum time between two plays of this cue. A play inside the
            /// window is dropped, not queued.
            pub const fn cooldown(self) -> Duration {
                match self { $(Cue::$variant => Duration::from_millis($cooldown),)* }
            }

            /// Mix level applied on top of the master volume, in dB. The clips
            /// are normalised to the same loudness; this sets how prominent
            /// each one is in the app (taps sit under celebrations).
            pub const fn mix_gain_db(self) -> f32 {
                match self { $(Cue::$variant => $gain,)* }
            }
        }
    };
}

cues! {
    /// Pressing a button or choosing an answer.
    Tap = "tap", cooldown_ms: 40, gain_db: -4.0;
    /// Flipping a switch in settings, or selecting a chip in multi-select.
    Toggle = "toggle", cooldown_ms: 60, gain_db: -3.0;
    /// The answer was right.
    Correct = "correct", cooldown_ms: 250, gain_db: -2.0;
    /// The answer was wrong (gentle; not a buzzer).
    Wrong = "wrong", cooldown_ms: 250, gain_db: -3.0;
    /// Several right answers in a row, or the streak went up.
    Combo = "combo", cooldown_ms: 400, gain_db: -2.0;
    /// Results screen for a passed lesson.
    LessonComplete = "lesson_complete", cooldown_ms: 1500, gain_db: 0.0;
    /// Results screen for a lesson with every answer right first time. Play
    /// this instead of `LessonComplete`, not after it.
    PerfectLesson = "perfect_lesson", cooldown_ms: 1500, gain_db: 0.0;
    /// A crown was earned on a lesson.
    CrownEarned = "crown_earned", cooldown_ms: 1500, gain_db: 0.0;
    /// An XP milestone or daily goal was reached.
    LevelUp = "level_up", cooldown_ms: 1500, gain_db: -1.0;
    /// A heart was lost on a wrong answer.
    HeartLost = "heart_lost", cooldown_ms: 300, gain_db: -3.0;
    /// Hearts came back (refill timer or practice).
    HeartsRefilled = "hearts_refilled", cooldown_ms: 800, gain_db: -1.0;
    /// A node on the course path unlocked.
    UnlockNode = "unlock_node", cooldown_ms: 400, gain_db: 0.0;
    /// A flashcard turned over.
    CardFlip = "card_flip", cooldown_ms: 120, gain_db: -2.0;
    /// An item was picked up to drag (order, categorise).
    DragPickup = "drag_pickup", cooldown_ms: 80, gain_db: -4.0;
    /// A dragged item dropped into place.
    DropSnap = "drop_snap", cooldown_ms: 80, gain_db: -1.0;
    /// Two items in a match-pairs exercise were paired.
    MatchPair = "match_pair", cooldown_ms: 120, gain_db: -1.0;
    /// Moving between screens or lesson pages.
    PageTransition = "page_transition", cooldown_ms: 150, gain_db: -6.0;
    /// Something finished in the background, such as the agent finishing a build.
    Notification = "notification", cooldown_ms: 1000, gain_db: -3.0;
    /// The microphone started listening.
    MicOn = "mic_on", cooldown_ms: 150, gain_db: -6.0;
    /// The microphone stopped listening.
    MicOff = "mic_off", cooldown_ms: 150, gain_db: -6.0;
    /// Something failed (a request, a build, an import).
    Error = "error", cooldown_ms: 500, gain_db: -2.0;
}

impl Cue {
    /// Looks a cue up by its [`id`](Cue::id).
    pub fn from_id(id: &str) -> Option<Cue> {
        Cue::ALL.iter().copied().find(|cue| cue.id() == id)
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// What happened to a [`Sfx::play`] call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayOutcome {
    /// The cue started playing.
    Played,
    /// Sound is muted or the volume is zero.
    Muted,
    /// The same cue played less than [`Cue::cooldown`] ago.
    CoolingDown,
    /// No output device, sound disabled by environment, or the clip failed to
    /// decode.
    Unavailable,
}

/// The sound-effect player. Create one per app and keep it alive; dropping it
/// stops any sound still playing.
pub struct Sfx {
    output: Option<Output>,
    /// Master volume as `f32` bits, 0.0..=1.0.
    volume: AtomicU32,
    muted: AtomicBool,
    cooldowns: Mutex<Cooldowns>,
}

struct Output {
    sink: MixerDeviceSink,
    /// Decoded clips, indexed by [`Cue::index`]; `None` if one failed to decode.
    clips: Vec<Option<SamplesBuffer>>,
}

impl Sfx {
    /// Opens the default output device and decodes every clip. Falls back to a
    /// silent player if there is no device, opening it fails (or panics), or
    /// `CAMP_SFX_DISABLE` is set to anything but `0` or an empty string.
    pub fn new() -> Self {
        let disabled =
            std::env::var_os("CAMP_SFX_DISABLE").is_some_and(|v| !v.is_empty() && v != "0");
        if disabled {
            return Self::silent();
        }
        match open_default_sink() {
            Some(sink) => Self::with_output(Some(Output {
                sink,
                clips: Cue::ALL.iter().map(|&cue| decode(cue)).collect(),
            })),
            None => Self::silent(),
        }
    }

    /// A player with no output. Every call still goes through mute and
    /// cooldown, then reports [`PlayOutcome::Unavailable`].
    pub fn silent() -> Self {
        Self::with_output(None)
    }

    fn with_output(output: Option<Output>) -> Self {
        Self {
            output,
            volume: AtomicU32::new(1.0f32.to_bits()),
            muted: AtomicBool::new(false),
            cooldowns: Mutex::new(Cooldowns::default()),
        }
    }

    /// Whether an output device is open. False means every play is silent.
    pub fn has_output(&self) -> bool {
        self.output.is_some()
    }

    /// Plays `cue` unless muted, cooling down, or unavailable.
    pub fn play(&self, cue: Cue) -> PlayOutcome {
        self.play_at(cue, Instant::now())
    }

    fn play_at(&self, cue: Cue, now: Instant) -> PlayOutcome {
        let volume = self.volume();
        if self.is_muted() || volume <= 0.0 {
            return PlayOutcome::Muted;
        }
        // A poisoned lock only means another thread panicked mid-update; the
        // timestamps inside are still usable.
        let admitted = self
            .cooldowns
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .admit(cue, now);
        if !admitted {
            return PlayOutcome::CoolingDown;
        }
        let Some(output) = &self.output else {
            return PlayOutcome::Unavailable;
        };
        let Some(clip) = output.clips[cue.index()].clone() else {
            return PlayOutcome::Unavailable;
        };
        let amplitude = volume * 10f32.powf(cue.mix_gain_db() / 20.0);
        output.sink.mixer().add(clip.amplify(amplitude));
        PlayOutcome::Played
    }

    /// Master volume, 0.0..=1.0.
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    /// Sets the master volume. Values are clamped to 0.0..=1.0; NaN counts as
    /// 0. Applies to cues started afterwards.
    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_nan() {
            0.0
        } else {
            volume.clamp(0.0, 1.0)
        };
        self.volume.store(volume.to_bits(), Ordering::Relaxed);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    /// Mutes or unmutes. Muting does not cut off a cue already playing; cues
    /// are at most 1.5 s long.
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }
}

impl Default for Sfx {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Sfx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sfx")
            .field("has_output", &self.has_output())
            .field("volume", &self.volume())
            .field("muted", &self.is_muted())
            .finish_non_exhaustive()
    }
}

/// When each cue last played.
#[derive(Default)]
struct Cooldowns {
    last: Vec<Option<Instant>>,
}

impl Cooldowns {
    /// Records a play of `cue` at `now` and returns true, or returns false if
    /// it last played inside its cooldown window.
    fn admit(&mut self, cue: Cue, now: Instant) -> bool {
        if self.last.len() < Cue::ALL.len() {
            self.last.resize(Cue::ALL.len(), None);
        }
        let slot = &mut self.last[cue.index()];
        if let Some(last) = *slot
            && now.saturating_duration_since(last) < cue.cooldown()
        {
            return false;
        }
        *slot = Some(now);
        true
    }
}

fn open_default_sink() -> Option<MixerDeviceSink> {
    // Audio backends are platform code we do not control; a panic in one must
    // not take the app down for the sake of a click sound.
    let sink = std::panic::catch_unwind(|| DeviceSinkBuilder::open_default_sink().ok())
        .ok()
        .flatten();
    sink.map(|mut sink| {
        sink.log_on_drop(false);
        sink
    })
}

/// Decodes a cue's clip to samples, so a play is a cheap `Arc` clone rather
/// than a fresh decode.
fn decode(cue: Cue) -> Option<SamplesBuffer> {
    let decoder = Decoder::new(Cursor::new(cue.bytes())).ok()?;
    let channels = decoder.channels();
    let sample_rate = decoder.sample_rate();
    let samples: Vec<_> = decoder.collect();
    (!samples.is_empty()).then(|| SamplesBuffer::new(channels, sample_rate, samples))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_snake_case_and_round_trip() {
        let mut seen = HashSet::new();
        for &cue in Cue::ALL {
            let id = cue.id();
            assert!(seen.insert(id), "duplicate id {id}");
            assert!(
                id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{id} is not snake_case"
            );
            assert_eq!(Cue::from_id(id), Some(cue));
            assert_eq!(Cue::ALL[cue.index()], cue);
        }
        assert_eq!(Cue::from_id("nope"), None);
    }

    #[test]
    fn mix_gains_never_boost() {
        // Clips are peak-normalised to -1 dBTP; a positive gain would clip.
        for &cue in Cue::ALL {
            assert!(cue.mix_gain_db() <= 0.0, "{cue:?}");
        }
    }

    #[test]
    fn cooldown_drops_repeats_inside_the_window_only() {
        let mut cooldowns = Cooldowns::default();
        let t0 = Instant::now();
        assert!(cooldowns.admit(Cue::Tap, t0));
        assert!(!cooldowns.admit(Cue::Tap, t0 + Cue::Tap.cooldown() / 2));
        // Another cue is not blocked by this one.
        assert!(cooldowns.admit(Cue::Toggle, t0));
        assert!(cooldowns.admit(Cue::Tap, t0 + Cue::Tap.cooldown()));
        // A clock that steps backwards does not panic and counts as "too soon".
        assert!(!cooldowns.admit(Cue::Tap, t0));
    }

    #[test]
    fn silent_player_reports_unavailable_and_still_rate_limits() {
        let sfx = Sfx::silent();
        assert!(!sfx.has_output());
        let t0 = Instant::now();
        assert_eq!(sfx.play_at(Cue::Correct, t0), PlayOutcome::Unavailable);
        assert_eq!(sfx.play_at(Cue::Correct, t0), PlayOutcome::CoolingDown);
        for &cue in Cue::ALL {
            sfx.play(cue);
        }
    }

    #[test]
    fn mute_and_zero_volume_short_circuit_without_using_the_cooldown() {
        let sfx = Sfx::silent();
        let t0 = Instant::now();
        sfx.set_muted(true);
        assert_eq!(sfx.play_at(Cue::Tap, t0), PlayOutcome::Muted);
        sfx.set_muted(false);
        sfx.set_volume(0.0);
        assert_eq!(sfx.play_at(Cue::Tap, t0), PlayOutcome::Muted);
        sfx.set_volume(0.5);
        assert_eq!(sfx.play_at(Cue::Tap, t0), PlayOutcome::Unavailable);
    }

    #[test]
    fn volume_is_clamped() {
        let sfx = Sfx::silent();
        assert_eq!(sfx.volume(), 1.0);
        sfx.set_volume(2.0);
        assert_eq!(sfx.volume(), 1.0);
        sfx.set_volume(-1.0);
        assert_eq!(sfx.volume(), 0.0);
        sfx.set_volume(f32::NAN);
        assert_eq!(sfx.volume(), 0.0);
        sfx.set_volume(0.25);
        assert_eq!(sfx.volume(), 0.25);
    }

    #[test]
    fn every_clip_decodes_in_the_player() {
        for &cue in Cue::ALL {
            assert!(decode(cue).is_some(), "{cue:?} failed to decode");
        }
    }

    #[test]
    fn opening_the_real_device_never_panics() {
        // Passes with or without a sound card; it only checks we degrade
        // instead of panicking. Volume 0 so nothing is audible.
        let sfx = Sfx::new();
        sfx.set_volume(0.0);
        assert_eq!(sfx.play(Cue::Tap), PlayOutcome::Muted);
    }
}
