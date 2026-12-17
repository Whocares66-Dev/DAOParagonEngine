use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::scripting::machine::{Error, Script};
use crate::scripting::value::OBJECT_INVALID;

/// script.ldf's `EVENT_TYPE_SPAWN`.
pub(crate) const SPAWN: i32 = 3;

/// script.ldf's `EVENT_TYPE_LISTENER`: what a listener is sent when an event it listens for has
/// reached its target's script (`RegisterEventListener`).
pub(crate) const LISTENER: i32 = 21;

/// One effect raise's answer. HandleEvent copies the event while the original
/// handler waits. All such copies must answer the same raise, even when a
/// nested application reuses the same holder and effect id.
#[derive(Clone, Debug)]
pub struct EffectValidity(Arc<AtomicBool>);

impl EffectValidity {
    pub(crate) fn new(valid: bool) -> Self {
        Self(Arc::new(AtomicBool::new(valid)))
    }

    pub(crate) fn set(&self, valid: bool) {
        self.0.store(valid, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl PartialEq for EffectValidity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// An event's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventData {
    pub kind: i32,
    pub creator: u32,
    pub target: u32,
    /// Its arguments by index: the event's base class, the exe's `CDataArrays` (`CScriptEvent::CScriptEvent` 0x0069BAC0
    /// constructs it first). A location's place is a vector (`SetEventLocation` 0x006585F0, `SetVector`), which is all
    /// of a location `GetEventLocation` (0x00658470) reads, the area being the creator's as it asks. Its flags no
    /// script command reads or writes (two raise sites set flag 0); a save writes every list
    /// (`CScriptEvent::WriteToSave` 0x0069BF70, `CDataArrays::WriteToSave` 0x00A5AA60).
    pub data: crate::game::data_arrays::DataArrays,
    pub resources: Vec<String>,
    /// Its effects: an APPLY_EFFECT or REMOVE_EFFECT event's effect is effect 0
    /// (`GetCurrentEffect`, effects.rs).
    pub effects: Vec<crate::game::effects::EffectData>,
    /// The synchronous effect callback's result, shared only by copies of this event.
    pub effect_validity: Option<EffectValidity>,
    /// The engine's own event id (`SavegameEventID`) where the event is one the engine's handler takes and no script
    /// runs, kept so the save writes the event back as it was read (`CAIEvent::WriteToSave` 0x0079BF10: types 10 and 24
    /// with their data, every other type its five base fields; `AIMaster::WriteEventQueue` 0x0064A9D0 writes each
    /// queued event whatever its id). Two kinds: a plain engine event a save held (`EBAS`, no data: `kind` is its id
    /// and `creator` its caller, `CAIEvent::ReadBaseFromSave` 0x0079BF60; `World::restore_plain_event`), and 24, a
    /// save's script-event record (SCE1) that `CCCreature::EventHandler` (0x006A25C0) places a creature by
    /// (`World::restore_location_event`), which keeps its data. None for a script event (handler id 10). It runs no
    /// script, but for 0x1D ([`crate::world::state::ai_master::NAMED_SCRIPT_EVENT`]), whose `kind` is the script's
    /// event type and which runs the script its string 0 names ([`super::deliver`]).
    pub plain: Option<i32>,
}

impl EventData {
    pub fn new(kind: i32) -> Self {
        Self {
            kind,
            creator: OBJECT_INVALID,
            target: OBJECT_INVALID,
            ..Self::default()
        }
    }

    /// A script event whose raiser sets only its type and creator. The delivery address belongs to
    /// CAIEvent, separate from CScriptEvent's target (0x0069BAC0). Only CCObject fills an unset target
    /// when the script runs (0x006985F0), so it stays invalid on the queue and for module scripts.
    pub(crate) fn from_creator(kind: i32, creator: u32) -> Self {
        Self {
            creator,
            ..Self::new(kind)
        }
    }

    pub(crate) fn for_self(kind: i32, object: u32) -> Self {
        Self {
            creator: object,
            target: object,
            ..Self::new(kind)
        }
    }
}

/// An event waiting for its time.
#[derive(Clone, Debug)]
pub struct Queued {
    /// The world timer's moment it is due at, in whole milliseconds: its day times [`DAY_MS`] and its milliseconds of
    /// that day, the (day, ms) pair the exe's `CAIEvent` keeps (+4, +8) as one count ([`World::world_ms`]).
    ///
    /// [`DAY_MS`]: crate::world::state::timer::DAY_MS
    /// [`World::world_ms`]: crate::world::World::world_ms
    pub at: i64,
    pub event: EventData,
    /// The script to run in place of the target's own (`DelayEvent`'s `scriptname`).
    pub script: Option<String>,
}

/// Where the scripts come from: a compiled script by its name (no extension).
pub trait Scripts {
    fn load(&mut self, name: &str) -> Option<Arc<Script>>;

    /// A list script's (an area list's, run once; list_scripts.rs): a row of the add-ins' PRCSCR tables whose script
    /// the install has no readable copy of (an add-in's `*_ep1` script, which counts only while Awakening is the
    /// campaign) is expected, so a host may report it more quietly than `load` does. Defaults to `load`.
    fn load_list_script(&mut self, name: &str) -> Option<Arc<Script>> {
        self.load(name)
    }
}

/// What a dispatch did: each script run and how it ended, and what the scripts printed.
#[derive(Debug, Default)]
pub struct Dispatched {
    pub ran: Vec<(String, u32, i32, Result<(), Error>)>,
    pub log: Vec<String>,
}

impl Dispatched {
    /// `later`'s runs and lines put behind this one's.
    pub fn absorb(&mut self, mut later: Self) {
        if self.ran.is_empty() {
            self.ran = later.ran;
        } else {
            self.ran.append(&mut later.ran);
        }
        if self.log.is_empty() {
            self.log = later.log;
        } else {
            self.log.append(&mut later.log);
        }
    }
}
