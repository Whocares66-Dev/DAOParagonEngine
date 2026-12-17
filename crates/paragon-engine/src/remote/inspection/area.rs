//! Inspect rules objects, including those without a drawing or outside the visible rooms.

use crate::remote::{bad, float3, param, param_f64};
use crate::scripting::install_data::{InstallData, as_data};
use crate::world::level::Install;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::game::{
    combat,
    effects::shimmer,
    items::loot::lootable_body_bag,
    party::{PartyData, selection::controlled},
};
use paragon_core::math::{Vec2 as Point, Vec3 as Position};
use paragon_core::world::{
    World as Rules,
    game::{Data, NoTables},
    objects::placeable,
    properties::{PropertyValue, can_level_up},
    state::{
        activity::Activity,
        object::{Object, ObjectType, place::Place},
        object_table::Objects,
        script_variables::ScriptState,
    },
};
use serde_json::{Value, json};

pub(super) fn tables(world: &World) -> Option<InstallData<'_>> {
    InstallData::of(world.get_resource::<Install>().map(|i| i.0.as_ref()))
}

pub(super) fn name(w: &Rules, o: &Object) -> String {
    o.name
        .text
        .clone()
        .or_else(|| {
            let id = u32::try_from(o.name.strref?).ok()?;
            w.ecs().get_resource::<crate::remote::Talks>()?.string(id)
        })
        .unwrap_or_else(|| o.tag.clone())
}

pub(super) fn objects(world: &World, area: u32) -> impl Iterator<Item = (&Object, &Place, Entity)> {
    world.resource::<Objects>().iter().filter_map(move |(_, entity)| {
        let place = world.get::<Place>(entity)?;
        if place.area != area {
            return None;
        }
        Some((world.get::<Object>(entity)?, place, entity))
    })
}

pub(super) struct Loot {
    pub bag: Option<u32>,
    pub items: bool,
    pub sparkle: bool,
}

pub(super) fn corpse(w: &Rules, data: &dyn Data, o: &Object) -> Loot {
    let bag = lootable_body_bag(w, data, o.id);
    Loot {
        bag,
        items: bag.is_some() || combat::has_loot(w, o),
        sparkle: shimmer::has_marker(w, o.id),
    }
}

fn centroid(points: &[Point], z: f32) -> Option<[f32; 3]> {
    let first = *points.first()?;
    // Shift to the first vertex to retain precision for small, distant polygons.
    let mut weight = 0.;
    let mut sum = Point::ZERO;
    for pair in points.windows(2) {
        let a = pair[0] - first;
        let b = pair[1] - first;
        let cross = a.x * b.y - b.x * a.y;
        sum += (a + b) * cross;
        weight += cross;
    }
    let p = if weight.abs() > f32::EPSILON {
        first + sum * (3. * weight).recip()
    } else {
        points.iter().copied().fold(Point::ZERO, |a, b| a + b) * (points.len() as f32).recip()
    };
    Some([p.x, p.y, z])
}

// Scripted transitions can compute a destination at run time. Only report explicit locals.
fn destination(state: &ScriptState) -> Option<Value> {
    let vars = &state.locals;
    let find = |name: &str| {
        vars.strings
            .get(name)
            .or_else(|| vars.resources.get(name))
            .filter(|s| !s.is_empty())
    };
    let area = find("TRIGGER_AT_DEST_AREA_TAG");
    let waypoint = find("TRIGGER_AT_DEST_TAG");
    (area.is_some() || waypoint.is_some()).then(|| json!({"area":area,"waypoint":waypoint}))
}

const KINDS: [&str; 5] = ["creatures", "placeables", "triggers", "waypoints", "stores"];

// State numbers are controller-specific. Use the same primary action as a click.
pub(in crate::remote) fn locked(w: &Rules, data: &dyn Data, id: u32) -> bool {
    const UNLOCK: i32 = 3;
    placeable::placeable_action(w, data, id, 0) == UNLOCK
}

pub(in crate::remote) fn area_objects(In(params): In<Option<Value>>, world: &World) -> BrpResult {
    let params = params.as_ref();
    let kind = match param(params, "kind") {
        Some(k) => k.as_str().ok_or_else(|| bad("kind wants a string"))?,
        None => "all",
    };
    if kind != "all" && !KINDS.contains(&kind) {
        return Err(bad("unknown area object kind"));
    }
    let w = Rules::from_ecs(world);
    let hero = w.hero();
    let here = w.place(hero).ok_or_else(|| bad("hero has no position"))?;
    let center = match param(params, "near") {
        Some(v)
            if v.as_array()
                .is_some_and(|a| a.len() == 3 && a.iter().all(Value::is_number)) =>
        {
            Position::from_array(float3(Some(v)).ok_or_else(|| bad("invalid near"))?)
        }
        Some(_) => return Err(bad("near wants [x,y,z]")),
        None => here.position,
    };
    let radius = param_f64(params, "radius").map(|n| n as f32);
    if param(params, "radius").is_some()
        && !radius.is_some_and(|r| r.is_finite() && r >= 0. && center.to_array().into_iter().all(f32::is_finite))
    {
        return Err(bad("radius wants a finite nonnegative number and center"));
    }
    let tables = tables(world);
    let data = as_data(tables.as_ref()).unwrap_or(&NoTables);
    let party = world.resource::<PartyData>();
    let mut out = json!({"area": w.get(here.area).map(|o| &o.tag), "hero": null});
    for k in KINDS {
        if kind == "all" || kind == k {
            out[k] = json!([]);
        }
    }
    for (o, place, _) in objects(world, here.area) {
        let key = match o.kind {
            ObjectType::Creature => KINDS[0],
            ObjectType::Placeable => KINDS[1],
            ObjectType::Trigger => KINDS[2],
            ObjectType::Waypoint => KINDS[3],
            ObjectType::Store => KINDS[4],
            _ => continue,
        };
        let id = o.id;
        let position = place.position;
        let selected = (kind == "all" || kind == key) && radius.is_none_or(|r| position.distance(center) <= r);
        if !selected && id != hero {
            continue;
        }
        let mut row = json!({"id":id,"tag":o.tag,"position":position.to_array(),"template":o.resref,
            "active":w.activity(id).is_some_and(Activity::is_active)});
        let script = w.script_state(id);
        row["script"] = json!(script.map(|s| &s.script));
        row["conversation"] = json!(o.dialog.is_set().then_some(&o.dialog.conversation));
        let count = || w.holdings(id).map_or(0, |h| h.inventory.len());
        match o.kind {
            ObjectType::Creature => {
                let dead = w.is_dead(id);
                let loot = dead.then(|| corpse(w, data, o));
                let q = w.orders(id);
                let c = w.creature(id);
                row["name"] = json!(name(w, o));
                row["hp"] = json!(w.property(id, 7, PropertyValue::Current));
                row["max_hp"] = json!(w.property(id, 7, PropertyValue::Total));
                row["in_combat"] = json!(c.is_some_and(|c| c.combat.state().is_in_combat()));
                if id == hero {
                    row["level"] = json!(w.property(id, 15, PropertyValue::Total));
                    row["xp"] = json!(w.property(id, 19, PropertyValue::Total));
                    row["can_level_up"] = json!(can_level_up(w, data, id));
                    out["hero"] = row.clone();
                }
                row["immortal"] = json!(w.standing(id).is_some_and(|s| s.protection.immortal != 0));
                row["dead"] = json!(dead);
                row["alive"] = json!(!dead);
                row["hostile_to_hero"] = json!(paragon_core::gui::explore_actions::is_hostile(w, id));
                row["body_bag"] = json!(c.and_then(|c| c.corpse.body_bag));
                row["lootable"] = json!(loot.as_ref().is_some_and(|l| l.bag.is_some()));
                row["has_items"] = json!(loot.as_ref().is_some_and(|l| l.items));
                row["sparkle"] = json!(loot.is_some_and(|l| l.sparkle));
                row["current_command"] = json!(q.and_then(|q| q.current.as_ref()).map(|c| c.kind));
                row["queued_commands"] = json!(q.map_or(0, |q| q.commands.len()));
                row["is_party_member"] = json!(party.membership.active().contains(&id));
                row["is_controlled"] = json!(controlled(party) == id);
            }
            ObjectType::Placeable => {
                let p = w.placeable(id);
                let state = placeable::state_of(p);
                row["name"] = json!(name(w, o));
                row["state"] = json!(state);
                row["usable"] = json!(w.standing(id).is_some_and(|s| placeable::is_usable_now(p, s)));
                row["locked"] = json!(locked(w, data, id));
                row["destroyed"] = json!(state == 3);
                row["open"] = json!(matches!(state, 2 | 4));
                row["has_items"] = json!(count());
                row["body_bag"] = json!(p.is_some_and(|p| p.container.is_body_bag != 0));
            }
            ObjectType::Trigger => {
                let center = w
                    .trigger_outline(id)
                    .and_then(|points| centroid(points, position.z))
                    .or_else(|| {
                        // Non-script regions retain only the geometry relative to their origin.
                        let shape = world
                            .get_resource::<crate::world::area::Fixtures>()?
                            .triggers
                            .get(&id)?;
                        let points: Vec<_> = shape
                            .geometry
                            .iter()
                            .map(|p| position.xy() + Point::new(p[0], p[1]))
                            .collect();
                        centroid(&points, position.z)
                    });
                row["centroid"] = json!(center);
                row["transition_target"] = json!(script.and_then(destination));
            }
            ObjectType::Store => row["item_count"] = json!(count()),
            _ => {}
        }
        if selected && let Some(list) = out[key].as_array_mut() {
            list.push(row);
        }
    }
    Ok(out)
}
