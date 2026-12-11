//! Creatures as drawn: a character's models from its template, its figure, animation clips, the face and the look-at,
//! the body's tilt, levels of detail, the marks on a model's nodes, standing about.

pub mod ambient;
pub mod anim;
pub mod body_shapes;
pub mod character;
pub mod clip_events;
pub mod clipset;
pub mod face;
pub mod figure;
pub mod gore;
pub mod lookat;
pub mod model_lod;
pub mod model_parts;
pub(crate) mod pose_gate;
pub mod root_motion;
pub mod tilt;
pub mod trees;
pub(crate) mod update_gate;

use bevy::prelude::*;

/// Creature animation, look-at, LOD, root motion, gore, face, tilt, clipset, and pose gating.
pub struct CreaturePlugin;

impl Plugin for CreaturePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            lookat::LookAtPlugin,
            clip_events::ClipEventsPlugin,
            root_motion::RootMotionPlugin,
            tilt::TiltPlugin,
            clipset::ClipSetPlugin,
        ));
        model_lod::register(app);
        gore::register(app);
        face::register(app);
        pose_gate::register(app);
    }
}
