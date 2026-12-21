//! A waypoint's own fields (`CCWayPoint`): its map note. Only a waypoint holds one
//! (a component of its entity, [`World::waypoint`](crate::world::World::waypoint)).

use crate::world::state::record;
use bevy_ecs::reflect::ReflectComponent;

/// A waypoint's own fields.
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component, bevy_reflect::Reflect)]
#[reflect(Component)]
pub struct Waypoint {
    /// Its map note.
    pub map_note: MapNote,
}

/// A waypoint's map note (`CCWayPoint`): whether it has one, whether it is shown, its icon type and its text.
/// `CCWayPoint::Load` (0x007C4520) reads HasMapNote, and the rest only where it is set; SetMapPinState
/// (`ForScript_SetMapPinState` 0x007C4930) writes the enabled flag whether or not there is a note, and GetMapPinState
/// reads it so.
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_reflect::Reflect)]
pub struct MapNote {
    /// HasMapNote (+0x440): 0 as made (`CCWayPoint::CCWayPoint` 0x007C3A30, at 0x007C3AFB).
    pub has: bool,
    /// MapNoteEnabled (+0x444): 0 as made (0x007C3B01).
    pub enabled: bool,
    /// MapNoteType (+0x448): 0 as made (0x007C3B07).
    pub kind: i32,
    /// MapNote (+0x44C, a `LocString`), its strref: none as made.
    pub text: Option<i32>,
    /// MapNote's own text, the `LocString`'s literal: "" as made and for none. A save gives it (`CCWayPoint::Load`
    /// 0x007C4520: the text field 16714 carries beside its strref, or the plain string of a save without that field,
    /// `CCWayPoint::SetMapNoteText` 0x007C3950) and a save keeps it (`CCWayPoint::SaveToStruct` 0x007C3C30). A text
    /// that is empty is not kept apart from none.
    pub text_string: String,
}

crate::record! { MapNote {
    has: Flag;
    enabled: Flag;
    kind: Int;
    text: MaybeInt;
    text_string: Text;
} }

impl Waypoint {
    /// The waypoint's records, each by its name and as its fields' view.
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        vec![("map_note", record::Value::Record(record::view(&self.map_note)))]
    }

    /// One field of the waypoint's records stored by its path (`map_note.enabled`); false for a path it has not.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        match path.split_once('.') {
            Some(("map_note", rest)) => record::set(&mut self.map_note, rest, value),
            _ => false,
        }
    }

    /// The value of a field of the waypoint's records by its path, as [`Self::set_field`] names it.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        match path.split_once('.') {
            Some(("map_note", rest)) => record::get(&self.map_note, rest),
            _ => None,
        }
    }
}

impl crate::world::World {
    /// A waypoint's own fields (`CCWaypoint`'s), the part of the object of id `id`: none for an id naming no object and
    /// for an object of another kind.
    pub fn waypoint(&self, id: u32) -> Option<&Waypoint> {
        self.part(id)
    }

    /// [`Self::waypoint`], to change it: the part is marked changed, not the object.
    pub fn waypoint_mut(&mut self, id: u32) -> Option<&mut Waypoint> {
        self.part_mut(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::Location;
    use crate::game::commands::script_commands::location_value;
    use crate::gui::panels::map::update_map_note_list;
    use crate::math::Quat;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{GET_LOCATION, GET_MAP_PIN_STATE, SET_LOCATION, SET_MAP_PIN_STATE};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::call;
    use crate::world::area::add_waypoint;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use crate::world::transition::find_waypoint;

    /// When a waypoint is made, it shall hold `has = false`, `enabled = false`, `kind = 0`, and `text = None`, expose
    /// its `"map_note.*"` records, and `World::waypoint` shall answer `None` for anything not a waypoint.
    /// [`CCWayPoint::CCWayPoint` 0x007C3A30: 0x007C3AFB, 0x007C3B01, 0x007C3B07; `CClientExoApp::GetWayPointById`
    /// 0x005D5C60: 0x005D5C7D..0x005D5C97]
    #[test]
    fn waypoint_defaults_and_records_0x007c3a30_hold_map_note_for_waypoints_alone() {
        let (mut w, area) = crate::test_support::world();
        let wp = w.add(ObjectType::Waypoint, "wp", "", area, Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "plc", "", area, Vec3::ZERO);

        let default_note = MapNote {
            has: false,
            enabled: false,
            kind: 0,
            text: None,
            text_string: String::new(),
        };
        assert_eq!(w.waypoint(wp).unwrap().map_note, default_note);
        assert!(w.waypoint(chest).is_none());
        assert!(w.waypoint_mut(chest).is_none());
        assert!(w.waypoint(OBJECT_INVALID).is_none());

        // Remote inspection writes through these paths. Check the actual note consumed by the map.
        let wp_mut = w.waypoint_mut(wp).unwrap();
        assert!(wp_mut.set_field("map_note.has", record::Value::Flag(true)));
        assert!(wp_mut.map_note.has && !wp_mut.map_note.enabled);
        assert!(wp_mut.set_field("map_note.enabled", record::Value::Flag(true)));
        assert!(wp_mut.set_field("map_note.kind", record::Value::Int(3)));
        assert!(wp_mut.set_field("map_note.text", record::Value::MaybeInt(Some(12345))));
        assert!(wp_mut.set_field("map_note.text_string", record::Value::Text("Old Camp".into())));
        assert!(!wp_mut.set_field("other.field", record::Value::Int(1)));
        assert_eq!(
            wp_mut.map_note,
            MapNote {
                has: true,
                enabled: true,
                kind: 3,
                text: Some(12345),
                text_string: "Old Camp".into(),
            }
        );
        assert_eq!(
            wp_mut.field("map_note.text_string"),
            Some(record::Value::Text("Old Camp".into()))
        );
        wp_mut.map_note.has = false;
        assert_eq!(wp_mut.field("map_note.has"), Some(record::Value::Flag(false)));
        assert_eq!(wp_mut.field("map_note.enabled"), Some(record::Value::Flag(true)));
        assert_eq!(wp_mut.field("map_note.kind"), Some(record::Value::Int(3)));
        assert_eq!(
            wp_mut.field("map_note.text"),
            Some(record::Value::MaybeInt(Some(12345)))
        );
        assert_eq!(wp_mut.field("other.field"), None);
    }

    /// When a waypoint is looked up by tag, `GetWaypointIdByTag` shall match only waypoints (skipping other types with
    /// the same tag), ignore case when no entry sorts between the lower bound and the entry (`FindTagIndex` quirk),
    /// return the latest-registered waypoint for duplicate tags, return `None` for an empty or unknown tag, and drop
    /// destroyed waypoints. [`CCModule::GetWaypointIdByTag` 0x005FF890 -> `CCModule::GetObjectIdByTag` 0x005FF580:
    /// `FindTagIndex` 0x005FF5DC, `EqualsNoCase` 0x005FF662; `CCWayPoint::Load` 0x007C4520: 0x007C4859;
    /// `CCWayPoint::~CCWayPoint` 0x007C4420]
    #[test]
    fn waypoint_tag_0x005ff890_finds_only_waypoints_case_insensitively_until_destroyed() {
        let (mut w, area) = crate::test_support::world();
        // A creature and placeable with the same tag must be skipped when looking up a waypoint.
        // Note: "Arr_Gate" sorts after "ARR_GATE" and before area "a" ("A" < "R" < "a"), so "ARR_GATE" reaches it.
        w.add(ObjectType::Creature, "Arr_Gate", "", area, Vec3::new(1.0, 0.0, 0.0));
        w.add(ObjectType::Placeable, "Arr_Gate", "", area, Vec3::new(2.0, 0.0, 0.0));

        let first = add_waypoint(
            &mut w,
            area,
            None,
            "Arr_Gate",
            "",
            Vec3::new(3.0, 4.0, 5.0),
            true,
            Quat::IDENTITY,
        );
        assert_eq!(w.get_waypoint_id_by_tag("Arr_Gate"), Some(first));
        assert_eq!(w.get_waypoint_id_by_tag("ARR_GATE"), Some(first));
        // Lower-bound quirk (0x005FF5DC): searching "arr_gate" starts past "Arr_Gate" and misses it.
        assert_eq!(w.get_waypoint_id_by_tag("arr_gate"), None);
        assert_eq!(
            find_waypoint(&w, "ARR_GATE"),
            Some((Vec3::new(3.0, 4.0, 5.0), Quat::IDENTITY))
        );
        assert_eq!(find_waypoint(&w, ""), None);
        assert_eq!(w.get_waypoint_id_by_tag("missing"), None);

        // Registering a second waypoint with the same tag puts it ahead of the first; destroying it restores first.
        let second = add_waypoint(
            &mut w,
            area,
            None,
            "Arr_Gate",
            "",
            Vec3::new(6.0, 7.0, 8.0),
            true,
            Quat::IDENTITY,
        );
        assert_eq!(w.get_waypoint_id_by_tag("Arr_Gate"), Some(second));
        w.destroy(second);
        assert_eq!(w.get_waypoint_id_by_tag("Arr_Gate"), Some(first));
        w.destroy(first);
        assert_eq!(w.get_waypoint_id_by_tag("Arr_Gate"), None);
    }

    /// When a waypoint is placed or moved, `GetLocation` shall answer its area, position, and `y_axis` orientation from
    /// its rotation quaternion, and `SetLocation` shall update its placement while keeping its `MapNote`.
    /// [`CCWayPoint::Load` 0x007C4520; `CCObject::ReadFields` 0x0069AC75; `ScriptCommand::GETLOCATION` 0x0065B2A0]
    #[test]
    fn waypoint_location_0x0065b2a0_preserves_area_position_and_y_axis_orientation() {
        let (mut w, area) = crate::test_support::world();
        let other = w.add(ObjectType::Area, "other", "other", w.module(), Vec3::ZERO);
        let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let wp = add_waypoint(&mut w, area, None, "wp_loc", "", Vec3::new(12.0, -4.0, 1.5), true, turn);
        w.waypoint_mut(wp).unwrap().map_note.has = true;
        w.waypoint_mut(wp).unwrap().map_note.kind = 2;

        let got = call(&mut w, area, GET_LOCATION, &[Value::Object(wp)]);
        let loc = match &got[0] {
            Value::Engine(e) => match e.data.as_deref() {
                Some(EngineData::Location(l)) => *l,
                _ => panic!("expected location"),
            },
            _ => panic!("expected engine value"),
        };
        assert_eq!(loc.area, area);
        assert_eq!(loc.position, Vec3::new(12.0, -4.0, 1.5));
        // A quarter turn about +Z takes the local +Y axis to -X.
        let expected_y = Vec3::new(-1.0, 0.0, 0.0);
        assert!((loc.orientation.unwrap() - expected_y).length() < 1e-5);

        // Moving the waypoint via SetLocation updates area and position while preserving MapNote.
        let moved = Location {
            area: other,
            position: Vec3::new(9.0, 8.0, 2.0),
            facing: 0.0,
            orientation: Some(Vec3::new(0.0, 1.0, 0.0)),
        };
        call(&mut w, area, SET_LOCATION, &[Value::Object(wp), location_value(moved)]);
        assert_eq!(w.place(wp).unwrap().area, other);
        assert_eq!(w.place(wp).unwrap().position, Vec3::new(9.0, 8.0, 2.0));
        assert!(w.waypoint(wp).unwrap().map_note.has);
        assert_eq!(w.waypoint(wp).unwrap().map_note.kind, 2);
    }

    /// When map pins are queried or toggled, `SetMapPinState` shall store `enabled` (`!= 0` -> 1) on waypoints alone,
    /// `GetMapPinState` shall return `0`/`1` for waypoints and `-1` otherwise, and `UpdateMapNoteList` shall include only
    /// waypoints with `has && enabled` in the controlled creature's valid area. [`CCWayPoint::UpdateMapNoteList`
    /// 0x007C4370; `CCWayPoint::ForScript_SetMapPinState` 0x007C4930: 0x007C4934; `ScriptCommand::SETMAPPINSTATE`
    /// 0x0065ED90: 0x0065EDE6; `ScriptCommand::GETMAPPINSTATE` 0x0065EE00: 0x0065EE0D, 0x0065EE37]
    #[test]
    fn waypoint_map_pin_0x007c4370_and_0x0065ed90_toggles_pin_and_filters_by_controlled_area() {
        let (mut w, area) = crate::test_support::world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let follower = w.add(ObjectType::Creature, "f", "f", other_area, Vec3::ZERO);

        let pin_here = add_waypoint(&mut w, area, None, "pin_here", "", Vec3::ZERO, true, Quat::IDENTITY);
        w.waypoint_mut(pin_here).unwrap().map_note.has = true;
        let noteless = add_waypoint(&mut w, area, None, "noteless", "", Vec3::ZERO, true, Quat::IDENTITY);
        let pin_there = add_waypoint(
            &mut w,
            other_area,
            None,
            "pin_there",
            "",
            Vec3::ZERO,
            true,
            Quat::IDENTITY,
        );
        w.waypoint_mut(pin_there).unwrap().map_note.has = true;
        let unplaced = add_waypoint(
            &mut w,
            OBJECT_INVALID,
            None,
            "unplaced",
            "",
            Vec3::ZERO,
            true,
            Quat::IDENTITY,
        );
        w.waypoint_mut(unplaced).unwrap().map_note.has = true;

        // Initially disabled; non-waypoint answers -1.
        assert_eq!(
            call(&mut w, hero, GET_MAP_PIN_STATE, &[Value::Object(pin_here)]),
            [Value::Int(0)]
        );
        assert_eq!(
            call(&mut w, hero, GET_MAP_PIN_STATE, &[Value::Object(hero)]),
            [Value::Int(-1)]
        );
        assert!(!update_map_note_list(&w, pin_here));

        // Any non-zero SetMapPinState enables the flag, even on a noteless/other-area/unplaced waypoint.
        for wp in [pin_here, noteless, pin_there, unplaced] {
            call(&mut w, hero, SET_MAP_PIN_STATE, &[Value::Object(wp), Value::Int(42)]);
            assert_eq!(
                call(&mut w, hero, GET_MAP_PIN_STATE, &[Value::Object(wp)]),
                [Value::Int(1)]
            );
        }
        assert!(update_map_note_list(&w, pin_here));
        assert!(!update_map_note_list(&w, noteless), "requires HasMapNote");
        assert!(!update_map_note_list(&w, pin_there), "wrong area");
        assert!(!update_map_note_list(&w, unplaced), "area OBJECT_INVALID");

        // Switching the controlled creature to `follower` in `other_area` switches listed map pins to `other_area`.
        w.party_state_mut().selection.put(&[follower]);
        assert!(!update_map_note_list(&w, pin_here));
        assert!(update_map_note_list(&w, pin_there));

        // Clearing control (`OBJECT_INVALID`) still never lists an unplaced waypoint (`place.area != OBJECT_INVALID`).
        w.party_state_mut().selection.put(&[]);
        assert!(!update_map_note_list(&w, unplaced));

        // Zero turns pin state back off.
        call(
            &mut w,
            hero,
            SET_MAP_PIN_STATE,
            &[Value::Object(pin_here), Value::Int(0)],
        );
        assert_eq!(
            call(&mut w, hero, GET_MAP_PIN_STATE, &[Value::Object(pin_here)]),
            [Value::Int(0)]
        );
    }
}
