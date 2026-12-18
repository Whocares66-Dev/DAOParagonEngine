//! The cutscene player's rules beside its step ([`super::step`]): which object an actor's tag binds, what a step's
//! times start, where the cut's level of detail and an actor's sound are, an animation's weight, a link's node and its
//! attachment, and when the cut has finished. The host (crates/paragon/src/conversation/cutscene.rs) keeps the file,
//! the entities and what it asks of the video, the voice and the mixer.
mod attachments;
mod binding;
mod playback;
mod presentation;
mod weapons;

pub use attachments::{Attachment, action_link_to_actor_unlink, attach_to_object_node, link_node};
pub use binding::{
    Henchmen, OwnModel, Paired, bind_model_scale, bind_object_id_to_actor_by_tag, bind_object_to_actor,
    bind_object_to_actor_takes_henchman, bind_own_model, bound_object, resolve_tag,
};
pub use playback::{
    Started, animation_time, animation_weight, emitter_event_at, frame_effect_live, held_animation_weight, is_finished,
    linked_clip_time, shows_continue, starts,
};
pub use presentation::{
    EMITTER_LIFT_NO_RECORD, EMITTER_LIFT_OF_HEIGHT, emitter_position, get_camera_view, sample_lod_position,
};
pub use weapons::{action_draw_weapon_reset, include_bound_weapons};

#[cfg(test)]
mod attachments_tests;
#[cfg(test)]
mod binding_tests;
#[cfg(test)]
mod presentation_tests;
#[cfg(test)]
mod weapons_tests;
