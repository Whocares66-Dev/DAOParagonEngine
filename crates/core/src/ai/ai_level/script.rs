use super::{clear_ai_level, request_ai_level_update, store_ai_level};
use crate::world::World;

/// `SetAILevel` (command 222, `ScriptCommand::SETAILEVEL` 0x00659E40), on the object `GetObjectById` finds
/// (0x00659E80): -1 clears the lock (+0x2B4, 0x00659E9E) and runs the object's own `UpdateAILevel` (slot 0x154, `CALL
/// EDX` at 0x00659EA8: [`request_ai_level_update`], a creature's or a placeable's, nothing for another class). Any
/// other value goes through `ForScript_SetAILevel` (0x0064B480) and the lock is then set whatever it answered: it does
/// nothing while the lock is already set (a second pin is ignored), nothing for the level already held, and
/// `AIMaster::SetAILevel` (0x0064B400) takes only 0..=4 (an unsigned compare: another value stores nothing, though the
/// lock is set). The exe's five level lists are this stored level (`LevelList::AddUnique` 0x0064B2B0, `Remove`
/// 0x0064B210, `ClearAILevel` 0x0064B240 are the store and its undo).
pub fn set_ai_level(world: &mut World, o: u32, level: i32) {
    if world.object(o).is_none() {
        return; // JZ at 0x00659E89
    }
    let Some(c) = world.activity_mut(o) else { return };
    if level == -1 {
        c.ai_level.lock = false; // 0x00659E9E
        request_ai_level_update(world, o); // slot 0x154, CALL EDX at 0x00659EA8
        return;
    }
    for_script_set_ai_level(world, o, level); // CALL 0x0064B480 at 0x00659EC0
    if let Some(c) = world.activity_mut(o) {
        c.ai_level.lock = true; // 0x00659EC5
    }
}

/// `ScriptBackend::ForScript_SetAILevel` (0x0064B480) alone, as `Orders::Talk` (0x007F64C0) calls it on its target:
/// nothing while the lock (+0x2B4) is set or for the level held; -1 clears the level (`AIMaster::ClearAILevel`
/// 0x0064B240: a level of 0..=4 taken off its list, then slot 0x150 stores -1); 0..=4 stored (`AIMaster::SetAILevel`
/// 0x0064B400); anything else nothing. The lock is left as it is (the script command sets it after). The level held is
/// the object's +0x2B0 ([`super::ai_level`]): a placeable, trigger or area of effect holds 0 from its making, so 0 asked of a
/// new one keeps its place on list 0, and -1 takes it off.
pub(crate) fn for_script_set_ai_level(world: &mut World, o: u32, level: i32) {
    let Some(c) = world.activity(o) else { return };
    // ForScript_SetAILevel 0x0064B480: 0x0064B484 `cmp [eax+0x2b4], 0; jnz ret0`, 0x0064B491 `cmp [eax+0x2b0], edx;
    // jnz`.
    if c.ai_level.lock || c.ai_level.level == level {
        return;
    }
    // ForScript_SetAILevel 0x0064B480: 0x0064B4A1 `cmp edx, -1; jnz`, then ClearAILevel 0x0064B240 (CALL at
    // 0x0064B4A7).
    if level == -1 {
        clear_ai_level(world, o); // CALL 0x0064B4A7
        return;
    }
    // ForScript_SetAILevel 0x0064B480: 0x0064B4AF `cmp edx, 4; ja ret0` (unsigned), then SetAILevel, which tests it
    // again.
    store_ai_level(world, o, level);
}
