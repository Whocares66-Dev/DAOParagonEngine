//! What a walk through several places keeps over the world and the controller ([`SlotPath`], [`Points`] and
//! [`first_goals`]).

use super::{MultiMove, PathSlots};
use crate::ai::in_way::Blocked;
use crate::ai::move_update::plain_goal;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;

/// One path slot of the controller (`MovementPath`): its waypoints and the next to walk to, its search between
/// RequestPath's calls, and the in-the-way state the path object carries.
#[derive(Clone, Debug, Default)]
pub struct SlotPath {
    pub path: Vec<Vec3>,
    pub next: usize,
    /// The slot's search ([`crate::ai::pathfinding::request_path::PathSearch`]), cleared with its path
    /// (`MovementPath::Clear`).
    pub search: Option<crate::ai::pathfinding::request_path::PathSearch>,
    pub blocked: Blocked,
}

/// The first run's goals (flag 0 clear): each place made its approach goal (`PlainApproachGoal` 0x007A31C0 with floats
/// 1 and 0, [`plain_goal`]) from where the creature stands; in an area with no walk grid the places as they are.
/// `range` is floats 0 and 1 as the data holds them: the exe reads them (0x007A9CC6, 0x007A9CD3) before
/// `ClampRangeFloats` (0x007A9D53) clamps them.
pub fn first_goals(
    world: &World,
    tables: &dyn Data,
    object: u32,
    here: Vec2,
    places: &[Vec3],
    range: (f32, f32),
) -> Vec<Vec3> {
    let Some(grid) = world.walk_grid_of(object) else {
        return places.to_vec();
    };
    let probe = placement::safe_probe(world, tables, object, false);
    places
        .iter()
        .map(|&p| plain_goal(world, tables, grid, &probe, p, here, range))
        .collect()
}

/// A walk through several places under way: its command, the sub-action's data and the controller's path slots.
#[derive(Clone, Debug)]
pub struct Points {
    pub command: u64,
    pub walk: MultiMove,
    pub slots: PathSlots<SlotPath>,
    /// Floats 0 and 1 (the band's most and least) as the command gives them, for the first run's goals.
    pub range: (f32, f32),
    /// Int 2, the weapon-state argument the start stored (`Commands::MoveToPointsStart` 0x007457C0), which a save
    /// writes.
    pub mode: i32,
}

impl Points {
    /// The sub-action as the command makes it (0x00673280, [`MultiMove::of_command`]), with the controller's path slots
    /// and `mode`, its int 2. None for a command with no place.
    pub fn of(command: &crate::game::commands::CommandData, mode: i32) -> Option<Self> {
        let (walk, range) = MultiMove::of_command(command)?;
        Some(Self::new(command.id, walk, range, mode))
    }

    pub(crate) fn new(command: u64, walk: MultiMove, range: (f32, f32), mode: i32) -> Self {
        Self {
            command,
            walk,
            slots: PathSlots::new(SlotPath::default()),
            range,
            mode,
        }
    }

    /// The sub-action as a save keeps it (`SubAction::Write` 0x00743C70, [`MultiMove::saved`]), where `command` is the
    /// one this walk carries out; none for another.
    pub fn saved(&self, command: &crate::game::commands::CommandData) -> Option<crate::game::commands::Subaction> {
        (command.id == self.command).then(|| self.walk.saved(command, self.mode))
    }
}
