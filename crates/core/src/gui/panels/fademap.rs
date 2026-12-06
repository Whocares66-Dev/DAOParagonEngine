//! The Fade map's data (#222): the world map's `FadeMap` (the map of `fade_map.map`) and what `WorldMap.FadeMap.*` answers in
//! the data tree. The scene's reading is at the head of the app's ui/fademap.rs, which opens it.

use crate::gui::panels::world_map::pin_view;
use crate::gui::tree::{PinView, Tree};
use crate::world::worldmap::{PinStatus, WorldMap};

/// The Fade map as the movie reads it (`WorldMap.FadeMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FadeMapView {
    pub pins: Vec<PinView>,
    /// Each pin's `LastState`, by the pins' order: the status before its last change, which the movie animates from.
    pub last_states: Vec<i32>,
    /// The Fade map's player pin's area (`PlayerLocation.AreaTag`).
    pub player_area: String,
}

impl FadeMapView {
    /// The world map's Fade map as the movie reads it, empty where there is none; `text` gives a string id's text.
    pub fn of(wm: &WorldMap, text: &dyn Fn(u32) -> String) -> Self {
        let Some((id, map)) = wm.fade_map() else {
            return Self::default();
        };
        Self {
            pins: wm.pins_of(id).map(|(_, p)| pin_view(p, text)).collect(),
            last_states: wm.pins_of(id).map(|(_, p)| p.last_state().0).collect(),
            player_area: wm.player_area(map).to_owned(),
        }
    }
}

/// The movie's writes of the pins' `LastState` kept on the pins: `FadeMap.StartScene` writes each pin's back with the status
/// it showed, so the map's next opening animates only what changed since. `WorldMap.FadeMap.Locations.<n>.LastState` is the
/// Fade map's n-th pin; each write is taken out of the tree, and one that is no number is dropped. True where a pin took one.
pub fn take_last_states(tree: &mut Tree, wm: &mut WorldMap) -> bool {
    let pins: Vec<u32> = wm.fade_map().map(|(_, m)| m.pins().to_vec()).unwrap_or_default();
    let mut taken = false;
    for (n, pin) in pins.into_iter().enumerate() {
        let path = format!("WorldMap.FadeMap.Locations.{n}.LastState");
        if let Some(v) = tree.written.remove(&path)
            && let Ok(v) = v.parse::<i32>()
        {
            wm.set_pin_last_state(pin, PinStatus(v));
            taken = true;
        }
    }
    taken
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
                // The pin's own attribute, the status before its last change (sync takes the movie's write back).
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
    use crate::gui::full_screen::Screen;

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
            fademap: Some(FadeMapView {
                pins: vec![pin("wml_fad_raw_fade", 2), pin("wml_fad_sloth", 3)],
                last_states: vec![0, 0],
                player_area: "cir300ar_fade".into(),
            }),
            ..Default::default()
        };
        tree.full_screens.show_and_push(Screen::FadeMap);
        assert_eq!(tree.count("WorldMap.FadeMap.Locations"), 2);
        assert_eq!(tree.get("WorldMap.FadeMap.Locations.1.State").as_deref(), Some("3"));
        // The pin's `LastState` as the view gives it, not its state.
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

    /// The movie's `LastState` of a pin is kept on the Fade map's pin of that index, the write taken out of the tree; a
    /// write that is no number is dropped and leaves its pin as it was.
    #[test]
    fn the_movies_last_states_are_kept_on_the_fade_maps_pins() {
        use crate::world::worldmap::maps::MapDef;
        use crate::world::worldmap::test_support::{map, pin};
        let mut w = crate::world::World::default();
        w.add_world_maps(vec![MapDef {
            name: "fade_map.map".into(),
            ..map("wm_fade", vec![pin("raw", "raw_ar"), pin("sloth", "sloth_ar")])
        }]);
        let last = |wm: &WorldMap| -> Vec<i32> {
            let (id, _) = wm.fade_map().expect("the Fade map");
            wm.pins_of(id).map(|(_, p)| p.last_state().0).collect()
        };
        let before = last(w.world_map());
        let mut tree = Tree::default();
        tree.written
            .insert("WorldMap.FadeMap.Locations.0.LastState".into(), "x".into());
        tree.written
            .insert("WorldMap.FadeMap.Locations.1.LastState".into(), "2".into());
        assert!(take_last_states(&mut tree, w.world_map_mut()));
        assert_eq!(last(w.world_map()), [before[0], 2]);
        assert!(tree.written.is_empty());
    }
}
