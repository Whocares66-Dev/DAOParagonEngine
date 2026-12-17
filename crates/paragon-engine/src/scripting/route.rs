//! The area a walker's path is searched in, as the engine's RequestPath finds it on the walk grid. The mover, the call,
//! the goal's choice and the sub-actions' own state are paragon-core's (`paragon_core::ai::move_update`,
//! `paragon_core::game::carry_out`); this is the area they ask ([`Area`]): the physics scene and the camera's focus
//! (the tables are the game's, handed beside it, with the safe-spot searches).

/// The area a move update searches in, as core's `PathContext` asks it: the physics scene of the area shown
/// ([`crate::movement::ground::current`]) and the camera rig's focus ([`crate::camera::focus`]).
pub(crate) struct Area {
    ground: Option<crate::movement::ground::Ground>,
}

impl Area {
    pub(crate) fn new() -> Self {
        Self {
            ground: crate::movement::ground::current(),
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
        }
    }
}
