//! The maps come to exist with the module: what a `.map` file gives, an add-in's map merged into its parent, and each
//! map and pin made an object a script finds by its tag.
//!
//! In order, as `CCModule::Load` (0x00605430) runs it:
//! 1. Every `.map` resource is read, in the order the resource manager lists them (`WorldMap::LoadMapResources`
//!    0x00701990; the host reads the files, paragon-data's `world_maps`).
//! 2. A map whose parent names another loaded map gives that map its pins and trails, after the parent's own, and is
//!    dropped (`WorldMap::MergeLoadedMaps` 0x00701550, `MapObject::CopyPinsFrom` 0x007C9440).
//! 3. Each map left and each of its pins becomes an object of the module, found by its tag (`WorldMap::ApplyLoadedMaps`
//!    0x00701120, `MapObject::RegisterObjects` 0x007C63C0, `MapLocation::RegisterObject` 0x007F6A80).
//!
//! The map's picture is named from its row of `worldmaps` and the client's language ([`map_image_name`]); the Fade map
//! is the map of the resource `fade_map.map` ([`super::WorldMap::fade_map`]).

use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::worldmap::{Map, Pin, WorldMap};

/// A map as its `.map` file gives it (`MapObject::LoadFromResource` 0x007C8E40).
#[derive(Clone, Debug, Default)]
pub struct MapDef {
    /// Its resource's name, as the resource manager lists it (`wide_open_world.map`).
    pub name: String,
    /// `MapMapParentResRef` (24012): the map whose pins and trails it adds to, without its `.map`; empty for none.
    pub parent: String,
    /// `MapTag` (24000).
    pub tag: String,
    /// `MapWorldMap` (24001): its row of `worldmaps`.
    pub kind: i32,
    pub pins: Vec<PinDef>,
    /// `MapTrailList` (24014).
    pub trails: Vec<TrailDef>,
}

/// A trail as the file gives it: the tags of the pins at its ends (24015, 24016) and its points on the picture from the
/// first to the second (24017).
#[derive(Clone, Debug, Default)]
pub struct TrailDef {
    pub pins: (String, String),
    pub points: Vec<(i32, i32)>,
}

/// A pin as the file gives it (`MapLocation::LoadFromResource` 0x007F6CE0).
#[derive(Clone, Debug)]
pub struct PinDef {
    pub tag: String,
    /// The name's string id (24006).
    pub name: u32,
    pub tooltip: u32,
    /// The area it leads to, by tag (24008).
    pub area: String,
    /// The waypoint to arrive at (24013); empty for the scripts' own table.
    pub waypoint: String,
    pub terrain: i32,
    /// The movie's picture of the pin (24010).
    pub icon: i32,
    /// The pin's status at the start (24003).
    pub state: i32,
    pub x: i32,
    pub y: i32,
}

/// The resource of the Fade map, which `WorldMap.FadeMap` names (0x00701B5D compares the resource's name with it).
const FADE_MAP: &str = "fade_map.map";

/// The language a map's picture falls back to (0x007C914F, the string appended where the language's picture is
/// missing).
pub const FALLBACK_LANGUAGE: &str = "en-us";

/// Merges each add-in's map into its parent, in one pass over the maps in the order listed (`WorldMap::MergeLoadedMaps`
/// 0x00701550). A map whose parent names a loaded map (the first whose resource name is the parent with `.map` after
/// it, compared without case: `FindLoadedMapByName` 0x00700F50) is taken out of the list; when that map has no parent
/// of its own, the child's pins and trails are first appended to it (`CopyPinsFrom` 0x007C9440). So a child of a child
/// is dropped with its pins, and a map whose parent is not loaded stays a map of its own.
pub fn merge_loaded_maps(mut maps: Vec<MapDef>) -> Vec<MapDef> {
    let mut i = 0;
    while i < maps.len() {
        let Some(parent) = loaded_parent(&maps, i) else {
            i += 1;
            continue;
        };
        // A parent that has a parent of its own takes nothing (its +0x148, the parent name's length, tested at
        // 0x007015B3).
        let takes = maps[parent].parent.is_empty();
        let child = maps.remove(i);
        if takes {
            let parent = if parent > i { parent - 1 } else { parent };
            maps[parent].pins.extend(child.pins);
            maps[parent].trails.extend(child.trails);
        }
    }
    maps
}

/// The index of the map the `i`th names as its parent, none where it names none or one not loaded.
fn loaded_parent(maps: &[MapDef], i: usize) -> Option<usize> {
    let parent = &maps[i].parent;
    if parent.is_empty() {
        return None;
    }
    let name = format!("{parent}.map");
    maps.iter().position(|m| m.name.eq_ignore_ascii_case(&name))
}

/// The world map's picture for a `worldmaps` row's `Map` text: `<text>_<language>.dds`, and `<text>_en-us.dds` where
/// the install has no picture in the client's language (`MapObject::LoadFromResource` 0x007C8E40: the language joined
/// at 0x007C9019, the fall back at 0x007C914F where `HasResource` answers false).
pub fn map_image_name(text: &str, language: &str, has: impl Fn(&str) -> bool) -> String {
    let named = format!("{text}_{language}.dds");
    if has(&named) {
        named
    } else {
        format!("{text}_{FALLBACK_LANGUAGE}.dds")
    }
}

impl WorldMap {
    /// `WorldMap.FadeMap` (+0x88): the map of the resource `fade_map.map` (0x00701B5D), whatever its tag.
    pub fn fade_map(&self) -> Option<(u32, &Map)> {
        self.maps().find(|(_, m)| m.resource == FADE_MAP)
    }
}

impl World {
    /// Makes the module's maps from their files (`WorldMap::LoadMapResources` 0x00701990, then `ApplyLoadedMaps`
    /// 0x00701120): the add-ins' maps merged into their parents ([`merge_loaded_maps`]), then each map and each of its
    /// pins an object of the module found by its tag, a pin at its file's status.
    pub fn add_world_maps(&mut self, defs: Vec<MapDef>) {
        for def in merge_loaded_maps(defs) {
            self.add_world_map(def);
        }
    }

    fn add_world_map(&mut self, def: MapDef) {
        let module = self.module();
        let map = self.add(ObjectType::Map, &def.tag, &def.tag, module, Vec3::ZERO);
        let mut pins = Vec::with_capacity(def.pins.len());
        for pin in def.pins {
            let id = self.add(ObjectType::MapPatch, &pin.tag, &pin.tag, module, Vec3::ZERO);
            self.world_map_mut().pins.insert(id, Pin::new(map, pin));
            pins.push(id);
        }
        let record = Map {
            resource: def.name,
            tag: def.tag,
            kind: def.kind,
            pins,
            trails: def.trails,
            ..Map::default()
        };
        let wm = self.world_map_mut();
        wm.map_order.push(map);
        wm.maps.insert(map, record);
    }
}
