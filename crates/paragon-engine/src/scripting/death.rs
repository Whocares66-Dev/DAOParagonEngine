//! A creature's death played, as ExecuteEffect's sub-action 51 (0x007AAC10) plays its death effect: its first tick
//! and its later ticks are core's (`paragon_core::game::effects::death::death_step`, `execute_effect_holds_dead`), each
//! row played through the creature's one play; the body shows what core's plays tell it. The death is finished
//! (EVENT_TYPE_DEATH on its script) when the step's time core gave it ends.
//!
//! A decaying corpse's fade (`fade_corpses`) is here too.

mod controller;
mod fade;
mod hooks;
mod playback;

pub(crate) use controller::ControllerOffAt;
pub(super) use controller::controller_off;
pub(crate) use fade::{Fading, fade_part};
pub(super) use fade::{corpse_fades, fade_corpses};
pub(super) use hooks::{death_hooks, death_noticed, death_restarted};
pub(crate) use playback::Dying;
pub(super) use playback::{die, die_needed};

use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::world::state::object_table::ObjectId;

/// A drawing whose creature's death hook was told ([`DeathNotice`](paragon_core::game::effects::death::DeathNotice)), for [`death_hooks`].
#[derive(Component)]
pub(super) struct DeathNoticed;

/// A drawing whose creature's death began its step again ([`DeathRestart`](paragon_core::game::effects::death::DeathRestart)), for [`die`].
#[derive(Component)]
pub(super) struct DeathRestarted;

/// ECS state read and written while playing a death.
#[derive(SystemParam)]
pub(super) struct DeathBodies<'w, 's> {
    restarted: Query<'w, 's, (Entity, &'static Draws), With<DeathRestarted>>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut crate::world::level::Walker,
            Option<&'static Dying>,
        ),
    >,
    ids: Query<'w, 's, &'static ObjectId>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
}

#[derive(Default)]
pub(super) struct DeathScratch {
    restarted: Vec<u32>,
    drawings: Vec<(Entity, u32, bool)>,
}
