//! The effects' materials: an emitter's material made from its VFX material object (a sprite family's, the
//! distortion's, a mesh emitter's), an effect model's mesh materials, and the pictures they bind. Their fog is read
//! from the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG) buffer.

mod mao;
mod mesh;
mod sprite;
mod textures;

pub(crate) use mesh::is_vfx_mesh_shader;

#[cfg(test)]
mod tests;

use crate::render::material::{
    distortion::DaoDistortion,
    effects::{DaoVfx, DaoVfxMesh},
};
use bevy::prelude::*;

/// An emitter's material: a sprite family's (optionally carrying a Pass 1 screen-distortion pass for
/// `DistortionMaskDiffuse.mat`), a standalone distortion pass, or a mesh emitter's model chunks.
#[derive(Clone, Debug)]
pub(crate) enum VfxMaterial {
    Sprite {
        sprite: Handle<DaoVfx>,
        distortion: Option<Handle<DaoDistortion>>,
    },
    Distortion(Handle<DaoDistortion>),
    /// A mesh emitter's model chunks, drawn with the emitter's material.
    Mesh(Vec<Handle<Mesh>>, Handle<DaoVfxMesh>),
}

impl VfxMaterial {
    /// Whether any pass of this emitter's material requests the tangent particle vertex stream (`HasVertexStream(6)`,
    /// `ObjectNodeEmitterSprite::InitializeDrawBatch` 0x00553C90).
    pub(crate) const fn needs_tangents(&self) -> bool {
        matches!(
            self,
            Self::Distortion(_)
                | Self::Sprite {
                    distortion: Some(_),
                    ..
                }
        )
    }
}

/// `GraphicsStructures::Object::SetVariationTint` (0x00546700) for one node of the object: what its material's
/// `mml_vUserColorMultiplier` (the name at 0x00AF7F00) is once the object is given `tint`. The exe keeps the tint on
/// the object (+0x2CC, 0x0054673F) and walks its renderable nodes (+0x5C, 0x00546773): a node whose blueprint answers
/// UseVariationTint (slot 10, CALL 0x005467CC: a mesh's byte +0x1AA, 0x0057CF00) and that has a material instance
/// (+0x150, 0x005467D8) has the parameter set to the tint (`SetParameter` 0x004F3F40, CALL 0x005467EA), in place of the
/// value its material gave it; any other node keeps `own`, its material's value. `None` for `tint` is an object never
/// given one (`VfxObject::SetTint` 0x007E9C70 is called only with a tint, 0x007EAA69 and 0x007EAA7F). With `own` None
/// the answer is the tint written, None where none is.
///
/// The nodes it reaches are by kind (the switch at 0x005467B0): a mesh (1), a sprite emitter (6, 0x00550030) and a
/// physics one (7), handled by the effect library. A node of another kind
/// (a light, which multiplies the kept tint into its colour itself, 0x0053CD90) is not written.
///
/// Left:
/// - 0x005467B0, kinds 0x13 and 0x14, a mesh emitter (0x005832F0): the write goes to the node's own instance, which
///   its particles are not drawn with (their batch overrides the material by its name, 0x0058346E); they take the kept
///   tint in their colour at each draw (0x00583826, mesh_particles.rs).
/// - 0x005467B0, kind 0x15, a weapon trail (0x005B0EF0; its flag 0x0058C170): a trail is switched on only for a
///   projectile and a wielded weapon (trails.rs), objects that are given no tint.
/// - 0x00546759, 0x00546806: the name's temporary string. 0x00546773-0x0054678D: the node list's bounds guard and its
///   default (0x00C1EF60). 0x005467B7: the node's base from its renderable interface. 0x005467DC: SetParameter's third
///   argument, how a new provider is made. 0x00546711, 0x00546821: the cookie and the exception frame.
pub(crate) fn set_variation_tint(tint: Option<Vec4>, use_variation_tint: bool, own: Option<Vec4>) -> Option<Vec4> {
    match tint {
        Some(tint) if use_variation_tint => Some(tint),
        _ => own,
    }
}

fn ensure_ext(name: &str, ext: &str) -> String {
    let mut file = name.trim().to_ascii_lowercase();
    if !file.ends_with(ext) {
        file.push_str(ext);
    }
    file
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct VfxAssets<'w> {
    pub(super) materials: ResMut<'w, Assets<DaoVfx>>,
    pub(super) mesh_materials: ResMut<'w, Assets<DaoVfxMesh>>,
    distortions: ResMut<'w, Assets<DaoDistortion>>,
    images: ResMut<'w, Assets<Image>>,
    pub(crate) meshes: ResMut<'w, Assets<Mesh>>,
    pub(crate) settings: Option<Res<'w, crate::settings::Settings>>,
    statics: Option<ResMut<'w, Assets<crate::render::material::static_mesh::DaoStatic>>>,
    characters: Option<ResMut<'w, Assets<crate::render::material::character::DaoCharacter>>>,
    standard: Option<ResMut<'w, Assets<StandardMaterial>>>,
    static_instances: Option<ResMut<'w, crate::render::material::static_mesh::StaticInstances>>,
    defaults: Option<Res<'w, crate::render::material::DefaultTextures>>,
    area_light: Option<Res<'w, crate::render::render_path::AreaLight>>,
    area_look: Option<Res<'w, crate::render::render_path::AreaLook>>,
}

/// Borrowed resources passed to [`crate::render::vfx::start::spawn_effect`] so callers do not repeat the same
/// field extractions when spawning effects.
pub(crate) struct SpawnResources<'a> {
    pub(crate) meshes: &'a mut Assets<Mesh>,
    pub(crate) statics: Option<&'a mut Assets<crate::render::material::static_mesh::DaoStatic>>,
    pub(crate) characters: Option<&'a mut Assets<crate::render::material::character::DaoCharacter>>,
    pub(crate) static_instances: Option<&'a mut crate::render::material::static_mesh::StaticInstances>,
    pub(crate) settings: Option<&'a crate::settings::Settings>,
}

impl<'a> SpawnResources<'a> {
    #[cfg(test)]
    pub(crate) fn meshes_only(meshes: &'a mut Assets<Mesh>) -> Self {
        Self {
            meshes,
            statics: None,
            characters: None,
            static_instances: None,
            settings: None,
        }
    }
}

impl VfxAssets<'_> {
    pub(crate) fn spawn_resources(&mut self) -> SpawnResources<'_> {
        SpawnResources {
            meshes: &mut self.meshes,
            statics: self.statics.as_deref_mut(),
            characters: self.characters.as_deref_mut(),
            static_instances: self.static_instances.as_deref_mut(),
            settings: self.settings.as_deref(),
        }
    }
}
