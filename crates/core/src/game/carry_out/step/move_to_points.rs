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
