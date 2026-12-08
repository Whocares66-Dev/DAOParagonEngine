use crate::world::World;

/// The stats flag every creature's plate has, its name (`StatsFloaty::Update` 0x00764E40: the 1 stored at 0x00764EB0).
const STATS_NAME: i32 = 1;
/// The flags a hostile, a party member's or an in-combat creature's plate has instead, its name and health bar (the 3
/// stored at 0x00764FAB).
const STATS_NAME_AND_HEALTH: i32 = 3;
/// The class's mana (`CCCreatureStats::ClassHasMana` 0x0071A060, the 8 at 0x00764FCF).
const STATS_MANA: i32 = 8;
/// Dead (the cached IsDead byte +0x508, the 0x10 at 0x00764FF9).
const STATS_DEAD: i32 = 0x10;
/// Hostile (the cached IsHostile byte +0x4E8, the 0x20 at 0x0076500D).
const STATS_HOSTILE: i32 = 0x20;
/// In the party (the in-party byte +0x4F8, the 0x40 at 0x00764FE7).
const STATS_IN_PARTY: i32 = 0x40;

/// What `StatsFloaty::Update` (0x00764E40) reads of a creature for its plate's flags.
#[derive(Clone, Copy, Debug, Default)]
pub struct StatsFlagInputs {
    /// The cached IsHostile byte (+0x4E8, read at 0x00764F88 and 0x00764FFE).
    pub hostile: bool,
    /// The in-party byte (+0x4F8, read at 0x00764F97 and 0x00764FD6).
    pub in_party: bool,
    /// `CCCreature::IsInCombat` (0x006A2580, called at 0x00764FA2): the combat word `[[+0xC60]]` is 1.
    pub in_combat: bool,
    /// `CCCreatureStats::ClassHasMana` (0x0071A060, called at 0x00764FC0): the stats' byte +0x6C.
    pub class_has_mana: bool,
    /// The cached IsDead byte (+0x508, read at 0x00764FEA).
    pub dead: bool,
}

/// `StatsFloaty::Update` (0x00764E40): a creature's stats flags (0x00764EB0-0x00765016). The name always; the health
/// bar too for one hostile, in the party or in combat (each tested in that order, the first set deciding); then each of
/// the class's mana, dead, hostile and in the party adds its own bit.
pub fn stats_flags(i: StatsFlagInputs) -> i32 {
    let mut flags = if i.hostile || i.in_party || i.in_combat {
        STATS_NAME_AND_HEALTH
    } else {
        STATS_NAME
    };
    for (set, bit) in [
        (i.class_has_mana, STATS_MANA),
        (i.in_party, STATS_IN_PARTY),
        (i.dead, STATS_DEAD),
        (i.hostile, STATS_HOSTILE),
    ] {
        if set {
            flags += bit;
        }
    }
    flags
}

/// The numbers a stats plate sends and compares (`StatsFloaty::Update` 0x00764E40, kept at +0x50..+0x5C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsNumbers {
    pub flags: i32,
    pub current: i32,
    pub total: i32,
    pub rank: i32,
}

/// `StatsFloaty::Update` (0x00764E40): the name a plate sends. The owner's localized name (its LocString +0xD4, read at
/// 0x00764E81-0x00764E9B); where that is empty (the length tested at 0x00765025), the owner's tag (+0x78, assigned at
/// 0x0076503C), for a creature and any other owner alike.
pub fn stats_floaty_name(mut name: String, tag: &str) -> String {
    if name.is_empty() {
        name.push_str(tag);
    }
    name
}

/// `CCCreatureStats::ClassHasMana` (0x0071A060, called by `StatsFloaty::Update` at 0x00764FC0): the stats' byte +0x6C,
/// which `SetClassHasMana` (0x0071A070) sets to cla_ BUsesMana at the class, the creature's CurrentClass property (27,
/// `GetClass` 0x0071B010) as its base.
pub fn class_has_mana(world: &World, data: Option<&dyn crate::world::game::Data>, creature: u32) -> bool {
    let class = world.property(
        creature,
        crate::game::abilities::gate::CURRENT_CLASS,
        crate::world::properties::BASE,
    );
    crate::game::abilities::gate::uses_mana(data.unwrap_or(&crate::game::NoTables), class as i32)
}

/// `StatsFloaty::Update` (0x00764E40): the owner's plate numbers. An owner that is not a creature has flags 1 and zeros
/// (0x00764ECA). A creature's health is property 7's current (slot 0x24) and total (slot 0xC), truncated
/// (`_ftol2_sse`), 0 for one it lacks; its rank the attribute +0x4B0 (state `rank`); its flags [`stats_flags`] of the
/// cached IsHostile, the in-party byte (given, `in_party`), the combat word, the class's mana (given: the class table's
/// BUsesMana) and dead.
pub fn stats_floaty_numbers(world: &World, owner: u32, in_party: bool, class_has_mana: bool) -> StatsNumbers {
    let Some(o) = world.creature(owner) else {
        return StatsNumbers {
            flags: STATS_NAME,
            ..StatsNumbers::default()
        };
    };
    let health = |kind| world.property(owner, crate::game::combat::HEALTH, kind) as i32;
    StatsNumbers {
        flags: stats_flags(StatsFlagInputs {
            hostile: o.hostility.is_hostile,
            in_party,
            in_combat: o.combat.is_in_combat(),
            class_has_mana,
            dead: world.creature_dead(owner),
        }),
        current: health(crate::world::properties::CURRENT),
        total: health(crate::world::properties::TOTAL),
        rank: o.profile.rank,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// Fixture: cla_data (table 3) with class 1 `BUsesMana` 0 and class 2 1.
    const CLASSES: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(3, "BUsesMana", 2, 1), (3, "BUsesMana", crate::test_support::ANY, 0)],
        ..crate::test_support::Tables::NONE
    };

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300), finding the class property (27) changed (0x0071E3CC),
    /// sets the class's mana flag from it (`SetClassHasMana` 0x0071A070): the flag follows the class, mana for class 2
    /// and stamina once it is class 1.
    #[test]
    fn refresh_creature_attributes_0x0071e300_the_mana_flag_follows_the_class() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        let class = (
            crate::game::abilities::gate::CURRENT_CLASS,
            crate::world::properties::BASE,
        );
        world.store_property(c, class.0, class.1, 2.0);
        assert!(class_has_mana(&world, Some(&CLASSES), c));
        world.store_property(c, class.0, class.1, 1.0);
        assert!(!class_has_mana(&world, Some(&CLASSES), c));
    }

    fn flags_of(f: impl Fn(&mut StatsFlagInputs)) -> i32 {
        let mut i = StatsFlagInputs::default();
        f(&mut i);
        stats_flags(i)
    }

    /// 0x00764EB0, 0x00764F88-0x00764FAB: the name alone (1), or the name and health bar (3) for one hostile, in the
    /// party or in combat, any one enough; the mana and dead do not give the bar.
    #[test]
    fn stats_floaty_update_0x00764e40_the_bar_for_a_hostile_a_member_or_one_in_combat() {
        assert_eq!(flags_of(|_| {}), STATS_NAME);
        assert_eq!(flags_of(|i| i.in_combat = true), STATS_NAME_AND_HEALTH);
        assert_eq!(flags_of(|i| i.hostile = true), STATS_NAME_AND_HEALTH + STATS_HOSTILE);
        assert_eq!(flags_of(|i| i.in_party = true), STATS_NAME_AND_HEALTH + STATS_IN_PARTY);
        assert_eq!(flags_of(|i| i.class_has_mana = true), STATS_NAME + STATS_MANA);
        assert_eq!(flags_of(|i| i.dead = true), STATS_NAME + STATS_DEAD);
        assert_eq!(
            flags_of(|i| {
                i.hostile = true;
                i.in_combat = true;
            }),
            STATS_NAME_AND_HEALTH + STATS_HOSTILE,
            "the bar once, however many ask for it"
        );
    }

    /// 0x00764FC0-0x00765016: mana 8, dead 0x10, hostile 0x20 and in the party 0x40 each add their own bit, together
    /// too.
    #[test]
    fn stats_floaty_update_0x00764e40_each_bit_adds_on_its_own() {
        assert_eq!(
            (STATS_MANA, STATS_DEAD, STATS_HOSTILE, STATS_IN_PARTY),
            (8, 0x10, 0x20, 0x40)
        );
        assert_eq!(
            flags_of(|i| {
                i.class_has_mana = true;
                i.dead = true;
                i.in_combat = true;
            }),
            3 + 8 + 0x10
        );
        assert_eq!(
            flags_of(|i| {
                i.hostile = true;
                i.in_party = true;
                i.in_combat = true;
                i.class_has_mana = true;
                i.dead = true;
            }),
            3 + 8 + 0x10 + 0x20 + 0x40
        );
    }

    /// A creature in area 1 with health current 40.9 of a base 50.7.
    fn creature(world: &mut World) -> u32 {
        let id = world.add(ObjectType::Creature, "c", "", 1, Vec3::ZERO);
        let o = world.properties_mut(id).unwrap();
        o.store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, 40.9);
        o.store(crate::game::combat::HEALTH, crate::world::properties::BASE, 50.7);
        id
    }

    /// 0x00764ECA: an owner that is not a creature sends flags 1 and zeros, whatever it is said to be.
    #[test]
    fn stats_floaty_update_0x00764e40_a_non_creature_sends_the_name_and_zeros() {
        let mut world = World::default();
        let placeable = world.add(ObjectType::Placeable, "p", "", 1, Vec3::ZERO);
        let none = StatsNumbers {
            flags: STATS_NAME,
            ..StatsNumbers::default()
        };
        assert_eq!(stats_floaty_numbers(&world, placeable, true, true), none);
        assert_eq!(stats_floaty_numbers(&world, 9999, true, true), none);
    }

    /// 0x00764ED0-0x00764F7C: health is property 7's current and total, truncated; 0 each for a creature without it.
    #[test]
    fn stats_floaty_update_0x00764e40_health_is_property_7_truncated() {
        let mut world = World::default();
        let id = creature(&mut world);
        let n = stats_floaty_numbers(&world, id, false, false);
        assert_eq!((n.current, n.total), (40, 50));
        assert_eq!(n.rank, 0);
        world.creature_data_mut(id).profile.rank = 3;
        assert_eq!(stats_floaty_numbers(&world, id, false, false).rank, 3, "+0x4B0");
        let mut rows = crate::world::properties::definitions::Rows::new();
        rows.insert(
            8,
            crate::world::properties::definitions::Row {
                kind: crate::world::properties::property::Kind::Depletable,
                min: f32::MIN,
                max: f32::MAX,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        world.set_property_rows(rows);
        let n = stats_floaty_numbers(&world, id, false, false);
        assert_eq!((n.current, n.total), (0, 0));
    }

    /// 0x00764F7E-0x00764F8F, 0x00764FF1-0x0076500D: hostile is the cached IsHostile byte as it stands, the groups'
    /// hostility not worked out again: a clear byte is not hostile though the matrix says so, a set one is though it
    /// does not.
    #[test]
    fn stats_floaty_update_0x00764e40_hostile_is_the_cached_byte_as_it_stands() {
        let mut world = World::default();
        let id = creature(&mut world);
        world.standing_mut(id).unwrap().allegiance.group = 5;
        world.set_group_hostility(crate::game::party::membership::PARTY_GROUP, 5, 1);
        assert!(crate::game::combat::hostile_to_group(
            &world,
            crate::game::party::membership::PARTY_GROUP,
            id
        ));
        assert_eq!(stats_floaty_numbers(&world, id, false, false).flags, STATS_NAME);
        world.set_group_hostility(crate::game::party::membership::PARTY_GROUP, 5, 0);
        world.creature_data_mut(id).hostility.is_hostile = true;
        assert_eq!(
            stats_floaty_numbers(&world, id, false, false).flags,
            STATS_NAME_AND_HEALTH + STATS_HOSTILE
        );
        assert_eq!(
            stats_floaty_numbers(&world, id, true, false).flags,
            STATS_NAME_AND_HEALTH + STATS_HOSTILE + STATS_IN_PARTY,
            "a member's set byte counts too"
        );
    }

    /// 0x00765025-0x0076503C: an empty name is the owner's tag; a name that is not empty is kept.
    #[test]
    fn stats_floaty_update_0x00764e40_an_empty_name_is_the_tag() {
        assert_eq!(stats_floaty_name(String::new(), "gen_genlock"), "gen_genlock");
        assert_eq!(stats_floaty_name("Genlock".into(), "gen_genlock"), "Genlock");
        assert_eq!(stats_floaty_name(String::new(), ""), "");
    }

    /// 0x00765005-0x00765021: the rank is the creature's rank attribute; the flags read its cached bytes and combat
    /// word.
    #[test]
    fn stats_floaty_update_0x00764e40_the_rank_and_the_creatures_bytes() {
        let mut world = World::default();
        let id = creature(&mut world);
        assert_eq!(stats_floaty_numbers(&world, id, false, false).rank, 0);
        world.creature_data_mut(id).profile.rank = 4;
        world.creature_data_mut(id).hostility.is_hostile = true;
        world
            .creature_data_mut(id)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let n = stats_floaty_numbers(&world, id, false, true);
        assert_eq!(n.rank, 4);
        assert_eq!(n.flags, STATS_NAME_AND_HEALTH + STATS_MANA + STATS_HOSTILE);
        assert_eq!(
            stats_floaty_numbers(&world, id, true, false).flags,
            STATS_NAME_AND_HEALTH + STATS_HOSTILE + STATS_IN_PARTY
        );
        world
            .properties_mut(id)
            .unwrap()
            .store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, 0.0);
        assert_eq!(
            stats_floaty_numbers(&world, id, false, false).flags,
            STATS_NAME_AND_HEALTH + STATS_DEAD + STATS_HOSTILE
        );
    }
}
