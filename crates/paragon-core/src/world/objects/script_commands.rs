//! The script functions of objects, by their numbers in script.ldf.

use crate::game::Game;
use crate::scripting::delivery::through_functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::state::object::ObjectType;

mod activity;
mod fields;
mod location;
mod visual_effects;

pub use activity::set_active;
pub(crate) use activity::{deactivate_hostiles, reactivate_hostiles};
pub(crate) use fields::{FIELDS, HEALTH_PATH, NOT_PLACEABLE, OBJECT_ONLY, PLACEABLE_ONLY, TEXTS};
pub(crate) use location::{GET_SAFE_LOCATION_RADIUS, LOCATION_SAFE_RADIUS, SAFE_POSITION_REACH, SNAP_MOVE_SQUARED};
pub use location::{SET_LOCATION_FACING_Y_SCALE, set_location_facing, set_location_orientation};
pub use visual_effects::anim_event_vfx_instant;

/// The type bytes of an item property's handle and a player's (ENGINE_STRUCTURE_4 and 5).
#[cfg(test)]
pub(crate) const ITEM_PROPERTY: u8 = 0x14;
pub(crate) const PLAYER: u8 = 0x15;

/// The player handle GetLocalPlayer (0x00656EF0) pushes for an object with no variable table, or none found: the 32-bit
/// -1 of `OR ESI, 0xffffffff` at 0x00656FE6.
pub(crate) const NO_TABLE_PLAYER: u64 = u32::MAX as u64;

/// The text between `<summary>` and `</summary>` (GetPlotSummary 0x006640B0): empty where the text has no such pair.
pub(crate) fn get_plot_summary(text: &str) -> &str {
    const OPEN: &str = "<summary>";
    let Some(start) = text.find(OPEN).map(|i| i + OPEN.len()) else {
        return "";
    };
    // 0x00664256: both tags are found from position 0, and substr's count is the unsigned close - (open + length): a
    // close tag before the open tag's end wraps it to a huge count, which substr clamps to the text's end, so the rest
    // of the text after the open tag comes back.
    text.find("</summary>").map_or("", |end| {
        if end >= start {
            &text[start..end]
        } else {
            &text[start..]
        }
    })
}

/// The last model level of detail `Lod::IsModelLevelAtMost2` (0x007C4990) lets through: `CMP EAX, 0x2` at 0x007C499F,
/// `SETLE` at 0x007C49A2 (signed, so no model's -1 is in).
pub(crate) const VFX_INSTANT_LAST_MODEL_LEVEL: i32 = 2;

/// An object array's ids.
pub(crate) fn pop_objects(m: &mut Machine) -> Result<Vec<u32>, String> {
    match m.pop()? {
        Value::Array(_, elements) => Ok(elements.to_vec().iter().filter_map(Value::object).collect()),
        v => Err(format!("an array wanted, {v:?} found")),
    }
}

/// `ScriptCommand::SETHEALTH` (0x0065A250), SetPlaceableHealth: the object found by `GetObjectById` (an area, the
/// module or the party none), its slot 0x124 called with the value's low 16 bits sign-extended (`MOVSX ECX, word` at
/// 0x0065A298) and the flag 1 (0x0065A2A5). A creature's is `CCCreature::SetCurrentHealth` (0x006A7DD0): property 7's
/// current, which kills at 0 as any health change does; a placeable's `CCPlaceable::SetCurrentHealth` (0x0074E8E0). Any
/// other object gets its own class's slot 0x124, while GetHealth's slot 0x120 answers a waypoint 1 and every other
/// object -1 (`World::health_of`), so Paragon stores no value for it.
pub fn set_health(game: &mut Game<'_>, o: u32, value: i32) {
    let value = i32::from(value as i16); // 0x0065A298
    match game.world.object(o).map(|x| x.kind) {
        Some(ObjectType::Creature) => {
            crate::world::creature::life::set_property(
                game,
                o,
                crate::game::combat::HEALTH,
                crate::world::properties::CURRENT,
                value as f32,
            );
        }
        Some(ObjectType::Placeable) => through_functions(game, |f| f.set_placeable_current_health(o, value)),
        _ => {}
    }
}

/// The table number GetHashedM2DAInt (0x00654700) asks of no table, pushing 0 (`CMP EAX,-0x1 / JZ` at 0x0065476C).
pub const HASHED_M2DA_NO_TABLE: i32 = -1;
/// The dog's tag, the literal SetName compares an object's tag with (0x0066BA00, `0066babf`).
pub(crate) const DOG_TAG: &str = "gen00fl_dog";
#[cfg(test)]
mod clear_type2_effect_visuals_in_area_tests;
#[cfg(test)]
mod creature_set_active_tests;
#[cfg(test)]
mod deactivation_animation_tests;
#[cfg(test)]
mod health_tests;
#[cfg(test)]
mod hostiles_tests;
#[cfg(test)]
mod instant_vfx_tests;
#[cfg(test)]
mod jump_tests;
#[cfg(test)]
mod line_of_sight_tests;
#[cfg(test)]
// An object's orientation vector (`CCObject` +0x130) as the exe keeps it: written raw by `CCObject::SetOrientation`
// (0x00694CE0) from each writer, its yaw alone the facing, and read in 3-D by the melee ring and GetAngleBetweenObjects
// (DAOLib dev/script_commands/posorient.md, "Who can leave a creature's +0x130 tilted or not unit"; dev/TURN_BASED.md,
// "The angle's sign").
mod orientation_tests;
