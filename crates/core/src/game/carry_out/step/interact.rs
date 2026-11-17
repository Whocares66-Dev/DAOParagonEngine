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

#[cfg(test)]
mod tests {
    use crate::game::carry_out::tests::Bare;
    use crate::game::combat::attack::TARGET_DESTROYED;
    use crate::game::commands::animation::Blend;
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    use crate::game::commands::interact::{TABLE_SYNC_CREATURE, TABLE_SYNC_PLACEABLE};
    use crate::game::commands::{INTERACT, INVALID_DATA, LOOPING, SUCCESSFUL};
    use crate::math::Vec3;
    use crate::scripting::commands::names::INTERACT_WITH_OBJECT;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::TableRows;
    use crate::world::state::object::ObjectType;

    /// The animation table's number among the m2da tables, and its Type bit of a looping row.
    const ANIMATIONS: i32 = crate::game::commands::animation::TABLE_ANIMATIONS;
    const TYPE_LOOPS: i32 = 1;
    /// An interaction with a bench (a row of the placeables' sync table): sit down, sit, get up.
    const SIT: i32 = 5;
    const SIT_DOWN: i32 = 700;
    const SITTING: i32 = 701;
    const GET_UP: i32 = 702;
    /// An interaction between two creatures (a row of the creatures' sync table): each side's embrace.
    const EMBRACE: i32 = 7;
    const EMBRACE_GIVEN: i32 = 710;
    const EMBRACE_TAKEN: i32 = 711;
    /// An interaction the tables have no row for.
    const UNKNOWN: i32 = 99;
    /// The clips' seconds.
    const SIT_DOWN_SECONDS: f32 = 1.0;
    const SITTING_SECONDS: f32 = 0.5;
    const GET_UP_SECONDS: f32 = 0.75;
    const EMBRACE_SECONDS: f32 = 1.0;
    /// The most frames a test waits for a command's end.
    const MOST_FRAMES: usize = 400;

    /// A stage with the two sync tables and the animation table's rows, a creature that has every clip, and a bench.
    fn stage() -> (Stage, u32, u32) {
        let mut table = TableRows::default()
            .int(TABLE_SYNC_PLACEABLE, "Enter", SIT, SIT_DOWN)
            .int(TABLE_SYNC_PLACEABLE, "Pose1", SIT, SITTING)
            .int(TABLE_SYNC_PLACEABLE, "Exit", SIT, GET_UP)
            .int(TABLE_SYNC_CREATURE, "Enter", EMBRACE, EMBRACE_GIVEN)
            .int(TABLE_SYNC_CREATURE, "EnterSync", EMBRACE, EMBRACE_TAKEN)
            .int(ANIMATIONS, "Type", SITTING, TYPE_LOOPS);
        for (row, name) in [
            (SIT_DOWN, "sit_down"),
            (SITTING, "sitting"),
            (GET_UP, "get_up"),
            (EMBRACE_GIVEN, "embrace_given"),
            (EMBRACE_TAKEN, "embrace_taken"),
        ] {
            table = table.text(ANIMATIONS, "AnimName", row, name);
        }
        let table: &'static TableRows = Box::leak(Box::new(table));
        let mut s = Stage::new();
        s.data = Some(table);
        let actor = actor(&mut s);
        let area = s.area;
        let bench = s.w.add(ObjectType::Placeable, "bench", "bench", area, Vec3::X);
        (s, actor, bench)
    }

    /// A creature that has every clip of the tests.
    fn actor(s: &mut Stage) -> u32 {
        let c = s.creature(Vec3::ZERO);
        let body = s.bodies.get_mut(&c).unwrap();
        body.clips.insert(SIT_DOWN, SIT_DOWN_SECONDS);
        body.clips.insert(SITTING, SITTING_SECONDS);
        body.clips.insert(GET_UP, GET_UP_SECONDS);
        body.clips.insert(EMBRACE_GIVEN, EMBRACE_SECONDS);
        body.clips.insert(EMBRACE_TAKEN, EMBRACE_SECONDS);
        c
    }

    /// `InteractWithObject(creature, partner, interaction, pose, loops, play exit, skip the reposition)` with the
    /// reposition skipped: the animation begins where the creature stands.
    fn interact(s: &mut Stage, creature: u32, partner: u32, interaction: i32, pose: i32, loops: i32, exit: bool) {
        s.cmd(
            creature,
            INTERACT_WITH_OBJECT,
            &[
                O(creature),
                O(partner),
                I(interaction),
                I(pose),
                I(loops),
                I(i32::from(exit)),
                I(1),
            ],
        );
    }

    /// Frames until the creature's command has ended: the seconds it was under way, from the step that started it.
    fn lasted(s: &mut Stage, c: u32) -> f32 {
        s.frame(FRAME_MS);
        let began = s.now;
        for _ in 0..MOST_FRAMES {
            if s.current(c) == 0 {
                return s.now - began;
            }
            s.frame(FRAME_MS);
        }
        panic!("the interaction never ended");
    }

    fn body(s: &Stage, c: u32) -> &Bare {
        &s.bodies[&c]
    }

    /// The rows a body was asked to play, in order.
    fn rows_played(s: &Stage, c: u32) -> Vec<i32> {
        body(s, c).played.iter().map(|(row, ..)| *row).collect()
    }

    /// The seconds the steps between the phases may add: each phase is begun by the step after the one that found the
    /// last over, and the command's end is found by the step after its last answer.
    fn slack(phases: usize) -> f32 {
        (phases as f32 + 2.0) * FRAME_MS / 1000.0
    }

    /// The phases in their order (0x007A6EA0: Enter, then the pose where a pose and loops are asked, then Exit where the
    /// exit is asked, then the answer 1), each for its clip's time: the one-shots their step length, the looping pose its
    /// length times the loops (0x007A70E7, 0x007A7145). The enter alone is placed against the partner (0x007A71ED) and so
    /// faded in at 3.0 (0x007A4D83); the others are played plain, at the fifth of their length. With a placeable for a
    /// partner nobody else is played on.
    #[test]
    fn an_interaction_plays_enter_then_its_pose_for_its_loops_then_its_exit_and_ends_with_success() {
        const LOOPS: i32 = 4;
        let (mut s, c, bench) = stage();
        interact(&mut s, c, bench, SIT, 1, LOOPS, true);
        let time = lasted(&mut s, c);
        let whole = SIT_DOWN_SECONDS + SITTING_SECONDS * LOOPS as f32 + GET_UP_SECONDS;
        assert!((whole..=whole + slack(3)).contains(&time), "{time}");
        assert_eq!(
            body(&s, c).played,
            [
                (SIT_DOWN, Blend::TRANSITION, false),
                (SITTING, Blend::ExitClip, true),
                (GET_UP, Blend::ExitClip, false)
            ]
        );
        let placed: Vec<i32> = body(&s, c).placed.iter().map(|(row, ..)| *row).collect();
        assert_eq!(placed, [SIT_DOWN]);
        assert!(body(&s, c).partner_played.is_empty());
        assert_eq!(s.completes(c), [(INTERACT, SUCCESSFUL)]);
    }

    /// With no exit asked the command ends with the pose (0x007A6EA0: the pose's end answers 1 unless flag 4 asks the
    /// exit), and with no loops asked there is no pose at all: the enter alone.
    #[test]
    fn without_loops_or_an_exit_asked_only_the_enter_plays() {
        let (mut s, c, bench) = stage();
        interact(&mut s, c, bench, SIT, 1, 0, false);
        let time = lasted(&mut s, c);
        assert!(
            (SIT_DOWN_SECONDS..=SIT_DOWN_SECONDS + slack(1)).contains(&time),
            "{time}"
        );
        assert_eq!(rows_played(&s, c), [SIT_DOWN]);
        assert_eq!(s.completes(c), [(INTERACT, SUCCESSFUL)]);
    }

    /// A pose asked with loops below 0 is held (0x007A6EA0: the pose's end answers 2 for loops below 0, and its time,
    /// a length times a negative count, is out at once): the command ends as COMMAND_LOOPING right after the enter and
    /// the exit is never played, asked or not.
    #[test]
    fn a_pose_held_for_ever_ends_the_command_as_looping_after_the_enter() {
        let (mut s, c, bench) = stage();
        interact(&mut s, c, bench, SIT, 1, -1, true);
        let time = lasted(&mut s, c);
        assert!(
            (SIT_DOWN_SECONDS..=SIT_DOWN_SECONDS + slack(2)).contains(&time),
            "{time}"
        );
        assert_eq!(rows_played(&s, c), [SIT_DOWN, SITTING]);
        assert_eq!(s.completes(c), [(INTERACT, LOOPING)]);
    }

    /// An interaction the table has no clip for answers -3 on the animation's first run (0x007A70D0): the command fails
    /// with COMMAND_FAILED_INVALID_DATA and nothing is played.
    #[test]
    fn an_interaction_the_table_has_no_clip_for_fails_with_invalid_data() {
        let (mut s, c, bench) = stage();
        interact(&mut s, c, bench, UNKNOWN, 1, 1, true);
        s.frames(3);
        assert_eq!(s.completes(c), [(INTERACT, INVALID_DATA)]);
        assert!(body(&s, c).played.is_empty());
    }

    /// The partner is looked up on every run (0x007A6EE2): one destroyed while a phase plays fails the command with
    /// COMMAND_FAILED_TARGET_DESTROYED at the creature's next step.
    #[test]
    fn a_partner_destroyed_while_a_phase_plays_fails_the_interaction_with_target_destroyed() {
        let (mut s, c, bench) = stage();
        interact(&mut s, c, bench, SIT, 1, 1, true);
        s.frames(3);
        assert_eq!(s.current(c), INTERACT);
        s.w.destroy(bench);
        s.frames(2);
        assert_eq!(s.completes(c), [(INTERACT, TARGET_DESTROYED)]);
    }

    /// With a creature for a partner the creature's own step plays both clips (0x007A7206, 0x007A7261): its side's on
    /// itself and the other side's on the partner, in the same step.
    #[test]
    fn the_creatures_step_plays_the_other_sides_clip_on_a_creature_partner() {
        let (mut s, giver, _) = stage();
        let area = s.area;
        let taker = s.w.add(ObjectType::Creature, "taker", "taker", area, Vec3::X);
        // The giver alone is given the command: `ForScript_InteractWithObject` on one creature (0x006A9390).
        s.functions()
            .interact_with_object(giver, taker, true, &[EMBRACE, 0, 0, 0, 1]);
        s.frames(2);
        assert_eq!(rows_played(&s, giver), [EMBRACE_GIVEN]);
        let on_partner: Vec<(u32, i32)> = body(&s, giver)
            .partner_played
            .iter()
            .map(|(partner, row, ..)| (*partner, *row))
            .collect();
        assert_eq!(on_partner, [(taker, EMBRACE_TAKEN)]);
    }

    /// A creature already showing the phase's clip, as the partner of a pair is once the other's step has played it on
    /// it, plays nothing again and plays nothing on its partner (`GetPlayingAnimation` against the row, 0x007A7198); the
    /// phase is timed all the same.
    #[test]
    fn a_creature_already_showing_the_phases_clip_plays_neither_side_again() {
        let (mut s, giver, _) = stage();
        let taker = actor(&mut s);
        s.bodies.get_mut(&taker).unwrap().showing = EMBRACE_TAKEN;
        // The taker's own command, as the script command gives the second creature of a pair (0x0065C110).
        s.functions()
            .interact_with_object(taker, giver, false, &[EMBRACE, 0, 0, 0, 1]);
        let time = lasted(&mut s, taker);
        assert!(body(&s, taker).played.is_empty());
        assert!(body(&s, taker).partner_played.is_empty());
        assert!((EMBRACE_SECONDS..=EMBRACE_SECONDS + slack(1)).contains(&time), "{time}");
        assert_eq!(s.completes(taker), [(INTERACT, SUCCESSFUL)]);
    }
}
