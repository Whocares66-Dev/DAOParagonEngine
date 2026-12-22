//! Bink movies (native/video.cpp: FFmpeg's Bink demuxer and decoders): a movie opened from a path and read on
//! as frames of the decoder's planes and blocks of interleaved float samples, each with its time.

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
    alpha: u32,
}

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn dl_video_last_error() -> *const c_char;
    fn dl_video_open_path(utf8: *const c_char) -> *mut Raw;
    fn dl_video_free(video: *mut Raw);
    fn dl_video_info(video: *const Raw, out: *mut RawInfo) -> i32;
    fn dl_video_step(video: *mut Raw) -> i32;
    fn dl_video_time(video: *const Raw) -> f64;
    fn dl_video_plane(video: *const Raw, plane: i32, out: *mut u8, size: usize) -> i32;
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
    /// Whether the frames have an alpha plane.
    pub alpha: bool,
}

impl VideoInfo {
    /// The size of a frame's U and V planes: half the frame's each way, rounded up.
    pub fn chroma_size(&self) -> (u32, u32) {
        (self.width.div_ceil(2), self.height.div_ceil(2))
    }
}

/// A frame as Bink decodes it, planar 4:2:0: a byte a pixel, the rows tight. `u` and `v` are
/// [`VideoInfo::chroma_size`], the others the frame's size.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Planes {
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
}

/// What a step produced.
#[derive(Debug, PartialEq)]
pub enum Decoded {
    /// A frame: its time in seconds (-1 if the file gave none) and its planes.
    Frame {
        time: f64,
        planes: Planes,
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
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        let raw = unsafe { dl_video_open_path(name.as_ptr()) };
        if raw.is_null() {
            return Err(error());
        }
        let mut info = RawInfo::default();
        if unsafe { dl_video_info(raw, &mut info) } == 0 {
            let err = error();
            unsafe { dl_video_free(raw) };
            return Err(if err.is_empty() {
                "cannot read movie info".into()
            } else {
                err
            });
        }
        Ok(Self {
            raw,
            info: VideoInfo {
                width: info.width,
                height: info.height,
                fps: info.fps,
                duration: info.duration,
                audio_rate: info.audio_rate,
                audio_channels: info.audio_channels,
                alpha: info.alpha != 0,
            },
        })
    }

    pub fn info(&self) -> VideoInfo {
        self.info
    }

    /// The frame's plane `index` (native/paragon_native.h `dl_video_plane`), of `width` by `height`.
    fn plane(&self, index: i32, (width, height): (u32, u32)) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0u8; width as usize * height as usize];
        if unsafe { dl_video_plane(self.raw, index, bytes.as_mut_ptr(), bytes.len()) } == 0 {
            return Err("the frame is not the movie's size".into());
        }
        Ok(bytes)
    }

    /// Decodes on to the next frame or block of sound.
    pub fn step(&mut self) -> Result<Decoded, String> {
        match unsafe { dl_video_step(self.raw) } {
            0 => Ok(Decoded::End),
            1 => {
                let time = unsafe { dl_video_time(self.raw) };
                let (size, chroma) = ((self.info.width, self.info.height), self.info.chroma_size());
                let planes = Planes {
                    y: self.plane(0, size)?,
                    u: self.plane(1, chroma)?,
                    v: self.plane(2, chroma)?,
                    alpha: self.info.alpha.then(|| self.plane(3, size)).transpose()?,
                };
                Ok(Decoded::Frame { time, planes })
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
