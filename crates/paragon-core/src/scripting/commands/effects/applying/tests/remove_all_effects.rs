use crate::game::effects::{
    DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY, EffectData,
};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{HELD_KIND, held, ids, put};
use crate::scripting::commands::names::REMOVE_ALL_EFFECTS;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;

/// Fixture: an ability inside the injury range (500001..=500099, `AbilityIsInjury` 0x00651850).
const INJURY: i32 = 500_050;

/// An effect of `ability` and `duration_type`, by no creator.
fn with(id: i32, ability: i32, duration_type: i32) -> EffectData {
    held(id, HELD_KIND, ability, OBJECT_INVALID, duration_type)
}

/// A creature holding `effects`.
fn holder(effects: Vec<EffectData>) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, c, effects);
    (w, c)
}

/// RemoveAllEffects(o, bIgnoreInjuries, bDeath) run by `c`: the ids `c` keeps.
fn left(w: &mut World, c: u32, o: u32, ignore_injuries: i32, death: i32) -> Vec<i32> {
    assert!(call(w, c, REMOVE_ALL_EFFECTS, &[O(o), I(ignore_injuries), I(death)]).is_empty());
    ids(w, c)
}

/// The object popped first (0x00673ADF), bIgnoreInjuries second (0x00673B13), bDeath third (0x00673B2F);
/// nothing pushed. With no tables bDeath removes all, so only the second argument spares the injury.
#[test]
fn remove_all_effects_0x00673ab0_pops_object_then_ignore_injuries_then_death() {
    let both = || vec![with(1, INJURY, DURATION_PERMANENT), with(2, 7, DURATION_PERMANENT)];
    let (mut w, c) = holder(both());
    assert_eq!(left(&mut w, c, c, 1, 0), [1], "the second argument is bIgnoreInjuries");
    put(&mut w, c, both());
    assert!(left(&mut w, c, c, 0, 1).is_empty(), "the third argument is bDeath");
}

/// No flags: the empty matcher vector, and RemoveMatchingEffects' flag 0 (PUSH 0 at 0x00673BB1) alone: every
/// temporary and permanent effect goes, whatever its ability.
#[test]
fn remove_all_effects_0x00673ab0_without_flags_removes_every_unprotected_effect() {
    let (mut w, c) = holder(vec![
        with(1, 0, DURATION_TEMPORARY),
        with(2, INJURY, DURATION_PERMANENT),
        with(3, -1, DURATION_PERMANENT),
    ]);
    assert!(left(&mut w, c, c, 0, 0).is_empty());
}

/// RemoveMatchingEffects with flag 0 (0x007A0CA2-0x007A0D0C): equipped, innate and death effects stay under any
/// flags.
#[test]
fn remove_all_effects_0x00673ab0_protected_durations_stay_under_any_flags() {
    for (ignore_injuries, death) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let (mut w, c) = holder(vec![
            with(1, 7, DURATION_TEMPORARY),
            with(2, 7, DURATION_EQUIPPED),
            with(3, 7, DURATION_INNATE),
            with(4, 7, DURATION_DEATH),
            with(5, 7, DURATION_PERMANENT),
        ]);
        let kept = left(&mut w, c, c, ignore_injuries, death);
        assert_eq!(kept, [2, 3, 4], "flags ({ignore_injuries}, {death})");
    }
}

/// `AbilityIsInjury` pushed with expected byte 1 (0x00673BA7): with bIgnoreInjuries an injury stays, the rest
/// go; any non-zero value is the flag (`CMP [ESP+0xC],0` at 0x00673B87).
#[test]
fn remove_all_effects_0x00673ab0_ignore_injuries_spares_injuries_only() {
    for flag in [1, -1, 2] {
        let (mut w, c) = holder(vec![
            with(1, INJURY, DURATION_PERMANENT),
            with(2, 7, DURATION_PERMANENT),
            with(3, 500_001, DURATION_TEMPORARY),
        ]);
        assert_eq!(left(&mut w, c, c, flag, 0), [1, 3], "flag {flag}");
    }
}

/// `JZ` at 0x00673B4A: an id that is no object removes nothing anywhere, and the command succeeds with nothing
/// pushed.
#[test]
fn remove_all_effects_0x00673ab0_no_target_removes_nothing() {
    let (mut w, c) = holder(vec![with(1, 7, DURATION_PERMANENT)]);
    for target in [9999, OBJECT_INVALID] {
        assert_eq!(left(&mut w, c, target, 0, 0), [1]);
    }
}

/// The target's own holder alone (slot 0x3C at 0x00673B53): the caller's and another object's effects stay.
#[test]
fn remove_all_effects_0x00673ab0_only_the_targets_effects_go() {
    let (mut w, c) = holder(vec![with(1, 7, DURATION_PERMANENT)]);
    let area = w.place(c).unwrap().area;
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, d, vec![with(2, 7, DURATION_PERMANENT)]);
    assert_eq!(left(&mut w, c, d, 0, 0), [1]);
    assert!(ids(&w, d).is_empty());
}

/// EndEffect (0x007A0A90, under RemoveMatchingEffects 0x007A0C90): a valid effect is ended and leaves the list;
/// one already invalid is passed over and stays listed.
#[test]
fn remove_all_effects_0x00673ab0_ends_valid_effects_and_passes_over_invalid_ones() {
    let ended = EffectData {
        invalid: true,
        ..with(1, 7, DURATION_PERMANENT)
    };
    let (mut w, c) = holder(vec![ended, with(2, 7, DURATION_PERMANENT)]);
    assert!(left(&mut w, c, c, 0, 0).is_empty());
}
