//! The Fade map's data (#222): the world map's `FadeMap` (the map of `fade_map.map`) and what `WorldMap.FadeMap.*`
//! answers in the data tree. The scene's reading is at the head of the app's ui/fademap.rs, which opens it.

use super::openers::{index, join_comma, with_parts};
use crate::gui::panels::world_map::{pin_field, pin_view};
use crate::gui::tree::{PinView, Tree};
use crate::world::worldmap::WorldMap;
use std::fmt::Write;

/// The Fade map as the movie reads it (`WorldMap.FadeMap.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
        let (pins, last_states) = wm
            .pins_of(id)
            .map(|(_, p)| (pin_view(p, text), p.last_state().0))
            .unzip();
        Self {
            pins,
            last_states,
            player_area: wm.player_area(map).to_owned(),
        }
    }
}

/// A path the screen answers: `Some(answer)`, `None` for one it does not know.
pub fn get(tree: &Tree, path: &str) -> Option<Option<String>> {
    let rest = path.strip_prefix("WorldMap.FadeMap.")?;
    let view = tree.fademap.as_ref()?;
    with_parts(rest, |parts| {
        Some(match parts {
            ["PlayerLocation", "AreaTag"] => Some(view.player_area.clone()),
            ["Locations"] => Some(join_comma(&view.pins, |out, p| write!(out, "{}{}", p.tag, p.state))),
            ["Locations", n, f] => {
                let n = index(n)?;
                let p = view.pins.get(n)?;
                match *f {
                    // The pin's own attribute, the status before its last change (`SetValue` updates it synchronously).
                    "LastState" => Some(view.last_states.get(n).copied().unwrap_or(0).to_string()),
                    _ => pin_field(p, f),
                }
            }
            _ => None,
        })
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
        // The movie's write updates `last_states` directly.
        assert!(tree.set_attribute("WorldMap.FadeMap.Locations.1.LastState", "2"));
        assert_eq!(tree.get("WorldMap.FadeMap.Locations.1.LastState").as_deref(), Some("2"));
    }

    /// The movie's `LastState` of a pin is kept on the Fade map's pin of that index synchronously; a write that is no
    /// number leaves its pin as it was, and out-of-range or leading-zero indices are rejected.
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
        assert!(tree.set_attribute_in_world(Some(&mut w), "WorldMap.FadeMap.Locations.0.LastState", "x"));
        assert!(tree.set_attribute_in_world(Some(&mut w), "WorldMap.FadeMap.Locations.1.LastState", "2"));
        assert_eq!(last(w.world_map()), [before[0], 2]);

        for (index, value, ok) in [
            ("1", "3", true),
            ("0", "2", true),
            ("01", "4", false),
            ("2", "5", false),
        ] {
            assert_eq!(
                tree.set_attribute_in_world(
                    Some(&mut w),
                    &format!("WorldMap.FadeMap.Locations.{index}.LastState"),
                    value,
                ),
                ok,
                "{index}"
            );
        }
        assert_eq!(FadeMapView::of(w.world_map(), &|_| String::new()).last_states, [2, 3]);
    }

    #[test]
    fn no_fade_map_rejects_last_state_writes() {
        let mut tree = Tree::default();
        let mut w = crate::world::World::default();
        assert!(!tree.set_attribute_in_world(Some(&mut w), "WorldMap.FadeMap.Locations.0.LastState", "3"));
    }
}
