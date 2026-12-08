use crate::game::effects::EffectData;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::scripting::commands::effects::tests_support::{KIND, effect_of, of_kind, with_lists};
use crate::scripting::commands::names::IS_EFFECT_VALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;
use crate::test_support::{call, world};
use crate::world::World;

fn ask(w: &mut World, v: Value) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, IS_EFFECT_VALID, &[v])
}

/// StackPopEngineStructure(3) at 0x0065D2A5, StackPushInteger at 0x0065D2D7: one effect in, one int out. `TEST
/// EAX,EAX / JZ` at 0x0065D2BA: the null effect answers 0; `CMP [EAX+0x24],0` at 0x0065D2C3: type 0 answers 0,
/// even not marked invalid; `CMP [EAX+0x48],1` at 0x0065D2C9: an effect marked invalid answers 0 whatever its
/// type; 0x0065D2BC: a non-zero type not marked invalid answers 1, a negative type too.
#[test]
fn geteffectvalid_0x0065d290_answers_1_for_a_typed_effect_not_marked_invalid_else_0() {
    let (mut w, _) = world();
    let rows = [
        ("the null effect", null_effect(), 0),
        ("type 0", effect_value(EffectData::default()), 0),
        (
            "marked invalid",
            effect_value(EffectData {
                invalid: true,
                ..of_kind(KIND)
            }),
            0,
        ),
        ("type 1", effect_value(of_kind(1)), 1),
        ("type 1000", effect_value(of_kind(KIND)), 1),
        ("type -1", effect_value(of_kind(-1)), 1),
    ];
    for (case, v, valid) in rows {
        assert_eq!(ask(&mut w, v), [I(valid)], "{case}");
    }
}

/// The popped copy is only read (and freed at 0x0065D2F6): the kept effect is unchanged and asks again the
/// same.
#[test]
fn geteffectvalid_0x0065d290_changes_nothing_and_answers_the_same_again() {
    let (mut w, _) = world();
    let e = EffectData {
        ability: 5,
        ..with_lists(crate::game::data_arrays::Lists {
            ints: vec![3],
            ..crate::game::data_arrays::Lists::default()
        })
    };
    let v = effect_value(e.clone());
    assert_eq!(ask(&mut w, v.clone()), [I(1)]);
    assert_eq!(ask(&mut w, v.clone()), [I(1)]);
    assert_eq!(effect_of(&v), e);
}
