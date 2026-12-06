//! The area map and the world map (issue #19): the game's own `map`, `minimap` and `worldmap` movies over what the world holds.
//!
//! **The area map.** The movie loads the picture `Area.Minimap` names (`<layout>_mmap_ph`, else `<layout>_mmap`, a texture of the level's own archive; core's `area_load_minimap`)
//! and places everything in the picture's own pixels: the engine converts each creature's place to them (DAOLib dev/GUI.md,
//! "Minimap and world map": `SharedLibrary.SharedMap.BatchCreatureIDs`, `...BatchCreaturePositionsOrientations` (the first
//! three the camera's, then three a creature), `...BatchCreatureFlags`, then the movie's update call), from the world rectangle
//! the level's layout gives (`Area.MinimapLeft`, `Right`, `Top`, `Bottom`; core's `LevelLayout::minimap*`) and the part of the
//! picture it fills (`Area.MinimapWidth`, `Height`: the layout's texture coordinates, 3137).
//!
//! The movie sets `blendMode = "alpha"` on the picture inside a clip that is no layer, which Ruffle dropped (the picture never
//! showed); our Ruffle fork draws it normally there. The movie then blends the picture with `mapmask`, a picture the engine makes
//! of what the party has explored (no file has it): fog.rs keeps that record and paints it, and it is registered under its name
//! for atlas.rs to find. The same module's grid says which of the area's plot givers, plot destinations and map notes show
//! (`MapNoteVisible`), and [`pins`] builds those three lists the movie observes.
//!
//! **The world map.** The movie shows core's record (`world::worldmap`) as `panels::world_map::WorldMapView` gives it, its
//! picture the row of worldmaps (table 171) names; its messages and the journey's leg each frame are core's too
//! (`panels::world_map`), this file only carrying them between the movie and the world.

use crate::conversation::dialogue::talks::Talks;
use crate::save::savegame::SaveTree;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::{Install, LevelName};
use bevy::prelude::*;
use daolib_sys::Gff4;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::fog::{Grid, compose};
use paragon_data::tables::Tables;
use paragon_formats::template::Template;
use paragon_gui::atlas::decode_dds;
use paragon_gui::gfx::Image;
use std::collections::HashMap;

use paragon_core::gui::panels::map::{
    AreaMap, Built, DestinationView, MAP_ON_SHOW_DT, MMI_LOWER_LEFT, MMI_TEXTURE_COORDS, MMI_UPPER_RIGHT, MapObject,
    MapView, MiniMapInfo, NoteView, area_load_minimap, camera_orientation, shared_map_batch_due,
    update_shared_map_creatures,
};
use paragon_core::gui::panels::world_map::{TravelPoll, WorldMapView};
use paragon_core::world::worldmap::maps::map_image_name;

/// A level's map as the area's load sets it (core's `area_load_minimap`, `CCArea::Load` 0x0068B1B0): the level's
/// `<layout>_mmi.gff` read, or the layout's bounds where it has none, and the picture's size read from the texture chosen
/// (0 by 0 where the install has no such picture).
fn area_map(install: &daolib_sys::Index, layout: &str, resref: &str) -> Option<AreaMap> {
    let mmi = install
        .read(&format!("{layout}_mmi.gff"))
        .ok()
        .and_then(|b| Gff4::parse(&b).ok());
    let root = mmi.as_ref().and_then(|f| f.root());
    let fields = root.as_ref().map(|r| {
        (
            r.floats(MMI_TEXTURE_COORDS),
            r.floats(MMI_LOWER_LEFT),
            r.floats(MMI_UPPER_RIGHT),
        )
    });
    let info = fields.as_ref().map(|(c, lo, hi)| MiniMapInfo {
        texture_coords: c,
        lower_left: lo,
        upper_right: hi,
    });
    // The layout's bounds: the union of its rooms' boxes in the .arl (3016 the rooms, 3140 and 3141 a room's corners).
    let bounds = || {
        let bytes = install.read(&format!("{layout}.arl")).ok()?;
        let file = Gff4::parse(&bytes).ok()?;
        let root = file.root()?;
        let (mut left, mut bottom, mut right, mut top) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for room in root.list(3016) {
            let (lo, hi) = (room.floats(3140), room.floats(3141));
            if let (Some(a), Some(b), Some(c), Some(d)) = (lo.first(), lo.get(1), hi.first(), hi.get(1)) {
                left = left.min(*a);
                bottom = bottom.min(*b);
                right = right.max(*c);
                top = top.max(*d);
            }
        }
        (left <= right).then_some((left, bottom, right, top))
    };
    let mut map = area_load_minimap(layout, resref, info, |name| install.has(name), bounds)?;
    // The load sets the map whether or not its picture is there (no test of it but the `_mmap_ph` one): a picture not
    // found leaves the map without a size.
    let size = install
        .read(&format!("{}.dds", map.texture))
        .ok()
        .and_then(|d| {
            let h = u32::from_le_bytes(d.get(12..16)?.try_into().ok()?);
            let w = u32::from_le_bytes(d.get(16..20)?.try_into().ok()?);
            Some((w as f32, h as f32))
        })
        .unwrap_or_default();
    debug!(
        "map: {layout}: [{}, {}] to [{}, {}], picture {size:?}",
        map.left, map.bottom, map.right, map.top
    );
    map.pixels = (size.0 * map.width, size.1 * map.height);
    Some(map)
}

/// The explored grid of the player's area, which the map's fog is made of (fog.rs), and what is made of it.
#[derive(Default)]
pub struct Fog {
    tag: String,
    layout: String,
    grid: Option<Grid>,
    /// Counts the grid's changes (and its being made anew), which the mask is painted again for.
    version: u64,
    painted: Option<(String, u64)>,
    /// Whether the mask given is the picture through the explored ground.
    fogged: bool,
    /// The brush's alpha, its width and height, read once.
    brush: Option<Option<(Vec<u8>, usize, usize)>>,
    /// The map's picture, decoded once for the texture it was read for.
    picture: Option<(String, Option<Image>)>,
    /// Object names by template, as the talk table gives them.
    names: HashMap<String, String>,
}

impl Fog {
    /// The grid of an area, made as the exe's area load makes it (0x0068BB75 to 0x0068BDC0): taken from what the area kept
    /// (this session's or the save tree's) when it is as big as the grid, the areas `LinkAreaMiniMaps` joined OR-ed in.
    fn make(world: &paragon_core::world::World, tree: Option<&SaveTree>, tag: &str, map: &AreaMap) -> Option<Grid> {
        if !(map.right > map.left && map.top > map.bottom) {
            return None;
        }
        let mut grid = Grid::new(map.left, map.bottom, map.right, map.top);
        let kept = |tag: &str| -> Vec<u8> {
            world
                .interface()
                .explored
                .get(tag)
                .cloned()
                .or_else(|| tree.and_then(|t| t.area(tag)).map(|a| a.explored))
                .unwrap_or_default()
        };
        grid.load(&kept(tag));
        for (a, b) in &world.interface().minimap_links {
            // The pairs keep the script's case; the area tags are matched without it, as an area's name is everywhere else.
            let other = if a.eq_ignore_ascii_case(tag) {
                b
            } else if b.eq_ignore_ascii_case(tag) {
                a
            } else {
                continue;
            };
            grid.merge(&kept(other));
        }
        Some(grid)
    }
}

/// What the batch builder keeps between frames.
#[derive(Default)]
pub struct Batch {
    /// The area's `North`, by its tag.
    north: Option<(String, i32)>,
    /// The GUI system's accumulator (+0x158, core's `shared_map_batch_due`).
    since: f32,
    /// The last batch built for each map scene, and the count of builds.
    minimap: Built,
    map: Built,
    serial: u64,
    /// Whether the full map was up last frame: its batch is built when it is shown (`GUIMap::OnShow` 0x0072F410).
    map_was_up: bool,
}

/// What [`map_view`] read for the rules, which [`world_map_view`] writes: the area whose map a script revealed, the area's
/// explored cells where they changed, the creatures' icons as a batch moved them, the world's random streams as the mask's
/// stamps left them (each stamp reseeds and draws the CRT stream, core's `stamp_angle`), the pins' `MapNoteVisible` as the
/// full map's show set them, and whether a map screen is up.
#[derive(Default)]
pub struct MapViewTold {
    revealed: Option<u32>,
    explored: Option<(String, Vec<u8>)>,
    icons: Option<std::collections::HashMap<u32, Option<(f32, f32)>>>,
    random: Option<paragon_core::random::Randoms>,
    /// Each pinned object's `MapNoteVisible` as the full map's show worked it out (`GUIMap::OnShow` 0x0072F410).
    notes_visible: Option<HashMap<u32, bool>>,
    screens_up: bool,
}

/// The map views, made each frame while a map movie is up (and the area's map when the level changes). The rules are read
/// here; what the frame changes of them is answered for [`world_map_view`], which writes it after, in the same order.
pub fn map_view(
    tree: Res<SharedTree>,
    world: &World,
    install: Res<Install>,
    talks: Res<Talks>,
    level: Option<Res<LevelName>>,
    saves: Option<Res<SaveTree>>,
    registered: Res<crate::ui::portrait::Registered>,
    mut cache: Local<Option<(String, String, Option<AreaMap>)>>,
    mut fog: Local<Fog>,
    (camera, time, mut batch): (Option<Res<crate::camera::GameCamera>>, Res<Time<Real>>, Local<Batch>),
) -> MapViewTold {
    let world = rules::rules(world);
    let mut told = MapViewTold::default();
    let (screens_up, map_up, front_end, plot_assist, plot_assist_level) = {
        let t = tree.0.lock().unwrap();
        let plot_assist = t.options.get(&["GameOptions", "PlotAssist"]);
        (
            t.up(Screen::Map) || t.up(Screen::WorldMap),
            t.up(Screen::Map),
            t.front_end,
            plot_assist.as_deref() != Some("0"),
            plot_assist.and_then(|v| v.parse::<i32>().ok()).unwrap_or(1),
        )
    };
    if front_end != 2 {
        return told;
    }
    let layout = level.map(|l| l.0.clone()).unwrap_or_default();
    if layout.is_empty() {
        return told;
    }
    let hero = world.place(world.hero());
    let hero_area = hero.and_then(|h| world.get(h.area));
    // The area's resref (+0x80), which names the map's picture where the level has no `_mmi.gff`.
    let resref = hero_area.map(|a| a.resref.clone()).unwrap_or_default();
    if cache
        .as_ref()
        .is_none_or(|(l, r, m)| *l != layout || *r != resref || m.is_none())
    {
        let map = area_map(&install.0, &layout, &resref);
        *cache = Some((layout.clone(), resref.clone(), map));
    }
    let map = cache.as_ref().and_then(|(_, _, m)| m.clone()).unwrap_or_default();
    // The fog: the grid of the player's area, the cell of the controlled creature marked as it changes (0x007C9D20).
    let tag = hero_area.map(|a| a.tag.to_ascii_lowercase()).unwrap_or_default();
    if !tag.is_empty() && (fog.tag != tag || fog.layout != layout || fog.grid.is_none() && !map.texture.is_empty()) {
        fog.grid = Fog::make(world, saves.as_deref(), &tag, &map);
        fog.tag = tag.clone();
        fog.layout = layout.clone();
        fog.version += 1;
    }
    let area = hero.map(|h| h.area);
    if let Some(grid) = fog.grid.as_mut() {
        // Only the controlled creature marks, and only its own area's map (core's `marking_place`).
        let place = area.and_then(|a| paragon_core::gui::panels::fog::marking_place(world, a));
        // RevealCurrentMap (0x00665030) asked for the area: every byte of its grid 0xFF. The ask is taken by
        // [`world_map_view`].
        let revealed = area.filter(|a| world.interface().revealed_maps.contains(a));
        if revealed.is_some() {
            told.revealed = revealed;
            grid.set_all(true);
        }
        // The cell the creature stands in as the area becomes the current one, and as it changes: kept by
        // [`world_map_view`].
        if revealed.is_some()
            || place.is_some_and(|(x, y)| grid.mark_position(x, y))
            || !world.interface().explored.contains_key(&tag) && grid.any()
        {
            told.explored = Some((tag.clone(), grid.bytes().to_vec()));
            fog.version += 1;
        }
    }
    let mut fogged = fog.fogged;
    // The mask, painted again while the full map is up and what it is made of has changed (the exe does it at each update).
    if map_up && fog.painted != Some((tag.clone(), fog.version)) {
        fog.painted = Some((tag.clone(), fog.version));
        if fog.brush.is_none() {
            fog.brush = Some(
                install
                    .0
                    .read("mapvisbrush.dds")
                    .ok()
                    .and_then(|b| decode_dds(&b))
                    .map(|i| {
                        (
                            i.rgba.chunks(4).map(|p| p[3]).collect(),
                            i.width as usize,
                            i.height as usize,
                        )
                    }),
            );
        }
        // The stamps draw the world's CRT stream (`StampBrush` 0x0072F040's `srand` and `rand`): a copy of the streams, which
        // [`world_map_view`] gives back to the world in the same system's run, nothing drawing between.
        let mut random = *world.random();
        let mask = match (&fog.grid, fog.brush.as_ref().and_then(Option::as_ref)) {
            (Some(grid), Some((alpha, w, h))) => Some(grid.mask(alpha, *w, *h, &mut random)),
            _ => None,
        };
        told.random = mask.is_some().then_some(random);
        if fog.picture.as_ref().is_none_or(|(t, _)| *t != map.texture) {
            let image = install
                .0
                .read(&format!("{}.dds", map.texture))
                .ok()
                .and_then(|b| decode_dds(&b));
            fog.picture = Some((map.texture.clone(), image));
        }
        // The picture through the mask, which is what the movie's clip for the mask is given (fog.rs, `compose`).
        let shown = match (&mask, fog.picture.as_ref().and_then(|(_, i)| i.as_ref())) {
            (Some(mask), Some(picture)) => {
                let (cw, ch) = (
                    (picture.width as f32 * map.width).round().max(1.0) as usize,
                    (picture.height as f32 * map.height).round().max(1.0) as usize,
                );
                Some(Image {
                    width: cw as u32,
                    height: ch as u32,
                    rgba: compose(
                        mask,
                        &picture.rgba,
                        picture.width as usize,
                        picture.height as usize,
                        cw,
                        ch,
                    ),
                })
            }
            _ => None,
        };
        fogged = shown.is_some();
        match shown {
            Some(image) => {
                debug!(
                    "map mask painted for {tag}: {} cells",
                    fog.grid.as_ref().map_or(0, |g| g.count())
                );
                if let Some(path) = std::env::var_os("PARAGON_MASK_DUMP") {
                    let _ = std::fs::write(path, image.png());
                }
                registered.0.lock().unwrap().insert("mapmask".into(), image);
            }
            None => _ = registered.0.lock().unwrap().remove("mapmask"),
        }
    }
    fog.fogged = fogged;
    let (hx, hy) = hero.map_or((0.0, 0.0), |h| (h.position.x, h.position.y));
    // The area's `North` (`CCArea::ReadAreaFields` 0x00682A70 reads it from the .are), read once for each area.
    if batch.north.as_ref().is_none_or(|(t, _)| *t != tag) {
        let north = install
            .0
            .read(&format!("{tag}.are"))
            .ok()
            .and_then(|b| daolib_sys::Area::parse(&b).ok())
            .map_or(0, |a| a.north);
        batch.north = Some((tag.clone(), north));
    }
    let north = batch.north.as_ref().map_or(0, |(_, n)| *n);
    // The pivot and the turn the camera icon is given: the explore camera's focus and the way it looks
    // (`UpdateSharedMapCreatures` 0x00610D50: `s_cameraPivotPosition` and `s_cameraOrientationY`, set by `UpdateCamera`
    // 0x0070B6C0). With no explore camera (a level shown alone) the hero's place and no turn.
    let (pivot, look) = camera
        .as_deref()
        .and_then(|c| {
            c.eye_and_focus()
                .map(|(_, focus)| ((focus.x, focus.y), camera_orientation(c.yaw())))
        })
        .unwrap_or(((hx, hy), 0.0));
    // `UpdateSharedMapCreatures` (0x00610D50) is called for the minimap each frame (`CCParty::UpdateHostileIndicators`
    // 0x00633E10) and for the full map when it is shown (`GUIMap::OnShow` 0x0072F410, with -1 s), on the one accumulator.
    let shown_now = map_up && !batch.map_was_up;
    batch.map_was_up = map_up;
    let scale = tree.0.lock().unwrap().minimap_scale;
    for (minimap, dt) in [(true, time.delta_secs()), (false, MAP_ON_SHOW_DT)] {
        if !minimap && !shown_now {
            continue;
        }
        let Some(step) = shared_map_batch_due(&mut batch.since, dt, minimap) else {
            continue;
        };
        // The icons' places are the creatures' (`MapIcon`, +0xD10), the build's from the last build of the frame or
        // else the world's, kept by [`world_map_view`]: the build reads no icon of the world's.
        let icons = told.icons.get_or_insert_with(|| world.map_icons());
        let mut built = update_shared_map_creatures(world, &map, (pivot, look), step, scale, minimap, icons);
        batch.serial += 1;
        built.serial = batch.serial;
        if minimap {
            batch.minimap = built;
        } else {
            batch.map = built;
        }
    }
    let Fog { grid, names, .. } = &mut *fog;
    let ((givers, destinations, notes), notes_visible) = pins(
        world,
        area,
        &install.0,
        &talks,
        (plot_assist, plot_assist_level),
        grid.as_ref().filter(|_| shown_now),
        names,
    );
    told.notes_visible = notes_visible;
    let view = MapView {
        map,
        north,
        pivot,
        minimap_batch: batch.minimap.clone(),
        map_batch: batch.map.clone(),
        givers,
        destinations,
        notes,
        fogged: fog.fogged,
    };
    let mut t = tree.0.lock().unwrap();
    if t.mapview != view {
        t.mapview = view;
    }
    told.screens_up = screens_up;
    told
}

/// What [`map_view`] read of the rules kept in them, in the order it was made (the area's reveal taken, its explored cells,
/// the icons), then, while a map screen is up, the world map: the pins of the map the party's area is on (else the wide
/// open world), their states as kept.
pub fn world_map_view(
    In(told): In<MapViewTold>,
    tree: Res<SharedTree>,
    (objects, mut map_icons, mut standing): (
        Res<paragon_core::world::state::object_table::Objects>,
        Query<&mut paragon_core::world::creature::minimap::MapIcon>,
        Query<&mut paragon_core::world::state::standing::Standing>,
    ),
    mut interface: ResMut<paragon_core::gui::Interface>,
    mut world_map: ResMut<paragon_core::world::worldmap::WorldMap>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut streams: ResMut<paragon_core::random::Randoms>,
) {
    if let Some(random) = told.random {
        *streams = random;
    }
    if let Some(area) = told.revealed {
        interface.revealed_maps.retain(|a| *a != area);
    }
    if let Some((tag, cells)) = told.explored {
        interface.explored.insert(tag, cells);
    }
    // The minimap's own state, kept on the creatures.
    if let Some(icons) = told.icons {
        for (id, at) in icons {
            if let Some(mut icon) = objects.entity(id).and_then(|e| map_icons.get_mut(e).ok()) {
                icon.0 = at;
            }
        }
    }
    // `SetMapNoteVisible` (0x00697970) on each pinned object, as the full map's show worked it out.
    for (id, visible) in told.notes_visible.into_iter().flatten() {
        if let Some(mut s) = objects.entity(id).and_then(|e| standing.get_mut(e).ok()) {
            s.map_marker.map_note_visible = visible;
        }
    }
    if !told.screens_up {
        return;
    }
    let mut t = tree.0.lock().unwrap();
    // The primary map the scripts set (`SetWorldMapPrimary`), its pins as the script world keeps them; its picture the
    // `Map` text of its row of worldmaps (`MapObject::LoadFromResource`, CALL 0x00701B2A).
    let text = |id: u32| talks.string(id).unwrap_or_default();
    let resource = |kind: i32| {
        let rows = install.0.worksheet_rows(171).unwrap_or_default();
        rows.iter()
            .copied()
            .find(|r| *r == kind)
            .and_then(|r| install.0.worksheet_cell(171, r, "Map").ok()?.text().map(str::to_owned))
            .map(|n| map_image_name(&n, &daolib_sys::language(), |file| install.0.has(file)))
            .unwrap_or_default()
    };
    // What the movie wrote: a pin's RecentlyActivated, kept on the pin (it clears it once the flash is shown).
    paragon_core::gui::panels::world_map::take_recently_activated(&mut t, &mut world_map);
    if let Some(view) = WorldMapView::of(&world_map, &text, resource)
        && t.worldmap != view
    {
        t.worldmap = view;
    }
}

/// A creature's name as the party's screens show it (`.ObjectID.Name`): the scripts' (SetName), else its template's (.utc
/// LocName, a string reference), else its tag.
pub(crate) fn creature_name(
    install: &daolib_sys::Index,
    talks: &Talks,
    o: &paragon_core::world::state::object::Object,
) -> String {
    o.name
        .text
        .clone()
        .or_else(|| {
            let bytes = install.read(&format!("{}.utc", o.resref)).ok()?;
            talks.text_of(Template::parse(&bytes).ok()?.creature().loc_name())
        })
        .unwrap_or_else(|| o.tag.clone())
}

/// An object's name as the map shows it: what a script named it, its template's, else its tag.
pub(crate) fn object_name(
    w: &paragon_core::world::World,
    o: &paragon_core::world::state::object::Object,
    install: &daolib_sys::Index,
    talks: &Talks,
    names: &mut HashMap<String, String>,
) -> String {
    if let Some(n) = o.name.text.as_ref() {
        return n.clone();
    }
    if let Some(n) = w.interface().names.get(&o.id).and_then(|s| talks.string(*s as u32)) {
        return n;
    }
    let file = match o.kind {
        paragon_core::world::state::object::ObjectType::Creature => format!("{}.utc", o.resref),
        paragon_core::world::state::object::ObjectType::Placeable => format!("{}.utp", o.resref),
        _ => return o.tag.clone(),
    };
    names
        .entry(file.clone())
        .or_insert_with(|| {
            let bytes = install.read(&file).ok();
            let name = match o.kind {
                paragon_core::world::state::object::ObjectType::Creature => bytes
                    .as_deref()
                    .and_then(|b| talks.text_of(Template::parse(b).ok()?.creature().loc_name())),
                _ => bytes
                    .as_deref()
                    .and_then(|b| talks.text_of(Template::parse(b).ok()?.placeable().loc_name())),
            };
            name.unwrap_or_else(|| o.tag.clone())
        })
        .clone()
}

/// The plot givers, the plot destinations and the map notes of the player's area, as the engine's lists hold them.
///
/// - Plot givers (`Journal::RebuildPlotGivers` 0x006F1FE0): the objects `SetPlotGiver` flagged (+0x25A), in the player's area
///   and in the world (active, 0x00699FA0), only with the PlotAssist option on.
/// - Plot destinations (0x006F20E0): for each tag the journal's destination map holds (0x0075F7E0 adds a flag's
///   PlotAssistList), its objects in the area and in the world; the tooltip is the name of the first plot naming the tag or of
///   the journal's active one, which makes it an active destination. PlotAssist on only.
/// - Map notes (`CCWayPoint::UpdateMapNoteList` 0x007C4370, [`paragon_core::gui::panels::map::update_map_note_list`]): the waypoints
///   with HasMapNote and MapNoteEnabled in the controlled creature's area; the pin's picture is the Icon of the waypointtypes
///   row (table 106) of the note's type.
///
/// `MapNoteVisible` is the object's flag (+0x25C), false as the object is made, so an object pinned by more than one list
/// shows alike on each, on the minimap as on the full map. Only the full map's show writes it (`GUIMap::OnShow` 0x0072F410):
/// `shown` is the area's grid in the frame the full map comes up, when each pin's flag is worked out over the three lists
/// (`UpdateMapNoteVisibility` 0x007C9E30, [`paragon_core::gui::panels::fog::Grid::update_map_note_visibility`]: within
/// 34.2 m of an explored cell, every plot destination with the PlotAssist option above 1) and answered with the pins, for
/// [`world_map_view`] to keep; with no grid, as with no show, the flags stay as they are.
fn pins(
    w: &paragon_core::world::World,
    area: Option<u32>,
    install: &daolib_sys::Index,
    talks: &Talks,
    (plot_assist, plot_assist_level): (bool, i32),
    shown: Option<&Grid>,
    names: &mut HashMap<String, String>,
) -> (
    (Vec<MapObject>, Vec<DestinationView>, Vec<NoteView>),
    Option<HashMap<u32, bool>>,
) {
    use paragon_core::world::state::object::ObjectType;
    let mut givers = Vec::new();
    let mut destinations = Vec::new();
    let mut notes = Vec::new();
    if area.is_none() {
        return ((Vec::new(), Vec::new(), Vec::new()), None);
    }
    // The plot lists' own area and gate: the controlled creature's area (-1 with none), and none without a player.
    let plot_area = paragon_core::gui::panels::map::plot_pin_area(w);
    // The pins' objects, each list in its order; their flags are laid after, by `UpdateMapNoteVisibility` (0x007C9E30).
    let object = |id: u32, names: &mut HashMap<String, String>| {
        let o = w.get(id)?;
        let place = w.place(id)?;
        Some((
            id,
            MapObject {
                name: object_name(w, o, install, talks, names),
                x: place.position.x,
                y: place.position.y,
                visible: true,
            },
        ))
    };
    // Left: the lists' own order. The exe keeps the plot givers in the order `Journal::AddPlotGiver` (0x006F4640) took
    // their ids (`plotGiverIds`, which `RebuildPlotGivers` walks) and the map notes in the order `UpdateMapNoteList`
    // (0x007C4370) pushed each waypoint; here both are drawn from the objects' flags, by id, so only the pins' indexes in
    // their lists can differ. Keeping the exe's order needs the journal to hold the ids as `SetPlotGiver` gives them and
    // the note list to be kept at each of its three callers.
    let mut ids = w.ids();
    ids.sort_unstable();
    if let Some(plot_area) = plot_area.filter(|_| plot_assist) {
        for &id in &ids {
            let (Some(o), Some(place)) = (w.get(id), w.place(id)) else {
                continue;
            };
            if matches!(o.kind, ObjectType::Creature | ObjectType::Placeable)
                && place.area == plot_area
                && w.activity(id).is_some_and(|a| a.is_active())
                && w.standing(id).is_some_and(|s| s.map_marker.plot_giver)
            {
                givers.extend(object(id, names));
            }
        }
    }
    for (id, tooltip, active) in paragon_core::gui::panels::map::rebuild_plot_destinations(w, plot_assist, &|name| {
        talks.string(name).unwrap_or_default()
    }) {
        if let Some((id, object)) = object(id, names) {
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
        let (Some(_), Some(place)) = (w.get(id), w.place(id)) else {
            continue;
        };
        // The map note list (`CCWayPoint::UpdateMapNoteList` 0x007C4370).
        if !paragon_core::gui::panels::map::update_map_note_list(w, id) {
            continue;
        }
        let Some(note) = crate::ui::fog::map_note_of(w.waypoint(id)) else {
            continue;
        };
        // The Icon column of waypointtypes (table 106); a type with none draws nothing.
        let icon = install
            .worksheet_cell(106, note.kind, "Icon")
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
            .unwrap_or_default();
        let text = talks.string(note.text).unwrap_or_default();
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

/// A leg of a journey, each frame (paragon-core's `panels::world_map::travel_with`).
/// The events it raises to the module (the pre-transition, the close) are delivered at once, with the scripts
/// (`AIMaster::DeliverNow` 0x0064AD80): the game is paused under the world map, and the frame's drain does not run.
/// Exclusive: the leg runs the rules whole.
pub fn travel(world: &mut World, mut poll: Local<TravelPoll>) {
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    let mut log = Vec::new();
    rules::with_game(world, |f| {
        paragon_core::gui::panels::world_map::travel_with(&mut tree.0.lock().unwrap(), f, &mut poll, &mut log);
    });
    for line in log {
        info!("{line}");
    }
}

/// The world map's messages (paragon-core's `panels::map::message_with`). True where it was one. The events a message
/// raises to the module (BEGIN_TRAVEL, the pre-transition, the close) are delivered at once, with the scripts, inside
/// the message (`AIMaster::DeliverNow` 0x0064AD80, the CALLs at 0x00700812, 0x007008AE and 0x007006C6).
pub fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
) -> bool {
    let mut log = Vec::new();
    let taken = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        paragon_core::gui::panels::map::message_with(message, &mut tree.0.lock().unwrap(), f, &mut log)
    });
    for line in log {
        info!("{line}");
    }
    taken
}

/// The highlight key held on the map screen shows every label (`GameModeGUI::HandleMessage_ShowAllGuiLabelsMessage`
/// 0x007182E0, core's `show_all_labels`): the GUI mode's handler, so only that mode answers the key's messages; the call
/// is dropped where the map's movie is not loaded.
pub fn label_keys(
    mut messages: MessageReader<crate::input::KeyMessage>,
    tree: Res<SharedTree>,
    mode: Res<State<paragon_core::gui::GameMode>>,
) {
    for m in messages.read() {
        if let crate::input::KeyMessage::ShowAllGuiLabels(show) = *m
            && *mode.get() == paragon_core::gui::GameMode::Gui
        {
            let call = paragon_core::gui::panels::map::show_all_labels(show);
            tree.0.lock().unwrap().invokes.push(call);
        }
    }
}

/// A script's open of the world map (`OpenPrimaryWorldMap`, command 757) shows the screen, as `CloseWorldMap` (387) hides it.
/// An open asked while the screen cannot come up (out of the game, another screen closing, a load's mode) waits until it can,
/// rather than being taken as done (#158).
pub fn script_open(
    tree: Res<SharedTree>,
    world_map: Res<paragon_core::world::worldmap::WorldMap>,
    controller: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    mut last: Local<bool>,
) {
    let want = world_map.screen_asked();
    if want == *last {
        return;
    }
    let mut t = tree.0.lock().unwrap();
    if want {
        if t.front_end != 2 || t.picker.is_some() {
            return;
        }
        *last = true;
        // OpenPrimaryWorldMap (0x006FFF40) only sends SetFullScreenGUIMessage("WorldMap"), which the handler (0x0060B260)
        // drops while the world map's GUI status is 0: the open is taken as done and nothing shows.
        let status = world_map.gui_status();
        if !t.up(Screen::WorldMap)
            && t.handle_message_set_full_screen_gui_message(Screen::WorldMap.name(), status, controller.mode())
                .is_some()
        {
            // Send, 0x006FFFB2
            info!("gui: world map opened (OpenPrimaryWorldMap)");
        }
    } else {
        *last = false;
        if t.front_end == 2 && t.up(Screen::WorldMap) {
            t.full_screens.hide_and_unstack(Screen::WorldMap);
        }
    }
}
