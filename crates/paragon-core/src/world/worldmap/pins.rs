//! A pin's status and name, as the scripts and the Fade map's movie change them.
//!
//! A script sets a pin's status (`SetWorldMapLocationStatus`). The first time a pin becomes active it is marked as
//! having been active and, unless the script suppresses it, flashes (the movie's `RecentlyActivated`); no later
//! activation flashes. A status that differs from the pin's moves the old one into `LastState`, which the Fade map's
//! movie reads to animate what changed since its last opening, and writes back with the status it showed. A script can
//! also give the pin a name of its own (`SetWorldMapLocationLocName`).

use crate::world::worldmap::{PinStatus, WorldMap};

impl WorldMap {
    /// `MapLocation::SetStatus` (0x0066DA00), in its order: a pin never active, not active now and set active is marked
    /// as active once and, unless `suppress_flash`, flashes; then a status other than the pin's moves the pin's into
    /// `LastState` and takes its place. The same status changes nothing.
    pub fn set_pin_status(&mut self, pin: u32, status: PinStatus, suppress_flash: bool) {
        let Some(p) = self.pins.get_mut(&pin) else { return };
        if !p.activated_once && p.status != PinStatus::ACTIVE && status == PinStatus::ACTIVE {
            p.activated_once = true;
            if !suppress_flash {
                p.recently_activated = true;
            }
        }
        if status != p.status {
            p.last_state = p.status;
            p.status = status;
        }
    }

    /// `MapLocation::SetLocName` (0x00652600): the pin's name the string id, unchecked against the talk table.
    pub fn set_pin_name(&mut self, pin: u32, name: u32) {
        if let Some(p) = self.pins.get_mut(&pin) {
            p.name.strref = (name != super::NO_STRING).then_some(name as i32);
            p.name.text = None;
        }
    }

    /// The world map's movie writes a pin's `RecentlyActivated` back once it has shown the flash (the attribute is the
    /// pin's own, `MapLocation` +0x1A8, set through the data tree), so the pin flashes once; a save keeps what it holds
    /// (16789).
    pub fn set_pin_recently_activated(&mut self, pin: u32, recently_activated: bool) {
        if let Some(p) = self.pins.get_mut(&pin) {
            p.recently_activated = recently_activated;
        }
    }

    /// The Fade map's movie writes each pin's `LastState` back with the status it showed (`FadeMap.StartScene`, through
    /// the data tree), so its next opening animates only what changed since.
    pub fn set_pin_last_state(&mut self, pin: u32, last_state: PinStatus) {
        if let Some(p) = self.pins.get_mut(&pin) {
            p.last_state = last_state;
        }
    }
}
