//! Sub-action 52, `Commands::MoveToPointsStart`'s walk through several places.

use crate::ai::multi_move::MultiMoveWalker;
use crate::ai::multi_move::Points;
use crate::ai::multi_move::deliver_reached;
use crate::ai::multi_move::first_goals;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::current_id;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;

/// One run of the walk through places of the creature's command under way (0x007A9BD0, once an update, [`crate::ai::multi_move`]):
/// the sub-action's answer, 0 going on, 1 done (the last place passed), or a failure (-4, -8, -9); none where the creature has
/// no such walk for its command. `met` is the in-the-way pass's meeting the controlled creature this update. The walker's path
/// goes into the controller's current slot for the run and is taken back after; the events it raises run on the creature's
/// script at once (`RunEventScript`, 0x007A9BD0), after the update's walk, before the next update.
pub(super) fn walk_points<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, met: bool) -> Option<i32> {
    let object = cx.object;
    let mut points = host.parts().0.points.take()?;
    if current_id(cx.f.world, object) != Some(points.command) {
        return None;
    }
    let here = host.here();
    // The first run (flag 0 clear) makes each place its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and 0,
    // [`first_goals`]), from where the creature stands.
    let goals = (!points.walk.begun).then(|| {
        first_goals(
            cx.f.world,
            &cx.ctx,
            cx.grid.as_deref(),
            object,
            here.xy(),
            &points.walk.places,
            points.range,
        )
    });
    let Points { walk, slots, .. } = &mut points;
    let (c, w) = host.parts();
    {
        let slot = slots.current();
        slot.path = std::mem::take(&mut w.path);
        slot.next = w.next;
        slot.search = w.search.take();
        slot.blocked = c.blocked;
    }
    let mut mover = MultiMoveWalker {
        world: &mut *cx.f.world,
        ctx: cx.ctx,
        grid: cx.grid.as_deref_mut(),
        object,
        here,
        walker: &mut *w,
        stall: &mut c.stall,
        slots: &mut *slots,
        ms: cx.frame_ms,
        met,
        reached: Vec::new(),
    };
    if let Some(goals) = goals {
        let mut goals = goals.into_iter();
        walk.first_run(&mut mover, |p| goals.next().unwrap_or(p));
    }
    let answer = walk.run(&mut mover);
    let reached = std::mem::take(&mut mover.reached);
    let slot = slots.current();
    w.path = std::mem::take(&mut slot.path);
    w.next = slot.next;
    w.search = slot.search.take();
    c.blocked = slot.blocked;
    deliver_reached(reached, object, |event| {
        cx.f.run_event_script(object, event);
    });
    if answer == 0 {
        host.parts().0.points = Some(points);
    }
    Some(answer)
}

/// The walk through places ended with the sub-action's answer: 1 done; any other its failure, whose end drops the walk with no
/// stop clip (`Commands::MoveToPointsEnd` 0x00746DC0 → `CCCreature::DropWalk` 0x006A2A20). The pause plays, as a move's end
/// has it.
pub(super) fn end_points<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, answer: i32) {
    let object = cx.object;
    let c = host.parts().0;
    c.moving = false;
    c.points = None;
    if answer == SUCCESSFUL {
        cx.f.world.complete(object, SUCCESSFUL);
        // The movement controller goes idle (`EnterIdle` 0x00A6ABF0: the pause over the movement tree, 0x00A6AC81).
        if host.parts().1.held.is_none() {
            host.enter_idle();
        }
    } else {
        host.parts().1.drop_walk();
        cx.f.world.complete(object, answer);
        host.play_pause();
    }
}

/// A move through several places (`Commands::MoveToPointsStart` 0x007457C0: sub-action 52, 0x007A9BD0), its first run now and
/// one each update after ([`walk_points`]): the places walked in turn, the way to the next searched ahead, the script told at
/// each, the first again after the last where it loops.
pub(super) fn begin_points<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
    resumed_mode: Option<i32>,
) {
    let object = cx.object;
    // Int 2, `GetMovementMode` (0x00745250) as the start asks it at 0x007457C0; a load's resume keeps the saved one.
    let mode = resumed_mode.unwrap_or_else(|| crate::ai::drive::creature_movement_mode(cx.f.world, object));
    let Some(points) = Points::of(command, mode) else {
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    };
    let c = host.parts().0;
    c.points = Some(points);
    c.moving = true;
    if let Some(answer) = walk_points(cx, host, false).filter(|a| *a != 0) {
        end_points(cx, host, answer);
    }
}

/// The walk through places at the boundary a script sees (the commands page's property 8 for its event 0x4F), for a drawn
/// creature, which its controller's update walks in the client pass ([`crate::game::commands::contract_tests::Stage::animate`]).
#[cfg(test)]
mod tests {
    use super::super::move_to_location::tests::{MOST_FRAMES, away, drawn_walker};
    use crate::ai::multi_move::{EVENT_REACHED, PASS_RADIUS};
    use crate::game::commands::contract_tests::{FRAME_MS, Stage, on};
    use crate::game::commands::{CLEARED, COMMAND_COMPLETE, CommandData, Location, MOVE_TO_POINTS, SUCCESSFUL};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{CLEAR_ALL_COMMANDS, GET_LOCAL_OBJECT};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;

    /// The places walked through, 3 m apart along the walker's line from where it starts.
    const PLACES: [Vec3; 3] = [
        Vec3::new(8.0, 10.0, 0.0),
        Vec3::new(11.0, 10.0, 0.0),
        Vec3::new(14.0, 10.0, 0.0),
    ];

    /// A walk through [`PLACES`] queued on `c`, not looping, from the first.
    fn walk_through(s: &mut Stage, c: u32) {
        let area = s.area;
        s.w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_POINTS,
                locations: PLACES
                    .iter()
                    .map(|&position| Location {
                        area,
                        position,
                        facing: 0.0,
                        orientation: None,
                    })
                    .collect(),
                ..CommandData::default()
            },
        );
    }

    /// `CSSubActionHandler::MoveToMultiLocations` (0x007A9BD0): at each place but the last of a walk that does not loop,
    /// once the creature is within the arrival radius of it (at least 1.5 m, the double at 0x00B03BE8, so it turns toward
    /// the next before it is on this one), it runs EVENT_TYPE_REACHED_WAYPOINT (0x4F) at once on its own script
    /// (`CCObject::RunEventScript` 0x00698960 at 0x007AA12D), creator itself, int 0 the place's index and int 1 the count,
    /// the walk still its command under way. The last place raises none: the move update's answer there is the
    /// sub-action's (0x007A9F4D), and the command ends with success.
    #[test]
    fn a_drawn_walker_through_places_tells_its_own_script_at_each_place_but_the_last_as_it_comes_near() {
        /// Within this of a place the walker has not yet come: it is told well before it stands there.
        const TOLD_BEFORE: f32 = 1.0;
        /// The band's slack past its radius (`WithinBand` 0x007A3090, the double at 0x00AF70B0).
        const BAND_SLACK: f32 = 0.05;
        let (mut s, c) = drawn_walker();
        s.listen(c, Vec::new());
        walk_through(&mut s, c);
        let mut frames = 0;
        while s.ran(c, EVENT_REACHED) == 0 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "never told");
        }
        let from_first = away(&s, c, PLACES[0]);
        assert!(
            from_first > TOLD_BEFORE && from_first <= PASS_RADIUS + BAND_SLACK,
            "told as it comes within a metre and a half: {from_first}"
        );
        let creator = s.cmd(
            c,
            GET_LOCAL_OBJECT,
            &[Value::Object(c), Value::String("creator".into())],
        );
        assert_eq!(
            (s.seen(c, "kind"), creator),
            (EVENT_REACHED, vec![Value::Object(c)]),
            "on its own script, from itself"
        );
        assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (0, PLACES.len() as i32));
        assert_eq!(s.seen(c, "cur"), MOVE_TO_POINTS, "the walk still under way");
        while s.ran(c, EVENT_REACHED) == 1 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "never told of the second");
        }
        assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (1, PLACES.len() as i32));
        while s.current(c) != 0 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "the walk never ended");
        }
        assert_eq!(s.ran(c, EVENT_REACHED), PLACES.len() as i32 - 1, "none at the last");
        assert!(away(&s, c, PLACES[2]) < 0.5);
        assert_eq!(s.completes(c), [(MOVE_TO_POINTS, SUCCESSFUL)]);
    }

    /// Commands' property 8 for the waypoint's event (`CCObject::RunCurrentCommand` 0x0073CB60: a command cleared during
    /// its sub-action's call answers -2, 0x0073CC4B, and the step ends nothing more; the clear's end queues its event,
    /// `ClearCurrentCommand` 0x0073C730 passing the immediate word 0): a walk through places whose event 0x4F's script
    /// clears its commands ends once, with -2 and a queued COMMAND_COMPLETE, and is told of no other place.
    #[test]
    fn a_waypoints_event_that_clears_its_walk_ends_it_once_with_minus_two() {
        let (mut s, c) = drawn_walker();
        // ClearAllCommands(OBJECT_SELF, TRUE).
        let clear = vec![
            Op::Const(Value::Int(1)),
            Op::SelfObject,
            Op::Action {
                command: CLEAR_ALL_COMMANDS,
                args: 2,
            },
        ];
        s.listen(c, on(EVENT_REACHED, clear));
        walk_through(&mut s, c);
        let mut frames = 0;
        while s.ran(c, EVENT_REACHED) == 0 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "never told");
        }
        assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_POINTS));
        assert_eq!(s.ran(c, COMMAND_COMPLETE), 0, "its event queued, not run");
        s.frames(20);
        assert_eq!(s.ran(c, EVENT_REACHED), 1);
        assert_eq!(s.completes(c), [(MOVE_TO_POINTS, CLEARED)]);
    }
}
