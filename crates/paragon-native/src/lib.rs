//! PhysX 5.9.1 collision/CCT queries and FFmpeg Bink decoding through `native/paragon_native.h`.

mod collision;
mod geometry;
mod video;

pub use collision::{Collision, ControllerMove, ControllerMoved, Hit, SweepHit, TreeActor, TreeObject};
pub use geometry::Geometry;
pub use video::{Decoded, Video, VideoInfo};

/// A failure reported by the native PhysX backend.
#[derive(Debug, Clone)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
