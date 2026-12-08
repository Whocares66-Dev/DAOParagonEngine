//! Bink movies (native/video.cpp: FFmpeg's Bink demuxer and decoders): a movie opened from a path or bytes and read on
//! as frames of RGBA and blocks of interleaved float samples, each with its time.

use std::ffi::{CStr, CString, c_char};
use std::path::Path;

#[repr(C)]
#[derive(Default)]
struct RawInfo {
    width: u32,
    height: u32,
    fps: f64,
    duration: f64,
    audio_rate: u32,
    audio_channels: u32,
}

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn dl_video_last_error() -> *const c_char;
    fn dl_video_open_path(utf8: *const c_char) -> *mut Raw;
    fn dl_video_open_bytes(data: *const u8, len: usize) -> *mut Raw;
    fn dl_video_free(video: *mut Raw);
    fn dl_video_info(video: *const Raw, out: *mut RawInfo) -> i32;
    fn dl_video_step(video: *mut Raw) -> i32;
    fn dl_video_time(video: *const Raw) -> f64;
    fn dl_video_rgba(video: *const Raw, out: *mut u8, capacity: usize) -> i32;
    fn dl_video_audio(video: *const Raw, out: *mut f32, capacity: usize) -> usize;
}

/// What a movie is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    /// Frames per second; 0 if unknown.
    pub fps: f64,
    /// Seconds; 0 if unknown.
    pub duration: f64,
    /// Samples per second and channels of the sound; 0 without.
    pub audio_rate: u32,
    pub audio_channels: u32,
}

/// What a step produced.
#[derive(Debug, PartialEq)]
pub enum Decoded {
    /// A frame: its time in seconds (-1 if the file gave none) and `width * height * 4` bytes of RGBA.
    Frame {
        time: f64,
        rgba: Vec<u8>,
    },
    /// A block of sound: its time and interleaved samples from -1 to 1.
    Audio {
        time: f64,
        samples: Vec<f32>,
    },
    End,
}

/// An open movie. Owned by one thread at a time.
pub struct Video {
    raw: *mut Raw,
    info: VideoInfo,
}

// The handle is used by one thread at a time (a decoder thread owns it).
unsafe impl Send for Video {}

fn error() -> String {
    let text = unsafe { dl_video_last_error() };
    if text.is_null() {
        return "unknown".into();
    }
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

impl Video {
    fn wrap(raw: *mut Raw) -> Result<Self, String> {
        if raw.is_null() {
            return Err(error());
        }
        let mut info = RawInfo::default();
        unsafe { dl_video_info(raw, &mut info) };
        Ok(Self {
            raw,
            info: VideoInfo {
                width: info.width,
                height: info.height,
                fps: info.fps,
                duration: info.duration,
                audio_rate: info.audio_rate,
                audio_channels: info.audio_channels,
            },
        })
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let name = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        Self::wrap(unsafe { dl_video_open_path(name.as_ptr()) })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        Self::wrap(unsafe { dl_video_open_bytes(bytes.as_ptr(), bytes.len()) })
    }

    pub fn info(&self) -> VideoInfo {
        self.info
    }

    /// Decodes on to the next frame or block of sound.
    pub fn step(&mut self) -> Result<Decoded, String> {
        match unsafe { dl_video_step(self.raw) } {
            0 => Ok(Decoded::End),
            1 => {
                let time = unsafe { dl_video_time(self.raw) };
                let mut rgba = vec![0u8; self.info.width as usize * self.info.height as usize * 4];
                if unsafe { dl_video_rgba(self.raw, rgba.as_mut_ptr(), rgba.len()) } == 0 {
                    return Err("the frame is not the movie's size".into());
                }
                Ok(Decoded::Frame { time, rgba })
            }
            2 => {
                let time = unsafe { dl_video_time(self.raw) };
                let n = unsafe { dl_video_audio(self.raw, std::ptr::null_mut(), 0) };
                let mut samples = vec![0f32; n];
                let got = unsafe { dl_video_audio(self.raw, samples.as_mut_ptr(), n) };
                samples.truncate(got);
                Ok(Decoded::Audio { time, samples })
            }
            _ => Err(error()),
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe { dl_video_free(self.raw) };
    }
}
