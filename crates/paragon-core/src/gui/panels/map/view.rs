use super::{AreaMap, Built};
use crate::gui::panels::{openers, world_map};
use crate::gui::tree::Tree;
use crate::scripting::commands::Functions;
use std::collections::HashMap;

/// Summary of a creature on the minimap or area map, for `Objects.<id>.*` lookups (`minimap.gfx`, `map.gfx`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapCreatureInfo {
    pub in_party: bool,
    pub name: String,
    pub race_name: String,
    pub level: i32,
    pub rank: i32,
}

/// What `GameModeExplore.PendingTargetID.*` exposes to `tooltips.gfx`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingTargetKind {
    Creature,
    Placeable {
        name: String,
        primary_action: String,
        secondary_action: String,
    },
}

/// The current pending target object for `GameModeExplore.PendingTargetID.*`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTarget {
    pub id: u32,
    pub kind: PendingTargetKind,
}

/// What the map movies read of the area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapView {
    pub map: AreaMap,
    pub north: i32,
    /// The hero's place, which the camera is where the map is large.
    pub pivot: (f32, f32),
    /// The last batches built for the minimap and the full map ([`super::update_shared_map_creatures`]), each sent to its
    /// movie once.
    pub minimap_batch: Built,
    pub map_batch: Built,
    /// Creature tooltip data for every creature id shown on the minimap or area map (`Objects.<id>.*`).
    pub creatures: HashMap<u32, MapCreatureInfo>,
    /// Current hovered/selected target for `GameModeExplore.PendingTargetID.*` (`tooltips.gfx`).
    pub pending_target: Option<PendingTarget>,
    /// The plot givers, the plot destinations and the map notes of the player's area (`Journal.PlotGivers`,
    /// `Journal.PlotDestinations`, `MapNoteList.MapNotes`), as the engine rebuilds them (exe 0x006F1FE0, 0x006F20E0,
    /// 0x007C4370).
    pub givers: Vec<MapObject>,
    pub destinations: Vec<DestinationView>,
    pub notes: Vec<NoteView>,
    /// The mask the movie loads is the picture through the explored ground, to be shown as it is (gui.rs sets the clips
    /// so).
    pub fogged: bool,
}

/// An object the map marks: what the movie reads of it (`Name`, `WorldPositionX`, `WorldPositionY`, `MapNoteVisible`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapObject {
    pub name: String,
    pub x: f32,
    pub y: f32,
    /// `MapNoteVisible`: the object's flag (`MapMarker::map_note_visible`), which the full map's show sets from the
    /// explored cells (fog.rs) and both map movies read.
    pub visible: bool,
}

impl MapObject {
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Name"] => Some(self.name.clone()),
            ["WorldPositionX"] => Some(self.x.to_string()),
            ["WorldPositionY"] => Some(self.y.to_string()),
            ["MapNoteVisible"] => Some(openers::flag(self.visible)),
            _ => None,
        }
    }
}

/// A plot destination: its object, its plot's name and whether the journal's active plot names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DestinationView {
    pub object: MapObject,
    pub tooltip: String,
    pub active: bool,
}

/// A waypoint's map note: its text and its pin's picture (a library symbol of the movie), and its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteView {
    pub text: String,
    pub icon: String,
    pub at: MapObject,
}

/// The area map and the minimap as their movies read them: the area's root `Area` (its minimap picture and bounds,
/// `CCArea`), the map notes (`MapNoteList`), the plot givers and destinations the journal lists (`Journal.PlotGivers`,
/// `Journal.PlotDestinations`), the camera's pivot (`GameModeExplore`), the player's zoom and legend (`Player`,
/// `CCPlayer` +0x64, +0x74) and the minimap's distance (`GUIMain`). A pin list's own text is empty; it tells its
/// observers when its members' names or visibility change, which the movie rebuilds its pins on (lists.rs), the
/// positions followed by their own observers.
impl Tree {
    /// A path below one of the maps' roots, none for another root.
    pub(crate) fn map_path(&self, root: &str, rest: &[&str]) -> Option<Option<String>> {
        use openers::{flag, index};
        let v = &self.mapview;
        Some(match (root, rest) {
            ("Area", ["Name"]) => Some(self.area.clone()),
            ("Area", ["Minimap"]) => Some(v.map.texture.clone()),
            ("Area", ["MinimapLeft"]) => Some(v.map.left.to_string()),
            ("Area", ["MinimapRight"]) => Some(v.map.right.to_string()),
            ("Area", ["MinimapTop"]) => Some(v.map.top.to_string()),
            ("Area", ["MinimapBottom"]) => Some(v.map.bottom.to_string()),
            ("Area", ["MinimapWidth"]) => Some(v.map.width.to_string()),
            ("Area", ["MinimapHeight"]) => Some(v.map.height.to_string()),
            ("Area", ["North"]) => Some(v.north.to_string()),
            ("Area", ["ResRef"]) => Some(v.map.resref.clone()),
            ("Area", _) => None,
            // `GUIMain::GUIMain` 0x00733320: the scene's one attribute, MinimapDistance, a float whose default is 36.0
            // (0x00B1A72C).
            ("GUIMain", ["MinimapDistance"]) => Some("36".into()),
            ("Player", ["MapZoom"]) => Some(self.map_zoom.to_string()),
            ("Player", ["LegendVisible"]) => Some(flag(self.legend_visible)),
            ("Player", _) => None,
            ("GameModeExplore", ["CameraPivotPositionX"]) => Some(v.pivot.0.to_string()),
            ("GameModeExplore", ["CameraPivotPositionY"]) => Some(v.pivot.1.to_string()),
            ("GameModeExplore", ["PendingTargetID"]) => Some(
                v.pending_target
                    .as_ref()
                    .map_or(crate::scripting::value::OBJECT_INVALID, |t| t.id)
                    .to_string(),
            ),
            ("GameModeExplore", ["PendingTargetID", "IsCreature"]) => v
                .pending_target
                .as_ref()
                .filter(|t| matches!(t.kind, PendingTargetKind::Creature))
                .map(|_| "1".into()),
            ("GameModeExplore", ["PendingTargetID", "IsPlaceable"]) => v
                .pending_target
                .as_ref()
                .filter(|t| matches!(t.kind, PendingTargetKind::Placeable { .. }))
                .map(|_| "1".into()),
            (
                "GameModeExplore",
                [
                    "PendingTargetID",
                    field @ ("PlaceableName" | "PrimaryAction" | "SecondaryAction"),
                ],
            ) => {
                let PendingTargetKind::Placeable {
                    name,
                    primary_action,
                    secondary_action,
                } = &v.pending_target.as_ref()?.kind
                else {
                    return Some(None);
                };
                Some(match *field {
                    "PlaceableName" => name.clone(),
                    "PrimaryAction" => primary_action.clone(),
                    "SecondaryAction" => secondary_action.clone(),
                    _ => unreachable!(),
                })
            }
            ("GameModeExplore", _) => None,
            ("MapNoteList", ["MapNotes", n, tail @ ..]) => {
                let note = v.notes.get(index(n)?)?;
                match tail {
                    ["MapNote"] => Some(note.text.clone()),
                    ["Icon"] => Some(note.icon.clone()),
                    _ => note.at.field(tail),
                }
            }
            ("MapNoteList", _) => Some(String::new()),
            ("Journal", ["PlotGivers" | "PlotDestinations"]) => Some(String::new()),
            ("Journal", ["PlotGivers", n, tail @ ..]) => v.givers.get(index(n)?)?.field(tail),
            ("Journal", ["PlotDestinations", n, tail @ ..]) => {
                let d = v.destinations.get(index(n)?)?;
                match tail {
                    ["Object", rest @ ..] => d.object.field(rest),
                    ["Tooltip"] => Some(d.tooltip.clone()),
                    ["ActiveQuest"] => Some(flag(d.active)),
                    _ => None,
                }
            }
            _ => return None,
        })
    }

    /// How many pins a map list holds, none for another path.
    pub(crate) fn map_count(&self, path: &str) -> Option<usize> {
        let v = &self.mapview;
        match path {
            "Journal.PlotGivers" => Some(v.givers.len()),
            "Journal.PlotDestinations" => Some(v.destinations.len()),
            "MapNoteList.MapNotes" => Some(v.notes.len()),
            _ => None,
        }
    }
}

/// The map screen's movie and the object its label call is made on (scene 0xF's movie; the wide string
/// "Map.ShowAllLabels" the handler builds).
const MAP_MOVIE: &str = "map";
const MAP_OBJECT: &str = "Map";
const SHOW_ALL_LABELS: &str = "ShowAllLabels";

/// `GameModeGUI::HandleMessage_ShowAllGuiLabelsMessage` (0x007182E0): the call the GUI mode makes on the map screen
/// (`InvokeOnScene(0xF, "Map.ShowAllLabels", text)`) when the highlight key is pressed (`ShowAllGuiLabelsMessage 1`)
/// and let go (`0`): every label of the map shown while the key is held. The argument is the message's int as text. The
/// call reaches the map's movie only while it is loaded, as every call does.
pub fn show_all_labels(show: bool) -> crate::gui::views::Invoke {
    crate::gui::views::Invoke {
        argument: Some(i32::from(show).to_string()),
        ..crate::gui::views::Invoke::new(MAP_MOVIE, MAP_OBJECT, SHOW_ALL_LABELS)
    }
}

/// The map movies' messages: the world map's ([`world_map::message_with`]) and the minimap's scale. True where
/// it was one; what the host's log is told goes to `log`.
pub fn message_with(message: &str, t: &mut Tree, f: &mut Functions<'_>, log: &mut Vec<String>) -> bool {
    if world_map::message_with(message, t, f, log) {
        return true;
    }
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        // `CCArea::HandleMessage_OnMinimapScaleChangedMessage` (0x0067A370): the float is kept at the area's +0x574.
        "Area.OnMinimapScaleChanged" => {
            if let Some(scale) = args.split_whitespace().next().and_then(|a| a.parse::<f32>().ok()) {
                t.minimap_scale = scale;
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
