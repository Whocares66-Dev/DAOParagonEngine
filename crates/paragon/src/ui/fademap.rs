//! The Fade map (#222): the game's fademap.gfx (the full-screen GUI `FadeMap`, scene 0x1F, layer 3, no book), the
//! Broken Circle's map of the Fade's islands, which a Fade pedestal's use opens (cir000ip_fade_pedistal, OpenFadeMap).
//!
//! What was taken from where:
//! - The command: OpenFadeMap (0x00665010) is, with a module, `ForScript_OpenFadeMap` (0x007000A0):
//!   `SetFullScreenGUIMessage("FadeMap")` (GUI mode 3, which pauses). No script command closes it; the script crate keeps the
//!   request (`fade_map_asked`).
//! - The data: the world map object's `FadeMap` (`WorldMap` +0x88, registered by name at 0x007021D6) is the map loaded from
//!   `fade_map.map`: the world map's load (0x00701990) makes a map object of each `.map` and sets +0x88 to the one whose
//!   file is that name (0x00701B3B). Its pins are the script world's (worldmap.rs), their states set by the scripts
//!   (cir_mapgui_h's `CIR_MapGUI_UpdateActivePins`); the Fade's scripts make it the primary map too
//!   (`CIR_MapGUI_ActivateFadeMap`), so a pin's travel is the world map's. The map is found by its resource's name, as
//!   the exe's wide-string `==` does at 0x00701B5D (its own tag, `fade_map`, is not what picks it).
//! - The movie (FFDec export of the install's fademap.gfx): `FadeMap.StartScene` counts `WorldMap.FadeMap.Locations` and
//!   primes each pin from `.Name`, `.State` and `.LastState`, then writes `.LastState` back with the state (so the next
//!   opening animates what changed: a pin completed since, one unlocked since); the player's marker is on the pin whose
//!   `.AreaTag` is `WorldMap.PrimaryMap.PlayerLocation.AreaTag` (the last clicked of several, `WorldMap.LastClickedPinIndex`,
//!   which the movie writes). A click on an active or completed pin sends `GameModeController.AreaTransition <the
//!   FadeMap's PlayerLocation.AreaTag> <index>`, the world map's travel (gui_map.rs). There is no close button.
//! - How the player leaves: by a pin's travel (the transition's loading mode takes the full-screen GUI down, as the world
//!   map's does), or by Escape, GameModeGUI's `Hide full screen` binding (DAOLib dev/GUI.md, "Who sends the messages").
//! - A pin's `LastState` is its own attribute (pin +0x98, registered at 0x007F7DBF, beside `State` at +0x88). The pin's
//!   constructor (0x007F7AE0) makes it 0; the movie's write and a save's field 0x4199 (0x007F7090) are its only writers, so
//!   a first opening shows each pin that is not 0 animating in, and the movie's write is kept on the pin.

use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::{PinView, Screen, Tree};
use bevy::prelude::*;

/// The map the engine's `WorldMap.FadeMap` is (its file `fade_map.map`).
const FADE_MAP: &str = "fade_map.map";

/// The world map's `FadeMap` (+0x88): the map whose resource is `fade_map.map` (0x00701B5D's `==`).
fn map_for_fading(wm: &paragon_core::WorldMap) -> Option<&paragon_core::Map> {
    wm.maps.values().find(|m| m.name == FADE_MAP)
}

/// The Fade map as the movie reads it (`WorldMap.FadeMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FadeMapView {
    pub pins: Vec<PinView>,
    /// Each pin's `LastState` (+0x98), by the pins' order.
    pub last_states: Vec<i32>,
    /// The area the party is in (`PlayerLocation.AreaTag`).
    pub player_area: String,
}

/// A path the screen answers: `Some(answer)`, `None` for one it does not know.
pub fn get(tree: &Tree, path: &str) -> Option<Option<String>> {
    let rest = path.strip_prefix("WorldMap.FadeMap.")?;
    let view = tree.fademap.as_ref()?;
    let parts: Vec<&str> = rest.split('.').collect();
    Some(match parts.as_slice() {
        ["PlayerLocation", "AreaTag"] => Some(view.player_area.clone()),
        ["Locations"] => Some(
            view.pins
                .iter()
                .map(|p| format!("{}{}", p.tag, p.state))
                .collect::<Vec<_>>()
                .join(","),
        ),
        ["Locations", n, f] => {
            let p = view.pins.get(n.parse::<usize>().ok()?)?;
            match *f {
                "Name" => Some(p.name.clone()),
                "State" => Some(p.state.to_string()),
                // The pin's own attribute, 0 from its constructor until the movie writes it (sync takes the write back).
                "LastState" => Some(
                    view.last_states
                        .get(n.parse::<usize>().ok()?)
                        .copied()
                        .unwrap_or(0)
                        .to_string(),
                ),
                "AreaTag" => Some(p.area.clone()),
                "Tag" => Some(p.tag.clone()),
                "X" => Some(p.x.to_string()),
                "Y" => Some(p.y.to_string()),
                _ => None,
            }
        }
        _ => None,
    })
}

/// How many pins the Fade map has (`WorldMap.FadeMap.Locations`).
pub fn count(tree: &Tree, path: &str) -> Option<usize> {
    (path == "WorldMap.FadeMap.Locations").then(|| tree.fademap.as_ref().map_or(0, |v| v.pins.len()))
}

/// OpenFadeMap's screen, opened once nothing else is up and no conversation or cutscene runs; the map's pins read from the
/// world while it is up.
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    talks: Res<crate::conversation::dialogue::Talks>,
) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 {
        return;
    }
    if world.0.interface.fade_map_asked
        && t.screen != Screen::FadeMap
        && !t.game_mode.is_dialog_or_cutscene()
        && !t.popup
    {
        world.0.interface.fade_map_asked = false;
        t.show_screen(Screen::FadeMap);
        world.0.interface.open_container = None;
        info!("gui: fade map opened");
    } else if t.screen == Screen::FadeMap {
        world.0.interface.fade_map_asked = false;
    }
    if t.screen != Screen::FadeMap {
        t.fademap = None;
        return;
    }
    // What the movie wrote: each pin's LastState, kept on the pin (+0x98).
    let ids: Vec<u32> = map_for_fading(&world.0.interface.world_map) // 0x00701B3B
        .map(|m| m.pins.clone())
        .unwrap_or_default();
    for (n, id) in ids.iter().enumerate() {
        if let Some(v) = t.written.remove(&format!("WorldMap.FadeMap.Locations.{n}.LastState"))
            && let (Ok(v), Some(p)) = (v.parse::<i32>(), world.0.interface.world_map.pins.get_mut(id))
        {
            p.last_state = v;
        }
    }
    let w = &world.0;
    let wm = &w.interface.world_map;
    let player_area = w
        .get(paragon_core::controlled(w))
        .and_then(|c| w.get(c.area))
        .map(|a| a.tag.to_ascii_lowercase())
        .unwrap_or_default();
    let pins = map_for_fading(wm) // 0x00701B3B
        .map(|m| {
            m.pins
                .iter()
                .filter_map(|id| wm.pins.get(id))
                .map(|p| PinView {
                    name: talks.string(p.name).unwrap_or_default(),
                    tooltip: talks.string(p.def.tooltip).unwrap_or_default(),
                    tag: p.def.tag.clone(),
                    area: p.def.area.clone(),
                    kind: p.def.icon,
                    state: p.status,
                    x: p.def.x,
                    y: p.def.y,
                })
                .collect()
        })
        .unwrap_or_default();
    let last_states = map_for_fading(wm) // 0x00701B3B
        .map(|m| {
            m.pins
                .iter()
                .filter_map(|id| wm.pins.get(id))
                .map(|p| p.last_state)
                .collect()
        })
        .unwrap_or_default();
    let view = FadeMapView {
        pins,
        last_states,
        player_area,
    };
    if t.fademap.as_ref() != Some(&view) {
        t.fademap = Some(view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `WorldMap::LoadMapResources` (0x00701990 at 0x00701B5D): `FadeMap` is the map whose resource name is `fade_map.map`, whatever
    /// its tag.
    #[test]
    fn the_fade_map_is_the_map_of_that_resource() {
        let mut wm = paragon_core::WorldMap::default();
        let map = |name: &str, tag: &str| paragon_core::Map {
            name: name.into(),
            tag: tag.into(),
            ..Default::default()
        };
        wm.maps.insert(1, map("wide_open_world.map", "fade_map"));
        assert!(map_for_fading(&wm).is_none());
        wm.maps.insert(u32::MAX, map("fade_map.map", "other"));
        assert_eq!(map_for_fading(&wm).map(|m| m.tag.as_str()), Some("other"));
    }

    #[test]
    fn the_pins_and_their_last_state() {
        let pin = |tag: &str, state| PinView {
            tag: tag.into(),
            name: tag.into(),
            area: format!("{tag}_ar"),
            state,
            ..Default::default()
        };
        let mut tree = Tree {
            screen: Screen::FadeMap,
            fademap: Some(FadeMapView {
                pins: vec![pin("wml_fad_raw_fade", 2), pin("wml_fad_sloth", 3)],
                last_states: vec![0, 0],
                player_area: "cir300ar_fade".into(),
            }),
            ..Default::default()
        };
        assert_eq!(tree.count("WorldMap.FadeMap.Locations"), 2);
        assert_eq!(tree.get("WorldMap.FadeMap.Locations.1.State").as_deref(), Some("3"));
        // The constructor's 0 (0x007F7AE0), not the pin's state.
        assert_eq!(tree.get("WorldMap.FadeMap.Locations.1.LastState").as_deref(), Some("0"));
        assert_eq!(
            tree.get("WorldMap.FadeMap.Locations.0.AreaTag").as_deref(),
            Some("wml_fad_raw_fade_ar")
        );
        assert_eq!(
            tree.get("WorldMap.FadeMap.PlayerLocation.AreaTag").as_deref(),
            Some("cir300ar_fade")
        );
        // The movie's write wins.
        tree.written
            .insert("WorldMap.FadeMap.Locations.1.LastState".into(), "2".into());
        assert_eq!(tree.get("WorldMap.FadeMap.Locations.1.LastState").as_deref(), Some("2"));
    }
}
