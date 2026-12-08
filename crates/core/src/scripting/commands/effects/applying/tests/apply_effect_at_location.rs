use crate::game::commands::Location;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::game::effects::{DURATION_TEMPORARY, EffectData};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{KIND, of_kind};
use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_AT_LOCATION;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

fn effect() -> Value {
    effect_value(of_kind(KIND))
}

fn location(area: u32, position: Vec3, orientation: Vec3) -> Value {
    crate::game::commands::script_commands::location_value(Location {
        area,
        position,
        facing: 0.0,
        orientation: Some(orientation),
    })
}

/// Calls the command with `effect` at a location in `area`, TEMPORARY for 1.5 seconds, ability 7; the stack
/// after.
fn apply(w: &mut World, effect: Value, area: u32, creator: u32) -> Vec<Value> {
    let l = location(area, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
    let hero = w.hero();
    call(
        w,
        hero,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(DURATION_TEMPORARY), effect, l, F(1.5), O(creator), I(7)],
    )
}

/// Every effect of type KIND held by any object or area of the world.
fn held(w: &World) -> Vec<(u32, EffectData)> {
    w.ids()
        .into_iter()
        .flat_map(|id| {
            w.effects(id)
                .unwrap()
                .iter()
                .filter(|e| e.kind == KIND)
                .map(move |e| (id, e.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// 0x0065C858-0x0065C8DA: duration type, effect, location, duration, creator, ability popped in that order;
/// nothing pushed.
#[test]
fn applyeffectatlocation_0x0065c830_pops_its_six_arguments_in_order_and_pushes_nothing() {
    let (mut w, area) = world();
    assert!(apply(&mut w, effect(), area, area).is_empty());
    let on = held(&w);
    assert_eq!(on.len(), 1);
    let (holder, e) = &on[0];
    assert_eq!(*holder, area);
    assert_eq!(
        (e.duration_type, e.duration_ms, e.creator, e.ability),
        (DURATION_TEMPORARY, 1500, area, 7)
    );
}

/// TEST ECX,ECX / JZ at 0x0065C8EB: a null effect, nothing applied anywhere.
#[test]
fn applyeffectatlocation_0x0065c830_does_nothing_for_a_null_effect() {
    let (mut w, area) = world();
    assert!(apply(&mut w, null_effect(), area, area).is_empty());
    assert!(w.effects(area).unwrap().is_empty());
    assert!(held(&w).is_empty());
}

/// GetAreaById (0x005D5960) null, `JZ` at 0x0065C912: a location whose area id is a placeable's or no object's
/// drops the effect.
#[test]
fn applyeffectatlocation_0x0065c830_drops_the_effect_where_the_location_names_no_area() {
    let (mut w, area) = world();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    for not_area in [chest, 9999, OBJECT_INVALID] {
        apply(&mut w, effect(), not_area, OBJECT_INVALID);
    }
    assert!(held(&w).is_empty());
}

/// The creator the effect is held under, the location's area its holder: `CMP EAX,-1` at 0x0065C91C makes
/// OBJECT_INVALID the area's own id (0x0065C924); IsObjectInArea (0x0065C7D0) accepts the area itself and an
/// object whose area is the location's.
#[test]
fn applyeffectatlocation_0x0065c830_takes_the_area_or_an_object_in_it_as_creator() {
    // (the case, the creator given and the one stored, of the area and a creature in it)
    let cases: [(&str, fn(u32, u32) -> (u32, u32)); 3] = [
        ("none", |area, _| (OBJECT_INVALID, area)),
        ("the area", |area, _| (area, area)),
        ("an object in it", |_, caster| (caster, caster)),
    ];
    for (case, creators) in cases {
        let (mut w, area) = world();
        let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let (given, stored) = creators(area, caster);
        apply(&mut w, effect(), area, given);
        let on = held(&w);
        assert_eq!(on.len(), 1, "{case}");
        assert_eq!((on[0].0, on[0].1.creator), (area, stored), "{case}");
    }
}

/// `JZ` at 0x0065C93A: a creator in another area, another area, the module or no object drops the effect.
#[test]
fn applyeffectatlocation_0x0065c830_drops_the_effect_for_a_creator_not_in_the_area() {
    let (mut w, area) = world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let stranger = w.add(ObjectType::Creature, "s", "s", elsewhere, Vec3::ZERO);
    let module = w.module();
    for creator in [stranger, elsewhere, module, 9999] {
        apply(&mut w, effect(), area, creator);
    }
    assert!(held(&w).is_empty());
}

/// Prepare (0x0065C760, called at 0x0065C95E) gets the duration type, duration, creator and ability popped.
#[test]
fn applyeffectatlocation_0x0065c830_prepares_the_effect_with_the_arguments() {
    let (mut w, area) = world();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let l = location(area, Vec3::ZERO, Vec3::ZERO);
    let hero = w.hero();
    call(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(DURATION_TEMPORARY), effect(), l, F(2.25), O(caster), I(-3)],
    );
    let e = w.effects(area).unwrap().last().cloned().unwrap();
    assert_eq!(
        (e.duration_type, e.duration_ms, e.creator, e.ability),
        (DURATION_TEMPORARY, 2250, caster, -3)
    );
}

/// AddEffect on the area's holder (area+0xCC, 0x0065C9BF): listed on the area, not on the creator.
#[test]
fn applyeffectatlocation_0x0065c830_lists_the_effect_on_the_area_not_the_creator() {
    let (mut w, area) = world();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    apply(&mut w, effect(), area, caster);
    assert!(w.effects(caster).unwrap().iter().all(|e| e.kind != KIND));
    assert_eq!(w.effects(area).unwrap().iter().filter(|e| e.kind == KIND).count(), 1);
}
