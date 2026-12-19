//! A creature's head and eyes turned toward what it looks at, as the engine's look-at does it (lib-agent-2, animlayer
//! section 3 and face-eyes: `CCCreature::GetLookAt` 0x0069E9D0, the `look_at` table 229, `PartLookAtController::Update`
//! 0x007F53E0).
//!
//! The look-at itself is core's (`paragon_core::animation::looking::LookAt`: its state, slots, aim, parts and glances,
//! and its frame). This holds it on the creature's figure with the clips its parts play, gathers what the frame needs
//! of the app (the conversation's line, the cut's head tracking, the model's eyes, its level of detail) and runs the
//! frame in the creature's own pass ([`update_look_at`], before the commands step, as `CCCreature::UpdateLookAt`
//! 0x0069EAF0 runs in `CCCreature::AIUpdate` 0x006BD4D0), then, after Bevy's animation has written the pose, draws the
//! parts' clips on the bones ([`look_at`]). The controlled creature's resting offset and its cursor's slot are the
//! explore mode's, written after the world pass and read by the next frame's look-at ([`controlled_look`]).
//!
//! The Head takes the direction to the target relative to the creature's facing, and the Eyes what the head's turn
//! leaves of it, each limited to what it may turn (the head 45 degrees of yaw and 10 of pitch, the eyes 20 and 10), and
//! turns toward it at its own speed (the eyes 360 degrees a second, the head 20 to 200 by how far there is to go, both
//! times a multiplier). The yaw is played as the time in a 6 s additive clip (-45 to +45 degrees across it), the pitch
//! as the weights of the centre, up and down clips (`mh_o.headmid`, `headhigh`, `headlow`, and `eyemid`, `eyehigh`,
//! `eyelow`).
//!
//! Where the engine adds those clips to the pose, this reads their keys and adds them itself, to the bones after the
//! animation has been written, the clips' play nodes not being in the creature's graph. An additive clip's key is a
//! turn in the bone's parent's frame, put on as `delta * pose` (the sampler 0x00545020 through 0x008111E0,
//! dev/ANIMATION.md "Additive and override clips"): on the eyes, whose rest is a 120 degree turn, a delta on the other
//! side turns them about another axis (the eyes rolled up and aside, much white showing).
//!
//! The limit is one on the whole turn, blended by its axis (`limited`, ANIMATION.md "Clamp").
//!
//! Targets (automatic mode, 0x006CAD80), its slots tried in order, the first that is in front of the creature and near
//! enough: slot 1, a conversation's (no limit): at a line with no cut the speaker and the controlled creature look at
//! each other (ShowLine 0x0068E250, `SetLookAtTarget` 0x0069EAA0) until the conversation ends, and a bark's line has
//! its speaker and listener look at each other until its entry ends (`CAmbientDialogManager::PlayLine` 0x006FE4A0,
//! `EndEntry` 0x006FF020: calls on core's `World::look_at`); slot 3, a glance at the controlled creature within 5 m,
//! from a decision made every 1.5 to 4 s (70 % to look at it when not looking, half to keep looking when it was), which
//! the controlled creature makes none of. Slot 2 is the controlled creature's own, the object under the cursor (after
//! 250 to 500 ms, `UpdateCursorShape` 0x0070FE99) or the target `SelectTarget` (0x0070D147) selected, the last writer
//! winning; the candidates are tried 0 (attack), 1, 2 (25 m), 3, the first present, not stealthed, in front and in
//! range wins (0x006CAD80). With no target at all the controlled creature's resting offset (`SetLookAtOffset`
//! 0x0069EAC0) is the camera's heading and pitch less its facing, each frame (`UpdateLookAtOffset` 0x0070B7D0):
//! [`controlled_look`].
//!
//! A creature a cut binds has its look-at put back to neutral and switched off (0x007F2460: 0x006CAB90, `+0x16C = 0`),
//! and on again, from neutral at a multiplier of 1, when it is let go (0x007F2800); in a conversation that is at its
//! end. Meanwhile only the cut's head tracking (action 28) turns it, toward the eyes of the actor it names, and it
//! holds where it was left between. The frame it turns from is the actor's as the cut has it now: each step of an actor
//! with a head tracking that makes the call (0x007D8610 and 0x007D0D00 → 0x007D0850) hands the look-at the actor's
//! current place and orientation (0x007D07A0 → 0x006CA040: +0xE0 and +0x100), and the model's eye offset (+0x110) only
//! as the actor's realign flags pass it (`Realign`, core's cutscene.rs): at the cut's start, by a realigning action or
//! by `RealignCont`, and when it is beyond the limit of the one held; otherwise the look-at keeps its offset (#348: a
//! facing kept from the conversation's first cut turned Gorim's head away from the hero in the next).

use bevy::app::AnimationSystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use crate::input::cursor::ResetCursor;

mod controlled;
mod frame;
mod rig;
#[cfg(test)]
mod tests;

pub(crate) use controlled::controlled_look;
pub(crate) use frame::update_look_at;
pub use rig::{LookAt, make};
pub(crate) use rig::{look_at, make_from_trees};

/// The bones the look turns, by name in lower case: the head's, the eyes' and the body's.
pub const BONES: [&str; 9] = [
    "neck",
    "neck1",
    "head",
    "eye_left",
    "eye_right",
    "lowerback",
    "chest",
    "chest1",
    "chest2",
];

/// `Actor::Reset` (0x007D8920) ran on the creature's actor, as the cut's teardown (`CutscenePlayer::Teardown`
/// 0x007E10A0) runs it on every actor: its look-at is reset to neutral and its clips begun again unless the cut's
/// conversation lists the creature
/// ([`paragon_core::conversation::cutscene::actor_realign::resets_look_at_at_cut_end`]). Taken by the look-at's system.
#[derive(Component)]
pub struct ActorReset {
    pub participant: bool,
}

pub struct LookAtPlugin;

impl Plugin for LookAtPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ResetCursor>()
            .add_systems(
                Update,
                (controlled::cursor_spot
                    .pipe(controlled_look)
                    .in_set(crate::frame::ModeUpdateSet),),
            )
            // `UpdateLookAt`, the client pass's (`CCCreature::AIUpdate` 0x006BD4D0), after the movement and its root
            // motion.
            .add_systems(
                crate::scripting::world_pass::ClientPass,
                update_look_at.after(crate::creature::root_motion::RootMotionSet),
            )
            // A script cut's mode runs no client pass (0x00641F90): the cut's update moves its actors' looks itself.
            .add_systems(
                Update,
                update_look_at
                    .after(crate::conversation::cutscene::CutsceneStepSet)
                    .run_if(
                        |mode: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>| {
                            mode.is_some_and(|m| !m.runs_world())
                        },
                    ),
            )
            .add_systems(
                PostUpdate,
                look_at.after(AnimationSystems).before(TransformSystems::Propagate),
            );
    }
}
