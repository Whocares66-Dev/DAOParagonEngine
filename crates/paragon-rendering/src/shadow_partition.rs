//! A sun shadow map's partition (`Renderer::ShadowMaps::Partition`): the sun's frame, the slice's hull in it, the box
//! of the casters the map's projection is made over, and who casts. The maps' switch, level and reaches are
//! [`crate::shadow_maps`]. The light camera that tests a caster against a slice (`SetUpLightCamera` 0x00452F90) is the
//! app's cascade fit's light frame, whose casters Bevy culls per cascade.

mod casters;
mod frustum;
mod maps;
mod projection;

pub use casters::{
    Bounds, CasterSource, EMPTY, EYE_SHADOW_CATEGORY, LEAST_THICKNESS, NEAR_MARGIN, PartitionNode,
    SHADOW_EXCLUDED_ATTRIBUTES, add_sphere, build_light_space_hull, casts_in_shadow_group, casts_into_sun_maps,
    compute_light_space_bounds, mark_object_in_partition,
};
pub use frustum::{STEEPEST, SliceFrustum, ViewCamera, build_frustum, focus_place, set_light_direction};
pub use maps::{Maps, SIDE};
pub use projection::{CasterBounds, EASE, camera_jumped, fit_projection};
