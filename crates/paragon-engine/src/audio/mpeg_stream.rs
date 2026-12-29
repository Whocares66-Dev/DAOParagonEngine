//! Bounded incremental MPEG layer III streaming directly from `.fsb` bank files.
//!
//! Instead of decoding entire multi-minute music or dialogue tracks (~15–40 MB of PCM) into RAM upfront before
//! playback starts, [`open_mpeg_stream`] opens a clamped file slice (`SubFile`) on the `.fsb` sample range, primes the
//! first ~8192 frames (~170 ms) immediately, and streams subsequent packets on a lightweight background thread into a
//! bounded ~0.5 s ring buffer (~96 KB at 48 kHz stereo). The real-time audio callback drains decoded samples using
//! non-blocking `try_lock()`, matching FMOD Ex's low-memory streaming model without blocking the audio thread.

use crate::audio::soundbank::PcmData;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Frames decoded upfront inside the async load task before playback starts (~170 ms at 48 kHz).
const PRIME_FRAMES: usize = 8_192;

/// Target ring-buffer depth in seconds (~0.5 s ≈ 96 KB at 48 kHz stereo).
const RING_SECS: f32 = 0.5;

/// Descriptor for opening an `.fsb` MPEG sample slice for incremental streaming.
pub struct MpegSource<'a> {
    pub path: &'a Path,
    pub offset: u64,
    pub size: u64,
    pub frames: usize,
    pub rate: u32,
    pub channels: u16,
    pub markers: Vec<f32>,
    pub start_secs: f32,
    pub looping: bool,
}

/// Result of opening a wave for playback: short pre-decoded PCM or an incrementally streamed MPEG track.
#[derive(Clone, Debug)]
pub enum WaveAudio {
    /// Short pre-decoded PCM (IMA ADPCM, PCM16, or very short MP3s that finish inside the prime window).
    Pcm(Arc<PcmData>),
    /// Incrementally streamed MPEG layer III with a bounded ring buffer.
    Stream(Arc<MpegStreamHandle>),
}

impl WaveAudio {
    pub fn rate(&self) -> u32 {
        match self {
            Self::Pcm(p) => p.rate,
            Self::Stream(s) => s.rate(),
        }
    }

    pub fn channels(&self) -> u16 {
        match self {
            Self::Pcm(p) => p.channels,
            Self::Stream(s) => s.channels(),
        }
    }

    pub fn frames(&self) -> usize {
        match self {
            Self::Pcm(p) => p.frames(),
            Self::Stream(s) => s.frames(),
        }
    }

    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate().max(1) as f32
    }

    pub fn markers(&self) -> &[f32] {
        match self {
            Self::Pcm(p) => &p.markers,
            Self::Stream(s) => s.markers(),
        }
    }
}

/// Clamped `Read + Seek` view over a single sample's byte range inside an `.fsb` file.
struct SubFile {
    file: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl SubFile {
    fn open(path: &Path, start: u64, len: u64) -> io::Result<Self> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(start))?;
        Ok(Self {
            file,
            start,
            len,
            pos: 0,
        })
    }
}

impl Read for SubFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = self.len.saturating_sub(self.pos);
        if remaining == 0 {
            return Ok(0);
        }
        let max = (buf.len() as u64).min(remaining) as usize;
        let n = self.file.read(&mut buf[..max])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for SubFile {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        let target: i128 = match style {
            SeekFrom::Start(off) => i128::from(off),
            SeekFrom::End(off) => i128::from(self.len) + i128::from(off),
            SeekFrom::Current(off) => i128::from(self.pos) + i128::from(off),
        };
        if target < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid seek to a negative position",
            ));
        }
        let clamped = (target as u64).min(self.len);
        self.file.seek(SeekFrom::Start(self.start + clamped))?;
        self.pos = clamped;
        Ok(self.pos)
    }
}

impl MediaSource for SubFile {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

struct RingState {
    ring: VecDeque<i16>,
    eof: bool,
    seek_req: Option<usize>,
    cancelled: bool,
}

struct MpegStreamInner {
    rate: u32,
    channels: u16,
    total_frames: usize,
    markers: Vec<f32>,
    target_samples: usize,
    looping: bool,
    state: Mutex<RingState>,
    wake: Condvar,
}

/// Shared handle to an active background MPEG stream; dropping the last handle shuts down the decoder thread.
pub struct MpegStreamHandle {
    inner: Arc<MpegStreamInner>,
}

impl std::fmt::Debug for MpegStreamHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MpegStreamHandle")
            .field("rate", &self.inner.rate)
            .field("channels", &self.inner.channels)
            .field("total_frames", &self.inner.total_frames)
            .field("looping", &self.inner.looping)
            .finish()
    }
}

impl Drop for MpegStreamHandle {
    fn drop(&mut self) {
        let mut guard = self
            .inner
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.cancelled = true;
        drop(guard);
        self.inner.wake.notify_all();
    }
}

impl MpegStreamHandle {
    pub fn rate(&self) -> u32 {
        self.inner.rate
    }

    pub fn channels(&self) -> u16 {
        self.inner.channels
    }

    pub fn frames(&self) -> usize {
        self.inner.total_frames
    }

    pub fn markers(&self) -> &[f32] {
        &self.inner.markers
    }

    /// Non-blocking drain for the real-time audio callback: appends up to `max_samples` (whole frames) into `dst` and
    /// returns `Some(finished)` when the ring lock is acquired, or `None` if the decoder thread currently holds it.
    pub(crate) fn try_drain(&self, dst: &mut Vec<i16>, max_samples: usize) -> Option<bool> {
        let mut guard = self.inner.state.try_lock().ok()?;
        let ch = usize::from(self.inner.channels.max(1));
        let take = (guard.ring.len().min(max_samples) / ch) * ch;
        dst.extend(guard.ring.drain(..take));
        let finished = guard.eof && guard.ring.is_empty() && guard.seek_req.is_none();
        let need_more = guard.ring.len() < self.inner.target_samples / 2 && !guard.eof && !guard.cancelled;
        drop(guard);
        if need_more {
            self.inner.wake.notify_one();
        }
        Some(finished)
    }

    /// Non-blocking seek request for the real-time audio callback; returns `false` if contended so the caller retries.
    pub(crate) fn try_request_seek(&self, frame: usize) -> bool {
        let Ok(mut guard) = self.inner.state.try_lock() else {
            return false;
        };
        guard.ring.clear();
        guard.seek_req = Some(frame);
        guard.eof = false;
        drop(guard);
        self.inner.wake.notify_one();
        true
    }
}

/// Active symphonia demuxer + decoder state shared between priming and the background worker loop.
struct MpegDecoderState {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    sample_buf: Option<SampleBuffer<i16>>,
    skip_frames: usize,
    rate: u32,
    channels: u16,
}

impl MpegDecoderState {
    fn open(mss: MediaSourceStream, default_rate: u32, default_channels: u16) -> Result<Self, String> {
        let mut hint = Hint::new();
        hint.with_extension("mp3");
        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
            .map_err(|e| e.to_string())?;
        let format = probed.format;
        let track = format.default_track().ok_or("no MPEG track")?;
        let track_id = track.id;
        let rate = track.codec_params.sample_rate.unwrap_or(default_rate.max(1));
        let channels = track
            .codec_params
            .channels
            .map_or(default_channels.max(1), |c| c.count() as u16);
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            format,
            decoder,
            track_id,
            sample_buf: None,
            skip_frames: 0,
            rate,
            channels,
        })
    }

    fn seek(&mut self, target_frame: usize) {
        let mode = if target_frame == 0 {
            SeekMode::Coarse
        } else {
            SeekMode::Accurate
        };
        let res = self.format.seek(
            mode,
            SeekTo::TimeStamp {
                ts: target_frame as u64,
                track_id: self.track_id,
            },
        );
        self.decoder.reset();
        self.skip_frames = match res {
            Ok(seeked) => seeked.required_ts.saturating_sub(seeked.actual_ts) as usize,
            Err(_) => 0,
        };
    }

    /// Decodes the next non-empty MPEG packet into `out`, discarding up to `self.skip_frames` leading frames.
    /// Returns `true` if a packet was decoded, or `false` on EOF / fatal stream error.
    fn decode_next(&mut self, out: &mut Vec<i16>) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::IoError(e)) if e.kind() == io::ErrorKind::UnexpectedEof => return false,
                Err(_) => return false,
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let spec = *decoded.spec();
                    self.rate = spec.rate;
                    let ch = spec.channels.count().max(1);
                    self.channels = ch as u16;
                    let frames = decoded.frames();
                    if frames == 0 {
                        continue;
                    }
                    let capacity = decoded.capacity() as u64;
                    let buf = match &mut self.sample_buf {
                        Some(b) if b.capacity() >= frames * ch => b,
                        slot => slot.insert(SampleBuffer::<i16>::new(capacity, spec)),
                    };
                    buf.copy_interleaved_ref(decoded);
                    let slice = buf.samples();
                    if self.skip_frames >= frames {
                        self.skip_frames -= frames;
                        continue;
                    }
                    let start = self.skip_frames * ch;
                    self.skip_frames = 0;
                    out.extend_from_slice(&slice[start..]);
                    return true;
                }
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(_) => return false,
            }
        }
    }
}

/// Decodes an entire MPEG layer III byte buffer into interleaved 16-bit PCM samples.
pub(crate) fn decode_mpeg_all(bytes: Vec<u8>) -> (Vec<i16>, u32, u16) {
    let mss = MediaSourceStream::new(Box::new(io::Cursor::new(bytes)), Default::default());
    let Ok(mut state) = MpegDecoderState::open(mss, 44_100, 1) else {
        return (Vec::new(), 44_100, 1);
    };
    let mut samples = Vec::new();
    while state.decode_next(&mut samples) {}
    (samples, state.rate, state.channels.max(1))
}

fn run_decoder_worker(mut state: MpegDecoderState, inner: Arc<MpegStreamInner>) {
    let ch = usize::from(inner.channels.max(1));
    let mut packet_pcm = Vec::with_capacity(4096 * ch);
    loop {
        let pending_seek = {
            let mut guard = inner.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            loop {
                if guard.cancelled {
                    return;
                }
                if let Some(frame) = guard.seek_req.take() {
                    break Some(frame);
                }
                if !guard.eof && guard.ring.len() < inner.target_samples {
                    break None;
                }
                guard = inner
                    .wake
                    .wait(guard)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };

        if let Some(frame) = pending_seek {
            state.seek(frame);
        }

        packet_pcm.clear();
        if !state.decode_next(&mut packet_pcm) {
            if inner.looping {
                state.seek(0);
                continue;
            }
            let mut guard = inner.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.seek_req.is_none() {
                guard.eof = true;
            }
            continue;
        }

        if !packet_pcm.is_empty() {
            let mut guard = inner.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.cancelled {
                return;
            }
            if guard.seek_req.is_none() {
                guard.ring.extend(packet_pcm.drain(..));
            }
        }
    }
}

/// Opens an `.fsb` MPEG sample for incremental streaming, priming the first ~8192 frames synchronously so playback
/// starts immediately without decoding the full track into RAM. Very short MP3s that finish inside the prime window
/// return [`WaveAudio::Pcm`] without spawning a background thread.
pub fn open_mpeg_stream(src: MpegSource<'_>) -> Result<WaveAudio, String> {
    let _phase = paragon_assets::profile::phase("open_mpeg_stream");
    let sub = SubFile::open(src.path, src.offset, src.size).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(sub), Default::default());
    let mut state = MpegDecoderState::open(mss, src.rate, src.channels)?;

    let start_frame = if src.start_secs > 0.0 {
        (src.start_secs * state.rate.max(1) as f32) as usize
    } else {
        0
    };
    if start_frame > 0 {
        state.seek(start_frame);
    }

    let mut primed = Vec::with_capacity(PRIME_FRAMES * usize::from(state.channels.max(1)));
    let mut hit_eof = false;
    while primed.len() < PRIME_FRAMES * usize::from(state.channels.max(1)) {
        if !state.decode_next(&mut primed) {
            hit_eof = true;
            break;
        }
    }

    let ch = usize::from(state.channels.max(1));
    if hit_eof && start_frame == 0 {
        return Ok(WaveAudio::Pcm(Arc::new(PcmData {
            samples: primed,
            rate: state.rate,
            channels: state.channels,
            markers: src.markers,
        })));
    }

    let target_samples = ((state.rate.max(1) as f32 * RING_SECS) as usize).max(PRIME_FRAMES) * ch;
    let mut ring = VecDeque::with_capacity(target_samples + 4096 * ch);
    ring.extend(primed);

    if hit_eof && src.looping {
        state.seek(0);
        hit_eof = false;
    }

    let total_frames = src.frames.max(ring.len() / ch);
    let inner = Arc::new(MpegStreamInner {
        rate: state.rate,
        channels: state.channels,
        total_frames,
        markers: src.markers,
        target_samples,
        looping: src.looping,
        state: Mutex::new(RingState {
            ring,
            eof: hit_eof,
            seek_req: None,
            cancelled: false,
        }),
        wake: Condvar::new(),
    });

    let worker_inner = inner.clone();
    std::thread::Builder::new()
        .name("paragon-mpeg".into())
        .spawn(move || run_decoder_worker(state, worker_inner))
        .map_err(|e| format!("failed to spawn MPEG stream thread: {e}"))?;

    Ok(WaveAudio::Stream(Arc::new(MpegStreamHandle { inner })))
}
