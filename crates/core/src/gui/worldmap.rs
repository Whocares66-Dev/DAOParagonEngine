//! The world map (issue #112): the engine's `WorldMap` and its maps and pins, which the scripts reach by tag and by id.
//!
//! Read in the GOG exe by lib-agent-2 (DAOLib `dev/script_commands/arrays.md`, "the world map", 2026-10-18) and, for the travel
//! event, here (0x007006F0 and its caller 0x00700CA0, read through Ghidra). A map is an object of type 19 (`OBJECT_TYPE_MAP`),
//! a pin, which the scripts call a location, one of type 17 (`OBJECT_TYPE_MAPPATCH`); both are made from the game's `.map` files
//! when the module loads (`sp_module_start` asks for `wm_wow` by tag, so they exist by then; that the module makes them from
//! every `.map` of the install is read: `CCModule::Load` calls `WorldMap::LoadMapResources` 0x00701990, which lists every MAP resource and makes
//! a `MapObject` of each it finds). The host gives their definitions (`MapDef`; a reader of the
//! format is core's), and every state lives here: the pins' statuses, the primary and secondary maps, the player's pin on each
//! map, the GUI status and the travel under way. The screen (paragon's `gui_map.rs`) draws these and asks for a travel.
//!
//! **Where the maps come from** (`WorldMap::LoadMapResources` `0x00701990`, DAOLib arrays.md, "Where the maps come from"): every
//! resource of type MAP the resource manager lists (`ECResMan::ResMan::ListNames`, the type `L"MAP"` and an empty prefix) becomes a map
//! object, and `WorldMap::MergeLoadedMaps` (`0x00701550`) copies its pins and connections into the live map of that name. Which sources
//! `ListNames` walks, and whether a name in several is listed once, is [I]; the host's `MapDef`s come as core reads them.
//!
//! **A click on a pin** (`WorldMap::BeginTravelFromAreaTransition` `0x00700CA0`, from `GameModeGUI::HandleMessage_AreaTransitionMessage`
//! `0x007180E0`; arrays.md, "The click's two arguments"): the message carries the source's AREA-TAG STRING (+4) and the destination's
//! PIN INDEX (+0x20). The source is the first pin of the primary map whose area string (the pin's +0x158) equals the string
//! (`0x007C5E30`, `0x004C0DE0`), else an empty `MapLocation` (id -1), sent all the same; the destination is the pin at that index of the
//! primary map's pins (`0x007C5EE0`; none past the end, and then nothing is sent). No pin's status is read (the movie gates a click to an
//! active pin on a map that is not read-only). Whether the string's case is told apart is [I] (`0x004C0DE0`: no case flag visible).
//! 0x007006F0 raises `EVENT_TYPE_BEGIN_TRAVEL` (91) to the module at
//! once (its target the module, its creator left invalid) with the strings (the source's area tag, the destination's area tag, the destination's waypoint override), the ints (the
//! source's terrain, the destination's terrain, the destination's map's world map number) and object 0, the source pin. The
//! module's script (`sp_module_travel`) takes it from there: it may ask for an encounter or a plot area transition, and ends
//! with `WorldMapStartTravelling`.
//!
//! **The travel** (`WorldMapStartTravelling`, 696, and `WorldMapCompleteRandomEncounter`, 697; arrays.md): a state, 0 none, 1 to a
//! random encounter's area, 2 to the destination. The movie then animates the route and sends `WorldMapPreTransitionMessage`:
//! state 1 asks for the area transition to the encounter's area and waypoint, state 2 raises `EVENT_TYPE_WORLDMAP_PRETRANSITION`
//! (92) to the module, which transitions to the area it stored. The message (`world_map_pre_transition`) comes at once: the movie
//! sends it at the click, as its animation of the route begins, so the area's load runs while
//! the route is drawn (DAOLib `dev/script_commands/arrays.md`, "A journey as the engine runs it"). The engine holds in step 7 of its
//! area load (0x006C91A0..0x006C9238), before POSTLOADEXIT, polling the movie's `GetTravelling` and `GetAnimating` with the game
//! paused: here the screen says so with `World::set_world_map_animating`, and the area's POSTLOADEXIT (39, 43) waits while it is
//! set and the world map is the load's screen and up (`set_world_map_load_screen`; `world_map_holds`, from `next_due_to`). `EVENT_TYPE_WORLDMAP_POSTTRANSITION` (103) has one raiser, 0x007008D0, called from
//! step 2 of the area-load machine (0x006C8EF0) on EVERY area load while `WorldMap` +0x100 is set (`world_map_area_load`): the
//! PreTransition handler sets it (`travelling`) and only `WorldMapClosed` clears it. `WorldMapSwapMapsMessage` (`world_map_swap_maps`)
//! swaps only when both maps are set. A pin's "activated once" flag is the save's field 16792. Not read: whether the movie's message
//! reaches the engine in the same frame.
//!
//! **Leaving a random encounter** (read here in the GOG exe, 2026-10-23; DAOLib `dev/script_commands/arrays.md`, "Leaving a random
//! encounter", d61f9ab): the encounter leg itself goes to the engine's own stored area and waypoint (+0xC8, +0xE4: state 1's
//! pre-transition, `travel.area` and `travel.waypoint` here), and the leg after it to the scripts' (state 2's event 92). The
//! encounter area's exit, reached by its collision and the transition popup (`Placeable_PromptAreaTransition`, not in combat or
//! a screen) (`wmt_rand_encounter_exit`,
//! `PLC_AT_DEST_AREA_TAG` "world_map", `PLC_AT_DEST_TAG` "rand") is the scripts' alone: `UT_DoAreaTransition` signals
//! `EVENT_TYPE_TRANSITION_TO_WORLD_MAP` (1005) to the module, an ordinary script event (no engine code was found reading it, [I]), and
//! `sp_module_travel` answers "rand" with `WorldMapCompleteRandomEncounter` (697, 0x00700A60): the travel state 2, notified, and
//! `OpenPrimaryWorldMap` (0x006FFF40), whose `SetFullScreenGUIMessage` opens scene 0x10 unless the GUI status is 0. The movie,
//! seeing the state change, draws the route before the encounter as travelled and sends the pre-transition, which in state 2
//! raises `EVENT_TYPE_WORLDMAP_PRETRANSITION` (92); `sp_module_travel` then transitions to the area and waypoint it stored at
//! `BEGIN_TRAVEL` (`WM_STORED_AREA`, `WM_STORED_WP`). The encounter area is left by that ordinary `DoAreaTransition`, under the
//! world map as the load's screen (0x006C6060: scene up and +0xA8 non-zero). **Every take-down of the world map's scene closes
//! it**: its `b` mask is 8 (0x0072ECE0 → `GUIScene` 0x00A55AC0, the mask at +0xA0), so `GUIWorldMap::Close` (0x0072EF40, slot 6, calling
//! `GUIScene`'s Close 0x00A55910) takes the CloseScreen branch (GUI system slot 0x48) and the movie is finished
//! (`FinishSceneFromGame`), whose `FinishScene` sends `WorldMapClosed`; that is so for a hide by message (0x0060FAF0), by the
//! load mode's leave (0x006C5A00 closes its scene +0x14C) and by `GameModeGUI`'s leave popping every full-screen scene
//! (0x007188C0 → GUI slot 0x40, 0x0060F240 → 0x0060F1E0 → `DragonAgeGUISystem::CloseScene` 0x00606650, which closes a scene
//! that is up). So the travel's state and +0x100 never outlive the
//! screen. The module hears 103 on each load made while travelling (above) and 75 at each close, delivered at once.
//!
//! **The route** the movie draws (read here in the GOG exe, 0x007C7720 and 0x007C70B0): `WorldMapStartTravelling` finds the
//! shortest way along the map file's trails from the party's pin to the destination and splits it at the random encounter
//! (`build_route`, `route`); the movie reads the two halves under `WorldMap.PrimaryMap.TravelPath*RandomEncounter`.

use crate::math::Vec3;
use crate::scripting::commands::names::{
    CLOSE_PRIMARY_WORLD_MAP, OPEN_PRIMARY_WORLD_MAP, SET_WORLD_MAP_GUI_STATUS, SET_WORLD_MAP_LOCATION_LOC_NAME,
    SET_WORLD_MAP_LOCATION_STATUS, SET_WORLD_MAP_PLAYER_LOCATION, SET_WORLD_MAP_PRIMARY, SET_WORLD_MAP_SECONDARY,
    WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER, WORLD_MAP_START_TRAVELLING,
};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::machine::Machine;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// script.ldf's `WM_LOCATION_*`: a pin's status.
pub const LOCATION_NOT_ACTIVE: i32 = 1;
pub const LOCATION_ACTIVE: i32 = 2;

/// script.ldf's `EVENT_TYPE_WORLD_MAP_CLOSED`, `EVENT_TYPE_BEGIN_TRAVEL` and `EVENT_TYPE_WORLDMAP_PRETRANSITION`.
const WORLD_MAP_CLOSED: i32 = 75;
pub(crate) const BEGIN_TRAVEL: i32 = 91;
const PRE_TRANSITION: i32 = 92;
/// `EVENT_TYPE_WORLDMAP_POSTTRANSITION`: raised to the module once the area a travel went to has loaded.
pub const POST_TRANSITION: i32 = 103;

/// A map's saved player pin and route: its tag, the area string of its player pin, the route's points before a random encounter
/// and after it (fields 16784, 16785, 16796, 16797).
pub type MapRoute = (String, String, Vec<(f32, f32)>, Vec<(f32, f32)>);

/// What a save keeps of the world map's pins besides their status and "activated once" flag: the pins whose flash was on, the
/// name a pin was given and the last pin clicked (`MapLocation::LoadFromSave` 0x007F7090 and `WorldMap::ReadFromSave`
/// 0x00701250). Empty for a save of Paragon's older JSON, which kept none.
#[derive(Clone, Debug, Default)]
pub struct SavedPinDetails {
    /// The map tag and pin tag of each pin whose saved flash byte (field 16789, 0x4195) is 1.
    pub flashing: Vec<(String, String)>,
    /// The map tag, pin tag and string reference of each pin saved with a name of non-empty text (field 16798, 0x419E).
    pub names: Vec<(String, String, u32)>,
    /// The map tag, pin tag and value of each pin saved with a non-zero `LastState` (field 16793, 0x4199).
    pub last_states: Vec<(String, String, i32)>,
    /// The last pin clicked (field 16791, 0x4197): the index the movie set at `WorldMap` +0xB8.
    pub last_pin_clicked: u32,
}

/// A string reference no entry has.
pub const NO_STRING: u32 = u32::MAX;

/// A map as the host reads it from its file.
#[derive(Clone, Debug, Default)]
pub struct MapDef {
    /// Its resource's name, as the resource manager lists it (`wide_open_world.map`; the map's +0x150).
    pub name: String,
    /// `MapMapParentResRef` (24012): the map whose pins and trails it adds to (`merge_loaded_maps`), empty for none.
    pub parent: String,
    pub tag: String,
    /// The world map number (`WM_*`, the row of `worldmaps`).
    pub kind: i32,
    pub pins: Vec<PinDef>,
    /// The trails between its pins (`MapTrailList`), the graph a route is found along.
    pub trails: Vec<TrailDef>,
}

/// A trail as the host reads it from its file: the tags of the pins at its ends (`MapTrailPin1Tag`, `MapTrailPin2Tag`) and its
/// points on the picture from the first to the second (`MapPointList`).
#[derive(Clone, Debug, Default)]
pub struct TrailDef {
    pub pins: (String, String),
    pub points: Vec<(i32, i32)>,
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
    /// Its resource's name (+0x150): which map is `WorldMap.FadeMap` is decided by it (0x00701B3B), not by the tag.
    pub name: String,
    pub tag: String,
    pub kind: i32,
    pub pins: Vec<u32>,
    /// The pin the party is at (+0x16C), `OBJECT_INVALID` for none.
    pub player: u32,
    pub trails: Vec<TrailDef>,
    /// The route being travelled (+0xFC and +0x118, made by 0x007C7720): its points up to a random encounter, the last of
    /// them the encounter's, and the points after it (all of them on a travel with no encounter). The movie reads them as
    /// `TravelPathBeforeRandomEncounter` and `TravelPathAfterRandomEncounter`.
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

/// A pin object's own values (arrays.md: status +0x88, the status before +0xA4, the flash +0x1A8, activated once +0x1B8).
#[derive(Clone, Debug)]
pub struct Pin {
    pub map: u32,
    pub def: PinDef,
    pub status: i32,
    pub previous: i32,
    /// `LastState` (+0x98): 0 from the constructor (0x007F7AE0), then what the Fade map's movie writes (a save's field 0x4199
    /// also, 0x007F7090).
    pub last_state: i32,
    /// Set when the pin became active the first time without the flash suppressed; the screen shows it.
    pub flash: bool,
    /// Whether the pin has been active (it never flashes again).
    pub activated: bool,
    /// The name `SetWorldMapLocationLocName` gave, else the file's.
    pub name: u32,
}

/// The travel state to a random encounter's area: `WorldMapPreTransitionMessage` compares the attribute with it at 0x00700BE8.
pub const TRAVEL_STATE_ENCOUNTER: u8 = 1;
/// The travel state to the destination, whose pre-transition raises the module's event: the compare at 0x00700C6F.
pub const TRAVEL_STATE_EVENT: u8 = 2;

/// The travel under way (`WorldMap` +0xA8, +0xB8, +0xC8, +0xE4, +0x100).
#[derive(Clone, Debug)]
pub struct Travel {
    /// 0 none, 1 to a random encounter's area, 2 to the destination.
    pub state: u8,
    pub destination: u32,
    pub area: String,
    pub waypoint: String,
    /// The pre-transition message has been sent for this state (the screen's driver tests it; the exe's handler does not).
    pub started: bool,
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
    /// `WorldMap` +0xB8, `WorldMap.LastClickedPinIndex`: the index of the pin the movie last sent a travel to (the save's field
    /// 16791, read at 0x00701445). [`Travel::destination`] is the pin it named when it was set.
    pub last_pin_clicked: u32,
    /// `WorldMap` +0x100 (`IsTravelInProgress` 0x006FFB20): set by the PreTransition handler (0x00700B90), cleared only by `WorldMapClosed` (0x00700610). While it
    /// is set every area load raises POSTTRANSITION (103).
    pub travelling: bool,
    /// The screen's movie is travelling its route (`GetTravelling`, asked by 0x0072EDC0): the area's load holds before its
    /// POSTLOADEXIT while it is set and the world map is the load's screen (`load_screen`). Set and cleared by the screen.
    pub animating: bool,
    /// The world map is the area load's screen and is up: `GameModeLoading` +0x14C is 0x10 and `GUIWorldMap` +0xBC is set, the
    /// two tests load step 7 makes before it asks the movie (0x006C91F2 and 0x006C9206). Told by the host's load screen each
    /// frame; never kept in a save.
    pub load_screen: bool,
    /// What the area load's step 7 last asked of the application's pause (`CClientExoApp::SetPaused` 0x005D6740), for the host
    /// to apply and take: `Some(true)` while the step holds on the world map's movie (0x006C922E, `SetPaused(1, 0)`),
    /// `Some(false)` as the step lets the load go on to POSTLOADEXIT (0x006C91E4 or 0x006C9242, `SetPaused(0, 0)`), which
    /// it does on every area load, whoever paused. Never kept in a save.
    pub step_pause: Option<bool>,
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
            },
            last_pin_clicked: 0,
            travelling: false,
            animating: false,
            load_screen: false,
            step_pause: None,
        }
    }
}

impl WorldMap {
    /// The map of a tag (`WorldMap::FindMapByName` 0x00700EB0, the first match; the saved primary and secondary are such names,
    /// `WorldMap::WriteToSave` 0x00700FE0, put back by `ApplyLoadedMaps` 0x00701120 as [`World::restore_world_map`] does).
    pub fn map_tagged(&self, tag: &str) -> Option<u32> {
        self.maps.iter().find(|(_, m)| m.tag == tag).map(|(id, _)| *id)
    }

    /// The pin of a tag on a map (`MapObject::FindPinByTag` 0x007C6110: the loop does not stop at a match, so of two pins with
    /// the tag it is the last).
    pub fn pin_tagged(&self, map: u32, tag: &str) -> Option<u32> {
        self.maps
            .get(&map)?
            .pins
            .iter()
            .rev()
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

    /// A map's `PlayerLocation.AreaTag` as the movie reads it: `MapObject::MapObject` (0x007C89F0) registers `PlayerLocation`
    /// on the map's player pin (+0x16C) and `MapLocation::MapLocation` (0x007F7AE0) registers the pin's `AreaTag` on its area
    /// string (+0x158). So it is the player pin's area, the one `SetWorldMapPlayerLocation` or `SetPlayerLocationByArea` last
    /// set, not the area the party is in: from an area no pin names (an interior: Arl Eamon's estate inside) it stays the
    /// last pin's, and the travel's source (`GameModeController.AreaTransition <it> <index>`, then `FindPinByString`
    /// 0x007C5E30) is a pin the scripts' target tables have a row for. Empty with no player pin.
    pub fn player_area(&self, map: &Map) -> String {
        self.pins
            .get(&map.player)
            .map(|p| p.def.area.clone())
            .unwrap_or_default()
    }
}

fn map_player(wm: &WorldMap, map: u32) -> u32 {
    wm.maps.get(&map).map_or(OBJECT_INVALID, |m| m.player)
}

/// The route from `start` to `dest` along the map's trails, as its points (0x007C70B0, read in the GOG exe): a shortest path
/// over the pins, searched from the destination, a trail's cost the count of its points. A pin's neighbours are its trails in
/// the file's order (0x007C5FF0 links both ends of each trail whose two tags are pins of the map); the open pin taken next is
/// the first by the map's order of the least distance (0x007C57E0), and a neighbour's distance is replaced only by a smaller
/// one (0x007C6480). The trails are then walked from the start, the route's tag at each step the far end of the trail taken
/// (0x007C7720). Pins are matched by tag (their +0x130, compared exactly: `FindPinIndexByTag` 0x007C5F40 and `ResolveRouteConnections` 0x007C5FF0 use the wide-string ==, 0x007C5FAF and 0x007C6072), the start by the first pin of its
/// tag (0x007C5F40). None where there is no start or no route; empty where the start is the destination.
fn route(map: &Map, pins: &BTreeMap<u32, Pin>, start: u32, dest: u32) -> Option<Vec<(f32, f32)>> {
    let tag = |id: u32| pins.get(&id).map(|p| p.def.tag.as_str());
    let index_of = |t: &str| map.pins.iter().position(|p| tag(*p).is_some_and(|o| o == t));
    let mut node = tag(start)?.to_owned();
    let start = index_of(&node)?;
    let dest = map.pins.iter().position(|p| *p == dest)?;
    let count = map.pins.len();
    // Each pin's (neighbour, trail, cost).
    let mut links: Vec<Vec<(usize, usize, u32)>> = vec![Vec::new(); count];
    for (i, trail) in map.trails.iter().enumerate() {
        if let (Some(a), Some(b)) = (index_of(&trail.pins.0), index_of(&trail.pins.1)) {
            let cost = trail.points.len() as u32;
            links[a].push((b, i, cost));
            links[b].push((a, i, cost));
        }
    }
    let mut dist = vec![0u32; count];
    let mut open = vec![false; count];
    let mut done = vec![false; count];
    let mut prev = vec![0usize; count];
    let mut via = vec![0usize; count];
    open[dest] = true;
    let mut at = dest;
    loop {
        let next = (0..count)
            .filter(|&i| open[i])
            .fold(None, |best: Option<usize>, i| match best {
                Some(b) if dist[i] >= dist[b] => Some(b),
                _ => Some(i),
            });
        let Some(next) = next else { break };
        open[next] = false;
        done[next] = true;
        at = next;
        if at == start {
            break;
        }
        for &(n, trail, cost) in &links[at] {
            let d = dist[at] + cost;
            if done[n] || (open[n] && d >= dist[n]) {
                continue;
            }
            (prev[n], via[n], dist[n], open[n]) = (at, trail, d, true);
        }
    }
    if at != start {
        return None;
    }
    let mut points = Vec::new();
    let mut i = start;
    while i != dest {
        let trail = &map.trails[via[i]];
        let place = |&(x, y): &(i32, i32)| (x as f32, y as f32);
        // The walk's trail test is the exact wide-string == as well (0x007C7899).
        if node == trail.pins.0 {
            points.extend(trail.points.iter().map(place));
            node.clone_from(&trail.pins.1);
        } else {
            points.extend(trail.points.iter().rev().map(place));
            node.clone_from(&trail.pins.0);
        }
        i = prev[i];
    }
    Some(points)
}

/// `WorldMap::MergeLoadedMaps` (0x00701550) over the maps as loaded (0x00701990, in the order listed): each map whose
/// parent (`MapMapParentResRef`, 24012, with ".map" put after it when not empty: 0x007C8E40) names a loaded map (0x00700F50:
/// the first whose resource name, +0x150, is that) is taken out of the list; when that map has no parent of its own (its
/// +0x148, the parent string's length, 0), the child's pins are first appended to the parent's, each given the parent's map
/// (0x007C9440: pin +0x70 from the parent's +4), and its trails added (0x007C87E0). A map whose parent is not loaded stays a map
/// of its own. A child whose parent has a parent of its own is taken out all the same, its pins lost. One pass, in order.
/// So an add-in's `gwb_wide_open_world.map` (parent `wide_open_world`) puts its pins on the campaign's world map. The parent
/// lookup ignores ASCII case (0x004C0A50 → 0x004C0350). DAOLib dev/script_commands/arrays.md, "How the maps load and
/// merge" (8cd8624).
pub fn merge_loaded_maps(mut maps: Vec<MapDef>) -> Vec<MapDef> {
    let named = |maps: &[MapDef], name: &str| maps.iter().position(|m| m.name.eq_ignore_ascii_case(name));
    let mut i = 0;
    while i < maps.len() {
        let parent = &maps[i].parent;
        let Some(j) = (!parent.is_empty())
            .then(|| named(&maps, &format!("{parent}.map")))
            .flatten()
        else {
            i += 1;
            continue;
        };
        if maps[j].parent.is_empty() {
            let child = std::mem::take(&mut maps[i]);
            let to = &mut maps[j];
            to.pins.extend(child.pins);
            to.trails.extend(child.trails);
        }
        maps.remove(i);
    }
    maps
}

impl World {
    /// Makes the maps and their pins as objects (the module's, so `GetObjectByTag` finds them), each pin at its file's status,
    /// once the loaded maps are merged into their parents ([`merge_loaded_maps`]).
    pub fn add_world_maps(&mut self, defs: Vec<MapDef>) {
        let module = self.module();
        for def in merge_loaded_maps(defs) {
            let map = self.add(ObjectType::Map, &def.tag, &def.tag, module, Vec3::ZERO);
            let mut pins = Vec::new();
            for p in def.pins {
                let id = self.add(ObjectType::MapPatch, &p.tag, &p.tag, module, Vec3::ZERO);
                let (status, name) = (p.state, p.name);
                self.interface.world_map.pins.insert(
                    id,
                    Pin {
                        map,
                        def: p,
                        status,
                        previous: status,
                        last_state: 0,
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
                    name: def.name,
                    tag: def.tag,
                    kind: def.kind,
                    pins,
                    player: OBJECT_INVALID,
                    trails: def.trails,
                    before: Vec::new(),
                    after: Vec::new(),
                },
            );
        }
    }

    /// Sets the statuses a save kept, by map tag and pin tag, and each pin's "activated once" flag (field 16792, the pin's +0x1B8,
    /// set at load by 0x007F7090) from `activated`, the pins that have it. With `None` (a save of Paragon's older JSON, which kept
    /// no flag) a pin that was not "not active" is taken as having been active, so it does not flash again. `secondary` is the
    /// map the toggle swaps to (`SavegameWorldmapSecondaryMap` 16782, which the load reads into `WorldMap` +0x78, 0x00701250;
    /// DAOLib dev/SAVES.md), null for "" or a tag of no map as the primary is (0x007013EB stores FindMapByName's result
    /// whatever it is). Both are set before any refresh; then the player pins are refreshed once for each that names a map,
    /// the primary first (`WorldMap::ApplyLoadedMaps` 0x00701120 runs `SetWorldMapPrimary` and `SetWorldMapSecondary`, 0x00700A90).
    ///
    /// `details` is the rest of what the load reads (0x007F7090 and 0x00701250): each saved pin's flash is set to its saved byte
    /// (0x007F71FE: on for the pins listed, off for the others in `pins`), its name where the saved text was non-empty
    /// (0x007F7151), its `LastState` (+0x98) from field 0x4199 (0x007F7198, sign-extended: the value listed, 0 for the
    /// others in `pins`), and the last pin clicked (0x00701445). The previous status (`Pin::previous`, +0xA4) is not written
    /// by the load: 0x007F7090 sets only the status (+0x88), so a pin keeps the previous status it was made with. Field 0x17 (the attribute at +4) is the engine's object id,
    /// which Paragon's own ids stand in for. The host's load of a save calls it, as `CCModule::ReadFromSave` 0x005FF8B0 calls
    /// `WorldMap::ReadFromSave` 0x00701250 (0x005FFB01) with the campaign's world map struct, when the module has a world map.
    pub fn restore_world_map(
        &mut self,
        primary: &str,
        secondary: &str,
        gui_status: i32,
        pins: &[(String, String, i32)],
        activated: Option<&[(String, String)]>,
        details: &SavedPinDetails,
    ) {
        let wm = &mut self.interface.world_map;
        for (map, pin, status) in pins {
            let id = wm.map_tagged(map).and_then(|m| wm.pin_tagged(m, pin));
            if let Some(p) = id.and_then(|id| wm.pins.get_mut(&id)) {
                p.status = *status;
                p.flash = details.flashing.iter().any(|(m, t)| m == map && t == pin);
                if let Some((.., name)) = details.names.iter().find(|(m, t, _)| m == map && t == pin) {
                    p.name = *name;
                }
                p.last_state = details
                    .last_states
                    .iter()
                    .find(|(m, t, _)| m == map && t == pin)
                    .map_or(0, |(.., state)| *state);
                p.activated = match activated {
                    Some(list) => list.iter().any(|(m, t)| m == map && t == pin),
                    None => *status != LOCATION_NOT_ACTIVE,
                };
            }
        }
        wm.gui_status = gui_status;
        wm.last_pin_clicked = details.last_pin_clicked;
        // Both attributes take what FindMapByName gives, null for a tag that names no map (0x007013A9 the primary, 0x007013EB
        // the secondary, each Set with the result whatever it is).
        wm.primary = wm.map_tagged(primary).unwrap_or(OBJECT_INVALID);
        wm.secondary = wm.map_tagged(secondary).unwrap_or(OBJECT_INVALID);
        // Then `WorldMap::ApplyLoadedMaps` 0x00701120 sets each non-null one again, the primary first, and each set refreshes
        // the player pins (0x0070118E SetWorldMapPrimary, 0x007011B5 SetWorldMapSecondary, both ending in RefreshPlayerPins).
        let (primary, secondary) = (wm.primary, wm.secondary);
        for map in [primary, secondary] {
            if map != OBJECT_INVALID {
                self.refresh_player_pins();
            }
        }
    }

    /// Each map's player pin and route as a save kept them (`MapObject`'s loader 0x007C7DD0, read here in the GOG exe), by map
    /// tag: the route's two lists (fields 16796 and 16797, the map's +0xFC and +0x118) replaced by the saved points, and the
    /// player pin (16785) the first pin of the map whose area string (+0x158) is the saved one (0x007C5D60, called whatever the
    /// string, so an empty one names a pin whose area is empty: 0x007C8114; none found, the map keeps its pin). A route list the
    /// save lacks arrives empty and replaces the map's (0x007C7F29 empties the array before reading the field). Call it before [`World::restore_world_map`], whose refresh then moves the primary map's pin to the
    /// current area's as before. The strings are compared exactly, case and all (0x004C0DE0: DAOLib 806d525).
    pub fn restore_world_map_routes(&mut self, maps: &[MapRoute]) {
        let wm = &mut self.interface.world_map;
        for (tag, player, before, after) in maps {
            let Some(id) = wm.map_tagged(tag) else { continue };
            let found = wm.maps[&id]
                .pins
                .iter()
                .copied()
                .find(|p| wm.pins.get(p).is_some_and(|p| p.def.area == *player));
            let map = wm.maps.get_mut(&id).expect("found by tag");
            map.before.clone_from(before);
            map.after.clone_from(after);
            if let Some(pin) = found {
                map.player = pin;
            }
        }
    }

    /// Each map's player pin and route as a save keeps them (`MapObject`'s saver, 0x007C61B0, its player pin at 0x007C638B..0x007C63AF): its tag, the area
    /// string of its player pin ("" for none: the field is not written) and the route's points before and after the encounter.
    pub fn world_map_routes(&self) -> Vec<MapRoute> {
        let wm = &self.interface.world_map;
        wm.maps
            .values()
            .map(|m| {
                let player = wm.pins.get(&m.player).map(|p| p.def.area.clone()).unwrap_or_default();
                (m.tag.clone(), player, m.before.clone(), m.after.clone())
            })
            .collect()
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
    /// whose area is the current one becomes the player's pin; a map with none keeps its old pin. The current area is the module's
    /// (`CCModule::CurrentArea` 0x005FE470, [`crate::game::party::selection::current_area`]), its tag (+0x180) compared as `MapObject::SetPlayerLocationByArea`
    /// (0x007C5D60) compares it with each pin's area string, `std::operator==`: exactly.
    pub fn refresh_player_pins(&mut self) {
        let area = crate::game::party::selection::current_area(self)
            .and_then(|a| self.get(a))
            .map(|a| a.tag.clone());
        let Some(area) = area else { return };
        let wm = &mut self.interface.world_map;
        for map in [wm.primary, wm.secondary] {
            let found = wm.maps.get(&map).and_then(|m| {
                m.pins
                    .iter()
                    .copied()
                    .find(|p| wm.pins.get(p).is_some_and(|p| p.def.area == area))
            });
            if let (Some(pin), Some(m)) = (found, wm.maps.get_mut(&map)) {
                m.player = pin;
            }
        }
    }

    /// The area transition message's two arguments (`0x00700CA0`, see the head): the source's area-tag string and the destination's
    /// pin index. The module is sent `EVENT_TYPE_BEGIN_TRAVEL` (see the head); false where there is no primary map or no pin at the
    /// index, and then nothing is sent. No status is checked.
    ///
    /// Only `GameModeGUI` takes the message: its one handler, 0x007180E0, is registered for that mode alone (0x00718A60, the only
    /// registration of the message's type 0x00C0859C), and the controller (0x00640080) offers a game message to the GUI system,
    /// which has none for it, and then to the current mode (+0x74). In any other mode (no full-screen screen up: explore, combat,
    /// a load, a cutscene) the message is dropped: no travel begins and nothing is set. False then.
    pub fn world_map_travel(&mut self, source_area: &str, index: usize) -> bool {
        Functions::new(self).world_map_travel(source_area, index)
    }

    /// [`World::world_map_travel`]'s own part: the checks and the travel's state, and the BEGIN_TRAVEL event it is to
    /// deliver, none where nothing is sent.
    fn begin_travel_event(&mut self, source_area: &str, index: usize) -> Option<EventData> {
        if self.game_mode_controller.mode() != GameMode::Gui {
            return None;
        }
        let wm = &self.interface.world_map;
        let map = wm.maps.get(&wm.primary)?;
        let (dest_id, dest) = map.pins.get(index).and_then(|id| wm.pins.get(id).map(|p| (*id, p)))?;
        // The first pin by its area string, compared exactly (`MapObject::FindPinByString` 0x007C5E30, the wide-string ==
        // at 0x007C5E8F), else an empty location.
        let source = wm.primary_pins().find(|(_, p)| p.def.area == source_area);
        // `WorldMap::RaiseBeginTravelEvent` 0x007006F0 stores only the target (+0x28, the module's id, 0x0070076A): the
        // creator stays the constructor's invalid object (0x0069BAC0), which the module's script reads as GetEventCreator.
        let mut event = EventData::new(BEGIN_TRAVEL);
        event.creator = OBJECT_INVALID;
        event.target = self.module();
        event.strings = vec![
            source.map(|(_, p)| p.def.area.clone()).unwrap_or_default(),
            dest.def.area.clone(),
            dest.def.waypoint.clone(),
        ];
        event.ints = vec![
            source.map_or(0, |(_, p)| p.def.terrain),
            dest.def.terrain,
            wm.maps.get(&dest.map).map_or(0, |m| m.kind),
        ];
        event.objects = vec![source.map_or(OBJECT_INVALID, |(id, _)| id)];
        // +0xB8, `WorldMap.LastClickedPinIndex`: the movie sets it (`MapPinIcon.PinClicked`'s SetValue) just before it sends the
        // message, and 0x007006F0 writes nothing into the WorldMap; the host's click carries the index, so it is set with it.
        self.interface.world_map.travel.destination = dest_id;
        self.interface.world_map.last_pin_clicked = index as u32;
        Some(event)
    }

    /// The primary map's route to the destination (0x007C7720(destination, encounter, override), which `WorldMapStartTravelling`
    /// (0x00665060 → 0x00700990) calls before it sets the travel's state; read here in the GOG exe). Both lists are cleared; the route starts from `start` (the override pin) or else the map's player
    /// pin, and its points (`route`) go into the list after the encounter. With an encounter the first k of the n points move to
    /// the list before it, k = rand() % (n - 2(n/3)) + n/3 + 1 (0x007C7AD8..0x007C7B86), so the encounter, the last of them, is met
    /// in the route's middle third; with no route its one point is halfway between the player pin and the destination
    /// (0x007C7B91.., the two pins' places times 0.5).
    fn build_route(&mut self, encounter: bool, start: u32) {
        let wm = &self.interface.world_map;
        let primary = wm.primary;
        let Some(map) = wm.maps.get(&primary) else { return };
        let dest = wm.travel.destination;
        let start = if wm.pins.contains_key(&start) {
            start
        } else {
            map.player
        };
        let mut after = route(map, &wm.pins, start, dest).unwrap_or_default();
        let mut before = Vec::new();
        if encounter {
            let n = after.len();
            if n > 0 {
                let third = n / 3;
                // The C runtime's rand() (called at 0x007C7AE3), modulo n less two thirds, plus a third and one
                // (`MapObject::BuildTravelPath` 0x007C7720).
                let k = (self.random.crt_rand() as usize) % (n - 2 * third) + third + 1;
                before = after.drain(..k).collect();
            } else {
                let wm = &self.interface.world_map;
                let place = |id: u32| wm.pins.get(&id).map(|p| (p.def.x as f32, p.def.y as f32));
                if let (Some(a), Some(b)) = (place(map_player(wm, primary)), place(dest)) {
                    before.push(((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5));
                }
            }
        }
        if let Some(map) = self.interface.world_map.maps.get_mut(&primary) {
            map.before = before;
            map.after = after;
        }
    }

    /// `ScriptBackend::ForScript_WorldMapCompleteRandomEncounter` 0x00700A60: the travel state set to 2 (`TRAVEL_STATE_EVENT`, the
    /// attribute at +0xA8, 0x00700A71) and notified (its slot +0x24, which the screen's driver hears as a fresh state:
    /// `started` cleared), then `OpenPrimaryWorldMap` (0x006FFF40, the tail jump at 0x00700A84). No check of a module here: its
    /// script command checks for one (0x006651AD), the pre-transition fallback (0x00700C48) does not.
    pub fn world_map_complete_random_encounter(&mut self) {
        let wm = &mut self.interface.world_map;
        wm.travel.state = TRAVEL_STATE_EVENT;
        wm.travel.started = false;
        wm.open = true;
    }

    /// The movie's `WorldMapPreTransitionMessage` (0x00700B90; the module's event is `WorldMap::RaisePreTransitionEvent` 0x00700830:
    /// a code 92 event, delivered at once, its target the module and its creator left invalid), which the screen sends at the click, as the route's animation
    /// begins (arrays.md): it sets `WorldMap` +0x100 (`travelling`); state 1 asks for the area transition to the encounter, state 2
    /// raises `EVENT_TYPE_WORLDMAP_PRETRANSITION` to the module, any other state nothing; no wait, no guard: every message acts (true
    /// always, the handler's `return 1`). State 1 with no module, or an area it has not, completes the encounter (state 2). The screen then holds
    /// the load with `set_world_map_animating` while its movie animates, and closes (`world_map_closed`) after the load.
    pub fn world_map_pre_transition(&mut self) -> bool {
        Functions::new(self).world_map_pre_transition()
    }

    /// [`World::world_map_pre_transition`]'s own part: the message's state; whether the pre-transition event is to be raised
    /// (state 2).
    fn pre_transition_state(&mut self) -> bool {
        // 0x00700BD9: +0x100 is set on every message, whatever the state and however often it comes; the screen's own
        // driver (`started`) is what sends it once, the exe's handler has no guard.
        let travel = &mut self.interface.world_map.travel;
        travel.started = true;
        let state = travel.state;
        let area = (travel.area.clone(), travel.waypoint.clone());
        self.interface.world_map.travelling = true;
        // The state read at 0x00700BE8: 1 asks for the area, 2 raises the event, any other does nothing.
        if state == TRAVEL_STATE_ENCOUNTER {
            // ForScript_DoAreaTransition (0x00600A40) through the module (0x00700C2B: no module goes to the fallback; the
            // area unknown to it answers false at 0x00700C46): the same lookup as command 745's.
            let module = self.get(self.module()).is_some();
            if module && self.module_has_area(&area.0) {
                self.area_transition = Some(area);
            } else {
                // WorldMapCompleteRandomEncounter (0x00700A60, called at 0x00700C48).
                self.world_map_complete_random_encounter();
            }
        }
        state == TRAVEL_STATE_EVENT // 0x00700C6F, the call at 0x00700C73
    }

    /// `WorldMap::RaisePreTransitionEvent` 0x00700830: `EVENT_TYPE_WORLDMAP_PRETRANSITION` (92, 0x0070088F) to the module,
    /// delivered at once (`AIMaster::DeliverNow` 0x0064AD80 at 0x007008AE: [`Functions::raise_pre_transition_event`]; here,
    /// with no script runner, left on the queue due now). Only the
    /// target is stored (+0x28, the module's id, 0x00700896): the creator stays the constructor's invalid object
    /// (0x0069BAC0), which the module's script reads as GetEventCreator. No arguments.
    pub fn raise_pre_transition_event(&mut self) {
        Functions::new(self).raise_pre_transition_event();
    }

    /// The screen's movie is travelling or animating its route, or has finished (`GetTravelling` or `GetAnimating`, polled by the
    /// engine's load step 7, 0x006C91A0..0x006C9238): the load's POSTLOADEXIT waits while it is set.
    pub fn set_world_map_animating(&mut self, animating: bool) {
        self.interface.world_map.animating = animating;
    }

    /// Whether the world map is the area load's screen and is up (`GameModeLoading` +0x14C is 0x10, `GUIWorldMap` +0xBC set), as the
    /// host's load screen says.
    pub fn set_world_map_load_screen(&mut self, up: bool) {
        self.interface.world_map.load_screen = up;
    }

    /// Whether the loading mode's scene (`GameModeLoading` +0x14C) is the world map's, 0x10, the test of the area load's step 2
    /// (`CMP dword ptr [EDI + 0x14c], 0x10` at 0x006C8FBA). Only `UseWorldMapAsScreen` (0x006C6060) makes it so, called by
    /// `SetLoadKind` (0x006C63F0) for the kinds 4, 5 and 7 ([`crate::gui::Interface::loading_world_map_asked`]; the kinds 2, 3 and 8
    /// set a scene of their own, and the steps' kind 6 leaves it), and only with the travel state (+0xA8) not 0
    /// (0x006C6092). Its other test, the world map's scene up (`GUIWorldMap` +0xBC, 0x006C6077), is the host's screen's:
    /// step 2 goes on only under `WorldMap` +0x100, which that scene's movie sets and every close of the scene clears
    /// ([`Self::world_map_closed`]), so the scene is up wherever this answer is acted on.
    pub fn loading_screen_is_world_map(&self) -> bool {
        self.interface.loading_world_map_asked && self.interface.world_map.travel.state != 0
    }

    /// Whether the area load holds this event: the area's POSTLOADEXIT (39, or 43 from a save) waits in step 7 (0x006C91F2..
    /// 0x006C9233) only while the load's screen is the world map (+0x14C == 0x10), its scene is up (`GUIWorldMap` +0xBC) and its
    /// movie answers that it is travelling (0x0072EDC0; no movie found answers done). The movie's answer is asked at every poll,
    /// never kept: here the last answer (`animating`) counts only while the first two hold, so a travel the screen never drew
    /// (or a screen gone) holds no load.
    pub(crate) fn world_map_holds(&self, kind: i32) -> bool {
        let wm = &self.interface.world_map;
        wm.load_screen && wm.animating && matches!(kind, 39 | 43)
    }

    /// Whether an area's load has come to its step 7 (0x006C91A0..0x006C9238), where the engine asks the movie and tells it the
    /// area is loaded (`AreaLoadedNotify`): its POSTLOADEXIT (39, or 43 from a save) is queued and the events before it
    /// (AREALOAD_SPECIAL 40 and PRELOADEXIT 38, or 41 and 42) have run.
    pub fn world_map_load_waits(&self) -> bool {
        (self.has_queued(39) && !self.has_queued(40) && !self.has_queued(38))
            || (self.has_queued(43) && !self.has_queued(41) && !self.has_queued(42))
    }

    /// The pause the area load's step 7 asks for (0x006C91A0..0x006C9247, read here in the GOG exe), told to the host through
    /// `step_pause`. The step first pauses while the area's resources are still loading (0x006C91D6; Paragon has loaded them
    /// by then) and else unpauses (0x006C91E4); then, with the world map the load's screen and up and its movie travelling
    /// (`world_map_holds`), it pauses and stays (0x006C922E, `SetPaused(1, 0)`), and otherwise unpauses (0x006C9242,
    /// `SetPaused(0, 0)`) and goes on to step 8, the load's POSTLOADEXIT. So every area load leaves the game unpaused, the
    /// pause `GameModeGUI`'s enter took for the world map (0x007187D0) included. `released` is the kind of the event just
    /// taken from the queue (none when none was due): POSTLOADEXIT (39, or 43 from a save) is the step let go.
    pub(crate) fn load_step_pause(&mut self, released: Option<i32>) {
        if matches!(released, Some(39 | 43)) {
            self.interface.world_map.step_pause = Some(false);
        } else if released.is_none() {
            let wm = &self.interface.world_map;
            if wm.load_screen && wm.animating && self.world_map_load_waits() {
                self.interface.world_map.step_pause = Some(true);
            }
        }
    }

    /// Step 2 of the area-load machine (0x006C8EF0 calls 0x007008D0 at 0x006C8FE1): on every area load while `WorldMap` +0x100 is set,
    /// with the world map the loading screen (the caller says so), `EVENT_TYPE_WORLDMAP_POSTTRANSITION` (103) goes to the module with
    /// no arguments, at once: `WorldMap::RaisePostTransitionEvent` 0x007008D0 hands it to the module's handler itself (the CALL at
    /// 0x00700973), with no queue. So it is raised on an encounter's area load too, and on the destination's. The host calls it
    /// before the area's AREALOAD_SPECIAL (step 3); with no script runner in the load's steps it is left on the queue due now, a
    /// delivery at once and not a queued event (`World::queue`), which the loading mode's frame delivers.
    pub fn world_map_area_load(&mut self) {
        if !self.interface.world_map.travelling {
            return;
        }
        let mut event = EventData::new(POST_TRANSITION);
        // Only the target is stored (0x00700936, `[ESI+0x28]`); the creator stays the constructor's invalid object, which the
        // module's script reads as GetEventCreator.
        event.target = self.module();
        let at = self.now;
        self.queue(Queued {
            at,
            event,
            script: None,
        });
    }

    /// `WorldMapSwapMapsMessage` (0x00701240, calling 0x00700E00): with both maps set, `SetPrimary` (the secondary's id) and then
    /// `SetSecondary` (the old primary's id), the ordinary setters with their refresh; with either null, nothing. False where nothing.
    pub fn world_map_swap_maps(&mut self) -> bool {
        let wm = &mut self.interface.world_map;
        if !wm.maps.contains_key(&wm.primary) || !wm.maps.contains_key(&wm.secondary) {
            return false;
        }
        std::mem::swap(&mut wm.primary, &mut wm.secondary);
        self.refresh_player_pins();
        true
    }

    /// The screen was closed (`WorldMapClosedMessage`, 0x00700610): the travel state is reset and `EVENT_TYPE_WORLD_MAP_CLOSED`
    /// raised to the module with `kind` as its int (the script reads 0 for a cancel, 1 for a travel).
    pub fn world_map_closed(&mut self, kind: i32) {
        Functions::new(self).world_map_closed(kind);
    }

    /// [`World::world_map_closed`]'s own part: the travel's state reset, and the event it is to deliver.
    fn world_map_closed_event(&mut self, kind: i32) -> EventData {
        self.interface.world_map.travel.state = 0;
        self.interface.world_map.travelling = false;
        // With the screen gone there is no movie to wait for.
        self.interface.world_map.animating = false;
        self.interface.world_map.open = false;
        let mut event = EventData::new(WORLD_MAP_CLOSED);
        event.creator = self.module();
        event.target = self.module();
        event.ints = vec![kind];
        event
    }
}

impl Functions<'_> {
    /// [`World::world_map_travel`] with the caller's script runner: BEGIN_TRAVEL (91) is delivered at once, the module's
    /// script run inside the call (`AIMaster::DeliverNow` 0x0064AD80, the CALL at 0x00700812 in
    /// `WorldMap::RaiseBeginTravelEvent` 0x007006F0), so the travel it starts is under way before the message's handler
    /// returns, with the world map up and the game paused under it. With no runner the event is left on the queue, due now.
    pub fn world_map_travel(&mut self, source_area: &str, index: usize) -> bool {
        let Some(event) = self.world.begin_travel_event(source_area, index) else {
            return false;
        };
        let module = self.world.module();
        self.run_event_script(module, event); // DeliverNow, CALL 0x00700812
        true
    }

    /// [`World::world_map_pre_transition`] with the caller's script runner: in state 2 the pre-transition event is delivered
    /// at once ([`Self::raise_pre_transition_event`]).
    pub fn world_map_pre_transition(&mut self) -> bool {
        if self.world.pre_transition_state() {
            self.raise_pre_transition_event();
        }
        true
    }

    /// `WorldMap::RaisePreTransitionEvent` (0x00700830): PRETRANSITION (92) to the module, delivered at once, the module's
    /// script run inside the call (`AIMaster::DeliverNow` 0x0064AD80, the CALL at 0x007008AE). With no runner it is left on
    /// the queue, due now.
    pub fn raise_pre_transition_event(&mut self) {
        let mut event = EventData::new(PRE_TRANSITION);
        event.creator = OBJECT_INVALID;
        event.target = self.world.module();
        let module = self.world.module();
        self.run_event_script(module, event); // DeliverNow, CALL 0x007008AE
    }

    /// [`World::world_map_closed`] with the caller's script runner: WORLD_MAP_CLOSED (75) is delivered at once, the
    /// module's script run inside the call (`AIMaster::DeliverNow` 0x0064AD80, the CALL at 0x007006C6 in
    /// `WorldMap::HandleMessage_WorldMapClosedMessage` 0x00700610). With no runner it is left on the queue, due now.
    pub fn world_map_closed(&mut self, kind: i32) {
        let event = self.world.world_map_closed_event(kind);
        let module = self.world.module();
        self.run_event_script(module, event); // DeliverNow, CALL 0x007006C6
    }

    /// The world map's commands (arrays.md): `Ok(true)` where `command` was one. None fails for a wrong or missing object: it does
    /// nothing, as the exe's handlers.
    pub(crate) fn world_map_command(&mut self, command: u16, m: &mut Machine, args: u8) -> Result<bool, String> {
        match command {
            // SetWorldMapLocationStatus 0x0066DC90 (over 0x0066DA00): the status, and the flash only the first time a pin becomes active.
            SET_WORLD_MAP_LOCATION_STATUS => {
                let pin = m.pop_object()?;
                let status = m.pop_int()?;
                // SETWORLDMAPLOCATIONSTATUS 0x0066DC90: the suppress-flash flag is popped for more than 2 arguments alone,
                // else FALSE (`CMP argc,2 / JLE` at 0x0066DCD2).
                let suppress = (if args > 2 { m.pop_int()? } else { 0 }) != 0;
                self.world.set_world_map_location_status(pin, status, suppress);
            }
            // SetWorldMapPlayerLocation 0x00664EF0: only a pin in that map's own pin list becomes its player pin.
            SET_WORLD_MAP_PLAYER_LOCATION => {
                let map = m.pop_object()?;
                let pin = m.pop_object()?;
                let wm = &mut self.world.interface.world_map;
                if wm.maps.get(&map).is_some_and(|m| m.pins.contains(&pin)) {
                    wm.maps.get_mut(&map).expect("checked").player = pin;
                }
            }
            // SetWorldMapPrimary 0x00664F50 (ForScript_SetWorldMapPrimary 0x00700D80) and SetWorldMapSecondary 0x00664F90 (ForScript_SetWorldMapSecondary 0x00700DB0, which takes -1 as none): the map by id (null when it is not a map), then the pins' refresh (0x00700A90).
            // A failed pop fails the script (-639). With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at
            // 0x00664F7A and 0x00664FBA): the object is popped and nothing is set or refreshed.
            SET_WORLD_MAP_PRIMARY | SET_WORLD_MAP_SECONDARY => {
                let map = m.pop_object()?;
                if self.world.get(self.world.module()).is_none() {
                    return Ok(true);
                }
                let wm = &mut self.world.interface.world_map;
                let map = if wm.maps.contains_key(&map) {
                    map
                } else {
                    OBJECT_INVALID
                };
                if command == SET_WORLD_MAP_PRIMARY {
                    wm.primary = map;
                } else {
                    wm.secondary = map;
                }
                self.world.refresh_player_pins();
            }
            // SetWorldMapGuiStatus 0x00664EB0 (ForScript_SetWorldMapGuiStatus 0x006FFB00, the attribute's setter): WorldMap +0x98 stored as given, no range check.
            // A failed pop fails the script (-639). With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at
            // 0x00664EDA): the int is popped and nothing is set.
            SET_WORLD_MAP_GUI_STATUS => {
                let status = m.pop_int()?;
                if self.world.get(self.world.module()).is_some() {
                    self.world.interface.world_map.gui_status = status;
                }
            }
            // OpenPrimaryWorldMap 0x00664FD0 (over 0x006FFF40): the full-screen GUI message for the WorldMap scene; no check of a primary map.
            // With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00664FDD): nothing is sent and the
            // command succeeds.
            OPEN_PRIMARY_WORLD_MAP => {
                if self.world.get(self.world.module()).is_some() {
                    self.world.interface.world_map.open = true;
                }
            }
            // ClosePrimaryWorldMap 0x00664FF0 (ForScript_ClosePrimaryWorldMap 0x006FFFF0): HideGUIScreenMessage("WorldMap").
            // With no module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00664FFD): nothing is sent and the
            // command succeeds.
            CLOSE_PRIMARY_WORLD_MAP => {
                if self.world.get(self.world.module()).is_some() {
                    self.world.interface.world_map.open = false;
                }
            }
            // SetWorldMapLocationLocName 0x006651C0: the pin's name attribute set to the string id, unchecked against the talk table.
            // The object is popped first, the int second; a failed pop fails the script (-639). The pin is taken by id as a map
            // location (`GetMapLocationById` 0x005D5A50: a type 17 object, else none and nothing is set, `JZ` at 0x00665232); no
            // module check. The id goes into a `LocString` as its bits (`LocString::LocString` 0x004D1C70 takes a uint): a
            // negative int is that id, not a refusal.
            SET_WORLD_MAP_LOCATION_LOC_NAME => {
                let pin = m.pop_object()?;
                let id = m.pop_int()?;
                if let Some(p) = self.world.interface.world_map.pins.get_mut(&pin) {
                    p.name = id as u32;
                }
            }
            // WorldMapStartTravelling 0x00665060: the area and waypoint strings, then the source pin (-1 when the call has two
            // arguments, its default put in `Functions::call`); a failed pop fails the script (-639). The pin is taken by id as a
            // map location (`GetMapLocationById` 0x005D5A50: a type 17 object, else none, `build_route`'s pin test), and
            // `WorldMap::StartTravelling` 0x00700990 runs with them on the module's world map. With no module there is no
            // world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x00665141): the arguments are popped and nothing else is done.
            WORLD_MAP_START_TRAVELLING => {
                let area: Arc<str> = m.pop_string()?;
                let waypoint: Arc<str> = m.pop_string()?;
                // WORLDMAPSTARTTRAVELLING 0x00665060: the source pin is popped for more than 2 arguments alone (`006650ff CMP
                // argc,2 / JLE`), else it stays -1 (set at 0x00665104), no pin.
                let source_override = if args > 2 { m.pop_object()? } else { OBJECT_INVALID };
                if self.world.get(self.world.module()).is_none() {
                    return Ok(true);
                }
                let travel = &mut self.world.interface.world_map.travel;
                // A random encounter only when both are given.
                let encounter = !area.is_empty() && !waypoint.is_empty();
                travel.area = area.to_string();
                travel.waypoint = waypoint.to_string();
                travel.state = if encounter { 1 } else { 2 };
                travel.started = false;
                self.world.interface.world_map.open = true;
                self.world.build_route(encounter, source_override);
            }
            // WorldMapCompleteRandomEncounter 0x006651A0 (over 0x00700A60): the travel state 2 and OpenPrimaryWorldMap. With no
            // module there is no world map (`GetWorldMap` 0x005D57E0 null, `JZ` at 0x006651AD): nothing is done and the command
            // succeeds.
            WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER => {
                if self.world.get(self.world.module()).is_some() {
                    self.world.world_map_complete_random_encounter();
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// The world map's image for a table row's `Map` text: `<text>_<client language>.dds`, and `<text>_en-us.dds` only where the
/// resource manager has no such resource (`MapObject::LoadFromResource` 0x007C8E40: the language string joined at 0x007C9019, the
/// fall back to "en-us" where `HasResource` answers false, 0x007C914F).
pub fn map_image_name(text: &str, language: &str, has: impl Fn(&str) -> bool) -> String {
    let named = format!("{text}_{language}.dds");
    if has(&named) {
        named
    } else {
        format!("{text}_{FALLBACK_LANGUAGE}.dds")
    }
}

/// The language a map image falls back to (0x007C914F, the string at the fall back's append).
pub const FALLBACK_LANGUAGE: &str = "en-us";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        OPEN_PRIMARY_WORLD_MAP, SET_WORLD_MAP_LOCATION_STATUS, SET_WORLD_MAP_PLAYER_LOCATION, SET_WORLD_MAP_PRIMARY,
        SET_WORLD_MAP_SECONDARY, WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER, WORLD_MAP_START_TRAVELLING,
    };
    /// `WM_GUI_STATUS_USE`: the world map's GUI status 2, travel by clicking a pin.
    const WM_GUI_STATUS_USE: i32 = 2;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;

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
            name: "wide_open_world.map".into(),
            parent: String::new(),
            tag: "wm_wow".into(),
            kind: 1,
            pins: vec![
                pin("wml_wow_camp", "camp", 2, 3),
                pin("wml_wow_lothering", "lot100ar_lothering", 1, 4),
                pin("wml_wow_redcliffe", "arl100ar_redcliffe_village", 2, 5),
            ],
            // Camp to Redcliffe is shorter by Lothering (3 + 2 points) than straight (10); the second trail is written from
            // Redcliffe's end.
            trails: vec![
                TrailDef {
                    pins: ("wml_wow_camp".into(), "wml_wow_lothering".into()),
                    points: vec![(1, 1), (2, 2), (3, 3)],
                },
                TrailDef {
                    pins: ("wml_wow_redcliffe".into(), "wml_wow_lothering".into()),
                    points: vec![(9, 9), (8, 8)],
                },
                TrailDef {
                    pins: ("wml_wow_camp".into(), "wml_wow_redcliffe".into()),
                    points: (0..10).map(|i| (i, 0)).collect(),
                },
            ],
        }]
    }

    /// #223: an add-in's map whose parent is loaded gives it its pins and trails and is no map of its own (0x00701550); one
    /// whose parent is a child itself is dropped with nothing given; one whose parent is not loaded stays its own.
    #[test]
    fn an_add_ins_map_merges_into_its_parent() {
        let mut maps = def();
        let pin = |tag: &str| PinDef {
            tag: tag.into(),
            ..maps[0].pins[0].clone()
        };
        let child = |name: &str, parent: &str, pins: Vec<PinDef>| MapDef {
            name: name.into(),
            parent: parent.into(),
            tag: name.trim_end_matches(".map").into(),
            kind: 1,
            pins,
            trails: vec![TrailDef {
                pins: ("a".into(), "b".into()),
                points: Vec::new(),
            }],
        };
        let keep = child(
            "gwb_wide_open_world.map",
            // The parent lookup ignores ASCII case (0x004C0350).
            "Wide_Open_World",
            vec![pin("wml_wow_base"), pin("wml_wow_base2")],
        );
        let grandchild = child("deeper.map", "gwb_wide_open_world", vec![pin("wml_lost")]);
        let orphan = child("orphan.map", "not_loaded", vec![pin("wml_orphan")]);
        // The child listed before its parent merges all the same: the parent is looked for over the whole list. The
        // grandchild, first, finds its parent still listed and is dropped; listed after it, it would find it gone (merged
        // and taken out) and stay a map of its own, as the exe's one pass in order does.
        let mut after = maps.clone();
        maps.insert(0, keep.clone());
        maps.insert(0, grandchild.clone());
        maps.push(orphan);
        after.insert(0, keep);
        after.push(grandchild);
        let tags = |m: &[MapDef]| m.iter().map(|m| m.tag.clone()).collect::<Vec<_>>();
        assert_eq!(tags(&merge_loaded_maps(after)), ["wm_wow", "deeper"]);
        let merged = merge_loaded_maps(maps);
        let tags: Vec<_> = merged.iter().map(|m| m.tag.as_str()).collect();
        assert_eq!(tags, ["wm_wow", "orphan"]);
        let pins: Vec<_> = merged[0].pins.iter().map(|p| p.tag.as_str()).collect();
        assert_eq!(
            pins,
            [
                "wml_wow_camp",
                "wml_wow_lothering",
                "wml_wow_redcliffe",
                "wml_wow_base",
                "wml_wow_base2"
            ]
        );
        assert_eq!(merged[0].trails.len(), 4);
        // In the world, the add-in's pins are the primary map's, found by tag.
        let mut w = World::default();
        w.add_world_maps(merged);
        let map = w.interface.world_map.map_tagged("wm_wow").unwrap();
        let base = w.by_tag("wml_wow_base", 0).unwrap();
        assert_eq!(w.interface.world_map.pins[&base].map, map);
        assert!(w.interface.world_map.maps[&map].pins.contains(&base));
        assert!(w.by_tag("wml_lost", 0).is_none());
    }

    #[test]
    fn the_route_is_the_shortest_along_the_trails() {
        let (mut w, map, camp, _) = world();
        let redcliffe = w.by_tag("wml_wow_redcliffe", 0).unwrap();
        let wm = &mut w.interface.world_map;
        wm.primary = map;
        wm.maps.get_mut(&map).unwrap().player = camp;
        wm.travel.destination = redcliffe;
        w.build_route(false, OBJECT_INVALID);
        let m = &w.interface.world_map.maps[&map];
        let p = |v: &[(i32, i32)]| v.iter().map(|&(x, y)| (x as f32, y as f32)).collect::<Vec<_>>();
        assert!(m.before.is_empty());
        assert_eq!(
            m.after,
            p(&[(1, 1), (2, 2), (3, 3), (8, 8), (9, 9)]),
            "the second trail walked backwards"
        );
        // An encounter is met in the middle third: of 5 points, after the 2nd to the 4th.
        // The split is the C runtime's rand() % (n - 2 (n / 3)) + n / 3 + 1 (0x007C7AE3), its own stream.
        let mut stream = w.random;
        stream.crt_rand(); // the split's one draw
        w.build_route(true, OBJECT_INVALID);
        let m = &w.interface.world_map.maps[&map];
        assert_eq!(w.random, stream, "the draw came from the C runtime's stream, once");
        assert!((2..=4).contains(&m.before.len()), "{}", m.before.len());
        assert_eq!(m.before.len() + m.after.len(), 5);
        // No route (the start is the destination): the encounter halfway between the player's pin and the destination.
        w.interface.world_map.travel.destination = camp;
        w.build_route(true, OBJECT_INVALID);
        let m = &w.interface.world_map.maps[&map];
        assert_eq!((m.before.len(), m.after.len()), (1, 0));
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

    fn add_area(w: &mut World, tag: &str) {
        let module = w.module();
        w.add(ObjectType::Area, tag, tag, module, Vec3::ZERO);
    }

    fn run(w: &mut World, ops: Vec<Op>) -> Vec<Value> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).unwrap();
        m.stack().to_vec()
    }

    /// `PlayerLocation.AreaTag` (0x007C89F0 registers PlayerLocation on +0x16C, 0x007F7AE0 the pin's AreaTag on +0x158):
    /// the player pin's area string, whatever area the party is in, and empty with no player pin (#522: from Arl Eamon's
    /// estate inside, which no pin names, the source stays the estate's exterior pin, which the target table has a row for).
    #[test]
    fn player_location_area_tag_0x007c89f0_is_the_player_pins_area_not_the_partys() {
        let (mut w, map, camp, _) = world();
        let wm = &w.interface.world_map;
        assert_eq!(wm.player_area(&wm.maps[&map]), "");
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        let wm = &w.interface.world_map;
        assert_eq!(wm.player_area(&wm.maps[&map]), "camp");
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

    /// 0x0066DA2C: a never-active pin that is not active, set active, is marked as having been active.
    #[test]
    fn set_status_0x0066da00_first_activation_marks_the_pin() {
        let (mut w, _, _, lothering) = world();
        assert!(!w.interface.world_map.pins[&lothering].activated);
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, false);
        let p = &w.interface.world_map.pins[&lothering];
        assert!(p.activated);
        assert_eq!(p.status, LOCATION_ACTIVE);
    }

    /// 0x0066DA44..0x0066DA46: on the first activation without the flag, the flash (+0x1A8) is set to 1.
    #[test]
    fn set_status_0x0066da00_first_activation_flashes() {
        let (mut w, _, _, lothering) = world();
        assert!(!w.interface.world_map.pins[&lothering].flash);
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, false);
        assert!(w.interface.world_map.pins[&lothering].flash);
    }

    /// 0x0066DA2C before the JNZ at 0x0066DA33: with the flag the pin is still marked, and its flash is left as it was.
    #[test]
    fn set_status_0x0066da00_suppressed_flash_still_marks_and_leaves_the_flash() {
        let (mut w, _, _, lothering) = world();
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, true);
        let p = &w.interface.world_map.pins[&lothering];
        assert!(p.activated && !p.flash, "marked, not flashed");

        let (mut w, _, _, lothering) = world();
        w.interface.world_map.pins.get_mut(&lothering).unwrap().flash = true;
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, true);
        let p = &w.interface.world_map.pins[&lothering];
        assert!(p.activated && p.flash, "an on flash is not cleared");
    }

    /// 0x0066DA10, 0x0066DA20, 0x0066DA25: no mark and no flash for a pin already marked, a pin already active, or a status
    /// other than active.
    #[test]
    fn set_status_0x0066da00_no_flash_unless_first_activation() {
        // Already marked, not active: set active, no flash.
        let (mut w, _, _, lothering) = world();
        w.interface.world_map.pins.get_mut(&lothering).unwrap().activated = true;
        w.set_world_map_location_status(lothering, LOCATION_ACTIVE, false);
        let p = &w.interface.world_map.pins[&lothering];
        assert_eq!((p.status, p.flash), (LOCATION_ACTIVE, false));

        // Already active but never marked: set active again, neither marked nor flashed.
        let (mut w, _, camp, _) = world();
        assert!(!w.interface.world_map.pins[&camp].activated);
        w.set_world_map_location_status(camp, LOCATION_ACTIVE, false);
        let p = &w.interface.world_map.pins[&camp];
        assert!(!p.activated && !p.flash);

        // A status other than active: neither marked nor flashed, but the status is set.
        let (mut w, _, _, lothering) = world();
        w.set_world_map_location_status(lothering, 3, false);
        let p = &w.interface.world_map.pins[&lothering];
        assert!(!p.activated && !p.flash);
        assert_eq!(p.status, 3);
    }

    /// 0x0066DA68 and the setter at 0x0066DA88: a changed status keeps the one before as the previous status.
    #[test]
    fn set_status_0x0066da00_a_change_keeps_the_previous_status() {
        let (mut w, _, camp, _) = world();
        w.set_world_map_location_status(camp, 3, false);
        let p = &w.interface.world_map.pins[&camp];
        assert_eq!((p.status, p.previous), (3, LOCATION_ACTIVE));
        w.set_world_map_location_status(camp, LOCATION_NOT_ACTIVE, false);
        let p = &w.interface.world_map.pins[&camp];
        assert_eq!((p.status, p.previous), (LOCATION_NOT_ACTIVE, 3));
    }

    /// The JZ at 0x0066DA57: the same status again changes neither the status nor the previous one.
    #[test]
    fn set_status_0x0066da00_the_same_status_keeps_the_previous() {
        let (mut w, _, camp, _) = world();
        w.interface.world_map.pins.get_mut(&camp).unwrap().previous = 7;
        w.set_world_map_location_status(camp, LOCATION_ACTIVE, false);
        let p = &w.interface.world_map.pins[&camp];
        assert_eq!((p.status, p.previous), (LOCATION_ACTIVE, 7));
    }

    #[test]
    fn the_commands_set_the_pins_and_the_primary_map() {
        let (mut w, map, camp, lothering) = world();
        run(
            &mut w,
            vec![
                Op::Const(Value::Object(map)),
                Op::Action {
                    command: SET_WORLD_MAP_PRIMARY,
                    args: 1,
                },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(2)),
                Op::Const(Value::Object(lothering)),
                Op::Action {
                    command: SET_WORLD_MAP_LOCATION_STATUS,
                    args: 3,
                },
                Op::Const(Value::Object(camp)),
                Op::Const(Value::Object(map)),
                Op::Action {
                    command: SET_WORLD_MAP_PLAYER_LOCATION,
                    args: 2,
                },
                Op::Const(Value::Object(lothering)),
                Op::Const(Value::Object(OBJECT_INVALID)),
                Op::Action {
                    command: SET_WORLD_MAP_PLAYER_LOCATION,
                    args: 2,
                },
                Op::Action {
                    command: OPEN_PRIMARY_WORLD_MAP,
                    args: 0,
                },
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
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.primary = map;
        w.refresh_player_pins();
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// 0x0070088F, 0x00700896, 0x007008A5: one event 92 (0x5C), its target (+0x28) and its receiver the module.
    #[test]
    fn raise_pre_transition_event_0x00700830_raises_one_event_92_to_the_module() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.raise_pre_transition_event();
        let sent = w.take_due_for_test();
        assert_eq!(sent.len(), 1);
        let (to, e) = &sent[0];
        assert_eq!(PRE_TRANSITION, 0x5C);
        assert_eq!(e.kind, PRE_TRANSITION);
        assert_eq!((*to, e.target), (w.module(), w.module()));
    }

    /// +0x24 is never written: the creator stays the constructor's invalid object (0x0069BB03), not the module.
    #[test]
    fn raise_pre_transition_event_0x00700830_leaves_the_creator_invalid() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.raise_pre_transition_event();
        let sent = w.take_due_events_for_test();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].creator, OBJECT_INVALID);
        assert_ne!(sent[0].creator, w.module());
    }

    /// 0x00700830 sets nothing on the event but its type and target: no ints, strings or objects.
    #[test]
    fn raise_pre_transition_event_0x00700830_carries_no_arguments() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.raise_pre_transition_event();
        let sent = w.take_due_events_for_test();
        let e = sent.iter().find(|e| e.kind == PRE_TRANSITION).expect("event 92");
        assert!(e.ints.is_empty() && e.strings.is_empty() && e.objects.is_empty());
    }

    /// `WorldMap::HandleMessage_WorldMapClosedMessage` (0x00700610) delivers WORLD_MAP_CLOSED with `AIMaster::DeliverNow`
    /// (0x0064AD80, the CALL at 0x007006C6), which runs the module's script before it returns, and `RaisePreTransitionEvent`
    /// (0x00700830, the CALL at 0x007008AE) its event the same way: with the game paused under the world map, where the
    /// frame drains nothing, the module's script has run when the message's handler returns, and nothing is left queued.
    #[test]
    fn deliver_now_0x0064ad80_runs_the_world_maps_events_inside_the_message_while_paused() {
        use crate::scripting::value::Value::{Int, String as Text};
        struct One(Arc<Script>);
        impl crate::scripting::events::Scripts for One {
            fn load(&mut self, _: &str) -> Option<Arc<Script>> {
                Some(self.0.clone())
            }
        }
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        let module = w.module();
        w.get_mut(module).unwrap().script = "module".into();
        // The module's script: PrintString("ran", FALSE).
        let ops = vec![
            Op::Const(Int(0)),
            Op::Const(Text(Arc::from("ran"))),
            Op::Action {
                command: crate::scripting::commands::names::PRINT_STRING,
                args: 2,
            },
            Op::Retn,
        ];
        let mut scripts = One(Arc::new(Script::assemble("module", ops)));
        assert!(w.set_paused(true));
        for closed in [false, true] {
            let mut f = Functions::new(&mut w);
            f.scripts = Some(&mut scripts);
            if closed {
                f.world_map_closed(1);
            } else {
                f.raise_pre_transition_event();
            }
            let printed = f.log.iter().filter(|line| line.contains("ran")).count();
            assert_eq!(printed, 1, "closed {closed}: the script ran inside the call");
            assert_eq!(w.queue_len(), 0, "closed {closed}: nothing is left queued");
        }
    }

    /// 0x007008AE: DeliverNow, at once: due now, and out while the world is held.
    #[test]
    fn raise_pre_transition_event_0x00700830_delivers_at_once() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.set_held(true);
        w.raise_pre_transition_event();
        let (to, q) = w.next_due_to().expect("delivered while held");
        assert_eq!((to, q.event.kind), (w.module(), PRE_TRANSITION));
        assert_eq!(q.at, w.now);
    }

    /// 0x00700B90 → 0x00700830 (0x00700C73): the message in state 2 raises the event, creator invalid; in state 1 or 0 none.
    #[test]
    fn raise_pre_transition_event_0x00700830_is_raised_by_the_message_in_state_2_alone() {
        for (state, raised) in [(TRAVEL_STATE_EVENT, true), (TRAVEL_STATE_ENCOUNTER, false), (0, false)] {
            let (mut w, ..) = world();
            add_area(&mut w, "enc_area");
            w.interface.world_map.travel.state = state;
            w.interface.world_map.travel.area = "enc_area".into();
            w.take_due_events_for_test();
            assert!(w.world_map_pre_transition());
            let sent = w.take_due_events_for_test();
            let pre: Vec<_> = sent.iter().filter(|e| e.kind == PRE_TRANSITION).collect();
            assert_eq!(pre.len(), usize::from(raised), "{state}");
            assert!(pre.iter().all(|e| e.creator == OBJECT_INVALID), "{state}");
        }
    }

    /// A click from `source` to the Lothering pin, in the GUI mode on the primary map: the one BEGIN_TRAVEL taken with the
    /// object it goes to.
    fn begin_travel(w: &mut World, source: &str) -> (u32, EventData) {
        let (map, lothering) = (
            w.by_tag("wm_wow", 0).unwrap(),
            w.by_tag("wml_wow_lothering", 0).unwrap(),
        );
        w.game_mode_controller.set_mode_for_test(GameMode::Gui);
        w.interface.world_map.primary = map;
        let index = w.interface.world_map.maps[&map]
            .pins
            .iter()
            .position(|p| *p == lothering)
            .unwrap();
        w.take_due_events_for_test();
        assert!(w.world_map_travel(source, index));
        let mut sent: Vec<_> = w
            .take_due_for_test()
            .into_iter()
            .filter(|(_, e)| e.kind == BEGIN_TRAVEL)
            .collect();
        assert_eq!(sent.len(), 1);
        sent.remove(0)
    }

    /// 0x00700763, 0x0070076A: event 91 (0x5B) to the module, only its target (+0x28) set; the creator stays the
    /// constructor's invalid object (0x0069BAC0).
    #[test]
    fn raise_begin_travel_event_0x007006f0_targets_the_module_with_no_creator() {
        let (mut w, ..) = world();
        let (to, e) = begin_travel(&mut w, "camp");
        assert_eq!(BEGIN_TRAVEL, 0x5B);
        assert_eq!((to, e.target), (w.module(), w.module()));
        assert_eq!(e.creator, OBJECT_INVALID);
    }

    /// 0x00700777..0x007007A5: string 0 the source's area (+0x158), 1 the destination's area, 2 the destination's waypoint
    /// override (+0x180).
    #[test]
    fn raise_begin_travel_event_0x007006f0_sends_the_areas_and_the_waypoint() {
        let (mut w, _, _, lothering) = world();
        w.interface.world_map.pins.get_mut(&lothering).unwrap().def.waypoint = "wp_gate".into();
        let (_, e) = begin_travel(&mut w, "camp");
        assert_eq!(e.strings, ["camp", "lot100ar_lothering", "wp_gate"]);
    }

    /// 0x007007B5..0x007007FC: int 0 the source's terrain (+0x84), int 1 the destination's, int 2 the destination's map's
    /// number (the map's +0x70).
    #[test]
    fn raise_begin_travel_event_0x007006f0_sends_the_terrains_and_the_map_number() {
        let (mut w, map, camp, lothering) = world();
        w.interface.world_map.pins.get_mut(&camp).unwrap().def.terrain = 5;
        w.interface.world_map.pins.get_mut(&lothering).unwrap().def.terrain = 6;
        w.interface.world_map.maps.get_mut(&map).unwrap().kind = 7;
        let (_, e) = begin_travel(&mut w, "camp");
        assert_eq!(e.ints, [5, 6, 7]);
    }

    /// 0x007007D7: object 0 the source pin's id, and no other object.
    #[test]
    fn raise_begin_travel_event_0x007006f0_sends_the_source_pin() {
        let (mut w, _, camp, _) = world();
        let (_, e) = begin_travel(&mut w, "camp");
        assert_eq!(e.objects, [camp]);
    }

    /// 0x00700812: DeliverNow, at once: due now, and out while the world is held.
    #[test]
    fn raise_begin_travel_event_0x007006f0_delivers_at_once() {
        let (mut w, map, _, lothering) = world();
        w.enter_mode(GameMode::Gui);
        w.interface.world_map.primary = map;
        let index = w.interface.world_map.maps[&map]
            .pins
            .iter()
            .position(|p| *p == lothering)
            .unwrap();
        w.take_due_events_for_test();
        w.set_held(true);
        assert!(w.world_map_travel("camp", index));
        let (to, q) = w.next_due_to().expect("delivered while held");
        assert_eq!((to, q.event.kind), (w.module(), BEGIN_TRAVEL));
        assert_eq!(q.at, w.now);
    }

    /// 0x00700CA0 → 0x007006F0: with no pin of the source's string the empty location (id -1) is sent all the same: string
    /// 0 empty, int 0 zero, object 0 invalid.
    #[test]
    fn raise_begin_travel_event_0x007006f0_sends_the_empty_location() {
        let (mut w, ..) = world();
        let (_, e) = begin_travel(&mut w, "nowhere");
        assert_eq!(e.strings[0], "");
        assert_eq!(e.ints[0], 0);
        assert_eq!(e.objects, [OBJECT_INVALID]);
        assert_eq!(e.creator, OBJECT_INVALID);
    }

    #[test]
    fn a_click_names_the_source_by_area_string_and_the_destination_by_index() {
        let (mut w, map, camp, lothering) = world();
        w.enter_mode(GameMode::Gui);
        w.interface.world_map.primary = map;
        // The player's pin is not the source: the string names it (here the pin of the other area).
        w.interface.world_map.maps.get_mut(&map).unwrap().player = lothering;
        let index = w.interface.world_map.maps[&map]
            .pins
            .iter()
            .position(|p| *p == lothering)
            .unwrap();
        // No status is read: the pin is not active and the click goes through.
        assert!(w.world_map_travel("camp", index));
        assert_eq!(w.interface.world_map.travel.destination, lothering);
        let sent = w.take_due_events_for_test();
        let e = sent.iter().find(|e| e.kind == BEGIN_TRAVEL).expect("event 91");
        assert_eq!(e.strings, ["camp", "lot100ar_lothering", ""]);
        assert_eq!(e.ints, [3, 4, 1]);
        assert_eq!(e.objects, [camp]);
        // A string no pin has: an empty location is sent all the same.
        assert!(w.world_map_travel("nowhere", index));
        let sent = w.take_due_events_for_test();
        let e = sent.iter().find(|e| e.kind == BEGIN_TRAVEL).expect("event 91");
        assert_eq!(e.strings, ["", "lot100ar_lothering", ""]);
        assert_eq!(e.ints[0], 0);
        assert_eq!(e.objects, [OBJECT_INVALID]);
        // An index past the end sends nothing.
        assert!(!w.world_map_travel("camp", 99));
        assert!(w.take_due_events_for_test().iter().all(|e| e.kind != BEGIN_TRAVEL));
    }

    #[test]
    fn the_travel_message_is_dropped_outside_the_gui_mode() {
        let (mut w, map, _, lothering) = world();
        w.interface.world_map.primary = map;
        let index = w.interface.world_map.maps[&map]
            .pins
            .iter()
            .position(|p| *p == lothering)
            .unwrap();
        // Explore (no screen up): GameModeGUI alone has a handler; nothing begins, nothing is set.
        w.enter_mode(GameMode::Explore);
        assert!(!w.world_map_travel("camp", index));
        assert!(w.take_due_events_for_test().iter().all(|e| e.kind != BEGIN_TRAVEL));
        assert_eq!(w.interface.world_map.travel.destination, OBJECT_INVALID);
        // A load (9): the same.
        w.game_mode_controller.set_mode_for_test(GameMode::Loading);
        assert!(!w.world_map_travel("camp", index));
        assert!(w.take_due_events_for_test().iter().all(|e| e.kind != BEGIN_TRAVEL));
        w.enter_mode(GameMode::Gui);
        assert!(w.world_map_travel("camp", index));
        assert!(w.take_due_events_for_test().iter().any(|e| e.kind == BEGIN_TRAVEL));
    }

    /// 0x00640080: the GUI system has no handler for the message, so it goes on to the current mode (+0x74); in GameModeGUI
    /// that mode's handler 0x007180E0 takes it and the travel begins, the destination and the clicked index set.
    #[test]
    fn handle_message_game_message_0x00640080_passes_what_the_gui_system_leaves_to_the_gui_mode() {
        let (mut w, map, _, lothering) = world();
        w.interface.world_map.primary = map;
        let index = w.interface.world_map.maps[&map]
            .pins
            .iter()
            .position(|p| *p == lothering)
            .unwrap();
        w.enter_mode(GameMode::Gui);
        assert!(w.world_map_travel("camp", index));
        assert_eq!(w.interface.world_map.travel.destination, lothering);
        assert_eq!(w.interface.world_map.last_pin_clicked, index as u32);
        let sent = w.take_due_events_for_test();
        assert_eq!(sent.iter().filter(|e| e.kind == BEGIN_TRAVEL).count(), 1);
    }

    /// 0x00640080: with no current mode (JZ 0x006400A6) or a mode with no handler for the message, it is dropped: no travel,
    /// no destination, no clicked index, and the sender is told nothing was done.
    #[test]
    fn handle_message_game_message_0x00640080_drops_the_message_with_no_mode_or_no_handler() {
        let (mut w, map, _, lothering) = world();
        w.interface.world_map.primary = map;
        let index = w.interface.world_map.maps[&map]
            .pins
            .iter()
            .position(|p| *p == lothering)
            .unwrap();
        for mode in [
            GameMode::Invalid,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Dialog,
            GameMode::Cutscene,
        ] {
            w.game_mode_controller.set_mode_for_test(mode);
            assert!(!w.world_map_travel("camp", index), "{mode:?}");
            assert!(
                w.take_due_events_for_test().iter().all(|e| e.kind != BEGIN_TRAVEL),
                "{mode:?}"
            );
            assert_eq!(w.interface.world_map.travel.destination, OBJECT_INVALID, "{mode:?}");
            assert_eq!(w.interface.world_map.last_pin_clicked, 0, "{mode:?}");
        }
    }

    /// `GameModeGUI::RegisterHandler_AreaTransitionMessage` 0x00718A60 registers 0x007180E0 on GameModeGUI's class info
    /// (0x00C085C8) for the message's type (0x00C0859C): in the GUI mode the message is taken and the travel begins.
    #[test]
    fn register_handler_area_transition_message_0x00718a60_the_gui_mode_takes_the_message() {
        let (mut w, map, _, lothering) = world();
        w.interface.world_map.primary = map;
        let index = w.interface.world_map.maps[&map]
            .pins
            .iter()
            .position(|p| *p == lothering)
            .unwrap();
        w.enter_mode(GameMode::Gui);
        w.take_due_events_for_test();
        assert!(w.world_map_travel("camp", index));
        assert_eq!(w.interface.world_map.travel.destination, lothering);
        assert_eq!(w.interface.world_map.last_pin_clicked, index as u32);
        let sent = w.take_due_events_for_test();
        assert_eq!(sent.iter().filter(|e| e.kind == BEGIN_TRAVEL).count(), 1);
    }

    /// 0x00718A60 is the message's only registration, on GameModeGUI alone: every other mode has no handler, and the
    /// message is dropped with nothing begun and nothing set.
    #[test]
    fn register_handler_area_transition_message_0x00718a60_no_other_mode_takes_the_message() {
        for mode in [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            let (mut w, map, _, lothering) = world();
            w.interface.world_map.primary = map;
            let index = w.interface.world_map.maps[&map]
                .pins
                .iter()
                .position(|p| *p == lothering)
                .unwrap();
            w.game_mode_controller.set_mode_for_test(mode);
            w.take_due_events_for_test();
            assert!(!w.world_map_travel("camp", index), "{mode:?}");
            assert_eq!(w.interface.world_map.travel.destination, OBJECT_INVALID, "{mode:?}");
            assert_eq!(w.interface.world_map.last_pin_clicked, 0, "{mode:?}");
            assert!(
                w.take_due_events_for_test().iter().all(|e| e.kind != BEGIN_TRAVEL),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn leaving_an_encounter_opens_the_map_to_travel_on() {
        let (mut w, ..) = world();
        // To the encounter: 696 with both strings, the pre-transition asks for the area; the load closes the screen.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("start".into())),
            Op::Const(Value::String("ran270ar".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        add_area(&mut w, "ran270ar");
        assert!(w.world_map_pre_transition());
        w.world_map_closed(1);
        w.take_due_events_for_test();
        assert!(!w.interface.world_map.open && w.interface.world_map.travel.state == 0);
        // The exit (sp_module_travel's answer to "rand"): state 2 and the map opened, the pre-transition then raises 92.
        run(
            &mut w,
            vec![
                Op::Action {
                    command: WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.interface.world_map.open);
        assert!(w.world_map_pre_transition());
        assert!(w.interface.world_map.travelling);
        assert!(w.take_due_events_for_test().iter().any(|e| e.kind == PRE_TRANSITION));
    }

    #[test]
    fn travelling_ends_in_the_pre_transition() {
        let (mut w, ..) = world();
        // A straight travel: the module is told, once, with no wait for a route.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("".into())),
            Op::Const(Value::String("".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.interface.world_map.open);
        assert!(!w.interface.world_map.travelling);
        assert!(w.world_map_pre_transition(), "no delay before the pre-transition");
        assert!(w.interface.world_map.travelling, "+0x100 set");
        // 0x00700BD9: no guard, a second message acts as the first did.
        assert!(w.world_map_pre_transition(), "every message acts");
        let raised = w
            .take_due_events_for_test()
            .iter()
            .filter(|e| e.kind == PRE_TRANSITION)
            .count();
        assert_eq!(raised, 2);
        // An encounter: the area transition is asked for, and completing it travels on.
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("start".into())),
            Op::Const(Value::String("ran100ar".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        assert_eq!(w.interface.world_map.travel.state, 1);
        add_area(&mut w, "ran100ar");
        assert!(w.world_map_pre_transition());
        assert_eq!(w.area_transition, Some(("ran100ar".into(), "start".into())));
        run(
            &mut w,
            vec![
                Op::Action {
                    command: WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.world_map_pre_transition());
        w.world_map_closed(1);
        assert_eq!(w.interface.world_map.travel.state, 0);
        assert!(!w.interface.world_map.travelling, "only WorldMapClosed clears +0x100");
    }

    /// WorldMapPreTransitionMessage 0x00700B90: state 1 asks the module for the area (0x00700C2B); one it has not goes to
    /// WorldMapCompleteRandomEncounter (0x00700C46, 0x00700C48): the state 2, the map open, no area transition. A state
    /// other than 1 or 2 (0x00700C6F) does nothing but set +0x100 (0x00700BD9).
    #[test]
    fn world_map_pre_transition_0x00700b90_falls_back_where_the_area_is_unknown() {
        let (mut w, ..) = world();
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String("start".into())),
            Op::Const(Value::String("nowhere".into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(&mut w, script);
        w.interface.world_map.open = false;
        assert!(w.world_map_pre_transition());
        assert!(w.area_transition.is_none());
        assert_eq!(w.interface.world_map.travel.state, 2);
        assert!(w.interface.world_map.open);
        assert!(
            w.take_due_events_for_test().is_empty(),
            "the event is the next message's"
        );
        // No travel: +0x100 and nothing else.
        let (mut w, ..) = world();
        assert!(w.world_map_pre_transition());
        assert!(w.interface.world_map.travelling);
        assert!(w.take_due_events_for_test().is_empty() && w.area_transition.is_none());
    }

    /// 0x00700B90 sets +0x100 (0x00700BD9) on every message, before it reads the state: in states 0, 1 and 2 alike.
    #[test]
    fn world_map_pre_transition_0x00700b90_sets_travelling_in_every_state() {
        for state in [0, TRAVEL_STATE_ENCOUNTER, TRAVEL_STATE_EVENT] {
            let (mut w, ..) = world();
            w.interface.world_map.travel.state = state;
            assert!(!w.interface.world_map.travelling);
            w.world_map_pre_transition();
            assert!(w.interface.world_map.travelling, "{state}");
        }
    }

    /// 0x00700B90 in state 1 with an area the module has: `ForScript_DoAreaTransition` (0x00600A40, CALL at 0x00700C3F) is
    /// asked for the stored area and waypoint (+0xC8, +0xE4), the state stays 1, the map is not reopened and no event is
    /// raised.
    #[test]
    fn world_map_pre_transition_0x00700b90_state_1_transitions_to_the_stored_area() {
        let (mut w, ..) = world();
        add_area(&mut w, "enc_area");
        w.take_due_events_for_test();
        let wm = &mut w.interface.world_map;
        wm.travel.state = TRAVEL_STATE_ENCOUNTER;
        wm.travel.area = "enc_area".into();
        wm.travel.waypoint = "enc_wp".into();
        wm.open = false;
        w.world_map_pre_transition();
        assert_eq!(w.area_transition, Some(("enc_area".to_owned(), "enc_wp".to_owned())));
        assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_ENCOUNTER);
        assert!(!w.interface.world_map.open);
        assert!(w.take_due_events_for_test().is_empty());
    }

    /// 0x00700B90 in state 1 with an area the module lacks (0x00600A40 answers false, 0x00700C46): the encounter is
    /// completed (0x00700A60 at 0x00700C4A): state 2, the map up, no transition and no event 92 in this message.
    #[test]
    fn world_map_pre_transition_0x00700b90_state_1_unknown_area_completes_the_encounter() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        let wm = &mut w.interface.world_map;
        wm.travel.state = TRAVEL_STATE_ENCOUNTER;
        wm.travel.area = "nowhere".into();
        wm.travel.waypoint = "wp".into();
        wm.open = false;
        w.world_map_pre_transition();
        assert!(w.area_transition.is_none());
        assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_EVENT);
        assert!(w.interface.world_map.open);
        assert!(w.take_due_events_for_test().is_empty());
    }

    /// 0x00700B90 in state 1 with no module (`GetModule` null, `JZ` at 0x00700C2B): the encounter is completed, even for an
    /// area that exists as an object.
    #[test]
    fn world_map_pre_transition_0x00700b90_state_1_without_a_module_completes_the_encounter() {
        let (mut w, ..) = world();
        add_area(&mut w, "enc_area");
        w.interface.world_map.travel.state = TRAVEL_STATE_ENCOUNTER;
        w.interface.world_map.travel.area = "enc_area".into();
        let module = w.module();
        w.destroy(module);
        w.world_map_pre_transition();
        assert!(w.area_transition.is_none());
        assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_EVENT);
        assert!(w.interface.world_map.open);
    }

    /// 0x00700B90 in state 2 (0x00700C6F) raises event 92 to the module (0x00700830 at 0x00700C73) and asks no transition,
    /// even with a stored area the module has.
    #[test]
    fn world_map_pre_transition_0x00700b90_state_2_raises_the_event_alone() {
        let (mut w, ..) = world();
        add_area(&mut w, "enc_area");
        w.take_due_events_for_test();
        w.interface.world_map.travel.state = TRAVEL_STATE_EVENT;
        w.interface.world_map.travel.area = "enc_area".into();
        w.world_map_pre_transition();
        let module = w.module();
        let sent = w.take_due_for_test();
        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].0, sent[0].1.kind), (module, PRE_TRANSITION));
        assert!(w.area_transition.is_none());
        assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_EVENT);
    }

    /// 0x00700B90 in a state neither 1 nor 2 (`JNZ` at 0x00700C6F): nothing beyond +0x100.
    #[test]
    fn world_map_pre_transition_0x00700b90_another_state_does_nothing_more() {
        for state in [0, 3] {
            let (mut w, ..) = world();
            add_area(&mut w, "enc_area");
            w.take_due_events_for_test();
            w.interface.world_map.travel.state = state;
            w.interface.world_map.travel.area = "enc_area".into();
            w.interface.world_map.open = false;
            w.world_map_pre_transition();
            assert!(w.area_transition.is_none(), "{state}");
            assert_eq!(w.interface.world_map.travel.state, state);
            assert!(!w.interface.world_map.open, "{state}");
            assert!(w.take_due_events_for_test().is_empty(), "{state}");
        }
    }

    /// 0x00700B90 answers 1 (`MOV AL, 1` at 0x00700C78) whatever the state and whatever came of it.
    #[test]
    fn world_map_pre_transition_0x00700b90_always_answers_handled() {
        for state in [0, TRAVEL_STATE_ENCOUNTER, TRAVEL_STATE_EVENT, 3] {
            let (mut w, ..) = world();
            w.interface.world_map.travel.state = state;
            assert!(w.world_map_pre_transition(), "{state}");
        }
    }

    /// 0x00700B90 has no guard of its own: each message in state 2 raises its own event 92.
    #[test]
    fn world_map_pre_transition_0x00700b90_acts_on_each_message() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.interface.world_map.travel.state = TRAVEL_STATE_EVENT;
        w.world_map_pre_transition();
        w.world_map_pre_transition();
        let sent = w.take_due_events_for_test();
        assert_eq!(sent.iter().filter(|e| e.kind == PRE_TRANSITION).count(), 2);
    }

    /// The world ready for `WorldMapStartTravelling`: the primary map set, the party at the camp, Redcliffe the destination.
    /// Gives the world, the map, the camp, Lothering and Redcliffe.
    fn ready_to_travel() -> (World, u32, u32, u32, u32) {
        let (mut w, map, camp, lothering) = world();
        let redcliffe = w.by_tag("wml_wow_redcliffe", 0).unwrap();
        let wm = &mut w.interface.world_map;
        wm.primary = map;
        wm.maps.get_mut(&map).unwrap().player = camp;
        wm.travel.destination = redcliffe;
        (w, map, camp, lothering, redcliffe)
    }

    /// Runs `WorldMapStartTravelling` with `args` arguments, the cells given bottom first (the last is the first popped),
    /// and gives the stack the script leaves, or its error.
    fn start_travelling(w: &mut World, cells: Vec<Value>, args: u8) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: WORLD_MAP_START_TRAVELLING,
            args,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    fn points(v: &[(i32, i32)]) -> Vec<(f32, f32)> {
        v.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
    }

    /// The route from the camp to Redcliffe by Lothering, as the trails of `def` give it.
    const CAMP_TO_REDCLIFFE: [(i32, i32); 5] = [(1, 1), (2, 2), (3, 3), (8, 8), (9, 9)];

    /// 0x00665060: the first string popped (0x006650B8) is the area, the second (0x006650F0) the waypoint, given to
    /// StartTravelling in that order (0x00665149, 0x0066514D), which stores them as the travel's.
    #[test]
    fn world_map_start_travelling_0x00665060_pops_the_area_then_the_waypoint() {
        let (mut w, ..) = ready_to_travel();
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp_start".into()),
            Value::String("ran100ar".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        let travel = &w.interface.world_map.travel;
        assert_eq!(travel.area, "ran100ar");
        assert_eq!(travel.waypoint, "wp_start");
    }

    /// 0x00665060: with two arguments (`CMP argc,2 / JLE` at 0x006650FF) no third cell is popped (a pin lying under the
    /// strings stays on the stack) and the pin is -1 (0x00665104): the route starts from the map's player pin.
    #[test]
    fn world_map_start_travelling_0x00665060_with_two_arguments_starts_from_the_players_pin() {
        let (mut w, map, _, lothering, _) = ready_to_travel();
        let under = Value::Object(lothering);
        let cells = vec![under.clone(), Value::String("".into()), Value::String("".into())];
        let stack = start_travelling(&mut w, cells, 2).expect("two arguments are a whole call");
        assert_eq!(stack, [under], "the cell under the strings is not popped");
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, 2);
        assert!(wm.open);
        assert_eq!(wm.maps[&map].after, points(&CAMP_TO_REDCLIFFE));
        assert!(wm.maps[&map].before.is_empty());
    }

    /// 0x00665060: a third argument is popped (0x00665119) and resolved by GetMapLocationById (0x005D5A50): a pin (type
    /// 0x11, 0x005D5A7F) is the route's start; a map's id, an id of no object or -1 gives no location, and the route starts
    /// from the player's pin as with none.
    #[test]
    fn world_map_start_travelling_0x00665060_starts_from_the_third_argument_only_when_it_is_a_pin() {
        let (_, map, _, lothering, _) = ready_to_travel();
        let from_lothering = points(&[(8, 8), (9, 9)]);
        let from_player = points(&CAMP_TO_REDCLIFFE);
        for (id, after) in [
            (lothering, &from_lothering),
            (map, &from_player),
            (12345, &from_player),
            (OBJECT_INVALID, &from_player),
        ] {
            let (mut w, ..) = ready_to_travel();
            let cells = vec![Value::Object(id), Value::String("".into()), Value::String("".into())];
            let stack = start_travelling(&mut w, cells, 3).unwrap();
            assert!(stack.is_empty(), "the third argument is popped");
            assert_eq!(&w.interface.world_map.maps[&map].after, after, "{id}");
        }
    }

    /// 0x00665060: a failed pop, of either string or of the object of a three-argument call, fails the script (-0x27F at
    /// 0x006650DF) before StartTravelling: the travel's strings and state stay and the map is not opened.
    #[test]
    fn world_map_start_travelling_0x00665060_a_failed_pop_travels_nowhere() {
        let calls = [
            // The area is an int.
            vec![Value::Object(OBJECT_INVALID), Value::String("wp".into()), Value::Int(1)],
            // The waypoint is an int.
            vec![
                Value::Object(OBJECT_INVALID),
                Value::Int(1),
                Value::String("ran100ar".into()),
            ],
            // The pin is an int.
            vec![
                Value::Int(1),
                Value::String("wp".into()),
                Value::String("ran100ar".into()),
            ],
        ];
        for cells in calls {
            let (mut w, map, ..) = ready_to_travel();
            assert!(start_travelling(&mut w, cells.clone(), 3).is_err(), "{cells:?}");
            let wm = &w.interface.world_map;
            assert_eq!(wm.travel.state, 0, "{cells:?}");
            assert!(wm.travel.area.is_empty() && wm.travel.waypoint.is_empty(), "{cells:?}");
            assert!(!wm.open, "{cells:?}");
            assert!(
                wm.maps[&map].before.is_empty() && wm.maps[&map].after.is_empty(),
                "{cells:?}"
            );
        }
    }

    /// 0x00665060 → StartTravelling 0x00700990: both strings non-empty make an encounter (state 1, +0xDC and +0xF8 at
    /// 0x007009B5..0x007009C5); either empty, state 2 to the destination; the map is opened either way.
    #[test]
    fn world_map_start_travelling_0x00665060_an_encounter_needs_both_strings() {
        for (area, waypoint, state) in [("ran100ar", "wp", 1), ("ran100ar", "", 2), ("", "wp", 2), ("", "", 2)] {
            let (mut w, map, ..) = ready_to_travel();
            let cells = vec![
                Value::Object(OBJECT_INVALID),
                Value::String(waypoint.into()),
                Value::String(area.into()),
            ];
            assert!(start_travelling(&mut w, cells, 3).is_ok());
            let wm = &w.interface.world_map;
            assert_eq!(wm.travel.state, state, "{area:?} {waypoint:?}");
            assert!(wm.open);
            // An encounter splits the route at it; a straight travel leaves it whole.
            let m = &wm.maps[&map];
            assert_eq!(m.before.len() + m.after.len(), CAMP_TO_REDCLIFFE.len());
            assert_eq!(m.before.is_empty(), state == 2, "{area:?} {waypoint:?}");
            // A map already up stays up (0x00700A45).
            let cells = vec![Value::String(waypoint.into()), Value::String(area.into())];
            assert!(start_travelling(&mut w, cells, 2).is_ok());
            assert!(w.interface.world_map.open);
        }
    }

    /// `WorldMap::StartTravelling` (0x00700990) stores both strings as given (`wstring::operator=` into +0xC8 at 0x007009A0
    /// and +0xE4 at 0x007009B0), whether empty or not: a later call replaces an earlier one's.
    #[test]
    fn start_travelling_0x00700990_stores_the_strings_over_the_earlier_ones() {
        let (mut w, ..) = ready_to_travel();
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp_a".into()),
            Value::String("ran100ar".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("".into()),
            Value::String("".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        let travel = &w.interface.world_map.travel;
        assert_eq!((travel.area.as_str(), travel.waypoint.as_str()), ("", ""));
        assert_eq!(travel.state, TRAVEL_STATE_EVENT);
    }

    /// 0x00700990 builds the route to the destination it holds (+0xB8, read at 0x007009E4 for `BuildTravelPath` 0x007C7720),
    /// not to a fixed pin: with Lothering the destination the route ends there.
    #[test]
    fn start_travelling_0x00700990_routes_to_the_stored_destination() {
        let (mut w, map, camp, lothering, _) = ready_to_travel();
        w.interface.world_map.travel.destination = lothering;
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("".into()),
            Value::String("".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        let wm = &w.interface.world_map;
        let expected = route(&wm.maps[&map], &wm.pins, camp, lothering).expect("a trail joins them");
        assert!(!expected.is_empty());
        assert_ne!(expected, points(&CAMP_TO_REDCLIFFE));
        assert_eq!(wm.maps[&map].after, expected);
        assert!(wm.maps[&map].before.is_empty());
    }

    /// 0x00700990 passes its encounter flag (BL, 0x007009D1) to `BuildTravelPath` (0x007C7720): an encounter's route is the
    /// whole route split in two, the encounter in its middle third (k = rand() % (n - 2(n/3)) + n/3 + 1 of the n points
    /// before it).
    #[test]
    fn start_travelling_0x00700990_an_encounter_splits_the_route_in_its_middle_third() {
        let (mut w, map, ..) = ready_to_travel();
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp".into()),
            Value::String("ran100ar".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        let m = &w.interface.world_map.maps[&map];
        let whole: Vec<_> = m.before.iter().chain(m.after.iter()).copied().collect();
        assert_eq!(whole, points(&CAMP_TO_REDCLIFFE));
        // n = 5: a third is 1, so k is 2, 3 or 4.
        assert!((2..=4).contains(&m.before.len()), "{}", m.before.len());
    }

    /// Runs `WorldMapStartTravelling` from `start` (a pin, or `OBJECT_INVALID` for the player's), with an encounter or not.
    fn travel_from(w: &mut World, start: u32, encounter: bool) {
        let (area, waypoint) = if encounter { ("ran100ar", "wp") } else { ("", "") };
        let cells = vec![
            Value::Object(start),
            Value::String(waypoint.into()),
            Value::String(area.into()),
        ];
        assert!(start_travelling(w, cells, 3).is_ok());
    }

    /// Puts a pin at (x, y) on the map.
    fn place_pin(w: &mut World, pin: u32, x: i32, y: i32) {
        let def = &mut w.interface.world_map.pins.get_mut(&pin).unwrap().def;
        (def.x, def.y) = (x, y);
    }

    /// `BuildTravelPath` 0x007C7720 empties both lists first (0x007C7781, 0x007C779A): a travel with no route, or with no
    /// start on the map, keeps nothing of the route before it.
    #[test]
    fn build_travel_path_0x007c7720_clears_both_lists_first() {
        for player in [None, Some(OBJECT_INVALID)] {
            let (mut w, map, camp, ..) = ready_to_travel();
            let m = w.interface.world_map.maps.get_mut(&map).unwrap();
            m.before = vec![(5.0, 5.0)];
            m.after = vec![(6.0, 6.0), (7.0, 7.0)];
            match player {
                // No route: the start is the destination.
                None => w.interface.world_map.travel.destination = camp,
                // No start: the map has no player pin.
                Some(p) => w.interface.world_map.maps.get_mut(&map).unwrap().player = p,
            }
            travel_from(&mut w, OBJECT_INVALID, false);
            let m = &w.interface.world_map.maps[&map];
            assert!(m.before.is_empty(), "{player:?}");
            assert!(m.after.is_empty(), "{player:?}");
        }
    }

    /// 0x007C77B8 and 0x007C77D8: the start pin is found on the map by its tag (0x007C5F40). A start whose tag no pin of the
    /// map has gives no route, and both lists stay empty.
    #[test]
    fn build_travel_path_0x007c7720_a_start_whose_tag_is_not_on_the_map_gives_no_route() {
        let (mut w, map, camp, ..) = ready_to_travel();
        w.interface.world_map.pins.get_mut(&camp).unwrap().def.tag = "wml_nowhere".into();
        travel_from(&mut w, OBJECT_INVALID, false);
        let m = &w.interface.world_map.maps[&map];
        assert!(m.before.is_empty() && m.after.is_empty());
    }

    /// 0x007C7899..0x007C7A06: each trail is walked forward when the tag reached so far is its first end, else backward,
    /// and the tag becomes its other end: from Redcliffe to the camp, the Redcliffe–Lothering trail is walked as drawn and the
    /// camp–Lothering trail backward.
    #[test]
    fn build_travel_path_0x007c7720_walks_each_trail_from_the_end_reached() {
        let (mut w, map, camp, _, redcliffe) = ready_to_travel();
        w.interface.world_map.maps.get_mut(&map).unwrap().player = redcliffe;
        w.interface.world_map.travel.destination = camp;
        travel_from(&mut w, OBJECT_INVALID, false);
        let m = &w.interface.world_map.maps[&map];
        assert_eq!(m.after, points(&[(9, 9), (8, 8), (3, 3), (2, 2), (1, 1)]));
        assert!(m.before.is_empty());
    }

    /// 0x007C7830 and 0x007C7841: the start at the destination, or no trail joining them, leaves the route empty.
    #[test]
    fn build_travel_path_0x007c7720_no_trail_or_no_distance_gives_an_empty_route() {
        let (mut w, map, camp, ..) = ready_to_travel();
        w.interface.world_map.travel.destination = camp;
        travel_from(&mut w, OBJECT_INVALID, false);
        assert!(w.interface.world_map.maps[&map].after.is_empty());
        let (mut w, map, ..) = ready_to_travel();
        w.interface.world_map.maps.get_mut(&map).unwrap().trails.clear();
        travel_from(&mut w, OBJECT_INVALID, false);
        assert!(w.interface.world_map.maps[&map].after.is_empty());
    }

    /// 0x007C7AD8..0x007C7B86: with an encounter, one rand() of the C runtime gives k = rand() % (n - 2(n/3)) + n/3 + 1,
    /// and the first k points of the route move, in order, to the list before the encounter.
    #[test]
    fn build_travel_path_0x007c7720_an_encounter_moves_the_first_k_points_before_it() {
        for seed_draws in 0..6 {
            let (mut w, map, ..) = ready_to_travel();
            for _ in 0..seed_draws {
                w.random.crt_rand();
            }
            let mut stream = w.random;
            let n = CAMP_TO_REDCLIFFE.len();
            let k = stream.crt_rand() as usize % (n - 2 * (n / 3)) + n / 3 + 1;
            travel_from(&mut w, OBJECT_INVALID, true);
            assert_eq!(w.random, stream, "one draw");
            let m = &w.interface.world_map.maps[&map];
            let whole = points(&CAMP_TO_REDCLIFFE);
            assert_eq!(m.before, whole[..k], "{seed_draws}");
            assert_eq!(m.after, whole[k..], "{seed_draws}");
        }
    }

    /// 0x007C7B91..0x007C7C61: with an encounter and no route, the one point before it is halfway between the map's player
    /// pin (+0x16C, not the start given) and the destination, and no rand() is drawn.
    #[test]
    fn build_travel_path_0x007c7720_an_encounter_with_no_route_is_halfway_from_the_players_pin() {
        let (mut w, map, camp, lothering, redcliffe) = ready_to_travel();
        w.interface.world_map.maps.get_mut(&map).unwrap().trails.clear();
        place_pin(&mut w, camp, 2, 4);
        place_pin(&mut w, lothering, 100, 100);
        place_pin(&mut w, redcliffe, 7, 10);
        let stream = w.random;
        travel_from(&mut w, lothering, true);
        assert_eq!(w.random, stream, "no draw");
        let m = &w.interface.world_map.maps[&map];
        assert_eq!(m.before, [(4.5, 7.0)]);
        assert!(m.after.is_empty());
    }

    /// 0x007C7BB1 and 0x007C7BB9: with an encounter and no route, no player pin or no destination pin puts no point.
    #[test]
    fn build_travel_path_0x007c7720_no_halfway_point_without_both_pins() {
        let (mut w, map, _, lothering, _) = ready_to_travel();
        w.interface.world_map.maps.get_mut(&map).unwrap().trails.clear();
        w.interface.world_map.maps.get_mut(&map).unwrap().player = OBJECT_INVALID;
        travel_from(&mut w, lothering, true);
        let m = &w.interface.world_map.maps[&map];
        assert!(m.before.is_empty() && m.after.is_empty());
        let (mut w, map, ..) = ready_to_travel();
        w.interface.world_map.travel.destination = OBJECT_INVALID;
        travel_from(&mut w, OBJECT_INVALID, true);
        let m = &w.interface.world_map.maps[&map];
        assert!(m.before.is_empty() && m.after.is_empty());
    }

    /// 0x00700990 sets the state (1 for an encounter at 0x00700A12, 2 at 0x00700A1A) and announces it (slot +0x24 at
    /// 0x00700A27): the screen's driver takes it as a fresh state, `started` cleared, even where the state is unchanged.
    #[test]
    fn start_travelling_0x00700990_sets_and_announces_the_state() {
        for (area, waypoint, state) in [("ran100ar", "wp", TRAVEL_STATE_ENCOUNTER), ("", "", TRAVEL_STATE_EVENT)] {
            let (mut w, ..) = ready_to_travel();
            w.interface.world_map.travel.state = state;
            w.interface.world_map.travel.started = true;
            let cells = vec![
                Value::Object(OBJECT_INVALID),
                Value::String(waypoint.into()),
                Value::String(area.into()),
            ];
            assert!(start_travelling(&mut w, cells, 3).is_ok());
            let travel = &w.interface.world_map.travel;
            assert_eq!(travel.state, state, "{area:?}");
            assert!(!travel.started, "{area:?}");
        }
    }

    /// 0x00700990 ends with the primary world map up: `OpenPrimaryWorldMap` (0x006FFF40, CALL at 0x00700A49) where the
    /// WorldMap scene is not open, nothing where it is (`JNZ` at 0x00700A45), so it stays up.
    #[test]
    fn start_travelling_0x00700990_leaves_the_map_up() {
        for was_open in [false, true] {
            let (mut w, ..) = ready_to_travel();
            w.interface.world_map.open = was_open;
            let cells = vec![
                Value::Object(OBJECT_INVALID),
                Value::String("".into()),
                Value::String("".into()),
            ];
            assert!(start_travelling(&mut w, cells, 3).is_ok());
            assert!(w.interface.world_map.open, "was open: {was_open}");
        }
    }

    /// 0x00665060: with no module GetWorldMap (0x005D57E0) gives null and StartTravelling is skipped (`JZ` at 0x00665141):
    /// the arguments are popped, the command succeeds (0x00665173) and nothing of the travel or the map changes.
    #[test]
    fn world_map_start_travelling_0x00665060_does_nothing_without_a_module() {
        let (mut w, map, ..) = ready_to_travel();
        let module = w.module();
        w.destroy(module);
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp".into()),
            Value::String("ran100ar".into()),
        ];
        let stack = start_travelling(&mut w, cells, 3).expect("no module is no error");
        assert!(stack.is_empty(), "the arguments are popped");
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, 0);
        assert!(wm.travel.area.is_empty() && wm.travel.waypoint.is_empty());
        assert!(!wm.open);
        assert!(wm.maps[&map].before.is_empty() && wm.maps[&map].after.is_empty());
    }

    /// 0x00665060: success returns 0 (0x00665173) with nothing pushed: what lay under the three arguments is all that is left.
    #[test]
    fn world_map_start_travelling_0x00665060_pushes_nothing() {
        let (mut w, ..) = ready_to_travel();
        let cells = vec![
            Value::Int(7),
            Value::Object(OBJECT_INVALID),
            Value::String("wp".into()),
            Value::String("ran100ar".into()),
        ];
        assert_eq!(start_travelling(&mut w, cells, 3).unwrap(), [Value::Int(7)]);
    }

    /// Runs `SetWorldMapPlayerLocation` over `cells`, given bottom first (the last is the first popped: the map, then the
    /// pin), and gives the stack the script leaves, or its error.
    fn set_player_location(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_PLAYER_LOCATION,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// `def`'s map and a second map with one pin of its own: (world, map, camp, lothering, other map, its pin).
    fn two_maps() -> (World, u32, u32, u32, u32, u32) {
        let mut maps = def();
        let mut other = maps[0].clone();
        other.name = "other.map".into();
        other.tag = "wm_other".into();
        other.pins = vec![PinDef {
            tag: "wml_other_a".into(),
            ..maps[0].pins[0].clone()
        }];
        other.trails = Vec::new();
        maps.push(other);
        let mut w = World::default();
        w.add_world_maps(maps);
        let ids = (
            w.by_tag("wm_wow", 0).unwrap(),
            w.by_tag("wml_wow_camp", 0).unwrap(),
            w.by_tag("wml_wow_lothering", 0).unwrap(),
            w.by_tag("wm_other", 0).unwrap(),
            w.by_tag("wml_other_a", 0).unwrap(),
        );
        (w, ids.0, ids.1, ids.2, ids.3, ids.4)
    }

    /// 0x00664EF0: the map is popped first (0x00664EFD), the pin second (0x00664F1C); a cell that is no object at either
    /// pop fails the script (-639 at 0x00664F06) and no player pin is set.
    #[test]
    fn set_world_map_player_location_0x00664ef0_fails_on_a_cell_that_is_no_object() {
        let (mut w, map, _, lothering) = world();
        let before = w.interface.world_map.maps[&map].player;
        // The map's cell an int.
        assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Int(map as i32)]).is_err());
        assert_eq!(w.interface.world_map.maps[&map].player, before);
        // The pin's cell an int.
        assert!(set_player_location(&mut w, vec![Value::Int(lothering as i32), Value::Object(map)]).is_err());
        assert_eq!(w.interface.world_map.maps[&map].player, before);
    }

    /// 0x00664EF0 → SetPlayerLocationByPinId 0x007C68E0: a pin in the map's own pin list becomes its player pin; the order
    /// is the map first popped, so the pin lies under it.
    #[test]
    fn set_world_map_player_location_0x00664ef0_sets_a_pin_of_the_maps_own() {
        let (mut w, map, camp, lothering) = world();
        assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
        assert!(set_player_location(&mut w, vec![Value::Object(camp), Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
    }

    /// 0x00664EF0: a first object that is no map (GetMapObjectById 0x005D5A00: type 0x13 or null; JZ 0x00664F36) sets
    /// nothing, and the command succeeds; the pin given first and the map second is that case.
    #[test]
    fn set_world_map_player_location_0x00664ef0_does_nothing_when_the_first_is_no_map() {
        let (mut w, map, camp, lothering) = world();
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        for first in [lothering, OBJECT_INVALID, w.module()] {
            assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Object(first)]).is_ok());
            assert_eq!(w.interface.world_map.maps[&map].player, camp, "{first}");
        }
        // Swapped: the map taken as the pin, the pin as the map.
        assert!(set_player_location(&mut w, vec![Value::Object(map), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
    }

    /// 0x007C68E0: a pin that is no map location (JZ 0x007C68FF), or another map's pin (VectorContains false, JZ
    /// 0x007C691A), leaves the map's player pin as it was; the command still succeeds.
    #[test]
    fn set_world_map_player_location_0x00664ef0_keeps_the_pin_for_one_not_in_the_map() {
        let (mut w, map, camp, _, other, other_pin) = two_maps();
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        for pin in [other_pin, other, OBJECT_INVALID, w.module()] {
            assert!(set_player_location(&mut w, vec![Value::Object(pin), Value::Object(map)]).is_ok());
            assert_eq!(w.interface.world_map.maps[&map].player, camp, "{pin}");
        }
        // The other map takes its own pin.
        assert!(set_player_location(&mut w, vec![Value::Object(other_pin), Value::Object(other)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&other].player, other_pin);
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
    }

    /// 0x00664EF0: no module test and no refresh: a map that is neither primary nor secondary takes the pin, and with no
    /// module the pin is set all the same.
    #[test]
    fn set_world_map_player_location_0x00664ef0_sets_any_map_with_no_module_test() {
        let (mut w, map, camp, lothering, other, _) = two_maps();
        w.interface.world_map.primary = other;
        w.interface.world_map.secondary = OBJECT_INVALID;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        let module = w.module();
        w.destroy(module);
        assert!(set_player_location(&mut w, vec![Value::Object(lothering), Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// 0x00664EF0: success returns 0 (0x00664F44) with both objects popped and nothing pushed.
    #[test]
    fn set_world_map_player_location_0x00664ef0_pushes_nothing() {
        let (mut w, map, _, lothering) = world();
        let stack = set_player_location(
            &mut w,
            vec![Value::Int(9), Value::Object(lothering), Value::Object(map)],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(9)]);
        // A pair that sets nothing leaves the stack the same.
        let stack = set_player_location(
            &mut w,
            vec![Value::Int(9), Value::Object(lothering), Value::Object(lothering)],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    /// Runs `SetWorldMapPrimary` over `cells`, given bottom first (the last is the one popped), and gives the stack the
    /// script leaves, or its error.
    fn set_primary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_PRIMARY,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664F50: a cell that is no object fails the script (-639 at 0x00664F64) and the primary map is not touched.
    #[test]
    fn set_world_map_primary_0x00664f50_fails_on_a_cell_that_is_no_object() {
        let (mut w, map, ..) = world();
        w.interface.world_map.primary = map;
        for cell in [Value::Int(map as i32), Value::String("wm_wow".into())] {
            assert!(set_primary(&mut w, vec![cell.clone()]).is_err(), "{cell:?}");
            assert_eq!(w.interface.world_map.primary, map, "{cell:?}");
        }
    }

    /// 0x00664F50 → 0x00700D80: with a module a map becomes the primary (+0x68); the secondary is not touched.
    #[test]
    fn set_world_map_primary_0x00664f50_sets_a_map_as_the_primary() {
        let (mut w, map, _, _, other, _) = two_maps();
        w.interface.world_map.secondary = other;
        assert!(set_primary(&mut w, vec![Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.primary, map);
        assert_eq!(w.interface.world_map.secondary, other);
        assert!(set_primary(&mut w, vec![Value::Object(other)]).is_ok());
        assert_eq!(w.interface.world_map.primary, other);
    }

    /// 0x00700D80: an id that is no map (a pin, the module, none) makes GetMapObjectById 0x005D5A00 give null, and the setter
    /// takes it untested: the primary is cleared.
    #[test]
    fn set_world_map_primary_0x00664f50_clears_the_primary_for_an_id_that_is_no_map() {
        let (mut w, map, camp, ..) = world();
        for id in [camp, w.module(), OBJECT_INVALID] {
            w.interface.world_map.primary = map;
            assert!(set_primary(&mut w, vec![Value::Object(id)]).is_ok(), "{id}");
            assert_eq!(w.interface.world_map.primary, OBJECT_INVALID, "{id}");
        }
    }

    /// 0x00700D80 → RefreshPlayerPins 0x00700A90 (0x00700DA5): on the new primary, the pin whose area is the current area's
    /// tag becomes the player's pin.
    #[test]
    fn set_world_map_primary_0x00664f50_refreshes_the_player_pins() {
        let (mut w, map, camp, lothering) = world();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        assert!(set_primary(&mut w, vec![Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// 0x00664F50: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664F7A): the object is popped, the command
    /// succeeds, and neither the primary nor the player pins change.
    #[test]
    fn set_world_map_primary_0x00664f50_does_nothing_without_a_module() {
        let (mut w, map, camp, _, other, _) = two_maps();
        w.interface.world_map.primary = other;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        let module = w.module();
        w.destroy(module);
        let stack = set_primary(&mut w, vec![Value::Object(map)]).expect("no module is no error");
        assert!(stack.is_empty(), "the object is popped");
        assert_eq!(w.interface.world_map.primary, other);
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
        // An id that is no map does not clear it either.
        assert!(set_primary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        assert_eq!(w.interface.world_map.primary, other);
    }

    /// 0x00664F50: success returns 0 (0x00664F87) with nothing pushed: what lay under the object is all that is left.
    #[test]
    fn set_world_map_primary_0x00664f50_pushes_nothing() {
        let (mut w, map, ..) = world();
        let stack = set_primary(&mut w, vec![Value::Int(9), Value::Object(map)]).unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    /// Runs `SetWorldMapSecondary` over `cells`, given bottom first (the last is the one popped), and gives the stack the
    /// script leaves, or its error.
    fn set_secondary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_SECONDARY,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664F90: a cell that is no object fails the script (-639 at 0x00664FA4) and the secondary map is not touched.
    #[test]
    fn set_world_map_secondary_0x00664f90_fails_on_a_cell_that_is_no_object() {
        let (mut w, map, ..) = world();
        w.interface.world_map.secondary = map;
        for cell in [Value::Int(map as i32), Value::String("wm_wow".into())] {
            assert!(set_secondary(&mut w, vec![cell.clone()]).is_err(), "{cell:?}");
            assert_eq!(w.interface.world_map.secondary, map, "{cell:?}");
        }
    }

    /// 0x00664F90: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664FBA): the object is popped, the command
    /// succeeds, and neither the secondary nor the player pins change.
    #[test]
    fn set_world_map_secondary_0x00664f90_does_nothing_without_a_module() {
        let (mut w, map, camp, _, other, _) = two_maps();
        w.interface.world_map.secondary = other;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        let module = w.module();
        w.destroy(module);
        let stack = set_secondary(&mut w, vec![Value::Object(map)]).expect("no module is no error");
        assert!(stack.is_empty(), "the object is popped");
        assert_eq!(w.interface.world_map.secondary, other);
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
        assert!(set_secondary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        assert_eq!(w.interface.world_map.secondary, other);
    }

    /// 0x00664F90 → 0x00700DB0: with a module a map becomes the secondary (the setter at +0x54 of WorldMap +0x78); the
    /// primary is not touched; success returns 0 with nothing pushed.
    #[test]
    fn set_world_map_secondary_0x00664f90_sets_a_map_as_the_secondary() {
        let (mut w, map, _, _, other, _) = two_maps();
        w.interface.world_map.primary = other;
        let stack = set_secondary(&mut w, vec![Value::Int(9), Value::Object(map)]).unwrap();
        assert_eq!(stack, [Value::Int(9)]);
        assert_eq!(w.interface.world_map.secondary, map);
        assert_eq!(w.interface.world_map.primary, other);
        assert!(set_secondary(&mut w, vec![Value::Object(other)]).is_ok());
        assert_eq!(w.interface.world_map.secondary, other);
    }

    /// 0x00700DB0: -1 sets null (0x00700DEE), and an id that is no map (a pin, the module) makes GetMapObjectById
    /// 0x005D5A00 give null: the secondary is cleared, not kept.
    #[test]
    fn set_world_map_secondary_0x00664f90_clears_the_secondary_for_an_id_that_is_no_map() {
        let (mut w, map, camp, ..) = world();
        for id in [camp, w.module(), OBJECT_INVALID] {
            w.interface.world_map.secondary = map;
            assert!(set_secondary(&mut w, vec![Value::Object(id)]).is_ok(), "{id}");
            assert_eq!(w.interface.world_map.secondary, OBJECT_INVALID, "{id}");
        }
    }

    /// 0x00700DB0 → RefreshPlayerPins 0x00700A90 (0x00700DDC): on the new secondary, the pin whose area is the current
    /// area's tag becomes the player's pin.
    #[test]
    fn set_world_map_secondary_0x00664f90_refreshes_the_player_pins() {
        let (mut w, map, camp, lothering, other, _) = two_maps();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.primary = other;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        assert!(set_secondary(&mut w, vec![Value::Object(map)]).is_ok());
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// Runs `OpenPrimaryWorldMap` over `cells` (left under it, bottom first) and gives the stack the script leaves, or its error.
    fn open_primary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: OPEN_PRIMARY_WORLD_MAP,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664FD0 → 0x006FFF40: with a module the WorldMap screen is asked for, with no primary map set.
    #[test]
    fn open_primary_world_map_0x00664fd0_opens_with_no_primary_map() {
        let (mut w, ..) = world();
        w.interface.world_map.primary = OBJECT_INVALID;
        assert!(!w.interface.world_map.open);
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        assert!(w.interface.world_map.open);
    }

    /// 0x006FFF40 sends SetFullScreenGUIMessage("WorldMap") with no check of the GUI status: the request is filed even at
    /// status 0, and only the message's handler (0x0060B260, `world_map_refused`) drops it.
    #[test]
    fn open_primary_world_map_0x006fff40_files_the_request_whatever_the_gui_status() {
        for status in [0, 1] {
            let (mut w, ..) = world();
            w.interface.world_map.gui_status = status;
            assert!(open_primary(&mut w, Vec::new()).is_ok(), "{status}");
            assert!(w.interface.world_map.open, "{status}");
            assert_eq!(w.interface.world_map.gui_status, status);
        }
    }

    /// 0x00664FD0: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664FDD): nothing is asked for, and the command
    /// succeeds.
    #[test]
    fn open_primary_world_map_0x00664fd0_does_nothing_without_a_module() {
        let (mut w, map, ..) = world();
        w.interface.world_map.primary = map;
        let module = w.module();
        w.destroy(module);
        assert!(open_primary(&mut w, Vec::new()).is_ok(), "no module is no error");
        assert!(!w.interface.world_map.open);
    }

    /// 0x00664FD0: the command returns 0 (0x00664FE6) both with and without a module, so the script runs on to its end.
    #[test]
    fn open_primary_world_map_0x00664fd0_never_fails_the_script() {
        let (mut w, ..) = world();
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        // Asked again while already open, it still succeeds.
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        let module = w.module();
        w.destroy(module);
        assert!(open_primary(&mut w, Vec::new()).is_ok());
    }

    /// 0x00664FD0: no argument is popped and nothing is pushed: what lay under the call is all that is left.
    #[test]
    fn open_primary_world_map_0x00664fd0_pops_and_pushes_nothing() {
        let (mut w, map, ..) = world();
        let cells = vec![Value::Int(9), Value::Object(map)];
        assert_eq!(open_primary(&mut w, cells.clone()).unwrap(), cells);
    }

    /// Runs `ClosePrimaryWorldMap` over `cells` (left under it, bottom first) and gives the stack the script leaves, or its error.
    fn close_primary(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: CLOSE_PRIMARY_WORLD_MAP,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664FF0 → 0x006FFFF0: with a module the WorldMap screen is hidden, with no primary map set; an open by
    /// OpenPrimaryWorldMap is undone.
    #[test]
    fn close_primary_world_map_0x00664ff0_hides_the_world_map() {
        let (mut w, ..) = world();
        w.interface.world_map.primary = OBJECT_INVALID;
        assert!(open_primary(&mut w, Vec::new()).is_ok());
        assert!(w.interface.world_map.open);
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        assert!(!w.interface.world_map.open);
    }

    /// 0x006FFFF0 only sends HideGUIScreenMessage("WorldMap"): the primary map, the GUI status and the travel are left as
    /// they were, the GUI status 0 included.
    #[test]
    fn close_primary_world_map_0x006ffff0_hides_and_touches_nothing_else() {
        let (mut w, map, ..) = world();
        let wm = &mut w.interface.world_map;
        wm.primary = map;
        wm.gui_status = 0;
        wm.open = true;
        wm.travel.state = TRAVEL_STATE_EVENT;
        wm.travel.area = "area".into();
        wm.travel.waypoint = "wp".into();
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        let wm = &w.interface.world_map;
        assert!(!wm.open);
        assert_eq!(wm.primary, map);
        assert_eq!(wm.gui_status, 0);
        assert_eq!(wm.travel.state, TRAVEL_STATE_EVENT);
        assert_eq!(wm.travel.area, "area");
        assert_eq!(wm.travel.waypoint, "wp");
    }

    /// 0x00664FF0: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x00664FFD): nothing is hidden, and the command
    /// succeeds.
    #[test]
    fn close_primary_world_map_0x00664ff0_does_nothing_without_a_module() {
        let (mut w, ..) = world();
        w.interface.world_map.open = true;
        let module = w.module();
        w.destroy(module);
        assert!(close_primary(&mut w, Vec::new()).is_ok(), "no module is no error");
        assert!(w.interface.world_map.open);
    }

    /// 0x00664FF0: the command returns 0 (0x00665006) with and without a module, and when the map is not open.
    #[test]
    fn close_primary_world_map_0x00664ff0_never_fails_the_script() {
        let (mut w, ..) = world();
        assert!(!w.interface.world_map.open);
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        assert!(close_primary(&mut w, Vec::new()).is_ok());
        let module = w.module();
        w.destroy(module);
        assert!(close_primary(&mut w, Vec::new()).is_ok());
    }

    /// 0x00664FF0: no argument is popped and nothing is pushed: what lay under the call is all that is left.
    #[test]
    fn close_primary_world_map_0x00664ff0_pops_and_pushes_nothing() {
        let (mut w, map, ..) = world();
        let cells = vec![Value::Int(9), Value::Object(map)];
        assert_eq!(close_primary(&mut w, cells.clone()).unwrap(), cells);
    }

    /// Runs `WorldMapCompleteRandomEncounter` over `cells` (left under it, bottom first) and gives the stack the script leaves,
    /// or its error.
    fn complete_encounter(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x006651A0 → 0x00700A60: with a module the travel state becomes 2 (0x00700A71) from any state, and the notify
    /// (0x00700A7E) makes it a fresh state for the screen's driver: `started` cleared.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_sets_the_travel_state_2() {
        for state in [0, TRAVEL_STATE_ENCOUNTER, TRAVEL_STATE_EVENT] {
            let (mut w, ..) = world();
            w.interface.world_map.travel.state = state;
            w.interface.world_map.travel.started = true;
            assert!(complete_encounter(&mut w, Vec::new()).is_ok(), "{state}");
            assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_EVENT, "{state}");
            assert!(!w.interface.world_map.travel.started, "{state}");
        }
    }

    /// 0x00700A60 → OpenPrimaryWorldMap 0x006FFF40 (0x00700A84): the primary map is asked open, also when it already is; the
    /// stored encounter area and waypoint are not touched.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_opens_the_primary_map() {
        for already in [false, true] {
            let (mut w, ..) = world();
            w.interface.world_map.open = already;
            w.interface.world_map.travel.area = "enc_area".into();
            w.interface.world_map.travel.waypoint = "enc_wp".into();
            assert!(complete_encounter(&mut w, Vec::new()).is_ok());
            assert!(w.interface.world_map.open, "{already}");
            assert_eq!(w.interface.world_map.travel.area, "enc_area");
            assert_eq!(w.interface.world_map.travel.waypoint, "enc_wp");
        }
    }

    /// 0x006651A0: with no module GetWorldMap 0x005D57E0 gives null (JZ 0x006651AD): the state, `started` and `open` stay,
    /// and the command succeeds.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_does_nothing_without_a_module() {
        let (mut w, ..) = world();
        w.interface.world_map.travel.state = TRAVEL_STATE_ENCOUNTER;
        w.interface.world_map.travel.started = true;
        w.interface.world_map.open = false;
        let module = w.module();
        w.destroy(module);
        assert!(complete_encounter(&mut w, Vec::new()).is_ok(), "no module is no error");
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, TRAVEL_STATE_ENCOUNTER);
        assert!(wm.travel.started);
        assert!(!wm.open);
    }

    /// 0x006651A0: the command returns 0 (0x006651B6) with and without a module, and twice over.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_never_fails_the_script() {
        let (mut w, ..) = world();
        assert!(complete_encounter(&mut w, Vec::new()).is_ok());
        assert!(complete_encounter(&mut w, Vec::new()).is_ok());
        let module = w.module();
        w.destroy(module);
        assert!(complete_encounter(&mut w, Vec::new()).is_ok());
    }

    /// 0x006651A0: no argument is popped and nothing is pushed: what lay under the call is all that is left.
    #[test]
    fn world_map_complete_random_encounter_0x006651a0_pops_and_pushes_nothing() {
        let (mut w, map, ..) = world();
        let cells = vec![Value::Int(9), Value::Object(map)];
        assert_eq!(complete_encounter(&mut w, cells.clone()).unwrap(), cells);
    }

    /// 0x00700A60 has no module check of its own: the pre-transition's fallback (0x00700C48) with no module completes the
    /// encounter all the same, where the script command (0x006651AD) would not.
    #[test]
    fn world_map_complete_random_encounter_0x00700a60_from_the_pre_transition_needs_no_module() {
        let (mut w, ..) = world();
        w.interface.world_map.travel.state = TRAVEL_STATE_ENCOUNTER;
        w.interface.world_map.travel.area = "enc_area".into();
        let module = w.module();
        w.destroy(module);
        assert!(w.world_map_pre_transition());
        assert!(w.area_transition.is_none());
        assert_eq!(w.interface.world_map.travel.state, TRAVEL_STATE_EVENT);
        assert!(!w.interface.world_map.travel.started);
        assert!(w.interface.world_map.open);
    }

    /// 0x00700A60 writes the state (+0xA8) alone: the destination (+0xB8), the stored area and waypoint (+0xC8, +0xE4), the
    /// primary map's route and the travelling flag (+0x100) stay as they were, and no event is raised.
    #[test]
    fn world_map_complete_random_encounter_0x00700a60_touches_nothing_else_of_the_travel() {
        let (mut w, map, ..) = ready_to_travel();
        let cells = vec![
            Value::Object(OBJECT_INVALID),
            Value::String("wp".into()),
            Value::String("ran100ar".into()),
        ];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        w.interface.world_map.travelling = true;
        w.take_due_events_for_test();
        let destination = w.interface.world_map.travel.destination;
        let (before, after) = {
            let m = &w.interface.world_map.maps[&map];
            (m.before.clone(), m.after.clone())
        };
        w.world_map_complete_random_encounter();
        let wm = &w.interface.world_map;
        assert_eq!(wm.travel.state, TRAVEL_STATE_EVENT);
        assert_eq!(wm.travel.destination, destination);
        assert_eq!(
            (wm.travel.area.as_str(), wm.travel.waypoint.as_str()),
            ("ran100ar", "wp")
        );
        assert_eq!(wm.maps[&map].before, before);
        assert_eq!(wm.maps[&map].after, after);
        assert!(wm.travelling);
        assert!(w.take_due_events_for_test().is_empty());
    }

    /// Runs `SetWorldMapLocationLocName` over `cells`, given bottom first (the last is the one popped first), and gives the
    /// stack the script leaves, or its error.
    fn set_loc_name(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_LOCATION_LOC_NAME,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x006651C0: the object is popped first (0x006651FA), the int second (0x00665215); a cell of the wrong kind at either
    /// fails the script (-639 at 0x00665203) and no name is set.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_fails_on_a_wrong_cell() {
        let (mut w, _, _, lothering) = world();
        let before = w.interface.world_map.pins[&lothering].name;
        for cells in [
            // The first popped is no object.
            vec![Value::Object(lothering), Value::Int(500)],
            vec![Value::Int(500), Value::Int(lothering as i32)],
            // The object is right, the int is not.
            vec![Value::Float(500.0), Value::Object(lothering)],
            vec![Value::String("500".into()), Value::Object(lothering)],
        ] {
            assert!(set_loc_name(&mut w, cells.clone()).is_err(), "{cells:?}");
            assert_eq!(w.interface.world_map.pins[&lothering].name, before, "{cells:?}");
        }
    }

    /// 0x006651C0 → SetLocName 0x00652600: a map location takes the id as its name, unchecked against the talk table; the
    /// other pins keep theirs.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_names_the_pin() {
        let (mut w, _, camp, lothering) = world();
        let camp_name = w.interface.world_map.pins[&camp].name;
        assert!(set_loc_name(&mut w, vec![Value::Int(377_123), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].name, 377_123);
        assert_eq!(w.interface.world_map.pins[&camp].name, camp_name);
        // Set again, the last id is kept; 0 too.
        assert!(set_loc_name(&mut w, vec![Value::Int(0), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].name, 0);
    }

    /// 0x004D1C70: the LocString takes the id as a uint, so a negative int is kept as its bits.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_keeps_a_negative_ids_bits() {
        let (mut w, _, _, lothering) = world();
        for (id, bits) in [(-5, 0xFFFF_FFFB_u32), (-1, 0xFFFF_FFFF), (i32::MIN, 0x8000_0000)] {
            assert!(set_loc_name(&mut w, vec![Value::Int(id), Value::Object(lothering)]).is_ok());
            assert_eq!(w.interface.world_map.pins[&lothering].name, bits, "{id}");
        }
    }

    /// 0x005D5A50: an id that is no map location (a map, the module, no object, none) gives null (JZ 0x00665232): no pin's
    /// name changes and the command succeeds.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_does_nothing_for_an_id_that_is_no_pin() {
        let (mut w, map, ..) = world();
        let names = |w: &World| w.interface.world_map.pins.values().map(|p| p.name).collect::<Vec<_>>();
        let before = names(&w);
        for id in [map, w.module(), 12345, OBJECT_INVALID] {
            assert!(
                set_loc_name(&mut w, vec![Value::Int(500), Value::Object(id)]).is_ok(),
                "{id}"
            );
            assert_eq!(names(&w), before, "{id}");
        }
    }

    /// 0x006651C0: no module or world map is asked for: with the module gone the pin is named all the same.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_has_no_module_check() {
        let (mut w, _, _, lothering) = world();
        let module = w.module();
        w.destroy(module);
        assert!(set_loc_name(&mut w, vec![Value::Int(500), Value::Object(lothering)]).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].name, 500);
    }

    /// 0x006651C0: success returns 0 (0x00665267) with both popped and nothing pushed; so does a call that names nothing.
    #[test]
    fn set_world_map_location_loc_name_0x006651c0_pushes_nothing() {
        let (mut w, map, _, lothering) = world();
        for id in [lothering, map] {
            let stack = set_loc_name(&mut w, vec![Value::Int(9), Value::Int(500), Value::Object(id)]).unwrap();
            assert_eq!(stack, [Value::Int(9)], "{id}");
        }
    }

    /// Runs `SetWorldMapLocationStatus` with `args` arguments over `cells`, given bottom first (the last is the one popped
    /// first), and gives the stack the script leaves, or its error.
    fn set_status(w: &mut World, cells: Vec<Value>, args: u8) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_LOCATION_STATUS,
            args,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x0066DC90: the pin popped first (0x0066DC9E), the status second (0x0066DCBD), the flag third (0x0066DCDE), and
    /// SetStatus (0x0066DD12) run on that pin with them: the pin takes the status, the flag suppresses its flash.
    #[test]
    fn set_world_map_location_status_0x0066dc90_pops_pin_status_then_flag() {
        let (mut w, _, camp, lothering) = world();
        let cells = vec![Value::Int(1), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
        assert!(set_status(&mut w, cells, 3).is_ok());
        let p = &w.interface.world_map.pins[&lothering];
        assert_eq!(
            (p.status, p.previous, p.activated, p.flash),
            (LOCATION_ACTIVE, LOCATION_NOT_ACTIVE, true, false)
        );
        assert_eq!(
            w.interface.world_map.pins[&camp].status, LOCATION_ACTIVE,
            "the other pin is untouched"
        );
    }

    /// 0x0066DCD2: with 2 arguments no flag is popped and it is 0 (zeroed at 0x0066DCCB), so the first activation flashes;
    /// the cell under the two arguments stays on the stack.
    #[test]
    fn set_world_map_location_status_0x0066dc90_two_arguments_flash() {
        let (mut w, _, _, lothering) = world();
        let cells = vec![Value::Int(1), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
        let stack = set_status(&mut w, cells, 2).unwrap();
        assert_eq!(stack, [Value::Int(1)], "the flag's cell is not popped");
        let p = &w.interface.world_map.pins[&lothering];
        assert!(p.activated && p.flash);
    }

    /// 0x0066DCEF `SETNZ`: any non-zero flag suppresses the flash, a negative one too; 0 does not.
    #[test]
    fn set_world_map_location_status_0x0066dc90_any_non_zero_flag_suppresses() {
        for (flag, flash) in [(0, true), (1, false), (7, false), (-1, false)] {
            let (mut w, _, _, lothering) = world();
            let cells = vec![Value::Int(flag), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
            assert!(set_status(&mut w, cells, 3).is_ok());
            assert_eq!(w.interface.world_map.pins[&lothering].flash, flash, "{flag}");
        }
    }

    /// 0x0066DCA7: a cell of the wrong kind for the object, the status or the flag fails the script (-639), and the
    /// status is not set.
    #[test]
    fn set_world_map_location_status_0x0066dc90_fails_on_a_wrong_cell() {
        let (mut w, _, _, lothering) = world();
        for cells in [
            vec![Value::Int(0), Value::Int(LOCATION_ACTIVE), Value::Int(5)],
            vec![Value::Int(0), Value::Float(2.0), Value::Object(lothering)],
            vec![Value::Float(0.0), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)],
        ] {
            assert!(set_status(&mut w, cells.clone(), 3).is_err(), "{cells:?}");
            assert_eq!(
                w.interface.world_map.pins[&lothering].status, LOCATION_NOT_ACTIVE,
                "{cells:?}"
            );
        }
    }

    /// 0x005D5A50 null (`JZ` at 0x0066DD04): an id that is no map location (a map, the module, no object) sets nothing, and
    /// the command succeeds (0x0066DD17).
    #[test]
    fn set_world_map_location_status_0x0066dc90_does_nothing_for_an_id_that_is_no_pin() {
        let (mut w, map, ..) = world();
        let states = |w: &World| {
            w.interface
                .world_map
                .pins
                .values()
                .map(|p| (p.status, p.previous, p.flash, p.activated))
                .collect::<Vec<_>>()
        };
        let before = states(&w);
        for id in [map, w.module(), 12345, OBJECT_INVALID] {
            let cells = vec![Value::Int(0), Value::Int(3), Value::Object(id)];
            assert!(set_status(&mut w, cells, 3).is_ok(), "{id}");
            assert_eq!(states(&w), before, "{id}");
        }
    }

    /// 0x0066DC90 asks for no module or world map: with the module gone the pin's status is set all the same.
    #[test]
    fn set_world_map_location_status_0x0066dc90_has_no_module_check() {
        let (mut w, _, _, lothering) = world();
        let module = w.module();
        w.destroy(module);
        let cells = vec![Value::Int(0), Value::Int(LOCATION_ACTIVE), Value::Object(lothering)];
        assert!(set_status(&mut w, cells, 3).is_ok());
        assert_eq!(w.interface.world_map.pins[&lothering].status, LOCATION_ACTIVE);
    }

    /// 0x0066DD1C: the command pushes nothing, for a pin or for an id that is none; the cell under its arguments stays.
    #[test]
    fn set_world_map_location_status_0x0066dc90_pushes_nothing() {
        let (mut w, map, _, lothering) = world();
        for id in [lothering, map] {
            let cells = vec![Value::Int(9), Value::Int(0), Value::Int(3), Value::Object(id)];
            assert_eq!(set_status(&mut w, cells, 3).unwrap(), [Value::Int(9)], "{id}");
        }
    }

    /// 0x00700DB0: the -1 path refreshes too (0x00700DF4): with the secondary cleared, the primary's player pin is still
    /// refreshed.
    #[test]
    fn set_world_map_secondary_0x00664f90_refreshes_the_pins_when_cleared() {
        let (mut w, map, camp, lothering) = world();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.primary = map;
        w.interface.world_map.secondary = map;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        assert!(set_secondary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        assert_eq!(w.interface.world_map.secondary, OBJECT_INVALID);
        assert_eq!(w.interface.world_map.maps[&map].player, lothering);
    }

    /// Runs `SetWorldMapGuiStatus` over `cells`, given bottom first (the last is the one popped), and gives the stack the
    /// script leaves, or its error.
    fn set_gui_status(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_GUI_STATUS,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    /// 0x00664EB0: a cell that is no int fails the script (-639 at 0x00664EC4), and the status is not touched.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_fails_on_a_cell_that_is_no_int() {
        for cell in [
            Value::Float(1.0),
            Value::String("1".into()),
            Value::Object(OBJECT_INVALID),
        ] {
            let (mut w, ..) = world();
            assert!(set_gui_status(&mut w, vec![cell.clone()]).is_err(), "{cell:?}");
            assert_eq!(w.interface.world_map.gui_status, 0, "{cell:?}");
        }
    }

    /// 0x00664EB0 → 0x006FFB00: with a module the int is WorldMap +0x98, as given: no range check, a negative or one past
    /// `WM_GUI_STATUS_USE` kept.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_stores_the_int_as_given() {
        let (mut w, ..) = world();
        for status in [1, 0, -5, WM_GUI_STATUS_USE + 1, 1000] {
            assert!(set_gui_status(&mut w, vec![Value::Int(status)]).is_ok());
            assert_eq!(w.interface.world_map.gui_status, status);
        }
    }

    /// `WorldMap::GetGuiStatus` (0x00700150) answers +0x98 as the last set stored it (`Attribute::Get` 0x0053CC40, the tail
    /// jump at 0x00700156), any int as given, and 0 before any set.
    #[test]
    fn get_gui_status_0x00700150_answers_the_status_last_stored() {
        assert_eq!(WorldMap::default().gui_status, 0);
        let (mut w, ..) = world();
        assert_eq!(w.interface.world_map.gui_status, 0);
        for status in [WM_GUI_STATUS_USE, 1, -3, 0] {
            assert!(set_gui_status(&mut w, vec![Value::Int(status)]).is_ok());
            assert_eq!(w.interface.world_map.gui_status, status);
        }
    }

    /// 0x00700150's caller `HandleMessage_SetFullScreenGUIMessage` (0x0060B260) refuses the world map while the answer is 0
    /// (`JZ` at 0x0060B299), and lets it through for any other status set by script.
    #[test]
    fn get_gui_status_0x00700150_gates_the_world_maps_open() {
        use crate::gui::screens::world_map_refused;
        use crate::gui::tree::Screen;
        let (mut w, ..) = world();
        assert!(world_map_refused(
            Some(Screen::WorldMap),
            w.interface.world_map.gui_status
        ));
        for status in [1, WM_GUI_STATUS_USE, -1] {
            assert!(set_gui_status(&mut w, vec![Value::Int(status)]).is_ok());
            assert!(
                !world_map_refused(Some(Screen::WorldMap), w.interface.world_map.gui_status),
                "{status}"
            );
        }
        assert!(set_gui_status(&mut w, vec![Value::Int(0)]).is_ok());
        assert!(world_map_refused(
            Some(Screen::WorldMap),
            w.interface.world_map.gui_status
        ));
        assert!(!world_map_refused(
            Some(Screen::Journal),
            w.interface.world_map.gui_status
        ));
    }

    /// 0x006FFB00: only the +0x98 attribute's setter is reached (ECX moved to it, `JMP` at 0x006FFB0F): each call replaces
    /// the last status, and nothing else of the world map changes.
    #[test]
    fn set_world_map_gui_status_0x006ffb00_replaces_the_status_and_nothing_else() {
        let (mut w, map, camp, _) = world();
        w.interface.world_map.primary = map;
        w.interface.world_map.open = true;
        w.interface.world_map.travelling = true;
        let pins = |w: &World| {
            w.interface
                .world_map
                .pins
                .values()
                .map(|p| (p.status, p.previous, p.flash, p.activated, p.name))
                .collect::<Vec<_>>()
        };
        let before = pins(&w);
        let player = w.interface.world_map.maps[&map].player;
        let secondary = w.interface.world_map.secondary;
        assert!(set_gui_status(&mut w, vec![Value::Int(WM_GUI_STATUS_USE)]).is_ok());
        assert_eq!(w.interface.world_map.gui_status, WM_GUI_STATUS_USE);
        assert!(set_gui_status(&mut w, vec![Value::Int(1)]).is_ok());
        assert_eq!(
            w.interface.world_map.gui_status, 1,
            "the second call replaces the first"
        );
        let wm = &w.interface.world_map;
        assert_eq!(
            (wm.primary, wm.secondary, wm.open, wm.travelling),
            (map, secondary, true, true)
        );
        assert_eq!(wm.maps[&map].player, player);
        assert!(wm.pins.contains_key(&camp));
        assert_eq!(pins(&w), before);
    }

    /// 0x00664EB0: with no module GetWorldMap 0x005D57E0 gives null and the setter is skipped (`JZ` at 0x00664EDA): the int
    /// is popped, the command succeeds and the status stays as it was.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_does_nothing_without_a_module() {
        let (mut w, ..) = world();
        w.interface.world_map.gui_status = 2;
        let module = w.module();
        w.destroy(module);
        let stack = set_gui_status(&mut w, vec![Value::Int(7)]).expect("no module is no error");
        assert!(stack.is_empty(), "the int is popped");
        assert_eq!(w.interface.world_map.gui_status, 2);
    }

    /// 0x00664EB0: success returns 0 (0x00664EE7) with nothing pushed: what lay under the int is all that is left.
    #[test]
    fn set_world_map_gui_status_0x00664eb0_pushes_nothing() {
        let (mut w, ..) = world();
        let stack = set_gui_status(&mut w, vec![Value::Int(9), Value::Int(1)]).unwrap();
        assert_eq!(stack, [Value::Int(9)]);
    }

    /// The route `WorldMapStartTravelling` finds from `from` to `to` (a straight travel, two arguments) on a map of `pins`, in
    /// that order, and `trails`, each walked from its first pin to its second.
    fn route_on(pins: &[&str], trails: &[(&str, &str, &[(i32, i32)])], from: &str, to: &str) -> Vec<(f32, f32)> {
        let pin = |tag: &&str| PinDef {
            tag: (*tag).into(),
            name: 1,
            tooltip: 2,
            area: format!("{tag}_area"),
            waypoint: String::new(),
            terrain: 0,
            icon: 0,
            state: 2,
            x: 0,
            y: 0,
        };
        let mut w = World::default();
        w.add_world_maps(vec![MapDef {
            name: "test.map".into(),
            parent: String::new(),
            tag: "wm_test".into(),
            kind: 1,
            pins: pins.iter().map(pin).collect(),
            trails: trails
                .iter()
                .map(|(a, b, points)| TrailDef {
                    pins: ((*a).into(), (*b).into()),
                    points: points.to_vec(),
                })
                .collect(),
        }]);
        let map = w.by_tag("wm_test", 0).unwrap();
        let (from, to) = (w.by_tag(from, 0).unwrap(), w.by_tag(to, 0).unwrap());
        let wm = &mut w.interface.world_map;
        wm.primary = map;
        wm.maps.get_mut(&map).unwrap().player = from;
        wm.travel.destination = to;
        let cells = vec![Value::String("".into()), Value::String("".into())];
        assert!(start_travelling(&mut w, cells, 2).is_ok());
        assert!(w.interface.world_map.maps[&map].before.is_empty());
        w.interface.world_map.maps[&map].after.clone()
    }

    /// The route `WorldMapStartTravelling` finds (a straight travel) on a map of pins of the tags `tags`, in that order, and
    /// `trails`, from the pin at index `from` (the player's pin) to the pin at index `to`. Pins may share a tag.
    fn route_between(tags: &[&str], trails: &[(&str, &str, &[(i32, i32)])], from: usize, to: usize) -> Vec<(f32, f32)> {
        let mut w = World::default();
        w.add_world_maps(vec![MapDef {
            name: "test.map".into(),
            parent: String::new(),
            tag: "wm_test".into(),
            kind: 1,
            pins: tags.iter().map(|t| fixture_pin(t, &format!("{t}_area"))).collect(),
            trails: trails
                .iter()
                .map(|(a, b, points)| TrailDef {
                    pins: ((*a).into(), (*b).into()),
                    points: points.to_vec(),
                })
                .collect(),
        }]);
        let map = w.by_tag("wm_test", 0).unwrap();
        let wm = &mut w.interface.world_map;
        let (from, to) = (wm.maps[&map].pins[from], wm.maps[&map].pins[to]);
        wm.primary = map;
        wm.maps.get_mut(&map).unwrap().player = from;
        wm.travel.destination = to;
        let cells = vec![Value::String("".into()), Value::String("".into())];
        assert!(start_travelling(&mut w, cells, 2).is_ok());
        assert!(w.interface.world_map.maps[&map].before.is_empty());
        w.interface.world_map.maps[&map].after.clone()
    }

    /// `MapObject::FindPinIndexByTag` 0x007C5F40: the pin whose tag (+0x130) is the one given is found at its index: the
    /// route starts from the player pin's index (0x007C77D1), and each trail is linked at its two named pins (0x007C5FF0).
    #[test]
    fn find_pin_index_by_tag_0x007c5f40_finds_the_pin_of_the_tag() {
        let trails: [(&str, &str, &[(i32, i32)]); 2] = [("b", "c", &[(1, 0)]), ("c", "d", &[(2, 0)])];
        assert_eq!(
            route_between(&["a", "b", "c", "d"], &trails, 1, 3),
            points(&[(1, 0), (2, 0)])
        );
        // A trail is linked at the pins it names, wherever they stand in the map.
        assert_eq!(
            route_between(&["d", "c", "a", "b"], &trails, 3, 0),
            points(&[(1, 0), (2, 0)])
        );
    }

    /// 0x007C5F40 scans from index 0 and stops at the first match (`JNZ` at 0x007C5FB6): with two pins of a tag, the route's
    /// start is the first of them even when the player's pin is the second, and a trail naming the tag is linked at the
    /// first.
    #[test]
    fn find_pin_index_by_tag_0x007c5f40_finds_the_first_pin_of_the_tag() {
        let trails: [(&str, &str, &[(i32, i32)]); 1] = [("a", "d", &[(3, 3), (4, 4)])];
        // The player's pin is the second "a": the route starts from the first, which the trail links to `d`.
        assert_eq!(
            route_between(&["a", "a", "d"], &trails, 1, 2),
            points(&[(3, 3), (4, 4)])
        );
        // The destination is the second "a", which no trail links (the trail's "a" is the first): no route.
        assert!(route_between(&["d", "a", "a"], &trails, 0, 2).is_empty());
    }

    /// 0x007C5F40 compares tags by `std::operator==` (0x004C0DE0): exactly, so a trail naming a pin in another case is not
    /// linked, and a start whose tag no trail names in its case has no route.
    #[test]
    fn find_pin_index_by_tag_0x007c5f40_compares_the_tag_exactly() {
        let upper: [(&str, &str, &[(i32, i32)]); 1] = [("A", "d", &[(5, 5)])];
        assert!(route_between(&["a", "d"], &upper, 0, 1).is_empty());
        let spaced: [(&str, &str, &[(i32, i32)]); 1] = [("a ", "d", &[(5, 5)])];
        assert!(route_between(&["a", "d"], &spaced, 0, 1).is_empty());
        let exact: [(&str, &str, &[(i32, i32)]); 1] = [("a", "d", &[(5, 5)])];
        assert_eq!(route_between(&["a", "d"], &exact, 0, 1), points(&[(5, 5)]));
    }

    /// 0x007C5F40 with no pin of the tag fails (0x007C5FBF): a start of a tag the primary map has no pin of (the override pin
    /// from another map) makes no route (`JZ` at 0x007C77D8 to 0x007C7A94), the lists BuildTravelPath cleared first
    /// (0x007C7781, 0x007C779A) left empty; and a trail with an end of no pin is not linked.
    #[test]
    fn find_pin_index_by_tag_0x007c5f40_finds_none_and_there_is_no_route() {
        // A trail to a tag no pin has: not linked, so `a` reaches nothing.
        let to_nowhere: [(&str, &str, &[(i32, i32)]); 2] = [("a", "x", &[(1, 1)]), ("x", "d", &[(2, 2)])];
        assert!(route_between(&["a", "d"], &to_nowhere, 0, 1).is_empty());
        // The override start is a pin of another map, of a tag the primary has no pin of: no route, both lists empty.
        let mut w = World::default();
        w.add_world_maps(vec![
            MapDef {
                trails: vec![TrailDef {
                    pins: ("a".into(), "d".into()),
                    points: vec![(7, 7)],
                }],
                ..fixture_map("wm_a", vec![fixture_pin("a", "a_area"), fixture_pin("d", "d_area")])
            },
            fixture_map("wm_b", vec![fixture_pin("z", "z_area")]),
        ]);
        let map = w.by_tag("wm_a", 0).unwrap();
        let (a, d, z) = (
            w.by_tag("a", 0).unwrap(),
            w.by_tag("d", 0).unwrap(),
            w.by_tag("z", 0).unwrap(),
        );
        let wm = &mut w.interface.world_map;
        wm.primary = map;
        wm.maps.get_mut(&map).unwrap().player = a;
        wm.maps.get_mut(&map).unwrap().after = points(&[(9, 9)]);
        wm.travel.destination = d;
        let cells = vec![Value::Object(z), Value::String("".into()), Value::String("".into())];
        assert!(start_travelling(&mut w, cells, 3).is_ok());
        let m = &w.interface.world_map.maps[&map];
        assert!(m.before.is_empty() && m.after.is_empty());
    }

    /// `MapObject::ResolveRouteConnections` 0x007C5FF0 links a trail at both its pins (`AddConnection` at 0x007C60DB on the
    /// first's, 0x007C60E7 on the second's): the route goes either way along it, forward from its first pin, reversed
    /// from its second.
    #[test]
    fn resolve_route_connections_0x007c5ff0_links_both_ends() {
        let trails: [(&str, &str, &[(i32, i32)]); 1] = [("a", "b", &[(1, 0), (2, 0)])];
        assert_eq!(route_between(&["a", "b"], &trails, 0, 1), points(&[(1, 0), (2, 0)]));
        assert_eq!(route_between(&["a", "b"], &trails, 1, 0), points(&[(2, 0), (1, 0)]));
    }

    /// 0x007C5FF0 links a trail only when both its tags are pins of the map (`TEST BL, AL` / `JZ` at 0x007C608C), whichever
    /// end is missing; an unlinked trail still counts in the trail indices (`ADD EBP, 0x1` at 0x007C60EC).
    #[test]
    fn resolve_route_connections_0x007c5ff0_links_no_trail_with_an_end_of_no_pin() {
        let first_missing: [(&str, &str, &[(i32, i32)]); 2] = [("x", "b", &[(1, 0)]), ("a", "x", &[(2, 0)])];
        assert!(route_between(&["a", "b"], &first_missing, 0, 1).is_empty());
        assert!(route_between(&["a", "b"], &first_missing, 1, 0).is_empty());
        // The trail after the unlinked one is walked by its own points.
        let after: [(&str, &str, &[(i32, i32)]); 2] = [("a", "x", &[(9, 0)]), ("a", "b", &[(1, 0)])];
        assert_eq!(route_between(&["a", "b"], &after, 0, 1), points(&[(1, 0)]));
    }

    /// 0x007C5FF0 resolves each end by `FindPinIndexByTag` (0x007C6072, 0x007C6087): the first pin of the tag, wherever it
    /// stands in the map; a later pin of the same tag is not linked.
    #[test]
    fn resolve_route_connections_0x007c5ff0_links_the_first_pin_of_each_tag() {
        let trails: [(&str, &str, &[(i32, i32)]); 1] = [("a", "b", &[(1, 0)])];
        assert_eq!(route_between(&["b", "a", "b"], &trails, 1, 0), points(&[(1, 0)]));
        assert!(route_between(&["b", "a", "b"], &trails, 1, 2).is_empty());
    }

    /// 0x007C5FF0 gives a connection the trail's point count as its cost ((+0x44 - +0x40) / 0xc at 0x007C60BB), 0 for a
    /// trail of no points (0x007C60B7): `a`-`c` (0) and `c`-`b` (1) together cost less than `a`-`b` (2).
    #[test]
    fn resolve_route_connections_0x007c5ff0_costs_a_trail_its_point_count() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] =
            [("a", "b", &[(1, 0), (2, 0)]), ("a", "c", &[]), ("c", "b", &[(3, 0)])];
        assert_eq!(route_between(&["a", "b", "c"], &trails, 0, 1), points(&[(3, 0)]));
    }

    /// 0x007C5FF0 gives a connection its trail's index (`PUSH EBP` at 0x007C60D9, 0x007C60E5): of two trails between the
    /// same pins, the route walks the points of the cheaper one.
    #[test]
    fn resolve_route_connections_0x007c5ff0_links_the_trail_by_its_index() {
        let trails: [(&str, &str, &[(i32, i32)]); 2] = [("a", "b", &[(1, 0), (2, 0)]), ("b", "a", &[(5, 0)])];
        assert_eq!(route_between(&["a", "b"], &trails, 0, 1), points(&[(5, 0)]));
        assert_eq!(route_between(&["a", "b"], &trails, 1, 0), points(&[(5, 0)]));
    }

    /// 0x007C5FF0 appends the connections in the file's trail order (`AddConnection` 0x007F82C0 is a `push_back`): of two
    /// trails of equal cost between the same pins, the first in the file is the one taken.
    #[test]
    fn resolve_route_connections_0x007c5ff0_appends_in_trail_order() {
        let one: [(&str, &str, &[(i32, i32)]); 2] = [("a", "b", &[(1, 0)]), ("a", "b", &[(2, 0)])];
        assert_eq!(route_between(&["a", "b"], &one, 0, 1), points(&[(1, 0)]));
        let other: [(&str, &str, &[(i32, i32)]); 2] = [("a", "b", &[(2, 0)]), ("a", "b", &[(1, 0)])];
        assert_eq!(route_between(&["a", "b"], &other, 0, 1), points(&[(2, 0)]));
    }

    /// `MapPathSearch::RelaxNeighbours` 0x007C6480 opens a new neighbour at the pin's distance plus the trail's cost
    /// (0x007C6548-0x007C654D): searched from `c`, `b` is at 3 and `a` by `b` at 5, more than `a`'s own trail to `c` (4), so
    /// the route keeps that trail. Were the cost alone the distance, `a` by `b` (2) would win.
    #[test]
    fn relax_neighbours_0x007c6480_opens_a_neighbour_at_the_distance_plus_the_cost() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] = [
            ("a", "b", &[(1, 0), (1, 1)]),
            ("b", "c", &[(2, 0), (2, 1), (2, 2)]),
            ("a", "c", &[(3, 0), (3, 1), (3, 2), (3, 3)]),
        ];
        assert_eq!(
            route_between(&["a", "b", "c"], &trails, 0, 2),
            points(&[(3, 0), (3, 1), (3, 2), (3, 3)])
        );
    }

    /// 0x007C6480 skips a neighbour already done (`JNZ` at 0x007C6521): from `c`, the done `b` is not reopened by `c`'s
    /// free trail, so `a`'s route still goes by `b` straight to `d`.
    #[test]
    fn relax_neighbours_0x007c6480_skips_a_done_neighbour() {
        let trails: [(&str, &str, &[(i32, i32)]); 4] = [
            ("d", "b", &[(1, 0)]),
            ("d", "c", &[(2, 0)]),
            ("b", "c", &[]),
            ("a", "b", &[(3, 0)]),
        ];
        assert_eq!(
            route_between(&["d", "b", "c", "a"], &trails, 3, 0),
            points(&[(3, 0), (1, 0)])
        );
    }

    /// 0x007C6480 leaves an open neighbour whose distance is no larger (`JNC` at 0x007C6593, unsigned >=): `a` reached at 2
    /// by `b` first is not replaced by the equal 2 by `c`.
    #[test]
    fn relax_neighbours_0x007c6480_keeps_an_open_neighbour_on_a_tie() {
        let trails: [(&str, &str, &[(i32, i32)]); 4] = [
            ("b", "a", &[(10, 0)]),
            ("c", "a", &[(20, 0)]),
            ("d", "b", &[(11, 0)]),
            ("d", "c", &[(21, 0)]),
        ];
        assert_eq!(
            route_between(&["a", "b", "c", "d"], &trails, 0, 3),
            points(&[(10, 0), (11, 0)])
        );
    }

    /// 0x007C6480 replaces an open neighbour's distance by a strictly smaller one, with its previous pin and trail
    /// (0x007C6599-0x007C65FE): `a`, opened at 6 by its own trail to `c`, takes 5 by `b`, and the route goes by `b`.
    #[test]
    fn relax_neighbours_0x007c6480_replaces_a_larger_distance() {
        let direct: Vec<(i32, i32)> = (0..6).map(|i| (3, i)).collect();
        let trails: [(&str, &str, &[(i32, i32)]); 3] = [
            ("a", "b", &[(1, 0), (1, 1)]),
            ("b", "c", &[(2, 0), (2, 1), (2, 2)]),
            ("a", "c", &direct),
        ];
        assert_eq!(
            route_between(&["a", "b", "c"], &trails, 0, 2),
            points(&[(1, 0), (1, 1), (2, 0), (2, 1), (2, 2)])
        );
    }

    /// 0x007C6480 records the pin relaxed from as the neighbour's previous (+0x48, 0x007C65BA) and the connection's trail
    /// (+0x58, 0x007C65FE): the route walks back pin by pin along those trails, each forward from the end it is walked from
    /// or reversed.
    #[test]
    fn relax_neighbours_0x007c6480_records_the_previous_pin_and_the_trail() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] = [
            ("a", "b", &[(1, 0)]),
            ("c", "b", &[(2, 0), (2, 1)]),
            ("c", "d", &[(3, 0)]),
        ];
        assert_eq!(
            route_between(&["a", "b", "c", "d"], &trails, 0, 3),
            points(&[(1, 0), (2, 1), (2, 0), (3, 0)])
        );
    }

    /// 0x007C6480 relaxes the connections in their stored order (0x007C64E2-0x007C664E): of two trails of equal cost from
    /// the destination to the start, whichever way each is drawn, the first in the file is the one walked.
    #[test]
    fn relax_neighbours_0x007c6480_relaxes_in_the_stored_order() {
        let one: [(&str, &str, &[(i32, i32)]); 2] = [("b", "a", &[(1, 0), (1, 1)]), ("a", "b", &[(2, 0), (2, 1)])];
        assert_eq!(route_between(&["a", "b"], &one, 0, 1), points(&[(1, 1), (1, 0)]));
        let other: [(&str, &str, &[(i32, i32)]); 2] = [("a", "b", &[(2, 0), (2, 1)]), ("b", "a", &[(1, 0), (1, 1)])];
        assert_eq!(route_between(&["a", "b"], &other, 0, 1), points(&[(2, 0), (2, 1)]));
    }

    /// `MapPathSearch::MapPathSearch` 0x007C70B0 searches from the destination, the start `BuildTravelPath` passes it
    /// (0x007C7149), to the traveller's pin as the goal (0x007C7185): of two ways of equal cost, `a`-`b`-`d` (1 + 2) and
    /// `a`-`c`-`d` (2 + 1), the one whose near side to `d` is cheaper, by `c`, is taken. A search from `a` would go by `b`.
    #[test]
    fn map_path_search_0x007c70b0_searches_from_the_destination() {
        let trails: [(&str, &str, &[(i32, i32)]); 4] = [
            ("a", "b", &[(1, 0)]),
            ("b", "d", &[(2, 0), (2, 1)]),
            ("a", "c", &[(3, 0), (3, 1)]),
            ("c", "d", &[(4, 0)]),
        ];
        assert_eq!(
            route_between(&["a", "b", "c", "d"], &trails, 0, 3),
            points(&[(3, 0), (3, 1), (4, 0)])
        );
    }

    /// 0x007C70B0 finds a way of least cost by the trails' point counts: two short trails (1 + 1) are taken over one long
    /// one (3).
    #[test]
    fn map_path_search_0x007c70b0_finds_the_way_of_least_cost() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] = [
            ("a", "d", &[(9, 0), (9, 1), (9, 2)]),
            ("a", "b", &[(1, 0)]),
            ("b", "d", &[(2, 0)]),
        ];
        assert_eq!(
            route_between(&["a", "b", "d"], &trails, 0, 2),
            points(&[(1, 0), (2, 0)])
        );
        // With the long trail shorter than the two together, it is the way.
        let short: [(&str, &str, &[(i32, i32)]); 3] =
            [("a", "d", &[(9, 0)]), ("a", "b", &[(1, 0)]), ("b", "d", &[(2, 0)])];
        assert_eq!(route_between(&["a", "b", "d"], &short, 0, 2), points(&[(9, 0)]));
    }

    /// 0x007C70B0 marks each pin taken done (0x007C7189) before relaxing from it: `c`, taken first, is not reopened when `b`
    /// is taken and reaches it by a free trail, so `a`'s way goes from `c` straight to `d`.
    #[test]
    fn map_path_search_0x007c70b0_never_reopens_a_pin_taken() {
        let trails: [(&str, &str, &[(i32, i32)]); 4] = [
            ("d", "c", &[(1, 0)]),
            ("d", "b", &[(2, 0)]),
            ("c", "b", &[]),
            ("c", "a", &[(3, 0)]),
        ];
        assert_eq!(
            route_between(&["d", "c", "b", "a"], &trails, 3, 0),
            points(&[(3, 0), (1, 0)])
        );
    }

    /// 0x007C70B0 collects the trails from the goal (the traveller's pin) back along the previous pins to the search's
    /// start (0x007C71C5-0x007C720F): the route runs from the traveller to the destination, each trail in the way it is
    /// walked.
    #[test]
    fn map_path_search_0x007c70b0_runs_from_the_traveller_to_the_destination() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] = [
            ("b", "a", &[(1, 0), (1, 1)]),
            ("b", "c", &[(2, 0), (2, 1)]),
            ("d", "c", &[(3, 0), (3, 1)]),
        ];
        let tags = ["a", "b", "c", "d"];
        assert_eq!(
            route_between(&tags, &trails, 0, 3),
            points(&[(1, 1), (1, 0), (2, 0), (2, 1), (3, 1), (3, 0)])
        );
        assert_eq!(
            route_between(&tags, &trails, 3, 0),
            points(&[(3, 0), (3, 1), (2, 1), (2, 0), (1, 0), (1, 1)])
        );
    }

    /// 0x007C70B0 with the goal the start (the traveller at the destination) leaves the trail list empty (`JZ` at
    /// 0x007C71C3): no route, though trails leave the pin.
    #[test]
    fn map_path_search_0x007c70b0_no_trails_when_the_traveller_is_at_the_destination() {
        let trails: [(&str, &str, &[(i32, i32)]); 2] = [("a", "b", &[(1, 0)]), ("b", "a", &[(2, 0)])];
        assert!(route_between(&["a", "b"], &trails, 0, 0).is_empty());
        assert!(route_between(&["a", "b"], &trails, 1, 1).is_empty());
    }

    /// 0x007C70B0 with the open pins run out before the goal is taken leaves the trail list empty (`JNZ` at 0x007C71BD):
    /// `a` and `d` lie on trails that do not join.
    #[test]
    fn map_path_search_0x007c70b0_no_trails_when_no_way_joins_them() {
        let trails: [(&str, &str, &[(i32, i32)]); 2] = [("a", "b", &[(1, 0)]), ("c", "d", &[(2, 0)])];
        assert!(route_between(&["a", "b", "c", "d"], &trails, 0, 3).is_empty());
        assert!(route_between(&["a", "b", "c", "d"], &trails, 3, 0).is_empty());
    }

    /// 0x007C57E0: the open pin of the lowest cost is taken (a later one replaces the best only for a strictly lower cost,
    /// 0x007C5877): the search from `d` takes `c` (5) before `a` (11, by `b`), and `a` is then reached by `c` (6). Taking
    /// the first open pin instead would take `a` by `b`.
    #[test]
    fn pop_lowest_cost_0x007c57e0_takes_the_open_pin_of_lowest_cost() {
        let by_b: Vec<(i32, i32)> = (0..10).map(|i| (10 + i, 1)).collect();
        let c_to_d = [(20, 0), (21, 0), (22, 0), (23, 0), (24, 0)];
        let trails: [(&str, &str, &[(i32, i32)]); 4] = [
            ("b", "d", &[(40, 0)]),
            ("c", "d", &c_to_d),
            ("a", "b", &by_b),
            ("a", "c", &[(30, 0)]),
        ];
        let route = route_on(&["a", "b", "c", "d"], &trails, "a", "d");
        assert_eq!(route, points(&[(30, 0), (20, 0), (21, 0), (22, 0), (23, 0), (24, 0)]));
    }

    /// 0x007C57E0: of open pins of equal cost the first in the map's pin order is taken (the scan from index 0, a tie not
    /// replacing): `b` and `c` both cost 2 from `d`; the one first in the map is expanded first and `a` is reached by it.
    #[test]
    fn pop_lowest_cost_0x007c57e0_a_tie_takes_the_first_pin_in_the_maps_order() {
        let trails: [(&str, &str, &[(i32, i32)]); 4] = [
            ("a", "b", &[(1, 1), (1, 2)]),
            ("b", "d", &[(1, 3), (1, 4)]),
            ("a", "c", &[(2, 1), (2, 2)]),
            ("c", "d", &[(2, 3), (2, 4)]),
        ];
        let by_b = points(&[(1, 1), (1, 2), (1, 3), (1, 4)]);
        let by_c = points(&[(2, 1), (2, 2), (2, 3), (2, 4)]);
        assert_eq!(route_on(&["a", "b", "c", "d"], &trails, "a", "d"), by_b);
        assert_eq!(route_on(&["a", "c", "b", "d"], &trails, "a", "d"), by_c);
    }

    /// 0x007C57E0: a pin that is not open is skipped whatever its cost (0x007C5829): `island`, first in the map and never
    /// reached, is never taken, and the route is found.
    #[test]
    fn pop_lowest_cost_0x007c57e0_skips_pins_not_open() {
        let trails: [(&str, &str, &[(i32, i32)]); 1] = [("a", "b", &[(5, 5), (6, 6)])];
        let route = route_on(&["island", "a", "b"], &trails, "a", "b");
        assert_eq!(route, points(&[(5, 5), (6, 6)]));
    }

    /// 0x007C57E0: the pin taken leaves the open set (its flag cleared at 0x007C58D8) and is not taken again: the destination,
    /// of cost 0, is taken once, and the search goes on to the start by the cheaper way (2 by `b`, not 3 straight).
    #[test]
    fn pop_lowest_cost_0x007c57e0_the_pin_taken_leaves_the_open_set() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] = [
            ("a", "b", &[(1, 0)]),
            ("b", "d", &[(2, 0)]),
            ("a", "d", &[(3, 0), (4, 0), (5, 0)]),
        ];
        let route = route_on(&["a", "b", "d"], &trails, "a", "d");
        assert_eq!(route, points(&[(1, 0), (2, 0)]));
    }

    /// 0x007C57E0: with no pin open it answers false (0x007C58B5) and the search ends: from `d` only `e` is reached, the start
    /// `a` never, and there is no route.
    #[test]
    fn pop_lowest_cost_0x007c57e0_with_none_open_the_search_ends_with_no_route() {
        let trails: [(&str, &str, &[(i32, i32)]); 1] = [("d", "e", &[(7, 7)])];
        assert!(route_on(&["a", "d", "e"], &trails, "a", "d").is_empty());
    }

    /// 0x007C6F00: the search's arrays are sized to the map's pin count (+0xD0, 0x007C6F09..0x007C6F28), so a route ends at
    /// the map's last pin, and a map of one pin travels from it to itself with no points.
    #[test]
    fn map_path_search_initialize_0x007c6f00_sizes_the_search_to_the_maps_pins() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] =
            [("a", "b", &[(1, 0)]), ("b", "c", &[(2, 0)]), ("c", "e", &[(3, 0)])];
        let route = route_on(&["a", "b", "c", "d", "e"], &trails, "a", "e");
        assert_eq!(route, points(&[(1, 0), (2, 0), (3, 0)]));
        assert!(route_on(&["a"], &[], "a", "a").is_empty());
    }

    /// 0x007C6F00: no pin starts done (+0x24 zeroed, 0x007C6F86..0x007C6FC7): the route passes through every pin between
    /// its ends.
    #[test]
    fn map_path_search_initialize_0x007c6f00_no_pin_starts_done() {
        let trails: [(&str, &str, &[(i32, i32)]); 3] =
            [("a", "b", &[(1, 1)]), ("b", "c", &[(2, 2)]), ("c", "d", &[(3, 3)])];
        let route = route_on(&["a", "b", "c", "d"], &trails, "a", "d");
        assert_eq!(route, points(&[(1, 1), (2, 2), (3, 3)]));
    }

    /// 0x007C6F00: only the search's start, the destination its caller passes (0x007C70B0), starts open (+0x14 zeroed, then
    /// set for it at 0x007C702E): the traveller's pin, first in the map, is not taken before the destination's side reaches
    /// it, so the route runs the whole way.
    #[test]
    fn map_path_search_initialize_0x007c6f00_only_the_destination_starts_open() {
        let trails: [(&str, &str, &[(i32, i32)]); 2] = [("a", "b", &[(1, 0), (2, 0)]), ("b", "d", &[(3, 0)])];
        let route = route_on(&["a", "b", "d"], &trails, "a", "d");
        assert_eq!(route, points(&[(1, 0), (2, 0), (3, 0)]));
    }

    /// 0x007C6F00: the search's start costs 0 (+0x34 set at 0x007C700D), so a route's cost is its trails' points alone: 4
    /// points by `b` beat 5 straight.
    #[test]
    fn map_path_search_initialize_0x007c6f00_the_route_of_fewest_points_is_taken() {
        let straight = [(9, 0), (9, 1), (9, 2), (9, 3), (9, 4)];
        let trails: [(&str, &str, &[(i32, i32)]); 3] = [
            ("a", "d", &straight),
            ("a", "b", &[(1, 0), (2, 0)]),
            ("b", "d", &[(3, 0), (4, 0)]),
        ];
        let route = route_on(&["a", "b", "d"], &trails, "a", "d");
        assert_eq!(route, points(&[(1, 0), (2, 0), (3, 0), (4, 0)]));
    }

    fn straight_travel(w: &mut World, area: &str, waypoint: &str) {
        let script = vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::String(waypoint.into())),
            Op::Const(Value::String(area.into())),
            Op::Action {
                command: WORLD_MAP_START_TRAVELLING,
                args: 3,
            },
            Op::Retn,
        ];
        run(w, script);
        assert!(w.world_map_pre_transition());
        w.take_due_events_for_test();
    }

    #[test]
    fn the_post_transition_is_raised_on_every_load_while_travelling() {
        let (mut w, ..) = world();
        // Outside a travel: none.
        w.world_map_area_load();
        assert!(!w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION));
        // The encounter's area load, then the destination's.
        straight_travel(&mut w, "ran100ar", "start");
        w.world_map_area_load();
        let sent = w.take_due_events_for_test();
        let e = sent
            .iter()
            .find(|e| e.kind == POST_TRANSITION)
            .expect("the encounter's load");
        assert_eq!((e.target, e.creator), (w.module(), OBJECT_INVALID));
        assert!(e.ints.is_empty() && e.strings.is_empty() && e.objects.is_empty());
        w.world_map_area_load();
        assert!(w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION));
        // The screen closed: a later load raises none.
        w.world_map_closed(1);
        w.take_due_events_for_test();
        w.world_map_area_load();
        assert!(!w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION));
    }

    /// 0x006FFB20 answers +0x100 as it stands (read by step 2 at 0x006C8FD6): set, the load raises POSTTRANSITION; clear,
    /// none, whatever else of the travel is set.
    #[test]
    fn is_travel_in_progress_0x006ffb20_answers_the_flag_as_it_stands() {
        let (mut w, ..) = world();
        w.interface.world_map.travel.state = 2;
        w.interface.world_map.open = true;
        w.interface.world_map.travelling = false;
        w.world_map_area_load();
        assert!(
            !w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION),
            "clear: none"
        );
        w.interface.world_map.travelling = true;
        w.interface.world_map.travel.state = 0;
        w.interface.world_map.open = false;
        w.world_map_area_load();
        assert_eq!(
            w.take_due_events_for_test()
                .iter()
                .filter(|e| e.kind == POST_TRANSITION)
                .count(),
            1,
            "set: one"
        );
    }

    /// 0x006FFB20 is a read alone: the flag stays set after it is asked, so each of a journey's loads raises POSTTRANSITION.
    #[test]
    fn is_travel_in_progress_0x006ffb20_asking_leaves_the_flag() {
        let (mut w, ..) = world();
        w.interface.world_map.travelling = true;
        for load in 0..3 {
            w.world_map_area_load();
            assert!(w.interface.world_map.travelling, "load {load}");
            assert_eq!(
                w.take_due_events_for_test()
                    .iter()
                    .filter(|e| e.kind == POST_TRANSITION)
                    .count(),
                1,
                "load {load}"
            );
        }
    }

    /// `WorldMap::RaisePostTransitionEvent` (0x007008D0): one event, its type `EVENT_TYPE_WORLDMAP_POSTTRANSITION`
    /// (`MOV [ESI+0x20], 0x67` at 0x0070092F), handed to the module's handler (CALL 0x005FF850 at 0x00700973).
    #[test]
    fn raise_post_transition_event_0x007008d0_raises_one_103_to_the_module() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.interface.world_map.travelling = true;
        w.world_map_area_load();
        let module = w.module();
        let sent = w.take_due_for_test();
        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].0, sent[0].1.kind), (module, POST_TRANSITION));
        assert_eq!(POST_TRANSITION, 103);
    }

    /// 0x007008D0 writes the module's id (module +4, 0x00700903) to the event's target (`[ESI+0x28]` at 0x00700936) and
    /// nothing else: the creator stays the constructor's invalid object and the event carries no arguments.
    #[test]
    fn raise_post_transition_event_0x007008d0_targets_the_module_and_leaves_the_creator() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.interface.world_map.travelling = true;
        w.world_map_area_load();
        let module = w.module();
        let sent = w.take_due_events_for_test();
        let e = &sent[0];
        assert_eq!((e.target, e.creator), (module, OBJECT_INVALID));
        assert!(e.ints.is_empty() && e.floats.is_empty() && e.strings.is_empty() && e.objects.is_empty());
        // A script event (handler id 10, `PUSH 0xa` at 0x0070096A): the module's scripts run it.
        assert_eq!(e.plain, None);
    }

    /// 0x007008D0 delivers at once (`CCModule::EventHandler` called at 0x00700973 with the world time of 0x00700953): the
    /// event is due now, reaches the module in the same drain, and comes before an event raised after it.
    #[test]
    fn raise_post_transition_event_0x007008d0_is_delivered_now_before_later_events() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.now = 7.0;
        w.interface.world_map.travelling = true;
        w.world_map_area_load();
        let module = w.module();
        let mut later = EventData::new(40);
        later.target = module;
        let at = w.now;
        w.queue(Queued {
            at,
            event: later,
            script: None,
        });
        let first = w.next_due_to().expect("due now");
        assert_eq!((first.0, first.1.event.kind), (module, POST_TRANSITION));
        assert_eq!(first.1.at, 7.0);
        assert_eq!(w.next_due_to().map(|(_, q)| q.event.kind), Some(40));
    }

    /// The caller's gate (`IsTravelInProgress` 0x006FFB20, `JZ` at 0x006C8FDD): with no travel in progress nothing is raised.
    #[test]
    fn raise_post_transition_event_0x007008d0_is_not_raised_with_no_travel() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.interface.world_map.travelling = false;
        w.world_map_area_load();
        assert!(w.take_due_events_for_test().is_empty());
    }

    #[test]
    fn the_load_holds_its_postloadexit_while_the_map_animates() {
        let (mut w, ..) = world();
        for kind in [39, 38] {
            let mut e = EventData::new(kind);
            e.target = w.module();
            let at = w.now;
            w.queue(Queued {
                at,
                event: e,
                script: None,
            });
        }
        // No screen: nothing holds.
        assert!(!w.world_map_holds(39));
        // The movie's last answer was "travelling", but the world map is not the load's screen (a travel no screen drew, or a
        // screen gone): step 7 does not ask the movie, and nothing holds.
        w.set_world_map_animating(true);
        assert!(!w.world_map_holds(39));
        assert!(!w.world_map_holds(43));
        // The world map the load's screen, up.
        w.set_world_map_load_screen(true);
        assert!(w.world_map_holds(39));
        assert!(!w.world_map_load_waits(), "PRELOADEXIT still to run");
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(38), "PRELOADEXIT is not held");
        assert!(w.world_map_load_waits(), "step 7");
        w.interface.world_map.step_pause = None;
        assert!(w.next_due().is_none(), "POSTLOADEXIT waits");
        assert!(w.has_queued(39));
        assert_eq!(
            w.interface.world_map.step_pause,
            Some(true),
            "the step pauses while it waits (0x006C922E)"
        );
        // The screen goes (the load's screen no longer the map): the load goes on whatever the last answer was.
        w.set_world_map_load_screen(false);
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(39));
        assert!(w.interface.world_map.animating);
        assert_eq!(
            w.interface.world_map.step_pause,
            Some(false),
            "the step lets the pause go as POSTLOADEXIT goes (0x006C9242)"
        );
    }

    #[test]
    fn a_pins_activated_flag_is_the_saves_own() {
        let (mut w, _, camp, lothering) = world();
        let pins = [
            ("wm_wow".to_owned(), "wml_wow_camp".to_owned(), LOCATION_ACTIVE),
            ("wm_wow".to_owned(), "wml_wow_lothering".to_owned(), LOCATION_ACTIVE),
        ];
        let flagged = [("wm_wow".to_owned(), "wml_wow_camp".to_owned())];
        w.restore_world_map(
            "wm_wow",
            "",
            WM_GUI_STATUS_USE,
            &pins,
            Some(&flagged),
            &SavedPinDetails::default(),
        );
        assert!(w.interface.world_map.pins[&camp].activated);
        assert!(
            !w.interface.world_map.pins[&lothering].activated,
            "active, but never flagged"
        );
        // An older save has no flag: the state stands for it.
        w.restore_world_map(
            "wm_wow",
            "",
            WM_GUI_STATUS_USE,
            &pins,
            None,
            &SavedPinDetails::default(),
        );
        assert!(w.interface.world_map.pins[&lothering].activated);
    }

    /// A save's route and player pin (0x007C7DD0): the route's lists replaced, the player pin the first of the saved area;
    /// written as the area string of the pin (0x007C639C), they come back the same.
    #[test]
    fn a_maps_route_and_player_pin_come_back_from_a_save() {
        let (mut w, map, camp, lothering) = world();
        let route = |player: &str| {
            vec![(
                "wm_wow".to_owned(),
                player.to_owned(),
                vec![(1.0, 2.0)],
                vec![(3.0, 4.0), (5.0, 6.0)],
            )]
        };
        // Compared exactly (0x004C0DE0): another case names no pin.
        w.restore_world_map_routes(&route("LOT100AR_LOTHERING"));
        assert_eq!(w.interface.world_map.maps[&map].player, OBJECT_INVALID);
        w.restore_world_map_routes(&route("lot100ar_lothering"));
        let m = &w.interface.world_map.maps[&map];
        assert_eq!(
            (m.player, m.before.clone(), m.after.len()),
            (lothering, vec![(1.0, 2.0)], 2)
        );
        assert_eq!(w.world_map_routes(), route("lot100ar_lothering"));
        // An area no pin has, or none: the map keeps its pin.
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        w.restore_world_map_routes(&route("nowhere"));
        w.restore_world_map_routes(&route(""));
        assert_eq!(w.interface.world_map.maps[&map].player, camp);
    }

    /// Two maps, `wm_a` of the pins `p_camp` (area "camp_area") and `p_lot` (area "lot_area"), and `wm_b` of `p_b`, with no
    /// player pin and no route: the world, the maps, and `wm_a`'s pins.
    fn saved_maps() -> (World, (u32, u32), (u32, u32)) {
        let mut w = World::default();
        w.add_world_maps(vec![
            fixture_map(
                "wm_a",
                vec![fixture_pin("p_camp", "camp_area"), fixture_pin("p_lot", "lot_area")],
            ),
            fixture_map("wm_b", vec![fixture_pin("p_b", "b_area")]),
        ]);
        let wm = &mut w.interface.world_map;
        let (a, b) = (wm.map_tagged("wm_a").unwrap(), wm.map_tagged("wm_b").unwrap());
        let pins = (wm.maps[&a].pins[0], wm.maps[&a].pins[1]);
        for m in wm.maps.values_mut() {
            m.player = OBJECT_INVALID;
            m.before.clear();
            m.after.clear();
        }
        (w, (a, b), pins)
    }

    /// The saved state of the map of tag `tag` among `world_map_routes`.
    fn saved(w: &World, tag: &str) -> MapRoute {
        let all = w.world_map_routes();
        let mut of_tag = all.into_iter().filter(|r| r.0 == tag);
        let route = of_tag.next().expect("the map is saved");
        assert!(of_tag.next().is_none(), "the map is saved once");
        route
    }

    /// `MapObject::SaveToStruct` 0x007C61B0 saves each map's tag (+0xA8, field 0x4190 at 0x007C6386): every map, once.
    #[test]
    fn save_to_struct_0x007c61b0_saves_each_maps_tag() {
        let (w, ..) = saved_maps();
        let mut tags: Vec<_> = w.world_map_routes().into_iter().map(|r| r.0).collect();
        tags.sort();
        assert_eq!(tags, ["wm_a", "wm_b"]);
    }

    /// 0x007C61B0 saves the player pin's area string (the pin's +0x158, field 0x4191 at 0x007C63AF), not its tag.
    #[test]
    fn save_to_struct_0x007c61b0_saves_the_player_pins_area() {
        let (mut w, (a, _), (camp, lot)) = saved_maps();
        w.interface.world_map.maps.get_mut(&a).unwrap().player = lot;
        assert_eq!(saved(&w, "wm_a").1, "lot_area");
        w.interface.world_map.maps.get_mut(&a).unwrap().player = camp;
        assert_eq!(saved(&w, "wm_a").1, "camp_area");
    }

    /// 0x007C61B0 with no player pin (null at 0x007C6396) writes no field 0x4191: the saved player location is empty.
    #[test]
    fn save_to_struct_0x007c61b0_saves_no_player_location_without_a_player_pin() {
        let (w, ..) = saved_maps();
        assert_eq!(saved(&w, "wm_a").1, "");
        assert_eq!(saved(&w, "wm_b").1, "");
    }

    /// 0x007C61B0 saves the route's points before the encounter (+0xFC) in their order in list 0x419C, each its x (0x419A)
    /// and y (0x419B) (`MapTravelPoint::WriteToSave` 0x007C5790).
    #[test]
    fn save_to_struct_0x007c61b0_saves_the_points_before_in_order() {
        let (mut w, (a, _), _) = saved_maps();
        let before = vec![(3.0, 4.0), (1.0, 2.0), (5.5, 6.5)];
        w.interface.world_map.maps.get_mut(&a).unwrap().before = before.clone();
        let route = saved(&w, "wm_a");
        assert_eq!((route.2, route.3), (before, vec![]));
    }

    /// 0x007C61B0 saves the route's points after the encounter (+0x118) in their order in list 0x419D, as x and y.
    #[test]
    fn save_to_struct_0x007c61b0_saves_the_points_after_in_order() {
        let (mut w, (a, _), _) = saved_maps();
        let after = vec![(9.0, 8.0), (7.0, 6.0)];
        w.interface.world_map.maps.get_mut(&a).unwrap().after = after.clone();
        let route = saved(&w, "wm_a");
        assert_eq!((route.2, route.3), (vec![], after));
    }

    /// 0x007C61B0 saves a route of no points as empty lists (`ResizeList` with 0, 0x007C6291 and 0x007C631C), the map
    /// saved all the same.
    #[test]
    fn save_to_struct_0x007c61b0_saves_an_empty_route_as_empty_lists() {
        let (w, ..) = saved_maps();
        assert_eq!(saved(&w, "wm_b"), ("wm_b".to_owned(), String::new(), vec![], vec![]));
    }

    /// The loader `MapObject::LoadFromSave` 0x007C7DD0 reads what 0x007C61B0 writes: the player pin, saved by its area,
    /// comes back the first pin of that area (0x007C5D60), and both routes come back as they were.
    #[test]
    fn save_to_struct_0x007c61b0_what_it_saves_loads_back() {
        let (mut w, (a, _), (_, lot)) = saved_maps();
        let m = w.interface.world_map.maps.get_mut(&a).unwrap();
        (m.player, m.before, m.after) = (lot, vec![(1.0, 2.0)], vec![(3.0, 4.0)]);
        let routes = w.world_map_routes();
        let (mut fresh, ..) = saved_maps();
        fresh.restore_world_map_routes(&routes);
        let wm = &fresh.interface.world_map;
        let m = &wm.maps[&wm.map_tagged("wm_a").unwrap()];
        assert_eq!(wm.pins[&m.player].def.tag, "p_lot");
        assert_eq!(
            (m.before.clone(), m.after.clone()),
            (vec![(1.0, 2.0)], vec![(3.0, 4.0)])
        );
        assert_eq!(fresh.world_map_routes(), routes);
    }

    #[test]
    fn the_maps_swap_only_when_both_are_set() {
        let (mut w, map, ..) = world();
        assert!(!w.world_map_swap_maps(), "neither");
        w.interface.world_map.primary = map;
        assert!(!w.world_map_swap_maps(), "no secondary");
        assert_eq!(w.interface.world_map.primary, map, "nothing changed");
        let other = w.add(ObjectType::Map, "wm_und", "wm_und", w.module(), Vec3::ZERO);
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
        w.interface.world_map.primary = OBJECT_INVALID;
        assert!(!w.world_map_swap_maps(), "no primary");
        assert_eq!(w.interface.world_map.secondary, map);
    }

    /// A world with "wm_wow" as the secondary map and an empty "wm_und" as the primary.
    fn swappable() -> (World, u32, u32, u32, u32) {
        let (mut w, map, camp, lothering) = world();
        let other = w.add(ObjectType::Map, "wm_und", "wm_und", w.module(), Vec3::ZERO);
        w.interface.world_map.maps.insert(
            other,
            Map {
                tag: "wm_und".into(),
                ..Map::default()
            },
        );
        w.interface.world_map.primary = other;
        w.interface.world_map.secondary = map;
        (w, map, other, camp, lothering)
    }

    /// 0x00700E48 and 0x00700E50: both setters run the pins' refresh (0x00700A90), so after the swap each map's player pin is
    /// its first pin in the current area; a map with no such pin keeps its own.
    #[test]
    fn a_swap_refreshes_each_maps_player_pin() {
        let (mut w, map, other, camp, lothering) = swappable();
        let area = w.add(
            ObjectType::Area,
            "lot100ar_lothering",
            "lot100ar_lothering",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.interface.world_map.maps.get_mut(&map).unwrap().player = camp;
        w.interface.world_map.maps.get_mut(&other).unwrap().player = OBJECT_INVALID;
        assert!(w.world_map_swap_maps());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (map, other));
        assert_eq!(wm.maps[&map].player, lothering);
        assert_eq!(wm.maps[&other].player, OBJECT_INVALID);
    }

    /// 0x00700E45-0x00700E50 twice: the second swap puts both maps back.
    #[test]
    fn swapping_twice_restores_the_maps() {
        let (mut w, map, other, ..) = swappable();
        assert!(w.world_map_swap_maps());
        assert!(w.world_map_swap_maps());
        assert_eq!(
            (w.interface.world_map.primary, w.interface.world_map.secondary),
            (other, map)
        );
    }

    /// 0x00700639: WorldMapClosed clears +0x100 (`travelling`), so a later area load raises no POSTTRANSITION.
    #[test]
    fn handle_message_world_map_closed_message_0x00700610_clears_the_travel_in_progress() {
        let (mut w, ..) = world();
        w.interface.world_map.travelling = true;
        w.world_map_closed(0);
        assert!(!w.interface.world_map.travelling);
        w.take_due_events_for_test();
        w.world_map_area_load();
        assert!(!w.take_due_events_for_test().iter().any(|e| e.kind == POST_TRANSITION));
    }

    /// 0x00700647: the travel state attribute (+0xA8) is set to 0 whatever it held.
    #[test]
    fn handle_message_world_map_closed_message_0x00700610_sets_the_travel_state_0() {
        for state in [0, TRAVEL_STATE_ENCOUNTER, TRAVEL_STATE_EVENT] {
            let (mut w, ..) = world();
            w.interface.world_map.travel.state = state;
            w.world_map_closed(1);
            assert_eq!(w.interface.world_map.travel.state, 0, "{state}");
        }
    }

    /// 0x00700696..0x007006C6: event 75 (0x4B), creator and target the module, int 0 the message's int (+4), nothing else.
    #[test]
    fn handle_message_world_map_closed_message_0x00700610_raises_75_to_the_module_with_the_int() {
        for kind in [0, 1] {
            let (mut w, ..) = world();
            w.take_due_events_for_test();
            w.world_map_closed(kind);
            let module = w.module();
            let sent = w.take_due_for_test();
            assert_eq!(sent.len(), 1, "{kind}");
            let (to, e) = &sent[0];
            assert_eq!(e.kind, WORLD_MAP_CLOSED);
            assert_eq!(WORLD_MAP_CLOSED, 0x4B);
            assert_eq!((*to, e.target, e.creator), (module, module, module));
            assert_eq!(e.ints, [kind]);
            assert!(e.strings.is_empty() && e.objects.is_empty());
        }
    }

    /// 0x007006C6: AIMaster::DeliverNow (0x0064AD80) delivers at once: the event is due now and comes out even while the
    /// world is held by a cutscene, which holds only delayed events.
    #[test]
    fn handle_message_world_map_closed_message_0x00700610_delivers_at_once() {
        let (mut w, ..) = world();
        w.take_due_events_for_test();
        w.set_held(true);
        w.world_map_closed(1);
        let (to, q) = w.next_due_to().expect("delivered while held");
        assert_eq!((to, q.event.kind), (w.module(), WORLD_MAP_CLOSED));
        assert_eq!(q.at, w.now);
    }

    /// 0x007006CB: the movie's `WorldMap.WorldMapClosed` is handled (AL = 1), its argument the event's int: "1" a travel,
    /// anything else a cancel (0).
    #[test]
    fn handle_message_world_map_closed_message_0x00700610_is_handled() {
        for (args, kind) in [("1", 1), ("0", 0)] {
            let (mut w, ..) = world();
            w.interface.world_map.travelling = true;
            let (mut t, mut log) = (crate::gui::tree::Tree::default(), Vec::new());
            assert!(crate::gui::panels::map::message(
                &format!("WorldMap.WorldMapClosed {args}"),
                &mut t,
                &mut w,
                &mut log
            ));
            assert!(!w.interface.world_map.travelling);
            let sent = w.take_due_events_for_test();
            assert!(
                sent.iter().any(|e| e.kind == WORLD_MAP_CLOSED && e.ints == [kind]),
                "{args}"
            );
        }
    }

    /// The toggle button's message (`WorldMap.WorldMapSwapMaps`, handled by 0x00701240): 0x00701240 calls SwapMaps
    /// (0x00700E00), so the old secondary becomes the primary and the old primary the secondary.
    #[test]
    fn the_swap_message_swaps_the_maps() {
        let (mut w, map, other, ..) = swappable();
        let (mut t, mut log) = (crate::gui::tree::Tree::default(), Vec::new());
        assert!(crate::gui::panels::map::message(
            "WorldMap.WorldMapSwapMaps",
            &mut t,
            &mut w,
            &mut log
        ));
        assert_eq!(
            (w.interface.world_map.primary, w.interface.world_map.secondary),
            (map, other)
        );
    }

    /// 0x00701245: the message is handled (AL = 1) even where SwapMaps finds a map unset and swaps nothing.
    #[test]
    fn the_swap_message_is_handled_with_nothing_to_swap() {
        let (mut w, _, other, ..) = swappable();
        w.interface.world_map.secondary = OBJECT_INVALID;
        let (mut t, mut log) = (crate::gui::tree::Tree::default(), Vec::new());
        assert!(crate::gui::panels::map::message(
            "WorldMap.WorldMapSwapMaps",
            &mut t,
            &mut w,
            &mut log
        ));
        assert_eq!(
            (w.interface.world_map.primary, w.interface.world_map.secondary),
            (other, OBJECT_INVALID)
        );
    }

    /// A save's secondary map comes back (16782 into +0x78, #295): Denerim's city map with the wide map behind it, so the
    /// toggle swaps to it; "" or a tag of no map leaves none.
    #[test]
    fn a_saves_secondary_map_comes_back() {
        let (mut w, map, ..) = world();
        let other = w.add(ObjectType::Map, "wm_und", "wm_und", w.module(), Vec3::ZERO);
        w.interface.world_map.maps.insert(
            other,
            Map {
                tag: "wm_und".into(),
                ..Map::default()
            },
        );
        w.restore_world_map(
            "wm_und",
            "wm_wow",
            WM_GUI_STATUS_USE,
            &[],
            None,
            &SavedPinDetails::default(),
        );
        assert_eq!(
            (w.interface.world_map.primary, w.interface.world_map.secondary),
            (other, map)
        );
        assert!(w.world_map_swap_maps(), "the toggle has its other map");
        // "" names no map: the secondary is set null, not kept (0x007013EB).
        w.restore_world_map("wm_und", "", WM_GUI_STATUS_USE, &[], None, &SavedPinDetails::default());
        assert_eq!(w.interface.world_map.secondary, OBJECT_INVALID);
    }

    fn fixture_pin(tag: &str, area: &str) -> PinDef {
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

    fn fixture_map(tag: &str, pins: Vec<PinDef>) -> MapDef {
        MapDef {
            name: format!("{tag}.map"),
            parent: String::new(),
            tag: tag.into(),
            kind: 1,
            pins,
            trails: Vec::new(),
        }
    }

    /// `MapObject::FindPinByString` 0x007C5E30: the area string is compared by wide-string ==, exactly (0x007C5E8F), so a
    /// source tag that differs in case names no pin and the event's source location is empty.
    #[test]
    fn find_pin_by_string_0x007c5e30_compares_the_area_exactly() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map(
            "wm_wow",
            vec![
                fixture_pin("p_camp", "Camp"),
                fixture_pin("p_lot", "lot100ar_lothering"),
            ],
        )]);
        let wm = w.by_tag("wm_wow", 0).unwrap();
        w.enter_mode(crate::gui::GameMode::Gui);
        w.interface.world_map.primary = wm;
        assert!(w.world_map_travel("camp", 1));
        let sent = crate::test_support::events(&mut w);
        let e = sent.iter().find(|e| e.1 == 91).expect("BEGIN_TRAVEL");
        assert_eq!(
            e.2,
            crate::scripting::value::OBJECT_INVALID,
            "no pin of area \"camp\": no source pin (Camp is another string)"
        );
    }

    /// A loaded map of resource name `name`, tag `tag` and parent `parent`, with one pin of tag `pin`.
    fn loaded(name: &str, tag: &str, parent: &str, pin: &str) -> MapDef {
        MapDef {
            name: name.into(),
            parent: parent.into(),
            ..fixture_map(tag, vec![fixture_pin(pin, "area")])
        }
    }

    /// The merged maps' tags, each with its pins' tags.
    fn merged(maps: Vec<MapDef>) -> Vec<(String, Vec<String>)> {
        merge_loaded_maps(maps)
            .into_iter()
            .map(|m| (m.tag, m.pins.into_iter().map(|p| p.tag).collect()))
            .collect()
    }

    fn entry(tag: &str, pins: &[&str]) -> (String, Vec<String>) {
        (tag.into(), pins.iter().map(|p| p.to_string()).collect())
    }

    /// `WorldMap::FindLoadedMapByName` 0x00700F50: the parent (with ".map" put after it) finds the map of that resource
    /// name (+0x150), which takes the child's pins.
    #[test]
    fn find_loaded_map_by_name_0x00700f50_finds_the_map_of_the_resource_name() {
        let got = merged(vec![
            loaded("base.map", "wm_base", "", "p_base"),
            loaded("add.map", "wm_add", "base", "p_add"),
        ]);
        assert_eq!(got, [entry("wm_base", &["p_base", "p_add"])]);
    }

    /// 0x004C0A50 (called at 0x00700F98): the name is compared without case.
    #[test]
    fn find_loaded_map_by_name_0x00700f50_ignores_case() {
        let got = merged(vec![
            loaded("base.map", "wm_base", "", "p_base"),
            loaded("add.map", "wm_add", "BaSe", "p_add"),
        ]);
        assert_eq!(got, [entry("wm_base", &["p_base", "p_add"])]);
    }

    /// 0x004C0A57: names of different lengths never match; a prefix of a resource name, or one it is a prefix of, finds no map.
    #[test]
    fn find_loaded_map_by_name_0x00700f50_needs_the_whole_name() {
        let got = merged(vec![
            loaded("base.map2", "wm_long", "", "p_long"),
            loaded("bas.map", "wm_short", "", "p_short"),
            loaded("add.map", "wm_add", "base", "p_add"),
        ]);
        assert_eq!(
            got,
            [
                entry("wm_long", &["p_long"]),
                entry("wm_short", &["p_short"]),
                entry("wm_add", &["p_add"]),
            ]
        );
    }

    /// 0x00700F9F: the loop stops at the first match; of two maps of one resource name the first takes the pins.
    #[test]
    fn find_loaded_map_by_name_0x00700f50_gives_the_first_of_two() {
        let got = merged(vec![
            loaded("base.map", "wm_one", "", "p_one"),
            loaded("BASE.map", "wm_two", "", "p_two"),
            loaded("add.map", "wm_add", "base", "p_add"),
        ]);
        assert_eq!(got, [entry("wm_one", &["p_one", "p_add"]), entry("wm_two", &["p_two"])]);
    }

    /// 0x00700FD3: no map of the name gives null, and the child stays a map of its own.
    #[test]
    fn find_loaded_map_by_name_0x00700f50_gives_none_for_a_name_not_loaded() {
        let got = merged(vec![
            loaded("base.map", "wm_base", "", "p_base"),
            loaded("add.map", "wm_add", "missing", "p_add"),
        ]);
        assert_eq!(got, [entry("wm_base", &["p_base"]), entry("wm_add", &["p_add"])]);
        assert!(merged(Vec::new()).is_empty());
    }

    /// 0x007015EC: MergeLoadedMaps takes a merged child out of the list before going on, so a later map whose parent is that
    /// child does not find it (0x00700F50 searches the list as it stands) and stays a map of its own.
    #[test]
    fn find_loaded_map_by_name_0x00700f50_does_not_find_a_map_already_merged() {
        let got = merged(vec![
            loaded("base.map", "wm_base", "", "p_base"),
            loaded("mid.map", "wm_mid", "base", "p_mid"),
            loaded("leaf.map", "wm_leaf", "mid", "p_leaf"),
        ]);
        assert_eq!(
            got,
            [entry("wm_base", &["p_base", "p_mid"]), entry("wm_leaf", &["p_leaf"])]
        );
    }

    /// A trail of a map between pins `a` and `b`.
    fn trail(a: &str, b: &str) -> TrailDef {
        TrailDef {
            pins: (a.into(), b.into()),
            points: Vec::new(),
        }
    }

    /// A parent `base.map` of pins `p_b1`, `p_b2` and trail p_b1–p_b2, and its child `add.map` of pins `p_c2`, `p_c1` and
    /// trails p_c2–p_c1, p_c1–p_b1.
    fn parent_and_child() -> Vec<MapDef> {
        let mut base = fixture_map("wm_base", vec![fixture_pin("p_b1", "b1"), fixture_pin("p_b2", "b2")]);
        base.name = "base.map".into();
        base.trails = vec![trail("p_b1", "p_b2")];
        let mut add = fixture_map("wm_add", vec![fixture_pin("p_c2", "c2"), fixture_pin("p_c1", "c1")]);
        (add.name, add.parent) = ("add.map".into(), "base".into());
        add.trails = vec![trail("p_c2", "p_c1"), trail("p_c1", "p_b1")];
        vec![base, add]
    }

    /// `MapObject::CopyPinsFrom` 0x007C9440 (0x007C9484..0x007C94D2): the child's pins go after the parent's own, in the
    /// child's order.
    #[test]
    fn copy_pins_from_0x007c9440_appends_the_pins_in_order() {
        let got = merge_loaded_maps(parent_and_child());
        let pins: Vec<_> = got[0].pins.iter().map(|p| p.tag.as_str()).collect();
        assert_eq!(pins, ["p_b1", "p_b2", "p_c2", "p_c1"]);
    }

    /// 0x007C94BE: each moved pin's owner (+0x70) becomes the parent map's id.
    #[test]
    fn copy_pins_from_0x007c9440_the_moved_pins_are_the_parents() {
        let mut w = World::default();
        w.add_world_maps(parent_and_child());
        let wm = &w.interface.world_map;
        let base = wm.map_tagged("wm_base").unwrap();
        for tag in ["p_c2", "p_c1"] {
            let pin = w.by_tag(tag, 0).unwrap();
            assert_eq!(wm.pins[&pin].map, base, "{tag}");
            assert!(wm.maps[&base].pins.contains(&pin), "{tag}");
        }
    }

    /// 0x007C9520..0x007C9564: the child's trails go after the parent's own, in the child's order.
    #[test]
    fn copy_pins_from_0x007c9440_appends_the_trails_in_order() {
        let got = merge_loaded_maps(parent_and_child());
        let trails: Vec<_> = got[0]
            .trails
            .iter()
            .map(|t| (t.pins.0.as_str(), t.pins.1.as_str()))
            .collect();
        assert_eq!(trails, [("p_b1", "p_b2"), ("p_c2", "p_c1"), ("p_c1", "p_b1")]);
    }

    /// 0x007C94DC and 0x007C956A empty the child's lists: its pins and trails are the parent's alone, none left with it, so
    /// each moved pin is made once.
    #[test]
    fn copy_pins_from_0x007c9440_leaves_the_child_nothing() {
        let got = merge_loaded_maps(parent_and_child());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].pins.len(), 4);
        assert_eq!(got[0].trails.len(), 3);
        let mut w = World::default();
        w.add_world_maps(parent_and_child());
        let wm = &w.interface.world_map;
        assert_eq!(wm.maps.len(), 1);
        assert_eq!(wm.pins.len(), 4);
        assert_eq!(wm.pins.values().filter(|p| p.def.tag == "p_c1").count(), 1);
    }

    /// `WorldMap::MergeLoadedMaps` 0x00701550: a map whose parent names a loaded map is taken out of the list (0x007015EC);
    /// the lookup (0x00700F50) runs over the whole list, so a child listed before its parent, of another case, merges too.
    #[test]
    fn merge_loaded_maps_0x00701550_takes_out_a_child_listed_before_its_parent() {
        let got = merged(vec![
            loaded("add.map", "wm_add", "BASE", "p_add"),
            loaded("base.map", "wm_base", "", "p_base"),
        ]);
        assert_eq!(got, [entry("wm_base", &["p_base", "p_add"])]);
    }

    /// `WorldMap::MergeLoadedMaps` 0x00701550 → `MapObject::CopyPinsFrom` 0x007C9440: a parent with no parent of its own
    /// (+0x148 == 0, 0x007015B3) takes the child's pins after its own and its trails after its own, in order; made objects,
    /// the pins are the parent map's (pin +0x70 from the parent's id).
    #[test]
    fn merge_loaded_maps_0x00701550_appends_pins_and_trails_after_the_parents() {
        let mut base = loaded("base.map", "wm_base", "", "p_base");
        base.trails = vec![trail("p_base", "p_base")];
        let mut add = MapDef {
            name: "add.map".into(),
            parent: "base".into(),
            ..fixture_map("wm_add", vec![fixture_pin("p_one", "one"), fixture_pin("p_two", "two")])
        };
        add.trails = vec![trail("p_one", "p_two"), trail("p_two", "p_base")];
        let got = merge_loaded_maps(vec![base, add]);
        assert_eq!(got.len(), 1);
        let pins: Vec<_> = got[0].pins.iter().map(|p| p.tag.as_str()).collect();
        assert_eq!(pins, ["p_base", "p_one", "p_two"]);
        let trails: Vec<_> = got[0]
            .trails
            .iter()
            .map(|t| (t.pins.0.as_str(), t.pins.1.as_str()))
            .collect();
        assert_eq!(trails, [("p_base", "p_base"), ("p_one", "p_two"), ("p_two", "p_base")]);
        let mut w = World::default();
        w.add_world_maps(got);
        let map = w.interface.world_map.map_tagged("wm_base").unwrap();
        assert_eq!(w.interface.world_map.map_tagged("wm_add"), None);
        for tag in ["p_one", "p_two"] {
            let pin = w.by_tag(tag, 0).unwrap();
            assert_eq!(w.interface.world_map.pins[&pin].map, map, "{tag}");
        }
    }

    /// `WorldMap::MergeLoadedMaps` 0x00701550: a child whose parent has a parent of its own (JNZ 0x007015BA) is taken out all
    /// the same (0x007015EC), its pins given to no map; so is a map whose parent is itself.
    #[test]
    fn merge_loaded_maps_0x00701550_drops_a_child_whose_parent_has_a_parent() {
        let got = merged(vec![
            loaded("leaf.map", "wm_leaf", "mid", "p_leaf"),
            loaded("base.map", "wm_base", "", "p_base"),
            loaded("mid.map", "wm_mid", "base", "p_mid"),
            loaded("self.map", "wm_self", "self", "p_self"),
        ]);
        assert_eq!(got, [entry("wm_base", &["p_base", "p_mid"])]);
    }

    /// `WorldMap::MergeLoadedMaps` 0x00701550: a map with no parent, or one whose parent names no loaded map (JZ 0x007015B1),
    /// stays a map of its own, the maps kept in their order.
    #[test]
    fn merge_loaded_maps_0x00701550_keeps_maps_with_no_loaded_parent_in_order() {
        let got = merged(vec![
            loaded("c.map", "wm_c", "", "p_c"),
            loaded("orphan.map", "wm_orphan", "nowhere", "p_orphan"),
            loaded("a.map", "wm_a", "", "p_a"),
        ]);
        assert_eq!(
            got,
            [
                entry("wm_c", &["p_c"]),
                entry("wm_orphan", &["p_orphan"]),
                entry("wm_a", &["p_a"]),
            ]
        );
    }

    /// `WorldMap::MergeLoadedMaps` 0x00701550: after a removal the index steps back (0x007015FF) before the step on
    /// (0x00701606), so the map that moved into the removed one's place is looked at: two children listed one after the other
    /// both merge, in their order, and the map after them is kept.
    #[test]
    fn merge_loaded_maps_0x00701550_looks_at_the_map_after_a_removed_one() {
        let got = merged(vec![
            loaded("base.map", "wm_base", "", "p_base"),
            loaded("one.map", "wm_one", "base", "p_one"),
            loaded("two.map", "wm_two", "base", "p_two"),
            loaded("other.map", "wm_other", "", "p_other"),
        ]);
        assert_eq!(
            got,
            [
                entry("wm_base", &["p_base", "p_one", "p_two"]),
                entry("wm_other", &["p_other"]),
            ]
        );
    }

    /// `WorldMap::LoadMapResources` 0x00701990: each listed map is pushed in the order listed (0x00701B36), its pins in
    /// their file's order: made objects, the maps' ids and their pins keep those orders.
    #[test]
    fn load_map_resources_0x00701990_makes_the_maps_in_the_order_listed() {
        let mut w = World::default();
        let mut two = loaded("two.map", "wm_two", "", "p_two_a");
        two.pins.push(fixture_pin("p_two_b", "b"));
        w.add_world_maps(vec![
            loaded("zed.map", "wm_zed", "", "p_zed"),
            two,
            loaded("alpha.map", "wm_alpha", "", "p_alpha"),
        ]);
        let wm = &w.interface.world_map;
        let names: Vec<_> = wm.maps.values().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["zed.map", "two.map", "alpha.map"]);
        let two = wm.map_tagged("wm_two").unwrap();
        let pins: Vec<_> = wm.maps[&two].pins.iter().map(|p| wm.pins[p].def.tag.as_str()).collect();
        assert_eq!(pins, ["p_two_a", "p_two_b"]);
    }

    /// `WorldMap::LoadMapResources` 0x00701990 merges the loaded maps (MergeLoadedMaps 0x00701550, called at 0x00701BD6)
    /// before they are objects: a merged child is no map by its tag, and its pins are found on its parent.
    #[test]
    fn load_map_resources_0x00701990_merges_the_maps_before_making_them() {
        let mut w = World::default();
        w.add_world_maps(vec![
            loaded("add.map", "wm_add", "base", "p_add"),
            loaded("base.map", "wm_base", "", "p_base"),
        ]);
        let wm = &w.interface.world_map;
        assert_eq!(wm.maps.len(), 1);
        assert_eq!(wm.map_tagged("wm_add"), None);
        assert!(w.by_tag("wm_add", 0).is_none());
        let base = wm.map_tagged("wm_base").unwrap();
        let add = w.by_tag("p_add", 0).unwrap();
        assert_eq!(wm.pin_tagged(base, "p_add"), Some(add));
        assert_eq!(wm.pins[&add].map, base);
    }

    /// A world of one map `wm_t` of pins of the tags `tags`, in that order: the world, the map and its pins' ids.
    fn tagged_map(tags: &[&str]) -> (World, u32, Vec<u32>) {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map(
            "wm_t",
            tags.iter().map(|t| fixture_pin(t, &format!("{t}_area"))).collect(),
        )]);
        let map = w.interface.world_map.map_tagged("wm_t").unwrap();
        let pins = w.interface.world_map.maps[&map].pins.clone();
        (w, map, pins)
    }

    /// `MapObject::FindPinByTag` 0x007C6110 returns the map's pin whose tag (+0x130) is the one given (0x007C6171, kept at
    /// 0x007C6197).
    #[test]
    fn find_pin_by_tag_0x007c6110_finds_the_pin_of_the_tag() {
        let (w, map, pins) = tagged_map(&["p_a", "p_b", "p_c"]);
        let wm = &w.interface.world_map;
        assert_eq!(wm.pin_tagged(map, "p_a"), Some(pins[0]));
        assert_eq!(wm.pin_tagged(map, "p_b"), Some(pins[1]));
        assert_eq!(wm.pin_tagged(map, "p_c"), Some(pins[2]));
    }

    /// 0x007C6110 does not stop at a match: each later pin of the tag replaces the one kept (0x007C6197), so of several it
    /// is the last.
    #[test]
    fn find_pin_by_tag_0x007c6110_finds_the_last_pin_of_the_tag() {
        let (w, map, pins) = tagged_map(&["p_a", "p_b", "p_a", "p_c", "p_a", "p_d"]);
        assert_eq!(w.interface.world_map.pin_tagged(map, "p_a"), Some(pins[4]));
    }

    /// 0x007C6110 compares the tags by `std::operator==` (0x004C0DE0 at 0x007C6171): exactly, so another case or a space
    /// finds no pin.
    #[test]
    fn find_pin_by_tag_0x007c6110_compares_the_tag_exactly() {
        let (w, map, pins) = tagged_map(&["p_a"]);
        let wm = &w.interface.world_map;
        assert_eq!(wm.pin_tagged(map, "P_A"), None);
        assert_eq!(wm.pin_tagged(map, "p_a "), None);
        assert_eq!(wm.pin_tagged(map, "p_"), None);
        assert_eq!(wm.pin_tagged(map, "p_a"), Some(pins[0]));
    }

    /// 0x007C6110 returns null with no pin of the tag (EBP zeroed at 0x007C611A), and on a map of no pins (`JBE` at
    /// 0x007C613A).
    #[test]
    fn find_pin_by_tag_0x007c6110_finds_none_and_returns_null() {
        let (w, map, _) = tagged_map(&["p_a", "p_b"]);
        assert_eq!(w.interface.world_map.pin_tagged(map, "p_x"), None);
        let (w, map, _) = tagged_map(&[]);
        assert_eq!(w.interface.world_map.pin_tagged(map, "p_a"), None);
    }

    /// 0x007C6110 searches only the map's own pins (its list at +0xD0): a pin of the tag on another map is not found.
    #[test]
    fn find_pin_by_tag_0x007c6110_searches_only_the_maps_pins() {
        let mut w = World::default();
        w.add_world_maps(vec![
            fixture_map("wm_one", vec![fixture_pin("p_one", "one_area")]),
            fixture_map("wm_two", vec![fixture_pin("p_two", "two_area")]),
        ]);
        let wm = &w.interface.world_map;
        let (one, two) = (wm.map_tagged("wm_one").unwrap(), wm.map_tagged("wm_two").unwrap());
        assert_eq!(wm.pin_tagged(one, "p_two"), None);
        assert_eq!(wm.pin_tagged(two, "p_one"), None);
        assert_eq!(wm.pin_tagged(two, "p_two"), Some(wm.maps[&two].pins[0]));
    }

    /// `MapObject::LoadFromSave` 0x007C7DD0 finds each saved pin by 0x007C6110: of two pins of the saved tag, the saved
    /// status goes to the last, and the first keeps its own.
    #[test]
    fn find_pin_by_tag_0x007c6110_the_save_restores_the_last_pin_of_the_tag() {
        let (mut w, _, pins) = tagged_map(&["p_a", "p_a"]);
        let before = w.interface.world_map.pins[&pins[0]].status;
        let saved = 7;
        assert_ne!(before, saved);
        w.restore_world_map(
            "wm_t",
            "",
            WM_GUI_STATUS_USE,
            &[("wm_t".into(), "p_a".into(), saved)],
            None,
            &SavedPinDetails::default(),
        );
        let wm = &w.interface.world_map;
        assert_eq!(wm.pins[&pins[1]].status, saved);
        assert_eq!(wm.pins[&pins[0]].status, before);
    }

    /// `WorldMap::LoadMapResources` 0x00701990: the FadeMap (+0x88, Set at 0x00701B88) is the map whose resource name is
    /// "fade_map.map" by the wide-string == (0x00701B58), exactly: another case, or the tag, is not it.
    #[test]
    fn load_map_resources_0x00701990_the_fade_map_is_the_resource_named_so() {
        use crate::gui::panels::fademap::map_for_fading;
        let mut w = World::default();
        w.add_world_maps(vec![
            loaded("Fade_Map.map", "wm_case", "", "p_case"),
            loaded("other.map", "fade_map", "", "p_tag"),
        ]);
        assert!(map_for_fading(&w.interface.world_map).is_none());
        let mut w = World::default();
        w.add_world_maps(vec![
            loaded("other.map", "fade_map", "", "p_tag"),
            loaded("fade_map.map", "cir_fade", "", "p_fade"),
        ]);
        let fade = map_for_fading(&w.interface.world_map).expect("the map of fade_map.map");
        assert_eq!(fade.tag, "cir_fade");
    }

    /// `WorldMap::LoadMapResources` 0x00701990 → `ResolveMapConnections` 0x00700E60 (0x00701BDD, after the merge): a trail is
    /// linked to the two pins of its map whose tags are its ends, compared exactly (0x007C6072), so a child's trail to its
    /// parent's pin is walked by the route; a trail whose end differs in case joins nothing and there is no route.
    #[test]
    fn load_map_resources_0x00701990_links_merged_trails_to_the_pins() {
        for (end, expected) in [("p_base", vec![(4.0, 5.0), (6.0, 7.0)]), ("P_BASE", Vec::new())] {
            let mut add = loaded("add.map", "wm_add", "base", "p_add");
            add.trails = vec![TrailDef {
                pins: (end.into(), "p_add".into()),
                points: vec![(4, 5), (6, 7)],
            }];
            let mut w = World::default();
            w.add_world_maps(vec![loaded("base.map", "wm_base", "", "p_base"), add]);
            let base = w.interface.world_map.map_tagged("wm_base").unwrap();
            let (from, to) = (w.by_tag("p_base", 0).unwrap(), w.by_tag("p_add", 0).unwrap());
            let wm = &mut w.interface.world_map;
            wm.primary = base;
            wm.maps.get_mut(&base).unwrap().player = from;
            wm.travel.destination = to;
            let cells = vec![
                Value::Object(OBJECT_INVALID),
                Value::String("".into()),
                Value::String("".into()),
            ];
            assert!(start_travelling(&mut w, cells, 3).is_ok(), "{end}");
            assert_eq!(w.interface.world_map.maps[&base].after, expected, "{end}");
        }
    }

    /// 0x00700F91: the resource name (+0x150) is compared, not the tag: a parent that is a map's tag finds nothing.
    #[test]
    fn find_loaded_map_by_name_0x00700f50_compares_the_resource_name_not_the_tag() {
        let got = merged(vec![
            loaded("base_res.map", "wm_base", "", "p_base"),
            loaded("add.map", "wm_add", "wm_base", "p_add"),
        ]);
        assert_eq!(got, [entry("wm_base", &["p_base"]), entry("wm_add", &["p_add"])]);
    }

    /// `WorldMap::FindMapByName` 0x00700EB0: the map whose tag (+0xA8) is the name.
    #[test]
    fn find_map_by_name_0x00700eb0_gives_the_map_of_the_tag() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map("wm_a", Vec::new()), fixture_map("wm_b", Vec::new())]);
        let (a, b) = (w.by_tag("wm_a", 0).unwrap(), w.by_tag("wm_b", 0).unwrap());
        let wm = &w.interface.world_map;
        assert_eq!(wm.map_tagged("wm_a"), Some(a));
        assert_eq!(wm.map_tagged("wm_b"), Some(b));
    }

    /// 0x00700F06: the loop stops at the first match, so of two maps of one tag the first in the list is given.
    #[test]
    fn find_map_by_name_0x00700eb0_gives_the_first_of_two_maps_of_a_tag() {
        let mut w = World::default();
        let mut second = fixture_map("wm_a", Vec::new());
        second.name = "other.map".into();
        w.add_world_maps(vec![fixture_map("wm_a", Vec::new()), second]);
        let first = *w
            .interface
            .world_map
            .maps
            .iter()
            .find(|(_, m)| m.name == "wm_a.map")
            .unwrap()
            .0;
        assert_eq!(w.interface.world_map.maps.len(), 2);
        assert_eq!(w.interface.world_map.map_tagged("wm_a"), Some(first));
    }

    /// 0x004C0DE0 (called at 0x00700EFF): the comparison is exact; a name that differs in case names no map.
    #[test]
    fn find_map_by_name_0x00700eb0_compares_the_tag_exactly() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map("wm_a", Vec::new())]);
        let wm = &w.interface.world_map;
        assert_eq!(wm.map_tagged("WM_A"), None);
        assert_eq!(wm.map_tagged("wm_a "), None);
    }

    /// 0x00700F3A: no map of the name, an empty name, or no maps at all: null.
    #[test]
    fn find_map_by_name_0x00700eb0_gives_none_where_no_map_has_the_name() {
        let w = World::default();
        assert_eq!(w.interface.world_map.map_tagged("wm_a"), None);
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map("wm_a", Vec::new())]);
        assert_eq!(w.interface.world_map.map_tagged("wm_b"), None);
        assert_eq!(w.interface.world_map.map_tagged(""), None);
    }

    /// `WorldMap::ReadFromSave` 0x00701250 over 0x00700EB0: a saved primary tag of another case finds no map, and the
    /// primary is set null (0x007013A9), and so is the secondary (0x007013EB).
    #[test]
    fn find_map_by_name_0x00700eb0_a_saved_tag_of_another_case_names_no_map() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map("wm_a", Vec::new()), fixture_map("wm_b", Vec::new())]);
        let (a, b) = (w.by_tag("wm_a", 0).unwrap(), w.by_tag("wm_b", 0).unwrap());
        w.interface.world_map.primary = a;
        w.interface.world_map.secondary = b;
        w.restore_world_map("WM_A", "WM_B", 2, &[], None, &SavedPinDetails::default());
        assert_eq!(w.interface.world_map.primary, OBJECT_INVALID);
        assert_eq!(w.interface.world_map.secondary, OBJECT_INVALID);
        w.restore_world_map("wm_b", "wm_a", 2, &[], None, &SavedPinDetails::default());
        assert_eq!((w.interface.world_map.primary, w.interface.world_map.secondary), (b, a));
    }

    /// A GUI-mode world with the given maps, the first the primary.
    fn travel_world(maps: Vec<MapDef>) -> World {
        let mut w = World::default();
        let primary = maps[0].tag.clone();
        w.add_world_maps(maps);
        w.game_mode_controller.set_mode_for_test(GameMode::Gui);
        w.interface.world_map.primary = w.by_tag(&primary, 0).unwrap();
        w.take_due_events_for_test();
        w
    }

    fn begin_travels(w: &mut World) -> Vec<EventData> {
        w.take_due_events_for_test()
            .into_iter()
            .filter(|e| e.kind == BEGIN_TRAVEL)
            .collect()
    }

    /// 0x00700CE8..0x00700CEF: with no primary map (the attribute at +0x68 is null) the function returns at once: no event,
    /// nothing set.
    #[test]
    fn begin_travel_from_area_transition_0x00700ca0_does_nothing_without_a_primary_map() {
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")],
        )]);
        w.interface.world_map.primary = OBJECT_INVALID;
        assert!(!w.world_map_travel("camp", 1));
        assert!(begin_travels(&mut w).is_empty());
        assert_eq!(w.interface.world_map.travel.destination, OBJECT_INVALID);
        assert_eq!(w.interface.world_map.last_pin_clicked, 0);
    }

    /// `MapObject::PinAt` 0x007C5EE0: an index inside the list gives the pin at that place of the map's pins; the click's
    /// destination is it, its area, waypoint and terrain sent, the travel's destination set.
    #[test]
    fn pin_at_0x007c5ee0_gives_the_pin_at_the_index() {
        let pins: Vec<PinDef> = ["camp", "lot", "den"]
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let mut p = fixture_pin(&format!("p{i}"), a);
                p.waypoint = format!("wp_{a}");
                p.terrain = 10 + i as i32;
                p
            })
            .collect();
        let mut w = travel_world(vec![fixture_map("wm_a", pins)]);
        for (i, area) in ["camp", "lot", "den"].iter().enumerate() {
            let pin = w.by_tag(&format!("p{i}"), 0).unwrap();
            assert!(w.world_map_travel("camp", i), "{i}");
            let sent = begin_travels(&mut w);
            assert_eq!(sent.len(), 1, "{i}");
            assert_eq!(sent[0].strings[1..], [area.to_string(), format!("wp_{area}")], "{i}");
            assert_eq!(sent[0].ints[1], 10 + i as i32, "{i}");
            assert_eq!(w.interface.world_map.travel.destination, pin, "{i}");
            assert_eq!(w.interface.world_map.last_pin_clicked, i as u32, "{i}");
        }
    }

    /// 0x007C5EE0 at the list's length or past it returns null (`JNC` at 0x007C5F04, `XOR EAX` at 0x007C5F2F); 0x00700CA0
    /// then sends nothing and sets nothing (0x00700D38).
    #[test]
    fn pin_at_0x007c5ee0_gives_none_at_or_past_the_end() {
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")],
        )]);
        for index in [2, 3, 1000, usize::MAX] {
            assert!(!w.world_map_travel("camp", index), "{index}");
            assert!(begin_travels(&mut w).is_empty(), "{index}");
            assert_eq!(w.interface.world_map.travel.destination, OBJECT_INVALID, "{index}");
            assert_eq!(w.interface.world_map.last_pin_clicked, 0, "{index}");
        }
    }

    /// 0x007C5EE0 on a map with no pins (the array's data null, `JZ` at 0x007C5EF4) returns null for every index: nothing
    /// is sent.
    #[test]
    fn pin_at_0x007c5ee0_gives_none_on_a_map_with_no_pins() {
        let mut w = travel_world(vec![fixture_map("wm_a", Vec::new())]);
        for index in [0, 1] {
            assert!(!w.world_map_travel("camp", index), "{index}");
            assert!(begin_travels(&mut w).is_empty(), "{index}");
            assert_eq!(w.interface.world_map.travel.destination, OBJECT_INVALID, "{index}");
        }
    }

    /// 0x00700CA0 calls 0x007C5EE0 on the primary map (0x00700D29): the index is into the primary's pins, not another
    /// map's, and an index only another map has gives nothing.
    #[test]
    fn pin_at_0x007c5ee0_indexes_the_primary_map() {
        let mut w = travel_world(vec![
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")]),
            fixture_map(
                "wm_b",
                vec![
                    fixture_pin("b_den", "den"),
                    fixture_pin("b_far", "far"),
                    fixture_pin("b_end", "end"),
                ],
            ),
        ]);
        let a_lot = w.by_tag("a_lot", 0).unwrap();
        assert!(w.world_map_travel("camp", 1));
        assert_eq!(begin_travels(&mut w)[0].strings[1], "lot");
        assert_eq!(w.interface.world_map.travel.destination, a_lot);
        assert!(!w.world_map_travel("camp", 2));
        assert!(begin_travels(&mut w).is_empty());
        let b = w.by_tag("wm_b", 0).unwrap();
        w.interface.world_map.primary = b;
        let b_end = w.by_tag("b_end", 0).unwrap();
        assert!(w.world_map_travel("den", 2));
        assert_eq!(begin_travels(&mut w)[0].strings[1], "end");
        assert_eq!(w.interface.world_map.travel.destination, b_end);
    }

    /// 0x007C5EE0 (called at 0x00700D29): the destination is the pin at the index of the primary map's list; at the list's
    /// length or past it there is none, and 0x00700D38 skips the event.
    #[test]
    fn begin_travel_from_area_transition_0x00700ca0_sends_nothing_at_or_past_the_end_of_the_pins() {
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")],
        )]);
        assert!(!w.world_map_travel("camp", 2));
        assert!(begin_travels(&mut w).is_empty());
        assert_eq!(w.interface.world_map.travel.destination, OBJECT_INVALID);
        assert!(w.world_map_travel("camp", 1));
        let sent = begin_travels(&mut w);
        assert_eq!(sent.len(), 1, "one event per click");
        assert_eq!(sent[0].strings[1], "lot");
    }

    /// `MapObject::FindPinByString` 0x007C5E30: the pin whose area string (+0x158) is the one given is found, and the click's
    /// event names it as the source: object 0 the pin, string 0 its area, int 0 its terrain.
    #[test]
    fn find_pin_by_string_0x007c5e30_finds_the_pin_of_the_area() {
        let mut den = fixture_pin("a_den", "den");
        den.terrain = 4;
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![fixture_pin("a_camp", "camp"), den, fixture_pin("a_lot", "lot")],
        )]);
        let den = w.by_tag("a_den", 0).unwrap();
        assert!(w.world_map_travel("den", 2));
        let sent = begin_travels(&mut w);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].objects, [den]);
        assert_eq!(sent[0].strings[0], "den");
        assert_eq!(sent[0].ints[0], 4);
    }

    /// 0x007C5E30 scans from index 0 and returns at the first match (`JNZ` at 0x007C5E96): of pins sharing the area, the
    /// first listed, wherever the second stands.
    #[test]
    fn find_pin_by_string_0x007c5e30_returns_the_first_pin_of_the_area() {
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![
                fixture_pin("a_lot", "lot"),
                fixture_pin("a_camp1", "camp"),
                fixture_pin("a_den", "den"),
                fixture_pin("a_camp2", "camp"),
            ],
        )]);
        let first = w.by_tag("a_camp1", 0).unwrap();
        assert!(w.world_map_travel("camp", 0));
        assert_eq!(begin_travels(&mut w)[0].objects, [first]);
    }

    /// 0x007C5E30 compares by `std::operator==` (0x004C0DE0): exactly, so a string differing in case or by a space finds no
    /// pin, and the source is the empty location.
    #[test]
    fn find_pin_by_string_0x007c5e30_compares_exactly() {
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")],
        )]);
        let camp = w.by_tag("a_camp", 0).unwrap();
        for other in ["CAMP", "Camp", "camp ", " camp"] {
            assert!(w.world_map_travel(other, 1), "{other:?}");
            assert_eq!(begin_travels(&mut w)[0].objects, [OBJECT_INVALID], "{other:?}");
        }
        assert!(w.world_map_travel("camp", 1));
        assert_eq!(begin_travels(&mut w)[0].objects, [camp]);
    }

    /// 0x007C5E30 with no pin of the string returns null (`XOR EAX` at 0x007C5EA2); its caller 0x00700CA0 sends the empty
    /// location all the same: object 0 invalid, string 0 empty, int 0 zero; the destination is still sent.
    #[test]
    fn find_pin_by_string_0x007c5e30_finds_none_and_the_empty_location_is_sent() {
        let mut camp = fixture_pin("a_camp", "camp");
        camp.terrain = 5;
        let mut lot = fixture_pin("a_lot", "lot");
        lot.terrain = 6;
        let mut w = travel_world(vec![fixture_map("wm_a", vec![camp, lot])]);
        let lot = w.by_tag("a_lot", 0).unwrap();
        assert!(w.world_map_travel("nowhere", 1));
        let sent = begin_travels(&mut w);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].objects, [OBJECT_INVALID]);
        assert_eq!(sent[0].strings[0], "");
        assert_eq!(sent[0].ints[0], 0);
        assert_eq!((sent[0].strings[1].as_str(), sent[0].ints[1]), ("lot", 6));
        assert_eq!(w.interface.world_map.travel.destination, lot);
    }

    /// 0x00700CA0 calls 0x007C5E30 on the primary map (0x00700D11): a pin of the string on another map is not the source,
    /// and the primary's own is.
    #[test]
    fn find_pin_by_string_0x007c5e30_searches_only_the_primary_map() {
        let mut w = travel_world(vec![
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")]),
            fixture_map("wm_b", vec![fixture_pin("b_den", "den"), fixture_pin("b_camp", "camp")]),
        ]);
        let a_camp = w.by_tag("a_camp", 0).unwrap();
        assert!(w.world_map_travel("den", 1));
        assert_eq!(begin_travels(&mut w)[0].objects, [OBJECT_INVALID]);
        assert!(w.world_map_travel("camp", 1));
        assert_eq!(begin_travels(&mut w)[0].objects, [a_camp]);
    }

    /// 0x007C5E30 searches whatever the string: an empty one finds a pin whose area string is empty.
    #[test]
    fn find_pin_by_string_0x007c5e30_finds_a_pin_of_an_empty_area() {
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![
                fixture_pin("a_camp", "camp"),
                fixture_pin("a_none", ""),
                fixture_pin("a_lot", "lot"),
            ],
        )]);
        let none = w.by_tag("a_none", 0).unwrap();
        assert!(w.world_map_travel("", 2));
        assert_eq!(begin_travels(&mut w)[0].objects, [none]);
    }

    /// 0x007C5E30 (called at 0x00700D11): the source is the FIRST pin of the primary map whose area equals the string.
    #[test]
    fn begin_travel_from_area_transition_0x00700ca0_takes_the_first_pin_of_the_source_string() {
        let mut first = fixture_pin("a_camp1", "camp");
        first.terrain = 5;
        let mut second = fixture_pin("a_camp2", "camp");
        second.terrain = 6;
        let mut w = travel_world(vec![fixture_map(
            "wm_a",
            vec![first, second, fixture_pin("a_lot", "lot")],
        )]);
        let first = w.by_tag("a_camp1", 0).unwrap();
        assert!(w.world_map_travel("camp", 2));
        let sent = begin_travels(&mut w);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].objects, [first]);
        assert_eq!(sent[0].ints[0], 5);
        assert_eq!(sent[0].strings[0], "camp");
    }

    /// 0x00700D0A..0x00700D29: both lookups are on the primary map (+0x68): the index is into its list, and a pin of the
    /// source's string on another map is not found (the empty location is sent, 0x00700D32).
    #[test]
    fn begin_travel_from_area_transition_0x00700ca0_reads_only_the_primary_map() {
        let mut w = travel_world(vec![
            fixture_map("wm_b", vec![fixture_pin("b_lot", "lot"), fixture_pin("b_den", "den")]),
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp"), fixture_pin("a_red", "red")]),
        ]);
        let b_den = w.by_tag("b_den", 0).unwrap();
        assert!(w.world_map_travel("camp", 1));
        let sent = begin_travels(&mut w);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].strings[..2], ["", "den"]);
        assert_eq!(sent[0].objects, [OBJECT_INVALID]);
        assert_eq!(w.interface.world_map.travel.destination, b_den);
    }

    /// 0x00700D2E..0x00700D3E: the source's absence never stops the travel; the event goes out with the empty location.
    #[test]
    fn begin_travel_from_area_transition_0x00700ca0_travels_with_no_source_pin() {
        let mut w = travel_world(vec![fixture_map("wm_a", vec![fixture_pin("a_lot", "lot")])]);
        assert!(w.world_map_travel("nowhere", 0));
        let sent = begin_travels(&mut w);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].target, w.module());
        assert_eq!(sent[0].strings, ["", "lot", ""]);
        assert_eq!(sent[0].ints[0], 0);
        assert_eq!(sent[0].objects, [OBJECT_INVALID]);
    }

    /// `WorldMap::ApplyLoadedMaps` 0x00701120: setting the secondary refreshes the player pins (SetWorldMapSecondary ->
    /// RefreshPlayerPins), so the secondary map's player pin is the pin of the hero's area.
    #[test]
    fn apply_loaded_maps_0x00701120_refreshes_the_player_pins_after_the_secondary() {
        let (mut w, area) = crate::test_support::world();
        w.get_mut(area).unwrap().tag = "lot100ar_lothering".into();
        w.add_world_maps(vec![
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp")]),
            fixture_map(
                "wm_b",
                vec![
                    fixture_pin("b_camp", "camp"),
                    fixture_pin("b_lot", "lot100ar_lothering"),
                ],
            ),
        ]);
        let b = w.by_tag("wm_b", 0).unwrap();
        let b_lot = w.by_tag("b_lot", 0).unwrap();
        w.restore_world_map("wm_a", "wm_b", 2, &[], None, &SavedPinDetails::default());
        assert_eq!(w.interface.world_map.secondary, b);
        assert_eq!(w.interface.world_map.maps[&b].player, b_lot);
    }

    /// A world whose current area is "lot100ar_lothering", with map wm_a (one pin of area "camp", its player pin set to it) and
    /// map wm_b (pins of "camp" and "lot100ar_lothering", its player pin the camp's): the world, wm_a, a_camp, wm_b, b_camp, b_lot.
    fn loaded_maps_world() -> (World, u32, u32, u32, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        w.get_mut(area).unwrap().tag = "lot100ar_lothering".into();
        w.add_world_maps(vec![
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp")]),
            fixture_map(
                "wm_b",
                vec![
                    fixture_pin("b_camp", "camp"),
                    fixture_pin("b_lot", "lot100ar_lothering"),
                ],
            ),
        ]);
        let [a, a_camp, b, b_camp, b_lot] =
            ["wm_a", "a_camp", "wm_b", "b_camp", "b_lot"].map(|t| w.by_tag(t, 0).unwrap());
        w.interface.world_map.maps.get_mut(&a).unwrap().player = a_camp;
        w.interface.world_map.maps.get_mut(&b).unwrap().player = b_camp;
        (w, a, a_camp, b, b_camp, b_lot)
    }

    /// `WorldMap::ApplyLoadedMaps` 0x00701120 over `MapObject::RegisterObjects` 0x007C63C0 (each map, 0x00701151): every loaded
    /// map is an object found by its tag (SetNamedSlot), and each of its pins is registered under it (MapLocation::RegisterObject).
    #[test]
    fn apply_loaded_maps_0x00701120_registers_every_map_and_its_pins() {
        let (w, a, a_camp, b, b_camp, b_lot) = loaded_maps_world();
        let wm = &w.interface.world_map;
        assert_ne!(a, b);
        assert_eq!(wm.map_tagged("wm_a"), Some(a));
        assert_eq!(wm.map_tagged("wm_b"), Some(b));
        assert_eq!(wm.maps[&a].pins, [a_camp]);
        assert_eq!(wm.maps[&b].pins, [b_camp, b_lot]);
        for (pin, map) in [(a_camp, a), (b_camp, b), (b_lot, b)] {
            assert_eq!(wm.pins[&pin].map, map, "{pin}");
        }
    }

    /// `WorldMap::ApplyLoadedMaps` 0x00701120: a primary that holds a map is set again (0x0070118E, SetWorldMapPrimary 0x00700D80)
    /// and the player pins are refreshed (0x00700DA5): the primary map's player pin becomes the pin of the current area.
    #[test]
    fn apply_loaded_maps_0x00701120_sets_the_primary_and_refreshes_its_player_pin() {
        let (mut w, _, _, b, _, b_lot) = loaded_maps_world();
        w.restore_world_map("wm_b", "", 2, &[], None, &SavedPinDetails::default());
        assert_eq!(w.interface.world_map.primary, b);
        assert_eq!(w.interface.world_map.maps[&b].player, b_lot);
    }

    /// `WorldMap::ApplyLoadedMaps` 0x00701120: a null primary (JZ 0x00701193) and a null secondary (JZ 0x007011BA), as
    /// ReadFromSave 0x00701250 stores for tags of no map, set nothing and refresh nothing: each map keeps its player pin.
    #[test]
    fn apply_loaded_maps_0x00701120_does_nothing_for_null_maps() {
        let (mut w, a, a_camp, b, b_camp, _) = loaded_maps_world();
        w.restore_world_map("nowhere", "nowhere", 2, &[], None, &SavedPinDetails::default());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (OBJECT_INVALID, OBJECT_INVALID));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (a_camp, b_camp));
    }

    /// `WorldMap::ApplyLoadedMaps` 0x00701120: the primary then the secondary (0x0070118E, 0x007011B5), each refresh
    /// (0x00700A90) running over both maps: the map with a pin of the current area takes it, the map with none keeps its own.
    #[test]
    fn apply_loaded_maps_0x00701120_refreshes_both_maps_and_keeps_a_pin_with_no_match() {
        let (mut w, a, a_camp, b, _, b_lot) = loaded_maps_world();
        w.restore_world_map("wm_a", "wm_b", 2, &[], None, &SavedPinDetails::default());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, b));
        assert_eq!(wm.maps[&a].player, a_camp, "wm_a has no pin of lot100ar_lothering");
        assert_eq!(wm.maps[&b].player, b_lot);
        // Swapped, the secondary's refresh moves the primary's pin as well.
        let (mut w, a, a_camp, b, _, b_lot) = loaded_maps_world();
        w.restore_world_map("wm_b", "wm_a", 2, &[], None, &SavedPinDetails::default());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (b, a));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (a_camp, b_lot));
    }

    fn camp_world() -> (World, u32) {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map(
            "wm_a",
            vec![fixture_pin("p_camp", "camp"), fixture_pin("p_far", "far")],
        )]);
        let camp = w.by_tag("p_camp", 0).unwrap();
        (w, camp)
    }

    /// `WorldMap::ReadFromSave` 0x00701250: a saved map struct is loaded only into the map its tag names, exactly
    /// (FindMapByName 0x00700EB0 at 0x00701331, JZ 0x00701346): a struct of no map, or of another case, changes nothing.
    #[test]
    fn world_map_read_from_save_0x00701250_skips_a_map_struct_of_no_map() {
        let (mut w, camp) = camp_world();
        let a = w.by_tag("wm_a", 0).unwrap();
        w.interface.world_map.maps.get_mut(&a).unwrap().player = camp;
        for tag in ["nowhere", "WM_A"] {
            w.restore_world_map_routes(&[(tag.to_owned(), "far".to_owned(), vec![(1.0, 2.0)], vec![(3.0, 4.0)])]);
            let pins = vec![(tag.to_owned(), "p_camp".to_owned(), 5)];
            w.restore_world_map("wm_a", "", 2, &pins, None, &SavedPinDetails::default());
            let m = &w.interface.world_map.maps[&a];
            assert_eq!(m.player, camp, "{tag}");
            assert!(m.before.is_empty() && m.after.is_empty(), "{tag}");
            assert_eq!(w.interface.world_map.pins[&camp].status, 2, "{tag}");
        }
        // Its own tag loads it.
        w.restore_world_map_routes(&[("wm_a".to_owned(), "far".to_owned(), vec![(1.0, 2.0)], vec![])]);
        let far = w.by_tag("p_far", 0).unwrap();
        assert_eq!(w.interface.world_map.maps[&a].player, far);
    }

    /// `WorldMap::ReadFromSave` 0x00701250: the secondary (+0x78) is set with FindMapByName's result for field 0x418E
    /// whatever it is (0x007013EB): the map it names, or null for a tag of no map or none, not the secondary before.
    #[test]
    fn world_map_read_from_save_0x00701250_sets_the_secondary_from_the_lookup() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map("wm_a", Vec::new()), fixture_map("wm_b", Vec::new())]);
        let (a, b) = (w.by_tag("wm_a", 0).unwrap(), w.by_tag("wm_b", 0).unwrap());
        w.restore_world_map("wm_a", "wm_b", 2, &[], None, &SavedPinDetails::default());
        assert_eq!(w.interface.world_map.secondary, b);
        for tag in ["nowhere", ""] {
            w.interface.world_map.secondary = b;
            w.restore_world_map("wm_a", tag, 2, &[], None, &SavedPinDetails::default());
            assert_eq!(w.interface.world_map.secondary, OBJECT_INVALID, "{tag:?}");
            assert_eq!(w.interface.world_map.primary, a, "{tag:?}");
        }
    }

    /// `WorldMap::ReadFromSave` 0x00701250 sets both maps (0x007013A9, 0x007013EB) before `ApplyLoadedMaps` 0x00701120 refreshes
    /// the player pins (0x0060569D, after the read): a secondary the save does not name is null by then, so the refresh does
    /// not move the player pin of the map that was the secondary before.
    #[test]
    fn world_map_read_from_save_0x00701250_sets_both_maps_before_the_refresh() {
        let (mut w, a, _, b, b_camp, _) = loaded_maps_world();
        w.interface.world_map.secondary = b;
        w.restore_world_map("wm_a", "nowhere", 2, &[], None, &SavedPinDetails::default());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, OBJECT_INVALID));
        assert_eq!(wm.maps[&b].player, b_camp, "the old secondary is not refreshed");
    }

    /// `WorldMap::ReadFromSave` 0x00701250: the GUI status (+0x98) is the saved dword of field 0x4196 as stored, with no range
    /// check (0x0070141A), whatever it was before.
    #[test]
    fn world_map_read_from_save_0x00701250_stores_the_gui_status_as_saved() {
        let (mut w, _) = camp_world();
        for status in [WM_GUI_STATUS_USE, 0, 1, 7, -1] {
            w.interface.world_map.gui_status = 3;
            w.restore_world_map("wm_a", "", status, &[], None, &SavedPinDetails::default());
            assert_eq!(w.interface.world_map.gui_status, status);
        }
    }

    /// `WorldMap::ReadFromSave` 0x00701250: the last pin clicked (+0xB8) is the saved dword of field 0x4197 (0x00701445),
    /// 0 included, whatever it was before.
    #[test]
    fn world_map_read_from_save_0x00701250_stores_the_last_pin_clicked() {
        let (mut w, _) = camp_world();
        for last in [3, 0] {
            w.interface.world_map.last_pin_clicked = 9;
            let details = SavedPinDetails {
                last_pin_clicked: last,
                ..Default::default()
            };
            w.restore_world_map("wm_a", "", 2, &[], None, &details);
            assert_eq!(w.interface.world_map.last_pin_clicked, last);
        }
    }

    /// `WorldMap::ReadFromSave` 0x00701250: the primary attribute is set with FindMapByName's result whatever it is (0x007013A9), so
    /// a saved tag naming no map leaves no primary map, and the last pin clicked (0x4197, 0x00701445) is the save's.
    #[test]
    fn world_map_read_from_save_0x00701250_stores_the_lookup_and_the_last_pin_clicked() {
        let (mut w, _) = camp_world();
        let a = w.by_tag("wm_a", 0).unwrap();
        w.restore_world_map("wm_a", "", 2, &[], None, &SavedPinDetails::default());
        assert_eq!(w.interface.world_map.primary, a);
        let details = SavedPinDetails {
            last_pin_clicked: 5,
            ..Default::default()
        };
        w.restore_world_map("nowhere", "", 2, &[], None, &details);
        assert_eq!(w.interface.world_map.primary, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(w.interface.world_map.last_pin_clicked, 5);
        w.restore_world_map("", "", 2, &[], None, &details);
        assert_eq!(
            w.interface.world_map.primary,
            crate::scripting::value::OBJECT_INVALID,
            "an empty tag names no map either"
        );
    }

    /// `MapLocation::LoadFromSave` 0x007F7090: the status (0x4194), the flash (0x4195 == 1, 0x007F71FE) and the name (0x419E, only
    /// when its text is non-empty, 0x007F7151) come from the save; the status before (+0xA4) is not written by the load.
    #[test]
    fn map_location_load_from_save_0x007f7090_restores_flash_and_name_not_the_previous_status() {
        let (mut w, camp) = camp_world();
        let far = w.by_tag("p_far", 0).unwrap();
        let (name_before, far_name) = {
            let pins = &w.interface.world_map.pins;
            (pins[&camp].name, pins[&far].name)
        };
        let pins = vec![
            ("wm_a".to_owned(), "p_camp".to_owned(), 5),
            ("wm_a".to_owned(), "p_far".to_owned(), 5),
        ];
        let details = SavedPinDetails {
            flashing: vec![("wm_a".into(), "p_camp".into())],
            names: vec![("wm_a".into(), "p_camp".into(), 777)],
            last_pin_clicked: 0,
            ..Default::default()
        };
        w.interface.world_map.pins.get_mut(&far).unwrap().flash = true;
        w.restore_world_map("wm_a", "", 2, &pins, None, &details);
        let pins = &w.interface.world_map.pins;
        assert!(pins[&camp].flash, "saved on");
        assert!(
            !pins[&far].flash,
            "a pin saved with its flash off is off, whatever it was"
        );
        assert_eq!((pins[&camp].name, pins[&far].name), (777, far_name));
        assert_ne!(pins[&camp].name, name_before);
        assert_eq!(pins[&camp].status, 5);
        assert_eq!(
            pins[&camp].previous, 2,
            "the made previous status stands: the load sets only the status"
        );
    }

    /// `MapLocation::LoadFromSave` 0x007F7090: the pin's `LastState` (+0x98) is the saved byte of field 0x4199, sign-extended
    /// (MOVSX at 0x007F7198), and a pin the save lists with none is 0, whatever the movie set before.
    #[test]
    fn map_location_load_from_save_0x007f7090_restores_the_last_state() {
        let (mut w, camp) = camp_world();
        let far = w.by_tag("p_far", 0).unwrap();
        w.interface.world_map.pins.get_mut(&far).unwrap().last_state = 4;
        let pins = vec![
            ("wm_a".to_owned(), "p_camp".to_owned(), 2),
            ("wm_a".to_owned(), "p_far".to_owned(), 2),
        ];
        let details = SavedPinDetails {
            last_states: vec![("wm_a".into(), "p_camp".into(), -3)],
            ..Default::default()
        };
        w.restore_world_map("wm_a", "", 2, &pins, None, &details);
        let pins = &w.interface.world_map.pins;
        assert_eq!(pins[&camp].last_state, -3);
        assert_eq!(pins[&far].last_state, 0, "saved with none: 0");
    }

    /// `MapObject::LoadFromSave` 0x007C7DD0: SetPlayerLocationByArea runs whatever the saved string (0x007C8114), so an empty one
    /// names a pin whose area is empty; and the route lists are replaced by what the save has, none when it has none (0x007C7F29
    /// empties them before it reads the field).
    #[test]
    fn map_object_load_from_save_0x007c7dd0_matches_an_empty_area_and_empties_the_routes() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map(
            "wm_a",
            vec![fixture_pin("p_camp", "camp"), fixture_pin("p_none", "")],
        )]);
        let a = w.by_tag("wm_a", 0).unwrap();
        let none = w.by_tag("p_none", 0).unwrap();
        w.restore_world_map_routes(&[("wm_a".into(), "".into(), vec![(1.0, 2.0)], vec![(3.0, 4.0)])]);
        assert_eq!(w.interface.world_map.maps[&a].player, none);
        assert_eq!(w.interface.world_map.maps[&a].before, vec![(1.0, 2.0)]);
        w.restore_world_map_routes(&[("wm_a".into(), "camp".into(), vec![], vec![])]);
        let m = &w.interface.world_map.maps[&a];
        assert!(m.before.is_empty() && m.after.is_empty());
        assert_ne!(m.player, none);
    }

    /// 0x007C7DD0: a saved pin whose tag no pin of the map has (FindPinByTag null, `JZ` at 0x007C7EEA) is passed over, and
    /// the pins saved after it are still loaded.
    #[test]
    fn map_object_load_from_save_0x007c7dd0_skips_a_pin_the_map_lacks() {
        let (mut w, _, (camp, lot)) = saved_maps();
        let camp_status = w.interface.world_map.pins[&camp].status;
        w.restore_world_map(
            "wm_a",
            "",
            WM_GUI_STATUS_USE,
            &[
                ("wm_a".into(), "p_missing".into(), 5),
                ("wm_a".into(), "p_lot".into(), 4),
            ],
            None,
            &SavedPinDetails::default(),
        );
        let pins = &w.interface.world_map.pins;
        assert_eq!(pins[&lot].status, 4);
        assert_eq!(pins[&camp].status, camp_status);
    }

    /// 0x007C7F29 empties the list before the encounter (+0xFC), then 0x007C7F60..0x007C7FDB appends each saved point of
    /// list 0x419C in order: the points it held are gone.
    #[test]
    fn map_object_load_from_save_0x007c7dd0_replaces_the_list_before_the_encounter_in_order() {
        let (mut w, (a, _), _) = saved_maps();
        w.interface.world_map.maps.get_mut(&a).unwrap().before = vec![(9.0, 9.0), (8.0, 8.0)];
        let saved = vec![(1.5, 2.5), (3.0, 4.0), (-5.0, 6.25)];
        w.restore_world_map_routes(&[("wm_a".into(), "".into(), saved.clone(), vec![])]);
        assert_eq!(w.interface.world_map.maps[&a].before, saved);
    }

    /// 0x007C7FFC empties the list after the encounter (+0x118), then 0x007C8035..0x007C80FB appends each saved point of
    /// list 0x419D in order: the points it held are gone.
    #[test]
    fn map_object_load_from_save_0x007c7dd0_replaces_the_list_after_the_encounter_in_order() {
        let (mut w, (a, _), _) = saved_maps();
        w.interface.world_map.maps.get_mut(&a).unwrap().after = vec![(7.0, 7.0)];
        let saved = vec![(10.0, 20.0), (30.0, 40.0)];
        w.restore_world_map_routes(&[("wm_a".into(), "".into(), vec![], saved.clone())]);
        let m = &w.interface.world_map.maps[&a];
        assert_eq!(m.after, saved);
        assert!(m.before.is_empty());
    }

    /// `SetWorldMapLocationStatus` (0x0066DC90, command 753) with 2 arguments pops no suppress flag (`0066dcd2 CMP argc,2 / JLE`).
    #[test]
    fn set_world_map_location_status_0x0066dc90_pops_the_flag_only_for_three_arguments() {
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::call;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(
            call(
                &mut w,
                hero,
                SET_WORLD_MAP_LOCATION_STATUS,
                &[O(crate::scripting::value::OBJECT_INVALID), I(1)]
            ),
            []
        );
    }

    /// `WorldMap::RefreshPlayerPins` 0x00700A90 over `MapObject::SetPlayerLocationByArea` 0x007C5D60: the module's current area's tag
    /// (`CCModule::CurrentArea`, +0x180) is compared with each pin's area string by `std::operator==`, so a tag differing in case
    /// matches no pin, and the map keeps its old pin.
    #[test]
    fn refresh_player_pins_0x00700a90_compares_the_current_areas_tag_exactly() {
        let (mut w, area) = crate::test_support::world();
        w.add_world_maps(vec![fixture_map(
            "wm_a",
            vec![
                fixture_pin("a_camp", "camp"),
                fixture_pin("a_lot", "lot100ar_lothering"),
            ],
        )]);
        let a = w.by_tag("wm_a", 0).unwrap();
        let a_lot = w.by_tag("a_lot", 0).unwrap();
        w.interface.world_map.primary = a;
        w.get_mut(area).unwrap().tag = "LOT100AR_lothering".into();
        w.refresh_player_pins();
        assert_ne!(w.interface.world_map.maps[&a].player, a_lot);
        w.get_mut(area).unwrap().tag = "lot100ar_lothering".into();
        w.refresh_player_pins();
        assert_eq!(w.interface.world_map.maps[&a].player, a_lot);
    }

    /// Two maps, `wm_a` and `wm_b`, each with a camp pin and a pin of `lot`, set as primary and secondary, their player pins
    /// the camps; the current area's tag `lot`. Gives the world, the area, the maps and their pins (camp, lot) in that order.
    fn two_maps_in(lot: &str) -> (World, u32, (u32, u32), (u32, u32), (u32, u32)) {
        let (mut w, area) = crate::test_support::world();
        w.add_world_maps(vec![
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")]),
            fixture_map("wm_b", vec![fixture_pin("b_camp", "camp"), fixture_pin("b_lot", "lot")]),
        ]);
        let id = |w: &World, t: &str| w.by_tag(t, 0).unwrap();
        let (a, b) = (id(&w, "wm_a"), id(&w, "wm_b"));
        let pa = (id(&w, "a_camp"), id(&w, "a_lot"));
        let pb = (id(&w, "b_camp"), id(&w, "b_lot"));
        let wm = &mut w.interface.world_map;
        wm.primary = a;
        wm.secondary = b;
        wm.maps.get_mut(&a).unwrap().player = pa.0;
        wm.maps.get_mut(&b).unwrap().player = pb.0;
        w.get_mut(area).unwrap().tag = lot.into();
        (w, area, (a, b), pa, pb)
    }

    /// 0x00700D80 → RefreshPlayerPins 0x00700A90 (0x00700DA5): the refresh after the set moves the secondary's player pin too,
    /// not only the new primary's.
    #[test]
    fn set_world_map_primary_0x00700d80_refreshes_the_secondary_too() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert!(set_primary(&mut w, vec![Value::Object(a)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, b));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.1, pb.1));
    }

    /// 0x00700D80: the refresh (0x00700DA5) is called whatever the setter took; with the primary cleared by an id that is
    /// no map, the secondary's player pin still moves.
    #[test]
    fn set_world_map_primary_0x00700d80_refreshes_after_clearing_the_primary() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert!(set_primary(&mut w, vec![Value::Object(pa.1)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (OBJECT_INVALID, b));
        assert_eq!(wm.maps[&b].player, pb.1);
        assert_eq!(
            wm.maps[&a].player, pa.0,
            "a map no longer primary nor secondary is not refreshed"
        );
    }

    /// 0x00700D80 → 0x00700A90: a map with no pin of the current area keeps the player pin it had.
    #[test]
    fn set_world_map_primary_0x00700d80_keeps_the_pin_where_no_pin_is_the_area() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("elsewhere");
        assert!(set_primary(&mut w, vec![Value::Object(a)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!(wm.primary, a);
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.0, pb.0));
    }

    /// 0x00700DB0: the id -1 (CMP at 0x00700DB4, OBJECT_INVALID) takes the branch that hands the setter 0 (0x00700DEE): the
    /// secondary is cleared, the primary untouched, and the refresh (0x00700DF4) still moves the primary's player pin.
    #[test]
    fn set_world_map_secondary_0x00700db0_clears_on_minus_one_and_refreshes() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert_eq!(OBJECT_INVALID as i32, -1);
        assert!(set_secondary(&mut w, vec![Value::Object(OBJECT_INVALID)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, OBJECT_INVALID));
        assert_eq!(wm.maps[&a].player, pa.1);
        assert_eq!(wm.maps[&b].player, pb.0, "a map no longer secondary is not refreshed");
    }

    /// 0x00700DB0: an id that is no map gives null (0x005D5A00) and the refresh (0x00700DDC) still runs: the primary's
    /// player pin moves.
    #[test]
    fn set_world_map_secondary_0x00700db0_refreshes_after_clearing_for_no_map() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        assert!(set_secondary(&mut w, vec![Value::Object(pb.1)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, OBJECT_INVALID));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.1, pb.0));
    }

    /// 0x00700DB0 → 0x00700A90 (0x00700DDC): the refresh after the set moves both maps' player pins, the primary's too.
    #[test]
    fn set_world_map_secondary_0x00700db0_refreshes_the_primary_too() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        w.interface.world_map.secondary = OBJECT_INVALID;
        assert!(set_secondary(&mut w, vec![Value::Object(b)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!((wm.primary, wm.secondary), (a, b));
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.1, pb.1));
    }

    /// 0x00700DB0 → 0x00700A90: a map with no pin of the current area keeps the player pin it had.
    #[test]
    fn set_world_map_secondary_0x00700db0_keeps_the_pin_where_no_pin_is_the_area() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("elsewhere");
        assert!(set_secondary(&mut w, vec![Value::Object(b)]).is_ok());
        let wm = &w.interface.world_map;
        assert_eq!(wm.secondary, b);
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.0, pb.0));
    }

    /// 0x00700A90: with no current area (`CCModule::CurrentArea` 0x005FE470 null: no stage and no controlled creature,
    /// `JZ` at 0x00700AA7) neither map's player pin moves.
    #[test]
    fn refresh_player_pins_0x00700a90_does_nothing_with_no_current_area() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        w.party_state.selection.clear();
        w.refresh_player_pins();
        let wm = &w.interface.world_map;
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.0, pb.0));
    }

    /// 0x00700A90 runs `SetPlayerLocationByArea` (0x007C5D60) on the primary (CALL at 0x00700AC9) and on the secondary
    /// (CALL at 0x00700AEF): each map's own pin of the current area becomes its player pin.
    #[test]
    fn refresh_player_pins_0x00700a90_moves_the_primary_and_the_secondary() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("lot");
        w.refresh_player_pins();
        let wm = &w.interface.world_map;
        assert_eq!(wm.maps[&a].player, pa.1);
        assert_eq!(wm.maps[&b].player, pb.1);
    }

    /// 0x007C5D60 walks the map's pins in order and stops at the first whose area matches (`JNZ` at 0x007C5DD6): of two
    /// pins of the area, the first listed is the player pin.
    #[test]
    fn refresh_player_pins_0x00700a90_takes_the_first_pin_of_the_area() {
        let (mut w, area) = crate::test_support::world();
        w.add_world_maps(vec![fixture_map(
            "wm_a",
            vec![
                fixture_pin("a_camp", "camp"),
                fixture_pin("a_first", "lot"),
                fixture_pin("a_second", "lot"),
            ],
        )]);
        let a = w.by_tag("wm_a", 0).unwrap();
        let first = w.by_tag("a_first", 0).unwrap();
        w.interface.world_map.primary = a;
        w.get_mut(area).unwrap().tag = "lot".into();
        w.refresh_player_pins();
        assert_eq!(w.interface.world_map.maps[&a].player, first);
    }

    /// 0x007C5D60 with no pin of the area returns at 0x007C5DDF without a set: each map keeps the player pin it had.
    #[test]
    fn refresh_player_pins_0x00700a90_keeps_the_pin_where_no_pin_matches() {
        let (mut w, _, (a, b), pa, pb) = two_maps_in("elsewhere");
        w.refresh_player_pins();
        let wm = &w.interface.world_map;
        assert_eq!((wm.maps[&a].player, wm.maps[&b].player), (pa.0, pb.0));
    }

    /// 0x00700A90 tests each map apart (`JZ` at 0x00700ABD for the primary, 0x00700AE3 for the secondary): with no primary
    /// the secondary is still refreshed, and with no secondary the primary is.
    #[test]
    fn refresh_player_pins_0x00700a90_skips_a_map_not_set() {
        let (mut w, _, (_, b), _, pb) = two_maps_in("lot");
        w.interface.world_map.primary = OBJECT_INVALID;
        w.refresh_player_pins();
        assert_eq!(w.interface.world_map.maps[&b].player, pb.1);
        let (mut w, _, (a, _), pa, _) = two_maps_in("lot");
        w.interface.world_map.secondary = OBJECT_INVALID;
        w.refresh_player_pins();
        assert_eq!(w.interface.world_map.maps[&a].player, pa.1);
    }

    /// 0x00700A90 asks `CCModule::CurrentArea` (0x005FE470), which answers the character stage while it is switched to
    /// (+0x388 with its byte +0x45C, 0x005FE481) before the controlled creature's area.
    #[test]
    fn refresh_player_pins_0x00700a90_takes_the_stage_as_the_current_area() {
        let (mut w, _, (a, _), pa, _) = two_maps_in("elsewhere");
        let stage = w.add(ObjectType::Area, "lot", "lot", w.module(), Vec3::ZERO);
        w.stage_area = Some(stage);
        w.refresh_player_pins();
        assert_eq!(w.interface.world_map.maps[&a].player, pa.1);
    }

    /// One map `wm_a` with pins of the given areas, tagged `p0`, `p1`, ...; its player pin set to `p0`. Gives the world, the
    /// map and its pins in order.
    fn map_of_areas(areas: &[&str]) -> (World, u32, Vec<u32>) {
        let mut w = World::default();
        let pins = areas
            .iter()
            .enumerate()
            .map(|(i, a)| fixture_pin(&format!("p{i}"), a))
            .collect();
        w.add_world_maps(vec![fixture_map("wm_a", pins)]);
        let a = w.by_tag("wm_a", 0).unwrap();
        let ids: Vec<u32> = (0..areas.len())
            .map(|i| w.by_tag(&format!("p{i}"), 0).unwrap())
            .collect();
        w.interface.world_map.maps.get_mut(&a).unwrap().player = ids[0];
        (w, a, ids)
    }

    /// The load's call (0x007C7DD0 → 0x007C5D60 at 0x007C814A) with the area string `player` on `wm_a`.
    fn set_by_area(w: &mut World, player: &str) {
        w.restore_world_map_routes(&[("wm_a".into(), player.into(), vec![], vec![])]);
    }

    /// `MapObject::SetPlayerLocationByArea` 0x007C5D60: the pin whose area string (+0x158) is the one given becomes the
    /// map's player pin (+0x16C's setter, 0x007C5E1A).
    #[test]
    fn set_player_location_by_area_0x007c5d60_sets_the_pin_of_the_area() {
        let (mut w, a, ids) = map_of_areas(&["camp", "lot", "den"]);
        set_by_area(&mut w, "den");
        assert_eq!(w.interface.world_map.maps[&a].player, ids[2]);
        set_by_area(&mut w, "lot");
        assert_eq!(w.interface.world_map.maps[&a].player, ids[1]);
    }

    /// 0x007C5D60 scans from index 0 and breaks at the first match (`JNZ` at 0x007C5DD6): of pins sharing the area, the
    /// first listed is taken, by either caller.
    #[test]
    fn set_player_location_by_area_0x007c5d60_takes_the_first_pin_of_the_area() {
        let (mut w, a, ids) = map_of_areas(&["camp", "lot", "lot"]);
        set_by_area(&mut w, "lot");
        assert_eq!(w.interface.world_map.maps[&a].player, ids[1]);
    }

    /// 0x007C5D60 compares with `std::operator==` (0x004C0DE0): exactly, so another case matches no pin and the map keeps
    /// its pin.
    #[test]
    fn set_player_location_by_area_0x007c5d60_compares_exactly() {
        let (mut w, a, ids) = map_of_areas(&["camp", "lot"]);
        for other in ["LOT", "Lot", "lot ", " lot"] {
            set_by_area(&mut w, other);
            assert_eq!(w.interface.world_map.maps[&a].player, ids[0], "{other:?}");
        }
        set_by_area(&mut w, "lot");
        assert_eq!(w.interface.world_map.maps[&a].player, ids[1]);
    }

    /// 0x007C5D60 with no pin of the area falls out of the loop (0x007C5DDF) without calling the setter: the map keeps the
    /// pin it had, whichever it was.
    #[test]
    fn set_player_location_by_area_0x007c5d60_keeps_the_pin_where_none_matches() {
        let (mut w, a, ids) = map_of_areas(&["camp", "lot"]);
        w.interface.world_map.maps.get_mut(&a).unwrap().player = ids[1];
        set_by_area(&mut w, "nowhere");
        assert_eq!(w.interface.world_map.maps[&a].player, ids[1]);
        w.interface.world_map.maps.get_mut(&a).unwrap().player = OBJECT_INVALID;
        set_by_area(&mut w, "nowhere");
        assert_eq!(w.interface.world_map.maps[&a].player, OBJECT_INVALID);
    }

    /// 0x007C5D60 searches whatever the string: an empty one names a pin whose area is empty (caller 0x007C7DD0 passes the
    /// saved string unchecked, 0x007C814A), and with no such pin the map keeps its pin.
    #[test]
    fn set_player_location_by_area_0x007c5d60_matches_an_empty_area() {
        let (mut w, a, ids) = map_of_areas(&["camp", "", "lot"]);
        set_by_area(&mut w, "");
        assert_eq!(w.interface.world_map.maps[&a].player, ids[1]);
        let (mut w, a, ids) = map_of_areas(&["camp", "lot"]);
        set_by_area(&mut w, "");
        assert_eq!(w.interface.world_map.maps[&a].player, ids[0]);
    }

    /// 0x007C5D60 searches only its own map's pins (+0xD0): another map's pin of the area is never taken, and the other
    /// map's player pin does not move.
    #[test]
    fn set_player_location_by_area_0x007c5d60_searches_only_its_own_map() {
        let mut w = World::default();
        w.add_world_maps(vec![
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp")]),
            fixture_map("wm_b", vec![fixture_pin("b_camp", "camp"), fixture_pin("b_lot", "lot")]),
        ]);
        let id = |w: &World, t: &str| w.by_tag(t, 0).unwrap();
        let (a, b) = (id(&w, "wm_a"), id(&w, "wm_b"));
        let (a_camp, b_camp) = (id(&w, "a_camp"), id(&w, "b_camp"));
        w.interface.world_map.maps.get_mut(&a).unwrap().player = a_camp;
        w.interface.world_map.maps.get_mut(&b).unwrap().player = b_camp;
        set_by_area(&mut w, "lot");
        assert_eq!(w.interface.world_map.maps[&a].player, a_camp);
        assert_eq!(w.interface.world_map.maps[&b].player, b_camp);
    }

    #[test]
    fn map_object_load_from_resource_names_the_image_by_the_client_language() {
        assert_eq!(map_image_name("map_a", FIXTURE_LANGUAGE, |_| true), "map_a_fr-fr.dds");
        assert_eq!(
            map_image_name("map_a", FIXTURE_LANGUAGE, |f| f == "map_a_en-us.dds"),
            "map_a_en-us.dds"
        );
    }

    /// 0x007C914F: the image is the language's name whenever the resource manager has it, asked for that name only; where it
    /// has not, the "_en-us.dds" name is taken without asking again (0x007C9151..0x007C9191).
    #[test]
    fn map_object_load_from_resource_0x007c8e40_falls_back_to_en_us_only_without_the_languages_image() {
        let asked = std::cell::RefCell::new(Vec::new());
        let has = |f: &str| {
            asked.borrow_mut().push(f.to_owned());
            false
        };
        assert_eq!(map_image_name("map_b", FIXTURE_LANGUAGE, has), "map_b_en-us.dds");
        assert_eq!(*asked.borrow(), ["map_b_fr-fr.dds"]);
        assert_eq!(
            map_image_name("map_b", FIXTURE_LANGUAGE, |f| f == "map_b_fr-fr.dds"),
            "map_b_fr-fr.dds"
        );
    }

    /// 0x007C8EB7..0x007C8EED: the tag is read with an empty default, so a map with no tag is still a map, with "" its tag.
    #[test]
    fn map_object_load_from_resource_0x007c8e40_keeps_a_map_with_no_tag() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map("", vec![fixture_pin("p_a", "area")])]);
        let wm = &w.interface.world_map;
        assert_eq!(wm.maps.len(), 1);
        let id = wm.map_tagged("").expect("the map of the empty tag");
        assert_eq!(wm.maps[&id].tag, "");
    }

    /// 0x007C8F7B: ".map" goes after the parent only when it is not empty; a map of no parent is no child, even where a
    /// map's resource name is ".map" itself.
    #[test]
    fn map_object_load_from_resource_0x007c8e40_a_map_of_no_parent_is_no_child() {
        let got = merged(vec![
            loaded(".map", "wm_dot", "", "p_dot"),
            loaded("b.map", "wm_b", "", "p_b"),
        ]);
        assert_eq!(got, [entry("wm_dot", &["p_dot"]), entry("wm_b", &["p_b"])]);
        let got = merged(vec![
            loaded("a.map", "wm_a", "", "p_a"),
            loaded("c.map", "wm_c", "a", "p_c"),
        ]);
        assert_eq!(got, [entry("wm_a", &["p_a", "p_c"])]);
    }

    /// 0x007C8F90..0x007C8FCD: the map's kind (+0x70), its world map number, is the file's.
    #[test]
    fn map_object_load_from_resource_0x007c8e40_keeps_the_files_kind() {
        let mut w = World::default();
        w.add_world_maps(vec![MapDef {
            kind: 7,
            ..fixture_map("wm_k", Vec::new())
        }]);
        let id = w.interface.world_map.map_tagged("wm_k").unwrap();
        assert_eq!(w.interface.world_map.maps[&id].kind, 7);
    }

    /// 0x007C9220..0x007C92F9: each pin of the list is made in the file's order and appended to the map's pins (+0xD0), its
    /// owner the map (0x007C9261).
    #[test]
    fn map_object_load_from_resource_0x007c8e40_appends_the_pins_in_order_owned_by_the_map() {
        let mut w = World::default();
        let tags = ["p_3", "p_1", "p_2"];
        w.add_world_maps(vec![
            fixture_map("wm_a", tags.iter().map(|t| fixture_pin(t, "area")).collect()),
            fixture_map("wm_b", vec![fixture_pin("p_b", "area")]),
        ]);
        let wm = &w.interface.world_map;
        let a = wm.map_tagged("wm_a").unwrap();
        let got: Vec<_> = wm.maps[&a].pins.iter().map(|p| wm.pins[p].def.tag.as_str()).collect();
        assert_eq!(got, tags);
        assert!(wm.maps[&a].pins.iter().all(|p| wm.pins[p].map == a));
    }

    /// 0x007C9377..0x007C93E0: each trail of the list is appended to the map's trails (+0xEC) in the file's order.
    #[test]
    fn map_object_load_from_resource_0x007c8e40_appends_the_trails_in_order() {
        let trail = |a: &str, b: &str, x: i32| TrailDef {
            pins: (a.into(), b.into()),
            points: vec![(x, x)],
        };
        let trails = vec![trail("p_b", "p_a", 1), trail("p_a", "p_c", 2), trail("p_c", "p_b", 3)];
        let mut w = World::default();
        w.add_world_maps(vec![MapDef {
            trails: trails.clone(),
            ..fixture_map("wm_t", Vec::new())
        }]);
        let id = w.interface.world_map.map_tagged("wm_t").unwrap();
        let got = &w.interface.world_map.maps[&id].trails;
        let key = |t: &TrailDef| (t.pins.clone(), t.points.clone());
        assert_eq!(
            got.iter().map(key).collect::<Vec<_>>(),
            trails.iter().map(key).collect::<Vec<_>>()
        );
    }

    /// 0x007C91D5 and 0x007C932B: a file with no pin list or no trail list gives a map with no pins or no trails.
    #[test]
    fn map_object_load_from_resource_0x007c8e40_no_lists_give_no_pins_or_trails() {
        let mut w = World::default();
        w.add_world_maps(vec![fixture_map("wm_e", Vec::new())]);
        let wm = &w.interface.world_map;
        let id = wm.map_tagged("wm_e").unwrap();
        assert!(wm.maps[&id].pins.is_empty() && wm.maps[&id].trails.is_empty());
        assert!(wm.pins.is_empty());
    }

    /// Fixture: a language the install may have a map image for.
    const FIXTURE_LANGUAGE: &str = "fr-fr";
}
