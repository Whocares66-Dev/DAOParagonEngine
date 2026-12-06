//! The close-up of a line with no cut (`GameModeDialog::PlaceDialogueCamera` 0x0068D4B0), the speaker's eyes it is shot
//! from (`CCCreature::EyesLocal` 0x006A1BF0), its field of view, and the camera partner (`GetCameraPartner` 0x0068D270).

use super::*;
use crate::game_modes::staging::{
    EYE_NODES, SHOT_DISTANCE, SHOT_DROP, SHOT_FOV, SHOT_NUDGE_SCALE, SHOT_NUDGE_SIN, SHOT_SCALE, dialogue_fov,
    dialogue_shot, eyes_local, partner_is,
};
use crate::scripting::value::OBJECT_INVALID;

/// Fixture: the tolerance of a place worked out with the close-up's degrees instead of its stored doubles, metres.
const DEGREES_TOLERANCE: f32 = 1e-5;

/// A creature's eyes 1.7 m above its feet, in its model.
const EYES: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.7 };

/// Each lane of `v` times the share 0.9 (the double at 0x00B0E1F8), rounded to a float.
fn share(v: Vec3) -> Vec3 {
    let scale = |a: f32| (f64::from(a) * SHOT_SCALE) as f32;
    Vec3::new(scale(v.x), scale(v.y), scale(v.z))
}

/// A creature speaker's close-up with a partner: its feet, facing, eyes in the model and the partner's feet, and the
/// camera with its tolerance (0 for the exe's own arithmetic, exactly).
struct Creature {
    case: &'static str,
    at: Vec3,
    facing: Vec3,
    eyes: Vec3,
    partner: Vec3,
    camera: Vec3,
    tolerance: f32,
}

/// When a creature's no-cut line is filmed with a partner, the dialogue mode's staging shall immediately stand the
/// camera at its eyes plus 0.9 m toward the partner on the flat, swung 15 degrees. [PlaceDialogueCamera 0x0068D4B0:
/// 0x0068D54E..0x0068D5A0, 0x0068D619, 0x0068D641, 0x0068D64F, 0x0068D6BF..0x0068D714]
#[test]
fn a_creatures_close_up_stands_0_9_m_from_its_eyes_toward_the_partner() {
    let v = Vec3::new;
    let (s, c) = 15f32.to_radians().sin_cos();
    let up30 = v(0.0, 30f32.to_radians().cos(), 30f32.to_radians().sin());
    let tipped = crate::math::Quat::from_yaw_pitch_roll(up30.to_angle(), up30.elevation(), 0.0)
        .normalize()
        .rotate(EYES);
    let along = |p: Vec3| EYES + swung(p.normalized() * SHOT_DISTANCE);
    let from_tipped = |p: Vec3| tipped + swung(v(p.x - tipped.x, p.y - tipped.y, 0.0).normalized() * SHOT_DISTANCE);
    let (near, far) = (v(1.2, 1.6, 0.0), v(30.0, 40.0, 0.0));
    let tol = DEGREES_TOLERANCE;
    #[rustfmt::skip]
    let cases = [
        Creature { case: "toward +x", at: Vec3::ZERO, facing: Vec3::Y, eyes: EYES, partner: v(5.0, 0.0, 0.0), camera: v(0.9 * c, 0.9 * s, 1.7), tolerance: tol },
        Creature { case: "the eyes' offset off the way", at: v(1.0, 1.0, 0.0), facing: Vec3::Y, eyes: v(0.0, 2.0, 1.7), partner: v(1.0, 6.0, 0.0), camera: v(1.0 - 0.9 * s, 3.0 + 0.9 * c, 1.7), tolerance: tol },
        Creature { case: "a near partner", at: Vec3::ZERO, facing: Vec3::Y, eyes: EYES, partner: near, camera: along(near), tolerance: 0.0 },
        Creature { case: "a far partner", at: Vec3::ZERO, facing: Vec3::Y, eyes: EYES, partner: far, camera: along(far), tolerance: 0.0 },
        Creature { case: "the bearing turns the eyes", at: Vec3::ZERO, facing: Vec3::X, eyes: v(0.0, 0.1, 1.7), partner: v(0.1, 10.0, 0.0), camera: v(0.1 - 0.9 * s, 0.9 * c, 1.7), tolerance: tol },
        Creature { case: "the elevation tips the eyes", at: Vec3::ZERO, facing: up30, eyes: EYES, partner: v(0.0, 10.0, 0.0), camera: from_tipped(v(0.0, 10.0, 0.0)), tolerance: 0.0 },
    ];
    for case in cases {
        let (from, _) = dialogue_shot(case.at, case.facing, Some(case.eyes), Some(case.partner));
        if case.tolerance == 0.0 {
            assert_eq!(from, case.camera, "{}", case.case);
        } else {
            assert!(within(from, case.camera, case.tolerance), "{}: {from:?}", case.case);
        }
    }
    let (from, _) = dialogue_shot(Vec3::ZERO, Vec3::Y, Some(Vec3::ZERO), Some(Vec3::ZERO));
    assert!(
        from.to_array().iter().all(|v| v.is_finite()),
        "a partner on the eyes' foot: {from:?}"
    );
}

/// When a no-creature speaker's line is filmed with a partner, the dialogue mode's staging shall immediately stand the
/// camera 1 m over its feet plus 0.9 of the flat way to the partner, swung 15 degrees. [PlaceDialogueCamera 0x0068D4B0:
/// 0x0068D5AF, 0x0068D65E..0x0068D67E, 0x0068D6C3, 0x0068D714]
#[test]
fn a_placeables_close_up_stands_1_m_up_0_9_of_the_way_out() {
    struct Placeable {
        case: &'static str,
        at: Vec3,
        partner: Vec3,
    }
    let v = Vec3::new;
    let up = v(0.0, 0.0, 1.0);
    #[rustfmt::skip]
    let cases = [
        Placeable { case: "10 m along +x", at: Vec3::ZERO, partner: v(10.0, 0.0, 0.0) },
        Placeable { case: "a partner higher up", at: v(4.0, 5.0, 0.5), partner: v(14.0, 5.0, 3.0) },
        Placeable { case: "the Redcliffe speaker's place", at: v(271.3933, 300.8003, 1.1725), partner: v(270.0582, 300.2379, 1.2033) },
    ];
    for case in cases {
        let (at, p) = (case.at, case.partner);
        let flat = v(p.x - at.x - up.x, p.y - at.y - up.y, 0.0);
        let (from, _) = dialogue_shot(at, Vec3::Y, None, Some(p));
        assert_eq!(from, (at + up) + swung(share(flat)), "{}", case.case);
    }
}

/// When a no-cut line is filmed with no partner, the dialogue mode's staging shall immediately stand the camera at the
/// speaker's feet plus 0.9 of its facing, swung 15 degrees about z. [PlaceDialogueCamera 0x0068D4B0: 0x0068D50B,
/// 0x0068D523..0x0068D53F, the JZ at 0x0068D543]
#[test]
fn with_no_partner_the_close_up_stands_0_9_of_the_facing_out() {
    struct Alone {
        case: &'static str,
        at: Vec3,
        facing: Vec3,
        eyes: Option<Vec3>,
    }
    let v = Vec3::new;
    #[rustfmt::skip]
    let cases = [
        Alone { case: "a creature facing +y", at: v(2.0, 3.0, 0.0), facing: Vec3::Y, eyes: Some(EYES) },
        Alone { case: "a creature facing up and out", at: v(2.0, 3.0, 1.0), facing: v(0.0, 0.6, 0.8), eyes: Some(v(0.3, 0.2, 1.7)) },
        Alone { case: "no creature", at: v(2.0, 3.0, 1.0), facing: v(0.0, 0.6, 0.8), eyes: None },
    ];
    for case in cases {
        let (from, _) = dialogue_shot(case.at, case.facing, case.eyes, None);
        assert_eq!(from, case.at + swung(share(case.facing)), "{}", case.case);
    }
}

/// When a no-cut line is filmed, the dialogue mode's staging shall immediately aim the camera at the speaker plus its
/// eyes' offset, 0.06 m low, nudged 2 degrees off the swung way. [PlaceDialogueCamera 0x0068D4B0: 0x0068D6AE,
/// 0x0068D7A3, 0x0068D7B5..0x0068D7F5, StartLookAt at 0x0068D802]
#[test]
fn the_close_up_looks_at_the_eyes_nudged_and_low() {
    struct Look {
        case: &'static str,
        at: Vec3,
        partner: Option<Vec3>,
        look: Vec3,
    }
    let v = Vec3::new;
    let (s, c) = 17f32.to_radians().sin_cos();
    #[rustfmt::skip]
    let cases = [
        Look { case: "toward a partner along +x", at: Vec3::ZERO, partner: Some(v(5.0, 0.0, 0.0)), look: v(-0.9 * c, -0.9 * s, -0.06) },
        Look { case: "no partner", at: v(2.0, 3.0, 0.0), partner: None, look: v(0.9 * s, -0.9 * c, -0.06) },
    ];
    for case in cases {
        let (_, got) = dialogue_shot(case.at, Vec3::Y, Some(EYES), case.partner);
        assert!(within(got, case.look, DEGREES_TOLERANCE), "{}: {got:?}", case.case);
    }
    // The target in the exe's arithmetic: the eyes' offset is (0, 0, 1.7) facing +y, so the camera's xy is the swung way.
    let (from, got) = dialogue_shot(Vec3::ZERO, Vec3::Y, Some(EYES), Some(v(5.0, 0.0, 0.0)));
    let (sx, sy) = (f64::from(from.x), f64::from(from.y));
    let nudge = f64::from(SHOT_NUDGE_SCALE);
    let target = v(
        (nudge * sx + sy * SHOT_NUDGE_SIN) as f32,
        (sy * nudge - sx * SHOT_NUDGE_SIN) as f32,
        (f64::from(EYES.z) - SHOT_DROP) as f32,
    );
    assert_eq!(got, target - from, "the target, each sum rounded once");
}

/// When the close-up is given the camera rig, the dialogue mode's staging shall, at the rig's next update, have it aim
/// along the close-up's look within 1e-4. [PlaceDialogueCamera 0x0068D4B0: SetPosition at 0x0068D726, StartLookAt at
/// 0x0068D802; CameraRig::UpdateLookAt 0x006C3010]
#[test]
fn the_rig_aims_along_the_close_ups_look() {
    let at = Vec3::new(12.0, -7.0, 2.0);
    let partner = Vec3::new(15.0, -9.0, 2.5);
    let (from, look) = dialogue_shot(
        at,
        Vec3::new(0.6, 0.8, 0.0),
        Some(Vec3::new(0.0, 0.1, 1.7)),
        Some(partner),
    );
    let offset = (look + from) - at;
    let mut rig = crate::camera::camera_rig::CameraRig::default();
    rig.set_position([from.x, from.y, from.z, 0.0], 0.0, 0);
    rig.start_look_at(7, [offset.x, offset.y, offset.z, 0.0], None);
    let find = |id: u32| (id == 7).then_some([at.x, at.y, at.z, 0.0]);
    rig.update_around(
        0.016,
        &crate::camera::Around {
            scene: None,
            find: &find,
            cutscene_view: None,
        },
    );
    let aim = rig.orientation.rotate(Vec3::Y);
    assert!(within(aim, look.normalized(), 1e-4), "{aim:?}");
    assert!(
        (look.z + SHOT_DROP as f32).abs() < 1e-5,
        "level with the eyes, looking 0.06 m down: {look:?}"
    );
}

/// When Murdock's no-cut line is filmed at Redcliffe, the dialogue mode's staging shall immediately place the camera
/// within 2 mm of the running game's rig and aim it within 0.001 of its direction. [PlaceDialogueCamera 0x0068D4B0;
/// the rig read through Eluvian, 2026-11-05, Redcliffe, Ladder/Slot_11, 1280x720: GetCamera 0x005D5000, +0x70, +0x90]
#[test]
fn a_line_is_shot_as_the_running_game_shot_it() {
    let bearing = 67.158_f32.to_radians();
    let facing = Vec3::new(-bearing.sin(), -bearing.cos(), 0.0);
    let (from, look) = dialogue_shot(
        Vec3::new(271.3933, 300.8003, 1.1725),
        facing,
        Some(Vec3::new(0.0, 0.091, 1.7381)),
        Some(Vec3::new(270.0582, 300.2379, 1.2033)),
    );
    assert!(within(from, Vec3::new(270.5984, 300.2127, 2.9106), 2e-3), "{from:?}");
    assert!(
        within(look.normalized(), Vec3::new(0.7661, 0.6393, -0.0665), 1e-3),
        "{look:?}"
    );
}

/// When a line with no cut is filmed, the dialogue mode's staging shall immediately give the close-up a vertical field
/// of view of 40 degrees over the renderer's aspect, rounded to a float: 22.5 at 16:9. [PlaceDialogueCamera 0x0068D4B0:
/// the double at 0x00AF70C8, the FDIVR at 0x0068D750]
#[test]
fn the_close_ups_field_of_view_is_40_degrees_over_the_aspect() {
    struct View {
        case: &'static str,
        aspect: f32,
        fov: f32,
    }
    let wide = 16.0_f32 / 9.0;
    #[rustfmt::skip]
    let cases = [
        View { case: "2:1", aspect: 2.0, fov: 20.0 },
        View { case: "16:9", aspect: wide, fov: (f64::from(SHOT_FOV) / f64::from(wide)) as f32 },
    ];
    for case in cases {
        assert_eq!(dialogue_fov(case.aspect), case.fov, "{}", case.case);
    }
    assert!((dialogue_fov(wide) - 22.5).abs() < 1e-4, "the running game's 22.5");
}

/// When a creature speaker's eyes are asked, the dialogue mode's staging shall immediately take the midpoint of
/// eye_Left and eye_Right, else of LeftEye and RightEye, else Head, else (0, 0, 1.75). [CCCreature::EyesLocal
/// 0x006A1BF0: 0x006A1CE5..0x006A1E28, 0x006A1E79..0x006A1ED3; the float at 0x00B0F44C]
#[test]
fn a_creatures_eyes_are_its_eye_nodes_midpoint_else_its_head() {
    struct Eyes {
        case: &'static str,
        nodes: Vec<(&'static str, Vec3)>,
        eyes: Vec3,
    }
    fn eyes(case: &'static str, nodes: Vec<(&'static str, Vec3)>, eyes: Vec3) -> Eyes {
        Eyes { case, nodes, eyes }
    }
    /// A node's bind place.
    const fn at(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }
    /// Fixture: a pair of nodes whose midpoint no case expects.
    const STRAY: Vec3 = at(9.0, 9.0, 9.0);
    #[rustfmt::skip]
    let cases = [
        eyes("eye_Left and eye_Right", vec![("eye_left", at(-0.5, 0.25, 1.5)), ("eye_right", at(0.5, 0.75, 1.75))], at(0.0, 0.5, 1.625)),
        eyes("eye_Left and eye_Right before the others", vec![("eye_left", at(-1.0, 0.0, 2.0)), ("eye_right", at(1.0, 0.0, 2.0)), ("lefteye", STRAY), ("righteye", STRAY), ("head", STRAY)], at(0.0, 0.0, 2.0)),
        eyes("no eye_Left: LeftEye and RightEye", vec![("eye_right", STRAY), ("lefteye", at(-1.0, 1.0, 1.5)), ("righteye", at(2.0, 0.0, 2.5)), ("head", STRAY)], at(0.5, 0.5, 2.0)),
        eyes("no eye_Right: LeftEye and RightEye", vec![("eye_left", STRAY), ("lefteye", at(-1.0, 1.0, 1.5)), ("righteye", at(2.0, 0.0, 2.5)), ("head", STRAY)], at(0.5, 0.5, 2.0)),
        eyes("one eye of each name: the head", vec![("eye_left", at(-1.0, 0.0, 2.0)), ("righteye", at(1.0, 0.0, 2.0)), ("head", at(0.0, 0.25, 1.5))], at(0.0, 0.25, 1.5)),
        eyes("one eye of each name, no head", vec![("eye_right", at(1.0, 0.0, 2.0)), ("lefteye", at(-1.0, 0.0, 2.0))], at(0.0, 0.0, 1.75)),
        eyes("no pair: the head", vec![("lefteye", at(1.0, 1.0, 1.0)), ("head", at(0.125, 0.25, 1.5))], at(0.125, 0.25, 1.5)),
        eyes("no pair, no head", vec![("eye_left", at(1.0, 1.0, 1.0)), ("righteye", at(2.0, 2.0, 2.0))], at(0.0, 0.0, 1.75)),
        eyes("no model", vec![], at(0.0, 0.0, 1.75)),
    ];
    for case in cases {
        let asked = std::cell::RefCell::new(Vec::new());
        let got = eyes_local(|n| {
            asked.borrow_mut().push(n.to_owned());
            case.nodes.iter().find(|x| x.0 == n).map(|x| x.1)
        });
        assert_eq!(got, case.eyes, "{}", case.case);
        let only_eye_nodes = asked.borrow().iter().all(|n| EYE_NODES.contains(&n.as_str()));
        assert!(only_eye_nodes, "{}: {:?}", case.case, asked.borrow());
    }
}

/// When a line is filmed, the dialogue mode's staging shall immediately take as partner the controlled creature, or the
/// hero if none is controlled or the controlled owns the conversation. [GetCameraPartner 0x0068D270: 0x0068D27D,
/// 0x0068D287, 0x0068D28D, 0x0068D293; GetHeroCreature 0x0068CFA0]
#[test]
fn the_camera_partner_is_the_controlled_creature_else_the_hero() {
    struct Partner {
        case: &'static str,
        controlled: u32,
        owner: u32,
        hero: u32,
        partner: u32,
    }
    /// Fixture: the ids of the cases' creatures.
    const HERO: u32 = 1;
    const OTHER: u32 = 5;
    const OWNER: u32 = 9;
    const NONE: u32 = OBJECT_INVALID;
    #[rustfmt::skip]
    let cases = [
        Partner { case: "the controlled, not the owner", controlled: OTHER, owner: OWNER, hero: HERO, partner: OTHER },
        Partner { case: "the controlled owns it: the hero", controlled: OWNER, owner: OWNER, hero: HERO, partner: HERO },
        Partner { case: "none controlled: the hero", controlled: NONE, owner: OWNER, hero: HERO, partner: HERO },
        Partner { case: "none controlled, no owner: the hero", controlled: NONE, owner: NONE, hero: HERO, partner: HERO },
        Partner { case: "the hero owns it: the controlled", controlled: OTHER, owner: HERO, hero: HERO, partner: OTHER },
        Partner { case: "none controlled, no hero made: none", controlled: NONE, owner: OWNER, hero: NONE, partner: NONE },
        Partner { case: "the controlled owns it, no hero made: none", controlled: OWNER, owner: OWNER, hero: NONE, partner: NONE },
    ];
    for case in cases {
        assert_eq!(
            partner_is(case.controlled, case.owner, case.hero, NONE),
            case.partner,
            "{}",
            case.case
        );
    }
}
