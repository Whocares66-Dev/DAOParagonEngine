use super::presentation::*;
use crate::math::{Quat, Vec3};

/// `SoundEmitter::SoundEmitter` 0x005B8AA0 and `Actor::SetModelPlace` 0x007CF450: an actor's sound emitter is at
/// the origin until the actor is placed, then at its place, lifted by half its creature's height (0.9 with no
/// record) when it drives one.
#[test]
fn an_actors_sound_emitter_is_at_the_origin_until_placed_then_at_its_place_lifted_for_a_creature() {
    let place = Some(Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(emitter_position(None, true, Some(2.0)), Vec3::ZERO);
    assert_eq!(emitter_position(place, false, Some(2.0)), Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(emitter_position(place, true, None), Vec3::new(1.0, 2.0, 3.9));
    assert_eq!(emitter_position(place, true, Some(2.0)), Vec3::new(1.0, 2.0, 4.0));
}

/// `SampleLodPosition` 0x007D2CF0: the three curves' values (x, y, z) turned by the origin's orientation
/// (0x007D2E21), plus the origin's place (0x007D2E40), turned by the stage's orientation (0x007D2E49), plus the
/// stage's place (0x007D2E5C).
#[test]
fn sample_lod_position_0x007d2cf0_is_the_curves_through_the_origin_on_the_stage() {
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let stage = (Vec3::new(10.0, 0.0, 0.0), quarter);
    let origin = (Vec3::new(0.0, 2.0, 0.0), quarter);
    // The curves' (1, 0, 0) turned to (0, 1, 0), plus the origin: (0, 3, 0), on the stage: (-3, 0, 0) from it.
    let at = sample_lod_position(stage, origin, &[1.0, 0.0, 0.0]);
    assert!(at.distance(Vec3::new(7.0, 0.0, 0.0)) < 1e-5, "{at:?}");
    // Each curve is its own axis, in the file's order: (0, 0, 1) is turned by neither quarter about z.
    let at = sample_lod_position(stage, origin, &[0.0, 0.0, 1.0]);
    assert!(at.distance(Vec3::new(8.0, 0.0, 1.0)) < 1e-5, "{at:?}");
}

/// `SampleLodPosition` 0x007D2CF0: a cut with other than exactly three LOD curves (the `JZ` at 0x007D2D09, the
/// `CMP` at 0x007D2D16) is at the stage's place alone, whatever the curves say.
#[test]
fn sample_lod_position_0x007d2cf0_without_three_curves_is_the_stage_alone() {
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let stage = (Vec3::new(10.0, 20.0, 30.0), quarter);
    let origin = (Vec3::new(1.0, 2.0, 3.0), quarter);
    let counts: [&[f32]; 4] = [&[], &[5.0], &[5.0, 6.0], &[5.0, 6.0, 7.0, 8.0]];
    for curves in counts {
        assert_eq!(sample_lod_position(stage, origin, curves), stage.0, "{curves:?}");
    }
}

/// `SampleLodPosition` 0x007D2CF0: the origin's turn turns only the curves; its place is added after (0x007D2E40)
/// and the stage's turn turns both. The origin's place is not turned by the origin's orientation.
#[test]
fn sample_lod_position_0x007d2cf0_adds_the_origin_after_its_turn() {
    let half = Quat::from_rotation_z(std::f32::consts::PI);
    let stage = (Vec3::ZERO, Quat::IDENTITY);
    let origin = (Vec3::new(5.0, 0.0, 0.0), half);
    // (1, 0, 0) turned a half: (-1, 0, 0), plus (5, 0, 0): (4, 0, 0). Turning after the add would give (-6, 0, 0).
    let at = sample_lod_position(stage, origin, &[1.0, 0.0, 0.0]);
    assert!(at.distance(Vec3::new(4.0, 0.0, 0.0)) < 1e-5, "{at:?}");
    // The stage's half turns the whole sum: (-4, 0, 0).
    let at = sample_lod_position((Vec3::ZERO, half), origin, &[1.0, 0.0, 0.0]);
    assert!(at.distance(Vec3::new(-4.0, 0.0, 0.0)) < 1e-5, "{at:?}");
}

/// `SampleLodPosition` 0x007D2CF0 samples each curve at the time it is given (`ValueAt` 0x007D2440 at 0x007D2DC7,
/// 0x007D2DD9, 0x007D2DEF): the position follows the curves' values as the time moves, the origin and the stage
/// held.
#[test]
fn sample_lod_position_0x007d2cf0_follows_the_curves_values() {
    let stage = (Vec3::new(1.0, 1.0, 1.0), Quat::IDENTITY);
    let origin = (Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY);
    // A curve per axis, each its time times 1, 2 and 3.
    let at = |t: f32| sample_lod_position(stage, origin, &[t, 2.0 * t, 3.0 * t]);
    assert_eq!(at(0.0), Vec3::new(3.0, 1.0, 1.0));
    assert_eq!(at(1.0), Vec3::new(4.0, 3.0, 4.0));
    assert_eq!(at(2.0), Vec3::new(5.0, 5.0, 7.0));
}

/// `CutscenePlayer::UpdateLodPositions` 0x007D3A10 through `SampleLodPosition` 0x007D2CF0: an origin with no turn
/// (a file whose orientation reads as zeros, taken as the identity) adds the curves to the origin unturned; the
/// stage's turn still turns the sum.
#[test]
fn update_lod_positions_0x007d3a10_an_unturned_origin_adds_the_curves_as_they_are() {
    let origin = (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY);
    let curves: &[f32] = &[4.0, 5.0, 6.0];
    let still = (Vec3::new(10.0, 20.0, 30.0), Quat::IDENTITY);
    assert_eq!(sample_lod_position(still, origin, curves), Vec3::new(15.0, 27.0, 39.0));
    // The stage turned a quarter about z: the sum (5, 7, 9) becomes (-7, 5, 9), then the stage's place.
    let turned = (
        Vec3::new(10.0, 20.0, 30.0),
        Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
    );
    let at = sample_lod_position(turned, origin, curves);
    assert!(at.distance(Vec3::new(3.0, 25.0, 39.0)) < 1e-5, "{at:?}");
}

/// `CutscenePlayer::GetCameraView` (0x007CDC90): the place (+0x70, 0x007CDC9F) and turn (+0x80,
/// 0x007CDCA6-0x007CDCC9) are the player's camera copied unchanged, with no smoothing.
#[test]
fn get_camera_view_0x007cdc90_gives_the_camera_place_and_turn_unchanged() {
    let at = Vec3::new(1.0, -2.0, 3.5);
    let turn = Quat::from_rotation_z(0.75);
    let (position, orientation, _) = get_camera_view((at, turn, 40.0), 1.5);
    assert_eq!(position, at);
    assert_eq!(orientation, turn);
}

/// `CutscenePlayer::GetCameraView` (0x007CDC90): the field of view is the cut's (+0x90) over the camera's aspect
/// (slot +0x1C, FDIVR at 0x007CDCF3): the same cut on a wider screen has a smaller vertical field, and a square one
/// keeps the cut's.
#[test]
fn get_camera_view_0x007cdc90_divides_the_field_of_view_by_the_aspect() {
    let camera = (Vec3::ZERO, Quat::IDENTITY, 60.0);
    assert_eq!(get_camera_view(camera, 1.0).2, 60.0);
    assert_eq!(get_camera_view(camera, 2.0).2, 30.0);
    let wide = get_camera_view(camera, 16.0 / 9.0).2;
    let narrow = get_camera_view(camera, 4.0 / 3.0).2;
    assert!(wide < narrow, "{wide} {narrow}");
    assert!((wide - 60.0 * 9.0 / 16.0).abs() < 1e-4, "{wide}");
}
