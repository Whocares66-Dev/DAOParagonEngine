//! When a creature has its stats floaty (the name plate with its health bar): the test `CCCreature::UpdateInteractionMarker`
//! (0x006A52C0) makes each explore frame, with the slots it asks of the creature (0x006A52EA, 0x006A5309, 0x006A5319,
//! 0x006A5329, 0x006A5351). The app gathers what it reads; the rule is here.

use crate::gui::GameMode;
use crate::world::World;
use crate::world::state::object::ObjectType;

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
/// object whose visible byte (+0x1AC, [`crate::world::objects::scene::Scene::shown`]) is clear (`CMP byte [obj+0x1AC], 0` 0x007C4AF0, `JZ` 0x007C4AF6), for a creature whose byte +0xCFC is
/// clear (0x007C4B14, [`crate::ai::ai_slice::SliceState::is_flagged`]), and with no area for the controlled creature (0x007C4B23) or no
/// layout (0x007C4B2D, [`crate::world::WorldState::layout_origin`]); else whether the 2-D squared distance from the layout's point to the object is
/// under 2500 (`DistanceSquaredXY`, CALL at 0x007C4B52; a NaN is not, 0x007C4B5A).
pub fn is_object_near_camera_focus(world: &World, object: u32) -> bool {
    let Some(o) = world
        .get(object)
        .filter(|_| world.model_state(object).is_some_and(|m| m.scene.shown()))
    else {
        return false;
    };
    if o.kind == ObjectType::Creature && !world.slice.is_flagged(object) {
        return false;
    }
    if world.get(crate::game::party::player::controlled_area(world)).is_none() {
        return false;
    }
    let Some(origin) = world.layout_origin else {
        return false;
    };
    let Some(at) = world.place(object) else {
        return false;
    };
    let (dx, dy) = (origin.x - at.position.x, origin.y - at.position.y);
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
    let class = world.property(
        creature,
        crate::game::abilities::gate::CURRENT_CLASS,
        crate::world::properties::BASE,
    );
    crate::game::abilities::gate::uses_mana(data.unwrap_or(&crate::game::NoTables), class as i32)
}

/// `StatsFloaty::Update` (0x00764E40): the owner's plate numbers. An owner that is not a creature has flags 1 and zeros
/// (0x00764ECA). A creature's health is property 7's current (slot 0x24) and total (slot 0xC), truncated (`_ftol2_sse`), 0
/// for one it lacks; its rank the attribute +0x4B0 (state `rank`); its flags [`stats_flags`] of the cached IsHostile, the
/// in-party byte (given, `in_party`), the combat word, the class's mana (given: the class table's BUsesMana) and dead.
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
            hostile: crate::gui::explore_actions::is_hostile(world, owner),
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

/// A placeable's BaseType (+0x638) of a door, which `CCPlaceable::UpdateInteractionMarker` (0x0074CA80, the compare at
/// 0x0074CABA) gives no marker.
pub const DOOR_BASE_TYPE: i32 = 1;

/// Whether a placeable's BaseType (+0x638) is a door's.
pub fn is_door(base_type: Option<i32>) -> bool {
    base_type == Some(DOOR_BASE_TYPE)
}

/// `GUIFloatyLayer::s_depthNear` (0x00C00B1C): the depth, in metres, to which a floaty keeps [`FLOATY_SCALE_NEAR`].
pub const FLOATY_DEPTH_NEAR: f32 = 5.0;
/// `GUIFloatyLayer::s_depthFar` (0x00C00B24): the depth, in metres, from which a floaty has [`FLOATY_SCALE_FAR`].
pub const FLOATY_DEPTH_FAR: f32 = 30.0;
/// `GUIFloatyLayer::s_scaleNear` (0x00C00B18): a near floaty's scale, full size.
pub const FLOATY_SCALE_NEAR: f32 = 1.0;
/// `GUIFloatyLayer::s_scaleFar` (0x00C00B20): a far floaty's scale, two thirds (0x3F2AAAAB).
pub const FLOATY_SCALE_FAR: f32 = 2.0 / 3.0;

/// `CalcDistanceScale` (0x0063BFA0): `Math::InverseLerp` (0x0063BF80) of the depth over [`FLOATY_DEPTH_NEAR`] to
/// [`FLOATY_DEPTH_FAR`], clamped to 0..1 (0 at or below 0, 1 at or above 1), then `Math::Lerp` (0x0063BF60) from
/// [`FLOATY_SCALE_NEAR`] to [`FLOATY_SCALE_FAR`]: full size to 5 m, two thirds from 30 m, linear between.
pub fn distance_scale(depth: f32) -> f32 {
    let t = ((depth - FLOATY_DEPTH_NEAR) / (FLOATY_DEPTH_FAR - FLOATY_DEPTH_NEAR)).clamp(0.0, 1.0);
    FLOATY_SCALE_NEAR + t * (FLOATY_SCALE_FAR - FLOATY_SCALE_NEAR)
}

/// `CalcNearScale` (0x0063C020), the alpha: from 1 at 2 m to 1 at 7 m, always 1.
pub fn near_alpha(_depth: f32) -> f32 {
    1.0
}

/// A creature's height as slot 0x1B0 gives it (`CCCreature::GetHeight` 0x006A1A30 returns the appearance's +0x64 while it has an
/// appearance object): the apr_base cell `CAppearance::SizeFromAprBase` (0x00748A40) passed to `SetHeight` (0x007484E0), a found
/// 0 too (`CRules::GetFloat` leaves the preset only for a missing cell), else the preset [`APPEARANCE_HEIGHT`]. The node `head`
/// of that function (its 1.75 default at 0x00B0F44C) is for a creature with no appearance object, which a creature in the world
/// always has.
pub fn creature_height(cell: Option<f32>) -> f32 {
    cell.unwrap_or(APPEARANCE_HEIGHT)
}

/// `OffscreenIndicatorFloaty::Update` (0x00765210): the arrow's type is 0 for a creature in the party (its in-party byte,
/// 0x00765290), 1 for any other.
pub const ARROW_PARTY: i32 = 0;

/// 0x007652DE.
pub const ARROW_OTHER: i32 = 1;

/// `OffscreenIndicatorFloaty::Update` (0x00765210, 0x00765283-0x007652E6): a creature's arrow's type, and whether it shows.
/// It shows only in combat (`GetGameMode` 1), and a party member's only with the tactical camera too (the explore
/// controller's slot 0x3C, 0x0076EF50: its +0x90).
pub fn arrow_kind_and_shows(party: bool, mode: GameMode, tactical: bool) -> (i32, bool) {
    let combat = mode == GameMode::Combat;
    if party {
        (ARROW_PARTY, combat && tactical)
    } else {
        (ARROW_OTHER, combat)
    }
}

/// The icon `CCObject::UpdatePlotMarker` (0x006979A0) gives an object: none unless it is in the world (+0x1AC, 0x006979E0),
/// PlotAssist is on (0x00697A05) and it is not in the party (0x00697A2C); then `PlotDestination` for a destination (+0x259,
/// 0x00697A2E), else `PlotGiver` for a giver (+0x25A, 0x00697A3D).
pub fn plot_icon(in_world: bool, plot_assist: bool, in_party: bool, destination: bool, giver: bool) -> &'static str {
    if !(in_world && plot_assist && !in_party) {
        ""
    } else if destination {
        "PlotDestination"
    } else if giver {
        "PlotGiver"
    } else {
        ""
    }
}

/// The height `CAppearance::SizeFromAprBase` (0x00748A40) starts from, the float 0x3FE66666 it passes to `SetHeight` when the
/// apr_base row has no Height cell.
pub const APPEARANCE_HEIGHT: f32 = 1.8;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// Fixture: where the hero stands, 50 m from the layout's point at the origin in 2-D (a 3-4-5 triangle times ten).
    const FAR_AT: Vec3 = Vec3::new(30.0, 40.0, 100.0);
    /// Fixture: a place just under 50 m from it in 2-D.
    const NEAR_AT: Vec3 = Vec3::new(30.0, 39.9, 100.0);

    /// Fixture: cla_data (table 3) with class 1 `BUsesMana` 0 and class 2 1.
    const CLASSES: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(3, "BUsesMana", 2, 1), (3, "BUsesMana", crate::test_support::ANY, 0)],
        ..crate::test_support::Tables::NONE
    };

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300), finding the class property (27) changed (0x0071E3CC), sets
    /// the class's mana flag from it (`SetClassHasMana` 0x0071A070): the flag follows the class, mana for class 2 and
    /// stamina once it is class 1.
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

    /// `IsObjectNearCameraFocus` (0x007C4AE0): measured from the layout's point, refused with no layout (0x007C4B2D) or for a creature
    /// whose byte +0xCFC is clear (0x007C4B14), true under 50 m in 2-D (0x00B22B0C) and not at it.
    #[test]
    fn is_object_near_camera_focus_measures_from_the_layouts_point() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(
            ObjectType::Area,
            "area",
            "",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        world.put_in_area(hero, area);
        world.place_mut(hero).unwrap().position = FAR_AT;
        assert!(!is_object_near_camera_focus(&world, hero), "no layout");
        world.layout_origin = Some(Vec3::new(0.0, 0.0, 0.0));
        assert!(
            !is_object_near_camera_focus(&world, hero),
            "50 m in 2-D is not under 2500"
        );
        world.place_mut(hero).unwrap().position = NEAR_AT;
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
        let id = world.add(ObjectType::Creature, "c", "", 1, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.properties
            .store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, 40.9);
        o.properties
            .store(crate::game::combat::HEALTH, crate::world::properties::BASE, 50.7);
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
        crate::test_support::creature_data_mut(world.get_mut(id).unwrap())
            .profile
            .rank = 3;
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
    /// hostility not worked out again: a clear byte is not hostile though the matrix says so, a set one is though it does not.
    #[test]
    fn stats_floaty_update_0x00764e40_hostile_is_the_cached_byte_as_it_stands() {
        let mut world = World::default();
        let id = creature(&mut world);
        world.standing_mut(id).unwrap().allegiance.group = 5;
        world.set_hostile(crate::game::party::membership::PARTY_GROUP, 5, true);
        assert!(crate::game::combat::hostile_to_group(
            &world,
            crate::game::party::membership::PARTY_GROUP,
            id
        ));
        assert_eq!(stats_floaty_numbers(&world, id, false, false).flags, STATS_NAME);
        world.set_hostile(crate::game::party::membership::PARTY_GROUP, 5, false);
        crate::test_support::creature_data_mut(world.get_mut(id).unwrap())
            .hostility
            .is_hostile = true;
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
        crate::test_support::creature_data_mut(o).profile.rank = 4;
        crate::test_support::creature_data_mut(o).hostility.is_hostile = true;
        crate::test_support::creature_data_mut(o)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let n = stats_floaty_numbers(&world, id, false, true);
        assert_eq!(n.rank, 4);
        assert_eq!(n.flags, STATS_NAME_AND_HEALTH + STATS_MANA + STATS_HOSTILE);
        assert_eq!(
            stats_floaty_numbers(&world, id, true, false).flags,
            STATS_NAME_AND_HEALTH + STATS_HOSTILE + STATS_IN_PARTY
        );
        world.get_mut(id).unwrap().properties.store(
            crate::game::combat::HEALTH,
            crate::world::properties::CURRENT,
            0.0,
        );
        assert_eq!(
            stats_floaty_numbers(&world, id, false, false).flags,
            STATS_NAME_AND_HEALTH + STATS_DEAD + STATS_HOSTILE
        );
    }

    /// 0x0063BFD4: a depth at or inside s_depthNear clamps t to 0, so the Lerp gives s_scaleNear, full size.
    #[test]
    fn a_floaty_at_or_inside_the_near_depth_is_full_size() {
        assert_eq!(distance_scale(FLOATY_DEPTH_NEAR), FLOATY_SCALE_NEAR);
        assert_eq!(distance_scale(2.0), FLOATY_SCALE_NEAR);
        assert_eq!(distance_scale(0.0), FLOATY_SCALE_NEAR);
        assert_eq!(distance_scale(-3.0), FLOATY_SCALE_NEAR);
    }

    /// 0x0063BFE3: a depth at or beyond s_depthFar clamps t to 1, so the Lerp gives s_scaleFar, two thirds.
    #[test]
    fn a_floaty_at_or_beyond_the_far_depth_is_two_thirds() {
        assert!((distance_scale(FLOATY_DEPTH_FAR) - FLOATY_SCALE_FAR).abs() < 1e-6);
        assert!((distance_scale(90.0) - FLOATY_SCALE_FAR).abs() < 1e-6);
        assert!((distance_scale(1000.0) - FLOATY_SCALE_FAR).abs() < 1e-6);
        assert_eq!(FLOATY_SCALE_FAR.to_bits(), 0x3F2AAAAB);
    }

    /// 0x0063BF80 then 0x0063BF60: between the depths t = (depth - near) / (far - near) unclamped, and the scale is
    /// near + t * (far - near): 1 at 5 m falling linearly to 2/3 at 30 m.
    #[test]
    fn between_the_depths_the_scale_falls_linearly() {
        assert!((distance_scale(17.5) - 5.0 / 6.0).abs() < 1e-6);
        assert!((distance_scale(10.0) - (1.0 - 0.2 / 3.0)).abs() < 1e-6);
        assert!((distance_scale(25.0) - (1.0 - 0.8 / 3.0)).abs() < 1e-6);
    }

    /// 0x00C00B18..0x00C00B24: the statics 0x0063BFA0 reads are 5 m and 30 m for the depths, 1 and 0x3F2AAAAB for
    /// the scales.
    #[test]
    fn the_scale_bounds_are_the_exes_statics() {
        assert_eq!(FLOATY_DEPTH_NEAR, 5.0);
        assert_eq!(FLOATY_DEPTH_FAR, 30.0);
        assert_eq!(FLOATY_SCALE_NEAR, 1.0);
        assert_eq!(FLOATY_SCALE_FAR.to_bits(), 0x3F2AAAAB);
    }

    /// 0x0063BFA0: t is clamped before the Lerp, so the scale never rises with depth and stays within 2/3..1.
    #[test]
    fn the_scale_falls_with_depth_and_stays_between_two_thirds_and_one() {
        let mut last = f32::INFINITY;
        for step in -10..=100 {
            let s = distance_scale(step as f32 * 0.5);
            assert!(s <= last);
            assert!((FLOATY_SCALE_FAR - 1e-6..=FLOATY_SCALE_NEAR).contains(&s));
            last = s;
        }
    }

    /// 0x0063C020: t clamped to 0..1 over 2 m to 7 m, then lerped from s_valueNear 1 to s_valueFar 1: the alpha is 1
    /// inside 2 m, between, at the ends and beyond 7 m.
    #[test]
    fn the_near_alpha_is_always_one() {
        for depth in [-1.0, 0.0, 1.0, 2.0, 3.5, 4.5, 7.0, 30.0, 1000.0] {
            assert_eq!(near_alpha(depth), 1.0);
        }
    }

    /// 0x00765290-0x007652DE: the type is 0 for a party member, 1 for any other creature, in every mode and view.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_the_type_is_0_for_the_party_1_for_others() {
        for mode in MODES {
            for tactical in [false, true] {
                assert_eq!(arrow_kind_and_shows(true, mode, tactical).0, ARROW_PARTY);
                assert_eq!(arrow_kind_and_shows(false, mode, tactical).0, ARROW_OTHER);
            }
        }
        assert_eq!((ARROW_PARTY, ARROW_OTHER), (0, 1));
    }

    /// 0x007652D6-0x007652E6: another creature's arrow shows in combat (mode 1) and in no other mode; its branch makes no
    /// slot 0x3C call, so tactical or not it is the same.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_an_others_arrow_shows_only_in_combat() {
        for mode in MODES {
            for tactical in [false, true] {
                assert_eq!(
                    arrow_kind_and_shows(false, mode, tactical).1,
                    mode == GameMode::Combat,
                    "{mode:?} {tactical}"
                );
            }
        }
    }

    /// 0x00765299-0x007652BE: a party member's arrow shows only in combat with the tactical camera.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_a_party_arrow_needs_combat_and_the_tactical_view() {
        for mode in MODES {
            for tactical in [false, true] {
                assert_eq!(
                    arrow_kind_and_shows(true, mode, tactical).1,
                    mode == GameMode::Combat && tactical,
                    "{mode:?} {tactical}"
                );
            }
        }
    }

    /// 0x006979E0-0x00697A44: none out of the world, with PlotAssist off or in the party; else a destination's
    /// `PlotDestination` over a giver's `PlotGiver`; neither none.
    #[test]
    fn on_show_0x00725200_a_destination_wins_over_a_giver() {
        assert_eq!(plot_icon(true, true, false, true, true), "PlotDestination");
        assert_eq!(plot_icon(true, true, false, true, false), "PlotDestination");
        assert_eq!(plot_icon(true, true, false, false, true), "PlotGiver");
        assert_eq!(plot_icon(true, true, false, false, false), "");
        assert_eq!(plot_icon(false, true, false, true, true), "", "not in the world");
        assert_eq!(plot_icon(true, false, false, true, true), "", "PlotAssist off");
        assert_eq!(plot_icon(true, true, true, true, true), "", "in the party");
    }

    /// `CCPlaceable::UpdateInteractionMarker` 0x0074CA80 (0x0074CABA): a placeable whose BaseType (+0x638) is 1 has no marker.
    #[test]
    fn a_door_has_no_interaction_marker() {
        assert!(is_door(Some(1)));
        assert!(!is_door(Some(0)));
        assert!(!is_door(None));
    }

    /// `CAppearance::SizeFromAprBase` 0x00748A40 (the call at 0x00748AAA): a Height cell of 0 is stored as it is, so the
    /// height is 0; only a missing cell leaves the preset 1.8 (0x3FE66666) that `SetHeight` is given.
    #[test]
    fn size_from_apr_base_0x00748a40_a_found_zero_height_stands() {
        assert_eq!(creature_height(Some(0.0)), 0.0);
        assert_eq!(creature_height(None), APPEARANCE_HEIGHT);
    }

    const MODES: [GameMode; 7] = [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
    ];
}

#[cfg(test)]
// `CCCreature::UpdateInteractionMarker` (0x006A52C0): when a creature has its stats floaty.
mod floaty_stats_tests {
    use crate::gui::floaty_stats::*;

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

    /// 0x006BA820: interactive (+0x42C) with no stealth (+0x7F0) answers 1 at 0x006BA834, in the party or not.
    #[test]
    fn an_interactive_creature_without_stealth_is_pickable() {
        assert!(is_pickable(true, false, false));
        assert!(is_pickable(true, false, true));
    }

    /// 0x006BA817: not interactive goes to the in-party byte, which answers 0 outside the party (0x006BA831).
    #[test]
    fn a_creature_not_interactive_outside_the_party_is_not_pickable() {
        assert!(!is_pickable(false, false, false));
        assert!(!is_pickable(false, true, false));
    }

    /// 0x006BA820: stealth (+0x7F0 non-zero) goes to the in-party byte even for an interactive creature.
    #[test]
    fn a_stealthed_creature_outside_the_party_is_not_pickable() {
        assert!(!is_pickable(true, true, false));
    }

    /// 0x006BA82F: the in-party byte (+0x4F8) makes a member pickable through stealth and a cleared interactive byte.
    #[test]
    fn a_party_member_is_pickable_through_stealth_and_non_interactive() {
        assert!(is_pickable(true, true, true));
        assert!(is_pickable(false, false, true));
        assert!(is_pickable(false, true, true));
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

    /// 0x006A52EA-0x006A52F7: slot 0x6C (`CCObject::IsActive` 0x00699FA0) false or the pending deactivation byte (+0x421) set,
    /// none, though targeted, hovered and forced.
    #[test]
    fn update_interaction_marker_0x006a52c0_needs_an_active_creature() {
        let all = StatsInputs {
            hover: true,
            force: true,
            ..shown()
        };
        assert!(!creature_stats_floaty(StatsInputs { active: false, ..all }));
    }

    /// 0x006A532D (slot 0x19C, `CCCreature::CanGlow` 0x006AD200): a creature that cannot glow has no plate.
    #[test]
    fn update_interaction_marker_0x006a52c0_needs_a_creature_that_can_glow() {
        assert!(!creature_stats_floaty(StatsInputs {
            can_glow: false,
            ..shown()
        }));
    }

    /// 0x006A533E: the visible byte (+0x1AC) clear, no plate.
    #[test]
    fn update_interaction_marker_0x006a52c0_needs_the_visible_byte() {
        assert!(!creature_stats_floaty(StatsInputs {
            in_world: false,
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
