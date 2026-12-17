//! Read and edit the components of one script object.

use super::object_state::set_state;
use super::{object_component, object_component_mut};
use crate::remote::{float3, object_of, param, param_i64, param_str, param_u64};
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::game::{
    abilities::held::Abilities,
    combat::CreatureData,
    commands::queue::Orders,
    items::{ItemData, list_item_location::Holdings},
};
use paragon_core::gui::Interface;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::{
    ActiveHero,
    properties::set::CreatureProperties,
    state::{
        activity::Activity,
        death_effect::Deaths,
        effects_holder::Effects,
        movement_controller::Placed,
        object::{Object, model_state::ModelState, place::Place},
        object_table::Objects,
        record,
        script_variables::ScriptState,
    },
};
use serde_json::{Value, json};

/// An object in full: its tag, template, place, script, state, locals, properties, abilities and
/// effects, and the area transition asked for if any. By `tag`, `id`, or the hero with neither.
/// With `script`, its event script is set first (for trying a creature with another script), and
/// with `appearance` its appearance, with `at` its place.
pub(in crate::remote) fn object(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (param_str(params.as_ref(), "tag"), param_u64(params.as_ref(), "id")) {
        (Some(tag), _) => object_of(world, tag)?,
        (None, Some(id)) => id as u32,
        (None, None) => world.resource::<ActiveHero>().0,
    };
    if let Some(script) = param_str(params.as_ref(), "script")
        && let Some(mut o) = object_component_mut::<ScriptState>(world, id)
        && o.script != script
    {
        script.clone_into(&mut o.script);
        o.script_set = true;
    }
    // With `state` ({name: int}), those of its state are set first (combat_state, for trying a
    // creature's stance); only the combat record's words and the records' paths.
    if let Some(Value::Object(states)) = param(params.as_ref(), "state") {
        set_state(world, id, states);
    }
    // With `at` ([x, y, z], the game's), it is put there at once (for trying places, as the room visibility's).
    if let Some(at) = float3(param(params.as_ref(), "at"))
        && let Some(mut place) = object_component_mut::<Place>(world, id)
    {
        if place.position.to_array().map(f32::to_bits) != at.map(f32::to_bits) {
            place.position = paragon_core::math::Vec3::from_array(at);
        }
        world.write_message(Placed { object: id });
    }
    // With `appearance`, its apr_base row is set first, as SetAppearanceType does (a shape taken).
    if let Some(appearance) = param_i64(params.as_ref(), "appearance")
        && let Some(model) = object_component_mut::<ModelState>(world, id)
    {
        model.map_unchanged(|m| &mut m.appearance).set_if_neq(appearance as i32);
    }
    Ok(object_json(world, id))
}

/// A record's value as the remote prints it: a held record as an object of its fields by name, an unset value as null.
fn record_json(v: record::Value) -> Value {
    use record::Value as V;
    match v {
        V::Flag(b) => json!(b),
        V::Int(i) => json!(i),
        V::Object(o) => json!(o),
        V::MaybeInt(i) => json!(i),
        V::MaybeFlag(b) => json!(b),
        V::Text(t) => Value::String(t),
        V::Tlk(t) => json!({ "strref": t.strref, "text": t.text }),
        V::Float(f) => json!(f),
        V::Floats(f) => json!(f),
        V::Record(fields) => records_json(fields),
    }
}

fn records_json(records: impl IntoIterator<Item = (&'static str, record::Value)>) -> Value {
    Value::Object(
        records
            .into_iter()
            .map(|(name, value)| (name.to_owned(), record_json(value)))
            .collect(),
    )
}

pub(in crate::remote) fn object_json(world: &World, id: u32) -> Value {
    use paragon_core::world::properties::PropertyValue;

    let script = paragon_core::world::World::from_ecs(world);
    let Some(entity) = world.resource::<Objects>().entity(id) else {
        return Value::Null;
    };
    let Ok(object) = world.get_entity(entity) else {
        return Value::Null;
    };
    let (Some(o), Some(effects), Some(place), Some(state), Some(model), Some(known), Some(own), Some(held)) = (
        object.get::<Object>(),
        object.get::<Effects>(),
        object.get::<Place>(),
        object.get::<ScriptState>(),
        object.get::<ModelState>(),
        object.get::<Abilities>(),
        object.get::<CreatureProperties>(),
        object.get::<Holdings>(),
    ) else {
        return Value::Null;
    };
    let tables = super::area::tables(world);
    let item_view = |&id: &u32| {
        let mut entry = json!({"id":id,"template":object_component::<Object>(world,id).map(|o|&o.resref)});
        if let (Some(data), Some(item)) = (&tables, script.item(id)) {
            entry["slots"] = json!(paragon_core::tables::bitm_base::equippable_slots(data, item.base_item));
            entry["base"] = json!(item.base_item);
            entry["stack"] = json!(item.stack);
            entry["value"] = json!(item.value);
            entry["damaged"] = json!(item.damaged);
            entry["fixed"] = json!(item.irremovable || item.plot);
        }
        entry
    };
    let pack_owner = script.pack_of(o.id);
    let backpack = if pack_owner == o.id {
        Some(held)
    } else {
        object_component::<Holdings>(world, pack_owner)
    };
    let listed = &effects.0;
    let activity = object.get::<Activity>();
    let orders = object.get::<Orders>();
    // Each property the creature holds its own copy of: [id, value kind, value] for its base, current and modifier.
    let values = [
        (2, PropertyValue::Base),
        (3, PropertyValue::Current),
        (4, PropertyValue::Modifier),
    ];
    let properties: Vec<_> = own
        .written_ids()
        .into_iter()
        .flat_map(|p| values.map(|(k, value)| (p, k, script.property(id, p, value))))
        .collect();
    let mut abilities: Vec<_> = known.iter().copied().collect();
    abilities.sort_unstable();
    // A creature's own fields; an object of another class has none, and answers null for each.
    let creature = object.get::<CreatureData>();
    // Its records (its standing's and its own), those of where it is, its model's, its activity's and its holdings',
    // each by its name, as their declarations give them.
    let records = records_json(
        script
            .object_records(id)
            .unwrap_or_default()
            .into_iter()
            .chain(place.records())
            .chain(model.records())
            .chain(activity.into_iter().flat_map(Activity::records))
            .chain(held.records()),
    );
    json!({
        "id": id,
        "tag": o.tag,
        "template": o.resref,
        "area": place.area,
        "position": place.position.to_array(),
        "appearance": model.appearance,
        "active": activity.is_some_and(|a| a.active),
        "script": state.script,
        // A creature's combat record's words (the object's other fields are its records, below).
        "state": creature
            .map(|c| c.combat.words())
            .into_iter()
            .flatten()
            .collect::<std::collections::BTreeMap<_, _>>(),
        // Its records, each by its name, as their declarations give them.
        "records": records,
        "ints": state.locals.ints.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "strings": state.locals.strings.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "resources": state.locals.resources.iter().collect::<std::collections::BTreeMap<_, _>>(),
        "properties": properties,
        "abilities": abilities,
        // sf-objects: its perception list and modal abilities on (paragon-core's combat.rs).
        "perceived": creature.map(|c| c.perception.perceived().collect::<Vec<_>>()),
        // Its threat table, [enemy, value] in the order the AI reads it (GetThreatEnemy, GetThreatValueByObjectID).
        "threat": creature.map(|c| c.combat.threat().entries().iter().map(|e| (e.enemy(), e.hatred())).collect::<Vec<_>>()),
        "modal": creature.map(|c| &c.modal),
        // The command queue (kind, id) behind the current one, and whether the current one is finished.
        "queue": orders.map(|q| q.commands.iter().map(|c| (c.kind, c.id)).collect::<Vec<_>>()),
        "finished": orders.is_some_and(|q| q.current.is_some() && q.sub_actions.is_empty()),
        "effects": listed.with_invalid().len(),
        // Each effect's type and source ability, for looking at what the AI's conditions see.
        "effect_kinds": listed.valid().map(|e| (e.kind, e.ability)).collect::<Vec<_>>(),
        // Ability cooldowns running: [ability, item tag, seconds left].
        "cooldowns": known
            .cooldowns()
            .entries()
            .iter()
            .filter(|c| c.left() > 0.0)
            .map(|c| (c.ability(), c.tag(), c.left()))
            .collect::<Vec<_>>(),
        // The properties as GetCreatureProperty answers them: id -> [total, current] (current -1 where it has none).
        "totals": (1..=60)
            .map(|p| (
                p.to_string(),
                json!([script.property(id, p, paragon_core::world::properties::PropertyValue::Total), script.property(id, p, paragon_core::world::properties::PropertyValue::Current)]),
            ))
            .collect::<serde_json::Map<_, _>>(),
        // The same with each effect's duration type, length and seconds left (none while it has no end), for
        // comparing an effect's time with the game's (Eluvian's `creature` effects).
        "effect_list": listed
            .valid()
            .map(|e| json!({
                "kind": e.kind,
                "ability": e.ability,
                "creator": e.creator,
                "durationType": e.duration_type,
                "duration": f64::from(e.duration_ms) / 1000.0,
                "remaining": e.remaining_ms().map(|ms| f64::from(ms) / 1000.0),
                // The visual effects row it shows while held (its EFFECT_INTEGER_VFX, 0x0079FC10), if any.
                "vfx": e.shown_row(),
            }))
            .collect::<Vec<_>>(),
        // Items (paragon-core's items.rs): equipped by slot, the backpack, each by id and
        // template; an item's own holder and stack.
        "equipped": held
            .equipped
            .iter()
            .map(|(slot, i)| (slot.to_string(), item_view(i)))
            .collect::<serde_json::Map<_, _>>(),
        "weaponSets": held.weapon_sets.iter().map(|((set, slot), i)| (set, slot, i)).collect::<Vec<_>>(),
        // A member of the party pool's backpack is the party's (`World::pack_of`), its purse too.
        "inventory": backpack
            .into_iter()
            .flat_map(|pack| &pack.inventory)
            .map(item_view)
            .collect::<Vec<_>>(),
        "money": backpack.map_or(0, |pack| pack.purse.money),
        // The corpse decay (paragon-core's decay.rs): ms since death, whether the step ran, the fade alpha.
        "decay": json!({ "deadMs": creature.map(|c| c.decay.dead_ms), "stepped": creature.map(|c| c.decay.stepped), "fade": creature.and_then(|c| c.decay.fade), "destroyAt": paragon_core::world::destroy::due_at(script, o.id), "totalMs": world.resource::<Deaths>().decay.total_ms, "limit": paragon_core::game::combat::decay::get_corpse_limit(world.resource::<Interface>().graphics_detail_level) }),
        "maxInventory": backpack.map_or(paragon_core::game::items::loot::BACKPACK_MAX as i32, |pack| pack.purse.max_slots),
        "sharedInventory": pack_owner != o.id,
        "item": object.get::<ItemData>().map(|i| json!({ "owner": i.owner, "baseItem": i.base_item, "material": i.material, "stack": i.stack })),
        // A placeable's state machine (paragon-core's world/objects/placeable.rs): its state, the action a use is
        // carrying out, whether a transition plays, the trap's detected word.
        "placeable": object.get::<Placeable>().map(|p| json!({
            "state": p.state(),
            "actionInUse": p.action_in_use(),
            "transitionPlaying": p.transition_playing(),
            "trapDetected": p.trap_detected(),
        })),
        "areaTransition": script.area_transition_asked().map(|a| (&a.area, &a.waypoint)),
    })
}
