use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use paragon_assets::{Decoded, Video};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The sound decoded ahead, in seconds; the decoder waits when it is further on.
const SOUND_AHEAD: f32 = 1.5;

/// The streamed sound of the movie playing: the decoder thread fills it, the device drains it.
pub(super) struct Stream {
    pub(super) samples: Mutex<VecDeque<f32>>,
    /// The movie's time, in seconds, that a jump to a key frame went to (`MoviePlayerInternal::Update` 0x004685A0, its
    /// `BinkGoto` at 0x0046874A): sound from before it is not queued. 0 with no jump made.
    pub(super) skip_to: Mutex<f64>,
    pub(super) done: AtomicBool,
    pub(super) cancelled: AtomicBool,
    /// Whether an audio output device is currently available to drain [`Self::samples`].
    /// When `false`, decoded audio is dropped without backpressure so video never freezes.
    pub(super) audio_available: AtomicBool,
    pub(super) rate: u32,
    pub(super) channels: u16,
}

/// The sound as an asset, for the audio player.
#[derive(Asset, TypePath, Clone)]
pub struct MovieSound(pub(super) Arc<Stream>);

/// [`MovieSound`] played: what is decoded, silence where the decoder is behind, the end once it is done and drained.
pub struct MovieDecoder {
    stream: Arc<Stream>,
    chunk: Vec<f32>,
    at: usize,
    /// Samples given since the last whole frame, so silence never splits a frame.
    phase: u16,
}

impl Iterator for MovieDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.at >= self.chunk.len() {
            self.chunk.clear();
            self.at = 0;
            let channels = usize::from(self.stream.channels);
            {
                let mut samples = self.stream.samples.lock().unwrap();
                let n = samples.len().min(2048 * channels) / channels * channels;
                self.chunk.extend(samples.drain(..n));
            }
            if self.chunk.is_empty() {
                if self.stream.cancelled.load(Ordering::Relaxed)
                    || (self.stream.done.load(Ordering::Relaxed) && self.stream.samples.lock().unwrap().is_empty())
                {
                    return None;
                }
                self.phase = (self.phase + 1) % self.stream.channels;
                return Some(0.0);
            }
        }
        // Silence finishes the frame it split before the sound goes on.
        if self.phase != 0 {
            self.phase = (self.phase + 1) % self.stream.channels;
            return Some(0.0);
        }
        let s = self.chunk[self.at];
        self.at += 1;
        Some(s)
    }
}

impl Source for MovieDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.stream.channels).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.stream.rate.max(1)).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for MovieSound {
    type Decoder = MovieDecoder;

    fn decoder(&self) -> MovieDecoder {
        MovieDecoder {
            stream: self.0.clone(),
            chunk: Vec::new(),
            at: 0,
            phase: 0,
        }
    }
}

pub(super) struct Frame {
    pub(super) time: f64,
    /// Its number in the movie, 1-based as Bink counts them.
    pub(super) number: u32,
    pub(super) rgba: Vec<u8>,
}

/// The decoder thread: frames and sound until the movie ends or is let go.
pub(super) fn decode(
    mut video: Video,
    frames: SyncSender<Frame>,
    stream: Arc<Stream>,
    failed: Arc<Mutex<Option<String>>>,
) {
    let info = video.info();
    decode_loop(info, || video.step(), frames, stream, failed);
}

pub(super) fn decode_loop(
    info: paragon_assets::VideoInfo,
    mut step: impl FnMut() -> Result<Decoded, String>,
    frames: SyncSender<Frame>,
    stream: Arc<Stream>,
    failed: Arc<Mutex<Option<String>>>,
) {
    let ahead = (SOUND_AHEAD * info.audio_rate as f32 * info.audio_channels.max(1) as f32) as usize;
    let mut number = 0;
    loop {
        if stream.cancelled.load(Ordering::Relaxed) {
            return;
        }
        match step() {
            Ok(Decoded::Frame { time, rgba }) => {
                number += 1;
                let mut frame = Frame { time, number, rgba };
                loop {
                    match frames.try_send(frame) {
                        Ok(()) => break,
                        Err(std::sync::mpsc::TrySendError::Full(f)) => {
                            if stream.cancelled.load(Ordering::Relaxed) {
                                return;
                            }
                            frame = f;
                            std::thread::sleep(Duration::from_millis(4));
                        }
                        Err(_) => return,
                    }
                }
            }
            Ok(Decoded::Audio { time, samples }) => {
                while stream.samples.lock().unwrap().len() > ahead {
                    if stream.cancelled.load(Ordering::Relaxed) {
                        return;
                    }
                    if !stream.audio_available.load(Ordering::Relaxed) {
                        stream.samples.lock().unwrap().clear();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
                if !stream.audio_available.load(Ordering::Relaxed) {
                    stream.samples.lock().unwrap().clear();
                    continue;
                }
                // Sound a jump to a key frame (or an audio outage) went past is gone with its frames.
                if time >= 0.0 && time < *stream.skip_to.lock().unwrap() {
                    continue;
                }
                stream.samples.lock().unwrap().extend(samples);
            }
            Ok(Decoded::End) => break,
            Err(e) => {
                *failed.lock().unwrap() = Some(e);
                break;
            }
        }
    }
    stream.done.store(true, Ordering::Relaxed);
}

/// The movie file's Bink header (what `BinkOpen` reads for the player): its fixed part, then as much more as it says it
/// holds.
pub(super) fn read_header(path: &std::path::Path) -> Option<paragon_core::video::movie_player::BinkHeader> {
    use paragon_core::video::movie_player::{BINK_HEADER_LEN, BinkHeader};
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut bytes = vec![0; BINK_HEADER_LEN];
    file.read_exact(&mut bytes).ok()?;
    let len = BinkHeader::len(&bytes)?;
    // A header longer than its file is not one.
    if len as u64 > file.metadata().ok()?.len() {
        return None;
    }
    bytes.resize(len, 0);
    file.read_exact(&mut bytes[BINK_HEADER_LEN..]).ok()?;
    BinkHeader::parse(&bytes)
}
