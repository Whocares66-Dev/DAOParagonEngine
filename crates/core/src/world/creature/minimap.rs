//! `CCCreature::GetMinimapFlags`.

/// `CCCreature::GetMinimapFlags` (0x006A4270), the word the map movies draw a creature's dot by: 1 the hostile byte (+0x4E8), 2 in
/// the party (+0x4F8, which the creature's update sets from `CCParty::IsInParty`, 0x006BD4D0), 4 shown as an ally on the map
/// (+0xCB4, ShowAsAllyOnMap), 8 the controlled creature itself (`CClientExoApp::GetControlledCreatureId`). The hostile byte
/// +0x4E8 is the cached IsHostile, which `CCCreature::OnGroupChanged` (0x006B8250) writes as `GetGroupHostility(party+0x1E4, group+0x3C0) == 1`
/// ([`crate::game::combat::perception::cache_hostility`]; party+0x1E4 is the party's group, [`crate::game::party::membership::PARTY_GROUP`]), not the hostility to
/// the controlled creature. `0` for a creature that is not there.
pub fn get_minimap_flags(world: &crate::world::World, creature: u32, controlled: u32) -> i32 {
    let Some(o) = world.get(creature) else {
        return MINIMAP_NONE;
    };
    let ally = o.state.get("show_as_ally_on_map").is_some_and(|v| *v != 0);
    let flag = |set: bool, bit: i32| if set { bit } else { MINIMAP_NONE };
    flag(
        crate::gui::explore_actions::is_hostile(world, creature),
        MINIMAP_HOSTILE,
    ) | flag(crate::game::party::membership::in_party(world, creature), MINIMAP_PARTY)
        | flag(ally, MINIMAP_ALLY)
        | flag(creature == controlled, MINIMAP_CONTROLLED)
}

/// [`get_minimap_flags`]' answer for no flag, and for a creature that is not there (0x006A4270).
pub const MINIMAP_NONE: i32 = 0;
/// [`get_minimap_flags`]' bit for a hostile creature (the cached IsHostile, +0x4E8; 0x006A4270).
pub const MINIMAP_HOSTILE: i32 = 1;
/// [`get_minimap_flags`]' bit for a party member (+0x4F8; 0x006A4270).
pub const MINIMAP_PARTY: i32 = 2;
/// [`get_minimap_flags`]' bit for a creature shown as an ally on the map (0x006A4270).
pub const MINIMAP_ALLY: i32 = 4;
/// [`get_minimap_flags`]' bit for the controlled creature (0x006A4270).
pub const MINIMAP_CONTROLLED: i32 = 8;
