//! Writes to the combat words and named records exposed by the object handler.

use bevy::ecs::component::Mutable;
use bevy::prelude::*;
use paragon_core::game::{combat::CreatureData, items::list_item_location::Holdings};
use paragon_core::world::{
    objects::{placeable::Placeable, sound::Sound, trigger::Trigger, waypoint::Waypoint},
    state::{
        activity::Activity,
        object::{Object, model_state::ModelState, place::Place},
        object_table::Objects,
        record,
        standing::Standing,
    },
};
use serde_json::{Map, Value};

pub(super) fn set_state(world: &mut World, id: u32, states: &Map<String, Value>) {
    let Some(entity) = world.resource::<Objects>().entity(id) else {
        return;
    };
    if world.get::<Object>(entity).is_none() {
        return;
    }
    for (path, value) in states {
        let Some(word) = value.as_i64() else { continue };
        let word = word as i32;
        if set_combat_word(world, entity, path, word)
            || set_record(world, entity, path, word, Standing::field, Standing::set_field)
            || set_record(world, entity, path, word, Object::field, Object::set_field)
            || set_kind_part(world, entity, path, word)
            || set_record(world, entity, path, word, placement_field, Place::set_field)
            || set_record(world, entity, path, word, ModelState::field, ModelState::set_field)
            || set_record(world, entity, path, word, Holdings::field, Holdings::set_field)
        {
            continue;
        }
        set_record(world, entity, path, word, Activity::field, Activity::set_field);
    }
}

fn set_combat_word(world: &mut World, entity: Entity, name: &str, word: i32) -> bool {
    let Some(mut combat) = world
        .get_mut::<CreatureData>(entity)
        .map(|c| c.map_unchanged(|c| &mut c.combat))
    else {
        return false;
    };
    let before = (combat.state(), combat.words());
    if !combat.bypass_change_detection().set_word(name, word) {
        return false;
    }
    if (combat.state(), combat.words()) != before {
        combat.set_changed();
    }
    true
}

fn placement_field(place: &Place, path: &str) -> Option<record::Value> {
    record::get(&place.placement, path.strip_prefix("placement.")?)
}

// The same path prefixes as World::set_kind_part_field, using tracked component access.
fn set_kind_part(world: &mut World, entity: Entity, path: &str, word: i32) -> bool {
    match path.split_once('.') {
        Some(("creature", path)) => set_record(world, entity, path, word, CreatureData::field, CreatureData::set_field),
        Some(("placeable", path)) => set_record(world, entity, path, word, Placeable::field, Placeable::set_field),
        Some(("trigger", path)) => set_record(world, entity, path, word, Trigger::field, Trigger::set_field),
        Some(("sound", path)) => set_record::<Sound>(world, entity, path, word, record::get, record::set),
        Some(("waypoint", path)) => set_record(world, entity, path, word, Waypoint::field, Waypoint::set_field),
        _ => false,
    }
}

fn set_record<T: Component<Mutability = Mutable>>(
    world: &mut World,
    entity: Entity,
    path: &str,
    word: i32,
    get: impl Fn(&T, &str) -> Option<record::Value>,
    set: impl FnOnce(&mut T, &str, record::Value) -> bool,
) -> bool {
    let Some(mut component) = world.get_mut::<T>(entity) else {
        return false;
    };
    let before = get(&component, path);
    if !set(component.bypass_change_detection(), path, record::Value::Int(word)) {
        return false;
    }
    if get(&component, path) != before {
        component.set_changed();
    }
    true
}
