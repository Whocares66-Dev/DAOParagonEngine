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

/// SetRoamLocation (0x00666A10) replaces the position only. GetRoamLocation (0x006668D0)
/// supplies the creature's own area and a zero orientation, even before the first write.
#[test]
fn the_roam_location_is_the_last_position_in_the_creatures_own_area() {
    let (mut w, area) = world();
    let module = w.module();
    let elsewhere = object(&mut w, module, ObjectType::Area, "b", Vec3::ZERO);
    let c = template_creature(&mut w, area, 0, Vec3::new(10.0, 2.0, 0.0));
    for (source_area, position) in [
        (None, Vec3::ZERO),
        (Some(elsewhere), Vec3::new(3.0, 4.0, 5.0)),
        (Some(area), Vec3::new(4.0, 5.0, 6.0)),
        (Some(area), Vec3::new(7.0, 8.0, 9.0)),
    ] {
        if let Some(from) = source_area {
            let l = location_at(&mut w, from, position);
            assert!(set_roam_location(&mut w, c, l).is_empty());
        }
        let l = roam_location(&mut w, c);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, position, Some(Vec3::ZERO)),
            "{source_area:?} at {position:?}"
        );
    }
}

/// GetCreatureById (0x005D58C0) fails for each target. The two setters (0x00666A10, 0x00666AB0)
/// push nothing and leave the caller alone. GetRoamLocation (0x006668D0) returns the default
/// CScriptLocation (0x007ABD00) on both reads.
#[test]
fn roam_commands_ignore_non_creatures() {
    let (mut w, area) = world();
    let hero = w.hero();
    let home = location_at(&mut w, area, Vec3::new(1.0, 2.0, 3.0));
    set_roam_location(&mut w, hero, home);
    set_roam_radius(&mut w, hero, 9.0);
    let marker = location_at(&mut w, area, Vec3::new(4.0, 5.0, 6.0));
    let empty = Location {
        area: OBJECT_INVALID,
        position: Vec3::ZERO,
        facing: -90.0,
        orientation: Some(Vec3::ZERO),
    };
    for (case, o) in [
        ("a placeable", placeable(&mut w, area, Vec3::new(1.0, 1.0, 0.0))),
        ("an item", object(&mut w, area, ObjectType::Item, "i", Vec3::ZERO)),
        ("an area", area),
        ("the module", w.module()),
        ("a destroyed creature", gone(&mut w, area)),
        ("no object", OBJECT_INVALID),
    ] {
        assert_eq!(roam_location(&mut w, o), empty, "{case}");
        assert!(set_roam_location(&mut w, o, marker.clone()).is_empty(), "{case}");
        assert!(set_roam_radius(&mut w, o, 12.0).is_empty(), "{case}");
        assert_eq!(roam_location(&mut w, o), empty, "{case}");
        assert_eq!(roam_location(&mut w, hero).position, Vec3::new(1.0, 2.0, 3.0), "{case}");
        assert_eq!(w.creature_data(hero).roam_radius, 9.0, "{case}");
    }
}

/// SetRoamRadius (0x00666AB0) stores the last float without clamping. CheckRoamDistance (0x006A2D30)
/// skips radius zero and queues ROAM_DIST_EXCEEDED (97) only beyond a nonzero radius.
#[test]
fn the_last_script_radius_controls_the_roam_distance_event() {
    // (radius, distance from the centre, event count)
    for (radius, distance, expected) in [
        (7.5, 7.5, 0),
        (0.0, 8.0, 0),
        (-3.0, 0.0, 1),
        (1000.0, 999.0, 0),
        (4.0, 5.0, 1),
        (9.0, 8.0, 0),
    ] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, distance));
        set_roam_radius(&mut w, c, 1.0);
        assert!(set_roam_radius(&mut w, c, radius).is_empty());
        assert_eq!(w.creature_data(c).roam_radius, radius);
        // Start the creature clock, pass the two-second threshold, then run the check.
        frames(&mut w, &Sight::default(), &[16.0, 2001.0, 16.0]);
        let count = told(&mut w, c).iter().filter(|e| e.0 == 97).count();
        assert_eq!(count, expected, "radius {radius}, distance {distance}");
    }
}
