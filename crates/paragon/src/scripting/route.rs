//! The area a walker's path is searched in, as the engine's RequestPath finds it on the walk grid. The mover, the call,
//! the goal's choice and the sub-actions' own state are paragon-core's (`paragon_core::ai::move_update`,
//! `paragon_core::game::carry_out`); this is the area they ask ([`Area`]): the physics scene, the camera's focus and
//! the safe-spot search (the tables are the game's, handed beside it).

use crate::vector::ToGlam;

/// The area a move update searches in, as core's `PathContext` asks it: the physics scene of the area shown
/// ([`crate::movement::ground::current`]), the camera rig's focus ([`crate::camera::focus`]) and the safe-spot search
/// ([`safe_spot`]).
pub(crate) struct Area {
    ground: Option<crate::movement::ground::Ground>,
}

impl Area {
    pub(crate) fn new() -> Self {
        Self {
            ground: crate::movement::ground::walk_scene(),
        }
    }

    /// The physics scene's answers the grid's searches ask (`crate::movement::walkgrid::SceneOf`).
    pub(crate) fn scene(&self) -> crate::movement::walkgrid::SceneOf<'_> {
        crate::movement::walkgrid::SceneOf(self.ground.as_ref())
    }

    /// Core's context over this area and `scene` (made by [`Self::scene`]).
    pub(crate) fn context<'s>(
        scene: &'s crate::movement::walkgrid::SceneOf<'s>,
        focus: Option<paragon_core::math::Vec3>,
    ) -> paragon_core::ai::move_update::PathContext<'s> {
        paragon_core::ai::move_update::PathContext {
            scene: Some(scene),
            focus,
            safe_spot: &safe_spot,
        }
    }
}

/// The safe-spot search a plain approach's goal asks (GetSafeLocation 0x0073E370 with reachable 0, or NearestFree
/// 0x0073E7F0 toward a direction): the level's ([`crate::movement::walk::safe_location::safe_spot`]).
fn safe_spot(
    grid: &paragon_core::ai::pathfinding::grid::WalkGrid,
    at: paragon_core::math::Vec3,
    radius: f32,
    toward: Option<paragon_core::math::Vec2>,
    probe: &paragon_core::world::placement::SafeProbe,
) -> Option<paragon_core::math::Vec3> {
    crate::movement::walk::safe_location::safe_spot(grid, at.to_array(), radius, false, toward.glam(), probe)
        .map(paragon_core::math::Vec3::from_array)
}
