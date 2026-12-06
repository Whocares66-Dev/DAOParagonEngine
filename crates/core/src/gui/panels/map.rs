//! The area map as the movies read it (`MapView`), the minimap's rim (`ClampToMapRadius` 0x0060BDE0) and the creatures
//! the maps list (`CCParty::UpdateHostileIndicators` 0x00633E10). Moved from the app's ui/map.rs (#392).

use crate::gui::tree::Tree;
use crate::scripting::commands::Functions;
use crate::world::World;
use std::collections::HashMap;

/// The picture of an area's map and where it lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaMap {
    pub texture: String,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// The part of the picture the map fills.
    pub width: f32,
    pub height: f32,
    /// The size the area map is laid out in: the picture's width and height in pixels times `width` and `height`
    /// (`MapImage_mc._width * Area.MinimapWidth`).
    pub pixels: (f32, f32),
    /// `Area.ResRef` (+0x480, named by `CCArea::CCArea` 0x00688CB0): empty as the constructor leaves it, and the area's
    /// resref only where its level has no `_mmi.gff` (`CCArea::Load` 0x0068B1B0, the one store at 0x0068BA14).
    pub resref: String,
}

/// The `_mmi.gff` field of the part of the texture the map's picture fills (`CCArea::Load` 0x0068B1B0 reads it at
/// 0x0068B757, its default (1, 1, 1) from 0x0068B733).
pub const MMI_TEXTURE_COORDS: u32 = 0xC41;
/// The `_mmi.gff` field of the map's lower left corner, x then y (`CCArea::Load` reads it at 0x0068B6B0, its default
/// 0).
pub const MMI_LOWER_LEFT: u32 = 0xC42;
/// The `_mmi.gff` field of the map's upper right corner, x then y (`CCArea::Load` reads it at 0x0068B702, its default
/// 0).
pub const MMI_UPPER_RIGHT: u32 = 0xC43;

/// How many characters of the area's resref name the map's picture of a level without a `_mmi.gff` (`CCArea::Load`
/// 0x0068B1B0: the 6 pushed to `ECString::Left` at 0x0068BA42).
const MINIMAP_RESREF_CHARS: usize = 6;

/// The fields of a level's `<layout>_mmi.gff` as they were read: the floats of each, empty where the field is absent.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiniMapInfo<'a> {
    /// [`MMI_TEXTURE_COORDS`].
    pub texture_coords: &'a [f32],
    /// [`MMI_LOWER_LEFT`].
    pub lower_left: &'a [f32],
    /// [`MMI_UPPER_RIGHT`].
    pub upper_right: &'a [f32],
}

/// An area's map as `CCArea::Load` (0x0068B1B0, 0x0068B588 to 0x0068BAC2) sets it, `pixels` left for the caller to fill
/// from the picture.
///
/// `mmi` is the level's `<layout>_mmi.gff` (0x0068B616, its name made at 0x0068B629), none where it is not found. With
/// the file:
/// - The corners come from [`MMI_LOWER_LEFT`] and [`MMI_UPPER_RIGHT`], each defaulting to 0 where its field is absent.
///   The part of the picture filled comes from [`MMI_TEXTURE_COORDS`], defaulting to 1 (0x0068B788 to 0x0068B818).
/// - The texture is the layout lowered with `_mmap_ph` after it (0x0068B822 to 0x0068B861) where `has_texture` finds
///   `<texture>.dds` (`HasResource` 0x0068B8BA). Otherwise it is the lowered layout with `_mmap` after it (0x0068B8E5
///   to 0x0068B92C).
///
/// Without the file:
/// - The corners are the layout's own bounds, `layout_bounds` (left, bottom, right, top: the level's +0x64, its +0x50,
///   +0x54, +0x60, +0x64, 0x0068B94E to 0x0068B9DB), and the whole picture is filled (the 1s set at 0x0068B5EE).
/// - `Area.ResRef` (+0x480) is set to the area's resref (0x0068B9DD to 0x0068BA14); with the file it stays empty.
/// - The texture is `minimap_` and the first six characters of the area's resref (`Left(6)`, 0x0068BA2A to 0x0068BA91).
///
/// `resref` is the area's own (+0x80), read as a `CResRef` gives its text (`ResRef::ToCString` 0x00A29F40): lower case,
/// at most 32 characters ([`crate::world::pool::pool_key`]).
///
/// The map's attributes are, by the names `CCArea::CCArea` (0x00688CB0) gives them: +0x50C MinimapBottom, +0x51C
/// MinimapLeft, +0x52C MinimapTop, +0x53C MinimapRight, +0x54C MinimapWidth, +0x55C MinimapHeight, +0x4D0 Minimap.
///
/// None where there is no file and no bounds.
///
/// Left as it is:
/// - The 0s and 1s written first (0x0068B588 to 0x0068B614) are the defaults both paths replace or keep; no reader
///   comes between.
/// - The rest of the load is other Rust's: the save's record of the area and its objects (`ReadFromSave` 0x006882C0,
///   paragon's save/savegame.rs and world/level.rs), the rooms seen (0x0068B470 to 0x0068B52B, paragon's
///   world/rooms.rs), `ApplyAreaDataGrade` (0x0067AFD0, frame_effects/lists.rs) and the explored grid (0x0068BACF to
///   0x0068BDC0, [`super::fog::Grid::of_area`]).
/// - +0x234, the flag of an area being read from a save (0x0068B36D), has nothing to gate: scripts run here only after
///   the load (combat/aoe.rs, `region_event`).
/// - +0x22C, the grid's byte count (0x0068B404), the reserves (0x0068B3A7, 0x0068B3B3, 0x0068B54E) and the message
///   receiver (0x0068BE0F) are the exe's own storage and plumbing.
/// - The failures (no `.are`, 0x0068B2A8; no layout, 0x0068B303; a null `operator new`, 0x0068BAE7) are not reached in
///   shipped play: every area of a list is made from an `.are` the install has (world/transition.rs, `areas_to_build`).
pub fn area_load_minimap(
    layout: &str,
    resref: &str,
    mmi: Option<MiniMapInfo>,
    has_texture: impl Fn(&str) -> bool,
    layout_bounds: impl FnOnce() -> Option<(f32, f32, f32, f32)>,
) -> Option<AreaMap> {
    let pair = |v: &[f32], default: f32| {
        (
            v.first().copied().unwrap_or(default),
            v.get(1).copied().unwrap_or(default),
        )
    };
    let Some(mmi) = mmi else {
        let (left, bottom, right, top) = layout_bounds()?;
        let resref = crate::world::pool::pool_key(resref);
        let six: String = resref.chars().take(MINIMAP_RESREF_CHARS).collect();
        return Some(AreaMap {
            texture: format!("minimap_{six}"),
            resref,
            left,
            right,
            top,
            bottom,
            width: 1.0,
            height: 1.0,
            pixels: (0.0, 0.0),
        });
    };
    let (left, bottom) = pair(mmi.lower_left, 0.0);
    let (right, top) = pair(mmi.upper_right, 0.0);
    let (width, height) = pair(mmi.texture_coords, 1.0);
    let lowered = layout.to_ascii_lowercase();
    let placeholder = format!("{lowered}_mmap_ph");
    let texture = if has_texture(&format!("{placeholder}.dds")) {
        placeholder
    } else {
        format!("{lowered}_mmap")
    };
    Some(AreaMap {
        texture,
        left,
        right,
        top,
        bottom,
        width,
        height,
        pixels: (0.0, 0.0),
        resref: String::new(),
    })
}

/// A level's own bounds, which [`area_load_minimap`] takes where the level has no `_mmi.gff`: the union of its rooms'
/// boxes (the `.arl`'s rooms, each its lower and upper corner), left, bottom, right, top. A room whose corners lack an
/// x or a y is passed over; none where no room has both.
pub fn layout_bounds<'a>(rooms: impl IntoIterator<Item = (&'a [f32], &'a [f32])>) -> Option<(f32, f32, f32, f32)> {
    let (mut left, mut bottom, mut right, mut top) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (lo, hi) in rooms {
        if let ([a, b, ..], [c, d, ..]) = (lo, hi) {
            left = left.min(*a);
            bottom = bottom.min(*b);
            right = right.max(*c);
            top = top.max(*d);
        }
    }
    (left <= right).then_some((left, bottom, right, top))
}

/// `CCWayPoint::UpdateMapNoteList` (0x007C4370): whether a waypoint stands in the map note list
/// (`MapNoteList::GetMapNotes` 0x007C4300). The waypoint is put in it (once: `Core::VectorIndexOf` 0x0063C4B0, pushed
/// only on -1) when it has a map note (+0x440), the note is enabled (+0x444), its area (+0x254) is not -1 and is the
/// controlled creature's (`CClientExoApp::GetControlledCreatureAreaId` 0x005D5CD0, -1 with none controlled); else it is
/// taken out (`Core::VectorRemoveValue` 0x004E9640). Its callers (`Load` 0x007C4520, `RequestAILevelUpdate` 0x007C4910,
/// `ForScript_SetMapPinState` 0x007C4930) run it each time one of these changes, so the list is this rule over the
/// waypoints, read where it is shown. The call through the list's slot +0x24 after is `Stub::ReturnZero` (0x004137B0).
pub fn update_map_note_list(world: &World, waypoint: u32) -> bool {
    let (Some(w), Some(place)) = (world.waypoint(waypoint), world.place(waypoint)) else {
        return false;
    };
    w.map_note.has
        && w.map_note.enabled
        && place.area != crate::scripting::value::OBJECT_INVALID
        && place.area == crate::game::party::player::controlled_area(world)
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
    world
        .get(world.hero())
        .filter(|h| h.kind == crate::world::state::object::ObjectType::Creature)?;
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
        for id in w.tagged(tag) {
            if w.place(id).is_some_and(|place| place.area == area)
                && w.activity(id)
                    .is_some_and(crate::world::state::activity::Activity::is_active)
            {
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
/// the three lists (`UpdateMapNoteVisibility` 0x007C9E30, [`super::fog::Grid::update_map_note_visibility`]: within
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
    shown: Option<&super::fog::Grid>,
    name: &mut dyn FnMut(&crate::world::state::object::Object) -> String,
    icon: &dyn Fn(i32) -> String,
    text: &dyn Fn(u32) -> String,
) -> (
    (Vec<MapObject>, Vec<DestinationView>, Vec<NoteView>),
    Option<HashMap<u32, bool>>,
) {
    use crate::world::state::object::ObjectType;
    if area.is_none() {
        return ((Vec::new(), Vec::new(), Vec::new()), None);
    }
    let (mut givers, mut destinations, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    // The plot lists' own area and gate: the controlled creature's area (-1 with none), and none without a player.
    let plot_area = plot_pin_area(w);
    // The pins' objects, each list in its order; their flags are laid after, by `UpdateMapNoteVisibility` (0x007C9E30).
    let mut object = |id: u32| {
        let (o, place) = (w.get(id)?, w.place(id)?);
        Some((
            id,
            MapObject {
                name: name(o),
                x: place.position.x,
                y: place.position.y,
                visible: true,
            },
        ))
    };
    let mut ids = w.ids();
    ids.sort_unstable();
    if let Some(plot_area) = plot_area.filter(|_| plot_assist) {
        for &id in &ids {
            let (Some(o), Some(place)) = (w.get(id), w.place(id)) else {
                continue;
            };
            if matches!(o.kind, ObjectType::Creature | ObjectType::Placeable)
                && place.area == plot_area
                && w.activity(id)
                    .is_some_and(crate::world::state::activity::Activity::is_active)
                && w.standing(id).is_some_and(|s| s.map_marker.plot_giver)
            {
                givers.extend(object(id));
            }
        }
    }
    for (id, tooltip, active) in rebuild_plot_destinations(w, plot_assist, text) {
        if let Some((id, object)) = object(id) {
            destinations.push((
                id,
                DestinationView {
                    object,
                    tooltip,
                    active,
                },
            ));
        }
    }
    for &id in &ids {
        let Some(place) = w.place(id) else { continue };
        if !update_map_note_list(w, id) {
            continue;
        }
        let Some(note) = w.waypoint(id).map(|wp| &wp.map_note).filter(|n| n.has) else {
            continue;
        };
        let icon = icon(note.kind);
        let text = note.text.map_or_else(String::new, |t| text(t as u32));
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

/// The minimap's rim radius (the float 0x00B03724, passed for the Minimap scene by 0x00610D50; the full map passes 0).
const MINIMAP_RADIUS: f32 = 73.0;

impl AreaMap {
    /// `GUI::WorldToMapPosition` (0x0060CA10): a place in the controlled creature's area as the movies lay it out, in
    /// the map picture's pixels: x from the left edge over the width of the rectangle, y from the top edge down (the
    /// area's Top, +0x52C, is the one taken off, over Bottom - Top, +0x50C), each times the area's map size (+0x578,
    /// +0x57C). That size is `pixels`: `CCArea::SetCurrent` (0x006880E0) writes +0x578 and +0x57C as the area's two
    /// fractions (+0x54C, +0x55C: `width` and `height`) times the map texture's width and height (0x00688273,
    /// 0x00688282).
    ///
    /// The two differences and their quotient are worked unrounded (x87, 0x0060CAA9-0x0060CAAF) and the quotient
    /// rounded to a float (0x0060CAB1) before the float product with the size.
    pub fn world_to_map_position(&self, x: f32, y: f32) -> (f32, f32) {
        let fraction = |v: f32, from: f32, to: f32| {
            let from = f64::from(from);
            ((f64::from(v) - from) / (f64::from(to) - from)) as f32
        };
        (
            fraction(x, self.left, self.right) * self.pixels.0,
            fraction(y, self.top, self.bottom) * self.pixels.1,
        )
    }
}

/// `DragonAgeGUISystem::ClampToMapRadius` (0x0060BDE0), in the map's pixels as 0x00610D50 calls it: a place `p` against
/// the centre `c` (the camera's pivot). The distance is multiplied by the area's scale (+0x574, what the minimap told
/// it: `Area.OnMinimapScaleChanged`) and, if it is under the radius plus 5, the place is where it is, inside, and its
/// heading is 0 (the icon's own rotation: a creature's facing is not sent). Else it is put on the rim, `c + (p - c) *
/// radius / distance`, with the heading `atan2(dy, dx)` in degrees (57.295776) plus 90 for its arrow, and not inside. A
/// radius of 0 or less keeps the place, inside (the full map passes 0).
///
/// The exe's precision: the squared length is rounded to a float before its root, the root and its scaled distance to
/// floats; the radius plus 5 is compared unrounded (x87), and the rim's place is worked in x87 from the floats and
/// rounded once; the heading's atan2 takes the float differences and each step after it is rounded to a float.
pub fn clamp_to_map_radius(p: (f32, f32), c: (f32, f32), scale: f32, radius: f32) -> ((f32, f32, f32), bool) {
    if radius.is_nan() || radius <= 0.0 {
        return ((p.0, p.1, 0.0), true);
    }
    // SUBPS 0x0060BE4B: the differences in floats.
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let squared = (f64::from(dx) * f64::from(dx) + f64::from(dy) * f64::from(dy)) as f32;
    let distance = squared.sqrt() * scale;
    // 0x0060BE97-0x0060BEA6: clamped when radius + 5 <= distance, or unordered.
    if f64::from(radius) + MAP_RIM_SLACK > f64::from(distance) {
        return ((p.0, p.1, 0.0), true);
    }
    let rim = |v: f32, centre: f32| {
        let centre = f64::from(centre);
        ((f64::from(v) - centre) / f64::from(distance) * f64::from(radius) + centre) as f32
    };
    let heading = (f64::from(dy).atan2(f64::from(dx)) as f32 as f64 * MAP_RIM_DEGREES_PER_RADIAN) as f32;
    (
        (
            rim(p.0, c.0),
            rim(p.1, c.1),
            (f64::from(heading) + MAP_RIM_HEADING_TURN) as f32,
        ),
        false,
    )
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

#[cfg(test)]
mod show_all_labels_tests {
    /// While the GUI mode has the map screen up, when the highlight key is pressed the engine shall call the map's
    /// `Map.ShowAllLabels` with "1", and with "0" when the key is let go.
    /// [GameModeGUI::HandleMessage_ShowAllGuiLabelsMessage 0x007182E0; the key's two messages, Input::RegisterActions]
    #[test]
    fn the_held_highlight_key_shows_every_label_of_the_map() {
        let call = |show| {
            let c = super::show_all_labels(show);
            (c.movie, c.object, c.method, c.argument)
        };
        let on = (
            "map".to_owned(),
            "Map".to_owned(),
            "ShowAllLabels".to_owned(),
            Some("1".to_owned()),
        );
        assert_eq!(call(true), on);
        assert_eq!(call(false).3, Some("0".to_owned()));
    }
}

/// What the radius is widened by before the rim clamps (the double 5.0 at 0x00B02CD0, `FADD` at 0x0060BE9D).
const MAP_RIM_SLACK: f64 = 5.0;

/// Degrees per radian of the rim arrow's heading (the double at 0x00B02CC8, `FMUL` at 0x0060BEFF): its bytes are
/// 0x404CA5DC0D03CF26, 180 over the float pi (57.29577791868205), not the float nearest 180/pi.
const MAP_RIM_DEGREES_PER_RADIAN: f64 = 180.0 / std::f32::consts::PI as f64;

/// The turn added to the rim arrow's heading (the double 90.0 at 0x00B02CC0, `FADD` at 0x0060BF0D).
const MAP_RIM_HEADING_TURN: f64 = 90.0;

/// The camera icon's turn, the first three floats' third (`UpdateSharedMapCreatures` 0x00610D50 sends
/// `GameModeExplore:: s_cameraOrientationY`, which `GameModeExplore::UpdateCamera` 0x0070B6C0 sets to `Quaternion::Yaw`
/// 0x004EE310 of the camera's orientation, in degrees): the way the camera looks, 0 along +y and 90 along -x, from the
/// explore camera's `yaw`, the way from the pivot to the camera in radians from +x toward +y (read in play: looking
/// along -x gives 90, along +x -90). The movie turns the cone by its negative. `Quaternion::Yaw` is `Vector3::ToAngle`
/// (0x004EE570) of the orientation's y axis, the way the camera looks: from the camera to the pivot, the negation of
/// `yaw`'s way.
pub fn camera_orientation(yaw: f32) -> f32 {
    let (sin, cos) = yaw.sin_cos();
    crate::math::Vec3::new(-cos, -sin, 0.0).to_angle()
}

/// The icon's speed while the game is paused, m/s (`CCCreature::UpdateMapIconPosition` 0x006A9480, the constant 10.0).
const MAP_ICON_PAUSED_SPEED: f32 = 10.0;
/// The distance the unpaused speed is taken in tenths of (0x006A9535, FDIV 10.0).
const MAP_ICON_SPEED_DIVISOR: f32 = 10.0;
/// The factor on those tenths, which is also added to the product (0x006A953F: FLD 5.0; 0x006A9545 `DC C9`, FMUL
/// ST1,ST0, multiplies the tenths in ST1 by it; 0x006A9547 FADDP adds the 5.0 left in ST0).
const MAP_ICON_SPEED_FACTOR: f32 = 5.0;
/// The distance past which the icon snaps to the real place, m (the float at 0x00B0F298, compared at 0x006A94FE).
const MAP_ICON_SNAP_DISTANCE: f32 = 10.0;

/// `CCCreature::UpdateMapIconPosition` (0x006A9480): the place a creature's map icon is drawn at (its +0xD10) follows
/// its real one (+0x120), so a step does not jump. Past 10 m it snaps. Else it moves toward it by `speed * dt /
/// distance` of the way, at 10 m/s while the game is paused, else `distance / 10 * 5 + 5` m/s (0x006A9535 to
/// 0x006A9547). `dt` is the time since the batch was last built (`DragonAgeGUISystem` +0x158); a negative one gives the
/// real place and leaves the icon's place as it was (0x006A95B3).
///
/// The distance is the float square root of dx*dx + dy*dy summed unrounded and rounded to a float
/// (0x006A94C9-0x006A94F4); the speed is rounded to a float (0x006A9549) and the share `speed * dt / distance` is
/// worked unrounded, then 1 at or above 1, 0 at or below 0 or NaN (a zero distance with dt 0, 0x006A9558-0x006A9583),
/// and rounded to a float (0x006A9586). The step is `Vector3::Lerp` (0x005B0DB0) from the icon's place to the real one
/// by that share.
pub fn update_map_icon_position(
    shown: &mut Option<(f32, f32)>,
    actual: (f32, f32),
    dt: f32,
    paused: bool,
) -> (f32, f32) {
    // NaN is as a negative.
    if dt.is_nan() || dt < 0.0 {
        return actual;
    }
    // A first sight has nowhere to follow from (the word begins zero: far from any real place, so it snaps).
    let Some(from) = *shown else {
        *shown = Some(actual);
        return actual;
    };
    // SUBPS at 0x006A94BF: the icon's place less the real one, each a float.
    let (dx, dy) = (f64::from(from.0 - actual.0), f64::from(from.1 - actual.1));
    let distance = ((dx * dx + dy * dy) as f32).sqrt();
    let now = if distance > MAP_ICON_SNAP_DISTANCE {
        actual
    } else {
        // 0x006A9535: FLD d, FDIV 10.0, FLD 5.0, then `DC C9` (FMUL ST1,ST0: ST1 = d/10 * 5) and FADDP (+ the 5.0 in
        // ST0).
        let speed = if paused {
            MAP_ICON_PAUSED_SPEED
        } else {
            (f64::from(distance) / f64::from(MAP_ICON_SPEED_DIVISOR) * f64::from(MAP_ICON_SPEED_FACTOR)
                + f64::from(MAP_ICON_SPEED_FACTOR)) as f32
        };
        let share = f64::from(speed) * f64::from(dt) / f64::from(distance);
        let t = if share >= 1.0 {
            1.0
        } else if share > 0.0 {
            share as f32
        } else {
            0.0
        };
        let v = crate::math::Vec3::new(from.0, from.1, 0.0).lerp(crate::math::Vec3::new(actual.0, actual.1, 0.0), t);
        (v.x, v.y)
    };
    *shown = Some(now);
    now
}

/// The minimap's batch is built at most every 1/15 s (the float `0.06666667` at 0x00B01EEC, which
/// `UpdateSharedMapCreatures` compares the accumulated time with at 0x00610E87); the full map's at each call, which is
/// its show.
const MINIMAP_PERIOD: f32 = 0.066_666_67;

/// The time `GUIMap::OnShow` (0x0072F410) passes `UpdateSharedMapCreatures` when the full map is shown (the float -1.0
/// at 0x00AE2E00): the accumulator it leaves is negative, so the icons are drawn at the creatures' own places and do
/// not move.
pub const MAP_ON_SHOW_DT: f32 = -1.0;

/// `DragonAgeGUISystem::UpdateSharedMapCreatures` (0x00610D50): whether a map scene's call builds and sends the batch,
/// and with what step for the icons. The call's `dt` is added to the GUI system's accumulator (+0x158, rounded to a
/// float at 0x00610E79) on every call; the Minimap scene (0x2A) goes on only once it holds `MINIMAP_PERIOD` (an
/// unordered sum does not, 0x00610E8F), any other scene always. The batch's icons step by the accumulator as it stands
/// (`UpdateMapIconPosition` is passed +0x158, 0x0061108F), and it is zeroed after the batch is sent (0x006114C6),
/// whichever scene sent it. The accumulator is the GUI system's, so a movie made again (an area's load) starts on it as
/// it stands.
///
/// Left: the exe returns before the add when the scene has no movie (`Scene`, then `ScaleformManager::FindMovie`,
/// 0x00610E46-0x00610E6A). Whether a movie is there is the host's to know, and its movie starts frames after its scene
/// is shown, where the exe's is loaded before `GUIMap::OnShow`: so the call is made whatever the movie, and the host
/// holds the batch built until the movie has started (the app's gui.rs). While the minimap has no movie (the HUD
/// closed) the icons keep following their creatures, where the exe's stay and catch up over the first batches after.
/// The Minimap scene's other gate, the GUI system's `MinimapOpen` byte (+0x148, 0x00610E2B), is 1 from the constructor
/// and never cleared.
pub fn shared_map_batch_due(accumulated: &mut f32, dt: f32, minimap: bool) -> Option<f32> {
    *accumulated += dt;
    // 0x00610E8F: C0 is set below the period and by an unordered compare.
    if minimap && (accumulated.is_nan() || *accumulated < MINIMAP_PERIOD) {
        return None;
    }
    Some(std::mem::take(accumulated))
}

/// What the map movies read of the area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapView {
    pub map: AreaMap,
    pub north: i32,
    /// The hero's place, which the camera is where the map is large.
    pub pivot: (f32, f32),
    /// The last batches built for the minimap and the full map ([`update_shared_map_creatures`]), each sent to its
    /// movie once.
    pub minimap_batch: Built,
    pub map_batch: Built,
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
            ["MapNoteVisible"] => Some(u8::from(self.visible).to_string()),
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
impl crate::gui::tree::Tree {
    /// A path below one of the maps' roots, none for another root.
    pub(crate) fn map_path(&self, root: &str, rest: &[&str]) -> Option<Option<String>> {
        let v = &self.mapview;
        let index = |n: &str| n.parse::<usize>().ok();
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
            ("Player", ["LegendVisible"]) => Some(u8::from(self.legend_visible).to_string()),
            ("Player", _) => None,
            ("GameModeExplore", ["CameraPivotPositionX"]) => Some(v.pivot.0.to_string()),
            ("GameModeExplore", ["CameraPivotPositionY"]) => Some(v.pivot.1.to_string()),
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
                    ["ActiveQuest"] => Some(u8::from(d.active).to_string()),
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

/// The creatures the maps list, as `CCParty::UpdateHostileIndicators` (0x00633E10) builds them: walking the active
/// party in its order, each member that exists and is not the controlled creature (`CCCreature::IsControlled`
/// 0x006A7D30) is listed (no test for a repeat), then each creature that member perceives
/// (`ForScript_GetPerceivedCreatureList` 0x006B3330 with the filter 0), once each, when it is hostile to that member
/// (`IsHostileTo` 0x006A2B80) or has been shown as an ally on the map (creature +0xCB4, the script `ShowAsAllyOnMap`,
/// 364; `GetMinimapFlags` 0x006A4270 reads it as flag 4); then the party's tracked set (party +0x418, Survival's: every
/// entry not yet listed, hostile or not, in the set's id order, 0x00634076), then the controlled creature last
/// (`GUIMap::OnShow` 0x0072F410 appends it as that function does, and the exe's own call hands the GUI a list of the
/// controlled id alone). A creature no member perceives is not listed, hostile or not: a sleeper out of sight shows no
/// dot.
pub fn map_creatures(w: &crate::world::World, members: &[u32], controlled: u32) -> Vec<u32> {
    let mut list: Vec<u32> = Vec::new();
    for &m in members {
        let Some(p) = w.creature(m) else { continue };
        if m != controlled {
            list.push(m);
        }
        for c in p.perception.perceived() {
            let ally = w.creature(c).is_some_and(|c| c.ally_marker.show_as_ally_on_map);
            if (crate::game::combat::hostile_to(w, m, c) || ally) && !list.contains(&c) {
                list.push(c);
            }
        }
    }
    // The tracked set is added with no test (a neutral gets no flag of `GetMinimapFlags`, so it is listed and not
    // drawn).
    let mut tracked = w.tracking().tracked.clone();
    tracked.sort_unstable();
    for c in tracked {
        if !list.contains(&c) {
            list.push(c);
        }
    }
    list.push(controlled);
    list
}

/// The batch a map scene's movie is given (`SharedLibrary.SharedMap.BatchCreatureIDs`,
/// `...BatchCreaturePositionsOrientations`, `...BatchCreatureFlags`), as `UpdateSharedMapCreatures` builds it: an id,
/// three floats (x, y, turn in the map's pixels) and flags for each element. `serial` counts the builds, so the host
/// sends each batch once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    pub ids: Vec<i32>,
    pub positions: Vec<f32>,
    pub flags: Vec<i32>,
    pub serial: u64,
}

/// The flag added to an element [`clamp_to_map_radius`] leaves inside the rim (`ADD dword ptr [EAX], 0x10` at
/// 0x00611234).
const MINIMAP_INSIDE: i32 = 0x10;

/// `DragonAgeGUISystem::UpdateSharedMapCreatures` (0x00610D50), the batch of one map scene, the Minimap (0x2A) or the
/// full map (0xF): element 0 is the camera (id 0, the pivot's place on the map, the way it looks, flags 0), then each
/// listed creature at its icon's place (`UpdateMapIconPosition` stepped by `dt`, the accumulator
/// [`shared_map_batch_due`] answers), put on the rim past it (`ClampToMapRadius` about the pivot with the area's
/// `scale`, radius `MINIMAP_RADIUS` for the minimap and 0 for the full map), with its id and `GetMinimapFlags`, plus
/// `MINIMAP_INSIDE` when inside the rim.
///
/// Left: an id `GetCreatureById` does not find keeps its element in the exe, with whatever the static arrays held there
/// (0x00611083-0x00611085). Both callers list creatures they have just found (`CCParty::UpdateHostileIndicators`
/// 0x00633E10, `GUIMap::OnShow` 0x0072F410), so no such element is sent in play; here the id is skipped. The client
/// finds only the creatures of the area it has loaded, which is the test on the area here.
///
/// `camera` is the explore camera's pivot and the way it looks (`GameModeExplore::s_cameraPivotPosition`,
/// `s_cameraOrientationY`).
pub fn update_shared_map_creatures(
    w: &World,
    map: &AreaMap,
    (pivot, look): ((f32, f32), f32),
    dt: f32,
    scale: f32,
    minimap: bool,
    shown: &mut HashMap<u32, Option<(f32, f32)>>,
) -> Built {
    let area = w.place(w.hero()).map(|h| h.area);
    let (px, py) = map.world_to_map_position(pivot.0, pivot.1);
    // 0x006110BB: the float 73 for the Minimap scene, else 0 (every place inside).
    let radius = if minimap { MINIMAP_RADIUS } else { 0.0 };
    let mut b = Built {
        ids: vec![0],
        positions: vec![px, py, look],
        flags: vec![0],
        serial: 0,
    };
    let members = crate::game::party::membership::members(w);
    let controlled = crate::game::party::selection::controlled(w.party_state());
    for id in map_creatures(w, &members, controlled) {
        let (Some(o), Some(here)) = (w.get(id), w.place(id)) else {
            continue;
        };
        if o.kind != crate::world::state::object::ObjectType::Creature || Some(here.area) != area {
            continue;
        }
        let at = update_map_icon_position(
            shown.entry(id).or_default(),
            (here.position.x, here.position.y),
            dt,
            w.paused(),
        );
        let (x, y) = map.world_to_map_position(at.0, at.1);
        // `GetMinimapFlags` (0x006A4270): hostile, in the party, shown as an ally (ShowAsAllyOnMap), the controlled
        // one. CALL 0x00611201 in 0x00610D50 (`UpdateSharedMapCreatures`).
        let flags = crate::world::creature::minimap::get_minimap_flags(w, id, controlled);
        // A scale the minimap has not told (0) makes every distance 0: inside.
        let ((cx, cy, heading), inside) = clamp_to_map_radius((x, y), (px, py), scale, radius);
        b.ids.push(id as i32);
        b.positions.extend([cx, cy, heading]);
        b.flags.push(if inside { flags + MINIMAP_INSIDE } else { flags });
    }
    b
}

/// The map movies' messages: the world map's ([`super::world_map::message_with`]) and the minimap's scale. True where
/// it was one; what the host's log is told goes to `log`.
pub fn message_with(message: &str, t: &mut Tree, f: &mut Functions<'_>, log: &mut Vec<String>) -> bool {
    if super::world_map::message_with(message, t, f, log) {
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
mod minimap_scale_tests {
    use super::*;
    use crate::gui::tree::Tree;

    /// The message sent through the world's own script machine.
    fn message(text: &str, t: &mut Tree, world: &mut World, log: &mut Vec<String>) -> bool {
        message_with(text, t, &mut crate::scripting::delivery::functions(world), log)
    }

    /// 0x0067A374-0x0067A379: the message's float becomes the area's minimap scale (+0x574), replacing the last one,
    /// and (`MOV AL,1` at 0x0067A377) the message is always reported as handled.
    #[test]
    fn the_scale_message_stores_its_float_replacing_the_last() {
        let (mut t, mut w, mut log) = (Tree::default(), World::default(), Vec::new());
        assert!(message("Area.OnMinimapScaleChanged 2.5", &mut t, &mut w, &mut log));
        assert_eq!(t.minimap_scale, 2.5);
        assert!(message("Area.OnMinimapScaleChanged 0.75", &mut t, &mut w, &mut log));
        assert_eq!(t.minimap_scale, 0.75);
    }

    /// The stored scale multiplies a creature's distance from the centre before the minimap's rim test: 50 map pixels
    /// is inside at a scale of 1 and past the rim (73 + 5) at a scale of 2.
    #[test]
    fn the_stored_scale_decides_the_minimap_rim() {
        let (mut t, mut w, mut log) = (Tree::default(), World::default(), Vec::new());
        message("Area.OnMinimapScaleChanged 1", &mut t, &mut w, &mut log);
        assert!(clamp_to_map_radius((50.0, 0.0), (0.0, 0.0), t.minimap_scale, MINIMAP_RADIUS).1);
        message("Area.OnMinimapScaleChanged 2", &mut t, &mut w, &mut log);
        assert!(!clamp_to_map_radius((50.0, 0.0), (0.0, 0.0), t.minimap_scale, MINIMAP_RADIUS).1);
    }
}

#[cfg(test)]
mod rim_tests {
    use super::*;

    /// 0x0060BE08-0x0060BE10: unless 0 < radius (0, below 0, NaN: the full map passes 0), the place stays, inside,
    /// heading 0.
    #[test]
    fn no_radius_keeps_everything_where_it_is_and_inside() {
        for radius in [0.0, -73.0, f32::NAN] {
            assert_eq!(
                clamp_to_map_radius((900.0, 30.0), (0.0, 0.0), 7.0, radius),
                ((900.0, 30.0, 0.0), true)
            );
        }
    }

    /// 0x0060BE97-0x0060BEA8: a scaled distance under the radius plus 5 keeps the place, inside, heading 0.
    #[test]
    fn a_creature_within_the_radius_and_its_margin_is_where_it_is() {
        // 10 map pixels at 7 screen pixels each is 70, under 73 + 5.
        assert_eq!(
            clamp_to_map_radius((10.0, 0.0), (0.0, 0.0), 7.0, MINIMAP_RADIUS),
            ((10.0, 0.0, 0.0), true)
        );
        assert_eq!(
            clamp_to_map_radius((77.9, 0.0), (0.0, 0.0), 1.0, MINIMAP_RADIUS),
            ((77.9, 0.0, 0.0), true)
        );
        // Under the margin, past the radius itself: still inside.
        assert!(clamp_to_map_radius((13.0, 17.0), (10.0, 10.0), 10.0, MINIMAP_RADIUS).1);
    }

    /// TEST AH,0x41 at 0x0060BEA3: radius + 5 equal to the distance clamps.
    #[test]
    fn a_distance_of_exactly_the_radius_plus_five_is_clamped() {
        let ((x, y, heading), inside) = clamp_to_map_radius((78.0, 0.0), (0.0, 0.0), 1.0, 73.0);
        assert!(!inside);
        assert_eq!((x, y), (73.0, 0.0));
        assert!((heading - 90.0).abs() < 1e-3);
    }

    /// 0x0060BE9D: radius + 5 is not rounded to a float before the compare. 2^24 + 5 as a float is 2^24 + 4, the
    /// distance; the exe compares 2^24 + 5 and keeps the place inside.
    #[test]
    fn the_radius_plus_five_is_compared_unrounded() {
        let p = (16_777_220.0, 0.0);
        assert_eq!(
            clamp_to_map_radius(p, (0.0, 0.0), 1.0, 16_777_216.0),
            ((p.0, p.1, 0.0), true)
        );
    }

    /// 0x0060BEAC-0x0060BEDC: a clamped place is c + (p - c) / distance * radius, the distance being the scaled one.
    #[test]
    fn a_clamped_place_goes_onto_the_rim_along_its_line_from_the_centre() {
        // (6, 8) from the centre is 10 at scale 1; radius 2 puts it 2 along the line.
        let ((x, y, _), inside) = clamp_to_map_radius((16.0, 18.0), (10.0, 10.0), 1.0, 2.0);
        assert!(!inside);
        assert!((x - 11.2).abs() < 1e-5 && (y - 11.6).abs() < 1e-5);
        // 20 map pixels at 7 screen pixels each is 140: 73 / 140 of the way.
        let ((x, y, _), inside) = clamp_to_map_radius((0.0, 20.0), (0.0, 0.0), 7.0, MINIMAP_RADIUS);
        assert!(!inside);
        assert!(x.abs() < 1e-6 && (y - 20.0 * 73.0 / 140.0).abs() < 1e-5);
    }

    /// 0x0060BEE0-0x0060BF13: the heading is atan2(dy, dx) times the degrees factor (0x00B02CC8) plus 90 (0x00B02CC0).
    #[test]
    fn a_clamped_places_heading_is_its_angle_in_degrees_plus_ninety() {
        let heading = |p| clamp_to_map_radius(p, (0.0, 0.0), 1.0, MINIMAP_RADIUS).0.2;
        assert!((heading((200.0, 0.0)) - 90.0).abs() < 1e-3);
        assert!((heading((0.0, 200.0)) - 180.0).abs() < 1e-3);
        assert!((heading((-200.0, 0.0)) - 270.0).abs() < 1e-3);
        assert!(heading((0.0, -200.0)).abs() < 1e-3);
        // The factor is the double at 0x00B02CC8, 180 over the float pi, each step rounded to a float.
        assert_eq!(MAP_RIM_DEGREES_PER_RADIAN.to_bits(), 0x404C_A5DC_0D03_CF26);
        let angle = std::f32::consts::FRAC_PI_4;
        let expected = ((f64::from(angle) * MAP_RIM_DEGREES_PER_RADIAN) as f32 as f64 + MAP_RIM_HEADING_TURN) as f32;
        assert_eq!(heading((200.0, 200.0)), expected);
    }

    /// SUBPS 0x0060BE4B and the float stores at 0x0060BE71-0x0060BE8C: the distance is taken from float differences.
    /// x - cx = 2^24 + 3 is the float 2^24 + 4, so the distance is 2^24 + 4, which a radius of 2^24 - 1 plus 5 reaches:
    /// clamped. The rim's own x - cx (0x0060BEB6) is unrounded: 16777215 * (2^24 + 3) / (2^24 + 4) - 1 is the
    /// float 16777213.
    #[test]
    fn the_distance_is_taken_from_float_differences() {
        let ((x, y, heading), inside) = clamp_to_map_radius((16_777_218.0, 0.0), (-1.0, 0.0), 1.0, 16_777_215.0);
        assert!(!inside);
        assert_eq!((x, y), (16_777_213.0, 0.0));
        assert!((heading - 90.0).abs() < 1e-3);
    }

    /// An unordered compare at 0x0060BE9F sets C0 and C3: a NaN distance (a NaN scale) takes the clamp, not inside.
    #[test]
    fn a_nan_distance_is_clamped() {
        assert!(!clamp_to_map_radius((10.0, 0.0), (0.0, 0.0), f32::NAN, MINIMAP_RADIUS).1);
    }
}

#[cfg(test)]
mod batch_clock_tests {
    use super::*;

    /// A frame's time, the game at 60 frames a second.
    const FRAME: f32 = 1.0 / 60.0;

    /// 0x00610E70-0x00610E97: the minimap's call adds the frame's time and goes on once 1/15 s has gathered, then the
    /// sum is zeroed (0x006114C6), so at 60 frames a second every fourth frame sends.
    #[test]
    fn minimap_sends_once_a_fifteenth_of_a_second_has_gathered() {
        let mut since = 0.0;
        let sent: Vec<bool> = (0..8)
            .map(|_| shared_map_batch_due(&mut since, FRAME, true).is_some())
            .collect();
        assert_eq!(sent, [false, false, false, true, false, false, false, true]);
    }

    /// The sum is the GUI system's, not the movie's: a minimap made again after a load (its own clock back at zero
    /// after minutes of play) is sent the batch within 1/15 s, as the first one was. With the send's time taken against
    /// the new movie's clock, it waited as long as the old movie had run, the disc black meanwhile.
    #[test]
    fn a_minimap_made_again_is_sent_the_batch_within_the_period() {
        let mut since = 0.0;
        for _ in 0..(300.0 / FRAME) as usize {
            shared_map_batch_due(&mut since, FRAME, true);
        }
        let first = (1..=8).find(|_| shared_map_batch_due(&mut since, FRAME, true).is_some());
        assert!(first.is_some_and(|n| n as f32 * FRAME <= MINIMAP_PERIOD + FRAME));
    }
}

#[cfg(test)]
mod creature_list_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::names::SHOW_AS_ALLY_ON_MAP;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world with an area and its hero, the controlled creature.
    fn world() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        (w, area, hero)
    }

    /// The maps list what the party perceives, not what is merely hostile and near: a hostile no member has perceived
    /// (asleep out of sight) shows no dot, the same one once perceived does, and the controlled creature is last
    /// (`CCParty::UpdateHostileIndicators` 0x00633E10).
    #[test]
    fn a_hostile_is_listed_only_once_a_member_perceives_it() {
        let (mut w, area, hero) = world();
        let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
        w.standing_mut(foe).unwrap().allegiance.group = 1;
        assert_eq!(map_creatures(&w, &[hero], hero), [hero]);
        w.creature_data_mut(hero).perception.insert(foe);
        assert_eq!(map_creatures(&w, &[hero], hero), [foe, hero]);
    }

    /// A member's listing comes before the creatures it perceives, and a creature a script showed as an ally on the map
    /// is listed though it is not hostile (`ShowAsAllyOnMap` 364 sets +0xCB4; 0x00633FC5).
    #[test]
    fn each_member_is_followed_by_what_it_perceives_and_an_ally_flag_lists_a_friend() {
        use crate::scripting::value::Value;
        let (mut w, area, hero) = world();
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
        let friend = w.add(ObjectType::Creature, "g", "g", area, Vec3::new(10.0, 0.0, 0.0));
        w.standing_mut(foe).unwrap().allegiance.group = 1;
        w.creature_data_mut(hero).perception.replace([foe, friend]);
        assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, b]);
        crate::test_support::call(
            &mut w,
            hero,
            SHOW_AS_ALLY_ON_MAP,
            &[Value::Object(friend), Value::Int(1)],
        );
        assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, friend, b]);
    }

    /// What the party's Survival tracks is listed though no member perceives it, after the perceived hostiles and
    /// before the controlled creature (0x00634076), once each.
    #[test]
    fn a_creature_the_party_tracks_is_listed_without_being_perceived() {
        let (mut w, area, hero) = world();
        let far = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(40.0, 0.0, 0.0));
        let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(10.0, 0.0, 0.0));
        w.standing_mut(near).unwrap().allegiance.group = 1;
        w.creature_data_mut(hero).perception.insert(near);
        w.tracking_mut().tracked = vec![far, near];
        assert_eq!(map_creatures(&w, &[hero], hero), [near, far, hero]);
    }

    /// The tracked set is walked in ascending id order, whatever order it was filled in, and a neutral in it is listed
    /// though the perception pass left it out (DefaultSet Begin/Next 0x00634094..0x0063411D).
    #[test]
    fn the_tracked_set_is_listed_in_ascending_id_order() {
        let (mut w, area, hero) = world();
        let low = w.add(ObjectType::Creature, "l", "l", area, Vec3::new(10.0, 0.0, 0.0));
        let high = w.add(ObjectType::Creature, "h", "h", area, Vec3::new(20.0, 0.0, 0.0));
        assert!(low < high);
        w.creature_data_mut(hero).perception.replace([low, high]);
        assert_eq!(map_creatures(&w, &[hero], hero), [hero]);
        w.tracking_mut().tracked = vec![high, low];
        assert_eq!(map_creatures(&w, &[hero], hero), [low, high, hero]);
    }

    /// The controlled creature is not listed in its party place; it comes last, after the other members (0x00633EFC).
    #[test]
    fn the_controlled_member_is_listed_last_not_in_party_order() {
        let (mut w, area, hero) = world();
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(map_creatures(&w, &[hero, b, c], hero), [b, c, hero]);
        assert_eq!(map_creatures(&w, &[hero, b, c], b), [hero, c, b]);
    }

    /// A member the world has no creature for is skipped (GetCreatureById null, 0x00633EED); the rest are listed.
    #[test]
    fn a_member_with_no_creature_is_skipped() {
        let (mut w, area, hero) = world();
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let ghost = 0x7777;
        assert!(w.get(ghost).is_none());
        assert_eq!(map_creatures(&w, &[ghost, b], hero), [b, hero]);
    }

    /// A hostile two members perceive is listed once, after the first member that perceives it (VectorIndexOf
    /// 0x00633FFA).
    #[test]
    fn a_hostile_two_members_perceive_is_listed_once() {
        let (mut w, area, hero) = world();
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
        w.standing_mut(foe).unwrap().allegiance.group = 1;
        w.creature_data_mut(hero).perception.insert(foe);
        w.creature_data_mut(b).perception.insert(foe);
        assert_eq!(map_creatures(&w, &[hero, b], hero), [foe, b, hero]);
        assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, b]);
    }
}

#[cfg(test)]
mod framing_tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    fn map() -> AreaMap {
        AreaMap {
            left: 100.0,
            right: 300.0,
            bottom: 50.0,
            top: 250.0,
            width: 1.0,
            height: 1.0,
            pixels: (400.0, 400.0),
            ..Default::default()
        }
    }

    /// 0x0060CA9A-0x0060CABD: x is (x - Left) / (Right - Left) times the map's width in pixels (+0x578).
    #[test]
    fn x_runs_from_left_to_right_across_the_maps_width() {
        let m = AreaMap {
            pixels: (400.0, 900.0),
            ..map()
        };
        assert_eq!(m.world_to_map_position(100.0, 150.0).0, 0.0);
        assert_eq!(m.world_to_map_position(300.0, 150.0).0, 400.0);
        assert_eq!(m.world_to_map_position(150.0, 150.0).0, 100.0);
    }

    /// 0x0060CABF-0x0060CADF: y is (y - Top) / (Bottom - Top) times the map's height (+0x57C): Top at pixel 0, north up
    /// the picture.
    #[test]
    fn y_runs_down_from_the_top_across_the_maps_height() {
        let m = AreaMap {
            pixels: (900.0, 400.0),
            ..map()
        };
        assert_eq!(m.world_to_map_position(200.0, 250.0).1, 0.0);
        assert_eq!(m.world_to_map_position(200.0, 50.0).1, 400.0);
        assert_eq!(m.world_to_map_position(200.0, 200.0).1, 100.0);
    }

    /// FSTP float at 0x0060CAB1 and 0x0060CAD1: the fraction is a float before the size multiplies it. 1/3 as a float
    /// times 5 is the float above 5/3, where 5/3 itself rounds to the float below.
    #[test]
    fn the_fraction_is_rounded_to_a_float_before_the_size() {
        let m = AreaMap {
            left: 0.0,
            right: 3.0,
            top: 0.0,
            bottom: 3.0,
            pixels: (5.0, 5.0),
            ..map()
        };
        let (x, y) = m.world_to_map_position(1.0, 1.0);
        assert_eq!(x, (1.0f32 / 3.0) * 5.0);
        assert_eq!(x, 1.666_666_7);
        assert_ne!(x, 5.0f32 / 3.0);
        assert_eq!(y, x);
    }

    /// No branch in 0x0060CA10: places outside the rectangle go on past the picture's edges, not clamped.
    #[test]
    fn places_outside_the_rectangle_are_not_clamped() {
        let m = map();
        assert_eq!(m.world_to_map_position(-100.0, 450.0), (-400.0, -400.0));
        assert_eq!(m.world_to_map_position(500.0, -150.0), (800.0, 800.0));
    }

    /// The camera icon turns by the way the camera looks (read in the running game: looking along -x gives 90, along +x
    /// -90, along +y 0). The explore camera's yaw is the way from the pivot to the camera, so looking along +y is a yaw
    /// of -90 degrees.
    #[test]
    fn the_camera_icon_turns_with_the_way_the_camera_looks() {
        // Camera at -y of the pivot looks along +y.
        assert!(camera_orientation(-FRAC_PI_2).abs() < 1e-3);
        // Camera at +x looks along -x.
        assert!((camera_orientation(0.0) - 90.0).abs() < 1e-3);
        // Camera at -x looks along +x.
        assert!((camera_orientation(PI) + 90.0).abs() < 1e-3);
        // Camera at +y looks along -y: atan2's end.
        assert!((camera_orientation(FRAC_PI_2).abs() - 180.0).abs() < 1e-3);
    }

    /// `GameModeExplore::UpdateCamera` (0x0070B6C0, at 0x0070B750) publishes `Quaternion::Yaw` (0x004EE310) of the
    /// rig's orientation, in degrees. The rig turns +y onto the way the camera looks, from the camera to the pivot. The
    /// icon's turn is that quaternion's yaw for every yaw of the explore camera.
    #[test]
    fn update_camera_0x0070b6c0_the_orientation_is_the_rigs_quaternion_yaw() {
        use crate::math::Quat;
        for yaw in [-3.0_f32, -FRAC_PI_2, -0.5, 0.0, 0.7, 2.0, 3.0] {
            // The turn about z that puts +y on (-cos yaw, -sin yaw), the way from the camera to the pivot.
            let rig = Quat::from_rotation_z(yaw + FRAC_PI_2);
            let want = rig.yaw();
            let got = camera_orientation(yaw);
            let diff = (got - want).rem_euclid(360.0);
            assert!(diff.min(360.0 - diff) < 1e-2, "{yaw}: {got} {want}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AreaMap, MAP_ICON_PAUSED_SPEED, MAP_ICON_SNAP_DISTANCE, MAP_ON_SHOW_DT, MINIMAP_INSIDE, MINIMAP_PERIOD,
        MINIMAP_RADIUS, clamp_to_map_radius, destination_tip, plot_pin_area, rebuild_plot_destinations,
        shared_map_batch_due, update_map_icon_position, update_map_note_list, update_shared_map_creatures,
    };
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::plots::plot::PlotData;
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;

    /// 0x006A948B-0x006A9494 and 0x006A95B3: a negative or NaN dt answers the real place and leaves the stored one as
    /// it was.
    #[test]
    fn a_negative_or_nan_dt_gives_the_real_place_and_keeps_the_stored_one() {
        for dt in [-1.0, f32::NAN] {
            let mut shown = Some((1.0, 0.0));
            assert_eq!(update_map_icon_position(&mut shown, (3.0, 0.0), dt, false), (3.0, 0.0));
            assert_eq!(shown, Some((1.0, 0.0)));
        }
    }

    /// TEST AH,0x41 at 0x006A9491: dt 0 is not the negative path. The share is 0 and the icon stays; with the icon
    /// already there, 0/0 is NaN and is taken as 0 (0x006A9574), so the place stays a number.
    #[test]
    fn a_zero_dt_keeps_the_icon_where_it_is() {
        let mut shown = Some((1.0, 0.0));
        assert_eq!(update_map_icon_position(&mut shown, (2.0, 0.0), 0.0, false), (1.0, 0.0));
        assert_eq!(shown, Some((1.0, 0.0)));
        let mut shown = Some((2.0, 0.0));
        assert_eq!(update_map_icon_position(&mut shown, (2.0, 0.0), 0.0, false), (2.0, 0.0));
        assert_eq!(shown, Some((2.0, 0.0)));
    }

    /// 0x006A94F8-0x006A9510: more than 10 m away the icon snaps to the real place, and that is stored.
    #[test]
    fn an_icon_past_ten_metres_snaps_and_stores_the_place() {
        let mut shown = Some((0.0, 0.0));
        assert_eq!(
            update_map_icon_position(&mut shown, (MAP_ICON_SNAP_DISTANCE, 0.5), 0.01, false),
            (MAP_ICON_SNAP_DISTANCE, 0.5)
        );
        assert_eq!(shown, Some((MAP_ICON_SNAP_DISTANCE, 0.5)));
    }

    /// The icon's speed in m/s, its step the share `speed * dt / distance` of the way:
    /// - FCOM, TEST AH,5 at 0x006A9504: only 10 < d snaps. At exactly 10 m the icon moves by the speed rule: unpaused,
    ///   10/10*5 + 5 = 10 m/s, a tenth of the way in 0.1 s.
    /// - 0x006A9533: paused, the icon moves at 10 m/s whatever the distance: 4 m in 0.1 s is a quarter of the way.
    /// - 0x006A9535-0x006A9547: unpaused, 4 m away the speed is 4/10*5 + 5 = 7 m/s: 0.7 m in 0.1 s; at 2 m, 6 m/s: 0.6
    ///   m.
    #[test]
    fn the_icons_speed_is_ten_paused_else_half_the_distance_over_ten_plus_five() {
        for (case, paused, distance, step) in [
            ("exactly ten metres does not snap", false, MAP_ICON_SNAP_DISTANCE, 1.0),
            ("paused", true, 4.0, 1.0),
            ("unpaused, 4 m", false, 4.0, 0.7),
            ("unpaused, 2 m", false, 2.0, 0.6),
        ] {
            let mut shown = Some((0.0, 0.0));
            let (x, y) = update_map_icon_position(&mut shown, (distance, 0.0), 0.1, paused);
            assert!((x - step).abs() < 1e-5 && y == 0.0, "{case}: {x}");
            assert_eq!(shown, Some((x, y)), "{case}");
        }
    }
    /// 0x006A9565-0x006A9581: the share is at most 1, so a long wait lands on the real place exactly, not past it.
    #[test]
    fn a_step_that_would_overshoot_lands_on_the_real_place() {
        let mut shown = Some((1000.1, -3.7));
        assert_eq!(
            update_map_icon_position(&mut shown, (1003.3, 2.9), 5.0, false),
            (1003.3, 2.9)
        );
        assert_eq!(shown, Some((1003.3, 2.9)));
        // A zero distance with dt above 0: the share is infinite, taken as 1, and the icon stays on the real place.
        assert_eq!(
            update_map_icon_position(&mut shown, (1003.3, 2.9), 0.1, true),
            (1003.3, 2.9)
        );
        assert_eq!(shown, Some((1003.3, 2.9)));
    }

    /// 0x006A959C: the step is `Vector3::Lerp`, a*(1-t) + b*t with the share rounded to a float, not a + (b-a)*t.
    #[test]
    fn the_step_is_vector3_lerp_by_the_share() {
        let (from, to) = ((1000.1f32, 0.0f32), (1003.3f32, 0.0f32));
        let mut shown = Some(from);
        let got = update_map_icon_position(&mut shown, to, 0.1, true);
        let d = ((f64::from(from.0 - to.0)).powi(2) as f32).sqrt();
        let t = (f64::from(MAP_ICON_PAUSED_SPEED) * f64::from(0.1f32) / f64::from(d)) as f32;
        let want = Vec3::new(from.0, from.1, 0.0).lerp(Vec3::new(to.0, to.1, 0.0), t);
        assert_eq!(got, (want.x, want.y));
    }

    /// The distance is on the ground, x and y (FLDZ squared for z at 0x006A94D9): (6, 8) is 10 m, so it does not snap,
    /// and paused it is a tenth of the way in 0.1 s.
    #[test]
    fn the_distance_is_taken_on_the_ground() {
        let mut shown = Some((0.0, 0.0));
        let (x, y) = update_map_icon_position(&mut shown, (6.0, 8.0), 0.1, true);
        assert!((x - 0.6).abs() < 1e-5 && (y - 0.8).abs() < 1e-5);
        assert_eq!(shown, Some((x, y)));
    }

    /// Fixture: the controlled creature's area id.
    const AREA: u32 = 77;

    /// `Journal::RebuildPlotDestinations` (0x006F20E0) and `RebuildPlotGivers` (0x006F2038) compare areas with the
    /// controlled creature's (`GetControlledCreatureAreaId` 0x0069D320): the player's creature is the one a new world
    /// controls.
    #[test]
    fn plot_pin_area_is_the_controlled_creatures() {
        let mut world = World::default();
        let hero = world.hero();
        world.put_in_area(hero, AREA);
        assert_eq!(plot_pin_area(&world), Some(AREA));
        assert_ne!(plot_pin_area(&world), Some(OBJECT_INVALID));
    }

    fn plot(resref: &str, name: u32, entry_type: i32, parent: &str) -> PlotData {
        PlotData {
            guid: resref.to_owned(),
            resref: resref.to_owned(),
            name,
            entry_type,
            parent: parent.to_owned(),
            ..PlotData::default()
        }
    }

    /// A heading "group", the quest "quest" under it, the board quest "sub" under the quest, and the quest "other".
    fn map_plots() -> [PlotData; 4] {
        [
            plot("group", 1, 14, ""),
            plot("quest", 2, 1, "group"),
            plot("sub", 3, 12, "quest"),
            plot("other", 4, 1, ""),
        ]
    }

    fn root(guid: &str) -> (u32, String) {
        let mut w = World::default();
        crate::test_support::enter_plots(&mut w, map_plots());
        w.plots().manager.root_plot(guid)
    }

    fn text(n: u32) -> String {
        format!("t{n}")
    }

    fn guids(g: &[&str]) -> Vec<String> {
        g.iter().map(|s| (*s).to_owned()).collect()
    }

    /// 0x006F22A7: a sub-plot's pins are active by, and named for, its topmost non-group ancestor.
    #[test]
    fn rebuild_plot_destinations_uses_the_root_plot() {
        assert_eq!(
            destination_tip(&guids(&["sub"]), "quest", &root, &text),
            ("t2".into(), true)
        );
        assert_eq!(
            destination_tip(&guids(&["sub"]), "sub", &root, &text),
            ("t2".into(), false)
        );
    }

    /// 0x006F22B6: the first GUID sets the tooltip even where it has no plot.
    #[test]
    fn rebuild_plot_destinations_names_the_first_guid_even_unfound() {
        assert_eq!(
            destination_tip(&guids(&["none"]), "quest", &root, &text),
            (text(u32::MAX), false)
        );
    }

    /// 0x006F2339: the walk stops at the first match.
    #[test]
    fn rebuild_plot_destinations_stops_at_the_first_match() {
        assert_eq!(
            destination_tip(&guids(&["quest", "sub"]), "quest", &root, &text),
            ("t2".into(), true)
        );
        assert_eq!(
            destination_tip(&guids(&["other", "quest", "sub"]), "quest", &root, &text),
            ("t2".into(), true)
        );
    }

    /// 0x006F2332: the compare is exact, and an empty active name matches a GUID with no root (0x006F2339).
    #[test]
    fn rebuild_plot_destinations_compares_exactly_and_empty_matches_empty() {
        assert!(!destination_tip(&guids(&["quest"]), "QUEST", &root, &text).1);
        assert_eq!(
            destination_tip(&guids(&["none"]), "", &root, &text),
            (text(u32::MAX), true)
        );
        assert!(!destination_tip(&guids(&["quest"]), "", &root, &text).1);
    }

    /// A world whose hero (the controlled creature) stands in an area, and the journal's active plot "quest".
    fn plot_world() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.plots_mut().journal.active_quest = "quest".to_owned();
        crate::test_support::enter_plots(&mut w, map_plots());
        (w, area)
    }

    /// A waypoint in an area with its HasMapNote (+0x440) and MapNoteEnabled (+0x444) flags.
    fn waypoint(w: &mut World, area: u32, has: i32, enabled: i32) -> u32 {
        let id = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        w.waypoint_mut(id).unwrap().map_note.has = has != 0;
        w.waypoint_mut(id).unwrap().map_note.enabled = enabled != 0;
        id
    }

    /// 0x007C4374-0x007C439F, then the push at 0x007C43CB: a noted, enabled waypoint in the controlled creature's area
    /// is listed; no map note (JZ at 0x007C437C) is no listing, whatever the enabled flag says, and a disabled note (JZ
    /// at 0x007C4385) is not listed.
    #[test]
    fn update_map_note_list_lists_an_enabled_note_in_the_controlled_area() {
        let (mut w, area) = plot_world();
        for (case, has, enabled, listed) in [
            ("noted, enabled", 1, 1, true),
            ("no note", 0, 1, false),
            ("disabled", 1, 0, false),
        ] {
            let wp = waypoint(&mut w, area, has, enabled);
            assert_eq!(update_map_note_list(&w, wp), listed, "{case}");
        }
    }
    /// JNZ at 0x007C439F: a note in another area than the controlled creature's is not listed.
    #[test]
    fn update_map_note_list_drops_a_note_in_another_area() {
        let (mut w, _) = plot_world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let wp = waypoint(&mut w, elsewhere, 1, 1);
        assert!(!update_map_note_list(&w, wp));
    }

    /// 0x007C438D-0x007C4390: a waypoint whose area is -1 is not listed, even with nothing controlled (the controlled
    /// area -1 too, `GetControlledCreatureAreaId` 0x005D5CD0).
    #[test]
    fn update_map_note_list_drops_a_note_in_area_minus_one_with_none_controlled() {
        let (mut w, _) = plot_world();
        w.party_state_mut().selection.put(&[]);
        assert_eq!(crate::game::party::player::controlled_area(&w), OBJECT_INVALID);
        let wp = waypoint(&mut w, OBJECT_INVALID, 1, 1);
        assert!(!update_map_note_list(&w, wp));
    }

    /// 0x005D5CD0: the area compared is the controlled creature's, not the hero's: with a companion in another area
    /// selected, the notes of that area are listed and the hero's are not.
    #[test]
    fn update_map_note_list_follows_the_controlled_creature_not_the_hero() {
        let (mut w, area) = plot_world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let companion = w.add(ObjectType::Creature, "c", "c", elsewhere, Vec3::ZERO);
        w.party_state_mut().selection.put(&[companion]);
        assert_eq!(crate::game::party::player::controlled_area(&w), elsewhere);
        let there = waypoint(&mut w, elsewhere, 1, 1);
        let here = waypoint(&mut w, area, 1, 1);
        assert!(update_map_note_list(&w, there));
        assert!(!update_map_note_list(&w, here));
    }

    /// The list holds CCWayPoints alone: a placeable carrying the same flags in the controlled area is not a map note.
    #[test]
    fn update_map_note_list_holds_waypoints_alone() {
        let (mut w, area) = plot_world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(w.waypoint(p).is_none(), "a placeable has no map note");
        assert!(!update_map_note_list(&w, p));
    }

    /// 0x007C43BF-0x007C43C2: pushed only where VectorIndexOf gives -1, so the list read over the world holds each
    /// waypoint once, however often it was updated.
    #[test]
    fn update_map_note_list_lists_a_waypoint_once() {
        let (mut w, area) = plot_world();
        let wp = waypoint(&mut w, area, 1, 1);
        assert!(update_map_note_list(&w, wp) && update_map_note_list(&w, wp));
        let listed: Vec<u32> = w.ids().into_iter().filter(|&id| update_map_note_list(&w, id)).collect();
        assert_eq!(listed, [wp]);
    }

    /// The pins (`RebuildPlotGivers` 0x006F1FE0, `UpdateMapNoteList` 0x007C4370): a flagged, active plot giver in the
    /// controlled creature's area is pinned with the PlotAssist option on and not with it off; an enabled map note is
    /// pinned with its text and its type's icon; with no show each pin's `MapNoteVisible` is the object's flag as kept;
    /// with no area nothing is pinned.
    #[test]
    fn pins_list_the_plot_givers_and_the_map_notes_with_their_kept_flags() {
        use super::{MapObject, pins};
        let (mut w, area) = plot_world();
        let giver = w.add(ObjectType::Creature, "giver", "giver", area, Vec3::new(1.0, 2.0, 0.0));
        w.standing_mut(giver).unwrap().map_marker.plot_giver = true;
        w.standing_mut(giver).unwrap().map_marker.map_note_visible = true;
        let note = waypoint(&mut w, area, 1, 1);
        let map_note = &mut w.waypoint_mut(note).unwrap().map_note;
        (map_note.kind, map_note.text) = (3, Some(7));
        let mut name = |o: &crate::world::state::object::Object| o.tag.clone();
        let icon = |kind: i32| format!("icon{kind}");
        let text = |id: u32| format!("text{id}");
        let ((givers, _, notes), fresh) = pins(&w, Some(area), (true, 1), None, &mut name, &icon, &text);
        assert_eq!(fresh, None, "no show, no flags worked out");
        let at = |name: &str, visible| MapObject {
            name: name.into(),
            x: 1.0,
            y: 2.0,
            visible,
        };
        assert_eq!(givers, [at("giver", true)]);
        let [n] = notes.as_slice() else {
            panic!("one note: {notes:?}")
        };
        assert_eq!((n.text.as_str(), n.icon.as_str()), ("text7", "icon3"));
        assert_eq!((n.at.name.as_str(), n.at.visible), ("text7|icon3", false));
        let ((givers, ..), _) = pins(&w, Some(area), (false, 1), None, &mut name, &icon, &text);
        assert!(givers.is_empty(), "PlotAssist off");
        let ((givers, destinations, notes), _) = pins(&w, None, (true, 1), None, &mut name, &icon, &text);
        assert!(
            givers.is_empty() && destinations.is_empty() && notes.is_empty(),
            "no area"
        );
    }

    /// A level without a `_mmi.gff` is mapped over its own bounds: the union of its rooms' boxes; a room whose corners
    /// lack an x or a y is passed over, and no room leaves no bounds.
    #[test]
    fn layout_bounds_are_the_union_of_the_rooms_boxes() {
        let rooms: [(&[f32], &[f32]); 3] = [
            (&[0.0, 5.0, 1.0], &[10.0, 20.0, 3.0]),
            (&[-4.0, 8.0], &[6.0, 30.0]),
            (&[-99.0], &[99.0, 99.0]),
        ];
        assert_eq!(super::layout_bounds(rooms), Some((-4.0, 5.0, 10.0, 30.0)));
        assert_eq!(super::layout_bounds(std::iter::empty()), None);
    }

    fn rebuild(w: &World, plot_assist: bool) -> Vec<(u32, String, bool)> {
        rebuild_plot_destinations(w, plot_assist, &text)
    }

    /// 0x006F2153: with the PlotAssist option off there are no destination pins.
    #[test]
    fn rebuild_plot_destinations_is_empty_with_plot_assist_off() {
        let (mut w, area) = plot_world();
        let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
        assert_eq!(rebuild(&w, true), [(door, "t2".to_owned(), true)]);
        assert!(rebuild(&w, false).is_empty());
    }

    /// 0x006F219E: without a player there are no destination pins.
    #[test]
    fn rebuild_plot_destinations_is_empty_without_a_player() {
        let (mut w, area) = plot_world();
        w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
        let hero = w.hero();
        w.get_mut(hero).unwrap().kind = ObjectType::Placeable;
        w.remove_part::<crate::game::combat::CreatureData>(hero);
        assert!(rebuild(&w, true).is_empty());
    }

    /// 0x006F2453: an object is pinned only in the controlled creature's area; one with the tag elsewhere is not.
    #[test]
    fn rebuild_plot_destinations_pins_only_the_controlled_area() {
        let (mut w, area) = plot_world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        w.add(ObjectType::Placeable, "door", "door", elsewhere, Vec3::ZERO);
        w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
        assert_eq!(rebuild(&w, true), [(here, "t2".to_owned(), true)]);
    }

    /// 0x006F2449: an inactive object with the tag gets no pin.
    #[test]
    fn rebuild_plot_destinations_skips_an_inactive_object() {
        let (mut w, area) = plot_world();
        let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"]))];
        w.activity_mut(door).unwrap().active = false;
        assert!(rebuild(&w, true).is_empty());
    }

    /// 0x006F2482: every pinned object of a tag carries that tag's tooltip and mark; a tag no GUID of which is the
    /// active plot's root keeps the first GUID's name, unmarked.
    #[test]
    fn rebuild_plot_destinations_gives_each_pin_its_tags_tooltip_and_mark() {
        let (mut w, area) = plot_world();
        let a = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "door", "door", area, Vec3::ZERO);
        let c = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        w.plots_mut().journal.destinations = vec![
            ("chest".into(), guids(&["other"])),
            ("door".into(), guids(&["other", "sub"])),
        ];
        assert_eq!(
            rebuild(&w, true),
            [
                (c, "t4".to_owned(), false),
                // The tag index's order (`World::tagged`): the last registered first.
                (b, "t2".to_owned(), true),
                (a, "t2".to_owned(), true),
            ]
        );
    }

    /// 0x006F24E1: the tags are walked in the map's order, each tag's objects in the tag index's order, and an object
    /// of any kind with the tag is pinned (a waypoint as well as a placeable).
    #[test]
    fn rebuild_plot_destinations_walks_the_map_then_each_tags_objects() {
        let (mut w, area) = plot_world();
        let way = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        w.plots_mut().journal.destinations = vec![("door".into(), guids(&["quest"])), ("wp".into(), guids(&["other"]))];
        assert_eq!(
            rebuild(&w, true),
            [(door, "t2".to_owned(), true), (way, "t4".to_owned(), false)]
        );
    }

    /// 0x006F23F5 to 0x006F24CC: every object with the tag is pinned, whatever its kind, in the tag index's order (the
    /// newest registration of a tag first), one that fails a test skipped without ending the walk.
    #[test]
    fn rebuild_plot_destinations_pins_every_object_of_a_tag_in_the_index_order() {
        let (mut w, area) = plot_world();
        let first = w.add(ObjectType::Placeable, "mark", "mark", area, Vec3::ZERO);
        let off = w.add(ObjectType::Creature, "mark", "mark", area, Vec3::ZERO);
        let last = w.add(ObjectType::Waypoint, "mark", "mark", area, Vec3::ZERO);
        w.activity_mut(off).unwrap().active = false;
        w.plots_mut().journal.destinations = vec![("mark".into(), guids(&["quest"]))];
        assert_eq!(
            rebuild(&w, true),
            [(last, "t2".to_owned(), true), (first, "t2".to_owned(), true)]
        );
    }

    /// 0x006F213B: the list is emptied and built anew at each call, so a pin whose object went inactive or whose tag
    /// left the map is gone at the next, and the active mark follows the journal's active plot.
    #[test]
    fn rebuild_plot_destinations_builds_the_list_anew_each_call() {
        let (mut w, area) = plot_world();
        let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        w.plots_mut().journal.destinations =
            vec![("chest".into(), guids(&["quest"])), ("door".into(), guids(&["quest"]))];
        assert_eq!(
            rebuild(&w, true),
            [(chest, "t2".to_owned(), true), (door, "t2".to_owned(), true)]
        );
        w.activity_mut(chest).unwrap().active = false;
        w.plots_mut().journal.active_quest = "other".to_owned();
        assert_eq!(rebuild(&w, true), [(door, "t2".to_owned(), false)]);
        w.plots_mut().journal.destinations.clear();
        assert!(rebuild(&w, true).is_empty());
    }

    /// A 400 by 400 map, one world unit a pixel: x as it is, y from the top (400) down.
    fn batch_map() -> AreaMap {
        AreaMap {
            left: 0.0,
            right: 400.0,
            bottom: 0.0,
            top: 400.0,
            width: 1.0,
            height: 1.0,
            pixels: (400.0, 400.0),
            ..Default::default()
        }
    }

    /// The pivot (200, 200), which is pixel (200, 200).
    const PIVOT: (f32, f32) = (200.0, 200.0);

    /// The controlled hero at the pivot and a hostile it perceives 100 units (pixels) to the east, both in one area.
    fn batch_world() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.place_mut(hero).unwrap().position = Vec3::new(200.0, 200.0, 0.0);
        w.party_state_mut().selection.put(&[hero]);
        let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(300.0, 200.0, 0.0));
        w.standing_mut(foe).unwrap().allegiance.group = 1;
        w.creature_data_mut(hero).perception.insert(foe);
        // Tracked too, so it is listed whether or not the default world counts the hero a member.
        w.tracking_mut().tracked = vec![foe];
        (w, hero, foe)
    }

    fn build(w: &World, minimap: bool, dt: f32, shown: &mut HashMap<u32, Option<(f32, f32)>>) -> super::Built {
        update_shared_map_creatures(w, &batch_map(), (PIVOT, 37.0), dt, 1.0, minimap, shown)
    }

    /// 0x00610E70-0x00610E81: each call adds its dt to the accumulator as a float sum and stores it, so calls that send
    /// nothing gather, and the next send's step is all of them with its own dt.
    #[test]
    fn update_shared_map_creatures_0x00610d50_each_call_adds_its_dt_to_the_accumulator() {
        let mut sum = 0.0_f32;
        assert_eq!(shared_map_batch_due(&mut sum, 0.02, true), None);
        assert_eq!(sum, 0.02);
        assert_eq!(shared_map_batch_due(&mut sum, 0.03, true), None);
        assert_eq!(sum, 0.02_f32 + 0.03);
        assert_eq!(
            shared_map_batch_due(&mut sum, 0.25, false),
            Some(0.02_f32 + 0.03 + 0.25)
        );
    }

    /// 0x00610E70-0x00610E97: the Minimap scene's call adds its dt and goes on only at a sum of at least 1/15 s; below
    /// it, or with a NaN sum, nothing is sent and the sum is kept.
    #[test]
    fn update_shared_map_creatures_0x00610d50_minimap_waits_for_its_period_and_keeps_the_sum() {
        let mut sum = 0.0;
        assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
        assert_eq!(sum, 0.05);
        assert_eq!(
            shared_map_batch_due(&mut sum, MINIMAP_PERIOD, true),
            Some(0.05 + MINIMAP_PERIOD)
        );
        assert_eq!(sum, 0.0);
        let mut nan = f32::NAN;
        assert_eq!(shared_map_batch_due(&mut nan, 1.0, true), None);
        assert!(nan.is_nan());
        let mut at = 0.0;
        assert_eq!(
            shared_map_batch_due(&mut at, MINIMAP_PERIOD, true),
            Some(MINIMAP_PERIOD)
        );
    }

    /// 0x00610E94: any scene but the Minimap goes on at every call, whatever the sum: the full map's show with -1 s
    /// too.
    #[test]
    fn update_shared_map_creatures_0x00610d50_the_full_map_goes_on_at_every_call() {
        let mut sum = 0.0;
        assert_eq!(shared_map_batch_due(&mut sum, 0.001, false), Some(0.001));
        assert_eq!(shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false), Some(-1.0));
        let mut nan = f32::NAN;
        assert!(shared_map_batch_due(&mut nan, 0.0, false).is_some());
    }

    /// 0x006114C6: the sum is zeroed after a send whichever scene sent, so a full map's send restarts the minimap's
    /// wait.
    #[test]
    fn update_shared_map_creatures_0x00610d50_a_send_zeroes_the_shared_sum() {
        let mut sum = 0.0;
        assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
        assert!(shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false).is_some());
        assert_eq!(sum, 0.0);
        assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
        let mut sum = 0.0;
        assert!(shared_map_batch_due(&mut sum, 0.1, true).is_some());
        assert_eq!(sum, 0.0);
    }

    /// 0x0061108F: the icons step by +0x158 with this call's dt in it. The full map's show passes -1, a negative step:
    /// the icon is drawn at the creature's own place and its followed place is left as it was.
    #[test]
    fn update_shared_map_creatures_0x00610d50_icons_step_by_the_sum_and_the_shows_minus_one_leaves_them() {
        let (w, _, foe) = batch_world();
        let mut sum = 0.03;
        let step = shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false).unwrap();
        assert_eq!(step, 0.03 + MAP_ON_SHOW_DT);
        let mut shown = HashMap::from([(foe, Some((299.0, 200.0)))]);
        let b = build(&w, false, step, &mut shown);
        assert_eq!(&b.positions[3..5], &[300.0, 200.0]);
        assert_eq!(shown[&foe], Some((299.0, 200.0)));
        // A positive step moves the icon from its followed place toward the real one, not onto it.
        let b = build(&w, false, 0.01, &mut shown);
        assert!(b.positions[3] > 299.0 && b.positions[3] < 300.0);
        assert_eq!(shown[&foe], Some((b.positions[3], 200.0)));
    }

    /// 0x00610F29-0x00611022: element 0 is the camera: id 0, flags 0 (no inside flag), the pivot's map place and the
    /// orientation given, on either scene.
    #[test]
    fn update_shared_map_creatures_0x00610d50_element_zero_is_the_camera() {
        let (w, _, _) = batch_world();
        for minimap in [true, false] {
            let b = build(&w, minimap, 0.0, &mut HashMap::new());
            assert_eq!(b.ids[0], 0);
            assert_eq!(b.flags[0], 0);
            assert_eq!(&b.positions[..3], &[200.0, 200.0, 37.0]);
        }
    }

    /// 0x006110BB-0x0061110A: the Minimap scene clamps with radius 73, so a creature 100 pixels out is put on the rim
    /// with its arrow's heading; any other scene passes 0, so the same creature stays where it is with turn 0.
    #[test]
    fn update_shared_map_creatures_0x00610d50_only_the_minimap_puts_creatures_on_its_rim() {
        let (w, _, _) = batch_world();
        let mini = build(&w, true, 0.0, &mut HashMap::new());
        let ((rx, ry, heading), inside) = clamp_to_map_radius((300.0, 200.0), PIVOT, 1.0, MINIMAP_RADIUS);
        assert!(!inside);
        assert_eq!(&mini.positions[3..6], &[rx, ry, heading]);
        assert_eq!(rx, 200.0 + MINIMAP_RADIUS);
        assert!((heading - 90.0).abs() < 1e-4);
        let full = build(&w, false, 0.0, &mut HashMap::new());
        assert_eq!(&full.positions[3..6], &[300.0, 200.0, 0.0]);
    }

    /// 0x00611201-0x00611234: a creature's flags are `GetMinimapFlags`, plus 0x10 when it is inside the rim: the
    /// hostile on the minimap's rim gets none, on the full map it does, and the hero at the pivot gets it on both.
    #[test]
    fn update_shared_map_creatures_0x00610d50_flags_add_the_inside_bit_inside_the_rim() {
        let (w, hero, foe) = batch_world();
        let (foe_flags, hero_flags) = (
            crate::world::creature::minimap::get_minimap_flags(&w, foe, hero),
            crate::world::creature::minimap::get_minimap_flags(&w, hero, hero),
        );
        let mini = build(&w, true, 0.0, &mut HashMap::new());
        assert_eq!(mini.ids[1..], [foe as i32, hero as i32]);
        assert_eq!(mini.flags[1..], [foe_flags, hero_flags + MINIMAP_INSIDE]);
        let full = build(&w, false, 0.0, &mut HashMap::new());
        assert_eq!(
            full.flags[1..],
            [foe_flags + MINIMAP_INSIDE, hero_flags + MINIMAP_INSIDE]
        );
    }

    /// 0x0072F49C-0x0072F4AF: the show builds the full map's batch with -1.0 (0x00AE2E00). The full map is always due,
    /// so whatever the minimap had gathered is spent and the sum ends at 0; the step is negative, so each icon is at
    /// its creature's own place, inside (no rim on the full map), and its followed place is left as it was.
    #[test]
    fn gui_map_on_show_0x0072f410_sends_the_full_map_once_with_minus_one() {
        let (w, hero, foe) = batch_world();
        let mut sum = 0.0;
        assert_eq!(shared_map_batch_due(&mut sum, 0.05, true), None);
        let step = shared_map_batch_due(&mut sum, MAP_ON_SHOW_DT, false).expect("the full map is always due");
        assert_eq!(sum, 0.0);
        assert!(step < 0.0);
        let mut shown = HashMap::from([(foe, Some((250.0, 200.0)))]);
        let b = build(&w, false, step, &mut shown);
        assert_eq!(b.ids, [0, foe as i32, hero as i32]);
        assert_eq!(&b.positions[3..6], &[300.0, 200.0, 0.0]);
        assert_eq!(shown[&foe], Some((250.0, 200.0)));
        assert_eq!(
            b.flags[1],
            crate::world::creature::minimap::get_minimap_flags(&w, foe, hero) + MINIMAP_INSIDE
        );
    }

    /// 0x0072F4C4: the show sets each pinned object's `MapNoteVisible` from the explored cells
    /// (`UpdateMapNoteVisibility` 0x007C9E30): a note by an explored cell is visible, one far from any is not, and a
    /// plot destination with PlotAssist above [`PLOT_ASSIST_DESTINATIONS_SHOWN`] is visible without the test.
    #[test]
    fn gui_map_on_show_0x0072f410_updates_the_notes_visibility_from_the_explored_cells() {
        use crate::gui::panels::fog::{Grid, PLOT_ASSIST_DESTINATIONS_SHOWN};
        let (mut w, hero, _) = batch_world();
        let area = w.place(hero).unwrap().area;
        let near = w.add(ObjectType::Waypoint, "n", "n", area, Vec3::new(100.0, 100.0, 0.0));
        let far = w.add(ObjectType::Waypoint, "f", "f", area, Vec3::new(380.0, 380.0, 0.0));
        let mut grid = Grid::new(0.0, 0.0, 400.0, 400.0);
        grid.mark_position(100.0, 100.0);
        let v = grid.update_map_note_visibility(&w, &[near, far], &[], &[], PLOT_ASSIST_DESTINATIONS_SHOWN);
        assert!(v[&near]);
        assert!(!v[&far]);
        let v = grid.update_map_note_visibility(&w, &[], &[], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
        assert!(v[&far]);
    }

    /// 0x006112B2: one element per listed creature plus the camera, three floats each, in the list's order.
    #[test]
    fn update_shared_map_creatures_0x00610d50_one_element_per_creature_and_the_camera() {
        let (w, hero, foe) = batch_world();
        let b = build(&w, true, 0.0, &mut HashMap::new());
        assert_eq!(b.ids, [0, foe as i32, hero as i32]);
        assert_eq!(b.flags.len(), b.ids.len());
        assert_eq!(b.positions.len(), 3 * b.ids.len());
        assert_eq!(&b.positions[6..8], &[200.0, 200.0]);
    }
}

#[cfg(test)]
mod area_load_minimap_tests {
    use super::{AreaMap, MINIMAP_RESREF_CHARS, MiniMapInfo, area_load_minimap};
    use crate::world::pool::RESREF_LEN;
    use std::cell::Cell;

    const COORDS: [f32; 3] = [0.75, 0.5, 1.0];
    const LOWER_LEFT: [f32; 3] = [-8.0, 32.0, 0.0];
    const UPPER_RIGHT: [f32; 3] = [256.0, 249.0, 0.0];

    fn info<'a>(c: &'a [f32], lo: &'a [f32], hi: &'a [f32]) -> MiniMapInfo<'a> {
        MiniMapInfo {
            texture_coords: c,
            lower_left: lo,
            upper_right: hi,
        }
    }

    fn with_file(layout: &str, mmi: MiniMapInfo, has: bool) -> AreaMap {
        area_load_minimap(layout, "area01", Some(mmi), |_| has, || Some((1.0, 2.0, 3.0, 4.0))).unwrap()
    }

    /// 0x0068B6B0 / 0x0068B702, set at 0x0068B788 to 0x0068B7E0: the corners are 0xC42 (left, bottom) and 0xC43
    /// (right, top).
    #[test]
    fn load_0x0068b1b0_takes_the_corners_from_the_mmi() {
        let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), true);
        assert_eq!((m.left, m.bottom, m.right, m.top), (-8.0, 32.0, 256.0, 249.0));
    }

    /// The FLDZ defaults (0x0068B680, 0x0068B6DE): an absent corner field reads 0, and the file is still taken: the
    /// layout's bounds are not asked for.
    #[test]
    fn load_0x0068b1b0_an_absent_corner_reads_zero() {
        let asked = Cell::new(false);
        let m = area_load_minimap(
            "lvl",
            "area01",
            Some(info(&COORDS, &[], &UPPER_RIGHT)),
            |_| true,
            || {
                asked.set(true);
                Some((1.0, 2.0, 3.0, 4.0))
            },
        )
        .unwrap();
        assert_eq!((m.left, m.bottom), (0.0, 0.0));
        assert_eq!((m.right, m.top), (256.0, 249.0));
        assert!(
            !asked.get(),
            "0x0068B664 jumps to the bounds at 0x0068B94E only without the file"
        );
        let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &[]), true);
        assert_eq!((m.right, m.top), (0.0, 0.0));
    }

    /// 0x0068B7E8 / 0x0068B804: the part of the picture filled is 0xC41; FLD1 (0x0068B733) where it is absent.
    #[test]
    fn load_0x0068b1b0_takes_the_texture_coords_or_one() {
        let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), true);
        assert_eq!((m.width, m.height), (0.75, 0.5));
        let m = with_file("lvl", info(&[], &LOWER_LEFT, &UPPER_RIGHT), true);
        assert_eq!((m.width, m.height), (1.0, 1.0));
    }

    /// 0x0068B822 to 0x0068B8BA: the lowered layout with `_mmap_ph`, asked as `<that>.dds` of the resources.
    #[test]
    fn load_0x0068b1b0_takes_the_placeholder_picture_where_it_is() {
        let asked = Cell::new(String::new());
        let m = area_load_minimap(
            "Lvl_A",
            "area01",
            Some(info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT)),
            |name| {
                asked.set(name.to_owned());
                name == "lvl_a_mmap_ph.dds"
            },
            || None,
        )
        .unwrap();
        assert_eq!(m.texture, "lvl_a_mmap_ph");
        assert_eq!(asked.take(), "lvl_a_mmap_ph.dds");
    }

    /// 0x0068B8DF to 0x0068B92C: with no `_mmap_ph.dds`, the lowered layout with `_mmap`, not tested for itself.
    #[test]
    fn load_0x0068b1b0_falls_back_to_the_mmap_picture() {
        let m = with_file("Lvl_A", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), false);
        assert_eq!(m.texture, "lvl_a_mmap");
    }

    /// 0x0068B94E to 0x0068B9DB: with no `_mmi.gff` the corners are the layout's bounds, the whole picture filled (the
    /// 1s of 0x0068B5EE / 0x0068B605).
    #[test]
    fn load_0x0068b1b0_without_the_mmi_takes_the_layouts_bounds() {
        let m = area_load_minimap("lvl", "area01", None, |_| true, || Some((1.0, 2.0, 3.0, 4.0))).unwrap();
        assert_eq!((m.left, m.bottom, m.right, m.top), (1.0, 2.0, 3.0, 4.0));
        assert_eq!((m.width, m.height), (1.0, 1.0));
    }

    /// 0x0068BA42 to 0x0068BA91: with no `_mmi.gff` the picture is `minimap_` and the resref's first six characters
    /// (`Left(6)`); a shorter resref whole.
    #[test]
    fn load_0x0068b1b0_without_the_mmi_names_minimap_and_six_of_the_resref() {
        let bounds = || Some((1.0, 2.0, 3.0, 4.0));
        let m = area_load_minimap("lvl", "den02ar_market", None, |_| true, bounds).unwrap();
        assert_eq!(m.texture, "minimap_den02a");
        assert_eq!(m.texture.len(), "minimap_".len() + MINIMAP_RESREF_CHARS);
        let m = area_load_minimap("lvl", "ab", None, |_| true, bounds).unwrap();
        assert_eq!(m.texture, "minimap_ab");
    }

    /// 0x0068B9DD to 0x0068BA14: with no `_mmi.gff`, Area.ResRef (+0x480) is the area's resref, whole.
    #[test]
    fn load_0x0068b1b0_without_the_mmi_sets_the_resref() {
        let m = area_load_minimap("lvl", "den02ar_market", None, |_| true, || Some((1.0, 2.0, 3.0, 4.0))).unwrap();
        assert_eq!(m.resref, "den02ar_market");
    }

    /// The store at 0x0068BA14 is the only one of +0x480, on the path without the file: with the file it stays empty.
    #[test]
    fn load_0x0068b1b0_with_the_mmi_leaves_the_resref_empty() {
        let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), true);
        assert_eq!(m.resref, "");
        let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), false);
        assert_eq!(m.resref, "");
    }

    /// `ResRef::ToCString` (0x00A29F40, called at 0x0068B9E3 and 0x0068BA30) gives the CResRef's text: lower case, at
    /// most `RESREF_LEN` characters, for the picture's name and for Area.ResRef both.
    #[test]
    fn load_0x0068b1b0_reads_the_resref_as_a_cresref() {
        let bounds = || Some((1.0, 2.0, 3.0, 4.0));
        let m = area_load_minimap("lvl", "Den02AR_Market", None, |_| true, bounds).unwrap();
        assert_eq!(m.texture, "minimap_den02a");
        assert_eq!(m.resref, "den02ar_market");
        let long = "A".repeat(RESREF_LEN + 5);
        let m = area_load_minimap("lvl", &long, None, |_| true, bounds).unwrap();
        assert_eq!(m.resref, "a".repeat(RESREF_LEN));
    }

    /// The movies read the load's attributes through the tree: `Area.ResRef` and `Area.Minimap` are the map's own.
    #[test]
    fn load_0x0068b1b0_the_tree_answers_the_resref_and_picture() {
        let mut t = crate::gui::tree::Tree::default();
        t.mapview.map = area_load_minimap("lvl", "area01", None, |_| true, || Some((1.0, 2.0, 3.0, 4.0))).unwrap();
        assert_eq!(t.get("Area.ResRef").as_deref(), Some("area01"));
        assert_eq!(t.get("Area.Minimap").as_deref(), Some("minimap_area01"));
    }
}
