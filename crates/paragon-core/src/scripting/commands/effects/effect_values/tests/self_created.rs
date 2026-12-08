use crate::game::effects::{EffectData, TYPE_DAMAGE, TYPE_IMPACT, TYPE_MODIFY_PROPERTY};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{aoe, one_effect};
use crate::scripting::commands::names::{
    EFFECT_DAMAGE, EFFECT_IMPACT, EFFECT_MODIFY_PROPERTY, EFFECT_MODIFY_PROPERTY_HOSTILE,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The four constructors.
const COMMANDS: [u16; 4] = [
    EFFECT_DAMAGE,
    EFFECT_IMPACT,
    EFFECT_MODIFY_PROPERTY,
    EFFECT_MODIFY_PROPERTY_HOSTILE,
];

/// The cells each constructor is called on: EffectDamage (fAmount, nType, nFlags, nImpact), EffectImpact
/// (fDamage, oWeapon, nImpactVfx, nAbility, nDamageType), EffectModifyProperty (nProperty, fChange, nProperty2,
/// fChange2, nProperty3, fChange3).
fn cells(command: u16) -> Vec<Value> {
    match command {
        EFFECT_DAMAGE => vec![F(12.5), I(3), I(4), I(5)],
        EFFECT_IMPACT => vec![F(7.5), O(OBJECT_INVALID), I(8), I(9), I(2)],
        _ => vec![I(5), F(1.5), I(6), F(2.5), I(7), F(3.5)],
    }
}

/// The effect `command` made for `caller`.
fn made(w: &mut World, caller: u32, command: u16) -> EffectData {
    one_effect(&call(w, caller, command, &cells(command)))
}

/// EffectDamage's CGameEffect(0x3F5) at 0x0066292D, EffectImpact's CGameEffect(0x400) at 0x00662AC5,
/// EffectModifyProperty's CGameEffect(0x3F4) at 0x00662CAD: an effect of the constructor's type, a new id each
/// call.
#[test]
fn each_constructor_pushes_a_new_effect_of_its_type() {
    let (mut w, _) = world();
    let hero = w.hero();
    for (command, kind) in [
        (EFFECT_DAMAGE, TYPE_DAMAGE),
        (EFFECT_IMPACT, TYPE_IMPACT),
        (EFFECT_MODIFY_PROPERTY, TYPE_MODIFY_PROPERTY),
    ] {
        let a = made(&mut w, hero, command);
        let b = made(&mut w, hero, command);
        assert_eq!((a.kind, b.kind), (kind, kind), "{command}");
        assert_ne!(a.id, 0, "{command}");
        assert_ne!(a.id, b.id, "{command}");
    }
}

/// A caller GetGameObject finds (EffectDamage 0x0066298E, EffectImpact 0x00662B35, EffectModifyProperty
/// 0x00662D3A): SetCreatorFromObjectId (0x006629A6, 0x00662B4E, 0x00662D53) stores the caller's id, an area's
/// and the module's too; an area of effect stands for its own creator (+0x4AC, 0x0079F43E). No object (`JNZ` at
/// 0x00662999, 0x00662B40, 0x00662D45): the constructor's -1.
#[test]
fn each_constructor_takes_its_caller_as_creator() {
    let (mut w, area) = world();
    let hero = w.hero();
    let module = w.module();
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let owned = aoe(&mut w, area, other);
    let rows = [
        (hero, hero),
        (other, other),
        (area, area),
        (module, module),
        (owned, other),
        (9999, OBJECT_INVALID),
        (OBJECT_INVALID, OBJECT_INVALID),
    ];
    for command in COMMANDS {
        for (caller, creator) in rows {
            assert_eq!(made(&mut w, caller, command).creator, creator, "{command} by {caller}");
        }
    }
}

/// EffectDamage's SetFloat(0) at 0x0066294B and SetInteger(0), (1), (2) at 0x00662958, 0x00662966, 0x00662974:
/// the amount in float 0 alone, the ints in the order popped.
#[test]
fn effectdamage_0x00662870_keeps_the_amount_in_float_0_and_the_ints_in_pop_order() {
    let (mut w, _) = world();
    let hero = w.hero();
    let e = made(&mut w, hero, EFFECT_DAMAGE);
    assert_eq!(e.script.floats(), [12.5]);
    assert_eq!(e.script.ints(), [3, 4, 5]);
    assert!(e.script.objects().is_empty() && e.script.strings().is_empty());
}

/// 0x006628BA: any of the four pops of the wrong type fails the command, no effect pushed.
#[test]
fn effectdamage_0x00662870_a_failed_pop_fails_the_command() {
    for args in [
        [I(1), I(3), I(4), I(5)],
        [F(1.0), F(3.0), I(4), I(5)],
        [F(1.0), I(3), O(4), I(5)],
        [F(1.0), I(3), I(4), F(5.0)],
    ] {
        let (mut w, _) = world();
        let hero = w.hero();
        let ran = crate::scripting::contract_tests::call(&mut w, hero, EFFECT_DAMAGE, &args);
        assert!(!ran.ok());
        assert!(!ran.stack.iter().any(|v| matches!(v, Value::Engine(_))));
    }
}

/// EffectImpact's SetFloat(0) at 0x00662AE4 and SetInteger(0), (1), (2) at 0x00662B00, 0x00662B0E, 0x00662B1C:
/// the damage in float 0 alone, the ints in the order popped.
#[test]
fn effectimpact_0x00662a00_keeps_the_damage_in_float_0_and_the_ints_in_pop_order() {
    let (mut w, _) = world();
    let hero = w.hero();
    let e = made(&mut w, hero, EFFECT_IMPACT);
    assert_eq!(e.script.floats(), [7.5]);
    assert_eq!(e.script.ints(), [8, 9, 2]);
    assert!(e.script.strings().is_empty());
}

/// SetObject(0) at 0x00662AF2: the weapon in object 0 as given, an object that exists or not.
#[test]
fn effectimpact_0x00662a00_keeps_the_weapon_unchecked_in_object_0() {
    let (mut w, area) = world();
    let hero = w.hero();
    let weapon = w.add(ObjectType::Item, "w", "w", area, Vec3::ZERO);
    for weapon in [weapon, 9999, OBJECT_INVALID] {
        let e = one_effect(&call(
            &mut w,
            hero,
            EFFECT_IMPACT,
            &[F(7.5), O(weapon), I(8), I(9), I(2)],
        ));
        assert_eq!(e.script.objects(), [weapon]);
    }
}

/// EffectModifyProperty run with the properties `properties`, the changes 1.5, 2.5 and 3.5.
fn modify(w: &mut World, command: u16, properties: [i32; 3]) -> EffectData {
    let [a, b, c] = properties;
    let hero = w.hero();
    one_effect(&call(w, hero, command, &[I(a), F(1.5), I(b), F(2.5), I(c), F(3.5)]))
}

/// The pairs a modify-property effect keeps: its ints and its floats.
fn pairs(e: &EffectData) -> (Vec<i32>, Vec<f32>) {
    (e.script.ints().to_vec(), e.script.floats().to_vec())
}

/// `CMP [ESP+0x38],0x34F` at 0x00662C72, CGameEffect(0x422) at 0x00662C93: the hostile command's is a
/// decrease-property effect, with the same pairs.
#[test]
fn effectmodifyproperty_0x00662bb0_the_hostile_command_makes_a_decrease_property_effect() {
    let (mut w, _) = world();
    let e = modify(&mut w, EFFECT_MODIFY_PROPERTY_HOSTILE, [5, 6, 7]);
    assert_eq!(e.kind, crate::game::effects::TYPE_DECREASE_PROPERTY);
    assert_eq!(pairs(&e), (vec![5, 6, 7], vec![1.5, 2.5, 3.5]));
}

/// Which pairs are kept: SetInteger(0) at 0x00662CC9 and SetFloat(0) at 0x00662CDA take the first pair whatever
/// its property, 0 or below too; `JLE` at 0x00662CE5 jumps a second property of 0 or below to 0x00662D25, past
/// the second pair's and the third pair's SetInteger and SetFloat; `JLE` at 0x00662D08, reached only past
/// 0x00662CE5, takes the third pair when its property is above 0 and the second was taken, so a positive third
/// after a second of 0 is dropped.
#[test]
fn effectmodifyproperty_0x00662bb0_takes_each_later_pair_only_while_its_property_is_above_0() {
    let (mut w, _) = world();
    let rows: [([i32; 3], &[i32], &[f32]); 8] = [
        ([5, 0, 0], &[5], &[1.5]),
        ([0, 0, 0], &[0], &[1.5]),
        ([-3, 0, 0], &[-3], &[1.5]),
        ([5, 6, 0], &[5, 6], &[1.5, 2.5]),
        ([5, -1, 0], &[5], &[1.5]),
        ([5, 6, 7], &[5, 6, 7], &[1.5, 2.5, 3.5]),
        ([5, 6, -7], &[5, 6], &[1.5, 2.5]),
        ([5, 0, 7], &[5], &[1.5]),
    ];
    for (properties, ints, floats) in rows {
        let e = modify(&mut w, EFFECT_MODIFY_PROPERTY, properties);
        assert_eq!(pairs(&e), (ints.to_vec(), floats.to_vec()), "{properties:?}");
    }
}
