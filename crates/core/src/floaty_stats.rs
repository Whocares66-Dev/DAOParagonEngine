//! When a creature has its stats floaty (the name plate with its health bar): the test `CCCreature::UpdateInteractionMarker`
//! (0x006A52C0) makes each explore frame, with the slots it asks of the creature (0x006A52EA, 0x006A5309, 0x006A5319,
//! 0x006A5329, 0x006A5351). The app gathers what it reads; the rule is here.

use crate::world::{ObjectType, World};

/// What `CCCreature::UpdateInteractionMarker` reads of a creature.
#[derive(Clone, Copy, Debug, Default)]
pub struct StatsInputs {
    /// The party's target byte (+0xA10, set by `UpdateSelectedTargetMarker` 0x00712700), the hover byte (+0x42D,
    /// `SetHighlighted`) and the `force` argument (the highlight key held, 0x0070D340): the first test, 0x006A52CA to 0x006A52DA.
    pub target: bool,
    pub hover: bool,
    pub force: bool,
    /// Slot 0x6C (`CCObject::IsActive` 0x00699FA0) true and the byte +0x421 clear (0x006A52EE, 0x006A52F7).
    pub active: bool,
    /// Slot 0x1D0 (`CCCreature::IsDead` 0x006A3660) answers 0 (0x006A530D).
    pub alive: bool,
    /// Interactive (+0x42C), stealthed (+0x7F0 non-zero) and in the active party (+0x4F8), which `CCCreature::IsPickable`
    /// (0x006BA810) reads.
    pub interactive: bool,
    pub stealthed: bool,
    pub in_party: bool,
    /// Slot 0x19C (`CCCreature::CanGlow` 0x006AD200) true (0x006A532D).
    pub can_glow: bool,
    /// In the world (+0x1AC, 0x006A5345).
    pub in_world: bool,
    /// `CCObject::IsWithinCameraRange` (0x00694DF0, 60 m), a party present (`CCCreature::GetParty` 0x006A2CC0) and the byte +0xB80
    /// (seen by the party): slot 0x1A0 (`CCCreature::IsWithinCameraRange` 0x006A3E80, 0x006A3E9B).
    pub camera_range: bool,
    pub party_present: bool,
    pub seen_by_party: bool,
    /// `IsObjectNearCameraFocus` (0x007C4AE0) true (0x006A5362).
    pub near_focus: bool,
}

/// Squared, the 2-D distance under which `IsObjectNearCameraFocus` (0x007C4AE0) is true: the float 2500.0 at 0x00B22B0C (50 m).
const NEAR_FOCUS_SQUARED: f32 = 2500.0;

/// `IsObjectNearCameraFocus` (0x007C4AE0), for `DisplayFloatyMessage` (0x00662180) and `UpdateInteractionMarker`: false for an
/// object whose visible byte (+0x1AC, [`crate::party::Scene::shown`]) is clear (`CMP byte [obj+0x1AC], 0` 0x007C4AF0, `JZ` 0x007C4AF6), for a creature whose byte +0xCFC is
/// clear (0x007C4B14, [`crate::ai_slice::SliceState::is_flagged`]), and with no area for the controlled creature (0x007C4B23) or no
/// layout (0x007C4B2D, [`World::layout_origin`]); else whether the 2-D squared distance from the layout's point to the object is
/// under 2500 (`DistanceSquaredXY`, CALL at 0x007C4B52; a NaN is not, 0x007C4B5A).
pub fn is_object_near_camera_focus(world: &World, object: u32) -> bool {
    let Some(o) = world.get(object).filter(|o| o.scene.shown()) else {
        return false;
    };
    if o.kind == ObjectType::Creature && !world.slice.is_flagged(object) {
        return false;
    }
    if world.get(crate::controlled_area(world)).is_none() {
        return false;
    }
    let Some(origin) = world.layout_origin else {
        return false;
    };
    let (dx, dy) = (origin[0] - o.position[0], origin[1] - o.position[1]);
    dx * dx + dy * dy < NEAR_FOCUS_SQUARED
}

/// `CCCreature::IsPickable` (0x006BA810): interactive and not stealthed, or in the party (0x006BA82F).
pub fn is_pickable(interactive: bool, stealthed: bool, in_party: bool) -> bool {
    (interactive && !stealthed) || in_party
}

/// Whether `UpdateInteractionMarker` makes the stats floaty (at 0x006A5362's fall-through) or destroys it (0x006A536D).
pub fn creature_stats_floaty(i: StatsInputs) -> bool {
    (i.target || i.hover || i.force) // 0x006A52CA, 0x006A52D3, 0x006A52DA
        && i.active // 0x006A5338
        && i.alive // 0x006A530D
        && is_pickable(i.interactive, i.stealthed, i.in_party) // 0x006A531D
        && i.can_glow // 0x006A532D
        && i.in_world // 0x006A5345
        && i.camera_range
        && i.party_present
        && i.seen_by_party // 0x006A5355
        && i.near_focus // 0x006A5362
}

/// The stats flag every creature's plate has, its name (`StatsFloaty::Update` 0x00764E40: the 1 stored at 0x00764EB0).
pub const STATS_NAME: i32 = 1;
/// The flags a hostile, a party member's or an in-combat creature's plate has instead, its name and health bar (the 3
/// stored at 0x00764FAB).
pub const STATS_NAME_AND_HEALTH: i32 = 3;
/// The class's mana (`CCCreatureStats::ClassHasMana` 0x0071A060, the 8 at 0x00764FCF).
pub const STATS_MANA: i32 = 8;
/// Dead (the cached IsDead byte +0x508, the 0x10 at 0x00764FF9).
pub const STATS_DEAD: i32 = 0x10;
/// Hostile (the cached IsHostile byte +0x4E8, the 0x20 at 0x0076500D).
pub const STATS_HOSTILE: i32 = 0x20;
/// In the party (the in-party byte +0x4F8, the 0x40 at 0x00764FE7).
pub const STATS_IN_PARTY: i32 = 0x40;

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

/// `StatsFloaty::Update` (0x00764E40): a creature's stats flags (0x00764EB0-0x00765016). The name always; the health bar too
/// for one hostile, in the party or in combat (each tested in that order, the first set deciding); then each of the class's
/// mana, dead, hostile and in the party adds its own bit.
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
pub fn stats_floaty_name(name: String, tag: &str) -> String {
    if name.is_empty() { tag.to_owned() } else { name }
}

/// `CCCreatureStats::ClassHasMana` (0x0071A060, called by `StatsFloaty::Update` at 0x00764FC0): the stats' byte +0x6C, which
/// `SetClassHasMana` (0x0071A070) sets to cla_ BUsesMana at the class, the creature's CurrentClass property (27,
/// `GetClass` 0x0071B010) as its base.
pub fn class_has_mana(world: &World, data: Option<&dyn crate::world::game::Data>, creature: u32) -> bool {
    let class = crate::world::properties::property(
        world,
        creature,
        crate::combat::ability::CURRENT_CLASS,
        crate::world::properties::BASE,
    );
    crate::combat::ability::uses_mana(data, class as i32)
}

/// `StatsFloaty::Update` (0x00764E40): the owner's plate numbers. An owner that is not a creature has flags 1 and zeros
/// (0x00764ECA). A creature's health is property 7's current (slot 0x24) and total (slot 0xC), truncated (`_ftol2_sse`), 0
/// for one it lacks; its rank the attribute +0x4B0 (state `rank`); its flags [`stats_flags`] of the cached IsHostile, the
/// in-party byte (given, `in_party`), the combat word, the class's mana (given: the class table's BUsesMana) and dead.
pub fn stats_floaty_numbers(world: &World, owner: u32, in_party: bool, class_has_mana: bool) -> StatsNumbers {
    let Some(o) = world.get(owner).filter(|o| o.kind == ObjectType::Creature) else {
        return StatsNumbers {
            flags: STATS_NAME,
            ..StatsNumbers::default()
        };
    };
    let health = |kind| crate::world::properties::property(world, owner, crate::combat::HEALTH, kind) as i32;
    StatsNumbers {
        flags: stats_flags(StatsFlagInputs {
            hostile: crate::interface::explore_actions::is_hostile(world, owner),
            in_party,
            in_combat: o.state.get("combat_state").copied() == Some(1),
            class_has_mana,
            dead: world.creature_dead(owner),
        }),
        current: health(crate::world::properties::CURRENT),
        total: health(crate::world::properties::TOTAL),
        rank: o.state.get("rank").copied().unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: where the hero stands, 50 m from the layout's point at the origin in 2-D (a 3-4-5 triangle times ten).
    const FAR_AT: [f32; 3] = [30.0, 40.0, 100.0];
    /// Fixture: a place just under 50 m from it in 2-D.
    const NEAR_AT: [f32; 3] = [30.0, 39.9, 100.0];

    /// `IsObjectNearCameraFocus` (0x007C4AE0): measured from the layout's point, refused with no layout (0x007C4B2D) or for a creature
    /// whose byte +0xCFC is clear (0x007C4B14), true under 50 m in 2-D (0x00B22B0C) and not at it.
    #[test]
    fn is_object_near_camera_focus_measures_from_the_layouts_point() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "area", "", crate::vm::value::OBJECT_INVALID, [0.0; 3]);
        world.get_mut(hero).unwrap().area = area;
        world.get_mut(hero).unwrap().position = FAR_AT;
        assert!(!is_object_near_camera_focus(&world, hero), "no layout");
        world.layout_origin = Some([0.0, 0.0, 0.0]);
        assert!(
            !is_object_near_camera_focus(&world, hero),
            "50 m in 2-D is not under 2500"
        );
        world.get_mut(hero).unwrap().position = NEAR_AT;
        assert!(is_object_near_camera_focus(&world, hero));
        world.slice.set_flagged([]);
        assert!(!is_object_near_camera_focus(&world, hero), "+0xCFC clear");
    }

    fn flags_of(f: impl Fn(&mut StatsFlagInputs)) -> i32 {
        let mut i = StatsFlagInputs::default();
        f(&mut i);
        stats_flags(i)
    }

    /// 0x00764EB0, 0x00764F88-0x00764FAB: the name alone (1), or the name and health bar (3) for one hostile, in the party
    /// or in combat, any one enough; the mana and dead do not give the bar.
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

    /// 0x00764FC0-0x00765016: mana 8, dead 0x10, hostile 0x20 and in the party 0x40 each add their own bit, together too.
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
        let id = world.add(ObjectType::Creature, "c", "", 1, [0.0; 3]);
        let o = world.get_mut(id).unwrap();
        o.properties
            .insert((crate::combat::HEALTH, crate::world::properties::CURRENT), 40.9);
        o.properties
            .insert((crate::combat::HEALTH, crate::world::properties::BASE), 50.7);
        id
    }

    /// 0x00764ECA: an owner that is not a creature sends flags 1 and zeros, whatever it is said to be.
    #[test]
    fn stats_floaty_update_0x00764e40_a_non_creature_sends_the_name_and_zeros() {
        let mut world = World::default();
        let placeable = world.add(ObjectType::Placeable, "p", "", 1, [0.0; 3]);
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
        world.get_mut(id).unwrap().state.insert("rank", 3);
        assert_eq!(stats_floaty_numbers(&world, id, false, false).rank, 3, "+0x4B0");
        let mut rows = crate::world::properties::Rows::new();
        rows.insert(
            8,
            crate::world::properties::row(&crate::world::properties::Rows::new(), 8),
        );
        world.property_rows = Some(std::sync::Arc::new(rows));
        let n = stats_floaty_numbers(&world, id, false, false);
        assert_eq!((n.current, n.total), (0, 0));
    }

    /// 0x00764F7E-0x00764F8F, 0x00764FF1-0x0076500D: hostile is the cached IsHostile byte as it stands, the groups'
    /// hostility not worked out again: a clear byte is not hostile though the matrix says so, a set one is though it does not.
    #[test]
    fn stats_floaty_update_0x00764e40_hostile_is_the_cached_byte_as_it_stands() {
        let mut world = World::default();
        let id = creature(&mut world);
        world.get_mut(id).unwrap().state.insert("group", 5);
        world.set_hostile(crate::party::PARTY_GROUP, 5, true);
        assert!(crate::combat::hostile_to_group(&world, crate::party::PARTY_GROUP, id));
        assert_eq!(stats_floaty_numbers(&world, id, false, false).flags, STATS_NAME);
        world.set_hostile(crate::party::PARTY_GROUP, 5, false);
        world
            .get_mut(id)
            .unwrap()
            .state
            .insert(crate::combat::perception::IS_HOSTILE, 1);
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

    /// 0x00765005-0x00765021: the rank is the creature's rank attribute; the flags read its cached bytes and combat word.
    #[test]
    fn stats_floaty_update_0x00764e40_the_rank_and_the_creatures_bytes() {
        let mut world = World::default();
        let id = creature(&mut world);
        assert_eq!(stats_floaty_numbers(&world, id, false, false).rank, 0);
        let o = world.get_mut(id).unwrap();
        o.state.insert("rank", 4);
        o.state.insert(crate::combat::perception::IS_HOSTILE, 1);
        o.state.insert("combat_state", 1);
        let n = stats_floaty_numbers(&world, id, false, true);
        assert_eq!(n.rank, 4);
        assert_eq!(n.flags, STATS_NAME_AND_HEALTH + STATS_MANA + STATS_HOSTILE);
        assert_eq!(
            stats_floaty_numbers(&world, id, true, false).flags,
            STATS_NAME_AND_HEALTH + STATS_HOSTILE + STATS_IN_PARTY
        );
        world
            .get_mut(id)
            .unwrap()
            .properties
            .insert((crate::combat::HEALTH, crate::world::properties::CURRENT), 0.0);
        assert_eq!(
            stats_floaty_numbers(&world, id, false, false).flags,
            STATS_NAME_AND_HEALTH + STATS_DEAD + STATS_HOSTILE
        );
    }
}

#[cfg(test)]
// `CCCreature::UpdateInteractionMarker` (0x006A52C0): when a creature has its stats floaty.
mod floaty_stats_tests {
    use crate::floaty_stats::*;

    fn shown() -> StatsInputs {
        StatsInputs {
            target: true,
            active: true,
            alive: true,
            interactive: true,
            can_glow: true,
            in_world: true,
            camera_range: true,
            party_present: true,
            seen_by_party: true,
            near_focus: true,
            ..StatsInputs::default()
        }
    }

    #[test]
    fn update_interaction_marker_shows_a_creature_passing_every_test() {
        assert!(creature_stats_floaty(shown()));
    }

    /// 0x006A52CA, 0x006A52D3, 0x006A52DA: any one of the target byte, the hover byte and force starts the test; none destroys.
    #[test]
    fn update_interaction_marker_needs_target_hover_or_force() {
        let none = StatsInputs {
            target: false,
            ..shown()
        };
        assert!(!creature_stats_floaty(none));
        assert!(creature_stats_floaty(StatsInputs { hover: true, ..none }));
        assert!(creature_stats_floaty(StatsInputs { force: true, ..none }));
    }

    /// 0x006A5319 (`IsPickable` 0x006BA810): a creature not pickable has no plate; in the party it is pickable whatever else.
    #[test]
    fn update_interaction_marker_needs_a_pickable_creature() {
        let not_interactive = StatsInputs {
            interactive: false,
            ..shown()
        };
        assert!(!creature_stats_floaty(not_interactive));
        assert!(creature_stats_floaty(StatsInputs {
            in_party: true,
            ..not_interactive
        }));
        assert!(!creature_stats_floaty(StatsInputs {
            stealthed: true,
            ..shown()
        }));
    }

    /// 0x006A530D: a dead creature has none.
    #[test]
    fn update_interaction_marker_refuses_the_dead() {
        assert!(!creature_stats_floaty(StatsInputs {
            alive: false,
            ..shown()
        }));
    }

    /// 0x006A5351 (`CCCreature::IsWithinCameraRange` 0x006A3E80): the byte +0xB80 and a party are needed with the camera range.
    #[test]
    fn update_interaction_marker_needs_a_creature_seen_by_the_party() {
        assert!(!creature_stats_floaty(StatsInputs {
            seen_by_party: false,
            ..shown()
        }));
        assert!(!creature_stats_floaty(StatsInputs {
            party_present: false,
            ..shown()
        }));
        assert!(!creature_stats_floaty(StatsInputs {
            camera_range: false,
            ..shown()
        }));
    }

    /// 0x006A5362 (`IsObjectNearCameraFocus` 0x007C4AE0): out of the floaty range, none.
    #[test]
    fn update_interaction_marker_needs_the_creature_near_the_focus() {
        assert!(!creature_stats_floaty(StatsInputs {
            near_focus: false,
            ..shown()
        }));
    }
}
