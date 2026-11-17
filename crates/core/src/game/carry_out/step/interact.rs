//! The interact command: a creature goes through a sync animation with a placeable or with another creature.
//!
//! A script tells a creature to interact with something (InteractWithObject): to sit down on a bench, kneel at an altar,
//! lean on a wall, embrace someone. For each such interaction the tables name the clips of its three phases, Enter (sit
//! down), a pose (sit, looping) and Exit (get up), and for a placeable where the creature must stand and face for the
//! clips to fit it. With another creature for a partner, each of the two plays its own side of the same row.
//!
//! What this holds: nothing of its own. The command's state is on the creature's body (`Carrying::interact`, an
//! [`Interacting`]): the partner, how far the command has come (walking, turning, playing), the phase playing and when
//! that phase is over.
//!
//! What happens, in order:
//! 1. **The start** ([`begin_interaction`]) chooses where the creature must stand and sends it walking there: to the
//!    placeable's spot, or up to a creature partner; nowhere where the script asked to skip the walk or the creature
//!    stands there already.
//! 2. **The walk done, the turn** ([`interaction`]): to the spot's facing, or to the partner.
//! 3. **The animation** ([`play_phases`], run once in each of the creature's steps). As it begins, the creature's
//!    controller is taken out of the others' way and the creature is placed by hand. Each run then looks the partner up
//!    (gone: the command fails) and either waits for the phase playing, begins the next phase or ends the command. A
//!    phase begun ([`play_phase`]) plays the creature's clip for its time, placed against the partner in the Enter
//!    phase, and makes a creature partner play the clip of the other side from the same step.
//! 4. **The end**, whatever ended the command (the command's end runs `interact::interact_end`): the controller is back
//!    in the others' way and the creature back on the ground.
//!
//! The rules of the pieces (the choice of the spot, the order of the phases, the tables' cells, a clip's placement) are
//! [`crate::game::commands::interact`]'s and [`crate::game::sync`]'s; this file runs them in the command step, and asks
//! the creature's body ([`CommandHost`]) for the row it shows, its clips' seconds and the plays.
//!
//! In the exe: `Commands::InteractStart` 0x00743690, which adds the walk (sub-action 14 or 15), the turn and the
//! animation (1); the turns' handler `CSSubActionHandler::TurnToward` 0x007A51F0 as sub-actions 42 and 39 (2);
//! `CSSubActionHandler::InteractWithObject` 0x007A6EA0, sub-action 53, with `GetInteractionAnimation` 0x007A4BC0 and
//! `PlayClipWithPlacement` 0x007A6C10 (3); `Commands::InteractEnd` 0x007472E0 (4).

use crate::game::carry_out::search::Searching;
use crate::game::carry_out::search::Then;
use crate::game::carry_out::search::step_search;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::Outcome;
use crate::game::carry_out::step::StepCx;
use crate::game::commands::CommandData;
use crate::game::commands::INTERACT;
use crate::game::commands::INVALID_DATA;
use crate::game::commands::LOOPING;
use crate::game::commands::animation::Blend;
use crate::game::commands::interact;
use crate::game::commands::interact::AfterWalk;
use crate::game::commands::interact::Interacting;
use crate::game::commands::interact::Step;
use crate::game::performing::row_loops;
use crate::game::sync::Placement;
use crate::game::sync::clip_placement;
use crate::game::sync::placed_clip_fades;

/// The interact command's start (`Commands::InteractStart` 0x00743690, [`interact::begin`]): the walk to the spot or the
/// partner is sub-action 14 or 15's (the move update's search, [`step_search`]), then the turn, then the animation; with no
/// walk to make the animation begins at once, the controller taken out of the way.
pub(super) fn begin_interaction<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let object = cx.object;
    match interact::begin(cx.f.world, cx.ctx.data, object, command) {
        Err(status) => cx.f.world.complete(object, status),
        Ok((st, walk)) => {
            let playing = st.playing();
            let c = host.parts().0;
            c.interact = Some(st);
            if let Some(goal) = walk {
                c.searching = Some(Searching {
                    command: command.id,
                    goal,
                    range: (interact::REPOSITION_RANGE, 0.0),
                    calls: 0,
                    then: Then::Interact,
                });
                step_search(cx, host);
            } else if playing {
                // Sub-action 53's first run: the controller off (interaction count 0, +0x778; +0x420, manual placement).
                interact::controller_off(cx.f.world, object);
            }
        }
    }
}

/// An interact command under way ([`crate::game::carry_out::carrying::Carrying::interact`]) at its creature's step. One the
/// scripts cleared, or whose walk failed, is let go (its end handler has run at the command's end). One still walking is
/// left to the walk. The walk or the turn done, what follows it begins: the turn, or the animation. The animation under
/// way is run ([`play_phases`]). None where the step goes on to the walk.
pub(super) fn interaction<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Option<Outcome> {
    let object = cx.object;
    let c = host.parts().0;
    let (command, playing, partner) = c.interact.as_ref().map(|st| (st.command, st.playing(), st.partner))?;
    let walking = c.moving || c.searching.is_some();
    let ours =
        cx.f.world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(|c| c.kind == INTERACT && c.id == command);
    if !ours {
        host.parts().0.interact = None;
        let (c, w) = host.parts();
        c.moving = false;
        c.searching = None;
        c.goal = None;
        w.stop_movement(true);
        w.turning = None;
        if cx.f.world.get(object).is_some_and(|o| o.current.is_none()) {
            host.play_pause();
        }
        return None;
    }
    if playing {
        play_phases(cx, host);
        return Some(Outcome::Done);
    }
    if walking {
        return None;
    }
    let goal = crate::game::combat::attack::turn_toward::turn_goal(cx.f, object, partner);
    let here = host.here();
    let (c, w) = host.parts();
    let st = c.interact.as_mut()?;
    // Debug: where the interaction's walk ended against its spot (the 0.25 m against vanilla's 0.15 m, #376).
    let line = (st.stage == interact::Stage::Walking).then_some(st.spot).flatten().map(|spot| {
        format!(
            "interaction walk ended: object {object} at {here:?}, spot {spot:?}, flat distance {:.3} m, path end {:?}",
            here.xy().distance(spot.xy()),
            w.path.last()
        )
    });
    match st.after_walk(goal, here) {
        AfterWalk::Failed => cx.f.world.complete(object, crate::game::combat::attack::FAILED),
        AfterWalk::Turn(a) => {
            c.moving = true;
            // CommandTurn's way: the standing turn is the movement controller's, the walk done once faced.
            w.running = false;
            w.turning = Some(a);
        }
        AfterWalk::Play => interact::controller_off(cx.f.world, object),
        AfterWalk::Nothing => {}
    }
    if let Some(line) = line {
        host.debug(&line);
    }
    Some(Outcome::Done)
}

/// One run of the sync animation (sub-action 53, `CSSubActionHandler::InteractWithObject` 0x007A6EA0). The partner is
/// looked up on every run: gone, the command fails with TARGET_DESTROYED (0x007A6EED). Then the phase sequence says what
/// this run does ([`interact::Interaction::step`], on the interaction, pose, loops and exit the command holds now): wait
/// for the phase playing, play the next phase ([`play_phase`]), or end the command. An end as COMMAND_LOOPING leaves the
/// pose playing; any other end goes back to the pause.
fn play_phases<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) {
    let (object, now) = (cx.object, cx.now);
    let Some(mut st) = host.parts().0.interact.take() else {
        return;
    };
    let Some(command) = cx.f.world.get(object).and_then(|o| o.current.clone()) else {
        return;
    };
    let partner_is_creature = match interact::interact_with_object_partner(cx.f.world, st.partner) {
        Ok(creature) => creature,
        Err(status) => {
            cx.f.world.complete(object, status);
            return;
        }
    };
    let (id, pose, loops, play_exit) = interact::asks(&command);
    match st.sequence.step(id, pose, loops, play_exit, now >= st.ends) {
        Step::Wait => {}
        Step::Play(phase) => {
            if let Err(status) = play_phase(cx, host, &mut st, &command, partner_is_creature, phase) {
                cx.f.world.complete(object, status);
                host.say(format!(
                    "{now:.2} s: object {object} has no clip for its interaction {id}"
                ));
                return;
            }
        }
        Step::End(status) => {
            cx.f.world.complete(object, status);
            host.say(format!(
                "{now:.2} s: object {object} completes its interaction, {status}"
            ));
            if status != LOOPING {
                host.play_pause();
            }
            return;
        }
    }
    host.parts().0.interact = Some(st);
}

/// A phase begun (0x007A6EA0 from 0x007A709D): the tables give the creature's clip for its side and a creature partner's
/// for the other ([`interact::interact_with_object_clips`]); none for the creature fails the command with INVALID_DATA
/// (0x007A70D0), the error answered here. The phase lasts the clip's step length, or for a looping clip its length times
/// the loops asked (0x007A70E7, 0x007A7145). The creature's clip is played, placed against the partner where the tables
/// say so, and the partner's is played on the partner from this same step (`PlayClipWithPlacement` 0x007A6C10 at
/// 0x007A7206 and 0x007A7261). A clip the creature has not got plays nothing and lasts no time: the phase is over at the
/// next run.
fn play_phase<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    st: &mut Interacting,
    command: &CommandData,
    partner_is_creature: bool,
    phase: u8,
) -> Result<(), i32> {
    let (object, now) = (cx.object, cx.now);
    let data = cx.f.data.ok_or(INVALID_DATA)?;
    let (id, pose, loops, _) = interact::asks(command);
    let table = interact::table_of(partner_is_creature);
    let initiator = command.flag(interact::FLAG_INITIATOR);
    let clips = interact::interact_with_object_clips(
        data,
        partner_is_creature,
        initiator,
        phase,
        id,
        pose,
        host.playing_row(),
    )?;
    let row = clips.row;
    let looping = row_loops(data, row);
    let length = host.played_clip_seconds(row);
    let step_length = if looping {
        length.unwrap_or(0.0)
    } else {
        host.step_seconds(cx.f.world, object, row)
    };
    st.ends = now + interact::phase_seconds(looping, length.unwrap_or(0.0), step_length, loops);
    if let (Some(length), Some(own)) = (length, clips.own) {
        let placement = own
            .placed
            .then(|| clip_placement(cx.f.world, data, object, st.partner, own.initiator, table, id))
            .flatten();
        host.play_row(row, placed_blend(placement.as_ref()), looping);
        if let Some(placement) = placement {
            host.clip_placed(row, length, placement);
        }
    }
    if let Some(other) = clips.partner {
        let placement = other
            .placed
            .then(|| clip_placement(cx.f.world, data, st.partner, object, other.initiator, table, id))
            .flatten();
        host.play_on_partner(
            st.partner,
            other.row,
            placed_blend(placement.as_ref()),
            row_loops(data, other.row),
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
/// (0x007A4D50), which fades it in at 3.0 where its placement's share reaches a hundredth and shows it at once below that
/// (0x007A4D83, [`placed_clip_fades`]); a clip not placed is played plain with the code -2.0, a fade over a fifth of its
/// length.
fn placed_blend(placement: Option<&Placement>) -> Blend {
    match placement {
        Some(p) if placed_clip_fades(p) => Blend::TRANSITION,
        Some(_) => Blend::Instant,
        None => Blend::ExitClip,
    }
}
