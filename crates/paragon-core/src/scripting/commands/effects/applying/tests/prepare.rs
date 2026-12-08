use crate::game::commands::Location;
use crate::game::effects::script_commands::effect_value;
use crate::game::effects::{DURATION_TEMPORARY, EffectData};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{KIND, aoe, of_kind};
use crate::scripting::commands::names::{
    ENGINE_APPLY_EFFECT_AT_LOCATION, ENGINE_APPLY_EFFECT_ON_OBJECT, ENGINE_APPLY_EFFECT_ON_PARTY,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The effect `Engine_ApplyEffectAtLocation` puts on `area` from `e`, prepared with the rest.
fn at_location(
    w: &mut World,
    area: u32,
    e: EffectData,
    duration_type: i32,
    duration: f32,
    creator: u32,
    ability: i32,
) -> EffectData {
    let l = crate::game::commands::script_commands::location_value(Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    });
    let hero = w.hero();
    call(
        w,
        hero,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[
            I(duration_type),
            effect_value(e),
            l,
            F(duration),
            O(creator),
            I(ability),
        ],
    );
    w.effects(area).unwrap().last().cloned().unwrap()
}

/// 0x0065C78F-0x0065C7AA: a TEMPORARY effect's duration is its seconds times 1000.0 (0x00AEBC00) truncated
/// toward zero to whole milliseconds; a negative one is kept.
#[test]
fn prepare_0x0065c760_stores_a_temporary_duration_in_whole_milliseconds() {
    for (given, stored) in [(1.5, 1500), (1.0009, 1000), (0.0004, 0), (-0.0025, -2)] {
        let (mut w, area) = world();
        let e = at_location(&mut w, area, of_kind(KIND), DURATION_TEMPORARY, given, area, 0);
        assert_eq!(e.duration_ms, stored, "{given} seconds");
    }
}

/// 0x0065C78D: for a type other than TEMPORARY the duration given is not stored; the effect's own stays.
#[test]
fn prepare_0x0065c760_leaves_the_duration_of_any_other_type() {
    for t in [1, 3, 4, 6, 9] {
        let (mut w, area) = world();
        let e = EffectData {
            duration_ms: 7000,
            ..of_kind(KIND)
        };
        let e = at_location(&mut w, area, e, t, 2.0, area, 0);
        assert_eq!(e.duration_ms, 7000, "type {t}");
    }
}

/// 0x0065C7B4: the creator goes through SetCreatorFromObjectId (0x0079F410): an area of effect stands for its
/// own creator, anything else is stored as given.
#[test]
fn prepare_0x0065c760_puts_an_area_of_effects_creator_in_its_place() {
    let (mut w, area) = world();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let a = aoe(&mut w, area, caster);
    for (given, stored) in [(a, caster), (caster, caster), (area, area)] {
        assert_eq!(
            at_location(&mut w, area, of_kind(KIND), 3, 0.0, given, 0).creator,
            stored
        );
    }
}

/// 0x0065C7C0: the ability is stored as given.
#[test]
fn prepare_0x0065c760_stores_the_ability_as_given() {
    let (mut w, area) = world();
    for ability in [77, -5] {
        assert_eq!(
            at_location(&mut w, area, of_kind(KIND), 3, 0.0, area, ability).ability,
            ability
        );
    }
}

/// `Engine_ApplyEffectOnParty` (0x00672200) passes its creator to Prepare as given (0x00672312), so an area of
/// effect is replaced by its own creator there too; the creator it leaves out is still compared as given
/// (0x0067238C).
#[test]
fn prepare_0x0065c760_on_the_party_puts_an_area_of_effects_creator_in_its_place() {
    let (mut w, area) = world();
    let hero = w.hero();
    let a = aoe(&mut w, area, hero);
    call(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(3), effect_value(of_kind(KIND)), F(0.0), O(a), I(0), I(1)],
    );
    let on = w.effects(hero).unwrap();
    let e = on
        .iter()
        .find(|e| e.kind == KIND)
        .expect("the hero is not the creator given, so is not left out");
    assert_eq!(e.creator, hero);
}

/// `Engine_ApplyEffectOnObject` (0x0065CA20) leaves the creator to Prepare, whose SetCreatorFromObjectId
/// (0x0079F410) reads +0x4AC once: an area of effect made by another area of effect stands for that one, not
/// for its creator in turn; an id of no object (GetObjectById null, `JZ` at 0x0079F426) is stored as given.
#[test]
fn prepare_0x0065c760_on_an_object_replaces_an_area_of_effect_once_and_keeps_an_unknown_id() {
    let (mut w, area) = world();
    let hero = w.hero();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let inner = aoe(&mut w, area, caster);
    let outer = aoe(&mut w, area, inner);
    let unknown = 0x7654_3210;
    assert!(w.get(unknown).is_none());
    for (given, stored) in [(outer, inner), (unknown, unknown), (OBJECT_INVALID, OBJECT_INVALID)] {
        call(
            &mut w,
            hero,
            ENGINE_APPLY_EFFECT_ON_OBJECT,
            &[I(3), effect_value(of_kind(KIND)), O(caster), F(0.0), O(given), I(0)],
        );
        let e = w.effects(caster).unwrap().last().cloned().unwrap();
        assert_eq!((e.kind, e.creator), (KIND, stored));
    }
}
