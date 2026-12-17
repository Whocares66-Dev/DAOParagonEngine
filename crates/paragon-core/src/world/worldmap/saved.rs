//! The world map in a save: what the module's `WRLD` struct keeps of the record, and its load.
//!
//! A save keeps the primary and secondary maps by tag, the GUI status and the last pin clicked, and for each map its
//! tag and id, its player pin by area, both route lists and, for each pin, its tag, id, status, last status, flash, "active
//! once" byte and name (`WorldMap::WriteToSave` 0x00700FE0, `MapObject::SaveToStruct` 0x007C61B0,
//! `MapLocation::SaveToStruct` 0x007F6B60). It does not keep the journey: its state, its begun transition and the
//! encounter's area and waypoint.
//!
//! The load, in order (`WorldMap::ReadFromSave` 0x00701250, then `ApplyLoadedMaps` 0x00701120):
//! 1. Each saved map is matched with a map by tag and loaded (`MapObject::LoadFromSave` 0x007C7DD0): each saved pin
//!    matched by tag and loaded (`MapLocation::LoadFromSave` 0x007F7090), the two route lists replaced (even by empty
//!    ones), and the player pin made the first pin whose area is the saved one, kept where none is. A map or pin the
//!    save has and the files have not is passed by; one the save lacks keeps its file's values.
//!    The maps and pins register under their saved ObjectIDs after matching, in resource order.
//! 2. The primary and secondary are the maps of the saved tags, none where no map has the tag; the GUI status and the
//!    last pin clicked are taken as saved.
//! 3. The primary and then the secondary, where set, are set again through their setters, each finding the player pins
//!    again for the current area.

use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::{ObjectType, TlkString};
use crate::world::worldmap::PinStatus;
use std::collections::HashMap;

/// The world map as a save holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedWorldMap {
    /// The primary and secondary maps' tags, empty for none (16781, 16782).
    pub primary: String,
    pub secondary: String,
    /// `GUIStatus` (16790).
    pub gui_status: i32,
    /// `LastClickedPinIndex` (16791).
    pub last_clicked_pin: u32,
    /// Each map in the record's order (16783).
    pub maps: Vec<SavedMap>,
}

/// A map as a save holds it (`MAPO`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedMap {
    /// ObjectID (23), read before registration at 0x007C7DD0.
    pub id: Option<u32>,
    /// 16784.
    pub tag: String,
    /// The player pin's area (16785), empty where the map has no player pin (the field is not written then, and its
    /// read's default is empty).
    pub player_area: String,
    /// The route's points before the random encounter and after it (16796, 16797).
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
    /// Each pin in the map's order (16786).
    pub pins: Vec<SavedPin>,
}

/// A pin as a save holds it (`MAPL`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedPin {
    /// ObjectID (23), read before registration at 0x007F7090.
    pub id: Option<u32>,
    /// 16787.
    pub tag: String,
    /// `State` (16788).
    pub status: PinStatus,
    /// `LastState` (16793).
    pub last_state: PinStatus,
    /// `RecentlyActivated` (16789): on where the saved byte is 1.
    pub recently_activated: bool,
    /// The "active once" byte (16792); none where the save lacks the field, which keeps the pin's own.
    pub activated_once: Option<bool>,
    /// The pin's LocString (16798), omitted on load if its resolved text is empty.
    pub name: Option<TlkString>,
}

impl World {
    /// The world map as a save keeps it.
    pub fn world_map_for_save(&self) -> SavedWorldMap {
        let wm = self.world_map();
        let tag_of = |map: Option<(u32, &super::Map)>| map.map_or_else(String::new, |(_, m)| m.tag.clone());
        SavedWorldMap {
            primary: tag_of(wm.primary()),
            secondary: tag_of(wm.secondary()),
            gui_status: wm.gui_status,
            last_clicked_pin: wm.last_clicked_pin,
            maps: wm
                .maps()
                .map(|(id, m)| SavedMap {
                    id: Some(id),
                    tag: m.tag.clone(),
                    player_area: wm.player_area(m).to_owned(),
                    before: m.before.clone(),
                    after: m.after.clone(),
                    pins: wm
                        .pins_of(id)
                        .map(|(pin, p)| SavedPin {
                            id: Some(pin),
                            tag: p.def.tag.clone(),
                            status: p.status,
                            last_state: p.last_state,
                            recently_activated: p.recently_activated,
                            activated_once: Some(p.activated_once),
                            name: Some(p.name.clone()),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Loads the world map from a save, in the order the head of this file gives.
    pub fn read_world_map_from_save(&mut self, saved: &SavedWorldMap) {
        let mut ids = HashMap::new();
        for map in &saved.maps {
            self.read_map_from_save(map, &mut ids);
        }
        self.register_map_objects(&ids);
        let wm = self.world_map_mut();
        wm.primary = wm.map_tagged(&saved.primary);
        wm.secondary = wm.map_tagged(&saved.secondary);
        wm.gui_status = saved.gui_status;
        wm.last_clicked_pin = saved.last_clicked_pin;
        if let Some(primary) = wm.primary {
            self.set_world_map_primary(primary);
        }
        if let Some(secondary) = self.world_map().secondary {
            self.set_world_map_secondary(secondary);
        }
    }

    /// Free the provisional ids before restoring the module. Keep the map data until all tags
    /// have been matched, so a swap never sees another map or pin as a genuine id conflict.
    pub fn unregister_world_map_objects(&mut self) {
        let wm = self.world_map();
        let ids: Vec<_> = wm.maps.keys().chain(wm.pins.keys()).copied().collect();
        for id in ids {
            if self
                .get(id)
                .is_some_and(|o| matches!(o.kind, ObjectType::Map | ObjectType::MapPatch))
            {
                self.despawn_object(id);
            }
        }
    }

    /// ApplyLoadedMaps (0x00701120) registers each map (0x007C63C0) followed by its pins
    /// (0x007F6A80). AddObjectWithId (0x004D6610) resolves occupied ids in the requested pool.
    fn register_map_objects(&mut self, ids: &HashMap<u32, Option<u32>>) {
        self.unregister_world_map_objects();
        let module = self.module();
        let wm = self.world_map_mut();
        let mut maps = std::mem::take(&mut wm.maps);
        let mut pins = std::mem::take(&mut wm.pins);
        for old in std::mem::take(&mut wm.map_order) {
            let mut map = maps.remove(&old).expect("map in resource order");
            let wanted = ids.get(&old).copied().flatten();
            let id = self.add_as(wanted, ObjectType::Map, &map.tag, &map.tag, module, Vec3::ZERO);
            let player = map.player;
            for slot in &mut map.pins {
                let mut pin = pins.remove(slot).expect("pin of the map");
                let wanted = ids.get(slot).copied().flatten();
                let tag = &pin.def.tag;
                let new = self.add_as(wanted, ObjectType::MapPatch, tag, tag, module, Vec3::ZERO);
                if player == Some(*slot) {
                    map.player = Some(new);
                }
                pin.map = id;
                self.world_map_mut().pins.insert(new, pin);
                *slot = new;
            }
            let wm = self.world_map_mut();
            wm.map_order.push(id);
            wm.maps.insert(id, map);
        }
    }

    /// One map's load (`MapObject::LoadFromSave` 0x007C7DD0): its pins, its route, its player pin by area.
    fn read_map_from_save(&mut self, saved: &SavedMap, ids: &mut HashMap<u32, Option<u32>>) {
        let wm = self.world_map_mut();
        let Some(id) = wm.map_tagged(&saved.tag) else { return };
        ids.insert(id, saved.id);
        for pin in &saved.pins {
            if let Some(old) = wm.pin_tagged(id, &pin.tag)
                && let Some(p) = wm.pins.get_mut(&old)
            {
                ids.insert(old, pin.id);
                // `MapLocation::LoadFromSave` 0x007F7090: the name where its text is not empty, `LastState`, `State`
                // (through its setter, not the status rule), the flash, the once byte where the save has it.
                if let Some(name) = &pin.name {
                    p.name.clone_from(name);
                }
                p.last_state = pin.last_state;
                p.status = pin.status;
                p.recently_activated = pin.recently_activated;
                if let Some(once) = pin.activated_once {
                    p.activated_once = once;
                }
            }
        }
        let player = wm.first_pin_of_area(id, &saved.player_area);
        let map = wm.maps.get_mut(&id).expect("found by tag");
        map.before.clone_from(&saved.before);
        map.after.clone_from(&saved.after);
        if player.is_some() {
            map.player = player;
        }
    }
}
