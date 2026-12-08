//! Places: a location value (Location, GetLocation, IsLocationValid, the location readers, SetLocationFacing and
//! SetLocationOrientation), the script's SetLocation and `CCObject::SetLocation`'s own steps (an object set into or out
//! of an area: its lists, its scene, ENTER and EXIT), GetPosition, and a failed pop of the place and facing commands.
//! The facing commands (GetFacing, SetFacing) are facing.rs's; the team an object joins is object_lists.rs's. Moved
//! from the command chain's game/commands/contract_tests/places.rs.

use super::*;
use crate::game::commands::WAIT;
use crate::game::commands::script_commands::{SET_LOCATION_MODE_MOVE, SET_LOCATION_MODE_READD};
use crate::scripting::commands::names::{
    ADD_COMMAND, COMMAND_WAIT, GET_AREA_FROM_LOCATION, GET_COMMAND_BY_INDEX, GET_COMMAND_QUEUE_SIZE, GET_COMMAND_TYPE,
    GET_CURRENT_COMMAND, GET_FACING_FROM_LOCATION, GET_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_POSITION,
    GET_POSITION_FROM_LOCATION, IS_LOCATION_VALID, SET_LOCATION, SET_LOCATION_FACING, SET_LOCATION_ORIENTATION,
};
use crate::world::area_objects::{ENTER, EXIT};
use std::f32::consts::{FRAC_PI_2, PI};

/// Within a thousandth of a degree, for a facing not exactly reached.
const CLOSE: f32 = 1e-3;

/// A row of Location(area, position, facing): the area and position given.
struct Made {
    case: &'static str,
    area: Who,
    position: Vec3,
}

/// When a script makes a location, the object shall immediately pop the area, the position and the facing and push one
/// location holding that area, unchecked, and that position as given. [Location 0x0065ACE0: 0x0065AD23, 0x0065AD4F,
/// 0x0065AD63, 0x0065AD91, 0x0065AD9A, 0x0065ADD9]
#[test]
fn location_holds_the_area_and_the_position_given() {
    #[rustfmt::skip]
    let rows = [
        Made { case: "an area", area: Who::Area, position: Vec3::new(1.0, 2.0, 3.0) },
        Made { case: "no area", area: Who::Invalid, position: Vec3::new(-4.5, 1e6, 0.125) },
        Made { case: "a creature's id", area: Who::C, position: Vec3::ZERO },
        Made { case: "an id of nothing", area: Who::Missing, position: Vec3::new(0.0, 0.0, -1.0) },
    ];
    for row in rows {
        let mut p = places();
        let (c, area) = (p.c, p.id(row.area));
        let stack = location_command(&mut p.w, c, area, row.position, 30.0);
        assert_eq!(stack.len(), 1, "{}: one location, nothing else: {stack:?}", row.case);
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &stack), [O(area)], "{}", row.case);
        assert_eq!(
            p.cmd(GET_POSITION_FROM_LOCATION, &stack),
            floats(row.position),
            "{}",
            row.case
        );
    }
}

/// When a script makes a location from a facing, the object shall immediately give it FromAngle of the facing with its
/// y negated, bit for bit, as its vector, and the vector's ToAngle as its facing. [Location 0x0065ACE0: 0x0065ADBA,
/// 0x0065ADCF; `Vector3::FromAngle` 0x004EAE30; `Vector3::ToAngle` 0x004EE570; SetLocation 0x0065B3B0, 0x0065B4A3]
#[test]
fn location_orients_by_the_facing_with_y_negated() {
    let rows = [
        ("south", 0.0),
        ("west", 90.0),
        ("a negative facing", -45.0),
        ("past a half turn", 270.0),
        ("many turns, unwrapped", 1000.0),
    ];
    for (case, facing) in rows {
        let mut p = places();
        let (c, area) = (p.c, p.area);
        let want = script_vector(facing);
        let l = location_command(&mut p.w, c, area, Vec3::ZERO, facing);
        assert_eq!(p.cmd(GET_ORIENTATION_FROM_LOCATION, &l), floats(want), "{case}");
        let held = location_of(&l[0]);
        assert_eq!(held.vector(), want, "{case}");
        assert_eq!(
            held.facing,
            want.to_angle(),
            "{case}: the engine facing is the vector's"
        );
        p.cmd(SET_LOCATION, &[O(c), l[0].clone()]);
        assert_eq!(orientation_of(&p.w, c), want, "{case}: SetLocation stores it raw");
    }
    let south = script_vector(0.0);
    assert!(
        south.y == -1.0 && south.x == 0.0 && south.x.is_sign_negative(),
        "{south:?}: (-0, -1, 0)"
    );
}

/// When a script sets a location's facing, the object shall immediately give the location that facing, which
/// GetFacingFromLocation reads back within 1e-4. [`SETLOCATIONFACING` 0x0065B6F0, `GETFACINGFROMLOCATION` 0x0065B630]
#[test]
fn a_location_facing_set_reads_back() {
    let mut p = places();
    let (c, area) = (p.c, p.area);
    let made = location_command(&mut p.w, c, area, Vec3::new(1.0, 1.0, 0.0), 0.0);
    let l = location_of(&made[0]);
    let turned = location_with(&mut p.w, c, SET_LOCATION_FACING, l, &[F(90.0)]);
    let v = Places::keep(turned);
    let read = float(&p.cmd(GET_FACING_FROM_LOCATION, &[v]));
    assert!((read - 90.0).abs() < 1e-4, "{read}");
}

/// When a script sets a location's orientation to (0, 0, 0), the object shall immediately give the location the vector
/// east (1, 0, 0) and the facing -90.00008; a vertical vector, the facing 0. [`SETLOCATIONORIENTATION` 0x0065B860 (its
/// store 0x0065B8C0), `Vector3::ToAngle` 0x004EE570, the factor at 0x00AF0E50]
#[test]
fn an_empty_orientation_faces_minus_90() {
    let mut p = places();
    let (c, area) = (p.c, p.area);
    let made = location_command(&mut p.w, c, area, Vec3::new(1.0, 1.0, 0.0), 45.0);
    let l = location_of(&made[0]);
    // The cells as a script leaves them under the location: z, y, x from the top.
    let cells = |v: Vec3| [F(v.z), F(v.y), F(v.x)];
    let east = location_with(&mut p.w, c, SET_LOCATION_ORIENTATION, l, &cells(Vec3::ZERO));
    assert_eq!(east.vector(), Vec3::X);
    assert_eq!(east.facing, exe_degrees(-FRAC_PI_2));
    let up = location_with(&mut p.w, c, SET_LOCATION_ORIENTATION, l, &cells(Vec3::Z));
    assert_eq!(up.facing, 0.0);
}

/// When a script asks a location's area, the object shall immediately push the area id the location holds, as stored,
/// whatever object it names. [GetAreaFromLocation 0x00650F90: 0x00650FBA]
#[test]
fn get_area_from_location_answers_the_area_as_stored() {
    let rows = [
        ("an area", Who::Area),
        ("a creature's id", Who::C),
        ("no area", Who::Invalid),
        ("an id of nothing", Who::Missing),
    ];
    for (case, area) in rows {
        let mut p = places();
        let area = p.id(area);
        let l = Places::keep(faced(area, Vec3::new(1.0, 2.0, 3.0), 45.0));
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &[l]), [O(area)], "{case}");
    }
}

/// A row of a location's position read: the location's area, engine facing and orientation vector.
struct Held {
    case: &'static str,
    area: Who,
    facing: f32,
    orientation: Option<Vec3>,
}

/// When a script asks a location's position, the object shall immediately push the position the location holds as
/// stored, whatever its area and orientation. [GetPositionFromLocation 0x0065B4D0: 0x0065B516..0x0065B52E, 0x0065B53F]
#[test]
fn get_position_from_location_answers_the_position_as_stored() {
    let at = Vec3::new(-1.25, 7.5, 0.125);
    #[rustfmt::skip]
    let rows = [
        Held { case: "in an area, by its facing", area: Who::Area, facing: 0.0, orientation: None },
        Held { case: "in no area", area: Who::Invalid, facing: 0.0, orientation: None },
        Held { case: "in a creature's id", area: Who::C, facing: 0.0, orientation: None },
        Held { case: "another facing", area: Who::Area, facing: 135.0, orientation: None },
        Held { case: "a tilted vector", area: Who::Area, facing: 0.0, orientation: Some(Vec3::new(0.0, 0.6, 0.8)) },
    ];
    for row in rows {
        let mut p = places();
        let l = Location {
            orientation: row.orientation,
            ..faced(p.id(row.area), at, row.facing)
        };
        let v = Places::keep(l);
        assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &[v]), floats(at), "{}", row.case);
    }
}

/// A row of GetFacingFromLocation: the location, the facing read and its tolerance.
struct Reads {
    case: &'static str,
    location: Location,
    facing: f32,
    tolerance: f32,
}

/// When a script asks a location's facing, the object shall immediately push ToAngle of the orientation made unit in
/// 3-D with its y negated (-180 to 180), the location unchanged. [GetFacingFromLocation 0x0065B630: 0x0065B68C,
/// 0x0065B6B0; `Vector3::Normalized` 0x00451A30; ToAngle 0x004EE570]
#[test]
fn get_facing_from_location_reads_the_script_facing_of_the_orientation() {
    let quarter = exe_degrees(FRAC_PI_2);
    let half = exe_degrees(-PI);
    let made = |facing: f32| oriented(script_vector(facing));
    #[rustfmt::skip]
    let rows = [
        Reads { case: "made from 30 reads 30", location: made(30.0), facing: 30.0, tolerance: CLOSE },
        Reads { case: "made from -120 reads -120", location: made(-120.0), facing: -120.0, tolerance: CLOSE },
        Reads { case: "made from 270 reads -90", location: made(270.0), facing: -90.0, tolerance: CLOSE },
        Reads { case: "made from -200 reads 160", location: made(-200.0), facing: 160.0, tolerance: CLOSE },
        Reads { case: "made from 90 reads 90", location: made(90.0), facing: 90.0, tolerance: CLOSE },
        Reads { case: "made from 0 reads 0", location: made(0.0), facing: 0.0, tolerance: CLOSE },
        Reads { case: "-x reads a quarter turn", location: oriented(Vec3::new(-1.0, 0.0, 0.0)), facing: quarter, tolerance: 0.0 },
        Reads { case: "+x reads minus a quarter turn", location: oriented(Vec3::X), facing: -quarter, tolerance: 0.0 },
        Reads { case: "-y reads 0", location: oriented(Vec3::new(0.0, -1.0, 0.0)), facing: 0.0, tolerance: 0.0 },
        Reads { case: "+y reads -180, not 180", location: oriented(Vec3::Y), facing: half, tolerance: 0.0 },
        Reads { case: "(-1, -1) reads 45", location: oriented(Vec3::new(-1.0, -1.0, 0.0)), facing: 45.0, tolerance: CLOSE },
        Reads { case: "(-1, 1) reads 135", location: oriented(Vec3::new(-1.0, 1.0, 0.0)), facing: 135.0, tolerance: CLOSE },
        Reads { case: "(1, -1) reads -45", location: oriented(Vec3::new(1.0, -1.0, 0.0)), facing: -45.0, tolerance: CLOSE },
        Reads { case: "(1, 1) reads -135", location: oriented(Vec3::new(1.0, 1.0, 0.0)), facing: -135.0, tolerance: CLOSE },
        Reads { case: "a long vector reads as its unit", location: oriented(Vec3::new(2.0, 0.0, 0.0)), facing: -quarter, tolerance: 0.0 },
        Reads { case: "a tilted vector reads by its unit", location: oriented(Vec3::new(0.0, 0.6, 0.8)), facing: half, tolerance: 1e-4 },
        Reads { case: "long and tilted, (-1, -1) on the ground", location: oriented(Vec3::new(-3.0, -3.0, 5.0)), facing: 45.0, tolerance: CLOSE },
        Reads { case: "just past the guard, read its own way", location: oriented(Vec3::new(0.0, 0.01, 0.0)), facing: half, tolerance: 0.0 },
        Reads { case: "held by the engine facing 180 reads 0", location: faced(OBJECT_INVALID, GIVEN, 180.0), facing: 0.0, tolerance: CLOSE },
        Reads { case: "held by the engine facing 270 reads -90", location: faced(OBJECT_INVALID, GIVEN, 270.0), facing: -90.0, tolerance: CLOSE },
    ];
    let mut p = places();
    for row in rows {
        let v = Places::keep(row.location);
        let first = p.cmd(GET_FACING_FROM_LOCATION, std::slice::from_ref(&v));
        let f = float(&first);
        assert!(
            (f - row.facing).abs() <= row.tolerance,
            "{}: {f}, not {}",
            row.case,
            row.facing
        );
        assert_eq!(location_of(&v), row.location, "{}: the location unchanged", row.case);
        assert_eq!(
            p.cmd(GET_FACING_FROM_LOCATION, &[v]),
            first,
            "{}: read again, the same",
            row.case
        );
    }
    assert!(half.is_sign_negative());
}

/// If a location's orientation has a squared length of 1e-6 or less, then the object shall immediately answer
/// GetFacingFromLocation with -90.00008, the reading of (1, 0, 0) its normalising makes of it. [GetFacingFromLocation
/// 0x0065B630; `Vector3::Normalized` 0x00451A30, its guard 0x00451A64; the default `CScriptLocation` 0x007ABD00]
#[test]
fn an_orientation_of_no_length_reads_minus_90() {
    let minus_90 = exe_degrees(-FRAC_PI_2);
    assert!((minus_90 + 90.0).abs() < CLOSE);
    let rows = [
        ("the empty location", Location::empty()),
        ("a zero vector", oriented(Vec3::ZERO)),
        ("a tiny +y", oriented(Vec3::new(0.0, 1e-4, 0.0))),
        ("a tiny -y", oriented(Vec3::new(0.0, -1e-4, 0.0))),
        ("a tiny z", oriented(Vec3::new(0.0, 0.0, 1e-4))),
    ];
    let mut p = places();
    for (case, l) in rows {
        let v = Places::keep(l);
        assert_eq!(p.cmd(GET_FACING_FROM_LOCATION, &[v]), [F(minus_90)], "{case}");
    }
}

/// A row of an object's place as it stands: its position and orientation vector.
struct Stands {
    case: &'static str,
    position: Vec3,
    orientation: Vec3,
}

/// When a script asks an object's location, the object shall immediately push one location holding its area, position
/// and orientation vector as stored, neither made unit nor flat, itself unchanged. [GetLocation 0x0065B2A0: 0x0065B339,
/// 0x0065B342, 0x0065B34C, 0x0065B360]
#[test]
fn get_location_copies_the_objects_area_position_and_raw_orientation() {
    #[rustfmt::skip]
    let rows = [
        Stands { case: "a tilted orientation", position: Vec3::new(1.0, 2.0, 3.0), orientation: Vec3::new(0.0, 0.6, 0.8) },
        Stands { case: "a long orientation", position: Vec3::ZERO, orientation: Vec3::new(0.0, 2.0, 0.0) },
        Stands { case: "a flat unit orientation", position: Vec3::new(1.0, 2.0, 3.0), orientation: Vec3::Y },
    ];
    for row in rows {
        let mut p = places();
        let (c, area, case) = (p.c, p.area, row.case);
        stand_at(&mut p.w, c, row.position);
        orient(&mut p.w, c, row.orientation);
        let pushed = p.cmd(GET_LOCATION, &[O(c)]);
        assert_eq!(pushed.len(), 1, "{case}");
        assert!(
            matches!(pushed[0], Value::Engine(Engine { kind: LOCATION, .. })),
            "{case}"
        );
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &pushed), [O(area)], "{case}");
        assert_eq!(
            p.cmd(GET_POSITION_FROM_LOCATION, &pushed),
            floats(row.position),
            "{case}"
        );
        assert_eq!(
            p.cmd(GET_ORIENTATION_FROM_LOCATION, &pushed),
            floats(row.orientation),
            "{case}"
        );
        assert_eq!(p.cmd(IS_LOCATION_VALID, &pushed), [I(1)], "{case}");
        assert_eq!(
            place_of(&p.w, c),
            Some((area, row.position, row.orientation)),
            "{case}: unchanged"
        );
    }
}

/// If GetObjectById finds no object (no id, an id of nothing, an area, the module, the party), then the object shall
/// immediately answer GetLocation with the default location: area OBJECT_INVALID, position and orientation zero, not
/// valid, facing -90.00008. [GetLocation 0x0065B2A0: `GetObjectById` 0x005D5BE0, the `JZ` at 0x0065B337;
/// `CScriptLocation` 0x007ABD00: 0x007ABD0C..0x007ABD15]
#[test]
fn get_location_of_no_object_is_the_default_location() {
    let (area, module, party) = {
        let p = places();
        (p.area, p.w.module(), p.w.party())
    };
    for id in [OBJECT_INVALID, MISSING, area, module, party] {
        let mut p = places();
        assert!(p.w.object(id).is_none(), "id {id}");
        let l = p.cmd(GET_LOCATION, &[O(id)]);
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &l), [O(OBJECT_INVALID)], "id {id}");
        assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &l), floats(Vec3::ZERO), "id {id}");
        assert_eq!(p.cmd(GET_ORIENTATION_FROM_LOCATION, &l), floats(Vec3::ZERO), "id {id}");
        assert_eq!(p.cmd(IS_LOCATION_VALID, &l), [I(0)], "id {id}");
        assert_eq!(
            p.cmd(GET_FACING_FROM_LOCATION, &l),
            [F(exe_degrees(-FRAC_PI_2))],
            "id {id}"
        );
    }
}

/// The orientation a row of IsLocationValid gives its location.
#[derive(Clone, Copy, Debug)]
enum Orientation {
    /// The vector, kept as it is.
    Vector(Vec3),
    /// The vector FromAngle makes of an engine facing.
    FromAngle(f32),
    /// The engine facing alone, no vector kept.
    Facing(f32),
    /// The default location's, with the area set.
    Empty,
}

/// A row of IsLocationValid: the location's area, position and orientation, and the answer.
struct Valid {
    case: &'static str,
    area: Who,
    position: Vec3,
    orientation: Orientation,
    valid: i32,
}

/// When a script asks whether a location is valid, the object shall immediately answer 1 if its area id names an area
/// and its position is off the origin or its orientation has a magnitude, else 0. [IsLocationValid 0x0065AE20:
/// GetAreaById at 0x0065AE71, 0x0065AE7A; the FCOMs 0x0065AEBF..0x0065AEDE; Magnitude 0x00451990 at 0x0065AEF8]
#[test]
fn a_location_is_valid_in_an_area_off_the_origin_or_with_an_orientation() {
    use Orientation::{Empty, Facing, FromAngle, Vector};
    let (off, o) = (Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO);
    #[rustfmt::skip]
    let rows = [
        Valid { case: "an area off the origin, no orientation", area: Who::Area, position: off, orientation: Vector(o), valid: 1 },
        Valid { case: "an area off the origin, an orientation", area: Who::Area, position: off, orientation: Vector(Vec3::Y), valid: 1 },
        Valid { case: "an area off the origin, held by a facing", area: Who::Area, position: GIVEN, orientation: Facing(0.0), valid: 1 },
        Valid { case: "OBJECT_INVALID", area: Who::Invalid, position: off, orientation: Vector(Vec3::Y), valid: 0 },
        Valid { case: "a creature's id", area: Who::C, position: off, orientation: Vector(Vec3::Y), valid: 0 },
        Valid { case: "a placeable's id", area: Who::Placeable, position: off, orientation: Vector(Vec3::Y), valid: 0 },
        Valid { case: "an id of nothing", area: Who::Missing, position: off, orientation: Vector(Vec3::Y), valid: 0 },
        Valid { case: "the origin with a zero orientation", area: Who::Area, position: o, orientation: Vector(o), valid: 0 },
        Valid { case: "the default location in an area", area: Who::Area, position: o, orientation: Empty, valid: 0 },
        Valid { case: "the origin held by the facing 0", area: Who::Area, position: o, orientation: Facing(0.0), valid: 1 },
        Valid { case: "the origin held by the facing 90", area: Who::Area, position: o, orientation: Facing(90.0), valid: 1 },
        Valid { case: "the origin held by the facing -180", area: Who::Area, position: o, orientation: Facing(-180.0), valid: 1 },
        Valid { case: "the origin with the vector of 0", area: Who::Area, position: o, orientation: FromAngle(0.0), valid: 1 },
        Valid { case: "the origin with the vector of 90", area: Who::Area, position: o, orientation: FromAngle(90.0), valid: 1 },
        Valid { case: "the origin with the vector of -180", area: Who::Area, position: o, orientation: FromAngle(-180.0), valid: 1 },
        Valid { case: "the origin facing straight up", area: Who::Area, position: o, orientation: Vector(Vec3::Z), valid: 1 },
        Valid { case: "x alone off zero", area: Who::Area, position: Vec3::X, orientation: Vector(o), valid: 1 },
        Valid { case: "y alone off zero", area: Who::Area, position: Vec3::Y, orientation: Vector(o), valid: 1 },
        Valid { case: "z alone off zero", area: Who::Area, position: Vec3::Z, orientation: Vector(o), valid: 1 },
        Valid { case: "negative zeros are the origin", area: Who::Area, position: -o, orientation: Vector(Vec3::new(-0.0, 0.0, -0.0)), valid: 0 },
        Valid { case: "squares that underflow have no magnitude", area: Who::Area, position: o, orientation: Vector(Vec3::new(1e-30, 0.0, 1e-30)), valid: 0 },
        Valid { case: "a little longer has a length", area: Who::Area, position: o, orientation: Vector(Vec3::new(1e-10, 0.0, 0.0)), valid: 1 },
    ];
    for row in rows {
        let mut p = places();
        let area = p.id(row.area);
        let l = match row.orientation {
            Vector(v) => faced(area, row.position, 0.0).with_vector(v),
            FromAngle(facing) => faced(area, row.position, 0.0).with_vector(Vec3::from_angle(facing)),
            Facing(facing) => faced(area, row.position, facing),
            Empty => Location {
                area,
                position: row.position,
                ..Location::empty()
            },
        };
        let v = Places::keep(l);
        assert_eq!(p.cmd(IS_LOCATION_VALID, &[v]), [I(row.valid)], "{}", row.case);
    }
}

/// A row of the script's SetLocation: the location's area and orientation vector, and the area the object ends in.
struct SetTo {
    case: &'static str,
    area: Who,
    orientation: Vec3,
    ends_in: Who,
}

/// When a script sets an object's location, the object shall immediately take its position and orientation vector as
/// stored, in the location's area where that names an area, else in its own. [SetLocation 0x0065B3B0: 0x0065B419,
/// GetAreaById at 0x0065B428, 0x0065B42F, mode 0 at 0x0065B446, 0x0065B47E, SetOrientation 0x0065B4A3 (0x00694CE0)]
#[test]
fn set_location_places_the_object_at_the_locations_position_and_orientation() {
    let at = Vec3::new(1.0, 2.0, 3.0);
    #[rustfmt::skip]
    let rows = [
        SetTo { case: "within its area", area: Who::Area, orientation: Vec3::X, ends_in: Who::Area },
        SetTo { case: "into another area", area: Who::There, orientation: Vec3::new(-1.0, 0.0, 0.0), ends_in: Who::There },
        SetTo { case: "an area OBJECT_INVALID keeps its own", area: Who::Invalid, orientation: Vec3::new(0.0, -1.0, 0.0), ends_in: Who::Area },
        SetTo { case: "a creature's id keeps its own", area: Who::L0, orientation: Vec3::new(0.0, -1.0, 0.0), ends_in: Who::Area },
        SetTo { case: "a vector neither unit nor flat", area: Who::Area, orientation: Vec3::new(0.0, 2.0, 0.5), ends_in: Who::Area },
        SetTo { case: "a tilted unit vector, the tilt kept", area: Who::Area, orientation: Vec3::new(0.0, 0.6, 0.8), ends_in: Who::Area },
        SetTo { case: "the default location's zero vector", area: Who::Area, orientation: Vec3::ZERO, ends_in: Who::Area },
    ];
    for row in rows {
        let mut p = places();
        let c = p.c;
        let l = Places::keep(faced(p.id(row.area), at, 0.0).with_vector(row.orientation));
        assert_eq!(p.cmd(SET_LOCATION, &[O(c), l]), [], "{}: nothing pushed", row.case);
        assert_eq!(
            place_of(&p.w, c),
            Some((p.id(row.ends_in), at, row.orientation)),
            "{}",
            row.case
        );
    }
    // A location GetLocation made carries the object's vector to another, tilt and all.
    let mut p = places();
    let (c, mover) = (p.c, p.l[0]);
    orient(&mut p.w, c, Vec3::new(0.0, 0.6, 0.8));
    let here = p.cmd(GET_LOCATION, &[O(c)]).remove(0);
    p.cmd(SET_LOCATION, &[O(mover), here]);
    assert!(
        near(orientation_of(&p.w, mover), Vec3::new(0.0, 0.6, 0.8)),
        "GetLocation's vector goes with it"
    );
    // A location held by its engine facing turns the object to that facing.
    let l = Places::keep(faced(c, GIVEN, 90.0));
    p.cmd(SET_LOCATION, &[O(mover), l]);
    assert_eq!(
        (area_of(&p.w, mover), position_of(&p.w, mover)),
        (p.area, GIVEN),
        "held by a facing"
    );
    assert!(
        (facing_of(&p.w, mover) - 90.0).abs() < CLOSE,
        "{}",
        facing_of(&p.w, mover)
    );
}

/// If GetObjectById finds no object for the id (the module, an area, an id of nothing), then the object shall
/// immediately answer SetLocation by changing nothing and pushing nothing. [SetLocation 0x0065B3B0: GetObjectById
/// 0x005D5BE0 at 0x0065B403, the `JZ` at 0x0065B40C]
#[test]
fn set_location_of_what_get_object_by_id_does_not_find_changes_nothing() {
    for who in [Who::Module, Who::Area, Who::Missing] {
        let mut p = places();
        let id = p.id(who);
        let before = place_of(&p.w, id);
        let l = Places::keep(faced(p.there, GIVEN, 0.0).with_vector(Vec3::Y));
        assert_eq!(p.cmd(SET_LOCATION, &[O(id), l]), [], "{who:?}");
        assert_eq!(place_of(&p.w, id), before, "{who:?}");
    }
}

/// When a script's SetLocation moves an object within its area, the object shall never start, end or remove a command:
/// a queued command stays queued and none is current. [SetLocation 0x0065B3B0..0x0065B4C6, the class's SetLocation not
/// called within the area (`JZ` at 0x0065B41F)]
#[test]
fn set_location_leaves_the_command_queue_as_it_was() {
    let mut p = places();
    let c = p.c;
    let wait = p.cmd(COMMAND_WAIT, &[F(1.0)]).remove(0);
    p.cmd(ADD_COMMAND, &[O(c), wait, I(0), I(0), I(0)]);
    let l = Places::keep(faced(p.area, GIVEN, 0.0).with_vector(Vec3::Y));
    p.cmd(SET_LOCATION, &[O(c), l]);
    assert_eq!(p.cmd(GET_COMMAND_QUEUE_SIZE, &[O(c)]), [I(1)]);
    let queued = p.cmd(GET_COMMAND_BY_INDEX, &[O(c), I(0)]);
    assert_eq!(p.cmd(GET_COMMAND_TYPE, &queued), [I(WAIT)]);
    let current = p.cmd(GET_CURRENT_COMMAND, &[O(c)]);
    assert_eq!(p.cmd(GET_COMMAND_TYPE, &current), [I(0)], "none current");
}

/// A row of `CCObject::SetLocation`'s ENTER and EXIT: who moves, whether in an area first, where to and by which mode,
/// and the EXIT and ENTER queued.
struct Told {
    case: &'static str,
    mover: Mover,
    in_area: bool,
    to: To,
    mode: i32,
    exit: bool,
    enter: bool,
}

/// When an object is set into an area or out of one, the object shall immediately queue EXIT to the area left by the
/// controlled creature taken out of it, then ENTER to the one it is added to with mode 0. [`CCObject::SetLocation`
/// 0x00696F90: 0x00696FAB, 0x00696FB0, 0x00696FC3; `CCArea::RemoveObject` 0x0068B050, 0x0068B115; mode != 1 at
/// 0x00696FE6..0x00696FF3, ENTER at 0x0068C05C; `CCObject::RemoveFromArea` 0x00697060, 0x0069706D]
#[test]
fn setting_the_controlled_creature_in_or_out_of_an_area_queues_exit_and_enter() {
    let (move_, readd) = (SET_LOCATION_MODE_MOVE, SET_LOCATION_MODE_READD);
    #[rustfmt::skip]
    let rows = [
        Told { case: "into another area", mover: Mover::Hero, in_area: true, to: To::There, mode: move_, exit: true, enter: true },
        Told { case: "into its own area", mover: Mover::Hero, in_area: true, to: To::Here, mode: move_, exit: false, enter: false },
        Told { case: "back into its own area by mode 1", mover: Mover::Hero, in_area: true, to: To::Here, mode: readd, exit: true, enter: false },
        Told { case: "into no area", mover: Mover::Hero, in_area: true, to: To::Nowhere, mode: move_, exit: true, enter: false },
        Told { case: "from no area into none", mover: Mover::Hero, in_area: false, to: To::Nowhere, mode: move_, exit: false, enter: false },
        Told { case: "another creature out of its area", mover: Mover::Creature, in_area: true, to: To::Nowhere, mode: move_, exit: false, enter: false },
        Told { case: "a placeable into another area", mover: Mover::Placeable, in_area: true, to: To::There, mode: move_, exit: false, enter: false },
    ];
    for row in rows {
        let (mut w, hero, here, there) = controlled_in_area();
        let o = mover(&mut w, row.mover, hero, here);
        if !row.in_area {
            leave(&mut w, o);
        }
        // What the set-up queued is not the call's.
        due(&mut w);
        let to = to_area(row.to, here, there);
        class_set_location(&mut w, o, to, GIVEN, row.mode);
        let told: Vec<(u32, i32)> = waiting(&w)
            .into_iter()
            .filter(|(_, k)| matches!(*k, ENTER | EXIT))
            .collect();
        let exit = row.exit.then_some((here, EXIT));
        let enter = row.enter.then_some((to, ENTER));
        let want: Vec<(u32, i32)> = exit.into_iter().chain(enter).collect();
        assert_eq!(told, want, "{}: EXIT then ENTER", row.case);
    }
}

/// When the controlled creature leaves an area for another, the EXIT and the ENTER the areas are queued shall each name
/// the creature as the event's creator and no target: a script's GetEventTarget answers OBJECT_INVALID in an area's
/// ENTER and EXIT. [`CCArea::RemoveObject` 0x0068B050 and `CCArea::AddObject` 0x0068BF90 write the event's type and
/// creator alone before `AddEventDeltaTime(0, 0, creature, area, 10, event)`; `CScriptEvent::CScriptEvent` leaves the
/// target -1; `CCArea::EventHandler` 0x0067F180 runs the script with the event as it came]
#[test]
fn an_areas_enter_and_exit_name_the_creature_as_creator_and_no_target() {
    let (mut w, hero, here, there) = controlled_in_area();
    due(&mut w);
    class_set_location(&mut w, hero, there, GIVEN, SET_LOCATION_MODE_MOVE);
    let told: Vec<(u32, i32, u32, u32)> = due_with_targets(&mut w)
        .into_iter()
        .filter(|(_, k, ..)| matches!(*k, ENTER | EXIT))
        .collect();
    let none = crate::scripting::value::OBJECT_INVALID;
    assert_eq!(told, [(here, EXIT, hero, none), (there, ENTER, hero, none)]);
}

/// Where a row expects its object in its area's list against a creature `later` of the area.
#[derive(Clone, Copy, Debug)]
enum Listed {
    Before,
    After,
    Unasked,
}

/// A row of `CCObject::SetLocation`'s place: who moves, taken out first or not, where to by which mode, where it ends,
/// whether at the place given, and its place in its area's list against `later`.
struct Lands {
    case: &'static str,
    mover: Mover,
    out_first: bool,
    to: To,
    mode: i32,
    ends_in: To,
    placed: bool,
    listed: Listed,
}

/// When `CCObject::SetLocation` sets an object, the object shall immediately be in the area given at the place given
/// (none given: in none, its place kept), at its area's list's end if it was taken out. [`CCObject::SetLocation`
/// 0x00696F90: 0x00696FD4, 0x00696FC5, 0x00696FE8; `RemoveFromArea` 0x00697060: 0x00697079; `AddToObjectLists`
/// 0x00682450]
#[test]
fn set_location_puts_the_object_in_the_area_at_the_place() {
    let (move_, readd) = (SET_LOCATION_MODE_MOVE, SET_LOCATION_MODE_READD);
    #[rustfmt::skip]
    let rows = [
        Lands { case: "into another area", mover: Mover::Hero, out_first: false, to: To::There, mode: move_, ends_in: To::There, placed: true, listed: Listed::Unasked },
        Lands { case: "into its own area", mover: Mover::Hero, out_first: false, to: To::Here, mode: move_, ends_in: To::Here, placed: true, listed: Listed::Before },
        Lands { case: "by mode 1", mover: Mover::Hero, out_first: false, to: To::Here, mode: readd, ends_in: To::Here, placed: true, listed: Listed::After },
        Lands { case: "into no area", mover: Mover::Hero, out_first: false, to: To::Nowhere, mode: move_, ends_in: To::Nowhere, placed: false, listed: Listed::Unasked },
        Lands { case: "a placeable into none", mover: Mover::Placeable, out_first: false, to: To::Nowhere, mode: move_, ends_in: To::Nowhere, placed: false, listed: Listed::Unasked },
        Lands { case: "back after one joined", mover: Mover::Creature, out_first: true, to: To::Here, mode: move_, ends_in: To::Here, placed: true, listed: Listed::After },
    ];
    for row in rows {
        let (mut w, hero, here, there) = controlled_in_area();
        let o = mover(&mut w, row.mover, hero, here);
        if row.out_first {
            class_set_location(&mut w, o, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
        }
        let later = object(&mut w, here, ObjectType::Creature, "later", Vec3::ZERO);
        let before = position_of(&w, o);
        class_set_location(&mut w, o, to_area(row.to, here, there), GIVEN, row.mode);
        assert_eq!(area_of(&w, o), to_area(row.ends_in, here, there), "{}", row.case);
        assert_eq!(
            position_of(&w, o),
            if row.placed { GIVEN } else { before },
            "{}",
            row.case
        );
        let list = mobiles(&w, here);
        let at = |id: u32| list.iter().position(|&x| x == id);
        match row.listed {
            Listed::Before => assert!(at(o) < at(later), "{}", row.case),
            Listed::After => assert!(at(o) > at(later), "{}", row.case),
            Listed::Unasked => {}
        }
    }
}

/// When an active, visible object is set into another area, the object shall immediately be in that area's scene; a
/// hidden one shall not. [`CCObject::SetLocation` 0x00696F90: slot 0x6C at 0x0069700F, +0x1AC at 0x00697015, slot
/// 0x104 at 0x0069702F]
#[test]
fn an_active_visible_object_set_into_an_area_is_in_its_scene() {
    for (case, visible) in [("visible", true), ("hidden", false)] {
        let mut p = places();
        let (c, there) = (p.c, p.there);
        show(&mut p.w, c, visible);
        active_byte(&mut p.w, c, true);
        class_set_location(&mut p.w, c, there, Vec3::new(1.0, 1.0, 0.0), SET_LOCATION_MODE_MOVE);
        assert_eq!(in_area_scene(&p.w, there, c), visible, "{case}");
    }
}

/// A row of a failed pop: the command, its argument count and the cells pushed, the last on top.
struct Pops {
    case: &'static str,
    command: u16,
    args: u8,
    cells: Vec<Value>,
}

/// If a script command's argument cell is of another type or missing, then the object shall immediately fail the
/// script and push nothing, for GetFacing, SetFacing, GetPosition and GetAreaFromLocation. [GetFacing 0x00655090:
/// 0x006550AE, 0x006550DB; SetFacing 0x006551D0: 0x006551E4, 0x00655203, 0x00655225; GetPosition 0x00655400:
/// 0x0065542C; GetAreaFromLocation 0x00650F90: 0x00650FAE, 0x00A2F665, 0x00A2F67F; `RunLoadedScript` 0x00A31DFA]
#[test]
fn a_failed_pop_fails_the_command_and_pushes_nothing() {
    use crate::scripting::commands::names::{GET_FACING, SET_FACING};
    let mut p = places();
    let c = p.c;
    let wait = p.cmd(COMMAND_WAIT, &[F(1.0)]).remove(0);
    let area = GET_AREA_FROM_LOCATION;
    #[rustfmt::skip]
    let rows = [
        Pops { case: "GetFacing, an int on top", command: GET_FACING, args: 2, cells: vec![O(c), I(1)] },
        Pops { case: "GetFacing, a float under", command: GET_FACING, args: 2, cells: vec![F(1.0), O(c)] },
        Pops { case: "GetFacing, an object for the int", command: GET_FACING, args: 2, cells: vec![O(c), O(c)] },
        Pops { case: "GetFacing, an empty stack", command: GET_FACING, args: 2, cells: vec![] },
        Pops { case: "SetFacing, an int for the object", command: SET_FACING, args: 3, cells: vec![I(1), F(0.0), I(1)] },
        Pops { case: "SetFacing, an object for the float", command: SET_FACING, args: 3, cells: vec![I(1), O(c), O(c)] },
        Pops { case: "SetFacing, a float for the int", command: SET_FACING, args: 3, cells: vec![F(1.0), F(0.0), O(c)] },
        Pops { case: "SetFacing, an empty stack", command: SET_FACING, args: 3, cells: vec![] },
        Pops { case: "GetPosition, an int on top", command: GET_POSITION, args: 1, cells: vec![O(c), I(1)] },
        Pops { case: "GetPosition, a float on top", command: GET_POSITION, args: 1, cells: vec![O(c), F(1.0)] },
        Pops { case: "GetPosition, an empty stack", command: GET_POSITION, args: 1, cells: vec![] },
        Pops { case: "GetAreaFromLocation, an object", command: area, args: 1, cells: vec![I(9), O(c)] },
        Pops { case: "GetAreaFromLocation, a command", command: area, args: 1, cells: vec![I(9), wait] },
        Pops { case: "GetAreaFromLocation, an int", command: area, args: 1, cells: vec![I(9), I(1)] },
        Pops { case: "GetAreaFromLocation, an empty stack", command: area, args: 1, cells: vec![] },
    ];
    for row in rows {
        let (ok, stack) = run(&mut p.w, c, row.command, row.args, &row.cells);
        assert!(!ok, "{}", row.case);
        assert!(stack.is_empty(), "{}: nothing pushed: {stack:?}", row.case);
    }
    // The order: GetFacing's int under the object, GetPosition's object on top, the cell under it untouched.
    orient(&mut p.w, c, Vec3::new(-1.0, 1.0, 0.0));
    stand_at(&mut p.w, c, Vec3::new(1.0, 2.0, 3.0));
    let (ok, stack) = run(&mut p.w, c, GET_FACING, 2, &[I(1), O(c)]);
    assert!(ok && (float(&stack) - bearing(0.75)).abs() < 1e-4, "{stack:?}");
    let (ok, stack) = run(&mut p.w, c, GET_POSITION, 1, &[I(9), O(c)]);
    assert!(ok, "{stack:?}");
    assert_eq!(stack, [I(9), F(1.0), F(2.0), F(3.0)]);
}

/// A row of GetPosition: who is asked, the position it stands at, and the answer.
struct Asked {
    case: &'static str,
    who: Who,
    stands: Vec3,
    answer: Vec3,
}

/// When a script asks an object's position, the object shall immediately push a `CCObject`'s stored position as a
/// vector, and (0, 0, 0) for an area, the module, the party or an id of nothing. [GetPosition 0x00655400: zeros at
/// 0x00655409, GetGameObjectById at 0x0065544C, the slot +0x18 cast at 0x00655455, +0x120 at 0x00655477]
#[test]
fn get_position_answers_an_objects_position_or_zero() {
    let (stored, o) = (Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO);
    let (creature_at, placeable_at) = (Vec3::new(1.5, -2.0, 3.25), Vec3::new(-7.0, 8.0, -0.5));
    #[rustfmt::skip]
    let rows = [
        Asked { case: "a creature", who: Who::C, stands: creature_at, answer: creature_at },
        Asked { case: "a placeable", who: Who::Placeable, stands: placeable_at, answer: placeable_at },
        Asked { case: "an area", who: Who::Area, stands: stored, answer: o },
        Asked { case: "the module", who: Who::Module, stands: stored, answer: o },
        Asked { case: "the party", who: Who::Party, stands: stored, answer: o },
        Asked { case: "an id of nothing", who: Who::Missing, stands: stored, answer: o },
        Asked { case: "OBJECT_INVALID", who: Who::Invalid, stands: stored, answer: o },
    ];
    for row in rows {
        let mut p = places();
        let id = p.id(row.who);
        if exists(&p.w, id) {
            stand_at(&mut p.w, id, row.stands);
        }
        assert_eq!(p.cmd(GET_POSITION, &[O(id)]), floats(row.answer), "{}", row.case);
    }
}
