//! Draw a death begun by ExecuteEffect (sub-action 51, 0x007AAC10). The command owns
//! the first play and DEATH delivery. The drawing restores a saved pose and keeps the
//! corpse in its Dead loop until resurrection.
//!
//! A decaying corpse's fade (`fade_corpses`) is here too.

mod fade;
mod hooks;
mod playback;

pub(crate) use fade::{Fading, fade_part};
pub(super) use fade::{corpse_fades, fade_corpses};
pub(super) use hooks::{death_hooks, death_noticed};
pub(super) use playback::{die, die_needed};

use bevy::prelude::*;

/// A drawing whose creature's death hook was told ([`DeathNotice`](paragon_core::game::effects::death::DeathNotice)), for [`death_hooks`].
#[derive(Component)]
pub(super) struct DeathNoticed;
