//! Abilities (DAOLib dev/ABILITIES.md; dev/TURN_BASED.md, "A command's timed phases"): the host of a use of an ability.
//! One CommandUseAbility is one use, its rule core's (`paragon_core::game::cast::use_ability`: the checks, the
//! approach, the turn, COMMAND_PENDING, the conjure and the cast, each a step of the command run by the creature's
//! command step); what it asks of the caster's body and of the scene is answered here (`Host`, built by the command
//! step's host, commands.rs's `CommandHost::using`), the projectile it launches heard leaving here
//! (`projectile_launched_sound`; core makes it at the caster's hold node). Every projectile, an arrow's, an ability's
//! and a script's, is a world object of core's (`paragon_core::game::effects::projectiles`), flown each frame before
//! the creatures' updates (`abilities_frame`, the projectile manager's update over the level's rays; DAOLib
//! dev/ANIMATION.md:1132, dev/COMBAT.md:161 and dev/ABILITIES.md:91). An aimed ability (abi_base Flags & 1, a bow
//! talent) is shot as a ranged attack is.

mod approach_timer;
mod carrier;
mod caster;
mod projectiles;
mod timing;

#[cfg(test)]
mod approach_timer_tests;
#[cfg(test)]
mod cast_end_tests;
#[cfg(test)]
mod step_length_tests;

pub(super) use approach_timer::tick_approach;
pub(super) use carrier::Host;
pub(super) use caster::Caster;
pub(super) use projectiles::{
    ProjectileShapes, abilities_frame, clear_failed_uses, failed_uses_waiting, projectile_launched_sound,
    read_projectile_shapes,
};
pub use timing::cast_events;
