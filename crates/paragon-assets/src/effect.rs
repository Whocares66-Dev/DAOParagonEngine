//! A visual effect (core's `dao/core/Effect.h`, DAOLib #181, its `dev/EFFECTS.md`): the visual
//! effects table's row naming its model and tree, and the model's nodes with what each is, an
//! emitter, a point light or a crust hook; and a clip's events (`clip::EventsOf`), parsed in pure
//! Rust via `paragon_formats`.

mod clip;
mod model;
mod row;

pub use clip::{ClipEvent, clip_events};
pub use model::{
    AgeKey, Attachment, Effect, EffectExport, EffectItem, EffectLight, Emitter, RemoteMaterial, SpawnVolume, Splat,
};
pub use row::EffectRow;
