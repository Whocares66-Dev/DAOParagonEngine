//! Animation records, clip travel, and the category 20 GAD crossing.

use crate::math::{Quat, Vec3};

use super::super::{
    actions::undo_applied_gad,
    actor::{covers, get_stage_local_orientation},
    actor_gads::{self, Extended, Placed, get_extended_gad_orientation},
};
use super::placement::{add_stage_delta, mul_stage_turn, set_place, standing};
use super::{ActorState, Ctx, WEIGHT_SCALE};

/// How near its end (`tLocal > (stop - start) - 1e-5`, strict, 0x007DB77B) a clip with ExtendGad stores its last keys.
pub(super) const EXTEND_NEAR_END: f32 = 1e-5;

/// A clip's delta turned as the engine turns it before it is added or stored (`RotateGadDelta` 0x007D3C80): by the
/// actor's own orientation when it is the cut's henchman, then by the product of the extended GADs' orientations that
/// were applied directly ([`actor_gads::get_extended_gad_orientation`] 0x007D3A90). The henchman's own turn is
/// `GetStageLocalOrientation` applied to the vector first (0x007D3CA7), read off the model (`GetOrientation`
/// 0x007CDEA0): how the actor stands turned ([`standing`]), whether or not a track or action has set its turn yet. The
/// henchman is taken to be the actor the cut's CutsceneHenchmanTag names: that the player's +0x22C holds that actor is
/// not shown by 0x007D3C80 itself (#169, dev/inferences.csv).
pub fn rotate_gad_delta(ctx: &Ctx, a: usize, state: &ActorState, delta: Vec3) -> Vec3 {
    let mut delta = delta;
    if ctx.henchman == Some(a) {
        let (_, own) = standing(ctx, a, state);
        delta = get_stage_local_orientation(own, ctx.stage.1).rotate(delta);
    }
    get_extended_gad_orientation(&state.extended).rotate(delta)
}

/// `ActionPlayAnimation::Update` (0x007DB400) as it bears on the actor's place: the action's applied travel reset (CALL
/// 0x007DB437); an action whose clip is no overlay (the action's +0x68 clear, 0x007DB488) drops the actor's clip
/// records its window no longer covers (`RemoveAnimationsNotCovering` CALL 0x007DB4A7), each taking back the travel its
/// action last applied directly (`UndoAppliedGad` 0x007D10B0, CALL 0x007D611E); its own clip recorded where it is not
/// (`VectorIndexOf` CALL 0x007DB6E5, the push CALL 0x007DB6F2); then the travel step ([`gad_update`]).
pub fn animation_update(ctx: &Ctx, a: usize, n: usize, t: f32, state: &mut ActorState) {
    state.applied.remove(&n);
    if !ctx.host.clip_is_overlay(a, n) {
        remove_animations_not_covering(ctx, a, state, t);
    }
    if !state.recorded.contains(&n) {
        state.recorded.push(n);
    }
    gad_update(ctx, a, n, t, state);
}

/// `Actor::RemoveAnimationsNotCovering` (0x007D6080): each clip record whose action's window does not cover `t` (`t <
/// start || stop <= t`) is dropped, in order, and its action's directly applied travel taken back (`UndoAppliedGad`
/// 0x007D10B0: not for a clip with ExtendGad, 0x007D10D5; the place less the delta, the turn times the conjugate, then
/// `ResetAppliedGad` CALL 0x007D113E).
pub fn remove_animations_not_covering(ctx: &Ctx, a: usize, state: &mut ActorState, t: f32) {
    let actions = &ctx.actors[a].actions;
    let mut recorded = std::mem::take(&mut state.recorded);
    recorded.retain(|&m| {
        let Some(y) = actions.get(m) else {
            return false;
        };
        if covers(y.start, y.stop, t) {
            return true;
        }
        let Some(applied) = state.applied.remove(&m) else {
            return false;
        };
        let place = state.position.unwrap_or(Vec3::ZERO);
        let orientation = state.orientation.unwrap_or(Quat::IDENTITY);
        if let Some((p, o)) = undo_applied_gad(y.extend_gad, applied, place, orientation) {
            if state.position.is_some() {
                set_place(ctx, a, state, p, false); // UndoAppliedGad's SetStagePlace
            }
            if state.orientation.is_some() {
                state.orientation = Some(o);
            }
        }
        false
    });
    state.recorded = recorded;
}

/// An animation action with PlayGad (`AnimatedAction::Update` 0x007DB400, normally category 20): the clip's travel.
///
/// While it is live the keys are sampled at the time since its start and the delta rotated by [`rotate_gad_delta`]
/// (`ApplyGadStep` 0x007D92E0). Without BlendGad the position goes on the actor's stage-local place and the orientation
/// is `cur x gad` (0x007D93D1); with BlendGad it goes on the actor's blend list with the weight `clamp(curve 0 at the
/// cut's time / 100, 0, 1)` (0x007DB45A..0x007DB486, `AddBlendGad` 0x007D8180), resolved after category 20.
///
/// The step adds the sampled key whole to the actor's stage-local place (`GetStageLocalPosition` + key,
/// `SetStagePlace`, 0x007D92E0): the keys are the clip's travel from its start, read at the time since its start (no
/// StartOffset, no speed), so over a track, which sets the place afresh each step, the sum is the track plus the key;
/// with no track under it the place climbs by the key at every update, as in the engine. Place and turn both start from
/// where the actor stands ([`standing`]: the model's, as `GetStageLocalPosition` CALL 0x007D939E and
/// `GetStageLocalOrientation` CALL 0x007D93D1 read them), so an actor no track has placed yet travels from its bound or
/// drawn pose.
///
/// A clip with ExtendGad that has reached its end (`tLocal > (stop - start) - 1e-5`, strict, 0x007DB77B) does not run
/// its live step: once (the flag at +0x84) its last keys are stored on the actor's extended list (`AddExtendedGadAtEnd`
/// 0x007D9450), the position rotated as above and the orientation as stored, with that weight if it has BlendGad and
/// none (-1) if not, and its ApplyFutureGads (+0x83). The engine's update runs only for `t <= stop + 1e-4`, so the
/// entry is made if a step lands in (stop - 1e-5, stop + 1e-4]: every action's stop is a step time (0x007DD4C0), so
/// this one does, exactly at the stop.
pub fn gad_update(ctx: &Ctx, a: usize, n: usize, t: f32, state: &mut ActorState) {
    let x = &ctx.actors[a].actions[n];
    if !x.play_gad {
        return;
    }
    let weight = (ctx.sample(a, n, 0, t) / WEIGHT_SCALE).clamp(0.0, 1.0);
    if x.extend_gad && t - x.start > (x.stop - x.start) - EXTEND_NEAR_END {
        if state.extended_done.insert(n) {
            // `AddExtendedGadAtEnd` (0x007D9450, called at 0x007DB77B's branch): the lists' last keys themselves.
            let (position, orientation) = ctx.host.travel_last_keys(a, n);
            let position = rotate_gad_delta(ctx, a, state, position.unwrap_or(Vec3::ZERO));
            // The last four floats as they are stored (`ReadFloat` 0x004EBD30 at 0x007D950A..0x007D955A), not
            // normalised.
            state.extended.push(Extended {
                position,
                orientation: orientation.unwrap_or(Quat::IDENTITY),
                weight: x.blend_gad.then_some(weight),
                future: x.apply_future_gads,
            });
        }
        return;
    }
    let (position, orientation) = ctx.host.travel_at(a, n, t);
    let delta = rotate_gad_delta(ctx, a, state, position.unwrap_or(Vec3::ZERO));
    // The sampled key as `SampleRotationKeys` (CALL 0x007D9375) gives it: handed on, multiplied in and kept as it is,
    // not normalised (no call between 0x007D9375 and its uses at 0x007D93DC, 0x007D93FD and 0x007D943C touches it).
    let orientation = orientation.unwrap_or(Quat::IDENTITY);
    if x.blend_gad {
        state.blend.push((weight, delta, orientation));
        return;
    }
    let q = ctx.stage.1;
    let moved = q.rotate(delta);
    add_stage_delta(ctx, a, state, delta); // ApplyGadStep's SetStagePlace CALL 0x007D93BD
    mul_stage_turn(ctx, a, state, orientation); // SetStageLocalOrientation CALL 0x007D93E8, storeBase 0
    // The step's travel kept as the action's applied record (+0x90, +0xA0), which an undo takes back.
    state.applied.insert(n, (moved, orientation));
}

/// The crossing of category 20 (`UpdateBetweenCategories` 0x007D8610 -> `ApplyExtendedGads` 0x007D84A0 at 0x007D8642,
/// then `ApplyBlendGads` 0x007D8240 at 0x007D8649): [`actor_gads::cross_twenty`] over the actor's extended and
/// blend lists. Both start from where the actor stands ([`standing`]: the model's place and turn, as
/// `GetStageLocalPosition` and `GetStageLocalOrientation` read them, ApplyBlendGads' CALL 0x007D842A and 0x007D8456),
/// and an entry applied sets both (`SetStagePlace` and `SetStageLocalOrientation`), so an actor no track has placed yet
/// moves from its bound or drawn pose.
pub fn cross_twenty(ctx: &Ctx, a: usize, state: &mut ActorState) {
    let mut blend = std::mem::take(&mut state.blend);
    let (position, orientation) = standing(ctx, a, state);
    let mut placed = Some(Placed { position, orientation });
    let moved = actor_gads::cross_twenty(&mut placed, ctx.stage.1, &state.extended, &mut blend);
    if moved && let Some(placed) = placed {
        set_place(ctx, a, state, placed.position, false); // ApplyExtendedGads' SetStagePlace CALL 0x007D859C, ApplyBlendGads' 0x007D8448
        state.orientation = Some(placed.orientation);
    }
}
