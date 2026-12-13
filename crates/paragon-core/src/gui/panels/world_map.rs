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
        name: text(p.name()),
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
/// without the movie, the leg and the journey's state its pre-transition was sent in.
#[derive(Clone, Copy, Debug, Default)]
pub struct TravelPoll {
    area: u32,
    leg: Leg,
    sent_in: Option<TravelState>,
}

/// The area load's events, `AREALOAD_PRELOADEXIT` 38 to `AREALOADSAVE_POSTLOADEXIT` 43: one queued is a load under way.
const AREA_LOAD_EVENTS: std::ops::RangeInclusive<i32> = 38..=43;

/// Clear any hover tooltip currently displayed by `tooltips.gfx` when world-map travel begins: `WorldMap.as` sets
/// `Behaviour.DisplayTooltip.Enabled = false` in `AnimatePathStart` without calling `HideTooltip()`, so a hovered pin
/// tooltip would otherwise remain stuck if the cursor stays on the pin or while `tooltips` is frozen during loading.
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
        // The movie's `FinishScene` sends 1 where a pin's travel closed the scene, else 0, a cancel.
        "WorldMap.WorldMapClosed" => world_map_closed(game, i32::from(args.trim() == "1")),
        // The movie has begun to animate the route: the leg's transition, the load waiting on the movie.
        "WorldMap.WorldMapPreTransition" => {
            clear_active_tooltips(t);
            world_map_pre_transition(game);
            game.world.set_world_map_movie_travelling(true);
            t.map_leg = Leg::Sent;
            t.map_motion = None;
            t.map_notified = false;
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
    if t.map_movie {
        poll_movie(t, game.world, &mut poll.area, log);
    } else {
        run_leg_without_movie(t, game, poll);
    }
}

/// The leg with the movie. A load is under way while the mode is the loading one or its events are still queued (a
/// cutscene its scripts start can take the mode from it, and a transition can be made and loaded within a frame: the
/// party's area has changed). When the load is over, the loading mode's leave takes the map down
/// (`GameModeLoading::Leave` 0x006C5A00 closes the scene it kept, 0x006C5A3E). While the leg is under way the movie's
/// answer to `GetTravelling` holds the load (`GUIWorldMap::PollTravelDone` 0x0072EDC0); travelling and no longer
/// animating, it is told the area is loaded, once a leg (the exe tells it at every poll; here the call reaches the
/// movie a frame later, and a second one made before the first has run would stop the movie short).
fn poll_movie(t: &mut Tree, world: &mut World, area: &mut u32, log: &mut Vec<String>) {
    let here = world.place(world.hero()).map_or(0, |h| h.area);
    let moved = std::mem::replace(area, here) != here;
    let loading = world.game_mode_controller().mode() == GameMode::Loading
        || AREA_LOAD_EVENTS.clone().any(|kind| world.has_queued(kind));
    // A load the scripts begin with the map up and no journey (back from the camp to where the party left) is not the
    // load's screen: the GUI mode's leave pops the map as the mode changes.
    if t.map_leg == Leg::Sent && (loading || moved) {
        t.map_leg = Leg::Loading;
        log.push("world map: the leg's area loads".to_owned());
    }
    if t.map_leg == Leg::Loading && !loading {
        t.map_leg = Leg::None;
        log.push("world map: the leg's load is over: the screen closes".to_owned());
        if matches!(t.top(), Screen::WorldMap | Screen::FadeMap) {
            t.full_screens.pop();
        }
    }
    if t.map_leg == Leg::None {
        return;
    }
    let Some((travelling, animating)) = t.map_motion else {
        return;
    };
    if world.world_map().movie_travelling() != travelling {
        log.push(format!(
            "world map: the movie travelling {travelling}, animating {animating}"
        ));
    }
    world.set_world_map_movie_travelling(travelling);
    if travelling && !animating && !t.map_notified && world.world_map_load_waits() {
        t.map_notified = true;
        log.push("world map: the route is drawn and the load waits: AreaLoadedNotify".to_owned());
        t.invokes.push(Invoke::new("worldmap", "WorldMap", "AreaLoadedNotify"));
    }
}

/// The leg without the movie: the pre-transition sent once for each state of the journey while the map is asked up (a
/// refused encounter's transition, completing it at once, sends the next), the screen taken down, and the close told
/// when the leg's load is over.
fn run_leg_without_movie(t: &mut Tree, game: &mut Game<'_>, poll: &mut TravelPoll) {
    let loading = game.world.game_mode_controller().mode() == GameMode::Loading;
    match poll.leg {
        Leg::Sent if loading => poll.leg = Leg::Loading,
        Leg::Loading if !loading => {
            poll.leg = Leg::None;
            world_map_closed(game, 1);
        }
        _ => {}
    }
    let state = game.world.world_map().travel_state();
    if state == TravelState::Idle {
        poll.sent_in = None;
        return;
    }
    if poll.sent_in == Some(state) || !game.world.world_map().screen_asked() {
        return;
    }
    poll.sent_in = Some(state);
    world_map_pre_transition(game);
    poll.leg = Leg::Sent;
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

/// The movie's writes of one field of a map's pins, each taken out of the tree: `<map>.Locations.<n>.<field>` is the
/// map's n-th pin's, and `apply` is given the pin and the text, answering whether it took it. True where a pin took
/// one.
pub(crate) fn take_pin_writes(
    tree: &mut Tree,
    pins: &[u32],
    map: &str,
    field: &str,
    mut apply: impl FnMut(u32, &str) -> bool,
) -> bool {
    take_indexed_pin_writes(tree, pins.len(), map, field, |n, v| apply(pins[n], v))
}

fn take_indexed_pin_writes(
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
            // A `MapObject*` attribute (WorldMap+0x78, 0x00702175). Unset it reads 0, which disables the movie's toggle
            // button (`ToggleMapButton_mc_init`); set it is a node with no number of its own (as Eluvian reads it in
            // Denerim), null to the movie. `inferred`: the pointer attribute's text (slot 11 of vftable 0x00B15494, the
            // pointer as an integer, "0" unset) is not what the movie was seen to read once set.
            ["SecondaryMap"] => w.other.is_none().then(|| "0".into()),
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

    /// How many members a list below `WorldMap` holds, none for another path.
    pub(crate) fn world_map_count(&self, path: &str) -> Option<usize> {
        let w = &self.worldmap;
        match path {
            "WorldMap.PrimaryMap.Locations" => Some(w.pins.len()),
            "WorldMap.PrimaryMap.TravelPathBeforeRandomEncounter" => Some(w.before.len()),
            "WorldMap.PrimaryMap.TravelPathAfterRandomEncounter" => Some(w.after.len()),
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
}
