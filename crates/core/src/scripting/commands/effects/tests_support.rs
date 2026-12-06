//! Test helpers the effect command tests of several files share.

use crate::game::combat::aoe::AoeData;
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::{EFFECT, EffectData};
use crate::math::Vec3;
use crate::scripting::value::{Engine, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// Fixture: an effect type with no engine handler of its own.
pub(super) const KIND: i32 = 1000;

/// Fixture: the effect type a held effect has, one the removals and queries filter on (`EFFECT_TYPE_DAMAGE`).
pub(super) const HELD_KIND: i32 = crate::game::effects::TYPE_DAMAGE;

/// An effect of `kind` with nothing else set.
pub(super) fn of_kind(kind: i32) -> EffectData {
    EffectData {
        kind,
        ..EffectData::default()
    }
}

/// An effect of [`KIND`] whose script arguments are `lists`.
pub(super) fn with_lists(lists: Lists) -> EffectData {
    EffectData {
        script: DataArrays::from(lists),
        ..of_kind(KIND)
    }
}

/// An effect a holder keeps: its id, type, ability, creator and duration type.
pub(super) fn held(id: i32, kind: i32, ability: i32, creator: u32, duration_type: i32) -> EffectData {
    EffectData {
        id,
        kind,
        ability,
        creator,
        duration_type,
        ..EffectData::default()
    }
}

/// `effects` made `o`'s list.
pub(super) fn put(w: &mut World, o: u32, effects: Vec<EffectData>) {
    *w.effects_mut(o).unwrap() = effects.into();
}

/// The ids of `o`'s valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
pub(super) fn ids(w: &World, o: u32) -> Vec<i32> {
    w.effects(o)
        .unwrap()
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect()
}

/// The effect a script cell holds, none for the null effect; the test fails for a cell that is no effect.
pub(super) fn effect_or_null(v: &Value) -> Option<EffectData> {
    let Value::Engine(Engine { kind: EFFECT, data }) = v else {
        panic!("an effect wanted, {v:?} found")
    };
    match data.as_deref() {
        Some(EngineData::Effect(e)) => Some(e.clone()),
        None => None,
        Some(other) => panic!("not an effect: {other:?}"),
    }
}

/// The effect a script cell holds; the test fails for the null effect and a cell that is no effect.
pub(super) fn effect_of(v: &Value) -> EffectData {
    effect_or_null(v).unwrap_or_else(|| panic!("the null effect, not an effect: {v:?}"))
}

/// The one effect a command left on `stack`; the test fails for any other stack.
pub(super) fn one_effect(stack: &[Value]) -> EffectData {
    match stack {
        [v] => effect_of(v),
        other => panic!("one effect pushed, not {other:?}"),
    }
}

/// The ids of the effects in the one effect array (its type word [`super::applying::EFFECTS`]) left on `stack`.
pub(super) fn array_ids(stack: &[Value]) -> Vec<i32> {
    match stack {
        [Value::Array(kind, held)] => {
            assert_eq!(*kind, super::applying::EFFECTS);
            held.to_vec().iter().map(|v| effect_of(v).id).collect()
        }
        other => panic!("one effect array pushed, not {other:?}"),
    }
}

/// An area of effect in `area` whose own creator is `creator`.
pub(super) fn aoe(w: &mut World, area: u32, creator: u32) -> u32 {
    let a = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
    w.insert_part(
        a,
        AoeData {
            creator,
            ..AoeData::default()
        },
    );
    a
}
