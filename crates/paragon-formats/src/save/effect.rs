//! Effects, commands and the data arrays both carry, as a save keeps them on an object.
//!
//! - A data array (`DTA1`): seven typed lists, read by `CDataArrays::ReadFromSave` (0x00A5BAD0) only where present with
//!   elements: ints 16641, floats 16642, bools 16643 (bytes), object ids 16644, strings 16645, vectors 16646 (16 bytes
//!   each, the fourth float junk), quaternions 16647.
//! - An effect (`GME1`, the object's 16623): `CGameEffect::ReadFromSave` (0x00A656F0) lays the save over a new effect
//!   (its constructor 0x00A652A0: creator -1) and applies nothing.
//! - A command (`CMD1`, the object's 16721 list, and its action queue's current command): read by 0x00744DF0; its
//!   SavegameCommandID (16723) is written and ignored on load, a restored command getting a new id.
//! - A sub-action (`SAC1`, the action queue `CAQ1` 16740's list 16730): read by 0x00744FC0.
//!
//! An object's commands and action queue are restored only on a saved game's load, not when an area is returned to
//! (`CCObject::LoadFromStruct` 0x00698ED0 asks the loading state's byte +0x68).
//!
//! A value an effect, a command or a sub-action lacks is its constructor's, the default given here (DAOLib
//! `Savegame.h`), except where a loader keeps its own and the field is an `Option`.

use super::fields;
use super::labels as l;
use crate::gff4::Struct;

/// A data array (`DTA1`): the typed lists an effect, a command or a script event keeps its arguments in. What a slot
/// means is the owner's type's.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct DataArrays {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    /// Bytes in the file, each widened.
    pub bools: Vec<i32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    pub vectors: Vec<[f32; 3]>,
    pub quaternions: Vec<[f32; 4]>,
}

impl DataArrays {
    pub(super) fn read(s: &Struct<'_>) -> Self {
        Self {
            ints: fields::ints(s, l::DATAARRAY_INT),
            floats: s.float_list(l::DATAARRAY_FLOAT),
            bools: fields::bytes(s, l::DATAARRAY_BOOL).into_iter().map(i32::from).collect(),
            objects: s.numbers(l::DATAARRAY_OID),
            strings: s.strings(l::DATAARRAY_STRING),
            vectors: fields::vectors(s, l::DATAARRAY_VECTOR),
            quaternions: fields::quaternions(s, l::DATAARRAY_QUATERNION),
        }
    }

    /// The data array a struct field holds; empty where the struct has none.
    pub(super) fn of(s: &Struct<'_>, label: u32) -> Self {
        s.child(label).map_or_default(|d| Self::read(&d))
    }
}

/// EFFECT_DURATION_TYPE_DEATH: the duration type whose effect a save always gives [`DEATH_PRIORITY`]
/// (`CGameEffect::GetAnimationPriority` 0x00A65380 tests it first, CGameEffect.cpp:87).
const DEATH_DURATION_TYPE: i32 = 6;
/// The priority `CGameEffect::GetAnimationPriority` (0x00A65380) answers for an effect of [`DEATH_DURATION_TYPE`],
/// whatever the effect stores.
const DEATH_PRIORITY: i32 = 999;
/// The first effect type that is a row of effects.gda rather than one of the engine's own: from it up,
/// `CGameEffect::GetAnimationPriority` (0x00A65380) answers 0 for an effect that has no animation.
const FIRST_TABLE_TYPE: i32 = 12;

/// An effect on an object (`GME1`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedEffect {
    /// SavegameEffectID (16613).
    pub id: i32,
    /// SavegameEffectType (16614): effects.gda's row.
    pub kind: i32,
    pub duration_type: i32,
    /// The duration and the time elapsed of it, in milliseconds as the save keeps them (16616, 16618).
    pub duration_ms: i32,
    pub elapsed_ms: i32,
    pub animation: i32,
    /// SavegameEffectPriority (16620) as saved: the effect's stored priority; none where the struct lacks it and the
    /// effect keeps its constructor's 0 ([`SavedEffect::priority`] is what a save of the effect carries).
    pub saved_priority: Option<i32>,
    /// The effect's creator, -1 where the struct has none (the constructor's).
    pub creator: u32,
    pub ability: i32,
    /// SavegameEffectResource2 (16625, +0x78): the area-of-effect object's id; none where absent or `-1`
    /// (`NO_OBJECT`, the constructor's sentinel; `CGameEffect::ReadFromSave` 0x00A656F0).
    pub aoe_object_id: Option<u32>,
    /// SavegameEffectFlags (16627); none where the struct lacks it or leaves it unset, and the effect keeps its
    /// constructor's flags (`IsFieldUnset` at 0x00A656F0, CGameEffect.cpp:253).
    pub flags: Option<i32>,
    /// SavegameEffectEngineData (16624), read only where the struct has the field.
    pub engine: DataArrays,
    /// SavegameDataarray (16640): the effect's own arguments.
    pub data: DataArrays,
}

impl SavedEffect {
    /// The priority a save of the effect carries: what `CGameEffect::WriteToSave` (0x00A65490, CGameEffect.cpp:149)
    /// puts in SavegameEffectPriority, the answer of `CGameEffect::GetAnimationPriority` (0x00A65380) in its order.
    /// [`DEATH_PRIORITY`] for [`DEATH_DURATION_TYPE`] whatever is stored; then 0 for a type of [`FIRST_TABLE_TYPE`] and
    /// up with no animation; then the stored priority, the constructor's 0 where the struct had none (0x00A652A0).
    pub fn priority(&self) -> i32 {
        if self.duration_type == DEATH_DURATION_TYPE {
            return DEATH_PRIORITY;
        }
        if self.animation == 0 && self.kind >= FIRST_TABLE_TYPE {
            return 0;
        }
        self.saved_priority.unwrap_or(0)
    }

    fn read(s: &Struct<'_>) -> Self {
        let int = |label| fields::int(s, label).unwrap_or(0);
        Self {
            id: int(l::EFFECT_ID),
            kind: int(l::EFFECT_TYPE),
            duration_type: int(l::EFFECT_DURATION_TYPE),
            duration_ms: int(l::EFFECT_DURATION),
            elapsed_ms: int(l::EFFECT_TIME_INDEX),
            animation: int(l::EFFECT_ANIMATION),
            saved_priority: fields::int(s, l::EFFECT_PRIORITY),
            creator: fields::dword(s, l::EFFECT_CREATOR).unwrap_or(super::NO_OBJECT),
            ability: int(l::EFFECT_ABILITY_ID),
            aoe_object_id: fields::dword(s, l::EFFECT_RESOURCE2).filter(|&v| v != super::NO_OBJECT),
            flags: fields::unset_aware(s, l::EFFECT_FLAGS, fields::int),
            engine: DataArrays::of(s, l::EFFECT_ENGINE_DATA),
            data: DataArrays::of(s, l::DATAARRAY),
        }
    }
}

/// A struct's effects (16623) in the list's order.
pub(super) fn effects(s: &Struct<'_>) -> Vec<SavedEffect> {
    s.structs(l::EFFECT_LIST).iter().map(SavedEffect::read).collect()
}

/// A command of an object's queue, or the one its action queue has under way (`CMD1`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedCommand {
    /// SavegameCommandCommandID (16722): commands.gda's row (`COMMAND_TYPE_*`).
    pub kind: u8,
    pub is_static: bool,
    pub player_issued: bool,
    /// SavegameCommandData (16725): the command's parameter block (`CDataArrays`).
    pub data: DataArrays,
}

impl SavedCommand {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            kind: fields::byte(s, l::COMMAND_COMMANDID).unwrap_or(0),
            is_static: fields::flag(s, l::COMMAND_STATIC).unwrap_or(false),
            player_issued: fields::flag(s, l::COMMAND_PLAYER_ISSUED).unwrap_or(false),
            data: DataArrays::of(s, l::COMMAND_DATA),
        }
    }
}

/// A sub-action of the command under way (`SAC1`), as the engine puts it back on a load, raw.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedSubaction {
    /// SavegameSubactionID (16731): its type.
    pub kind: u32,
    /// SavegameSubactionCoreSubaction (16732).
    pub flag: bool,
    pub interruptable: u8,
    /// The elapsed and last-elapsed milliseconds (16734, 16735), the duration (16736, 0 untimed) and the delay still
    /// to spend (16737).
    pub elapsed_ms: i32,
    pub last_ms: i32,
    pub length_ms: i32,
    pub delay_ms: i32,
    pub data: DataArrays,
}

impl SavedSubaction {
    fn read(s: &Struct<'_>) -> Self {
        let int = |label| fields::int(s, label).unwrap_or(0);
        Self {
            kind: fields::dword(s, l::SUBACTION_ID).unwrap_or(0),
            flag: fields::flag(s, l::SUBACTION_CORE_SUBACTION).unwrap_or(false),
            interruptable: fields::byte(s, l::SUBACTION_CORE_INTERRUPTABLE).unwrap_or(0),
            elapsed_ms: int(l::SUBACTION_TIME_INDEX),
            last_ms: int(l::SUBACTION_LAST_TIME_INDEX),
            length_ms: int(l::SUBACTION_LENGTH),
            delay_ms: int(l::SAVE_NAME_SUBACTION_START_TIME),
            data: DataArrays::of(s, l::SUBACTION_DATA),
        }
    }
}

/// An object's queued commands (16721) in order.
pub(super) fn commands(s: &Struct<'_>) -> Vec<SavedCommand> {
    s.structs(l::COMMAND_LIST).iter().map(SavedCommand::read).collect()
}

/// An object's action queue (`CAQ1`, 16740): the command under way, and its sub-actions, a list (perhaps empty) where
/// the object has the queue and none where it has not.
pub(super) fn action_queue(s: &Struct<'_>) -> (Option<SavedCommand>, Option<Vec<SavedSubaction>>) {
    let Some(queue) = s.child(l::CURRENT_ACTION_QUEUE) else {
        return (None, None);
    };
    let current = queue.child(l::CURRENT_COMMAND).map(|c| SavedCommand::read(&c));
    let subactions = queue
        .structs(l::SUBACTION_LIST)
        .iter()
        .map(SavedSubaction::read)
        .collect();
    (current, Some(subactions))
}
