use paragon_assets::{Decoded, Planes, Video};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The sound decoded ahead, in seconds; the decoder waits when it is further on.
const SOUND_AHEAD: f32 = 1.5;

/// The streamed sound of the movie playing: the decoder thread fills it, the device drains it.
pub(crate) struct Stream {
    pub(crate) samples: Mutex<VecDeque<f32>>,
    /// Frames of silence the device was given where the sound due was not decoded yet. The device takes the sound at
    /// the pace of the movie's clock, so the sound that comes after is that far behind the picture: as many frames of
    /// it are dropped as it is taken ([`Self::take`]), and the sound is at the picture's time again (as Bink keeps the
    /// two together, `BinkWait` and `BinkShouldSkip` in `MoviePlayerInternal::Update` 0x004685A0). Changed with
    /// [`Self::samples`] locked, but for the device's own count of a frame of silence.
    pub(crate) late: AtomicUsize,
    /// The movie's time, in seconds, that a jump to a key frame went to (`MoviePlayerInternal::Update` 0x004685A0, its
    /// `BinkGoto` at 0x0046874A): sound from before it is not queued. 0 with no jump made.
    pub(crate) skip_to: Mutex<f64>,
    pub(crate) done: AtomicBool,
    pub(crate) cancelled: AtomicBool,
    /// Whether an audio output device is currently available to drain [`Self::samples`].
    /// When `false`, decoded audio is dropped without backpressure so video never freezes.
    pub(crate) audio_available: AtomicBool,
    pub(crate) rate: u32,
    pub(crate) channels: u16,
}

impl Stream {
    /// A movie's sound of `rate` frames a second, `channels` samples each (neither 0), with nothing decoded yet.
    pub(crate) fn new(rate: u32, channels: u16, audio_available: bool) -> Self {
        Self {
            samples: Mutex::new(VecDeque::new()),
            late: AtomicUsize::new(0),
            skip_to: Mutex::new(0.0),
            done: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            audio_available: AtomicBool::new(audio_available),
            rate,
            channels,
        }
    }

    /// The next whole frames queued into `chunk`, once the frames owed for silence ([`Self::late`]) are dropped from
    /// the queue's head; whether the sound is over (the decoder done and nothing left queued).
    #[cfg(test)]
    pub(crate) fn take(&self, chunk: &mut Vec<f32>) -> bool {
        let mut samples = self.samples.lock().unwrap();
        self.drain_locked(&mut samples, chunk)
    }

    /// Non-blocking variant of [`Self::take`] for the real-time audio callback: returns `None` if the decoder thread
    /// currently holds the queue lock, avoiding priority inversion on the audio thread.
    pub(crate) fn try_take(&self, chunk: &mut Vec<f32>) -> Option<bool> {
        let mut samples = self.samples.try_lock().ok()?;
        Some(self.drain_locked(&mut samples, chunk))
    }

    fn drain_locked(&self, samples: &mut VecDeque<f32>, chunk: &mut Vec<f32>) -> bool {
        let channels = usize::from(self.channels);
        let paid = self.late.load(Ordering::Relaxed).min(samples.len() / channels);
        samples.drain(..paid * channels);
        self.late.fetch_sub(paid, Ordering::Relaxed);
        let n = samples.len().min(2048 * channels) / channels * channels;
        chunk.extend(samples.drain(..n));
        chunk.is_empty() && self.done.load(Ordering::Relaxed) && samples.is_empty()
    }

    /// The movie goes from its time `clock` to `at`, a key frame's (`BinkGoto` at 0x0046874A, which moves the sound
    /// with the picture): the sound queued up to `at` is dropped, and what is decoded after from before `at` is not
    /// queued. The queue's head is [`Self::late`] frames behind `clock`, so those go as well and nothing is owed after.
    pub(super) fn jump(&self, clock: f32, at: f32) {
        *self.skip_to.lock().unwrap() = f64::from(at);
        let mut samples = self.samples.lock().unwrap();
        let frames = ((at - clock).max(0.0) * self.rate as f32) as usize + self.late.swap(0, Ordering::Relaxed);
        let gone = (frames * usize::from(self.channels)).min(samples.len());
        samples.drain(..gone);
    }

    /// The sound starts again at the movie's time `clock`, as an output lost or found again leaves it: nothing queued,
    /// nothing decoded from before `clock` queued after, and nothing owed for the silence given before.
    pub(super) fn restart_at(&self, clock: f64) {
        {
            let mut skip_to = self.skip_to.lock().unwrap();
            *skip_to = skip_to.max(clock);
        }
        let mut samples = self.samples.lock().unwrap();
        samples.clear();
        self.late.store(0, Ordering::Relaxed);
    }
}

/// Sample-by-sample consumer over [`Stream`] used in stream-sync unit tests.
#[cfg(test)]
pub(super) struct MovieDecoder {
    stream: Arc<Stream>,
    chunk: Vec<f32>,
    at: usize,
    /// Samples of silence left to give of the frame begun, so silence never splits a frame.
    silence: u16,
}

#[cfg(test)]
impl MovieDecoder {
    pub(super) fn new(stream: Arc<Stream>) -> Self {
        Self {
            stream,
            chunk: Vec::new(),
            at: 0,
            silence: 0,
        }
    }
}

#[cfg(test)]
impl Iterator for MovieDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        // Silence finishes the frame it began before the sound goes on.
        if self.silence > 0 {
            self.silence -= 1;
            return Some(0.0);
        }
        if self.at >= self.chunk.len() {
            self.chunk.clear();
            self.at = 0;
            let over = self.stream.take(&mut self.chunk);
            if self.chunk.is_empty() {
                if over || self.stream.cancelled.load(Ordering::Relaxed) {
                    return None;
                }
                // A frame of silence in the place of one not decoded yet, which is dropped when it comes.
                self.stream.late.fetch_add(1, Ordering::Relaxed);
                self.silence = self.stream.channels - 1;
                return Some(0.0);
            }
        }
        let s = self.chunk[self.at];
        self.at += 1;
        Some(s)
    }
}

pub(super) struct Frame {
    pub(super) time: f64,
    /// Its number in the movie, 1-based as Bink counts them.
    pub(super) number: u32,
    pub(super) planes: Planes,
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
            Ok(Decoded::Frame { time, planes }) => {
                number += 1;
                let mut frame = Frame { time, number, planes };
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
