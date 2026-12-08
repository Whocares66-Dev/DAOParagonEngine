use crate::scripting::commands::effects::tests_support::{aoe, effect_of, one_effect};
use crate::scripting::commands::names::EFFECT as EFFECT_COMMAND;
use crate::scripting::commands::names::{GET_EFFECT_CREATOR, IS_EFFECT_VALID};
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;

/// Effect(kind) run as `caller`: the whole stack it leaves.
fn effect(w: &mut World, caller: u32, kind: i32) -> Vec<Value> {
    call(w, caller, EFFECT_COMMAND, &[I(kind)])
}

/// 0x0065C49A, 0x0065C4DD, 0x0065C52F: the type popped, one effect of that type pushed.
#[test]
fn effect_0x0065c460_pops_the_type_and_pushes_one_effect_of_it() {
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(one_effect(&effect(&mut w, hero, 1013)).kind, 1013);
}

/// The constructor (0x00A652A0): a non-zero type takes the next id, so two in a row are consecutive; type 0
/// takes none, its id 0 and the counter left.
#[test]
fn effect_0x0065c460_a_typed_effect_takes_the_next_id_type_zero_none() {
    let (mut w, _) = world();
    let hero = w.hero();
    let a = one_effect(&effect(&mut w, hero, 1)).id;
    let b = one_effect(&effect(&mut w, hero, 2)).id;
    assert_eq!(b, a + 1);
    let last = w.effect_events().last_id;
    assert_eq!(one_effect(&effect(&mut w, hero, 0)).id, 0);
    assert_eq!(w.effect_events().last_id, last);
}

/// SetCreatorFromObjectId (0x0079F410): an area of effect as caller makes its own creator (+0x4AC) the
/// effect's; an area or the module (GetObjectById 0x005D5BE0 null) is the creator itself.
#[test]
fn effect_0x0065c460_an_area_of_effect_stands_for_its_creator() {
    let (mut w, area) = world();
    let hero = w.hero();
    let owned = aoe(&mut w, area, hero);
    let module = w.module();
    for (caller, creator) in [(owned, hero), (area, area), (module, module)] {
        let e = effect(&mut w, caller, 1).remove(0);
        assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(creator)], "{caller}");
    }
}

/// The new effect is valid for a non-zero type alone (IsEffectValid 0x0065D290), and nothing else is set: no
/// duration type, ability or arguments.
#[test]
fn effect_0x0065c460_valid_for_a_non_zero_type_alone_nothing_else_set() {
    let (mut w, _) = world();
    let hero = w.hero();
    let zero = effect(&mut w, hero, 0).remove(0);
    assert_eq!(call(&mut w, hero, IS_EFFECT_VALID, &[zero]), [I(0)]);
    let typed = effect(&mut w, hero, 1013).remove(0);
    assert_eq!(
        call(&mut w, hero, IS_EFFECT_VALID, std::slice::from_ref(&typed)),
        [I(1)]
    );
    let e = effect_of(&typed);
    assert_eq!((e.duration_type, e.ability), (0, 0));
    assert!(
        e.script.ints().is_empty()
            && e.script.floats().is_empty()
            && e.script.objects().is_empty()
            && e.script.strings().is_empty()
    );
}
