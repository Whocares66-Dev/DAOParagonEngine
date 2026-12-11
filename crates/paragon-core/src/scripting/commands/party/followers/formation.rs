use crate::game::commands::Location;
use crate::game::commands::script_commands;
use crate::game::party::selection::controlled;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    // GetFollowerWouldBeLocation 0x00666650: handler (DAOLib dev/script_commands)
    pub(crate) fn get_follower_would_be_location(&mut self, m: &mut Machine) -> Result<(), String> {
        // #34: GetFollowerWouldBeLocation (0x00632640 to 0x00760810(..., arrival 0), DAOLib
        // dev/PARTY.md): its slot of the walking formation about the controlled creature
        // (follow.rs's `get_follower_would_be_location`), on free ground by the host's walk grid
        // (`Data::free_formation_spot`: the cleanup the exe's `SlotLocation` makes, CALL 0x00632BB0 at 0x006666D5).
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066668E
        let leader = controlled(self.game.world.party_state());
        let data = self.game.tables;
        // The free-cell cleanup is `SlotLocation`'s `NearestFree` (CALL 0x0073E7F0 at 0x00760703, in
        // `WouldBeLocation`).
        let ground = |grid: Option<&crate::ai::pathfinding::grid::WalkGrid>, spot: Vec3, toward: Vec3| {
            data.free_formation_spot(grid, spot, toward)
        };
        // CALL 0x00632BB0 at 0x006666D5, which calls 0x00632640 at 0x00632BCD, which calls
        // `PartyFollow::WouldBeLocation` (CALL 0x00760810 at 0x00632691; 0x0073E370 at 0x0076092B).
        let spot = crate::game::party::follow::get_follower_would_be_location(&mut self.game, o, leader, Some(&ground));
        // The location is the controlled creature's area and orientation vector (+0x254, +0x130: `MOVAPS` at
        // 0x00666725, 0x0066672C) at the spot; where the exe answered false, the default `CScriptLocation` (0x007ABD00,
        // 0x006666F6).
        let l = match (self.game.world.place(leader), spot) {
            (Some(l), Some(spot)) => Location {
                area: l.area,
                position: spot,
                ..Location::default()
            }
            .with_vector(l.orientation),
            _ => Location::empty(), // CALL 0x007ABD00 at 0x006666F6
        };
        let v = script_commands::location_value(l);
        m.push(v);
        Ok(())
    }
}
