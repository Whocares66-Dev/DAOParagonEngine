//! The world map's script commands: each pops its arguments and asks the world map (world/worldmap.rs). Most do nothing
//! where there is no module, which holds the world map (`CClientExoApp::GetWorldMap` 0x005D57E0 is null then); a pin's
//! status, its name and a map's player pin are set whatever the module. A failed pop fails the script.

use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_bool;
use crate::scripting::commands::names::{CLOSE_PRIMARY_WORLD_MAP, OPEN_PRIMARY_WORLD_MAP, SET_WORLD_MAP_PRIMARY};
use crate::scripting::machine::Machine;
use crate::world::worldmap::PinStatus;
use crate::world::worldmap::WorldMap;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    /// The world map, where the module that holds it exists.
    fn module_world_map(&mut self) -> Option<&mut WorldMap> {
        self.has_module().then(|| self.game.world.world_map_mut())
    }

    /// `SetWorldMapLocationStatus(pin, status[, suppress flash])` (0x0066DC90 over `MapLocation::SetStatus`
    /// 0x0066DA00): the flag is popped only for more than two arguments (0x0066DCD2), else no suppression.
    pub(crate) fn set_world_map_location_status(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let pin = m.pop_object()?;
        let status = m.pop_int()?;
        let suppress = opt_bool(m, args, 3, false)?;
        self.game
            .world
            .world_map_mut()
            .set_pin_status(pin, PinStatus(status), suppress);
        Ok(())
    }

    /// `SetWorldMapPlayerLocation(map, pin)` (0x00664EF0).
    pub(crate) fn set_world_map_player_location(&mut self, m: &mut Machine) -> Result<(), String> {
        let map = m.pop_object()?;
        let pin = m.pop_object()?;
        self.game.world.world_map_mut().set_player_location(map, pin);
        Ok(())
    }

    /// `SetWorldMapGuiStatus(status)` (0x00664EB0).
    pub(crate) fn set_world_map_gui_status(&mut self, m: &mut Machine) -> Result<(), String> {
        let status = m.pop_int()?;
        if let Some(wm) = self.module_world_map() {
            wm.set_gui_status(status);
        }
        Ok(())
    }

    /// Open (0x00664FD0), close (0x00664FF0) and complete a random encounter (0x006651A0)
    /// take no arguments and succeed without dispatch when the module has no map.
    pub(crate) fn world_map_action(&mut self, command: u16) -> Result<(), String> {
        match (command, self.module_world_map()) {
            (OPEN_PRIMARY_WORLD_MAP, Some(wm)) => wm.open_screen(),
            (CLOSE_PRIMARY_WORLD_MAP, Some(wm)) => wm.close_screen(),
            (_, Some(_)) => self.game.world.world_map_complete_random_encounter(),
            _ => {}
        }
        Ok(())
    }

    /// `SetWorldMapLocationLocName(pin, strref)` (0x006651C0): the object popped first, the int second; the int's bits
    /// are the string id (`LocString::LocString` 0x004D1C70 takes it unsigned), so a negative one is that id.
    pub(crate) fn set_world_map_location_loc_name(&mut self, m: &mut Machine) -> Result<(), String> {
        let pin = m.pop_object()?;
        let id = m.pop_int()?;
        self.game.world.world_map_mut().set_pin_name(pin, id as u32);
        Ok(())
    }

    /// `WorldMapStartTravelling(area, waypoint[, start pin])` (0x00665060): the start pin is popped only for more than
    /// two arguments (0x006650FF) and taken where it is a pin (`GetMapLocationById` 0x005D5A50).
    pub(crate) fn world_map_start_travelling(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let area = m.pop_string()?;
        let waypoint = m.pop_string()?;
        let start = if args > 2 { Some(m.pop_object()?) } else { None };
        if self.module_world_map().is_none() {
            return Ok(());
        }
        let start = start.filter(|&pin| self.game.world.world_map().pin(pin).is_some());
        self.game.world.world_map_start_travelling(&area, &waypoint, start);
        Ok(())
    }

    /// Both setters pop the map before the module check. A failed pop stops the script
    /// even with no module (primary 0x00664F50, secondary 0x00664F90).
    pub(crate) fn set_world_map_map(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let map = m.pop_object()?;
        if self.has_module() {
            if command == SET_WORLD_MAP_PRIMARY {
                self.game.world.set_world_map_primary(map);
            } else {
                self.game.world.set_world_map_secondary(map);
            }
        }
        Ok(())
    }
}
