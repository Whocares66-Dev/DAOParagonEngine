//! A material object instance's rules (`Graphics::MaterialObjectInstance`): the material object an instance takes
//! (`SetMaterialObject` 0x004F49B0) and the values its pass is given (`ApplyPassParameters` 0x004F3340); the shader
//! families the host's materials draw with are [`shaders`].

mod classification;
mod morph;
pub mod node;
mod object;
mod opacity;
mod parameters;
pub mod shaders;
mod textures;

pub use classification::{
    MATERIAL_CATEGORIES, MeshInstanceFlags, NODE_CHARACTER, NODE_NO_PSSM, OBJECT_CHARACTER, OBJECT_PROP,
    OBJECT_TERRAIN, OBJECT_VISTA, OBJECT_WATER, PSSM_SEMANTIC, create_material_instance, has_pssm_semantic,
    parse_material_categories, parse_material_category,
};
pub use morph::{MORPH_MODE_APPLY, MORPH_MODE_PARAMETERS, MORPH_MODE_REMOVE, apply_material_params, apply_morph};
pub use object::{
    DEFAULT_MATERIAL_OBJECT, MaterialObjectManager, get_object, instance_draws, material_object_resource, render,
    set_material_object,
};
pub use opacity::{
    CUTOFF_FULL, CUTOFF_HIDDEN, CutoffToMesh, DEFAULT_TILE_BOUNDS_RADIUS, MAX_SMOOTH_TILE_FADES, MODEL_OPACITY_FLOOR,
    MODEL_OPACITY_FULL, ModelOpacity, TILE_FADE_CROWDED_SECONDS, TILE_FADE_SECONDS, TILE_OPACITY_FULL,
    TILE_OPACITY_TOLERANCE, TileBounds, TileFadeState, TileStep, apply_cutoff_to_mesh, apply_model_opacity,
    set_model_opacity,
};
pub use parameters::{ParameterKind, Parameters, apply_pass_parameters, has_float_parameter, vector};
pub use shaders::{
    CLOTH_VARIANT, EYE_VARIANT, EYELASH_VARIANT, GROUP_STEP, HAIR_VARIANT, HAIR2_VARIANT, StaticModel, StaticShader,
    StaticVariant, TerrainModel, character_ch2, character_emissive, character_supports_pbr, character_variant,
    family_shader, order_bias, writes_decal_alpha,
};
pub use textures::{
    DEFAULT_BLACK, LIGHTMAP_PARAMETER, NormalLayout, PbrTexturePair, TextureRequest, add_texture_request,
    apply_declared_textures, pbr_height, pbr_normals, pbr_stem, pbr_texture_pair,
};
