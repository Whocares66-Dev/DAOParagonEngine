use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::game::effects::{
    DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY, EffectData,
};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{HELD_KIND, held, ids, put};
use crate::scripting::commands::names::REMOVE_EFFECT;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::Object as O;
use crate::test_support::{call, creature, world};
use crate::world::World;

/// An effect of `id` and `duration_type`, by no creator.
fn of(id: i32, duration_type: i32) -> EffectData {
    held(id, HELD_KIND, 0, OBJECT_INVALID, duration_type)
}

/// A creature holding `effects`.
fn holder(effects: Vec<EffectData>) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, c, effects);
    (w, c)
}

/// RemoveEffect(`target`, a handle on `e`) run by `c`.
fn remove(w: &mut World, c: u32, target: u32, e: EffectData) {
    assert!(call(w, c, REMOVE_EFFECT, &[O(target), effect_value(e)]).is_empty());
}

/// The object popped first (0x006745C7), the effect second (0x006745F5); nothing pushed.
#[test]
fn remove_effect_0x00674590_pops_the_object_then_the_effect() {
    let (mut w, c) = holder(vec![of(1, DURATION_TEMPORARY), of(2, DURATION_TEMPORARY)]);
    remove(&mut w, c, c, of(1, DURATION_TEMPORARY));
    assert_eq!(ids(&w, c), [2]);
}

/// `JZ` at 0x00674623: the null effect removes nothing.
#[test]
fn remove_effect_0x00674590_a_null_effect_removes_nothing() {
    let (mut w, c) = holder(vec![of(0, DURATION_TEMPORARY), of(1, DURATION_TEMPORARY)]);
    assert!(call(&mut w, c, REMOVE_EFFECT, &[O(c), null_effect()]).is_empty());
    assert_eq!(ids(&w, c), [0, 1]);
}

/// `IdIs` (0x006517B0 through MakeEffectFilter at 0x00674641): the id alone is compared; the held effect goes
/// though its type, ability and duration type differ from the handle's, and an effect of another id stays.
#[test]
fn remove_effect_0x00674590_matches_by_id_alone() {
    let other = EffectData {
        kind: 1014,
        ability: 9,
        ..of(1, DURATION_PERMANENT)
    };
    let (mut w, c) = holder(vec![other, of(2, DURATION_TEMPORARY)]);
    remove(&mut w, c, c, of(1, DURATION_TEMPORARY));
    assert_eq!(ids(&w, c), [2]);
}

/// Flag 0 into RemoveMatchingEffects (PUSH 0 at 0x00674646): a held effect of the id whose own duration type is
/// equipped (4), innate (5) or death (6) stays, the handle being temporary.
#[test]
fn remove_effect_0x00674590_a_protected_held_effect_stays() {
    for duration_type in [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH] {
        let (mut w, c) = holder(vec![of(1, duration_type)]);
        remove(&mut w, c, c, of(1, DURATION_TEMPORARY));
        assert_eq!(ids(&w, c), [1], "duration type {duration_type}");
    }
}

/// Slot +0x3C at 0x00674615: the target's own holder alone; another object's effect of that id stays.
#[test]
fn remove_effect_0x00674590_only_the_targets_holder() {
    let (mut w, c) = holder(vec![of(1, DURATION_TEMPORARY)]);
    let area = w.place(c).unwrap().area;
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, d, vec![of(1, DURATION_TEMPORARY)]);
    remove(&mut w, c, d, of(1, DURATION_TEMPORARY));
    assert_eq!((ids(&w, c), ids(&w, d)), (vec![1], vec![]));
}
