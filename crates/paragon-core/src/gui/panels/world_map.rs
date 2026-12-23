//! The world map's screen: what its movie reads of the record, the four messages it sends, and the poll that carries a
//! journey's leg through its area's load.
//!
//! The movie (`worldmap.gfx`) reads the primary map ([`WorldMapView`]), takes the click on a pin and sends
//! `AreaTransition`, sends the pre-transition as its animation of the route begins, the swap from its toggle button,
//! and `WorldMapClosed` at every take-down of its scene. While a leg's area loads behind it, the engine's load step 7
//! asks it each frame whether it is still travelling; once the load has come to that step and the route is drawn, it is
//! told the area is loaded (`AreaLoadedNotify`), animates the last point and stops, and the load goes on. When the load
//! is over the loading mode's leave takes the scene down, which closes the journey.
//!
//! Without the movie (the screen not played) there is nothing to animate: the poll sends the pre-transition itself and
//! the close after the load, so a journey runs headless as it does on screen.

use super::openers::{flag, index};
use crate::game::Game;
use crate::gui::GameMode;
use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;
use crate::gui::views::{Invoke, PinView};
use crate::scripting::event_types::area_load;
use crate::world::World;
use crate::world::worldmap::journey::TravelState;
use crate::world::worldmap::journey::world_map_closed;
use crate::world::worldmap::journey::world_map_pre_transition;
use crate::world::worldmap::journey::world_map_travel;
use crate::world::worldmap::{Pin, WorldMap};
use std::fmt::Write as _;
use std::io::Write as _;

/// The world map as the movie reads it (`WorldMap.PrimaryMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldMapView {
    pub map_tag: String,
    /// `Type`: the row of `worldmaps` (table 171), 1 the wide open world, 2 Denerim.
    pub kind: i32,
    /// The secondary map's row of `worldmaps`, none without one: the map the toggle button swaps to.
    pub other: Option<i32>,
    /// `ResourceName`: the map's picture.
    pub resource: String,
    pub pins: Vec<PinView>,
    /// `PlayerLocation.AreaTag`: the player's marker, and the journey's start the movie sends.
    pub player_area: String,
    /// `GUITravelStatus`, which the movie observes to draw the route and animate it.
    pub travel_status: u8,
    /// `GUIStatus` (`WorldMap` +0x98, an unsigned attribute the constructor 0x00701F70 names): what a script last set
    /// (`ForScript_SetWorldMapGuiStatus` 0x006FFB00), 0 in a new map. The movie reads it for whether the pins may be
    /// used (2) or only read (1).
    pub gui_status: u32,
    /// `LastClickedPinIndex` (`WorldMap` +0xB8, unsigned, 0 in a new map): the index of the primary map's pin last
    /// clicked, which a save keeps.
    pub last_clicked_pin: u32,
    /// `TravelPathBeforeRandomEncounter`, `TravelPathAfterRandomEncounter`.
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

impl WorldMapView {
    /// The primary map as the movie reads it, none without one. `text` gives a string id's text; `resource` the picture
    /// of a `worldmaps` row ([`crate::world::worldmap::maps::map_image_name`]).
    pub fn of(wm: &WorldMap, text: &dyn Fn(u32) -> String, resource: impl FnOnce(i32) -> String) -> Option<Self> {
        let (id, map) = wm.primary()?;
        Some(Self {
            map_tag: map.tag().to_owned(),
            kind: map.kind(),
            other: wm.secondary().map(|(_, m)| m.kind()),
            resource: resource(map.kind()),
            pins: {
                let mut pins = Vec::with_capacity(map.pins().len());
                pins.extend(wm.pins_of(id).map(|(_, p)| pin_view(p, text)));
                pins
            },
            player_area: wm.player_area(map).to_owned(),
            travel_status: wm.travel_state().number(),
            // The attribute is unsigned (`SmartData::Attribute<unsigned int>`): a script's negative number reads as its
            // 32 bits.
            gui_status: wm.gui_status() as u32,
            last_clicked_pin: wm.last_clicked_pin(),
            before: map.route_before_encounter().to_vec(),
            after: map.route_after_encounter().to_vec(),
        })
    }
}

/// A pin as the movies read it (`Locations.<n>.*`).
pub fn pin_view(p: &Pin, text: &dyn Fn(u32) -> String) -> PinView {
    let (x, y) = p.place();
    PinView {
        name: p.display_name(text),
        tooltip: text(p.tooltip()),
        tag: p.tag().to_owned(),
        area: p.area().to_owned(),
        kind: p.icon(),
        state: p.status().0,
        x,
        y,
        recently_activated: p.recently_activated(),
    }
}

/// Where a leg of a journey is: none, the pre-transition sent and the load not yet begun, or the load under way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leg {
    #[default]
    None,
    Sent,
    Loading,
}

/// What the poll keeps between frames: the party's area last seen (an area changed within a frame is a load made), and,
/// without the movie, the journey's state its pre-transition was sent in.
#[derive(Clone, Copy, Debug, Default)]
pub struct TravelPoll {
    area: u32,
    sent_in: Option<TravelState>,
}

/// The area load's events, `AREALOAD_PRELOADEXIT` 38 to `AREALOADSAVE_POSTLOADEXIT` 43: one queued is a load under way.
const AREA_LOAD_EVENTS: std::ops::RangeInclusive<i32> =
    area_load::PRELOADEXIT..=area_load::POSTLOADEXIT + area_load::SAVED_STEP;

/// Clear any hover tooltip currently displayed by `tooltips.gfx` when world-map travel begins.
///
/// Improvement over the exe: `WorldMap.as` sets `Behaviour.DisplayTooltip.Enabled = false` in `AnimatePathStart`
/// without calling `HideTooltip()`, so in the game the pin's tooltip stays over the route as it animates where the
/// cursor stays on the pin, and over the load that follows, whose task draws every movie as it stands
/// (`UpdateAndRenderLoadingGUITask::Execute` 0x00528940: `DrawGuiMovies`) while only the loading scenes are stepped.
/// The tooltip is cleared at the travel click and at the route's start instead (no exe handler writes it there:
/// `WorldMap.cpp`'s travel and pre-transition handlers).
fn clear_active_tooltips(t: &mut Tree) {
    for key in ["GUITooltips.TooltipText", "GUI.TooltipText"] {
        if let Some(value) = t.written.get_mut(key)
            && !value.is_empty()
        {
            value.clear();
        }
    }
}

/// The world map's messages. True where it was one; what the host's log is told goes to `log`.
pub fn message_with(message: &str, t: &mut Tree, game: &mut Game<'_>, log: &mut Vec<String>) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        // The click: the start's area and the destination's index in the primary map's pins.
        "GameModeController.AreaTransition" => {
            let mut a = args.split_whitespace();
            let from = a.next().unwrap_or("");
            match a.next().and_then(index) {
                Some(index) if world_map_travel(game, from, index) => {
                    clear_active_tooltips(t);
                    let tag = t.worldmap.pins.get(index).map(|p| p.tag.as_str());
                    log.push(format!("world map: travel to {tag:?} from {from}"));
                }
                Some(_) => {}
                None => log.push(format!("world map: no pin {args}")),
            }
        }
        // `WorldMapClosedMessage::Read` (0x007749C0): reads a full 32-bit integer via `ReadUInt32` (0x004EAC40)
        // and delivers it as integer 0 of `EVENT_TYPE_WORLDMAP_CLOSED` (0 on missing or unparseable input).
        "WorldMap.WorldMapClosed" => {
            let mut stream = crate::gui::panels::messages::InputStringStream::new(args);
            world_map_closed(game, stream.read_u32().unwrap_or(0) as i32);
        }
        // The movie has begun to animate the route: the leg's transition, the load waiting on the movie.
        "WorldMap.WorldMapPreTransition" => {
            clear_active_tooltips(t);
            world_map_pre_transition(game);
            game.world.set_world_map_movie_travelling(true);
            t.map_leg = Leg::Sent;
            t.map_motion = None;
        }
        // The toggle button (enabled while `WorldMap.SecondaryMap` is set): the movie then draws the other map.
        "WorldMap.WorldMapSwapMaps" => {
            if game.world.world_map_swap_maps() {
                log.push("world map: the primary and secondary maps swapped".to_owned());
            }
        }
        _ => return false,
    }
    true
}

/// [`travel_with`] for a caller with no scripts in hand: the events go through the world's own script machine.
pub fn travel(t: &mut Tree, world: &mut World, poll: &mut TravelPoll, log: &mut Vec<String>) {
    travel_with(t, &mut crate::game::Game::bare(world), poll, log);
}

/// The journey's leg, each frame: with the movie, its answers carried to the load's hold; without it, the leg run by
/// the poll itself.
pub fn travel_with(t: &mut Tree, game: &mut Game<'_>, poll: &mut TravelPoll, log: &mut Vec<String>) {
    if !t.map_movie && game.world.world_map().travel_state() == TravelState::Idle {
        // An explicit close (including a cancellation) already delivered the event.
        poll.sent_in = None;
        t.map_leg = Leg::None;
        return;
    }
    if load_finished(game.world, &mut t.map_leg, &mut poll.area, log) {
        if t.map_movie {
            // FinishScene sends WorldMapClosed when the movie comes down.
            if matches!(t.top(), Screen::WorldMap | Screen::FadeMap) {
                t.full_screens.pop();
            }
        } else {
            poll.sent_in = None;
            world_map_closed(game, 1);
            return;
        }
    }
    if t.map_movie {
        poll_movie(t, game.world, log);
    } else {
        run_leg_without_movie(t, game, poll);
    }
}

/// GameModeLoading::Leave closes the scene it kept (0x006C5A3E). The party can change area
/// between polls, and a cutscene can take the mode before the last load event runs. Both
/// the movie and its fallback wait for the same end of the load.
fn load_finished(world: &World, leg: &mut Leg, area: &mut u32, log: &mut Vec<String>) -> bool {
    let here = world.place(world.hero()).map_or(0, |h| h.area);
    let moved = std::mem::replace(area, here) != here;
    if *leg == Leg::None {
        return false;
    }
    let loading = world.game_mode_controller().mode() == GameMode::Loading
        || AREA_LOAD_EVENTS.clone().any(|kind| world.has_queued(kind));
    if *leg == Leg::Sent && (loading || moved) {
        *leg = Leg::Loading;
        log.push("world map: the leg's area loads".to_owned());
    }
    if *leg == Leg::Loading && !loading {
        *leg = Leg::None;
        log.push("world map: the leg's load is over: the screen closes".to_owned());
        return true;
    }
    false
}

/// While the leg is under way the movie's answer to `GetTravelling` holds the load
/// (`GUIWorldMap::PollTravelDone` 0x0072EDC0). A travelling movie no longer animating is
/// told the area is loaded at every poll that finds it so. Each answer is polled once.
fn poll_movie(t: &mut Tree, world: &mut World, log: &mut Vec<String>) {
    if t.map_leg == Leg::None {
        return;
    }
    let Some((travelling, animating)) = t.map_motion.take() else {
        return;
    };
    if world.world_map().movie_travelling() != travelling {
        log.push(format!(
            "world map: the movie travelling {travelling}, animating {animating}"
        ));
    }
    world.set_world_map_movie_travelling(travelling);
    if travelling && !animating && world.world_map_load_waits() {
        log.push("world map: the route is drawn and the load waits: AreaLoadedNotify".to_owned());
        t.invokes.push(Invoke::new("worldmap", "WorldMap", "AreaLoadedNotify"));
    }
}

/// The leg without the movie: the pre-transition sent once for each state of the journey while the map is asked up (a
/// refused encounter's transition, completing it at once, sends the next), then the screen taken down.
fn run_leg_without_movie(t: &mut Tree, game: &mut Game<'_>, poll: &mut TravelPoll) {
    let state = game.world.world_map().travel_state();
    if poll.sent_in == Some(state) || !game.world.world_map().screen_asked() {
        return;
    }
    poll.sent_in = Some(state);
    world_map_pre_transition(game);
    t.map_leg = Leg::Sent;
    t.full_screens.pop_all();
}

/// The movie's writes of the primary map's pins' `RecentlyActivated` kept on the pins: the movie writes a pin's back
/// once it has shown the flash, so the pin flashes once (the attribute is the pin's own, `MapLocation` +0x1A8, which a
/// save keeps). `WorldMap.PrimaryMap.Locations.<n>.RecentlyActivated` is the primary map's n-th pin; "true" or "1" sets
/// it, any other text clears it. Each write is taken out of the tree. True where a pin took one.
pub fn take_recently_activated(tree: &mut Tree, wm: &mut WorldMap) -> bool {
    let Some((map, primary)) = wm.primary() else {
        return false;
    };
    take_indexed_pin_writes(
        tree,
        primary.pins().len(),
        "WorldMap.PrimaryMap",
        "RecentlyActivated",
        |n, v| {
            let pin = wm.map(map).expect("the primary map is still present").pins()[n];
            wm.set_pin_recently_activated(pin, matches!(v, "true" | "1"));
            true
        },
    )
}

/// Take each write to `<map>.Locations.<n>.<field>` in pin order. True if any index and value were accepted.
pub(super) fn take_indexed_pin_writes(
    tree: &mut Tree,
    count: usize,
    map: &str,
    field: &str,
    mut apply: impl FnMut(usize, &str) -> bool,
) -> bool {
    const PATH_CAPACITY: usize = 128;
    if tree.written.is_empty() {
        return false;
    }
    // Keep the WorldMap and FadeMap paths on the stack. Reuse one buffer for longer paths.
    let mut path = [0; PATH_CAPACITY];
    let mut long_path = String::new();
    let mut taken = false;
    for n in 0..count {
        let mut spare = path.as_mut_slice();
        let key = if write!(spare, "{map}.Locations.{n}.{field}").is_ok() {
            let len = PATH_CAPACITY - spare.len();
            str::from_utf8(&path[..len]).expect("formatted path is UTF-8")
        } else {
            long_path.clear();
            write!(long_path, "{map}.Locations.{n}.{field}").expect("writing to a String succeeds");
            long_path.as_str()
        };
        if let Some(v) = tree.written.remove(key) {
            taken |= apply(n, &v);
        }
    }
    taken
}

/// The common fields of a pin (`Name`, `State`, `AreaTag`, `Tag`, `X`, `Y`) shared with the Fade map.
pub(super) fn pin_field(p: &PinView, field: &str) -> Option<String> {
    match field {
        "Name" => Some(p.name.clone()),
        "State" => Some(p.state.to_string()),
        "AreaTag" => Some(p.area.clone()),
        "Tag" => Some(p.tag.clone()),
        "X" => Some(p.x.to_string()),
        "Y" => Some(p.y.to_string()),
        _ => None,
    }
}

/// The world map as its movie reads it below the root `WorldMap`: its status, the primary map (its kind, picture, pins
/// and the player's area), the secondary map's toggle, and the travel's route. The pin list's own text is empty; it
/// tells its observers when a pin's tag or state changes (lists.rs).
impl crate::gui::tree::Tree {
    /// A path below `WorldMap`.
    pub(crate) fn world_map_path(&self, rest: &[&str]) -> Option<String> {
        let w = &self.worldmap;
        match rest {
            ["GUIStatus"] => Some(w.gui_status.to_string()),
            ["GUITravelStatus"] => Some(w.travel_status.to_string()),
            ["LastClickedPinIndex"] => Some(w.last_clicked_pin.to_string()),
            ["OpenedFromAreaMap"] => Some("0".into()),
            // `Attribute<MapObject*, PointerMemberLookup>` (WorldMap+0x78, 0x00702175, vftable 0x00B15494): formats
            // the pointer via `IntegerToECString<T*>` (0x006BF9F0) — `"0"` when NULL, a non-zero decimal integer
            // string when non-NULL.
            ["SecondaryMap"] => Some(if w.other.is_some() { "1" } else { "0" }.into()),
            ["SecondaryMap", "Type"] => w.other.map(|k| k.to_string()),
            ["PrimaryMap", "Type"] => Some(w.kind.to_string()),
            ["PrimaryMap", "ResourceName"] => Some(w.resource.clone()),
            ["PrimaryMap", "PlayerLocation", "AreaTag"] => Some(w.player_area.clone()),
            ["PrimaryMap", "Locations"] => Some(String::new()),
            // The route's points, before the random encounter (its last the encounter's) and after it.
            [
                "PrimaryMap",
                list @ ("TravelPathBeforeRandomEncounter" | "TravelPathAfterRandomEncounter"),
                n,
                f,
            ] => {
                let points = if *list == "TravelPathBeforeRandomEncounter" {
                    &w.before
                } else {
                    &w.after
                };
                let (x, y) = points.get(index(n)?)?;
                match *f {
                    "X" => Some(x.to_string()),
                    "Y" => Some(y.to_string()),
                    _ => None,
                }
            }
            ["PrimaryMap", "Locations", n, f] => {
                let p = w.pins.get(index(n)?)?;
                match *f {
                    "Type" => Some(p.kind.to_string()),
                    "Tooltip" => Some(p.tooltip.clone()),
                    "RecentlyActivated" => Some(flag(p.recently_activated)),
                    _ => pin_field(p, f),
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldmap::test_support::{LOTHERING, campaign};

    /// The movie's `RecentlyActivated` of a primary map's pin is kept on the pin of that index, "true" or "1" setting
    /// it and any other text clearing it, each write taken out of the tree.
    #[test]
    fn the_movies_recently_activated_is_kept_on_the_primary_maps_pins() {
        let (mut w, _) = campaign();
        let path = format!("WorldMap.PrimaryMap.Locations.{LOTHERING}.RecentlyActivated");
        let other = format!("WorldMap.PrimaryMap.Locations.0{LOTHERING}.RecentlyActivated");
        let flashed = |wm: &WorldMap| {
            let (id, _) = wm.primary().expect("the primary map");
            wm.pins_of(id)
                .nth(LOTHERING)
                .is_some_and(|(_, p)| p.recently_activated())
        };
        let mut tree = Tree::default();
        tree.written.insert(other.clone(), "1".into());
        assert!(!take_recently_activated(&mut tree, w.world_map_mut()));
        tree.written.insert(path.clone(), "1".into());
        assert!(take_recently_activated(&mut tree, w.world_map_mut()));
        assert!(flashed(w.world_map()));
        tree.written.insert(path, "false".into());
        assert!(take_recently_activated(&mut tree, w.world_map_mut()));
        assert!(!flashed(w.world_map()));
        assert_eq!(tree.written, [(other, "1".into())].into());
    }

    /// Pins the improvement over the exe of [`clear_active_tooltips`]: the travel click clears a hovered pin's
    /// tooltip, which `WorldMap.as`'s `AnimatePathStart` leaves up.
    #[test]
    fn world_map_travel_clears_active_hover_tooltip_text() {
        let (mut w, _) = campaign();
        let mut tree = Tree::default();
        tree.written
            .insert("GUITooltips.TooltipText".into(), "Bann Loren's Lands".into());
        tree.written.insert("GUI.TooltipText".into(), "Fixed tip".into());
        tree.written.insert("GUI.Other".into(), "keep".into());

        let mut log = Vec::new();
        assert!(message_with(
            "WorldMap.WorldMapPreTransition",
            &mut tree,
            &mut crate::game::Game::bare(&mut w),
            &mut log,
        ));
        assert_eq!(tree.get("GUITooltips.TooltipText").as_deref(), Some(""));
        assert_eq!(tree.get("GUI.TooltipText").as_deref(), Some(""));
        assert_eq!(tree.get("GUI.Other").as_deref(), Some("keep"));
    }

    /// `WorldMapClosedMessage::Read` (0x007749C0) parses a full 32-bit integer via `ReadUInt32` (0x004EAC40) and
    /// passes it directly as integer 0 of `EVENT_TYPE_WORLDMAP_CLOSED`, defaulting to `0` on missing/invalid text.
    #[test]
    fn world_map_closed_passes_full_i32_argument() {
        for (msg, expected) in [
            ("WorldMap.WorldMapClosed", 0),
            ("WorldMap.WorldMapClosed 0", 0),
            ("WorldMap.WorldMapClosed 1", 1),
            ("WorldMap.WorldMapClosed 2", 2),
            ("WorldMap.WorldMapClosed -1", -1),
            ("WorldMap.WorldMapClosed 42", 42),
            ("WorldMap.WorldMapClosed invalid", 0),
        ] {
            let (mut w, _) = campaign();
            let mut tree = Tree::default();
            let mut log = Vec::new();
            assert!(message_with(
                msg,
                &mut tree,
                &mut crate::game::Game::bare(&mut w),
                &mut log
            ));
            let delivered = w.take_raised_now();
            let closed = delivered
                .iter()
                .find(|(_, e)| e.kind == crate::scripting::event_types::world_map::CLOSED)
                .expect("EVENT_TYPE_WORLD_MAP_CLOSED raised");
            assert_eq!(closed.1.data.ints(), [expected], "{msg}");
        }
    }
}
