//! The command chain's requirements of places and event structures, the script commands the chain's files hold beside the
//! commands: a location (Location, GetLocation, SetLocation, IsLocationValid and the location readers), a facing
//! (GetFacing, SetFacing, GetFacingFromLocation, GetPosition), what setting an object into or out of an area does
//! (`CCObject::SetLocation`, `CCCreature::SetLocation`, `CCCreature::RemoveFromArea`), an event's locations, resources
//! and script, and the event listeners (RegisterEventListener, UnregisterEventListener, EnableEvent).

use super::*;
use crate::game::combat::tests::call;
use crate::game::commands::LOCATION;
use crate::game::commands::script_commands::{
    SET_LOCATION_MODE_MOVE, SET_LOCATION_MODE_READD, remove_from_area, set_location,
};
use crate::game::effects::{Arguments, EffectData, TYPE_VISUAL_EFFECT, Visual};
use crate::math::Vec2;
use crate::math::angle::DEGREES_PER_RADIAN;
use crate::scripting::commands::names::{
    DELAY_EVENT, ENABLEV_EVENT, GET_AREA_FROM_LOCATION, GET_EVENT_LOCATION, GET_EVENT_RESOURCE, GET_FACING,
    GET_FACING_FROM_LOCATION, GET_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_POSITION, GET_POSITION_FROM_LOCATION,
    GET_TEAM, IS_LOCATION_VALID, LOCATION as LOCATION_COMMAND, REGISTER_EVENT_LISTENER, SET_EVENT_LOCATION,
    SET_EVENT_RESOURCE, SET_EVENT_SCRIPT, SET_FACING, SET_LOCATION, UNREGISTER_EVENT_LISTENER,
};
use crate::scripting::events::{LISTENER, SPAWN, event_script, gated};
use crate::scripting::value::Engine;
use crate::world::area_objects::{ENTER, EXIT, SPAWNED};
use crate::world::state::engine_structures::EngineData;
use std::f32::consts::{FRAC_PI_2, PI};

/// Fixture: an id no object has.
const MISSING: u32 = 0x0012_3456;
/// Fixture: an event type a script raises (the scripts' own begin at 1000).
const SCRIPT_EVENT: i32 = 1001;
/// Fixture: an event type an object listens to.
const HEARD: i32 = 14;
/// Fixture: the visual effects row the test's effects show.
const ROW: i32 = 77;
/// Fixture: the equipment slot the test's item is worn in.
const SLOT: i32 = 3;
/// Fixture: the effects' duration type, a permanent one.
const PERMANENT: i32 = 3;
/// Fixture: a team id.
const TEAM: i32 = 7;
/// Fixture: the place a test's move puts its object.
const GIVEN: Vec3 = Vec3::new(1.0, 2.0, 0.0);

/// The objects of a test of places: a creature `c` in `area`, a second area `there`, a placeable, a world map and a pin
/// in `area`, three creatures `l` that listen, and a party object.
struct Places {
    w: World,
    c: u32,
    area: u32,
    there: u32,
    placeable: u32,
    map: u32,
    pin: u32,
    l: [u32; 3],
    party_object: u32,
}

/// Who a case row names, made an id by [`Places::id`].
#[derive(Clone, Copy, Debug)]
enum Who {
    C,
    Area,
    There,
    Module,
    Party,
    PartyObject,
    Placeable,
    Map,
    Pin,
    L0,
    L1,
    L2,
    Missing,
    Invalid,
}

fn places() -> Places {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "pin", "pin", area, Vec3::ZERO);
    let l = [0, 1, 2].map(|i| w.add(ObjectType::Creature, &format!("l{i}"), "l", area, Vec3::ZERO));
    let party_object = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    Places {
        w,
        c,
        area,
        there,
        placeable,
        map,
        pin,
        l,
        party_object,
    }
}

impl Places {
    fn id(&self, who: Who) -> u32 {
        match who {
            Who::C => self.c,
            Who::Area => self.area,
            Who::There => self.there,
            Who::Module => self.w.module(),
            Who::Party => self.w.party(),
            Who::PartyObject => self.party_object,
            Who::Placeable => self.placeable,
            Who::Map => self.map,
            Who::Pin => self.pin,
            Who::L0 => self.l[0],
            Who::L1 => self.l[1],
            Who::L2 => self.l[2],
            Who::Missing => MISSING,
            Who::Invalid => OBJECT_INVALID,
        }
    }

    /// One script command run by `c`: what it left on the stack.
    fn cmd(&mut self, command: u16, args: &[Value]) -> Vec<Value> {
        call(&mut self.w, self.c, command, args)
    }

    /// A location kept for a script.
    fn keep(&mut self, l: Location) -> Value {
        Functions::new(&mut self.w).keep_location(l)
    }
}

/// The location a script value holds.
fn location_of(w: &World, v: &Value) -> Location {
    match v {
        Value::Engine(Engine { kind: LOCATION, id }) => match w.engine(*id) {
            Some(EngineData::Location(l)) => *l,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The event a script value holds.
fn event_of(w: &World, v: &Value) -> EventData {
    match v {
        Value::Engine(Engine { id, .. }) => match w.engine(*id) {
            Some(EngineData::Event(e)) => e.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// A script that pushes `cells` (the last pushed on top) and calls `command` with `args` arguments, run by `caller`:
/// whether it ran without an error, and the stack it left.
fn run(w: &mut World, caller: u32, command: u16, args: u8, cells: &[Value]) -> (bool, Vec<Value>) {
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("places", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let ok = machine.run(&script, &mut Functions::new(w)).is_ok();
    (ok, machine.stack().to_vec())
}

/// `Location(area, position, facing)` run by a script for `caller`: the stack it leaves.
fn location_command(w: &mut World, caller: u32, area: u32, position: Vec3, facing: f32) -> Vec<Value> {
    let cells = [F(facing), F(position.x), F(position.y), F(position.z), O(area)];
    let (ok, stack) = run(w, caller, LOCATION_COMMAND, 3, &cells);
    assert!(ok, "{stack:?}");
    stack
}

/// The degrees `Vector3::ToAngle` (0x004EE570) gives for an arctangent of `radians`: the float times the exe's degrees
/// per radian (the double at 0x00AF0E50), rounded to a float; a quarter turn is 90.00008.
fn exe_degrees(radians: f32) -> f32 {
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// The degrees ToAngle gives for an arctangent of `turns_of_pi` times pi.
fn bearing(turns_of_pi: f64) -> f32 {
    exe_degrees((turns_of_pi * std::f64::consts::PI) as f32)
}

/// The orientation the script command Location makes from a script facing (`FromAngle` with its y negated, 0x0065ADBA).
fn script_vector(facing: f32) -> Vec3 {
    let v = Vec3::from_angle(facing);
    Vec3::new(v.x, -v.y, v.z)
}

/// A location in no area at the origin whose orientation vector is `v`, kept as it is.
fn oriented(v: Vec3) -> Location {
    Location {
        area: OBJECT_INVALID,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: Some(v),
    }
}

/// A location in `area` at `position` held by its engine facing alone.
fn faced(area: u32, position: Vec3, facing: f32) -> Location {
    Location {
        area,
        position,
        facing,
        orientation: None,
    }
}

/// The one float a script command pushed.
fn float(stack: &[Value]) -> f32 {
    match stack {
        [F(f)] => *f,
        other => panic!("{other:?}"),
    }
}

/// `(x, y, z)` as a script command pushes a vector.
fn floats(v: Vec3) -> Vec<Value> {
    vec![F(v.x), F(v.y), F(v.z)]
}

fn near3(a: Vec3, b: Vec3, tolerance: f32) -> bool {
    (a.x - b.x).abs() <= tolerance && (a.y - b.y).abs() <= tolerance && (a.z - b.z).abs() <= tolerance
}

// ---------------------------------------------------------------------------------------------------------------------
// A location: made, read, valid.

/// When a script makes a location, the script command Location shall immediately pop the area, the position and the
/// facing and push one location holding that area, unchecked, and that position as given. [Location 0x0065ACE0:
/// 0x0065AD23, 0x0065AD4F, 0x0065AD63, 0x0065AD91, 0x0065AD9A, 0x0065ADD9]
#[test]
fn location_holds_the_area_and_the_position_given() {
    // (case, area, position)
    let cases = [
        ("an area", Who::Area, Vec3::new(1.0, 2.0, 3.0)),
        ("no area", Who::Invalid, Vec3::new(-4.5, 1e6, 0.125)),
        ("a creature's id", Who::C, Vec3::ZERO),
        ("an id of nothing", Who::Missing, Vec3::new(0.0, 0.0, -1.0)),
    ];
    for (case, area, position) in cases {
        let mut p = places();
        let (c, area) = (p.c, p.id(area));
        let stack = location_command(&mut p.w, c, area, position, 30.0);
        assert_eq!(
            stack.len(),
            1,
            "{case}: one location, the stack holding nothing else: {stack:?}"
        );
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &stack), [O(area)], "{case}");
        assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &stack), floats(position), "{case}");
    }
}

/// When a script makes a location, the script command Location shall immediately give it the orientation FromAngle of
/// the facing with its y negated, bit for bit. [GetOrientationFromLocation and SetLocation read it back;
/// Location 0x0065ACE0: 0x0065ADBA, 0x0065ADCF; `Vector3::FromAngle` 0x004EAE30; SetLocation 0x0065B3B0, 0x0065B4A3]
#[test]
fn location_orients_by_the_facing_with_y_negated() {
    // (case, script facing)
    let cases = [
        ("south", 0.0),
        ("west", 90.0),
        ("a negative facing", -45.0),
        ("past a half turn", 270.0),
        ("many turns, unwrapped", 1000.0),
    ];
    for (case, facing) in cases {
        let mut p = places();
        let (c, area) = (p.c, p.area);
        let want = script_vector(facing);
        let l = location_command(&mut p.w, c, area, Vec3::ZERO, facing);
        assert_eq!(p.cmd(GET_ORIENTATION_FROM_LOCATION, &l), floats(want), "{case}");
        p.cmd(SET_LOCATION, &[O(c), l[0].clone()]);
        assert_eq!(
            p.w.get(c).unwrap().orientation,
            want,
            "{case}: SetLocation stores it raw"
        );
    }
    let south = script_vector(0.0);
    assert!(
        south.y == -1.0 && south.x == 0.0 && south.x.is_sign_negative(),
        "{south:?}: (-0, -1, 0)"
    );
}

/// When a script asks a location's area, GetAreaFromLocation shall immediately push the area id the location holds, as
/// stored, whatever object it names. [GetAreaFromLocation 0x00650F90: 0x00650FBA]
#[test]
fn get_area_from_location_answers_the_area_as_stored() {
    // (case, the location's area)
    let cases = [
        ("an area", Who::Area),
        ("a creature's id", Who::C),
        ("no area", Who::Invalid),
        ("an id of nothing", Who::Missing),
    ];
    for (case, area) in cases {
        let mut p = places();
        let area = p.id(area);
        let l = p.keep(faced(area, Vec3::new(1.0, 2.0, 3.0), 45.0));
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &[l]), [O(area)], "{case}");
    }
}

/// When a script asks a location's position, GetPositionFromLocation shall immediately push the position the location
/// holds as stored, whatever its area and orientation. [GetPositionFromLocation 0x0065B4D0: 0x0065B516..0x0065B52E,
/// 0x0065B53F]
#[test]
fn get_position_from_location_answers_the_position_as_stored() {
    let at = Vec3::new(-1.25, 7.5, 0.125);
    // (case, the location's area, its engine facing, its orientation vector)
    let cases = [
        ("in an area, by its facing", Who::Area, 0.0, None),
        ("in no area", Who::Invalid, 0.0, None),
        ("in a creature's id", Who::C, 0.0, None),
        ("another facing", Who::Area, 135.0, None),
        ("a tilted vector", Who::Area, 0.0, Some(Vec3::new(0.0, 0.6, 0.8))),
    ];
    for (case, area, facing, orientation) in cases {
        let mut p = places();
        let l = Location {
            orientation,
            ..faced(p.id(area), at, facing)
        };
        let v = p.keep(l);
        assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &[v]), floats(at), "{case}");
    }
}

/// When a script asks a location's facing, GetFacingFromLocation shall immediately push one float, ToAngle of the
/// orientation made unit in 3-D with its y negated (the script facing, -180 to 180), the location unchanged.
/// [GetFacingFromLocation 0x0065B630: 0x0065B68C, 0x0065B6B0; `Vector3::Normalized` 0x00451A30; ToAngle 0x004EE570]
#[test]
fn get_facing_from_location_reads_the_script_facing_of_the_orientation() {
    let quarter = exe_degrees(FRAC_PI_2);
    /// Within a thousandth of a degree, for a facing not exactly reached.
    const CLOSE: f32 = 1e-3;
    // (case, location, facing read, tolerance)
    let cases = [
        ("made from 30 reads 30", oriented(script_vector(30.0)), 30.0, CLOSE),
        (
            "made from -120 reads -120",
            oriented(script_vector(-120.0)),
            -120.0,
            CLOSE,
        ),
        ("made from 270 reads -90", oriented(script_vector(270.0)), -90.0, CLOSE),
        (
            "made from -200 reads 160",
            oriented(script_vector(-200.0)),
            160.0,
            CLOSE,
        ),
        ("made from 90 reads 90", oriented(script_vector(90.0)), 90.0, CLOSE),
        ("made from 0 reads 0", oriented(script_vector(0.0)), 0.0, CLOSE),
        (
            "-x reads a quarter turn",
            oriented(Vec3::new(-1.0, 0.0, 0.0)),
            quarter,
            0.0,
        ),
        (
            "+x reads minus a quarter turn",
            oriented(Vec3::new(1.0, 0.0, 0.0)),
            -quarter,
            0.0,
        ),
        ("-y reads 0", oriented(Vec3::new(0.0, -1.0, 0.0)), 0.0, 0.0),
        (
            "+y reads -180, not 180",
            oriented(Vec3::new(0.0, 1.0, 0.0)),
            exe_degrees(-PI),
            0.0,
        ),
        ("(-1, -1) reads 45", oriented(Vec3::new(-1.0, -1.0, 0.0)), 45.0, CLOSE),
        ("(-1, 1) reads 135", oriented(Vec3::new(-1.0, 1.0, 0.0)), 135.0, CLOSE),
        ("(1, -1) reads -45", oriented(Vec3::new(1.0, -1.0, 0.0)), -45.0, CLOSE),
        ("(1, 1) reads -135", oriented(Vec3::new(1.0, 1.0, 0.0)), -135.0, CLOSE),
        (
            "a long vector reads as its unit",
            oriented(Vec3::new(2.0, 0.0, 0.0)),
            -quarter,
            0.0,
        ),
        (
            "a tilted vector reads by its unit",
            oriented(Vec3::new(0.0, 0.6, 0.8)),
            exe_degrees(-PI),
            1e-4,
        ),
        (
            "long and tilted, (-1, -1) on the ground",
            oriented(Vec3::new(-3.0, -3.0, 5.0)),
            45.0,
            CLOSE,
        ),
        (
            "just past the guard, read its own way",
            oriented(Vec3::new(0.0, 0.01, 0.0)),
            exe_degrees(-PI),
            0.0,
        ),
        (
            "held by the engine facing 180 reads 0",
            faced(OBJECT_INVALID, GIVEN, 180.0),
            0.0,
            CLOSE,
        ),
        (
            "held by the engine facing 270 reads -90",
            faced(OBJECT_INVALID, GIVEN, 270.0),
            -90.0,
            CLOSE,
        ),
    ];
    let mut p = places();
    for (case, l, want, tolerance) in cases {
        let v = p.keep(l);
        let first = p.cmd(GET_FACING_FROM_LOCATION, std::slice::from_ref(&v));
        let f = float(&first);
        assert!((f - want).abs() <= tolerance, "{case}: {f}, not {want}");
        assert_eq!(location_of(&p.w, &v), l, "{case}: the location unchanged");
        assert_eq!(
            p.cmd(GET_FACING_FROM_LOCATION, &[v]),
            first,
            "{case}: read again, the same"
        );
    }
    assert!(exe_degrees(-PI).is_sign_negative());
}

/// If a location's orientation has a squared length of 1e-6 or less, then GetFacingFromLocation shall immediately
/// answer -90.00008, the reading of (1, 0, 0) its normalising makes of it. [GetFacingFromLocation 0x0065B630;
/// `Vector3::Normalized` 0x00451A30, its guard 0x00451A64; the default `CScriptLocation` 0x007ABD00]
#[test]
fn an_orientation_of_no_length_reads_minus_90() {
    let minus_90 = exe_degrees(-FRAC_PI_2);
    assert!((minus_90 + 90.0).abs() < 1e-3);
    // (case, location)
    let cases = [
        ("the empty location", Location::empty()),
        ("a zero vector", oriented(Vec3::ZERO)),
        ("a tiny +y", oriented(Vec3::new(0.0, 1e-4, 0.0))),
        ("a tiny -y", oriented(Vec3::new(0.0, -1e-4, 0.0))),
        ("a tiny z", oriented(Vec3::new(0.0, 0.0, 1e-4))),
    ];
    let mut p = places();
    for (case, l) in cases {
        let v = p.keep(l);
        assert_eq!(p.cmd(GET_FACING_FROM_LOCATION, &[v]), [F(minus_90)], "{case}");
    }
}

/// When a script asks an object's location, GetLocation shall immediately push one location holding the object's area,
/// position and orientation vector as stored, neither made unit nor flat, the object unchanged. [GetLocation
/// 0x0065B2A0: 0x0065B339, 0x0065B342, 0x0065B34C, 0x0065B360]
#[test]
fn get_location_copies_the_objects_area_position_and_raw_orientation() {
    // (case, position, orientation)
    let cases = [
        (
            "a tilted orientation",
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 0.6, 0.8),
        ),
        ("a long orientation", Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0)),
        (
            "a flat unit orientation",
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
        ),
    ];
    for (case, position, orientation) in cases {
        let mut p = places();
        let (c, area) = (p.c, p.area);
        let o = p.w.get_mut(c).unwrap();
        (o.position, o.orientation) = (position, orientation);
        let pushed = p.cmd(GET_LOCATION, &[O(c)]);
        assert_eq!(pushed.len(), 1, "{case}");
        assert!(
            matches!(pushed[0], Value::Engine(Engine { kind: LOCATION, .. })),
            "{case}"
        );
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &pushed), [O(area)], "{case}");
        assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &pushed), floats(position), "{case}");
        assert_eq!(
            p.cmd(GET_ORIENTATION_FROM_LOCATION, &pushed),
            floats(orientation),
            "{case}"
        );
        assert_eq!(p.cmd(IS_LOCATION_VALID, &pushed), [I(1)], "{case}");
        let o = p.w.get(c).unwrap();
        assert_eq!(
            (o.area, o.position, o.orientation),
            (area, position, orientation),
            "{case}: unchanged"
        );
    }
}

/// If GetObjectById finds no object, then GetLocation shall immediately push the default location: area OBJECT_INVALID,
/// position and orientation zero, not valid, its facing -90.00008. [GetLocation 0x0065B2A0: the `JZ` at 0x0065B337;
/// `CScriptLocation` 0x007ABD00: 0x007ABD0C..0x007ABD15]
#[test]
fn get_location_of_no_object_is_the_default_location() {
    for id in [OBJECT_INVALID, 0x7777] {
        let mut p = places();
        let o = p.w.get_mut(p.c).unwrap();
        (o.position, o.orientation) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.6, 0.8));
        assert!(p.w.get(id).is_none());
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

/// The orientation a case row of IsLocationValid gives its location.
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

/// When a script asks whether a location is valid, IsLocationValid shall immediately answer 1 when its area id names an
/// area and either its position is off the origin or its orientation has a magnitude, else 0. [IsLocationValid
/// 0x0065AE20: GetAreaById at 0x0065AE71, 0x0065AE7A; the FCOMs 0x0065AEBF..0x0065AEDE; Magnitude 0x00451990 at
/// 0x0065AEF8, 0x0065AEFA]
#[test]
fn a_location_is_valid_in_an_area_off_the_origin_or_with_an_orientation() {
    use Orientation::{Empty, Facing, FromAngle, Vector};
    let off = Vec3::new(1.0, 2.0, 3.0);
    let up = Vec3::new(0.0, 1.0, 0.0);
    // (case, area, position, orientation, answer)
    let cases = [
        (
            "an area off the origin, no orientation",
            Who::Area,
            off,
            Vector(Vec3::ZERO),
            1,
        ),
        ("an area off the origin, an orientation", Who::Area, off, Vector(up), 1),
        (
            "an area off the origin, held by a facing",
            Who::Area,
            GIVEN,
            Facing(0.0),
            1,
        ),
        ("OBJECT_INVALID", Who::Invalid, off, Vector(up), 0),
        ("a creature's id", Who::C, off, Vector(up), 0),
        ("a placeable's id", Who::Placeable, off, Vector(up), 0),
        ("an id of nothing", Who::Missing, off, Vector(up), 0),
        (
            "the origin with a zero orientation",
            Who::Area,
            Vec3::ZERO,
            Vector(Vec3::ZERO),
            0,
        ),
        ("the default location in an area", Who::Area, Vec3::ZERO, Empty, 0),
        ("the origin held by the facing 0", Who::Area, Vec3::ZERO, Facing(0.0), 1),
        (
            "the origin held by the facing 90",
            Who::Area,
            Vec3::ZERO,
            Facing(90.0),
            1,
        ),
        (
            "the origin held by the facing -180",
            Who::Area,
            Vec3::ZERO,
            Facing(-180.0),
            1,
        ),
        (
            "the origin with the vector of 0",
            Who::Area,
            Vec3::ZERO,
            FromAngle(0.0),
            1,
        ),
        (
            "the origin with the vector of 90",
            Who::Area,
            Vec3::ZERO,
            FromAngle(90.0),
            1,
        ),
        (
            "the origin with the vector of -180",
            Who::Area,
            Vec3::ZERO,
            FromAngle(-180.0),
            1,
        ),
        (
            "the origin facing straight up",
            Who::Area,
            Vec3::ZERO,
            Vector(Vec3::new(0.0, 0.0, 1.0)),
            1,
        ),
        (
            "x alone off zero",
            Who::Area,
            Vec3::new(1.0, 0.0, 0.0),
            Vector(Vec3::ZERO),
            1,
        ),
        (
            "y alone off zero",
            Who::Area,
            Vec3::new(0.0, 1.0, 0.0),
            Vector(Vec3::ZERO),
            1,
        ),
        (
            "z alone off zero",
            Who::Area,
            Vec3::new(0.0, 0.0, 1.0),
            Vector(Vec3::ZERO),
            1,
        ),
        (
            "negative zeros are the origin",
            Who::Area,
            Vec3::new(-0.0, -0.0, -0.0),
            Vector(Vec3::new(-0.0, 0.0, -0.0)),
            0,
        ),
        (
            "squares that underflow have no magnitude",
            Who::Area,
            Vec3::ZERO,
            Vector(Vec3::new(1e-30, 0.0, 1e-30)),
            0,
        ),
        (
            "a little longer has a length",
            Who::Area,
            Vec3::ZERO,
            Vector(Vec3::new(1e-10, 0.0, 0.0)),
            1,
        ),
    ];
    for (case, area, position, orientation, answer) in cases {
        let mut p = places();
        let area = p.id(area);
        let l = match orientation {
            Vector(v) => faced(area, position, 0.0).with_vector(v),
            FromAngle(facing) => faced(area, position, 0.0).with_vector(Vec3::from_angle(facing)),
            Facing(facing) => faced(area, position, facing),
            Empty => Location {
                area,
                position,
                ..Location::empty()
            },
        };
        let v = p.keep(l);
        assert_eq!(p.cmd(IS_LOCATION_VALID, &[v]), [I(answer)], "{case}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// SetLocation, the script command.

/// When a script sets an object's location, SetLocation shall immediately give it the location's position and
/// orientation vector as stored, in the location's area where that names an area, else in the area it is in.
/// [SetLocation 0x0065B3B0: 0x0065B419, GetAreaById at 0x0065B428, 0x0065B42F, the class's SetLocation mode 0 at
/// 0x0065B446, SetPosition 0x0065B47E, SetOrientation 0x0065B4A3 (0x00694CE0, MOVAPS at 0x00694CEC)]
#[test]
fn set_location_places_the_object_at_the_locations_position_and_orientation() {
    let at = Vec3::new(1.0, 2.0, 3.0);
    // (case, the location's area, its orientation, the area the object ends in)
    let cases = [
        ("within its area", Who::Area, Vec3::new(1.0, 0.0, 0.0), Who::Area),
        ("into another area", Who::There, Vec3::new(-1.0, 0.0, 0.0), Who::There),
        (
            "an area OBJECT_INVALID keeps its own",
            Who::Invalid,
            Vec3::new(0.0, -1.0, 0.0),
            Who::Area,
        ),
        (
            "a creature's id keeps its own",
            Who::L0,
            Vec3::new(0.0, -1.0, 0.0),
            Who::Area,
        ),
        (
            "a vector neither unit nor flat",
            Who::Area,
            Vec3::new(0.0, 2.0, 0.5),
            Who::Area,
        ),
        ("the default location's zero vector", Who::Area, Vec3::ZERO, Who::Area),
    ];
    for (case, area, orientation, ends_in) in cases {
        let mut p = places();
        let c = p.c;
        let l = faced(p.id(area), at, 0.0).with_vector(orientation);
        let l = p.keep(l);
        assert_eq!(p.cmd(SET_LOCATION, &[O(c), l]), [], "{case}: nothing pushed");
        let o = p.w.get(c).unwrap();
        assert_eq!(
            (o.area, o.position, o.orientation),
            (p.id(ends_in), at, orientation),
            "{case}"
        );
    }
    // A location held by its engine facing turns the object to that facing.
    let mut p = places();
    let (c, mover) = (p.c, p.l[0]);
    let l = p.keep(faced(c, GIVEN, 90.0));
    p.cmd(SET_LOCATION, &[O(mover), l]);
    let o = p.w.get(mover).unwrap();
    assert_eq!((o.area, o.position), (p.area, GIVEN), "held by a facing");
    assert!((o.facing() - 90.0).abs() < 1e-3, "{}", o.facing());
}

/// If GetObjectById finds no object for the id (the module, an area, an id of nothing), then SetLocation shall
/// immediately change nothing and push nothing. [SetLocation 0x0065B3B0: GetObjectById 0x005D5BE0 at 0x0065B403, the
/// `JZ` at 0x0065B40C]
#[test]
fn set_location_of_what_get_object_by_id_does_not_find_changes_nothing() {
    for who in [Who::Module, Who::Area, Who::Missing] {
        let mut p = places();
        let id = p.id(who);
        let read = |w: &World| w.get(id).map(|o| (o.area, o.position, o.orientation));
        let before = read(&p.w);
        let l = p.keep(faced(p.there, GIVEN, 0.0).with_vector(Vec3::new(0.0, 1.0, 0.0)));
        assert_eq!(p.cmd(SET_LOCATION, &[O(id), l]), [], "{who:?}");
        assert_eq!(read(&p.w), before, "{who:?}");
    }
}

/// When SetLocation moves an object within its area, it shall never start, end or remove a command: a queued command
/// stays queued and none is current. [SetLocation 0x0065B3B0..0x0065B4C6, the class's SetLocation not called within
/// the area (`JZ` at 0x0065B41F)]
#[test]
fn set_location_leaves_the_command_queue_as_it_was() {
    let mut p = places();
    let c = p.c;
    let wait = p.cmd(COMMAND_WAIT, &[F(1.0)]).remove(0);
    p.cmd(ADD_COMMAND, &[O(c), wait, I(0), I(0), I(0)]);
    let l = p.keep(faced(p.area, GIVEN, 0.0).with_vector(Vec3::new(0.0, 1.0, 0.0)));
    p.cmd(SET_LOCATION, &[O(c), l]);
    assert_eq!(p.cmd(GET_COMMAND_QUEUE_SIZE, &[O(c)]), [I(1)]);
    let queued = p.cmd(GET_COMMAND_BY_INDEX, &[O(c), I(0)]);
    assert_eq!(p.cmd(GET_COMMAND_TYPE, &queued), [I(WAIT)]);
    let current = p.cmd(GET_CURRENT_COMMAND, &[O(c)]);
    assert_eq!(p.cmd(GET_COMMAND_TYPE, &current), [I(0)], "none current");
}

/// A world with a plate trigger over (-1..1, -1..1) in its area and a living, active creature at `at`, its trigger set
/// empty: (world, area, trigger, creature).
fn plate(at: Vec3) -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    w.get_mut(hero).unwrap().active = false;
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.get_mut(trigger).unwrap().script = "plate".into();
    w.triggers = vec![(trigger, square(Vec2::ZERO))];
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    let o = w.get_mut(c).unwrap();
    o.active = true;
    o.properties
        .store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, 10.0);
    (w, area, trigger, c)
}

/// A trigger's square, 2 m a side, about `centre`.
fn square(centre: Vec2) -> Vec<Vec2> {
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, y)| Vec2::new(centre.x + x, centre.y + y))
        .to_vec()
}

/// When SetLocation gives a creature a new place, its OnPositionChanged shall immediately refresh its triggers; given
/// the place it holds, its trigger set is left as it was. [SetLocation 0x0065B3B0: `SetPosition` with force 0 (PUSH 0
/// at 0x0065B463, CALL 0x0065B47E); the same place returns at the `JZ` at 0x00695568; OnPositionChanged 0x006955A7]
#[test]
fn set_location_refreshes_the_triggers_only_for_a_new_place() {
    let inside = Vec3::new(0.5, 0.0, 0.0);
    // (case, where the creature stands first, whether it is in the trigger after, ENTER queued)
    let cases = [
        ("a move onto the plate", Vec3::new(5.0, 0.0, 0.0), true),
        ("the place it holds", inside, false),
    ];
    for (case, from, listed) in cases {
        let (mut w, area, trigger, c) = plate(from);
        let l = Functions::new(&mut w).keep_location(faced(area, inside, 0.0).with_vector(Vec3::X));
        call(&mut w, c, SET_LOCATION, &[O(c), l]);
        let o = w.get(c).unwrap();
        assert_eq!(
            (o.position, o.orientation),
            (inside, Vec3::X),
            "{case}: placed and turned"
        );
        assert_eq!(o.creature.regions == [trigger], listed, "{case}");
        let entered: Vec<i32> = std::iter::from_fn(|| w.next_given_to())
            .filter(|(to, _)| *to == trigger)
            .map(|(_, q)| q.event.kind)
            .collect();
        assert_eq!(
            entered == [crate::game::combat::aoe::ENTER],
            listed,
            "{case}: {entered:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The class's SetLocation and RemoveFromArea.

/// The hero, controlled, put in an area of its own `here`, with a second area `there`: (world, hero, here, there).
fn controlled_in_area() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let c = w.hero();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(c, here);
    (w, c, here, there)
}

/// Where a case row of the class's SetLocation sends its object.
#[derive(Clone, Copy, Debug, PartialEq)]
enum To {
    Here,
    There,
    Nowhere,
}

/// Who a case row of the class's SetLocation moves.
#[derive(Clone, Copy, Debug)]
enum Mover {
    /// The controlled creature.
    Hero,
    /// Another creature of the area.
    Creature,
    /// A placeable of the area.
    Placeable,
}

/// The class's SetLocation of `object` (`CCObject::SetLocation` 0x00696F90 and the class's own) with the mode given.
fn class_set_location(w: &mut World, object: u32, area: u32, at: Vec3, mode: i32) {
    set_location(&mut Functions::new(w), object, area, at, mode);
}

/// When an object is set into an area or out of one, `CCObject::SetLocation` shall immediately queue EXIT for the
/// controlled creature taken out of an area, and ENTER for it added with mode 0. [`CCObject::SetLocation` 0x00696F90:
/// slot 0xFC at 0x00696FAB, 0x00696FB0, 0x00696FC3; `CCArea::RemoveObject` 0x0068B050, the id compared at 0x0068B115;
/// AddObject's flag `mode != 1` 0x00696FE6..0x00696FF3, ENTER at 0x0068C05C, none at 0x0068C061;
/// `CCObject::RemoveFromArea` 0x00697060, the `JZ` at 0x0069706D]
#[test]
fn setting_the_controlled_creature_in_or_out_of_an_area_queues_exit_and_enter() {
    // (case, mover, in an area first, to, mode, EXIT, ENTER)
    let cases = [
        (
            "into another area",
            Mover::Hero,
            true,
            To::There,
            SET_LOCATION_MODE_MOVE,
            true,
            true,
        ),
        (
            "into its own area",
            Mover::Hero,
            true,
            To::Here,
            SET_LOCATION_MODE_MOVE,
            false,
            false,
        ),
        (
            "back into its own area by mode 1",
            Mover::Hero,
            true,
            To::Here,
            SET_LOCATION_MODE_READD,
            true,
            false,
        ),
        (
            "into no area",
            Mover::Hero,
            true,
            To::Nowhere,
            SET_LOCATION_MODE_MOVE,
            true,
            false,
        ),
        (
            "from no area into none",
            Mover::Hero,
            false,
            To::Nowhere,
            SET_LOCATION_MODE_MOVE,
            false,
            false,
        ),
        (
            "another creature out of its area",
            Mover::Creature,
            true,
            To::Nowhere,
            SET_LOCATION_MODE_MOVE,
            false,
            false,
        ),
    ];
    for (case, mover, in_area, to, mode, exit, enter) in cases {
        let (mut w, hero, here, there) = controlled_in_area();
        let o = match mover {
            Mover::Hero => hero,
            Mover::Creature => w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO),
            Mover::Placeable => w.add(ObjectType::Placeable, "p", "p", here, Vec3::ZERO),
        };
        if !in_area {
            w.put_in_area(o, OBJECT_INVALID);
        }
        let area = [(To::Here, here), (To::There, there), (To::Nowhere, OBJECT_INVALID)];
        let area = area.iter().find(|(t, _)| *t == to).unwrap().1;
        class_set_location(&mut w, o, area, GIVEN, mode);
        assert_eq!((w.has_queued(EXIT), w.has_queued(ENTER)), (exit, enter), "{case}");
    }
}

/// Where a case row expects its object in its area's list, against a creature `later` of the area.
#[derive(Clone, Copy, Debug)]
enum Listed {
    Before,
    After,
    Unasked,
}

/// When an object is set by `CCObject::SetLocation`, it shall immediately be in the area given at the place given (none
/// given: in none, its place kept), at its area's list's end if it was taken out. [`CCObject::SetLocation` 0x00696F90:
/// `SetPosition(position, 1)` 0x00696FD4, the `JZ` at 0x00696FC5, its id at 0x00696FE8; `CCObject::RemoveFromArea`
/// 0x00697060: -1 to +0x254 at 0x00697079, `RemoveFromObjectLists` at 0x0068B07B; `AddToObjectLists` 0x00682450]
#[test]
fn set_location_puts_the_object_in_the_area_at_the_place() {
    // (case, mover, out first and `later` added then, to, mode, ends in, at the place given, listed against `later`)
    let cases = [
        (
            "into another area",
            Mover::Hero,
            false,
            To::There,
            SET_LOCATION_MODE_MOVE,
            To::There,
            true,
            Listed::Unasked,
        ),
        (
            "into its own area",
            Mover::Hero,
            false,
            To::Here,
            SET_LOCATION_MODE_MOVE,
            To::Here,
            true,
            Listed::Before,
        ),
        (
            "by mode 1",
            Mover::Hero,
            false,
            To::Here,
            SET_LOCATION_MODE_READD,
            To::Here,
            true,
            Listed::After,
        ),
        (
            "into no area",
            Mover::Hero,
            false,
            To::Nowhere,
            SET_LOCATION_MODE_MOVE,
            To::Nowhere,
            false,
            Listed::Unasked,
        ),
        (
            "a placeable into none",
            Mover::Placeable,
            false,
            To::Nowhere,
            0,
            To::Nowhere,
            false,
            Listed::Unasked,
        ),
        (
            "back after one joined",
            Mover::Creature,
            true,
            To::Here,
            SET_LOCATION_MODE_MOVE,
            To::Here,
            true,
            Listed::After,
        ),
    ];
    for (case, mover, out_first, to, mode, ends_in, placed, listed) in cases {
        let (mut w, hero, here, there) = controlled_in_area();
        let o = match mover {
            Mover::Hero => hero,
            Mover::Creature => w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO),
            Mover::Placeable => w.add(ObjectType::Placeable, "p", "p", here, Vec3::ZERO),
        };
        let area_of = |t: To| match t {
            To::Here => here,
            To::There => there,
            To::Nowhere => OBJECT_INVALID,
        };
        if out_first {
            class_set_location(&mut w, o, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
        }
        let later = w.add(ObjectType::Creature, "later", "later", here, Vec3::ZERO);
        let before = w.get(o).unwrap().position;
        class_set_location(&mut w, o, area_of(to), GIVEN, mode);
        let got = w.get(o).unwrap();
        assert_eq!(got.area, area_of(ends_in), "{case}");
        assert_eq!(got.position, if placed { GIVEN } else { before }, "{case}");
        let at = |id: u32| w.mobile_objects(here).iter().position(|&x| x == id);
        match listed {
            Listed::Before => assert!(at(o) < at(later), "{case}"),
            Listed::After => assert!(at(o) > at(later), "{case}"),
            Listed::Unasked => {}
        }
    }
}

/// When `CCObject::SetLocation` sets an object of a team in an area, the object shall immediately be appended to that
/// team's list there, even if listed already. [the script's SetLocation within its area does not call it;
/// `CCObject::SetLocation` 0x00696F90: `CCArea::AddObjectToTeam` at 0x0069703B; SetLocation 0x0065B3B0, 0x0065B41F]
#[test]
fn set_location_puts_the_object_at_the_back_of_its_team() {
    let (mut w, first, here, _) = controlled_in_area();
    let second = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    let loner = w.add(ObjectType::Creature, "e", "e", here, Vec3::ZERO);
    for id in [first, second] {
        w.change_team(id, TEAM);
    }
    let team = |w: &World, team: i32| {
        w.area_lists(here)
            .unwrap()
            .team(ObjectType::Creature.type_byte(), team)
            .to_vec()
    };
    Functions::new(&mut w).set_location(first, here, Vec3::new(1.0, 1.0, 0.0), None);
    assert_eq!(team(&w, TEAM), [first, second], "the script's move within the area");
    class_set_location(&mut w, first, here, Vec3::new(1.0, 1.0, 0.0), SET_LOCATION_MODE_MOVE);
    assert_eq!(team(&w, TEAM), [first, second, first], "listed again, at the back");
    class_set_location(&mut w, loner, here, Vec3::new(1.0, 1.0, 0.0), SET_LOCATION_MODE_MOVE);
    assert!(team(&w, -1).is_empty(), "team -1 is no team");
}

/// When an object is taken out of its area, GetTeam in that area shall immediately no longer list it.
/// [`CCObject::RemoveFromArea` 0x00697060: `RemoveObjectFromTeam` 0x00687A50 at 0x00697083]
#[test]
fn an_object_taken_out_of_its_area_leaves_its_team() {
    let (mut w, c, here, _) = controlled_in_area();
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    w.change_team(d, TEAM);
    let team = |w: &mut World| call(w, c, GET_TEAM, &[I(TEAM)]);
    assert!(matches!(&team(&mut w)[..], [Value::Array(_, l)] if l.to_vec() == [O(d)]));
    class_set_location(&mut w, d, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert!(matches!(&team(&mut w)[..], [Value::Array(_, l)] if l.is_empty()));
}

/// A visual effect of `id` held by `holder`, its picture stopped as a hide leaves it.
fn stopped_visual(holder: u32, id: i32) -> EffectData {
    EffectData {
        id,
        kind: TYPE_VISUAL_EFFECT,
        duration_type: PERMANENT,
        creator: holder,
        script: Arguments {
            ints: vec![ROW],
            ..Arguments::default()
        },
        visual: Visual::None,
        ..Default::default()
    }
}

/// How a case row sets its creature's location.
#[derive(Clone, Copy, Debug)]
enum By {
    /// The script's SetLocation (`Functions::set_location`).
    Script,
    /// The class's SetLocation, mode 0.
    Class,
}

/// When a creature is set into an area by the class's SetLocation, its own effects and then its equipped items' shall
/// immediately be applied again, their visuals shown; the script's move within its area applies none.
/// [`CCObject::SetLocation` 0x00696F90: `ApplyAllEffects` at 0x00697057; `CCCreature::SetLocation` 0x006B6BC0:
/// `SetEquippedItemsEffectsActive(true)` at 0x006B6DEC, its ring placed again at 0x006B6DE3]
#[test]
fn a_creature_set_into_an_area_has_its_effects_applied_again() {
    // (case, how, into another area, shown)
    let cases = [
        ("the script's move within its area", By::Script, false, false),
        ("the script's move into another area", By::Script, true, true),
        ("the class's SetLocation within its area", By::Class, false, true),
    ];
    for (case, by, elsewhere, shown) in cases {
        let (mut w, c, here, there) = controlled_in_area();
        let item = w.add(ObjectType::Item, "i", "i", here, Vec3::ZERO);
        w.get_mut(c).unwrap().equipped.insert(SLOT, item);
        w.get_mut(c).unwrap().effects.push(stopped_visual(c, 1));
        w.get_mut(item).unwrap().effects.push(stopped_visual(item, 2));
        let area = if elsewhere { there } else { here };
        match by {
            By::Script => Functions::new(&mut w).set_location(c, area, GIVEN, None),
            By::Class => class_set_location(&mut w, c, area, GIVEN, SET_LOCATION_MODE_MOVE),
        }
        let want: &[(u32, i32, i32)] = if shown { &[(c, 1, ROW), (item, 2, ROW)] } else { &[] };
        assert_eq!(w.visuals.shown(), want, "{case}: the creature's, then the item's");
        assert_eq!(w.get(item).unwrap().effects[0].visual.is_made(), shown, "{case}");
        if let By::Class = by {
            assert_eq!(w.located, [c], "{case}: its ring placed again");
        }
    }
}

/// When a creature is set into no area, its equipped items' effects shall immediately be switched off, each visual
/// stopped at once and the effect kept, and switched on again, the visual made. [`CCCreature::RemoveFromArea`
/// 0x006B6E60: `SetEquippedItemsEffectsActive(false)` at 0x006B6F44; `RemoveAllEffects` 0x007A1710;
/// `RemoveVisualEffect` 0x007A0169; `CCCreature::SetLocation` 0x006B6BC0: `SetEquippedItemsEffectsActive(true)` at
/// 0x006B6DEC]
#[test]
fn a_creature_set_into_no_area_switches_its_items_effects_off_and_on() {
    for (case, in_area) in [("in an area", true), ("in no area", false)] {
        let mut p = places();
        let c = p.c;
        if !in_area {
            p.w.put_in_area(c, OBJECT_INVALID);
        }
        let item = p.w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        p.w.get_mut(c).unwrap().equipped.insert(SLOT, item);
        p.w.get_mut(item).unwrap().effects.push(EffectData {
            // Its visual made: `ApplyVisualEffect` 0x007A00A0 wrote the row into engine int 2.
            engine: Arguments {
                ints: vec![0, 0, ROW],
                ..Default::default()
            },
            visual: Visual::Made,
            ..stopped_visual(item, 1)
        });
        class_set_location(&mut p.w, c, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
        assert_eq!(p.w.visuals.stops(), [(item, 1, true)], "{case}: switched off, at once");
        let effects = &p.w.get(item).unwrap().effects;
        assert_eq!(effects.len(), 1, "{case}: kept");
        assert!(effects[0].visual.is_made(), "{case}: switched on again");
    }
}

/// When an active, visible object is set into another area, `CCObject::SetLocation` shall immediately put it in that
/// area's scene; a hidden one it shall not. [`CCObject::SetLocation` 0x00696F90: slot 0x6C at 0x0069700F, +0x1AC at
/// 0x00697015, slot 0x104 at 0x0069702F]
#[test]
fn an_active_visible_object_set_into_an_area_is_in_its_scene() {
    for (case, visible) in [("visible", true), ("hidden", false)] {
        let mut p = places();
        let (c, there) = (p.c, p.there);
        crate::world::objects::scene::set_visible(&mut p.w, c, visible, 0.0, 0.0);
        p.w.get_mut(c).unwrap().active = true;
        class_set_location(&mut p.w, c, there, Vec3::new(1.0, 1.0, 0.0), SET_LOCATION_MODE_MOVE);
        assert_eq!(p.w.scene_creatures.of(there).contains(&c), visible, "{case}");
    }
}

/// When a creature is set at a place, the class's SetLocation shall immediately list it in each trigger its final place
/// lies in, the place given or the safe place a snap moved it to. [`CCObject::SetLocation` 0x00696F90: SetPosition at
/// 0x00696FD4, OnPositionChanged 0x006955A7, `RefreshTriggerMembership` at 0x006B610A; `CCCreature::SetLocation`
/// 0x006B6BC0: the physics controller made again at 0x006B6DC4, `SnapToGround`'s `SetPosition(spot, 0)` at 0x006B18FD]
#[test]
fn a_creature_set_at_a_place_is_listed_in_the_triggers_it_stands_in() {
    /// Fixture: the one safe place the snap search finds, inside the trigger.
    const SAFE_SPOT: Vec3 = Vec3::new(0.5, 0.0, 0.0);
    let snap = crate::test_support::Collision {
        snap: Some(Some(SAFE_SPOT)),
        ..crate::test_support::Collision::default()
    };
    // (case, into another area with an appearance and the snap's host, the place given, where it ends)
    let cases = [
        (
            "moved within its area onto the trigger",
            false,
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::new(5.0, 0.0, 0.0),
        ),
        (
            "snapped from outside onto the trigger",
            true,
            Vec3::new(5.0, 0.0, 0.0),
            SAFE_SPOT,
        ),
    ];
    for (case, snapped, given, ends) in cases {
        let mut p = places();
        let c = p.c;
        p.w.set_dead_for_test(c, false);
        let area = if snapped { p.there } else { p.area };
        let centre = if snapped { Vec2::ZERO } else { Vec2::new(5.0, 0.0) };
        let trigger =
            p.w.add(ObjectType::Trigger, "t", "t", area, Vec3::new(centre.x, centre.y, 0.0));
        p.w.triggers = vec![(trigger, square(centre))];
        assert!(!crate::game::combat::aoe::listed(&p.w, c, trigger), "{case}");
        let mut f = Functions::new(&mut p.w);
        if snapped {
            f.world.get_mut(c).unwrap().appearance = 1;
            f.data = Some(&snap);
        }
        set_location(&mut f, c, area, given, SET_LOCATION_MODE_MOVE);
        assert_eq!(p.w.get(c).unwrap().position, ends, "{case}");
        assert!(crate::game::combat::aoe::listed(&p.w, c, trigger), "{case}");
        if snapped {
            assert_eq!(
                p.w.map_icons.get(&c),
                Some(&Some((SAFE_SPOT.x, SAFE_SPOT.y))),
                "{case}: the map icon where it landed"
            );
        }
    }
}

/// When an object is set into another area, the areas of effect a creature holds shall immediately be at its new area
/// and place, and a placeable's stay where they were. [`CCCreature::SetLocation` 0x006B6BC0: the loop's slot 0xF8 at
/// 0x006B6D19, `ReattachAreasOfEffect` 0x006B3070 at 0x006B6D39; `MoveLinkedObjects` 0x006969F0 at 0x00697AE3, its list
/// filled by `AttachToObject` 0x007E64D0 for a creature alone (0x007E657F)]
#[test]
fn a_creatures_areas_of_effect_go_with_it_and_a_placeables_stay() {
    let at = Vec3::new(4.0, 5.0, 0.0);
    for (case, creature) in [("a creature's", true), ("a placeable's", false)] {
        let mut p = places();
        let (here, there) = (p.area, p.there);
        let holder = if creature { p.c } else { p.placeable };
        p.w.set_dead_for_test(p.c, false);
        let aoe = p.w.add(ObjectType::AreaOfEffect, "", "", here, Vec3::ZERO);
        p.w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner: holder,
            ..crate::game::combat::aoe::AoeData::default()
        });
        class_set_location(&mut p.w, holder, there, at, SET_LOCATION_MODE_MOVE);
        let h = p.w.get(holder).unwrap();
        assert_eq!((h.area, h.position), (there, at), "{case}: the holder moved");
        let a = p.w.get(aoe).unwrap();
        let want = if creature { (there, at) } else { (here, Vec3::ZERO) };
        assert_eq!((a.area, a.position), want, "{case}");
    }
}

/// When a creature holding no AI level is set into the controlled creature's area, it shall immediately hold one.
/// [`CCObject::SetLocation` 0x00696F90: UpdateAILevel, slot 0x154 at 0x0069704A]
#[test]
fn a_creature_set_into_an_area_has_its_ai_level_worked_out() {
    let (mut w, _, here, there) = controlled_in_area();
    let d = w.add(ObjectType::Creature, "d", "d", there, Vec3::ZERO);
    crate::ai::ai_level::clear_ai_level(&mut w, d);
    assert_eq!(crate::ai::ai_level::ai_level(&w, d), -1);
    class_set_location(&mut w, d, here, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert!(crate::ai::ai_level::ai_level(&w, d) >= 0);
}

/// A living creature in `here`, with `there` a second area: (world, creature, here, there).
fn creature_in_two_areas() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", here, Vec3::ZERO);
    w.set_dead_for_test(c, false);
    (w, c, here, there)
}

/// When a creature first enters an area other than its own, `CCCreature::SetLocation` shall immediately queue SPAWN,
/// creator and target itself, where the event is enabled, and set its first-entry flag to 1. [`CCCreature::SetLocation`
/// 0x006B6BC0: 0x006B6BF5, 0x006B6C07, +0xC54 at 0x006B6C13, `IsEventEnabled(3)` 0x00698490 at 0x006B6C21, SPAWN at
/// 0x006B6C7F, the flag at 0x006B6C87]
#[test]
fn a_creatures_first_entry_to_another_area_queues_spawn() {
    // (case, SPAWN switched off, the places it is set to, SPAWN queued at the last, the flag after)
    let cases = [
        ("the first entry to another area", false, &[To::There][..], true, 1),
        ("a later entry to another", false, &[To::There, To::Here][..], false, 1),
        ("SPAWN switched off", true, &[To::There][..], false, 1),
        ("its own area", false, &[To::Here][..], false, 0),
        ("no area", false, &[To::Nowhere][..], false, 0),
    ];
    for (case, off, tos, spawned, flag) in cases {
        let (mut w, c, here, there) = creature_in_two_areas();
        w.get_mut(c).unwrap().state.remove(SPAWNED);
        if off {
            w.get_mut(c).unwrap().disabled_events.insert(SPAWN);
        }
        for (i, to) in tos.iter().enumerate() {
            let area = match to {
                To::Here => here,
                To::There => there,
                To::Nowhere => OBJECT_INVALID,
            };
            if i + 1 == tos.len() {
                while w.next_given().is_some() {}
            }
            class_set_location(&mut w, c, area, Vec3::new(i as f32, 0.0, 0.0), SET_LOCATION_MODE_MOVE);
        }
        let spawn = std::iter::from_fn(|| w.next_given()).find(|q| q.event.kind == SPAWN);
        assert_eq!(
            spawn.as_ref().map(|q| (q.event.creator, q.event.target)),
            spawned.then_some((c, c)),
            "{case}"
        );
        let got = w.get(c).unwrap().state.get(SPAWNED).copied().unwrap_or(0);
        assert_eq!(got, flag, "{case}");
    }
}

/// When a creature is set in an area, `CCCreature::SetLocation` shall immediately set up its movement path with its
/// model holder's level as it is then, none before a band was handed to the model. [`CCCreature::SetupMovementPath`
/// 0x006A2A40 at 0x006B6D22, the level read at 0x006A2AB5]
#[test]
fn a_creatures_movement_path_is_set_up_with_its_models_level() {
    /// Fixture: the band handed to the model.
    const BAND: i32 = 2;
    let (mut w, c, here, there) = creature_in_two_areas();
    class_set_location(&mut w, c, here, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.movement_path_setups, [(c, None)], "no band yet");
    crate::rendering::lod_band::set_band(&mut w, c, Some(BAND));
    let level = crate::rendering::lod_band::band(&w, c);
    assert!(level.is_some());
    w.movement_path_setups.clear();
    class_set_location(&mut w, c, there, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.movement_path_setups, [(c, level)], "the band's level");
}

/// When a creature with an appearance is set into an area outside the loading mode, `CCCreature::SetLocation` shall
/// immediately snap it to the ground; one of appearance 0 it shall leave where it was put. [`CCCreature::SetLocation`
/// 0x006B6BC0: +0x7B0's +0x58 at 0x006B6DB0, the physics controller made again at 0x006B6DC4; `SnapToGround(1)`
/// 0x006B1790]
#[test]
fn a_creature_with_an_appearance_set_into_an_area_is_snapped_to_the_ground() {
    /// Fixture: the ground's height.
    const GROUND_Z: f32 = 5.0;
    let ground = crate::test_support::Collision {
        ground: Some(GROUND_Z),
        ..crate::test_support::Collision::default()
    };
    for (case, appearance, z) in [("an appearance", 1, GROUND_Z), ("appearance 0", 0, 0.0)] {
        let (mut w, c, _, there) = creature_in_two_areas();
        w.get_mut(c).unwrap().appearance = appearance;
        let mut f = Functions::new(&mut w);
        f.data = Some(&ground);
        set_location(&mut f, c, there, GIVEN, SET_LOCATION_MODE_MOVE);
        assert_eq!(w.get(c).unwrap().position, Vec3::new(GIVEN.x, GIVEN.y, z), "{case}");
    }
}

/// When a creature with a pool reference is set into an area, `CCCreature::SetLocation` shall immediately add it once
/// to that area's pool of its name; with no area or no reference no pool changes. [`CCCreature::SetLocation`
/// 0x006B6BC0: 0x006B6DF5, +0xB60 at 0x006B6DF7 and 0x006B6E04, `CCArea::AddPooledObject` 0x00687360 at 0x006B6E26]
#[test]
fn a_creature_set_into_an_area_joins_its_pool() {
    let (mut w, c, here, there) = creature_in_two_areas();
    w.ensure_pool_ref(c, "hurlock");
    class_set_location(&mut w, c, there, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    class_set_location(&mut w, c, there, Vec3::new(1.0, 0.0, 0.0), SET_LOCATION_MODE_MOVE);
    assert_eq!(w.pool(there, "hurlock"), Some(&[c][..]), "once");
    assert_eq!(w.pool(here, "hurlock"), None);
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    w.ensure_pool_ref(d, "genlock");
    class_set_location(&mut w, d, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.pool(here, "genlock"), None, "no area");
    let e = w.add(ObjectType::Creature, "e", "e", here, Vec3::ZERO);
    class_set_location(&mut w, e, there, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.pool(there, "e"), None, "no reference");
}

/// When a creature is set into an area, `CCCreature::SetLocation` shall immediately put its map icon at the creature's
/// place, so the map draws it there without gliding. [`CCCreature::SetLocation` 0x006B6BC0: +0xD10 from +0x120, the
/// MOVAPS at 0x006B6E43]
#[test]
fn a_creatures_map_icon_is_put_at_its_place() {
    let (mut w, c, _, there) = creature_in_two_areas();
    w.map_icons.insert(c, Some((3.0, 3.0)));
    class_set_location(&mut w, c, there, GIVEN, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.map_icons.get(&c), Some(&Some((GIVEN.x, GIVEN.y))));
    let shown = w.map_icons.get_mut(&c).unwrap();
    let drawn = crate::gui::panels::map::update_map_icon_position(shown, (GIVEN.x, GIVEN.y), 0.1, false);
    assert_eq!(drawn, (GIVEN.x, GIVEN.y), "drawn there at once");
}

/// A creature of `places` with a PlayAnimation under way: a command only a hard clear ends.
fn playing(p: &mut Places) -> u32 {
    let c = p.c;
    let play = p.cmd(COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    p.cmd(ADD_COMMAND, &[O(c), play, I(0), I(0), I(0)]);
    p.w.start_next(c, None);
    assert!(p.w.get(c).unwrap().current.is_some());
    c
}

/// When a creature is removed from its area, `CCCreature::RemoveFromArea` shall immediately ask its barks cleared with
/// the voice's fade cut, one request however often it is removed. [`CCCreature::RemoveFromArea` 0x006B6E60:
/// `CAmbientDialogManager::Clear(id, 0, 1)` at 0x006B6E81]
#[test]
fn a_creature_removed_from_its_area_has_its_barks_cleared() {
    let mut p = places();
    let c = p.c;
    for _ in 0..2 {
        remove_from_area(&mut Functions::new(&mut p.w), c);
        assert_eq!(p.w.bark_clears, [crate::conversation::ambient::BarkClear::of(c, true)]);
    }
}

/// When a creature is removed from its area, `CCCreature::RemoveFromArea` shall immediately clear its movement path,
/// whether it is in an area or not. [`CCCreature::RemoveFromArea` 0x006B6E60: `MovementPath::Clear` at 0x006B6E93]
#[test]
fn a_creature_removed_from_its_area_has_its_movement_path_cleared() {
    let mut p = places();
    let c = p.c;
    let d = p.w.add(ObjectType::Creature, "d", "d", OBJECT_INVALID, Vec3::ZERO);
    remove_from_area(&mut Functions::new(&mut p.w), c);
    remove_from_area(&mut Functions::new(&mut p.w), d);
    assert_eq!(p.w.path_clears, [c, d]);
}

/// When a creature in an area is removed from it, `CCCreature::RemoveFromArea` shall immediately clear its commands
/// hard, before it leaves the area, and answer that it did; one in no area keeps its commands.
/// [`CCCreature::RemoveFromArea` 0x006B6E60: the `JZ` at 0x006B6EA6, `ForScript_ClearAllCommands(1, 0)` at 0x006B6EB6,
/// `CCObject::RemoveFromArea` at 0x006B6F4B]
#[test]
fn a_creature_removed_from_its_area_has_its_commands_cleared_hard() {
    for (case, in_area) in [("in an area", true), ("in no area", false)] {
        let mut p = places();
        let c = playing(&mut p);
        if !in_area {
            p.w.put_in_area(c, OBJECT_INVALID);
        }
        assert_eq!(
            remove_from_area(&mut Functions::new(&mut p.w), c),
            in_area,
            "{case}: the answer"
        );
        assert_eq!(p.w.get(c).unwrap().current.is_none(), in_area, "{case}");
        p.w.advance_step();
        let completes: Vec<i32> = std::iter::from_fn(|| p.w.next_given())
            .filter(|q| q.event.kind == COMMAND_COMPLETE)
            .map(|q| q.event.ints[1])
            .collect();
        let want: &[i32] = if in_area { &[CLEARED] } else { &[] };
        assert_eq!(completes, want, "{case}");
    }
    // Set into no area: cleared while still in the area, then out of it with the controlled creature's EXIT.
    let (mut w, c, _, _) = controlled_in_area();
    let play = call(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    call(&mut w, c, ADD_COMMAND, &[O(c), play, I(0), I(0), I(0)]);
    w.start_next(c, None);
    class_set_location(&mut w, c, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    let o = w.get(c).unwrap();
    assert!(o.current.is_none() && o.area == OBJECT_INVALID && w.has_queued(EXIT));
}

/// When a creature is removed from its area, it shall immediately be listed in no region, EXIT queued to each it was
/// in. [`CCCreature::RemoveFromArea` 0x006B6E60: `ReattachAreasOfEffect` with the area -1 at 0x006B6ED2; 0x006AE100]
#[test]
fn a_creature_removed_from_its_area_leaves_every_region() {
    let mut p = places();
    let (c, area) = (p.c, p.area);
    let region = p.w.add(ObjectType::AreaOfEffect, "r", "r", area, Vec3::ZERO);
    p.w.get_mut(region).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
        shape: b'S',
        radius: 3.0,
        ..crate::game::combat::aoe::AoeData::default()
    });
    p.w.get_mut(c).unwrap().creature.regions = vec![region];
    remove_from_area(&mut Functions::new(&mut p.w), c);
    assert!(p.w.get(c).unwrap().creature.regions.is_empty());
    let exits: Vec<_> = crate::test_support::events(&mut p.w)
        .into_iter()
        .filter(|e| e.1 == EXIT)
        .map(|e| (e.0, e.2))
        .collect();
    assert_eq!(exits, [(region, region)]);
}

/// When a creature is removed from its area, each area of effect it holds shall immediately be taken out of the area,
/// the creatures inside it listed in it no longer; another's stays. [`CCCreature::RemoveFromArea` 0x006B6E60: slot 0xFC
/// at 0x006B6F32, `CCAreaOfEffectObject::RemoveFromArea` 0x007E5670]
#[test]
fn a_creature_removed_from_its_area_takes_its_areas_of_effect_out() {
    let mut p = places();
    let (owner, area) = (p.c, p.area);
    p.w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    let other =
        p.w.add(ObjectType::Creature, "o", "o", area, Vec3::new(-10.0, 0.0, 0.0));
    let inside = p.w.add(ObjectType::Creature, "i", "i", area, Vec3::new(1.0, 0.0, 0.0));
    let aoe_of = |w: &mut World, holder: u32| {
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 3.0,
            owner: holder,
            ..crate::game::combat::aoe::AoeData::default()
        });
        aoe
    };
    let held = aoe_of(&mut p.w, owner);
    let others = aoe_of(&mut p.w, other);
    crate::game::combat::aoe::enter_regions(&mut p.w, inside, vec![held, others]);
    assert_eq!(p.w.get(inside).unwrap().creature.regions, [held, others]);
    remove_from_area(&mut Functions::new(&mut p.w), owner);
    assert_eq!(p.w.get(inside).unwrap().creature.regions, [others]);
}

/// When a creature is removed from its area, `CCCreature::RemoveFromArea` shall immediately ask its root motion reset.
/// [`CCCreature::RemoveFromArea` 0x006B6E60: `ResetRootMotion` 0x006A2150 at 0x006B6F52]
#[test]
fn a_creature_removed_from_its_area_has_its_root_motion_reset() {
    let mut p = places();
    let c = p.c;
    remove_from_area(&mut Functions::new(&mut p.w), c);
    assert_eq!(
        p.w.sync_requests,
        [crate::animation::sync_align::SyncRequest::ResetRootMotion(c)]
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Facings and positions.

/// What GetFacing(c, mirror) pushes for a creature whose orientation is `v`.
fn get_facing_of(v: Vec3, mirror: i32) -> f32 {
    let mut p = places();
    let c = p.c;
    p.w.get_mut(c).unwrap().orientation = v;
    float(&p.cmd(GET_FACING, &[O(c), I(mirror)]))
}

/// When a script asks an object's facing, GetFacing shall immediately answer ToAngle of its orientation's x and y, the
/// y negated first for bMirrorYAxis exactly 1. [GetFacing 0x00655090: the `JNZ` at 0x0065511B, 0x0065511D, ToAngle
/// 0x004EE570 at 0x00655130]
#[test]
fn get_facing_answers_the_bearing_of_the_orientation() {
    // (case, orientation, bMirrorYAxis, facing)
    let cases = [
        (
            "(-1, 1) mirrored reads 135",
            Vec3::new(-1.0, 1.0, 0.0),
            1,
            bearing(0.75),
        ),
        (
            "(1, 1) mirrored reads -135",
            Vec3::new(1.0, 1.0, 0.0),
            1,
            bearing(-0.75),
        ),
        (
            "(-1, 1) with 0 reads the engine's 45",
            Vec3::new(-1.0, 1.0, 0.0),
            0,
            bearing(0.25),
        ),
        (
            "(-1, 1) with 2 reads the engine's 45",
            Vec3::new(-1.0, 1.0, 0.0),
            2,
            bearing(0.25),
        ),
        (
            "(-1, 1) with -1 reads the engine's 45",
            Vec3::new(-1.0, 1.0, 0.0),
            -1,
            bearing(0.25),
        ),
        (
            "(0, -1) unmirrored reads -180",
            Vec3::new(0.0, -1.0, 0.0),
            0,
            bearing(-1.0),
        ),
        ("(0, 1) mirrored reads -180", Vec3::new(0.0, 1.0, 0.0), 1, bearing(-1.0)),
        (
            "(-0, -1) unmirrored reads +180",
            Vec3::new(-0.0, -1.0, 0.0),
            0,
            bearing(1.0),
        ),
        (
            "tilted and long, the ground's bearing",
            Vec3::new(-2.0, 2.0, 5.0),
            0,
            bearing(0.25),
        ),
        (
            "tilted and long, mirrored",
            Vec3::new(-2.0, 2.0, -5.0),
            1,
            bearing(0.75),
        ),
        ("the engine's 30 mirrored reads 150", Vec3::from_angle(30.0), 1, 150.0),
    ];
    for (case, v, mirror, want) in cases {
        let f = get_facing_of(v, mirror);
        assert!((f - want).abs() < 1e-3, "{case}: {f}, not {want}");
    }
}

/// If the id names no `CCObject` (an id of nothing, OBJECT_INVALID, an area, the module, the party), then GetFacing
/// shall immediately answer -1.0. [GetFacing 0x00655090: -1.0 stored at 0x006550A9; GetObjectById 0x005D5BE0 at
/// 0x006550EF]
#[test]
fn get_facing_of_no_object_answers_minus_one() {
    for who in [Who::Missing, Who::Invalid, Who::Area, Who::Module, Who::Party] {
        let mut p = places();
        let id = p.id(who);
        if let Some(o) = p.w.get_mut(id) {
            o.orientation = Vec3::new(-1.0, 1.0, 0.0);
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

/// If a script command's argument cell is of another type or missing, then GetFacing, SetFacing, GetPosition and
/// GetAreaFromLocation shall immediately fail the script and push nothing. [GetFacing 0x00655090: 0x006550AE,
/// 0x006550DB; SetFacing 0x006551D0: 0x006551E4, 0x00655203, 0x00655225; GetPosition 0x00655400: 0x0065542C;
/// GetAreaFromLocation 0x00650F90: 0x00650FAE, `StackPopEngineStructure` 0x00A2F665, 0x00A2F67F; the stack put back by
/// `RunLoadedScript` 0x00A31DFA]
#[test]
fn a_failed_pop_fails_the_command_and_pushes_nothing() {
    let mut p = places();
    let c = p.c;
    let wait = p.cmd(COMMAND_WAIT, &[F(1.0)]).remove(0);
    // (case, command, arguments, cells as pushed, the last on top)
    let cases = [
        ("GetFacing, an int on top", GET_FACING, 2, vec![O(c), I(1)]),
        ("GetFacing, a float under", GET_FACING, 2, vec![F(1.0), O(c)]),
        ("GetFacing, an object for the int", GET_FACING, 2, vec![O(c), O(c)]),
        ("GetFacing, an empty stack", GET_FACING, 2, vec![]),
        (
            "SetFacing, an int for the object",
            SET_FACING,
            3,
            vec![I(1), F(0.0), I(1)],
        ),
        (
            "SetFacing, an object for the float",
            SET_FACING,
            3,
            vec![I(1), O(c), O(c)],
        ),
        (
            "SetFacing, a float for the int",
            SET_FACING,
            3,
            vec![F(1.0), F(0.0), O(c)],
        ),
        ("SetFacing, an empty stack", SET_FACING, 3, vec![]),
        ("GetPosition, an int on top", GET_POSITION, 1, vec![O(c), I(1)]),
        ("GetPosition, a float on top", GET_POSITION, 1, vec![O(c), F(1.0)]),
        ("GetPosition, an empty stack", GET_POSITION, 1, vec![]),
        (
            "GetAreaFromLocation, an object",
            GET_AREA_FROM_LOCATION,
            1,
            vec![I(9), O(c)],
        ),
        (
            "GetAreaFromLocation, a command",
            GET_AREA_FROM_LOCATION,
            1,
            vec![I(9), wait],
        ),
        (
            "GetAreaFromLocation, an int",
            GET_AREA_FROM_LOCATION,
            1,
            vec![I(9), I(1)],
        ),
        ("GetAreaFromLocation, an empty stack", GET_AREA_FROM_LOCATION, 1, vec![]),
    ];
    for (case, command, args, cells) in cases {
        let (ok, stack) = run(&mut p.w, c, command, args, &cells);
        assert!(!ok, "{case}");
        assert!(stack.is_empty(), "{case}: nothing pushed: {stack:?}");
    }
    // The order: GetFacing's int under the object, GetPosition's object on top, the cell under it untouched.
    p.w.get_mut(c).unwrap().orientation = Vec3::new(-1.0, 1.0, 0.0);
    p.w.get_mut(c).unwrap().position = Vec3::new(1.0, 2.0, 3.0);
    let (ok, stack) = run(&mut p.w, c, GET_FACING, 2, &[I(1), O(c)]);
    assert!(ok && (float(&stack) - bearing(0.75)).abs() < 1e-4, "{stack:?}");
    let (ok, stack) = run(&mut p.w, c, GET_POSITION, 1, &[I(9), O(c)]);
    assert!(ok, "{stack:?}");
    assert_eq!(stack, [I(9), F(1.0), F(2.0), F(3.0)]);
}

/// What an inactive creature's orientation is after SetFacing(c, facing, mirror), which stores the direction as it is.
fn set_facing_stored(facing: f32, mirror: i32) -> Vec3 {
    let mut p = places();
    let c = p.c;
    p.w.get_mut(c).unwrap().active = false;
    assert_eq!(p.cmd(SET_FACING, &[O(c), F(facing), I(mirror)]), [], "nothing pushed");
    p.w.get(c).unwrap().orientation
}

/// When a script sets an object's facing, SetFacing shall immediately hand on FromAngle of the float as given, its y
/// negated for bMirrorYAxis exactly 1, z 0: an inactive creature stores that direction. [SetFacing 0x006551D0:
/// FromAngle 0x004EAE30 at 0x0065523B, the `JNZ` at 0x00655248, 0x0065524E, the apply 0x00655170 at 0x00655272]
#[test]
fn set_facing_stores_from_angle_of_the_float() {
    // (case, facing, bMirrorYAxis, direction, tolerance)
    let mut cases = vec![
        ("mirrored 0 is south", 0.0, 1, Vec3::new(0.0, -1.0, 0.0), 1e-5),
        ("mirrored 90 is west", 90.0, 1, Vec3::new(-1.0, 0.0, 0.0), 1e-5),
        ("mirrored 180 is north", 180.0, 1, Vec3::new(0.0, 1.0, 0.0), 1e-5),
        (
            "mirrored 270 is mirrored -90",
            270.0,
            1,
            set_facing_stored(-90.0, 1),
            1e-5,
        ),
    ];
    for mirror in [0, 2, -1] {
        cases.push(("unmirrored 0 is north", 0.0, mirror, Vec3::new(0.0, 1.0, 0.0), 1e-5));
        cases.push((
            "unmirrored 90 is (-1, 0)",
            90.0,
            mirror,
            Vec3::new(-1.0, 0.0, 0.0),
            1e-5,
        ));
    }
    for a in [0.0_f32, 30.0, -170.0, 270.0, 1000.0, -725.5] {
        let from = Vec3::from_angle(a);
        cases.push(("as given, unmirrored, exactly", a, 0, from, 0.0));
        cases.push((
            "as given, mirrored, exactly",
            a,
            1,
            Vec3::new(from.x, -from.y, 0.0),
            0.0,
        ));
    }
    for (case, facing, mirror, want, tolerance) in cases {
        let got = set_facing_stored(facing, mirror);
        assert!(
            near3(got, want, tolerance),
            "{case} ({facing}, {mirror}): {got:?}, not {want:?}"
        );
    }
}

/// When a script sets an object's facing and asks it back with the same bMirrorYAxis, GetFacing shall immediately
/// answer the facing set, within 0.001, in -180..180. [SetFacing 0x006551D0, GetFacing 0x00655090]
#[test]
fn a_facing_set_reads_back() {
    // (case, facing, bMirrorYAxis)
    let cases = [
        ("-170 mirrored", -170.0, 1),
        ("-90 mirrored", -90.0, 1),
        ("30 mirrored", 30.0, 1),
        ("90 mirrored", 90.0, 1),
        ("179 mirrored", 179.0, 1),
        ("30 unmirrored", 30.0, 0),
        ("30 with 2", 30.0, 2),
        ("30 with -1", 30.0, -1),
    ];
    for (case, facing, mirror) in cases {
        for active in [true, false] {
            let mut p = places();
            let c = p.c;
            p.w.get_mut(c).unwrap().active = active;
            p.cmd(SET_FACING, &[O(c), F(facing), I(mirror)]);
            let back = float(&p.cmd(GET_FACING, &[O(c), I(mirror)]));
            assert!((back - facing).abs() < 1e-3, "{case}, active {active}: {back}");
        }
    }
}

/// When a script sets an active creature's facing, SetFacing shall immediately turn it on the ground to the direction:
/// its engine angle is the direction's. [SetFacing 0x006551D0: the apply 0x00655170 at 0x00655272]
#[test]
fn set_facing_turns_an_active_creature() {
    // (case, facing, bMirrorYAxis, the engine angle after)
    let cases = [
        ("unmirrored 45", 45.0, 0, 45.0),
        ("mirrored 45 is the engine's 135", 45.0, 1, 135.0),
        ("mirrored 270 is the engine's -90", 270.0, 1, -90.0),
        ("30 with 0", 30.0, 0, 30.0),
        ("30 with 2", 30.0, 2, 30.0),
        ("30 with -1", 30.0, -1, 30.0),
    ];
    for (case, facing, mirror, engine) in cases {
        let mut p = places();
        let c = p.c;
        assert!(p.w.get(c).unwrap().is_active());
        p.cmd(SET_FACING, &[O(c), F(facing), I(mirror)]);
        let got = p.w.get(c).unwrap().facing();
        assert!((got - engine).abs() < 1e-3, "{case}: {got}");
    }
    let mut p = places();
    let c = p.c;
    p.cmd(SET_FACING, &[O(c), F(0.0), I(1)]);
    assert!(
        (p.w.get(c).unwrap().facing().abs() - 180.0).abs() < 1e-3,
        "mirrored 0, south, the engine's 180"
    );
}

/// If the id names no `CCObject` (an id of nothing, OBJECT_INVALID, an area, the module), then SetFacing shall
/// immediately change no orientation and push nothing. [SetFacing 0x006551D0: GetObjectById 0x005D5BE0 at 0x00655263,
/// the test at 0x0065526A, 0 at 0x0065527A]
#[test]
fn set_facing_of_no_object_changes_nothing() {
    for who in [Who::Missing, Who::Invalid, Who::Area, Who::Module] {
        for active in [false, true] {
            let mut p = places();
            let (c, id) = (p.c, p.id(who));
            p.w.get_mut(c).unwrap().active = false;
            if let Some(o) = p.w.get_mut(id) {
                o.active = active;
            }
            let read = |w: &World| (w.get(c).unwrap().orientation, w.get(id).map(|o| o.orientation));
            let before = read(&p.w);
            assert_eq!(p.cmd(SET_FACING, &[O(id), F(90.0), I(0)]), [], "{who:?}");
            assert_eq!(read(&p.w), before, "{who:?} active {active}");
        }
    }
}

/// When a script asks an object's position, GetPosition shall immediately push a `CCObject`'s stored position as a
/// vector, and (0, 0, 0) for an area, the module, the party or an id of nothing. [GetPosition 0x00655400: zeros stored
/// at 0x00655409, GetGameObjectById at 0x0065544C, the slot +0x18 cast at 0x00655455, +0x120 at 0x00655477]
#[test]
fn get_position_answers_an_objects_position_or_zero() {
    let stored = Vec3::new(4.0, 5.0, 6.0);
    // (case, who, its stored position, the answer)
    let cases = [
        (
            "a creature",
            Who::C,
            Vec3::new(1.5, -2.0, 3.25),
            Vec3::new(1.5, -2.0, 3.25),
        ),
        (
            "a placeable",
            Who::Placeable,
            Vec3::new(-7.0, 8.0, -0.5),
            Vec3::new(-7.0, 8.0, -0.5),
        ),
        ("an area", Who::Area, stored, Vec3::ZERO),
        ("the module", Who::Module, stored, Vec3::ZERO),
        ("the party", Who::Party, stored, Vec3::ZERO),
        ("an id of nothing", Who::Missing, stored, Vec3::ZERO),
        ("OBJECT_INVALID", Who::Invalid, stored, Vec3::ZERO),
    ];
    for (case, who, at, answer) in cases {
        let mut p = places();
        let id = p.id(who);
        if let Some(o) = p.w.get_mut(id) {
            o.position = at;
        }
        assert_eq!(p.cmd(GET_POSITION, &[O(id)]), floats(answer), "{case}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// An event's locations, resources and script.

/// An event of a script's own type, its creator `creator`, held for a script, with `names` as its resources.
fn event_value(w: &mut World, creator: u32, names: &[&str]) -> Value {
    let mut e = EventData::new(SCRIPT_EVENT);
    e.creator = creator;
    e.resources = names.iter().map(|n| n.to_string()).collect();
    Functions::new(w).event_value(e)
}

/// SetEventLocation of a location in the creator's area at `position` at `index` on `ev`: the event it pushes.
fn set_event_vector(p: &mut Places, ev: Value, index: i32, position: Vec3) -> Value {
    let l = p.keep(faced(p.area, position, 0.0));
    p.cmd(SET_EVENT_LOCATION, &[ev, I(index), l]).remove(0)
}

/// When a script asks an event's location at an index, GetEventLocation shall immediately push one location at the
/// position SetEventLocation last stored at that index, or at the origin past the stored ones. [GetEventLocation
/// 0x00658470: 0x006584DE, the `JZ` at 0x006584F5, the `JLE` at 0x00658500, `GetVector` 0x00A59F10 at 0x00658503,
/// 0x00658561; SetEventLocation 0x006585F0, `CDataArrays::SetVector` 0x00A5A9B0: 0x00A5A9DD..0x00A5AA12, the `JC` at
/// 0x00A5AA1F, SetSize at 0x00A5AA28, the store at 0x00A5AA3C]
#[test]
fn get_event_location_answers_the_position_set_at_the_index() {
    let [a, b, c] = [
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 5.0, 6.0),
        Vec3::new(7.0, 8.0, 9.0),
    ];
    let replaced = Vec3::new(9.0, 8.0, 7.0);
    // (case, the sets in order, the index asked, the position answered)
    let cases: [(&str, &[(i32, Vec3)], i32, Vec3); 13] = [
        ("no vectors", &[], 0, Vec3::ZERO),
        ("the first set makes the list", &[(0, a)], 0, a),
        ("each index its own: 1", &[(0, a), (1, b)], 1, b),
        ("each index its own: 0", &[(0, a), (1, b)], 0, a),
        ("one past the end", &[(0, a)], 1, Vec3::ZERO),
        ("two past the end", &[(0, a)], 2, Vec3::ZERO),
        (
            "a set inside replaces that one",
            &[(0, a), (1, b), (2, c), (1, replaced)],
            1,
            replaced,
        ),
        (
            "a set inside keeps the one before",
            &[(0, a), (1, b), (2, c), (1, replaced)],
            0,
            a,
        ),
        (
            "a set inside keeps the one after",
            &[(0, a), (1, b), (2, c), (1, replaced)],
            2,
            c,
        ),
        ("a set past the end grows to it", &[(0, a), (1, b), (3, c)], 3, c),
        ("a set past the end keeps the first", &[(0, a), (1, b), (3, c)], 0, a),
        ("a set past the end keeps the second", &[(0, a), (1, b), (3, c)], 1, b),
        ("past the grown end", &[(0, a), (1, b), (3, c)], 4, Vec3::ZERO),
    ];
    for (case, sets, index, answer) in cases {
        let mut p = places();
        let mut ev = event_value(&mut p.w, p.c, &[]);
        for &(i, at) in sets {
            ev = set_event_vector(&mut p, ev, i, at);
        }
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(index)]);
        assert_eq!(got.len(), 1, "{case}: one location: {got:?}");
        assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &got), floats(answer), "{case}");
    }
}

/// When a script asks an event's location, GetEventLocation shall immediately give it the area its creator is in at the
/// call, and area 0 for a creator that is no `CCObject`. [GetEventLocation 0x00658470: GetObjectById 0x005D5BE0 at
/// 0x00658520, EDI cleared at 0x0065851E, +0x254 at 0x00658529; SetEventLocation 0x006585F0 copies x, y and z alone,
/// 0x0065864E..0x0065866B]
#[test]
fn get_event_location_is_in_the_creators_area_now() {
    // (case, creator, the location set's area, the creator moved to `there` after, the area answered)
    let cases = [
        ("the creator's area", Who::C, Who::Area, false, Who::Area),
        ("not the area of the location set", Who::C, Who::There, false, Who::Area),
        ("the creator's area after it moved", Who::C, Who::Area, true, Who::There),
    ];
    for (case, creator, set_in, moved, answer) in cases {
        let mut p = places();
        let creator = p.id(creator);
        let ev = event_value(&mut p.w, creator, &[]);
        let l = p.keep(faced(p.id(set_in), Vec3::new(3.0, 4.0, 5.0), 45.0));
        let ev = p.cmd(SET_EVENT_LOCATION, &[ev, I(0), l]).remove(0);
        if moved {
            p.w.put_in_area(p.c, p.there);
        }
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &got), [O(p.id(answer))], "{case}");
        assert_eq!(
            p.cmd(GET_POSITION_FROM_LOCATION, &got),
            floats(Vec3::new(3.0, 4.0, 5.0)),
            "{case}"
        );
    }
    for creator in [Who::Invalid, Who::Missing, Who::Module, Who::Area, Who::Party] {
        let mut p = places();
        let creator_id = p.id(creator);
        let ev = event_value(&mut p.w, creator_id, &[]);
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
        assert_eq!(
            p.cmd(GET_AREA_FROM_LOCATION, &got),
            [O(0)],
            "a creator {creator:?} gives area 0"
        );
    }
}

/// When a script asks an event's location, GetEventLocation shall immediately give it the empty orientation (0, 0, 0),
/// so it is valid only off the origin. [GetEventLocation 0x00658470: 0x00658577; IsLocationValid 0x0065AE20;
/// SetEventLocation 0x006585F0 keeps no orientation]
#[test]
fn an_event_location_has_the_empty_orientation() {
    // (case, a vector set at index 0 from a location with an orientation, valid)
    let cases = [
        ("at the origin", None, 0),
        ("at a stored vector", Some(Vec3::new(1.0, 2.0, 3.0)), 1),
    ];
    for (case, set, valid) in cases {
        let mut p = places();
        let mut ev = event_value(&mut p.w, p.c, &[]);
        if let Some(at) = set {
            let l = p.keep(faced(p.there, at, 0.0).with_vector(Vec3::X));
            ev = p.cmd(SET_EVENT_LOCATION, &[ev, I(0), l]).remove(0);
        }
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
        assert_eq!(p.cmd(GET_ORIENTATION_FROM_LOCATION, &got), floats(Vec3::ZERO), "{case}");
        assert_eq!(p.cmd(IS_LOCATION_VALID, &got), [I(valid)], "{case}");
        assert_eq!(
            p.cmd(GET_FACING_FROM_LOCATION, &got),
            [F(exe_degrees(-FRAC_PI_2))],
            "{case}"
        );
    }
}

/// When a script sets an event's location, SetEventLocation shall immediately push the event given with that vector set
/// and its type, creator, target, ints and objects as they were. [SetEventLocation 0x006585F0: 0x00658686]
#[test]
fn set_event_location_changes_only_the_vector() {
    let mut p = places();
    let c = p.c;
    let mut e = EventData::new(SCRIPT_EVENT);
    e.creator = c;
    e.target = c;
    e.ints = vec![4, 5];
    e.objects = vec![c];
    let ev = Functions::new(&mut p.w).event_value(e.clone());
    let ev = set_event_vector(&mut p, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    let mut got = event_of(&p.w, &ev);
    let at = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
    assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &at), floats(Vec3::new(1.0, 2.0, 3.0)));
    got.locations.clear();
    assert_eq!(got, e);
}

/// What GetEventResource answers at index 0 for an event holding `name` alone.
fn event_resource(name: &str) -> Value {
    let mut p = places();
    let ev = event_value(&mut p.w, p.c, &[name]);
    p.cmd(GET_EVENT_RESOURCE, &[ev, I(0)]).remove(0)
}

/// When a script asks an event's resource, GetEventResource shall immediately answer the name held where it is a
/// resource's name (the table's rows: its length, its characters, its last `.`), else the empty name. [GetEventResource
/// 0x00659090: `ECResMan::IsValidResourceName` 0x004C55F0 non-strict (the PUSH 0 at 0x00659137), 0x0065914F;
/// 0x004C55FE, 0x004C5604, 0x004C563C..0x004C569C]
#[test]
fn get_event_resource_answers_a_valid_resource_name_or_empty() {
    let at_most = format!("{}.nss", "a".repeat(28));
    let over = format!("{}.nss", "a".repeat(29));
    // (case, name, taken)
    let cases = [
        ("empty", "", false),
        ("32 characters", at_most.as_str(), true),
        ("33 characters", over.as_str(), false),
        ("letters, digits and the punctuation", "Az09_-() x.nss", true),
        ("lower and upper case", "abcxyz.ABC", true),
        ("a digit extension", "ZZ.019", true),
        ("brackets, a space, a dash", "(a) b-c_d.e", true),
        ("a slash", "a/b.nss", false),
        ("a bang", "a!.nss", false),
        ("a letter past ASCII", "é.nss", false),
        ("a backslash", "a\\b.nss", false),
        ("a plus", "a+b.nss", false),
        ("a tab", "a\t.nss", false),
        ("no dot", "rules_core", false),
        ("a dot at index 0 alone", ".nss", false),
        ("a dot at index 1", "a.nss", true),
        ("an empty extension", "a.", true),
        ("an extension of 1", "a.n", true),
        ("an extension of 4", "a.nsst", false),
        ("two dots, the last counts", "a.b.nss", true),
        ("a dot at 0 and a later one", ".a.nss", true),
        ("a long last extension", "a.nss.dlgx", false),
        ("a long extension before the last", "a.dlgx.nss", true),
        ("a script's file", "rules_core.ncs", true),
        ("three dots, a long last", "a.b.c.ncsx", false),
        ("a template's file", "x.utc", true),
    ];
    for (case, name, taken) in cases {
        let want = if taken { name } else { "" };
        assert_eq!(event_resource(name), Value::Resource(want.into()), "{case}");
    }
}

/// When a script asks an event's resource at an index, GetEventResource shall immediately push one resource, the name
/// at an index below the count, else the empty name, the index compared unsigned. [GetEventResource 0x00659090:
/// 0x006590DC, 0x0065910B, `StackPushResource` 0x00A2D890 at 0x0065915F; `CScriptEvent::GetResource` 0x0069C0F0: the
/// `JZ`s at 0x0069C116 and 0x0069C11D, the `JNC` at 0x0069C13D, `GetOrDefault` 0x0069BD60 at 0x0069C140]
#[test]
fn get_event_resource_answers_the_name_at_the_index() {
    let three: &[&str] = &["a.utc", "b.dlg", "c.nss"];
    let two: &[&str] = &["a.utc", "b.dlg"];
    // (case, names, index, answer)
    let cases: [(&str, &[&str], i32, &str); 14] = [
        ("the first", three, 0, "a.utc"),
        ("the second", three, 1, "b.dlg"),
        ("the last", three, 2, "c.nss"),
        ("at the count", two, 2, ""),
        ("past the count", two, 3, ""),
        ("-1", two, -1, ""),
        ("-2", two, -2, ""),
        ("the least int", two, i32::MIN, ""),
        ("the greatest int", two, i32::MAX, ""),
        ("none held, 0", &[], 0, ""),
        ("none held, 1", &[], 1, ""),
        ("none held, -1", &[], -1, ""),
        ("a refused name before a taken one", &["rules_core", "a.utc"], 0, ""),
        ("a taken name after a refused one", &["rules_core", "a.utc"], 1, "a.utc"),
    ];
    for (case, names, index, answer) in cases {
        let mut p = places();
        let ev = event_value(&mut p.w, p.c, names);
        let got = p.cmd(GET_EVENT_RESOURCE, &[ev, I(index)]);
        assert_eq!(got, [Value::Resource(answer.into())], "{case}");
    }
}

/// When a script sets an event's resource at an index, SetEventResource shall immediately push the event with the name
/// stored unchecked at the index, the list grown with empty names to reach it (emptied for -1). [SetEventResource
/// 0x006591D0: 0x0065921C, 0x0065924B, 0x0065925F, 0x00659288; 0x0069CF90, `std::vector::resize` 0x0069CC70]
#[test]
fn set_event_resource_stores_the_name_at_the_index() {
    let four: &[&str] = &["rules_core.ncs", "rules_core", "a.b.c.ncsx", "x.utc"];
    // (case, names held, index, name, names after)
    let cases: [(&str, &[&str], i32, &str, &[&str]); 9] = [
        ("replaces the one at 0", &["a.utc"], 0, "b.dlg", &["b.dlg"]),
        (
            "replaces inside",
            &["a.utc", "b.dlg", "c.nss"],
            1,
            "x.utc",
            &["a.utc", "x.utc", "c.nss"],
        ),
        (
            "past the count grows with empty names",
            &["a.utc"],
            3,
            "x.utc",
            &["a.utc", "", "", "x.utc"],
        ),
        ("at the count grows by one", &["a.utc"], 1, "y.utc", &["a.utc", "y.utc"]),
        ("none held grows", &[], 2, "z.utc", &["", "", "z.utc"]),
        ("-1 empties the list", &["a.utc", "b.dlg"], -1, "x.utc", &[]),
        ("-2 changes nothing", four, -2, "y.utc", four),
        (
            "a name no resource has, stored as given",
            &[],
            0,
            "rules_core",
            &["rules_core"],
        ),
        ("into the first of none", &[], 0, "a.utc", &["a.utc"]),
    ];
    for (case, names, index, name, after) in cases {
        let mut p = places();
        let ev = event_value(&mut p.w, p.c, names);
        let pushed = p.cmd(
            SET_EVENT_RESOURCE,
            &[ev.clone(), I(index), Value::Resource(name.into())],
        );
        assert_eq!(pushed.len(), 1, "{case}: one event: {pushed:?}");
        let set = event_of(&p.w, &pushed[0]);
        assert_eq!(set.kind, SCRIPT_EVENT, "{case}");
        assert_eq!(set.resources, after, "{case}");
        assert_eq!(
            event_of(&p.w, &ev).resources,
            names,
            "{case}: the event passed keeps its names"
        );
    }
    // Stored unchecked, a refused name reads back empty.
    let mut p = places();
    let ev = event_value(&mut p.w, p.c, &[]);
    let set = p.cmd(SET_EVENT_RESOURCE, &[ev, I(0), Value::Resource("rules_core".into())]);
    assert_eq!(
        p.cmd(GET_EVENT_RESOURCE, &[set[0].clone(), I(0)]),
        [Value::Resource("".into())]
    );
}

/// When a script sets an object's event script, SetEventScript shall immediately store the name cut at its first `.`,
/// for a `CCObject`, an area or the module, and push nothing. [SetEventScript 0x00658AA0: find at 0x00658B55, Left at
/// 0x00658B64, +0x26C at 0x00658BBF, the area's +0x38C at 0x00658BE2, the module's +0x1F8 at 0x00658BFC]
#[test]
fn set_event_script_stores_the_name_cut_at_its_first_dot() {
    // (case, object, name, script after)
    let cases = [
        ("a script's file", Who::C, "creature_core.ncs", "creature_core"),
        ("cut at the first dot", Who::C, "a.b.ncs", "a"),
        ("cut at the only dot", Who::C, "a.b", "a"),
        ("no dot, kept whole", Who::C, "my_script", "my_script"),
        ("empty clears it", Who::C, "", ""),
        ("an area", Who::Area, "area_core.ncs", "area_core"),
        ("the module", Who::Module, "module_core.ncs", "module_core"),
    ];
    for (case, who, name, after) in cases {
        let mut p = places();
        let id = p.id(who);
        p.w.get_mut(id).unwrap().script = "before".into();
        assert_eq!(
            p.cmd(SET_EVENT_SCRIPT, &[O(id), Value::Resource(name.into())]),
            [],
            "{case}"
        );
        assert_eq!(p.w.get(id).unwrap().script, after, "{case}");
    }
}

/// If the object is none of a `CCObject`, an area or the module (the party, a world map, a pin, an id of nothing), then
/// SetEventScript shall immediately change no script and push nothing. [SetEventScript 0x00658AA0: the `JZ` at
/// 0x00658B9A, the `JNZ` at 0x00658BEC]
#[test]
fn set_event_script_of_what_holds_no_script_changes_nothing() {
    for who in [Who::PartyObject, Who::Map, Who::Pin, Who::Missing] {
        let mut p = places();
        let id = p.id(who);
        for o in [p.party_object, p.map, p.pin, p.c] {
            p.w.get_mut(o).unwrap().script = "kept".into();
        }
        assert_eq!(
            p.cmd(SET_EVENT_SCRIPT, &[O(id), Value::Resource("other.ncs".into())]),
            [],
            "{who:?}"
        );
        for o in [p.party_object, p.map, p.pin, p.c] {
            assert_eq!(p.w.get(o).unwrap().script, "kept", "{who:?}: {o:#x}");
        }
    }
}

/// After SetEventScript, an event queued before it with no script of its own shall run the new script when delivered,
/// the name not checked to exist. [SetEventScript 0x00658AA0; `RunEventScript` 0x00698960 reads +0x26C at the delivery]
#[test]
fn an_event_queued_before_set_event_script_runs_the_new_script() {
    let mut p = places();
    let c = p.c;
    let ev = event_value(&mut p.w, c, &[]);
    p.cmd(DELAY_EVENT, &[F(0.0), O(c), ev, Value::String("".into())]);
    p.cmd(SET_EVENT_SCRIPT, &[O(c), Value::Resource("no_such_script.ncs".into())]);
    let queued = p.w.next_given().expect("the event is queued");
    let own = queued.script.as_deref();
    assert_eq!(event_script(&p.w, None, c, queued.event.kind, own), "no_such_script");
}

// ---------------------------------------------------------------------------------------------------------------------
// The event listeners.

/// One step of a listeners' case row.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// RegisterEventListener(target, listener, type).
    Register(Who, Who, i32),
    /// UnregisterEventListener(target, listener, type).
    Unregister(Who, Who, i32),
    /// The listener put on the target's list directly, past RegisterEventListener's type filter.
    Listen(Who, Who, i32),
}

/// The steps of a listeners' case row run in order, each pushing nothing; then each check of a target, a type and its
/// listeners in order.
fn listeners_case(case: &str, acts: &[Act], checks: &[(Who, i32, &[Who])]) {
    let mut p = places();
    for &act in acts {
        let (command, target, listener, kind) = match act {
            Act::Register(t, l, k) => (REGISTER_EVENT_LISTENER, t, l, k),
            Act::Unregister(t, l, k) => (UNREGISTER_EVENT_LISTENER, t, l, k),
            Act::Listen(t, l, k) => {
                let (t, l) = (p.id(t), p.id(l));
                p.w.listen(t, l, k);
                continue;
            }
        };
        let (t, l) = (p.id(target), p.id(listener));
        assert_eq!(
            p.cmd(command, &[O(t), O(l), I(kind)]),
            [],
            "{case}: {act:?} pushes nothing"
        );
    }
    for &(target, kind, want) in checks {
        let want: Vec<u32> = want.iter().map(|&w| p.id(w)).collect();
        assert_eq!(
            p.w.listeners_of(p.id(target), kind),
            want,
            "{case}: {target:?}'s type {kind}"
        );
    }
}

/// When a script registers a listener on a `CCObject`, an area or the module for a type below 105 but LISTENER's,
/// RegisterEventListener shall immediately append it, unchecked, to the target's list of that type.
/// [RegisterEventListener 0x00658DB0: 0x00658DBE, 0x00658DDD, 0x00658DF0, the `JZ` at 0x00658DFF, the signed `JGE` at
/// 0x00658E08, GetGameObjectById 0x005D5840 at 0x00658E1A and the `JZ` at 0x00658E23, the `JNZ` at 0x00658E81;
/// `CCObject::RegisterEventListener` 0x0069B270; `CCArea::RegisterEventListener` 0x00682930: 0x0068299E, the `JL` at
/// 0x006829DD, 0x00682A30; the module's 0x00601D00]
#[test]
fn register_event_listener_appends_the_listener_to_the_targets_type() {
    use Act::Register as R;
    use Who::*;
    // (case, steps, checks: target, type, listeners)
    let cases: [(&str, &[Act], &[(Who, i32, &[Who])]); 15] = [
        (
            "on a creature, its type alone",
            &[R(C, Placeable, HEARD)],
            &[(C, HEARD, &[Placeable]), (Placeable, HEARD, &[]), (C, 13, &[])],
        ),
        (
            "EVENT_TYPE_LISTENER is never registered",
            &[R(C, Placeable, LISTENER)],
            &[(C, LISTENER, &[])],
        ),
        ("105 is ignored", &[R(C, Placeable, 105)], &[(C, 105, &[])]),
        (
            "a script's type is ignored",
            &[R(C, Placeable, 1000)],
            &[(C, 1000, &[])],
        ),
        ("104 is taken", &[R(C, Placeable, 104)], &[(C, 104, &[Placeable])]),
        (
            "a negative type passes the signed test",
            &[R(C, Placeable, -1)],
            &[(C, -1, &[Placeable])],
        ),
        (
            "an area and the module",
            &[R(Area, C, HEARD), R(Module, C, HEARD)],
            &[(Area, HEARD, &[C]), (Module, HEARD, &[C])],
        ),
        ("the party", &[R(Party, C, HEARD)], &[(Party, HEARD, &[])]),
        ("a world map", &[R(Map, C, HEARD)], &[(Map, HEARD, &[])]),
        ("a pin", &[R(Pin, C, HEARD)], &[(Pin, HEARD, &[])]),
        ("an id of nothing", &[R(Missing, C, HEARD)], &[(Missing, HEARD, &[])]),
        (
            "a listener of no object, twice",
            &[R(C, Missing, HEARD), R(C, Missing, HEARD)],
            &[(C, HEARD, &[Missing, Missing])],
        ),
        (
            "an area's in registration order",
            &[R(Area, L2, 5), R(Area, L0, 5), R(Area, L1, 5)],
            &[(Area, 5, &[L2, L0, L1])],
        ),
        (
            "an area keeps copies and any id",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Area, L0, 5),
                R(Area, Area, 5),
                R(Area, Missing, 5),
            ],
            &[(Area, 5, &[L0, L1, L0, Area, Missing])],
        ),
        (
            "an area's record per type",
            &[
                R(Area, L0, 9),
                R(Area, L1, 2),
                R(Area, L2, 5),
                R(Area, L2, 9),
                R(Area, L0, 2),
            ],
            &[
                (Area, 9, &[L0, L2]),
                (Area, 2, &[L1, L0]),
                (Area, 5, &[L2]),
                (Area, 7, &[]),
            ],
        ),
    ];
    for (case, acts, checks) in cases {
        listeners_case(case, acts, checks);
    }
}

/// When a script unregisters a listener from a `CCObject`, an area or the module, UnregisterEventListener shall
/// immediately remove every copy of it from the target's list of that type, any type, the others kept in order.
/// [UnregisterEventListener 0x00658F20: 0x00658F2E, 0x00658F4D, 0x00658F60, the `JZ` at 0x00658F7E, slot +0x18 at
/// 0x00658F87, 0x00658FA2, 0x00658FB3, 0x00658FCC, 0x00658FDA, the `JNZ` at 0x00658FDC, 0x00658FF3; `CCObject::
/// UnregisterEventListener` 0x006983A0, 0x00697350; `CCArea::UnregisterEventListener` 0x0067FAF0: the `JZ` at
/// 0x0067FAFC, `Core::VectorRemoveValue` 0x004E9640 at 0x0067FB0E; `CCModule::UnregisterEventListener` 0x005FFD50]
#[test]
fn unregister_event_listener_removes_every_copy_from_the_targets_type() {
    use Act::{Listen as L, Register as R, Unregister as U};
    use Who::*;
    // (case, steps, checks: target, type, listeners)
    let cases: [(&str, &[Act], &[(Who, i32, &[Who])]); 13] = [
        (
            "every copy goes, the rest in order",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Area, L0, 5),
                R(Area, L2, 5),
                R(Area, L1, 5),
                U(Area, L0, 5),
            ],
            &[(Area, 5, &[L1, L2, L1])],
        ),
        (
            "emptied one by one",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Area, L0, 5),
                R(Area, L2, 5),
                R(Area, L1, 5),
                U(Area, L0, 5),
                U(Area, L1, 5),
                U(Area, L2, 5),
            ],
            &[(Area, 5, &[])],
        ),
        (
            "an emptied record is appended to again",
            &[R(Area, L0, 5), U(Area, L0, 5), R(Area, L1, 5), R(Area, L0, 5)],
            &[(Area, 5, &[L1, L0])],
        ),
        ("no record of the type", &[U(Area, L0, 5)], &[(Area, 5, &[])]),
        (
            "a listener the record does not hold",
            &[R(Area, L0, 5), R(Area, L1, 5), U(Area, L2, 5), U(Area, Invalid, 5)],
            &[(Area, 5, &[L0, L1])],
        ),
        (
            "only its type on its area",
            &[
                R(Area, L0, 5),
                R(Area, L0, 6),
                R(Area, L1, 6),
                R(There, L0, 5),
                U(Area, L0, 5),
            ],
            &[(Area, 5, &[]), (Area, 6, &[L0, L1]), (There, 5, &[L0])],
        ),
        (
            "the target popped first, then the listener",
            &[R(Area, L1, 5), R(L1, Area, 5), U(Area, L1, 5)],
            &[(Area, 5, &[]), (L1, 5, &[Area])],
        ),
        (
            "a creature loses every copy",
            &[R(L0, L1, 5), R(L0, L2, 5), R(L0, L1, 5), U(L0, L1, 5)],
            &[(L0, 5, &[L2])],
        ),
        (
            "the module's alone",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Module, L0, 5),
                R(Module, L1, 5),
                U(Module, L0, 5),
            ],
            &[(Module, 5, &[L1]), (Area, 5, &[L0, L1])],
        ),
        (
            "an area's alone",
            &[R(Area, L0, 5), R(Area, L1, 5), R(Module, L0, 5), U(Area, L0, 5)],
            &[(Area, 5, &[L1]), (Module, 5, &[L0])],
        ),
        (
            "a creature's type alone",
            &[R(L0, L1, 5), R(L0, L2, 5), R(L0, L1, 6), U(L0, L1, 5)],
            &[(L0, 5, &[L2]), (L0, 6, &[L1])],
        ),
        (
            "no type filter",
            &[
                L(L0, L1, LISTENER),
                L(L0, L1, 0x69),
                L(L0, L1, 1000),
                L(L0, L1, -1),
                U(L0, L1, LISTENER),
                U(L0, L1, 0x69),
                U(L0, L1, 1000),
                U(L0, L1, -1),
            ],
            &[(L0, LISTENER, &[]), (L0, 0x69, &[]), (L0, 1000, &[]), (L0, -1, &[])],
        ),
        (
            "the party, an id of nothing, none",
            &[
                R(Area, L1, 5),
                R(PartyObject, L1, 5),
                U(PartyObject, L1, 5),
                U(Missing, L1, 5),
                U(Invalid, L1, 5),
            ],
            &[(PartyObject, 5, &[]), (Area, 5, &[L1])],
        ),
    ];
    for (case, acts, checks) in cases {
        listeners_case(case, acts, checks);
    }
}

/// When a script enables or disables an event type on a `CCObject`, an area or the module, EnableEvent shall
/// immediately hold back that type alone on that object for bEnable 0 and let it through for any other bEnable.
/// [EnableEvent 0x00658CC0: 0x00658CCE, 0x00658CEC, 0x00658D00, the `JZ` at 0x00658D1E, the `JNZ` at 0x00658D7C;
/// `CCObject::SetEventEnabled` 0x00698C00, the insert 0x00600E40, the erase 0x006010C0, `IsEventEnabled` 0x00698490;
/// the area's 0x00681750; `CCModule::SetEventEnabled` 0x00601610, `IsEventEnabled` 0x005FFE90]
#[test]
fn enable_event_holds_back_the_type_on_the_object() {
    use Who::*;
    // (case, EnableEvent calls: object, bEnable, type; checks: object, type, held back)
    let cases: [(&str, &[(Who, i32, i32)], &[(Who, i32, bool)]); 15] = [
        ("0 switches a type off", &[(C, 0, HEARD)], &[(C, HEARD, true)]),
        (
            "1 switches it on, after two offs",
            &[(C, 0, HEARD), (C, 0, HEARD), (C, 1, HEARD)],
            &[(C, HEARD, false)],
        ),
        (
            "2 switches it on",
            &[(C, 0, HEARD), (C, 0, HEARD), (C, 2, HEARD)],
            &[(C, HEARD, false)],
        ),
        (
            "-1 switches it on",
            &[(C, 0, HEARD), (C, 0, HEARD), (C, -1, HEARD)],
            &[(C, HEARD, false)],
        ),
        (
            "the flag popped before the type: 7 on type 0",
            &[(C, 7, 0)],
            &[(C, 0, false), (C, 7, false)],
        ),
        (
            "the flag popped before the type: 0 on type 7",
            &[(C, 0, 7)],
            &[(C, 7, true), (C, 0, false)],
        ),
        ("an area off", &[(Area, 0, SCRIPT_EVENT)], &[(Area, SCRIPT_EVENT, true)]),
        (
            "an area on again",
            &[(Area, 0, SCRIPT_EVENT), (Area, 1, SCRIPT_EVENT)],
            &[(Area, SCRIPT_EVENT, false)],
        ),
        (
            "the module off",
            &[(Module, 0, SCRIPT_EVENT)],
            &[(Module, SCRIPT_EVENT, true)],
        ),
        (
            "the module on again",
            &[(Module, 0, SCRIPT_EVENT), (Module, 1, SCRIPT_EVENT)],
            &[(Module, SCRIPT_EVENT, false)],
        ),
        (
            "the party, a map, a pin: nothing",
            &[(Party, 0, HEARD), (Map, 0, HEARD), (Pin, 0, HEARD)],
            &[(Party, HEARD, false), (Map, HEARD, false), (Pin, HEARD, false)],
        ),
        (
            "an id of nothing: nothing, the caller neither",
            &[(Missing, 0, HEARD)],
            &[(Missing, HEARD, false), (C, HEARD, false)],
        ),
        (
            "that type on that object alone",
            &[(C, 0, HEARD)],
            &[(C, HEARD - 1, false), (C, HEARD + 1, false), (Placeable, HEARD, false)],
        ),
        (
            "a negative type, off and on, another kept off",
            &[(C, 0, HEARD), (C, 0, -5), (C, 1, -5)],
            &[(C, -5, false), (C, HEARD, true)],
        ),
        (
            "a script's type, off",
            &[(C, 0, HEARD), (C, 0, 1000)],
            &[(C, 1000, true), (C, HEARD, true)],
        ),
    ];
    for (case, calls, checks) in cases {
        let mut p = places();
        for &(who, enable, kind) in calls {
            let id = p.id(who);
            assert_eq!(
                p.cmd(ENABLEV_EVENT, &[O(id), I(enable), I(kind)]),
                [],
                "{case}: pushes nothing"
            );
        }
        for &(who, kind, held) in checks {
            assert_eq!(gated(&p.w, p.id(who), kind), held, "{case}: {who:?}'s type {kind}");
        }
    }
}
