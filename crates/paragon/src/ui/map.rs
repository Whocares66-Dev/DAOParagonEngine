//! The area map and the world map (issue #19): the game's own `map`, `minimap` and `worldmap` movies over what the world holds.
//!
//! **The area map.** The movie loads the picture `Area.Minimap` names (`<layout>_mmap_ph`, a texture of the level's own archive)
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
//! **The world map.** The maps are the game's `.map` files (DAOLib dev/gff4_fields.csv, 24000 to 24020): each pin its place on
//! the picture, name, tooltip, area, type and state; its picture the row of worldmaps (table 171) names. A pin's state is what
//! the script world keeps (script crate worldmap.rs: the map and pin objects, made from these files when the world is made, which
//! the scripts' `SetWorldMapLocationStatus` and a save's `SavegameWorldmap` change). Travel is a click on an active pin, which asks
//! the script world for `EVENT_TYPE_BEGIN_TRAVEL`; the module's travel script (`sp_module_travel`) does the rest, as in the game
//! (random encounters included). Its `WorldMapStartTravelling` finds the route along the map's trails, which the movie draws and
//! animates while the leg's area loads behind it, the world map being the load's screen (`travel`).

use crate::conversation::dialogue::Talks;
use crate::save::savegame::SaveTree;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::{PinView, Screen};
use crate::world::level::{Install, LevelName};
use bevy::prelude::*;
use daolib_sys::Gff4;
use paragon_core::GameMode;
use paragon_core::panels::fog::{Grid, compose};
use paragon_gui::atlas::decode_dds;
use paragon_gui::gfx::Image;
use std::collections::HashMap;

pub use paragon_core::panels::map::{
    AreaMap, DestinationView, MINIMAP_PERIOD, MINIMAP_RADIUS, MapObject, MapView, NoteView, WorldMapView,
    camera_orientation, clamp_to_map_radius, map_creatures, update_map_icon_position,
};

/// A level's map: its layout's rectangle and texture coordinates, its picture's size.
fn area_map(install: &daolib_sys::Index, layout: &str) -> Option<AreaMap> {
    let texture = format!("{layout}_mmap_ph");
    let size = install.read(&format!("{texture}.dds")).ok().and_then(|d| {
        let h = u32::from_le_bytes(d.get(12..16)?.try_into().ok()?);
        let w = u32::from_le_bytes(d.get(16..20)?.try_into().ok()?);
        Some((w as f32, h as f32))
    })?;
    // The rectangle is not computed: the area's load copies it from the level's own `<layout>_mmi.gff` (DAOLib dev/GUI.md,
    // lib-agent-2, 2026-10-19: CCArea, 0x0068B3C0 to 0x0068BB48): the lower left (3138) and upper right (3139) corners and the
    // fraction of the texture the picture covers (3137). West Brecilian Forest: (-8.2475, 32.0926) to (255.8165, 249.1079), 0.7736 by 0.6358.
    // With no such file, the layout's bounds and the whole picture.
    let (left, bottom, right, top, width, height) = match install
        .read(&format!("{layout}_mmi.gff"))
        .ok()
        .and_then(|b| Gff4::parse(&b).ok())
        .and_then(|f| {
            let root = f.root()?;
            let (c, lo, hi) = (root.floats(3137), root.floats(3138), root.floats(3139));
            Some((
                *lo.first()?,
                *lo.get(1)?,
                *hi.first()?,
                *hi.get(1)?,
                *c.first()?,
                *c.get(1)?,
            ))
        }) {
        Some(m) => m,
        None => {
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
            if left > right {
                return None;
            }
            (left, bottom, right, top, 1.0, 1.0)
        }
    };
    let coords: Vec<f32> = Vec::new();
    debug!("map: {layout}: [{left}, {bottom}] to [{right}, {top}], coords {coords:?}, picture {size:?}");
    Some(AreaMap {
        texture,
        left,
        right,
        top,
        bottom,
        width,
        height,
        pixels: (size.0 * width, size.1 * height),
    })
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
    fn make(world: &paragon_core::World, tree: Option<&SaveTree>, tag: &str, map: &AreaMap) -> Option<Grid> {
        if !(map.right > map.left && map.top > map.bottom) {
            return None;
        }
        let mut grid = Grid::new(map.left, map.bottom, map.right, map.top);
        let kept = |tag: &str| -> Vec<u8> {
            world
                .interface
                .explored
                .get(tag)
                .cloned()
                .or_else(|| tree.and_then(|t| t.area(tag)).map(|a| a.explored))
                .unwrap_or_default()
        };
        grid.load(&kept(tag));
        for (a, b) in &world.interface.minimap_links {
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
    /// The time since the batch was built.
    since: f32,
    /// The area and map it was built for.
    last: Option<(String, AreaMap)>,
    built: Option<Built>,
    /// Where each creature's icon is drawn (`CCCreature` +0xD10, `UpdateMapIconPosition` 0x006A9480).
    shown: HashMap<u32, Option<(f32, f32)>>,
}

/// The batches the movies are given: the full map's and the minimap's, as `UpdateSharedMapCreatures` builds them.
#[derive(Clone, Default)]
struct Built {
    ids: Vec<i32>,
    positions: Vec<f32>,
    flags: Vec<i32>,
    minimap_positions: Vec<f32>,
    minimap_flags: Vec<i32>,
}

/// `DragonAgeGUISystem::UpdateSharedMapCreatures` (0x00610D50): element 0 is the camera (the pivot's place on the map, the
/// way it looks), then each listed creature at its icon's place (`UpdateMapIconPosition` over the time since the last build),
/// the icon's turn 0 inside the rim (the creature's facing is not sent), its id and `GetMinimapFlags`. The minimap's list
/// puts those past its rim on it (`ClampToMapRadius` about the pivot, 73 for the minimap and 0 for the full map).
fn update_shared_map_creatures(
    w: &paragon_core::World,
    map: &AreaMap,
    pivot: (f32, f32),
    look: f32,
    dt: f32,
    scale: f32,
    shown: &mut HashMap<u32, Option<(f32, f32)>>,
) -> Built {
    let area = w.get(w.hero()).map(|h| h.area);
    let (px, py) = map.world_to_map_position(pivot.0, pivot.1);
    let mut b = Built {
        ids: vec![0],
        positions: vec![px, py, look],
        flags: vec![0],
        ..Built::default()
    };
    b.minimap_positions = b.positions.clone();
    b.minimap_flags = b.flags.clone();
    let members = paragon_core::party_members(w);
    let controlled = paragon_core::controlled(w);
    for id in map_creatures(w, &members, controlled) {
        let Some(o) = w.get(id) else { continue };
        if o.kind != paragon_core::ObjectType::Creature || Some(o.area) != area {
            continue;
        }
        let at = update_map_icon_position(
            shown.entry(id).or_default(),
            (o.position[0], o.position[1]),
            dt,
            w.paused(),
        );
        let (x, y) = map.world_to_map_position(at.0, at.1);
        // `GetMinimapFlags` (0x006A4270): hostile, in the party, shown as an ally (ShowAsAllyOnMap), the controlled one.
        // CALL 0x00611201 in 0x00610D50 (`UpdateSharedMapCreatures`).
        let base = paragon_core::get_minimap_flags(w, id, controlled);
        // The full map has no rim (radius 0): everything is inside.
        let ((fx, fy, fh), _) = clamp_to_map_radius((x, y), (px, py), scale, 0.0);
        b.ids.push(id as i32);
        b.positions.extend([fx, fy, fh]);
        b.flags.push(base | (1 << 4));
        // The minimap's own: the rim's rule once it has been told its scale (0x0067A370), else everything inside.
        let ((mx, my, mh), inside) = if scale > 0.0 {
            clamp_to_map_radius((x, y), (px, py), scale, MINIMAP_RADIUS)
        } else {
            ((x, y, 0.0), true)
        };
        b.minimap_positions.extend([mx, my, mh]);
        b.minimap_flags.push(base | (i32::from(inside) << 4));
    }
    b
}

/// The world map's image for a table row's `Map` text: `<text>_<client language>.dds`, and `<text>_en-us.dds` only where the
/// resource manager has no such resource (`MapObject::LoadFromResource` 0x007C8E40: the language string joined at 0x007C9019, the
/// fall back to "en-us" where `HasResource` answers false, 0x007C914F).
fn map_image_name(text: &str, language: &str, has: impl Fn(&str) -> bool) -> String {
    let named = format!("{text}_{language}.dds");
    if has(&named) {
        named
    } else {
        format!("{text}_{FALLBACK_LANGUAGE}.dds")
    }
}

/// The language a map image falls back to (0x007C914F, the string at the fall back's append).
const FALLBACK_LANGUAGE: &str = "en-us";

/// The map views, made each frame while a map movie is up (and the area's map when the level changes).
#[allow(clippy::too_many_arguments)]
pub fn map_view(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    level: Option<Res<LevelName>>,
    saves: Option<Res<SaveTree>>,
    registered: Res<crate::ui::portrait::Registered>,
    mut cache: Local<Option<(String, Option<AreaMap>)>>,
    mut fog: Local<Fog>,
    (camera, time, mut batch): (Option<Res<crate::camera::GameCamera>>, Res<Time<Real>>, Local<Batch>),
) {
    let (screens_up, map_up, front_end, plot_assist, plot_assist_level) = {
        let t = tree.0.lock().unwrap();
        (
            t.up(Screen::Map) || t.up(Screen::WorldMap),
            t.up(Screen::Map),
            t.front_end,
            t.options.get(&["GameOptions", "PlotAssist"]).as_deref() != Some("0"),
            t.options
                .get(&["GameOptions", "PlotAssist"])
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(1),
        )
    };
    if front_end != 2 {
        return;
    }
    let layout = level.map(|l| l.0.clone()).unwrap_or_default();
    if layout.is_empty() {
        return;
    }
    if cache.as_ref().is_none_or(|(l, m)| *l != layout || m.is_none()) {
        let map = area_map(&install.0, &layout);
        *cache = Some((layout.clone(), map));
    }
    let map = cache.as_ref().and_then(|(_, m)| m.clone()).unwrap_or_default();
    // The fog: the grid of the player's area, the cell of the controlled creature marked as it changes (0x007C9D20).
    let tag = {
        let w = &world.0;
        w.get(w.hero())
            .and_then(|h| w.get(h.area))
            .map(|a| a.tag.to_ascii_lowercase())
            .unwrap_or_default()
    };
    if !tag.is_empty() && (fog.tag != tag || fog.layout != layout || fog.grid.is_none() && !map.texture.is_empty()) {
        fog.grid = Fog::make(&world.0, saves.as_deref(), &tag, &map);
        fog.tag = tag.clone();
        fog.layout = layout.clone();
        fog.version += 1;
    }
    if let Some(grid) = fog.grid.as_mut() {
        let place = {
            let w = &world.0;
            w.get(paragon_core::controlled(w))
                .map(|c| (c.position[0], c.position[1]))
        };
        // RevealCurrentMap (0x00665030) asked for the area: every byte of its grid 0xFF.
        let area = world.0.get(world.0.hero()).map(|h| h.area);
        let revealed = area.is_some_and(|a| world.0.interface.revealed_maps.contains(&a));
        if revealed {
            world.0.interface.revealed_maps.retain(|a| Some(*a) != area);
            grid.set_all(true);
        }
        // The cell the creature stands in as the area becomes the current one, and as it changes.
        if revealed
            || place.is_some_and(|(x, y)| grid.mark_position(x, y))
            || !world.0.interface.explored.contains_key(&tag) && grid.any()
        {
            world.0.interface.explored.insert(tag.clone(), grid.bytes().to_vec());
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
        let mask = match (&fog.grid, fog.brush.as_ref().and_then(Option::as_ref)) {
            (Some(grid), Some((alpha, w, h))) => Some(grid.mask(alpha, *w, *h)),
            _ => None,
        };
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
    let w = &world.0;
    let hero = w.get(w.hero());
    let area = hero.map(|h| h.area);
    let (hx, hy) = hero.map_or((0.0, 0.0), |h| (h.position[0], h.position[1]));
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
    // The batch is built when the minimap's period has passed (the full map's, every frame), with the time since the last as
    // the icons' step (0x00610D50: `+0x158`, reset after each build).
    batch.since += time.delta_secs();
    if screens_up || batch.since >= MINIMAP_PERIOD || batch.last.as_ref().is_none_or(|(t, m)| *t != tag || *m != map) {
        let dt = std::mem::take(&mut batch.since);
        batch.last = Some((tag.clone(), map.clone()));
        batch.built = Some(update_shared_map_creatures(
            w,
            &map,
            pivot,
            look,
            dt,
            tree.0.lock().unwrap().minimap_scale,
            &mut batch.shown,
        ));
    }
    let Some(built) = batch.built.clone() else {
        return;
    };
    let Fog { grid, names, .. } = &mut *fog;
    let (givers, destinations, notes) = pins(
        w,
        area,
        &install.0,
        &talks,
        (plot_assist, plot_assist_level),
        grid.as_ref(),
        names,
    );
    let view = MapView {
        map,
        north,
        pivot,
        ids: built.ids,
        positions: built.positions,
        flags: built.flags,
        minimap_positions: built.minimap_positions,
        minimap_flags: built.minimap_flags,
        givers,
        destinations,
        notes,
        fogged: fog.fogged,
    };
    // The world map: the pins of the map the party's area is on (else the wide open world), their states as kept.
    let mut t = tree.0.lock().unwrap();
    if t.mapview != view {
        t.mapview = view;
    }
    if !screens_up {
        return;
    }
    let area_tag = area
        .and_then(|a| w.get(a))
        .map(|a| a.tag.to_ascii_lowercase())
        .unwrap_or_default();
    // The primary map the scripts set (`SetWorldMapPrimary`), its pins as the script world keeps them.
    let wm = &w.interface.world_map;
    if let Some(m) = wm.maps.get(&wm.primary) {
        let rows = install.0.worksheet_rows(171).unwrap_or_default();
        let row_of = |kind: i32| rows.iter().copied().find(|r| *r == kind);
        let resource = row_of(m.kind)
            .and_then(|r| install.0.worksheet_cell(171, r, "Map").ok()?.text().map(str::to_owned))
            .map(|n| map_image_name(&n, &daolib_sys::language(), |file| install.0.has(file))) // LoadFromResource, CALL 0x00701B2A
            .unwrap_or_default();
        let view = WorldMapView {
            map_tag: m.tag.clone(),
            kind: m.kind,
            other: wm.maps.get(&wm.secondary).map(|s| s.kind),
            resource,
            player_area: area_tag,
            travel_status: wm.travel.state,
            before: m.before.clone(),
            after: m.after.clone(),
            pins: wm
                .primary_pins()
                .map(|(_, p)| PinView {
                    name: talks.string(p.name).unwrap_or_default(),
                    tooltip: talks.string(p.def.tooltip).unwrap_or_default(),
                    tag: p.def.tag.clone(),
                    area: p.def.area.clone(),
                    kind: p.def.icon,
                    state: p.status,
                    x: p.def.x,
                    y: p.def.y,
                })
                .collect(),
        };
        if t.worldmap != view {
            t.worldmap = view;
        }
    }
}

/// An object's name as the map shows it: what a script named it, its template's, else its tag.
pub(crate) fn object_name(
    w: &paragon_core::World,
    o: &paragon_core::Object,
    install: &daolib_sys::Index,
    talks: &Talks,
    names: &mut HashMap<String, String>,
) -> String {
    if let Some(n) = o.strings.get("name") {
        return n.clone();
    }
    if let Some(n) = w.interface.names.get(&o.id).and_then(|s| talks.string(*s as u32)) {
        return n;
    }
    let file = match o.kind {
        paragon_core::ObjectType::Creature => format!("{}.utc", o.resref),
        paragon_core::ObjectType::Placeable => format!("{}.utp", o.resref),
        _ => return o.tag.clone(),
    };
    names
        .entry(file.clone())
        .or_insert_with(|| {
            let bytes = install.read(&file).ok();
            let name = match o.kind {
                paragon_core::ObjectType::Creature => bytes
                    .and_then(|b| daolib_sys::Creature::parse(&b).ok())
                    .and_then(|g| talks.text_of(|strings| g.name_text(strings))),
                _ => bytes
                    .and_then(|b| daolib_sys::Placeable::parse(&b).ok())
                    .and_then(|g| talks.text_of(|strings| g.loc_text(daolib_sys::PlaceableLoc::LocName, strings))),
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
/// - Map notes (`CCWayPoint::UpdateMapNoteList` 0x007C4370): the waypoints with HasMapNote and MapNoteEnabled in the area; the
///   pin's picture is the Icon of the waypointtypes row (table 106) of the note's type.
///
/// `MapNoteVisible` is true within 34.2 m of an explored cell (`ExploredAreaMap::UpdateMapNoteVisible` 0x007C9BF0, written as
/// `!NoExploredCellNear` 0x007C9A50, over the map notes, the plot givers and the plot destinations by `UpdateMapNoteVisibility`
/// 0x007C9E30, [`paragon_core::panels::fog::Grid::update_map_note_visibility`]), or whatever there is no grid to say. With the
/// PlotAssist option above 1 (`g_ClientOptions + 0xA8`, 0x007C9ED7) every plot destination is visible without the test. The flag
/// is the object's, so an object pinned by more than one list shows alike on each.
fn pins(
    w: &paragon_core::World,
    area: Option<u32>,
    install: &daolib_sys::Index,
    talks: &Talks,
    (plot_assist, plot_assist_level): (bool, i32),
    grid: Option<&Grid>,
    names: &mut HashMap<String, String>,
) -> (Vec<MapObject>, Vec<DestinationView>, Vec<NoteView>) {
    use paragon_core::ObjectType;
    let mut givers = Vec::new();
    let mut destinations = Vec::new();
    let mut notes = Vec::new();
    let Some(area) = area else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    // The plot lists' own area and gate: the controlled creature's area (-1 with none), and none without a player.
    let plot_area = paragon_core::panels::map::plot_pin_area(w);
    // The pins' objects, each list in its order; their flags are laid after, by `UpdateMapNoteVisibility` (0x007C9E30).
    let object = |id: u32, names: &mut HashMap<String, String>| {
        let o = w.get(id)?;
        Some((
            id,
            MapObject {
                name: object_name(w, o, install, talks, names),
                x: o.position[0],
                y: o.position[1],
                visible: true,
            },
        ))
    };
    let mut ids = w.ids();
    ids.sort_unstable();
    if let Some(plot_area) = plot_area.filter(|_| plot_assist) {
        for &id in &ids {
            let Some(o) = w.get(id) else { continue };
            if matches!(o.kind, ObjectType::Creature | ObjectType::Placeable)
                && o.area == plot_area
                && o.is_active()
                && o.state.get("plot_giver").copied().unwrap_or(0) != 0
            {
                givers.extend(object(id, names));
            }
        }
        for (tag, guids) in &w.interface.plot_destinations {
            let (tooltip, active) = paragon_core::panels::map::destination_tip(
                guids,
                &w.journal.marked,
                &|guid| paragon_core::root_plot_of(&|n| crate::scripting::plots::plot(install, n), guid),
                &|name| talks.string(name).unwrap_or_default(),
            );
            for id in w.tagged(tag) {
                if w.get(id).is_some_and(|o| o.area == plot_area && o.is_active())
                    && let Some((id, object)) = object(id, names)
                {
                    destinations.push((
                        id,
                        DestinationView {
                            object,
                            tooltip: tooltip.clone(),
                            active,
                        },
                    ));
                }
            }
        }
    }
    for &id in &ids {
        let Some(o) = w.get(id) else { continue };
        let Some(note) = crate::ui::fog::map_note_of(o).filter(|n| n.enabled && o.kind == ObjectType::Waypoint) else {
            continue;
        };
        if o.area != area {
            continue;
        }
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
                    x: o.position[0],
                    y: o.position[1],
                    visible: true,
                },
                text,
                icon,
            },
        ));
    }
    // One flag per object, whatever list it is pinned by; with no grid there is nothing to say, and every pin shows.
    let visible = grid.map(|g| {
        g.update_map_note_visibility(
            w,
            &notes.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            &givers.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            &destinations.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            plot_assist_level,
        )
    });
    let shown = |id: u32| visible.as_ref().is_none_or(|v| v.get(&id).copied().unwrap_or(true));
    (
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
    )
}

/// The world map's messages: a click on a pin travels (`GameModeController.AreaTransition <area> <pin>`: the script world is asked
/// for the travel's first event); the screen's close is told. True where it was one.
pub fn message(message: &str, tree: &SharedTree, world: &mut ScriptWorld) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        // BeginTravelFromAreaTransition (0x00700CA0, from the handler 0x007180E0): the source area's string and the destination's
        // index in the primary map's pins, as the movie sends them (the screen's pins are that list in its order).
        "GameModeController.AreaTransition" => {
            let mut a = args.split_whitespace();
            let source = a.next().unwrap_or("");
            let index = a.next().and_then(|i| i.parse::<usize>().ok());
            let tag = {
                let t = tree.0.lock().unwrap();
                index.and_then(|i| t.worldmap.pins.get(i).map(|p| p.tag.clone()))
            };
            match index {
                Some(i) if world.0.world_map_travel(source, i) => info!("world map: travel to {tag:?} from {source}"),
                Some(_) => {}
                None => warn!("world map: no pin {args}"),
            }
        }
        // The screen was closed (WorldMapClosedMessage): the movie's `FinishScene` sends 1 when a pin's click closed it
        // (`m_bClosedByTravel`), else 0, a cancel.
        "WorldMap.WorldMapClosed" => world.0.world_map_closed(i32::from(args.trim() == "1")),
        // The movie has begun to animate the route (`AnimatePathStart`): the leg's event or transition, the load holding until
        // the movie is done.
        "WorldMap.WorldMapPreTransition" => {
            if world.0.world_map_pre_transition() {
                world.0.set_world_map_animating(true);
                let mut t = tree.0.lock().unwrap();
                t.map_leg = Leg::Sent;
                t.map_motion = None;
                t.map_notified = false;
            }
        }
        // The toggle button (worldmap.gfx `ToggleMapButton_mc`, enabled while `WorldMap.SecondaryMap` is not 0): the engine
        // swaps the two maps (0x00701240 → 0x00700E00, SetPrimary then SetSecondary with their refresh, which notifies the
        // attribute). The movie's observer of `WorldMap.PrimaryMap.Type` then loads the other picture and lays out its name,
        // the button's tooltip and the pins (`DetectPrimaryMapChanged` → `UpdateWorldMapImage` → `UpdateWorldMap`), the view
        // being made again from the new primary.
        "WorldMap.WorldMapSwapMaps" => {
            if world.0.world_map_swap_maps() {
                info!("world map: the primary and secondary maps swapped");
            }
        }
        // `CCArea::HandleMessage_OnMinimapScaleChangedMessage` (0x0067A370): the float is kept at the area's +0x574.
        "Area.OnMinimapScaleChanged" => {
            if let Some(scale) = args.split_whitespace().next().and_then(|a| a.parse::<f32>().ok()) {
                tree.0.lock().unwrap().minimap_scale = scale;
            }
        }
        _ => return false,
    }
    true
}

/// Where a leg of a travel is: none, the pre-transition sent and the load not yet begun, or the load under way (GM_LOADING).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leg {
    #[default]
    None,
    Sent,
    Loading,
}

/// A leg of a travel as the engine runs it (DAOLib arrays.md, "A journey as the engine runs it"; the movie's WorldMap.as). The
/// movie observes `GUITravelStatus`; when the travel begins it draws the route (`TravelPath*RandomEncounter`), sends the
/// pre-transition and animates the route's points one by one, half a second each, while the leg's area loads behind it. The
/// load holds in its step 7, before POSTLOADEXIT, while the movie is travelling (`GetTravelling`, `GetAnimating`, asked each
/// frame by gui.rs); once the route is drawn and the load has come to that step the movie is told the area is loaded
/// (`AreaLoadedNotify`), animates the last point (a random encounter's, five seconds) and stops travelling, and the load goes on.
/// When the load is over the world map, the load's screen, is hidden: its `FinishScene` sends `WorldMapClosed`, which clears
/// the travelling flag event 103 is raised under, so 103 is raised on the encounter's load and on the destination's. Each leg
/// closes after its own load; a random encounter's `WorldMapCompleteRandomEncounter` opens the screen again for the next, whose
/// movie draws the route to the encounter and animates the rest.
///
/// Without the movie (it is not played) there is nothing to animate: the pre-transition is sent here at once, the screen goes,
/// and the close is told after the load.
pub fn travel(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, mut leg: Local<Leg>, mut area: Local<u32>) {
    let mode = world.0.interface.game_mode;
    let movie = tree.0.lock().unwrap().map_movie;
    if movie {
        // An area load under way: the loading mode, or its load events still to run (a cutscene its scripts start can take the
        // mode from it, and a transition can be made and loaded within a frame: the party's area has changed).
        let w = &world.0;
        let here = w.get(w.hero()).map_or(0, |h| h.area);
        let moved = std::mem::replace(&mut *area, here) != here;
        let loading = mode == GameMode::Loading || (38..=43).any(|kind| w.has_queued(kind));
        let mut t = tree.0.lock().unwrap();
        match t.map_leg {
            // A load the scripts began with the screen up and no travel (`sp_module_travel` going straight back from the camp to
            // where the party left for it) is not the load's screen (0x006C6060 wants a travel state): GameModeGUI's leave
            // (0x007188C0) pops the screen as the mode changes, which gui.rs's `screen_pause` does.
            Leg::Sent if loading || moved => {
                t.map_leg = Leg::Loading;
                info!("world map: the leg's area loads");
            }
            _ => {}
        }
        if t.map_leg == Leg::Loading && !loading {
            t.map_leg = Leg::None;
            info!("world map: the leg's load is over: the screen closes");
            // The loading mode's end hides its screen: `GameModeLoading::Leave` (0x006C5A00) closes the scene it kept (+0x14C) through
            // the GUI system's `CloseScene` (0x00606650, the call at 0x006C5A3E).
            if matches!(t.screen, Screen::WorldMap | Screen::FadeMap) && !t.closing {
                t.closing = true;
            }
        }
        if t.map_leg == Leg::None {
            return;
        }
        let Some((travelling, animating)) = t.map_motion else {
            return;
        };
        // 0x0072EDC0 (read in the GOG exe), polled by the load's step 7 (0x006C91F2..0x006C9233, while the load's screen is the
        // world map and its scene is up; the game paused, 0x005D6740(1, 0)): `GetTravelling`; not travelling is done. Else
        // `GetAnimating`; not animating, it Invokes `AreaLoadedNotify` and waits on. The engine Invokes it at every poll that
        // finds the movie so; here the Invoke reaches the movie a frame later, so it is sent once a leg (a second, made before
        // the first has run, would find the movie past its route and stop it short).
        if world.0.interface.world_map.animating != travelling {
            info!("world map: the movie travelling {travelling}, animating {animating}");
        }
        world.0.set_world_map_animating(travelling);
        if travelling && !animating && !t.map_notified && world.0.world_map_load_waits() {
            t.map_notified = true;
            info!("world map: the route is drawn and the load waits: AreaLoadedNotify");
            t.invokes
                .push(crate::ui::tree::Invoke::new("worldmap", "WorldMap", "AreaLoadedNotify"));
        }
        return;
    }
    match *leg {
        Leg::Sent if mode == GameMode::Loading => *leg = Leg::Loading,
        Leg::Loading if mode != GameMode::Loading => {
            *leg = Leg::None;
            world.0.world_map_closed(1);
        }
        _ => {}
    }
    if world.0.interface.world_map.travel.state == 0 || world.0.interface.world_map.travel.started {
        return;
    }
    if !world.0.interface.world_map.open {
        return;
    }
    if !world.0.world_map_pre_transition() {
        return;
    }
    *leg = Leg::Sent;
    let mut t = tree.0.lock().unwrap();
    t.hide_all();
}

/// A script's open of the world map (`OpenPrimaryWorldMap`, command 757) shows the screen, as `CloseWorldMap` (387) hides it.
/// An open asked while the screen cannot come up (out of the game, another screen closing, a load's mode) waits until it can,
/// rather than being taken as done (#158).
pub fn script_open(tree: Res<SharedTree>, world: Res<ScriptWorld>, mut last: Local<bool>) {
    let want = world.0.interface.world_map.open;
    if want == *last {
        return;
    }
    let mut t = tree.0.lock().unwrap();
    if want {
        if t.front_end != 2 || t.closing || t.picker.is_some() {
            return;
        }
        *last = true;
        // OpenPrimaryWorldMap (0x006FFF40) only sends SetFullScreenGUIMessage("WorldMap"), which the handler (0x0060B260)
        // drops while the world map's GUI status is 0: the open is taken as done and nothing shows.
        let status = world.0.interface.world_map.gui_status;
        let refused = crate::ui::gui::world_map_refused(Some(Screen::WorldMap), t.screen, status); // Send, 0x006FFFB2
        if refused {
            // 0x006FFF40
            return;
        }
        if !t.up(Screen::WorldMap) {
            t.show_screen(Screen::WorldMap);
            info!("gui: world map opened (OpenPrimaryWorldMap)");
        }
    } else {
        *last = false;
        if t.front_end == 2 && t.screen == Screen::WorldMap && !t.closing {
            t.closing = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::map_image_name;

    /// Fixture: a language the install may have a map image for.
    const FIXTURE_LANGUAGE: &str = "fr-fr";

    use super::{Leg, travel};
    use crate::scripting::ScriptWorld;
    use crate::ui::gui::SharedTree;
    use bevy::ecs::system::RunSystemOnce;

    /// `EVENT_TYPE_POSTLOADEXIT`: the area load's event that step 7 holds.
    const POSTLOADEXIT: i32 = 39;

    /// An area load come to its step 7 (its POSTLOADEXIT queued, nothing before it) with the world map its screen and up, a
    /// leg under way, and the world map's movie's last answers to `GetTravelling` and `GetAnimating` (`None`: no movie).
    /// Runs the poll (`travel`) once and gives whether the load then holds its POSTLOADEXIT, and whether
    /// `WorldMap.AreaLoadedNotify` was sent.
    fn poll(motion: Option<(bool, bool)>) -> (bool, bool) {
        let mut script = paragon_core::World::default();
        let mut e = paragon_core::EventData::new(POSTLOADEXIT);
        e.target = script.module();
        let at = script.now;
        script.queue(paragon_core::Queued {
            at,
            event: e,
            script: None,
        });
        script.set_world_map_load_screen(true);
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.map_movie = motion.is_some();
            t.map_leg = Leg::Sent;
            t.map_motion = motion;
        }
        let mut world = bevy::ecs::world::World::new();
        world.insert_resource(tree.clone());
        world.insert_resource(ScriptWorld(script));
        world.run_system_once(travel).unwrap();
        let notified = tree
            .0
            .lock()
            .unwrap()
            .invokes
            .iter()
            .any(|c| c.movie == "worldmap" && c.object == "WorldMap" && c.method == "AreaLoadedNotify");
        // The load's step 7 then: POSTLOADEXIT, the one event queued, is held while the poll answers not done.
        let mut script = world.remove_resource::<ScriptWorld>().unwrap().0;
        let held = script.next_due().is_none();
        (held, notified)
    }

    /// 0x0072EDC0: no movie named "WorldMap" (FindMovie null, 0x0072EE26) answers done (1): the load is not held and nothing
    /// is invoked.
    #[test]
    fn poll_travel_done_0x0072edc0_with_no_movie_is_done() {
        let (held, notified) = poll(None);
        assert!(!held);
        assert!(!notified);
    }

    /// 0x0072EDC0: a movie not travelling (GetTravelling false, 0x0072EE70) answers done whatever GetAnimating says, and
    /// AreaLoadedNotify is not sent.
    #[test]
    fn poll_travel_done_0x0072edc0_not_travelling_is_done() {
        for animating in [false, true] {
            let (held, notified) = poll(Some((false, animating)));
            assert!(!held, "animating {animating}");
            assert!(!notified, "animating {animating}");
        }
    }

    /// 0x0072EDC0: travelling and animating answers not done (0, 0x0072EE8B): the load holds and nothing is invoked.
    #[test]
    fn poll_travel_done_0x0072edc0_travelling_and_animating_holds_the_load() {
        let (held, notified) = poll(Some((true, true)));
        assert!(held);
        assert!(!notified);
    }

    /// 0x0072EDC0: travelling and no longer animating invokes `WorldMap.AreaLoadedNotify` (0x0072EE86) and still answers not
    /// done: the load holds that poll.
    #[test]
    fn poll_travel_done_0x0072edc0_travelling_not_animating_notifies_and_holds() {
        let (held, notified) = poll(Some((true, false)));
        assert!(notified);
        assert!(held);
    }

    #[test]
    fn map_object_load_from_resource_names_the_image_by_the_client_language() {
        assert_eq!(map_image_name("map_a", FIXTURE_LANGUAGE, |_| true), "map_a_fr-fr.dds");
        assert_eq!(
            map_image_name("map_a", FIXTURE_LANGUAGE, |f| f == "map_a_en-us.dds"),
            "map_a_en-us.dds"
        );
    }
}
