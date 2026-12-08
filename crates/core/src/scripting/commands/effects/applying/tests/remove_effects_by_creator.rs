use crate::game::effects::{DURATION_TEMPORARY, EffectData};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{HELD_KIND, held, ids, put};
use crate::scripting::commands::names::REMOVE_EFFECTS_BY_CREATOR;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

fn by(id: i32, creator: u32) -> EffectData {
    held(id, HELD_KIND, 0, creator, DURATION_TEMPORARY)
}

/// A world with a creature in an area.
fn one() -> (World, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    (w, area, c)
}

/// RemoveEffectsByCreator(creator, ability) run by `creator`; nothing pushed.
fn remove(w: &mut World, creator: u32, ability: i32) {
    assert!(call(w, creator, REMOVE_EFFECTS_BY_CREATOR, &[O(creator), I(ability)]).is_empty());
}

/// Only the listed objects' holders (+0x70 at 0x006747AD) are called: the area's own effects by the creator
/// stay.
#[test]
fn remove_effects_by_creator_0x00674690_leaves_the_areas_own_effects() {
    let (mut w, area, c) = one();
    put(&mut w, area, vec![by(1, c)]);
    put(&mut w, c, vec![by(2, c)]);
    remove(&mut w, c, 0);
    assert_eq!((ids(&w, area), ids(&w, c)), (vec![1], vec![]));
}

/// `CreatorIs` (0x006517D0 at 0x00674778): another creator's effects, and those with none, stay.
#[test]
fn remove_effects_by_creator_0x00674690_removes_only_the_creators_effects() {
    let (mut w, area, c) = one();
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, d, vec![by(1, c), by(2, d), by(3, OBJECT_INVALID)]);
    remove(&mut w, c, 0);
    assert_eq!(ids(&w, d), [2, 3]);
}

/// EndEffect (0x007A0A90): a valid effect is ended and leaves its holder; one already invalid is passed over.
#[test]
fn remove_effects_by_creator_0x00674690_ends_valid_effects_and_passes_over_invalid_ones() {
    let (mut w, _, c) = one();
    let ended = EffectData {
        invalid: true,
        ..by(1, c)
    };
    put(&mut w, c, vec![ended, by(2, c)]);
    remove(&mut w, c, 0);
    assert!(ids(&w, c).is_empty());
}

/// `JZ` at 0x00674701: a creator `GetObjectById` does not answer (no object, an area, the module, the party)
/// removes nothing, and the command succeeds.
#[test]
fn remove_effects_by_creator_0x00674690_a_creator_not_a_game_object_removes_nothing() {
    let (mut w, area, c) = one();
    let module = w.module();
    let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    for creator in [9999, area, module, party] {
        put(&mut w, c, vec![by(1, creator)]);
        assert!(call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(creator), I(0)]).is_empty());
        assert_eq!(ids(&w, c), [1], "creator {creator}");
    }
}
