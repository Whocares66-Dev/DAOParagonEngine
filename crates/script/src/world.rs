//! The world as the scripts see it (dev/plan.md, workstream 4): the game's objects by id, each
//! with its type, tag, template, place, active state, script and local variables. Paragon builds
//! it from what it loads (the module, its areas and what they place) and keeps it beside Bevy's
//! entities; the script functions read and change it.

use std::collections::HashMap;

use crate::value::OBJECT_INVALID;

/// An object's type, as `GetObjectType` answers it: script.ldf's `OBJECT_TYPE_*`, one bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectType {
    Module,
    Area,
    Store,
    Creature,
    Item,
    Trigger,
    Placeable,
    Waypoint,
    Sound,
}

impl ObjectType {
    /// Its `OBJECT_TYPE_*` value (script.ldf).
    pub fn bit(self) -> i32 {
        match self {
            ObjectType::Module => 4,
            ObjectType::Area => 8,
            ObjectType::Store => 16,
            ObjectType::Creature => 32,
            ObjectType::Item => 64,
            ObjectType::Trigger => 128,
            ObjectType::Placeable => 512,
            ObjectType::Waypoint => 4096,
            ObjectType::Sound => 16384,
        }
    }
}

/// An object's local variables by name, as `GetLocal*` and `SetLocal*` keep them: its template's
/// VarTable's, then what scripts set. A variable never set reads as its type's zero.
#[derive(Clone, Debug, Default)]
pub struct Locals {
    pub ints: HashMap<String, i32>,
    pub floats: HashMap<String, f32>,
    pub strings: HashMap<String, String>,
    pub objects: HashMap<String, u32>,
}

/// One of the game's objects.
#[derive(Clone, Debug)]
pub struct Object {
    pub id: u32,
    pub kind: ObjectType,
    pub tag: String,
    /// Its template's name (a `.utc`, `.utp`, ... without the extension).
    pub resref: String,
    /// The area it is in; the module's own id for an area, none for the module.
    pub area: u32,
    /// Where it is, in the game's axes (z up).
    pub position: [f32; 3],
    pub active: bool,
    /// The script its events go to (`.ncs` without the extension); empty for none.
    pub script: String,
    pub locals: Locals,
}

/// Every object, by id.
#[derive(Debug)]
pub struct World {
    objects: HashMap<u32, Object>,
    next: u32,
    module: u32,
}

impl Default for World {
    /// A world with its module and nothing else.
    fn default() -> Self {
        let mut world = Self {
            objects: HashMap::new(),
            next: 2,
            module: OBJECT_INVALID,
        };
        world.module = world.add(ObjectType::Module, "", "", OBJECT_INVALID, [0.0; 3]);
        world
    }
}

impl World {
    /// Adds an object and returns its id. Ids start at 2: the compiler's `OBJECT_SELF` and
    /// `OBJECT_INVALID` constants are 0 and 1 (NWN's).
    pub fn add(&mut self, kind: ObjectType, tag: &str, resref: &str, area: u32, position: [f32; 3]) -> u32 {
        let id = self.next;
        self.next += 1;
        self.objects.insert(
            id,
            Object {
                id,
                kind,
                tag: tag.to_owned(),
                resref: resref.to_owned(),
                area,
                position,
                active: true,
                script: String::new(),
                locals: Locals::default(),
            },
        );
        id
    }

    pub fn module(&self) -> u32 {
        self.module
    }

    pub fn get(&self, id: u32) -> Option<&Object> {
        self.objects.get(&id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.objects.get_mut(&id)
    }

    /// The `nth` object (from 0) with a tag, in the order they were added; tags compare without
    /// case, as the toolset's do.
    pub fn by_tag(&self, tag: &str, nth: usize) -> Option<u32> {
        let mut found: Vec<u32> = self
            .objects
            .values()
            .filter(|o| o.tag.eq_ignore_ascii_case(tag))
            .map(|o| o.id)
            .collect();
        found.sort_unstable();
        found.get(nth).copied()
    }
}
