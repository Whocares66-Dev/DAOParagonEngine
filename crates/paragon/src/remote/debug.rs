//! The remote control's debug switches: a property, an effect, a plot's flag, a map pin, the tutorials, a
//! position, immortality, a sight ray, the walk grid's stamps.

use crate::conversation::dialogue::talks::Talks;
use crate::remote::{bad, float3, object_of, param};
use crate::scripting::ScriptWorld;
use crate::vector::ToCore;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::world::worldmap::PinStatus;
use serde_json::{Value, json};

/// sf-objects: sets a creature's property (properties.gda's row) of a value type (1 total, 2
/// base, 3 current, 4 modifier) as SetCreatureProperty would, for testing a fight's end: `tag`
/// or `id`, `property`, `kind`, `value`.
pub(super) fn property(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let object = match param(&params, "id").and_then(Value::as_u64) {
        Some(id) => id as u32,
        None => object_of(
            world,
            param(&params, "tag")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("property wants a tag or an id"))?,
        )?,
    };
    let int = |name: &str| param(&params, name).and_then(Value::as_i64).map(|v| v as i32);
    // `ability`: gives the creature that ability (an abi_base ID), for a test of the screens that list them.
    if let Some(ability) = int("ability") {
        let install = world.resource::<crate::world::level::Install>().0.clone();
        world.resource_scope(|world, mut script: Mut<ScriptWorld>| {
            world.resource_scope(|_, mut cache: Mut<crate::scripting::ScriptCache>| {
                crate::scripting::with_functions(&mut script, &install, &mut cache, None, |f| {
                    paragon_core::game::abilities::giving::add_ability(
                        &mut f.game,
                        object,
                        ability,
                        None,
                        paragon_core::game::abilities::giving::Acquisition::Live,
                    )
                })
            })
        });
        return Ok(json!({ "object": object, "ability": ability }));
    }
    let (Some(property), Some(kind)) = (int("property"), int("kind")) else {
        return Err(bad("property wants `property` and `kind`"));
    };
    let value = param(&params, "value")
        .and_then(Value::as_f64)
        .ok_or_else(|| bad("property wants a value"))? as f32;
    let kind = paragon_core::world::properties::PropertyValue::from_script(kind)
        .ok_or_else(|| bad("property wants a kind of 1 to 4"))?;
    world
        .resource_mut::<ScriptWorld>()
        .0
        .store_property(object, property, kind, value);
    Ok(json!({ "object": object }))
}

/// Issue #130, debug: the creatures' stamps on the walk grid: how many, what the sync system has cost, and with `at` ([x, y],
/// the game's) the kinds and ring counters of the cells about it (rows from the north) and with `tag` that creature's stamp.
pub(super) fn stamps(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let Some(grid) = crate::movement::walk::shown_grid_in(world) else {
        return Err(bad("no walk grid"));
    };
    let mut out =
        json!({ "stamped": grid.stamped_creatures().count(), "cost": crate::movement::creature_stamps::cost() });
    if let Some(at) = param(&params, "at").and_then(Value::as_array) {
        let at = Vec2::new(
            at.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
            at.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
        );
        let (row, column) = grid.cell_of(at.core());
        let rows: Vec<String> = (-4..=4)
            .rev()
            .map(|dr| {
                (-4..=4)
                    .map(|dc| {
                        format!(
                            "{}{}",
                            grid.kind(row + dr, column + dc),
                            grid.ring_of(row + dr, column + dc)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        out["cells"] = json!(rows);
    }
    if let Some(tag) = param(&params, "tag").and_then(Value::as_str) {
        let object = object_of(world, tag)?;
        let Some(grid) = crate::movement::walk::shown_grid_in(world) else {
            return Err(bad("no walk grid"));
        };
        out["stamp"] = grid.creature_stamp(object).map_or(
            Value::Null,
            |s| json!({ "at": [s.position.x, s.position.y], "soft": s.soft, "ghost": s.ghost, "ps": s.personal_space }),
        );
    }
    Ok(out)
}

/// Debug: what a ray between two points (`from`, `to`, game coordinates) meets under a mask (`mask`, the eye-to-eye 0x24 by
/// default) in the area's static physics and placeables: `clear`, or the hit's point, distance, mask bits, room and prop.
pub(super) fn sight(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let from = float3(param(&params, "from")).ok_or_else(|| bad("sight wants from: [x, y, z]"))?;
    let to = float3(param(&params, "to")).ok_or_else(|| bad("sight wants to: [x, y, z]"))?;
    let mask = param(&params, "mask")
        .and_then(Value::as_u64)
        .map_or(crate::movement::ground::SIGHT_MASK, |m| m as u32);
    let ground = world
        .get_resource::<crate::movement::ground::Ground>()
        .cloned()
        .ok_or_else(|| bad("no collision in this area"))?;
    Ok(match ground.first_hit(from, to, mask) {
        None => json!({ "clear": true }),
        Some(h) => json!({
            "clear": false, "point": h.point, "distance": h.distance, "bits0": h.bits0, "room": h.room, "prop": h.prop,
        }),
    })
}

/// SetPosition's snap alone (issue #144, paragon-core's `placement.rs`): the creature `tag` put at `to` [x, y, z] as the
/// script command does with safe 0, so the jump's walk-grid pre-check (GetSafeLocation) is not in the way. Answers where it
/// landed.
pub(super) fn set_position(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("setposition wants a tag"))?;
    let object = object_of(world, tag)?;
    let to = float3(param(&params, "to")).ok_or_else(|| bad("setposition wants `to`: [x, y, z]"))?;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let landed = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                paragon_core::world::placement::put_with_snap(
                    f.game.world,
                    f.game.tables(),
                    object,
                    paragon_core::math::Vec3::from_array(to),
                )
            })
        })
    });
    Ok(json!({ "object": object, "position": landed.to_array() }))
}

/// sf-valor, debug: an object made immortal or not (its `Immortal`, as `SetImmortal` sets it:
/// the damage scripts keep its health from falling below 1).
pub(super) fn immortal(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("immortal wants a tag"))?;
    let object = object_of(world, tag)?;
    let value = param(&params, "value").and_then(Value::as_bool).unwrap_or(true);
    // As Engine_SetImmortal sets it (0x006AD130: the flag +0x2C0 and, on a creature, its Health's minimum 1), so a
    // blow's damage keeps it at 1 health as the scripts' own SetImmortal does.
    paragon_core::world::creature::immortal::set_immortal(
        &mut world.resource_mut::<ScriptWorld>().0,
        object,
        value.into(),
    );
    Ok(json!({ "object": object, "immortal": value }))
}

/// Debug (#33): an effect of a type kept on a creature without its scripts, or taken off by its id, so that its pose
/// can be looked at: `{tag, type}` answers the effect's id, `{tag, remove: id}` takes it off. The scripts' rules (a stun's penalties) are not run.
pub(super) fn effect(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("effect wants a tag"))?;
    let at = param(&params, "at").and_then(Value::as_array).map(|a| {
        let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        [n(0), n(1), n(2)]
    });
    let mut object = object_of(world, tag)?;
    // With `at`, on the object's area at that place, as Engine_ApplyEffectAtLocation applies it.
    if at.is_some()
        && let Some(o) = world.resource::<ScriptWorld>().0.get(object)
    {
        object = o.area;
    }
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    if let Some(id) = param(&params, "remove").and_then(Value::as_i64) {
        if let Some(o) = script.get_mut(object) {
            o.effects.with_invalid_mut().retain(|e| e.id != id as i32);
        }
        return Ok(json!({ "object": object, "removed": id }));
    }
    let kind = param(&params, "type")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("effect wants a type (or remove)"))? as i32;
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let id = 900_000 + script.get(object).map_or(0, |o| o.effects.with_invalid().len() as i32);
    // Its row's flags and animation as the effect's constructor copies them (effects.gda), so what it disables is disabled.
    let (flags, animation) = {
        use paragon_core::world::game::Data;
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        let column = |c: &str| data.m2da_int(136, c, kind, "").unwrap_or(0);
        (column("Flags"), column("Animation"))
    };
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let row = param(&params, "row").and_then(Value::as_i64).map(|r| r as i32);
    let seconds = param(&params, "seconds").and_then(Value::as_f64).map(|s| s as f32);
    if let Some(o) = script.get_mut(object) {
        o.effects
            .with_invalid_mut()
            .push(paragon_core::game::effects::EffectData {
                id,
                kind,
                flags,
                animation,
                // With `row`, a visual effect of that row: permanent, or for `seconds`.
                script: paragon_core::game::data_arrays::DataArrays::from(paragon_core::game::data_arrays::Lists {
                    ints: row.map(|r| vec![r]).unwrap_or_default(),
                    vectors: at
                        .map(|a| vec![paragon_core::math::Vec3::from_array(a)])
                        .unwrap_or_default(),
                    ..Default::default()
                }),
                duration_type: if seconds.is_some() {
                    paragon_core::game::effects::DURATION_TEMPORARY
                } else {
                    0
                },
                duration_ms: seconds.map_or(0, |s| (s * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32),
                ..paragon_core::game::effects::EffectData::default()
            });
    }
    Ok(json!({ "object": object, "effect": id }))
}

/// #112, debug: the primary map's pins as `{tag, area, status}`; with `pin` (a tag) and `status` (1 not active, 2 active) that pin's
/// status is set as SetWorldMapLocationStatus sets it (the flash suppressed).
pub(super) fn pin(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let wm = &mut world.resource_mut::<ScriptWorld>().0.world_map;
    if let Some(tag) = param(&params, "pin").and_then(Value::as_str) {
        let status = param(&params, "status").and_then(Value::as_i64).unwrap_or(2) as i32;
        let id = wm
            .maps()
            .find_map(|(map, _)| wm.pins_of(map).find(|(_, p)| p.tag() == tag).map(|(id, _)| id))
            .ok_or_else(|| bad(format!("no pin {tag}")))?;
        wm.set_pin_status(id, PinStatus(status), true);
    }
    let Some((primary, map)) = wm.primary() else {
        return Ok(json!({ "pins": [], "player": null }));
    };
    let pins: Vec<Value> = wm
        .pins_of(primary)
        .map(|(_, p)| json!({ "tag": p.tag(), "area": p.area(), "status": p.status().0, "terrain": p.terrain() }))
        .collect();
    let player = map.player().and_then(|p| wm.pin(p)).map(|p| p.tag().to_owned());
    Ok(json!({ "pins": pins, "player": player }))
}

/// sf-valor, debug: a plot's flag read, or with `value` set as a conversation's action sets it (the
/// plot's script told first), the hero its owner: `{plot, flag, value?}`, the plot by name or GUID.
/// Answers the flag's value and whether it was set.
pub(super) fn plot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = param(&params, "plot")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("plot wants a plot"))?
        .to_owned();
    let flag = param(&params, "flag")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("plot wants a flag"))? as i32;
    // With no `value` the flag is read (a defined flag asks its plot's script, as GetPlotFlag does); with one it
    // is set (paragon-agent-2, 2026-10-19: a call meant as a read used to set the flag).
    let value = param(&params, "value").and_then(Value::as_bool);
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let now = world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            let hero = script.0.hero();
            match value {
                Some(value) => {
                    crate::scripting::plots::set_plot_flag(
                        &mut script.0,
                        &install,
                        &mut cache,
                        Some(&talks),
                        &name,
                        flag,
                        value,
                        hero,
                    );
                    value
                }
                None => crate::scripting::plots::plot_flag(
                    &mut script.0,
                    &install,
                    &mut cache,
                    Some(&talks),
                    &name,
                    flag,
                    hero,
                ),
            }
        })
    });
    Ok(json!({ "plot": name, "flag": flag, "value": now, "set": value.is_some() }))
}

/// The tutorials' control (paragon-core's tutorials.rs), debug: `{consume?: "head" | "all"}` first takes the head or all
/// (`ConsumeTutorial`), then answers the pages waiting (title and text resolved), `enabled`, `paused` and `show`.
pub(super) fn tutorials(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let consume = match param(&params, "consume").and_then(Value::as_str) {
        None => None,
        Some("head") => Some(paragon_core::gui::tutorials::Consume::Head),
        Some("all") => Some(paragon_core::gui::tutorials::Consume::All),
        Some(_) => return Err(bad("consume is head or all")),
    };
    // The interface's tutorial box consumes it; without the interface (no-default-features) there is no box to consume.
    #[cfg(feature = "gui")]
    if let Some(what) = consume {
        crate::ui::tutorials::consume_what(&mut world.resource_mut::<ScriptWorld>(), what);
    }
    #[cfg(not(feature = "gui"))]
    let _ = consume;
    let talks = world.resource::<Talks>();
    let text = |id: u32| talks.string(id).unwrap_or_default();
    let training = world.resource::<ScriptWorld>().0.interface.training_mode;
    let world_paused = world.resource::<ScriptWorld>().0.paused();
    let t = &world.resource::<ScriptWorld>().0.interface.tutorials;
    let entries: Vec<Value> = t
        .entries
        .iter()
        .map(|e| json!({ "title": text(e.title), "text": text(e.text), "codex": e.codex, "allowPausing": e.allow_pausing }))
        .collect();
    Ok(
        json!({ "entries": entries, "enabled": t.enabled, "paused": t.paused, "show": t.show, "trainingMode": training, "worldPaused": world_paused }),
    )
}
