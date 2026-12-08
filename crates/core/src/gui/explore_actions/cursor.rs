use super::{
    ActionHost, KIND_ATTACK, KIND_INVALID, KIND_TALK, KIND_USE, get_primary_action_kind, get_secondary_action_kind,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::interact::interactive;
use crate::world::state::object::ObjectType;
use std::borrow::Cow;

/// The cursor names `GameModeExplore::GetObjectCursorName` (0x0070CDA0) gives a creature: "standard" from the start.
pub const CURSOR_STANDARD: &str = "standard";
/// Kind 4, an attack the party may carry out (0x0070CE4F).
pub const CURSOR_ATTACK: &str = "attack";
/// Kind 3 on a creature whose +0xC94 byte is set (a statue).
pub const CURSOR_EXAMINE: &str = "examine";
/// Kind 3 on any other.
pub const CURSOR_CONVERSE: &str = "converse";
/// Kind 8.
pub const CURSOR_CHEST: &str = "chest";
/// Kind -1 on a creature whose in-party byte (+0x4F8) is clear.
pub const CURSOR_INVALID: &str = "invalid";

/// (`PUSH 0x64` at 0x0070CF40 and 0x0070CF96).
pub(super) const PLACEABLE_INTERACTIONS: i32 = 100;
/// Its column `CursorID`, by the hash the exe gives the table's string getter (0x0070CF69 and 0x0070CFA6).
pub(super) const CURSOR_ID_COLUMN: u32 = 0x4F6F_860F;
/// Its column `Disabledcursorid`, read where the controlled creature cannot do the action (0x0070CF73).
pub(super) const DISABLED_CURSOR_ID_COLUMN: u32 = 0xD930_276D;
/// What is put on a name while the act button is down (the string at 0x00B16670, 0x0070CFDD).
const CURSOR_PRESSED_SUFFIX: &str = "_pressed";

/// `GameModeExplore::GetObjectCursorName` (0x0070CDA0): the cursor's name for the object under the pointer, which
/// `GameModeExplore::UpdateCursorShape` (0x0070F600) asks for. `secondary` is input 0x32 `ShowSecondaryInteraction`
/// down (0x0070CE05, 0x0070CF2E), `act_down` input 0x49 `Pre_PerformAction` down (0x0070CFD4).
///
/// The name starts as "standard" (0x0070CDD2). A creature (type byte 6): [`creature_cursor_name`] of the kind its click
/// carries out, the secondary's (0x0070CC50) with `secondary`, else the primary's (0x0070CAD0). A placeable (type
/// byte 10) whose interactive byte (+0x42C) is set: the cell of `placeable_interactions` at its action (`GetAction`,
/// slot 0x100) and a column. With `secondary` that is Action1's `CursorID` and the controlled creature is not asked
/// (0x0070CF7D); else Action0's, `CursorID` where the controlled creature's `CanPerformPlaceableAction` (0x006A8860,
/// which rewrites the placeable's labels: `world` is changed) answers true and `Disabledcursorid` where not. An empty
/// cell is the empty name. Any other object keeps "standard". Last, a name that is not "standard" exactly (the whole
/// compare with case, 0x004C0E80 at 0x0070CFB7) has "_pressed" put on while `act_down`.
///
/// A row or column the table lacks leaves the name as it was, "standard": the getter (`M2DA::GetStringByRowId`
/// 0x004EBD80, the slot +0x20 called at 0x0070CFAE) is taken to write nothing where `C2DASource::FindRowAndColumn`
/// (0x004EBBF0) fails, as `M2DA::GetFloatByRowId` (0x004EBDD0) does; its own code is not in the facts store.
///
/// Left: the action cut to 16 bits (`MOVZX` at 0x0070CF1C, 0x0070CF8B), where every action is a row of the table, and
/// the controlled creature passed on with no test (0x0070CF4F), where the one caller runs in explore and combat, which
/// have one. An object not in the world has no pointer to be asked with: "standard" here.
pub fn get_object_cursor_name(
    world: &mut World,
    host: &dyn ActionHost,
    object: u32,
    secondary: bool,
    act_down: bool,
) -> String {
    let name = match world
        .get(object)
        .map(|o| (o.kind, world.standing(object).is_some_and(interactive)))
    {
        Some((ObjectType::Creature, _)) => {
            let kind = if secondary {
                get_secondary_action_kind(world, host, object)
            } else {
                get_primary_action_kind(world, host, object)
            };
            Cow::Borrowed(super::creature_cursor_name(world, host.data(), object, kind))
        }
        Some((ObjectType::Placeable, true)) => {
            use crate::world::objects::placeable::placeable_action;
            use crate::world::objects::placeables::can_perform_placeable_action;
            let data = host.data();
            let (action, column) = if secondary {
                (placeable_action(world, data, object, 1), CURSOR_ID_COLUMN)
            } else {
                let action = placeable_action(world, data, object, 0);
                let controlled = crate::game::party::selection::controlled(world.party_state());
                if can_perform_placeable_action(world, data, controlled, object, action) {
                    (action, CURSOR_ID_COLUMN)
                } else {
                    (action, DISABLED_CURSOR_ID_COLUMN)
                }
            };
            data.and_then(|d| d.m2da_string_hashed(PLACEABLE_INTERACTIONS, column as i32, action))
                .map_or(Cow::Borrowed(CURSOR_STANDARD), Cow::Owned)
        }
        _ => Cow::Borrowed(CURSOR_STANDARD),
    };
    if act_down && name != CURSOR_STANDARD {
        match name {
            Cow::Borrowed(name) => [name, CURSOR_PRESSED_SUFFIX].concat(),
            Cow::Owned(mut name) => {
                name.push_str(CURSOR_PRESSED_SUFFIX);
                name
            }
        }
    } else {
        name.into_owned()
    }
}

/// The creature half of `GameModeExplore::GetObjectCursorName` (0x0070CDA0): the cursor's name for a creature by the
/// `kind` its click carries out (the primary's, or the secondary's with input 0x32 down: the caller's).
///
/// 4 is "attack", or "standard" where bit 4 ([`crate::game::effects::FLAG_DISABLE_COMBAT`], `test bl, 4` 0x0070CE4A) is
/// set in the party's common effect flags (0x0070CE34: with no party object the flags are 0, so "attack"); 3 is
/// "examine" for a creature whose byte +0xC94 is set (`Statue::is_statue`), else "converse"; 8 is "chest"; -1 is
/// "invalid" where the creature's byte +0x4F8 (`Stub::GetByte_0xC`, 0x0070CEC0; set from `CCParty::IsInParty`,
/// [`crate::game::party::membership::in_party`]) is clear; anything else "standard".
pub(crate) fn creature_cursor_name(world: &World, data: Option<&dyn Data>, creature: u32, kind: i32) -> &'static str {
    match kind {
        KIND_ATTACK => {
            let flags = if world.party() == OBJECT_INVALID {
                0
            } else {
                crate::game::effects::queries::common_effect_flags(world, data)
            };
            if flags & crate::game::effects::FLAG_DISABLE_COMBAT != 0 {
                CURSOR_STANDARD
            } else {
                CURSOR_ATTACK
            }
        }
        KIND_TALK if world.creature(creature).is_some_and(|o| o.statue.is_statue) => CURSOR_EXAMINE,
        KIND_TALK => CURSOR_CONVERSE,
        KIND_USE => CURSOR_CHEST,
        KIND_INVALID if !crate::game::party::membership::in_party(world, creature) => CURSOR_INVALID,
        _ => CURSOR_STANDARD,
    }
}
