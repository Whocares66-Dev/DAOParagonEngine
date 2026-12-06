//! The ground's requirements: the area-of-effect object (`CCAreaOfEffectObject`, the ground page's properties 6 to 10),
//! a file a mechanism: its making and placing by the effect's apply (`placement`), its scan and its shapes (`scan`), a
//! creature's regions and the area effects it carries (`regions`), its update and its end (`end`), and a load
//! (`load`). A test applies the effect as the effects manager does, moves creatures as the position slot does, runs the
//! object's update and its destroy event, and reads what a script is given: the lists IsInAOE and GetCreaturesInAOE
//! answer, and the ENTER, EXIT and HEARTBEAT events, queued or run at once on the object's own script.

use crate::game::combat::contract_support::*;

/// A floor plate (the Dwarf Noble's bdn200ip_floor_pad) at `at` in `area`, its health 1.
fn plate_at(w: &mut World, area: u32, at: Vec3) -> u32 {
    let plate = w.add(ObjectType::Placeable, "pad", "pad", area, at);
    if let Some(h) = w.placeable_mut(plate) {
        h.durability.health = 1;
    }
    plate
}

mod end;
mod load;
mod placement;
mod regions;
mod scan;
