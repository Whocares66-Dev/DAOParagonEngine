use super::{clear_ai_level, request_ai_level_update, store_ai_level};
use crate::world::World;

/// Script command 222 (ScriptCommand::SETAILEVEL 0x00659E40). A -1 unlocks the object and asks its
/// own UpdateAILevel. Any other value pins it after [for_script_set_ai_level], even if the level was
/// already pinned or invalid. Only [store_ai_level] moves the object into a level list.
pub fn set_ai_level(world: &mut World, o: u32, level: i32) {
    if world.object(o).is_none() {
        return; // JZ at 0x00659E89
    }
    if level == -1 {
        let Some(c) = world.activity_mut(o) else { return };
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
