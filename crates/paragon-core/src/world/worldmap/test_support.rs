//! What the world map's tests share: a campaign map with three pins and three trails, a world with it, the module's
//! script installed as the world's script machine, and a script command run as a script runs it.

use std::sync::Arc;

use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_TYPE, SET_WORLD_MAP_GUI_STATUS, WORLD_MAP_START_TRAVELLING,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::worldmap::maps::{MapDef, PinDef, TrailDef};

/// The route from the camp to Redcliffe by Lothering, as [`campaign_map`]'s trails give it.
pub(crate) const CAMP_TO_REDCLIFFE: [(f32, f32); 5] = [(1.0, 1.0), (2.0, 2.0), (3.0, 3.0), (8.0, 8.0), (9.0, 9.0)];

/// The campaign map's pins, in its order: the camp (index 0), Lothering (1), Redcliffe (2).
pub(crate) const CAMP: usize = 0;
pub(crate) const LOTHERING: usize = 1;
pub(crate) const REDCLIFFE: usize = 2;

/// A pin of `tag` leading to `area`, active, at the picture's origin.
pub(crate) fn pin(tag: &str, area: &str) -> PinDef {
    PinDef {
        tag: tag.into(),
        name: 1,
        tooltip: 2,
        area: area.into(),
        waypoint: String::new(),
        terrain: 0,
        icon: 0,
        state: 2,
        x: 0,
        y: 0,
    }
}

/// A map of `tag` from the resource `<tag>.map`, with `pins` and no trails.
pub(crate) fn map(tag: &str, pins: Vec<PinDef>) -> MapDef {
    MapDef {
        name: format!("{tag}.map"),
        parent: String::new(),
        tag: tag.into(),
        kind: 1,
        pins,
        trails: Vec::new(),
    }
}

/// A trail from `a` to `b` through `points`.
pub(crate) fn trail(a: &str, b: &str, points: &[(i32, i32)]) -> TrailDef {
    TrailDef {
        pins: (a.into(), b.into()),
        points: points.to_vec(),
    }
}

/// The campaign's map `wm_wow`: the camp (active, terrain 3), Lothering (not active, terrain 4) and Redcliffe (active,
/// terrain 5, waypoint `wp_arrive`). The camp to Redcliffe is shorter by Lothering (3 + 2 points) than straight (10);
/// the trail by Lothering's second leg is written from Redcliffe's end.
pub(crate) fn campaign_map() -> MapDef {
    let with = |p: PinDef, state, terrain, waypoint: &str, place| PinDef {
        state,
        terrain,
        waypoint: waypoint.into(),
        x: place,
        y: place,
        ..p
    };
    MapDef {
        name: "wide_open_world.map".into(),
        kind: 7,
        pins: vec![
            with(pin("wml_wow_camp", "camp"), 2, 3, "", 0),
            with(pin("wml_wow_lothering", "lot100ar_lothering"), 1, 4, "", 10),
            with(
                pin("wml_wow_redcliffe", "arl100ar_redcliffe_village"),
                2,
                5,
                "wp_arrive",
                20,
            ),
        ],
        trails: vec![
            trail("wml_wow_camp", "wml_wow_lothering", &[(1, 1), (2, 2), (3, 3)]),
            trail("wml_wow_redcliffe", "wml_wow_lothering", &[(9, 9), (8, 8)]),
            trail(
                "wml_wow_camp",
                "wml_wow_redcliffe",
                &(0..10).map(|i| (i, 0)).collect::<Vec<_>>(),
            ),
        ],
        ..map("wm_wow", Vec::new())
    }
}

/// The campaign's world map's ids.
pub(crate) struct Campaign {
    pub map: u32,
    /// The pins by their index on the map.
    pub pins: [u32; 3],
}

/// A world with [`campaign_map`], made primary, the party's pin the camp, in the GUI mode the click needs, and an area
/// of each pin's own.
pub(crate) fn campaign() -> (World, Campaign) {
    let mut w = World::default();
    w.add_world_maps(vec![campaign_map()]);
    let id = |w: &World, tag: &str| w.by_tag(tag, 0).expect("made");
    let ids = Campaign {
        map: id(&w, "wm_wow"),
        pins: [
            id(&w, "wml_wow_camp"),
            id(&w, "wml_wow_lothering"),
            id(&w, "wml_wow_redcliffe"),
        ],
    };
    w.set_world_map_primary(ids.map);
    w.world_map_mut().set_player_location(ids.map, ids.pins[CAMP]);
    for area in ["camp", "lot100ar_lothering", "arl100ar_redcliffe_village", "ran270ar"] {
        add_area(&mut w, area);
    }
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
    (w, ids)
}

/// The map of `map` made primary, in the GUI mode the click needs, its player pin the pin of `player` where one is
/// given; the map's id.
pub(crate) fn travel_on(w: &mut World, map: &str, player: Option<&str>) -> u32 {
    let m = w.by_tag(map, 0).expect("map");
    w.set_world_map_primary(m);
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
    if let Some(tag) = player {
        let pin = w.by_tag(tag, 0).expect("pin");
        w.world_map_mut().set_player_location(m, pin);
    }
    m
}

/// An area of `tag` in the module.
pub(crate) fn add_area(w: &mut World, tag: &str) -> u32 {
    let module = w.module();
    w.add(ObjectType::Area, tag, tag, module, Vec3::ZERO)
}

/// Puts the party (the hero, its controlled creature) in a new area of `tag`.
pub(crate) fn party_in(w: &mut World, tag: &str) {
    let area = add_area(w, tag);
    let hero = w.hero();
    w.put_in_area(hero, area);
}

/// A script command run as a script's ACTION runs it, `cells` pushed last first (the first is the first popped);
/// the stack the script leaves, or its failure.
pub(crate) fn command(w: &mut World, command: u16, cells: &[Value], args: u8) -> Result<Vec<Value>, String> {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine
        .run(&script, &mut crate::scripting::delivery::functions(w))
        .map_err(|e| format!("{e:?}"))?;
    Ok(machine.stack().to_vec())
}

/// One script for every name.
#[derive(Clone)]
struct OneScript(Arc<Script>);

impl Scripts for OneScript {
    fn load(&mut self, _: &str) -> Option<Arc<Script>> {
        Some(self.0.clone())
    }
}

impl crate::scripting::delivery::ScriptHost for OneScript {
    fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, &dyn Data)) {
        run(&mut self.clone(), &crate::game::NO_TABLES);
    }
}

/// Gives the module a script of `ops` and installs it as the world's script machine, so an event delivered to the
/// module now runs it.
pub(crate) fn module_script(w: &mut World, ops: Vec<Op>) {
    let module = w.module();
    w.script_state_mut(module).expect("the module").script = "module".into();
    w.set_script_host(Arc::new(OneScript(Arc::new(Script::assemble("module", ops)))));
}

/// A module script that stores the type of the event it runs for as the world map's GUI status, so a test sees which
/// event ran, and that it ran, by the status.
pub(crate) fn module_records_events(w: &mut World) {
    module_script(
        w,
        vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Action {
                command: SET_WORLD_MAP_GUI_STATUS,
                args: 1,
            },
            Op::Retn,
        ],
    );
}

/// A module script that answers any event with `WorldMapStartTravelling(area, waypoint)`, as `sp_module_travel`
/// answers BEGIN_TRAVEL.
pub(crate) fn module_starts_travelling(w: &mut World, area: &str, waypoint: &str) {
    module_script(
        w,
        vec![
            Op::Const(Value::String(waypoint.into())),
            Op::Const(Value::String(area.into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 2,
            },
            Op::Retn,
        ],
    );
}

/// Each id in the fixture's talk table resolves to a nonempty name.
pub(super) struct PinNames;
impl crate::world::game::Data for PinNames {
    fn string(&self, id: i32) -> Option<String> {
        Some(id.to_string())
    }
}
