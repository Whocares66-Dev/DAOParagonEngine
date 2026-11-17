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
use bevy::prelude::*;
use paragon_core::gui::tree::{PinView, Screen};

use paragon_core::gui::panels::fademap::FadeMapView;
use paragon_core::gui::panels::fademap::map_for_fading;

/// OpenFadeMap's screen, opened once nothing else is up and no conversation or cutscene runs; the map's pins read from the
/// world while it is up.
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    talks: Res<crate::conversation::dialogue::talks::Talks>,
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
    // The Fade map's player pin's area (`PlayerLocation.AreaTag`, `WorldMap::player_area`), not the party's area.
    let player_area = map_for_fading(wm).map(|m| wm.player_area(m)).unwrap_or_default(); // 0x00701B3B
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
