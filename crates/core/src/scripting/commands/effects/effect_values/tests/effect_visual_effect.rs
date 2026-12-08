use crate::game::effects::EffectData;
use crate::game::effects::{DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, TYPE_VISUAL_EFFECT};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{KIND, aoe, of_kind};
use crate::scripting::commands::names::APPLY_EFFECT_VISUAL_EFFECT;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, set_health, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// ApplyEffectVisualEffect(creator, target, vfx, duration type, duration, ability) from the hero; the stack
/// after.
fn visual(
    w: &mut World,
    creator: u32,
    target: u32,
    vfx: i32,
    duration_type: i32,
    duration: f32,
    ability: i32,
) -> Vec<Value> {
    let hero = w.hero();
    call(
        w,
        hero,
        APPLY_EFFECT_VISUAL_EFFECT,
        &[O(creator), O(target), I(vfx), I(duration_type), F(duration), I(ability)],
    )
}

/// The type-4 effects listed on `o`.
fn visuals(w: &World, o: u32) -> Vec<EffectData> {
    w.effects(o)
        .map_or_default(|o| o.iter().filter(|e| e.kind == TYPE_VISUAL_EFFECT).cloned().collect())
}

/// 0x0065D32F-0x0065D3AB: creator, target, row, duration type, duration, ability popped in that order; nothing
/// pushed. 0x0065D441: the ability as given, a negative one too.
#[test]
fn effectvisualeffect_0x0065d300_pops_its_six_arguments_in_order_and_pushes_nothing() {
    let (mut w, area) = world();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    assert!(visual(&mut w, caster, target, 77, DURATION_PERMANENT, 2.5, 9).is_empty());
    let on = visuals(&w, target);
    assert_eq!(on.len(), 1);
    let e = &on[0];
    assert_eq!(
        (
            e.creator,
            e.script.ints().to_vec(),
            e.duration_type,
            e.duration_ms,
            e.ability
        ),
        (caster, vec![77], DURATION_PERMANENT, 2500, 9)
    );
    assert!(visuals(&w, caster).is_empty());
    visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, -5);
    let abilities: Vec<i32> = visuals(&w, target).iter().map(|e| e.ability).collect();
    assert_eq!(abilities, [9, -5]);
}

/// `MOVZX` at 0x0065D3ED, no Prepare: the duration type's low byte as it is, 7 kept and 0x105 stored as 5.
#[test]
fn effectvisualeffect_0x0065d300_stores_the_duration_types_low_byte_without_prepare() {
    for (given, stored) in [(7, 7), (0x105, DURATION_INNATE), (0x103, DURATION_PERMANENT)] {
        let (mut w, area) = world();
        let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        visual(&mut w, target, target, 1, given, 0.0, 0);
        let on = visuals(&w, target);
        assert_eq!(on.len(), 1, "type {given}");
        assert_eq!(on[0].duration_type, stored, "type {given}");
    }
}

/// 0x0065D403-0x0065D42B: seconds times 1000.0 (0x00AEBC00), truncated toward zero (`FISTP` under control word
/// 0xC00), for any duration type.
#[test]
fn effectvisualeffect_0x0065d300_stores_the_duration_in_whole_milliseconds_for_any_type() {
    for (given, stored) in [(1.5, 1500), (1.0009, 1000), (0.0004, 0), (-0.0025, -2)] {
        let (mut w, area) = world();
        let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        visual(&mut w, target, target, 1, DURATION_PERMANENT, given, 0);
        assert_eq!(visuals(&w, target)[0].duration_ms, stored, "{given} seconds");
    }
}

/// SetCreatorFromObjectId (0x0079F410 at 0x0065D438): an area of effect stands for its own creator; any other
/// id, one of no object too, is stored as given.
#[test]
fn effectvisualeffect_0x0065d300_puts_an_area_of_effects_creator_in_its_place() {
    let (mut w, area) = world();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    let owned = aoe(&mut w, area, caster);
    for (given, stored) in [(owned, caster), (caster, caster), (9999, 9999)] {
        visual(&mut w, given, target, 1, DURATION_PERMANENT, 0.0, 0);
        assert_eq!(visuals(&w, target).last().unwrap().creator, stored);
    }
}

/// GetObjectById (0x005D5BE0) then AddEffect (0x007A1A20 at 0x0065D45F), no type test: a placeable and an item
/// take it as a creature does.
#[test]
fn effectvisualeffect_0x0065d300_lists_it_on_any_object_whatever_its_kind() {
    let (mut w, area) = world();
    for kind in [ObjectType::Creature, ObjectType::Placeable, ObjectType::Item] {
        let target = w.add(kind, "o", "o", area, Vec3::ZERO);
        visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
        assert_eq!(visuals(&w, target).len(), 1, "{kind:?}");
    }
}

/// `JZ` at 0x0065D459, the free at 0x0065D481: an area, the module, the party or no object takes nothing.
#[test]
fn effectvisualeffect_0x0065d300_drops_it_for_an_area_the_module_the_party_or_no_object() {
    let (mut w, area) = world();
    let (module, party) = (w.module(), w.party());
    for target in [area, module, party, 9999] {
        visual(&mut w, area, target, 1, DURATION_PERMANENT, 0.0, 0);
    }
    for o in w.ids() {
        assert!(visuals(&w, o).is_empty(), "{o} holds one");
    }
}

/// CGameEffect(4) at 0x0065D3D2 comes before GetObjectById at 0x0065D452, and the constructor takes the game's
/// next effect id (0x00A65321-0x00A65334): a call dropped for its target still uses one up.
#[test]
fn effectvisualeffect_0x0065d300_takes_an_effect_id_for_a_target_that_is_no_object() {
    let (mut w, area) = world();
    let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
    let first = visuals(&w, target)[0].id;
    visual(&mut w, target, area, 1, DURATION_PERMANENT, 0.0, 0);
    visual(&mut w, target, 9999, 1, DURATION_PERMANENT, 0.0, 0);
    visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
    let ids: Vec<i32> = visuals(&w, target).iter().map(|e| e.id).collect();
    assert_eq!(ids, [first, first + 3]);
}

/// No death test in the command: an innate visual on a dead creature, or one holding a death effect, is listed
/// on it all the same (AddEffect lists whatever the type-4 handler 0x007A00A0 answers).
#[test]
fn effectvisualeffect_0x0065d300_lists_an_innate_visual_on_a_dying_creature() {
    let (mut w, area) = world();
    let dead = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
    set_health(&mut w, dead, 0.0);
    let dying = w.add(ObjectType::Creature, "y", "y", area, Vec3::ZERO);
    w.effects_mut(dying).unwrap().push(EffectData {
        duration_type: DURATION_DEATH,
        ..of_kind(KIND)
    });
    for target in [dead, dying] {
        visual(&mut w, target, target, 3006, DURATION_INNATE, 0.0, 0);
        let on = visuals(&w, target);
        assert_eq!(on.len(), 1);
        assert_eq!(
            (on[0].duration_type, on[0].script.ints().to_vec()),
            (DURATION_INNATE, vec![3006])
        );
    }
}
