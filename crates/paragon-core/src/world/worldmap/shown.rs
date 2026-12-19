//! Which map is shown and where the party is on it: the primary map (the one shown and travelled on), the secondary
//! (the one the movie's toggle swaps to), each map's player pin, the GUI status and the screen asked for.
//!
//! A map is made primary or secondary by a script (`SetWorldMapPrimary`, `SetWorldMapSecondary`), by the movie's swap
//! and by a save's load. Each of these, and every area load (its step 1), ends by putting each shown map's player pin
//! at the first of its pins whose area is the current one; a map with no such pin keeps the pin it had
//! (`WorldMap::RefreshPlayerPins` 0x00700A90). A script can also put the player pin on any pin of a map's own
//! (`SetWorldMapPlayerLocation`).

use crate::world::World;
use crate::world::worldmap::WorldMap;

impl WorldMap {
    /// `MapObject::SetPlayerLocationByPinId` (0x007C68E0) accepts a live location on this map.
    /// Both the VM command and area refresh use this check.
    pub fn set_player_location(&mut self, map: u32, pin: u32) -> bool {
        if let Some(m) = self.maps.get_mut(&map)
            && self.pins.contains_key(&pin)
            && m.pins.contains(&pin)
        {
            m.player = Some(pin);
            return true;
        }
        false
    }

    /// `ScriptBackend::ForScript_SetWorldMapGuiStatus` (0x006FFB00): stored as given.
    pub fn set_gui_status(&mut self, status: i32) {
        self.gui_status = status;
    }

    /// `OpenPrimaryWorldMap` (0x006FFF40): the world map's screen asked for, whether or not a primary map is set, and the
    /// ask kept for the host as a request of its own ([`WorldMap::screen_request`]). The interface refuses it while the
    /// GUI status is 0 (0x0060B260).
    pub fn open_screen(&mut self) {
        self.screen_asked = true;
        self.screen_requests.push_back(true);
    }

    /// `ClosePrimaryWorldMap` (0x006FFFF0): the screen hidden, a request of its own for the host.
    pub fn close_screen(&mut self) {
        self.screen_asked = false;
        self.screen_requests.push_back(false);
    }

    /// Marks the screen down without enqueuing a synthetic `ClosePrimaryWorldMap` host request
    /// (`WorldMap::HandleMessage_WorldMapClosedMessage` 0x00700610 does not send `HideFullScreenGUIMessage`).
    pub(super) fn mark_screen_closed(&mut self) {
        self.screen_asked = false;
    }

    /// Marks the screen open without enqueuing a redundant `OpenPrimaryWorldMap` host request when
    /// `Screen::WorldMap` is already shown (`WorldMap::StartTravelling` 0x00700990 checks `!ui->shown`).
    pub(super) fn mark_screen_shown(&mut self) {
        self.screen_asked = true;
    }

    /// The map of an id, none where the id is not a map (`CClientExoApp::GetMapObjectById` 0x005D5A00 tests the type).
    fn map_id(&self, id: u32) -> Option<u32> {
        self.maps.contains_key(&id).then_some(id)
    }
}

impl World {
    /// `ScriptBackend::ForScript_SetWorldMapPrimary` (0x00700D80): the map of the id made primary (none where the id is
    /// not a map), then the player pins found again.
    pub fn set_world_map_primary(&mut self, map: u32) {
        self.world_map_mut().primary = self.world_map().map_id(map);
        self.refresh_player_pins();
    }

    /// `ScriptBackend::ForScript_SetWorldMapSecondary` (0x00700DB0): as the primary's.
    pub fn set_world_map_secondary(&mut self, map: u32) {
        self.world_map_mut().secondary = self.world_map().map_id(map);
        self.refresh_player_pins();
    }

    /// The movie's `WorldMapSwapMaps` (0x00701240, `WorldMap::SwapMaps` 0x00700E00): with both maps set, the secondary
    /// made primary and the old primary secondary, each through its setter; with either unset, nothing. False where
    /// nothing was swapped.
    pub fn world_map_swap_maps(&mut self) -> bool {
        let (Some(primary), Some(secondary)) = (self.world_map().primary, self.world_map().secondary) else {
            return false;
        };
        self.set_world_map_primary(secondary);
        self.set_world_map_secondary(primary);
        true
    }

    /// `WorldMap::RefreshPlayerPins` (0x00700A90): with a current area (the module's, `CCModule::CurrentArea`
    /// 0x005FE470), on the primary map and then the secondary, the first pin whose area is the current area's tag
    /// (compared exactly) becomes the player pin; a map with none keeps its pin.
    pub fn refresh_player_pins(&mut self) {
        let Some(area) = crate::game::party::selection::current_area(self)
            .and_then(|a| self.get(a))
            .map(|a| a.tag.clone())
        else {
            return;
        };
        let wm = self.world_map_mut();
        for map in [wm.primary, wm.secondary].into_iter().flatten() {
            if let Some(pin) = wm.first_pin_of_area(map, &area) {
                wm.set_player_location(map, pin);
            }
        }
    }
}
