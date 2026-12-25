//! Materials and model chunks for effect meshes and mesh particles.

use super::{
    VfxAssets, VfxMaterial, ensure_ext,
    mao::{LoadedMao, load_mao_pass},
    set_variation_tint,
};
use crate::render::frame_space::{sanitize_authored_rgb, sanitize_authored_rgba, tint_divide_authored_factors};
use crate::render::material::{
    distortion::DistortionKind,
    effects::{DaoVfxMesh, DaoVfxMeshParams},
    scene_fog::FogScene,
};
use crate::render::render_path::{AreaLook, Vanilla};
use crate::render::state::{AlphaTest, Sampler};
use crate::render::vfx::asset::{
    EffectLibrary, EffectMesh, EffectMeshMaterial, EffectMeshMode, VfxMeshMaterial, WHITE, node_meshes,
};
use crate::world::level::surface_materials::{
    StandaloneSurfaceAssets, build_standalone_surface_material, sun_uniforms,
};
use bevy::{platform::collections::HashMap, prelude::*};
use paragon_assets::{Effect, Emitter};

/// Shader family index for [`DaoVfxMesh`]: the pixel shaders drawn by the VFX mesh path (`VFXChunky0.psh`,
/// `Reticle.psh`, `ReticleTint.psh`, `VFXChunkyDD.psh`).
fn vfx_mesh_family(pixel_shader: &str) -> Option<f32> {
    match pixel_shader {
        "vfxchunky0.psh" => Some(DaoVfxMesh::FAMILY_CHUNKY),
        "reticle.psh" => Some(DaoVfxMesh::FAMILY_RETICLE),
        "reticletint.psh" => Some(DaoVfxMesh::FAMILY_RETICLE_TINT),
        "vfxchunkydd.psh" => Some(DaoVfxMesh::FAMILY_CHUNKY_DD),
        _ => None,
    }
}

/// Whether a canonicalized pixel shader is drawn by the VFX mesh pass (`DaoVfxMesh`) rather than the lit level
/// surface pass (`DaoStatic` / `DaoCharacter`). Shared by `world/level/model_tree/meshes.rs` (skipping only VFX-shader
/// meshes when `skip_vfx_meshes` is set) and [`EffectLibrary::effect_meshes`] (`EffectMeshMode::VfxOnly`).
pub(crate) fn is_vfx_mesh_shader(pixel_shader: &str) -> bool {
    vfx_mesh_family(pixel_shader).is_some()
}

/// The `.msh` files one model's mesh nodes keep their chunks in, each read once: a model of several meshes names more
/// than one ([`paragon_assets::Model::mesh_files`]).
struct ModelMeshes<'a> {
    install: &'a paragon_assets::Index,
    /// The model's file, named where one of its mesh files fails to load.
    model: &'a str,
    read: HashMap<String, Option<paragon_assets::Mesh>>,
}

impl<'a> ModelMeshes<'a> {
    fn of(install: &'a paragon_assets::Index, model: &'a str) -> Self {
        Self {
            install,
            model,
            read: HashMap::new(),
        }
    }

    /// The chunk called `chunk`, in any case, of the mesh file `named` (with or without its `.msh`), built. None for an
    /// empty name, a file that fails to load (warned of once) or one that has no such chunk.
    fn chunk(&mut self, named: &str, chunk: &str) -> Option<Mesh> {
        if named.trim().is_empty() {
            return None;
        }
        let (install, model) = (self.install, self.model);
        let file = self
            .read
            .entry(ensure_ext(named, ".msh"))
            .or_insert_with_key(|name| {
                install
                    .read(name)
                    .and_then(|b| paragon_assets::Mesh::parse(&b))
                    .map_err(|e| warn!("{model}: its mesh file {name} failed to load: {e}"))
                    .ok()
            })
            .as_ref()?;
        let at = (0..file.chunk_count()).find(|&c| file.chunk_name(c).eq_ignore_ascii_case(chunk))?;
        crate::world::level::mesh::build_chunk(file, at, false).map(|(built, _, _)| built)
    }
}

impl EffectLibrary {
    /// A mesh emitter's look (0x00592C60 asks for "ChunkyParticle_" + its model; 0x00583420 lays the emitter's material
    /// over the model's own): the chunk of each of the model's mesh nodes, from the `.msh` the model gives that node
    /// ([`paragon_assets::Model::mesh_file_for`], where `VisitMeshNode` 0x0058C850 looks the chunk up), in the nodes'
    /// order. None for a model that fails to load (fxp_spirit_spawn_p's stray "0") or has no chunk to draw.
    pub(super) fn mesh_particle(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        emitter: &Emitter,
    ) -> Option<VfxMaterial> {
        let model = format!("{}.mmh", emitter.mesh_particle_model.trim().to_ascii_lowercase());
        let bytes = install.read(&model).ok()?;
        let parsed = paragon_assets::Model::parse(&bytes).ok()?;
        let mut files = ModelMeshes::of(install, &model);
        let chunks: Vec<Handle<Mesh>> = parsed
            .nodes()
            .iter()
            .enumerate()
            .filter_map(|(node, n)| files.chunk(parsed.mesh_file_for(node)?, &n.mesh.as_ref()?.chunk))
            .map(|built| assets.meshes.add(built))
            .collect();
        if chunks.is_empty() {
            return None;
        }
        // Its particles' colour is written over each draw (`draw_mesh_particles`).
        let made = self.mesh_material(install, definitions, assets, &emitter.material, None, None, false, None)?;
        Some(VfxMaterial::Mesh(chunks, made.material))
    }

    /// The mesh nodes (`mshh`) of an effect's model, as any model's are read (its `.mmh`'s nodes and the chunks of its
    /// `.msh` files), each hung from the effect's item of its name.
    ///
    /// - In [`EffectMeshMode::VfxOnly`] (models that also run `world/level/model_tree/meshes.rs` with
    ///   `skip_vfx_meshes = true`): takes only meshes whose pixel shader satisfies [`is_vfx_mesh_shader`], leaving
    ///   lit surface meshes (`Static.mat`, `Prop.mat`, `Weapon.mat`) to the level pass without logging an error.
    /// - In [`EffectMeshMode::All`] (`vfx_base` rows and crust cutscene models with no level pass): builds `DaoVfxMesh`
    ///   for VFX-shader meshes and lit level [`Vanilla`] materials (`DaoStatic` / `DaoCharacter` / `StandardMaterial`)
    ///   for non-VFX surface meshes (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050).
    pub(crate) fn effect_meshes(
        &mut self,
        (install, definitions): (&paragon_assets::Index, &paragon_assets::Materials),
        assets: &mut VfxAssets,
        effect: &Effect,
        file: &str,
        tint: Option<Vec4>,
        mesh_mode: EffectMeshMode,
    ) -> Vec<EffectMesh> {
        if mesh_mode == EffectMeshMode::None || !effect.items.iter().any(|i| i.kind == paragon_assets::NodeKind::Mesh) {
            return Vec::new();
        }
        let Ok(bytes) = install.read(file) else {
            return Vec::new();
        };
        let Ok(model) = paragon_assets::Model::parse(&bytes) else {
            return Vec::new();
        };
        // A VFX mesh node (MMHMeshIsVFXMesh) names the .msh its chunk is in (MMHNodeMeshName): the aimed ability's
        // marks (fxg_aoe_p's Indicator, in fx_l_plane.msh; #340), whose model's own .msh is empty. A node that names
        // none has the file the model gives it (`Model::mesh_file_for`: the first of the model's mesh files, its own
        // or its MMHModelMeshNameList's).
        let own = node_meshes(&bytes);
        let mut files = ModelMeshes::of(install, file);
        let mut made = Vec::new();
        for (index, node) in model.nodes().iter().enumerate() {
            let Some(mesh) = node.mesh.as_ref() else { continue };
            let Some(item) = effect
                .items
                .iter()
                .position(|i| i.kind == paragon_assets::NodeKind::Mesh && i.name.eq_ignore_ascii_case(&node.name))
            else {
                continue;
            };
            let object = mesh.material.to_ascii_lowercase();
            let Ok(loaded) = load_mao_pass(install, definitions, &object) else {
                continue;
            };
            let is_vfx = is_vfx_mesh_shader(&loaded.pixel);
            if mesh_mode == EffectMeshMode::VfxOnly && !is_vfx {
                continue;
            }
            let fields = own.get(&node.name.to_ascii_lowercase());
            let material_colour = fields.and_then(|f| f.material_colour);
            let Some(named) = fields
                .and_then(|f| f.file.as_deref())
                .or_else(|| model.mesh_file_for(index))
            else {
                continue;
            };
            let Some(mut built) = files.chunk(named, &mesh.chunk) else {
                continue;
            };
            if is_vfx {
                // The effect's tint reaches only a mesh whose blueprint byte +0x1AA is set (UseVariationTint, slot 10
                // of the node's blueprint, 0x0057CF00), SetVariationTint's test (0x005467C1..0x005467CC); the byte is
                // false by default.
                let Some(VfxMeshMaterial {
                    material,
                    distortion,
                    chunky_dd,
                }) = self.mesh_material(
                    install,
                    definitions,
                    assets,
                    &mesh.material,
                    Some(&loaded),
                    tint,
                    mesh.use_variation_tint,
                    material_colour,
                )
                else {
                    continue;
                };
                made.push(EffectMesh {
                    item,
                    mesh: assets.meshes.add(built),
                    material: EffectMeshMaterial::Vfx {
                        material,
                        material_colour,
                        distortion,
                        chunky_dd,
                    },
                });
            } else {
                // Effect mesh entities carry no `SkinnedMesh`, so strip joint streams before binding a surface shader.
                built.remove_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
                built.remove_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
                let Some((material, supports_shadow)) =
                    self.surface_mesh_material(install, definitions, assets, &object)
                else {
                    continue;
                };
                let casts_shadow = paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                    paragon_core::rendering::shadow_partition::CasterSource::Model,
                    mesh.casts_shadow,
                ) && supports_shadow;
                made.push(EffectMesh {
                    item,
                    mesh: assets.meshes.add(built),
                    material: EffectMeshMaterial::Surface { material, casts_shadow },
                });
            }
        }
        made
    }

    /// An effect mesh's [`DaoVfxMesh`] material (and optional Pass 1 screen distortion): its material object's pass
    /// where its pixel shader is `VFX.mat`'s Chunky family (`VFXChunky0.psh`, with `VFXChunky0.vsh` or
    /// `VFXChunky0_scroll.vsh`), `DistortionMaskDiffuse.mat`'s `VFXChunkyDistortionDiffuse` (`VFXChunkyDD.psh` +
    /// Pass 1 `DistortionGeom.psh`), or `GeneralGui.mat`'s reticles (`Reticle.psh`, `ReticleTint.psh`). The row's tint
    /// is laid on it only with `use_variation_tint`: `SetVariationTint` (0x00546700, [`set_variation_tint`]) writes the
    /// tint into `mml_vUserColorMultiplier` of a mesh node (kind 1) whose blueprint byte +0x1AA (slot 10, 0x0057CF00)
    /// is set, as an emitter's +0x2BC; the caller gives the node's `MeshRef::use_variation_tint` of core. A VFX mesh
    /// node's colour (`material_colour`, its +0x1D0) is the submission's +0xD0 each draw
    /// (`ObjectNodeVFXMesh::RenderPasses` 0x0055AAD0, called on the node's +0x180 interface: its +0x50 is the node's
    /// +0x1D0), the shader's `aur_vExternalColor`; a plain mesh node writes none and is drawn with white.
    ///
    /// Meshes whose material object is of another family (`Static.mat`, `Prop.mat`, `Weapon.mat`, `Character.mat`:
    /// catapult boulders `fxa_fire_ctplt_p`, metal shards `fxa_met_shrd_p`, Entropy Root `fxa_ent_rt_c`) follow the
    /// exe's material selection (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050): in [`EffectMeshMode::VfxOnly`]
    /// they are left to `world/level/model_tree/meshes.rs` (which skips only [`is_vfx_mesh_shader`]), and in
    /// [`EffectMeshMode::All`] they are built as lit level [`Vanilla`] materials by [`Self::surface_mesh_material`].
    #[expect(clippy::too_many_arguments, reason = "effect mesh material lookup parameters")]
    fn mesh_material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        object: &str,
        preloaded: Option<&LoadedMao>,
        tint: Option<Vec4>,
        use_variation_tint: bool,
        material_colour: Option<[f32; 4]>,
    ) -> Option<VfxMeshMaterial> {
        let object = object.to_ascii_lowercase();
        let external_colour = Vec4::from_array(material_colour.unwrap_or(WHITE));
        let key = format!(
            "{object}/{:?}/{external_colour:?}/{}",
            set_variation_tint(tint, use_variation_tint, None),
            definitions.detail()
        );
        if let Some(found) = self.mesh_materials.get(&key) {
            return found.clone();
        }
        let made = (|| -> Result<VfxMeshMaterial, String> {
            let owned;
            let loaded = if let Some(loaded) = preloaded {
                loaded
            } else {
                owned = load_mao_pass(install, definitions, &object)?;
                &owned
            };
            let state = crate::render::material::pass_draw(definitions, &loaded.state);
            let Some(family) = vfx_mesh_family(&loaded.pixel) else {
                return Err(format!(
                    "{object}.mao: {}'s {} is not a VFX mesh shader",
                    loaded.semantic, loaded.pixel
                ));
            };
            // GeneralGui.mat's pass has no depth test (Reticle.sta), as drawn: the game draws its group (3dGUI) after
            // the world and before the characters, which cover the ring (draw_order.rs).
            let decal = self.load_mao_decal(install, &mut assets.images, &object, &loaded.mao)?;
            let user_colour = sanitize_authored_rgba(loaded.user_colour(tint, use_variation_tint));
            // The pass state's alpha test: z 1 where it has one, y its reference over 255 (Reticle.sta's is 0).
            let alpha_test = AlphaTest::uniform(state.alpha_test);
            let opacity = loaded.float("mml_fOpacityMultiplier", 1.0);
            let uv_scroll = if loaded.vertex == "vfxchunky0_scroll.vsh" {
                loaded.vector("mml_vUVScrollSpeed").unwrap_or(Vec4::ZERO)
            } else {
                Vec4::ZERO
            };
            let chunky_dd = family == DaoVfxMesh::FAMILY_CHUNKY_DD;
            let (white_2d, _) = self.blanks(&mut assets.images);
            let defaults = assets.defaults.as_deref();
            let reflection = self.blank_cube(&mut assets.images, defaults);
            let (
                specular_mask,
                emissive_mask,
                misc,
                family_vec,
                ambient,
                sun_direction,
                sun_color,
                tint_factors,
                distortion,
            ) = if chunky_dd {
                let default_spec = defaults.map_or_else(|| white_2d.clone(), |d| d.specular_mask.clone());
                let default_emissive = defaults.map_or_else(|| white_2d.clone(), |d| d.black.clone());
                let specular_mask = self.optional_slot_image(
                    install,
                    &mut assets.images,
                    defaults,
                    loaded,
                    "mml_tSpecularMask",
                    default_spec,
                );
                let emissive_mask = self.optional_slot_image(
                    install,
                    &mut assets.images,
                    defaults,
                    loaded,
                    "mml_tEmissiveMask",
                    default_emissive,
                );
                let falloff = loaded
                    .vector("mml_vFalloffParams")
                    .unwrap_or(Vec4::new(0.0, 0.0, 2.0, 1.0));
                let reflection_mult = loaded.float("mml_fSpecularReflectionMult", 1.0);
                let tint_color = loaded.vector("mml_vTintColor").unwrap_or(Vec4::ZERO);
                let area_ambient = assets.area_light.as_deref().map_or(Vec3::ZERO, |l| l.ambient);
                let ambient =
                    sanitize_authored_rgb(area_ambient + crate::render::lights::detail_ambient(definitions.detail()))
                        .extend(1.0);
                let (sun_direction, sun_color) = sun_uniforms(assets.area_look.as_deref().and_then(|l| l.sun_char))
                    .unwrap_or((Vec4::ZERO, Vec4::ZERO));
                let distortion = self.optional_pass1_distortion(
                    install,
                    definitions,
                    assets,
                    &object,
                    DistortionKind::Geometry,
                    None,
                );
                (
                    specular_mask,
                    emissive_mask,
                    Vec4::new(0.0, opacity, falloff.z, falloff.w),
                    Vec4::new(reflection_mult, family, alpha_test.z, alpha_test.y),
                    ambient,
                    sun_direction,
                    sun_color,
                    tint_divide_authored_factors(tint_color),
                    distortion,
                )
            } else {
                (
                    white_2d.clone(),
                    white_2d,
                    Vec4::new(
                        0.0,
                        opacity,
                        loaded.float("mml_fStartAlphaFresnel", 0.0),
                        loaded.float("mml_fEndAlphaFresnel", 1.0),
                    ),
                    Vec4::new(
                        loaded.float("mml_fInvertAlphaFresnel", 0.0),
                        family,
                        alpha_test.z,
                        alpha_test.y,
                    ),
                    Vec4::ZERO,
                    Vec4::ZERO,
                    Vec4::ZERO,
                    Vec4::ONE,
                    None,
                )
            };
            let material = assets.mesh_materials.add(DaoVfxMesh {
                params: DaoVfxMeshParams {
                    user_colour,
                    external_colour: sanitize_authored_rgba(external_colour),
                    fog_scene: FogScene::Level.uniform(),
                    misc,
                    family: family_vec,
                    uv_scroll,
                    ambient,
                    sun_direction,
                    sun_color,
                    tint_factors,
                    ..DaoVfxMeshParams::default()
                },
                decal,
                specular_mask,
                emissive_mask,
                reflection,
                state,
            });
            Ok(VfxMeshMaterial {
                material,
                distortion,
                chunky_dd,
            })
        })();
        let made = made.map_err(|e| warn!("{e}")).ok();
        self.mesh_materials.insert(key, made.clone());
        made
    }

    /// Reads a surface texture for a lit effect mesh (`EffectMeshMode::All`), applying the pass's `srgb` and `sampler`
    /// classification from `world::level::surface_materials::build_standalone_surface_material`.
    fn surface_image(
        &mut self,
        install: &paragon_assets::Index,
        images: &mut Assets<Image>,
        name: &str,
        srgb: bool,
        sampler: Sampler,
    ) -> Option<Handle<Image>> {
        use paragon_core::rendering::texture_manager::{texture_cache_name, texture_manager_load_file};

        let key = (texture_cache_name(name.trim()), srgb, sampler);
        if let Some(found) = self.surface_images.get(&key) {
            return found.clone();
        }
        let made = texture_manager_load_file(name.trim(), |f| install.has(f))
            .and_then(|file| {
                crate::world::level::pictures::read_image_with_sampler(install, &file, srgb, sampler)
                    .map_err(|e| warn!("{file}: {e}"))
                    .ok()
            })
            .map(|image| images.add(image));
        self.surface_images.insert(key, made.clone());
        made
    }

    /// Lit level [`Vanilla`] material and shadow-group eligibility for a non-VFX mesh node in [`EffectMeshMode::All`],
    /// delegating to `world::level::surface_materials::build_standalone_surface_material` and caching by material
    /// object and graphics detail.
    fn surface_mesh_material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        object: &str,
    ) -> Option<(Vanilla, bool)> {
        let detail = definitions.detail();
        let key = format!("{object}/{detail}");
        if let Some(found) = self.surface_mesh_materials.get(&key) {
            return found.clone();
        }
        let area_ambient = assets.area_light.as_deref().map_or(Vec3::ZERO, |l| l.ambient);
        let default_look = AreaLook::default();
        let area_look = assets.area_look.as_deref().unwrap_or(&default_look);
        let mut surface_assets = StandaloneSurfaceAssets {
            statics: assets.statics.as_deref_mut(),
            characters: assets.characters.as_deref_mut(),
            standard: assets.standard.as_deref_mut(),
            defaults: assets.defaults.as_deref(),
            area_look,
            area_ambient,
        };
        let images = &mut assets.images;
        let made = build_standalone_surface_material(
            install,
            definitions,
            object,
            &mut surface_assets,
            |name, srgb, sampler| self.surface_image(install, images, name, srgb, sampler),
        );
        self.surface_mesh_materials.insert(key, made.clone());
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::{DefaultTextures, character::DaoCharacter, static_mesh::DaoStatic};
    use crate::render::render_path::{AreaLight, AreaLook, PathMaterials};
    use crate::render::vfx::asset::EffectAsset;
    use crate::render::vfx::start::{EffectVisualMesh, spawn_effect};
    use crate::world::level::surface_materials::build_standalone_surface_material_for_test;
    use bevy::ecs::system::SystemState;
    use std::sync::Arc;

    fn surface_app() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::asset::AssetPlugin::default())
            .init_asset::<crate::render::material::effects::DaoVfx>()
            .init_asset::<DaoVfxMesh>()
            .init_asset::<crate::render::material::distortion::DaoDistortion>()
            .init_asset::<DaoStatic>()
            .init_asset::<DaoCharacter>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .insert_resource(DefaultTextures {
                black: Handle::default(),
                black_zero: Handle::default(),
                gray50: Handle::default(),
                white: Handle::default(),
                flat_normal: Handle::default(),
                specular_mask: Handle::default(),
                black_cube: Handle::default(),
                missing: Handle::default(),
                gore: Handle::default(),
            })
            .insert_resource(AreaLight {
                ambient: Vec3::new(0.2, 0.25, 0.3),
            })
            .insert_resource(AreaLook::default());
        app
    }

    /// `is_vfx_mesh_shader` is the single predicate shared by `world/level/model_tree/meshes.rs` (skipping only
    /// VFX-shader meshes) and `EffectLibrary::effect_meshes` (`EffectMeshMode::VfxOnly` taking only VFX-shader meshes).
    #[test]
    fn vfx_mesh_shader_predicate_partitions_vfx_and_lit_surface_shaders() {
        for vfx in ["vfxchunky0.psh", "vfxchunkydd.psh", "reticle.psh", "reticletint.psh"] {
            assert!(is_vfx_mesh_shader(vfx), "{vfx} must use DaoVfxMesh");
        }
        for surface in [
            "static1.psh",
            "static1_alph.psh",
            "prop1.psh",
            "weapon1.psh",
            "ch1armtnt.psh",
            "ch1notnt.psh",
        ] {
            assert!(!is_vfx_mesh_shader(surface), "{surface} must not use DaoVfxMesh");
        }
    }

    /// In `EffectMeshMode::All`, non-VFX surface materials (`Static.mat`, `Prop.mat`, `Weapon.mat`, `Character.mat`,
    /// or fallback) resolve via the shared level builder to [`Vanilla`] materials and spawn with `PathMaterials` and
    /// concrete `MeshMaterial3d`.
    #[test]
    fn surface_mesh_materials_build_vanilla_families_and_spawn_with_path_materials() {
        let mut app = surface_app();
        let mut state: SystemState<VfxAssets> = SystemState::new(app.world_mut());

        let (static_mat, weapon_mat, fallback_mat) = {
            let mut assets = state.get_mut(app.world_mut()).unwrap();
            let area_ambient = assets.area_light.as_deref().map_or(Vec3::ZERO, |l| l.ambient);
            let default_look = AreaLook::default();
            let area_look = assets.area_look.as_deref().unwrap_or(&default_look);
            let mut surface_assets = StandaloneSurfaceAssets {
                statics: assets.statics.as_deref_mut(),
                characters: assets.characters.as_deref_mut(),
                standard: assets.standard.as_deref_mut(),
                defaults: assets.defaults.as_deref(),
                area_look,
                area_ambient,
            };
            let (s, _) =
                build_standalone_surface_material_for_test("static1.psh", 0, HashMap::new(), 3, &mut surface_assets)
                    .expect("Static.mat resolves to DaoStatic");
            let (w, _) =
                build_standalone_surface_material_for_test("weapon1.psh", 0, HashMap::new(), 3, &mut surface_assets)
                    .expect("Weapon.mat resolves to DaoCharacter");
            let (f, _) =
                build_standalone_surface_material_for_test("unported0.psh", 0, HashMap::new(), 3, &mut surface_assets)
                    .expect("unported surface resolves to StandardMaterial");
            (s, w, f)
        };
        assert!(matches!(static_mat, Vanilla::Static(_)));
        assert!(matches!(weapon_mat, Vanilla::Character(_)));
        assert!(matches!(fallback_mat, Vanilla::Standard(_)));

        let asset = Arc::new(EffectAsset {
            effect: Effect {
                items: vec![paragon_assets::EffectItem {
                    name: "root_mesh".into(),
                    kind: paragon_assets::NodeKind::Mesh,
                    scale: 1.0,
                    ..Default::default()
                }],
                ..Default::default()
            },
            meshes: vec![EffectMesh {
                item: 0,
                mesh: Handle::default(),
                material: EffectMeshMaterial::Surface {
                    material: static_mat,
                    casts_shadow: false,
                },
            }],
            ..Default::default()
        });
        let owner = app.world_mut().spawn_empty().id();
        let level_root = app.world_mut().spawn_empty().id();
        let mut meshes = Assets::<Mesh>::default();
        let mut commands = app.world_mut().commands();
        let _effect = spawn_effect(
            &mut commands,
            super::super::SpawnResources::meshes_only(&mut meshes),
            Arc::clone(&asset),
            owner,
            &[],
            level_root,
            None,
            1.0,
        );
        app.world_mut().flush();

        let (path, mat3d) = app
            .world_mut()
            .query_filtered::<(&PathMaterials, &MeshMaterial3d<DaoStatic>), With<EffectVisualMesh>>()
            .single(app.world())
            .expect("surface effect mesh spawned with PathMaterials and DaoStatic");
        assert!(matches!(path.vanilla, Vanilla::Static(ref h) if h == &mat3d.0));
        assert_eq!(path.instance, None);

        // When `StaticInstances` and `Assets<DaoStatic>` are provided (runtime `VfxAssets::spawn_resources()`),
        // `Vanilla::Static` effect meshes allocate a dynamic lighting tag and clone their material handle per spawn.
        let mut instances = crate::render::material::static_mesh::StaticInstances::default();
        let mut statics = app
            .world_mut()
            .remove_resource::<Assets<DaoStatic>>()
            .expect("DaoStatic store");
        let base_handle = match &asset.meshes[0].material {
            EffectMeshMaterial::Surface {
                material: Vanilla::Static(h),
                ..
            } => h.clone(),
            _ => unreachable!(),
        };
        let spawned_owner = app.world_mut().spawn_empty().id();
        {
            let mut commands = app.world_mut().commands();
            let _effect = spawn_effect(
                &mut commands,
                super::super::SpawnResources {
                    meshes: &mut meshes,
                    statics: Some(&mut statics),
                    characters: None,
                    static_instances: Some(&mut instances),
                    settings: None,
                },
                asset,
                spawned_owner,
                &[],
                level_root,
                None,
                1.0,
            );
        }
        app.world_mut().flush();
        app.world_mut().insert_resource(statics);

        let spawned: Vec<_> = app
            .world_mut()
            .query_filtered::<(&PathMaterials, &MeshMaterial3d<DaoStatic>), With<EffectVisualMesh>>()
            .iter(app.world())
            .filter(|(p, _)| p.instance.is_some())
            .map(|(p, m)| (p.vanilla.clone(), p.instance, m.0.clone()))
            .collect();
        assert_eq!(spawned.len(), 1);
        assert!(matches!(&spawned[0].0, Vanilla::Static(h) if h == &spawned[0].2 && h != &base_handle));
        assert!(spawned[0].1.is_some());
    }

    /// Against an installed game with Shale's DLC (`prc_cp2`): Shale's crystal crusts (`fxc_shl_crys3_a_c` /
    /// `fxc_shl_crys3_w_c`, `fx_c_dd_crys.mao`) resolve through `DaoVfxMesh` (`FAMILY_CHUNKY_DD`) with Fire variation
    /// tint, rest `MaterialColor`, Pass 1 `DistortionDraw`, and `ChunkyDistortionMesh`.
    #[test]
    fn installed_shale_crystals_use_vfx_chunky_dd_with_tint_and_distortion() {
        let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
            return;
        };
        if !install.has("fxc_shl_crys3_a_c.mmh") {
            return;
        }
        let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");
        let mut app = surface_app();
        let mut state: SystemState<VfxAssets> = SystemState::new(app.world_mut());
        let mut assets = state.get_mut(app.world_mut()).unwrap();
        let mut library = EffectLibrary::default();

        // Fire crystal tint (0xFFFF7F19) applied to Shale's tier-3 armor crust (`fxc_shl_crys3_a_c.mmh`).
        let fire = Vec4::new(1.0, 0x7f as f32 / 255.0, 0x19 as f32 / 255.0, 1.0);
        let bytes = install.read("fxc_shl_crys3_a_c.mmh").expect("fxc_shl_crys3_a_c.mmh");
        let effect = Effect::parse(&bytes).expect("parse fxc_shl_crys3_a_c.mmh");
        let meshes = library.effect_meshes(
            (&install, &definitions),
            &mut assets,
            &effect,
            "fxc_shl_crys3_a_c.mmh",
            Some(fire),
            EffectMeshMode::All,
        );
        assert!(!meshes.is_empty(), "fxc_shl_crys3_a_c must build its crystal meshes");
        for m in &meshes {
            let EffectMeshMaterial::Vfx {
                material,
                material_colour,
                distortion,
                chunky_dd,
            } = &m.material
            else {
                panic!("shale crystal mesh must resolve to EffectMeshMaterial::Vfx, not Surface");
            };
            assert!(*chunky_dd);
            assert!(distortion.is_some(), "fx_c_dd_crys must build Pass 1 DistortionDraw");
            assert_eq!(*material_colour, Some([0.3, 0.3, 0.3, 0.5]));
            let mat = assets.mesh_materials.get(material).expect("DaoVfxMesh stored");
            assert!(mat.is_chunky_dd());
            assert!(!mat.is_ring());
            assert_eq!(mat.params.user_colour, fire);
            assert_eq!(mat.params.external_colour, Vec4::new(0.3, 0.3, 0.3, 0.5));
            assert_eq!(mat.params.misc.z, 2.0);
            assert_eq!(mat.params.misc.w, 1.0);
        }
    }

    /// Against an installed game: `VFX.mat::ChunkyScrollAddv` (`VFXChunky0_scroll.vsh`, e.g. `fx_m_orz_lb.mmh` /
    /// `fx_c_vol_light01.mao`) populates non-zero `uv_scroll`.
    #[test]
    fn installed_chunky_scroll_populates_uv_scroll() {
        let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
            return;
        };
        if !install.has("fx_m_orz_lb.mmh") {
            return;
        }
        let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");
        let mut app = surface_app();
        let mut state: SystemState<VfxAssets> = SystemState::new(app.world_mut());
        let mut assets = state.get_mut(app.world_mut()).unwrap();
        let mut library = EffectLibrary::default();

        let asset = library
            .model_effect(
                &install,
                &definitions,
                &mut assets,
                "fx_m_orz_lb",
                EffectMeshMode::VfxOnly,
            )
            .expect("fx_m_orz_lb loads");
        assert!(
            asset.meshes.iter().any(|m| match &m.material {
                EffectMeshMaterial::Vfx { material, .. } =>
                    assets
                        .mesh_materials
                        .get(material)
                        .is_some_and(|mat| mat.params.uv_scroll.truncate().truncate() != Vec2::ZERO),
                _ => false,
            }),
            "fx_m_orz_lb ChunkyScrollAddv mesh must populate non-zero uv_scroll"
        );
    }

    /// Against an installed game: catapult boulders (`fxa_fire_ctplt_p`) and metal shards (`fxa_met_shrd_p`) are
    /// excluded in `VfxOnly` (so `meshes.rs` draws them lit), while Entropy Root (`fxa_ent_rt_c`, `EffectMeshMode::All`)
    /// loads its `Static.mat` meshes as `EffectMeshMaterial::Surface`.
    #[test]
    fn installed_non_vfx_effect_meshes_route_to_level_in_vfx_only_and_surface_meshes_in_all() {
        let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
            return;
        };
        let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");
        let mut app = surface_app();
        let mut state: SystemState<VfxAssets> = SystemState::new(app.world_mut());
        let mut assets = state.get_mut(app.world_mut()).unwrap();
        let mut library = EffectLibrary::default();

        for projectile in ["fxa_fire_ctplt_p", "fxa_met_shrd_p"] {
            if let Some(asset) =
                library.model_effect(&install, &definitions, &mut assets, projectile, EffectMeshMode::VfxOnly)
            {
                assert!(
                    asset
                        .meshes
                        .iter()
                        .all(|m| !matches!(m.material, EffectMeshMaterial::Surface { .. })),
                    "{projectile} must not duplicate lit meshes in VfxOnly"
                );
            }
        }
        let roots = library
            .cutscene_effect(&install, &definitions, &mut assets, "fxa_ent_rt_c", true)
            .expect("fxa_ent_rt_c loads in All mode");
        assert!(
            roots
                .meshes
                .iter()
                .any(|m| matches!(m.material, EffectMeshMaterial::Surface { .. })),
            "fxa_ent_rt_c Static.mat roots must populate surface meshes in EffectMeshMode::All"
        );
        let empty_dir = std::env::temp_dir().join(format!("paragon-empty-surface-mesh-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&empty_dir);
        let empty_install = paragon_assets::Index::build(&empty_dir, None, None).unwrap();
        assert!(
            library
                .surface_mesh_material(&empty_install, &definitions, &mut assets, "no_such_surface_material")
                .is_none()
        );
        assert!(
            matches!(
                library
                    .surface_mesh_materials
                    .get(&format!("no_such_surface_material/{}", definitions.detail())),
                Some(None)
            ),
            "failing surface material objects must cache None to avoid rebuilding on every instance"
        );
        let _ = std::fs::remove_dir_all(&empty_dir);
    }
}
