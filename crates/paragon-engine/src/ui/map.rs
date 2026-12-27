//! The area map and the world map (issue #19): the game's own `map`, `minimap` and `worldmap` movies over what the
//! world holds.
//!
//! **The area map.** The movie loads the picture `Area.Minimap` names (`<layout>_mmap_ph`, else `<layout>_mmap`, a
//! texture of the level's own archive; core's `area_load_minimap`) and places everything in the picture's own pixels:
//! the engine converts each creature's place to them (DAOLib dev/GUI.md, "Minimap and world map":
//! `SharedLibrary.SharedMap.BatchCreatureIDs`, `...BatchCreaturePositionsOrientations` (the first three the camera's,
//! then three a creature), `...BatchCreatureFlags`, then the movie's update call), from the world rectangle the level's
//! layout gives (`Area.MinimapLeft`, `Right`, `Top`, `Bottom`; core's `LevelLayout::minimap*`) and the part of the
//! picture it fills (`Area.MinimapWidth`, `Height`: the layout's texture coordinates, 3137).
//!
//! The movie sets `blendMode = "alpha"` on the picture inside a clip that is no layer, which Ruffle dropped (the
//! picture never showed); our Ruffle fork draws it normally there. The movie then blends the picture with `mapmask`, a
//! picture the engine makes of what the party has explored (no file has it): fog.rs keeps that record and paints it,
//! and it is registered under its name for atlas.rs to find. The same module's grid says which of the area's plot
//! givers, plot destinations and map notes show (`MapNoteVisible`), and core's [`pins`] builds those three lists the
//! movie observes.
//!
//! **The world map.** The movie shows core's record (`world::worldmap`) as `panels::world_map::WorldMapView` gives it,
//! its picture the row of worldmaps (table 171) names; its messages and the journey's leg each frame are core's too
//! (`panels::world_map`), this file only carrying them between the movie and the world.

use crate::conversation::dialogue::talks::Talks;
use crate::save::savegame::SaveTree;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::area_contents::area_minimap;
use crate::world::level::{Install, LevelName};
use bevy::prelude::*;
use paragon_assets::atlas::{Image, decode_dds};
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::fog::{Grid, compose};
use paragon_data::tables::Tables;
use std::collections::HashMap;

use paragon_core::gui::panels::map::{
    AreaMap, Built, MAP_ON_SHOW_DT, MapCreatureInfo, SharedMapBatches, camera_orientation, pins,
    update_shared_map_creatures,
};
use paragon_core::gui::panels::world_map::{TravelPoll, WorldMapView};
use paragon_core::world::worldmap::maps::map_image_name;

/// Returns the controlled party member's `Place`, falling back to the hero when nobody is controlled.
fn controlled_place(world: &paragon_core::world::World) -> Option<&paragon_core::world::state::object::place::Place> {
    let controlled = paragon_core::game::party::selection::controlled(world.party_state());
    world.place(controlled).or_else(|| world.place(world.hero()))
}

/// A level's map as the area's load sets it ([`area_minimap`], `CCArea::Load` 0x0068B1B0), and the picture's size read
/// from the texture chosen (0 by 0 where the install has no such picture).
fn area_map(install: &paragon_assets::Index, layout: &str, resref: &str) -> Option<AreaMap> {
    let mut map = area_minimap(install, layout, resref)?;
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
    /// Generation of [`rules::RulesReplaced`] the cached [`Self::grid`] belongs to.
    rules_generation: u32,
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
}

impl Fog {
    /// Drops cached exploration state when the rules world has been replaced (save load, new game,
    /// or character switch), so an earlier save in the same area never inherits later exploration.
    fn sync_rules_generation(&mut self, rules_generation: u32) -> bool {
        if self.rules_generation != rules_generation {
            self.grid = None;
            self.tag.clear();
            self.layout.clear();
            self.painted = None;
            self.picture = None;
            self.fogged = false;
            self.rules_generation = rules_generation;
            self.version += 1;
            return true;
        }
        false
    }

    /// Ensures the cached explored grid belongs to `(tag, layout)` and records
    /// any newly revealed or visited cells into `told`. Call [`Self::sync_rules_generation`]
    /// first whenever `RulesReplaced` may have advanced. Returns `true` when the area or layout changed.
    fn update_area(
        &mut self,
        world: &paragon_core::world::World,
        tag: &str,
        layout: &str,
        map: &AreaMap,
        saved: impl Fn(&str) -> Option<Vec<u8>>,
        told: &mut MapViewTold,
    ) -> bool {
        if tag.is_empty() {
            return false;
        }
        let area_changed = self.tag != tag || self.layout != layout;
        let has_rect = map.right > map.left && map.top > map.bottom;
        let mut area_switched = false;
        if area_changed || (self.grid.is_none() && has_rect) {
            if area_changed {
                self.painted = None;
                self.fogged = false;
                if self.picture.as_ref().is_some_and(|(t, _)| *t != map.texture) {
                    self.picture = None;
                }
                area_switched = true;
            }
            self.grid = Grid::of_area(world, saved, tag, map);
            tag.clone_into(&mut self.tag);
            layout.clone_into(&mut self.layout);
            self.version += 1;
        }
        let area = controlled_place(world).map(|h| h.area);
        if let Some(grid) = self.grid.as_mut() {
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
                || !world.interface().explored.contains_key(tag) && grid.any()
            {
                told.explored = Some((tag.to_owned(), grid.bytes().to_vec()));
                self.version += 1;
            }
        }
        area_switched
    }
}

/// What the batch builder keeps between frames.
#[derive(Default)]
pub struct Batch {
    /// The area's `North`, by its tag.
    north: Option<(String, i32)>,
    /// The GUI system's accumulator (+0x158) and the count of batches built.
    batches: SharedMapBatches,
    /// The full map shown since its batch was last built (`GUIMap::OnShow` 0x0072F410 builds it), told by the scene
    /// hooks ([`crate::ui::scenes::SceneChange`]).
    map_shown: bool,
    /// Cached localized race names (`RACES_TABLE`) for `Objects.<id>.Stats.RaceName` map tooltips.
    races: HashMap<i32, String>,
    /// Cached `waypointtypes` (table 106) `Icon` strings by waypoint type ID.
    waypoint_icons: std::cell::RefCell<HashMap<i32, String>>,
    /// Last area & plot-assist parameters for which pins were built.
    pins_key: Option<(Option<u32>, bool, i32)>,
    /// Cached committed `GameOptions.PlotAssist` keyed by `Options::kept_generation`.
    plot_assist_cache: Option<(u64, bool, i32)>,
}

/// What [`map_view`] read for the rules, which [`world_map_view`] writes: the area whose map a script revealed, the
/// area's explored cells where they changed, the creatures' icons as a batch moved them, the world's random streams as
/// the mask's stamps left them (each stamp reseeds and draws the CRT stream, core's `stamp_angle`), the pins'
/// `MapNoteVisible` as the full map's show set them, and whether a map screen is up.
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

/// The map views, made each frame while a map movie is up (and the area's map when the level changes). The rules are
/// read here; what the frame changes of them is answered for [`world_map_view`], which writes it after, in the same
/// order.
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
    scenes: Option<MessageReader<crate::ui::scenes::SceneChange>>,
) -> MapViewTold {
    // Read every frame, whatever returns early below, so a show waits for the batch it asks.
    if scenes.is_some_and(|mut s| s.read().any(|c| c.screen == Screen::Map && c.shown)) {
        batch.map_shown = true;
    }
    let settings = crate::settings::Settings::in_world(world);
    let rules_generation = world.get_resource::<rules::RulesReplaced>().map_or(0, |r| r.0);
    let mut fog_reset = fog.sync_rules_generation(rules_generation);
    if talks.is_changed() {
        batch.races.clear();
    }
    let world = rules::rules(world);
    let mut told = MapViewTold::default();
    let (screens_up, map_up, front_end, plot_assist, plot_assist_level) = {
        let t = tree.lock();
        let kept_gen = t.options.kept_generation();
        let (plot_assist, plot_assist_level) = match batch.plot_assist_cache {
            Some((cached_gen, enabled, level)) if cached_gen == kept_gen => (enabled, level),
            _ => {
                let saved = t.options.saved();
                let raw = saved.get(&["GameOptions", "PlotAssist"]);
                let enabled = raw.as_deref() != Some("0");
                let level = raw.and_then(|v| v.parse::<i32>().ok()).unwrap_or(1);
                batch.plot_assist_cache = Some((kept_gen, enabled, level));
                (enabled, level)
            }
        };
        (
            // FadeMap.StartScene reads its pins from FadeMap, but places the player marker
            // from WorldMap.PrimaryMap.PlayerLocation.AreaTag on that same frame.
            t.up(Screen::Map) || t.up(Screen::WorldMap) || t.up(Screen::FadeMap),
            t.up(Screen::Map),
            t.front_end,
            plot_assist,
            plot_assist_level,
        )
    };
    if front_end != 2 {
        if fog_reset {
            registered.0.lock().unwrap().remove("mapmask");
        }
        return told;
    }
    let layout = level.as_deref().map_or("", |l| l.0.as_str());
    if layout.is_empty() {
        if fog_reset {
            registered.0.lock().unwrap().remove("mapmask");
        }
        return told;
    }
    let subject = controlled_place(world);
    let subject_area = subject.and_then(|h| world.get(h.area));
    // The area's resref (+0x80), which names the map's picture where the level has no `_mmi.gff`.
    let resref = subject_area.map_or("", |a| a.resref.as_str());
    if cache.as_ref().is_none_or(|(l, r, _)| *l != layout || *r != resref) {
        let map = area_map(&install.0, layout, resref);
        *cache = Some((layout.to_owned(), resref.to_owned(), map));
    }
    let empty_map = AreaMap::default();
    let map = cache.as_ref().and_then(|(_, _, m)| m.as_ref()).unwrap_or(&empty_map);
    // The fog: the grid of the player's area, the cell of the controlled creature marked as it changes (0x007C9D20).
    let tag = subject_area.map_or_default(|a| a.tag.to_ascii_lowercase());
    let area = subject.map(|h| h.area);
    // Skip fog marking while a level transition is still loading so transient coordinates never mark the map.
    let mode = world.game_mode_controller().mode();
    if mode != paragon_core::gui::GameMode::Loading {
        // The save tree's record of an area is what it kept before this session.
        let saved = |tag: &str| saves.as_deref().and_then(|t| t.area(tag)).map(|a| a.explored);
        fog_reset |= fog.update_area(world, &tag, layout, map, saved, &mut told);
    }
    if fog_reset {
        registered.0.lock().unwrap().remove("mapmask");
    }
    let mut fogged = fog.fogged;
    // The mask, painted again while the full map is up and what it is made of has changed (the exe does it at each
    // update).
    if map_up
        && fog
            .painted
            .as_ref()
            .is_none_or(|(painted, version)| painted != &tag || *version != fog.version)
    {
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
        // The stamps draw the world's CRT stream (`StampBrush` 0x0072F040's `srand` and `rand`): a copy of the streams,
        // which [`world_map_view`] gives back to the world in the same system's run, nothing drawing between.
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
                    fog.grid.as_ref().map_or(0, Grid::count)
                );
                if let Some(path) = &settings.gui.mask_dump {
                    let _ = std::fs::write(path, paragon_gui::gfx::encode_png(&image));
                }
                registered.0.lock().unwrap().insert("mapmask".into(), image);
            }
            None => _ = registered.0.lock().unwrap().remove("mapmask"),
        }
    }
    fog.fogged = fogged;
    let (hx, hy) = subject.map_or((0.0, 0.0), |h| (h.position.x, h.position.y));
    // The area's `North` (`CCArea::ReadAreaFields` 0x00682A70 reads it from the .are), read once for each area.
    if batch.north.as_ref().is_none_or(|(t, _)| *t != tag) {
        let north = install
            .0
            .read(&format!("{tag}.are"))
            .ok()
            .and_then(|b| paragon_assets::Area::parse(&b).ok())
            .map_or(0, |a| a.north);
        batch.north = Some((tag, north));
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
    // Only Explore and Combat call UpdateHostileIndicators (0x00633E10), which checks the minimap toggle
    // and controlled area. GUIMap::OnShow (0x0072F410) uses the same timer independently with a step of -1 s.
    let shown_now = std::mem::take(&mut batch.map_shown) && map_up;
    let (minimap_open, scale, minimap_radius) = {
        let t = tree.lock();
        let radius = if t.controller.console_ui_active() {
            paragon_core::gui::panels::map::CONSOLE_MINIMAP_RADIUS
        } else {
            paragon_core::gui::panels::map::MINIMAP_RADIUS
        };
        (t.minimap_open(), t.minimap_scale, radius)
    };
    let update_minimap = mode.is_explore_or_combat()
        && minimap_open
        && paragon_core::game::party::selection::get_controlled_creature_area(world).is_some();
    let (mut minimap_batch, mut map_batch): (Option<Built>, Option<Built>) = (None, None);
    for (minimap, due, dt) in [
        (true, update_minimap, time.delta_secs()),
        (false, shown_now, MAP_ON_SHOW_DT),
    ] {
        if !due {
            continue;
        }
        // Both scenes share this frame's icon positions until world_map_view writes them back.
        let Some(built) = batch.batches.update(dt, minimap, |step| {
            let icons = told.icons.get_or_insert_default();
            let radius = if minimap { minimap_radius } else { 0.0 };
            update_shared_map_creatures(world, map, (pivot, look), step, scale, radius, icons)
        }) else {
            continue;
        };
        if minimap {
            minimap_batch = Some(built);
        } else {
            map_batch = Some(built);
        }
    }
    let mut creatures = None;
    let source_ids = minimap_batch.as_ref().or(map_batch.as_ref()).map(|b| b.ids.as_slice());
    if let Some(ids) = source_ids {
        let party = world.party_state().membership.active();
        let mut info = HashMap::with_capacity(ids.len());
        for &raw_id in ids {
            if raw_id <= 0 {
                continue;
            }
            let id = raw_id as u32;
            let (Some(o), Some(c)) = (world.get(id), world.creature(id)) else {
                continue;
            };
            let race_name = batch
                .races
                .entry(c.identity.race)
                .or_insert_with_key(|race| {
                    let name = install
                        .0
                        .worksheet_cell(paragon_core::gui::views::RACES_TABLE, *race, "Name")
                        .ok()
                        .and_then(|cell| cell.number());
                    paragon_core::gui::views::race_name(name, |strref| talks.string(strref))
                })
                .clone();
            let level = world.property(id, 15, paragon_core::world::properties::PropertyValue::Total) as i32;
            info.insert(
                id,
                MapCreatureInfo {
                    in_party: party.contains(&id),
                    name: o.name.get_text(|s| talks.string(s)),
                    race_name,
                    level,
                    rank: c.profile.rank,
                },
            );
        }
        creatures = Some(info);
    }
    let Fog { grid, .. } = &mut *fog;
    let pins_key = (area, plot_assist, plot_assist_level);
    let pins_due = minimap_batch.is_some() || shown_now || batch.pins_key != Some(pins_key);
    let built_pins = if pins_due {
        batch.pins_key = Some(pins_key);
        // A pin's name its object's `.Name` (`LocString::GetText` 0x004D1EB0 of its +0xD4), as each list's movie reads
        // it; a map note's picture the Icon column of waypointtypes (table 106), a type with none drawing nothing.
        let mut name = |o: &paragon_core::world::state::object::Object| o.name.get_text(|id| talks.string(id));
        let icon = |kind: i32| {
            batch
                .waypoint_icons
                .borrow_mut()
                .entry(kind)
                .or_insert_with(|| {
                    install
                        .0
                        .worksheet_cell(106, kind, "Icon")
                        .ok()
                        .and_then(|c| c.text().map(str::to_owned))
                        .unwrap_or_default()
                })
                .clone()
        };
        let text = |id: u32| talks.string(id).unwrap_or_default();
        let (lists, notes_visible) = pins(
            world,
            area,
            (plot_assist, plot_assist_level),
            grid.as_ref().filter(|_| shown_now),
            &mut name,
            &icon,
            &text,
        );
        told.notes_visible = notes_visible;
        Some(lists)
    } else {
        None
    };
    let mut t = tree.lock();
    let view = &mut t.mapview;
    if view.map != *map {
        view.map.clone_from(map);
    }
    view.north = north;
    view.pivot = pivot;
    if let Some(built) = minimap_batch {
        view.minimap_batch = built;
    }
    if let Some(built) = map_batch {
        view.map_batch = built;
    }
    if let Some(info) = creatures {
        view.creatures = info;
    }
    if let Some((givers, destinations, notes)) = built_pins {
        view.givers = givers;
        view.destinations = destinations;
        view.notes = notes;
    }
    view.fogged = fog.fogged;
    told.screens_up = screens_up;
    told
}

/// Inputs cached by [`world_map_view`] so idle frames while a map screen is open skip rebuilding
/// [`WorldMapView`] (table 171 reads, filesystem checks, and per-pin talk-table lookups).
#[derive(Default)]
pub struct WorldMapCache {
    world_map_tick: Option<bevy::ecs::change_detection::Tick>,
    talks: Option<std::sync::Arc<paragon_assets::Strings>>,
    install: Option<std::sync::Arc<paragon_assets::Index>>,
    language: String,
    resources: HashMap<i32, String>,
}

/// What [`map_view`] read of the rules kept in them, in the order it was made (the area's reveal taken, its explored
/// cells, the icons), then, while a map screen is up, the world map: the pins of the map the party's area is on (else
/// the wide open world), their states as kept.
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
    (install, talks, mut cache): (Res<Install>, Res<Talks>, Local<WorldMapCache>),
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
            if let Some(mut icon) = objects.entity(id).and_then(|e| map_icons.get_mut(e).ok())
                && icon.0 != at
            {
                icon.0 = at;
            }
        }
    }
    // `SetMapNoteVisible` (0x00697970) on each pinned object, as the full map's show worked it out.
    for (id, visible) in told.notes_visible.into_iter().flatten() {
        if let Some(mut s) = objects.entity(id).and_then(|e| standing.get_mut(e).ok())
            && s.map_marker.map_note_visible != visible
        {
            s.map_marker.map_note_visible = visible;
        }
    }
    if !told.screens_up {
        return;
    }
    let mut t = tree.lock();
    // What the movie wrote: a pin's RecentlyActivated, kept on the pin (it clears it once the flash is shown).
    // Bypass Bevy change detection on the read-only fast path so idle frames do not falsely mark `WorldMap` changed.
    let pin_written =
        paragon_core::gui::panels::world_map::take_recently_activated(&mut t, world_map.bypass_change_detection());
    if pin_written {
        world_map.set_changed();
    }
    let current_talks = talks.strings();
    let talks_changed = match (&cache.talks, &current_talks) {
        (Some(prev), Some(curr)) => !std::sync::Arc::ptr_eq(prev, curr),
        (None, None) => false,
        _ => true,
    };
    let install_changed = !cache
        .install
        .as_ref()
        .is_some_and(|prev| std::sync::Arc::ptr_eq(prev, &install.0));
    let language = paragon_assets::language();
    let language_changed = cache.language != language;
    if install_changed || language_changed {
        cache.resources.clear();
        cache.install = Some(install.0.clone());
        cache.language = language;
    }
    let wm_tick = world_map.last_changed();
    let wm_changed = pin_written || world_map.is_changed() || cache.world_map_tick != Some(wm_tick);
    if !wm_changed && !talks_changed && !install_changed && !language_changed {
        return;
    }
    cache.world_map_tick = Some(wm_tick);
    cache.talks = current_talks;
    // The primary map the scripts set (`SetWorldMapPrimary`), its pins as the script world keeps them; its picture the
    // `Map` text of its row of worldmaps (`MapObject::LoadFromResource`, CALL 0x00701B2A).
    let text = |id: u32| talks.string(id).unwrap_or_default();
    let WorldMapCache {
        resources, language, ..
    } = &mut *cache;
    let resource = |kind: i32| {
        resources
            .entry(kind)
            .or_insert_with(|| {
                let rows = install.0.worksheet_rows(171).unwrap_or_default();
                rows.iter()
                    .copied()
                    .find(|r| *r == kind)
                    .and_then(|r| install.0.worksheet_cell(171, r, "Map").ok()?.text().map(str::to_owned))
                    .map_or_default(|n| map_image_name(&n, language, |file| install.0.has(file)))
            })
            .clone()
    };
    if let Some(view) = WorldMapView::of(&world_map, &text, resource)
        && t.worldmap != view
    {
        t.worldmap = view;
    }
}

/// State kept by [`travel`] to skip queueing an exclusive world step when no journey or area change is active.
#[derive(Default)]
pub struct TravelGate {
    /// Last area seen while `map_movie` is on, so `TravelPoll::area` stays synced across area changes.
    last_area: u32,
    /// True while a non-movie journey leg is in flight (`run_leg_without_movie`), cleared once idle and not loading.
    no_movie_active: bool,
}

/// A leg of a journey, each frame (paragon-core's `panels::world_map::travel_with`).
/// The events it raises to the module (the pre-transition, the close) are delivered at once, with the scripts
/// (`AIMaster::DeliverNow` 0x0064AD80): the game is paused under the world map, and the frame's drain does not run.
/// Checks typed Bevy state first and only queues [`run_travel`] when travel is active or the hero changed areas.
pub fn travel(
    tree: Option<Res<SharedTree>>,
    world_map: Option<Res<paragon_core::world::worldmap::WorldMap>>,
    (hero, party): (
        Option<Res<paragon_core::world::ActiveHero>>,
        Option<Res<paragon_core::game::party::PartyData>>,
    ),
    objects: Option<Res<paragon_core::world::state::object_table::Objects>>,
    places: Query<&paragon_core::world::state::object::place::Place>,
    controller: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    (install, cache, active_module): (
        Option<Res<Install>>,
        Option<Res<crate::scripting::ScriptCache>>,
        Option<Res<paragon_core::world::ActiveModule>>,
    ),
    mut gate: Local<TravelGate>,
    mut commands: Commands,
) {
    use paragon_core::gui::GameMode;
    use paragon_core::gui::panels::world_map::Leg;
    use paragon_core::world::worldmap::journey::TravelState;

    let (Some(tree), Some(world_map), Some(hero), Some(objects), Some(controller)) =
        (tree, world_map, hero, objects, controller)
    else {
        return;
    };
    if install.is_none() || cache.is_none() || active_module.is_none() {
        return;
    }
    let (map_movie, map_leg) = {
        let t = tree.lock();
        (t.map_movie, t.map_leg)
    };
    let should_run = if map_movie {
        let controlled = party
            .as_deref()
            .map_or(hero.0, paragon_core::game::party::selection::controlled);
        let here = objects
            .entity(controlled)
            .and_then(|entity| places.get(entity).ok())
            .or_else(|| objects.entity(hero.0).and_then(|entity| places.get(entity).ok()))
            .map_or(0, |place| place.area);
        let area_changed = std::mem::replace(&mut gate.last_area, here) != here;
        area_changed || map_leg != Leg::None
    } else {
        let travelling = world_map.travel_state() != TravelState::Idle;
        if travelling {
            gate.no_movie_active = true;
            true
        } else if gate.no_movie_active {
            if controller.mode() != GameMode::Loading {
                gate.no_movie_active = false;
            }
            true
        } else {
            false
        }
    };
    if should_run {
        commands.run_system_cached(run_travel);
    }
}

fn run_travel(world: &mut World, mut poll: Local<TravelPoll>) {
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    let mut log = Vec::new();
    rules::with_game(world, |f| {
        paragon_core::gui::panels::world_map::travel_with(&mut tree.lock(), &mut f.game, &mut poll, &mut log);
    });
    for line in log {
        info!("{line}");
    }
}

// A pin can take the party directly back to its last area without a travel animation.
// The remote click runs BEGIN_TRAVEL outside the movie, so FinishScene still sends
// WorldMapClosed 0 (cancel). In camp that tells the module to dismiss the chosen party.
#[cfg(feature = "remote")]
#[derive(Resource)]
struct DirectPinTransition;

#[cfg(feature = "remote")]
pub(crate) fn record_pin_transition(world: &mut paragon_core::world::World) {
    if world.area_transition_asked().is_some() {
        world.ecs_mut().insert_resource(DirectPinTransition);
    }
}

#[cfg(feature = "remote")]
fn pin_close_message<'a>(world: &mut paragon_core::world::World, message: &'a str) -> &'a str {
    if message.split_ascii_whitespace().next() == Some("WorldMap.WorldMapClosed")
        && world.ecs_mut().remove_resource::<DirectPinTransition>().is_some()
    {
        return "WorldMap.WorldMapClosed 1";
    }
    message
}

/// The world map's messages (paragon-core's `panels::map::message_with`). True where it was one. The events a message
/// raises to the module (BEGIN_TRAVEL, the pre-transition, the close) are delivered at once, with the scripts, inside
/// the message (`AIMaster::DeliverNow` 0x0064AD80, the CALLs at 0x00700812, 0x007008AE and 0x007006C6).
pub fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
) -> bool {
    #[cfg(feature = "remote")]
    let message = pin_close_message(world, message);
    let mut log = Vec::new();
    let taken = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        paragon_core::gui::panels::map::message_with(message, &mut tree.lock(), &mut f.game, &mut log)
    });
    for line in log {
        info!("{line}");
    }
    taken
}

/// The highlight key held on the map screen shows every label (`GameModeGUI::HandleMessage_ShowAllGuiLabelsMessage`
/// 0x007182E0, core's `show_all_labels`): the GUI mode's handler, so only that mode answers the key's messages; the
/// call is dropped where the map's movie is not loaded.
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
            tree.lock().invokes.push(call);
        }
    }
}

/// A script's open of the world map (`OpenPrimaryWorldMap`, command 757, or a journey's) shows the screen, as
/// `ClosePrimaryWorldMap` (387) hides it: each call is a request core keeps ([`WorldMap::screen_request`]), carried
/// out in order, so an open after the player closed the map shows it again and a load's world map brings none of the
/// game before's. An open asked while the screen cannot come up (out of the game, another screen closing) waits, with
/// those behind it, until it can, rather than being taken as done (#158).
///
/// [`WorldMap::screen_request`]: paragon_core::world::worldmap::WorldMap::screen_request
pub fn script_open(
    tree: Res<SharedTree>,
    mut world_map: ResMut<paragon_core::world::worldmap::WorldMap>,
    controller: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
) {
    while let Some(up) = world_map.screen_request() {
        let mut t = tree.lock();
        if up {
            if t.front_end != 2 || t.picker.is_some() {
                return;
            }
            // OpenPrimaryWorldMap (0x006FFF40) only sends SetFullScreenGUIMessage("WorldMap"), which the handler
            // (0x0060B260) drops while the world map's GUI status is 0: the open is taken as done and nothing shows.
            let status = world_map.gui_status();
            if !t.up(Screen::WorldMap)
                && t.handle_message_set_full_screen_gui_message(Screen::WorldMap.name(), status, controller.mode())
                    .is_some()
            {
                // Send, 0x006FFFB2
                info!("gui: world map opened (OpenPrimaryWorldMap)");
            }
        } else if t.front_end == 2 && t.up(Screen::WorldMap) {
            t.full_screens.hide_and_unstack(Screen::WorldMap);
        }
        drop(t);
        world_map.take_screen_request();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::state::object::ObjectType;

    #[cfg(feature = "remote")]
    #[test]
    fn remote_direct_pin_closes_as_travel_once_and_leaves_cancels_alone() {
        let mut world = paragon_core::world::World::default();
        let cancel = "WorldMap.WorldMapClosed 0";
        let travel = "WorldMap.WorldMapClosed 1";
        record_pin_transition(&mut world);
        assert_eq!(pin_close_message(&mut world, cancel), cancel);
        world.ask_area_transition("lothering", "north", 1);
        record_pin_transition(&mut world);
        let other = "WorldMap.WorldMapPreTransition";
        assert_eq!(pin_close_message(&mut world, other), other);
        assert_eq!(pin_close_message(&mut world, cancel), travel);
        assert_eq!(pin_close_message(&mut world, cancel), cancel);
        record_pin_transition(&mut world);
        assert_eq!(pin_close_message(&mut world, travel), travel);
        assert_eq!(pin_close_message(&mut world, cancel), cancel);
    }

    fn world_with_hero_at(area_tag: &str, x: f32, y: f32) -> paragon_core::world::World {
        let mut w = paragon_core::world::World::default();
        let area = w.add(ObjectType::Area, area_tag, area_tag, w.module(), CoreVec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.place_mut(hero).unwrap().position = CoreVec3::new(x, y, 0.0);
        paragon_core::game::party::selection::restore_selected(&mut w, hero, hero);
        w
    }

    #[test]
    fn minimap_writeback_only_visits_listed_creatures_and_keeps_their_progress() {
        use bevy::ecs::system::RunSystemOnce;

        let mut w = world_with_hero_at("current", 4.0, 0.0);
        let hero = w.hero();
        w.map_icon_mut(hero).unwrap().0 = Some((0.0, 0.0));
        let other = w.add(ObjectType::Area, "other", "other", w.module(), CoreVec3::ZERO);
        let unseen = w.add(ObjectType::Creature, "npc", "npc", other, CoreVec3::ZERO);
        w.map_icon_mut(unseen).unwrap().0 = Some((8.0, 9.0));

        let mut world = World::new();
        rules::rules_into(&mut world, w);
        let tree = SharedTree::default();
        tree.lock().front_end = 2;
        world.insert_resource(Install(crate::test_support::empty_install()));
        world.insert_resource(tree.clone());
        world.insert_resource(LevelName("current".into()));
        world.init_resource::<Talks>();
        world.init_resource::<crate::ui::portrait::Registered>();
        let mut time = Time::<Real>::default();
        time.advance_by(std::time::Duration::from_millis(100));
        world.insert_resource(time);

        tree.lock().set_value("GUI.MinimapOpen 0");
        assert!(world.run_system_once(map_view).unwrap().icons.is_none());
        tree.lock().set_value("GUI.MinimapOpen 1");
        rules::rules_mut(&mut world)
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Dialog);
        assert!(world.run_system_once(map_view).unwrap().icons.is_none());
        rules::rules_mut(&mut world)
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Combat);
        let icons = world.run_system_once(map_view).unwrap().icons.unwrap();
        assert_eq!(tree.lock().mapview.minimap_batch.ids, [0, hero as i32]);
        let (x, _) = icons[&hero].unwrap();
        assert!(x > 0.0 && x < 4.0, "hero icon jumped to {x}");
        assert!(!icons.contains_key(&unseen), "writeback: {icons:?}");
    }

    /// Reloading an earlier save in the same area and layout replaces the rules world (`RulesReplaced`);
    /// cached fog cells from the later session must not leak into the newly loaded world's `Interface.explored`.
    #[test]
    fn reloading_same_area_save_does_not_leak_previous_session_fog() {
        let map = AreaMap {
            texture: "ost100d_mmap".into(),
            left: 0.0,
            bottom: 0.0,
            right: 64.0,
            top: 64.0,
            width: 1.0,
            height: 1.0,
            pixels: (256.0, 256.0),
            ..AreaMap::default()
        };
        let mut app_world = World::new();
        let mut fog = Fog::default();

        // Session 1: explore a distant branch at (50, 50) in area "ost100ar" / layout "ost100d".
        let session1 = world_with_hero_at("ost100ar", 50.0, 50.0);
        rules::rules_into(&mut app_world, session1);
        let gen1 = app_world.resource::<rules::RulesReplaced>().0;
        let mut told1 = MapViewTold::default();
        fog.sync_rules_generation(gen1);
        fog.update_area(
            rules::rules(&app_world),
            "ost100ar",
            "ost100d",
            &map,
            |_| None,
            &mut told1,
        );
        let (_, explored1) = told1.explored.expect("session 1 marked (50, 50)");
        let mut expected1 = Grid::new(map.left, map.bottom, map.right, map.top);
        assert!(expected1.mark_position(50.0, 50.0));
        assert_eq!(explored1, expected1.bytes());

        // Reload an earlier save in the EXACT SAME area & layout, where hero is back at (4, 4) with empty explored map.
        let earlier_save = world_with_hero_at("ost100ar", 4.0, 4.0);
        rules::unload_module(&mut app_world, earlier_save);
        let gen2 = app_world.resource::<rules::RulesReplaced>().0;
        assert_ne!(gen1, gen2, "unload_module must bump RulesReplaced");

        let mut told2 = MapViewTold::default();
        fog.sync_rules_generation(gen2);
        fog.update_area(
            rules::rules(&app_world),
            "ost100ar",
            "ost100d",
            &map,
            |_| None,
            &mut told2,
        );
        let (_, explored2) = told2.explored.expect("reloaded save marked hero's fresh cell (4, 4)");
        let mut expected2 = Grid::new(map.left, map.bottom, map.right, map.top);
        assert!(expected2.mark_position(4.0, 4.0));
        assert_eq!(
            explored2,
            expected2.bytes(),
            "reloaded same-area save must contain only its own explored cells, with zero leak from the later session"
        );
        assert_ne!(explored2, explored1);
    }

    #[test]
    fn map_view_uses_controlled_creature_area_and_committed_plot_assist() {
        use bevy::ecs::system::RunSystemOnce;

        let mut w = paragon_core::world::World::default();
        let area_hero = w.add(ObjectType::Area, "area_hero", "area_hero", w.module(), CoreVec3::ZERO);
        let area_ctrl = w.add(ObjectType::Area, "area_ctrl", "area_ctrl", w.module(), CoreVec3::ZERO);
        let hero = w.hero();
        let follower = w.add(ObjectType::Creature, "follower", "follower", area_ctrl, CoreVec3::ZERO);
        w.put_in_area(hero, area_hero);
        w.place_mut(hero).unwrap().position = CoreVec3::new(1.0, 1.0, 0.0);
        w.put_in_area(follower, area_ctrl);
        w.place_mut(follower).unwrap().position = CoreVec3::new(10.0, 12.0, 0.0);
        paragon_core::game::party::selection::restore_selected(&mut w, follower, follower);

        let mut world = World::new();
        rules::rules_into(&mut world, w);
        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.front_end = 2;
            t.options =
                paragon_core::gui::panels::options::Options::from_texts(Some("[GameOptions]\nPlotAssist=1\n"), None);
            // Live uncommitted change must not take effect until OK commits options.
            t.options.set("GameOptions.PlotAssist", "0");
            t.full_screens.show_only(Screen::Map);
        }
        let install = crate::test_support::fresh_empty_install();
        // The level's minimap, from the origin to (60, 60): an area with no map rectangle has no explored grid to mark.
        let mmi = crate::world::level::area_contents::tests::yard_mmi();
        install.add_virtual_file("test", "area_ctrl_mmi.gff", mmi);
        world.insert_resource(Install(install));
        world.insert_resource(tree.clone());
        world.insert_resource(LevelName("area_ctrl".into()));
        world.init_resource::<Talks>();
        world.init_resource::<crate::ui::portrait::Registered>();
        let mut time = Time::<Real>::default();
        time.advance_by(std::time::Duration::from_millis(100));
        world.insert_resource(time);

        let told = world.run_system_once(map_view).unwrap();
        assert_eq!(told.explored.as_ref().map(|(t, _)| t.as_str()), Some("area_ctrl"));
        assert!(
            tree.lock()
                .options
                .saved()
                .get(&["GameOptions", "PlotAssist"])
                .as_deref()
                == Some("1")
        );
    }

    #[test]
    fn fog_empty_rect_with_texture_does_not_bump_version_every_frame() {
        let mut w = world_with_hero_at("empty_rect_area", 5.0, 5.0);
        let empty_rect = AreaMap {
            texture: "some_mmap".into(),
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
            top: 0.0,
            ..AreaMap::default()
        };
        let mut fog = Fog::default();
        let mut told = MapViewTold::default();
        assert!(fog.update_area(&w, "empty_rect_area", "empty_rect", &empty_rect, |_| None, &mut told));
        assert!(fog.grid.is_none());
        let v1 = fog.version;

        // Subsequent frames in the same area with an empty rectangle must NOT bump `fog.version`.
        assert!(!fog.update_area(&w, "empty_rect_area", "empty_rect", &empty_rect, |_| None, &mut told));
        assert_eq!(fog.version, v1);

        // Once a valid rectangle arrives for the same area, `grid` builds once and then stabilizes
        // once `world_map_view` writes `told.explored` back to `Interface::explored`.
        let valid_rect = AreaMap {
            right: 64.0,
            top: 64.0,
            ..empty_rect
        };
        assert!(!fog.update_area(&w, "empty_rect_area", "empty_rect", &valid_rect, |_| None, &mut told));
        assert!(fog.grid.is_some());
        if let Some((tag, bytes)) = told.explored.take() {
            w.interface_mut().explored.insert(tag, bytes);
        }
        let v2 = fog.version;
        assert!(v2 > v1);
        assert!(!fog.update_area(&w, "empty_rect_area", "empty_rect", &valid_rect, |_| None, &mut told));
        assert_eq!(fog.version, v2);
    }

    #[test]
    fn world_map_view_skips_rebuilds_on_idle_frames_and_rebuilds_on_changes() {
        use paragon_core::world::worldmap::maps::MapDef;
        use paragon_formats::{talk_tables, tlk};
        use std::sync::Arc;

        let mut app = App::new();
        let mut core_world = world_with_hero_at("lothering", 1.0, 1.0);
        core_world.add_world_maps(vec![MapDef {
            name: "ferelden.map".into(),
            tag: "ferelden".into(),
            kind: 1,
            ..default()
        }]);
        let map_id = core_world.world_map().map_tagged("ferelden").unwrap();
        core_world.set_world_map_primary(map_id);
        core_world.world_map_mut().set_gui_status(2);
        rules::rules_into(app.world_mut(), core_world);

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.front_end = 2;
            t.full_screens.show_only(Screen::WorldMap);
        }
        app.insert_resource(tree.clone())
            .insert_resource(Install(crate::test_support::fresh_empty_install()))
            .insert_resource(LevelName("lothering".into()))
            .insert_resource(Talks::default())
            .init_resource::<crate::ui::portrait::Registered>()
            .init_resource::<Time<Real>>()
            .add_systems(Update, map_view.pipe(world_map_view));

        // Frame 1: initial build populates `tree.worldmap`.
        app.update();
        assert_eq!(tree.lock().worldmap.map_tag, "ferelden");
        assert_eq!(tree.lock().worldmap.gui_status, 2);

        // Frame 2 (idle): sentinel overwrite survives because `world_map_view` skips rebuilding.
        tree.lock().worldmap.map_tag = "sentinel".into();
        app.update();
        assert_eq!(tree.lock().worldmap.map_tag, "sentinel");

        // Mutating `WorldMap` triggers a rebuild.
        app.world_mut()
            .resource_mut::<paragon_core::world::worldmap::WorldMap>()
            .set_gui_status(1);
        app.update();
        assert_eq!(tree.lock().worldmap.map_tag, "ferelden");
        assert_eq!(tree.lock().worldmap.gui_status, 1);

        // Switching talk tables also triggers a rebuild even when `WorldMap` did not change.
        tree.lock().worldmap.map_tag = "sentinel".into();
        let mut tables = talk_tables::TalkTables::new();
        tables.push(talk_tables::Entry {
            name: "core".into(),
            file: "core".into(),
            female: false,
            table: Arc::new(tlk::Table::parse(tlk::encode(&[(1, Some("Ferelden"))])).unwrap()),
        });
        app.insert_resource(Talks::from_tables(tables));
        app.update();
        assert_eq!(tree.lock().worldmap.map_tag, "ferelden");
    }
}
