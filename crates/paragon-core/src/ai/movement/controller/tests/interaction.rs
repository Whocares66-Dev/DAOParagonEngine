use super::{Vec3, World, meets, met, rebuild, set_visible};
use crate::ai::movement::controller::{
    apply_controller_interaction, controller_included, disable_controller_collision, enable_controller_collision,
    plain_placed, refresh_controller_interaction, set_controller_interaction_count,
};
use crate::test_support::{GROUNDED, creature, snapped, world};
use crate::world::state::object::ObjectType;

/// The death clip's event 0x23 (and `Fly`) set the interaction count to 0 (0x0069EBB0: the controller is EXCLUDEd)
/// and the manual placement flag (0x006A0E07): the creature is no obstacle in another's sweep, and is placed
/// plainly.
#[test]
fn disable_controller_collision_0x006a0df0_takes_the_creature_out_of_the_others_sweeps() {
    let (mut w, area) = world();
    let walker = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    crate::test_support::set_health(&mut w, other, 10.0);
    // The world's own hero is not active here, so it has no controller: the other creature alone is met.
    rebuild(&mut w);
    assert_eq!(met(&mut w, walker).len(), 1);
    assert!(!w.place(other).unwrap().placement.manual);
    disable_controller_collision(&mut w, other);
    assert_eq!(w.creature_data(other).controller.interaction_count, 0);
    assert!(w.place(other).unwrap().placement.manual);
    rebuild(&mut w);
    assert_eq!(met(&mut w, walker).len(), 0);
}

/// The function is a CCCreature's (its callers, `OnAnimationEvent` 0x006C0BF0 and `Fly` 0x007A2B60, pass one): an
/// object that is no creature keeps its state, with no no-clip byte, no count and no manual placement.
#[test]
fn disable_controller_collision_0x006a0df0_does_nothing_for_an_object_that_is_no_creature() {
    let (mut w, area) = world();
    let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
    disable_controller_collision(&mut w, door);
    assert!(w.creature(door).is_none());
    assert!(!w.place(door).unwrap().placement.manual);
}

/// 0x006A0DFB: the animation base's +0xEA, the root motion's no-clip byte `IsRootMotionLunging` (0x006A3CB0) reads,
/// set to 1; 0x006A0E07: the manual placement byte (+0x420) set to 1, so `ApplyRootMotion` places the creature
/// plainly.
#[test]
fn disable_controller_collision_0x006a0df0_sets_the_no_clip_byte_and_manual_placement() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    crate::test_support::set_health(&mut w, c, 10.0);
    assert!(!w.creature_data(c).root_motion.is_lunging());
    disable_controller_collision(&mut w, c);
    assert!(w.creature_data(c).root_motion.is_lunging());
    assert!(w.place(c).unwrap().placement.manual);
    assert!(
        plain_placed(&w, &crate::game::NoTables, c),
        "+0x420 alone places it plainly, alive or not"
    );
}

/// `SetControllerInteractionCount(0)` (CALL at 0x006A0E02) sets the count, not a decrement: a count of 2 goes to 0
/// and the controller is EXCLUDEd.
#[test]
fn disable_controller_collision_0x006a0df0_sets_the_count_to_zero_whatever_it_was() {
    let (mut w, c) = shown_creature();
    set_controller_interaction_count(&mut w, c, 2);
    assert!(controller_included(&w, c));
    disable_controller_collision(&mut w, c);
    assert_eq!(w.creature_data(c).controller.interaction_count, 0);
    assert!(!controller_included(&w, c));
}

/// `CCCreature::OnAnimationEvent` 0x006C0BF0, case 0x24 (CALL 0x006A0E10 at 0x006C0CCF):
/// `SetControllerInteractionCount(1)` (0x006A0E15) puts the count at exactly 1, from 0 as from 2, and the
/// controller is INCLUDEd again.
#[test]
fn on_animation_event_0x006c0bf0_case_0x24_sets_the_count_to_one_whatever_it_was() {
    for before in [0, 2] {
        let (mut w, c) = shown_creature();
        set_controller_interaction_count(&mut w, c, before);
        enable_controller_collision(&mut w, &crate::game::NoTables, c);
        assert_eq!(w.creature_data(c).controller.interaction_count, 1, "{before}");
        assert!(controller_included(&w, c), "{before}");
    }
}

/// Case 0x24 after case 0x23: the JMP to slot +0x178 (0x006A0E25, `EndManualPlacement` 0x006BA870) clears the
/// manual placement `DisableControllerCollision` set and snaps the creature to the ground inside the call
/// (`SnapToGround(0)` 0x006B1790, called by 0x006BA870 itself).
#[test]
fn on_animation_event_0x006c0bf0_case_0x24_ends_the_manual_placement_of_case_0x23() {
    let (mut w, c) = shown_creature();
    disable_controller_collision(&mut w, c);
    assert!(w.place(c).unwrap().placement.manual);
    enable_controller_collision(&mut w, &GROUNDED, c);
    assert!(!w.place(c).unwrap().placement.manual);
    assert_eq!(w.creature_data(c).controller.interaction_count, 1);
    assert!(snapped(&w, c), "on the ground when the call returns");
    // A second event finds +0x420 clear: no second snap.
    w.place_mut(c).unwrap().position = Vec3::ZERO;
    enable_controller_collision(&mut w, &GROUNDED, c);
    assert!(!snapped(&w, c), "no second snap");
}

/// Case 0x24 on a creature with no manual placement: the count goes to 1 and `EndManualPlacement` (0x006BA870),
/// which acts only where +0x420 is set, snaps nothing.
#[test]
fn on_animation_event_0x006c0bf0_case_0x24_snaps_nothing_without_a_manual_placement() {
    let (mut w, c) = shown_creature();
    set_controller_interaction_count(&mut w, c, 0);
    enable_controller_collision(&mut w, &GROUNDED, c);
    assert_eq!(w.creature_data(c).controller.interaction_count, 1);
    assert!(!snapped(&w, c));
}

/// The handler is a CCCreature's (`MOV ESI, ECX` at 0x006C0C16, the CALL at 0x006C0CCF on it): an object that is no
/// creature keeps its state, with no count and no manual placement written and no snap.
#[test]
fn on_animation_event_0x006c0bf0_case_0x24_does_nothing_for_an_object_that_is_no_creature() {
    let (mut w, area) = world();
    let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
    w.place_mut(door).unwrap().placement.manual = true;
    enable_controller_collision(&mut w, &GROUNDED, door);
    assert!(w.creature(door).is_none());
    assert!(w.place(door).unwrap().placement.manual);
    assert!(!snapped(&w, door));
}

/// `CCCreature::ApplyControllerInteraction` (0x0069EB60): INCLUDE where the count's low byte is not 0 (the byte
/// `SetControllerInteractionCount` 0x0069EBB0 passes, tested at 0x0069EB6E) and the creature is shown (+0x1AC,
/// 0x0069EB77), applied when the count is set and when `SetVisible` refreshes it (0x006AA8DD); each sweep reads the
/// flag so applied.
#[test]
fn apply_controller_interaction_0x0069eb60_takes_the_counts_low_byte_and_the_shown_byte_when_applied() {
    /// Fixture: a count whose low byte is 0.
    const LOW_BYTE_ZERO: i32 = 0x100;
    /// Fixture: a count below 0, whose low byte is 0xFF.
    const NEGATIVE: i32 = -1;
    let (mut w, area) = world();
    let walker = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    assert!(meets(&mut w, walker, other));
    set_controller_interaction_count(&mut w, other, LOW_BYTE_ZERO);
    assert!(!meets(&mut w, walker, other));
    set_controller_interaction_count(&mut w, other, NEGATIVE);
    assert!(meets(&mut w, walker, other));
    // Hidden through SetVisible, the flag is applied again: EXCLUDE; shown again, INCLUDE.
    set_visible(&mut w, other, false);
    assert!(!meets(&mut w, walker, other));
    set_visible(&mut w, other, true);
    assert!(meets(&mut w, walker, other));
}

/// A shown creature (with its controller flag as applied, as each test below reads it).
fn shown_creature() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert!(w.model_state(c).unwrap().scene.shown());
    (w, c)
}

/// `ApplyControllerInteraction` (0x0069EB60) case by case: the creature hidden or not, the bytes applied in turn,
/// and the flag the last leaves.
#[test]
fn apply_controller_interaction_0x0069eb60() {
    #[rustfmt::skip]
    let cases = [
        // 0x0069EB70/0x0069EB84: a non-zero argument and the visible byte set call slot +0x2c with 0, INCLUDE.
        ("a shown creature given 1", false, &[0, 1], true),
        ("a shown creature given 0xFF", false, &[0, 0xFF], true),
        // The JZ at 0x0069EB6E: a zero argument goes to the call with 1 (0x0069EB99), EXCLUDE, though shown.
        ("a zero byte", false, &[1, 0], false),
        // The JZ at 0x0069EB77: the visible byte (+0x1AC) clear goes to the call with 1, EXCLUDE, whatever the
        // argument.
        ("a hidden creature", true, &[1, 1], false),
    ];
    for (case, hidden, bytes, included) in cases {
        let (mut w, c) = shown_creature();
        if hidden {
            set_visible(&mut w, c, false);
        }
        for &byte in bytes {
            apply_controller_interaction(&mut w, c, byte);
        }
        assert_eq!(controller_included(&w, c), included, "{case}");
    }
}

/// SetVisibilityTarget (0x00695C00) leaves +0x1AC alone. Reapplying interaction still includes the creature
/// until SetVisible (0x006AA890) changes that byte and calls RefreshControllerInteraction itself.
#[test]
fn apply_controller_interaction_0x0069eb60_uses_visibility_not_the_fade_target() {
    let (mut w, c) = shown_creature();
    apply_controller_interaction(&mut w, c, 1);
    crate::world::objects::scene::set_visibility_target(&mut w, c, false);
    assert!(controller_included(&w, c));
    apply_controller_interaction(&mut w, c, 1);
    assert!(controller_included(&w, c));
    set_visible(&mut w, c, false);
    assert!(!controller_included(&w, c));
}

/// `SetControllerInteractionCount` (0x0069EBB0) case by case: the flag applied before it, the creature hidden or
/// not, the count set, and the count stored and the flag it applies.
#[test]
fn set_controller_interaction_count_0x0069ebb0() {
    #[rustfmt::skip]
    let cases = [
        // It stores and passes the count's low byte (`MOVZX` at 0x0069EBB4), and the test at 0x0069EB69 reads that
        // byte alone: a count of 256 is 0, EXCLUDE; -1 is 255, INCLUDE.
        ("256", 1, false, 256, 0, false),
        ("-1", 0, false, -1, 255, true),
        // It ends in `ApplyControllerInteraction` (JMP at 0x0069EBC1): the flag is applied by the set itself, from
        // the byte just stored.
        ("2 over an EXCLUDE", 0, false, 2, 2, true),
        // A count of 0 switches the controller off (EXCLUDE) and 1 switches it on again (INCLUDE), as sub-action 53
        // and the interact end handler (0x007472E0) use it.
        ("0", 1, false, 0, 0, false),
        ("1", 0, false, 1, 1, true),
        // A hidden creature (+0x1AC clear, 0x0069EB77) is EXCLUDEd by a count of 1, which is stored all the same.
        ("1, hidden", 1, true, 1, 1, false),
    ];
    for (case, before, hidden, count, stored, included) in cases {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, before);
        if hidden {
            set_visible(&mut w, c, false);
        }
        set_controller_interaction_count(&mut w, c, count);
        assert_eq!(w.creature_data(c).controller.interaction_count, stored, "{case}");
        assert_eq!(controller_included(&w, c), included, "{case}");
    }
}

/// `RefreshControllerInteraction` (0x0069EBD0) case by case: the count, the flag applied before it, the creature
/// hidden or not, and the flag it applies; the count is read, never written (0x0069EBD0 only CMPs it).
#[test]
fn refresh_controller_interaction_0x0069ebd0() {
    #[rustfmt::skip]
    let cases = [
        // It passes whether the whole count is above 0 (`SETG` at 0x0069EBD7), not its low byte: a count of -1
        // (written whole by `AdjustControllerInteractionCount`, 0x006A0E4D) is EXCLUDE.
        ("-1", -1, 1, false, false),
        ("2", 2, 0, false, true),
        // A count above 0 on a shown creature: `SETG` (0x0069EBD7) gives 1, INCLUDE.
        ("1", 1, 0, false, true),
        // The whole dword is compared (CMP dword at 0x0069EBD0): a count of 256, whose low byte is 0, is INCLUDE; 0
        // is EXCLUDE.
        ("256", 256, 0, false, true),
        ("0", 0, 1, false, false),
        // A hidden creature (+0x1AC clear, 0x0069EB77 inside the call) is EXCLUDE whatever its count.
        ("3, hidden", 3, 1, true, false),
        ("-3", -3, 1, false, false),
        ("300", 300, 0, false, true),
    ];
    for (case, count, before, hidden, included) in cases {
        let (mut w, c) = shown_creature();
        w.creature_data_mut(c).controller.interaction_count = count;
        apply_controller_interaction(&mut w, c, before);
        if hidden {
            set_visible(&mut w, c, false);
        }
        refresh_controller_interaction(&mut w, c);
        assert_eq!(controller_included(&w, c), included, "{case}");
        assert_eq!(w.creature_data(c).controller.interaction_count, count, "{case}");
    }
}

/// `SetVisible` (0x006AA890) refreshes through it (CALL at 0x006AA8DD): a hide is EXCLUDE; a show is INCLUDE for a
/// count above 0, and EXCLUDE still for a count of -1 (the signed compare, not the low byte 0xFF).
#[test]
fn set_visible_refreshes_controller_interaction_0x0069ebd0_from_the_count_as_it_stands() {
    let (mut w, c) = shown_creature();
    w.creature_data_mut(c).controller.interaction_count = 1;
    set_visible(&mut w, c, false);
    assert!(!controller_included(&w, c));
    set_visible(&mut w, c, true);
    assert!(controller_included(&w, c));
    w.creature_data_mut(c).controller.interaction_count = -1;
    set_visible(&mut w, c, false);
    set_visible(&mut w, c, true);
    assert!(!controller_included(&w, c));
}

/// `AdjustControllerInteractionCount` (0x006A0E30) writes the count whole and applies whether it is above 0, only
/// where that changed (the JZ at 0x006A0E5D): 1 to 0 applies EXCLUDE; 0 to -1 applies nothing; back up to 1 applies
/// INCLUDE; 1 to 2 applies nothing.
#[test]
fn adjust_controller_interaction_count_0x006a0e30_applies_only_when_the_count_crosses_zero() {
    use crate::game::combat::deathblow::adjust_controller_interaction_count;
    let (mut w, c) = shown_creature();
    adjust_controller_interaction_count(&mut w, c, false);
    assert_eq!(w.creature_data(c).controller.interaction_count, 0);
    assert!(!controller_included(&w, c));
    // A flag forced to INCLUDE shows whether the next adjust applies.
    apply_controller_interaction(&mut w, c, 1);
    adjust_controller_interaction_count(&mut w, c, false);
    assert_eq!(w.creature_data(c).controller.interaction_count, -1);
    assert!(controller_included(&w, c), "0 to -1 does not cross: nothing applied");
    apply_controller_interaction(&mut w, c, 0);
    adjust_controller_interaction_count(&mut w, c, true);
    adjust_controller_interaction_count(&mut w, c, true);
    assert_eq!(w.creature_data(c).controller.interaction_count, 1);
    assert!(controller_included(&w, c));
    apply_controller_interaction(&mut w, c, 0);
    adjust_controller_interaction_count(&mut w, c, true);
    assert!(!controller_included(&w, c), "1 to 2 does not cross: nothing applied");
}

/// EndManualPlacement 0x006BA870 snaps via SetPosition (0x006B1790), moving linked objects inside the call.
#[test]
fn ending_manual_placement_takes_the_linked_area_along() {
    let (mut world, creature) = shown_creature();
    let area = world.place(creature).unwrap().area;
    let linked = world.add(ObjectType::AreaOfEffect, "linked", "", area, Vec3::ZERO);
    world.insert_part(
        linked,
        crate::game::combat::aoe::AoeData {
            owner: creature,
            ..Default::default()
        },
    );
    world.place_mut(creature).unwrap().placement.manual = true;
    world.end_manual_placement(&GROUNDED, creature);
    assert!(snapped(&world, creature));
    assert_eq!(
        world.place(linked).unwrap().position,
        world.place(creature).unwrap().position
    );
}
