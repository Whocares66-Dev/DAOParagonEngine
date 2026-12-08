//! An attack command's steps carried out (DAOLib dev/COMBAT.md, "The attack command"; dev/TURN_BASED.md, "How close a
//! melee attack strikes from"). One command is one swing: the attacker walks into reach of its target, turns to face
//! it, the scripts resolve the blow in COMMAND_PENDING ([`crate::game::combat::attack::swing::attack_pending`]), the
//! swing plays, its impact sends the attacker ATTACK_IMPACT per hand
//! ([`crate::game::combat::attack::swing::attack_impact`]), and the command ends with COMMAND_SUCCESSFUL, after which
//! the AI queues the next. A ranged weapon's attacker (Type 5 or 6, a bow or a staff) approaches into its band and
//! shoots; a melee one walks to its place on the target's melee ring (the places' layout: DAOLib
//! dev/TURN_BASED.md:201-247). A large creature with turn attacks strikes to the side. A shot's arrow flies as its own
//! object once loosed (`super::fly_arrows`).
//!
//! The command is its steps on its owner's list ([`crate::game::carry_out::sub_actions`]), in order:
//! 1. the approach (sub-action 4, `CSSubActionHandler::ApproachMelee` 0x007AA560, to the attacker's place on the
//!    target's melee ring; or 15, `ApproachRanged` 0x007AA200, into the weapon's band): [`approach_run`];
//! 2. the preparation (50, `CSSubActionHandler::AttackPrepare` 0x007A6150): the weapons drawn standing where they are
//!    not (48 put in front), then the turn and the swing or the shot, or the side turn attack alone: [`prepare_run`];
//! 3. the turn to face the target (39, `TurnToObject` 0x007A69E0 through `TurnToward` 0x007A51F0): [`turn_run`];
//! 4. the blow: the swing (1, `CSSubActionHandler::Swing` 0x007A87C0), the shot (2, `ShotPending` 0x007A6490 and the
//!    aim and fire it queues) or the side turn attack (13, `AttackPendingTurn` 0x007A3440): [`strike_run`].
//!
//! `Commands::AttackStart` (0x00742FD0) adds the first two with byte 0 ([`AttackOrder`]); `AttackPrepare` adds the
//! swing and the side turn attack with byte 1 and the turn and the shot with byte 0, so a soft clear ends the attack
//! but for its swing and its draw. A step's failure is its answer, with which the runner ends the command; the attack's
//! end on the body (`Commands::AttackEnd` 0x00746B30) is the command's end's, at the owner's next step
//! (`crate::game::carry_out::step`(crate::game::carry_out::step)).
//!
//! What a step asks of the attacker's body (its clips, its walk, its turn, its root motion) and of the scene (the
//! level's rays, the walk grid, the arrows shown and heard) it asks of its [`AttackHost`], which the app answers with
//! Bevy's players and the install. What a use's steps ask too is [`CarrierHost`]'s.

mod approach;
mod prepare;
mod ranged;
mod strike;
#[cfg(test)]
mod tests;

pub(crate) use approach::attack_steps;
pub use approach::{AttackApproach, approach_run, turn_run};
pub(crate) use prepare::prepare_run;
pub(crate) use strike::strike_run;
pub use strike::{Strike, StrikeKind};

use crate::game::carrier::CarrierHost;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::sync::Placement;
use crate::math::Vec3;
use crate::world::World;

/// What an attack asks of its host beside what every carrier asks ([`CarrierHost`]): the attacker's body as the
/// sub-action handler drives it, its swings' clips, and the scene its arrows are shown and heard in.
pub trait AttackHost: CarrierHost {
    /// The approach's arrival (`StopMovement`): the movement controller leaves its moving state, so the turn can begin
    /// from idle. No clip is asked for; the controller's own stop plays.
    fn stop_movement(&mut self);
    /// The row's clip played once at `speed`, faded in over `fade` seconds (none: the usual blend); the creature has
    /// it.
    fn play_at(&mut self, row: i32, speed: f32, fade: Option<f32>);
    /// The pause played, looping, at the usual blend: what a creature with no clip for a step's row shows.
    fn play_pause(&mut self);
    /// Whether the creature's figure was built with a weapon in each hand: the style of a bare model, with nothing
    /// equipped in the world.
    fn built_dual_wield(&self) -> bool;
    /// `AnimationStepLength` (0x006957A0) of the row over the creature's own trees, seconds: the clip and what it runs
    /// on into, up to the first loop ([`crate::animation::animation_step_length`]).
    fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32;
    /// The row's clip, of `seconds`, given an animation placement (`ApplyAnimationPlacement` 0x007A3370).
    fn placed(&mut self, object: u32, row: i32, seconds: f32, placement: Placement);
    /// The arrow let go, for its sound: from where to where it is heard to fly, and for how long.
    fn arrow_launched(&mut self, shooter: u32, target: u32, row: i32, from: Vec3, to: Vec3, seconds: f32);
}

/// A step's failure with `status`: the trace told; the runner ends the command with the answer
/// (`ClearCurrentCommand(answer, 1, 1, 0)`, `StepCommands` 0x0073D436), whose shared end lets go of the attacker's ring
/// place.
fn fail(host: &mut dyn AttackHost, object: u32, status: i32) -> Answer {
    let now = host.now();
    host.say(format!("{now:.2} s: object {object} ends its attack: {status}"));
    Answer::Failed(status)
}
