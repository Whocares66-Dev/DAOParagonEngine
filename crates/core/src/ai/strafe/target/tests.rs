mod aim;

use super::*;
use crate::game::combat::combat_data::CombatState;
use crate::world::state::object::ObjectType;

/// The hero in combat (state 1) at the origin, its attack target a creature at `at`.
fn fight(at: Vec3) -> (World, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.module();
    let foe = w.add(ObjectType::Creature, "foe", "", area, at);
    w.place_mut(hero).unwrap().position = Vec3::ZERO;
    w.creature_data_mut(hero).combat.set_attack_target(Some(foe));
    w.creature_data_mut(hero).combat.set_state(CombatState::InCombat);
    (w, hero, foe)
}

/// The hero's attack target made a placeable at `at` (no ring, slot 39's 0.0).
fn chest(w: &mut World, hero: u32, at: Vec3) -> u32 {
    let area = w.module();
    let chest = w.add(ObjectType::Placeable, "chest", "", area, at);
    w.creature_data_mut(hero).combat.set_attack_target(Some(chest));
    chest
}

/// Every apr_base row with a `PerSpace` of 0.5 and every ring offset `offset`: a range to a placeable of 1.5 + 0.0
/// + 0.5 = 2.0 exactly.
fn spaces(offset: Option<f32>) -> crate::test_support::TableRows {
    use crate::tables::apr_base;
    use crate::test_support::{ANY, TableRows};
    let rows = TableRows::default().float(apr_base::ID, "PerSpace", ANY, 0.5);
    match offset {
        Some(offset) => rows.float(apr_base::ID, "MeleeRingOffset", ANY, offset),
        None => rows,
    }
}

/// [`within_approach_range`] of `me` with the game's own tables.
fn ask(w: &mut World, me: u32, point: Vec3, check_facing: bool, has_target: bool) -> Option<u32> {
    let f = crate::scripting::delivery::functions(w);
    within_approach_range(f.game.world, f.game.tables(), me, point, check_facing, has_target)
}

/// [`within_approach_range`] of the hero with `data` for tables and every creature's rings made.
fn asked(w: &mut World, data: &dyn crate::world::game::Data, hero: u32, point: Vec3, facing: bool) -> Option<u32> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(data);
    // Every creature's rings as its model's build makes them, centred where it stands now (the client update's).
    let ecs = f.game.world.ecs_mut();
    let mut query = ecs.query::<(
        &crate::world::state::object_table::ObjectId,
        &crate::game::combat::CreatureData,
    )>();
    let mut creatures: Vec<_> = query.iter(ecs).map(|(id, _)| id.0).collect();
    creatures.sort_unstable();
    for id in creatures {
        crate::game::combat::melee_ring::create_melee_rings(f.game.world, f.game.tables(), id);
    }
    within_approach_range(f.game.world, f.game.tables(), hero, point, facing, false)
}

#[test]
fn rings_are_built_in_object_id_order_despite_ecs_insertion_order() {
    #[derive(Default)]
    struct RingReads(std::cell::RefCell<Vec<i32>>);

    impl Data for RingReads {
        fn m2da_float(&self, _table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
            if column == "MeleeRingOffset" {
                self.0.borrow_mut().push(row);
            }
            None
        }
    }

    let mut w = World::default();
    let hero = w.hero();
    let area = w.module();
    for id in [900, 300, 700] {
        assert_eq!(w.add_as(Some(id), ObjectType::Creature, "", "", area, Vec3::ZERO), id);
    }
    // Use each id as its appearance so table reads expose the helper's actual visit order.
    let ecs = w.ecs_mut();
    let mut query = ecs.query::<(
        &crate::world::state::object_table::ObjectId,
        &crate::game::combat::CreatureData,
        &mut crate::world::state::object::model_state::ModelState,
    )>();
    let mut expected = Vec::new();
    for (id, _, mut model) in query.iter_mut(ecs) {
        model.appearance = id.0 as i32;
        expected.push(id.0 as i32);
    }
    assert!(expected.windows(2).any(|pair| pair[0] > pair[1]));
    expected.sort_unstable();
    let data = RingReads::default();
    asked(&mut w, &data, hero, Vec3::ZERO, false);
    assert_eq!(*data.0.borrow(), expected);
}

/// `IsWithinCombatApproachRange` (0x006A8380): in combat, a melee fighter within 1.5 m beyond both radii of its
/// attack target takes it as its move target; 0.25 m farther once it has one; and with the facing checked not for a
/// point pointing away from the target.
#[test]
fn a_melee_fighter_near_its_target_takes_it_as_the_move_target() {
    let (mut w, hero, foe) = fight(Vec3::new(2.2, 0.0, 0.0));
    w.creature_data_mut(hero).combat.set_state(CombatState::Out);
    let toward = Vec3::new(0.1, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, toward, true, false), None, "not in combat");
    w.creature_data_mut(hero).combat.set_state(CombatState::InCombat);
    w.place_mut(foe).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, toward, true, false), Some(foe));
    // Away from the target: the facing check fails it; unchecked (a move's goal) it holds.
    let away = Vec3::new(-0.1, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, away, true, false), None);
    assert_eq!(ask(&mut w, hero, away, false, false), Some(foe));
    // Far beyond the range (the foe's ring and both radii and the 1.5 m): no, hysteresis or not.
    w.place_mut(foe).unwrap().position = Vec3::new(30.0, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, toward, true, true), None);
}

/// The gate is per creature, not the controlled one's: an enemy in combat whose attack target is a party member
/// takes it as its move target as a follower does (0x007A9430 asks it of every mover), and a creature with no
/// attack target, or whose target is not active, does not.
#[test]
fn any_creature_in_combat_with_a_standing_target_takes_it() {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.module();
    let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(1.0, 0.0, 0.0));
    w.creature_data_mut(foe).combat.set_state(CombatState::InCombat);
    let point = Vec3::new(0.9, 0.0, 0.0);
    assert_eq!(ask(&mut w, foe, point, true, false), None, "no attack target");
    w.creature_data_mut(foe).combat.set_attack_target(Some(hero));
    assert_eq!(ask(&mut w, foe, point, true, false), Some(hero));
    // A target that is not active (0x006A83D9) is not taken.
    w.activity_mut(hero).unwrap().active = false;
    assert_eq!(ask(&mut w, foe, point, true, false), None);
}

/// `IsInCombat` compares the combat state with 1 (0x006A83A7): another non-zero state is no combat.
#[test]
fn approach_range_needs_the_combat_state_to_be_exactly_1_0x006a83a7() {
    let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
    let point = Vec3::new(0.1, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, point, false, false), Some(foe));
    w.creature_data_mut(hero).combat.set_state(CombatState::from_script(2));
    assert_eq!(ask(&mut w, hero, point, false, false), None);
}

/// An attack target id that names no object (0x006A83CA, `GetObjectById` null) is not taken.
#[test]
fn an_attack_target_not_in_the_world_is_not_taken_0x006a83ca() {
    let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
    let point = Vec3::new(0.1, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, point, false, false), Some(foe));
    w.creature_data_mut(hero).combat.set_attack_target(Some(foe + 1000));
    assert_eq!(ask(&mut w, hero, point, false, false), None);
}

/// `HasRangedWeapon` (0x006A2AD0, tested at 0x006A8462): a humanoid holding a bow takes no move target, even beside
/// its target.
#[test]
fn a_ranged_fighter_takes_no_move_target_0x006a8462() {
    const BOW: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(crate::tables::bitm_base::ID, "Type", 9, 6)],
        strings: &[(
            crate::tables::apr_base::ID,
            "CombatModelTree",
            crate::test_support::ANY,
            "combat_humanoid",
        )],
        ..crate::test_support::Tables::NONE
    };
    let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
    let point = Vec3::new(0.1, 0.0, 0.0);
    assert_eq!(
        asked(&mut w, &BOW, hero, point, false),
        Some(foe),
        "a humanoid with nothing in hand is melee"
    );
    let bow = w.add(
        ObjectType::Item,
        "bow",
        "bow",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    w.insert_part(
        bow,
        crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 9,
            stack: 1,
            ..Default::default()
        }),
    );
    w.holdings_mut(hero)
        .unwrap()
        .equipped
        .insert(crate::game::items::SLOT_MAIN, bow);
    assert_eq!(asked(&mut w, &BOW, hero, point, false), None);
    let non_humanoid = crate::test_support::Tables { strings: &[], ..BOW };
    assert_eq!(asked(&mut w, &non_humanoid, hero, point, false), Some(foe));
}

/// A target that is not a creature is measured from its position with slot 39's 0.0 (0x006A840B): the range is 1.5
/// + the hero's 0.6 = 2.1, where a creature's ring would add its radius.
#[test]
fn a_non_creature_target_has_no_radius_0x006a840b() {
    let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
    let chest = chest(&mut w, hero, Vec3::new(2.0, 0.0, 0.0));
    let point = Vec3::new(0.5, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, point, false, false), Some(chest));
    w.place_mut(chest).unwrap().position = Vec3::new(2.2, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, point, false, false), None);
}

/// A creature target is measured from its nearest usable ring's centre with the ring's radius (0x006A842B):
/// PerSpace 0.5 makes ring 0's radius 0.5 + 1.2 + 0.1 = 1.8, so the range is 1.5 + 1.8 + 0.5 = 3.8. A ring 0.4 m
/// before a creature 4.0 m off, toward the hero, is in; turned away (4.4 m) it is out; the personal space alone (a
/// 2.5 m range) would not take the near centre.
#[test]
fn a_creature_target_is_measured_from_its_nearest_ring_0x006a842b() {
    let data = spaces(Some(0.4));
    let (mut w, hero, foe) = fight(Vec3::new(4.0, 0.0, 0.0));
    let point = Vec3::new(0.5, 0.0, 0.0);
    w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), Some(foe));
    w.place_mut(foe).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), None);
}

/// The slot 0x10 cast is null for a non-creature (0x006A841C): a placeable is never measured from a ring, whatever
/// its appearance row's ring offset and personal space. The range is 1.5 + 0.0 + the hero's 0.5 = 2.0.
#[test]
fn a_non_creature_target_is_never_measured_from_a_ring_0x006a841c() {
    let data = spaces(Some(0.5));
    let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
    let chest = chest(&mut w, hero, Vec3::new(1.9, 0.0, 0.0));
    w.place_mut(chest).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
    let point = Vec3::new(0.5, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), Some(chest));
    w.place_mut(chest).unwrap().position = Vec3::new(2.1, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), None);
}

/// The range is [`APPROACH_EXTRA`], the target's radius (a placeable's 0.0) and the creature's own (0.6 with no
/// tables), [`APPROACH_HYSTERESIS`] farther while the creature already has a move target (+0xB28, 0x006A8468).
#[test]
fn the_range_is_the_extra_and_both_radii_and_the_hysteresis_with_a_target() {
    let r = crate::game::combat::attack::reach::APPEARANCE_RADIUS;
    let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
    let chest = chest(
        &mut w,
        hero,
        Vec3::new(APPROACH_EXTRA + r + APPROACH_HYSTERESIS / 2.0, 0.0, 0.0),
    );
    let point = Vec3::new(0.5, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, point, false, false), None);
    assert_eq!(ask(&mut w, hero, point, false, true), Some(chest));
    w.place_mut(chest).unwrap().position = Vec3::new(APPROACH_EXTRA + r - 0.05, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, point, false, false), Some(chest));
    w.place_mut(chest).unwrap().position = Vec3::new(APPROACH_EXTRA + r + APPROACH_HYSTERESIS + 0.05, 0.0, 0.0);
    assert_eq!(ask(&mut w, hero, point, false, true), None);
}

/// The creature must be strictly nearer than the range (`FCOMPP`, `TEST AH, 0x41` at 0x006A84C4): exactly 2.0 m
/// fails.
#[test]
fn the_creature_exactly_at_the_range_is_out_0x006a84c4() {
    let data = spaces(None);
    let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
    let chest = chest(&mut w, hero, Vec3::new(2.0, 0.0, 0.0));
    let point = Vec3::new(1.0, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), None);
    w.place_mut(chest).unwrap().position = Vec3::new(1.99, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), Some(chest));
}

/// The point must be strictly nearer too (0x006A84E0): a creature within range whose point is 2.0 m off the target
/// is out.
#[test]
fn the_point_must_be_strictly_within_the_range_too_0x006a84e0() {
    let data = spaces(None);
    let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
    let chest = chest(&mut w, hero, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(asked(&mut w, &data, hero, Vec3::new(3.0, 0.0, 0.0), false), None);
    assert_eq!(
        asked(&mut w, &data, hero, Vec3::new(2.99, 0.0, 0.0), false),
        Some(chest)
    );
    assert_eq!(asked(&mut w, &data, hero, Vec3::new(0.0, 1.5, 0.0), false), Some(chest));
    assert_eq!(asked(&mut w, &data, hero, Vec3::new(1.0, 2.0, 0.0), false), None);
}

/// The facing test fails only a negative dot (`TEST AH, 0x5`, `JP` at 0x006A8552): a point square to the target
/// passes.
#[test]
fn a_point_square_to_the_target_passes_the_facing_test_0x006a8552() {
    let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(ask(&mut w, hero, Vec3::new(0.0, 1.0, 0.0), true, false), Some(foe));
    assert_eq!(ask(&mut w, hero, Vec3::new(-0.1, 1.0, 0.0), true, false), None);
    assert_eq!(ask(&mut w, hero, Vec3::new(-0.1, 1.0, 0.0), false, false), Some(foe));
}

/// `Vector3::Normalized` of a vector under 1e-3 m long is (1, 0, 0) (0x006A8514): a point at the creature's own
/// place faces "along +x", so with the target behind (-x) the facing test fails where a zero vector would pass it.
#[test]
fn approach_range_normalizes_a_degenerate_direction_to_x_0x006a8514() {
    let (mut w, hero, foe) = fight(Vec3::new(-1.0, 0.0, 0.0));
    assert_eq!(ask(&mut w, hero, Vec3::ZERO, true, false), None);
    assert_eq!(ask(&mut w, hero, Vec3::ZERO, false, false), Some(foe));
}

/// Every apr_base row with a `PerSpace` of `space` and ring 0 closed all round (a disabled arc of 360 degrees,
/// which `NearestUsableRing` 0x007CC1A0 passes over), 0.4 m along the facing.
fn closed(space: f32) -> crate::test_support::TableRows {
    use crate::tables::apr_base;
    use crate::test_support::{ANY, TableRows};
    TableRows::default()
        .float(apr_base::ID, "PerSpace", ANY, space)
        .float(apr_base::ID, "MeleeRingDisabledEnd", ANY, 360.0)
        .float(apr_base::ID, "MeleeRingOffset", ANY, 0.4)
}

/// Slot 0x6C (0x006A83DD) is `CCObject::IsActive` (0x00699FA0): a target switched off, or one whose deactivation is
/// pending, is not taken.
#[test]
fn a_target_that_is_not_active_is_not_taken_0x006a83dd() {
    let point = Vec3::new(0.1, 0.0, 0.0);
    let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
    w.activity_mut(foe).unwrap().deactivating = true;
    assert_eq!(ask(&mut w, hero, point, false, false), None);
    w.activity_mut(foe).unwrap().deactivating = false;
    assert_eq!(ask(&mut w, hero, point, false, false), Some(foe));
    w.activity_mut(foe).unwrap().active = false;
    assert_eq!(ask(&mut w, hero, point, false, false), None);
}

/// A creature with no usable ring (`NearestUsableRing` null, 0x006A8432) keeps its position and its personal space
/// (0x006A840B): the range is 1.5 + 0.5 + 0.5 = 2.5 from where it stands, not 3.8 from the closed ring's centre 0.4
/// m nearer.
#[test]
fn a_creature_with_no_usable_ring_is_measured_from_its_position_0x006a8432() {
    let data = closed(0.5);
    let (mut w, hero, foe) = fight(Vec3::new(2.6, 0.0, 0.0));
    w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
    let point = Vec3::new(0.5, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), None);
    w.place_mut(foe).unwrap().position = Vec3::new(2.4, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), Some(foe));
}

/// The range's three terms are summed before the one store as a float (0x006A8494..0x006A84AA). With both personal
/// spaces 0.5 + 2^-23, 1.5 + s + s is 2.5 + 2^-22 exactly, where a float sum of each step is 2.5 (1.5 + s rounds
/// down to 2.0, then 2.0 + s down to 2.5): a target 2.5 m off is within the range, one 2.5 + 2^-22 m off is at it
/// and out.
#[test]
fn the_range_is_rounded_to_a_float_once_0x006a84aa() {
    let data = closed(0.5 + f32::EPSILON);
    let (mut w, hero, foe) = fight(Vec3::new(2.5, 0.0, 0.0));
    let point = Vec3::new(0.5, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), Some(foe));
    w.place_mut(foe).unwrap().position = Vec3::new(2.5 + 2.0 * f32::EPSILON, 0.0, 0.0);
    assert_eq!(asked(&mut w, &data, hero, point, false), None);
}

/// GOG objdump 0x006A84B8/DB calls the full Vector3 squared distance for both endpoints.
/// Height counts, and unordered distances fail the TEST AH,0x41 at 0x006A84C8/EB.
#[test]
fn approach_geometry_includes_height_and_rejects_nonfinite_distances() {
    let data = spaces(None);
    let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
    let target = chest(&mut w, hero, Vec3::new(0.0, 0.0, 1.5));
    assert_eq!(asked(&mut w, &data, hero, Vec3::new(0.0, 0.0, 0.1), true), Some(target));
    assert_eq!(asked(&mut w, &data, hero, Vec3::new(0.0, 0.0, -0.1), true), None);
    assert_eq!(asked(&mut w, &data, hero, Vec3::new(0.0, 0.0, 3.5), false), None);
    w.place_mut(target).unwrap().position.z = 2.0;
    assert_eq!(asked(&mut w, &data, hero, Vec3::ZERO, false), None);
    w.place_mut(target).unwrap().position.z = 1.0;
    for coordinate in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(asked(&mut w, &data, hero, Vec3::new(coordinate, 0.0, 0.0), false), None);
    }
}

/// GOG objdump 0x006A8380..0x006A856C reads current combat, target and geometry on each
/// call, with no cooldown read or write. Hysteresis uses the existing target byte at 0x006A8468.
#[test]
fn approach_rechecks_immediately_without_a_cooldown_or_cached_target() {
    let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
    let point = Vec3::new(0.1, 0.0, 0.0);
    for _ in 0..3 {
        assert_eq!(ask(&mut w, hero, point, true, false), Some(foe));
    }
    w.activity_mut(foe).unwrap().active = false;
    assert_eq!(ask(&mut w, hero, point, true, false), None);
    w.activity_mut(foe).unwrap().active = true;
    assert_eq!(ask(&mut w, hero, point, true, false), Some(foe));
    let replacement = chest(&mut w, hero, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(ask(&mut w, hero, point, true, false), Some(replacement));
    assert_eq!(w.play_time(), 0.0, "all changes apply without advancing the clock");
}
