//! The remote control's game control: quit, pause, travel, an object made, a creature selected, events and
//! script commands sent, a placeable used, the hero made.

use crate::remote::inspection::{object_component, object_component_mut, object_json};
use crate::remote::{
    bad, float3, game, named_object, named_object_in, object_of, param, param_bool, param_f64, param_i64, param_str,
    param_u64, scripts, tagged,
};
use crate::world::level::Install;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::{PartyData, membership::PARTY_GROUP, selection::controlled};
use paragon_core::gui::Interface;
use paragon_core::scripting::commands::NO_PERM_DEATH_CLEAR;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::{
    ActiveHero, ActiveModule, World as RulesWorld,
    creature::group_hostility::GroupHostility,
    module::TagIndex,
    state::{object::place::Place, standing::Standing, timer::WorldClock},
};
use serde_json::{Value, json};

/// List openable campaigns or select one from the front end.
pub(super) fn campaign(In(params): In<Option<Value>>, world: &World) -> BrpResult {
    let dir = world.get_resource::<crate::world::level::GameDir>();
    if param_bool(params.as_ref(), "list") == Some(true) {
        let dir = &dir.ok_or_else(crate::remote::no_game)?.0;
        // The front end already excludes content-only add-ins that also ship campaign.cif.
        let mut names =
            std::collections::BTreeSet::from([paragon_data::save::campaign::SINGLE_PLAYER_MODULE.to_owned()]);
        if let Some(tree) = world.get_resource::<paragon_plugin::gui::SharedTree>() {
            let tree = tree.lock();
            names.extend(tree.module_infos.iter().map(|m| m.name.to_ascii_lowercase()));
            names.extend(
                tree.content
                    .installed
                    .iter()
                    .filter(|e| e.kind == 2)
                    .map(|e| e.uid.to_ascii_lowercase()),
            );
        }
        names.retain(|name| paragon_data::save::campaign::module_file_opens(dir, name));
        return Ok(json!({"campaigns":names}));
    }
    let module = param_str(params.as_ref(), "module")
        .ok_or_else(|| bad("campaign wants module or list"))?
        .trim();
    #[cfg(feature = "gui")]
    if let Some(shared) = world.get_resource::<crate::ui::gui::SharedTree>() {
        let mut tree = shared.lock();
        if tree.front_end != 0 {
            return Err(bad("campaign requires the start menu"));
        }
        if !crate::ui::gui::chargen_messages::request_module(&mut tree, dir, module) {
            return Err(bad(format!("cannot open campaign {module}")));
        }
        return Ok(json!({"module": module, "status": "requested"}));
    }
    Err(bad(format!("no front end for campaign {module}")))
}

/// Quits, as closing the window does.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn quit(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    world.insert_resource(QuitRequested);
    Ok(json!({ "quitting": true }))
}

/// RemoteLast runs after Last, where pending saves and the profile are
/// flushed on AppExit. Give those systems the exit message on the next frame.
#[derive(Resource)]
pub(super) struct QuitRequested;

pub(super) fn finish_quit(world: &mut World) {
    if world.remove_resource::<QuitRequested>().is_some() {
        world.write_message(AppExit::Success);
    }
}

#[test]
fn remote_quit_allows_the_save_worker_to_flush_profile_unlocks() {
    let mut app = App::new();
    let dir = std::env::temp_dir().join(format!("paragon-remote-exit-{}", std::process::id()));
    app.insert_resource(crate::settings::Settings {
        saves_dir: Some(dir.clone()),
        ..default()
    });
    RulesWorld::install(app.world_mut());
    app.init_resource::<Time<Real>>();
    crate::save::saving::register(&mut app);
    app.add_systems(First, finish_quit);
    app.update();
    // A BRP method runs in RemoteLast, after the save worker already ran.
    app.world_mut()
        .resource_mut::<Interface>()
        .unlock_achievement(101, "test_unlock".into());
    quit(In(None), app.world_mut()).unwrap();
    assert!(app.should_exit().is_none());
    app.update();
    assert_eq!(app.should_exit(), Some(AppExit::Success));
    let path = dir.join("Profile.json");
    let profile = crate::save::profile::OwnProfile::read(&path).unwrap();
    assert!(profile.names.iter().any(|n| n == "test_unlock"));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(test)]
mod travel_tests {
    use super::*;

    #[test]
    fn remote_event_delay_uses_the_world_timers_milliseconds() {
        let mut world = World::new();
        let now = RulesWorld::install(&mut world).world_ms();
        let send = |delay| In(Some(json!({"tag": "#module", "type": 101, "delay": delay})));
        event(send(1.001), &mut world).unwrap();
        assert_eq!(RulesWorld::from_ecs(&world).pending_events()[0].1.at, now + 1001);
        assert!(event(send(1e30), &mut world).is_err());
    }

    /// The remote's travel asks the module as a script's DoAreaTransition does (`CCModule::ForScript_DoAreaTransition`
    /// 0x00600A40): an area the module does not hold files nothing and is refused; one it holds files the transition.
    #[test]
    fn travel_files_only_an_area_the_module_holds() {
        let mut world = World::new();
        RulesWorld::install(&mut world);
        let rules = RulesWorld::from_ecs_mut(&mut world);
        let module = rules.module();
        rules.add(
            paragon_core::world::state::object::ObjectType::Area,
            "far",
            "far",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        assert!(travel(In(Some(json!({"area": "nowhere"}))), &mut world).is_err());
        assert!(
            RulesWorld::from_ecs(&world).area_transition_asked().is_none(),
            "nothing filed"
        );
        assert!(travel(In(Some(json!({"area": "far", "waypoint": "wp"}))), &mut world).is_ok());
        assert_eq!(
            RulesWorld::from_ecs(&world)
                .area_transition_asked()
                .map(|a| a.area.as_str()),
            Some("far")
        );
    }
}

/// An object made in the area shown, bare (no template read: CreateObject's own work), for trying
/// what draws objects made after an area's load: `template` (a .utc or .utp name), `placeable`
/// true for a placeable, `at` [x, y, z] in the game's axes (the hero's place by default).
pub(super) fn spawn(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let template = param_str(params.as_ref(), "template").ok_or_else(|| bad("spawn wants a template"))?;
    let placeable = param_bool(params.as_ref(), "placeable").unwrap_or(false);
    let facing = param_f64(params.as_ref(), "facing").unwrap_or(0.0) as f32;
    let group = param_i64(params.as_ref(), "group");
    let hero = world.resource::<ActiveHero>().0;
    let place = object_component::<Place>(world, hero).ok_or_else(|| bad("no hero"))?;
    let (area, here) = (place.area, place.position);
    let at = float3(param(params.as_ref(), "at")).unwrap_or(here.to_array());
    let kind = if placeable { 512 } else { 32 };
    let hostile = param(params.as_ref(), "hostile").and_then(Value::as_array);
    let id = game(world, |f| {
        let l = paragon_core::game::commands::Location {
            area,
            position: paragon_core::math::Vec3::from_array(at),
            facing,
            orientation: None,
        };
        // As the script's CreateObject does (no bNoPermDeath):
        let id = paragon_core::world::objects::create::create_object(
            &mut f.game,
            kind,
            template,
            l,
            "",
            true,
            NO_PERM_DEATH_CLEAR,
        ); // CALL 0x00687830 at 0x00669705
        if let Some(h) = hostile {
            let n = |i: usize| h.get(i).and_then(Value::as_i64).unwrap_or(0) as i32;
            let on = h.get(2).and_then(Value::as_bool).unwrap_or(true);
            f.game.world.set_group_hostility(n(0), n(1), i32::from(on));
        }
        id
    })?;
    if let Some(g) = group
        && let Some(mut standing) = object_component_mut::<Standing>(world, id)
    {
        standing.allegiance.group = g as i32;
        let hostile = world.resource::<GroupHostility>().hostile(PARTY_GROUP as u32, g as u32);
        if let Some(mut creature) = object_component_mut::<CreatureData>(world, id) {
            creature.hostility.is_hostile = hostile;
        }
    }
    Ok(json!({ "object": id }))
}

/// Set the explore target by id or tag, or clear it when neither is supplied. This is the
/// selection read by targeting and quickslots, independent of the controlled creature's attack.
pub(super) fn select(
    In(params): In<Option<Value>>,
    module: Res<ActiveModule>,
    tags: Res<TagIndex>,
    mut access: ParamSet<(&World, ResMut<paragon_core::input::InputState>)>,
) -> BrpResult {
    let id = named_object_in(module.0, &tags, params.as_ref())?;
    let w = RulesWorld::from_ecs(access.p0());
    let mut selected = w.input().explore.selected_target;
    if let Some(line) =
        paragon_core::gui::target_cycle::select_target(w, &mut selected, id, crate::input::target_cycle::object_name)
    {
        if let Some(line) = line {
            info!("console: {line}");
        }
        access.p1().explore.selected_target = selected;
    }
    Ok(json!({ "selected": selected }))
}

#[test]
fn remote_selection_sets_and_clears_the_explore_target_without_a_hud() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let hero = w.hero();
    let target = w.add(
        paragon_core::world::state::object::ObjectType::Creature,
        "target",
        "",
        w.place(hero).unwrap().area,
        paragon_core::math::Vec3::ZERO,
    );
    for (params, expected) in [
        (Some(json!({"id": hero})), Some(hero)),
        (Some(json!({"tag": "target"})), Some(target)),
        (None, None),
    ] {
        let result = world.run_system_once_with(select, params).unwrap().unwrap();
        assert_eq!(result, json!({"selected": expected}));
        let w = RulesWorld::from_ecs(&world);
        assert_eq!(w.input().explore.selected_target, expected);
        assert_eq!(w.creature(hero).unwrap().combat.attack_target(), None);
    }
}

/// An area transition to `area` at the waypoint tagged `waypoint`, as DoAreaTransition asks one (with `hint`, as
/// SetLoadHint before it): refused, nothing filed, for an area the module does not hold.
pub(super) fn travel(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let area = param_str(params.as_ref(), "area").ok_or_else(|| bad("travel wants an area"))?;
    let waypoint = param_str(params.as_ref(), "waypoint").unwrap_or("");
    // `hint`: a row of the load hints' 2DA (`table`, 206 by default), as the scripts' SetLoadHint gives one before a
    // transition.
    let hint = param_i64(params.as_ref(), "hint");
    let table = param_i64(params.as_ref(), "table").unwrap_or(206);
    if let Some(hint) = hint {
        // As SetLoadHint resolves it at the call (core's `set_load_hint`, 0x00660EE0): the row's StrRef, the earlier
        // hint kept for a table or row not found.
        let install = world.resource::<Install>().0.clone();
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        if let Some(strref) = paragon_core::gui::script_commands::set_load_hint(&data, table as i32, hint as i32) {
            world.resource_mut::<Interface>().load_hint = Some(strref);
        }
    }
    // Asked of the module as a script's DoAreaTransition asks it: an area it does not hold files nothing.
    if !RulesWorld::from_ecs_mut(world).for_script_do_area_transition(area, waypoint, OBJECT_INVALID) {
        return Err(bad(format!("the module has no area {area}")));
    }
    Ok(json!({ "area": area, "waypoint": waypoint }))
}

/// Sends an object an event of a type (its ints and objects as given), delivered this frame.
/// Runs a script of the install at once (`scripting::run_now_in`, as RunScript runs one), for a test of what a script
/// command asks of the host: `{script, tag?}`, the caller the object of that tag (`#module` by default).
pub(super) fn run(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let name = param_str(params.as_ref(), "script").ok_or_else(|| bad("run wants a script"))?;
    let caller = object_of(world, param_str(params.as_ref(), "tag").unwrap_or("#module"))?;
    let result = scripts(world, |rules, install, cache, talks| {
        crate::scripting::run_now_in(rules, install, cache, talks, name, caller)
    })?;
    match result {
        Ok(value) => Ok(json!({ "script": name, "caller": caller, "result": value })),
        Err(e) => Err(bad(e)),
    }
}

/// Debug: one script command called as a script would, for comparing with Eluvian's `script` over the same arguments:
/// `command` its number, `args` in the command's own order, each `{"int": 1}`, `{"float": 1.0}`, `{"string": "a"}` or
/// `{"object": 130}`. The cells it leaves on the stack, as text.
pub(super) fn script_command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    use paragon_core::scripting::{
        machine::{Machine, Op, Script},
        value::Value as Cell,
    };
    let command = param_u64(params.as_ref(), "command").ok_or_else(|| bad("script wants a command number"))? as u16;
    let args = param(params.as_ref(), "args")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    // The compiler pushes the last argument first, so the first is on top.
    let mut ops = Vec::with_capacity(args.len() + 2);
    for arg in args.iter().rev() {
        if let Some([x, y, z]) = arg
            .get("vector")
            .and_then(Value::as_array)
            .map(|v| std::array::from_fn(|i| v.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32))
        {
            // A vector is three floats, x first, one argument.
            ops.extend([x, y, z].map(|f| Op::Const(Cell::Float(f))));
            continue;
        }
        let cell = if let Some(i) = arg.get("int").and_then(Value::as_i64) {
            Cell::Int(i as i32)
        } else if let Some(f) = arg.get("float").and_then(Value::as_f64) {
            Cell::Float(f as f32)
        } else if let Some(s) = arg.get("string").and_then(Value::as_str) {
            Cell::String(s.into())
        } else if let Some(o) = arg.get("object").and_then(Value::as_u64) {
            Cell::Object(o as u32)
        } else {
            return Err(bad(format!("script: an argument of no kind: {arg}")));
        };
        ops.push(Op::Const(cell));
    }
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("remote", ops));
    let caller = world.get_resource::<PartyData>().map_or(0, controlled);
    let result = game(world, |f| {
        let mut machine = Machine::default();
        machine.caller = caller;
        machine
            .run(&script, f)
            .map(|()| machine.stack().iter().map(|c| format!("{c:?}")).collect::<Vec<_>>())
    })?;
    match result {
        Ok(stack) => Ok(json!({ "stack": stack })),
        Err(e) => Err(bad(e.to_string())),
    }
}

pub(super) fn event(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let object = tagged(world, params.as_ref(), "event")?;
    let kind = param_i64(params.as_ref(), "type").ok_or_else(|| bad("event wants a type"))?;
    let ints = param_ints(params.as_ref(), "ints");
    // `delay`: seconds from now (a pending event, as DelayCommand's, for a test of the saves' event queue).
    let delay = param_f64(params.as_ref(), "delay").unwrap_or(0.0).max(0.0) as f32;
    let mut e = paragon_core::scripting::events::EventData::new(kind as i32);
    e.target = object;
    e.creator = world.resource::<ActiveHero>().0;
    // `creator`: an object's id (or a tag) for the event's creator, as an attacker is the ATTACKED event's.
    if let Some(c) = param(params.as_ref(), "creator") {
        e.creator = match (c.as_u64(), c.as_str()) {
            (Some(id), _) => id as u32,
            (_, Some(tag)) => RulesWorld::from_ecs(world)
                .by_tag(tag, 0)
                .ok_or_else(|| bad(format!("no object tagged {tag}")))?,
            _ => e.creator,
        };
    }
    if let Some(list) = param(params.as_ref(), "objects").and_then(Value::as_array) {
        e.data
            .set_objects(list.iter().filter_map(Value::as_u64).map(|id| id as u32).collect());
    }
    e.data.set_ints(ints);
    if delay == 0.0 {
        // As a script's SignalEvent with its immediate flag (`AIMaster::DeliverNow` 0x0064AD80): the handler has run
        // when this answers, in a paused game and in a mode that does not run the world too.
        RulesWorld::from_ecs_mut(world).deliver_now(object, e, None);
    } else {
        use paragon_core::world::state::timer::{DAY_SECONDS, seconds_to_day_milliseconds, seconds_to_days};
        // DelayEvent (0x00657F30) removes whole days before converting the remainder. Refuse
        // out-of-range remote values that would never leave the timer's subtraction loop.
        if delay - DAY_SECONDS == delay {
            return Err(bad("event delay is too large"));
        }
        RulesWorld::from_ecs_mut(world).add_event_delta_time(
            object,
            seconds_to_days(delay),
            seconds_to_day_milliseconds(delay),
            e,
            None,
        );
    }
    Ok(json!({ "object": object }))
}

/// Pauses or goes on as the game's own toggle does (`CClientExoApp::SetPaused` 0x005D6740, byPlayer 0: a training mode
/// refuses an unpause); the clock follows at the next frame's head. Answers the pause as it now stands.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn pause(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let asked = param_bool(params.as_ref(), "paused").unwrap_or(true);
    // Core handles training's refused unpause and the clock and tutorial updates on a change.
    if world.resource::<WorldClock>().paused() != asked {
        RulesWorld::from_ecs_mut(world).set_paused(asked, false);
    }
    Ok(json!({ "paused": world.resource::<WorldClock>().paused() }))
}

/// Makes the hero as character creation does: `race` (1 dwarf, 2 elf, 3 human), `gender` (1 male, 2
/// female), `class` (1 warrior, 2 wizard, 3 rogue), `background` (1 Dalish, 2 commoner, 3 city, 4
/// magi, 5 noble), `name`, `soundSet`, `attributes` [[property, points], ...], `abilities` [id, ...].
/// Answers what the scripts logged and the hero after.
pub(super) fn chargen(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let int = |name: &str, default: i32| param_i64(params.as_ref(), name).map_or(default, |v| v as i32);
    let c = paragon_core::game_modes::chargen::Chargen {
        gender: int("gender", 1),
        race: int("race", 3),
        class: int("class", 2),
        background: int("background", 4),
        sound_set: param_str(params.as_ref(), "soundSet").unwrap_or("").to_owned(),
        attributes: param_attributes(params.as_ref()),
        abilities: param_ints(params.as_ref(), "abilities"),
        name: param_str(params.as_ref(), "name").unwrap_or("").to_owned(),
        exit: None,
    };
    let log = scripts(world, |rules, install, cache, talks| {
        crate::scripting::chargen::make_character(rules, install, cache, talks, &c)
    })?;
    let log = log.map_err(bad)?;
    // Remote creation can also finish a campaign started with the actual creation screen open.
    #[cfg(feature = "gui")]
    if let Some(shared) = world.get_resource::<crate::ui::gui::SharedTree>() {
        let mut tree = shared.lock();
        if tree.close_creation() {
            tree.chargen_creature = None;
        }
    }
    let hero = world.resource::<ActiveHero>().0;
    let mut answer = object_json(world, hero);
    answer["log"] = json!(log);
    Ok(answer)
}

/// The integer entries of a JSON array, ignoring malformed entries.
pub(super) fn param_ints(params: Option<&Value>, name: &str) -> Vec<i32> {
    param(params, name)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .map(|value| value as i32)
        .collect()
}

/// The attribute and point pairs shared by character creation and level-up.
pub(super) fn param_attributes(params: Option<&Value>) -> Vec<(i32, i32)> {
    param(params, "attributes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let pair = pair.as_array()?;
            Some((pair.first()?.as_i64()? as i32, pair.get(1)?.as_i64()? as i32))
        })
        .collect()
}

/// Uses a placeable (`tag`) as the hero would: EVENT_TYPE_USE to its script.
pub(super) fn use_placeable(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // sf-creatures: or by `id`, for one of several sharing a tag (the basement's doors).
    let object = named_object(world, params.as_ref())?.ok_or_else(|| bad("use wants a tag or an id"))?;
    scripts(world, |rules, install, cache, talks| {
        let hero = rules.hero();
        crate::world::interact::use_object(rules, install, cache, talks, object, hero);
    })?;
    Ok(json!({ "object": object }))
}

#[cfg(all(test, feature = "gui"))]
#[test]
fn campaign_requests_only_openable_modules_from_the_menu() {
    let mut world = World::new();
    let shared = crate::ui::gui::SharedTree::default();
    shared.lock().module_infos.push(paragon_core::gui::tree::ModuleInfo {
        name: "TEST_CAMPAIGN".into(),
        display_name: String::new(),
        description: String::new(),
    });
    world.insert_resource(shared.clone());
    let root = std::env::temp_dir().join(format!("paragon-campaign-{}", std::process::id()));
    let module = root.join("modules/test_campaign");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(module.join("campaign.cif"), b"GFF ").unwrap();
    world.insert_resource(crate::world::level::GameDir(root.clone()));
    let call = |args| campaign(In(Some(args)), &world);
    let list = call(json!({"list":true})).unwrap();
    assert!(list["campaigns"].as_array().unwrap().contains(&json!("test_campaign")));
    assert!(call(json!({"module":"../missing"})).is_err());
    call(json!({"module":"test_campaign"})).unwrap();
    let t = shared.lock();
    assert!(t.module_asked && t.full_screens.is_empty());
    assert_eq!(t.front_end, 3);
    assert_eq!(t.requested_module.as_deref(), Some("test_campaign"));
    std::fs::remove_dir_all(root).unwrap();
}
