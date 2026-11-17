//! The interact command (type 37) and its start.

use crate::game::carry_out::search::Searching;
use crate::game::carry_out::search::Then;
use crate::game::carry_out::search::step_search;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::Outcome;
use crate::game::carry_out::step::StepCx;
use crate::game::commands::CommandData;
use crate::game::commands::INTERACT;
use crate::game::commands::interact;
use crate::game::commands::interact::AfterWalk;

/// An interact command (type 37) under way ([`Carrying::interact`]): ended by the scripts' clearing it, or by a failure of its
/// walk, the end handler (0x007472E0) has run at the command's end ([`interact::interact_end`]: the controller on, the manual
/// placement ended with its snap to the ground); its animation is the host's to step; its walk or turn done, the next step.
/// None where the step goes on.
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
        return Some(Outcome::Interact);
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

/// The interact command (type 37, 0x00743690, [`crate::game::commands::interact`]): the walk to the spot or the partner is sub-action 14 or 15's
/// (the move update's search, [`step_search`]), then the turn, then the animation.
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
