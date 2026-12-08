use crate::world::World;

/// `GameModeExplore::AutoLevelUpParty` (0x0070D760): the party members, in the party's order, that the mode's enter
/// sends the auto level-up to: one that can level up (+0xB84) and whose auto level-up setting (the party data's,
/// `GetAutoLevelUp`) is not 0.
pub fn auto_level_up_party(world: &World) -> Vec<u32> {
    world
        .party_state()
        .membership
        .active()
        .iter()
        .copied()
        .filter(|&o| auto_levels_up(world, o))
        .collect()
}

/// The walk's test of one member (0x0070D760's loop body): it can level up (+0xB84) and its auto level-up setting (the
/// party data's, `GetAutoLevelUp`) is not 0.
fn auto_levels_up(world: &World, o: u32) -> bool {
    world.interface().can_level_up.contains(&o) && world.interface().auto_level_up.get(&o).is_some_and(|a| *a != 0)
}

/// `GameModeExplore::AutoLevelUpParty` (0x0070D760) as a walk the host steps: the next member to send the auto level-up
/// to, among the active party's places `from` up to `count` (the party's size as the walk began, read once at its
/// head), with the place to go on from. Each member is tested when its turn comes, after the member before it was sent
/// its message: `Messages::Send` is synchronous and the handler (`GUICharGenBase::HandleMessage` 0x007FCF60) delivers
/// CHARGEN_AUTOLEVEL at once, so a level-up script that changes a later member's flag or setting changes whether that
/// member is sent.
pub fn auto_level_up_next(world: &World, from: usize, count: usize) -> Option<(usize, u32)> {
    let members = world.party_state().membership.active();
    (from..count.min(members.len())).find_map(|at| {
        let o = members[at];
        auto_levels_up(world, o).then_some((at + 1, o))
    })
}

#[cfg(test)]
#[path = "auto_level_tests.rs"]
mod tests;
