use crate::game::effects::EffectData;
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{HELD_KIND, held, ids, put};
use crate::scripting::commands::names::REMOVE_EFFECTS_BY_PARAMETERS;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;

/// The command's creator argument of -1 (`CMP EAX,-1` at 0x00673A5C) is the only one that adds no `CreatorIs`.
const NO_CREATOR: u32 = u32::MAX;

/// A world with two creatures in one area.
fn two() -> (World, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    (w, c, d)
}

/// `effects` put on `c`, then RemoveEffectsByParameters(c, type, ability, creator) run by it: the ids it keeps.
fn left(w: &mut World, c: u32, effects: Vec<EffectData>, kind: i32, ability: i32, creator: u32) -> Vec<i32> {
    put(w, c, effects);
    call(
        w,
        c,
        REMOVE_EFFECTS_BY_PARAMETERS,
        &[O(c), I(kind), I(ability), O(creator)],
    );
    ids(w, c)
}

/// 0x00673A5C: a creator of -1 matches any effect, and OBJECT_INVALID is -1 (0x00A301B0 case 4: CONST 1 pushes
/// -1), which the game's scripts pass 38 times to mean any creator; another creator is a `CreatorIs`.
#[test]
fn remove_effects_by_parameters_0x00673940_skips_the_creator_filter_only_for_minus_one() {
    /// Fixture: the id of the effect the creature made.
    const BY_C: i32 = 1;
    /// Fixture: the id of the effect with no creator.
    const BY_NONE: i32 = 2;

    let (mut w, c, _) = two();
    let both = || {
        vec![
            held(BY_C, HELD_KIND, 0, c, 3),
            held(BY_NONE, HELD_KIND, 0, OBJECT_INVALID, 3),
        ]
    };
    assert_eq!(
        left(&mut w, c, both(), 0, 0, c),
        [BY_NONE],
        "only the effect whose creator is the one given goes"
    );
    assert!(left(&mut w, c, both(), 0, 0, NO_CREATOR).is_empty());
}

/// `TypeIs` pushed at 0x00673A2A only for a type not 0: a type removes its own effects alone, 0 any type.
#[test]
fn removeeffectsbyparameters_0x00673940_type_0_is_any_else_that_type() {
    let (mut w, c, _) = two();
    let both = || vec![held(1, 1013, 0, OBJECT_INVALID, 3), held(2, 1014, 0, OBJECT_INVALID, 3)];
    assert_eq!(left(&mut w, c, both(), 1014, 0, NO_CREATOR), [1]);
    assert!(left(&mut w, c, both(), 0, 0, NO_CREATOR).is_empty());
}

/// `CreatorIs` pushed at 0x00673A77 for any creator but -1: only that creator's effects go.
#[test]
fn removeeffectsbyparameters_0x00673940_a_creator_filters_by_creator() {
    let (mut w, c, d) = two();
    let effects = vec![held(1, 1013, 0, c, 3), held(2, 1013, 0, d, 3)];
    assert_eq!(left(&mut w, c, effects, 0, 0, d), [1]);
}

/// The matchers together (0x00670A80 pushes each into one vector): an effect goes only when every given one
/// matches.
#[test]
fn removeeffectsbyparameters_0x00673940_all_filters_must_match() {
    let (mut w, c, d) = two();
    let effects = vec![
        held(1, 1013, 5, d, 3),
        held(2, 1014, 5, d, 3),
        held(3, 1013, 6, d, 3),
        held(4, 1013, 5, c, 3),
    ];
    assert_eq!(left(&mut w, c, effects, 1013, 5, d), [2, 3, 4]);
}

/// The target's own holder alone (slot 0x3C at 0x006739EF): another object's matching effects stay.
#[test]
fn removeeffectsbyparameters_0x00673940_only_the_targets_effects_go() {
    let (mut w, c, d) = two();
    put(&mut w, d, vec![held(2, 1013, 0, c, 3)]);
    assert!(left(&mut w, c, vec![held(1, 1013, 0, c, 3)], 1013, 0, c).is_empty());
    assert_eq!(ids(&w, d), [2]);
}

/// `JZ` at 0x006739E2: no such target, nothing removed anywhere and the command still succeeds.
#[test]
fn removeeffectsbyparameters_0x00673940_no_target_removes_nothing() {
    let (mut w, c, _) = two();
    put(&mut w, c, vec![held(1, 1013, 0, c, 3)]);
    for target in [9999, OBJECT_INVALID] {
        let cells = [O(target), I(0), I(0), O(NO_CREATOR)];
        assert!(call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &cells).is_empty());
    }
    assert_eq!(ids(&w, c), [1]);
}
