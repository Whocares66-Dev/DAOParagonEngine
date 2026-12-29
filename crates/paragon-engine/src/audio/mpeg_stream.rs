//! Bounded incremental MPEG layer III streaming directly from `.fsb` bank files.
//!
//! Instead of decoding entire multi-minute music or dialogue tracks (~15–40 MB of PCM) into RAM upfront before
//! playback starts, [`open_mpeg_stream`] opens a clamped file slice (`SubFile`) on the `.fsb` sample range, primes the
//! first ~8192 frames (~170 ms) immediately, and streams subsequent packets on a lightweight background thread into a
//! bounded, wait-free SPSC ring buffer (~1.36 s / 256 KiB at 48 kHz stereo). The real-time audio callback drains
//! decoded samples with zero locks and zero contention against the decoder thread.

use crate::audio::soundbank::PcmData;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::Thread;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Frames decoded upfront inside the async load task before playback starts (~170 ms at 48 kHz).
const PRIME_FRAMES: usize = 8_192;

/// Power-of-two wait-free SPSC ring capacity in `i16` samples (131,072 samples = 256 KiB ≈ 1.36 s at 48 kHz stereo).
const RING_CAP: usize = 1 << 17;
const RING_MASK: usize = RING_CAP - 1;

const _: () = assert!(RING_CAP.is_power_of_two());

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
    /// Incrementally streamed MPEG layer III with a bounded wait-free ring buffer.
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

/// Wait-free SPSC sample ring shared between one background MPEG decoder thread and one RT audio-thread consumer.
struct MpegStreamInner {
    rate: u32,
    channels: u16,
    total_frames: usize,
    markers: Vec<f32>,
    looping: bool,
    ring: Box<[AtomicI16]>,
    read_pos: AtomicUsize,
    write_pos: AtomicUsize,
    eof: AtomicBool,
    /// Target frame to seek to, plus one (`0` = no seek pending). While non-zero, the consumer skips ring reads until
    /// the worker resets `read_pos`/`write_pos`, decodes the first packet at the target frame, and clears `seek_req`.
    seek_req: AtomicU64,
    cancelled: AtomicBool,
    worker: OnceLock<Thread>,
}

impl MpegStreamInner {
    fn wake_worker(&self) {
        if let Some(t) = self.worker.get() {
            t.unpark();
        }
    }

    fn free_space(&self) -> usize {
        let r = self.read_pos.load(Ordering::Acquire);
        let w = self.write_pos.load(Ordering::Relaxed);
        RING_CAP.saturating_sub(w.wrapping_sub(r))
    }

    fn push_samples(&self, src: &[i16]) -> usize {
        let free = self.free_space();
        let n = src.len().min(free);
        if n == 0 {
            return 0;
        }
        let w = self.write_pos.load(Ordering::Relaxed);
        for (i, &s) in src[..n].iter().enumerate() {
            self.ring[w.wrapping_add(i) & RING_MASK].store(s, Ordering::Relaxed);
        }
        self.write_pos.store(w.wrapping_add(n), Ordering::Release);
        n
    }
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
        self.inner.cancelled.store(true, Ordering::Release);
        self.inner.wake_worker();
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

    /// Wait-free drain for the real-time audio callback: appends up to `max_samples` (whole frames) into `dst` and
    /// returns `true` when the stream has reached EOF and been completely drained.
    pub(crate) fn drain(&self, dst: &mut Vec<i16>, max_samples: usize) -> bool {
        if self.inner.seek_req.load(Ordering::Acquire) != 0 {
            self.inner.wake_worker();
            return false;
        }
        let ch = usize::from(self.inner.channels.max(1));
        let w = self.inner.write_pos.load(Ordering::Acquire);
        let r = self.inner.read_pos.load(Ordering::Relaxed);
        let avail = w.wrapping_sub(r);
        let take = (avail.min(max_samples) / ch) * ch;
        if take > 0 {
            for i in 0..take {
                dst.push(self.inner.ring[r.wrapping_add(i) & RING_MASK].load(Ordering::Relaxed));
            }
            self.inner.read_pos.store(r.wrapping_add(take), Ordering::Release);
        }
        let remaining = avail - take;
        let eof = self.inner.eof.load(Ordering::Acquire);
        if remaining < RING_CAP / 2 && !eof && !self.inner.cancelled.load(Ordering::Relaxed) {
            self.inner.wake_worker();
        }
        eof && remaining < ch && self.inner.seek_req.load(Ordering::Acquire) == 0
    }

    /// Wait-free seek request for the real-time audio callback.
    pub(crate) fn request_seek(&self, frame: usize) {
        self.inner.eof.store(false, Ordering::Release);
        self.inner.seek_req.store(frame as u64 + 1, Ordering::Release);
        self.inner.wake_worker();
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
    let mut pending_offset = 0usize;

    loop {
        if inner.cancelled.load(Ordering::Acquire) {
            return;
        }

        // Handle pending seek atomically while the audio thread is paused from draining (`seek_req != 0`).
        let seek_val = inner.seek_req.load(Ordering::Acquire);
        if seek_val != 0 {
            let target_frame = (seek_val - 1) as usize;
            packet_pcm.clear();
            pending_offset = 0;
            inner.read_pos.store(0, Ordering::Relaxed);
            inner.write_pos.store(0, Ordering::Relaxed);
            state.seek(target_frame);
            if state.decode_next(&mut packet_pcm) {
                let pushed = inner.push_samples(&packet_pcm);
                pending_offset = pushed;
                inner.eof.store(false, Ordering::Release);
            } else {
                inner.eof.store(true, Ordering::Release);
            }
            // Publish reset + primed packet only if no newer seek arrived while we were decoding.
            let _ = inner
                .seek_req
                .compare_exchange(seek_val, 0, Ordering::Release, Ordering::Relaxed);
            continue;
        }

        // Flush any leftover decoded samples from the previous packet before decoding the next packet.
        if pending_offset < packet_pcm.len() {
            let pushed = inner.push_samples(&packet_pcm[pending_offset..]);
            pending_offset += pushed;
            if pending_offset < packet_pcm.len() {
                std::thread::park_timeout(std::time::Duration::from_millis(5));
                continue;
            }
            packet_pcm.clear();
            pending_offset = 0;
        }

        if inner.eof.load(Ordering::Acquire) || inner.free_space() < 4096 * ch {
            std::thread::park_timeout(std::time::Duration::from_millis(10));
            continue;
        }

        packet_pcm.clear();
        pending_offset = 0;
        if !state.decode_next(&mut packet_pcm) {
            if inner.looping {
                state.seek(0);
                continue;
            }
            inner.eof.store(true, Ordering::Release);
            continue;
        }

        // If a seek arrived while decoding this packet, discard it and handle the seek immediately.
        if inner.seek_req.load(Ordering::Acquire) != 0 {
            packet_pcm.clear();
            continue;
        }

        if !packet_pcm.is_empty() {
            pending_offset = inner.push_samples(&packet_pcm);
            if pending_offset >= packet_pcm.len() {
                packet_pcm.clear();
                pending_offset = 0;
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

    if hit_eof && src.looping {
        state.seek(0);
        hit_eof = false;
    }

    let ring: Box<[AtomicI16]> = (0..RING_CAP).map(|_| AtomicI16::new(0)).collect();
    let primed_len = primed.len().min(RING_CAP);
    for (slot, &s) in ring[..primed_len].iter().zip(&primed[..primed_len]) {
        slot.store(s, Ordering::Relaxed);
    }

    let total_frames = src.frames.max(primed_len / ch);
    let inner = Arc::new(MpegStreamInner {
        rate: state.rate,
        channels: state.channels,
        total_frames,
        markers: src.markers,
        looping: src.looping,
        ring,
        read_pos: AtomicUsize::new(0),
        write_pos: AtomicUsize::new(primed_len),
        eof: AtomicBool::new(hit_eof),
        seek_req: AtomicU64::new(0),
        cancelled: AtomicBool::new(false),
        worker: OnceLock::new(),
    });

    let worker_inner = inner.clone();
    let handle = std::thread::Builder::new()
        .name("paragon-mpeg".into())
        .spawn(move || run_decoder_worker(state, worker_inner))
        .map_err(|e| format!("failed to spawn MPEG stream thread: {e}"))?;
    let _ = inner.worker.set(handle.thread().clone());
    // Wake the worker right away so it fills the rest of the 1.36 s ring buffer ahead of playback.
    inner.wake_worker();

    Ok(WaveAudio::Stream(Arc::new(MpegStreamHandle { inner })))
}
