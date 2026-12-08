use crate::game::commands::script_commands::location_value;
use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_POSITION_FROM_LOCATION,
    LOCATION, SET_LOCATION_AREA, SET_LOCATION_FACING, SET_LOCATION_ORIENTATION, SET_LOCATION_POSITION,
};
use crate::scripting::contract_tests::{Given, Ran, calling, run_given};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::script_commands::{
    SET_LOCATION_FACING_Y_SCALE, set_location_facing, set_location_orientation,
};
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

mod safety;

/// Fixture: the int a test pushes beneath a command's arguments, to see it kept.
pub(crate) const BENEATH: i32 = 5;

/// `command` run by the hero with the count `count` over `cells` (the first on top) above [`BENEATH`], the tables
/// `tables` where given: what the run left.
pub(crate) fn run_over(w: &mut World, command: u16, count: u8, cells: &[Value], tables: Option<&dyn Data>) -> Ran {
    let cells: Vec<Value> = cells.iter().cloned().chain([I(BENEATH)]).collect();
    let mut ops = calling(command, count, &cells);
    ops.push(Op::Retn);
    let hero = w.hero();
    run_given(
        w,
        hero,
        ops,
        Given {
            tables,
            ..Given::default()
        },
    )
}

/// [`run_over`] with no tables: the stack it left, none where the run failed.
pub(crate) fn over(w: &mut World, command: u16, count: u8, cells: &[Value]) -> Option<Vec<Value>> {
    let ran = run_over(w, command, count, cells, None);
    ran.ok().then_some(ran.stack)
}

/// The location a cell holds, none for the null location.
pub(crate) fn held_or_null(v: &Value) -> Option<Location> {
    match v {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            data,
        }) => match data.as_deref() {
            None => None,
            Some(EngineData::Location(l)) => Some(*l),
            Some(other) => panic!("a location cell holding {other:?}"),
        },
        other => panic!("not a location: {other:?}"),
    }
}

/// The location a cell holds, the null one failing the test.
pub(crate) fn held(v: &Value) -> Location {
    held_or_null(v).expect("a location, not the null one")
}

/// A location in `area` at (1, 2, 3), facing 30, its orientation tilted.
pub(crate) fn given(area: u32) -> Location {
    Location {
        area,
        position: Vec3::new(1.0, 2.0, 3.0),
        facing: 30.0,
        orientation: Some(Vec3::new(0.0, 0.6, 0.8)),
    }
}

/// The SetLocationOrientation tests' location: [`given`]'s with no orientation set, so the stored vector can only
/// be the command's.
fn unoriented(area: u32) -> Location {
    Location {
        orientation: None,
        ..given(area)
    }
}

fn floats(v: Vec3) -> [Value; 3] {
    [F(v.x), F(v.y), F(v.z)]
}

/// [`BENEATH`], then `under`, then `Location(area, at, facing)`, then each of `commands` (a command and its count),
/// as the hero's script runs them over `host`: the stack it leaves.
fn location_then(
    w: &mut World,
    under: &[Value],
    (area, at, facing): (u32, Vec3, f32),
    commands: &[(u16, u8)],
    host: Option<&dyn Data>,
) -> Vec<Value> {
    let mut ops: Vec<Op> = [I(BENEATH)].iter().chain(under).cloned().map(Op::Const).collect();
    ops.extend([facing, at.x, at.y, at.z].map(|f| Op::Const(F(f))));
    ops.extend(calling(LOCATION, 3, &[O(area)]));
    ops.extend(commands.iter().map(|&(command, args)| Op::Action { command, args }));
    ops.push(Op::Retn);
    let hero = w.hero();
    let given = Given {
        tables: host,
        ..Given::default()
    };
    let ran = run_given(w, hero, ops, given);
    assert!(ran.ok(), "{:?}", ran.result);
    ran.stack
}

// `ScriptCommand::SETLOCATIONAREA` (0x00651000): the location popped, then the object; the object's id stored at
// the location's +0x20 (0x00651046) and the location pushed back (0x00651055).

/// `read(SetLocationArea(Location(area, at, facing), to))` as a script runs it, or `read(Location(area, at,
/// facing))` with no `to`: the stack it leaves.
fn area_read(w: &mut World, (area, at, facing): (u32, Vec3, f32), to: Option<u32>, read: u16) -> Vec<Value> {
    let under: Vec<Value> = to.into_iter().map(O).collect();
    let mut commands = Vec::new();
    if to.is_some() {
        commands.push((SET_LOCATION_AREA, 2));
    }
    commands.push((read, 1));
    location_then(w, &under, (area, at, facing), &commands, None)
}

/// 0x00651042-0x00651046: the location comes back in the area of the object popped after it, the id stored with no
/// lookup, so one that is no area, or OBJECT_INVALID, is kept as given.
#[test]
fn set_location_area_0x00651000_puts_the_location_in_the_object_given_unchecked() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let l = (area, Vec3::new(1.0, 2.0, 3.0), 45.0);
    for to in [other, c, OBJECT_INVALID, 0x7777] {
        let got = area_read(&mut w, l, Some(to), GET_AREA_FROM_LOCATION);
        assert_eq!(got, [I(BENEATH), O(to)], "{to:#x}");
    }
}

/// 0x00651046 writes +0x20 alone: the position, the orientation and the facing are the location's as given.
#[test]
fn set_location_area_0x00651000_keeps_position_orientation_and_facing() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
    let l = (area, Vec3::new(4.0, -5.0, 6.5), 30.0);
    for read in [
        GET_POSITION_FROM_LOCATION,
        GET_ORIENTATION_FROM_LOCATION,
        GET_FACING_FROM_LOCATION,
    ] {
        let before = area_read(&mut w, l, None, read);
        let after = area_read(&mut w, l, Some(other), read);
        assert_eq!(after, before, "command {read}");
    }
}

/// 0x0065101E: a first argument that is not a location fails the call (0xFFFFFD81).
#[test]
fn set_location_area_0x00651000_fails_on_a_non_location() {
    let (mut w, area) = world();
    assert!(over(&mut w, SET_LOCATION_AREA, 2, &[I(1), O(area)]).is_none());
}

// `ScriptCommand::SETLOCATIONPOSITION` (0x0065B580): the location popped (0x0065B5AD), then the vector
// (0x0065B5CD); the vector copied over the location's position (0x0065B5DA..0x0065B5DF) and the location pushed
// back (0x0065B5EF).

/// SetLocationPosition(l, v) run by the hero: the location it pushes.
fn set_location_position(w: &mut World, l: Location, v: Vec3) -> Location {
    let hero = w.hero();
    // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
    let cells = [location_value(l), F(v.z), F(v.y), F(v.x)];
    match &crate::test_support::call_counted(w, hero, SET_LOCATION_POSITION, &cells, 2)[..] {
        [cell] => held(cell),
        s => panic!("{s:?}"),
    }
}

/// 0x0065B5DA..0x0065B5DF: the position is the vector as given, with no normalizing or snapping, whatever it was.
/// The copy writes the position alone (offsets 0..0xC) before the push at 0x0065B5EF: the area, the facing and the
/// orientation come back as given, an area that is none or no object's too.
#[test]
fn set_location_position_0x0065b580_takes_the_vector_as_given_and_keeps_the_rest() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
    for l in [given(area), given(other), given(OBJECT_INVALID), Location::empty()] {
        for v in [Vec3::new(10.5, -20.25, 7.0), Vec3::ZERO, Vec3::new(-1e6, 1e-6, -3.5)] {
            let got = set_location_position(&mut w, l, v);
            assert_eq!(got, Location { position: v, ..l }, "{v:?}");
        }
    }
}

/// 0x0065B5AD then 0x0065B5CD: the location is popped first, then the vector, and one location is pushed with the
/// stack below left alone (0x0065B5EF).
#[test]
fn set_location_position_0x0065b580_pops_the_location_then_the_vector() {
    let (mut w, area) = world();
    let l = location_value(given(area));
    let stack = over(&mut w, SET_LOCATION_POSITION, 2, &[l, F(3.0), F(2.0), F(9.0)]).unwrap();
    match &stack[..] {
        [I(BENEATH), got] => assert_eq!(held(got).position, Vec3::new(9.0, 2.0, 3.0)),
        s => panic!("{s:?}"),
    }
}

/// A pop that fails fails the call: a top of the stack that is no location fails the location's pop (0x0065B5B4),
/// the vector where the location belongs too; and a vector's pop that fails (0x0065B5D4), whichever of its cells is
/// no float.
#[test]
fn set_location_position_0x0065b580_fails_on_a_pop_that_fails() {
    let (mut w, area) = world();
    let l = location_value(given(area));
    for cells in [
        vec![F(3.0), F(2.0), F(9.0), l.clone()],
        vec![I(1), F(3.0), F(2.0), F(9.0)],
        vec![l.clone(), I(1), F(2.0), F(9.0)],
        vec![l.clone(), F(3.0), F(2.0), I(9)],
        vec![l],
    ] {
        assert!(over(&mut w, SET_LOCATION_POSITION, 2, &cells).is_none(), "{cells:?}");
    }
}

/// The location pushed is a copy (0x0065B5EF pushes the popped copy): the handle given still holds the old
/// position.
#[test]
fn set_location_position_0x0065b580_leaves_the_location_given_unchanged() {
    let (mut w, area) = world();
    let hero = w.hero();
    let l = location_value(given(area));
    let cells = [l.clone(), F(70.0), F(60.0), F(50.0)];
    crate::test_support::call_counted(&mut w, hero, SET_LOCATION_POSITION, &cells, 2);
    assert_eq!(held(&l), given(area));
}

// `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0): the location popped (0x0065B70F), then the float (0x0065B72F);
// the orientation (+0x10) made `Vector3::FromAngle(a)` with its y times -1 (0x0065B74E) and the location pushed
// back (0x0065B775).

/// 0x0065B745 then 0x0065B74E: the orientation is `FromAngle(a)` (its x as it is) with its y times
/// [`SET_LOCATION_FACING_Y_SCALE`], (-sin a, -cos a, 0): script facing 0 is south, 90 west, 180 north, 270 east.
#[test]
fn set_location_facing_0x0065b6f0_is_from_angle_with_its_y_mirrored() {
    for a in [0.0f32, 37.5, 90.0, 180.0, 270.0, -45.0, 400.0] {
        let v = set_location_facing(given(7), a).vector();
        let e = Vec3::from_angle(a);
        assert_eq!(v.x, e.x, "{a}");
        assert_eq!(v.y, e.y * SET_LOCATION_FACING_Y_SCALE, "{a}");
    }
    // FromAngle's factor (the double at 0x00AF14C0) is a little under pi / 180: a quarter turn's cosine is 1.2e-6,
    // not 0.
    let near = |v: Vec3, x: f32, y: f32| (v.x - x).abs() < 1e-5 && (v.y - y).abs() < 1e-5;
    assert!(near(set_location_facing(given(7), 0.0).vector(), 0.0, -1.0));
    assert!(near(set_location_facing(given(7), 90.0).vector(), -1.0, 0.0));
    assert!(near(set_location_facing(given(7), 180.0).vector(), 0.0, 1.0));
    assert!(near(set_location_facing(given(7), 270.0).vector(), 1.0, 0.0));
}

/// FromAngle's z is 0 (0x004EAE76) and the 16 bytes at +0x10 are written whole (0x0065B764): a tilted orientation,
/// and the empty one of the default location, come back flat and unit. Only +0x10 is written before the push: the
/// position and the area are the location's as given.
#[test]
fn set_location_facing_0x0065b6f0_drops_the_orientations_z_and_keeps_position_and_area() {
    for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
        let got = set_location_facing(l, 37.5);
        let v = got.vector();
        assert_eq!(v.z, 0.0);
        assert!((v.x * v.x + v.y * v.y - 1.0).abs() < 1e-6, "{v:?}");
        assert_eq!((got.position, got.area), (l.position, l.area));
    }
}

/// Through the script: GetOrientationFromLocation (0x0065B7B0, the vector raw) reads the vector the handler stored.
#[test]
fn set_location_facing_0x0065b6f0_is_read_back_by_get_orientation_from_location() {
    let (mut w, area) = world();
    let hero = w.hero();
    let l = location_value(given(area));
    let out = call(&mut w, hero, SET_LOCATION_FACING, &[l, F(37.5)]);
    let v = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
    assert_eq!(v, floats(set_location_facing(given(area), 37.5).vector()));
    // GetFacingFromLocation (0x0065B630) mirrors the y back: the script facing given.
    let facing = crate::game::commands::get_facing_from_location(&held(&out[0]));
    assert!((facing - 37.5).abs() < 1e-4, "{facing}");
}

/// 0x0065B70F then 0x0065B72F: the location first, then the float, one location pushed and the stack below kept;
/// the float on top fails the location's pop (0x0065B716), an int where the float is fails its pop (0x0065B736).
#[test]
fn set_location_facing_0x0065b6f0_pops_the_location_then_the_float() {
    let (mut w, area) = world();
    let l = location_value(given(area));
    let stack = over(&mut w, SET_LOCATION_FACING, 2, &[l.clone(), F(90.0)]).unwrap();
    match &stack[..] {
        [I(BENEATH), got] => assert_eq!(held(got), set_location_facing(given(area), 90.0)),
        s => panic!("{s:?}"),
    }
    assert!(over(&mut w, SET_LOCATION_FACING, 2, &[F(90.0), l.clone()]).is_none());
    assert!(over(&mut w, SET_LOCATION_FACING, 2, &[l, I(90)]).is_none());
}

// `ScriptCommand::GETORIENTATIONFROMLOCATION` (0x0065B7B0): the location popped (0x0065B7DD) and its orientation
// vector (+0x10..+0x18) pushed as it is held (StackPushVector at 0x0065B820).

/// 0x0065B7F6..0x0065B812: the vector as held, neither normalized nor flattened: a tilted one keeps its z, a long
/// one its length, and SetLocationFacing's (-sin a, -cos a, 0) comes back bit for bit. No Normalize between the
/// copy and the push: the default location's empty orientation is (0, 0, 0), not (1, 0, 0).
#[test]
fn get_orientation_from_location_0x0065b7b0_gives_the_vector_as_held() {
    let (mut w, area) = world();
    let hero = w.hero();
    let mut read = |l: Location| call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[location_value(l)]);
    for v in [
        Vec3::new(0.0, 0.6, 0.8),
        Vec3::new(3.0, -4.0, 12.0),
        Vec3::new(0.0, 0.0, 1.0),
    ] {
        let l = Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            ..Location::default()
        }
        .with_vector(v);
        assert_eq!(read(l), floats(v), "{v:?}");
    }
    let faced = set_location_facing(Location::empty(), 37.5);
    let held = faced.orientation.expect("SetLocationFacing keeps its vector");
    assert_eq!(read(faced), floats(held));
    assert_eq!(read(Location::empty()), floats(Vec3::ZERO));
}

/// 0x0065B7DD then 0x0065B820: one location popped, three floats x, y, z pushed, the stack below kept; a value that
/// is not a location fails the pop and the call (0x0065B7E4).
#[test]
fn get_orientation_from_location_0x0065b7b0_pops_a_location_and_pushes_a_vector() {
    let (mut w, area) = world();
    let v = Vec3::new(0.25, -0.5, 0.75);
    let l = location_value(
        Location {
            area,
            ..Location::default()
        }
        .with_vector(v),
    );
    let stack = over(&mut w, GET_ORIENTATION_FROM_LOCATION, 1, &[l]).unwrap();
    assert_eq!(stack, [I(BENEATH), F(v.x), F(v.y), F(v.z)]);
    assert!(over(&mut w, GET_ORIENTATION_FROM_LOCATION, 1, &[F(1.0)]).is_none());
    assert!(over(&mut w, GET_ORIENTATION_FROM_LOCATION, 1, &[O(area)]).is_none());
}

// `ScriptCommand::SETLOCATIONORIENTATION` (0x0065B860): the location popped (0x0065B88D), then the vector
// (0x0065B8AD); the vector made unit (`Vector3::Normalized`, 0x0065B8C0) stored as the orientation (0x0065B8D1) and
// the location pushed back.

/// 0x0065B8C0..0x0065B8D1: the orientation is `Vector3::Normalized` of the vector, bit for bit: a z kept, the
/// length not, a flat vector stored as its own unit vector. Only +0x10 is written (0x0065B8D1) before the push: the
/// position and the area are the location's as given.
#[test]
fn set_location_orientation_0x0065b860_stores_the_vector_normalized() {
    for v in [
        Vec3::new(0.0, 3.0, 4.0),
        Vec3::new(2.0, -1.0, 0.0),
        Vec3::new(-7.0, 0.5, 2.0),
        Vec3::new(0.0, 0.0, 5.0),
    ] {
        let got = set_location_orientation(unoriented(7), v).vector();
        assert_eq!(got, v.normalized(), "{v:?}");
        assert!((got.length_squared() - 1.0).abs() < 1e-6, "{v:?}");
    }
    let tilted = set_location_orientation(unoriented(7), Vec3::new(0.0, 3.0, 4.0)).vector();
    assert_eq!(tilted, Vec3::new(0.0, 0.6, 0.8));
    for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
        let got = set_location_orientation(l, Vec3::new(1.0, 1.0, 1.0));
        assert_eq!((got.position, got.area), (l.position, l.area));
    }
}

/// Normalized's guard (0x00451A64): a squared length of 1e-6 or less, (0, 0, 0) too, is stored as (1, 0, 0); one
/// just above is scaled.
#[test]
fn set_location_orientation_0x0065b860_stores_a_tiny_vector_as_east() {
    for v in [Vec3::ZERO, Vec3::new(0.0005, 0.0005, 0.0), Vec3::new(0.0, 0.0, -0.0009)] {
        assert_eq!(set_location_orientation(unoriented(7), v).vector(), Vec3::X, "{v:?}");
    }
    let above = Vec3::new(0.0, 0.002, 0.0);
    assert_eq!(
        set_location_orientation(unoriented(7), above).vector(),
        above.normalized()
    );
    assert_ne!(above.normalized(), Vec3::X);
}

/// Through the script: GetOrientationFromLocation (0x0065B7B0) reads back the unit vector stored.
#[test]
fn set_location_orientation_0x0065b860_is_read_back_by_get_orientation_from_location() {
    let (mut w, area) = world();
    let hero = w.hero();
    let v = Vec3::new(-7.0, 0.5, 2.0);
    // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
    let cells = [location_value(unoriented(area)), F(v.z), F(v.y), F(v.x)];
    let out = crate::test_support::call_counted(&mut w, hero, SET_LOCATION_ORIENTATION, &cells, 2);
    let read = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
    assert_eq!(read, floats(v.normalized()));
}

/// 0x0065B88D then 0x0065B8AD: the location first, then the vector, one location pushed (0x0065B8E5) and the stack
/// below kept. A pop that fails ends the command with nothing pushed (0x0065B896): the vector on top fails the
/// location's pop (0x0065B894), an int or an object among the vector's cells fails its pop (0x0065B8B4).
#[test]
fn set_location_orientation_0x0065b860_pops_the_location_then_the_vector() {
    let (mut w, area) = world();
    let l = location_value(unoriented(area));
    let stack = over(
        &mut w,
        SET_LOCATION_ORIENTATION,
        2,
        &[l.clone(), F(0.0), F(4.0), F(3.0)],
    )
    .unwrap();
    match &stack[..] {
        [I(BENEATH), got] => {
            let got = held(got);
            assert_eq!(got.vector(), Vec3::new(3.0, 4.0, 0.0).normalized());
            assert_eq!(got.position, unoriented(area).position);
        }
        s => panic!("{s:?}"),
    }
    for cells in [
        vec![F(0.0), F(4.0), F(3.0), l.clone()],
        vec![l.clone(), I(0), F(4.0), F(3.0)],
        vec![l, F(4.0), F(3.0), O(area)],
    ] {
        assert!(over(&mut w, SET_LOCATION_ORIENTATION, 2, &cells).is_none(), "{cells:?}");
    }
}
