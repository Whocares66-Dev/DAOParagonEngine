//! The Fade map's data (#222): the world map's `FadeMap` (the map of `fade_map.map`) and what `WorldMap.FadeMap.*` answers in
//! the data tree. The scene's reading is at the head of the app's ui/fademap.rs, which opens it.

use crate::gui::tree::{PinView, Tree};

/// The map the engine's `WorldMap.FadeMap` is (its file `fade_map.map`).
const FADE_MAP: &str = "fade_map.map";

/// The world map's `FadeMap` (+0x88): the map whose resource is `fade_map.map` (0x00701B5D's `==`).
pub fn map_for_fading(wm: &crate::gui::worldmap::WorldMap) -> Option<&crate::gui::worldmap::Map> {
    wm.maps.values().find(|m| m.name == FADE_MAP)
}

/// The Fade map as the movie reads it (`WorldMap.FadeMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FadeMapView {
    pub pins: Vec<PinView>,
    /// Each pin's `LastState` (+0x98), by the pins' order.
    pub last_states: Vec<i32>,
    /// The Fade map's player pin's area (`PlayerLocation.AreaTag`, [`crate::gui::worldmap::WorldMap::player_area`]).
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tree::Screen;

    /// `WorldMap::LoadMapResources` (0x00701990 at 0x00701B5D): `FadeMap` is the map whose resource name is `fade_map.map`, whatever
    /// its tag.
    #[test]
    fn the_fade_map_is_the_map_of_that_resource() {
        let mut wm = crate::gui::worldmap::WorldMap::default();
        let map = |name: &str, tag: &str| crate::gui::worldmap::Map {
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
