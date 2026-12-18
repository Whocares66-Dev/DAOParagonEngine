//! Overlay eligibility, animation activity, and layer weights.

use super::reactions::{EVADE_V1, EVADE_V2};
use crate::animation::clip_end::{BLEND_START_WEIGHT, DONE_BLEND};
use crate::animation::clip_set::{Sampling, WeightTween};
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

/// PlayAdditiveAnimation (0x00659300) raises an overlay to full weight in 0.2 seconds.
pub const OVERLAY_BLEND: f32 = 5.0;

/// SetWeaponState (0x007A4F90) plays the equip and unequip overlays at three units of weight per second.
pub const WEAPON_BLEND: f32 = 3.0;

/// OnAnimEventBlendStart (0x00696BD0) leaves an override or additive clip weighted until Done.
pub fn fade_overlay(tween: &mut WeightTween) {
    tween.set_weight(BLEND_START_WEIGHT, DONE_BLEND);
}

/// `CCObject::IsAnimationActive` (0x00694E20) checks for positive weight. The movement tree records
/// row zero while walking, but GetWeightById (0x00A5F817) always answers zero for that row.
pub fn is_animation_active(playing: Option<i32>, overlay: Option<(i32, f32)>, row: i32) -> bool {
    row != 0 && (playing == Some(row) || overlay.is_some_and(|(id, weight)| id == row && weight > 0.0))
}
