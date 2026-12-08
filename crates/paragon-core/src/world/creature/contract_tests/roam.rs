//! The creature's requirements: its roam location and radius, as scripts set and read them (`CCCreature` +0xCD0 to
//! +0xCE0).

use super::*;
use crate::game::commands::Location;
use crate::scripting::commands::names::{GET_LOCATION, GET_ROAM_LOCATION, SET_ROAM_LOCATION, SET_ROAM_RADIUS};

/// The location GetRoamLocation(o) pushes, the stack holding that one value.
fn roam_location(w: &mut World, o: u32) -> Location {
    let hero = w.hero();
    let got = call(w, hero, GET_ROAM_LOCATION, &[O(o)]);
    let [Value::Engine(crate::scripting::value::Engine { kind, data: id })] = &got[..] else {
        panic!("{got:?}")
    };
    assert_eq!(*kind, crate::game::commands::LOCATION);
    let Some(crate::world::state::engine_structures::EngineData::Location(l)) = id.as_deref() else {
        panic!("no location")
    };
    *l
}

/// A location a script holds: GetLocation of a placeable at `at` in `area`, facing as placed.
fn location_at(w: &mut World, area: u32, at: Vec3) -> Value {
    let marker = placeable(w, area, at);
    let hero = w.hero();
    call(w, hero, GET_LOCATION, &[O(marker)]).remove(0)
}

/// SetRoamLocation(o, l) run by the hero; what it left on the stack.
fn set_roam_location(w: &mut World, o: u32, l: Value) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, SET_ROAM_LOCATION, &[O(o), l])
}

/// SetRoamRadius(o, r) run by the hero; what it left on the stack.
fn set_roam_radius(w: &mut World, o: u32, r: f32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, SET_ROAM_RADIUS, &[O(o), F(r)])
}

/// The roam radius a creature holds (+0xCE0), which its roam reads.
fn roam_radius(w: &World, o: u32) -> f32 {
    w.creature(o).unwrap().roam_radius
}

/// The roam radius an object holds: a creature's (+0xCE0), none for an object of another kind, which has no roam.
fn held_roam_radius(w: &World, o: u32) -> Option<f32> {
    w.creature(o).map(|c| c.roam_radius)
}

/// When a script asks a creature's roam location, the creature shall immediately answer its roam position, in its own
/// area, facing the zero vector; a creature never given one shall answer the position 0. [GetRoamLocation 0x006668D0:
/// +0xCD0-+0xCD8 at 0x00666972-0x00666986, the area +0x254 at 0x00666969, FLDZ at 0x00666995-0x006669AB]
#[test]
fn the_roam_location_is_the_roam_position_in_the_creatures_own_area() {
    let (mut w, area) = world();
    let module = w.module();
    let elsewhere = object(&mut w, module, ObjectType::Area, "b", Vec3::ZERO);
    let roaming = template_creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
    let there = location_at(&mut w, elsewhere, Vec3::new(3.0, 4.0, 5.0));
    set_roam_location(&mut w, roaming, there);
    let never = template_creature(&mut w, area, 0, Vec3::new(10.0, 2.0, 0.0));
    // (case, the creature, the position answered)
    let cases = [
        ("a roam set in another area", roaming, Vec3::new(3.0, 4.0, 5.0)),
        ("no roam set: 0, not where it stands", never, Vec3::ZERO),
    ];
    for (case, c, position) in cases {
        let l = roam_location(&mut w, c);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, position, Some(Vec3::ZERO)),
            "{case}"
        );
    }
}

/// If a script asks the roam location of an object that is no creature, or of no object, then the creature shall
/// immediately answer the default location: area -1, both vectors zero. [GetRoamLocation 0x006668D0: GetCreatureById
/// 0x005D58C0, the JZ at 0x00666967, CScriptLocation 0x007ABD00]
#[test]
fn the_roam_location_of_no_creature_is_the_default() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, Vec3::new(1.0, 1.0, 0.0));
    let gone = gone(&mut w, area);
    for (case, o) in [
        ("a placeable", p),
        ("an area", area),
        ("a destroyed creature", gone),
        ("no object", OBJECT_INVALID),
    ] {
        assert_eq!(roam_location(&mut w, o), Location::empty(), "{case}");
    }
}

/// When a script sets a creature's roam location, the creature shall immediately hold the location's position as its
/// roam position, the last call standing. [SetRoamLocation 0x00666A10: MOVAPS at 0x00666A81, no test before it]
#[test]
fn a_roam_location_set_is_the_creatures_roam_position() {
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    for at in [Vec3::new(4.0, 5.0, 6.0), Vec3::new(7.0, 8.0, 9.0)] {
        let l = location_at(&mut w, area, at);
        assert!(set_roam_location(&mut w, c, l).is_empty());
        assert_eq!(roam_location(&mut w, c).position, at, "{at:?}");
    }
}

/// If a script sets the roam location of an object that is no creature, or of no object, then the creature shall
/// immediately store none and push nothing. [SetRoamLocation 0x00666A10: GetCreatureById 0x005D58C0, the JZ at
/// 0x00666A62, XOR EAX at 0x00666AA0]
#[test]
fn a_roam_location_set_on_no_creature_is_stored_nowhere() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, Vec3::ZERO);
    let item = object(&mut w, area, ObjectType::Item, "i", Vec3::ZERO);
    let module = w.module();
    let gone = gone(&mut w, area);
    for (case, o) in [
        ("a placeable", p),
        ("an item", item),
        ("an area", area),
        ("the module", module),
    ] {
        let l = location_at(&mut w, area, Vec3::new(4.0, 5.0, 6.0));
        assert!(set_roam_location(&mut w, o, l).is_empty(), "{case}");
        assert!(w.creature(o).is_none_or(|c| c.roam.is_none()), "{case}");
    }
    for (case, o) in [("a destroyed creature", gone), ("no object", OBJECT_INVALID)] {
        let l = location_at(&mut w, area, Vec3::new(4.0, 5.0, 6.0));
        assert!(set_roam_location(&mut w, o, l).is_empty(), "{case}");
    }
}

/// When a script sets a creature's roam radius, the creature shall immediately hold the float as given, a zero and a
/// negative kept, the last call standing. [SetRoamRadius 0x00666AB0: FLD and FSTP at 0x00666AF8-0x00666AFC, no clamp]
#[test]
fn a_roam_radius_is_held_as_given() {
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    for r in [7.5, 0.0, -3.0, 1000.0, 4.0, 9.0] {
        assert!(set_roam_radius(&mut w, c, r).is_empty());
        assert_eq!(roam_radius(&w, c), r, "{r}");
    }
}

/// If a script sets the roam radius of an object that is no creature, or of no object, then the creature shall
/// immediately change no radius and push nothing. [SetRoamRadius 0x00666AB0: GetCreatureById 0x005D58C0, the JZ at
/// 0x00666AF6, XOR EAX at 0x00666B02]
#[test]
fn a_roam_radius_set_on_no_creature_changes_nothing() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, Vec3::ZERO);
    let item = object(&mut w, area, ObjectType::Item, "i", Vec3::ZERO);
    let module = w.module();
    for (case, o) in [
        ("a placeable", p),
        ("an item", item),
        ("an area", area),
        ("the module", module),
    ] {
        let before = held_roam_radius(&w, o);
        assert!(set_roam_radius(&mut w, o, 12.0).is_empty(), "{case}");
        assert_eq!(held_roam_radius(&w, o), before, "{case}");
    }
    let gone = gone(&mut w, area);
    for (case, o) in [("a destroyed creature", gone), ("no object", OBJECT_INVALID)] {
        assert!(set_roam_radius(&mut w, o, 12.0).is_empty(), "{case}");
    }
}
