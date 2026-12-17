//! A visual effect out of the game's files, over bytes: the effects table's row naming it (`vfx_base.gda` and its
//! add-ins, merged), its model's emitters (`nemt`), point lights (`nplt`), crust hooks (`crst`), emitter groups
//! (`nemg`), target groups (`emtg`), meshes (`mshh`) and plain nodes with every parameter as the file has it, and how
//! its clips name them.
//!
//! Sources: DAOLib's reading (`src/dao/core/Effect.h`, `Effect.cpp`, DAOLib #181), over all 600 effect models the game
//! takes (`fx*.mmh`) and `vfx_base.gda`'s 993 rows, and the exe's runtime readers it cites (`ReadEmitterBlueprint`
//! 0x00592C60, `ReadEmitterSplatParams` 0x005902D0, remote material 0x005960E8, model size choice 0x007EA550).

mod emitter;
mod fields;
mod hierarchy;
mod parameter;
mod table;
#[cfg(test)]
mod tests;

pub use self::emitter::{AgeKey, Attachment, Emitter, SpawnVolume, Splat};
pub use self::fields::{Raw, RawValue};
pub use self::hierarchy::{Driven, Effect, Item, Light, Part, RemoteMaterial, read};
pub use self::parameter::Parameter;
pub use self::table::{Row, SizedModel, Sound, model_slots, row_of};

/// The tree's nodes that are an effect's phases, each a clip.
pub const IMPACT: &str = "vfximpact";
pub const DURATION: &str = "vfxduration";
pub const CESSATION: &str = "vfxcessation";
