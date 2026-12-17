//! The interact command: a creature goes through a sync animation with a placeable or with another creature.
//!
//! A script tells a creature to interact with something (InteractWithObject): to sit down on a bench, kneel at an
//! altar, lean on a wall, embrace someone. For each such interaction the tables name the clips of its three phases,
//! Enter (sit down), a pose (sit, looping) and Exit (get up), and for a placeable where the creature must stand and
//! face for the clips to fit it. With another creature for a partner, each of the two plays its own side of the same
//! row.
//!
//! What this holds: nothing of its own. The command's steps are on its list: the walk, the turn, and the sync animation
//! (sub-action 53), whose data ([`Interacting`]) is the partner, whether its first run took the controller out of the
//! others' way, the phase playing and when that phase is over.
//!
//! What happens, in order:
//! 1. **The start** ([`interact_start`]) chooses where the creature must stand: the placeable's spot, with a walk there
//!    (sub-action 14) and a turn to the spot's facing (42); or the partner, with a walk up to it (15) and a turn to it
//!    (39); no walk and no turn where the script asked to skip the walk or the creature stands there already. The sync
//!    animation follows either way.
//! 2. **The walk and the turn** are steps as any walk's and turn's.
//! 3. **The animation** ([`run`], once in each of the creature's steps). Each run looks the partner up (gone: the
//!    command fails); the first takes the creature's controller out of the others' way and places it by hand. Each run
//!    then either waits for the phase playing, begins the next phase or ends the command. A phase begun
//!    ([`play_phase`]) plays the creature's clip for its time, placed against the partner in the Enter phase, and makes
//!    a creature partner play the clip of the other side from the same step.
//! 4. **The end**, whatever ended the command (the command's end runs `interact::interact_end`): the controller is back
//!    in the others' way and the creature back on the ground.
//!
//! The rules of the pieces (the choice of the spot, the order of the phases, the tables' cells, a clip's placement) are
//! [`crate::game::commands::interact`]'s and [`crate::game::sync`]'s; this file runs them in the command step, and asks
//! the creature's body ([`CommandHost`]) for the row it shows, its clips' seconds and the plays.
//!
//! In the exe: `Commands::InteractStart` 0x00743690, which adds the walk (sub-action 14 or 15), the turn and the
//! animation (1); the walks' handlers and `CSSubActionHandler::TurnToward` 0x007A51F0 as sub-actions 42 and 39 (2);
//! `CSSubActionHandler::InteractWithObject` 0x007A6EA0, sub-action 53, with `GetInteractionAnimation` 0x007A4BC0 and
//! `PlayClipWithPlacement` 0x007A6C10 (3); `Commands::InteractEnd` 0x007472E0 (4).

use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::approach_ranged::ApproachRanged;
use crate::game::carry_out::step::move_to_location::MoveToLocation;
use crate::game::carry_out::step::turn::{Toward, Turning};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::commands::CommandData;
use crate::game::commands::LOOPING;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::animation::Blend;
use crate::game::commands::interact;
pub use crate::game::commands::interact::Interacting;
use crate::game::commands::interact::Step;
use crate::game::commands::interact::Turn;
use crate::game::effects::animation::object_animation_loops;
use crate::game::sync::ClipRequest;
use crate::game::sync::Placement;
use crate::game::sync::compute_clip_placement;
use crate::game::sync::placed_clip_fades;
use crate::world::World;
use crate::world::game::Data;

/// The interact command's start (`Commands::InteractStart` 0x00743690, [`interact::begin`]): the walk to the spot
/// within 0.1 m (sub-action 14, `SetFloat(0, 0x3dcccccd)` at 0x0074379B, no int 2, so no weapon state) and the turn to
/// its facing (42), or the walk up to the partner (15) and the turn to it (39), or neither; then the sync animation
/// (53, 0x007438F9). A command with no partner named adds nothing and ends with success; a partner gone gets the
/// animation alone, whose first run fails (-7).
pub(in crate::game::carry_out) fn interact_start(
    world: &World,
    tables: &dyn Data,
    object: u32,
    command: &CommandData,
) -> Vec<Entry> {
    let animation = |partner| Entry::giving_way(SubAction::InteractWithObject(Interacting::new(partner)));
    let (partner, walk) = match interact::begin(world, tables, object, command) {
        Ok(start) => start,
        Err(SUCCESSFUL) => return Vec::new(),
        Err(_) => {
            return vec![animation(command.object(0))];
        }
    };
    let range = (interact::REPOSITION_RANGE, 0.0);
    let mut steps = match walk {
        None => Vec::new(),
        Some((spot, Turn::Facing(way))) => vec![
            Entry::giving_way(SubAction::MoveToLocation(MoveToLocation::new(Some(spot), range, 0))),
            Entry::giving_way(SubAction::Turn(Turning::facing(way))),
        ],
        Some((_, Turn::Partner)) => vec![
            Entry::giving_way(SubAction::ApproachRanged(ApproachRanged::new(partner, range, false))),
            Entry::giving_way(SubAction::Turn(Turning::new(Toward::Object(partner)))),
        ],
    };
    steps.push(animation(partner));
    steps
}

/// One run of the sync animation (sub-action 53, `CSSubActionHandler::InteractWithObject` 0x007A6EA0). The partner is
/// looked up on every run: gone, the command fails with TARGET_DESTROYED (0x007A6EED). The first run takes the
/// controller out of the way (interaction count 0, +0x778; +0x420, manual placement: [`interact::controller_off`]).
/// Then the phase sequence says what this run does ([`interact::Interaction::step`], on the interaction, pose, loops
/// and exit the command holds now): wait for the phase playing, play the next phase ([`play_phase`]), or end the
/// command. An end as COMMAND_LOOPING leaves the pose playing; any other end goes back to the pause.
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, st: &mut Interacting) -> Answer {
    let (object, now) = (cx.object, cx.now);
    let Some(command) = cx.current() else {
        return Answer::GoingOn;
    };
    let (id, pose, loops, play_exit) = interact::asks(command);
    let initiator = command.flag(interact::FLAG_INITIATOR);
    let partner_is_creature = match interact::interact_with_object_partner(cx.game.world, st.partner) {
        Ok(creature) => creature,
        Err(status) => return Answer::Failed(status),
    };
    if !std::mem::replace(&mut st.playing, true) {
        interact::controller_off(cx.game.world, object);
    }
    match st.sequence.step(id, pose, loops, play_exit, now >= st.ends) {
        Step::Wait => Answer::GoingOn,
        Step::Play(phase) => match play_phase(cx, host, st, (id, pose, loops, initiator), partner_is_creature, phase) {
            Ok(()) => Answer::GoingOn,
            Err(status) => {
                host.say(format!(
                    "{now:.2} s: object {object} has no clip for its interaction {id}"
                ));
                Answer::Failed(status)
            }
        },
        Step::End(status) => {
            host.say(format!(
                "{now:.2} s: object {object} completes its interaction, {status}"
            ));
            if status != LOOPING {
                host.play_pause(cx.game.world);
            }
            if status == SUCCESSFUL {
                Answer::Done
            } else {
                Answer::Failed(status)
            }
        }
    }
}

// A phase begun (0x007A6EA0 from 0x007A709D): the tables give the creature's clip for its side and a creature partner's
/// for the other ([`interact::interact_with_object_clips`]); none for the creature fails the command with INVALID_DATA
/// (0x007A70D0), the error answered here. The phase lasts the clip's step length, or for a looping clip its length
/// times the loops asked (0x007A70E7, 0x007A7145). The creature's clip is played, placed against the partner where the
/// tables say so, and the partner's is played on the partner from this same step (`PlayClipWithPlacement` 0x007A6C10 at
/// 0x007A7206 and 0x007A7261). A clip the creature has not got plays nothing and lasts no time: the phase is over at
/// the next run.
fn play_phase<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    st: &mut Interacting,
    (id, pose, loops, initiator): (i32, i32, i32, bool),
    partner_is_creature: bool,
    phase: u8,
) -> Result<(), i32> {
    let (object, now) = (cx.object, cx.now);
    let data = cx.game.tables;
    let table = interact::table_of(partner_is_creature);
    let clips = interact::interact_with_object_clips(
        data,
        partner_is_creature,
        initiator,
        phase,
        id,
        pose,
        host.playing_row(cx.game.world),
    )?;
    let row = clips.row;
    let looping = object_animation_loops(cx.game.world, data, object, row);
    let length = host.played_clip_seconds(cx.game.world, row);
    let step_length = if looping {
        length.unwrap_or(0.0)
    } else {
        host.step_seconds(cx.game.world, object, row)
    };
    st.ends = now + interact::phase_seconds(looping, length.unwrap_or(0.0), step_length, loops);
    if let (Some(length), Some(own)) = (length, clips.own) {
        let placement = own
            .placed
            .then_some(ClipRequest::new(st.partner, own.initiator, table, id))
            .and_then(|r| compute_clip_placement(cx.game.world, data, object, &r));
        // `PlayClipWithPlacement` (0x007A6C10): `Play(row, 1.0, -2.0, 1)`, or placed `PlayClipTimed` (0x007A4D50)'s
        // `Play(row, 1.0, rate, resetSyncRate)`, the placement's byte the constructor leaves 0 (0x007A23F0) and only
        // `PlayClipOnce` (0x007A5E80) sets: a placed interaction keeps its pair.
        let blend = placed_blend(placement.as_ref()).code();
        crate::animation::play::played(cx.game.world, cx.game.tables, object, row, 1.0, blend, !own.placed);
        if let Some(placement) = placement {
            host.clip_placed(cx.game.world, row, length, placement);
        }
    }
    if let Some(other) = clips.partner {
        let placement = other
            .placed
            .then_some(ClipRequest::new(object, other.initiator, table, id))
            .and_then(|r| compute_clip_placement(cx.game.world, data, st.partner, &r));
        host.play_on_partner(
            st.partner,
            other.row,
            placed_blend(placement.as_ref()),
            object_animation_loops(cx.game.world, data, st.partner, other.row),
            placement,
        );
    }
    host.say(format!(
        "{now:.2} s: object {object} interacts: phase {phase}, animation {row}, {:.2} s",
        st.ends - now
    ));
    Ok(())
}

/// The blend `PlayClipWithPlacement` (0x007A6C10) plays a phase's clip at. A placed clip goes through `PlayClipTimed`
/// (0x007A4D50), which fades it in at 3.0 where its placement's share reaches a hundredth and shows it at once below
/// that (0x007A4D83, [`placed_clip_fades`]); a clip not placed is played plain with the code -2.0, a fade over a fifth
/// of its length.
fn placed_blend(placement: Option<&Placement>) -> Blend {
    match placement {
        Some(p) if placed_clip_fades(p) => Blend::TRANSITION,
        Some(_) => Blend::Instant,
        None => Blend::ExitClip,
    }
}
