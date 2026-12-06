//! A waypoint's own fields (`CCWayPoint`): its map note. Only a waypoint holds one
//! (a component of its entity, [`World::waypoint`](crate::world::World::waypoint)).

use crate::world::state::record;

/// A waypoint's own fields.
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Waypoint {
    /// Its map note.
    pub map_note: MapNote,
}

/// A waypoint's map note (`CCWayPoint`): whether it has one, whether it is shown, its icon type and its text.
/// `CCWayPoint::Load` (0x007C4520) reads HasMapNote, and the rest only where it is set; SetMapPinState
/// (`ForScript_SetMapPinState` 0x007C4930) writes the enabled flag whether or not there is a note, and GetMapPinState reads
/// it so.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapNote {
    /// HasMapNote (+0x440): 0 as made (`CCWayPoint::CCWayPoint` 0x007C3A30, at 0x007C3AFB).
    pub has: bool,
    /// MapNoteEnabled (+0x444): 0 as made (0x007C3B01).
    pub enabled: bool,
    /// MapNoteType (+0x448): 0 as made (0x007C3B07).
    pub kind: i32,
    /// MapNote (+0x44C, a `LocString`), its strref: none as made.
    pub text: Option<i32>,
}

crate::record! { MapNote {
    has: Flag;
    enabled: Flag;
    kind: Int;
    text: MaybeInt;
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

    /// [`World::waypoint`], to change it: the part is marked changed, not the object.
    pub fn waypoint_mut(&mut self, id: u32) -> Option<&mut Waypoint> {
        self.part_mut(id)
    }
}
