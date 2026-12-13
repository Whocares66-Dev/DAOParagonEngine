//! A creature's death played, as ExecuteEffect's sub-action 51 (0x007AAC10) plays its death effect. The death
//! effect (paragon-core's effects.rs) gives it `PendingDeath`; here what it was doing is dropped and the effect's
//! animation (+0x34, `paragon_core::game::effects::death::death_shown`: anim_base's Die 250 for an ordinary death, a
//! deathblow's React) is played, then the loop it goes on to (the row's TransitionTo: Die's is Dead, 3) held; the death
//! is finished (EVENT_TYPE_DEATH on its script) when the animation's step ends, by `play_death`. An unsync death plays
//! `(anim, 1.0, 2.5, 0)`, its timer the clip's length (0x007AB1D4-0x007AB24C); a sync death (a deathblow's) goes
//! through 0x007A7290 to 0x007A4D50, which plays the React at blend 3.0 (its record's +0x24 is 1.0) and sets the timer
//! to the React's AnimationStepLength (read 2026-10-23). The exe's sub-action then plays Dead (3) held each tick
//! (DAOLib dev/COMBAT.md); that the creature enters it by its clip's TransitionTo once the clip ends is the registered
//! one below. With no clip the step's time is 0 and DEATH follows at the next tick. A creature raised again (its health
//! above 0 again: IsDead is derived from health) stands.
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

use crate::creature::clipset::ClipSet;
use crate::scripting::performer::clips::RowAssets;
use crate::scripting::{Draws, performer::Performer};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::sync_align::SyncAlign;
use paragon_core::world::state::death_effect::PendingDeath;
use paragon_core::world::state::effects_holder::Effects;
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
    assets: RowAssets<'w>,
    deaths: Query<'w, 's, &'static mut PendingDeath, bevy::ecs::query::Allow<bevy::ecs::entity_disabling::Disabled>>,
    effects: Query<'w, 's, &'static mut Effects>,
    alignment: Query<'w, 's, &'static mut SyncAlign>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            Option<&'static Dying>,
            &'static Transform,
            Option<(
                &'static AnimationGraphHandle,
                &'static crate::world::level::ClipRest,
                &'static crate::world::level::ClipTree,
            )>,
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
