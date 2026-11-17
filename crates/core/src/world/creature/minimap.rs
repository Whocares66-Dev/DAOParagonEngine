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

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::creature::tests_support::show_as_ally_on_map;
    use crate::world::state::object::ObjectType;

    /// ShowAsAllyOnMap (0x006665C0): the flag it sets is the one `GetMinimapFlags` (0x006A4270) reads as 4 (+0xCB4), and
    /// cleared it gives none.
    #[test]
    fn showasallyonmap_0x006665c0_the_flag_is_minimap_flag_four() {
        let (mut w, hero, other) = minimap_world();
        show_as_ally_on_map(&mut w, other, 9);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_ALLY);
        show_as_ally_on_map(&mut w, other, 0);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_NONE);
    }

    /// A world with a creature outside the party, none of its minimap bytes set, and the hero.
    fn minimap_world() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
        (w, hero, other)
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): with none of +0x4E8, +0x4F8, +0xCB4 set and not the controlled one, 0.
    #[test]
    fn get_minimap_flags_no_flag_set_answers_zero() {
        let (w, hero, other) = minimap_world();
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_NONE);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the cached hostile byte +0x4E8 adds 1 (0x006A42CE, 0x006A42D9).
    #[test]
    fn get_minimap_flags_the_hostile_byte_adds_one() {
        let (mut w, hero, other) = minimap_world();
        w.get_mut(other)
            .unwrap()
            .state
            .insert(crate::game::combat::perception::IS_HOSTILE, 1);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_HOSTILE);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the in-party byte +0x4F8 (`CCParty::IsInParty`) adds 2 (0x006A42C9): a
    /// follower made ACTIVE, not the controlled creature.
    #[test]
    fn get_minimap_flags_the_in_party_byte_adds_two() {
        let (mut w, hero, other) = minimap_world();
        crate::game::party::membership::set_follower_state(&mut w, other, crate::game::party::membership::ACTIVE);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_PARTY);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): ShowAsAllyOnMap's byte +0xCB4 adds 4 (0x006A42B5).
    #[test]
    fn get_minimap_flags_shown_as_ally_adds_four() {
        let (mut w, hero, other) = minimap_world();
        w.get_mut(other).unwrap().state.insert("show_as_ally_on_map", 1);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_ALLY);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the creature's own id equal to `GetControlledCreatureId` adds 8 (SETNZ,
    /// SUB 1, AND 8 at 0x006A4297-0x006A42A3); the same creature with another controlled gets no 8.
    #[test]
    fn get_minimap_flags_the_controlled_creature_adds_eight() {
        let (w, hero, other) = minimap_world();
        assert_eq!(super::get_minimap_flags(&w, other, other), super::MINIMAP_CONTROLLED);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_NONE);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the four bits add independently, all set giving 15.
    #[test]
    fn get_minimap_flags_all_bits_add_together() {
        let (mut w, _, other) = minimap_world();
        crate::game::party::membership::set_follower_state(&mut w, other, crate::game::party::membership::ACTIVE);
        w.get_mut(other)
            .unwrap()
            .state
            .insert(crate::game::combat::perception::IS_HOSTILE, 1);
        w.get_mut(other).unwrap().state.insert("show_as_ally_on_map", 1);
        assert_eq!(
            super::get_minimap_flags(&w, other, other),
            super::MINIMAP_HOSTILE | super::MINIMAP_PARTY | super::MINIMAP_ALLY | super::MINIMAP_CONTROLLED
        );
        assert_eq!(super::get_minimap_flags(&w, other, other), 15);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): with no client app the controlled id is -1 (`OR EDI,-1` 0x006A427F), so
    /// no creature, the hero included, gets 8.
    #[test]
    fn get_minimap_flags_no_controlled_creature_gives_no_eight() {
        let (w, hero, other) = minimap_world();
        let none = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(super::get_minimap_flags(&w, hero, none), super::MINIMAP_PARTY);
        assert_eq!(super::get_minimap_flags(&w, other, none), super::MINIMAP_NONE);
    }
}
