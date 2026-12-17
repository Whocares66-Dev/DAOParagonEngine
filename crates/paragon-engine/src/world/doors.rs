//! Placeables in the app: each state's look played on its model, the areas of effect's counts on the walk grid kept up
//! once a frame, a placeable's use spot over the level's scene, a door's fade. A state's walk patch is stamped by the
//! world inside the call that changes the state (`paragon_core::world::objects::walk_patch`).
//!
//! Each state's look is its animations, as lib-agent-2 read them (DAOLib dev/PLACEABLES.md): the
//! placeable's type's BlendTree (placeable_types; PRB_door.anb) gives its clips, found by the
//! Animations table's names with no Replacement; its StateController table (statecnt_door, ...)
//! names in cell [from][to] the clip from one state to the next and in [s][s] the state's idle. A
//! state's change plays the transition, then the idle; a placeable drawn plays its state's idle at
//! once. The clips move the model's nodes rigidly (a door's leaf about its hinge).

mod appearance;
mod interaction;
#[cfg(test)]
mod tests;
mod visibility;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use appearance::placeable_looks;
pub use interaction::use_spot;
pub(crate) use visibility::{FadePlaceables, doors_on_show_roofs_for_scene, fade_placeables};

pub(crate) fn register(app: &mut App) {
    app.add_observer(visibility::material_attached);
    // A state the world pass set is played in its frame (`ForScript_SetPlaceableState` 0x0074F9D0 plays at once).
    app.add_systems(
        Update,
        placeable_looks
            .in_set(crate::frame::WorldLiveSet)
            .after(crate::frame::WorldPassSet)
            .before(crate::frame::ModeUpdateSet),
    )
    // The doors shown for the scene and the placeables' fades, among the camera's fades once the frame's transforms
    // are propagated.
    .add_systems(
        PostUpdate,
        (doors_on_show_roofs_for_scene, fade_placeables)
            .chain()
            .in_set(crate::camera::CameraFadeSystems)
            .after(TransformSystems::Propagate),
    );
}

/// A placeable's nodes' rest translations, by name in lower case: what its clips' translations are
/// offsets from.
#[derive(Component)]
#[require(visibility::AppliedPlaceableAlpha)]
pub struct PlaceableRest(pub HashMap<String, Vec3>);
