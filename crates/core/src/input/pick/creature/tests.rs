use super::*;

use crate::game::combat::ability::TARGET_GROUND;
use crate::gui::explore_targeting::{TARGET_HOSTILE, TARGET_SELF};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world with its hero alive, active in the party and the one selected (so controlled), and a living creature
/// outside the party.
fn with_stranger() -> (World, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).map_or(0, |o| o.area);
    let stranger = w.add(ObjectType::Creature, "s", "s", area, crate::math::Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, hero, 1);
    w.party_state_mut().selection.put(&[hero]);
    crate::test_support::set_health(&mut w, hero, 10.0);
    crate::test_support::set_health(&mut w, stranger, 10.0);
    (w, hero, stranger)
}

/// The verdict with `skips` the creature the pick skips, nothing aimed and no body bag.
fn skipping(w: &World, id: u32, skips: u32) -> Verdict {
    creature_verdict(w, id, skips, 0, || false)
}

/// The verdict with no creature skipped, nothing aimed and no body bag.
fn plain(w: &World, id: u32) -> Verdict {
    skipping(w, id, OBJECT_INVALID)
}

/// 0x0070EC18-0x0070EC1C: a creature whose slot 0x190 (`IsPickable` 0x006BA810) answers false is passed over: one
/// stealthed outside the party.
#[test]
fn pick_under_cursor_0x0070eaa0_a_creature_not_pickable_is_passed_over() {
    let (mut w, _, stranger) = with_stranger();
    assert_eq!(plain(&w, stranger), Verdict::Take);
    w.creature_data_mut(stranger).concealment.stealth_mode = 1;
    assert_eq!(plain(&w, stranger), Verdict::Skip);
}

/// 0x0070EC41-0x0070EC88: the one selected member is passed over only while the camera is not the tactical one and
/// nothing is aimed; any other creature is not.
#[test]
fn pick_under_cursor_0x0070eaa0_the_one_selected_member_is_passed_over() {
    let (w, hero, stranger) = with_stranger();
    let skips = |tactical, aiming| crate::gui::system::pick_skips(&w, tactical, aiming);
    assert_eq!(skips(false, false), hero);
    assert_eq!(skipping(&w, hero, skips(false, false)), Verdict::Skip);
    assert_eq!(skipping(&w, stranger, skips(false, false)), Verdict::Take);
    for (tactical, aiming) in [(true, false), (false, true), (true, true)] {
        assert_eq!(skips(tactical, aiming), OBJECT_INVALID);
        assert_eq!(skipping(&w, hero, skips(tactical, aiming)), Verdict::Take);
    }
}

/// 0x0070EC9A-0x0070ECA8: a dead creature with no lootable body bag is passed over, one with a lootable body bag
/// is not; a living one's body bag is not asked for.
#[test]
fn pick_under_cursor_0x0070eaa0_a_dead_creature_needs_a_lootable_body_bag() {
    let (mut w, _, stranger) = with_stranger();
    let mut asked = false;
    let alive = creature_verdict(&w, stranger, OBJECT_INVALID, 0, || {
        asked = true;
        false
    });
    assert_eq!((alive, asked), (Verdict::Take, false));
    crate::test_support::set_health(&mut w, stranger, 0.0);
    assert!(w.creature_dead(stranger));
    assert_eq!(plain(&w, stranger), Verdict::Skip);
    let with_bag = creature_verdict(&w, stranger, OBJECT_INVALID, 0, || true);
    assert_eq!(with_bag, Verdict::Take);
}

/// 0x0070ECAA-0x0070ECC5: with the aim's ground bit 0x20 a creature `ValidTarget` (0x0070D550) refuses is passed
/// over and one it takes is not; without the bit `ValidTarget` is not asked. The controlled creature needs the
/// self bit.
#[test]
fn pick_under_cursor_0x0070eaa0_an_aim_at_the_ground_passes_over_an_invalid_target() {
    let (w, hero, _) = with_stranger();
    let controlled = crate::game::party::selection::controlled(w.party_state());
    assert_eq!(controlled, hero);
    let aimed = |target_type| creature_verdict(&w, controlled, OBJECT_INVALID, target_type, || false);
    assert!(!crate::gui::explore_targeting::valid_target(
        &w,
        controlled,
        TARGET_GROUND
    ));
    assert_eq!(aimed(TARGET_GROUND), Verdict::Skip);
    assert_eq!(aimed(TARGET_GROUND | TARGET_HOSTILE), Verdict::Skip);
    assert_eq!(aimed(TARGET_GROUND | TARGET_SELF), Verdict::Take);
    assert_eq!(aimed(TARGET_HOSTILE), Verdict::Take);
    assert_eq!(aimed(0), Verdict::Take);
}

/// 0x0070ED8E-0x0070ED9C: a creature not passed over is taken when its interactive byte (+0x42C, slot 0x194,
/// `GetObjectInteractive` 0x0069A020) is set, and ends the walk with nothing when it is clear. A party member is
/// pickable whatever the byte (0x006BA82F), so it is the hero that reaches the test with it clear.
#[test]
fn pick_under_cursor_0x0070eaa0_a_creature_is_taken_by_its_interactive_byte() {
    let (mut w, hero, stranger) = with_stranger();
    assert!(crate::world::creature::pickable::is_pickable(&w, hero));
    assert_eq!(plain(&w, hero), Verdict::Take);
    w.standing_mut(hero).unwrap().interaction.interactive = false;
    assert!(crate::world::creature::pickable::is_pickable(&w, hero));
    assert_eq!(plain(&w, hero), Verdict::Stop);
    // Outside the party a clear byte fails slot 0x190 first: passed over.
    w.standing_mut(stranger).unwrap().interaction.interactive = false;
    assert_eq!(plain(&w, stranger), Verdict::Skip);
}
