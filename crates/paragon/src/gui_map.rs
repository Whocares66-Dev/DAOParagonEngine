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
//! showed); our Ruffle fork draws it normally there. The movie then erases the picture's unexplored part with `mapmask`, a
//! picture the engine makes of what the party has seen (no file has it): atlas.rs answers it with nothing, so the whole picture
//! shows, dark rim included, until Paragon keeps an explored record.
//!
//! **The world map.** The maps are the game's `.map` files (DAOLib dev/gff4_fields.csv, 24000 to 24020): each pin its place on
//! the picture, name, tooltip, area, type and state; its picture the row of worldmaps (table 171) names. A pin's state is what
//! the script world keeps (script crate worldmap.rs: the map and pin objects, made from these files when the world is made, which
//! the scripts' `SetWorldMapLocationStatus` and a save's `SavegameWorldmap` change). Travel is a click on an active pin, which asks
//! the script world for `EVENT_TYPE_BEGIN_TRAVEL`; the module's travel script (`sp_module_travel`) does the rest, as in the game
//! (random encounters included), and the screen sends the movie's pre-transition message at once, there being no route to animate.

use crate::dialogue::Talks;
use crate::gui::SharedTree;
use crate::gui_tree::{PinView, Screen};
use crate::level::{Install, LevelName};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use daolib_sys::Gff4;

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
    /// The picture's size in pixels, which the movie's map is laid out in (`MapImage_mc._width * Area.MinimapWidth`).
    pub pixels: (f32, f32),
}

/// What the map movies read of the area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapView {
    pub map: AreaMap,
    pub north: i32,
    /// The hero's place, which the camera is where the map is large.
    pub pivot: (f32, f32),
    /// The creatures in the batch the movies are given: ids, three floats each (x, y, turn in the map's pixels) and flags.
    pub ids: Vec<i32>,
    pub positions: Vec<f32>,
    pub flags: Vec<i32>,
}

/// The world map as the movie reads it (`WorldMap.PrimaryMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldMapView {
    pub map_tag: String,
    /// The row of worldmaps (table 171): 1 the wide open world, 2 Denerim.
    pub kind: i32,
    pub resource: String,
    pub pins: Vec<PinView>,
    /// The area the party is in, which the player's marker is at.
    pub player_area: String,
}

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

/// The map views, made each frame while a map movie is up (and the area's map when the level changes).
#[allow(clippy::too_many_arguments)]
pub fn map_view(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    level: Option<Res<LevelName>>,
    mut cache: Local<Option<(String, Option<AreaMap>)>>,
) {
    let (screens_up, front_end) = {
        let t = tree.0.lock().unwrap();
        (t.up(Screen::Map) || t.up(Screen::WorldMap), t.front_end)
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
    let w = &world.0;
    let hero = w.get(w.hero());
    let area = hero.map(|h| h.area);
    let (hx, hy) = hero.map_or((0.0, 0.0), |h| (h.position[0], h.position[1]));
    // The batch: the camera first (the hero's place and turn), then the creatures of the area that show on the map.
    let to_pixels = |x: f32, y: f32| -> (f32, f32) {
        let (sx, sy) = ((map.right - map.left).max(0.0001), (map.top - map.bottom).max(0.0001));
        (
            (x - map.left) / sx * map.pixels.0,
            (1.0 - (y - map.bottom) / sy) * map.pixels.1,
        )
    };
    let turn = |facing: f32| 180.0 - facing;
    let mut ids = vec![0];
    let (cx, cy) = to_pixels(hx, hy);
    let mut positions = vec![cx, cy, hero.map_or(0.0, |h| turn(h.facing))];
    let mut flags = vec![0];
    let members = paragon_script::party_members(w);
    let controlled = paragon_script::controlled(w);
    for id in w.ids() {
        let Some(o) = w.get(id) else { continue };
        if o.kind != paragon_script::ObjectType::Creature || Some(o.area) != area || !o.is_active() {
            continue;
        }
        let in_party = members.contains(&id);
        let hostile = !in_party && paragon_script::hostile_to(w, id, w.hero());
        // The ones the map shows: the party, and what is hostile and near (the minimap's radius, 36 m by default).
        let near = (o.position[0] - hx).hypot(o.position[1] - hy) < 36.0;
        if !in_party && !(hostile && near) {
            continue;
        }
        let (x, y) = to_pixels(o.position[0], o.position[1]);
        ids.push(id as i32);
        positions.extend([x, y, turn(o.facing)]);
        flags.push(
            i32::from(hostile)
                | (i32::from(in_party) << 1)
                | (i32::from(id == controlled) << 3)
                // Within the map's radius: the others are drawn as the rim's arrows.
                | (i32::from(near) << 4),
        );
    }
    let view = MapView {
        map,
        north: 0,
        pivot: (hx, hy),
        ids,
        positions,
        flags,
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
            .map(|n| format!("{n}_en-us.dds"))
            .unwrap_or_default();
        let view = WorldMapView {
            map_tag: m.tag.clone(),
            kind: m.kind,
            resource,
            player_area: area_tag,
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

/// The world map's messages: a click on a pin travels (`GameModeController.AreaTransition <area> <pin>`: the script world is asked
/// for the travel's first event); the screen's close is told. True where it was one.
pub fn message(message: &str, tree: &SharedTree, world: &mut ScriptWorld) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "GameModeController.AreaTransition" => {
            let index = args.split_whitespace().nth(1).and_then(|i| i.parse::<usize>().ok());
            let tag = {
                let t = tree.0.lock().unwrap();
                index.and_then(|i| t.worldmap.pins.get(i).map(|p| p.tag.clone()))
            };
            match tag {
                Some(tag) if world.0.world_map_click(&tag) => info!("world map: travel to {tag}"),
                Some(_) => {}
                None => warn!("world map: no pin {args}"),
            }
        }
        // The screen was closed (WorldMapClosedMessage, int 0 for a cancel).
        "WorldMap.WorldMapClosed" => world.0.world_map_closed(0),
        "WorldMap.WorldMapSwapMaps" | "WorldMap.WorldMapPreTransition" | "Area.OnMinimapScaleChanged" => {}
        _ => return false,
    }
    true
}

/// The movie's pre-transition message, sent as soon as a travel is under way (the route is not animated): the script world raises
/// the travel's next event, and the screen closes as it does when the travel ends.
pub fn travel(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>) {
    if world.0.interface.world_map.travel.state == 0 || world.0.interface.world_map.travel.started {
        return;
    }
    if !world.0.interface.world_map.open {
        return;
    }
    if !world.0.world_map_pre_transition() {
        return;
    }
    world.0.world_map_closed(1);
    let mut t = tree.0.lock().unwrap();
    t.pushed.clear();
    t.screen = Screen::None;
    t.closing = false;
    t.finished = false;
}

/// A script's open of the world map (`OpenPrimaryWorldMap`, command 757) shows the screen, as `CloseWorldMap` (387) hides it.
pub fn script_open(tree: Res<SharedTree>, world: Res<ScriptWorld>, mut last: Local<bool>) {
    let want = world.0.interface.world_map.open;
    if want == *last {
        return;
    }
    *last = want;
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 {
        return;
    }
    if want && !t.up(Screen::WorldMap) && !t.closing {
        t.screen = Screen::WorldMap;
        t.pushed.clear();
    } else if !want && t.screen == Screen::WorldMap && !t.closing {
        t.closing = true;
    }
}
