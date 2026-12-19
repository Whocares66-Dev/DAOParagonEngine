use super::{DestinationView, MapObject, NoteView};
use crate::gui::panels::fog::Grid;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::objects::waypoint::{MapNote, Waypoint};
use crate::world::state::activity::Activity;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType, TlkString};
use crate::world::state::object_table::Objects;
use crate::world::state::standing::Standing;
use bevy_ecs::world::EntityRef;
use std::collections::HashMap;

/// `CCWayPoint::UpdateMapNoteList` (0x007C4370): whether a waypoint stands in the map note list
/// (`MapNoteList::GetMapNotes` 0x007C4300). The waypoint is put in it (once: `Core::VectorIndexOf` 0x0063C4B0, pushed
/// only on -1) when it has a map note (+0x440), the note is enabled (+0x444), its area (+0x254) is not -1 and is the
/// controlled creature's (`CClientExoApp::GetControlledCreatureAreaId` 0x005D5CD0, -1 with none controlled); else it is
/// taken out (`Core::VectorRemoveValue` 0x004E9640). Its callers (`Load` 0x007C4520, `RequestAILevelUpdate` 0x007C4910,
/// `ForScript_SetMapPinState` 0x007C4930) run it each time one of these changes, so the list is this rule over the
/// waypoints, read where it is shown. The call through the list's slot +0x24 after is `Stub::ReturnZero` (0x004137B0).
pub fn update_map_note_list(world: &World, waypoint: u32) -> bool {
    let area = crate::game::party::player::controlled_area(world);
    world
        .entity_of(waypoint)
        .and_then(|id| world.ecs().get_entity(id).ok())
        .and_then(|entity| map_note_in_area(entity, area))
        .is_some()
}

fn map_note_in_area(entity: EntityRef<'_>, area: u32) -> Option<(&MapNote, &Place)> {
    let note = &entity.get::<Waypoint>()?.map_note;
    let place = entity.get::<Place>()?;
    (note.has && note.enabled && place.area != OBJECT_INVALID && place.area == area).then_some((note, place))
}

/// A map note's text as its pin shows it: the waypoint's `MapNote` attribute (+0x44C, the member
/// `CCWayPoint::CCWayPoint` 0x007C3A30 names), a `LocString` read by [`TlkString::get_text`]. The note's own text
/// where it has one (a save's literal, set resolved by `LocString::SetText` 0x004D1BB0 through
/// `TlkString::ReadFromStruct` 0x0062ED60 or `CCWayPoint::SetMapNoteText` 0x007C3950, so its strref is never looked
/// up), else the talk table's text of its strref, `text`; empty with neither.
fn note_text(note: &MapNote, text: &dyn Fn(u32) -> String) -> String {
    TlkString {
        strref: note.text,
        text: (!note.text_string.is_empty()).then(|| note.text_string.clone()),
    }
    .get_text(|id| Some(text(id)))
}

/// The tooltip and active mark of a plot destination's pins (`Journal::RebuildPlotDestinations` 0x006F20E0): `root`
/// gives a GUID's root plot (`PlotManager::GetRootPlotResRef` 0x0075F160 and `GetRootPlotName` 0x0075EE60: its name
/// string and resref, u32::MAX and "" where it has none). Index 0 sets the tooltip to its root's name text whether or
/// not a plot is found (0x006F22B6); then the first GUID whose root resref equals the active plot's name, exactly
/// (`std::operator==`, 0x006F2332; an empty name matches a GUID with no root, as the exe's strings do) takes the
/// tooltip and the active mark, and the walk stops there (0x006F2339).
pub fn destination_tip(
    guids: &[String],
    active_plot: &str,
    root: &dyn Fn(&str) -> (u32, String),
    text: &dyn Fn(u32) -> String,
) -> (String, bool) {
    let mut tooltip = String::new();
    for (i, guid) in guids.iter().enumerate() {
        // 0x006F22A7: the CALL to `GetRootPlotResRef`, the root plot's resref, not the GUID's own plot's.
        let (name, resref) = root(guid);
        if i == 0 {
            tooltip = text(name);
        }
        if resref == active_plot {
            return (text(name), true);
        }
    }
    (tooltip, false)
}

/// The area `Journal::RebuildPlotDestinations` (0x006F20E0) and `RebuildPlotGivers` (0x006F1FE0) compare the objects'
/// areas with: the player's controlled creature's (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320, -1 with none
/// controlled, so an object whose area is -1 passes, 0x006F2038), and none at all, the lists left empty, where there is
/// no player (`CClientExoApp` +0xD0 null, 0x006F219E; the same word `GetParty` 0x005D57C0 reads the party from, whose
/// +0x210 is the `PlotManager`, null at 0x006F21A6 only without a party: the player has its party from the start, so
/// the player is the whole gate here).
pub fn plot_pin_area(world: &crate::world::World) -> Option<u32> {
    // The hero is the player's creature: no such creature is no player.
    world.get(world.hero()).filter(|h| h.kind == ObjectType::Creature)?;
    Some(crate::game::party::player::controlled_area(world))
}

/// `Journal::RebuildPlotDestinations` (0x006F20E0): the plot destination pins, each an object id with its tag's tooltip
/// and active mark. Nothing with the PlotAssist option off (`g_ClientOptions + 0xA8`, 0x006F2153) or without a player
/// ([`plot_pin_area`], 0x006F219E). Else the journal's destination map in its key order, each tag's tooltip and mark by
/// [`destination_tip`] against the active plot's name (`GetActivePlotName` 0x006EB4C0, the journal's marked quest),
/// then every object with the tag in the tag index's order (`ForScript_GetObjectByTag` from 0 until -1, 0x006F23F5)
/// that is in the controlled creature's area (+0x254, 0x006F2453) and active (+0x70 slot 0x6C, 0x006F2449), of whatever
/// kind.
///
/// Not here: the mark the exe sets on every object of a tag before those two tests (slot 0x184 with 1, 0x006F243E,
/// `CCObject::SetPlotDestination` 0x0069F1E0, the byte +0x259), since an object is a destination here by its tag being
/// in the map (the journal's destinations, world/plots/journal.rs); and the old list's emptying (0x006F213B) and the
/// list's change notice (0x006F254F), since the pins are a new list at each call.
pub fn rebuild_plot_destinations(
    w: &World,
    plot_assist: bool,
    text: &dyn Fn(u32) -> String,
) -> Vec<(u32, String, bool)> {
    let Some(area) = plot_pin_area(w).filter(|_| plot_assist) else {
        return Vec::new();
    };
    let mut pins = Vec::new();
    for (tag, guids) in &w.plots().journal.destinations {
        let root = |guid: &str| w.plots().manager.root_plot(guid);
        let (tooltip, active) = destination_tip(guids, &w.plots().journal.active_quest, &root, text);
        for id in w.tagged_iter(tag) {
            if w.place(id).is_some_and(|place| place.area == area) && w.activity(id).is_some_and(Activity::is_active) {
                pins.push((id, tooltip.clone(), active));
            }
        }
    }
    pins
}

/// The plot givers, the plot destinations and the map notes of the player's area (`area`, none with no player creature
/// placed), as the engine's lists hold them.
///
/// - Plot givers (`Journal::RebuildPlotGivers` 0x006F1FE0): the creatures and placeables `SetPlotGiver` flagged
///   (+0x25A), in the plot lists' area ([`plot_pin_area`]) and in the world (active, 0x00699FA0), only with the
///   PlotAssist option on.
/// - Plot destinations ([`rebuild_plot_destinations`]).
/// - Map notes (`CCWayPoint::UpdateMapNoteList` 0x007C4370, [`update_map_note_list`]): the waypoints with HasMapNote
///   and MapNoteEnabled in the controlled creature's area; the pin's picture is `icon` of the note's type (the Icon of
///   its waypointtypes row), its text `text` of the note's string.
///
/// `MapNoteVisible` is the object's flag (+0x25C), false as the object is made, so an object pinned by more than one
/// list shows alike on each, on the minimap as on the full map. Only the full map's show writes it (`GUIMap::OnShow`
/// 0x0072F410): `shown` is the area's grid in the frame the full map comes up, when each pin's flag is worked out over
/// the three lists (`UpdateMapNoteVisibility` 0x007C9E30, [`Grid::update_map_note_visibility`]: within
/// 34.2 m of an explored cell, every plot destination with the PlotAssist option above 1) and answered with the pins,
/// for the host to keep; with no grid, as with no show, the flags stay as they are. `name` names a pinned object.
///
/// Left: the lists' own order. The exe keeps the plot givers in the order `Journal::AddPlotGiver` (0x006F4640) took
/// their ids (`plotGiverIds`, which `RebuildPlotGivers` walks) and the map notes in the order `UpdateMapNoteList`
/// (0x007C4370) pushed each waypoint; here both are drawn from the objects' flags, by id, so only the pins' indexes in
/// their lists can differ. Keeping the exe's order needs the journal to hold the ids as `SetPlotGiver` gives them and
/// the note list to be kept at each of its three callers.
pub fn pins(
    w: &World,
    area: Option<u32>,
    (plot_assist, plot_assist_level): (bool, i32),
    shown: Option<&Grid>,
    name: &mut dyn FnMut(&Object) -> String,
    icon: &dyn Fn(i32) -> String,
    text: &dyn Fn(u32) -> String,
) -> (
    (Vec<MapObject>, Vec<DestinationView>, Vec<NoteView>),
    Option<HashMap<u32, bool>>,
) {
    if area.is_none() {
        return ((Vec::new(), Vec::new(), Vec::new()), None);
    }
    let (mut givers, mut destinations, mut waypoints) = (Vec::new(), Vec::new(), Vec::new());
    let plot_area = plot_pin_area(w).filter(|_| plot_assist);
    let controlled_area = crate::game::party::player::controlled_area(w);
    let mut object = |o: &Object, place: &Place| MapObject {
        name: name(o),
        x: place.position.x,
        y: place.position.y,
        visible: true,
    };
    // Walk both lists in id order. Defer note icons and text until after the plot callbacks.
    let ecs = w.ecs();
    for (id, entity) in ecs.resource::<Objects>().iter() {
        let Ok(entity) = ecs.get_entity(entity) else {
            continue;
        };
        if let Some(area) = plot_area
            && entity.get::<Standing>().is_some_and(|s| s.map_marker.plot_giver)
            && let Some(o) = entity.get::<Object>()
            && matches!(o.kind, ObjectType::Creature | ObjectType::Placeable)
            && let Some(place) = entity.get::<Place>()
            && place.area == area
            && entity.get::<Activity>().is_some_and(Activity::is_active)
        {
            givers.push((id, object(o, place)));
        }
        if let Some((note, place)) = map_note_in_area(entity, controlled_area) {
            waypoints.push((id, note, place));
        }
    }
    for (id, tooltip, active) in rebuild_plot_destinations(w, plot_assist, text) {
        if let (Some(o), Some(place)) = (w.get(id), w.place(id)) {
            destinations.push((
                id,
                DestinationView {
                    object: object(o, place),
                    tooltip,
                    active,
                },
            ));
        }
    }
    let mut notes = Vec::with_capacity(waypoints.len());
    for (id, note, place) in waypoints {
        let icon = icon(note.kind);
        let text = note_text(note, text);
        notes.push((
            id,
            NoteView {
                at: MapObject {
                    name: format!("{text}|{icon}"),
                    x: place.position.x,
                    y: place.position.y,
                    visible: true,
                },
                text,
                icon,
            },
        ));
    }
    // One flag per object, whatever list it is pinned by: the show's answer, else the object's as kept.
    let fresh = shown.map(|g| {
        g.update_map_note_visibility(
            w,
            &notes.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            &givers.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            &destinations.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            plot_assist_level,
        )
    });
    let shown = |id: u32| {
        fresh
            .as_ref()
            .and_then(|f| f.get(&id).copied())
            .unwrap_or_else(|| w.standing(id).is_some_and(|s| s.map_marker.map_note_visible))
    };
    let lists = (
        givers
            .into_iter()
            .map(|(id, o)| MapObject {
                visible: shown(id),
                ..o
            })
            .collect(),
        destinations
            .into_iter()
            .map(|(id, mut d)| {
                d.object.visible = shown(id);
                d
            })
            .collect(),
        notes
            .into_iter()
            .map(|(id, mut n)| {
                n.at.visible = shown(id);
                n
            })
            .collect(),
    );
    (lists, fresh)
}

#[cfg(test)]
#[path = "pins_tests.rs"]
mod tests;
