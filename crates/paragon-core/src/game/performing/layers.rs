//! Overlay eligibility, animation activity, and layer weights.

use super::reactions::{EVADE_V1, EVADE_V2};
use crate::animation::clip_end::BLEND_START_WEIGHT;
use crate::animation::clip_set::Sampling;
use crate::world::game::Data;

/// The overlay animations the scripts ask for with PlayAdditiveAnimation: anim_base 103, the hit's
/// flinch of body and face (humanoid_overlay.anb's `bdmg`, mh_o.rct_odmg_v1, 1.3 s).
pub const OVERLAYS: [i32; 3] = [103, EVADE_V1, EVADE_V2];

/// `CCObject::PlayOverlayAnimation` (0x00696B50): whether a row's clip is played over what the object plays. The clip
/// must be one its tree flags as an override or an additive clip (`AnimBase::GetAnimationState` 0x00A5E8A0 answering 1
/// or 2: the clip's own flags, not the row's `State` column; 0x00696B67, 0x00696B74), and, unless `force`, its row must
/// not already have weight (`GetWeightById` 0x00A5F810 compared with 0.0 at 0x00696B8E: `weighted` is that weight not
/// 0, a NaN too). A played clip goes on at speed 1 to weight 1 over the caller's blend (the animation base's slot 0x58,
/// 0x00696BC5).
pub fn play_overlay_animation(sampling: Sampling, force: bool, weighted: bool) -> bool {
    matches!(sampling, Sampling::Override | Sampling::Additive) && (force || !weighted)
}

/// `ScriptCommand::PLAYOVERLAYANIMATION` (0x00659300, PlayAdditiveAnimation), on an object found (`GetObjectById`
/// 0x005D5BE0): whether the request goes on to `CCObject::PlayOverlayAnimation` (0x00696B50,
/// [`play_overlay_animation`]). It is declined while the object's playing animation (`GetPlayingAnimation` 0x006956B0,
/// `playing`: 0 for an object with no animation base) has the anim_base `State` 1 (`GetAnimState` 0x005CA710 compared
/// at 0x00659387, `JZ` past the play): a creature lying dying, down or asleep takes no overlay. Any other State, a row
/// without one (-1) too, goes on.
pub fn script_command_play_overlay_animation(data: &dyn Data, playing: i32) -> bool {
    crate::animation::rows::get_anim_state(data, playing) != crate::animation::rows::STATE_LYING
}

/// The weight a finished row is left at: the 0.0 `CCObject::FadeOutFinishedAnimation` hands `SetWeightById` (the `FLDZ`
/// at 0x00694EB4).
pub(super) const FINISHED_WEIGHT: f32 = 0.0;

/// `CCObject::FadeOutFinishedAnimation` (0x00694E90, the object's slot 0xD0, which Done 0x00696C50 calls for a row its
/// tree flags override or additive): `tween` is the weight tween of the finished row's clip
/// (`AnimationEvent::GetAnimationId` 0x00694C40 names the row). In the exe's order:
/// - the row's weight goes to [`FINISHED_WEIGHT`] at the blend code -1.0 (the float at 0x00AE2E00,
///   [`BLEND_IMMEDIATE`](crate::animation::clip_set::BLEND_IMMEDIATE); `AnimBase::SetWeightById` 0x00A5C840 at
///   0x00694EBA), so at once, whatever weight it had and whatever fade it was on: there is no fall;
/// - the row's clip is stopped on the animation base (its slot +0x60, `AnimBase::StopAnimationById` 0x00A5D2E0, at
///   0x00694ECB, which is `AnimBase::StopAnimation` 0x00A606B0 of the row's name): the caller's, on its player;
/// - the event is handled: the answer is always true (`MOV AL, 1` at 0x00694ECE), whatever the two calls answered.
///
/// Nothing is played after it: the function makes those two calls on the base and returns, with no play among them.
///
/// Left: both calls find the clip by the row's name (`GdaTables::GetAnimName` 0x005CB720) and do nothing for row 0 or a
/// row with no name (0x00A5C84F, 0x00A5D2EF); Done sends only a row whose clip its tree flags here, so a row with a
/// clip, which the caller holds by its node.
pub fn fade_out_finished_animation(tween: &mut crate::animation::clip_set::WeightTween) -> bool {
    tween.set_weight(FINISHED_WEIGHT, crate::animation::clip_set::BLEND_IMMEDIATE); // CALL 0x00A5C840 at 0x00694EBA
    true
}

/// An override layer (the hit's flinch, row 103) rises linearly from 0 to weight 1 over 0.20 s (blend rate 5.0,
/// `0x00659300` to `0x00696B50`; lib-agent-2, layer2) and then holds the clip's pose on the bones it keys. No fade-out
/// was found in the exe (the sampler `0x00549E30` gives W >= 1 the override alone): the layer is let go when the clip
/// ends, where Done's `FadeOutFinishedAnimation` (0x00694E90, State 1 and 2 rows) takes its weight to 0 at once and
/// stops the clip.
pub(super) const OVERRIDE_WEIGHT: f32 = 1.0;
pub(super) const OVERRIDE_RISE: f32 = 0.20;
/// The equip overlay's (rows 108, 109) rise: they are played at a 3.0 blend, so 1/3 s: a blend is the weight's change a
/// second (`WeightTween::SetLinear` 0x00815130 sets the rate to blend / |target - weight|, `Update` 0x008151F0 takes it
/// up over the time stepped), as for the flinch's 5.0, 0.2 s.
const UPPER_RISE: f32 = 1.0 / 3.0;

/// The weight of a layer `t` seconds after it began (`upper`: the equip overlay's rise, else the flinch's): it rises
/// over the blend it was played at and holds to the clip's end.
pub fn layer_weight(t: f32, upper: bool) -> f32 {
    OVERRIDE_WEIGHT * (t / if upper { UPPER_RISE } else { OVERRIDE_RISE }).min(1.0)
}

/// A layer's weight `t` seconds after it began as [`layer_weight`] gives it, and once its BlendStart has come (at
/// `blend_start`, seconds from the clip's start; `None` for a clip with none) falling from what it had then at the 3.0
/// blend's rate, as the rise runs (the rate is the blend a second: `WeightTween::SetLinear` 0x00815130), to
/// [`BLEND_START_WEIGHT`]. Only an override or additive clip fades ([`crate::animation::clip_end::blend_start`]); any
/// other clip's BlendStart is its Done.
pub fn layer_weight_fading(t: f32, upper: bool, blend_start: Option<f32>) -> f32 {
    let weight = layer_weight(t, upper);
    match blend_start {
        Some(b) if t >= b => {
            let from = layer_weight(b, upper);
            (from - (t - b) / UPPER_RISE).max(BLEND_START_WEIGHT)
        }
        _ => weight,
    }
}

/// `CCObject::IsAnimationActive` (0x00694E20): the row's clip has weight (`AnimBase::GetWeightById` above 0): the
/// animation playing in the main node, or the draw or sheathe overlay that has run any time (it rises from 0, as
/// `performing::overlay_blocked` has it). The row 0 is never active: `GetWeightById` gives 0 for it without looking
/// (0x00A5F817), though the movement controller records 0 as playing while it walks.
pub fn is_animation_active(playing: Option<i32>, drawing: Option<(f32, i32, usize)>, row: i32, now: f32) -> bool {
    row != 0 && (playing == Some(row) || drawing.is_some_and(|(began, r, _)| r == row && now > began))
}
