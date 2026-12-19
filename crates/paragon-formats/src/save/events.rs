//! The game's state (`GMST`, the top struct's 16005): the world timer (16700, `WorldTimer::Load` 0x00A36010), the
//! effect counter (16626) and the AI master's event queue (16636's 16630), which the game save writes whole
//! (0x0064A9D0) and reads back last of the load (`AIMaster::Load` 0x0064AAD0, by 0x0079C0C0: an entry is kept by its
//! SavegameEventID, 10 and 24 script events with an `SCE1`, 6, 7, 11, 12, 13, 16 and 27 plain events, any other
//! dropped; appended in order). The area's save keeps none. A value an entry lacks is the loader's own default, 0, or
//! -1 for an object.

use super::effect::DataArrays;
use super::fields;
use super::labels as l;
use crate::gff4::Struct;

/// A script event in the queue (`SCE1`, an entry's 16650).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedScriptEvent {
    /// SavegameScriptEventType (16670).
    pub kind: i32,
    pub creator: u32,
    pub target: u32,
    /// SavegameScriptEventScriptName (16674).
    pub script: String,
    pub data: ScriptEventData,
}

/// A script event's indexed arguments. SCE1 stores resources beside the seven DTA1 arrays.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ScriptEventData {
    #[cfg_attr(feature = "serde", serde(flatten))]
    pub arrays: DataArrays,
    pub resources: Vec<String>,
}

/// An event waiting in the AI master's queue (`EBAS`, or `ESCR` for a script's), due at a day and milliseconds of the
/// world timer.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedEvent {
    /// Its template: "EBAS" or "ESCR".
    pub kind: String,
    pub day: i32,
    pub time: i32,
    pub caller: u32,
    pub target: u32,
    /// SavegameEventID (16635): the handler, which decides whether the load keeps the entry.
    pub id: i32,
    /// A script's event (16650), where the entry has one.
    pub script: Option<SavedScriptEvent>,
}

/// An object's id, -1 where the entry has none.
fn object(s: &Struct<'_>, label: u32) -> u32 {
    fields::dword(s, label).unwrap_or(super::NO_OBJECT)
}

impl SavedEvent {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            kind: s.label().to_owned(),
            day: fields::int(s, l::EVENT_DAY).unwrap_or(0),
            time: fields::int(s, l::EVENT_TIME).unwrap_or(0),
            caller: object(s, l::EVENT_CALLER_ID),
            target: object(s, l::EVENT_TARGET_ID),
            id: fields::int(s, l::EVENT_ID).unwrap_or(0),
            script: s.child(l::EVENT_SCRIPT).map(|e| SavedScriptEvent {
                kind: fields::int(&e, l::SCRIPT_EVENT_TYPE).unwrap_or(0),
                creator: object(&e, l::SCRIPT_EVENT_CREATOR),
                target: object(&e, l::SCRIPT_EVENT_TARGET),
                script: fields::text(&e, l::SCRIPT_EVENT_SCRIPT_NAME).unwrap_or_default(),
                data: ScriptEventData {
                    arrays: DataArrays::of(&e, l::SCRIPT_EVENT_DATA),
                    resources: e.strings(l::SCRIPT_EVENT_RESOURCE_LIST),
                },
            }),
        }
    }
}

/// The game state's fields, as [`super::Save`] holds them.
#[derive(Default)]
pub(super) struct GameState {
    pub world_timer: (i32, i32),
    pub next_effect_id: Option<i32>,
    pub events: Vec<SavedEvent>,
}

pub(super) fn read(s: &Struct<'_>) -> GameState {
    let timer = s.child(l::WORLD_TIMER);
    let clock = |label| timer.as_ref().and_then(|t| fields::int(t, label)).unwrap_or(0);
    GameState {
        world_timer: (clock(l::WORLD_TIMER_DAY), clock(l::WORLD_TIMER_TIME)),
        next_effect_id: fields::unset_aware(s, l::EFFECT_STARTING_ID, fields::int),
        events: s
            .child(l::AI_MASTER)
            .map_or_default(|m| m.structs(l::EVENT_QUEUE).iter().map(SavedEvent::read).collect()),
    }
}
