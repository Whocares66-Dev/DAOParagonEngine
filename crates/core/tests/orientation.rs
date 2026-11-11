//! An object's orientation vector (`CCObject` +0x130) as the exe keeps it: written raw by `CCObject::SetOrientation`
//! (0x00694CE0) from each writer, its yaw alone the facing, and read in 3-D by the melee ring and GetAngleBetweenObjects
//! (DAOLib dev/script_commands/posorient.md, "Who can leave a creature's +0x130 tilted or not unit"; dev/TURN_BASED.md,
//! "The angle's sign").

mod common;

use std::sync::Arc;

use common::{call, creature, world};
use paragon_core::{Data, Functions, Machine, ObjectType, Op, Script, Value, placeable_update_turn, ring_facing};

const GET_FACING: u16 = 17;
const SET_FACING_POSITION: u16 = 23;
const SET_OBJECT_ACTIVE: u16 = 140;
const GET_ANGLE_BETWEEN_OBJECTS: u16 = 161;
const GET_LOCATION: u16 = 457;
const SET_LOCATION: u16 = 458;
const GET_ORIENTATION: u16 = 656;
const SET_ORIENTATION: u16 = 657;

/// A command of (object, vector) run by `o`, as a script's ACTION runs it: the vector one argument of three floats, x pushed
/// first, then the object on top.
fn call_with_vector(w: &mut paragon_core::World, o: u32, command: u16, v: [f32; 3]) {
    let mut ops: Vec<Op> = v.iter().map(|&c| Op::Const(Value::Float(c))).collect();
    ops.push(Op::Const(Value::Object(o)));
    ops.push(Op::Action { command, args: 2 });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = o;
    machine.run(&script, &mut Functions::new(w)).unwrap();
}

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
}

/// What `GetOrientation` (0x00655290) gives: +0x130 as it is.
fn orientation(w: &mut paragon_core::World, o: u32) -> [f32; 3] {
    match call(w, o, GET_ORIENTATION, &[Value::Object(o)])[..] {
        [Value::Float(x), Value::Float(y), Value::Float(z)] => [x, y, z],
        ref other => panic!("{other:?}"),
    }
}

/// `CCCreature::RefreshMeleeRing` 0x006AC5BF: the ring's facing is `SignedAngleBetween(+0x130, UnitY)`, whose size is
/// `AngleBetweenUnit` (0x004D4B80: acos of the 3-D dot, not normalized, clamped at 0x004D4B88..0x004D4BCC), so acos(y).
/// It is the yaw only for a horizontal unit vector: a tilted one reads wider, a short one wider, a long one as straight
/// ahead, and (0, 0, 0) as +90 (east of the nose).
#[test]
fn refresh_melee_ring_takes_its_facing_from_the_vector_in_3d() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let mut facing = |v: [f32; 3]| {
        w.get_mut(c).unwrap().orientation = v;
        ring_facing(w.get(c).unwrap())
    };
    let (s, k) = 45f32.to_radians().sin_cos();
    assert!(
        (facing([s, k, 0.0]) - 45.0).abs() < 1e-3,
        "horizontal and unit: the yaw"
    );
    // Yawed 45 to +x and pitched 45 up: its yaw is still 45, the ring's angle acos(cos 45 cos 45) = 60.
    assert!((facing([s * k, k * k, s]) - 60.0).abs() < 1e-3, "tilted");
    assert!(
        (facing([0.0, 0.5, 0.0]) - 60.0).abs() < 1e-3,
        "short: acos(0.5), where the yaw is 0"
    );
    assert!(facing([0.0, 2.0, 0.0]).abs() < 1e-3, "long: the dot clamped at 1");
    assert!(
        (facing([0.0; 3]) - 90.0).abs() < 1e-3,
        "zero: acos(0), the sign's cross 0 so positive"
    );
}

/// `GetAngleBetweenObjects` (0x00655910): `SignedAngleBetween` of A's +0x130 as it is and the direction from B to A, plus
/// 180. A's never-set (0, 0, 0) is 90 from everything, so B anywhere reads 270 (or 90), not ahead or behind.
#[test]
fn get_angle_between_objects_reads_the_vector_unnormalized() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let b = creature(&mut w, area, 0, [0.0, 5.0, 0.0]);
    w.get_mut(a).unwrap().orientation = [0.0; 3];
    let angle = call(
        &mut w,
        a,
        GET_ANGLE_BETWEEN_OBJECTS,
        &[Value::Object(a), Value::Object(b)],
    );
    assert!(
        matches!(angle[..], [Value::Float(f)] if (f - 270.0).abs() < 1e-3),
        "{angle:?}"
    );
}

/// `SetOrientation` (0x00655340, its `CCObject::SetOrientation` at 0x006553EC): the vector normalized (0x00451A30) with its
/// z kept, for an active creature too, at once; a vertical one stays vertical, a tiny one is (1, 0, 0). `GetOrientation`
/// gives it back raw and `GetFacing` (0x00655090) its yaw alone.
#[test]
fn set_orientation_stores_the_normalized_vector_with_its_tilt() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let set = |w: &mut paragon_core::World, v: [f32; 3]| call_with_vector(w, c, SET_ORIENTATION, v);
    set(&mut w, [0.0, 3.0, 4.0]);
    assert!(near(orientation(&mut w, c), [0.0, 0.6, 0.8]));
    // Its yaw is north, the engine angle 0, the script's 180.
    let facing = call(&mut w, c, GET_FACING, &[Value::Object(c), Value::Int(1)]);
    assert!(
        matches!(facing[..], [Value::Float(f)] if (f.abs() - 180.0).abs() < 1e-3),
        "{facing:?}"
    );
    set(&mut w, [0.0, 0.0, -2.0]);
    assert!(near(orientation(&mut w, c), [0.0, 0.0, -1.0]), "vertical, kept");
    set(&mut w, [0.0, 0.0, 0.0]);
    assert!(near(orientation(&mut w, c), [1.0, 0.0, 0.0]), "tiny: east");
}

/// `SetLocation` (0x0065B3B0, `CCObject::SetOrientation` at 0x0065B4A3): the location's orientation vector stored as it is,
/// so a default location's (0, 0, 0) (here `GetLocation` of no object, the constructor 0x007ABD00) is the object's, and the
/// melee ring then faces +90. A location from `GetLocation` (0x0065B2A0) carries the object's vector raw, its tilt too.
#[test]
fn set_location_copies_the_locations_vector_raw() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [0.0; 3]);
    let b = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    w.get_mut(a).unwrap().orientation = [0.0, 0.6, 0.8];
    let here = call(&mut w, a, GET_LOCATION, &[Value::Object(a)]).remove(0);
    call(&mut w, b, SET_LOCATION, &[Value::Object(b), here]);
    assert!(
        near(orientation(&mut w, b), [0.0, 0.6, 0.8]),
        "the tilt goes with the location"
    );
    let nowhere = call(&mut w, a, GET_LOCATION, &[Value::Object(paragon_core::OBJECT_INVALID)]).remove(0);
    call(&mut w, b, SET_LOCATION, &[Value::Object(b), nowhere]);
    assert_eq!(orientation(&mut w, b), [0.0; 3]);
    assert!((ring_facing(w.get(b).unwrap()) - 90.0).abs() < 1e-3);
}

/// The facing apply (`ScriptBackend::SetFacing` 0x00655170) of `SetFacingPosition` (0x006556B0): an object not active
/// takes the 3-D direction itself (`CCObject::SetOrientation` at 0x0065518B), tilted toward a point above it; an active
/// creature turns on the ground alone (`SetDesiredFacing` 0x00A638B0 over (x, y, 0)).
#[test]
fn set_facing_position_tilts_only_an_inactive_object() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let face_up_north = |w: &mut paragon_core::World| call_with_vector(w, c, SET_FACING_POSITION, [0.0, 3.0, 4.0]);
    face_up_north(&mut w);
    assert!(
        near(orientation(&mut w, c), [0.0, 1.0, 0.0]),
        "active: horizontal and unit"
    );
    call(
        &mut w,
        c,
        SET_OBJECT_ACTIVE,
        &[Value::Object(c), Value::Int(0), Value::Int(0), Value::Int(0)],
    );
    assert!(!w.get(c).unwrap().active);
    face_up_north(&mut w);
    assert!(
        near(orientation(&mut w, c), [0.0, 0.6, 0.8]),
        "inactive: the direction itself"
    );
}

/// The loaders' vector (`CCObject::ReadFields` 0x0069AC75, `LoadFromStruct` 0x00698F84, `LoadPlacementFromStruct`
/// 0x00697BD2): +Y turned by the file's quaternion (`Quaternion::GetYAxis` 0x004CBD30): a yaw alone gives the flat
/// direction of that yaw, a pitch tilts it.
#[test]
fn the_loaders_take_the_quaternions_y_axis() {
    let half = 45f32.to_radians();
    // 90 degrees about +z: +Y turned to -X, the engine angle 90.
    let yaw = paragon_core::angle::y_axis([0.0, 0.0, half.sin(), half.cos()]);
    assert!(near(yaw, [-1.0, 0.0, 0.0]));
    // 90 degrees about +x: +Y turned to +Z.
    let pitch = paragon_core::angle::y_axis([half.sin(), 0.0, 0.0, half.cos()]);
    assert!(near(pitch, [0.0, 0.0, 1.0]));
}

/// `ScriptBackend::SetFacing` (0x00655170) to `MovementController::SetDesiredFacing` (0x00A638B0): the length test is of
/// the 3-D direction (0x00A638BF to 0x00A638EA), so a point straight above an active creature passes it, and the ground's
/// (0, 0) is normalized to (1, 0, 0): it faces east, it is not left as it was.
#[test]
fn set_facing_position_straight_above_turns_an_active_creature_east() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    call_with_vector(&mut w, c, SET_FACING_POSITION, [0.0, 0.0, 5.0]);
    assert!(
        near(orientation(&mut w, c), [1.0, 0.0, 0.0]),
        "{:?}",
        orientation(&mut w, c)
    );
}

/// A placement saved and read again, as a save writes field 5 (`CCObject::SaveToStruct` 0x00697EE0, 0x00697F34 to
/// 0x00697FAD) and a load reads it (`LoadPlacementFromStruct` 0x00697B50: `GetYAxis` 0x004CBD30 into +0x130).
fn saved_and_read(o: &paragon_core::Object) -> [f32; 3] {
    paragon_core::angle::y_axis(o.saved_rotation())
}

/// An object with no model (a waypoint, a trigger) is saved as `FromYawPitchRoll(ToAngle(v), Elevation(v), 0)`
/// (0x00697F5E to 0x00697F81): its vector comes back from a save, tilted or not; a never-set (0, 0, 0) is saved as the
/// identity and so comes back as (0, 1, 0), north.
#[test]
fn save_to_struct_0x00697ee0_keeps_a_modelless_objects_vector_through_a_save() {
    let (mut w, area) = world();
    let wp = w.add(paragon_core::ObjectType::Waypoint, "wp", "wp", area, [0.0; 3]);
    let (s, k) = 30f32.to_radians().sin_cos();
    for v in [[-s, k, 0.0], [-s * 0.6, k * 0.6, 0.8]] {
        w.get_mut(wp).unwrap().orientation = v;
        let back = saved_and_read(w.get(wp).unwrap());
        assert!(near(back, v), "{v:?} came back as {back:?}");
    }
    w.get_mut(wp).unwrap().orientation = [0.0; 3];
    assert!(near(saved_and_read(w.get(wp).unwrap()), [0.0, 1.0, 0.0]));
}

/// A creature is saved by its model's turn (`AnimBase::GetOrientation` 0x00A5CD00), which takes the yaw of +0x130 alone
/// (`AnimBase::SetFacingFromDirection` 0x00A5CBE0 with its elevation flag off): a tilted creature comes back from a save
/// level, facing the same way.
#[test]
fn save_to_struct_0x00697ee0_writes_a_creatures_yaw_alone() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(c).unwrap().orientation = [0.0, 0.6, 0.8];
    assert!(near(saved_and_read(w.get(c).unwrap()), [0.0, 1.0, 0.0]));
}

/// A placeable's model is made with the quaternion it was loaded with (`CCPlaceable::OnModelReady` 0x00751FB0 at
/// 0x00752015): saved untouched, that quaternion is written as it was read, its roll too; turned, the model keeps its pitch
/// and roll under the new yaw (`CCObject::OnOrientationChanged` 0x006955C0).
#[test]
fn save_to_struct_0x00697ee0_writes_a_placeables_model_turn() {
    use paragon_core::animation::quat::Quat;
    let (mut w, area) = world();
    let p = w.add(paragon_core::ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    let loaded = Quat::from_yaw_pitch_roll(40.0, 10.0, 20.0).to_array();
    w.get_mut(p).unwrap().load_rotation(loaded);
    assert_eq!(w.get(p).unwrap().saved_rotation(), loaded, "untouched: the file's bits");
    w.get_mut(p).unwrap().set_facing(-70.0);
    let [x, y, z, q] = w.get(p).unwrap().saved_rotation();
    let turned = Quat::from_xyzw(x, y, z, q);
    assert!((turned.yaw() + 70.0).abs() < 1e-3, "the new yaw: {}", turned.yaw());
    assert!((turned.pitch() - 10.0).abs() < 1e-3 && (turned.roll() - 20.0).abs() < 1e-3);
}

/// `placeable_types` with one row's `TurnRate` (hash 0x5F75A070, read by `CCPlaceable::ReadFields` 0x00750370 at 0x007508BF).
struct Turner(f32);

impl Data for Turner {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        (table == 93 && column == "TurnRate").then_some(self.0)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `ScriptBackend::SetFacing` (0x00655170) on an active placeable gives it `CCPlaceable::SetFacingAngle` (0x0074BB10), and
/// `CCPlaceable::UpdateTurn` (0x0074CE50, from `UpdateRoomVisibility` 0x0074D8C0 at 0x0074DA28) turns it each update at its
/// placeable_types TurnRate (Ballista 2's 20 degrees a second): not at once, never past the angle. A type with no rate takes
/// the angle at once (0x0074CEF2).
#[test]
fn set_facing_turns_a_placeable_over_time_at_its_turn_rate() {
    for (rate, after_one_second) in [(20.0, 20.0), (0.0, 90.0)] {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        let data = Turner(rate);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(90.0)),
                Op::Const(Value::Object(p)),
                Op::Action { command: 18, args: 3 },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = p;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        machine.run(&script, &mut f).unwrap();
        placeable_update_turn(&mut w, Some(&data), p, 1.0);
        let turned = w.get(p).unwrap().facing();
        assert!((turned - after_one_second).abs() < 1e-3, "rate {rate}: {turned}");
        for _ in 0..10 {
            placeable_update_turn(&mut w, Some(&data), p, 1.0);
        }
        assert!((w.get(p).unwrap().facing() - 90.0).abs() < 1e-3, "rate {rate}");
    }
}
