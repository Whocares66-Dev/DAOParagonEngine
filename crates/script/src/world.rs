//! The world as the scripts see it (dev/plan.md, workstream 4): the game's objects by id, each
//! with its type, tag, template, place, active state, script and local variables. Paragon builds
//! it from what it loads (the module, its areas and what they place) and keeps it beside Bevy's
//! entities; the script functions read and change it.

use std::collections::{HashMap, VecDeque};

use crate::commands::{CommandData, Location};
use crate::events::{EventData, Queued};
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
    pub events: HashMap<String, EventData>,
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
    /// Its facing as `GetFacing` gives it.
    pub facing: f32,
    pub active: bool,
    /// The script its events go to (`.ncs` without the extension); empty for none.
    pub script: String,
    pub locals: Locals,
    /// Its commands waiting, and the one under way.
    pub commands: VecDeque<CommandData>,
    pub current: Option<CommandData>,
    /// What `SetCommandResult` last set.
    pub command_result: i32,
}

/// What an engine structure's handle stands for.
#[derive(Clone, Debug)]
pub enum EngineData {
    Event(EventData),
    Location(Location),
    Command(CommandData),
}

/// Every object, by id; the engine structures the scripts hold, by handle; the events waiting.
#[derive(Debug)]
pub struct World {
    objects: HashMap<u32, Object>,
    next: u32,
    module: u32,
    /// The game's time in seconds, which the host moves on.
    pub now: f64,
    queue: Vec<(u64, Queued)>,
    queued: u64,
    // Handles are never freed yet: a script's stack, a saved action or a local may hold one, and
    // what holds them is not tracked. Bounded by what the scripts make; to be collected later.
    engines: HashMap<u64, EngineData>,
    next_engine: u64,
    next_command: u64,
}

impl Default for World {
    /// A world with its module and nothing else.
    fn default() -> Self {
        let mut world = Self {
            objects: HashMap::new(),
            next: 2,
            module: OBJECT_INVALID,
            now: 0.0,
            queue: Vec::new(),
            queued: 0,
            engines: HashMap::new(),
            next_engine: 1,
            next_command: 1,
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
                facing: 0.0,
                active: true,
                script: String::new(),
                locals: Locals::default(),
                commands: VecDeque::new(),
                current: None,
                command_result: 0,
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

    /// Keeps an engine structure and returns its handle (never 0, the null handle).
    pub fn keep(&mut self, data: EngineData) -> u64 {
        let id = self.next_engine;
        self.next_engine += 1;
        self.engines.insert(id, data);
        id
    }

    /// A new command's own id.
    pub(crate) fn next_command_id(&mut self) -> u64 {
        self.next_command += 1;
        self.next_command
    }

    pub fn engine(&self, id: u64) -> Option<&EngineData> {
        self.engines.get(&id)
    }

    /// Queues an event for its time.
    pub fn queue(&mut self, queued: Queued) {
        self.queued += 1;
        self.queue.push((self.queued, queued));
    }

    /// How many events wait.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// Takes the next event due by now: the earliest, and of those the first queued.
    pub fn next_due(&mut self) -> Option<Queued> {
        let (at, _) = self
            .queue
            .iter()
            .enumerate()
            .filter(|(_, (_, q))| q.at <= self.now)
            .min_by(|(_, (a, qa)), (_, (b, qb))| qa.at.total_cmp(&qb.at).then(a.cmp(b)))?;
        Some(self.queue.remove(at).1)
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
