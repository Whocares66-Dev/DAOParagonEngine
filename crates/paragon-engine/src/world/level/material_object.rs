//! A material object as the loader reads it: its definition, pass states, samplers and parameters.

use crate::render::material::DefaultTextures;
use crate::render::state::Sampler;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::model_tree::{MorphNodeParameters, MorphValue};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Index, Materials};
use paragon_core::rendering::material_instance::{TextureRequest, add_texture_request};
use paragon_core::rendering::texture_manager::MISSING_TEXTURE;
use std::sync::Arc;

/// A material object as read: its definition, semantic, the pixel shader the game draws it with
/// (its definition's pass for that semantic, at shader model 3), and its textures and parameters
/// by their names in lower case, each parameter the object's own or else the pass's default.
#[derive(Clone, PartialEq)]
pub(super) struct MaterialObject {
    pub(super) definition: String,
    /// Its draw-group depth biases at rest and under each fade attribute (`order_bias`).
    pub(super) orders: crate::render::state::GroupOrders,
    /// The vertex shader of the same pass, in lower case ("char2.vsh").
    pub(super) vertex_shader: String,
    pub(super) pixel_shader: String,
    /// Its pass's render state's file, in lower case ("eyelashpnch.sta").
    state: String,
    /// Whether its definition's second pass is DistortionGeom.vsh with DistortionGeom.psh (DistortionMaskDiffuse.mat's
    /// Prop and Static semantics: "Pass 1", DistortionMask.sta), drawn over the first (see
    /// [`Loader::distortion_over`]).
    distortion_pass: bool,
    /// Its semantic's categories, its RenderClass parsed (`MaterialSemantic::SetCategories` 0x004F6D60). 0 with no
    /// pass: the exe's semantic keeps its categories where no technique of it loads; the shim gives the class only with
    /// a pass, so an object whose semantic has no loading technique flags nothing here (not checked against the
    /// install).
    categories: u64,
    /// Whether its definition has a "PSSM" semantic, in any case (`MaterialObjectRef::FindSemantic` 0x004F27B0,
    /// `Material::FindSemanticByName` 0x00503140).
    pssm: bool,
    /// Its pass's render state (`render::state::draw`): the pipeline settings and the alpha test.
    pub(super) draw: crate::render::state::Draw,
    /// For a hair card (HairAlpha.mat's Default semantic, whose first pass is Hair0_Pass1.psh), the states of its
    /// passes 2 to 4 (HairAlphaPass2.sta, HairAlphaPass3.sta, HairAlphaPass4.sta): the card is drawn once under each.
    later_passes: Vec<crate::render::state::Draw>,
    /// Whether the engine draws it: its definition has a semantic and a valid technique for it
    /// (`SelectTechnique`, DAOLib #298). One with none draws nothing.
    pub(super) drawn: bool,
    /// Its RequiresID textures, in the file's order (`AddTextureRequest` 0x00500DF0): the texture requests the engine
    /// fills by a variant (0x004F6310), as a room model's own lightmap is (core's `choose_lightmap`).
    pub(super) texture_requests: Vec<TextureRequest>,
    textures: HashMap<String, String>,
    pub(super) parameters: HashMap<String, String>,
    /// The sampler its pass gives each texture its pixel shader samples, by the parameter's name in lower case (the
    /// shim's `TextureSampler`: the unit `MaterialPass::ResolveParameters` 0x00505150 binds it to, set by the pass's
    /// state).
    samplers: HashMap<String, Sampler>,
}

impl MaterialObject {
    pub(super) fn texture(&self, slot: &str) -> Option<&str> {
        self.textures.get(slot).map(String::as_str)
    }

    /// The sampler its pass draws the texture of a parameter (`slot`, in lower case) with: DefaultState.sta's stage
    /// sampler for a texture its pixel shader does not sample, which Paragon's port of the family may still bind.
    pub(super) fn sampler(&self, slot: &str) -> Sampler {
        self.samplers.get(slot).copied().unwrap_or(Sampler::LINEAR_WRAP)
    }

    /// The object as an instance holding parameters of its own gives them to its pass: the instance's vectors and
    /// floats before the object's (`apply_pass_parameters`, a request taken by its kind and name), the textures being
    /// read from `own` where they are bound. Which of its numbers go over the object's is core's `own_values`.
    pub(super) fn with_own(&self, own: &MorphNodeParameters) -> Self {
        use paragon_core::rendering::material_instance::ParameterKind;
        let mut object = self.clone();
        for ((kind, name), value) in own {
            let theirs: Vec<f32> = self
                .parameters
                .get(name)
                .map_or_default(|v| v.split_whitespace().filter_map(|n| n.parse().ok()).collect());
            let numbers: &[f32] = match (kind, value) {
                (ParameterKind::Float, MorphValue::Float(value)) => std::slice::from_ref(value),
                (ParameterKind::Vector4 | ParameterKind::Vector4Array, MorphValue::Vectors(v)) => v.as_flattened(),
                _ => continue,
            };
            let Some(values) = paragon_core::rendering::material_instance::node::own_values(*kind, &theirs, numbers)
            else {
                continue;
            };
            let text: Vec<String> = values.iter().map(f32::to_string).collect();
            object.parameters.insert(name.clone(), text.join(" "));
        }
        object
    }

    /// The texture its pass's own default names for a slot the object leaves empty (`Default_Black`, ...), where the
    /// install has it among the default textures (#257).
    pub(super) fn default_texture<'a>(&self, slot: &str, defaults: &'a DefaultTextures) -> Option<&'a Handle<Image>> {
        self.parameters.get(slot).and_then(|name| defaults.named(name))
    }

    /// Whether the character shader writes the diffuse's alpha times the opacity: a Ch1Alph or Ch2Alph pixel shader, or
    /// Cloth1.psh under DAMshNorm2S.sta (Cloth.mat's Blend semantic; its Default's DAMshOpqe2S.sta is opaque). Whether
    /// it is blended is the state's (`draw`).
    pub(super) fn writes_decal_alpha(&self) -> bool {
        paragon_core::rendering::material_instance::writes_decal_alpha(&self.pixel_shader)
            || (self.pixel_shader == "cloth1.psh" && self.state.starts_with("damshnorm"))
    }

    /// Flags a mesh with this material sets on its owner (`CreateMaterialInstance`, 0x0055A050).
    fn owner_flags(&self) -> u32 {
        paragon_core::rendering::material_instance::create_material_instance(self.categories, self.pssm, 0).object
    }

    /// Whether this material object's render class sets the owner prop flag (`OBJECT_PROP`, 0x10000: `Prop.mat`).
    pub(super) fn is_prop(&self) -> bool {
        self.owner_flags() & paragon_core::rendering::material_instance::OBJECT_PROP != 0
    }

    /// Whether a model mesh node's material qualifies for the draw-order program's shadow groups (`Shadow0_*` /
    /// `Shadow1_*` in `dadefaultsub.sub.xml`): its definition has a `PSSM` semantic (else `CreateMaterialInstance`
    /// 0x0055A050 sets `UnsupportedCaster`, 0x20000) and its render class does not include `eye` (`exclude class eye`).
    pub(super) fn supports_shadow_group(&self) -> bool {
        use paragon_core::rendering::material_instance::{NODE_NO_PSSM, create_material_instance};
        use paragon_core::rendering::shadow_partition::{CasterSource, casts_in_shadow_group};
        let attrs = create_material_instance(self.categories, self.pssm, NODE_NO_PSSM).node;
        casts_in_shadow_group(CasterSource::Model, true, self.categories, attrs)
    }

    /// The ported static shader drawing it, if its pixel shader is one: Static1.psh and its
    /// alpha, punch-through and black variants, so far.
    pub(super) fn static_shader(&self) -> Option<paragon_core::rendering::material_instance::StaticShader> {
        paragon_core::rendering::material_instance::StaticShader::of(&self.pixel_shader)
    }

    /// Whether its pass's state tests alpha or blends (a punch-through state, "...Pnch.sta", tests alpha: the lashes'
    /// strip, drawn opaque, was a dark band about the eyes).
    pub(super) fn is_cut_out(&self) -> bool {
        self.draw.alpha_test.is_some() || self.draw.blend.is_some()
    }

    /// Whether this material object's shader reads the mesh's COLOR0 (`Water.mat` or `Lava.mat`).
    pub(super) fn is_water(&self) -> bool {
        matches!(self.definition.as_str(), "water.mat" | "lava.mat")
    }

    /// Synthetic material object for unit tests covering standalone surface material assembly without an install.
    #[cfg(test)]
    pub(super) fn test_fixture(
        pixel_shader: &str,
        categories: u64,
        textures: HashMap<String, String>,
        parameters: HashMap<String, String>,
        samplers: HashMap<String, Sampler>,
    ) -> Self {
        Self {
            definition: "test.mat".into(),
            orders: crate::render::state::GroupOrders {
                base: -26_000.0,
                cutoff: -19_000.0,
                fadeout: -12_000.0,
                pre_emitter: -13_000.0,
                lod_fade: -8_000.0,
            },
            vertex_shader: String::new(),
            pixel_shader: pixel_shader.into(),
            state: String::new(),
            distortion_pass: false,
            categories,
            pssm: true,
            draw: crate::render::state::Draw::opaque(),
            later_passes: Vec::new(),
            drawn: true,
            texture_requests: Vec::new(),
            textures,
            parameters,
            samplers,
        }
    }
}

/// What makes one vanilla static material differ from another of the same material object.
#[derive(PartialEq, Eq, Hash)]
pub(super) struct StaticKey {
    pub(super) object: String,
    pub(super) atlas: String,
    pub(super) ambient: [u32; 3],
    /// The room probe's reflection cube's file, lowercase; empty for none.
    pub(super) cube: String,
    /// Per-object sun share (`ObjectLighting::sun_scale`) bits so sunlit and roof-shaded props do not share a handle.
    pub(super) sun_scale: u32,
}

/// Outcome of reading and validating one `.mao` against `Materials`, before `MISSING_OBJECT` fallback.
#[derive(Clone)]
enum MaterialResolution {
    Object(Arc<MaterialObject>),
    /// The `.mao` parsed, but its `.mat` has no valid semantic (`SetMaterialObject` takes `MISSING_OBJECT`).
    InvalidMaterial {
        definition: String,
    },
    /// No resource or `.mao` parse failure (`GetObject` takes `MISSING_OBJECT`).
    Missing,
}

#[derive(Clone)]
struct CachedMaterial {
    resolution: MaterialResolution,
    missing: Vec<String>,
}

/// Bounded cross-load cache of parsed `.mao` material objects attached to an [`Index`].
struct MaterialObjectCache(std::sync::Mutex<paragon_assets::cache::LruCache<(i32, String), CachedMaterial>>);

const MAX_CACHED_MATERIAL_OBJECTS: usize = 2048;

fn shared_material_cache(install: &Index) -> Arc<MaterialObjectCache> {
    install.kept(|| {
        MaterialObjectCache(std::sync::Mutex::new(
            paragon_assets::cache::LruCache::with_max_entries(paragon_assets::cache::ram_scaled_entries(
                MAX_CACHED_MATERIAL_OBJECTS,
            )),
        ))
    })
}

/// The pipeline settings of a material object's pass state (`render::state::draw`): its `.sta` over
/// DefaultState.sta, or Direct3D's defaults where the install has no such file.
fn pass_state(definitions: &Materials, file: &str, missing: &mut Vec<String>) -> crate::render::state::Draw {
    let state = definitions.state(file).unwrap_or_else(|| {
        missing.push(format!("{file}: no render state file"));
        paragon_assets::RenderState {
            device: [None; paragon_assets::STATE_COUNT],
            samplers: [[None; paragon_assets::SAMPLER_STATE_COUNT]; paragon_assets::SAMPLER_STAGES],
        }
    });
    crate::render::state::draw(&state)
}

/// Thread-safe `.mao` + `.mat` + `.sta` resolution, backed by the install's bounded [`MaterialObjectCache`] keyed by
/// `(definitions.detail(), key)`.
fn load_material_object(install: &Index, definitions: &Materials, key: &str) -> CachedMaterial {
    let shared = shared_material_cache(install);
    let cache_key = (definitions.detail(), key.to_owned());
    if let Some(hit) = shared.0.lock().ok().and_then(|mut c| c.get(&cache_key).cloned()) {
        return hit;
    }
    let built = build_material_object(install, definitions, key);
    if let Ok(mut c) = shared.0.lock() {
        c.insert(cache_key, built.clone(), 0);
    }
    built
}

fn build_material_object(install: &Index, definitions: &Materials, key: &str) -> CachedMaterial {
    let mut missing = Vec::new();
    let Some(parsed) = crate::render::material::read_mao(install, key) else {
        missing.push(format!("{key}.mao: no resource {key}.mao ({MISSING_OBJECT}.mao drawn)"));
        return CachedMaterial {
            resolution: MaterialResolution::Missing,
            missing,
        };
    };
    match parsed {
        Ok(mao) => {
            let definition = mao.material().to_ascii_lowercase();
            // The object's DefaultSemantic is taken where the definition has a semantic of that name, else the
            // definition's own default (0x00507BB2 and 0x00503520; the shim's pass_at does it): Lava.mat's
            // "Diffuse" and "Volume", which it has not, draw its first semantic, Opaque; Clouds.mat, which has
            // no "Default", draws its first, Clouds (as elgara-agent's capture of the Fade showed).
            let semantic = mao.semantic();
            // A technique whose shaders the install does not have is passed over for the next block
            // (`ValidatePasses` 0x00506E40, `LoadVertexShader` 0x004FE3D0 finding the shader's ".fxo").
            let exists = |resource: &str| install.has(resource);
            let loads: Option<&dyn Fn(&str) -> bool> = Some(&exists);
            // `ApplyMaterialDefaults` 0x00502BB0 also clears the flag when `ApplyParamDefaults` 0x005028C0 returns
            // false for a chosen pass, which it does for one case only: a Vector4f parameter of Size over 1
            // (`GetType` 3, 0x0050F0B0) the object lacks and whose `IsLoaded` (0x004ECF60, the byte at +4) is
            // clear. That byte is set by `MaterialArtVector4f::SetDefault` 0x0050F540 as its first statement, and
            // `CreateArt` calls it for every parameter, with the empty text where the .mat has no Default, so no
            // parsed material has the case: an array with no Default is zeros, and nothing here can fail.
            // The material's validity (`Material::Validate` 0x00503240: a valid semantic, any) decides whether the
            // instance keeps this object: `SetMaterialObject` 0x004F49B0 takes the default material object when the
            // object's `IsValid` (0x004FE920) is clear, which `ApplyMaterialDefaults` 0x00502BB0 does for a
            // material with no valid semantic. The object's own semantic is not tested there: one that is not valid
            // beside another that is keeps the material and draws nothing (no technique: `pass` is an error).
            let material_valid = definitions.valid(&mao.material(), loads);
            let pass = definitions
                .pass_loaded(&mao.material(), &semantic, 0, loads)
                .map_err(|e| {
                    if material_valid {
                        missing.push(format!("{key}.mao's pass: {e} (drawn as nothing)"));
                    }
                })
                .ok();
            let wanted = format!("{key}.mao");
            let taken = paragon_core::rendering::material_instance::set_material_object(&wanted, material_valid);
            if !taken.eq_ignore_ascii_case(&wanted) {
                missing.push(format!(
                    "{key}.mao: its material has no valid semantic ({MISSING_OBJECT}.mao drawn)"
                ));
                return CachedMaterial {
                    resolution: MaterialResolution::InvalidMaterial { definition },
                    missing,
                };
            }
            let pixel_shader = pass
                .as_ref()
                .map_or(String::new(), |p| p.pixel_shader.to_ascii_lowercase());
            let pixel_shader = paragon_core::rendering::material_instance::family_shader(&pixel_shader).to_owned();
            let vertex_shader = pass
                .as_ref()
                .map_or(String::new(), |p| p.vertex_shader.to_ascii_lowercase());
            let state = pass.as_ref().map_or(String::new(), |p| p.state.to_ascii_lowercase());
            let second = if pass.is_some() {
                definitions.pass_loaded(&mao.material(), &semantic, 1, loads).ok()
            } else {
                None
            };
            let distortion_pass = second.as_ref().is_some_and(|p| {
                p.vertex_shader.eq_ignore_ascii_case("distortiongeom.vsh")
                    && p.pixel_shader.eq_ignore_ascii_case("distortiongeom.psh")
            });
            // Each texture's sampler in the pass that samples it: the first pass's, and for a distortion drawn over
            // the surface, its own pass's for the textures the first does not sample (mml_tDistortion).
            let mut samplers = texture_samplers(pass.as_ref());
            if distortion_pass {
                for (name, sampler) in texture_samplers(second.as_ref()) {
                    samplers.entry(name).or_insert(sampler);
                }
            }
            let parameters = crate::render::material::parameter_values(
                pass.as_ref().map_or(&[], |p| &p.parameters),
                &mao.parameters(),
                &[],
            );
            let draw = pass_state(definitions, &state, &mut missing);
            // The game renders here (the graphics object's slot 0xF8, as the tree level of detail starts with it),
            // so an `lm.dds` request's substitute is the missing texture.
            let rendering = paragon_core::rendering::tree_lod::TreeLodFactor::default().rendering_enabled;
            let mut texture_requests = Vec::new();
            for texture in mao.textures().iter().filter(|t| t.requires_id) {
                add_texture_request(
                    &mut texture_requests,
                    &texture.slot,
                    &texture.resource,
                    rendering,
                    MISSING_TEXTURE,
                );
            }
            let categories = pass.as_ref().map_or(0, |p| {
                paragon_core::rendering::material_instance::parse_material_categories(&p.render_class)
            });
            let pssm = definitions.semantics(&mao.material(), loads).is_ok_and(|semantics| {
                paragon_core::rendering::material_instance::has_pssm_semantic(semantics.iter().map(|s| s.name.as_str()))
            });
            let later_passes = if pixel_shader == "hair0_pass1.psh" {
                (1..4)
                    .map_while(|at| definitions.pass_loaded(&mao.material(), &semantic, at, loads).ok())
                    .map(|p| pass_state(definitions, &p.state.to_ascii_lowercase(), &mut missing))
                    .collect()
            } else {
                Vec::new()
            };
            let orders = {
                use paragon_core::rendering::material_instance::order_bias;
                use paragon_formats::submission_program::attribute;
                let material_name = mao.material();
                let groups = definitions.draw_groups();
                let bias = |attrs| {
                    order_bias(
                        &groups,
                        definitions.draw_group_with_attributes(&material_name, &semantic, attrs),
                    )
                };
                crate::render::state::GroupOrders {
                    base: bias(0),
                    cutoff: bias(attribute::OCCLUDER),
                    fadeout: bias(attribute::FADEOUT_OBJECT),
                    pre_emitter: bias(attribute::FADEOUT_OBJECT | attribute::FADEOUT_PRE_EMITTER),
                    lod_fade: bias(attribute::LOD_FADE),
                }
            };
            CachedMaterial {
                resolution: MaterialResolution::Object(Arc::new(MaterialObject {
                    definition,
                    orders,
                    vertex_shader,
                    pixel_shader,
                    state,
                    distortion_pass,
                    categories,
                    pssm,
                    draw,
                    later_passes,
                    // The default object is bound whether or not it is valid (`SetMaterialObject` 0x004F49B0 replaces
                    // once, and `GetObject` 0x004F78E0 does not look further), so it draws by its own semantic like any
                    // other: where the archive lacks Default_Missing.mat too its material does not load and the
                    // semantic is null, which `MaterialObjectInstance::Render` 0x004F5840 does not draw (0x004F58FD).
                    drawn: paragon_core::rendering::material_instance::instance_draws(pass.is_some()),
                    texture_requests,
                    textures: mao
                        .textures()
                        .into_iter()
                        .map(|t| (t.slot.to_ascii_lowercase(), t.resource))
                        .collect(),
                    parameters,
                    samplers,
                })),
                missing,
            }
        }
        Err(e) => {
            // A resource that does not parse gives a null object (0x004F7574, `TakeMaterialObject`) and `GetObject`
            // 0x004F78E0 takes the default material object, as for a missing resource.
            missing.push(format!("{key}.mao: {e} ({MISSING_OBJECT}.mao drawn)"));
            CachedMaterial {
                resolution: MaterialResolution::Missing,
                missing,
            }
        }
    }
}

/// Thread-safe resolution and cache warming for a material object (`name` with or without `.mao`), preserving exact
/// [`Loader::object`] fallback to [`MISSING_OBJECT`] when the resource is absent, unparseable, or has no valid
/// semantic.
pub(super) fn resolve_material_object(
    install: &Index,
    definitions: &Materials,
    name: &str,
) -> Option<Arc<MaterialObject>> {
    let key = object_key(name);
    match load_material_object(install, definitions, &key).resolution {
        MaterialResolution::Object(object) => Some(object),
        MaterialResolution::InvalidMaterial { .. } | MaterialResolution::Missing => {
            if key == MISSING_OBJECT {
                None
            } else {
                match load_material_object(install, definitions, MISSING_OBJECT).resolution {
                    MaterialResolution::Object(fallback) => Some(fallback),
                    MaterialResolution::InvalidMaterial { .. } | MaterialResolution::Missing => None,
                }
            }
        }
    }
}

impl Loader<'_> {
    /// Collect the owner flags set by the model's mesh materials.
    pub(super) fn owner_flags(&mut self, nodes: &[paragon_assets::Node]) -> u32 {
        nodes.iter().filter_map(|n| n.mesh.as_ref()).fold(0, |flags, mesh| {
            let lower = mesh.material.to_ascii_lowercase();
            let key = lower.strip_suffix(".mao").unwrap_or(&lower);
            flags | self.object(key).map_or(0, |object| object.owner_flags())
        })
    }

    /// The material object of `key` (a .mao's name in lower case, without ".mao"): core's `get_object` 0x004F78E0,
    /// which takes the game's Default_Miss01.mao (MISSING_OBJECT) for one that does not load.
    pub(super) fn object(&mut self, key: &str) -> Option<Arc<MaterialObject>> {
        let _phase = paragon_assets::profile::phase("material object");
        paragon_core::rendering::material_instance::get_object(self, &format!("{key}.mao"))
    }

    /// `Load` 0x004F72D0 of the material object `key`; `None` when the install has no resource of it (the windmill
    /// lak109d's fvi_brickwall2) or it does not parse. A failure is held as `None`, so it is read once.
    fn load_object(&mut self, key: &str) -> Option<Arc<MaterialObject>> {
        if self.cache.objects.contains_key(key) {
            return None;
        }
        let cached = load_material_object(self.install, self.definitions, key);
        self.cache.missing.extend(cached.missing);
        match cached.resolution {
            MaterialResolution::Object(obj) => {
                *self.cache.definitions.entry(obj.definition.clone()).or_default() += 1;
                *self.cache.pixel_shaders.entry(obj.pixel_shader.clone()).or_default() += 1;
                self.cache.objects.insert(key.to_owned(), Some(obj.clone()));
                Some(obj)
            }
            MaterialResolution::InvalidMaterial { definition } => {
                *self.cache.definitions.entry(definition).or_default() += 1;
                let fallback = self.object(MISSING_OBJECT);
                if fallback.is_none() {
                    self.cache.objects.insert(key.to_owned(), None);
                }
                fallback
            }
            MaterialResolution::Missing => {
                self.cache.objects.insert(key.to_owned(), None);
                None
            }
        }
    }

    /// A material object's own `mml_vTintMaskColours`, where it gives all ten vectors.
    pub(super) fn object_tint(&mut self, material: &str) -> Option<[Vec4; 10]> {
        let lower = material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key)?;
        let values: Vec<f32> = object
            .parameters
            .get("mml_vtintmaskcolours")?
            .split_whitespace()
            .filter_map(|n| n.parse().ok())
            .collect();
        (values.len() >= 40).then(|| std::array::from_fn(|i| Vec4::from_slice(&values[i * 4..])))
    }

    /// The states of a hair card's passes 2 to 4 (`MaterialObject::later_passes`); none for another material.
    pub(super) fn later_passes(&mut self, name: &str) -> Vec<crate::render::state::Draw> {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        self.object(&key).map_or_else(Vec::new, |o| o.later_passes.clone())
    }

    /// Water and lava read the mesh's COLOR0. Terrain computes it from the first light register.
    pub(super) fn room_mesh_inputs(&mut self, name: &str) -> (bool, u32) {
        use paragon_core::rendering::lights::manager::{RENDERABLE_KIND_8, RENDERABLE_MESH};
        let object = self.object(&object_key(name));
        let colours = object.as_ref().is_some_and(|o| o.is_water());
        // ObjectNodeTerrain::GetKind (0x005B2490).
        let kind = if object.as_ref().is_some_and(|o| o.definition == "terrain.mat") {
            RENDERABLE_KIND_8
        } else {
            RENDERABLE_MESH
        };
        (colours, kind)
    }

    /// A cloth node's draw (render/cloth.rs): its rest mesh under the material object it names, and the simulation that
    /// rewrites the mesh each frame. False where the material is not spawned.
    pub(super) fn spawn_cloth(
        &mut self,
        entity: &mut EntityCommands,
        cloth: &paragon_assets::Cloth,
        lighting: &ObjectLighting,
        shape_held: Vec<usize>,
        sky_dome: bool,
    ) -> bool {
        let (materials, source) = self.bind_material(&cloth.material, None, lighting, None, false);
        let casts_shadow = !sky_dome && self.cloth_casts_shadow(&materials.vanilla, &cloth.material);
        // Its own mesh: nothing else shares it, the simulation rewrites it.
        let mesh = self.meshes.add(crate::render::cloth::rest_mesh(cloth));
        crate::render::render_path::insert_rendered_mesh(
            entity,
            (
                Mesh3d(mesh.clone()),
                crate::render::cloth::ClothNode::with_shape_held(cloth, mesh.clone(), shape_held),
                bevy::camera::visibility::NoFrustumCulling,
            ),
            materials,
            casts_shadow,
        );
        source.attach(entity, mesh)
    }

    /// Whether a cloth sheet's bound material represents opaque or alpha-tested solid fabric
    /// (banners, flags, tent cloth) eligible to cast dynamic shadows.
    fn cloth_casts_shadow(&mut self, material: &crate::render::render_path::Vanilla, name: &str) -> bool {
        use crate::render::render_path::Vanilla;
        match material {
            Vanilla::Static(handle) => self
                .statics
                .get(handle)
                .is_some_and(crate::render::shadow::is_opaque_architecture),
            Vanilla::Character(handle) => {
                self.characters
                    .get(handle)
                    .is_some_and(|m| !matches!(m.effective_alpha_mode(), AlphaMode::Blend))
                    && self.supports_shadow_group(name)
            }
            _ => false,
        }
    }

    /// The distortion pass of a material object whose definition draws one after its surface
    /// (DistortionMaskDiffuse.mat: the surface with Pass 0, then DistortionGeom over it with Pass 1), if it has one.
    pub(super) fn distortion_over(
        &mut self,
        name: &str,
    ) -> Option<Handle<crate::render::material::distortion::DaoDistortion>> {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key)?;
        object.distortion_pass.then(|| self.distortion_material(&key, &object))
    }

    /// Whether a model mesh node's material qualifies for the draw-order program's shadow groups
    /// ([`MaterialObject::supports_shadow_group`]).
    pub(super) fn supports_shadow_group(&mut self, name: &str) -> bool {
        let key = object_key(name);
        self.object(&key).is_none_or(|o| o.supports_shadow_group())
    }

    /// `count` vectors of four of a material object's array parameter.
    pub(super) fn vectors(object: &MaterialObject, name: &str, count: usize) -> Vec<Vec4> {
        let numbers: Vec<f32> = object
            .parameters
            .get(name)
            .map_or_default(|v| v.split_whitespace().filter_map(|s| s.parse().ok()).collect());
        (0..count)
            .map(|i| {
                let at = |j: usize| numbers.get(i * 4 + j).copied().unwrap_or(0.0);
                Vec4::new(at(0), at(1), at(2), at(3))
            })
            .collect()
    }
}

/// Unsigned normalised D3DDECLTYPEs, which the core gives in [0, 1]: D3DCOLOR, UBYTE4N, USHORT2N, USHORT4N.
/// The material object the game takes for a name it does not find: the global 0x00C30918, set to
/// "Default_Miss01.mao" (0x00AF2B98) by the static init at 0x00ACF000, which the load at 0x004F78E0 asks again for
/// (0x004F6F30 gives it) when the name's own is not found by 0x004F72D0.
const MISSING_OBJECT: &str = "default_miss01";

/// The loader's material objects, held by their key (the name in lower case without ".mao").
pub(super) fn object_key(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    lower.strip_suffix(".mao").unwrap_or(&lower).to_owned()
}

impl paragon_core::rendering::material_instance::MaterialObjectManager for Loader<'_> {
    type Object = Arc<MaterialObject>;

    fn find(&self, name: &str) -> Option<Self::Object> {
        self.cache.objects.get(&object_key(name)).cloned().flatten()
    }

    fn load(&mut self, name: &str) -> Option<Self::Object> {
        self.load_object(&object_key(name))
    }

    fn register(&mut self, name: &str, object: Self::Object) {
        self.cache.objects.insert(object_key(name), Some(object));
    }
}

/// The sampler a pass gives each texture its pixel shader samples, by the parameter's name in lower case (the shim's
/// `TextureSampler`); none for a pass that is not there.
fn texture_samplers(pass: Option<&paragon_assets::Pass>) -> HashMap<String, Sampler> {
    pass.into_iter()
        .flat_map(|p| &p.parameters)
        .filter_map(|p| Some((p.name.to_ascii_lowercase(), p.sampler?)))
        .map(|(name, sampler)| (name, Sampler::of(&sampler.states)))
        .collect()
}

#[cfg(test)]
mod texture_sampler_tests {
    use super::{Sampler, texture_samplers};
    use paragon_assets::{Pass, PassParameter, SAMPLER_STATE_COUNT, TextureSampler};

    fn parameter(name: &str, sampler: Option<TextureSampler>) -> PassParameter {
        PassParameter {
            name: name.into(),
            kind: "Texture".into(),
            default: String::new(),
            unset: String::new(),
            internal: false,
            sampler,
        }
    }

    /// DAMshOpqe1S.sta's smpFresnelMask (point, no mip filter, CLAMP) on the texture its pixel shader binds to it: the
    /// texture takes that sampler by its parameter's name, and a texture the shader does not sample (no unit) has none,
    /// so the object gives it DefaultState.sta's.
    #[test]
    fn a_texture_takes_the_sampler_its_pass_gives_its_unit() {
        // By sta::SamplerType (0 ADDRESSU, 1 ADDRESSV, 3 MAGFILTER, 4 MINFILTER, 5 MIPFILTER) the sta::SamplerValue
        // codes (2 TEXADD_CLAMP, 6 TEXFILT_POINT, 5 TEXFILT_NONE) DAMshOpqe1S.sta gives smpFresnelMask.
        let mut states = [None; SAMPLER_STATE_COUNT];
        for (at, value) in [(0, 2), (1, 2), (3, 6), (4, 6), (5, 5)] {
            states[at] = Some(value);
        }
        let pass = Pass {
            vertex_shader: "Static1.vsh".into(),
            pixel_shader: "Static1.psh".into(),
            state: "DAMshOpqe1S.sta".into(),
            render_class: "Opaque,Static1".into(),
            parameters: vec![
                parameter("mml_tFresnelMask", Some(TextureSampler { unit: 5, states })),
                parameter("mml_tReliefMap", None),
            ],
        };
        let samplers = texture_samplers(Some(&pass));
        assert_eq!(samplers.get("mml_tfresnelmask"), Some(&Sampler::of(&states)));
        assert_ne!(samplers["mml_tfresnelmask"], Sampler::LINEAR_WRAP);
        assert!(!samplers.contains_key("mml_treliefmap"));
        assert!(texture_samplers(None).is_empty());
    }
}

#[cfg(test)]
pub(super) mod resolve_material_object_tests {
    use super::{MISSING_OBJECT, MaterialObject, object_key, resolve_material_object, shared_material_cache};
    use crate::render::material::{
        DefaultTextures,
        character::DaoCharacter,
        distortion::DaoDistortion,
        sky::{DaoClouds, DaoSky},
        static_mesh::{DaoStatic, SceneLights, StaticInstances},
        terrain::{DaoTerrain, DaoVista},
        water::{DaoFlowingWater, DaoLava, DaoWater},
    };
    use crate::render::render_path::AreaLook;
    use crate::world::level::drawing::DrawAssets;
    use crate::world::level::{Install, MaterialDefinitions};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;
    use std::sync::Arc;

    struct LoaderProbe {
        object: Option<Arc<MaterialObject>>,
        definitions: Vec<(String, usize)>,
        pixel_shaders: Vec<(String, usize)>,
        missing: Vec<String>,
    }

    pub(in crate::world::level) fn loader_world(
        install: Arc<paragon_assets::Index>,
        definitions: Arc<paragon_assets::Materials>,
    ) -> World {
        let mut world = World::new();
        macro_rules! assets {
            ($($asset:ty),+) => { $(world.init_resource::<Assets<$asset>>();)+ };
        }
        assets!(
            DaoStatic,
            DaoTerrain,
            DaoCharacter,
            DaoWater,
            DaoFlowingWater,
            DaoLava,
            DaoSky,
            DaoClouds,
            DaoDistortion,
            DaoVista,
            StandardMaterial,
            Image,
            Mesh
        );
        world.init_resource::<StaticInstances>();
        world.init_resource::<SceneLights>();
        world.init_resource::<crate::world::level::pictures::PictureStats>();
        world.init_resource::<crate::world::level::loader::AreaRenderCache>();
        world.insert_resource(Install(install));
        world.insert_resource(MaterialDefinitions(definitions));
        world.insert_resource(DefaultTextures {
            black: default(),
            black_zero: default(),
            gray50: default(),
            white: default(),
            flat_normal: default(),
            specular_mask: default(),
            black_cube: default(),
            missing: default(),
            gore: default(),
        });
        world
    }

    fn probe_loader_object(
        In(key): In<String>,
        install: Res<Install>,
        definitions: Res<MaterialDefinitions>,
        defaults: Res<DefaultTextures>,
        mut assets: DrawAssets,
    ) -> LoaderProbe {
        let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, AreaLook::default());
        let object = loader.object(&key);
        let mut defs: Vec<_> = std::mem::take(&mut loader.cache.definitions).into_iter().collect();
        defs.sort();
        let mut shaders: Vec<_> = std::mem::take(&mut loader.cache.pixel_shaders).into_iter().collect();
        shaders.sort();
        LoaderProbe {
            object,
            definitions: defs,
            pixel_shaders: shaders,
            missing: std::mem::take(&mut loader.cache.missing),
        }
    }

    #[test]
    fn resolve_material_object_matches_loader_object_and_keys_by_detail() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let definitions = Arc::new(paragon_assets::Materials::open(&game).expect("materials.erf"));

        // Valid material object parity (including case-insensitive + `.mao` suffix normalization).
        definitions.set_detail(3);
        let warmed = resolve_material_object(&install, &definitions, "ANVIL_01.MAO").expect("anvil_01");
        let mut world = loader_world(install.clone(), definitions.clone());
        let loaded = world
            .run_system_once_with(probe_loader_object, "anvil_01".to_owned())
            .expect("probe");
        assert!(loaded.object.as_deref() == Some(warmed.as_ref()));
        assert_eq!(loaded.definitions, vec![(warmed.definition.clone(), 1)]);
        assert_eq!(loaded.pixel_shaders, vec![(warmed.pixel_shader.clone(), 1)]);
        assert!(loaded.missing.is_empty());

        // Missing `.mao` falls back to `MISSING_OBJECT` and preserves Loader's missing/definition/shader stats.
        let missing_key = "definitely_missing_material_for_unit_test";
        let fallback = resolve_material_object(&install, &definitions, MISSING_OBJECT).expect("default_miss01");
        let resolved_missing = resolve_material_object(&install, &definitions, missing_key).expect("missing fallback");
        assert!(resolved_missing.as_ref() == fallback.as_ref());
        let loaded_missing = world
            .run_system_once_with(probe_loader_object, missing_key.to_owned())
            .expect("probe missing");
        assert!(loaded_missing.object.as_deref() == Some(fallback.as_ref()));
        assert!(
            loaded_missing
                .missing
                .iter()
                .any(|msg| msg.contains("no resource definitely_missing_material_for_unit_test.mao"))
        );
        assert_eq!(loaded_missing.definitions, vec![(fallback.definition.clone(), 1)]);
        assert_eq!(loaded_missing.pixel_shaders, vec![(fallback.pixel_shader.clone(), 1)]);

        // Detail-level keying: detail 0 and detail 3 occupy distinct cache entries and stay in parity with Loader.
        definitions.set_detail(0);
        // Match live_material::rebind, which invalidates the area cache but keeps the shared detail-keyed cache.
        world
            .resource_mut::<crate::world::level::loader::AreaRenderCache>()
            .clear_for_rebind();
        let detail0 = resolve_material_object(&install, &definitions, "anvil_01").expect("anvil_01 detail 0");
        let loaded_detail0 = world
            .run_system_once_with(probe_loader_object, "anvil_01".to_owned())
            .expect("probe detail 0");
        assert!(loaded_detail0.object.as_deref() == Some(detail0.as_ref()));
        let shared = shared_material_cache(&install);
        let mut cache = shared.0.lock().expect("material cache lock");
        assert!(cache.get(&(3, object_key("anvil_01"))).is_some());
        assert!(cache.get(&(0, object_key("anvil_01"))).is_some());
    }

    #[test]
    fn resolve_material_object_is_thread_safe_across_concurrent_calls() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let definitions = Arc::new(paragon_assets::Materials::open(&game).expect("materials.erf"));
        definitions.set_detail(3);

        let keys = [
            "anvil_01",
            "ANVIL_01.MAO",
            "default_miss01",
            "missing_concurrent_test_material",
        ];
        let expected: Vec<_> = keys
            .iter()
            .map(|k| resolve_material_object(&install, &definitions, k))
            .collect();

        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..4)
                .map(|_| {
                    let install = &install;
                    let definitions = &definitions;
                    scope.spawn(move || {
                        keys.iter()
                            .map(|k| resolve_material_object(install, definitions, k))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for handle in handles {
                let got = handle.join().expect("thread finished");
                for (a, b) in got.iter().zip(&expected) {
                    assert!(a.as_deref() == b.as_deref());
                }
            }
        });
    }
}
