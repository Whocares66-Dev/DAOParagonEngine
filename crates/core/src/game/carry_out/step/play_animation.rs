//! A PlayAnimation command's start.

use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::commands::CommandData;
use crate::game::commands::animation::PlayingAnimation;

/// A PlayAnimation, stepped as the exe's sub-action runs it (the host's step); it may end on its first step. Resumed (flag 0
/// set): at the animation and the phase the record names, for what is left of its step. The exe's handler makes no play call
/// then (0x007A4390); the clip the creature shows is the loop the loader plays from its start (`CCObject::LoadFromStruct`
/// 0x00698ED0, ObjectLoopingAnimation), the step's phase 1 ([`crate::game::carry_out::resumed_clip_plays`]); a one-shot's step runs out with the
/// creature standing. The loader records it as the current animation (`SetCurrentAnimation` at 0x00699045).
pub(super) fn begin_animation<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
    resumed: Option<(i32, u8, crate::game::commands::Subaction)>,
) {
    let (object, now) = (cx.object, cx.now);
    if let Some((animation, phase, saved)) = resumed {
        // The step is where the record puts it: TimeIndex gone of Length, and the record's other fields as read (a save taken
        // now keeps them).
        let length = saved.length_ms.max(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND;
        let elapsed = (saved.elapsed_ms.max(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND).min(length);
        // The lead the record holds (its int 5), which the steps before the save may have raised or cleared.
        let lead = saved.ints.get(5).copied().unwrap_or(0);
        host.parts().0.animation = Some(PlayingAnimation::resumed(command, animation, phase).with_lead(lead));
        if crate::game::carry_out::resumed_clip_plays(phase) {
            host.play_looping(animation);
        }
        let c = host.parts().0;
        c.until = Some(now + length - elapsed);
        c.step = Some((now - elapsed, length));
        c.kept = Some(saved);
        return;
    }
    host.parts().0.kept = None;
    // The tree change a kind 0 or 1 carries is sub-action 5 at the front: carried out before the clip plays.
    if let Some((order, true)) = crate::game::performing::animation_tree_order(command)
        && let Some(o) = cx.f.world.get_mut(object)
    {
        o.creature.tree_orders.push(order);
    }
    host.parts().0.animation = Some(PlayingAnimation::new(command));
    host.step_animation(cx.f.world, object, now);
}
