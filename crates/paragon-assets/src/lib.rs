//! Dragon Age: Origins install index, file format readers/writers (pure Rust over `paragon-formats`),
//! with optional PhysX collision and FFmpeg Bink video decoding through `paragon-native`.

#[cfg(feature = "native")]
pub use paragon_native::{
    Collision, ControllerMove, ControllerMoved, Decoded, Hit, Planes, SweepHit, TreeActor, TreeObject, Video, VideoInfo,
};
pub mod atlas;
pub mod cache;
mod console;
pub use console::attach_parent_console;
pub mod player_profile;
pub mod profile;
pub mod save;
mod sound;
pub use sound::{AreaSound, MusicRegion};
mod face;
pub use face::{Face, FaceActor, FaceBone, FaceSet};
mod gad;
pub use gad::{Gad, sample_rotation_keys, sample_vector_keys};
pub use player_profile::Profile;
mod frame_effect;
pub use frame_effect::{
    BindSubject, Event as FrameEffectEvent, Filter as FrameEffectFilter, FrameEffectFile,
    Instruction as FrameEffectInstruction, Resource as FrameEffectResource, ResourceKind as FrameEffectResourceKind,
    Stage as FrameEffectStage, read_frame_effects,
};
mod effect;
pub use effect::{
    AgeKey, Attachment, ClipEvent, Effect, EffectExport, EffectItem, EffectLight, EffectRow, Emitter, RemoteMaterial,
    SpawnVolume, Splat, clip_events,
};
mod physics;
pub use physics::{PhysicsShape, ShapeKind, groups_mask_of, physics_object_get_groups_mask, physics_shapes};

mod game_types;
mod install;
pub use install::{
    AddInFolder, CONTENT_ADD_IN, EXECUTABLE_VERSION, add_in_items, add_in_records, check_game_version,
    collect_enabled_add_in_names, find_add_in_folder, load_add_ins, resolve_content_image,
};
mod render_types;
pub use game_types::*;
pub use render_types::*;

mod documents;
mod index;
pub mod pak;
#[cfg(windows)]
mod registry;
mod settings;

pub use documents::{documents_folder, profile_folder};
pub use index::{AddInRecord, Index};
pub use install::locate::{default_install, detect_install, game_install, is_install};
pub(crate) use settings::skipped_side;
pub use settings::{
    BindlessMode, Languages, campaign, language, mip_skip, set_campaign, set_language, set_texture_quality, set_voice,
    settled_languages, setup_language, texture_folder, texture_quality, voice,
};

#[cfg(test)]
mod tests;

/// A failure reported by the install index, format readers, or native PhysX/video backend.
#[derive(Debug, Clone)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

#[cfg(feature = "native")]
impl From<paragon_native::Error> for Error {
    fn from(error: paragon_native::Error) -> Self {
        Self(error.0)
    }
}

impl Error {
    /// What an error message begins with when a resource file exists on disk but its open or read failed.
    pub const READ_ERROR_PREFIX: &'static str = "read error: ";

    /// Whether this is such a file that could not be read, as against one that is not there or does not parse. A caller
    /// treating a failed read as "absent" would hide it (an item's .uti unread leaves the creature without its armour).
    pub fn is_read_error(&self) -> bool {
        self.0.starts_with(Self::READ_ERROR_PREFIX)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
