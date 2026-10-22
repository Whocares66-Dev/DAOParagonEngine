//! The world map (issue #112): the engine's `WorldMap` and its maps and pins, which the scripts reach by tag and by id.
//!
//! Read in the GOG exe by lib-agent-2 (DAOLib `dev/script_commands/arrays.md`, "the world map", 2026-10-18) and, for the travel
//! event, here (0x007006F0 and its caller 0x00700CA0, read through Ghidra). A map is an object of type 19 (`OBJECT_TYPE_MAP`),
//! a pin, which the scripts call a location, one of type 17 (`OBJECT_TYPE_MAPPATCH`); both are made from the game's `.map` files
//! when the module loads (`sp_module_start` asks for `wm_wow` by tag, so they exist by then; that the module makes them from
//! every `.map` of the install is inferred, the loader was not read). The host gives their definitions (`MapDef`; a reader of the
//! format is core's), and every state lives here: the pins' statuses, the primary and secondary maps, the player's pin on each
//! map, the GUI status and the travel under way. The screen (paragon's `gui_map.rs`) draws these and asks for a travel.
//!
//! **A click on a pin** (0x00700CA0): the source is the primary map's player pin (inferred: the movie names it by id; the player's
//! pin is where the party is) and the destination the clicked pin; 0x007006F0 raises `EVENT_TYPE_BEGIN_TRAVEL` (91) to the module at
//! once with the strings (the source's area tag, the destination's area tag, the destination's waypoint override), the ints (the
//! source's terrain, the destination's terrain, the destination's map's world map number) and object 0, the source pin. The
//! module's script (`sp_module_travel`) takes it from there: it may ask for an encounter or a plot area transition, and ends
//! with `WorldMapStartTravelling`.
//!
//! **The travel** (`WorldMapStartTravelling`, 696, and `WorldMapCompleteRandomEncounter`, 697; arrays.md): a state, 0 none, 1 to a
//! random encounter's area, 2 to the destination. The movie then animates the route and sends `WorldMapPreTransitionMessage`:
//! state 1 asks for the area transition to the encounter's area and waypoint, state 2 raises `EVENT_TYPE_WORLDMAP_PRETRANSITION`
//! (92) to the module, which transitions to the area it stored. Paragon plays no route animation, so the host sends the message
//! at once (`pre_transition`), after `ROUTE_SECONDS` of the wall clock (the game is paused while the map is up, so the script's time does not run;
//! `travel_progress` gives the screen how far the route is). `EVENT_TYPE_WORLDMAP_POSTTRANSITION` (103) is raised when the loading of
//! the destination's area ends (`world_map_loaded`, from `World::set_game_mode`; where the engine raises it is inferred). Not read: the
//! route along the map's graph and its length, `WorldMapSwapMapsMessage` (`world_map_swap_maps` swaps the two maps by its name).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::events::{EventData, Queued};
use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::OBJECT_INVALID;
use crate::world::{ObjectType, World};

/// script.ldf's `WM_LOCATION_*`: a pin's status.
pub const LOCATION_NOT_ACTIVE: i32 = 1;
pub const LOCATION_ACTIVE: i32 = 2;

/// script.ldf's `EVENT_TYPE_WORLD_MAP_CLOSED`, `EVENT_TYPE_BEGIN_TRAVEL` and `EVENT_TYPE_WORLDMAP_PRETRANSITION`.
const WORLD_MAP_CLOSED: i32 = 75;
const BEGIN_TRAVEL: i32 = 91;
const PRE_TRANSITION: i32 = 92;
/// `EVENT_TYPE_WORLDMAP_POSTTRANSITION`: raised to the module once the area a travel went to has loaded.
pub const POST_TRANSITION: i32 = 103;

/// Seconds the route takes on the map before a travel's next step. The movie animates the route along the map's graph and sends
/// the pre-transition message when it ends (0x00700B90); the length of that animation is the movie's and was not read, so this is
/// a stand-in, to be compared with the running game.
pub const ROUTE_SECONDS: f64 = 2.0;
// The route is timed by the wall clock, not the script's: the game is paused while the map is up, so the script's time stands still.

/// A string reference no entry has.
pub const NO_STRING: u32 = u32::MAX;

/// A map as the host reads it from its file.
#[derive(Clone, Debug, Default)]
pub struct MapDef {
    pub tag: String,
    /// The world map number (`WM_*`, the row of `worldmaps`).
    pub kind: i32,
    pub pins: Vec<PinDef>,
}

/// A pin as the host reads it from its file.
#[derive(Clone, Debug)]
pub struct PinDef {
    pub tag: String,
    pub name: u32,
    pub tooltip: u32,
    /// The area it leads to, by tag.
    pub area: String,
    /// The waypoint the file names for arriving there; empty for the target table's.
    pub waypoint: String,
    pub terrain: i32,
    /// The picture's kind (the movie's pin type).
    pub icon: i32,
    pub state: i32,
    pub x: i32,
    pub y: i32,
}

/// A map object's own values.
#[derive(Clone, Debug, Default)]
pub struct Map {
    pub tag: String,
    pub kind: i32,
    pub pins: Vec<u32>,
    /// The pin the party is at (+0x16C), `OBJECT_INVALID` for none.
    pub player: u32,
}

/// A pin object's own values (arrays.md: status +0x88, the status before +0xA4, the flash +0x1A8, activated once +0x1B8).
#[derive(Clone, Debug)]
pub struct Pin {
    pub map: u32,
    pub def: PinDef,
    pub status: i32,
    pub previous: i32,
    /// Set when the pin became active the first time without the flash suppressed; the screen shows it.
    pub flash: bool,
    /// Whether the pin has been active (it never flashes again).
    pub activated: bool,
    /// The name `SetWorldMapLocationLocName` gave, else the file's.
    pub name: u32,
}

/// The travel under way (`WorldMap` +0xA8, +0xB8, +0xC8, +0xE4, +0x100).
#[derive(Clone, Debug)]
pub struct Travel {
    /// 0 none, 1 to a random encounter's area, 2 to the destination.
    pub state: u8,
    pub destination: u32,
    pub area: String,
    pub waypoint: String,
    /// The pre-transition message has been sent for this state.
    pub started: bool,
    /// The script time at which the route animation ends and the pre-transition message is sent.
    pub route_start: std::time::Instant,
    /// How long the route takes (`ROUTE_SECONDS`; a test sets it).
    pub route: std::time::Duration,
    /// The destination's area transition was asked for: `EVENT_TYPE_WORLDMAP_POSTTRANSITION` (103) is raised when its loading ends.
    pub arrival: bool,
}

/// The world map: the engine's `WorldMap` and the maps it holds.
#[derive(Clone, Debug)]
pub struct WorldMap {
    pub maps: BTreeMap<u32, Map>,
    pub pins: BTreeMap<u32, Pin>,
    /// `WM_GUI_STATUS_*`: 0 no use, 1 read only, 2 use.
    pub gui_status: i32,
    pub primary: u32,
    pub secondary: u32,
    /// Whether the screen is to be up (OpenPrimaryWorldMap, ClosePrimaryWorldMap).
    pub open: bool,
    pub travel: Travel,
}

impl Default for WorldMap {
    fn default() -> Self {
        Self {
            maps: BTreeMap::new(),
            pins: BTreeMap::new(),
            gui_status: 0,
            primary: OBJECT_INVALID,
            secondary: OBJECT_INVALID,
            open: false,
            travel: Travel {
                state: 0,
                destination: OBJECT_INVALID,
                area: String::new(),
                waypoint: String::new(),
                started: false,
                route_start: std::time::Instant::now(),
                route: std::time::Duration::from_secs_f64(ROUTE_SECONDS),
                arrival: false,
            },
        }
    }
}

impl WorldMap {
    /// The map of a tag.
    pub fn map_tagged(&self, tag: &str) -> Option<u32> {
        self.maps.iter().find(|(_, m)| m.tag == tag).map(|(id, _)| *id)
    }

    /// The pin of a tag on a map.
    pub fn pin_tagged(&self, map: u32, tag: &str) -> Option<u32> {
        self.maps
            .get(&map)?
            .pins
            .iter()
            .copied()
            .find(|p| self.pins.get(p).is_some_and(|p| p.def.tag == tag))
    }

    /// The pins of the primary map.
    pub fn primary_pins(&self) -> impl Iterator<Item = (u32, &Pin)> {
        self.maps
            .get(&self.primary)
            .into_iter()
            .flat_map(|m| m.pins.iter())
            .filter_map(|id| self.pins.get(id).map(|p| (*id, p)))
    }
}

impl World {
    /// Makes the maps and their pins as objects (the module's, so `GetObjectByTag` finds them), each pin at its file's status.
    pub fn add_world_maps(&mut self, defs: Vec<MapDef>) {
        let module = self.module();
        for def in defs {
            let map = self.add(ObjectType::Map, &def.tag, &def.tag, module, [0.0; 3]);
            let mut pins = Vec::new();
            for p in def.pins {
                let id = self.add(ObjectType::MapPatch, &p.tag, &p.tag, module, [0.0; 3]);
                let (status, name) = (p.state, p.name);
                self.interface.world_map.pins.insert(
                    id,
                    Pin {
                        map,
                        def: p,
                        status,
                        previous: status,
                        flash: false,
                        activated: false,
                        name,
                    },
                );
                pins.push(id);
            }
            self.interface.world_map.maps.insert(
                map,
                Map {
                    tag: def.tag,
                    kind: def.kind,
                    pins,
                    player: OBJECT_INVALID,
                },
            );
        }
    }

    /// Sets the statuses a save kept, by map tag and pin tag. A pin that was not "not active" has been active (inferred: the
    /// save's own "activated previously" flag, 16792, is not read), so it does not flash again.
    pub fn restore_world_map(&mut self, primary: &str, gui_status: i32, pins: &[(String, String, i32)]) {
        let wm = &mut self.interface.world_map;
        for (map, pin, status) in pins {
            let id = wm.map_tagged(map).and_then(|m| wm.pin_tagged(m, pin));
            if let Some(p) = id.and_then(|id| wm.pins.get_mut(&id)) {
                p.status = *status;
                p.previous = *status;
                p.activated = *status != LOCATION_NOT_ACTIVE;
            }
        }
        wm.gui_status = gui_status;
        if let Some(map) = wm.map_tagged(primary) {
            wm.primary = map;
            self.refresh_player_pins();
        }
    }

    /// `SetWorldMapLocationStatus` (0x0066DA00): the first time a pin becomes active it is marked so and, unless the flash is
    /// suppressed, flashes; a changed status keeps the one before.
    pub fn set_world_map_location_status(&mut self, pin: u32, status: i32, suppress_flash: bool) {
        let Some(p) = self.interface.world_map.pins.get_mut(&pin) else {
            return;
        };
        if !p.activated && p.status != LOCATION_ACTIVE && status == LOCATION_ACTIVE {
            p.activated = true;
            if !suppress_flash {
                p.flash = true;
            }
        }
        if status != p.status {
            p.previous = p.status;
            p.status = status;
        }
    }

    /// The refresh `SetWorldMapPrimary` and `Secondary` run (0x00700A90): on the primary and then the secondary map, the first pin
    /// whose area is the current one becomes the player's pin; a map with none keeps its old pin. The current area is the hero's
    /// (the exe's module's current area; its tag compared, inferred).
    pub fn refresh_player_pins(&mut self) {
        let area = self
            .get(self.hero())
            .and_then(|h| self.get(h.area))
            .map(|a| a.tag.clone());
        let Some(area) = area else { return };
        let wm = &mut self.interface.world_map;
        for map in [wm.primary, wm.secondary] {
            let found = wm.maps.get(&map).and_then(|m| {
                m.pins
                    .iter()
                    .copied()
                    .find(|p| wm.pins.get(p).is_some_and(|p| p.def.area.eq_ignore_ascii_case(&area)))
            });
            if let (Some(pin), Some(m)) = (found, wm.maps.get_mut(&map)) {
                m.player = pin;
            }
        }
    }

    /// A click on a pin of the primary map: the module is sent `EVENT_TYPE_BEGIN_TRAVEL` (see the head). False where the pin is
    /// not one of the primary map's or is not active (the movie lets a click through on an active pin alone; inferred from the
    /// pins' states, as `gui_map.rs` had it).
    pub fn world_map_click(&mut self, tag: &str) -> bool {
        let wm = &self.interface.world_map;
        let Some(map) = wm.maps.get(&wm.primary) else {
            return false;
        };
        let Some((dest_id, dest)) = wm.primary_pins().find(|(_, p)| p.def.tag == tag) else {
            return false;
        };
        if dest.status != LOCATION_ACTIVE {
            return false;
        }
        let source = wm.pins.get(&map.player);
        let mut event = EventData::new(BEGIN_TRAVEL);
        event.creator = self.module();
        event.target = self.module();
        event.strings = vec![
            source.map(|p| p.def.area.clone()).unwrap_or_default(),
            dest.def.area.clone(),
            dest.def.waypoint.clone(),
        ];
        event.ints = vec![
            source.map_or(0, |p| p.def.terrain),
            dest.def.terrain,
            wm.maps.get(&dest.map).map_or(0, |m| m.kind),
        ];
        event.objects = vec![if source.is_some() { map.player } else { OBJECT_INVALID }];
        self.interface.world_map.travel.destination = dest_id;
        self.interface.world_map.travel.arrival = false;
        let at = self.now;
        self.queue(Queued {
            at,
            event,
            script: None,
        });
        true
    }

    /// The movie's `WorldMapPreTransitionMessage` (0x00700B90), which Paragon sends as soon as a travel is under way, there being
    /// no route to animate: state 1 asks for the area transition to the encounter, state 2 raises `EVENT_TYPE_WORLDMAP_PRETRANSITION`
    /// to the module. True where it did, and the screen is to close.
    pub fn world_map_pre_transition(&mut self) -> bool {
        let travel = &mut self.interface.world_map.travel;
        if travel.state == 0 || travel.started || travel.route_start.elapsed() < travel.route {
            return false;
        }
        travel.started = true;
        match travel.state {
            1 => self.area_transition = Some((travel.area.clone(), travel.waypoint.clone())),
            _ => {
                travel.arrival = true;
                let mut event = EventData::new(PRE_TRANSITION);
                event.creator = self.module();
                event.target = self.module();
                let at = self.now;
                self.queue(Queued {
                    at,
                    event,
                    script: None,
                });
            }
        }
        true
    }

    /// How far the route animation is, 0 to 1, while a travel is under way (for the screen's route and `WorldMap.GetAnimating`);
    /// `None` with no travel or once the pre-transition message was sent.
    pub fn travel_progress(&self) -> Option<f32> {
        let travel = &self.interface.world_map.travel;
        if travel.state == 0 || travel.started {
            return None;
        }
        let done = travel.route_start.elapsed().as_secs_f32() / travel.route.as_secs_f32().max(f32::EPSILON);
        Some(done.clamp(0.0, 1.0))
    }

    /// The loading mode ended (a change of the game mode from `GM_LOADING`): a travel that asked for its destination's area
    /// raises `EVENT_TYPE_WORLDMAP_POSTTRANSITION` (103) to the module, once. Where the engine raises it is not read (arrays.md
    /// lists it open); `sp_module_travel` answers it with the cutscenes owed on arriving (`WM_HandleCutscenesWOW`), so after the
    /// load is inferred.
    pub(crate) fn world_map_loaded(&mut self) {
        if !std::mem::take(&mut self.interface.world_map.travel.arrival) {
            return;
        }
        let mut event = EventData::new(POST_TRANSITION);
        event.creator = self.module();
        event.target = self.module();
        let at = self.now;
        self.queue(Queued {
            at,
            event,
            script: None,
        });
    }

    /// `WorldMapSwapMapsMessage` (0x00701240; by its name a swap of the primary and the secondary map, not read): the two change
    /// places, the screen showing the other. False where there is no secondary map.
    pub fn world_map_swap_maps(&mut self) -> bool {
        let wm = &mut self.interface.world_map;
        if !wm.maps.contains_key(&wm.secondary) {
            return false;
        }
        std::mem::swap(&mut wm.primary, &mut wm.secondary);
        true
    }

    /// The screen was closed (`WorldMapClosedMessage`, 0x00700610): the travel state is reset and `EVENT_TYPE_WORLD_MAP_CLOSED`
    /// raised to the module with `kind` as its int (the script reads 0 for a cancel, 1 for a travel).
    pub fn world_map_closed(&mut self, kind: i32) {
        self.interface.world_map.travel.state = 0;
        self.interface.world_map.open = false;
        let mut event = EventData::new(WORLD_MAP_CLOSED);
        event.creator = self.module();
        event.target = self.module();
        event.ints = vec![kind];
        let at = self.now;
        self.queue(Queued {
            at,
            event,
            script: None,
        });
    }
}

impl Functions<'_> {
    /// The world map's commands (arrays.md): `Ok(true)` where `command` was one. None fails for a wrong or missing object: it does
    /// nothing, as the exe's handlers.
    pub(crate) fn world_map_command(&mut self, command: u16, m: &mut Machine) -> Result<bool, String> {
        match command {
            753 => {
                let pin = m.pop_object()?;
                let status = m.pop_int()?;
                let suppress = m.pop_int()? != 0;
                self.world.set_world_map_location_status(pin, status, suppress);
            }
            754 => {
                let map = m.pop_object()?;
                let pin = m.pop_object()?;
                let wm = &mut self.world.interface.world_map;
                if wm.maps.get(&map).is_some_and(|m| m.pins.contains(&pin)) {
                    wm.maps.get_mut(&map).expect("checked").player = pin;
                }
            }
            755 | 756 => {
                let map = m.pop_object()?;
                let wm = &mut self.world.interface.world_map;
                let map = if wm.maps.contains_key(&map) {
                    map
                } else {
                    OBJECT_INVALID
                };
                if command == 755 {
                    wm.primary = map;
                } else {
                    wm.secondary = map;
                }
                self.world.refresh_player_pins();
            }
            752 => self.world.interface.world_map.gui_status = m.pop_int()?,
            757 => self.world.interface.world_map.open = true,
            387 => self.world.interface.world_map.open = false,
            600 => {
                let pin = m.pop_object()?;
                let id = m.pop_int()?;
                if let Some(p) = self.world.interface.world_map.pins.get_mut(&pin) {
                    p.name = u32::try_from(id).unwrap_or(NO_STRING);
                }
            }
            696 => {
                let area: Arc<str> = m.pop_string()?;
                let waypoint: Arc<str> = m.pop_string()?;
                let _source_override = m.pop_object()?; // only the route's start; no route is drawn
                let travel = &mut self.world.interface.world_map.travel;
                // A random encounter only when both are given.
                let encounter = !area.is_empty() && !waypoint.is_empty();
                travel.area = area.to_string();
                travel.waypoint = waypoint.to_string();
                travel.state = if encounter { 1 } else { 2 };
                travel.started = false;
                travel.arrival = false;
                travel.route_start = std::time::Instant::now();
                self.world.interface.world_map.open = true;
            }
            697 => {
                let wm = &mut self.world.interface.world_map;
                wm.travel.state = 2;
                wm.travel.started = false;
                wm.travel.route_start = std::time::Instant::now();
                wm.open = true;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{Op, Script};
    use crate::value::Value;

    fn def() -> Vec<MapDef> {
        let pin = |tag: &str, area: &str, state: i32, terrain: i32| PinDef {
            tag: tag.into(),
            name: 1,
            tooltip: 2,
            area: area.into(),
            waypoint: String::new(),
            terrain,
            icon: 0,
            state,
            x: 0,
            y: 0,
        };
        vec![MapDef {
            tag: "wm_wow".into(),
            kind: 1,
            pins: vec![
                pin("wml_wow_camp", "camp", 2, 3),
                pin("wml_wow_lothering", "lot100ar_lothering", 1, 4),
            ],
        }]
    }

    fn world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        w.add_world_maps(def());
        let ids = (
            w.by_tag("wm_wow", 0).unwrap(),
            w.by_tag("wml_wow_camp", 0).unwrap(),
            w.by_tag("wml_wow_lothering", 0).unwrap(),
        );
        (w, ids.0, ids.1, ids.2)
    }

    fn run(w: &mut World, ops: Vec<Op>) -> Vec<Value> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).unwrap();
        m.stack().to_vec()
    }

    #[test]
    fn maps_and_pins_are_objects_found_by_tag() {
        let (w, map, camp, lothering) = world();
        assert_eq!(w.get(map).unwrap().kind, ObjectType::Map);
        assert_eq!(w.get(camp).unwrap().kind, ObjectType::MapPatch);
        assert_eq!(w.interface.world_map.pins[&lothering].status, LOCATION_NOT_ACTIVE);
        assert_eq!(w.interface.world_map.pins[&camp].status, LOCATION_ACTIVE);
    }

    #[test]
    fn a_pin_flashes_only_the_first_time_it_becomes_active() {
        let (mut w, _, _, lothering) = world();
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, false);
        let p = &w.interface.world_map.pins[&lothering];
        assert_eq!((p.status, p.previous, p.flash, p.activated), (2, 1, true, true));
        w.interface.world_map.pins.get_mut(&lothering).unwrap().flash = false;
        w.set_world_map_location_status(lothering, 3, false);
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, false);
        let p = &w.interface.world_map.pins[&lothering];
        assert_eq!((p.status, p.previous, p.flash), (2, 3, false));
    }

    #[test]
    fn the_flash_can_be_suppressed() {
        let (mut w, _, _, lothering) = world();
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, true);
        let p = &w.interface.world_map.pins[&lothering];
        assert!(p.activated && !p.flash);
    }

    #[test]
    fn the_commands_set_the_pins_and_the_primary_map() {
        let (mut w, map, camp, lothering) = world();
        run(
            &mut w,
            vec![
                Op::Const(Value::Object(map)),
                Op::Action { command: 755, args: 1 },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(2)),
                Op::Const(Value::Object(lothering)),
                Op::Action { command: 753, args: 3 },
                Op::Const(Value::Object(camp)),
                Op::Const(Value::Object(map)),
                Op::Action { command: 754, args: 2 },
                Op::Const(Value::Object(lothering)),
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Action { command: 754, args: 2 },
                Op::Action { command: 757, args: 0 },
                Op::Retn,
            ],
        );
        let wm = &w.interface.world_map;
        assert_eq!(wm.primary, map);
        assert_eq!(wm.pins[&lothering].status, LOCATION_ACTIVE);
        assert_eq!(wm.maps[&map].player, camp);
        assert!(wm.open);
    }

    #[test]
    fn the_primary_map_takes_the_players_pin_from_the_current_area() {
        let (mut w, map, _, lothering) = world();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            [0.0; 3],
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.primary = map;
        w.refresh_player_pins();
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    #[test]
    fn a_click_sends_begin_travel_and_only_on_an_active_pin() {
        let (mut w, map, camp, lothering) = world();
        w.interface.world_map.primary = map;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        assert!(!w.world_map_click("wml_wow_lothering"), "not active");
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, false);
        assert!(w.world_map_click("wml_wow_lothering"));
        assert_eq!(w.interface.world_map.travel.destination, lothering);
        let sent = w.take_due_events_for_test();
        let e = sent.iter().find(|e| e.kind == BEGIN_TRAVEL).expect("event 91");
        assert_eq!(e.strings, ["camp", "lot100ar_lothering", ""]);
        assert_eq!(e.ints, [3, 4, 1]);
        assert_eq!(e.objects, [camp]);
    }

    #[test]
    fn travelling_ends_in_the_pre_transition() {
        let (mut w, ..) = world();
        // A straight travel: the module is told, once.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("".into())),
            Op::Const(Value::String("".into())),
            Op::Action { command: 696, args: 3 },
            Op::Retn,
        ];
        run(&mut w, script);
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.interface.world_map.open);
        assert!(!w.world_map_pre_transition(), "the route is still animating");
        assert!(w.travel_progress().is_some_and(|p| p < 1.0));
        w.interface.world_map.travel.route = std::time::Duration::ZERO;
        assert_eq!(w.travel_progress(), Some(1.0));
        assert!(w.world_map_pre_transition());
        assert!(!w.world_map_pre_transition(), "once");
        assert!(w.take_due_events_for_test().iter().any(|e| e.kind == PRE_TRANSITION));
        // An encounter: the area transition is asked for, and completing it travels on.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("start".into())),
            Op::Const(Value::String("ran100ar".into())),
            Op::Action { command: 696, args: 3 },
            Op::Retn,
        ];
        run(&mut w, script);
        assert_eq!(w.interface.world_map.travel.state, 1);
        w.interface.world_map.travel.route = std::time::Duration::ZERO;
        assert!(w.world_map_pre_transition());
        assert_eq!(w.area_transition, Some(("ran100ar".into(), "start".into())));
        run(&mut w, vec![Op::Action { command: 697, args: 0 }, Op::Retn]);
        assert_eq!(w.interface.world_map.travel.state, 2);
        w.interface.world_map.travel.route = std::time::Duration::ZERO;
        assert!(w.world_map_pre_transition());
        w.world_map_closed(1);
        assert_eq!(w.interface.world_map.travel.state, 0);
    }

    fn straight_travel(w: &mut World, area: &str, waypoint: &str) {
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String(waypoint.into())),
            Op::Const(Value::String(area.into())),
            Op::Action { command: 696, args: 3 },
            Op::Retn,
        ];
        run(w, script);
        w.interface.world_map.travel.route = std::time::Duration::ZERO;
        assert!(w.world_map_pre_transition());
        w.take_due_events_for_test();
    }

    #[test]
    fn the_post_transition_follows_the_destinations_load_once() {
        let (mut w, ..) = world();
        w.set_game_mode(9, true);
        straight_travel(&mut w, "", "");
        w.set_game_mode(1, false);
        assert!(w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION));
        w.set_game_mode(9, true);
        w.set_game_mode(1, false);
        assert!(
            !w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION),
            "once"
        );
    }

    #[test]
    fn an_encounters_area_load_raises_no_post_transition() {
        let (mut w, ..) = world();
        w.set_game_mode(9, true);
        straight_travel(&mut w, "ran100ar", "start");
        w.set_game_mode(1, false);
        assert!(!w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION));
    }

    #[test]
    fn the_maps_swap_when_there_is_a_secondary() {
        let (mut w, map, ..) = world();
        w.interface.world_map.primary = map;
        assert!(!w.world_map_swap_maps(), "no secondary");
        let other = w.add(ObjectType::Map, "wm_und", "wm_und", w.module(), [0.0; 3]);
        w.interface.world_map.maps.insert(
            other,
            Map {
                tag: "wm_und".into(),
                ..Map::default()
            },
        );
        w.interface.world_map.secondary = other;
        assert!(w.world_map_swap_maps());
        assert_eq!(
            (w.interface.world_map.primary, w.interface.world_map.secondary),
            (other, map)
        );
    }
}
