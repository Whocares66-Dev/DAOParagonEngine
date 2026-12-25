//! Starting the effects: the script world's visual effects on the objects drawn, a projectile's model and a room's,
//! each made an [`crate::render::vfx::playing::VisualEffect`] with its nodes (emitters, lights, crust hooks) under its owner, and the owner's shapes
//! the emitters are born on (`BindEmittersToPhysics` 0x0054DD80).

mod bindings;
mod hooks;
mod markers;
mod paperdoll;
mod plan;
mod scene;
mod spawn;

pub(crate) use bindings::{
    BoundShape, FOLLOWED_ACTOR_ATTACHMENT, OwnerParts, bind_emitter_attachments, bind_emitters_to_followed_actor_shapes,
};
pub(crate) use hooks::bind_effect_root;
pub(crate) use markers::{MoveMarkers, update_move_markers};
pub use paperdoll::PaperEffects;
pub(crate) use paperdoll::{PaperEffectsStarted, start_paperdoll_effects};
pub(crate) use plan::{EffectOrders, EffectPlan, PictureEvents, PictureStart, plan_effects, take_effect_orders};
pub use scene::{CutsceneEffect, LocationAnchor, ModelEffect, PlacedEffect, RoomEffect};
pub(crate) use scene::{spawn_location_anchor, start_effects};
pub(crate) use spawn::{ChunkyDistortionMesh, EffectVisualMesh, spawn_effect};

#[cfg(test)]
mod tests;
