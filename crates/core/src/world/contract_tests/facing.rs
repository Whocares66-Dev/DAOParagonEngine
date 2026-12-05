//! An object's orientation vector (`CCObject` +0x130) as the script commands write and read it: SetOrientation,
//! SetFacingPosition, SetFacingObject, GetOrientation, GetAngleBetweenObjects, GetFacing and SetFacing. A location's
//! own vector and facing are places.rs's.

use super::*;
use crate::scripting::commands::names::{SET_FACING_POSITION, SET_ORIENTATION};
use crate::scripting::value::OBJECT_INVALID;

/// The degrees' tolerance of an angle a float's arctangent gives.
const DEGREES: f32 = 1e-3;

/// A row of GetAngleBetweenObjects: A at the origin facing `facing`, B at `at`, and the angle.
struct Between {
    name: &'static str,
    facing: Vec3,
    at: Vec3,
    angle: f32,
}

/// When a script asks GetAngleBetweenObjects(A, B), the object shall immediately answer the counterclockwise angle in
/// 0..360 from A's held vector to the direction to B, a coincident B east. [`GETANGLEBETWEENOBJECTS` 0x00655910: A the
/// first popped at 0x00655925, its place and +0x130 0x00655986..0x006559F2]
#[test]
fn the_angle_between_objects_turns_counterclockwise_from_the_first_ones_facing() {
    #[rustfmt::skip]
    let rows = [
        Between { name: "ahead", facing: Vec3::X, at: Vec3::new(5.0, 0.0, 0.0), angle: 360.0 },
        Between { name: "left", facing: Vec3::X, at: Vec3::new(0.0, 5.0, 0.0), angle: 90.0 },
        Between { name: "behind", facing: Vec3::X, at: Vec3::new(-5.0, 0.0, 0.0), angle: 180.0 },
        Between { name: "right", facing: Vec3::X, at: Vec3::new(0.0, -5.0, 0.0), angle: 270.0 },
        Between { name: "half left", facing: Vec3::X, at: Vec3::new(3.0, 3.0, 0.0), angle: 45.0 },
        Between { name: "the height in", facing: Vec3::X, at: Vec3::new(1.0, 0.0, 1.0), angle: 315.0 },
        Between { name: "a short vector as it is", facing: Vec3::new(0.5, 0.0, 0.0), at: Vec3::new(-5.0, 0.0, 0.0), angle: 240.0 },
        Between { name: "no vector", facing: Vec3::ZERO, at: Vec3::new(0.0, 5.0, 0.0), angle: 270.0 },
        Between { name: "coincident: east", facing: Vec3::Y, at: Vec3::ZERO, angle: 90.0 },
        Between { name: "within a millimetre: east", facing: Vec3::Y, at: Vec3::new(0.0, 0.0005, 0.0), angle: 90.0 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, row.facing);
        let b = creature(&mut w, area, "b", row.at);
        let got = angle_between(&mut w, a, b);
        assert!((got - row.angle).abs() < DEGREES, "{}: {got}", row.name);
    }
    let (mut w, area) = world();
    let a = facer(&mut w, area, Vec3::ZERO, Vec3::X);
    let b = facer(&mut w, area, Vec3::new(5.0, 0.0, 0.0), Vec3::X);
    assert!(
        (angle_between(&mut w, b, a) - 180.0).abs() < DEGREES,
        "measured from the first's facing"
    );
}

/// If GetAngleBetweenObjects is asked of an id of nothing, an area, the module or the party, as either object, then the object
/// shall immediately answer 0. [`GETANGLEBETWEENOBJECTS` 0x00655910, `CClientExoApp::GetObjectById` 0x005D5BE0]
#[test]
fn the_angle_between_objects_is_zero_for_what_is_no_placed_object() {
    let (mut w, area) = world();
    let a = facer(&mut w, area, Vec3::new(5.0, 3.0, 0.0), Vec3::Y);
    let nothing = gone(&mut w, area);
    for other in [nothing, OBJECT_INVALID, area, w.module(), w.party()] {
        assert_eq!(angle_between(&mut w, a, other), 0.0, "{other} as B");
        assert_eq!(angle_between(&mut w, other, a), 0.0, "{other} as A");
    }
}

/// A row of SetOrientation(o, v): the vector given and the vector o then holds.
struct Oriented {
    name: &'static str,
    given: Vec3,
    held: Vec3,
}

/// When a script asks SetOrientation(o, v), the object shall immediately hold v made unit with its tilt kept, a vector shorter
/// than 1e-3 held as east (1, 0, 0). [`SETORIENTATION` 0x00655340, `CCObject::SetOrientation` 0x00694CE0]
#[test]
fn set_orientation_holds_the_unit_vector_with_its_tilt() {
    let rows = [
        Oriented {
            name: "tilted",
            given: Vec3::new(0.0, 3.0, 4.0),
            held: Vec3::new(0.0, 0.6, 0.8),
        },
        Oriented {
            name: "flat",
            given: Vec3::new(3.0, 4.0, 0.0),
            held: Vec3::new(0.6, 0.8, 0.0),
        },
        Oriented {
            name: "vertical, kept",
            given: Vec3::new(0.0, 0.0, -2.0),
            held: Vec3::new(0.0, 0.0, -1.0),
        },
        Oriented {
            name: "none: east",
            given: Vec3::ZERO,
            held: Vec3::X,
        },
        Oriented {
            name: "half a millimetre: east",
            given: Vec3::new(0.0, 5e-4, 0.0),
            held: Vec3::X,
        },
        Oriented {
            name: "half a millimetre down: east",
            given: Vec3::new(0.0, 0.0, -5e-4),
            held: Vec3::X,
        },
        Oriented {
            name: "two millimetres: its direction",
            given: Vec3::new(0.0, 2e-3, 0.0),
            held: Vec3::Y,
        },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = facer(&mut w, area, Vec3::ZERO, Vec3::Y);
        with_vector(&mut w, c, SET_ORIENTATION, row.given);
        assert!(
            near(orientation_of(&w, c), row.held),
            "{}: {:?}",
            row.name,
            orientation_of(&w, c)
        );
    }
}

/// A row of SetFacingPosition(o, p): o's place and activity, the point, and the vector o then holds.
struct FacingPoint {
    name: &'static str,
    at: Vec3,
    active: bool,
    point: Vec3,
    held: Vec3,
}

/// When a script asks SetFacingPosition(o, p) of an object that is not active, the object shall immediately hold the 3-D
/// unit direction from o to p, its tilt kept, east for a p at o. [`SETFACINGPOSITION` 0x006556B0,
/// `ScriptBackend::SetFacing` 0x00655170: `SetOrientation` at 0x0065518B]
#[test]
fn set_facing_position_turns_the_object_to_face_the_point() {
    #[rustfmt::skip]
    let rows = [
        FacingPoint { name: "inactive: the direction itself", at: Vec3::ZERO, active: false, point: Vec3::new(0.0, 3.0, 4.0), held: Vec3::new(0.0, 0.6, 0.8) },
        FacingPoint { name: "from its own place", at: Vec3::new(1.0, 1.0, 0.0), active: false, point: Vec3::new(1.0, 4.0, 4.0), held: Vec3::new(0.0, 0.6, 0.8) },
        FacingPoint { name: "its own spot: east", at: Vec3::new(2.0, 3.0, 0.0), active: false, point: Vec3::new(2.0, 3.0, 0.0), held: Vec3::X },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, "c", row.at);
        if !row.active {
            engine_set_active(&mut w, c, false, None);
        }
        with_vector(&mut w, c, SET_FACING_POSITION, row.point);
        assert!(
            near(orientation_of(&w, c), row.held),
            "{}: {:?}",
            row.name,
            orientation_of(&w, c)
        );
    }
}

/// When a script asks SetFacingPosition of an active object other than a creature, the object shall immediately set its
/// facing to the angle along the point's direction, its tilt not kept. [`ScriptBackend::SetFacing` 0x00655170]
#[test]
fn set_facing_position_sets_another_active_objects_facing_along_the_point() {
    let (mut w, area) = world();
    let wp = object(&mut w, area, ObjectType::Waypoint, "wp", Vec3::ZERO);
    with_vector(&mut w, wp, SET_FACING_POSITION, Vec3::new(-3.0, 0.0, 0.0));
    assert!(
        (facing_of(&w, wp) - 90.0).abs() < DEGREES,
        "west: {}",
        facing_of(&w, wp)
    );
    with_vector(&mut w, wp, SET_FACING_POSITION, Vec3::new(0.0, 3.0, 4.0));
    assert!(facing_of(&w, wp).abs() < DEGREES, "north, up: {}", facing_of(&w, wp));
    assert!(orientation_of(&w, wp).z.abs() < 1e-5, "the tilt is not kept");
}

/// If SetOrientation or SetFacingPosition is asked of an area, the module, the party or no object, then the object shall
/// immediately leave every orientation as it was and nothing placed, pushing nothing. [`SETORIENTATION` 0x00655340,
/// `SETFACINGPOSITION` 0x006556B0]
#[test]
fn set_orientation_and_set_facing_position_leave_what_is_no_placed_object() {
    for command in [SET_ORIENTATION, SET_FACING_POSITION] {
        let (mut w, area) = world();
        let c = facer(&mut w, area, Vec3::ZERO, Vec3::Y);
        let party_object = object(&mut w, OBJECT_INVALID, ObjectType::Party, "", Vec3::ZERO);
        for o in [area, w.module(), party_object] {
            orient(&mut w, o, Vec3::Y);
            told_placed(&mut w);
            with_vector(&mut w, o, command, Vec3::new(5.0, 0.0, 0.0));
            assert_eq!(orientation_of(&w, o), Vec3::Y, "{o}");
            assert!(!told_placed(&mut w).contains(&o), "{o}");
        }
        let cells = [
            Value::Object(OBJECT_INVALID),
            Value::Float(5.0),
            Value::Float(0.0),
            Value::Float(0.0),
        ];
        assert!(call_counted(&mut w, c, command, &cells, 2).is_empty(), "nothing pushed");
        assert_eq!(orientation_of(&w, c), Vec3::Y);
    }
}

/// When a script asks SetOrientation, the object shall immediately pop the object and the vector and push nothing.
/// [`SETORIENTATION` 0x00655340]
#[test]
fn set_orientation_pops_an_object_and_a_vector_and_pushes_nothing() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    let under = Value::Int(7);
    let cells = [
        Value::Object(c),
        Value::Float(0.0),
        Value::Float(4.0),
        Value::Float(3.0),
        under.clone(),
    ];
    assert_eq!(call_counted(&mut w, c, SET_ORIENTATION, &cells, 2), [under]);
    assert!(near(orientation_of(&w, c), Vec3::new(0.6, 0.8, 0.0)));
}

/// When a script asks GetOrientation(o), the object shall immediately pop one object and push o's orientation vector as held,
/// or (0, 0, 0) for no object, an area, the module or the party. [`GETORIENTATION` 0x00655290]
#[test]
fn get_orientation_pushes_the_vector_as_held() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    let zero = vec![Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)];
    for v in [Vec3::new(0.0, 0.3, 0.4), Vec3::new(2.0, -1.0, 0.5)] {
        orient(&mut w, c, v);
        assert_eq!(
            get_orientation(&mut w, c, c),
            [Value::Float(v.x), Value::Float(v.y), Value::Float(v.z)]
        );
    }
    let party_object = object(&mut w, OBJECT_INVALID, ObjectType::Party, "", Vec3::ZERO);
    for o in [area, w.module(), party_object] {
        orient(&mut w, o, Vec3::Y);
        assert_eq!(get_orientation(&mut w, c, o), zero, "{o}");
    }
    assert_eq!(get_orientation(&mut w, c, OBJECT_INVALID), zero);
    orient(&mut w, c, Vec3::Y);
    let under = Value::Int(7);
    let got = call_counted(
        &mut w,
        c,
        crate::scripting::commands::names::GET_ORIENTATION,
        &[Value::Object(c), under.clone()],
        1,
    );
    assert_eq!(
        got,
        [under, Value::Float(0.0), Value::Float(1.0), Value::Float(0.0)],
        "one popped, one vector pushed"
    );
}

/// A row of SetFacingObject(a, b, invert): b's place, a's activity, the invert given, and a's facing and vector after.
struct FacingObject {
    name: &'static str,
    target_at: Vec3,
    active: bool,
    invert: Option<i32>,
    facing: f32,
    vector: Vec3,
}

/// When a script asks SetFacingObject(a, b, invert) of an a that is not active, the object shall immediately hold the 3-D
/// unit direction from a to b (the opposite for invert 0), its height kept, and tell the host a was placed.
/// [SetFacingObject 0x00655790, `ScriptBackend::SetFacing` 0x00655170: `SetOrientation` at 0x0065518B]
#[test]
fn set_facing_object_turns_the_facer_toward_the_target() {
    #[rustfmt::skip]
    let rows = [
        FacingObject { name: "toward, east", target_at: Vec3::new(5.0, 0.0, 0.0), active: false, invert: Some(1), facing: -90.0, vector: Vec3::X },
        FacingObject { name: "invert 0: away", target_at: Vec3::new(5.0, 0.0, 0.0), active: false, invert: Some(0), facing: 90.0, vector: Vec3::new(-1.0, 0.0, 0.0) },
        FacingObject { name: "no invert: toward", target_at: Vec3::new(0.0, 5.0, 0.0), active: false, invert: None, facing: 0.0, vector: Vec3::Y },
        FacingObject { name: "the height kept", target_at: Vec3::new(3.0, 0.0, 4.0), active: false, invert: Some(1), facing: -90.0, vector: Vec3::new(0.6, 0.0, 0.8) },
        FacingObject { name: "away, the height kept", target_at: Vec3::new(3.0, 0.0, 4.0), active: false, invert: Some(0), facing: 90.0, vector: Vec3::new(-0.6, 0.0, -0.8) },
        FacingObject { name: "the same spot: east", target_at: Vec3::ZERO, active: false, invert: Some(1), facing: -90.0, vector: Vec3::X },
        FacingObject { name: "the same spot, away: west", target_at: Vec3::ZERO, active: false, invert: Some(0), facing: 90.0, vector: Vec3::new(-1.0, 0.0, 0.0) },
    ];
    for row in rows {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0));
        let b = creature(&mut w, area, "b", row.target_at);
        active_byte(&mut w, a, row.active);
        told_placed(&mut w);
        set_facing_object(&mut w, a, b, row.invert);
        assert!(
            (facing_of(&w, a) - row.facing).abs() < DEGREES,
            "{}: {}",
            row.name,
            facing_of(&w, a)
        );
        assert!(
            near(orientation_of(&w, a), row.vector),
            "{}: {:?}",
            row.name,
            orientation_of(&w, a)
        );
        assert_eq!(told_placed(&mut w), [a], "{}", row.name);
    }
}

/// If SetFacingObject's facer or target is no object, an area, the module or the party, then the object shall immediately
/// turn nothing and tell the host of no placing. [SetFacingObject 0x00655790]
#[test]
fn set_facing_object_turns_nothing_for_what_is_no_placed_object() {
    let (mut w, area) = world();
    let a = facer(&mut w, area, Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0));
    let b = creature(&mut w, area, "b", Vec3::new(5.0, 0.0, 0.0));
    let nothing = gone(&mut w, area);
    told_placed(&mut w);
    for other in [OBJECT_INVALID, nothing, area, w.module(), w.party()] {
        set_facing_object(&mut w, a, other, Some(1));
        let before = held_vector(&w, other);
        set_facing_object(&mut w, other, b, Some(1));
        assert_eq!(held_vector(&w, other), before, "{other}");
    }
    assert_eq!(orientation_of(&w, a), Vec3::new(0.0, -1.0, 0.0));
    assert!(told_placed(&mut w).is_empty());
}

/// A row of GetFacing: the orientation held, the bMirrorYAxis given and the facing answered.
struct Bearing {
    case: &'static str,
    orientation: Vec3,
    mirror: i32,
    facing: f32,
}

/// When a script asks an object's facing, the object shall immediately answer ToAngle of its orientation's x and y, the
/// y negated first for bMirrorYAxis exactly 1. [GetFacing 0x00655090: the `JNZ` at 0x0065511B, 0x0065511D, ToAngle
/// 0x004EE570 at 0x00655130]
#[test]
fn get_facing_answers_the_bearing_of_the_orientation() {
    #[rustfmt::skip]
    let rows = [
        Bearing { case: "(-1, 1) mirrored reads 135", orientation: Vec3::new(-1.0, 1.0, 0.0), mirror: 1, facing: bearing(0.75) },
        Bearing { case: "(1, 1) mirrored reads -135", orientation: Vec3::new(1.0, 1.0, 0.0), mirror: 1, facing: bearing(-0.75) },
        Bearing { case: "(-1, 1) with 0 reads the engine's 45", orientation: Vec3::new(-1.0, 1.0, 0.0), mirror: 0, facing: bearing(0.25) },
        Bearing { case: "(-1, 1) with 2 reads the engine's 45", orientation: Vec3::new(-1.0, 1.0, 0.0), mirror: 2, facing: bearing(0.25) },
        Bearing { case: "(-1, 1) with -1 reads the engine's 45", orientation: Vec3::new(-1.0, 1.0, 0.0), mirror: -1, facing: bearing(0.25) },
        Bearing { case: "(0, -1) unmirrored reads -180", orientation: Vec3::new(0.0, -1.0, 0.0), mirror: 0, facing: bearing(-1.0) },
        Bearing { case: "(0, 1) mirrored reads -180", orientation: Vec3::Y, mirror: 1, facing: bearing(-1.0) },
        Bearing { case: "(-0, -1) unmirrored reads +180", orientation: Vec3::new(-0.0, -1.0, 0.0), mirror: 0, facing: bearing(1.0) },
        Bearing { case: "tilted and long, the ground's bearing", orientation: Vec3::new(-2.0, 2.0, 5.0), mirror: 0, facing: bearing(0.25) },
        Bearing { case: "tilted and long, mirrored", orientation: Vec3::new(-2.0, 2.0, -5.0), mirror: 1, facing: bearing(0.75) },
        Bearing { case: "the engine's 30 mirrored reads 150", orientation: Vec3::from_angle(30.0), mirror: 1, facing: 150.0 },
    ];
    for row in rows {
        let f = get_facing_of(row.orientation, row.mirror);
        assert!(
            (f - row.facing).abs() < DEGREES,
            "{}: {f}, not {}",
            row.case,
            row.facing
        );
    }
}

/// If the id names no `CCObject` (an id of nothing, OBJECT_INVALID, an area, the module, the party), then the object
/// shall immediately answer GetFacing with -1.0. [GetFacing 0x00655090: -1.0 stored at 0x006550A9; GetObjectById
/// 0x005D5BE0 at 0x006550EF]
#[test]
fn get_facing_of_no_object_answers_minus_one() {
    use crate::scripting::commands::names::GET_FACING;
    for who in [Who::Missing, Who::Invalid, Who::Area, Who::Module, Who::Party] {
        let mut p = places();
        let id = p.id(who);
        if exists(&p.w, id) {
            orient(&mut p.w, id, Vec3::new(-1.0, 1.0, 0.0));
        }
        for mirror in [1, 0] {
            assert_eq!(
                p.cmd(GET_FACING, &[O(id), I(mirror)]),
                [F(-1.0)],
                "{who:?} mirror {mirror}"
            );
        }
    }
}

/// A row of SetFacing: the facing and bMirrorYAxis given, the direction stored, and whether bit for bit or within
/// [`NEAR`].
struct Stored {
    case: &'static str,
    facing: f32,
    mirror: i32,
    direction: Vec3,
    exact: bool,
}

/// When a script sets an object's facing, the object shall immediately take FromAngle of the float as given, its y
/// negated for bMirrorYAxis exactly 1, z 0: an inactive creature stores that direction. [SetFacing 0x006551D0: FromAngle
/// 0x004EAE30 at 0x0065523B, the `JNZ` at 0x00655248, 0x0065524E, the apply 0x00655170 at 0x00655272]
#[test]
fn set_facing_stores_from_angle_of_the_float() {
    #[rustfmt::skip]
    let mut rows = vec![
        Stored { case: "mirrored 0 is south", facing: 0.0, mirror: 1, direction: Vec3::new(0.0, -1.0, 0.0), exact: false },
        Stored { case: "mirrored 90 is west", facing: 90.0, mirror: 1, direction: Vec3::new(-1.0, 0.0, 0.0), exact: false },
        Stored { case: "mirrored 180 is north", facing: 180.0, mirror: 1, direction: Vec3::Y, exact: false },
        Stored { case: "mirrored 270 is mirrored -90", facing: 270.0, mirror: 1, direction: set_facing_stored(-90.0, 1), exact: false },
    ];
    for mirror in [0, 2, -1] {
        #[rustfmt::skip]
        rows.extend([
            Stored { case: "unmirrored 0 is north", facing: 0.0, mirror, direction: Vec3::Y, exact: false },
            Stored { case: "unmirrored 90 is (-1, 0)", facing: 90.0, mirror, direction: Vec3::new(-1.0, 0.0, 0.0), exact: false },
        ]);
    }
    for facing in [0.0_f32, 30.0, -170.0, 270.0, 1000.0, -725.5] {
        let from = Vec3::from_angle(facing);
        let mirrored = Vec3::new(from.x, -from.y, 0.0);
        #[rustfmt::skip]
        rows.extend([
            Stored { case: "as given, unmirrored, exactly", facing, mirror: 0, direction: from, exact: true },
            Stored { case: "as given, mirrored, exactly", facing, mirror: 1, direction: mirrored, exact: true },
        ]);
    }
    for row in rows {
        let got = set_facing_stored(row.facing, row.mirror);
        let (case, facing, mirror, want) = (row.case, row.facing, row.mirror, row.direction);
        let agrees = if row.exact { got == want } else { near(got, want) };
        assert!(agrees, "{case} ({facing}, {mirror}): {got:?}, not {want:?}");
    }
}

/// When a script sets the facing of an object that is not active and asks it back with the same bMirrorYAxis, the object
/// shall immediately answer the facing set, within 0.001, in -180..180. [SetFacing 0x006551D0, GetFacing 0x00655090]
#[test]
fn a_facing_set_reads_back() {
    use crate::scripting::commands::names::{GET_FACING, SET_FACING};
    let rows = [
        ("-170 mirrored", -170.0, 1),
        ("-90 mirrored", -90.0, 1),
        ("30 mirrored", 30.0, 1),
        ("90 mirrored", 90.0, 1),
        ("179 mirrored", 179.0, 1),
        ("30 unmirrored", 30.0, 0),
        ("30 with 2", 30.0, 2),
        ("30 with -1", 30.0, -1),
    ];
    for (case, facing, mirror) in rows {
        let mut p = places();
        let c = p.c;
        active_byte(&mut p.w, c, false);
        p.cmd(SET_FACING, &[O(c), F(facing), I(mirror)]);
        let back = float(&p.cmd(GET_FACING, &[O(c), I(mirror)]));
        assert!((back - facing).abs() < DEGREES, "{case}: {back}");
    }
}

/// A row of SetFacing on an active creature: the facing and bMirrorYAxis given, and the engine angle of the direction its
/// movement controller is asked for.
struct Turned {
    case: &'static str,
    facing: f32,
    mirror: i32,
    engine: f32,
}

/// When a script sets an active creature's facing, the object shall ask the creature's movement controller for the
/// direction and leave the creature's orientation as it is: the controller turns it over the frames that follow, and a
/// GetFacing in the same script still answers the old facing. [SetFacing 0x006551D0: the apply 0x00655170 at 0x00655272,
/// `MovementController::SetDesiredFacing` 0x00A638B0 called at 0x006551A8]
#[test]
fn set_facing_asks_an_active_creatures_controller_and_leaves_its_orientation() {
    use crate::scripting::commands::names::SET_FACING;
    #[rustfmt::skip]
    let rows = [
        Turned { case: "unmirrored 45", facing: 45.0, mirror: 0, engine: 45.0 },
        Turned { case: "mirrored 45 is the engine's 135", facing: 45.0, mirror: 1, engine: 135.0 },
        Turned { case: "mirrored 270 is the engine's -90", facing: 270.0, mirror: 1, engine: -90.0 },
        Turned { case: "30 with 0", facing: 30.0, mirror: 0, engine: 30.0 },
        Turned { case: "30 with 2", facing: 30.0, mirror: 2, engine: 30.0 },
        Turned { case: "30 with -1", facing: 30.0, mirror: -1, engine: 30.0 },
    ];
    for row in rows {
        let mut p = places();
        let c = p.c;
        assert!(is_active(&p.w, c));
        let before = orientation_of(&p.w, c);
        told_placed(&mut p.w);
        p.cmd(SET_FACING, &[O(c), F(row.facing), I(row.mirror)]);
        let got = p.w.facing_asked(c).expect("the controller is asked").to_angle();
        assert!((got - row.engine).abs() < DEGREES, "{}: {got}", row.case);
        assert_eq!(orientation_of(&p.w, c), before, "{}: the orientation is left", row.case);
        assert!(told_placed(&mut p.w).is_empty(), "{}: nothing was placed", row.case);
    }
    // Mirrored 0 is south, the engine's 180 or -180, one direction.
    let mut p = places();
    let c = p.c;
    p.cmd(SET_FACING, &[O(c), F(0.0), I(1)]);
    let south = p.w.facing_asked(c).expect("the controller is asked").to_angle();
    assert!((south.abs() - 180.0).abs() < DEGREES, "{south}");
}

/// When a script asks SetFacingPosition or SetFacingObject of an active creature, the object shall ask the creature's
/// movement controller for the 3-D unit direction to the point or the target (the opposite for invert 0), leave the
/// creature's orientation as it is and tell the host of no placing; the ask is the controller's once it is taken.
/// [`SETFACINGPOSITION` 0x006556B0, SetFacingObject 0x00655790, `ScriptBackend::SetFacing` 0x00655170:
/// `MovementController::SetDesiredFacing` 0x00A638B0 called at 0x006551A8]
#[test]
fn facing_a_point_or_an_object_asks_an_active_creatures_controller() {
    // The orientation the creature holds before, south.
    let held = Vec3::new(0.0, -1.0, 0.0);
    // The point above and ahead: the direction as made, its height in it (the controller takes it to the ground).
    let (mut w, area) = world();
    let a = facer(&mut w, area, Vec3::ZERO, held);
    told_placed(&mut w);
    with_vector(&mut w, a, SET_FACING_POSITION, Vec3::new(0.0, 3.0, 4.0));
    assert!(near(w.facing_asked(a).expect("asked"), Vec3::new(0.0, 0.6, 0.8)));
    assert_eq!(orientation_of(&w, a), held);
    assert!(told_placed(&mut w).is_empty());
    // An object to the east, toward it and away.
    for (invert, asked) in [
        (Some(1), Vec3::X),
        (Some(0), Vec3::new(-1.0, 0.0, 0.0)),
        (None, Vec3::X),
    ] {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, held);
        let b = creature(&mut w, area, "b", Vec3::new(5.0, 0.0, 0.0));
        told_placed(&mut w);
        set_facing_object(&mut w, a, b, invert);
        assert!(near(w.facing_asked(a).expect("asked"), asked), "{invert:?}");
        assert_eq!(orientation_of(&w, a), held, "{invert:?}");
        assert!(told_placed(&mut w).is_empty(), "{invert:?}");
        // Taken for the controller, the ask is made once.
        assert!(w.take_facing_asked(a).is_some());
        assert_eq!(w.facing_asked(a), None);
    }
}

/// If the id names no `CCObject` (an id of nothing, OBJECT_INVALID, an area, the module), then the object shall
/// immediately answer SetFacing by changing no orientation and pushing nothing. [SetFacing 0x006551D0: GetObjectById
/// 0x005D5BE0 at 0x00655263, the test at 0x0065526A, 0 at 0x0065527A]
#[test]
fn set_facing_of_no_object_changes_nothing() {
    use crate::scripting::commands::names::SET_FACING;
    for who in [Who::Missing, Who::Invalid, Who::Area, Who::Module] {
        for active in [false, true] {
            let mut p = places();
            let (c, id) = (p.c, p.id(who));
            active_byte(&mut p.w, c, false);
            if exists(&p.w, id) {
                active_byte(&mut p.w, id, active);
            }
            let before = (held_vector(&p.w, c), held_vector(&p.w, id));
            assert_eq!(p.cmd(SET_FACING, &[O(id), F(90.0), I(0)]), [], "{who:?}");
            assert_eq!(
                (held_vector(&p.w, c), held_vector(&p.w, id)),
                before,
                "{who:?} active {active}"
            );
        }
    }
}
