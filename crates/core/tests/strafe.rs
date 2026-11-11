//! The combat approach range (`CCCreature::IsWithinCombatApproachRange`) as the move update asks it of a creature in combat.

use paragon_core::strafe::within_approach_range;
use paragon_core::{Functions, ObjectType, World};

/// The hero in combat (state 1) and a foe it attacks at (1, 0, 0), the hero's own place the origin.
fn fighting() -> (World, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.module();
    let foe = w.add(ObjectType::Creature, "foe", "", area, [1.0, 0.0, 0.0]);
    w.get_mut(hero).unwrap().creature.attack_target = Some(foe);
    w.get_mut(hero).unwrap().state.insert("combat_state", 1);
    (w, hero, foe)
}

/// `IsInCombat` compares the combat state with 1 (0x006A83A7): another non-zero state is no combat.
#[test]
fn approach_range_needs_the_combat_state_to_be_exactly_1_0x006a83a7() {
    let (mut w, hero, foe) = fighting();
    let f = Functions::new(&mut w);
    assert_eq!(
        within_approach_range(&f, hero, [0.1, 0.0, 0.0], false, false),
        Some(foe)
    );
    drop(f);
    w.get_mut(hero).unwrap().state.insert("combat_state", 2);
    let f = Functions::new(&mut w);
    assert_eq!(within_approach_range(&f, hero, [0.1, 0.0, 0.0], false, false), None);
}

/// The target must pass slot 0x6C of its +0x70 (0x006A83D9), `CCObject::IsActive`: an inactive one fails, a corpse that is
/// still active does not.
#[test]
fn approach_range_asks_the_target_to_be_active_0x006a83d9() {
    let (mut w, hero, foe) = fighting();
    w.get_mut(foe).unwrap().active = false;
    let f = Functions::new(&mut w);
    assert_eq!(within_approach_range(&f, hero, [0.1, 0.0, 0.0], false, false), None);
}

/// `Vector3::Normalized` of a vector under 1e-3 m long is (1, 0, 0) (0x006A8514): a point at the creature's own place faces
/// "along +x", so with the target behind (-x) the facing test fails where a zero vector would pass it.
#[test]
fn approach_range_normalizes_a_degenerate_direction_to_x_0x006a8514() {
    let (mut w, hero, foe) = fighting();
    w.get_mut(foe).unwrap().position = [-1.0, 0.0, 0.0];
    let f = Functions::new(&mut w);
    assert_eq!(within_approach_range(&f, hero, [0.0, 0.0, 0.0], true, false), None);
    assert_eq!(
        within_approach_range(&f, hero, [0.0, 0.0, 0.0], false, false),
        Some(foe)
    );
}
