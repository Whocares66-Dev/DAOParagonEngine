//! Location safety checks and safe-position searches.

use super::update_location;
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::game::commands::script_commands::pop_location;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::script_commands::{GET_SAFE_LOCATION_RADIUS, LOCATION_SAFE_RADIUS};
use crate::world::placement::{self, SafeProbe, SafeSearch};

impl Functions<'_> {
    /// The throw-away mover ISLOCATIONSAFE (0x0065AF40) and GetSafeLocation (0x0065B0D0) build in the location's area
    /// (radius 0.5, id -1), every creature's controller with none excepted; none where the location's id is no area.
    fn location_probe(&self, area: u32) -> Option<SafeProbe> {
        self.is_area(area)
            .then(|| placement::safe_probe_at(self.game.world, self.game.tables, area, LOCATION_SAFE_RADIUS, None))
    }

    pub(crate) fn is_location_safe(&self, m: &mut Machine) -> Result<(), String> {
        // ISLOCATIONSAFE (0x0065AF40): takes no object. No area at the location's id: 0. Else CCArea::IsLocationSafe
        // (0x0073DE70) with creatureCheck 0: the walk grid's IsFree and one ray clear of the level and every creature's
        // controller (none excepted), the radius the literal 0.5. No test of creatures' positions. An area missing from
        // the pathfinding world's grids fails IsFree (`World::CircleClear` 0x00A46FC0 finds no entry); a host with no
        // test of its own is asked over the grid alone.
        let l = pop_location(m)?;
        let safe = self.location_probe(l.area).is_some_and(|probe| {
            let grid = self.game.world.area_grids().get(l.area);
            self.game
                .tables
                .location_safe(self.game.world, grid, l.position, &probe)
                .unwrap_or_else(|| grid.is_some_and(|g| g.is_location_safe_in(None, l.position, &probe)))
        });
        m.push(Value::Int(safe.into()));
        Ok(())
    }

    pub(crate) fn get_safe_location(&self, m: &mut Machine) -> Result<(), String> {
        // GetSafeLocation (0x0065B0D0): CCArea::GetSafeLocation (0x0073E370) in the location's area with the throw-away
        // mover ISLOCATIONSAFE builds (radius 0.5, id -1), 20.0 (0x00AE72FC), reachable 1, snap 1, creatureCheck 0,
        // minimum radius 0.0. The handler copies the search's `out` into the location only when the search answered
        // 0 (`test eax, eax; jnz` at 0x0065B1FD), the opposite of what a script wants and vanilla's behaviour (#440,
        // confirmed in the running game): a safe point, and a blocked one with a safe spot found (answer 1), come
        // back as they went in; a point the search stopped at (answer 0, out the point on the ground) comes back
        // with its z snapped; nothing found (answer 0, out the handler's zeroed vector) comes back (0, 0, 0). No area
        // leaves the location as it came. An area with no walk grid finds nothing (`CircleClear` 0x00A46FC0 fails
        // every ring's point), and so does a host with no search.
        update_location(m, |_, mut location| {
            let tables = self.game.tables;
            let Some(probe) = self.location_probe(location.area) else {
                return Ok(None);
            };
            let grid = self.game.world.area_grids().get(location.area);
            let ask = SafeLocationAsk {
                min_radius: 0.0,
                max_radius: GET_SAFE_LOCATION_RADIUS,
                reachable: true,
                snap: true,
            };
            location.position = match tables.get_safe_location(self.game.world, grid, location.position, ask, &probe) {
                Some(SafeSearch::Stopped(out)) => out,
                Some(SafeSearch::Nothing) | None => Vec3::ZERO,
                Some(SafeSearch::Found(_)) => return Ok(None),
            };
            Ok(Some(location))
        })
    }
}
