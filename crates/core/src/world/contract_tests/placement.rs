//! An object's placement as a load reads it and a save writes it: its position, its rotation and the orientation made
//! from it.

use super::*;
use crate::math::Quat;

/// A quaternion with a yaw, a pitch and a roll, not of unit length (|q|² = 0.95).
const TILTED: Quat = Quat::from_xyzw(0.1, 0.2, 0.3, 0.9);
/// A 30 degree roll about the model's forward axis (sin and cos of 15 degrees).
const ROLLED_30_DEGREES: Quat = Quat::from_xyzw(0.0, 0.2588, 0.0, 0.9659);
/// The tolerance of a vector made in floats from a quaternion's products.
const PRODUCT_TOLERANCE: f32 = 1e-6;
/// The degrees' tolerance of a bearing read back from a quaternion made of angles.
const BEARING_TOLERANCE: f32 = 1e-3;

/// When a load reads an object's placement, the object shall immediately stand at the file's position, hold its
/// quaternion unnormalized and face along that quaternion's raw Y axis. [`CCObject::LoadPlacementFromStruct`
/// 0x00697B50: `SetPosition` at 0x00697B93, field 5 into +0x140 at 0x00697BAD-0x00697BC7, `Quaternion::GetYAxis`
/// 0x004CBD30 into `SetOrientation` 0x00694CE0]
#[test]
fn a_loaded_placement_keeps_the_files_quaternion_and_faces_along_its_y_axis() {
    let (mut w, a) = world();
    let at = Vec3::new(1.0, 2.0, 3.0);
    let wp = loaded_waypoint(&mut w, a, at, TILTED);
    assert_eq!(position_of(&w, wp), at);
    assert_eq!(rotations(&w, wp).0, TILTED);
    let p = object(&mut w, a, ObjectType::Placeable, "p", Vec3::ZERO);
    placement_loaded(&mut w, p, Some(TILTED));
    // The raw Y axis (2(xy - wz), 1 - 2(x² + z²), 2(zy + xw)): 2(0.02 - 0.27), 1 - 2(0.01 + 0.09), 2(0.06 + 0.09).
    assert!(
        (orientation_of(&w, p) - Vec3::new(-0.5, 0.8, 0.3)).length() < PRODUCT_TOLERANCE,
        "{:?}",
        orientation_of(&w, p)
    );
}

/// If a load's placement struct holds no quaternion, then the object shall immediately keep the rotation it has, the
/// constructor's identity for one never loaded, and face along its Y axis, (0, 1, 0). [`CCObject::LoadPlacementFromStruct`
/// 0x00697B50: field 5 read with +0x140 as its default, 0x00697B98-0x00697BA8; the identity at 0x006997E3]
#[test]
fn a_loaded_placement_without_a_quaternion_keeps_the_rotation() {
    let (mut w, a) = world();
    let p = object(&mut w, a, ObjectType::Placeable, "p", Vec3::ZERO);
    assert_eq!(rotations(&w, p).0, Quat::IDENTITY);
    placement_loaded(&mut w, p, None);
    assert_eq!(rotations(&w, p).0, Quat::IDENTITY);
    assert_eq!(orientation_of(&w, p), Vec3::new(0.0, 1.0, 0.0));
}

/// When a load reads a creature's rotation, the object shall immediately give it the bearing of the quaternion's turned Y
/// axis as its facing, a tilt about x leaving the bearing. [`CCObject` +0x130 from the quaternion's Y axis, 0x00698F7C;
/// `Vector3::ToAngle` 0x004EE570]
#[test]
fn a_loaded_creature_faces_along_the_quaternions_y_axis() {
    let turned = Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0);
    assert!((loaded_facing(turned) - 40.0).abs() < BEARING_TOLERANCE);
    let tilted = Quat::from_yaw_pitch_roll(40.0, 30.0, 0.0);
    assert!((loaded_facing(tilted) - 40.0).abs() < BEARING_TOLERANCE);
    assert_eq!(loaded_facing(tilted), tilted.y_axis().to_angle());
}

/// When a save writes an object's rotation, the object shall immediately write its model's turn, or for an object with no
/// model the yaw and elevation of its orientation with no roll. [`CCObject::SaveToStruct` 0x00697EE0:
/// `AnimBase::GetOrientation` 0x00A5CD00 at 0x00697F57, else `FromYawPitchRoll(ToAngle, Elevation, 0)` of +0x130,
/// 0x00697F5E..0x00697F81; a creature's model takes the yaw alone, `AnimBase::SetFacingFromDirection` 0x00A5CBE0; a
/// placeable's model is made with its loaded quaternion, `CCPlaceable::OnModelReady` 0x00751FB0 at 0x00752015, and turned
/// keeping pitch and roll, `CCObject::OnOrientationChanged` 0x006955C0]
#[test]
fn a_saved_rotation_is_the_models_turn_or_without_a_model_its_vector_with_no_roll() {
    /// A case: the object, how its rotation was last set, and the vector a load of the saved rotation faces along.
    struct Case {
        name: &'static str,
        kind: ObjectType,
        set: Set,
        reads_back: Vec3,
    }
    /// How a case's rotation was last set.
    enum Set {
        /// Its orientation vector written (a waypoint has no model).
        Vector(Vec3),
        /// Loaded with a quaternion, then, if given, turned to a facing in degrees.
        Loaded(Quat, Option<f32>),
        /// A placeable loaded with a quaternion whose model never loaded.
        Modelless(Quat),
    }
    let (s, k) = 30f32.to_radians().sin_cos();
    let rolled = Quat::from_yaw_pitch_roll(40.0, 10.0, 20.0);
    #[rustfmt::skip]
    let cases = [
        Case { name: "a waypoint's flat vector comes back", kind: ObjectType::Waypoint, set: Set::Vector(Vec3::new(-s, k, 0.0)), reads_back: Vec3::new(-s, k, 0.0) },
        Case { name: "a waypoint's tilted vector comes back", kind: ObjectType::Waypoint, set: Set::Vector(Vec3::new(-s * 0.6, k * 0.6, 0.8)), reads_back: Vec3::new(-s * 0.6, k * 0.6, 0.8) },
        Case { name: "a never-set vector is saved as north", kind: ObjectType::Waypoint, set: Set::Vector(Vec3::ZERO), reads_back: Vec3::new(0.0, 1.0, 0.0) },
        Case { name: "a tilted creature comes back level", kind: ObjectType::Creature, set: Set::Vector(Vec3::new(0.0, 0.6, 0.8)), reads_back: Vec3::new(0.0, 1.0, 0.0) },
        Case { name: "an untouched placeable writes the file's quaternion", kind: ObjectType::Placeable, set: Set::Loaded(rolled, None), reads_back: rolled.y_axis() },
        Case { name: "a turned placeable keeps its pitch and roll", kind: ObjectType::Placeable, set: Set::Loaded(rolled, Some(-70.0)), reads_back: Quat::from_yaw_pitch_roll(-70.0, 10.0, 20.0).y_axis() },
        Case { name: "a placeable with no model writes no roll", kind: ObjectType::Placeable, set: Set::Modelless(ROLLED_30_DEGREES), reads_back: ROLLED_30_DEGREES.y_axis() },
    ];
    /// The tolerance of a vector read back through a quaternion made of angles.
    const READ_BACK_TOLERANCE: f32 = 1e-3;
    for case in cases {
        let (mut w, a) = world();
        let o = object(&mut w, a, case.kind, "o", Vec3::ZERO);
        match case.set {
            Set::Vector(v) => orient(&mut w, o, v),
            Set::Loaded(q, turn) => {
                placement_loaded(&mut w, o, Some(q));
                if let Some(degrees) = turn {
                    faces(&mut w, o, degrees);
                }
            }
            Set::Modelless(q) => {
                placement_loaded(&mut w, o, Some(q));
                modelless(&mut w, o);
            }
        }
        let saved = rotations(&w, o).1;
        let back = saved.y_axis();
        assert!(
            (back - case.reads_back).length() < READ_BACK_TOLERANCE,
            "{}: {back:?}",
            case.name
        );
        if matches!(case.set, Set::Modelless(_)) {
            assert!(saved.y.abs() < READ_BACK_TOLERANCE, "{}: no roll, {saved:?}", case.name);
        }
        if case.name.starts_with("an untouched") {
            assert_eq!(saved, rolled, "{}: the file's bits", case.name);
        }
    }
}
