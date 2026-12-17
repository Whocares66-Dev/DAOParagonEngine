use super::super::{CREATED_REACHES, reaches_of_level};
use super::*;

/// Fixture: a cut's file range.
const RANGE: f32 = 12.0;
/// Fixture: a file range inside the near reach.
const INSIDE_NEAR: f32 = 5.0;
/// Fixture: the level a game's options are changed to.
const LEVEL: i32 = 2;
const NEAR: f32 = CREATED_REACHES.0;

/// Fixture: a camera whose clips cut no slice.
const OPEN: (f32, f32) = (0.0, f32::INFINITY);

/// A frame's far reach with the maps on and the camera close in: the far map's far end.
fn far(reach: &mut ShadowReach, near: f32) -> f32 {
    reach.update_frame(near, true, 0.0, OPEN).unwrap()[1].1
}

/// Whether a frame's far is the override a cut of [`RANGE`] past the near gives (to 1e-4).
fn is_the_cuts(far: f32) -> bool {
    (far - (RANGE + NEAR)).abs() < 1e-4
}

/// `CutscenePlayer::Load` 0x007E21A0 and the teardown's store of the kept override: the range is squared into the
/// override, the old one kept, and put back.
#[test]
fn a_cuts_range_is_squared_and_put_back() {
    let mut reach = ShadowReach::default();
    let kept = reach.begin_cut(RANGE);
    assert_eq!(kept, RANGE_OVERRIDE_UNSET);
    assert_eq!(reach.range_override_squared, RANGE * RANGE);
    reach.end_cut(kept);
    assert_eq!(reach, ShadowReach::default());
}

/// The compare at 0x007E2193: a range of 0 or less stores nothing, but the old override is still kept for the
/// player.
#[test]
fn a_range_of_nothing_leaves_the_override() {
    let mut reach = ShadowReach::default();
    assert_eq!(reach.begin_cut(0.0), RANGE_OVERRIDE_UNSET);
    assert_eq!(reach.range_override_squared, RANGE_OVERRIDE_UNSET);
}

/// 0x00453761 and 0x00452D1A: the frame's far is the square root of the far reach squared; the override joins it
/// after the splits, so shows the frame after; with none the created far stands. `Update` 0x00453A45: ResetMatrices
/// runs after UpdateSplits, so an override shows from the next frame on.
#[test]
fn the_override_is_the_far_reach_from_the_next_frame() {
    let mut reach = ShadowReach::default();
    assert_eq!(far(&mut reach, NEAR), CREATED_REACHES.1);
    reach.begin_cut(RANGE + NEAR);
    assert_eq!(
        far(&mut reach, NEAR),
        CREATED_REACHES.1,
        "the first frame still has the old"
    );
    assert!(is_the_cuts(far(&mut reach, NEAR)));
    let mut framed = ShadowReach::default();
    framed.begin_cut(RANGE + NEAR);
    assert_eq!(
        framed.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1),
        Some(CREATED_REACHES.1)
    );
    assert!(is_the_cuts(
        framed.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1).unwrap()
    ));
}

/// The end of UpdateSplits: a far no more than the near is the near. `Update` 0x00453900 with the maps on
/// (0x0045393D): the frame's far is UpdateSplits' (0x00453A3D), the square root of the far reach squared and held
/// to the near.
#[test]
fn a_far_inside_the_near_is_the_near() {
    let mut reach = ShadowReach::default();
    assert_eq!(
        reach.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1),
        Some(CREATED_REACHES.1)
    );
    reach.begin_cut(INSIDE_NEAR);
    far(&mut reach, NEAR);
    assert_eq!(far(&mut reach, NEAR), NEAR);
    assert_eq!(reach.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1), Some(NEAR));
    // `update_frame` straight after the cut, on a fresh reach: its second frame is held to the near.
    let mut inside = ShadowReach::default();
    inside.begin_cut(INSIDE_NEAR);
    inside.update_frame(NEAR, true, 0.0, OPEN);
    assert_eq!(inside.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1), Some(NEAR));
}

#[test]
fn update_splits_0x00453740_widens_past_the_cameras_blend() {
    let (near, far) = CREATED_REACHES;
    let (level_near, level_far) = reaches_of_level(1).unwrap();
    // The float one step under the float nearest 0.4.
    let nearest = SPLIT_BLEND_FROM as f32;
    let just_under = f32::from_bits(nearest.to_bits() - 1);
    assert!(f64::from(just_under) < SPLIT_BLEND_FROM);
    let d = (SPLIT_BLEND_REACH - near) * nearest;
    for (near, far, blend, widened) in [
        // `UpdateSplits` 0x00453789 to 0x004537B1: a camera float above 0.4 moves both reaches out by float x
        // (20 - near). At a float of 1 the created 10 and 30 are 20 and 40; at 0.5 they are 15 and 35.
        (near, far, 1.0, (20.0, 40.0)),
        (near, far, 0.5, (15.0, 35.0)),
        // A level's own reaches (5 and 15 at level 1): 0.5 x (20 - 5) = 7.5 further, each.
        (level_near, level_far, 0.5, (12.5, 22.5)),
        // The compare at 0x0045377C (`FCOM double ptr [0x00AE7128]`, `TEST AH, 0x41`, `JNZ`): only a float above
        // the double 0.4 widens; the float just under it, anything further under and the camera's 0 leave the
        // reaches as they are.
        (near, far, 0.0, (near, far)),
        (near, far, 0.25, (near, far)),
        (near, far, just_under, (near, far)),
        // The compare at 0x0045377C is with a double (0x00AE7128): the float nearest 0.4 is a little above that
        // double, so a camera float of exactly that widens the reaches, by 0.4 x (20 - near).
        (near, far, nearest, (near + d, far + d)),
    ] {
        assert_eq!(update_splits_widened(near, far, blend), widened, "{blend}");
    }
    assert_ne!(update_splits_widened(near, far, 0.41), (near, far));
    assert_ne!(d, 0.0);
}

/// 0x004537A6 and 0x004537AD add the same length to the near and to the far before the far is held to the near at
/// the function's end: a far inside the near is still the near once both have moved.
#[test]
fn a_far_held_to_the_near_stays_on_it_when_widened() {
    let mut reach = ShadowReach::default();
    reach.begin_cut(INSIDE_NEAR);
    far(&mut reach, NEAR);
    assert_eq!(update_splits_widened(NEAR, far(&mut reach, NEAR), 1.0), (20.0, 20.0));
}

#[test]
fn update_splits_slices_0x00453740() {
    let (near, far) = CREATED_REACHES;
    // `UpdateSplits` 0x004537B9 to 0x004537DF: the near map runs from the camera's near clip to the near reach, and
    // the far map starts at that same near reach.
    assert_eq!(update_splits_slices(0.5, 100.0, near, far), [(0.5, near), (near, far)]);
    for (camera_far, far, slice) in [
        // `UpdateSplits` 0x00453804 to 0x00453826: the far map's far edge is capped at the camera's far clip, and a
        // camera far equal to it gives the same edge.
        (25.0, far, (near, 25.0)),
        (far, far, (near, far)),
        (31.0, far, (near, far)),
        // `UpdateSplits` 0x004537E9: a far at or inside the near is held to the near before the camera's far is
        // applied, so the far map has no depth; a camera far inside the near still caps it.
        (100.0, 5.0, (near, near)),
        (100.0, near, (near, near)),
        (8.0, 5.0, (near, 8.0)),
    ] {
        assert_eq!(
            update_splits_slices(0.5, camera_far, near, far)[1],
            slice,
            "{camera_far} {far}"
        );
    }
}

/// `UpdateSplits` in full: at the camera's float 1 the created reaches widen to 20 and 40, and the far map is then
/// capped at the camera's far clip.
#[test]
fn update_splits_0x00453740_widens_then_caps_at_the_camera_far() {
    let mut reach = ShadowReach::default();
    let (near, far) = update_splits_widened(NEAR, far(&mut reach, NEAR), 1.0);
    assert_eq!(update_splits_slices(0.5, 35.0, near, far), [(0.5, 20.0), (20.0, 35.0)]);
}

/// `Update` 0x0045393F: with the maps off there are no splits and no reach.
#[test]
fn update_0x00453900_with_the_maps_off_answers_no_reach() {
    let mut reach = ShadowReach::default();
    assert_eq!(reach.update_frame(NEAR, false, 0.0, OPEN).map(|s| s[1].1), None);
    reach.update_frame(NEAR, true, 0.0, OPEN);
    assert_eq!(reach.update_frame(NEAR, false, 0.0, OPEN).map(|s| s[1].1), None);
}

/// `Update` 0x00453A90 to 0x00453A99: the first off frame after the maps were made (Create's `OR 5`, 0x00455655)
/// runs ResetMatrices, so an override set before it is the far reach of the next frame the maps are on.
#[test]
fn update_0x00453900_the_first_frame_off_takes_the_override() {
    let mut reach = ShadowReach::default();
    reach.begin_cut(RANGE + NEAR);
    assert_eq!(reach.update_frame(NEAR, false, 0.0, OPEN).map(|s| s[1].1), None);
    assert!(is_the_cuts(
        reach.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1).unwrap()
    ));
}

/// `Update` 0x00453A90: once bit 4 is clear an off frame runs nothing, so an override set then waits; the first
/// frame back on still reads the old far and takes the override after its splits.
#[test]
fn update_0x00453900_later_frames_off_run_nothing() {
    let mut reach = ShadowReach::default();
    reach.update_frame(NEAR, false, 0.0, OPEN);
    reach.begin_cut(RANGE + NEAR);
    assert_eq!(reach.update_frame(NEAR, false, 0.0, OPEN).map(|s| s[1].1), None);
    assert_eq!(
        reach.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1),
        Some(CREATED_REACHES.1)
    );
    assert!(is_the_cuts(
        reach.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1).unwrap()
    ));
}

/// `Update` 0x00453945: a frame with the maps on sets bit 4 again, so the next off frame resets once more.
#[test]
fn update_0x00453900_a_frame_on_lets_the_next_frame_off_reset() {
    let mut reach = ShadowReach::default();
    reach.update_frame(NEAR, false, 0.0, OPEN);
    reach.update_frame(NEAR, true, 0.0, OPEN);
    reach.begin_cut(RANGE + NEAR);
    reach.update_frame(NEAR, false, 0.0, OPEN);
    assert!(is_the_cuts(
        reach.update_frame(NEAR, true, 0.0, OPEN).map(|s| s[1].1).unwrap()
    ));
}

/// 0x004556E0's tail: a level's far is stored, and ResetMatrices lets an override stand over it.
#[test]
fn a_level_changed_in_play_gives_way_to_the_override() {
    let mut reach = ShadowReach::default();
    reach.set_detail_far(reaches_of_level(1).unwrap().1);
    assert_eq!(far(&mut reach, NEAR), reaches_of_level(1).unwrap().1);
    reach.begin_cut(RANGE + NEAR);
    reach.set_detail_far(reaches_of_level(LEVEL).unwrap().1);
    assert!(is_the_cuts(far(&mut reach, NEAR)));
}
