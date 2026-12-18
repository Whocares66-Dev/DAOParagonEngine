/// `EC::Cutscene::Actor::ActionDrawWeapon::Reset` (0x007D1260): both hands' weapons back on their sheathed nodes, slot
/// 3 by column 0x7083F7D4 and slot 4 by 0xA4C2C80B (`AttachSlot` 0x007CFDB0, the sheathed columns), as `(main drawn,
/// off drawn)`. It is the action's slot +0x8, which `Actor::Reset` (0x007D8920, CALL at 0x007D8A91) runs on every
/// action of every actor at the cut's teardown (`CutscenePlayer::Teardown` 0x007E10A0), updated or not; a seek's
/// `ResetActions` (0x007D0B20) calls slot +0xC instead.
pub fn action_draw_weapon_reset() -> (bool, bool) {
    (false, false)
}

/// The creatures whose weapons the cut holds, each with what it asks: those of the cut playing (their actions' ask,
/// sheathed before one), and those the conversation still has bound between two line cuts (a creature is let go when
/// the conversation releases it, not when a cut is torn down: 0x007CF3D0 only marks it), whose weapons the last cut's
/// teardown sheathed ([`action_draw_weapon_reset`]) or no cut drew.
pub fn include_bound_weapons(playing: &mut Vec<(u32, (bool, bool))>, bound: &[u32]) {
    for &object in bound {
        if !playing.iter().any(|&(id, _)| id == object) {
            playing.push((object, action_draw_weapon_reset()));
        }
    }
}
