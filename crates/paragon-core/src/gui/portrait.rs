//! The portraits' and the paperdoll's rules: which portrait is a picture of the install and which is drawn, the
//! expression a portrait holds, and how the paperdoll's camera frames its subject. The app's ui/portrait.rs and
//! ui/paperdoll.rs keep the cameras, the render targets and the tables' reads.

mod camera;
mod paperdoll;
mod pose;
mod renderer;
mod sliders;

pub use camera::{CameraPlace, PORTRAIT_FAR, PORTRAIT_FOV, PORTRAIT_NEAR, figure_facing, place_camera};
pub use paperdoll::{DEFAULT_APPEARANCE_HEIGHT, FAR, FOV, Framing, NEAR, fit_distance, framing};
pub use pose::{Pose, TAG_PAPERDOLL, UNSET, camera_forced, static_portrait};
pub use renderer::{
    GENDER_FEMALE, PORTRAIT_CLEAR_COLOR, PORTRAIT_LIGHT_PROBE, PORTRAIT_LIGHT_RIG, PORTRAIT_SCENE_KEEPS_ALPHA,
    PORTRAIT_SIZE, RefreshClone, Setup, is_clone_bare_inventory_slot, refresh_clone, setup,
};
pub use sliders::{BACKGROUND_SET, BACKGROUND_SLIDER, background_set, member_tint, paper_moves, rendering_moves};
