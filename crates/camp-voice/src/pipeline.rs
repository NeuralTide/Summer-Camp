//! Streamed reply text → sentences → pipelined TTS → the playback queue.
//!
//! Sentences are synthesised up to `max_in_flight` at a time but queued for
//! playback strictly in order, so sentence one plays while later ones are
//! still being written by the model or rendered by the TTS server.

use crate::audio::Player;
use crate::chunker::SentenceChunker;
use crate::error::{Result, VoiceError};
use crate::speakable::speakable;
use crate::speech::{STT_SAMPLE_RATE, SttClient, Transcript, TtsClient};
use crate::wav::AudioClip;
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesOrdered;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Anything that turns text into audio. [`TtsClient`] is the real one.
pub trait Synthesizer: Send + Sync {
    fn synthesize<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<AudioClip>>;
}

impl Synthesizer for TtsClient {
    fn synthesize<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<AudioClip>> {
        Box::pin(TtsClient::synthesize(self, text))
    }
}

pub type PartialCallback<'a> = Box<dyn FnMut(&str) + Send + 'a>;

/// Anything that turns 16 kHz mono audio into text. [`SttClient`] is the real one.
pub trait Transcriber: Send + Sync {
    fn transcribe<'a>(
        &'a self,
        audio: &'a [f32],
        on_partial: PartialCallback<'a>,
    ) -> BoxFuture<'a, Result<Transcript>>;
}

impl Transcriber for SttClient {
    fn transcribe<'a>(
        &'a self,
        audio: &'a [f32],
        on_partial: PartialCallback<'a>,
    ) -> BoxFuture<'a, Result<Transcript>> {
        Box::pin(SttClient::transcribe(self, audio, on_partial))
    }
}

/// Estimated timing of one word within its sentence's audio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordTiming {
    pub word: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// A sentence whose audio is queued. Word times are relative to the
/// sentence's own start ([`crate::VoiceEvent::SentenceStarted`]) and are
/// estimates: the duration is shared out by word length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentenceTiming {
    pub index: u64,
    /// The sentence as written (markdown), for display.
    pub text: String,
    /// What was actually sent to TTS.
    pub spoken: String,
    pub duration_ms: u64,
    pub words: Vec<WordTiming>,
}

/// Share `duration_ms` across the words of `spoken` in proportion to their length.
pub fn estimate_word_timings(spoken: &str, duration_ms: u64) -> Vec<WordTiming> {
    let words: Vec<&str> = spoken.split_whitespace().collect();
    let weight = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).count().max(1) as u64 + 1;
    let total: u64 = words.iter().map(|w| weight(w)).sum::<u64>().max(1);
    let mut acc = 0;
    words
        .iter()
        .map(|w| {
            let start = acc * duration_ms / total;
            acc += weight(w);
            WordTiming {
                word: w.to_string(),
                start_ms: start,
                end_ms: acc * duration_ms / total,
            }
        })
        .collect()
}

#[derive(Debug)]
pub enum PipelineEvent {
    /// A sentence is complete in the text stream (shown before it is heard).
    Sentence { index: u64, text: String },
    /// Its audio is in the playback queue.
    Queued(SentenceTiming),
    /// Synthesis of one sentence failed; the rest carry on.
    Error(VoiceError),
}

/// Speaks streamed text. Cheap to clone.
#[derive(Clone)]
pub struct Speaker {
    synth: Option<Arc<dyn Synthesizer>>,
    player: Player,
    ids: Arc<AtomicU64>,
    pub max_in_flight: usize,
}

struct Pending {
    index: u64,
    text: String,
    spoken: String,
}

impl Speaker {
    /// With `synth: None` sentences are still split and reported, just not voiced.
    pub fn new(synth: Option<Arc<dyn Synthesizer>>, player: Player) -> Self {
        Self {
            synth,
            player,
            ids: Arc::new(AtomicU64::new(1)),
            max_in_flight: 2,
        }
    }

    pub fn player(&self) -> &Player {
        &self.player
    }

    pub fn can_speak(&self) -> bool {
        self.synth.is_some()
    }

    /// Consume text deltas until the sender closes, speaking each sentence
    /// as soon as it is complete. Returns once every sentence is queued for
    /// playback (not when playback ends).
    pub async fn speak_deltas(
        &self,
        mut deltas: mpsc::UnboundedReceiver<String>,
        cancel: CancellationToken,
        mut on_event: impl FnMut(PipelineEvent) + Send,
    ) -> Result<()> {
        let mut chunker = SentenceChunker::new();
        let mut waiting: VecDeque<Pending> = VecDeque::new();
        let mut inflight = FuturesOrdered::new();
        let mut input_open = true;
        loop {
            if let Some(synth) = &self.synth {
                while inflight.len() < self.max_in_flight.max(1)
                    && let Some(p) = waiting.pop_front()
                {
                    let synth = synth.clone();
                    inflight.push_back(async move {
                        let r = synth.synthesize(&p.spoken).await;
                        (p, r)
                    });
                }
            } else {
                waiting.clear();
            }
            if !input_open && inflight.is_empty() && waiting.is_empty() {
                return Ok(());
            }
            let mut ready = Vec::new();
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(VoiceError::Cancelled),
                Some((p, r)) = inflight.next(), if !inflight.is_empty() => match r {
                    Ok(clip) => {
                        let duration_ms = clip.duration_ms();
                        self.player.append(p.index, &clip);
                        on_event(PipelineEvent::Queued(SentenceTiming {
                            index: p.index,
                            words: estimate_word_timings(&p.spoken, duration_ms),
                            text: p.text,
                            spoken: p.spoken,
                            duration_ms,
                        }));
                    }
                    Err(e) => on_event(PipelineEvent::Error(e)),
                },
                d = deltas.recv(), if input_open => match d {
                    Some(t) => ready.extend(chunker.push(&t)),
                    None => {
                        input_open = false;
                        ready.extend(chunker.finish());
                    }
                },
            }
            for text in ready {
                let index = self.ids.fetch_add(1, Ordering::Relaxed);
                on_event(PipelineEvent::Sentence {
                    index,
                    text: text.clone(),
                });
                let spoken = speakable(&text);
                if spoken.chars().any(char::is_alphanumeric) {
                    waiting.push_back(Pending {
                        index,
                        text,
                        spoken,
                    });
                }
            }
        }
    }

    /// Speak a whole text (lecture mode).
    pub async fn speak_text(
        &self,
        text: &str,
        cancel: CancellationToken,
        on_event: impl FnMut(PipelineEvent) + Send,
    ) -> Result<()> {
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(text.to_string());
        drop(tx);
        self.speak_deltas(rx, cancel, on_event).await
    }
}

/// Resample to the STT rate if needed (convenience for callers with other audio).
pub fn to_stt_rate(clip: &AudioClip) -> Vec<f32> {
    crate::wav::resample(&clip.samples, clip.sample_rate, STT_SAMPLE_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    /// Fake TTS: 10 ms of audio per character; the first sentence is slowest
    /// so ordering is exercised.
    struct FakeTts {
        calls: Mutex<Vec<String>>,
    }

    impl Synthesizer for FakeTts {
        fn synthesize<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<AudioClip>> {
            Box::pin(async move {
                let first = {
                    let mut c = self.calls.lock().unwrap();
                    c.push(text.to_string());
                    c.len() == 1
                };
                tokio::time::sleep(Duration::from_millis(if first { 60 } else { 5 })).await;
                Ok(AudioClip {
                    samples: vec![0.1; text.len() * 10],
                    sample_rate: 1000,
                })
            })
        }
    }

    #[test]
    fn word_timings_cover_the_sentence() {
        let w = estimate_word_timings("x squared is four", 1000);
        assert_eq!(w.len(), 4);
        assert_eq!(w[0].start_ms, 0);
        assert_eq!(w[3].end_ms, 1000);
        assert!(w.windows(2).all(|p| p[0].end_ms == p[1].start_ms));
    }

    #[tokio::test]
    async fn sentences_are_queued_in_order_while_text_streams() {
        let synth = Arc::new(FakeTts {
            calls: Mutex::new(vec![]),
        });
        let player = Player::new();
        player.set_output_rate(1000);
        let speaker = Speaker::new(Some(synth.clone()), player.clone());
        let (tx, rx) = mpsc::unbounded_channel();
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let task = tokio::spawn({
            let speaker = speaker.clone();
            async move {
                speaker
                    .speak_deltas(rx, CancellationToken::new(), move |e| {
                        ev.lock().unwrap().push(match e {
                            PipelineEvent::Sentence { index, .. } => format!("sentence {index}"),
                            PipelineEvent::Queued(t) => format!("queued {} {}", t.index, t.spoken),
                            PipelineEvent::Error(e) => format!("error {e}"),
                        })
                    })
                    .await
            }
        });
        for part in [
            "The value of ",
            "$x^2$ is four. ",
            "Next we",
            " try **three**. ```\ncode\n```\n",
            "Done here.",
        ] {
            tx.send(part.into()).unwrap();
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        // The first sentence is out before the stream closes.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|e| e == "queued 1 The value of x squared is four.")
        );
        drop(tx);
        task.await.unwrap().unwrap();
        let ev = events.lock().unwrap().clone();
        let queued: Vec<_> = ev
            .iter()
            .filter(|e| e.starts_with("queued"))
            .cloned()
            .collect();
        assert_eq!(
            queued,
            vec![
                "queued 1 The value of x squared is four.",
                "queued 2 Next we try three.",
                "queued 3 See the code on screen.",
                "queued 4 Done here.",
            ]
        );
        assert!(player.is_playing());
    }

    #[tokio::test]
    async fn cancel_stops_promptly() {
        let speaker = Speaker::new(
            Some(Arc::new(FakeTts {
                calls: Mutex::new(vec![]),
            })),
            Player::new(),
        );
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            c2.cancel();
        });
        let r = speaker.speak_deltas(rx, cancel, |_| {}).await;
        assert!(matches!(r, Err(VoiceError::Cancelled)));
        drop(tx);
    }
}
