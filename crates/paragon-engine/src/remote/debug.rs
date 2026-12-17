//! The remote control's debug switches: a property, an effect, a plot's flag, a map pin, the tutorials, a
//! position, immortality, a sight ray, the walk grid's stamps.

use crate::conversation::dialogue::talks::Talks;
use crate::remote::{
    bad, float3, game, named_object, object_by_tag, object_of, param, param_bool, param_f64, param_i64, param_str,
    param_u64, scripts, tagged,
};
use crate::vector::ToCore;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::ai::pathfinding::{area_grids::AreaGrids, grid::WalkGrid};
use paragon_core::gui::Interface;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::{
    ActiveModule, World as RulesWorld,
    module::TagIndex,
    state::{effects_holder::Effects, object::place::Place, object_table::Objects, timer::WorldClock},
    worldmap::{Pin, PinStatus, WorldMap},
};
use serde_json::{Value, json};
use std::fmt::Write;

/// sf-objects: sets a creature's property (properties.gda's row) of a value type (1 total, 2
/// base, 3 current, 4 modifier) as SetCreatureProperty would, for testing a fight's end: `tag`
/// or `id`, `property`, `kind`, `value`.
pub(super) fn property(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let object = named_object(world, params.as_ref())?.ok_or_else(|| bad("property wants a tag or an id"))?;
    let int = |name: &str| param_i64(params.as_ref(), name).map(|v| v as i32);
    // `ability`: gives the creature that ability (an abi_base ID), for a test of the screens that list them.
    if let Some(ability) = int("ability") {
        // Given with no talk tables, as it always was.
        scripts(world, |rules, install, cache, _| {
            crate::scripting::with_world_functions(rules, install, cache, None, |f| {
                paragon_core::game::abilities::giving::add_ability(
                    &mut f.game,
                    object,
                    ability,
                    None,
                    paragon_core::game::abilities::giving::Acquisition::Live,
                )
            })
        })?;
        return Ok(json!({ "object": object, "ability": ability }));
    }
    let (Some(property), Some(kind)) = (int("property"), int("kind")) else {
        return Err(bad("property wants `property` and `kind`"));
    };
    let value = param_f64(params.as_ref(), "value").ok_or_else(|| bad("property wants a value"))? as f32;
    let kind = paragon_core::world::properties::PropertyValue::from_script(kind)
        .ok_or_else(|| bad("property wants a kind of 1 to 4"))?;
    // Core routes the write to the creature's properties or the shared party set.
    RulesWorld::from_ecs_mut(world).store_property(object, property, kind, value);
    Ok(json!({ "object": object }))
}

pub(super) fn shown_grid(world: &World) -> Option<&WalkGrid> {
    let area = world
        .get_resource::<crate::world::level::ShownArea>()
        .and_then(|shown| shown.0);
    world.get_resource::<AreaGrids>()?.get(area.unwrap_or(OBJECT_INVALID))
}

/// Issue #130, debug: the creatures' stamps on the walk grid: how many, what the sync system has cost, and with `at`
/// ([x, y], the game's) the kinds and ring counters of the cells about it (rows from the north) and with `tag` that
/// creature's stamp.
pub(super) fn stamps(In(params): In<Option<Value>>, world: &World) -> BrpResult {
    let Some(grid) = shown_grid(world) else {
        return Err(bad("no walk grid"));
    };
    let mut out =
        json!({ "stamped": grid.stamped_creatures().count(), "cost": crate::movement::creature_stamps::cost(world) });
    if let Some(at) = param(params.as_ref(), "at").and_then(Value::as_array) {
        let at = Vec2::new(
            at.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
            at.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
        );
        let (row, column) = grid.cell_of(at.core());
        let rows: Vec<String> = (-4..=4)
            .rev()
            .map(|dr| {
                let mut cells = String::new();
                for dc in -4..=4 {
                    if dc != -4 {
                        cells.push(' ');
                    }
                    write!(
                        cells,
                        "{}{}",
                        grid.kind(row + dr, column + dc),
                        grid.ring_of(row + dr, column + dc)
                    )
                    .expect("writing to a String cannot fail");
                }
                cells
            })
            .collect();
        out["cells"] = json!(rows);
    }
    if let Some(tag) = param_str(params.as_ref(), "tag") {
        let object = object_of(world, tag)?;
        out["stamp"] = grid.creature_stamp(object).map_or(
            Value::Null,
            |s| json!({ "at": [s.position.x, s.position.y], "soft": s.soft, "ghost": s.ghost, "ps": s.personal_space }),
        );
    }
    Ok(out)
}

/// Debug: what a ray between two points (`from`, `to`, game coordinates) meets under a mask (`mask`, the eye-to-eye
/// 0x24 by default) in the area's static physics and placeables: `clear`, or the hit's point, distance, mask bits, room
/// and prop.
pub(super) fn sight(In(params): In<Option<Value>>, ground: Option<Res<crate::movement::ground::Ground>>) -> BrpResult {
    let from = float3(param(params.as_ref(), "from")).ok_or_else(|| bad("sight wants from: [x, y, z]"))?;
    let to = float3(param(params.as_ref(), "to")).ok_or_else(|| bad("sight wants to: [x, y, z]"))?;
    let mask = param_u64(params.as_ref(), "mask").map_or(crate::movement::ground::SIGHT_MASK, |m| m as u32);
    let ground = ground.ok_or_else(|| bad("no collision in this area"))?;
    Ok(match ground.first_hit(from, to, mask) {
        None => json!({ "clear": true }),
        Some(h) => json!({
            "clear": false, "point": h.point, "distance": h.distance, "bits0": h.bits0, "room": h.room, "prop": h.prop,
        }),
    })
}

/// SetPosition's snap alone (issue #144, paragon-core's `placement.rs`): the creature `tag` put at `to` [x, y, z] as
/// the script command does with safe 0, so the jump's walk-grid pre-check (GetSafeLocation) is not in the way. Answers
/// where it landed.
pub(super) fn set_position(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let object = tagged(world, params.as_ref(), "setposition")?;
    let to = float3(param(params.as_ref(), "to")).ok_or_else(|| bad("setposition wants `to`: [x, y, z]"))?;
    let landed = game(world, |f| {
        paragon_core::world::placement::put_with_snap(
            f.game.world,
            f.game.tables,
            object,
            paragon_core::math::Vec3::from_array(to),
        )
    })?;
    Ok(json!({ "object": object, "position": landed.to_array() }))
}

/// sf-valor, debug: an object made immortal or not (its `Immortal`, as `SetImmortal` sets it:
/// the damage scripts keep its health from falling below 1).
pub(super) fn immortal(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let object = tagged(world, params.as_ref(), "immortal")?;
    let value = param_bool(params.as_ref(), "value").unwrap_or(true);
    // As Engine_SetImmortal sets it (0x006AD130: the flag +0x2C0 and, on a creature, its Health's minimum 1), so a
    // blow's damage keeps it at 1 health as the scripts' own SetImmortal does.
    paragon_core::world::creature::immortal::set_immortal(RulesWorld::from_ecs_mut(world), object, value.into());
    Ok(json!({ "object": object, "immortal": value }))
}

/// Debug (#33): an effect of a type kept on a creature without its scripts, or taken off by its id, so that its pose
/// can be looked at: `{tag, type}` answers the effect's id, `{tag, remove: id}` takes it off. The scripts' rules (a
/// stun's penalties) are not run.
pub(super) fn effect(
    In(params): In<Option<Value>>,
    module: Res<ActiveModule>,
    tags: Res<TagIndex>,
    objects: Res<Objects>,
    places: Query<&Place>,
    mut effects: Query<&mut Effects>,
    install: Option<Res<crate::world::level::Install>>,
) -> BrpResult {
    let tag = param_str(params.as_ref(), "tag").ok_or_else(|| bad("effect wants a tag"))?;
    let at = param(params.as_ref(), "at").and_then(Value::as_array).map(|a| {
        let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        [n(0), n(1), n(2)]
    });
    let mut object = object_by_tag(module.0, &tags, tag)?;
    // With `at`, on the object's area at that place, as Engine_ApplyEffectAtLocation applies it.
    if at.is_some()
        && let Some(o) = objects.entity(object).and_then(|entity| places.get(entity).ok())
    {
        object = o.area;
    }
    let entity = objects.entity(object);
    if let Some(id) = param_i64(params.as_ref(), "remove") {
        if let Some(mut listed) = entity.and_then(|entity| effects.get_mut(entity).ok()) {
            listed.0.with_invalid_mut().retain(|e| e.id != id as i32);
        }
        return Ok(json!({ "object": object, "removed": id }));
    }
    let kind = param_i64(params.as_ref(), "type").ok_or_else(|| bad("effect wants a type (or remove)"))? as i32;
    let install = install.ok_or_else(super::no_game)?;
    let listed = entity.and_then(|entity| effects.get_mut(entity).ok());
    let id = 900_000 + listed.as_ref().map_or(0, |o| o.0.with_invalid().len() as i32);
    // Its row's flags and animation as the effect's constructor copies them (effects.gda), so what it disables is
    // disabled.
    let (flags, animation) = {
        use paragon_core::world::game::Data;
        let data = crate::scripting::install_data::InstallData::new(&install.0, None);
        let column = |c: &str| data.m2da_int(136, c, kind, "").unwrap_or(0);
        (column("Flags"), column("Animation"))
    };
    let row = param_i64(params.as_ref(), "row").map(|r| r as i32);
    let seconds = param_f64(params.as_ref(), "seconds").map(|s| s as f32);
    if let Some(mut listed) = listed {
        listed
            .0
            .with_invalid_mut()
            .push(paragon_core::game::effects::EffectData {
                id,
                kind,
                flags,
                animation,
                // With `row`, a visual effect of that row: permanent, or for `seconds`.
                script: paragon_core::game::data_arrays::DataArrays::from(paragon_core::game::data_arrays::Lists {
                    ints: row.into_iter().collect(),
                    vectors: at.into_iter().map(paragon_core::math::Vec3::from_array).collect(),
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

/// #112, debug: the primary map's pins as `{tag, area, status}`; with `pin` (a tag) and `status` (1 not active, 2
/// active) that pin's status is set as SetWorldMapLocationStatus sets it (the flash suppressed).
pub(super) fn pin(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param_str(params.as_ref(), "pin");
    if param_bool(params.as_ref(), "travel") == Some(true) {
        if param(params.as_ref(), "status").is_some() {
            return Err(bad("cannot set pin status during travel"));
        }
        let tag = tag.ok_or_else(|| bad("travel wants a pin"))?;
        let wm = world.resource::<WorldMap>();
        let (primary, map) = wm.primary().ok_or_else(|| bad("no primary map"))?;
        if wm.gui_status() == 1 {
            return Err(bad("the map is read-only"));
        }
        if wm.travel_state().number() != 0 {
            return Err(bad("already travelling"));
        }
        let index = wm
            .pins_of(primary)
            .position(|(_, p)| p.tag() == tag && p.status() == PinStatus::ACTIVE)
            .ok_or_else(|| bad(format!("no active pin {tag} on primary map")))?;
        let from = wm.player_area(map).to_owned();
        #[cfg(feature = "gui")]
        let already_loading = RulesWorld::from_ecs(world).area_transition_asked().is_some();
        // GameModeController.AreaTransition dispatches this event. The map poll handles subsequent legs.
        if !game(world, |f| {
            paragon_core::world::worldmap::journey::world_map_travel(&mut f.game, &from, index)
        })? {
            return Err(bad("world map refused travel (open the map in GUI mode first)"));
        }
        #[cfg(feature = "gui")]
        if !already_loading {
            crate::ui::map::record_pin_transition(RulesWorld::from_ecs_mut(world));
        }
        return Ok(json!({"pin": tag, "from": from, "index": index, "requested": true}));
    }
    if let Some(tag) = tag {
        let mut wm = world.resource_mut::<WorldMap>();
        let status = param_i64(params.as_ref(), "status").unwrap_or(2) as i32;
        let id = wm
            .maps()
            .find_map(|(map, _)| wm.pins_of(map).find(|(_, p)| p.tag() == tag).map(|(id, _)| id))
            .ok_or_else(|| bad(format!("no pin {tag}")))?;
        wm.set_pin_status(id, PinStatus(status), true);
    }
    let wm = world.resource::<WorldMap>();
    let Some((primary, map)) = wm.primary() else {
        return Ok(json!({ "pins": [], "player": null }));
    };
    let pins: Vec<Value> = wm
        .pins_of(primary)
        .map(|(_, p)| json!({ "tag": p.tag(), "area": p.area(), "status": p.status().0, "terrain": p.terrain() }))
        .collect();
    let player = map.player().and_then(|p| wm.pin(p)).map(Pin::tag);
    Ok(
        json!({ "pins": pins, "player": player, "gui_status":wm.gui_status(), "travel_state":wm.travel_state().number() }),
    )
}

/// sf-valor, debug: a plot's flag read, or with `value` set as a conversation's action sets it (the
/// plot's script told first), the hero its owner: `{plot, flag, value?}`, the plot by name or GUID.
/// Answers the flag's value and whether it was set.
pub(super) fn plot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = param_str(params.as_ref(), "plot").ok_or_else(|| bad("plot wants a plot"))?;
    let flag = param_i64(params.as_ref(), "flag").ok_or_else(|| bad("plot wants a flag"))? as i32;
    // With no `value` the flag is read (a defined flag asks its plot's script, as GetPlotFlag does); with one it
    // is set (paragon-agent-2, 2026-10-19: a call meant as a read used to set the flag).
    let value = param_bool(params.as_ref(), "value");
    let now = scripts(world, |rules, install, cache, talks| {
        let hero = rules.hero();
        match value {
            Some(value) => {
                crate::scripting::plots::set_plot_flag(rules, install, cache, talks, name, flag, value, hero);
                value
            }
            None => crate::scripting::plots::plot_flag(rules, install, cache, talks, name, flag, hero),
        }
    })?;
    Ok(json!({ "plot": name, "flag": flag, "value": now, "set": value.is_some() }))
}

/// The tutorials' control (paragon-core's tutorials.rs), debug: `{consume?: "head" | "all"}` first takes the head or
/// all (`ConsumeTutorial`), then answers the pages waiting (title and text resolved), `enabled`, `paused` and `show`.
pub(super) fn tutorials(
    In(params): In<Option<Value>>,
    talks: Res<Talks>,
    #[cfg(feature = "gui")] mut interface: ResMut<Interface>,
    #[cfg(not(feature = "gui"))] interface: Res<Interface>,
    clock: Res<WorldClock>,
    #[cfg(feature = "gui")] mode: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    #[cfg(feature = "gui")] mut commands: Commands,
) -> BrpResult {
    let consume = match param_str(params.as_ref(), "consume") {
        None => None,
        Some("head") => Some(paragon_core::gui::tutorials::Consume::Head),
        Some("all") => Some(paragon_core::gui::tutorials::Consume::All),
        Some(_) => return Err(bad("consume is head or all")),
    };
    let training = interface.training_mode;
    let world_paused = clock.paused();
    #[cfg(feature = "gui")]
    let world_paused = if let Some(what) = consume
        && interface.tutorials.consume_in(what, mode.mode())
        && world_paused
    {
        // BRP flushes the command before replying. SetPaused refreshes the popup if training keeps the game paused.
        commands.queue(|world: &mut World| {
            RulesWorld::from_ecs_mut(world).set_paused(false, false);
        });
        training != 0
    } else {
        world_paused
    };
    #[cfg(not(feature = "gui"))]
    let _ = consume;
    let text = |id: u32| talks.string(id).unwrap_or_default();
    let t = &interface.tutorials;
    let entries: Vec<Value> = t
        .entries
        .iter()
        .map(|e| json!({ "title": text(e.title), "text": text(e.text), "codex": e.codex, "allowPausing": e.allow_pausing }))
        .collect();
    Ok(
        json!({ "entries": entries, "enabled": t.enabled, "paused": t.paused, "show": t.show, "trainingMode": training, "worldPaused": world_paused }),
    )
}

#[cfg(test)]
#[test]
fn pin_travel_only_clicks_active_pins_in_gui() {
    use paragon_core::world::worldmap::maps::{MapDef, PinDef};
    let mut world = World::new();
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
    world.insert_resource(crate::world::level::Install(std::sync::Arc::new(
        paragon_assets::Index::build(&empty, None, None).unwrap(),
    )));
    world.init_resource::<crate::scripting::ScriptCache>();
    let w = RulesWorld::install(&mut world);
    let point = |name: &str, state| PinDef {
        tag: name.into(),
        name: 0,
        tooltip: 0,
        area: name.into(),
        waypoint: String::new(),
        terrain: 0,
        icon: 0,
        state,
        x: 0,
        y: 0,
    };
    w.add_world_maps(vec![MapDef {
        tag: "main".into(),
        pins: vec![point("a", 0), point("b", PinStatus::ACTIVE.0)],
        ..default()
    }]);
    let map = w.world_map().map_tagged("main").unwrap();
    w.set_world_map_primary(map);
    let request = |name: &str| In(Some(json!({"pin":name,"travel":true})));
    assert!(pin(request("b"), &mut world).is_err());
    RulesWorld::from_ecs_mut(&mut world)
        .game_mode_controller_mut()
        .set_mode_for_test(paragon_core::gui::GameMode::Gui);
    assert!(pin(request("a"), &mut world).is_err());
    pin(request("b"), &mut world).unwrap();
    assert_eq!(world.resource::<WorldMap>().last_clicked_pin(), 1);
}
