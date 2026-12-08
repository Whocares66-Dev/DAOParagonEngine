use crate::game::effects::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_TEMPORARY, EffectData};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{HELD_KIND, array_ids, held, put};
use crate::scripting::commands::names::GET_EFFECTS_BY_CREATOR;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

fn by(id: i32, creator: u32) -> EffectData {
    held(id, HELD_KIND, 0, creator, DURATION_TEMPORARY)
}

/// GetEffectsByCreator(creator, ability, type): the ids given back, in order.
fn get(w: &mut World, creator: u32, ability: i32, kind: i32) -> Vec<i32> {
    let caller = w.module();
    array_ids(&call(
        w,
        caller,
        GET_EFFECTS_BY_CREATOR,
        &[O(creator), I(ability), I(kind)],
    ))
}

/// Pops at 0x00674014, 0x00674032, 0x00674051: the creator, then the ability, then the type; one array pushed.
#[test]
fn get_effects_by_creator_0x00673fb0_pops_creator_then_ability_then_type() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let a = EffectData { ability: 5, ..by(1, c) };
    let b = EffectData { kind: 1014, ..by(2, c) };
    put(&mut w, c, vec![a, b]);
    assert_eq!(get(&mut w, c, 5, 0), [1]);
    assert_eq!(get(&mut w, c, 0, 1014), [2]);
}

/// Slot +0x8 at 0x00674073: an area as creator searches itself, its objects and its own effects.
#[test]
fn get_effects_by_creator_0x00673fb0_an_area_creator_searches_itself() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, c, vec![by(1, area)]);
    put(&mut w, area, vec![by(2, area)]);
    assert_eq!(get(&mut w, area, 0, 0), [1, 2]);
}

/// +0x254 through `GetAreaById` (0x0067409E): an object searches its own area alone, its list (+0x690) and its
/// own holder (+0xCC); another area's objects and that area's own effects are left out.
#[test]
fn get_effects_by_creator_0x00673fb0_an_object_searches_its_own_area_alone() {
    let (mut w, area) = world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let near = creature(&mut w, area, 0, Vec3::ZERO);
    let far = creature(&mut w, elsewhere, 0, Vec3::ZERO);
    put(&mut w, near, vec![by(1, c)]);
    put(&mut w, far, vec![by(2, c)]);
    put(&mut w, elsewhere, vec![by(3, c)]);
    assert_eq!(get(&mut w, c, 0, 0), [1]);
}

/// `JZ` at 0x0067408B and 0x006740A7: the module, or an object whose area id is no area, finds no area and
/// gives an empty array, though effects by it are held in the world.
#[test]
fn get_effects_by_creator_0x00673fb0_no_area_gives_an_empty_array() {
    let (mut w, area) = world();
    let module = w.module();
    let held = creature(&mut w, area, 0, Vec3::ZERO);
    let lost = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::ZERO);
    w.put_in_area(lost, OBJECT_INVALID);
    w.put_in_area(other, OBJECT_INVALID);
    put(&mut w, held, vec![by(1, module), by(2, lost)]);
    put(&mut w, other, vec![by(3, lost)]);
    put(&mut w, area, vec![by(4, module)]);
    assert!(get(&mut w, module, 0, 0).is_empty());
    assert!(get(&mut w, lost, 0, 0).is_empty());
}

/// The walk of +0x690 (0x006740AD): the area's list, by x, each holder's effects in its own order; the one at
/// the lower x first though it joined later.
#[test]
fn get_effects_by_creator_0x00673fb0_walks_the_area_list_in_x_order() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(9.0, 0.0, 0.0));
    let right = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    let left = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    put(&mut w, right, vec![by(1, c), by(2, c)]);
    put(&mut w, left, vec![by(4, c), by(3, c)]);
    put(&mut w, c, vec![by(5, c)]);
    assert_eq!(get(&mut w, c, 0, 0), [4, 3, 1, 2, 5]);
}

/// The area's own holder (+0xCC, 0x00674135) after every object's, whatever the objects' x.
#[test]
fn get_effects_by_creator_0x00673fb0_takes_the_areas_own_effects_last() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(-50.0, 0.0, 0.0));
    put(&mut w, area, vec![by(1, c)]);
    put(&mut w, c, vec![by(2, c)]);
    assert_eq!(get(&mut w, c, 0, 0), [2, 1]);
}

/// The creator passed at 0x00674109: another creator's effects, and those with no creator, are not taken.
#[test]
fn get_effects_by_creator_0x00673fb0_takes_only_the_creators_effects() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, d, vec![by(1, c), by(2, d), by(3, OBJECT_INVALID)]);
    assert_eq!(get(&mut w, c, 0, 0), [1]);
}

/// 0x00A649B9: type 0 is any, another exactly.
#[test]
fn get_effects_by_creator_0x00673fb0_type_zero_is_any_else_exact() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, c, vec![by(1, c), EffectData { kind: 1014, ..by(2, c) }]);
    assert_eq!(get(&mut w, c, 0, 0), [1, 2]);
    assert_eq!(get(&mut w, c, 0, 1013), [1]);
}

/// PUSH -1 and PUSH 0 (0x00674100, 0x0067412D): no id or duration filter, so the protected durations come too.
#[test]
fn get_effects_by_creator_0x00673fb0_any_id_and_duration_type() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let protected = [(2, DURATION_EQUIPPED), (3, DURATION_INNATE), (4, DURATION_DEATH)];
    let mut effects = vec![by(-1, c)];
    effects.extend(protected.map(|(id, duration_type)| EffectData {
        duration_type,
        ..by(id, c)
    }));
    put(&mut w, c, effects);
    assert_eq!(get(&mut w, c, 0, 0), [-1, 2, 3, 4]);
}
