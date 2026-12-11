//! What the renderer is told: emitters, lights, shadows, the frame's effects, materials, scene objects.

pub mod atmosphere;
pub mod display_gamma;
pub mod emitter;
pub mod frame_effects;
pub mod frame_target;
pub use paragon_math::geodesic;
pub mod light_camera;
pub mod lights;
pub mod material_instance;
pub mod model_node;
pub mod remote_material;
pub mod render_scale;
pub mod scene_camera;
pub mod scene_object;
pub mod shadow_maps;
pub mod shadow_partition;
pub mod splat_object_vertex_pool;
pub mod texture_manager;
pub mod tree_lod;
pub mod vignette;
pub mod visual_effect;
pub mod weapon_trail;

#[cfg(test)]
mod contract_tests;
