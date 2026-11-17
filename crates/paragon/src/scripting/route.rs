//! The area a walker's path is searched in, as the engine's RequestPath finds it on the walk grid. The mover, the call, the
//! goal's choice and the sub-actions' own state are paragon-core's (`paragon_core::ai::move_update`, `paragon_core::game::carry_out`);
//! this is the area they ask ([`Area`]): the install's tables, the physics scene, the camera's focus and the safe-spot search.

use super::install_data::InstallData;
use crate::vector::ToGlam;

/// The pathfinder's mover for a creature (core's `move_update::mover_of`), its personal space read from the install's tables.
pub(crate) fn mover_of(
    install: &daolib_sys::Index,
    world: &paragon_core::world::World,
    object: u32,
) -> paragon_core::ai::pathfinding::Mover {
    let data = InstallData::new(install, None);
    paragon_core::ai::move_update::mover_of(Some(&data), world, object)
}

/// The area a move update searches in, as core's `PathContext` asks it: the install's tables, the physics scene of the area
/// shown ([`crate::movement::ground::current`]), the camera rig's focus ([`crate::camera::focus`]) and the safe-spot search
/// ([`safe_spot`]).
pub(crate) struct Area<'a> {
    data: InstallData<'a>,
    ground: Option<crate::movement::ground::Ground>,
}

impl<'a> Area<'a> {
    pub(crate) fn new(install: &'a daolib_sys::Index) -> Self {
        Self {
            data: InstallData::new(install, None),
            ground: crate::movement::ground::current(),
        }
    }

    /// The physics scene's answers the grid's searches ask (`crate::movement::walkgrid::SceneOf`).
    pub(crate) fn scene(&self) -> crate::movement::walkgrid::SceneOf<'_> {
        crate::movement::walkgrid::SceneOf(self.ground.as_ref())
    }

    /// Core's context over this area and `scene` (made by [`Self::scene`]).
    pub(crate) fn context<'s>(
        &'s self,
        scene: &'s crate::movement::walkgrid::SceneOf<'s>,
    ) -> paragon_core::ai::move_update::PathContext<'s> {
        paragon_core::ai::move_update::PathContext {
            data: Some(&self.data),
            scene: Some(scene),
            focus: crate::camera::focus(),
            safe_spot: &safe_spot,
        }
    }
}

/// The safe-spot search a plain approach's goal asks (GetSafeLocation 0x0073E370 with reachable 0, or NearestFree 0x0073E7F0
/// toward a direction): the level's ([`crate::movement::walk::safe_spot_of`]).
fn safe_spot(
    grid: &paragon_core::ai::pathfinding::grid::WalkGrid,
    at: paragon_core::math::Vec3,
    radius: f32,
    toward: Option<paragon_core::math::Vec2>,
    probe: &paragon_core::world::placement::SafeProbe,
    mover: paragon_core::ai::pathfinding::Mover,
) -> Option<paragon_core::math::Vec3> {
    crate::movement::walk::safe_location::safe_spot_of(grid, at.to_array(), radius, false, toward.glam(), probe, mover)
        .map(paragon_core::math::Vec3::from_array)
}
