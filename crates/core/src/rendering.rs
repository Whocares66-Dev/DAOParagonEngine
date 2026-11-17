//! What the renderer is told: emitters, lights, shadows, the frame's effects, materials, scene objects.

pub mod display_gamma;
pub mod emitter;
pub mod emitter_update;
pub mod frame_effects;
pub mod frame_target;
pub mod geodesic;
pub mod light_camera;
pub mod lights;
pub mod lod_band;
pub mod material_instance;
pub mod mesh_particle;
pub mod model_lod_level;
pub mod model_node;
pub mod particle_orientation;
pub mod particle_pull;
pub mod remote_material;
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
