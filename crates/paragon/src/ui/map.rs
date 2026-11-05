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
use crate::ui::fog::{Grid, SEEN, compose};
use crate::ui::gui::SharedTree;
use crate::ui::tree::{PinView, Screen};
use crate::world::level::{Install, LevelName};
use bevy::prelude::*;
use daolib_sys::Gff4;
use paragon_gui::atlas::decode_dds;
use paragon_gui::gfx::Image;
use paragon_script::GameMode;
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
    /// The picture's size in pixels, which the movie's map is laid out in (`MapImage_mc._width * Area.MinimapWidth`).
    pub pixels: (f32, f32),
}

/// The minimap's rim radius (the float 0x00B03724, passed for the Minimap scene by 0x00610D50; the full map passes 0).
const MINIMAP_RADIUS: f32 = 73.0;

/// `DragonAgeGUISystem::ClampToMapRadius` (0x0060BDE0): a creature at `p` against the centre `c`. The distance is multiplied by
/// the area's scale (+0x574) and, if it is under the radius plus 5, the creature is where it is and inside. Else it is put on the
/// rim, `c + (p - c) * radius / distance`, with the heading `atan2(dy, dx)` in degrees plus 90 for its arrow, and not inside. A
/// radius of 0 or less (or NaN) keeps the place, inside, with the heading 0.
pub(crate) fn rim(p: (f32, f32), c: (f32, f32), scale: f32, radius: f32) -> ((f32, f32, f32), bool) {
    if radius.is_nan() || radius <= 0.0 {
        return ((p.0, p.1, 0.0), true);
    }
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let distance = dx.hypot(dy) * scale;
    if distance < radius + 5.0 {
        return ((p.0, p.1, 0.0), true);
    }
    (
        (
            c.0 + dx * radius / distance,
            c.1 + dy * radius / distance,
            dy.atan2(dx).to_degrees() + 90.0,
        ),
        false,
    )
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
    /// The minimap's batch: the same creatures with those beyond its rim put on it (`rim`), when the minimap has told the area its scale.
    pub minimap_positions: Vec<f32>,
    pub minimap_flags: Vec<i32>,
    /// The plot givers, the plot destinations and the map notes of the player's area (`Journal.PlotGivers`,
    /// `Journal.PlotDestinations`, `MapNoteList.MapNotes`), as the engine rebuilds them (exe 0x006F1FE0, 0x006F20E0, 0x007C4370).
    pub givers: Vec<MapObject>,
    pub destinations: Vec<DestinationView>,
    pub notes: Vec<NoteView>,
    /// The mask the movie loads is the picture through the explored ground, to be shown as it is (gui.rs sets the clips so).
    pub fogged: bool,
}

/// An object the map marks: what the movie reads of it (`Name`, `WorldPositionX`, `WorldPositionY`, `MapNoteVisible`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapObject {
    pub name: String,
    pub x: f32,
    pub y: f32,
    /// `MapNoteVisible`: on the full map an object shows only within 34.2 m of an explored cell (fog.rs).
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

impl MapView {
    /// A list's notice: its members' names and visibility, which the movie rebuilds its pins on (positions it follows by their
    /// own observers).
    pub fn digest<'a>(&self, members: impl Iterator<Item = &'a MapObject>) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut n = 0;
        for m in members {
            n += 1;
            m.name.hash(&mut h);
            m.visible.hash(&mut h);
        }
        format!("{n}#{:x}", h.finish())
    }
}

/// The world map as the movie reads it (`WorldMap.PrimaryMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldMapView {
    pub map_tag: String,
    /// The row of worldmaps (table 171): 1 the wide open world, 2 Denerim.
    pub kind: i32,
    /// The secondary map's row of worldmaps (`SetWorldMapSecondary`), none without one: the map the movie's toggle button
    /// swaps to (`GetOtherMap() + ".Type"` names it in the button's tooltip).
    pub other: Option<i32>,
    pub resource: String,
    pub pins: Vec<PinView>,
    /// The area the party is in, which the player's marker is at.
    pub player_area: String,
    /// `GUITravelStatus`: the travel's state (0 none, 1 to a random encounter, 2 to the destination), which the movie observes
    /// to draw the route and animate it.
    pub travel_status: u8,
    /// The route (`TravelPathBeforeRandomEncounter`, `...After...`), the script world's.
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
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
    fn make(world: &paragon_script::World, tree: Option<&SaveTree>, tag: &str, map: &AreaMap) -> Option<Grid> {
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
            let other = if a == tag {
                b
            } else if b == tag {
                a
            } else {
                continue;
            };
            grid.merge(&kept(other));
        }
        Some(grid)
    }
}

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
) {
    let (screens_up, map_up, front_end, plot_assist) = {
        let t = tree.0.lock().unwrap();
        (
            t.up(Screen::Map) || t.up(Screen::WorldMap),
            t.up(Screen::Map),
            t.front_end,
            t.options.get(&["GameOptions", "PlotAssist"]).as_deref() != Some("0"),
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
            w.get(paragon_script::controlled(w))
                .map(|c| (c.position[0], c.position[1]))
        };
        // The cell the creature stands in as the area becomes the current one, and as it changes.
        if place.is_some_and(|(x, y)| grid.mark(x, y)) || !world.0.interface.explored.contains_key(&tag) && grid.any() {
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
    let scale = tree.0.lock().unwrap().minimap_scale;
    let mut minimap_positions = positions.clone();
    let mut minimap_flags = flags.clone();
    let members = paragon_script::party_members(w);
    let controlled = paragon_script::controlled(w);
    for id in map_creatures(w, &members, controlled) {
        let Some(o) = w.get(id) else { continue };
        if o.kind != paragon_script::ObjectType::Creature || Some(o.area) != area {
            continue;
        }
        let in_party = members.contains(&id);
        // +0x4E8 of the creature, its hostility to the controlled creature (as glow.rs and the cursor take it).
        let hostile = !in_party && paragon_script::hostile_to(w, id, controlled);
        let near = (o.position[0] - hx).hypot(o.position[1] - hy) < 36.0;
        let (x, y) = to_pixels(o.position[0], o.position[1]);
        ids.push(id as i32);
        positions.extend([x, y, turn(o.facing)]);
        let base = i32::from(hostile) | (i32::from(in_party) << 1) | (i32::from(id == controlled) << 3);
        // Within the map's radius: the others are drawn as the rim's arrows.
        // The full map has no rim (radius 0): everything is inside (`ClampToMapRadius` 0x0060BDE0).
        flags.push(base | (1 << 4));
        // The minimap's own: the rim's rule once it has been told its scale, else the same.
        if scale > 0.0 {
            let ((rx, ry, heading), inside) = rim((o.position[0], o.position[1]), (hx, hy), scale, MINIMAP_RADIUS);
            let (px, py) = to_pixels(rx, ry);
            minimap_positions.extend([px, py, if inside { turn(o.facing) } else { heading }]);
            minimap_flags.push(base | (i32::from(inside) << 4));
        } else {
            minimap_positions.extend([x, y, turn(o.facing)]);
            minimap_flags.push(base | (i32::from(near) << 4));
        }
    }
    let Fog { grid, names, .. } = &mut *fog;
    let (givers, destinations, notes) = pins(w, area, &install.0, &talks, plot_assist, grid.as_ref(), names);
    let view = MapView {
        map,
        north: 0,
        pivot: (hx, hy),
        ids,
        positions,
        flags,
        minimap_positions,
        minimap_flags,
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
            .map(|n| format!("{n}_en-us.dds"))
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
    w: &paragon_script::World,
    o: &paragon_script::Object,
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
        paragon_script::ObjectType::Creature => format!("{}.utc", o.resref),
        paragon_script::ObjectType::Placeable => format!("{}.utp", o.resref),
        _ => return o.tag.clone(),
    };
    names
        .entry(file.clone())
        .or_insert_with(|| {
            let bytes = install.read(&file).ok();
            let name = match o.kind {
                paragon_script::ObjectType::Creature => bytes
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
/// `MapNoteVisible` is true within 34.2 m of an explored cell (0x007C9A50), or whatever there is no grid to say.
fn pins(
    w: &paragon_script::World,
    area: Option<u32>,
    install: &daolib_sys::Index,
    talks: &Talks,
    plot_assist: bool,
    grid: Option<&Grid>,
    names: &mut HashMap<String, String>,
) -> (Vec<MapObject>, Vec<DestinationView>, Vec<NoteView>) {
    use paragon_script::ObjectType;
    let shown = |x: f32, y: f32| grid.is_none_or(|g| g.near(x, y, SEEN));
    let mut givers = Vec::new();
    let mut destinations = Vec::new();
    let mut notes = Vec::new();
    let Some(area) = area else {
        return (givers, destinations, notes);
    };
    let object = |id: u32, names: &mut HashMap<String, String>| {
        let o = w.get(id)?;
        Some(MapObject {
            name: object_name(w, o, install, talks, names),
            x: o.position[0],
            y: o.position[1],
            visible: shown(o.position[0], o.position[1]),
        })
    };
    let mut ids = w.ids();
    ids.sort_unstable();
    if plot_assist {
        for &id in &ids {
            let Some(o) = w.get(id) else { continue };
            if matches!(o.kind, ObjectType::Creature | ObjectType::Placeable)
                && o.area == area
                && o.is_active()
                && o.state.get("plot_giver").copied().unwrap_or(0) != 0
            {
                givers.extend(object(id, names));
            }
        }
        for (tag, guids) in &w.interface.plot_destinations {
            let (mut tooltip, mut active) = (String::new(), false);
            for (i, guid) in guids.iter().enumerate() {
                let Some(plot) = crate::scripting::plots::plot(install, guid) else {
                    continue;
                };
                let name = talks.string(plot.name).unwrap_or_default();
                if i == 0 {
                    tooltip = name.clone();
                }
                if !w.journal.marked.is_empty() && plot.resref.eq_ignore_ascii_case(&w.journal.marked) {
                    tooltip = name;
                    active = true;
                }
            }
            for id in w.tagged(tag) {
                if w.get(id).is_some_and(|o| o.area == area && o.is_active())
                    && let Some(object) = object(id, names)
                {
                    destinations.push(DestinationView {
                        object,
                        tooltip: tooltip.clone(),
                        active,
                    });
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
        notes.push(NoteView {
            at: MapObject {
                name: format!("{text}|{icon}"),
                x: o.position[0],
                y: o.position[1],
                visible: shown(o.position[0], o.position[1]),
            },
            text,
            icon,
        });
    }
    (givers, destinations, notes)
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
            // where the party left for it): it is not the load's screen (0x006C6060 wants a travel), and is hidden after the
            // load (inferred: what hides it in the engine was not read).
            Leg::None if (loading || moved) && matches!(t.screen, Screen::WorldMap | Screen::FadeMap) && !t.closing => {
                t.map_leg = Leg::Loading;
                t.map_motion = None;
                info!("world map: an area loads under the screen");
            }
            Leg::Sent if loading || moved => {
                t.map_leg = Leg::Loading;
                info!("world map: the leg's area loads");
            }
            _ => {}
        }
        if t.map_leg == Leg::Loading && !loading {
            t.map_leg = Leg::None;
            info!("world map: the leg's load is over: the screen closes");
            // The loading mode's end hides its screen.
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

/// The creatures the maps list, as `CCParty::UpdateHostileIndicators` (0x00633E10) builds them: the active party but
/// the controlled creature, then each member's perceived creatures that are hostile to that member, once each, then the
/// party's tracked set (party +0x418, Survival's: every entry not yet listed, hostile or not, in the set's id order,
/// 0x00634076), then the controlled creature last (`GUIMap::OnShow` 0x0072F410 appends it as that function does). A creature no member
/// perceives is not listed, hostile or not: a sleeper out of sight shows no dot. The `+0xCB4` byte that also lists a
/// perceived creature (`GetMinimapFlags` 0x006A4270 reads it as flag 4) is INFERRED unset: nothing here sets it.
fn map_creatures(w: &paragon_script::World, members: &[u32], controlled: u32) -> Vec<u32> {
    let mut list: Vec<u32> = members.iter().copied().filter(|&m| m != controlled).collect();
    for &m in members {
        let Some(p) = w.get(m) else { continue };
        for &c in &p.creature.perceived {
            if paragon_script::hostile_to(w, m, c) && !list.contains(&c) {
                list.push(c);
            }
        }
    }
    // The tracked set is added with no test (a neutral gets no flag of `GetMinimapFlags`, so it is listed and not drawn).
    let mut tracked = w.tracked.clone();
    tracked.sort_unstable();
    for c in tracked {
        if !list.contains(&c) {
            list.push(c);
        }
    }
    list.push(controlled);
    list
}

#[cfg(test)]
mod rim_tests {
    use super::*;

    #[test]
    fn a_creature_within_the_radius_and_its_margin_is_where_it_is() {
        // 10 m at 7 px a metre is 70 px, under 73 + 5.
        let ((x, y, _), inside) = rim((10.0, 0.0), (0.0, 0.0), 7.0, 73.0);
        assert!(inside);
        assert_eq!((x, y), (10.0, 0.0));
    }

    #[test]
    fn one_beyond_goes_onto_the_rim_with_its_arrows_heading() {
        // 20 m at 7 px a metre is 140 px: put 73 px out along the line (73 / 7 m), heading atan2 + 90.
        let ((x, y, heading), inside) = rim((0.0, 20.0), (0.0, 0.0), 7.0, 73.0);
        assert!(!inside);
        assert!(x.abs() < 1e-4 && (y - 73.0 / 7.0).abs() < 1e-4);
        assert!((heading - 180.0).abs() < 1e-3);
        // The margin: 78 px is the first outside.
        assert!(!rim((78.0, 0.0), (0.0, 0.0), 1.0, 73.0).1);
        assert!(rim((77.9, 0.0), (0.0, 0.0), 1.0, 73.0).1);
    }

    #[test]
    fn no_radius_keeps_everything_inside() {
        assert!(rim((900.0, 0.0), (0.0, 0.0), 7.0, 0.0).1);
        assert!(rim((900.0, 0.0), (0.0, 0.0), 7.0, f32::NAN).1);
    }
}

#[cfg(test)]
mod creature_list_tests {
    use super::*;
    use paragon_script::{ObjectType, World};

    /// The maps list what the party perceives, not what is merely hostile and near: a hostile no member has perceived
    /// (asleep out of sight) shows no dot, the same one once perceived does, and the controlled creature is last
    /// (`CCParty::UpdateHostileIndicators` 0x00633E10).
    #[test]
    fn a_hostile_is_listed_only_once_a_member_perceives_it() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let hero = w.hero();
        let foe = w.add(ObjectType::Creature, "f", "f", area, [10.0, 0.0, 0.0]);
        w.get_mut(foe).unwrap().state.insert("group", 1);
        assert_eq!(map_creatures(&w, &[hero], hero), [hero]);
        w.get_mut(hero).unwrap().creature.perceived.push(foe);
        assert_eq!(map_creatures(&w, &[hero], hero), [foe, hero]);
    }

    /// What the party's Survival tracks is listed though no member perceives it, after the perceived hostiles and before
    /// the controlled creature (0x00634076), once each.
    #[test]
    fn a_creature_the_party_tracks_is_listed_without_being_perceived() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let hero = w.hero();
        let far = w.add(ObjectType::Creature, "f", "f", area, [40.0, 0.0, 0.0]);
        let near = w.add(ObjectType::Creature, "n", "n", area, [10.0, 0.0, 0.0]);
        w.get_mut(near).unwrap().state.insert("group", 1);
        w.get_mut(hero).unwrap().creature.perceived.push(near);
        w.tracked = vec![far, near];
        assert_eq!(map_creatures(&w, &[hero], hero), [near, far, hero]);
    }
}
