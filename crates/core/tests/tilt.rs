//! The body tilt's contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.

use paragon_core::GameMode;
use paragon_core::animation::tilt::Tilt;
use std::cell::Cell;

/// CCCreature::BuildModel 0x006BDC70 (MarkPlacementDirty(1) at 0x006BE1E1) and UpdateBodyTilt 0x006A7AE0 (0x006A7BCD): after a
/// creature is built its tilt snaps to the target on the first full update instead of slewing.
#[test]
fn cccreature_build_model_tilt_snaps_to_its_target() {
    let mut tilt = Tilt::built();
    let moved = tilt.update(GameMode::Explore, true, 1.0, 0.016, || (12.0, -3.0));
    assert_eq!(moved, Some((12.0, -3.0)));
    assert_eq!(tilt.current(), (12.0, -3.0));
}

/// UpdateTerrainTilt 0x006A7520 (the gate 0x006A754E, the clear 0x006A7ACB): the target is found only while the mark is set,
/// so a creature that stands still keeps its last target.
#[test]
fn cccreature_update_terrain_tilt_finds_the_target_only_while_marked() {
    let asked = Cell::new(0);
    let target = || {
        asked.set(asked.get() + 1);
        (10.0, 0.0)
    };
    let mut tilt = Tilt::default();
    tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
    assert_eq!(asked.get(), 0, "no mark, no target");
    tilt.mark_placement_dirty(false);
    tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
    tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
    assert_eq!(asked.get(), 1, "the mark is cleared by the update that used it");
    // OnPositionChanged 0x006B5EF0 and OnOrientationChanged 0x006A0190 mark again, with no snap: the tilt slews.
    tilt.mark_placement_dirty(false);
    tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
    assert_eq!(asked.get(), 2);
    assert!(tilt.current().0 < 10.0);
}

/// UpdateTerrainTilt 0x006A7520 (0x006A7548, 0x006A75EB): in a dialog or a cutscene, or with no area, the mark stays set and is
/// used by the first update after.
#[test]
fn cccreature_update_terrain_tilt_waits_out_dialog_cutscene_and_no_area() {
    let mut tilt = Tilt::built();
    for mode in [GameMode::Dialog, GameMode::Cutscene] {
        assert_eq!(tilt.update(mode, true, 1.0, 0.016, || (5.0, 5.0)), None);
    }
    assert_eq!(tilt.update(GameMode::Explore, false, 1.0, 0.016, || (5.0, 5.0)), None);
    assert_eq!(
        tilt.update(GameMode::Explore, true, 1.0, 0.016, || (5.0, 5.0)),
        Some((5.0, 5.0))
    );
}

/// CCCreature::Play 0x006AA7E0 (MarkPlacementDirty(0) at 0x006AA884): marked when the animation left has State 1 or a State other
/// than the new one's, not otherwise.
#[test]
fn cccreature_play_marks_the_tilt_on_a_change_of_state() {
    let marked = |old, new| {
        let mut tilt = Tilt::default();
        tilt.mark_placement_on_state_change(old, new);
        tilt.update(GameMode::Explore, true, 1.0, 0.016, || (7.0, 0.0))
            .is_some()
    };
    assert!(marked(0, 1));
    assert!(marked(1, 1), "a lying animation played again");
    assert!(marked(1, 0));
    assert!(!marked(0, 0));
    assert!(!marked(2, 2));
}

/// UpdateBodyTilt 0x006A7AE0 (the slew, weights from 0x006A7A35): with no snap the tilt moves toward its target by the weight
/// (180 degrees a second for a small distance) times the rate and the time, and not past it.
#[test]
fn cccreature_update_body_tilt_slews_by_weight_rate_and_time() {
    let mut tilt = Tilt::default();
    tilt.mark_placement_dirty(false);
    let (pitch, _) = tilt.update(GameMode::Explore, true, 0.8, 0.01, || (10.0, 0.0)).unwrap();
    // w = 180 (1 - t) + 720 t with t = 10 / 180: 210 degrees a second.
    assert!((pitch - 210.0 * 0.8 * 0.01).abs() < 1e-4, "{pitch}");
    for _ in 0..200 {
        tilt.update(GameMode::Explore, true, 0.8, 0.01, || unreachable!());
    }
    assert_eq!(tilt.current().0, 10.0);
}

/// UpdateBodyTilt 0x006A7AE0, the rate factor (0x006A7AF7 to 0x006A7B26): 0.2 in mode 2, 0.8 in mode 1, 0.1 at rest with a root-motion
/// clip held (0x00C021EC), else 1.
#[test]
fn cccreature_update_body_tilt_picks_its_rate_by_mode_and_the_root_motion_clip() {
    use paragon_core::animation::tilt::{RATE_ROOT_MOTION, RATE_RUNNING, RATE_WALKING, rate};
    assert_eq!(rate(true, true, false), RATE_RUNNING);
    assert_eq!(rate(true, false, true), RATE_WALKING);
    assert_eq!(rate(false, false, true), RATE_ROOT_MOTION);
    assert_eq!(rate(false, false, false), 1.0);
}
