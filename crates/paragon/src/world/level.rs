//! A level from the game's files: every room of `env/<level>`, each room's
//! placed models, each model's node tree, its meshes, materials and lightmaps.
//!
//! Every mesh gets its material (`render_path.rs`): the game's own shader where its
//! family is ported (`material.rs`) and Bevy's StandardMaterial as a stand-in
//! otherwise, lit by the game's lightmaps.
//!
//! The game's world is Z up; Bevy's is Y up. Everything read is spawned under
//! one root turned -90° about X, so every transform below is the file's own.

use crate::convert;
use crate::creature::anim::ClipKinds;
use crate::render::lamp_flicker::{LampFlicker, LampSlot};
use crate::render::material::{DaoStatic, DaoStaticParams, DefaultTextures, PointLight as ObjectLight, vector};
use crate::render::render_path::{AreaLight, AreaLook, PathMaterials, Vanilla};
use crate::render::state::Sampler;
use crate::vector::{ToCore, ToGlam};
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::math::Rect;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::Lightmap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Index, Layout, LevelLayout, LightmapPart, Mao, Materials, Model, Room, Usage};
use paragon_core::animation::character::{is_stump, takes_morph_skin, tint_slot};
use paragon_core::animation::clip_set::Sampling;
use paragon_core::rendering::light_group::{LightLimits, apply_quality};
use paragon_core::rendering::material_instance::StaticVariant;
use paragon_core::rendering::material_instance::{TextureRequest, add_texture_request};
use paragon_core::rendering::texture_manager::{
    MISSING_TEXTURE, TextureLoad, texture_cache_name, texture_manager_load,
};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::time::Instant;

/// Where the game is installed (PARAGON_GAME, else GOG's): its bin_ship holds the DLLs the
/// tools load, the tree baker's speedtreert.dll.
#[derive(Resource, Clone)]
pub struct GameDir(pub std::path::PathBuf);

/// The game's install, read once: every resource in the game's order.
#[derive(Resource, Clone)]
pub struct Install(pub Arc<Index>);

/// The game's material definitions (materials.erf), which a material object names.
#[derive(Resource, Clone)]
pub struct MaterialDefinitions(pub Arc<Materials>);

/// The level to show, as `env/` names it: "den000d", "cir220d".
#[derive(Resource)]
pub struct LevelName(pub String);

/// The level's lamps and probes, kept for what is placed on it after (an area's objects), which
/// the vanilla path's prop shader lights as it does the level's own props.
#[derive(Resource)]
pub struct LevelLights {
    lamps: Vec<LevelLamp>,
    pub(crate) probes: Vec<LevelProbe>,
    /// The area's figure lights (its rooms' _lc layouts, affect domain 1): what lights a figure.
    pub(crate) fills: Vec<LevelLamp>,
    /// Each room's EnvRoomLightVisList (3164), which CRoom::vfunction4 (0x005D3C73) reads into the room's +0xC0:
    /// the rooms its lights reach besides its own (the room test, 0x0053D210).
    pub(crate) light_vis: HashMap<i32, Vec<i32>>,
    /// Each room's dynamic shadow (EnvRoomDynShadowEnabled, DynamicShadowVectorGame), which a room level's shadows
    /// follow from the controlled creature's room (render/shadow.rs `steer_sun`).
    pub(crate) shadow_rooms: HashMap<i32, paragon_core::rendering::light::DynShadow>,
    /// Whether the figures' sun follows the cell's light subset (EnvAreaSunlightCanBeOccludedChar, 3148), and
    /// the subsets (LvlLightSubsetList, 3800), one that lets the sun in starting with -1 (`set_sun_of`, 0x00462470).
    pub(crate) sun_occluded_char: bool,
    pub(crate) sun_subsets: Vec<Vec<u32>>,
    /// The sun's colour on figures (EnvAreaSunlightColorChar), which their share of it scales; none in a room level.
    /// and its direction (the figures' sun direction, manager +0xF0).
    pub(crate) sun_char: Option<(Vec3, Vec3)>,
    /// Each probe's reflection cube, as the loader made it; the black cube for one with none.
    pub(crate) probe_cubes: Vec<Handle<Image>>,
    /// default_blackcubemap.dds, the cube a light state falls back to with no probe (0x0046B80F-0x0046B8F9).
    pub(crate) black_cube: Handle<Image>,
    /// Each light list's limit by the graphics detail (`ApplyQuality` 0x00462210, from the manager's constructor 0x00464BE0).
    pub(crate) limits: LightLimits,
}

impl LevelLights {
    /// A level lit by figure lamps alone, with no probe, sun or room list: what a test of the figures' light choice
    /// stands its meshes in.
    #[cfg(test)]
    pub(crate) fn of_fills(fills: Vec<LevelLamp>, limits: LightLimits) -> Self {
        Self {
            lamps: Vec::new(),
            probes: Vec::new(),
            fills,
            light_vis: HashMap::default(),
            shadow_rooms: HashMap::default(),
            sun_occluded_char: false,
            sun_subsets: Vec::new(),
            sun_char: None,
            probe_cubes: Vec::new(),
            black_cube: Handle::default(),
            limits,
        }
    }

    /// A lamp of the level by its index.
    pub(crate) fn lamp(&self, i: usize) -> Option<&LevelLamp> {
        self.lamps.get(i)
    }

    /// The lamps a loader takes for figures: the level's, then the fills, from `fills_from`.
    fn lamps_and_fills(&self) -> (Vec<LevelLamp>, usize) {
        let mut all = self.lamps.clone();
        let from = all.len();
        all.extend(self.fills.iter().cloned());
        (all, from)
    }

    /// What lights a figure at a place (the game's space) as it is first drawn: the fills and the probe
    /// ChooseForMoving would give a body of a metre and a half there in its room (figure_light.rs, which
    /// chooses them again each frame as it moves), their indices from `fills_from` in the loader's lamps;
    /// the ambient.
    fn for_figure(&self, at: Vec3, ambient: Vec3, fills_from: usize) -> ObjectLighting {
        let room = crate::movement::ground::current().and_then(|g| g.room_at(at.to_array()));
        let mut lamps: Vec<usize> = crate::render::figure_light::best_fills(self, at, 1.5, room)
            .into_iter()
            .map(|i| fills_from + i)
            .collect();
        lamps.sort_unstable();
        ObjectLighting {
            lamps,
            ambient,
            probe: crate::render::figure_light::best_probe(self, at, room),
            owner_prop: false,
        }
    }

    /// What lights an object of that centre and radius (the game's space): the lamps that reach
    /// it and the probe, as ChooseForLevel gives a level's prop them in the object's room, and the
    /// ambient. A game object's room is `CCObject::UpdateRoom` (0x00695D70): `RoomAt` of its place raised by its height
    /// (`GetHeight`, vtable 0x1B0: a placeable's +0x6C8, a creature's appearance height); the callers give a metre above the place.
    /// INFERRED: the object's room (its slot +0x6C) is the room under its middle, as a
    /// figure's is cast.
    fn for_object(&self, centre: Vec3, radius: f32, ambient: Vec3) -> ObjectLighting {
        let room = crate::movement::ground::current().and_then(|g| g.room_at(centre.to_array()));
        let (lamps, probe) = level_choice(
            &self.lamps,
            &self.probes,
            &self.light_vis,
            LevelBody {
                centre,
                radius,
                room,
                kind: paragon_core::rendering::light_choice::RENDERABLE_MESH,
                owner_prop: false,
            },
            self.limits,
        );
        ObjectLighting {
            lamps,
            ambient,
            probe,
            owner_prop: false,
        }
    }
}

/// The area being shown, when the name given was an area's: what it places is spawned on its level.
#[derive(Resource)]
pub struct AreaToShow(pub Option<crate::world::area::Area>);

/// The warm-up thread of the start (main.rs), which the first area waits for.
#[derive(Resource)]
pub struct WarmUp(pub std::sync::Mutex<Option<std::thread::JoinHandle<()>>>);

/// The level's root: everything read is under it, turned from the game's Z up to Bevy's Y up.
#[derive(Component)]
pub struct LevelRoot;

/// The creature walked from clicks (spawn_character's), apart from the area's creatures, who
/// walk as their commands say.
#[derive(Component)]
pub struct Player;

/// A creature walking the level: its movement controller's state (core's
/// [`MovementController`](paragon_core::ai::movement::movement_controller::MovementController): its path and where it is along
/// it, its speeds, its orientation vector, its state, the transition clip it holds) and the handles of its clips in its
/// animation graph: its walk cycle, its pause (animation 1 from its trees, looped while it stands), its run cycle (#34:
/// anim_base row 70, runf), its run's lean clips left and right (anim_base rows 66 runleanl and 65 runleanr, where its trees
/// have both) and the combat movement tree's strafe leaves.
#[derive(Component, Default)]
pub struct Walker {
    pub controller: paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>,
    pub walk: Option<AnimationNodeIndex>,
    pub pause: Option<AnimationNodeIndex>,
    pub run: Option<AnimationNodeIndex>,
    pub run_lean: Option<(AnimationNodeIndex, AnimationNodeIndex)>,
    pub strafe: Option<StrafeClips>,
}

impl std::ops::Deref for Walker {
    type Target = paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>;

    fn deref(&self) -> &Self::Target {
        &self.controller
    }
}

impl std::ops::DerefMut for Walker {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controller
    }
}

/// The six leaves of the combat movement tree (`walkf`, `walkfl`, `walkfr`, `walkb`, `walkbl`, `walkbr`), apr_base's
/// `Game_CbtStrFSpeed` (the speed with a move target, `GetSpeed` 0x00A63120) and `Anim_CbtStrFSpeed` (the speed the leaves were
/// authored at, `UpdatePlayRate` 0x00A6B5D0: the rate is the speed over it).
#[derive(Clone, Copy, Debug)]
pub struct StrafeClips {
    pub nodes: [AnimationNodeIndex; 6],
    pub speed: f32,
    pub clip_speed: f32,
}

impl Walker {
    /// A figure drawn again (`redraw_hero`): the new figure's cycles and their speeds, the walk under way kept (its path, its
    /// facing, its speed now); a transition clip of the old graph's is dropped.
    fn refigure(&mut self, figure: Walker) {
        self.walk = figure.walk;
        self.pause = figure.pause;
        self.walk_speed = figure.walk_speed;
        self.clip_speed = figure.clip_speed;
        self.run = figure.run;
        self.run_speed = figure.run_speed;
        self.run_clip_speed = figure.run_clip_speed;
        self.run_lean = figure.run_lean;
        self.strafe = figure.strafe;
        self.lean.reset();
        // A clip of the old graph's is dropped (its root motion runs out on its own).
        self.held = None;
    }
}

/// The script-world object of the area shown (the save tree builds an area afresh on each entry, so there is no
/// other registry): what draw_made draws the objects the scripts made in it by.
#[derive(Resource, Default)]
pub struct ShownArea(pub Option<u32>);

/// Where the creature walked starts, in the game's x and y: an area transition's waypoint, else
/// PARAGON_START, else the grid's middle.
#[derive(Resource, Default)]
pub struct StartAt(pub Option<Vec2>, pub Option<Quat>);

/// Whether the module's own load events (MODULE_LOAD, MODULE_START) have been sent: once, with
/// the first area; an area entered later sends only its own.
#[derive(Resource, Default)]
pub struct ModuleLoaded {
    pub sent: bool,
    /// A saved game is being loaded (savegame.rs): the module sends MODULE_LOAD alone, and the area's load events
    /// are the save's.
    pub from_save: bool,
    /// The start menu is up and no module is loaded yet (the engine's pregame mode): the events wait for New Game's
    /// `LoadModule` (gui.rs), which sends them with [`send_module_events`].
    pub held: bool,
}

/// The module's load, as `CCModule::Load` (0x00605430) raises it: MODULE_LOAD (20) and, for a new game, MODULE_START (19),
/// queued to the module ([`paragon_core::world::area::send_module_events`]), then MODULE_GETCHARSTAGE (63) run at once on the
/// module's script, as `RunEventScripts` (0x005FEB00) does it; a stage area it left empty takes the defaults
/// ([`paragon_core::world::area::default_char_stage_names`]).
pub fn send_module_events(
    world: &mut paragon_core::world::World,
    from_save: bool,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
) {
    let stage = paragon_core::world::area::send_module_events(world, from_save);
    let module = world.module();
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        f.run_event_script(module, stage); // CALL 0x005FEB00 at 0x0060576E
    });
    paragon_core::world::area::default_char_stage_names(world); // 0x006057DF
}

/// The box of every placed model's origin, in Bevy's space, for the camera.
#[derive(Resource, Default)]
pub struct LevelBounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// A material object as read: its definition, semantic, the pixel shader the game draws it with
/// (its definition's pass for that semantic, at shader model 3), and its textures and parameters
/// by their names in lower case, each parameter the object's own or else the pass's default.
#[derive(Clone)]
struct MaterialObject {
    definition: String,
    /// The definition's name as the object writes it ("Water.mat") and the semantic it names ("" for the default),
    /// for the draw-order program's group (`Loader::order`).
    material: String,
    semantic: String,
    /// The vertex shader of the same pass, in lower case ("char2.vsh").
    vertex_shader: String,
    pixel_shader: String,
    /// Its pass's render state's file, in lower case ("eyelashpnch.sta").
    state: String,
    /// Whether its definition's second pass is DistortionGeom.vsh with DistortionGeom.psh (DistortionMaskDiffuse.mat's
    /// Prop and Static semantics: "Pass 1", DistortionMask.sta), drawn over the first (see [`Loader::distortion_over`]).
    distortion_pass: bool,
    /// Its semantic's categories, its RenderClass parsed (`MaterialSemantic::SetCategories` 0x004F6D60). 0 with no pass:
    /// the exe's semantic keeps its categories where no technique of it loads; the shim gives the class only with a
    /// pass, so an object whose semantic has no loading technique flags nothing here (not checked against the install).
    categories: u64,
    /// Whether its definition has a "PSSM" semantic, in any case (`MaterialObjectRef::FindSemantic` 0x004F27B0,
    /// `Material::FindSemanticByName` 0x00503140).
    pssm: bool,
    /// Its pass's render state (`render::state::draw`): the pipeline settings and the alpha test.
    draw: crate::render::state::Draw,
    /// For a hair card (HairAlpha.mat's Default semantic, whose first pass is Hair0_Pass1.psh), the states of its passes 2
    /// to 4 (HairAlphaPass2.sta, HairAlphaPass3.sta, HairAlphaPass4.sta): the card is drawn once under each.
    later_passes: Vec<crate::render::state::Draw>,
    /// Whether the engine draws it: its definition has a semantic and a valid technique for it
    /// (`SelectTechnique`, DAOLib #298). One with none draws nothing.
    drawn: bool,
    /// Its RequiresID textures, in the file's order (`AddTextureRequest` 0x00500DF0): the texture requests the engine
    /// fills by a variant (0x004F6310), as a room model's own lightmap is (core's `choose_lightmap`).
    texture_requests: Vec<TextureRequest>,
    textures: HashMap<String, String>,
    parameters: HashMap<String, String>,
    /// The sampler its pass gives each texture its pixel shader samples, by the parameter's name in lower case (the shim's
    /// `TextureSampler`: the unit `MaterialPass::ResolveParameters` 0x00505150 binds it to, set by the pass's state).
    samplers: HashMap<String, Sampler>,
}

impl MaterialObject {
    fn texture(&self, slot: &str) -> Option<&str> {
        self.textures.get(slot).map(String::as_str)
    }

    /// The sampler its pass draws the texture of a parameter (`slot`, in lower case) with: DefaultState.sta's stage
    /// sampler for a texture its pixel shader does not sample, which Paragon's port of the family may still bind.
    fn sampler(&self, slot: &str) -> Sampler {
        self.samplers.get(slot).copied().unwrap_or(Sampler::LINEAR_WRAP)
    }

    /// The object as an instance holding parameters of its own gives them to its pass: the instance's vectors and
    /// floats before the object's (`apply_pass_parameters`, a request taken by its kind and name), the textures being
    /// read from `own` where they are bound. Which of its numbers go over the object's is core's `own_values`.
    fn with_own(&self, own: &MorphNodeParameters) -> Self {
        use paragon_core::rendering::material_instance::ParameterKind;
        let mut object = self.clone();
        for ((kind, name), value) in own {
            let theirs: Vec<f32> = self
                .parameters
                .get(name)
                .map(|v| v.split_whitespace().filter_map(|n| n.parse().ok()).collect())
                .unwrap_or_default();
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
    fn default_texture<'a>(&self, slot: &str, defaults: &'a DefaultTextures) -> Option<&'a Handle<Image>> {
        self.parameters.get(slot).and_then(|name| defaults.named(name))
    }

    /// Whether the character shader writes the diffuse's alpha times the opacity: a Ch1Alph or Ch2Alph pixel shader, or
    /// Cloth1.psh under DAMshNorm2S.sta (Cloth.mat's Blend semantic; its Default's DAMshOpqe2S.sta is opaque). Whether it
    /// is blended is the state's (`draw`).
    fn writes_decal_alpha(&self) -> bool {
        paragon_core::rendering::material_instance::writes_decal_alpha(&self.pixel_shader)
            || (self.pixel_shader == "cloth1.psh" && self.state.starts_with("damshnorm"))
    }

    /// Whether a mesh node drawn with it flags its object a prop (core's `create_material_instance`, 0x0055A050): its
    /// render class has "prop", as prop.mat's semantics, Default, Punch and Blend, alone of the install's 475 materials
    /// have (read from materials.erf, 2026-10-24). DistortionMaskDiffuse.mat draws Prop1's shaders under the class
    /// Distortion_Diffuse, so it is not.
    fn is_prop_class(&self) -> bool {
        use paragon_core::rendering::material_instance::{OBJECT_PROP, create_material_instance};
        create_material_instance(self.categories, self.pssm, 0).object & OBJECT_PROP != 0
    }

    /// The ported static shader drawing it, if its pixel shader is one: Static1.psh and its
    /// alpha, punch-through and black variants, so far.
    fn static_variant(&self) -> Option<StaticVariant> {
        self.static_shader().map(|s| s.variant)
    }

    fn static_shader(&self) -> Option<paragon_core::rendering::material_instance::StaticShader> {
        paragon_core::rendering::material_instance::StaticShader::of(&self.pixel_shader)
    }

    /// Whether its pass's state tests alpha or blends (a punch-through state, "...Pnch.sta", tests alpha: the lashes'
    /// strip, drawn opaque, was a dark band about the eyes).
    fn is_cut_out(&self) -> bool {
        self.draw.alpha_test.is_some() || self.draw.blend.is_some()
    }
}

/// Which nodes of a placed room model, one bool a node in list order, are told its `EnvModelInstanceID` as their
/// texture variant. `ApplyLightmapsOrTextureVariant` (0x00573380) gives the id to the model's new object only when the
/// model has no atlas records and the id is not empty (0x005733A6); the object, whose variant is empty until then, tells
/// its mesh nodes (`Object::SetTextureVariant` 0x005459E0, `set_texture_variant`).
fn variant_told(placed: &daolib_sys::Placed, nodes: &[daolib_sys::Node]) -> Vec<bool> {
    let mut told = vec![false; nodes.len()];
    if placed.parts.is_empty() && !placed.instance_id.is_empty() {
        let mesh_nodes: Vec<bool> = nodes.iter().map(|n| n.mesh.is_some()).collect();
        // The new object's variant, empty (`Object::Object` 0x0054F990, 0x0054FB9B).
        let mut variant = String::new();
        for at in
            paragon_core::rendering::scene_object::set_texture_variant(&mut variant, &placed.instance_id, &mesh_nodes)
        {
            told[at] = true;
        }
    }
    told
}

/// What makes one vanilla static material differ from another of the same material object.
#[derive(PartialEq, Eq, Hash)]
struct StaticKey {
    object: String,
    atlas: String,
    ambient: [u32; 3],
    /// The room probe's reflection cube's file, lowercase; empty for none.
    cube: String,
}

/// A lamp of the level, from a room's layout, in the level's space (the game's, Z up); the room whose layout
/// placed it, where the layout's room list names that room.
#[derive(Clone)]
pub(crate) struct LevelLamp {
    pub(crate) name: String,
    pub(crate) at: Vec3,
    pub(crate) colour: Vec3,
    pub(crate) radius: f32,
    /// The blueprint's Version (+0x197), the second key of the choosing sort.
    pub(crate) version: u8,
    pub(crate) room: Option<i32>,
    /// The blueprint's IntensityVariation, period and period delta (bp+0x148, +0x14C, +0x150): it flickers only when the
    /// variation is above 0 (render/lamp_flicker.rs).
    pub(crate) variation: f32,
    pub(crate) period: f32,
    pub(crate) period_delta: f32,
}

impl LevelLamp {
    /// A layout's lamp placed at `at` (the level's space) by the room `room`: the blueprint's colour, radius
    /// (bp+0x140), Version (bp+0x15D) and flicker values (bp+0x148, +0x14C, +0x150), as
    /// `ObjectNodePointLightBlueprint::Instantiate` (0x0055FAC0) copies them to its node (0x0055FB0C-0x0055FB47).
    pub(crate) fn of(lamp: &daolib_sys::Lamp, at: Vec3, room: Option<i32>) -> Self {
        Self {
            name: lamp.name.clone(),
            at,
            colour: Vec3::from_array(lamp.colour),
            radius: lamp.radius,
            version: lamp.version,
            room,
            variation: lamp.variation,
            period: lamp.period,
            period_delta: lamp.period_delta,
        }
    }
}

/// A light probe of the level, from a room's layout, in the level's space, and the room whose layout placed it.
#[derive(Clone)]
pub(crate) struct LevelProbe {
    pub(crate) at: Vec3,
    pub(crate) irradiance: [f32; 48],
    /// Its reflection cube's file.
    cube: String,
    pub(crate) room: Option<i32>,
}

/// The light the engine gives one object: up to three lamps of the level's, its room's ambient, and
/// for a prop the nearest probe's irradiance.
struct ObjectLighting {
    lamps: Vec<usize>,
    ambient: Vec3,
    probe: Option<usize>,
    /// The owner object's flag 0x10000 (ChooseLightsOf 0x004654E0 hands ChooseForLevel the ambient group only for an
    /// owner that has it, 0x00465533): set on an Object by each of its mesh nodes whose material's render class has
    /// "prop" (0x0055A050, class bit 0x10000000 -> flag 0x10000 through slot 0x9C of the Object), which only prop.mat's
    /// semantics have. A static shader's `ambient` is the area's only where this is set, for every mesh of the model:
    /// [`Loader::owner_prop`], set by the model's spawn.
    owner_prop: bool,
}

/// What a level's spawn reads more than once: each model, mesh chunk, material and texture once.
#[derive(Default)]
struct Cache {
    models: HashMap<String, Option<Arc<Model>>>,
    meshes: HashMap<String, Option<Arc<daolib_sys::Mesh>>>,
    /// The probes' reflection cubes by file, as cube images.
    cubes: HashMap<String, Option<Handle<Image>>>,
    /// A chunk's mesh and its box in its node's space.
    chunks: HashMap<(String, String), Option<(Handle<Mesh>, Vec3, Vec3)>>,
    objects: HashMap<String, Option<Arc<MaterialObject>>>,
    standard: HashMap<String, Handle<StandardMaterial>>,
    /// By material object, lightmap atlas, ambient and probe cube: the material of every part drawn so; its lightmap place,
    /// lamps and probe's irradiance are the part's own row (`StaticInstance`).
    statics: HashMap<StaticKey, Handle<DaoStatic>>,
    terrains: HashMap<String, Handle<crate::render::material::DaoTerrain>>,
    skies: HashMap<String, Handle<crate::render::material::DaoSky>>,
    clouds: HashMap<String, Handle<crate::render::material::DaoClouds>>,
    vistas: HashMap<String, Handle<crate::render::material::DaoVista>>,
    distortions: HashMap<String, Handle<crate::render::material::DaoDistortion>>,
    waters: HashMap<String, Handle<crate::render::material::DaoWater>>,
    flows: HashMap<String, Handle<crate::render::material::DaoFlowingWater>>,
    lavas: HashMap<String, Handle<crate::render::material::DaoLava>>,
    /// A skinned chunk's mesh with its weights as Char2.vsh takes them (`Loader::two_bone`), by the mesh it is made from.
    two_bone: HashMap<AssetId<Mesh>, Handle<Mesh>>,
    /// A mesh with its second UV set made the model-space x and y of its vertices (`Loader::gore_coordinates`), by the mesh it is made from.
    gore_coordinates: HashMap<AssetId<Mesh>, Handle<Mesh>>,
    /// Chunks drawn without a skin, their joints taken off (`Loader::unskinned`).
    unskinned: HashMap<AssetId<Mesh>, Handle<Mesh>>,
    images: HashMap<(String, bool, Sampler), Option<Handle<Image>>>,
    definitions: HashMap<String, usize>,
    /// How many material objects of the level each of the game's pixel shaders draws.
    pixel_shaders: HashMap<String, usize>,
    missing: Vec<String>,
    /// A face's, hair's or eye's bake (its picture as stored) by what it is baked from and its look: the figures of an area
    /// that share a head and its colours share their bakes (issue #93).
    bakes: HashMap<String, Handle<Image>>,
    /// The creatures' files made ready on the pool ahead of their drawing ([`Loader::prepare_creatures`]).
    prepared: Prepared,
}

/// A model, mesh file or chunk's mesh as read on the main thread or made ready on the pool, its error as text.
type Made<T> = Result<T, String>;

/// What the creatures about to be drawn read and build from the install that is theirs alone and needs no world (issue
/// #93): their templates assembled, their models and mesh files parsed and their chunks made Bevy meshes, on the pool,
/// so that the main thread only spawns. Each is taken where the drawing would have read or built it, under the same
/// caches, so the drawing, its assets' order and what it logs are as they were.
#[derive(Default)]
struct Prepared {
    /// Each creature asked for: its template or model, its looks, and the pool's work on it.
    asked: Vec<(
        String,
        Option<daolib_sys::Look>,
        crate::world::pool::Waiting<PreparedCreature>,
    )>,
    /// By the keys of [`Cache::models`] and [`Cache::meshes`], and of [`Cache::chunks`] with whether it takes colours.
    models: HashMap<String, Made<Arc<Model>>>,
    meshes: HashMap<String, Made<Arc<daolib_sys::Mesh>>>,
    chunks: HashMap<(String, String, bool), Option<(Mesh, Vec3, Vec3)>>,
}

/// One creature's part of [`Prepared`].
struct PreparedCreature {
    /// What `spawn_creature` assembles it from: none for a model drawn alone.
    parts: Option<Result<crate::creature::character::CharacterParts, String>>,
    models: Vec<(String, Made<Arc<Model>>)>,
    meshes: Vec<(String, Made<Arc<daolib_sys::Mesh>>)>,
    chunks: Vec<((String, String, bool), Option<(Mesh, Vec3, Vec3)>)>,
}

/// A model file (`<key>.mmh`) read and parsed.
fn read_model(install: &Index, key: &str) -> Made<Arc<Model>> {
    install
        .read(&format!("{key}.mmh"))
        .and_then(|bytes| Model::parse(&bytes))
        .map(Arc::new)
        .map_err(|e| e.to_string())
}

/// A mesh file (its key ends in `.msh`) read and parsed.
fn read_mesh(install: &Index, key: &str) -> Made<Arc<daolib_sys::Mesh>> {
    install
        .read(key)
        .and_then(|bytes| daolib_sys::Mesh::parse(&bytes))
        .map(Arc::new)
        .map_err(|e| e.to_string())
}

/// A mesh file's chunk by its name, as a Bevy mesh with its box.
fn build_named_chunk(file: &daolib_sys::Mesh, chunk: &str, colours: bool) -> Option<(Mesh, Vec3, Vec3)> {
    let at = (0..file.chunk_count()).find(|&c| file.chunk_name(c).eq_ignore_ascii_case(chunk))?;
    build_chunk(file, at, colours)
}

/// What `spawn_creature` reads and builds for a creature (`file` its template or model, `look` its looks): its parts as
/// it assembles them, and the models it spawns (each part, its levels of detail and its weapons) with their mesh files and
/// chunks. The levels of detail are made whether or not the drawing takes them (`lod_drawable` asks the materials).
fn prepare_creature(install: &Index, file: &str, look: Option<&daolib_sys::Look>) -> PreparedCreature {
    let _phase = daolib_sys::profile::phase("prepare creature");
    let parts = match look {
        Some(look) => Some(crate::creature::character::assemble_look(install, look)),
        None => crate::creature::character::has_template(install, file)
            .then(|| crate::creature::character::assemble(install, file)),
    };
    let mut names: Vec<String> = match &parts {
        Some(Ok(p)) => p
            .skeleton
            .iter()
            .chain(&p.pieces)
            .chain(p.head.iter().flat_map(|h| h.parts.iter().filter(|n| !n.is_empty())))
            .chain(p.weapons.iter().map(|w| &w.model))
            .cloned()
            .collect(),
        _ => vec![file.to_owned()],
    };
    let no_undrawn = paragon_core::rendering::model_node::LodUndrawn::default();
    let undrawn = match &parts {
        Some(Ok(p)) => &p.lod_undrawn,
        _ => &no_undrawn,
    };
    for at0 in names.clone() {
        for lod in [2, 3] {
            names.extend(crate::creature::character::lod_file(install, undrawn, &at0, lod));
        }
    }
    let mut made = PreparedCreature {
        parts,
        models: Vec::new(),
        meshes: Vec::new(),
        chunks: Vec::new(),
    };
    let mut meshes: HashMap<String, Made<Arc<daolib_sys::Mesh>>> = HashMap::default();
    let mut chunks = std::collections::HashSet::new();
    for name in names {
        let key = name.to_ascii_lowercase();
        if made.models.iter().any(|(k, _)| *k == key) {
            continue;
        }
        let model = read_model(install, &key);
        if let Ok(model) = &model {
            let file_name = model.mesh_file();
            let mut mesh_key = file_name.to_ascii_lowercase();
            if !mesh_key.ends_with(".msh") {
                mesh_key.push_str(".msh");
            }
            let mesh = meshes
                .entry(mesh_key.clone())
                .or_insert_with(|| read_mesh(install, &mesh_key));
            if let Ok(mesh) = mesh {
                for node in model.nodes() {
                    let Some(m) = &node.mesh else { continue };
                    let chunk_key = (file_name.to_ascii_lowercase(), m.chunk.to_ascii_lowercase(), false);
                    if chunks.insert(chunk_key.clone()) {
                        made.chunks.push((chunk_key, build_named_chunk(mesh, &m.chunk, false)));
                    }
                }
            }
        }
        made.models.push((key, model));
    }
    made.meshes = meshes.into_iter().collect();
    made
}

/// PARAGON_PROFILE: each bake reused, as often as it was (issue #93). The load's picture hash counts a reused picture as
/// many times as it is asked for, so that it stays the hash of the pictures the figures are drawn with, as before the
/// bakes were shared.
pub static REUSED_BAKES: std::sync::Mutex<Vec<AssetId<Image>>> = std::sync::Mutex::new(Vec::new());

/// What a figure's face or hair is baked from: the files of its textures.
#[derive(Clone, Debug)]
enum Bake {
    Hair(String),
    Face {
        diffuse: String,
        mask: String,
        age: Option<String>,
        stubble: Option<String>,
        emotions: [Option<String>; 2],
        tattoo: Option<String>,
    },
}

/// A figure's tinted bake (convert.rs), in sRGB.
fn baked(install: &Index, kind: Bake, look: &convert::FaceLook) -> Result<Image, String> {
    let _phase = daolib_sys::profile::phase("tinted bake (pool)");
    let read = |file: &str| install.read(file).map_err(|e| e.to_string());
    match kind {
        Bake::Hair(packed) => convert::tinted_hair(&read(&packed)?, &look.tint),
        Bake::Face {
            diffuse,
            mask,
            age,
            stubble,
            emotions,
            tattoo,
        } => {
            let optional = |f: Option<String>| f.and_then(|f| read(&f).ok());
            let (age, stubble, tattoo) = (optional(age), optional(stubble), optional(tattoo));
            let emotions = emotions.map(optional);
            let (diffuse, mask) = (read(&diffuse)?, read(&mask)?);
            convert::tinted_face(
                &convert::FaceTextures {
                    diffuse: &diffuse,
                    mask: &mask,
                    age: age.as_deref(),
                    stubble: stubble.as_deref(),
                    emotions: [emotions[0].as_deref(), emotions[1].as_deref()],
                    tattoo: tattoo.as_deref(),
                },
                look,
            )
        }
    }
    .map_err(|e| e.to_string())
}

/// Pictures being made on the task pool: their handles, reserved in `Assets<Image>`, and the work, which gives a picture
/// for each (issue #93).
struct Pending {
    handles: Vec<Handle<Image>>,
    task: Work,
}

/// What makes a load's pictures (from the install).
type PictureWork = Box<dyn FnOnce() -> Result<Vec<Image>, String> + Send>;

/// A picture's work, on the pool or (PARAGON_LOAD_SYNC, for comparing) done at once.
enum Work {
    Pool(crate::world::pool::Waiting<Result<Vec<Image>, String>>),
    Done(Result<Vec<Image>, String>),
}

impl Work {
    /// The work begun: on the pool, or at once with PARAGON_LOAD_SYNC.
    fn start(work: PictureWork) -> Work {
        if std::env::var_os("PARAGON_LOAD_SYNC").is_some() {
            Work::Done(work())
        } else {
            Work::Pool(crate::world::pool::spawn(move || daolib_sys::profile::on_pool(work)))
        }
    }

    /// What it made.
    fn made(self) -> Result<Vec<Image>, String> {
        match self {
            Work::Pool(task) => task.wait().unwrap_or_else(|| Err("its work failed".into())),
            Work::Done(made) => made,
        }
    }
}

/// Puts what a picture's work made into the assets under its handles; a failed one leaves a black pixel and a warning.
/// PARAGON_PROFILE: a picture's size, format and bytes as one number, for the picture hashes.
pub fn picture_hash(image: &Image) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (
        image.texture_descriptor.size,
        image.texture_descriptor.format,
        image.texture_descriptor.mip_level_count,
    )
        .hash(&mut hasher);
    image.data.hash(&mut hasher);
    hasher.finish()
}

/// PARAGON_PROFILE: the pictures the loads' work has made so far (issue #93), counted as each is put into the assets:
/// how many, and the sum of their hashes. Unlike the first frame's hash of the assets, it does not depend on which of
/// the first frame's systems ran before the report.
static PICTURES_MADE: std::sync::Mutex<(usize, u64)> = std::sync::Mutex::new((0, 0));

/// PARAGON_PROFILE: logs [`PICTURES_MADE`].
pub fn report_pictures(when: &str) {
    if daolib_sys::profile::enabled() {
        let (count, sum) = *PICTURES_MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        info!("pictures made by the loads {when}: {count}, hash {sum:016x}");
    }
}

fn put_pictures(images: &mut Assets<Image>, ids: &[AssetId<Image>], made: Result<Vec<Image>, String>) {
    match made {
        Ok(made) if made.len() == ids.len() => {
            for (&id, image) in ids.iter().zip(made) {
                if daolib_sys::profile::enabled() {
                    let mut made = PICTURES_MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    made.0 += 1;
                    made.1 = made.1.wrapping_add(picture_hash(&image));
                }
                let _ = images.insert(id, image);
            }
        }
        other => {
            warn!("a picture was not made: {}", other.err().unwrap_or_default());
            for &id in ids {
                let black = Image::new_fill(
                    bevy::render::render_resource::Extent3d::default(),
                    bevy::render::render_resource::TextureDimension::D2,
                    &[0, 0, 0, 255],
                    bevy::render::render_resource::TextureFormat::Rgba8Unorm,
                    RenderAssetUsages::RENDER_WORLD,
                );
                let _ = images.insert(id, black);
            }
        }
    }
}

struct Loader<'a> {
    install: &'a Index,
    /// The same install, for the pool's work.
    shared: Arc<Index>,
    definitions: &'a Materials,
    meshes: &'a mut Assets<Mesh>,
    standard: &'a mut Assets<StandardMaterial>,
    statics: &'a mut Assets<DaoStatic>,
    terrains: &'a mut Assets<crate::render::material::DaoTerrain>,
    skies: &'a mut Assets<crate::render::material::DaoSky>,
    clouds: &'a mut Assets<crate::render::material::DaoClouds>,
    vistas: &'a mut Assets<crate::render::material::DaoVista>,
    distortions: &'a mut Assets<crate::render::material::DaoDistortion>,
    waters: &'a mut Assets<crate::render::material::DaoWater>,
    flows: &'a mut Assets<crate::render::material::DaoFlowingWater>,
    lavas: &'a mut Assets<crate::render::material::DaoLava>,
    characters: &'a mut Assets<crate::render::material::DaoCharacter>,
    images: &'a mut Assets<Image>,
    defaults: &'a DefaultTextures,
    /// The level's lamps, every room's, for the objects the engine gives them to.
    lamps: Vec<LevelLamp>,
    /// The level's light probes, every room's; those never baked (all zero) left out.
    probes: Vec<LevelProbe>,
    /// The level's sun and fog, from its layout.
    look: AreaLook,
    cache: Cache,
    pending: Vec<Pending>,
}

/// What the pool's work has made is put into the assets when the loader that asked for it is dropped, so that a load
/// that returns has all its pictures, as when they were read where they were asked for.
impl Drop for Loader<'_> {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Loader<'_> {
    /// `count` pictures made by `work` on the task pool, under handles reserved now and filled by [`Self::finish`].
    fn later(
        &mut self,
        count: usize,
        work: impl FnOnce(&Index) -> Result<Vec<Image>, String> + Send + 'static,
    ) -> Vec<Handle<Image>> {
        let handles: Vec<Handle<Image>> = (0..count).map(|_| self.images.reserve_handle()).collect();
        let install = self.shared.clone();
        let work: PictureWork = Box::new(move || work(&install));
        self.pending.push(Pending {
            handles: handles.clone(),
            task: Work::start(work),
        });
        handles
    }

    /// Waits for the pool's work and puts its pictures in the assets; a failed one leaves a black pixel and a warning.
    fn finish(&mut self) {
        let _phase = daolib_sys::profile::phase("waiting for the pool's pictures");
        for Pending { handles, task } in std::mem::take(&mut self.pending) {
            let ids: Vec<AssetId<Image>> = handles.iter().map(Handle::id).collect();
            put_pictures(self.images, &ids, task.made());
        }
    }

    /// The creatures about to be drawn (each its template or model and its looks, as `spawn_creature` is given them) made
    /// ready on the pool, one piece of work a creature not asked for already.
    fn prepare_creatures(&mut self, creatures: impl IntoIterator<Item = (String, Option<daolib_sys::Look>)>) {
        for (file, look) in creatures {
            if self
                .cache
                .prepared
                .asked
                .iter()
                .any(|(f, l, _)| *f == file && *l == look)
            {
                continue;
            }
            let (install, f, l) = (self.shared.clone(), file.clone(), look.clone());
            let waiting = crate::world::pool::spawn(move || {
                daolib_sys::profile::on_pool(|| prepare_creature(&install, &f, l.as_ref()))
            });
            self.cache.prepared.asked.push((file, look, waiting));
        }
    }

    /// A creature's parts as [`Self::prepare_creatures`] made them, waited for, its files put where the drawing takes
    /// them; none where it was not asked for (or its work failed): the drawing assembles it itself.
    fn prepared_parts(
        &mut self,
        file: &str,
        look: Option<&daolib_sys::Look>,
    ) -> Option<Option<Result<crate::creature::character::CharacterParts, String>>> {
        let prepared = &mut self.cache.prepared;
        let at = prepared
            .asked
            .iter()
            .position(|(f, l, _)| f == file && l.as_ref() == look)?;
        let made = {
            let _phase = daolib_sys::profile::phase("waiting for the prepared creature");
            prepared.asked.remove(at).2.wait()?
        };
        for (key, model) in made.models {
            prepared.models.entry(key).or_insert(model);
        }
        for (key, mesh) in made.meshes {
            prepared.meshes.entry(key).or_insert(mesh);
        }
        for (key, chunk) in made.chunks {
            prepared.chunks.entry(key).or_insert(chunk);
        }
        Some(made.parts)
    }

    fn model(&mut self, name: &str) -> Option<Arc<Model>> {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.cache.models.get(&key) {
            return found.clone();
        }
        let made = match self.cache.prepared.models.remove(&key) {
            Some(made) => made,
            None => read_model(self.install, &key),
        };
        let model = made
            .map_err(|e| self.cache.missing.push(format!("{key}.mmh: {e}")))
            .ok();
        self.cache.models.insert(key, model.clone());
        model
    }

    fn mesh_file(&mut self, name: &str) -> Option<Arc<daolib_sys::Mesh>> {
        let mut key = name.to_ascii_lowercase();
        if !key.ends_with(".msh") {
            key.push_str(".msh");
        }
        if let Some(found) = self.cache.meshes.get(&key) {
            return found.clone();
        }
        let made = match self.cache.prepared.meshes.remove(&key) {
            Some(made) => made,
            None => read_mesh(self.install, &key),
        };
        let mesh = made.map_err(|e| self.cache.missing.push(format!("{key}: {e}"))).ok();
        self.cache.meshes.insert(key, mesh.clone());
        mesh
    }

    /// One chunk of a mesh file as a Bevy mesh (positions, normals, tangents, both texture
    /// coordinates), with its box.
    fn chunk(&mut self, mesh_file: &str, chunk: &str, colours: bool) -> Option<(Handle<Mesh>, Vec3, Vec3)> {
        let key = (mesh_file.to_ascii_lowercase(), chunk.to_ascii_lowercase());
        if let Some(found) = self.cache.chunks.get(&key) {
            return found.clone();
        }
        let built = self.mesh_file(mesh_file).and_then(|file| {
            let made = match self
                .cache
                .prepared
                .chunks
                .remove(&(key.0.clone(), key.1.clone(), colours))
            {
                Some(made) => made,
                None => build_named_chunk(&file, chunk, colours),
            };
            made.map(|(mesh, low, high)| {
                let _phase = daolib_sys::profile::phase("meshes.add");
                (self.meshes.add(mesh), low, high)
            })
        });
        if built.is_none() {
            self.cache.missing.push(format!("{mesh_file}: chunk {chunk}"));
        }
        self.cache.chunks.insert(key, built.clone());
        built
    }

    /// A texture a material object names, decoded as sRGB for Bevy's own materials, or as stored for the game's
    /// shaders, which work in gamma space. One the install has no copy of is the game's `default_missing.dds`, as
    /// TextureManager::Load (GOG 0x00845D80, ID 22934) answers a name it does not find (0x008461AE-0x008461FB: it
    /// loads again under "default_missing", the global 0x00C39DA0; DAOLib dev/GUI.md); a material object instance
    /// takes its textures through it (the call at 0x004F5D30). dirtrocks.mao names ter_dirtrock_*.dds, which no
    /// source of the install has: the game draws them so, a flat grey. Read with DefaultState.sta's sampler, for a picture
    /// no pass of the game's samples ([`Self::object_image`] takes a pass's).
    fn image(&mut self, name: &str, srgb: bool) -> Option<Handle<Image>> {
        self.image_sampled(name, srgb, Sampler::LINEAR_WRAP)
    }

    /// The texture `name` a material object binds to its parameter `slot`, as stored, with the sampler its pass gives that
    /// parameter ([`MaterialObject::sampler`]).
    fn object_image(&mut self, object: &MaterialObject, slot: &str, name: &str) -> Option<Handle<Image>> {
        self.image_sampled(name, false, object.sampler(slot))
    }

    /// [`Self::image`] with a sampler: the Image holds the sampler in Bevy, so it is part of the cache's key.
    fn image_sampled(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        self.find_image(name, srgb, sampler)
    }

    /// TextureManager::Load 0x00845D80: core's `texture_manager_load` over the install, kept under core's
    /// `texture_cache_name` (with the decoding and sampler Bevy's Image holds). A name with no resource is the missing
    /// texture's own load (0x008461D4), kept under this name too (0x00846246). A blank texture (an empty name) is none
    /// here: no picture to bind.
    ///
    /// Not here, as Paragon's Loader is the one owner of its cache and reads every texture on its task pool: the
    /// loading mode (`flags`, 0x00845DC0; `allowAsync` and the queue's tests, 0x0084635F), which gives the same
    /// texture either way; the lock on the cache (0x00845E77) and the two threads' loading names (0x00845EBD); and the
    /// blank texture's own fields (0x00846032).
    fn find_image(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        let key = (texture_cache_name(name), srgb, sampler);
        if let Some(found) = self.cache.images.get(&key) {
            return found.clone();
        }
        let image = match texture_manager_load(name, |f| self.install.has(f)) {
            TextureLoad::File(file) => self.read_image_later(file, srgb, sampler),
            TextureLoad::Missing => {
                self.cache
                    .missing
                    .push(format!("{name}: no resource {name} ({MISSING_TEXTURE} drawn)"));
                self.find_image(MISSING_TEXTURE, srgb, sampler)
            }
            TextureLoad::None => {
                self.cache.missing.push(format!("{name}: no resource {name}"));
                None
            }
            TextureLoad::Blank => None,
        };
        self.cache.images.insert(key, image.clone());
        image
    }

    /// A texture, or none where the install has no copy of it: what Paragon names itself (a room's lightmap atlas),
    /// whose absence it answers with its own default.
    fn image_or_none(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        self.find_image_or_none(name, srgb, sampler)
    }

    fn find_image_or_none(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        let key = (Self::dds(name), srgb, sampler);
        if let Some(found) = self.cache.images.get(&key) {
            return found.clone();
        }
        // A texture the install has no copy of is missing now, as it was.
        let image = if self.install.has(&key.0) {
            self.read_image_later(key.0.clone(), srgb, sampler)
        } else {
            self.cache.missing.push(format!("{}: no resource {}", key.0, key.0));
            None
        };
        self.cache.images.insert(key, image.clone());
        image
    }

    /// The texture `file` of the install, read and decoded on the pool.
    fn read_image_later(&mut self, file: String, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        self.later(1, move |install| {
            read_image_sampled(install, &file, srgb, sampler).map(|i| vec![i])
        })
        .pop()
    }

    /// Whether a model's Object has the flag 0x10000: any of its mesh nodes' material is of the prop class
    /// (`ObjectLighting::owner_prop`).
    fn owner_prop(&mut self, nodes: &[daolib_sys::Node]) -> bool {
        nodes.iter().filter_map(|n| n.mesh.as_ref()).any(|mesh| {
            let lower = mesh.material.to_ascii_lowercase();
            let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
            self.object(&key).is_some_and(|o| o.is_prop_class())
        })
    }

    /// The material object of `key` (a .mao's name in lower case, without ".mao"): core's `get_object` 0x004F78E0, which
    /// takes the game's Default_Miss01.mao (MISSING_OBJECT) for one that does not load.
    fn object(&mut self, key: &str) -> Option<Arc<MaterialObject>> {
        let _phase = daolib_sys::profile::phase("material object");
        paragon_core::rendering::material_instance::get_object(self, &format!("{key}.mao"))
    }

    /// `Load` 0x004F72D0 of the material object `key`; `None` when the install has no resource of it (the windmill
    /// lak109d's fvi_brickwall2) or it does not parse. A failure is held as `None`, so it is read once.
    fn load_object(&mut self, key: &str) -> Option<Arc<MaterialObject>> {
        if self.cache.objects.contains_key(key) {
            return None;
        }
        // "X.mao.xml" before "X.mao" (`MaterialObjectManager::Load` 0x004F72D0: 0x004F7470, 0x004F7485; core's
        // `material_object_resource`).
        let Some(resource) =
            paragon_core::rendering::material_instance::material_object_resource(key, |n| self.install.has(n))
        else {
            self.cache
                .missing
                .push(format!("{key}.mao: no resource {key}.mao ({MISSING_OBJECT}.mao drawn)"));
            self.cache.objects.insert(key.to_owned(), None);
            return None;
        };
        let bytes = self.install.read(&resource);
        let parsed = bytes
            .as_ref()
            .map_err(ToString::to_string)
            .and_then(|bytes| Mao::parse(bytes).map_err(|e| e.to_string()));
        match parsed {
            Ok(mao) => {
                let definition = mao.material().to_ascii_lowercase();
                *self.cache.definitions.entry(definition.clone()).or_default() += 1;
                // The object's DefaultSemantic is taken where the definition has a semantic of that name, else the
                // definition's own default (0x00507BB2 and 0x00503520; the shim's pass_at does it): Lava.mat's
                // "Diffuse" and "Volume", which it has not, draw its first semantic, Opaque; Clouds.mat, which has
                // no "Default", draws its first, Clouds (as elgara-agent's capture of the Fade showed).
                let semantic = mao.semantic();
                // A technique whose shaders the install does not have is passed over for the next block
                // (`ValidatePasses` 0x00506E40, `LoadVertexShader` 0x004FE3D0 finding the shader's ".fxo").
                let install = self.install;
                let exists = |resource: &str| install.has(resource);
                let loads: Option<&dyn Fn(&str) -> bool> = Some(&exists);
                // `ApplyMaterialDefaults` 0x00502BB0 also clears the flag when `ApplyParamDefaults` 0x005028C0 returns false
                // for a chosen pass, which it does for one case only: a Vector4f parameter of Size over 1 (`GetType` 3,
                // 0x0050F0B0) the object lacks and whose `IsLoaded` (0x004ECF60, the byte at +4) is clear. That byte is
                // set by `MaterialArtVector4f::SetDefault` 0x0050F540 as its first statement, and `CreateArt` calls it
                // for every parameter, with the empty text where the .mat has no Default, so no parsed material has the
                // case: an array with no Default is zeros, and nothing here can fail.
                // The material's validity (`Material::Validate` 0x00503240: a valid semantic, any) decides whether the
                // instance keeps this object: `SetMaterialObject` 0x004F49B0 takes the default material object when the
                // object's `IsValid` (0x004FE920) is clear, which `ApplyMaterialDefaults` 0x00502BB0 does for a material
                // with no valid semantic. The object's own semantic is not tested there: one that is not valid beside
                // another that is keeps the material and draws nothing (no technique: `pass` is an error).
                let material_valid = self.definitions.valid(&mao.material(), loads);
                let pass = self
                    .definitions
                    .pass_loaded(&mao.material(), &semantic, 0, loads)
                    .map_err(|e| {
                        if material_valid {
                            self.cache
                                .missing
                                .push(format!("{key}.mao's pass: {e} (drawn as nothing)"));
                        }
                    })
                    .ok();
                let wanted = format!("{key}.mao");
                let taken = paragon_core::rendering::material_instance::set_material_object(&wanted, material_valid);
                if !taken.eq_ignore_ascii_case(&wanted) {
                    self.cache.missing.push(format!(
                        "{key}.mao: its material has no valid semantic ({MISSING_OBJECT}.mao drawn)"
                    ));
                    let fallback = self.object(MISSING_OBJECT);
                    if fallback.is_none() {
                        self.cache.objects.insert(key.to_owned(), None);
                    }
                    return fallback;
                }
                let pixel_shader = pass
                    .as_ref()
                    .map_or(String::new(), |p| p.pixel_shader.to_ascii_lowercase());
                let pixel_shader = paragon_core::rendering::material_instance::family_shader(&pixel_shader).to_owned();
                *self.cache.pixel_shaders.entry(pixel_shader.clone()).or_default() += 1;
                let vertex_shader = pass
                    .as_ref()
                    .map_or(String::new(), |p| p.vertex_shader.to_ascii_lowercase());
                let state = pass.as_ref().map_or(String::new(), |p| p.state.to_ascii_lowercase());
                let second = if pass.is_some() {
                    self.definitions.pass_loaded(&mao.material(), &semantic, 1, loads).ok()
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
                let draw = self.pass_state(&state);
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
                let pssm = self
                    .definitions
                    .semantics(&mao.material(), loads)
                    .is_ok_and(|semantics| {
                        paragon_core::rendering::material_instance::has_pssm_semantic(
                            semantics.iter().map(|s| s.name.as_str()),
                        )
                    });
                let later_passes = if pixel_shader == "hair0_pass1.psh" {
                    (1..4)
                        .map_while(|at| self.definitions.pass_loaded(&mao.material(), &semantic, at, loads).ok())
                        .map(|p| self.pass_state(&p.state.to_ascii_lowercase()))
                        .collect()
                } else {
                    Vec::new()
                };
                Some(Arc::new(MaterialObject {
                    definition,
                    material: mao.material(),
                    semantic: semantic.clone(),
                    vertex_shader,
                    pixel_shader,
                    state,
                    distortion_pass,
                    categories,
                    pssm,
                    draw,
                    later_passes,
                    // The default object is bound whether or not it is valid (`SetMaterialObject` 0x004F49B0 replaces once,
                    // and `GetObject` 0x004F78E0 does not look further), so it draws by its own semantic like any other:
                    // where the archive lacks Default_Missing.mat too its material does not load and the semantic is null,
                    // which `MaterialObjectInstance::Render` 0x004F5840 does not draw (0x004F58FD).
                    drawn: paragon_core::rendering::material_instance::instance_draws(pass.is_some()),
                    texture_requests,
                    textures: mao
                        .textures()
                        .into_iter()
                        .map(|t| (t.slot.to_ascii_lowercase(), t.resource))
                        .collect(),
                    parameters,
                    samplers,
                }))
            }
            Err(e) => {
                // A resource that does not parse gives a null object (0x004F7574, `TakeMaterialObject`) and `GetObject`
                // 0x004F78E0 takes the default material object, as for a missing resource.
                self.cache
                    .missing
                    .push(format!("{key}.mao: {e} ({MISSING_OBJECT}.mao drawn)"));
                self.cache.objects.insert(key.to_owned(), None);
                None
            }
        }
    }

    /// A texture `name` bound to a material object's (`material`, a .mao's name) parameter `slot`, under the sampler its
    /// pass gives that parameter ([`Self::object_image`]); DefaultState.sta's where the object does not load.
    fn material_texture(&mut self, material: &str, slot: &str, name: &str) -> Option<Handle<Image>> {
        let lower = material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        match self.object(&key) {
            Some(object) => self.object_image(&object, slot, name),
            None => self.image(name, false),
        }
    }

    /// A material object's own `mml_vTintMaskColours`, where it gives all ten vectors.
    fn object_tint(&mut self, material: &str) -> Option<[Vec4; 10]> {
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
    fn later_passes(&mut self, name: &str) -> Vec<crate::render::state::Draw> {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        self.object(&key).map_or_else(Vec::new, |o| o.later_passes.clone())
    }

    /// Whether a material object is drawn by Char2.vsh or Hair2.vsh, which skin by two bones (`two_bone`; hair2.vsh.asm
    /// lines 46-59 skin as char2.vsh.asm's 48-61 do).
    fn skins_two_bones(&mut self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        self.object(&key)
            .is_some_and(|o| matches!(o.vertex_shader.as_str(), "char2.vsh" | "hair2.vsh"))
    }

    /// A figure's mesh with its second UV set made its vertices' model-space x and y, once per mesh: what the Ch1, Ch2 and
    /// Cloth shaders read the gore map's mirroring by (`v0.xy`, the position stream's own, passed on in TEXCOORD7.yz by Char1.vsh,
    /// Char2.vsh and Cloth1.vsh: `mov o10.yz, v0.xxyw`), where Bevy's fragment stage has the places in the world only. The
    /// second set of a figure's mesh is the lightmap's coordinates, which no figure's material reads (`creature/gore.rs`).
    fn gore_coordinates(&mut self, mesh: &Handle<Mesh>) -> Handle<Mesh> {
        if let Some(made) = self.cache.gore_coordinates.get(&mesh.id()) {
            return made.clone();
        }
        let Some(mut copy) = self.meshes.get(mesh).cloned() else {
            return mesh.clone();
        };
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(places)) = copy.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            return mesh.clone();
        };
        let xy: Vec<[f32; 2]> = places.iter().map(|p| [p[0], p[1]]).collect();
        copy.insert_attribute(Mesh::ATTRIBUTE_UV_1, xy);
        let made = self.meshes.add(copy);
        self.cache.gore_coordinates.insert(mesh.id(), made.clone());
        made
    }

    /// A skinned mesh as Char2.vsh skins it: each vertex by its first two bones, their weights over their sum (the
    /// last two dropped), once per mesh.
    fn two_bone(&mut self, mesh: &Handle<Mesh>) -> Handle<Mesh> {
        if let Some(made) = self.cache.two_bone.get(&mesh.id()) {
            return made.clone();
        }
        let Some(mut copy) = self.meshes.get(mesh).cloned() else {
            return mesh.clone();
        };
        if let Some(bevy::mesh::VertexAttributeValues::Float32x4(weights)) =
            copy.attribute_mut(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        {
            for w in weights.iter_mut() {
                let sum = w[0] + w[1];
                *w = if sum > 0.0 {
                    [w[0] / sum, w[1] / sum, 0.0, 0.0]
                } else {
                    [1.0, 0.0, 0.0, 0.0]
                };
            }
        }
        let made = self.meshes.add(copy);
        self.cache.two_bone.insert(mesh.id(), made.clone());
        made
    }

    /// A chunk drawn without a skin (a room's model, a model node with no bones used) without its joints. Bevy chooses
    /// the skinned pipeline by the mesh's vertex layout (`is_skinned`: JOINT_INDEX and JOINT_WEIGHT) but the skinned bind
    /// group by the entity's skin (`SkinUniforms`), so a skinned chunk drawn with no SkinnedMesh failed wgpu's validation
    /// once it came into view (#229; four such chunks in bdc110ar_berahts_shop). Drawn so, its vertices are at their rest,
    /// as the node's. INFERRED (#169): the game draws such a chunk at its rest too; how it draws a level model's skinned
    /// mesh is not read.
    fn unskinned(&mut self, mesh: &Handle<Mesh>) -> Handle<Mesh> {
        if let Some(made) = self.cache.unskinned.get(&mesh.id()) {
            return made.clone();
        }
        let Some(original) = self.meshes.get(mesh) else {
            return mesh.clone();
        };
        if !original.contains_attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
            && !original.contains_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        {
            self.cache.unskinned.insert(mesh.id(), mesh.clone());
            return mesh.clone();
        }
        let mut copy = original.clone();
        copy.remove_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
        copy.remove_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
        let made = self.meshes.add(copy);
        self.cache.unskinned.insert(mesh.id(), made.clone());
        made
    }

    /// Whether a material object is one whose shader reads the mesh's COLOR0: Water.mat's and
    /// Lava.mat's.
    fn is_water(&mut self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        self.object(&key)
            .is_some_and(|o| matches!(o.definition.as_str(), "water.mat" | "lava.mat"))
    }

    /// Whether the engine draws a material object at all: its definition has a technique it can draw with (a definition
    /// the install lacks is drawn by the stand-in, inferred). A mesh with none is not spawned.
    /// A cloth node's draw (render/cloth.rs): its rest mesh under the material object it names, and the simulation that
    /// rewrites the mesh each frame. False where the material is not spawned.
    fn spawn_cloth(
        &mut self,
        entity: &mut EntityCommands,
        cloth: &daolib_sys::Cloth,
        lighting: &ObjectLighting,
    ) -> bool {
        if !self.is_drawn(&cloth.material) {
            return false;
        }
        let materials = self.materials(&cloth.material, None, lighting);
        // Its own mesh: nothing else shares it, the simulation rewrites it.
        let mesh = self.meshes.add(crate::render::cloth::rest_mesh(cloth));
        entity.insert((
            Mesh3d(mesh.clone()),
            materials,
            crate::render::cloth::ClothNode::new(cloth, mesh),
            bevy::camera::visibility::NoFrustumCulling,
        ));
        true
    }

    fn is_drawn(&mut self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        self.object(&key).is_none_or(|o| o.drawn)
    }

    /// The lightmap of a room model's mesh node (core's `choose_lightmap`). `told`: the node was told the model's texture
    /// variant ([`variant_told`]); one not told keeps the empty variant its instantiation bound (0x0057D23E).
    fn room_lightmap(
        &mut self,
        placed: &daolib_sys::Placed,
        mesh: &daolib_sys::MeshRef,
        told: bool,
    ) -> Option<LightmapPart> {
        let lower = mesh.material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key);
        let requests = object.as_ref().map_or(&[][..], |o| o.texture_requests.as_slice());
        let instance_id = if told { placed.instance_id.as_str() } else { "" };
        use paragon_core::rendering::material_instance::node::{
            DEFAULT_LIGHTMAP_OFFSET_SCALE, Lightmap, choose_lightmap,
        };
        let records = placed.parts.iter().map(|p| p.part.as_str());
        match choose_lightmap(records, instance_id, &mesh.part, requests)? {
            Lightmap::Record(i) => placed.parts.get(i).cloned(),
            Lightmap::Variant(atlas) => Some(LightmapPart {
                part: mesh.part.clone(),
                atlas,
                offset_scale: DEFAULT_LIGHTMAP_OFFSET_SCALE,
            }),
        }
    }

    /// A mesh node's material.
    fn materials(&mut self, name: &str, part: Option<&LightmapPart>, lighting: &ObjectLighting) -> PathMaterials {
        let _phase = daolib_sys::profile::phase("materials");
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key);
        let mut instance = None;
        let vanilla = match &object {
            // Not spawned at the mesh sites (`Loader::is_drawn`); a character part is given this stand-in.
            Some(object) if !object.drawn => {
                return PathMaterials {
                    vanilla: Vanilla::Standard(self.nothing_material()),
                    instance: None,
                };
            }
            Some(object) if object.static_variant().is_some() => {
                let (handle, slot) = self.static_material(&key, object, part, lighting);
                instance = Some(slot);
                Vanilla::Static(handle)
            }
            Some(object)
                if paragon_core::rendering::material_instance::character_variant(&object.pixel_shader).is_some() =>
            {
                Vanilla::Character(self.character_material(object, lighting))
            }
            Some(object) if matches!(object.pixel_shader.as_str(), "eye0.psh" | "eyelash0.psh") => {
                Vanilla::Character(self.eye_material(object, &[], None, lighting))
            }
            Some(object)
                if paragon_core::rendering::material_instance::TerrainModel::of(&object.pixel_shader).is_some() =>
            {
                Vanilla::Terrain(self.terrain_material(&key, object, part, lighting))
            }
            Some(object) if object.pixel_shader == "sky.psh" => Vanilla::Sky(self.sky_material(&key, object)),
            Some(object) if matches!(object.pixel_shader.as_str(), "water0.psh" | "water0nospec.psh") => {
                Vanilla::Water(self.water_material(&key, object, lighting))
            }
            Some(object) if object.pixel_shader == "waterflowing0.psh" => {
                Vanilla::FlowingWater(self.flowing_water_material(&key, object, lighting))
            }
            Some(object) if object.pixel_shader == "lava0.psh" => Vanilla::Lava(self.lava_material(&key, object)),
            Some(object) if object.pixel_shader == "clouds.psh" => Vanilla::Clouds(self.clouds_material(&key, object)),
            Some(object)
                if object.pixel_shader == "distortiongeom.psh" && object.vertex_shader == "distortiongeom.vsh" =>
            {
                Vanilla::Distortion(self.distortion_material(&key, object))
            }
            Some(object) if object.pixel_shader == "vista3.psh" => {
                Vanilla::Vista(self.vista_material(&key, object, part))
            }
            // FadeClouds (Clouds.mat's other semantic, which tilts the layer in its vertex shader)
            // is not ported: not drawn.
            Some(object) if object.definition == "clouds.mat" => Vanilla::Standard(self.nothing_material()),
            _ => Vanilla::Standard(self.standard_material(&key, object.as_deref())),
        };
        PathMaterials { vanilla, instance }
    }

    /// A texture's file name in lower case, with its extension.
    fn dds(name: &str) -> String {
        let mut file = name.to_ascii_lowercase();
        if !file.ends_with(".dds") {
            file.push_str(".dds");
        }
        file
    }

    fn static_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
    ) -> (Handle<DaoStatic>, u32) {
        let _phase = daolib_sys::profile::phase("static_material");
        let (atlas, place) = match part {
            Some(part) => (part.atlas.to_ascii_lowercase(), part.offset_scale),
            None => (String::new(), [0.0, 0.0, 1.0, 1.0]),
        };
        // g_vLightParams[4] is the area's ambient only for an object flagged 0x10000 (`ObjectLighting::owner_prop`: some
        // mesh of its model uses prop.mat), whatever the mesh's own shader; 0 on every other Static1 draw of the
        // unmodified game (elgara-agent's tower and Redcliffe captures: a level's meshes carry no such flag), their
        // lightmap and the lamps being all their light. Eluvian's frame_capture of Redcliffe's castle gate
        // (plc_portcullis_01, prop.mat): g_vLightParams[4] = (0.16, 0.2, 0.16), the level's commonest ambient.
        let ambient = if lighting.owner_prop {
            lighting.ambient
        } else {
            Vec3::ZERO
        };
        // What the part has of its own (`StaticInstance`): its lightmap's place, its lamps (the shader works in Bevy's
        // space: the game's (x, y, z) is (x, z, -y)) and its probe's irradiance.
        let mut row = crate::render::material::StaticInstance {
            lightmap_offset_scale: Vec4::from_array(place),
            ..default()
        };
        let lights: Vec<ObjectLight> = lighting
            .lamps
            .iter()
            .map(|&i| {
                let lamp = &self.lamps[i];
                ObjectLight {
                    position: bevy_space(lamp.at),
                    reach: lamp.radius,
                    colour: lamp.colour,
                }
            })
            .collect();
        row.set_lights(&lights);
        if let Some(probe) = lighting.probe.map(|i| &self.probes[i]) {
            for (rows, v) in row.irradiance.iter_mut().zip(probe.irradiance.as_chunks::<4>().0) {
                *rows = Vec4::from_array(*v);
            }
        }
        // The lamps of its registers that flicker: render/lamp_flicker.rs gives the row their colours times the factor.
        let fed_by = if lighting.lamps.iter().any(|&i| self.lamps[i].variation > 0.0) {
            lighting.lamps.clone()
        } else {
            Vec::new()
        };
        let cache_key = StaticKey {
            object: key.to_owned(),
            atlas: atlas.clone(),
            ambient: ambient.to_array().map(f32::to_bits),
            cube: lighting
                .probe
                .map(|i| self.probes[i].cube.to_ascii_lowercase())
                .unwrap_or_default(),
        };
        if let Some(found) = self.cache.statics.get(&cache_key) {
            return (found.clone(), crate::render::material::add_static_instance(row, fed_by));
        }
        let defaults = self.defaults;
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            object
                .texture(slot)
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        let decal = texture("mml_tdiffuse", &defaults.missing);
        let normal_map = texture("mml_tnormalmap", &defaults.flat_normal);
        let specular_mask = texture("mml_tspecularmask", &defaults.specular_mask);
        let emissive_mask = texture("mml_temissivemask", &defaults.black);
        // static.mat's default for smpReliefMap is Default_Gray50.
        let relief_map = texture("mml_treliefmap", &defaults.gray50);
        // A lightmap file in no archive binds default_missing (TextureManager::Load 0x00845D80 retries and caches it
        // under the missing name); an empty one is a node with no lightmap, the material's default (black). The atlas
        // is the object's mml_tLightmap, under its pass's smpLightmap (CLAMP in DAMshOpqe1S.sta and its kin).
        let lightmap = if atlas.is_empty() {
            None
        } else {
            self.object_image(object, "mml_tlightmap", &atlas)
        }
        .unwrap_or_else(|| self.defaults.black.clone());

        let variant = object.static_variant().unwrap_or(StaticVariant::Opaque);
        let mut params = DaoStaticParams {
            ambient: ambient.extend(1.0),
            ..default()
        };
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        if let Some(tint) = parameter("mml_vtintcolor").and_then(vector) {
            params.tint = tint;
        }
        if let Some(falloff) = parameter("mml_vfalloffparams").and_then(vector) {
            params.falloff = falloff;
        }
        if let Some(opacity) = parameter("mml_fopacitymultiplier").and_then(|v| v.trim().parse().ok()) {
            params.misc.x = opacity;
        }
        if let Some(reflection) = parameter("mml_fspecularreflectionmult").and_then(|v| v.trim().parse().ok()) {
            params.misc.y = reflection;
        }
        params.variant.x = variant as u8 as f32;
        params.variant.z = object.static_shader().map_or(0, |s| s.model as u8) as f32;
        params.alpha_test = crate::render::state::AlphaTest::uniform(object.draw.alpha_test);
        // mml_fReliefAspect, static.mat's default 1.
        params.variant.y = parameter("mml_freliefaspect")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1.0);
        if let Some((direction, colour)) = self.look.sun {
            params.sun_direction = bevy_space(direction).normalize_or_zero().extend(1.0);
            params.sun_color = colour.extend(1.0);
        }
        if let Some((colour, intensity, cap)) = self.look.fog {
            params.fog_colour = colour.extend(intensity * intensity);
            params.fog = Vec4::new(1.0 - cap, 1.0, 0.0, 0.0);
        }
        let reflection = self.probe_cube(lighting);
        let handle = self.statics.add(DaoStatic {
            params,
            instances: crate::render::material::STATIC_INSTANCES,
            decal,
            lightmap,
            normal_map,
            specular_mask,
            emissive_mask,
            reflection,
            relief_map,
            state: object.draw,
        });
        self.cache.statics.insert(cache_key, handle.clone());
        (handle, crate::render::material::add_static_instance(row, fed_by))
    }

    /// The game's character shader for a figure's part (material.rs's DaoCharacter): its textures
    /// as stored, the figure's lights (`lighting`'s lamps are its fills), its probe and ambient,
    /// the area's sun and fog, the object's parameters over Character.mat's defaults.
    fn character_material(
        &mut self,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::DaoCharacter> {
        let _phase = daolib_sys::profile::phase("character_material");
        let defaults = self.defaults;
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            object
                .texture(slot)
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        let decal = texture("mml_tdiffuse", &defaults.missing);
        let tint_mask = texture("mml_ttintmask", &defaults.black);
        let normal_map = texture("mml_tnormalmap", &defaults.flat_normal);
        let specular_mask = texture("mml_tspecularmask", &defaults.specular_mask);
        let emissive = if paragon_core::rendering::material_instance::character_emissive(&object.pixel_shader) {
            texture("mml_temissivemask", &defaults.black)
        } else {
            defaults.black.clone()
        };
        let mut params = self.character_params(object, lighting);
        // Cloth.mat (Cloth1.psh) and Weapon.mat (Weapon1.psh): the heraldry map (smpHeraldry, Default_Black) in the noise
        // slot, which only hair reads besides. Weapon.mat's (SM3 Weapon1.psh pass) is `mml_tHeraldryMap` Default = "Default_Black",
        // as Cloth.mat's is (materials.erf); the default is applied as `MaterialObject::ApplyParamDefaults` 0x005028C0 gives.
        let mut noise = self.defaults.black.clone();
        if (params.variant.x == f32::from(paragon_core::rendering::material_instance::CLOTH_VARIANT)
            || object.pixel_shader == "weapon1.psh")
            && let Some(name) = object.texture("mml_theraldrymap")
            && let Some(map) = self.object_image(object, "mml_theraldrymap", name)
        {
            noise = map;
        }
        // Cloth.mat's tint array as the object gives it, else the definition's default (the opacities 0, the colours 1).
        if params.variant.x == f32::from(paragon_core::rendering::material_instance::CLOTH_VARIANT) {
            let given = object.parameters.get("mml_vtintmaskcolours").and_then(|v| {
                let values: Vec<f32> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                (values.len() >= 40).then(|| std::array::from_fn(|i| Vec4::from_slice(&values[i * 4..])))
            });
            if let Some(tint) = given {
                params.tint_mask = tint;
            }
        }
        let reflection = self.probe_cube(lighting);
        let face = crate::render::material::FaceMaps::none(self.defaults);
        let gore = self.gore_map();
        self.characters.add(crate::render::material::DaoCharacter {
            params,
            decal,
            tint_mask,
            normal_map,
            specular_mask,
            noise,
            reflection,
            emissive,
            emotions_mask0: face.mask0,
            emotions_mask1: face.mask1,
            emotions_normal: face.normal,
            age_normal: face.age_normal,
            brow_stubble: face.brow_stubble,
            brow_stubble_normal: face.brow_stubble_normal,
            gore,
            remote_decal: self.defaults.white.clone(),
            state: object.draw,
            order: self.order(object),
            after_opaque: false,
        })
    }

    /// Eye.mat's two semantics (`shaders/dao_character.wesl`'s `eye` and `eyelash`): the eyeball (Default: Eye0.psh,
    /// Character.sta, opaque) with its diffuse, tint mask, normal map and cornea normal map as stored, the tint's
    /// colours (a morph's `tint`, else the object's mml_vTintMaskColours) and mml_vEyeSpecularParameters; the lashes
    /// (Eyelash: Eyelash0.psh, EyelashPnch.sta, blended, tested and not culled) with their diffuse alone. Both are lit
    /// by the figure's probe (and the eyeball by its lights); neither fogs nor takes mml_vTintColor (their listings
    /// name neither). A morph's `textures` (parameter name, texture) come before the object's.
    fn eye_material(
        &mut self,
        object: &MaterialObject,
        textures: &[(String, String)],
        tint: Option<[Vec4; 10]>,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::DaoCharacter> {
        let lashes = object.pixel_shader == "eyelash0.psh";
        let mut params = self.character_params(object, lighting);
        let variant = if lashes {
            paragon_core::rendering::material_instance::EYELASH_VARIANT
        } else {
            paragon_core::rendering::material_instance::EYE_VARIANT
        };
        params.variant = Vec4::new(f32::from(variant), 0.0, f32::from(u8::from(lashes)), 0.0);
        if let Some(eye) = object
            .parameters
            .get("mml_veyespecularparameters")
            .and_then(|v| vector(v))
        {
            params.eye = eye;
        }
        let given = object.parameters.get("mml_vtintmaskcolours").and_then(|v| {
            let values: Vec<f32> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            (values.len() >= 40).then(|| std::array::from_fn(|i| Vec4::from_slice(&values[i * 4..])))
        });
        if let Some(tint) = tint.or(given) {
            params.tint_mask = tint;
        }
        let defaults = self.defaults;
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            textures
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                .map(|(_, t)| t.as_str())
                .or_else(|| object.texture(slot))
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        let decal = texture("mml_tdiffuse", &defaults.missing);
        let (tint_mask, normal_map, cornea) = if lashes {
            (
                defaults.black.clone(),
                defaults.flat_normal.clone(),
                defaults.flat_normal.clone(),
            )
        } else {
            (
                texture("mml_ttintmask", &defaults.black),
                texture("mml_tnormalmap", &defaults.flat_normal),
                texture("mml_tcorneanormalmap", &defaults.flat_normal),
            )
        };
        let face = crate::render::material::FaceMaps::none(defaults);
        let gore = self.gore_map();
        self.characters.add(crate::render::material::DaoCharacter {
            params,
            decal,
            tint_mask,
            normal_map,
            specular_mask: cornea,
            noise: defaults.black.clone(),
            reflection: defaults.black_cube.clone(),
            emissive: defaults.black.clone(),
            emotions_mask0: face.mask0,
            emotions_mask1: face.mask1,
            emotions_normal: face.normal,
            age_normal: face.age_normal,
            brow_stubble: face.brow_stubble,
            brow_stubble_normal: face.brow_stubble_normal,
            gore,
            remote_decal: self.defaults.white.clone(),
            state: object.draw,
            order: self.order(object),
            after_opaque: false,
        })
    }

    /// `smpGore`: gore_default.dds, the volume the blood is read from (`creature/gore.rs`), as stored; the white volume where
    /// the install has none.
    fn gore_map(&mut self) -> Handle<Image> {
        // The volume holds its own sampler (`read_volume`: smpGore's states), whatever the key's.
        self.image_or_none("gore_default", false, Sampler::LINEAR_WRAP)
            .unwrap_or_else(|| self.defaults.gore.clone())
    }

    /// The reflection cube of a figure's probe, as a cube image once a file; the black cube where
    /// there is none or it does not read.
    fn probe_cube(&mut self, lighting: &ObjectLighting) -> Handle<Image> {
        let Some(name) = lighting
            .probe
            .map(|i| self.probes[i].cube.clone())
            .filter(|c| !c.is_empty())
        else {
            return self.defaults.black_cube.clone();
        };
        let mut file = name.to_ascii_lowercase();
        if !file.ends_with(".dds") {
            file.push_str(".dds");
        }
        if let Some(found) = self.cache.cubes.get(&file) {
            return found.clone().unwrap_or_else(|| self.defaults.black_cube.clone());
        }
        let made = self
            .install
            .read(&file)
            .and_then(|b| daolib_sys::Cube::decode(&b))
            .map(|cube| self.images.add(convert::cube_image(&cube)))
            .map_err(|e| self.cache.missing.push(format!("{file}: {e}")))
            .ok();
        self.cache.cubes.insert(file, made.clone());
        made.unwrap_or_else(|| self.defaults.black_cube.clone())
    }

    /// A figure part's uniform block: its lights, probe and ambient, the area's sun and fog, the
    /// object's parameters over Character.mat's defaults.
    fn character_params(
        &self,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> crate::render::material::DaoCharacterParams {
        // g_vLightParams[4] is 0 in the unmodified game's figure draws (elgara-agent's capture on the
        // character-creation stage, 2026-10-19): a figure's ambient comes only from its probe, not
        // from the area's flat ambient colour.
        let mut params = crate::render::material::DaoCharacterParams::default();
        let lights: Vec<ObjectLight> = lighting
            .lamps
            .iter()
            .map(|&i| {
                let lamp = &self.lamps[i];
                ObjectLight {
                    position: bevy_space(lamp.at),
                    reach: lamp.radius,
                    colour: lamp.colour,
                }
            })
            .collect();
        params.set_lights(&lights);
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        if let Some(tint) = parameter("mml_vtintcolor").and_then(vector) {
            params.tint = tint;
        }
        if let Some(falloff) = parameter("mml_vfalloffparams").and_then(vector) {
            params.falloff = falloff;
        }
        if let Some(opacity) = parameter("mml_fopacitymultiplier").and_then(|v| v.trim().parse().ok()) {
            params.misc.x = opacity;
        }
        if let Some(reflection) = parameter("mml_fspecularreflectionmult").and_then(|v| v.trim().parse().ok()) {
            params.misc.y = reflection;
        }
        params.variant.x =
            f32::from(paragon_core::rendering::material_instance::character_variant(&object.pixel_shader).unwrap_or(0));
        params.variant.w = f32::from(u8::from(
            paragon_core::rendering::material_instance::character_emissive(&object.pixel_shader),
        ));
        params.variant.z = if object.writes_decal_alpha() { 1.0 } else { 0.0 };
        params.alpha_test = crate::render::state::AlphaTest::uniform(object.draw.alpha_test);
        params.family.x = f32::from(u8::from(paragon_core::rendering::material_instance::character_ch2(
            &object.pixel_shader,
        )));
        params.family.z = f32::from(u8::from(object.pixel_shader == "weapon1.psh"));
        if let Some((direction, colour)) = self.look.sun_char {
            params.sun_direction = bevy_space(direction).normalize_or_zero().extend(1.0);
            params.sun_color = colour.extend(1.0);
        }
        if let Some((colour, intensity, cap)) = self.look.fog {
            params.fog_colour = colour.extend(intensity * intensity);
            params.fog = Vec4::new(1.0 - cap, 1.0, 0.0, 0.0);
        }
        if let Some(probe) = lighting.probe.map(|i| &self.probes[i]) {
            for (row, v) in params.irradiance.iter_mut().zip(probe.irradiance.as_chunks::<4>().0) {
                *row = Vec4::from_array(*v);
            }
        }
        params
    }

    /// A tinted bake made on the pool, its pixels as stored (the character shader works in the game's gamma space).
    fn bake(&mut self, kind: Bake, look: &convert::FaceLook) -> Handle<Image> {
        let look = look.clone();
        self.later(1, move |install| {
            let mut stored = baked(install, kind, &look)?;
            stored.texture_descriptor.format = bevy::render::render_resource::TextureFormat::Rgba8Unorm;
            Ok(vec![stored])
        })
        .remove(0)
    }

    /// A material tinted as its family colours it, baked (convert.rs): HairAlpha.mat's hair cards
    /// from their packed texture, Face.mat's surfaces from their diffuse, age, tint mask and stubble
    /// textures, the mesh node's `own` parameters (a morph's, `apply_material_params`) in place of the .mao's: its
    /// textures (parameter name, texture), and its vectors and floats (`MaterialObject::with_own`). None for
    /// another family, or a texture that doesn't read.
    fn tinted_material(
        &mut self,
        name: &str,
        look: &convert::FaceLook,
        own: &MorphNodeParameters,
        lighting: &ObjectLighting,
    ) -> Option<Handle<crate::render::material::DaoCharacter>> {
        let _phase = daolib_sys::profile::phase("tinted_material");
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key)?;
        let object = if own.is_empty() {
            object
        } else {
            Arc::new(object.with_own(own))
        };
        let textures: Vec<(String, String)> = own
            .iter()
            .filter_map(|((_, name), value)| match value {
                MorphValue::Texture(texture) => Some((name.clone(), texture.clone())),
                _ => None,
            })
            .collect();
        let textures = textures.as_slice();
        // The files its family bakes: a morph's own textures over the object's. A texture the install has none of
        // takes the figure to its untinted material, as one that did not read did.
        let file_of = |slot: &str| -> Option<String> {
            let own = textures
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                .map(|(_, t)| t.as_str());
            own.or_else(|| object.texture(slot)).map(|t| {
                if t.to_ascii_lowercase().ends_with(".dds") {
                    t.to_owned()
                } else {
                    format!("{t}.dds")
                }
            })
        };
        let wanted = |slot: &str| file_of(slot).filter(|f| self.install.has(f));
        let kind = match object.definition.as_str() {
            "hairalpha.mat" => Bake::Hair(wanted("mml_tpackedtexture")?),
            "eye.mat" if object.pixel_shader == "eye0.psh" => {
                // The eyeball by Eye0.psh's own port, its textures as stored; nothing is baked.
                wanted("mml_tdiffuse")?;
                wanted("mml_ttintmask")?;
                return Some(self.eye_material(&object, textures, Some(look.tint), lighting));
            }
            "face.mat" => Bake::Face {
                diffuse: wanted("mml_tdiffuse")?,
                mask: wanted("mml_ttintmask")?,
                age: wanted("mml_tagediffusemap"),
                stubble: wanted("mml_tbrowstubble"),
                emotions: [wanted("mml_temotionsmask0"), wanted("mml_temotionsmask1")],
                tattoo: wanted("mml_ttattoomask"),
            },
            _ => return None,
        };
        // Baked once for the figures alike (issue #93), on the pool, as stored for the character shader (the shader works
        // in the game's gamma space).
        let key = format!("{kind:?} {look:?}");
        let stored = match self.cache.bakes.get(&key) {
            Some(made) => {
                if daolib_sys::profile::enabled() {
                    REUSED_BAKES.lock().unwrap().push(made.id());
                }
                made.clone()
            }
            None => {
                let made = self.bake(kind, look);
                self.cache.bakes.insert(key, made.clone());
                made
            }
        };
        let normal_map = textures
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("mml_tnormalmap"))
            .map(|(_, t)| t.as_str())
            .or_else(|| object.texture("mml_tnormalmap"))
            .and_then(|t| self.object_image(&object, "mml_tnormalmap", t))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let mut params = self.character_params(&object, lighting);
        // Face.mat's skin is drawn by Face0.psh's lighting (variant 4), and a lower head's by Face2.psh's, which is
        // Face0's with the vertex's normal (`family.x` 1: shaders/dao_character.wesl); the rest as a figure.
        params.variant.x = if object.definition == "face.mat" { 4.0 } else { 2.0 };
        if object.pixel_shader == "face2.psh" {
            params.family.x = 1.0;
        }
        if let Some(scatter) = object.parameters.get("g_vscatterdata").and_then(|v| vector(v)) {
            params.scatter = scatter;
        }
        if let Some(rim) = object.parameters.get("g_frimpower").and_then(|v| v.trim().parse().ok()) {
            params.face.x = rim;
        }
        if let Some(base) = object
            .parameters
            .get("g_fbasemultiplier")
            .and_then(|v| v.trim().parse().ok())
        {
            params.face.y = base;
        }
        params.variant.y = 0.0;
        let mut decal = stored;
        let mut noise = self.defaults.black.clone();
        let mut tint_mask = self.defaults.black.clone();
        let mut maps = crate::render::material::FaceMaps::none(self.defaults);
        if object.definition == "face.mat" {
            // Face0.psh's two emotion masks and the emotions' normal map, which the face animation's weights
            // (mml_fEmotionsMapWeight) bring up as it plays; the age normal map, and the brow and stubble texture
            // and its normal map, which the age and facial hair weights blend into the normal (face0.psh.asm lines
            // 103-109 and 115-116); Face.mat's defaults black and flat.
            let own = |slot: &str| {
                textures
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                    .map(|(_, t)| t.clone())
                    .or_else(|| object.texture(slot).map(str::to_owned))
            };
            for (slot, map) in [
                ("mml_temotionsmask0", &mut maps.mask0),
                ("mml_temotionsmask1", &mut maps.mask1),
                ("mml_temotionsnormal", &mut maps.normal),
                ("mml_tagenormalmap", &mut maps.age_normal),
                ("mml_tbrowstubble", &mut maps.brow_stubble),
                ("mml_tbrowstubblenormal", &mut maps.brow_stubble_normal),
            ] {
                if let Some(image) = own(slot).and_then(|t| self.object_image(&object, slot, &t)) {
                    *map = image;
                }
            }
            params.facial_hair = look.facial_hair_weights;
            params.age_normal = [look.age[3], look.age[4], look.age[5]];
            if let Some(exponents) = object.parameters.get("g_vspecularexponents") {
                let values: Vec<f32> = exponents.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if values.len() >= 12 {
                    params.specular_exponents = std::array::from_fn(|i| Vec4::from_slice(&values[i * 4..]));
                }
            }
            // Face0.psh's smpBeckmann in the noise slot, and the tint mask (its red sets the roughness).
            let beckmann = object.texture("mml_tbeckmann").unwrap_or("beckmann");
            if let Some(beckmann) = self.object_image(&object, "mml_tbeckmann", beckmann) {
                noise = beckmann;
            }
            if let Some(mask) = textures
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("mml_ttintmask"))
                .map(|(_, t)| t.as_str())
                .or_else(|| object.texture("mml_ttintmask"))
                .and_then(|t| self.object_image(&object, "mml_ttintmask", t))
            {
                tint_mask = mask;
            }
        }
        // A hair card is drawn by Hair0.psh's own port (variant 3): its packed texture as stored,
        // its tint noise, the tint and the hair parameters.
        if object.definition == "hairalpha.mat" {
            params.variant.x = f32::from(paragon_core::rendering::material_instance::HAIR_VARIANT);
            // Passes 1 and 2, the cards' solid cores (the shader cuts the rest); the edges are `hair_edges`' draw.
            params.variant.y = 0.0;
            if object.pixel_shader == "hair2.psh" {
                // HairAlpha.mat's LOD2 and LOD3: Hair2.psh in one pass by Character.sta, opaque and untested.
                params.variant.x = f32::from(paragon_core::rendering::material_instance::HAIR2_VARIANT);
            }
            params.tint_mask = look.tint;
            if let Some(hair) = object.parameters.get("mml_vhairparameters").and_then(|v| vector(v)) {
                params.hair = hair;
            }
            let own = |slot: &str| {
                textures
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                    .map(|(_, t)| t.clone())
                    .or_else(|| object.texture(slot).map(str::to_owned))
            };
            // A slot the .mao leaves empty takes HairAlpha.mat's Default_Missing, flat grey (an L3 hair names
            // neither; DAOLib dev/CHARACTERS.md, 9dfe1ce); the engine falls back to the material's default for a texture the
            // .mao lacks (`MaterialObject::ApplyParamDefaults` 0x005028C0: `HasTextureParameter` 0x00502955, then
            // `SetTextureParameterByName` 0x0050297C with the declared default's name; run by `ApplyMaterialDefaults` 0x00502BB0).
            decal = own("mml_tpackedtexture")
                .and_then(|t| self.object_image(&object, "mml_tpackedtexture", &t))
                .unwrap_or_else(|| self.defaults.missing.clone());
            noise = own("mml_ttintnoise")
                .and_then(|t| self.object_image(&object, "mml_ttintnoise", &t))
                .unwrap_or_else(|| self.defaults.missing.clone());
        }
        let gore = self.gore_map();
        let character = self.characters.add(crate::render::material::DaoCharacter {
            params,
            decal,
            tint_mask,
            normal_map,
            specular_mask: self.defaults.specular_mask.clone(),
            noise,
            reflection: self.defaults.black_cube.clone(),
            emissive: self.defaults.black.clone(),
            emotions_mask0: maps.mask0,
            emotions_mask1: maps.mask1,
            emotions_normal: maps.normal,
            age_normal: maps.age_normal,
            brow_stubble: maps.brow_stubble,
            brow_stubble_normal: maps.brow_stubble_normal,
            gore,
            remote_decal: self.defaults.white.clone(),
            state: object.draw,
            order: self.order(&object),
            after_opaque: false,
        });
        Some(character)
    }

    /// A terrain tile's ground (Terrain1, `shaders/dao_terrain.wesl`): the level's palette and
    /// normal palette, the tile's masks and lightmap, the palette's layout and the layers' tiling
    /// from the object, the area's sun and fog.
    fn terrain_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::DaoTerrain> {
        let (atlas, place) = match part {
            Some(part) => (part.atlas.to_ascii_lowercase(), part.offset_scale),
            None => (String::new(), [0.0, 0.0, 1.0, 1.0]),
        };
        let cache_key = format!("{key}|{atlas}|{place:?}|{:?}", lighting.probe);
        if let Some(found) = self.cache.terrains.get(&cache_key) {
            return found.clone();
        }
        let defaults = self.defaults;
        // Each under its pass's sampler (DATerrain.sta: the normal palette, the three masks and the lightmap CLAMP).
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            object
                .texture(slot)
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        // Terrain.mat's smpPalette is Default_Missing; its three masks name no default (inferred: black).
        let palette = texture("palette", &defaults.missing);
        let normal_palette = texture("normal", &defaults.flat_normal);
        let mask_v = texture("maskv", &defaults.black);
        let mask_a = texture("maska", &defaults.black);
        let mask_a2 = texture("maska2", &defaults.black);
        // A lightmap file in no archive binds default_missing (TextureManager::Load 0x00845D80); the atlas is the
        // object's mml_tLightmap.
        let lightmap = if atlas.is_empty() {
            None
        } else {
            self.object_image(object, "mml_tlightmap", &atlas)
        }
        // Terrain.mat's HighLod smpLightmap default is Default_White.
        .unwrap_or_else(|| self.defaults.white.clone());
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        let numbers = |name: &str| -> Vec<f32> {
            parameter(name)
                .map(|v| v.split_whitespace().filter_map(|n| n.parse().ok()).collect())
                .unwrap_or_default()
        };
        let four = |v: &[f32], from: usize| {
            Vec4::new(
                v.get(from).copied().unwrap_or(0.0),
                v.get(from + 1).copied().unwrap_or(0.0),
                v.get(from + 2).copied().unwrap_or(0.0),
                v.get(from + 3).copied().unwrap_or(0.0),
            )
        };
        let scales = numbers("mml_muvscalevalues");
        let tint_add = four(&numbers("mml_vtintaddvalue"), 0);
        let mut params = crate::render::material::DaoTerrainParams {
            lightmap_offset_scale: Vec4::from_array(place),
            // No ambient light: the ambient (g_vLightParams[4], Terrain1.vsh's c4 added to mml_vTintAddValue) is chosen
            // only for an object whose owner's flags hold 0x10000 (ChooseLightsOf 0x004654E0 passes it to ChooseForLevel
            // 0x00464310, which chooses the ambient group only then), and every terrain draw of the unmodified game has
            // it 0 (the Fade's, frame_capture 2026-10-23, #206: the room layouts' (0.24, 0.29, 0.18) on its props alone).
            ambient: tint_add.truncate().extend(1.0),
            // Terrain2.vsh's v1 is c4 + mml_vTintAddValue, added after the lightmap (c4 is 0, below).
            specular: {
                let colours = numbers("mml_vspecularcolor");
                std::array::from_fn(|i| four(&colours, i * 4))
            },
            model: Vec4::new(
                paragon_core::rendering::material_instance::TerrainModel::of(&object.pixel_shader)
                    .map_or(0.0, |m| m as u32 as f32),
                0.0,
                0.0,
                0.0,
            ),
            palette_dimensions: four(&numbers("mml_vpalette_dimensions"), 0),
            palette_parameters: four(&numbers("mml_vpalette_parameters"), 0),
            uv_scale: [four(&scales, 0), four(&scales, 4)],
            ..default()
        };
        if let Some((direction, colour)) = self.look.sun {
            params.sun_direction = bevy_space(direction).normalize_or_zero().extend(1.0);
            params.sun_color = colour.extend(1.0);
        }
        if let Some((colour, intensity, cap)) = self.look.fog {
            params.fog_colour = colour.extend(intensity * intensity);
            params.fog = Vec4::new(1.0 - cap, 1.0, 0.0, 0.0);
        }
        let reflection = self.probe_cube(lighting);
        let handle = self.terrains.add(crate::render::material::DaoTerrain {
            params,
            palette,
            lightmap,
            mask_v,
            mask_a,
            mask_a2,
            normal_palette,
            reflection,
            state: object.draw,
        });
        self.cache.terrains.insert(cache_key, handle.clone());
        handle
    }

    /// The distant scenery (Vista3.psh, `shaders/dao_vista.wesl`): the object's diffuse picture and the part's lightmap,
    /// the area's sun and fog, Vista3.vsh's ambient from the object's tint.
    fn vista_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        part: Option<&LightmapPart>,
    ) -> Handle<crate::render::material::DaoVista> {
        let atlas = part.map_or(String::new(), |part| part.atlas.to_ascii_lowercase());
        let cache_key = format!("{key}|{atlas}");
        if let Some(found) = self.cache.vistas.get(&cache_key) {
            return found.clone();
        }
        let missing = self.defaults.missing.clone();
        // Vista.mat's sampler for it is smpLowLodDiffuse, the parameter mml_tDiffuse (Default_Missing), as its
        // mml_tLightmap's default is.
        let diffuse = ["mml_tdiffuse", "lowlodmap"]
            .into_iter()
            .find_map(|slot| Some((slot, object.texture(slot)?)))
            .and_then(|(slot, name)| self.object_image(object, slot, name))
            .unwrap_or_else(|| missing.clone());
        // Vista3.vsh passes the UV unchanged to both maps and reads no mml_vLightmapOffsetAndScale: the lightmap is the
        // object's own whole texture (mml_tLightmap, `lm<level>_v_0`, as lgt603d_v_0.mao names it, read 2026-10-23);
        // the part's atlas only where an object names none. Either is the parameter mml_tLightmap, under its sampler.
        let lightmap = if let Some(name) = object.texture("mml_tlightmap") {
            self.object_image(object, "mml_tlightmap", name)
        } else if atlas.is_empty() {
            None
        } else {
            self.image_or_none(&atlas, false, object.sampler("mml_tlightmap"))
        }
        .unwrap_or(missing);
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        let tint_add = parameter("mml_vtintaddvalue").and_then(vector).unwrap_or(Vec4::ZERO);
        let mut params = crate::render::material::DaoVistaParams {
            // g_vLightParams[4] is 0 as on every Static1 and Terrain1 draw: the ambient group is chosen only for an object whose
            // owner's flags hold 0x10000 (`ChooseLightsOf` 0x004654E0, the test at 0x00465533), which `CreateMaterialInstance`
            // sets for the prop category alone, and a vista's category sets 0x800 (Vista.mat: RenderClass "Opaque, Vista");
            // not captured for a vista.
            ambient: tint_add.truncate().extend(1.0),
            opacity: Vec4::new(
                parameter("mml_fopacitymultiplier")
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(1.0),
                0.0,
                0.0,
                0.0,
            ),
            ..default()
        };
        if let Some((direction, colour)) = self.look.sun {
            params.sun_direction = bevy_space(direction).normalize_or_zero().extend(1.0);
            params.sun_color = colour.extend(1.0);
        }
        if let Some((colour, intensity, cap)) = self.look.fog {
            params.fog_colour = colour.extend(intensity * intensity);
            params.fog = Vec4::new(1.0 - cap, 1.0, 0.0, 0.0);
        }
        let handle = self.vistas.add(crate::render::material::DaoVista {
            params,
            diffuse,
            lightmap,
            state: object.draw,
        });
        self.cache.vistas.insert(cache_key, handle.clone());
        handle
    }

    /// A distortion surface (DADistortionMask.mat's Default semantic: DistortionGeom.vsh with DistortionGeom.psh,
    /// `shaders/dao_distortion.wesl` with `geometry` set): the surface draws the frame behind it offset by its normal
    /// map. Its parameters over DistortionParams' defaults (magnitude 5, invert 1, fade 50, fade multiplier 0).
    fn distortion_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
    ) -> Handle<crate::render::material::DaoDistortion> {
        if let Some(found) = self.cache.distortions.get(key) {
            return found.clone();
        }
        let number = |name: &str, default: f32| {
            object
                .parameters
                .get(name)
                .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
                .unwrap_or(default)
        };
        let missing = self.defaults.missing.clone();
        let normal = object
            .texture("mml_tdistortion")
            .and_then(|name| self.object_image(object, "mml_tdistortion", name))
            .unwrap_or(missing);
        let modifiers = object
            .texture("mml_tdistortionmodifiers")
            .and_then(|name| self.object_image(object, "mml_tdistortionmodifiers", name))
            .unwrap_or_else(|| self.defaults.white.clone());
        let handle = self.distortions.add(crate::render::material::DaoDistortion {
            params: crate::render::material::DaoDistortionParams {
                params: Vec4::new(
                    number("mml_fdistortion_magnitude", 5.0),
                    number("mml_fdistortion_invert", 1.0),
                    number("mml_fdistortion_fade_distance", 50.0).max(1e-3),
                    number("mml_fdistortion_fade_multiplier", 0.0),
                ),
                contact_sheet: Vec4::ZERO,
            },
            distortion: normal,
            modifiers,
            geometry: true,
        });
        self.cache.distortions.insert(key.to_owned(), handle.clone());
        handle
    }

    /// The distortion pass of a material object whose definition draws one after its surface (DistortionMaskDiffuse.mat:
    /// the surface with Pass 0, then DistortionGeom over it with Pass 1), if it has one.
    fn distortion_over(&mut self, name: &str) -> Option<Handle<crate::render::material::DaoDistortion>> {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key)?;
        object.distortion_pass.then(|| self.distortion_material(&key, &object))
    }

    /// A sky dome's sky (Sky.psh, `shaders/dao_sky.wesl`): the area's sky constants and the
    /// object's celestial disc.
    fn sky_material(&mut self, key: &str, object: &MaterialObject) -> Handle<crate::render::material::DaoSky> {
        if let Some(found) = self.cache.skies.get(key) {
            return found.clone();
        }
        // Sky.sta: smpCelestialBody is TEXADD_BORDER, border colour 0 (transparent black), so nothing of the disc lies past
        // its picture (main.rs asks the device for wgpu's border addressing).
        let disc = object
            .texture("celestialbody")
            .and_then(|name| self.object_image(object, "celestialbody", name))
            // Sky.mat's CelestialBody default is DefaultMoon (defaultmoon.dds, textures.erf).
            .or_else(|| self.object_image(object, "celestialbody", "defaultmoon"))
            .unwrap_or_else(|| self.defaults.black.clone());
        let params = self.look.sky.unwrap_or_default();
        let handle = self.skies.add(crate::render::material::DaoSky {
            params,
            disc,
            state: object.draw,
        });
        self.cache.skies.insert(key.to_owned(), handle.clone());
        handle
    }

    /// A sky dome's clouds (Clouds.psh, `shaders/dao_clouds.wesl`): the area's clouds and sky, the
    /// object's three textures and opacity.
    fn clouds_material(&mut self, key: &str, object: &MaterialObject) -> Handle<crate::render::material::DaoClouds> {
        if let Some(found) = self.cache.clouds.get(key) {
            return found.clone();
        }
        let texture = |slot: &str, this: &mut Self| {
            object
                .texture(slot)
                .and_then(|name| this.object_image(object, slot, name))
                .unwrap_or_else(|| this.defaults.black.clone())
        };
        let texture_a = texture("skytexturea", self);
        let texture_b = texture("skytextureb", self);
        let perlin = texture("perlinnoise", self);
        let opacity = object
            .parameters
            .get("mml_fopacitymultiplier")
            .and_then(|v| v.split_whitespace().next()?.parse().ok())
            .unwrap_or(1.0);
        let mut params = self.look.clouds.unwrap_or_default();
        params.opacity.x = opacity;
        let order = self.order(object);
        let state = object.draw;
        let handle = self.clouds.add(crate::render::material::DaoClouds {
            params,
            texture_a,
            texture_b,
            perlin,
            order,
            state,
        });
        self.cache.clouds.insert(key.to_owned(), handle.clone());
        handle
    }

    /// The pipeline settings of a material object's pass state (`render::state::draw`): its `.sta` over DefaultState.sta,
    /// or Direct3D's defaults where the install has no such file.
    fn pass_state(&mut self, file: &str) -> crate::render::state::Draw {
        let state = self.definitions.state(file).unwrap_or_else(|| {
            self.cache.missing.push(format!("{file}: no render state file"));
            daolib_sys::RenderState {
                device: [None; daolib_sys::STATE_COUNT],
                samplers: [[None; daolib_sys::SAMPLER_STATE_COUNT]; daolib_sys::SAMPLER_STAGES],
            }
        });
        crate::render::state::draw(&state)
    }

    /// The bias of the draw-order program's group a material object is in (`order_bias`).
    fn order(&self, object: &MaterialObject) -> f32 {
        paragon_core::rendering::material_instance::order_bias(
            &self.definitions.draw_groups(),
            self.definitions.draw_group(&object.material, &object.semantic),
        )
    }

    /// A water plane (Water0.psh and Water0NoSpec.psh, `shaders/dao_water.wesl`): the object's
    /// water parameters, the area's sun, fog and sky, the nearest probe's cube. No ambient light,
    /// here or for flowing water: their shaders' constant tables stop at g_vLightParams[3] (Water0.vsh
    /// c16-c18, Water0.psh and WaterFlowing0.psh c0-c3, only c2 and c3 read), and the game's draws set
    /// no more (frame captures at Redcliffe's lake and waterfall, 2026-10-23, #25); the colour at the
    /// same camera matches the game's to the level over the lake.
    fn water_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::DaoWater> {
        let cache_key = format!("{key}/{:?}", lighting.probe);
        if let Some(found) = self.cache.waters.get(&cache_key) {
            return found.clone();
        }
        let array = |name: &str, count: usize| -> Vec<Vec4> {
            let numbers: Vec<f32> = object
                .parameters
                .get(name)
                .map(|v| v.split_whitespace().filter_map(|s| s.parse().ok()).collect())
                .unwrap_or_default();
            (0..count)
                .map(|i| {
                    let at = |j: usize| numbers.get(i * 4 + j).copied().unwrap_or(0.0);
                    Vec4::new(at(0), at(1), at(2), at(3))
                })
                .collect()
        };
        let vsh = array("mat_vvshwaterparams", 3);
        let psh = array("mat_vpshwaterparams", 2);
        let sky = self.look.water_sky.params;
        let mut params = crate::render::material::DaoWaterParams {
            sky: [sky[0], sky[1], sky[2], sky[3]],
            vsh: [vsh[0], vsh[1], vsh[2]],
            psh: [psh[0], psh[1]],
            vertex_colour: Vec4::new(0.0, 0.0, 0.0, 1.0),
            variant: Vec4::new(f32::from(object.pixel_shader == "water0.psh"), 0.0, 0.0, 0.0),
            // mml_vWaterFogParams, the area's (area_look): none where the level has no fog.
            water_fog: Vec4::new(0.0, 1.0, 0.0, 0.0),
            ..default()
        };
        if let Some((direction, colour)) = self.look.sun {
            params.sun_direction = direction.normalize_or_zero().extend(1.0);
            params.sun_color = colour.extend(1.0);
        }
        if let Some((colour, _, _)) = self.look.fog {
            params.fog_colour = colour.extend(1.0);
            params.water_fog = self.look.water_fog;
        }
        let normal_map = object
            .texture("mat_tnormalmap")
            .and_then(|name| self.object_image(object, "mat_tnormalmap", name))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let reflection = self.probe_cube(lighting);
        let order = self.order(object);
        let state = object.draw;
        let handle = self.waters.add(crate::render::material::DaoWater {
            params,
            normal_map,
            reflection,
            order,
            state,
        });
        self.cache.waters.insert(cache_key, handle.clone());
        handle
    }

    /// `count` vectors of four of a material object's array parameter.
    fn vectors(object: &MaterialObject, name: &str, count: usize) -> Vec<Vec4> {
        let numbers: Vec<f32> = object
            .parameters
            .get(name)
            .map(|v| v.split_whitespace().filter_map(|s| s.parse().ok()).collect())
            .unwrap_or_default();
        (0..count)
            .map(|i| {
                let at = |j: usize| numbers.get(i * 4 + j).copied().unwrap_or(0.0);
                Vec4::new(at(0), at(1), at(2), at(3))
            })
            .collect()
    }

    /// Flowing water (WaterFlowing0.psh, `shaders/dao_flowing_water.wesl`): the object's water
    /// parameters (mat_*, and the mml_* the object carries), the area's sun and fog, the nearest
    /// probe's cube.
    fn flowing_water_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::DaoFlowingWater> {
        let cache_key = format!("{key}/{:?}", lighting.probe);
        if let Some(found) = self.cache.flows.get(&cache_key) {
            return found.clone();
        }
        let vsh = Self::vectors(object, "mat_vvshwaterparams", 3);
        let psh = Self::vectors(object, "mat_vpshwaterparams", 2);
        let diffuse = Self::vectors(object, "mml_vvshwaterdiffuseparams", 2);
        let mask = Self::vectors(object, "mml_vvshwateralphamaskparams", 1);
        let mut params = crate::render::material::DaoFlowingWaterParams {
            vsh: [vsh[0], vsh[1], vsh[2]],
            psh: [psh[0], psh[1]],
            diffuse: [diffuse[0], diffuse[1]],
            mask: mask[0],
            vertex_colour: Vec4::new(0.0, 0.0, 0.0, 1.0),
            water_fog: Vec4::new(0.0, 1.0, 0.0, 0.0),
            ..default()
        };
        if let Some((direction, colour)) = self.look.sun {
            params.sun_direction = direction.normalize_or_zero().extend(1.0);
            params.sun_color = colour.extend(1.0);
        }
        if let Some((colour, _, _)) = self.look.fog {
            params.fog_colour = colour.extend(1.0);
            params.water_fog = self.look.water_fog;
        }
        let normal_map = object
            .texture("mat_tnormalmap")
            .and_then(|name| self.object_image(object, "mat_tnormalmap", name))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let decal = object
            .texture("mml_tdecal")
            .and_then(|name| self.object_image(object, "mml_tdecal", name))
            .unwrap_or_else(|| self.defaults.missing.clone());
        // Water.mat's mml_tWaterMask default is Default_White.
        let water_mask = object
            .texture("mml_twatermask")
            .and_then(|name| self.object_image(object, "mml_twatermask", name))
            .unwrap_or_else(|| self.defaults.white.clone());
        let reflection = self.probe_cube(lighting);
        let order = self.order(object);
        let handle = self.flows.add(crate::render::material::DaoFlowingWater {
            params,
            normal_map,
            reflection,
            decal,
            water_mask,
            order,
            state: object.draw,
        });
        self.cache.flows.insert(cache_key, handle.clone());
        handle
    }

    /// Lava (Lava0.psh, `shaders/dao_lava.wesl`): the object's mml_* parameters and its two textures.
    fn lava_material(&mut self, key: &str, object: &MaterialObject) -> Handle<crate::render::material::DaoLava> {
        if let Some(found) = self.cache.lavas.get(key) {
            return found.clone();
        }
        let number = |name: &str, or: f32| -> f32 {
            object
                .parameters
                .get(name)
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
                .unwrap_or(or)
        };
        let params = crate::render::material::DaoLavaParams {
            tint: Self::vectors(object, "mml_vlavatint", 1)[0],
            lava: Vec4::new(
                number("mml_flavabrightness", 1.0),
                number("mml_flavacontrast", 1.0),
                0.0,
                0.0,
            ),
            scroll: Self::vectors(object, "mml_vuvscrollspeed", 1)[0],
            mask_scroll: Self::vectors(object, "mml_vmaskuvscrollspeed", 1)[0],
            vertex_colour: Vec4::new(0.0, 0.0, 0.0, 1.0),
        };
        let decal = object
            .texture("mml_tdiffuse")
            .and_then(|name| self.object_image(object, "mml_tdiffuse", name))
            .unwrap_or_else(|| self.defaults.missing.clone());
        let noise = object
            .texture("mml_tnoise")
            .and_then(|name| self.object_image(object, "mml_tnoise", name))
            .unwrap_or_else(|| self.defaults.missing.clone());
        let handle = self.lavas.add(crate::render::material::DaoLava {
            params,
            decal,
            noise,
            state: object.draw,
        });
        self.cache.lavas.insert(key.to_owned(), handle.clone());
        handle
    }

    /// For a hair card's material (Hair0.psh, drawn first as HairAlpha.mat's pass 1, the depth of its solid core), the
    /// materials of its passes 2 to 4, each the same shader and values under its own state (HairAlphaPass2.sta: colour
    /// where the depth is equal, no write; Pass3: the back faces blended, no write; Pass4: the front faces blended, depth
    /// written), drawn in that order: pass 2 after the opaque phase (`after_opaque`), and the sort key one metre a pass.
    /// A child entity draws each (the caller).
    fn hair_passes(
        &mut self,
        core: &Handle<crate::render::material::DaoCharacter>,
        later: &[crate::render::state::Draw],
    ) -> Vec<Handle<crate::render::material::DaoCharacter>> {
        let Some(first) = self.characters.get(core).cloned() else {
            return Vec::new();
        };
        if first.params.variant.x != f32::from(paragon_core::rendering::material_instance::HAIR_VARIANT) {
            return Vec::new();
        }
        later
            .iter()
            .enumerate()
            .map(|(at, state)| {
                let mut pass = first.clone();
                pass.state = *state;
                pass.params.alpha_test = crate::render::state::AlphaTest::uniform(state.alpha_test);
                pass.order = first.order + (at + 1) as f32;
                pass.after_opaque = at == 0;
                self.characters.add(pass)
            })
            .collect()
    }

    /// A material that draws nothing, for a family left out (the clouds).
    fn nothing_material(&mut self) -> Handle<StandardMaterial> {
        if let Some(found) = self.cache.standard.get("|nothing") {
            return found.clone();
        }
        let handle = self.standard.add(StandardMaterial {
            base_color: Color::NONE,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        self.cache.standard.insert("|nothing".to_owned(), handle.clone());
        handle
    }

    /// A stand-in for a family not yet ported: Bevy's StandardMaterial with the diffuse texture,
    /// alpha tested where the definition's name says so. A terrain tile's ground (Terrain.mat,
    /// painted from a palette by masks in the game's shader, not ported yet) has no diffuse: its
    /// picture from far off (LowLodMap) stands in, its colours right and its detail blurred.
    fn standard_material(&mut self, key: &str, object: Option<&MaterialObject>) -> Handle<StandardMaterial> {
        if let Some(found) = self.cache.standard.get(key) {
            return found.clone();
        }
        // The vanilla camera holds the game's gamma values (frame_space.rs), which Bevy's lighting would
        // write as linear ones: unlit, over the texture as stored, it shows the picture as it is.
        let mut material = StandardMaterial {
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        match object {
            Some(object) => {
                if object.is_cut_out() {
                    material.alpha_mode = AlphaMode::Mask(0.5);
                }
                let diffuse = ["mml_tdiffuse", "lowlodmap"]
                    .into_iter()
                    .find_map(|slot| Some((slot, object.texture(slot)?)));
                if let Some((slot, diffuse)) = diffuse {
                    material.base_color_texture = self.object_image(object, slot, diffuse);
                }
            }
            None => material.base_color = Color::srgb(1.0, 0.0, 1.0),
        }
        let handle = self.standard.add(material);
        self.cache.standard.insert(key.to_owned(), handle.clone());
        handle
    }
}

/// Unsigned normalised D3DDECLTYPEs, which the core gives in [0, 1]: D3DCOLOR, UBYTE4N, USHORT2N, USHORT4N.
/// The material object the game takes for a name it does not find: the global 0x00C30918, set to
/// "Default_Miss01.mao" (0x00AF2B98) by the static init at 0x00ACF000, which the load at 0x004F78E0 asks again for
/// (0x004F6F30 gives it) when the name's own is not found by 0x004F72D0.
const MISSING_OBJECT: &str = "default_miss01";

/// The loader's material objects, held by their key (the name in lower case without ".mao").
fn object_key(name: &str) -> String {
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

/// The EnvModelCutAwayOverride for which a room's model creation calls `Object::SetEnvModelCutAwayOverride` with false
/// (0x0053A73D): none of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_NONE: u8 = 1;
/// The EnvModelCutAwayOverride for which it calls it with true (0x0053A745): all of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_ALL: u8 = 2;

/// The sampler a pass gives each texture its pixel shader samples, by the parameter's name in lower case (the shim's
/// `TextureSampler`); none for a pass that is not there.
fn texture_samplers(pass: Option<&daolib_sys::Pass>) -> HashMap<String, Sampler> {
    pass.into_iter()
        .flat_map(|p| &p.parameters)
        .filter_map(|p| Some((p.name.to_ascii_lowercase(), p.sampler?)))
        .map(|(name, sampler)| (name, Sampler::of(&sampler.states)))
        .collect()
}

/// The sampler of a picture as Bevy's `Image` holds it (render/state.rs's [`Sampler`]: in Bevy the sampler belongs to
/// the `Image`, so it is part of the loader's key for a picture).
fn picture_sampler(sampler: Sampler) -> ImageSampler {
    ImageSampler::Descriptor(sampler.descriptor())
}

/// A texture of the game's (`<name>.dds`), decoded as sRGB for Bevy's own materials, or as stored
/// for the game's shaders, which work in gamma space; tiling, linear (DefaultState.sta's stages).
pub fn read_image(install: &Index, file: &str, srgb: bool) -> Result<Image, String> {
    read_image_sampled(install, file, srgb, Sampler::LINEAR_WRAP)
}

/// [`read_image`] with the sampler its pass gives it.
fn read_image_sampled(install: &Index, file: &str, srgb: bool, sampler: Sampler) -> Result<Image, String> {
    let _phase = daolib_sys::profile::phase("read_image (Bevy dds decode)");
    let bytes = install.read(file).map_err(|e| e.to_string())?;
    if let Some(volume) = read_volume(&bytes) {
        return Ok(volume);
    }
    // A plain 16 bits a pixel (A4R4G4B4: the creatures' tint masks, the hair cards'
    // packed texture; 10,606 of the install's) through core's decoder: Bevy's DDS reading of
    // it gives the channels in another order, which turned the hair's cover (its blue) to
    // nothing. So too a plain 24 (R8G8B8, 48 of them: default_gray50, water_bump_h), which wgpu
    // has no format for; the game widens it to 4 bytes (the table at 0x00B2B3E0).
    let plain_bits = (bytes.len() > 92).then(|| u32::from_le_bytes([bytes[88], bytes[89], bytes[90], bytes[91]]));
    let plain =
        matches!(plain_bits, Some(16 | 24)) && u32::from_le_bytes([bytes[84], bytes[85], bytes[86], bytes[87]]) == 0;
    if plain && let Ok(picture) = daolib_sys::Picture::decode(&bytes, false) {
        use bevy::render::render_resource::TextureFormat;
        let format = if srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        };
        let mut image = convert::with_mips(&picture, format, |_| {});
        image.sampler = picture_sampler(sampler);
        return Ok(image);
    }
    // By the file's own extension: TextureManager::Load 0x00845D80 takes a .tga, .png or .jpg where there is no .dds.
    let extension = file.rsplit_once('.').map_or("dds", |(_, extension)| extension);
    Image::from_buffer(
        &bytes,
        ImageType::Extension(extension),
        CompressedImageFormats::BC,
        srgb,
        // The pass's sampler: most of the game's textures tile (a wall's coordinates run from -4.9 to 3.75), as its
        // states' samplers wrap; Bevy's linear sampler clamps at the edge, which smears the last texel across.
        picture_sampler(sampler),
        RenderAssetUsages::RENDER_WORLD,
    )
    .map_err(|e| e.to_string())
}

/// A volume texture (a DDS with the volume cap, `DDSCAPS2_VOLUME`) of one 8-bit channel with no mips, as `gore_default.dds` is
/// (512 x 512 x 4, L8): the slices one after the other, read as stored. Bevy's DDS reading has no 8-bit luminance; none of the
/// install's other volumes is read. Its sampler, smpGore, is named in the states of every material that has it (49 of the
/// install's states.erf `.sta`s, e.g. Weapon.sta, Character.sta): linear in min, mag and mip, wrap in U and V, clamp in W.
fn read_volume(bytes: &[u8]) -> Option<Image> {
    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if bytes.get(..4)? != b"DDS " || word(112)? & 0x0020_0000 == 0 {
        return None;
    }
    let (height, width, depth) = (word(12)?, word(16)?, word(24)?);
    // The pixel format: luminance (0x20000), 8 bits.
    if word(80)? & 0x0002_0000 == 0 || word(88)? != 8 {
        return None;
    }
    let size = usize::try_from(width * height * depth).ok()?;
    let data = bytes.get(128..128 + size)?.to_vec();
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: depth,
        },
        TextureDimension::D3,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::ClampToEdge,
        ..ImageSamplerDescriptor::linear()
    });
    Some(image)
}

fn unsigned_normalised(format: Option<u8>) -> bool {
    matches!(format, Some(4 | 8 | 11 | 12))
}

/// A direction element of a chunk (normal, tangent, binormal) for each vertex, of length 1.
fn directions(file: &daolib_sys::Mesh, chunk: u32, usage: Usage) -> Option<Vec<Vec3>> {
    let remap = unsigned_normalised(file.format(chunk, usage, 0));
    let values = file.floats(chunk, usage, 0)?;
    Some(
        values
            .iter()
            .map(|n| {
                let v = Vec3::new(n[0], n[1], n[2]);
                let v = if remap { v * 2.0 - Vec3::ONE } else { v };
                v.normalize_or(Vec3::Z)
            })
            .collect(),
    )
}

pub(crate) fn build_chunk(file: &daolib_sys::Mesh, chunk: u32, colours: bool) -> Option<(Mesh, Vec3, Vec3)> {
    let _phase = daolib_sys::profile::phase("build_chunk");
    let positions: Vec<[f32; 3]> = file
        .floats(chunk, Usage::Position, 0)?
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let indices = file.indices(chunk).ok()?;
    if positions.is_empty() || indices.is_empty() {
        return None;
    }
    let (low, high) = positions.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| {
        let p = Vec3::from_array(*p);
        (l.min(p), h.max(p))
    });
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.clone())
        .with_inserted_indices(Indices::U32(indices));

    let normals = directions(file, chunk, Usage::Normal);
    match &normals {
        Some(normals) => mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            normals.iter().map(|n| n.to_array()).collect::<Vec<_>>(),
        ),
        None => mesh.compute_smooth_normals(),
    }

    // The game's tangent and binormal (the shader's v3 and v2); Bevy keeps the binormal as the
    // tangent's w, the side of cross(normal, tangent) it lies on.
    let tangents = match (&normals, directions(file, chunk, Usage::Tangent)) {
        (Some(normals), Some(tangents)) => {
            let binormals = directions(file, chunk, Usage::Binormal);
            normals
                .iter()
                .zip(&tangents)
                .enumerate()
                .map(|(i, (n, t))| {
                    let w = binormals
                        .as_ref()
                        .map_or(1.0, |b| if n.cross(*t).dot(b[i]) < 0.0 { -1.0 } else { 1.0 });
                    t.extend(w).to_array()
                })
                .collect::<Vec<_>>()
        }
        // No tangent frame: any tangent at right angles to the normal, the flat normal map
        // making the choice not matter.
        (normals, _) => (0..positions.len())
            .map(|i| {
                let n = normals.as_ref().map_or(Vec3::Z, |n| n[i]);
                n.any_orthonormal_vector().extend(1.0).to_array()
            })
            .collect(),
    };
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);

    // COLOR0, for a water plane only (its shader reads it: rgb the tint, w the shore and depth
    // value, beyond 0..1); Bevy's own materials would multiply the diffuse by it.
    if colours && let Some(colour) = file.floats(chunk, Usage::Color, 0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colour);
    }

    // A skinned chunk's bones: its blend indices count in its mesh node's list of bones used
    // (core's MeshRef::bones_used), which is the order of the joints its SkinnedMesh is given.
    if let (Some(indices), Some(weights)) = (file.blend_indices(chunk), file.floats(chunk, Usage::BlendWeight, 0)) {
        let joints: Vec<[u16; 4]> = indices.iter().map(|j| j.map(|i| i.max(0) as u16)).collect();
        let weights: Vec<[f32; 4]> = weights
            .iter()
            .map(|w| {
                let sum = w[0] + w[1] + w[2] + w[3];
                if sum > 0.0 {
                    w.map(|v| v / sum)
                } else {
                    [1.0, 0.0, 0.0, 0.0]
                }
            })
            .collect();
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            bevy::mesh::VertexAttributeValues::Uint16x4(joints),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, weights);
    }

    let uv = |set: u8| -> Option<Vec<[f32; 2]>> {
        file.floats(chunk, Usage::TexCoord, set)
            .map(|uv| uv.iter().map(|t| [t[0], t[1]]).collect())
    };
    let paint = uv(0);
    // The lightmap's coordinates are the second set, or the only one (core's level::MeshChunk).
    let light = uv(1).or_else(|| paint.clone());
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        paint.unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_1,
        light.unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]),
    );
    Some((mesh, low, high))
}

/// The level's rooms, by name (core's `is_room_file`).
fn room_names(install: &Index, level: &str) -> Vec<String> {
    let level = level.to_ascii_lowercase();
    install
        .names()
        .filter(|name| paragon_core::world::level_files::is_room_file(&level, name))
        .collect()
}

fn quat(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()
}

/// The game's level space (Z up) in Bevy's (Y up): (x, y, z) is (x, z, -y).
fn bevy_space(p: Vec3) -> Vec3 {
    crate::coords::to_bevy(p)
}

/// A level renderable as [`level_choice`] lights it: its bounding sphere and room, its kind (the renderable's slot
/// +0x1C, core's `RENDERABLE_MESH` or `RENDERABLE_CLOTH`) and whether its model's Object has the prop flag
/// (`ObjectLighting::owner_prop`), the last two what `ChooseLightsOf` (0x004654E0) reads.
struct LevelBody {
    centre: Vec3,
    radius: f32,
    room: Option<i32>,
    kind: u32,
    owner_prop: bool,
}

/// The lamps and the probe the engine gives an object whose bounds are a sphere: what its new light state holds after
/// its first `ChooseForLevel` (0x00464310, core's `choose_for_level`), at once as a new state has seen no layout stamp.
/// The lamps are those that reach it, `limits.statics` at most: the level's static list's limit (+0x24, `ApplyQuality`
/// 0x00462210), three above graphics detail 0 and one at it (the captured Static1 draws bind three, b1 to b3; [9] to [12]
/// are the two dynamic lights, an effect's, switched by b0); the probe the best scored of those in its room.
///
/// Chosen once, as the object is drawn: a later frame's choice (afresh where the manager's lights or layout stamp
/// changes, or each frame for an object whose slot +0x78 answers false) is from the same layout lamps and probes for
/// the same bounds, to the same. Its dynamic group is
/// vfx/lights.rs's, its ambient group [`best_ambient`]; the sun share it eases is not kept here, the Static1 material
/// holding the whole sun.
fn level_choice(
    lamps: &[LevelLamp],
    probes: &[LevelProbe],
    light_vis: &HashMap<i32, Vec<i32>>,
    body: LevelBody,
    limits: LightLimits,
) -> (Vec<usize>, Option<usize>) {
    let LevelBody {
        centre,
        radius,
        room,
        kind,
        owner_prop,
    } = body;
    // `ChooseLightsOf` (0x004654E0): a level's mesh or cloth carries no moving flag (a figure's meshes are
    // figure_light.rs's), so it is the level's choice, a prop's where its model's Object has the flag.
    let owner_flags = if owner_prop {
        paragon_core::rendering::light_choice::OWNER_PROP
    } else {
        0
    };
    let Some(paragon_core::rendering::light_choice::LightsChoice::Level { prop }) =
        paragon_core::rendering::light_choice::choose_lights_of(kind, 0, owner_flags)
    else {
        return (Vec::new(), None);
    };
    // Reach = the lamp's radius + the chunk's MeshBoundsSphere radius (unscaled), the room test of the object's room (its
    // slot +0x6C). The visible-light table only filters CanBeOccluded lamps, which no vanilla layout lamp is.
    let statics = crate::render::figure_light::candidates(lamps, light_vis, centre, radius, room);
    let probes = paragon_core::rendering::light_choice::probe_candidates(
        probes.iter().map(|p| (p.at.core(), p.room)),
        |r| light_vis.get(&r).map(Vec::as_slice),
        centre.core(),
        room,
    );
    let mut state = paragon_core::rendering::light_choice::LevelLight::new(limits);
    paragon_core::rendering::light_choice::choose_for_level(
        &mut state,
        Default::default(),
        paragon_core::rendering::light_choice::LevelCandidates {
            statics: &statics,
            probes: &probes,
            ..Default::default()
        },
        paragon_core::rendering::light_choice::LevelSun {
            occludable: false,
            subset: None,
            direction: paragon_core::math::Vec3::ZERO,
            colour: paragon_core::math::Vec3::ZERO,
        },
        true,
        prop,
        0.0,
    );
    let mut chosen: Vec<usize> = state.statics.slots().iter().map(|slot| slot.id).collect();
    chosen.sort_unstable();
    (chosen, state.probes.slots().first().map(|slot| slot.id))
}

/// A room's layout: its lamps, ambient light and probes, in the level's space; and its figures'
/// lights (`fills`): a room's `_lc` layout, the far-off lights of a reach of 1000 m that light
/// figures alone (playerlight1 to 3 in the Circle, MMHNodeLightAffectDomain 1; elgara-agent's
/// notes: the level's lamps never light figures, these do), told apart by that domain (2 the
/// level's; lib-agent-2: amn100d's _lc has a figures' light of 8 m too).
fn room_lights(
    install: &Index,
    room: &Room,
    room_id: Option<i32>,
    lamps: &mut Vec<LevelLamp>,
    fills: &mut Vec<LevelLamp>,
    probes: &mut Vec<LevelProbe>,
) -> Option<Vec3> {
    let (at, turn) = room.transform();
    let room_matrix = Mat4::from_rotation_translation(quat(turn), Vec3::from_array(at));
    let mut ambient = None;
    for placed in room.models().iter().filter(|m| {
        let file = m.file.to_ascii_lowercase();
        file.ends_with("_ll") || file.ends_with("_lc")
    }) {
        let Ok(layout) = install
            .read(&format!("{}.mmh", placed.file))
            .and_then(|b| Layout::parse(&b))
        else {
            continue;
        };
        let matrix = room_matrix
            * Mat4::from_scale_rotation_translation(
                Vec3::splat(placed.scale),
                quat(placed.turn),
                Vec3::from_array(placed.at),
            );
        for lamp in &layout.lamps {
            let at = matrix.transform_point3(Vec3::from_array(lamp.at));
            debug!(
                "{}: lamp {} (domain {}) at {at:?}, colour {:?}, radius {}",
                placed.file, lamp.name, lamp.affect_domain, lamp.colour, lamp.radius
            );
            (if lamp.affect_domain == 1 {
                &mut *fills
            } else {
                &mut *lamps
            })
            .push(LevelLamp::of(lamp, at, room_id));
        }
        // Every probe stays (0x0058E725): an inline list is taken as it is, even all zeros (a cube and a black
        // ambient). A probe without one (the .mtx it names, 0x0055FCB0) is not read yet: no shipped layout has one.
        for probe in &layout.probes {
            probes.push(LevelProbe {
                at: matrix.transform_point3(Vec3::from_array(probe.at)),
                irradiance: probe.irradiance,
                cube: probe.cube.clone(),
                room: room_id,
            });
        }
        ambient = ambient.or(layout.ambient.map(Vec3::from_array));
    }
    ambient
}

/// What a level's layout says of its look: its sun (a terrain level's), its fog (the
/// atmosphere's AtmoFogColor, AtmoFogIntensity and AtmoFogCap, where the intensity is not 0) and its
/// sky and water.
fn area_look(layout: &LevelLayout) -> AreaLook {
    // The sun as the engine's LightManager gives it (core's `ShadowDirection::get_sun`, GetSun 0x004625D0, which
    // `BeginUpdate` 0x00462800 calls each frame; lib-agent-2, #78): a terrain level's direction as stored, SunlightColor
    // on level meshes and SunlightColorChar on figures, black or not. A room level's is black on both, whatever its .arl
    // stores, so it is none here; its way, the manager's shadow way, is shadow.rs's. The figures' fade to 0.1 in a
    // terrain level's rooms that occlude characters (CanBeOccludedChar) is figure_light.rs's.
    let sun_layout = paragon_core::rendering::light::SunLayout::Terrain(paragon_core::rendering::light::LayoutSun {
        direction: layout.sun_direction,
        level_colour: layout.sun_colour,
        // Where the file has no SunlightColorChar (3149, layout +0xC4) it is a copy of SunlightColor (DAOLib dev/EFFECTS.md:1194).
        figure_colour: paragon_core::world::rooms::area_layout_load_sunlight_color_char(
            layout.sun_colour,
            layout.sun_colour_char,
        ),
        occludable: layout.sun_occluded_char == Some(true),
    });
    let (sun, sun_char) = if layout.chunked {
        let (_, got) = paragon_core::rendering::light::ShadowDirection::default().get_sun(&sun_layout);
        let [x, y, z, _] = got.direction;
        let direction = Vec3::new(x, y, z);
        let rgb = |c: [f32; 4]| Vec3::new(c[0], c[1], c[2]);
        (
            Some((direction, rgb(got.level_colour))),
            Some((direction, rgb(got.figure_colour))),
        )
    } else {
        (None, None)
    };
    let fog = match (
        layout.atmosphere("AtmoFogColor"),
        layout.atmosphere("AtmoFogIntensity"),
        layout.atmosphere("AtmoFogCap"),
    ) {
        (Some([r, g, b, ..]), Some([intensity, ..]), cap) if *intensity > 0.0 => Some((
            Vec3::new(*r, *g, *b),
            *intensity,
            cap.and_then(|c| c.first().copied()).unwrap_or(1.0),
        )),
        _ => None,
    };
    // mml_vWaterFogParams (lib-agent-2, 0x005D03A0): AtmoFogWaterIntensity squared and one less
    // AtmoFogWaterCap, each the plain fog's where the file lacks it.
    let first = |name: &str| layout.atmosphere(name).and_then(|v| v.first().copied());
    let water_intensity = first("AtmoFogWaterIntensity")
        .or_else(|| first("AtmoFogIntensity"))
        .unwrap_or(0.0);
    let water_cap = first("AtmoFogWaterCap").or_else(|| first("AtmoFogCap")).unwrap_or(1.0);
    let water_fog = Vec4::new(water_intensity * water_intensity, 1.0 - water_cap, 0.0, 0.0);
    let atmosphere = |name: &str| layout.atmosphere(name).map(<[f32]>::to_vec);
    let water_sky = crate::render::material::sky_params(&atmosphere, Vec3::from_array(layout.sun_direction));
    let sky = (!layout.sky_dome.is_empty()).then(|| {
        let value = |name: &str| layout.atmosphere(name).map(<[f32]>::to_vec);
        crate::render::material::sky_params(&value, Vec3::from_array(layout.sun_direction))
    });
    let clouds = sky.map(|sky| crate::render::material::clouds_params(&atmosphere, sky));
    AreaLook {
        sun,
        sun_char,
        fog,
        sky,
        clouds,
        water_sky,
        water_fog,
    }
}

/// The flicker a lamp has, if it has one (IntensityVariation above 0, 0x0055FC08).
fn lamp_flicker(
    slot: LampSlot,
    lamp: &LevelLamp,
    seed: &mut crate::render::lamp_flicker::RandomWaveSeed,
) -> Option<LampFlicker> {
    LampFlicker::of(slot, lamp.variation, lamp.period, lamp.period_delta, seed)
}

/// The ambient light a flagged object takes, from the level's ambient lights ([`paragon_core::rendering::light_group::best_ambient`],
/// `ChooseForLevel` 0x00464310).
pub(crate) fn best_ambient(lights: impl IntoIterator<Item = Vec3>) -> Option<Vec3> {
    paragon_core::rendering::light_group::best_ambient(lights.into_iter().map(|c| c.to_array())).map(Vec3::from_array)
}

/// PARAGON_AMBIENT="r,g,b": the ambient colour in place of the room layouts' own.
pub fn ambient_override() -> Vec3 {
    std::env::var("PARAGON_AMBIENT")
        .ok()
        .and_then(|s| {
            let v: Vec<f32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
        })
        .unwrap_or(Vec3::ZERO)
}

pub fn spawn_level(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    level: Res<LevelName>,
    defaults: Res<DefaultTextures>,
    mut area: ResMut<AreaLight>,
    mut look: ResMut<AreaLook>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    (mut terrains, mut skies, mut waters, mut bindposes, mut tree_materials, game): (
        ResMut<Assets<crate::render::material::DaoTerrain>>,
        ResMut<Assets<crate::render::material::DaoSky>>,
        ResMut<Assets<crate::render::material::DaoWater>>,
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
        ResMut<Assets<crate::render::material::DaoTree>>,
        Res<GameDir>,
    ),
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
    (mut flows, mut lavas, mut clouds, mut vistas, mut distortions, mut wave_seed): (
        ResMut<Assets<crate::render::material::DaoFlowingWater>>,
        ResMut<Assets<crate::render::material::DaoLava>>,
        ResMut<Assets<crate::render::material::DaoClouds>>,
        ResMut<Assets<crate::render::material::DaoVista>>,
        ResMut<Assets<crate::render::material::DaoDistortion>>,
        ResMut<crate::render::lamp_flicker::RandomWaveSeed>,
    ),
    mut images: ResMut<Assets<Image>>,
    mut bounds: ResMut<LevelBounds>,
    mut clear: ResMut<ClearColor>,
) {
    let started = Instant::now();
    let _phase = daolib_sys::profile::phase("spawn_level (self)");
    // The light manager's lists' limits, set by its constructor (0x00464BE0) through `ApplyQuality` (0x00462210).
    let limits = apply_quality(crate::render::shadow::graphics_detail());
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut meshes,
        standard: &mut standard,
        statics: &mut statics,
        terrains: &mut terrains,
        skies: &mut skies,
        clouds: &mut clouds,
        vistas: &mut vistas,
        distortions: &mut distortions,
        waters: &mut waters,
        flows: &mut flows,
        lavas: &mut lavas,
        characters: &mut characters,
        images: &mut images,
        defaults: &defaults,
        lamps: Vec::new(),
        probes: Vec::new(),
        look: AreaLook::default(),
        cache: Cache::default(),
        pending: Vec::new(),
    };
    // The level's layout: its sun, fog and glow; and its trees.
    let mut level_layout = None;
    let mut area_effects = Vec::new();
    match install
        .0
        .read(&format!("{}.arl", level.0))
        .and_then(|b| LevelLayout::parse(&b))
    {
        Ok(layout) => {
            loader.look = area_look(&layout);
            area_effects = layout.effects.clone();
            // Behind a sky dome, its fog's colour (a stand-in until Sky.mat is ported): the
            // game's sky shader draws the dome at the area's atmosphere alpha (a hundredth out of
            // doors in most levels, the Fade's too) and fogs it to the fog's colour at the horizon,
            // so what shows is mostly what is behind it, the fog's colour.
            if !layout.sky_dome.is_empty()
                && let Some((colour, _, _)) = loader.look.fog
            {
                clear.0 = Color::srgb(colour.x, colour.y, colour.z);
            } else if layout.sky_dome.is_empty() {
                // The game clears to black: what a never-seen room shows (rooms.rs) and what lies past a cave's walls.
                clear.0 = Color::BLACK;
            }
            level_layout = Some(layout);
        }
        Err(e) => warn!("{}.arl: {e}", level.0),
    }
    *look = loader.look;
    // The area's world wind (core's `Wind::load_wind`, `ChunkManager::LoadWind` 0x005C8830): its file's cloth block,
    // which each cloth takes at its first update (render/cloth.rs), replacing the earlier area's.
    let wind_name = level_layout
        .as_ref()
        .map(|l| l.wind.to_ascii_lowercase())
        .unwrap_or_default();
    commands.insert_resource(crate::render::cloth::LevelClothWind(
        paragon_core::rendering::speedtree_wind::Wind::load_wind(&wind_name, |w| {
            install
                .0
                .read(&if w.ends_with(".wnd") {
                    w.to_owned()
                } else {
                    format!("{w}.wnd")
                })
                .ok()
                .and_then(|bytes| daolib_sys::wind_cloth_read(&bytes))
        })
        .map(crate::render::cloth::wind_block),
    ));
    commands.insert_resource(crate::render::frame::AreaFrameEffects(area_effects));
    commands.insert_resource(crate::camera::cutoff::Cutoff::of(level_layout.as_ref()));
    let world = commands
        .spawn((
            Name::new(format!("level {}", level.0)),
            Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            Visibility::default(),
            LevelRoot,
        ))
        .id();

    // The sky dome, drawn by Sky.mat about the eye (sky.rs's follow_eye keeps it there).
    if let Some(dome) = install
        .0
        .read(&format!("{}.arl", level.0))
        .and_then(|b| LevelLayout::parse(&b))
        .ok()
        .map(|l| l.sky_dome)
        .filter(|d| !d.is_empty())
    {
        let entity = commands
            .spawn((
                Name::new(format!("sky {dome}")),
                crate::render::sky::SkyDome,
                Transform::from_scale(Vec3::splat(crate::render::material::SKY_SCALE)),
                Visibility::default(),
                ChildOf(world),
            ))
            .id();
        let lighting = ObjectLighting {
            lamps: Vec::new(),
            ambient: Vec3::ZERO,
            probe: None,
            owner_prop: false,
        };
        let mut own = Assembly::default();
        spawn_model_tree(
            &mut loader,
            &mut commands,
            &mut bindposes,
            entity,
            &dome,
            &lighting,
            None,
            &mut own,
            true,
        );
    }
    let lightmaps = std::env::var_os("PARAGON_NO_LIGHTMAPS").is_none();
    // Each room's number in the layout's room list, by its definition's name (rooms.rs).
    let room_ids: HashMap<String, i32> = install
        .0
        .read(&format!("{}.arl", level.0))
        .and_then(|b| LevelLayout::parse(&b))
        .map(|l| {
            l.rooms
                .into_iter()
                .map(|(id, file)| (file.to_ascii_lowercase(), id))
                .collect()
        })
        .unwrap_or_default();
    let rooms_phase = daolib_sys::profile::phase("rooms read");
    let mut light_vis: HashMap<i32, Vec<i32>> = HashMap::default();
    let mut shadow_rooms = HashMap::default();
    let rooms: Vec<(String, Room)> = room_names(&install.0, &level.0)
        .into_iter()
        .filter_map(|name| {
            match install.0.read(&name).and_then(|bytes| {
                let shadow = crate::render::shadow::dyn_shadow_of(&bytes);
                Room::parse(&bytes).map(|room| (room, shadow))
            }) {
                Ok((room, shadow)) => {
                    if let Some(&id) = room_ids.get(&name.strip_suffix(".rml").unwrap_or(&name).to_ascii_lowercase()) {
                        light_vis.insert(id, room.light_vis());
                        shadow_rooms.extend(shadow.map(|s| (id, s)));
                    }
                    Some((name, room))
                }
                Err(e) => {
                    warn!("{name}: {e}");
                    None
                }
            }
        })
        .collect();

    drop(rooms_phase);
    // Every room's lamps and ambient light first: an object near a room's edge is lit by the next
    // room's lamps as well. A room whose layout has no ambient light takes the level's commonest.
    let mut fills = Vec::new();
    let ambients: Vec<Option<Vec3>> = rooms
        .iter()
        .map(|(name, room)| {
            let id = room_ids
                .get(&name.strip_suffix(".rml").unwrap_or(name).to_ascii_lowercase())
                .copied();
            room_lights(&install.0, room, id, &mut loader.lamps, &mut fills, &mut loader.probes)
        })
        .collect();
    let mut counted: HashMap<[u32; 3], (usize, Vec3)> = HashMap::default();
    for ambient in ambients.iter().flatten() {
        counted
            .entry(ambient.to_array().map(f32::to_bits))
            .or_insert((0, *ambient))
            .0 += 1;
    }
    let commonest = counted.values().max_by_key(|(n, _)| *n).map_or(Vec3::ZERO, |(_, a)| *a);
    let override_ambient = std::env::var_os("PARAGON_AMBIENT").is_some();
    // What a flagged object's ambient group holds: the level's one best ambient light (below), whatever its room.
    let prop_ambient = if override_ambient {
        area.ambient
    } else {
        best_ambient(ambients.iter().flatten().copied()).unwrap_or(Vec3::ZERO)
    };
    info!("level ambient (the commonest of the room layouts'): {commonest:?}");
    if !override_ambient {
        area.ambient = commonest;
    }
    if let Some((direction, _)) = loader.look.sun {
        // PARAGON_NO_SUN_SHADOWS: none, for comparing.
        if std::env::var_os("PARAGON_NO_SUN_SHADOWS").is_none() {
            commands.spawn((crate::render::shadow::vanilla_sun(direction), ChildOf(world)));
        }
    } else if !level_layout.as_ref().is_some_and(|l| l.chunked)
        && shadow_rooms.values().any(|s| s.enabled)
        && std::env::var_os("PARAGON_NO_SUN_SHADOWS").is_none()
    {
        // A room level has no sun, and its shadows follow a room's dynamic shadow (`steer_sun`): the sun that casts them
        // starts straight down (LightManagerDefault's +0xC0..+0xC8, written -UnitZ by its constructor at 0x00464CF8..0x00464D00 and
        // handed out by `GetShadowDirection` 0x00462290; `ShadowMaps::Update` 0x00453900 falls back to (0, 0, -1) too, 0x004539A7).
        // The maps' own gates are that Update's: a camera (0x0045392D) and bits 1 and 2 of the flags at 0x00C1E7E4 (0x00453935,
        // 0x0045393D; the options' `Quality`, shadow.rs).
        commands.spawn((crate::render::shadow::vanilla_sun(Vec3::NEG_Z), ChildOf(world)));
    }
    // A lamp with an IntensityVariation above 0 flickers (render/lamp_flicker.rs): its entity holds the one factor the
    // shaders' registers read.
    for (i, lamp) in loader.lamps.iter().enumerate() {
        if let Some(flicker) = lamp_flicker(LampSlot::Lamp(i), lamp, &mut wave_seed) {
            commands.spawn((
                Name::new(format!("lamp {}", lamp.name)),
                Transform::from_translation(lamp.at),
                flicker,
                ChildOf(world),
            ));
        }
    }
    for (i, fill) in fills.iter().enumerate() {
        if let Some(flicker) = lamp_flicker(LampSlot::Fill(i), fill, &mut wave_seed) {
            commands.spawn((Name::new(format!("fill {}", fill.name)), flicker, ChildOf(world)));
        }
    }
    let (mut placed_count, mut drawn, mut ported) = (0usize, 0usize, 0usize);
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    // The rooms' animation trees, each read once for the models' default animations (room_anim.rs).
    let mut room_trees = crate::world::room_anim::RoomTrees::default();
    for (room_name, room) in &rooms {
        let (at, turn) = room.transform();
        let room_matrix = Mat4::from_rotation_translation(quat(turn), Vec3::from_array(at));
        let room_id = room_ids
            .get(
                room_name
                    .strip_suffix(".rml")
                    .unwrap_or(room_name)
                    .to_ascii_lowercase()
                    .as_str(),
            )
            .copied();
        let room_entity = commands
            .spawn((
                Name::new(room_name.clone()),
                Transform {
                    translation: Vec3::from_array(at),
                    rotation: quat(turn),
                    ..default()
                },
                Visibility::default(),
                ChildOf(world),
            ))
            .id();
        if let Some(id) = room_id {
            commands.entity(room_entity).insert(crate::world::rooms::RoomNode(id));
        }

        let models = {
            let _phase = daolib_sys::profile::phase("room.models() (shim)");
            room.models()
        };
        for placed in &models {
            placed_count += 1;
            // As core's level::InLevel places it, then into Bevy's space: (x, y, z) is (x, z, -y).
            let p = quat(turn) * Vec3::from_array(placed.at) + Vec3::from_array(at);
            let p = Vec3::new(p.x, p.z, -p.y);
            (low, high) = (low.min(p), high.max(p));
        }
        // The records that get a model object, in the list's order (0x005CEA80).
        let made = paragon_core::world::level_files::load_rml(models, |p| p.file.as_str(), |p| loader.model(&p.file));
        for (placed, model) in made {
            let placed_entity = commands
                .spawn((
                    Name::new(placed.file.clone()),
                    Transform {
                        translation: Vec3::from_array(placed.at),
                        rotation: quat(placed.turn),
                        scale: Vec3::splat(placed.scale),
                    },
                    Visibility::default(),
                    ChildOf(room_entity),
                ))
                .id();
            // For a scale other than 1 the game's world bounding sphere (core's `get_world_bounding_sphere`, 0x00545540)
            // takes the stored box, already scaled by SetUniformScale (0x00545330), through the scale again, so its centre
            // is scaled twice and its radius once (an exe fault, read only by culling); Bevy's culling is its own.
            let placed_matrix = room_matrix
                * Mat4::from_scale_rotation_translation(
                    Vec3::splat(placed.scale),
                    quat(placed.turn),
                    Vec3::from_array(placed.at),
                );
            let (mesh_file, nodes) = {
                let _phase = daolib_sys::profile::phase("model.nodes() (shim)");
                (model.mesh_file(), model.nodes())
            };
            // The room model's EnvModelCutAwayOverride overrides its meshes' MMHMeshCutAway: room model creation
            // (0x0053A510, 0x0053A737..0x0053A755) calls slot 0x148 (0x00546650) with false for 1 and true for
            // 2, which sets every mesh's cut-away byte (+0x1C9) and the Object's flag bit 8; 0 leaves each mesh its own
            // and the flag clear (DAOLib dev/CAMERA.md).
            let mut cut_aways: Vec<Option<bool>> = nodes.iter().map(|n| n.mesh.as_ref().map(|m| m.cut_away)).collect();
            let mut emitters_cut_away = false;
            if let Some(over) = match placed.cut_away_override {
                ENV_MODEL_CUT_AWAY_NONE => Some(false),
                ENV_MODEL_CUT_AWAY_ALL => Some(true),
                _ => None,
            } {
                paragon_core::camera::set_env_model_cut_away_override(over, &mut cut_aways, &mut emitters_cut_away);
            }
            // The engine's .rml loop has no filter on the model's kind (0x005CEA80): any placed model whose
            // hierarchy has emitters plays them (vfx.rs skips the rest). Not ported: the loop's second list, the
            // .rml's EnvScatterInstanceList (3365, read by World::ReadScatterObject 0x00A288E0 after the 3050 models),
            // which is empty in all 3,526 shipped .rml (dev/exe_ledger.csv, 0x00A288E0).
            commands.entity(placed_entity).insert(crate::render::vfx::RoomEffect {
                model: placed.file.clone(),
                scale: placed.scale,
                params: placed.user_params.clone(),
                cut_away: emitters_cut_away,
            });
            // The placed model's Object is flagged 0x10000 by any prop-class mesh (`ObjectLighting::owner_prop`).
            let owner_prop = loader.owner_prop(&nodes);
            // Its default animation: its nodes are driven by a player on the placed model's entity.
            let room_animation = crate::world::room_anim::animation_of(&install.0, &placed, &mut room_trees);
            if let Some(found) = &room_animation {
                commands
                    .entity(placed_entity)
                    .insert(crate::world::room_anim::RoomAnimation {
                        clip: found.clip.clone(),
                        speed: found.speed,
                        looping: !found.no_loop,
                        rest: nodes
                            .iter()
                            .map(|n| (n.name.to_ascii_lowercase(), Vec3::from_array(n.translation)))
                            .collect(),
                    });
            }
            let mut entities: Vec<Entity> = Vec::with_capacity(nodes.len());
            // Each node's place in the level, its parents' composed, for the lamps it is given.
            let mut matrices: Vec<Mat4> = Vec::with_capacity(nodes.len());
            let told = variant_told(&placed, &nodes);
            for ((node, cut_away), &variant_told) in nodes.iter().zip(&cut_aways).zip(&told) {
                // The mesh node's cut-away byte, after the override.
                let cut_away = *cut_away == Some(true);
                let local = Mat4::from_scale_rotation_translation(
                    Vec3::splat(node.scale),
                    quat(node.rotation),
                    Vec3::from_array(node.translation),
                );
                let matrix = node
                    .parent
                    .and_then(|p| matrices.get(p).copied())
                    .unwrap_or(placed_matrix)
                    * local;
                matrices.push(matrix);
                let parent = node
                    .parent
                    .and_then(|p| entities.get(p).copied())
                    .unwrap_or(placed_entity);
                let mut entity = commands.spawn((
                    Name::new(node.name.clone()),
                    Transform {
                        translation: Vec3::from_array(node.translation),
                        rotation: quat(node.rotation),
                        scale: Vec3::splat(node.scale),
                    },
                    Visibility::default(),
                    ChildOf(parent),
                ));
                if room_animation.is_some() {
                    entity.insert(crate::world::room_anim::driven_by(placed_entity, &node.name));
                }
                if let Some(mesh) = &node.mesh
                    && let Some((handle, low, high)) = {
                        let colours = loader.is_water(&mesh.material);
                        loader.chunk(&mesh_file, &mesh.chunk, colours)
                    }
                {
                    // A room's model is drawn without a skin.
                    let handle = loader.unskinned(&handle);
                    drawn += 1;
                    let lighting_phase = daolib_sys::profile::phase("mesh node lighting");
                    // ChooseForLevel's sphere: the chunk's bounds sphere, its centre put by the
                    // node's matrix and its radius not scaled (lib-agent-2's lvlpick note). The .msh's
                    // MeshBoundsSphere (8019) is the sphere through its box's corners about the box's
                    // centre (core's model::Bounds, DAOLib #208), the box of the chunk's places: the
                    // box of the positions here gives the same sphere.
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    // The lamps and the probe in the chunk's room: a room's mesh is of the room whose .rml placed it
                    // (`CRoom::TakeInObjects` 0x005D2970 gives each model object of its placements the room, 0x005D2A24:
                    // `Object::SetRoom`, whose nodes keep the room's id), as its layout's lamps are.
                    let (lamps, probe) = level_choice(
                        &loader.lamps,
                        &loader.probes,
                        &light_vis,
                        LevelBody {
                            centre,
                            radius,
                            room: room_id,
                            kind: paragon_core::rendering::light_choice::RENDERABLE_MESH,
                            owner_prop,
                        },
                        limits,
                    );
                    let lighting = ObjectLighting {
                        lamps,
                        // A room model's mesh is a level draw: ChooseForLevel (0x00464310, DAOLib dev/EFFECTS.md "What a draw
                        // takes") fills the ambient group only for an owner flagged 0x10000, which a mesh node of the prop
                        // class gives its Object (0x0055A050: `Loader::owner_prop`), so g_vLightParams[4] is 0 for a model
                        // with no prop.mat mesh whatever its shaders (Prop1 and PropAlpha1 of a room's own lamp under
                        // DistortionMaskDiffuse.mat included: its class is Distortion_Diffuse). Seen in play: the hut's
                        // hanging lamp's bowl (PropAlpha1, prp_icicle) matches the game's to 3 of 255 with no ambient, and
                        // was neutral grey and twice as bright with the room's (#260). The group is the level's whole
                        // ambient list scored by `ObjectNodeAmbientLight::Score` (0x0053D040: no room, distance or size
                        // test), capacity 1 (`ApplyQuality`, 0x00462210): [`best_ambient`].
                        ambient: if owner_prop { prop_ambient } else { Vec3::ZERO },
                        probe,
                        owner_prop,
                    };
                    // The first record of the mesh's exact name (0x00548860 compares with 0x004C0DE0, case-sensitive,
                    // in order); a mesh with none keeps its own material. Over the install's 154499 lookups in 6027
                    // rooms the exact and the case-blind find never differ (examples/lightmap_case.rs).
                    let part = lightmaps
                        .then(|| loader.room_lightmap(&placed, mesh, variant_told))
                        .flatten();
                    drop(lighting_phase);
                    let materials = loader.materials(&mesh.material, part.as_ref(), &lighting);
                    let spawned = loader.is_drawn(&mesh.material);
                    if matches!(materials.vanilla, Vanilla::Static(_)) {
                        ported += 1;
                    }
                    // A distortion material's second pass is a second draw of the mesh. dadefaultsub.sub.xml (subqueuefiles.erf)
                    // orders them: "Distortion_Diffuse" draws class distortion_diffuse `render pass 1` (the mask) after
                    // staticgeomend and before the distortion composite, and TransparentGeometry draws its `render pass 0`
                    // (the blended surface) after it, so the surface lies over the distorted frame: the distortion child
                    // here (the transmissive phase) comes before the blended surface (the transparent phase), as the game's.
                    let distortion = loader.distortion_over(&mesh.material);
                    if spawned {
                        entity.insert((Mesh3d(handle.clone()), materials));
                        if paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                            paragon_core::rendering::shadow_partition::CasterSource::Level,
                            mesh.casts_shadow,
                        ) {
                            entity.insert(crate::render::shadow::CastsShadow);
                        }
                    }
                    if let Some(distortion) = distortion.filter(|_| spawned) {
                        info!("{}: {} drawn with its distortion pass too", node.name, mesh.material);
                        let parent = entity.id();
                        let mut over = commands.spawn((
                            Name::new(format!("{} distortion", node.name)),
                            Transform::default(),
                            Visibility::default(),
                            ChildOf(parent),
                            Mesh3d(handle),
                            PathMaterials {
                                vanilla: Vanilla::Distortion(distortion),
                                instance: None,
                            },
                        ));
                        // The mask is a second draw of the one mesh node, whose cut-away byte is the overridden one.
                        if cut_away {
                            over.insert(crate::camera::cutoff::CutAway);
                        }
                        entity = commands.entity(parent);
                    }
                    if let Some(id) = room_id {
                        entity.insert(crate::world::rooms::RoomMember(id));
                    }
                    if cut_away {
                        entity.insert(crate::camera::cutoff::CutAway);
                    }
                    // Bevy's lightmap, for the stand-ins; the ported shader reads its own.
                    let _phase = daolib_sys::profile::phase("mesh node lightmap");
                    if let Some(part) = &part
                        && let Some(atlas) = loader.image_or_none(&part.atlas, true, Sampler::LINEAR_CLAMP)
                    {
                        let [u, v, su, sv] = part.offset_scale;
                        entity.insert(crate::render::render_path::PathLightmap(Lightmap {
                            image: atlas,
                            uv_rect: Rect::new(u, v, u + su, v + sv),
                            bicubic_sampling: false,
                        }));
                    }
                } else if node.kind == "nclt"
                    && let Some(cloth) = model.cloth(entities.len())
                {
                    // A banner or flag: the centre of its rest mesh in the level for the lamps it is given.
                    let (low, high) = cloth.positions.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| {
                        (l.min(Vec3::from_array(*p)), h.max(Vec3::from_array(*p)))
                    });
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let (lamps, probe) = level_choice(
                        &loader.lamps,
                        &loader.probes,
                        &light_vis,
                        LevelBody {
                            centre,
                            radius: (high - low).length() * 0.5,
                            room: room_id,
                            kind: paragon_core::rendering::light_choice::RENDERABLE_CLOTH,
                            owner_prop,
                        },
                        limits,
                    );
                    let lighting = ObjectLighting {
                        lamps,
                        ambient: if owner_prop { prop_ambient } else { Vec3::ZERO },
                        probe,
                        owner_prop,
                    };
                    if loader.spawn_cloth(&mut entity, &cloth, &lighting) {
                        drawn += 1;
                        if let Some(id) = room_id {
                            entity.insert(crate::world::rooms::RoomMember(id));
                        }
                    }
                }
                entities.push(entity.id());
            }
        }
    }

    // The rooms' SpeedTree trees and grass (trees.rs), baked by the game's DLL where not yet.
    if let Some(layout) = &level_layout {
        let _phase = daolib_sys::profile::phase("trees::spawn");
        let install: &Index = loader.install;
        let Loader {
            meshes,
            images,
            defaults,
            look,
            ..
        } = &mut loader;
        let wind = images.add(crate::render::trees::wind_table(install, &game.0, layout));
        let mut read: HashMap<(String, bool), Option<Handle<Image>>> = HashMap::default();
        let mut image = |name: &str, srgb: bool| -> Option<Handle<Image>> {
            let file = format!("{}.dds", name.to_ascii_lowercase());
            read.entry((file.clone(), srgb))
                .or_insert_with(|| {
                    read_image(install, &file, srgb)
                        .map_err(|e| warn!("tree texture {file}: {e}"))
                        .ok()
                        .map(|i| images.add(i))
                })
                .clone()
        };
        let actors = crate::render::trees::spawn(
            &mut commands,
            install,
            &game.0,
            layout,
            &rooms,
            world,
            look,
            crate::render::trees::TreeAssets {
                meshes,
                trees: &mut tree_materials,
                image: &mut image,
                flat_normal: defaults.flat_normal.clone(),
                wind,
            },
        );
        commands.insert_resource(crate::render::trees::TreeActors(actors));
    } else {
        commands.insert_resource(crate::render::trees::TreeActors::default());
    }

    if placed_count > 0 {
        *bounds = LevelBounds { min: low, max: high };
    }
    let probe_cubes = (0..loader.probes.len())
        .map(|i| {
            loader.probe_cube(&ObjectLighting {
                lamps: Vec::new(),
                ambient: Vec3::ZERO,
                probe: Some(i),
                owner_prop: false,
            })
        })
        .collect();
    commands.insert_resource(LevelLights {
        lamps: loader.lamps.clone(),
        probes: loader.probes.clone(),
        fills: fills.clone(),
        light_vis,
        shadow_rooms,
        sun_occluded_char: level_layout
            .as_ref()
            .is_some_and(|l| l.chunked && l.sun_occluded_char == Some(true)),
        sun_subsets: level_layout.as_ref().map_or_else(Vec::new, |l| l.light_subsets.clone()),
        sun_char: loader.look.sun_char,
        probe_cubes,
        black_cube: loader.defaults.black_cube.clone(),
        limits,
    });
    let cache = &loader.cache;
    info!(
        "{}: {} rooms, {} lamps, {} models placed, {} meshes drawn ({} with the game's own shader); {} distinct models, {} chunks, {} materials, {} images, in {:.1} s",
        level.0,
        rooms.len(),
        loader.lamps.len(),
        placed_count,
        drawn,
        ported,
        cache.models.len(),
        cache.chunks.len(),
        cache.standard.len() + cache.statics.len(),
        cache.images.len(),
        started.elapsed().as_secs_f32()
    );
    let mut definitions: Vec<_> = cache.definitions.iter().collect();
    definitions.sort_by(|a, b| b.1.cmp(a.1));
    info!("material definitions: {definitions:?}");
    let mut shaders: Vec<_> = cache.pixel_shaders.iter().collect();
    shaders.sort_by(|a, b| b.1.cmp(a.1));
    info!("the game's pixel shaders the level needs (material objects): {shaders:?}");
    if !cache.missing.is_empty() {
        warn!(
            "{} not read; the first: {:?}",
            cache.missing.len(),
            &cache.missing[..cache.missing.len().min(10)]
        );
    }
}

/// A level drawn as a set beside the area (the party picker's stage, gui_picker_stage.rs): the figures' lights in Bevy's
/// space (position, reach, colour) and the layout's ambient, for the figures the set is lit by; and what the stage's scene
/// is drawn with while it is current (`CCArea::SetSceneActive` 0x0067C3B0): its layout's frame effects
/// (EnvAreaFrameBufEffectList, which `SetCurrentFrameEffects` 0x0067B1B0 makes the frame's) and its atmosphere's fog
/// (colour, intensity, cap), the scene's own.
#[cfg(feature = "gui")]
#[derive(Component, Clone, Default)]
pub(crate) struct StageSet {
    pub(crate) fills: Vec<(Vec3, f32, Vec3)>,
    pub(crate) ambient: Vec3,
    pub(crate) effects: Vec<daolib_sys::FrameEffect>,
    pub(crate) fog: Option<(Vec3, f32, f32)>,
}

/// A level's rooms, models and lamps spawned as a child of `root`, `offset` (the game's frame) from where the level's own
/// origin would be, for a stage that is a place of its own in the world: what `spawn_level` does for the rooms, made with
/// this level's own look (its layout's sun, none in a room level, and its fog, as the stage's scene has them), without the
/// area's globals (ambient, sky, trees, bounds and the probes' volume), lit by this level's lamps alone.
/// A one-shot system: `commands.run_system_cached_with(spawn_stage_set, (root, level, offset))`.
#[cfg(feature = "gui")]
pub(crate) fn spawn_stage_set(
    In((root, level, offset)): In<(Entity, String, Vec3)>,
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    (mut terrains, mut skies, mut waters, mut characters): (
        ResMut<Assets<crate::render::material::DaoTerrain>>,
        ResMut<Assets<crate::render::material::DaoSky>>,
        ResMut<Assets<crate::render::material::DaoWater>>,
        ResMut<Assets<crate::render::material::DaoCharacter>>,
    ),
    (mut flows, mut lavas, mut clouds, mut vistas, mut distortions): (
        ResMut<Assets<crate::render::material::DaoFlowingWater>>,
        ResMut<Assets<crate::render::material::DaoLava>>,
        ResMut<Assets<crate::render::material::DaoClouds>>,
        ResMut<Assets<crate::render::material::DaoVista>>,
        ResMut<Assets<crate::render::material::DaoDistortion>>,
    ),
    mut images: ResMut<Assets<Image>>,
) {
    let layout = install
        .0
        .read(&format!("{level}.arl"))
        .and_then(|b| LevelLayout::parse(&b))
        .map_err(|e| warn!("{level}.arl: {e}"))
        .ok();
    // The stage's scene draws with its own atmosphere, not the area played's: the set's materials are made with its look.
    let look = layout.as_ref().map(area_look).unwrap_or_default();
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut meshes,
        standard: &mut standard,
        statics: &mut statics,
        terrains: &mut terrains,
        skies: &mut skies,
        clouds: &mut clouds,
        vistas: &mut vistas,
        distortions: &mut distortions,
        waters: &mut waters,
        flows: &mut flows,
        lavas: &mut lavas,
        characters: &mut characters,
        images: &mut images,
        defaults: &defaults,
        lamps: Vec::new(),
        probes: Vec::new(),
        look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    let effects = layout.as_ref().map(|l| l.effects.clone()).unwrap_or_default();
    let room_ids: HashMap<String, i32> = layout
        .map(|l| {
            l.rooms
                .into_iter()
                .map(|(id, file)| (file.to_ascii_lowercase(), id))
                .collect()
        })
        .unwrap_or_default();
    let id_of = |name: &str| {
        room_ids
            .get(&name.strip_suffix(".rml").unwrap_or(name).to_ascii_lowercase())
            .copied()
    };
    let mut light_vis: HashMap<i32, Vec<i32>> = HashMap::default();
    let rooms: Vec<(String, Room)> = room_names(&install.0, &level)
        .into_iter()
        .filter_map(
            |name| match install.0.read(&name).and_then(|bytes| Room::parse(&bytes)) {
                Ok(room) => {
                    if let Some(id) = id_of(&name) {
                        light_vis.insert(id, room.light_vis());
                    }
                    Some((name, room))
                }
                Err(e) => {
                    warn!("{name}: {e}");
                    None
                }
            },
        )
        .collect();
    let mut fills = Vec::new();
    let ambients: Vec<Option<Vec3>> = rooms
        .iter()
        .map(|(name, room)| {
            room_lights(
                &install.0,
                room,
                id_of(name),
                &mut loader.lamps,
                &mut fills,
                &mut loader.probes,
            )
        })
        .collect();
    let ambient = ambients.iter().flatten().next().copied().unwrap_or(Vec3::ZERO);
    // The lamps' places are the materials' (the shader works in the world's space), so they move with the set.
    let local_lamps = loader.lamps.clone();
    for lamp in &mut loader.lamps {
        lamp.at += offset;
    }
    for probe in &mut loader.probes {
        probe.at += offset;
    }
    let set = commands
        .spawn((
            Name::new(format!("stage set {level}")),
            Transform::from_translation(offset),
            Visibility::default(),
            StageSet {
                fills: fills
                    .iter()
                    .map(|f| (bevy_space(f.at + offset), f.radius, f.colour))
                    .collect(),
                ambient,
                effects,
                fog: look.fog,
            },
            ChildOf(root),
        ))
        .id();
    let lightmaps = std::env::var_os("PARAGON_NO_LIGHTMAPS").is_none();
    // The stage's light manager's lists' limits (its constructor 0x00464BE0, `ApplyQuality` 0x00462210).
    let limits = apply_quality(crate::render::shadow::graphics_detail());
    for (room_name, room) in rooms.iter() {
        let room_id = id_of(room_name);
        let (at, turn) = room.transform();
        let room_matrix =
            Mat4::from_translation(offset) * Mat4::from_rotation_translation(quat(turn), Vec3::from_array(at));
        let room_entity = commands
            .spawn((
                Name::new(room_name.clone()),
                Transform {
                    translation: Vec3::from_array(at),
                    rotation: quat(turn),
                    ..default()
                },
                Visibility::default(),
                ChildOf(set),
            ))
            .id();
        for placed in room.models() {
            let Some(model) = loader.model(&placed.file) else {
                continue;
            };
            let placed_entity = commands
                .spawn((
                    Name::new(placed.file.clone()),
                    Transform {
                        translation: Vec3::from_array(placed.at),
                        rotation: quat(placed.turn),
                        scale: Vec3::splat(placed.scale),
                    },
                    Visibility::default(),
                    ChildOf(room_entity),
                ))
                .id();
            commands.entity(placed_entity).insert(crate::render::vfx::RoomEffect {
                model: placed.file.clone(),
                scale: placed.scale,
                params: placed.user_params.clone(),
                cut_away: false,
            });
            let placed_matrix = room_matrix
                * Mat4::from_scale_rotation_translation(
                    Vec3::splat(placed.scale),
                    quat(placed.turn),
                    Vec3::from_array(placed.at),
                );
            let (mesh_file, nodes) = (model.mesh_file(), model.nodes());
            let mut entities: Vec<Entity> = Vec::with_capacity(nodes.len());
            let mut matrices: Vec<Mat4> = Vec::with_capacity(nodes.len());
            let told = variant_told(&placed, &nodes);
            for (node, &variant_told) in nodes.iter().zip(&told) {
                let local = Mat4::from_scale_rotation_translation(
                    Vec3::splat(node.scale),
                    quat(node.rotation),
                    Vec3::from_array(node.translation),
                );
                let matrix = node
                    .parent
                    .and_then(|p| matrices.get(p).copied())
                    .unwrap_or(placed_matrix)
                    * local;
                matrices.push(matrix);
                let parent = node
                    .parent
                    .and_then(|p| entities.get(p).copied())
                    .unwrap_or(placed_entity);
                let mut entity = commands.spawn((
                    Name::new(node.name.clone()),
                    Transform {
                        translation: Vec3::from_array(node.translation),
                        rotation: quat(node.rotation),
                        scale: Vec3::splat(node.scale),
                    },
                    Visibility::default(),
                    ChildOf(parent),
                ));
                if let Some(mesh) = &node.mesh
                    && let Some((handle, low, high)) = {
                        let colours = loader.is_water(&mesh.material);
                        loader.chunk(&mesh_file, &mesh.chunk, colours)
                    }
                {
                    let handle = loader.unskinned(&handle);
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    let (lamps, probe) = level_choice(
                        &loader.lamps,
                        &loader.probes,
                        &light_vis,
                        LevelBody {
                            centre,
                            radius,
                            room: room_id,
                            kind: paragon_core::rendering::light_choice::RENDERABLE_MESH,
                            owner_prop: false,
                        },
                        limits,
                    );
                    let lighting = ObjectLighting {
                        lamps,
                        // As the area's room meshes: no ambient (see there).
                        ambient: Vec3::ZERO,
                        probe,
                        owner_prop: false,
                    };
                    let part = lightmaps
                        .then(|| loader.room_lightmap(&placed, mesh, variant_told))
                        .flatten();
                    let materials = loader.materials(&mesh.material, part.as_ref(), &lighting);
                    if loader.is_drawn(&mesh.material) {
                        entity.insert((Mesh3d(handle), materials));
                        if paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                            paragon_core::rendering::shadow_partition::CasterSource::Level,
                            mesh.casts_shadow,
                        ) {
                            entity.insert(crate::render::shadow::CastsShadow);
                        }
                    }
                    if let Some(part) = &part
                        && let Some(atlas) = loader.image_or_none(&part.atlas, true, Sampler::LINEAR_CLAMP)
                    {
                        let [u, v, su, sv] = part.offset_scale;
                        entity.insert(crate::render::render_path::PathLightmap(Lightmap {
                            image: atlas,
                            uv_rect: Rect::new(u, v, u + su, v + sv),
                            bicubic_sampling: false,
                        }));
                    }
                }
                entities.push(entity.id());
            }
        }
    }
    info!(
        "stage set {level}: {} rooms, {} lamps, {} figure lights",
        rooms.len(),
        local_lamps.len(),
        fills.len()
    );
}

/// The bones of a character's skeleton by name in lower case: what its other parts are skinned
/// to; and the vertices a head's morph places again, by mesh node name in lower case.
#[derive(Default)]
struct Assembly {
    bones: HashMap<String, Entity>,
    places: HashMap<String, Vec<[f32; 4]>>,
    /// The tints by the part they colour, the model's name in lower case: the morph's tint files,
    /// for a mesh the morph gives no tint of its own.
    tints: HashMap<String, [Vec4; 10]>,
    /// The morph's material parameters by mesh node name in lower case, in place of the .mao's.
    parameters: HashMap<String, MorphNodeParameters>,
    /// What `CAppearance::SetupHeadParts` (0x006BFCD0, core's `setup_head_parts`) writes on the model's mesh nodes by
    /// name: tint masks and tint blocks' colours, each set on the node's material instance as it is spawned
    /// ([`setup_head_parts_on_node`]).
    head_setup: paragon_core::animation::character::HeadPartsSetup,
    /// A head without a morph: a head part's mesh the setup wrote no colours on keeps its material's own
    /// `mml_vTintMaskColours` (`Loader::object_tint`), as no call of 0x006BFCD0 sets them on it.
    morphless_head: bool,
    /// The face's tattoo colours, `mml_vTattooParameters`' vectors 1 to 4 (ApplyTattooTintParameters 0x006AB170 from the
    /// head's tint block 6: its +0x4C, +0x5C, +0x6C and +0x3C, the file's labels 14000, 14001, 14002 and 14006; white where the
    /// slot is empty; core's `apply_tattoo_tint_parameters`). `None` for a head without a morph.
    tattoo_colours: Option<[[f32; 4]; 4]>,
    /// The facial hair colour by mesh node name in lower case (ApplyFacialHairColor 0x006A0FA0 at 0x006BDAF3 and
    /// 0x006BDB7C: FaceM1's from the head's tint file of slot 10, HairM1's from slot 11, each file's tint vector 2, white where
    /// the slot names no file; core's `apply_facial_hair_color`).
    facial_hair: HashMap<String, Vec3>,
    /// The items' own tints by the model they colour, in lower case (character.rs).
    item_tints: HashMap<String, [Vec4; 10]>,
    /// The appearance slot an item's tint block is, by model, where it names one mesh (ApplyMaterialOverrides 0x00A5DEC0).
    item_slots: HashMap<String, usize>,
    /// A weapon's heraldry texture, mml_tHeraldryMap on its materials (ApplyHeraldry 0x006A1290 -> 0x00A675D0).
    heraldry: Option<String>,
    /// The skin of a body of parts, whose alpha slot every part's tint takes: its Character.mat colours the skin the
    /// tint mask's alpha covers with it. It is the body's tint block (the template's `body_tints` row's file with its
    /// `skin_tints` row's skin over it; core's `HeadPartsSetup::parts_skin`, the builder 0x006BFCD0, 0x007494D0 ->
    /// 0x007488F0; DAOLib dev/CHARACTERS.md). None for a model of another kind, and where neither row names a file.
    skin: Option<[Vec4; 10]>,
    /// The head morph's skin (its first tint), which takes the alpha slot of the chest's, gloves' and boots' nodes alone
    /// ([`takes_morph_skin`]; 0x006B7400 -> 0x006AB2A0): the bare arms and hands. Given to every part, it painted a
    /// one-model body drawn by LerpedTint (Ch1, whose Default_Black mask has alpha 1) and the weapons the skin's colour
    /// whole: Duncan's armour white (#329).
    morph_skin: Option<[Vec4; 10]>,
    /// The skeleton's nodes' rest places in the model, by name in lower case.
    rest: HashMap<String, Mat4>,
    /// Each model node's parent's name, both in lower case: the tree the face player's three bind passes walk
    /// (creature/face.rs).
    parent_of: HashMap<String, String>,
    /// Each model node's name as its model writes it, by name in lower case (the first model's to name it): the face
    /// player's bind passes look for `headBase` and `mouthBase` by the exact name (`std::operator==` 0x004C0DE0 in
    /// `Object::SetFacialAnimationPlayer` 0x0054BCC0; creature/face.rs).
    written: HashMap<String, String>,
    /// Whether the model being spawned is one of the head's parts, whose bones' rest (with the
    /// morph's offsets) the skeleton's copies of them take: in the game a face bone rests at the
    /// head model's place, not the body's (lib-agent-2, read in play, issue #3; the body's copies
    /// of the jaw and mouth are up to 34 mm off, which pursed the lips).
    head_part: bool,
    /// Each skeleton bone's rest translation as posed, by name in lower case: the skeleton's,
    /// a head part's over it for the face. What a clip's translations are offsets from.
    translations: HashMap<String, Vec3>,
    /// The morph's face bone offsets by bone name in lower case: added to the bone's rest
    /// translation (the engine's ObjectNode, lib-agent-2), in its pose and in the bind the skin is
    /// made against alike, so they move the pivots a clip turns the face about and not the
    /// vertices at rest (Morrigan's eyes, 7 mm off, sank behind her lids when only the pose had
    /// them).
    offsets: HashMap<String, Vec3>,
    /// The head parts' own nodes by name in lower case (a jaw, the lips and lids the body does not have):
    /// the bones the face's animation moves (face.rs).
    face_bones: HashMap<String, Entity>,
    /// The mesh nodes drawn so far (those shown: not a neck's stump), for the level of detail's choice of which are
    /// (model_lod.rs).
    meshes: Vec<Entity>,
    /// Whether the model being spawned is a head part's lower level (model_lod.rs), whose face bones are the level 0
    /// head's (`face_bones`), so that the face's animation moves them alike.
    lower_head: bool,
}

/// `GraphicsStructures::ObjectNodeMesh::ApplyMorphVertices` (0x0057D430): a mesh node's chunk with the morph's
/// vertices, where the morph (`places`, its nodes' vertices by node name in lower case; empty for no morph) has a
/// node of the mesh node's name with vertices, as many as the chunk has (the node's +0x18 against the chunk's +0x4C,
/// 0x0057D506). Only the position is the morph's: the morph node's declaration is one float4 position
/// (`Morph::ReadNode` 0x00588A60), and the exe redirects the chunk's elements of the same usage and usage index to the
/// morph's stream, the others staying the chunk's. `None` where the chunk is drawn with its own vertices.
///
/// Left, as Direct3D's and Bevy's here: the stream list and the rebuilt declaration (0x0057D4A7, 0x0057D58B), the
/// matched element's type (0x0057D5EF), the count at +0x150 (0x0057D6E5) and the driver's draw handle at the object's
/// +0x16C (0x0057D6EB, 0x0057D702).
pub fn apply_morph_vertices(places: &HashMap<String, Vec<[f32; 4]>>, node: &str, original: &Mesh) -> Option<Mesh> {
    let places = places.get(&node.to_ascii_lowercase()).filter(|p| !p.is_empty())?;
    if original.count_vertices() != places.len() {
        return None;
    }
    let _phase = daolib_sys::profile::phase("morph mesh copy");
    let mut morphed = original.clone();
    morphed.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        places.iter().map(|&[x, y, z, _]| [x, y, z]).collect::<Vec<_>>(),
    );
    Some(morphed)
}

/// A model's node tree spawned under `parent`, skinned where its mesh nodes use bones: each such
/// node's SkinnedMesh takes the nodes of the bones it uses as its joints, in its list's order
/// (its chunk's blend indices count in it), and for each the bone's rest place in the model
/// inverted times the mesh node's (its vertices being in the mesh node's space). The model's rest
/// pose is its nodes' own transforms (the .mmh has no bind pose of its own; ghilana's glTF export
/// takes the same). Returns how many meshes it drew.
///
/// For a character, the first model spawned (`skeleton`) gives the bones, which the clips drive
/// (`animated_by`) and `assembly` keeps by name; a later part's bones of the same names are the
/// skeleton's own (lib-agent: the parts are skinned to the same bone names), its other nodes (a
/// head's face bones) spawned under them, so all of it follows the skeleton. A mesh node the morph
/// names gets the morph's vertices.
fn spawn_model_tree(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    parent: Entity,
    file: &str,
    lighting: &ObjectLighting,
    animated_by: Option<Entity>,
    assembly: &mut Assembly,
    skeleton: bool,
) -> usize {
    let _phase = daolib_sys::profile::phase("spawn_model_tree (self)");
    let Some(model) = loader.model(file) else {
        return 0;
    };
    let (mesh_file, nodes, bones) = {
        let _phase = daolib_sys::profile::phase("model nodes/bones (shim)");
        (model.mesh_file(), model.nodes(), model.bones())
    };
    // Its crust hooks' ids (MMHNodeCrustHookID), where it has any: what a crust effect's own hooks
    // follow (vfx.rs). The model reader doesn't give them; core's effect reader reads any model.
    let hooks: Vec<Option<u8>> = if nodes.iter().any(|n| n.kind == "crst") {
        loader
            .install
            .read(&format!("{}.mmh", file.to_ascii_lowercase()))
            .and_then(|bytes| daolib_sys::Effect::parse(&bytes))
            .map(|e| e.items.iter().map(|i| i.crust_hook).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    // The model's Object is flagged 0x10000 by any prop-class mesh, and the area's ambient reaches all of its meshes.
    let flagged = ObjectLighting {
        lamps: lighting.lamps.clone(),
        ambient: lighting.ambient,
        probe: lighting.probe,
        owner_prop: loader.owner_prop(&nodes),
    };
    let lighting = &flagged;
    let mut rest: Vec<Mat4> = Vec::with_capacity(nodes.len());
    let mut entities: Vec<Entity> = Vec::with_capacity(nodes.len());
    for node in &nodes {
        let local = Transform {
            translation: Vec3::from_array(node.translation),
            rotation: quat(node.rotation),
            scale: Vec3::splat(node.scale),
        };
        let key = node.name.to_ascii_lowercase();
        assembly.written.entry(key.clone()).or_insert_with(|| node.name.clone());
        if let Some(p) = node.parent {
            assembly
                .parent_of
                .entry(key.clone())
                .or_insert_with(|| nodes[p].name.to_ascii_lowercase());
        }
        // The skin is bound to the bones' rest with the morph's offsets (the engine's rest, which
        // its skinning inverts), so an offset moves the pivot a clip turns a bone about, not the
        // vertices at rest: the morph's vertices are already where the face is.
        let bound = Transform {
            translation: local.translation + assembly.offsets.get(&key).copied().unwrap_or_default(),
            ..local
        };
        rest.push(node.parent.map_or(Mat4::IDENTITY, |p| rest[p]) * bound.to_matrix());
        if assembly.lower_head
            && node.bone.is_some()
            && let Some(&shared) = assembly.face_bones.get(&key)
        {
            entities.push(shared);
            continue;
        }
        if !skeleton
            && node.bone.is_some()
            && let Some(&shared) = assembly.bones.get(&key)
        {
            // A head part's bone rests where the head model has it, the morph's offset added.
            if assembly.head_part {
                let posed = Transform {
                    translation: local.translation + assembly.offsets.get(&key).copied().unwrap_or_default(),
                    ..local
                };
                commands.entity(shared).insert(posed);
                assembly.translations.insert(key, posed.translation);
            }
            entities.push(shared);
            continue;
        }
        let up = node.parent.and_then(|p| entities.get(p).copied()).unwrap_or(parent);
        let posed = Transform {
            translation: local.translation + assembly.offsets.get(&key).copied().unwrap_or_default(),
            ..local
        };
        let visibility = if is_stump(&node.name) {
            Visibility::Hidden
        } else {
            Visibility::default()
        };
        let mut entity = commands.spawn((Name::new(node.name.clone()), posed, visibility, ChildOf(up)));
        if let Some(Some(hook)) = hooks.get(entities.len()) {
            entity.insert(crate::creature::model_parts::CrustHook(*hook));
        }
        // A weapon trail node's streak (trails.rs).
        if let Some(trail) = &node.trail {
            entity.insert(crate::render::trails::WeaponTrail::new(trail, parent));
        }
        // A node a clip can drive: its target by its name in lower case, as the clips name nodes.
        if skeleton && let Some(player) = animated_by {
            entity.insert((
                crate::creature::anim::target_of(&node.name),
                bevy::animation::AnimatedBy(player),
            ));
        }
        if assembly.head_part {
            assembly.face_bones.insert(key.clone(), entity.id());
        }
        if skeleton {
            assembly.translations.insert(key.clone(), posed.translation);
            assembly
                .rest
                .insert(key.clone(), *rest.last().expect("this node's rest"));
            assembly.bones.insert(key, entity.id());
        }
        entities.push(entity.id());
    }
    let mut drawn = 0;
    for (i, node) in nodes.iter().enumerate() {
        if node.kind == "nclt"
            && let Some(cloth) = model.cloth(i)
        {
            if loader.spawn_cloth(&mut commands.entity(entities[i]), &cloth, lighting) {
                drawn += 1;
            }
            continue;
        }
        let Some(mesh) = &node.mesh else { continue };
        let Some((mut handle, _, _)) = loader.chunk(&mesh_file, &mesh.chunk, false) else {
            continue;
        };
        // The morph put on the mesh node (`apply_morph`, ObjectNodeMesh::ApplyMorph 0x0055B540, in its mode 0: a figure is
        // spawned anew, not unmorphed): its own parameters on the node's material instance (`apply_material_params`
        // 0x005696E0), and its places for the node where it has them, where they fit its chunk.
        let mut own = MorphNodeParameters::new();
        let takes_vertices = paragon_core::rendering::material_instance::apply_morph(
            true,
            assembly.parameters.get(&node.name.to_ascii_lowercase()),
            assembly
                .places
                .get(&node.name.to_ascii_lowercase())
                .is_some_and(|p| !p.is_empty()),
            Some(&mut own),
            false,
            paragon_core::rendering::material_instance::MORPH_MODE_APPLY,
        );
        // The head's setup on the node's material instance (CAppearance::SetupHeadParts 0x006BFCD0): its tint mask and
        // its tint block's colours, where the setup names the node. The part's own nodes stand for the model's.
        let has_node = |name: &str| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(name));
        let (setup_mask, setup_colours) =
            setup_head_parts_on_node(&assembly.head_setup, &node.name, has_node, &mut own);
        if takes_vertices
            && let Some(original) = loader.meshes.get(&handle)
            && let Some(morphed) = apply_morph_vertices(&assembly.places, &node.name, original)
        {
            handle = loader.meshes.add(morphed);
        }
        // Char2.vsh (the Ch2 family, Character.mat's L2 and L3 semantics) skins by the first two of a vertex's four
        // bones only, their weights over their own sum (char2.vsh.asm lines 47-60: `mad r0.xyz, v3.x, r2, r1` over v3.y's bone,
        // then `rcp` of v3.x + v3.y); Char1.vsh takes all four.
        if mesh.bones_used.is_empty() {
            handle = loader.unskinned(&handle);
        }
        if !mesh.bones_used.is_empty() && loader.skins_two_bones(&mesh.material) {
            handle = loader.two_bone(&handle);
        }
        // A skinned mesh's bounds by its bones as they are posed (DynamicSkinnedMeshBounds, below), not its rest's: with
        // the rest's, a figure lying down (a corpse, the hero abed in a cut) lost its head to the frustum's culling, the
        // head's box standing 1.6 m over the creature's place while the clip had laid it on the floor (#224).
        if !mesh.bones_used.is_empty()
            && loader
                .meshes
                .get(&handle)
                .is_some_and(|m| m.skinned_mesh_bounds().is_none())
            && let Some(mut skinned) = loader.meshes.get_mut(&handle)
            && let Err(e) = skinned.generate_skinned_mesh_bounds()
        {
            warn!("{file} {}: no skinned bounds: {e}", node.name);
        }
        drawn += 1;
        if !is_stump(&node.name) {
            assembly.meshes.push(entities[i]);
        }
        let mut materials = loader.materials(&mesh.material, None, lighting);
        // A part's tint, on its face- and hair-shader surfaces: their colour baked into a texture
        // for the stand-in material both paths draw them with, until those families are ported.
        // The morph's own parameters for the mesh node (`own`, above) come first (its tint array is the toolset's
        // baking of the tint files, alpha's pair the skin's), the part's tint file after.
        let vector = |name: &str| {
            use paragon_core::rendering::material_instance::ParameterKind;
            [ParameterKind::Vector4Array, ParameterKind::Vector4]
                .into_iter()
                .find_map(|kind| match own.get(&(kind, name.to_ascii_lowercase())) {
                    Some(MorphValue::Vectors(v)) => Some(v.as_slice()),
                    _ => None,
                })
        };
        let tint = vector("mml_vTintMaskColours")
            .map(convert::tint_of)
            .or_else(|| assembly.tints.get(&file.to_ascii_lowercase()).copied())
            .or_else(|| {
                // A morph-less head's part the setup wrote no colours on (a kind H's face with no tattoo): its
                // material's own.
                (assembly.morphless_head && is_head_part_node(&node.name, has_node))
                    .then(|| loader.object_tint(&mesh.material))
                    .flatten()
            });
        if let Some(tint) = tint
            && let Some(tinted) = loader.tinted_material(
                &mesh.material,
                &convert::FaceLook {
                    tint,
                    facial_hair_colour: assembly
                        .facial_hair
                        .get(&node.name.to_ascii_lowercase())
                        .copied()
                        .or_else(|| {
                            vector("g_vFacialHairColour")
                                .and_then(|v| v.first())
                                .map(|v| Vec3::new(v[0], v[1], v[2]))
                        })
                        .unwrap_or(Vec3::ZERO),
                    facial_hair_weights: std::array::from_fn(|i| {
                        vector("g_vFacialHairWeights")
                            .and_then(|v| v.get(i))
                            .map_or(Vec4::ZERO, |v| Vec4::from_array(*v))
                    }),
                    age: std::array::from_fn(|i| {
                        vector("mml_fAgeBlendWeight")
                            .and_then(|v| v.get(i))
                            .map_or(Vec4::ZERO, |v| Vec4::from_array(*v))
                    }),
                    tattoo: {
                        let mut parameters = vector("mml_vTattooParameters").map(<[_]>::to_vec).unwrap_or_default();
                        if let Some(block) = assembly.tattoo_colours
                            && node.name.eq_ignore_ascii_case("facem1")
                        {
                            paragon_core::animation::character::apply_tattoo_tint_parameters(&mut parameters, block);
                        }
                        std::array::from_fn(|i| parameters.get(i).map_or(Vec4::ZERO, |v| Vec4::from_array(*v)))
                    },
                },
                &own,
                lighting,
            )
        {
            materials.vanilla = Vanilla::Character(tinted);
        } else if let Vanilla::Character(made) = &materials.vanilla
            && let item = assembly.item_tints.get(&file.to_ascii_lowercase()).filter(|_| {
                tint_block_names(
                    assembly.item_slots.get(&file.to_ascii_lowercase()).copied(),
                    &nodes,
                    &node.name,
                )
            })
            && let skin = if takes_morph_skin(&node.name, |n| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(n))) {
                assembly.morph_skin.or(assembly.skin)
            } else {
                assembly.skin
            }
            // The colours the head's setup gave the node (a whole model's `mesh1`, its body's block), set after any
            // item's block (the slot 0x18 call follows ApplyMaterialOverrides').
            && let setup_tint = tint.filter(|_| setup_colours)
            && (item.is_some()
                || skin.is_some()
                || assembly.heraldry.is_some()
                || setup_tint.is_some()
                || setup_mask.is_some())
            && let Some(mut tinted) = loader.characters.get(made).cloned()
        {
            // An item's own tint (its material's .tnt) over the character shader's defaults, the
            // skin's in its alpha slot.
            let mut tint = setup_tint.or(item.copied()).unwrap_or(tinted.params.tint_mask);
            // The tint mask the setup gave the node (AnimBase::SetTintMask 0x00A5D210); a file the install lacks
            // leaves the material's.
            if let Some(mask) = &setup_mask
                && let Some(image) = loader.material_texture(&mesh.material, "mml_ttintmask", mask)
            {
                tinted.tint_mask = image;
            }
            if let Some(skin) = skin {
                use paragon_core::animation::character::{
                    TINT_BLOCK_DEFAULT_COLOUR, TINT_MASK_SKIN_LABELS, copy_tint_block_to_tint_mask_colors,
                };
                let block = TINT_MASK_SKIN_LABELS
                    .map(|label| convert::tint_label(&skin, label).map_or(TINT_BLOCK_DEFAULT_COLOUR, |v| v.to_array()));
                let mut colours = tint.map(|v| v.to_array());
                copy_tint_block_to_tint_mask_colors(&mut colours, block);
                tint = colours.map(Vec4::from_array);
            }
            tinted.params.tint_mask = tint;
            // Read by Weapon1.psh alone (`character_material`); a heraldry row with no texture leaves the material's.
            if let Some(name) = assembly.heraldry.as_deref()
                && let Some(map) = loader.material_texture(&mesh.material, "mml_theraldrymap", name)
            {
                tinted.noise = map;
            }
            materials.vanilla = Vanilla::Character(loader.characters.add(tinted));
        }
        // Face0.psh's self-shadow about the head bone; Face2.psh (`family.x` 1) has none.
        let face_head = match &materials.vanilla {
            Vanilla::Character(h)
                if loader
                    .characters
                    .get(h)
                    .is_some_and(|m| m.params.variant.x == 4.0 && m.params.family.x == 0.0) =>
            {
                assembly
                    .bones
                    .get("head")
                    .map(|&head| crate::render::material::FaceHead {
                        head,
                        material: h.clone(),
                    })
            }
            _ => None,
        };
        // HairAlpha.mat's hair cards: passes 2 to 4 are further draws of the mesh (`hair_passes`), a child of the first
        // in its place each.
        let edges = match &materials.vanilla {
            Vanilla::Character(h) => {
                let later = loader.later_passes(&mesh.material);
                loader.hair_passes(h, &later)
            }
            _ => Vec::new(),
        };
        // The families that read the gore map by the model-space places (`creature/gore.rs`): the body's, not the hair's, eyes'
        // or face's (a face reads it by the UV alone).
        if let Vanilla::Character(h) = &materials.vanilla
            && loader
                .characters
                .get(h)
                .is_some_and(|m| !matches!(m.params.variant.x as u8, 3 | 4 | 6 | 7 | 8))
        {
            handle = loader.gore_coordinates(&handle);
        }
        let cut_away = node.mesh.as_ref().is_some_and(|m| m.cut_away);
        let mut entity = commands.entity(entities[i]);
        entity.insert((Mesh3d(handle.clone()), materials));
        if node.mesh.as_ref().is_some_and(|m| {
            paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                paragon_core::rendering::shadow_partition::CasterSource::Model,
                m.casts_shadow,
            )
        }) {
            entity.insert(crate::render::shadow::CastsShadow);
        }
        if cut_away {
            entity.insert(crate::camera::cutoff::CutAway);
        }
        if let Some(face_head) = face_head {
            entity.insert(face_head);
        }
        let edges: Vec<Entity> = edges
            .into_iter()
            .enumerate()
            .map(|(at, pass)| {
                let mut over = commands.spawn((
                    Name::new(format!("{} pass {}", node.name, at + 2)),
                    Transform::default(),
                    Visibility::default(),
                    ChildOf(entities[i]),
                    Mesh3d(handle.clone()),
                    PathMaterials {
                        vanilla: Vanilla::Character(pass),
                        instance: None,
                    },
                ));
                if cut_away {
                    over.insert(crate::camera::cutoff::CutAway);
                }
                over.id()
            })
            .collect();
        if mesh.bones_used.is_empty() {
            continue;
        }
        let (mut joints, mut inverse) = (Vec::new(), Vec::new());
        for &bone in &mesh.bones_used {
            let joint = usize::try_from(bone)
                .ok()
                .and_then(|b| bones.get(b).copied().flatten())
                .unwrap_or(i);
            joints.push(entities[joint]);
            inverse.push(rest[joint].inverse() * rest[i]);
        }
        let skin = SkinnedMesh {
            inverse_bindposes: bindposes.add(SkinnedMeshInverseBindposes::from(inverse)),
            joints,
        };
        // The edges' draw skins by the same bones: its place is the mesh node's own.
        for drawn_as in std::iter::once(entities[i]).chain(edges) {
            commands
                .entity(drawn_as)
                .insert((skin.clone(), bevy::camera::visibility::DynamicSkinnedMeshBounds));
        }
    }
    drawn
}

/// A morph node's material parameter as its file gives it: a texture's name, a parameter's vectors (one for a
/// Vector4 parameter), a float.
#[derive(Clone, Debug, PartialEq)]
enum MorphValue {
    Texture(String),
    Vectors(Vec<[f32; 4]>),
    Float(f32),
}

/// A morph node's material parameters, or a mesh node's instance's own, by kind and name in lower case.
type MorphNodeParameters = paragon_core::rendering::material_instance::Parameters<MorphValue>;

/// The most vectors a morph node's vector parameter is a Vector4 parameter with, its first; one of more is a Vector4
/// array (`Morph::ReadNode`'s `CMP ..., 1` and `JBE` at 0x00588F19).
const MORPH_VECTOR4_MOST: usize = 1;

/// A morph node's material object by kind (`Morph::ReadNode` 0x00588A60): each float a float parameter, each vector
/// list with any vectors a Vector4 parameter or a Vector4 array by its count ([`MORPH_VECTOR4_MOST`]; one with none
/// sets nothing), each texture whose name is not empty a texture parameter (0x0058905E).
fn morph_node_parameters(read: &daolib_sys::MorphParameters) -> MorphNodeParameters {
    use paragon_core::rendering::material_instance::ParameterKind;
    let mut node = MorphNodeParameters::new();
    for (name, value) in &read.floats {
        node.insert(
            (ParameterKind::Float, name.to_ascii_lowercase()),
            MorphValue::Float(*value),
        );
    }
    for (name, vectors) in read.vectors.iter().filter(|(_, v)| !v.is_empty()) {
        let kind = if vectors.len() <= MORPH_VECTOR4_MOST {
            ParameterKind::Vector4
        } else {
            ParameterKind::Vector4Array
        };
        node.insert((kind, name.to_ascii_lowercase()), MorphValue::Vectors(vectors.clone()));
    }
    for (name, texture) in read.textures.iter().filter(|(_, t)| !t.is_empty()) {
        node.insert(
            (ParameterKind::Texture, name.to_ascii_lowercase()),
            MorphValue::Texture(texture.clone()),
        );
    }
    node
}

/// Whether a part's file at a level of detail can be drawn as the game draws it: each of its meshes' materials drawn by
/// a family the vanilla path has (the Ch2 family, Face2.psh, Hair2.psh); a part with one that is not is drawn with its
/// level 0 file at every distance.
fn lod_drawable(loader: &mut Loader, file: &str) -> bool {
    let Some(model) = loader.model(file) else {
        return false;
    };
    model.nodes().iter().filter_map(|n| n.mesh.as_ref()).all(|mesh| {
        let lower = mesh.material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        loader.object(&key).is_none_or(|o| {
            !matches!(o.vertex_shader.as_str(), "char2.vsh" | "hair2.vsh")
                || paragon_core::rendering::material_instance::character_variant(&o.pixel_shader).is_some()
                || matches!(o.pixel_shader.as_str(), "face2.psh" | "hair2.psh")
        })
    })
}

/// Each mesh of a part's files with the levels of detail it is drawn at: a level's own file where it was spawned
/// (`files`, level 0's first), else level 0's; none of them at a level its holder does not draw the part at
/// (`undrawn`, where `lod_file` answers no file: 0x00A67BE0's -1).
fn lod_masks(
    install: &Index,
    undrawn: &paragon_core::rendering::model_node::LodUndrawn,
    model: &str,
    files: Vec<(String, Vec<Entity>)>,
) -> Vec<(Entity, u8)> {
    let chosen: Vec<(usize, usize)> = [0, 2, 3]
        .into_iter()
        .filter_map(|lod| {
            let file = crate::creature::character::lod_file(install, undrawn, model, lod)?;
            Some((lod, files.iter().position(|(f, _)| *f == file).unwrap_or(0)))
        })
        .collect();
    files
        .into_iter()
        .enumerate()
        .flat_map(|(at, (_, meshes))| {
            let levels = chosen.iter().filter(|(_, c)| *c == at).fold(0u8, |m, (lod, _)| {
                m | paragon_core::rendering::model_node::level_bit(*lod)
            });
            meshes.into_iter().map(move |mesh| (mesh, levels))
        })
        .collect()
}

/// A creature's size as its appearance object keeps it (CAppearance +0x68): `paragon_core::world::area::size_from_apr_base`
/// (0x00748A40) of its apr_base row (the columns by their names' hashes: CRC-32 of the UTF-16 names; the appearance's byte
/// +0x50 taken to be its gender [I]).
pub fn appearance_size(install: &Index, appearance: i32, gender: i32) -> f32 {
    let number = |column: &str| {
        install
            .table_number("apr_base.gda", appearance, column)
            .ok()
            .map(|v| v as f32)
    };
    size_from_apr_base(number, gender).size()
}

use paragon_core::world::area::{height_from_apr_base, size_from_apr_base};

/// A creature's height as its appearance object keeps it (CAppearance +0x64, set by 0x007484E0 from 0x00748A40):
/// `height_from_apr_base` of its merged apr_ row.
pub fn appearance_height(install: &Index, appearance: i32, gender: i32) -> f32 {
    let number = |column: &str| {
        install
            .worksheet_cell(2, appearance, column)
            .ok()
            .and_then(|c| c.number())
            .map(|h| h as f32)
    };
    height_from_apr_base(number, gender)
}

/// What a creature was drawn with.
struct Creature {
    /// Its figure's entity (`figure::FigureOf`): what holds entities of its parts is a component of it.
    figure: Entity,
    /// Its models, the skeleton first.
    models: Vec<String>,
    /// Its row of apr_base, when it is a template.
    appearance: Option<i32>,
    /// 1 male, 2 female, 3 other.
    gender: i32,
    drawn: usize,
    /// Its skeleton's rest translations as posed (the face's the head's), for its clips.
    rest: bevy::platform::collections::HashMap<String, Vec3>,
    /// The model-space bind places of the nodes `CCCreature::EyesLocal` reads (`paragon_core::game_modes::staging::EYE_NODES`), by name in
    /// lower case.
    bind: bevy::platform::collections::HashMap<String, Vec3>,
    /// The weapon set record its weapons make (`CCCombatData` +0x1C, `weapon_record`): -1 none, 0 OW, 1 WS, 2 TW, 3 DW.
    record: i32,
    /// The trees of its animation set as its model is built (`paragon_core::animation::trees::built_trees`), then the
    /// arrangements a draw, a sheathe and the combat trees put the list in (`arrangements`): the clips of the figure are made for
    /// each.
    arrangements: Vec<paragon_core::animation::trees::TreeSet>,
    /// The bones its look-at turns (lookat.rs), by name in lower case.
    look_bones: HashMap<String, Entity>,
    /// Its face's animation: the actor its head names and the bones that actor moves (face.rs).
    face: Option<crate::creature::face::FaceRig>,
}

/// A weapon's holder and its two places: the node and push it hangs at sheathed, and drawn.
#[derive(Clone, Copy, Debug)]
pub struct Wielded {
    pub holder: Entity,
    /// The appearance slot it is in: 3 the main hand, 4 the off hand.
    pub slot: i32,
    pub sheathed: (Entity, Transform),
    pub drawn: Option<(Entity, Transform)>,
}

/// The appearance slot of the main hand (`ActionDrawWeapon::Update`'s first `AttachSlot`, PUSH 0x3 at 0x007D1225).
pub const MAIN_HAND_SLOT: i32 = 3;

impl Wielded {
    /// Of a (main hand, off hand) pair, this weapon's: by its appearance slot, slot 3 the main hand's and slot 4 the off
    /// hand's (0x007D1225, 0x007D1239), whatever hand its drawn node is in (a bow in slot 3 is held in the left): `AttachSlot`
    /// hands `AttachWeaponToNode` the slot (PUSH EDX at 0x007CFE5E, CALL 0x007CFE5F), not a hand.
    pub fn of_hands(&self, (main, off): (bool, bool)) -> bool {
        if self.slot == MAIN_HAND_SLOT { main } else { off }
    }
}

/// The base item of the item in a slot of a creature's equipment (its `.uti`'s BaseItem).
fn base_item_of(install: &Index, equipment: &[daolib_sys::LookItem], slot: i32) -> Option<i32> {
    let item = equipment.iter().find(|i| i.slot == slot)?;
    let file = install
        .read(&format!("{}.uti", item.template.to_ascii_lowercase()))
        .and_then(|b| daolib_sys::Item::parse(&b))
        .ok()?;
    file.int(daolib_sys::ItemInt::BaseItem).map(|v| v as i32)
}

/// The weapon set record a creature's equipment makes (`CCCombatData::ChooseWeaponSetRecord` 0x007C3500, from
/// `RefreshWeaponStyleTrees` 0x006B8D40; lib-agent-2, wstyle.md): only a creature whose apr_base CombatModelTree is
/// `combat_humanoid` has one, chosen by the base items of its main and off hand (bitm_base's Type and whether its
/// EquippableSlots is 1, two-handed): `paragon_core::animation::trees::choose_weapon_set_record`. -1 is none: a staff, bow or
/// crossbow has no record, its trees are the item's own WieldModel (`WieldTrees`).
fn weapon_record(install: &Index, appearance: Option<i32>, equipment: &[daolib_sys::LookItem]) -> i32 {
    const MAIN: i32 = 0;
    const OFFHAND: i32 = 1;
    let humanoid = appearance
        .and_then(|a| install.table_cell("apr_base.gda", a, "CombatModelTree").ok())
        .is_some_and(|c| {
            c.text()
                .is_some_and(|t| t.to_ascii_lowercase().contains("combat_humanoid"))
        });
    if !humanoid {
        return -1;
    }
    let number = |row: i32, column: &str| {
        install
            .table_number("bitm_base.gda", row, column)
            .ok()
            .map(|v| v as i32)
    };
    let hand = |slot: i32| {
        let base = base_item_of(install, equipment, slot)?;
        Some((
            number(base, "Type").unwrap_or(-1),
            number(base, "EquippableSlots") == Some(1),
        ))
    };
    paragon_core::animation::trees::choose_weapon_set_record(hand(MAIN), hand(OFFHAND))
}

/// The trees of a creature's animation set as `BuildModel` builds it (`paragon_core::animation::trees::built_trees`), for its
/// appearance, gender and equipment, its weapons sheathed and the combat trees off, and the four arrangements the list takes
/// from there: the first is the built list, then the combat trees on and off with the weapons drawn and sheathed.
fn built_arrangements(
    install: &Index,
    appearance: Option<i32>,
    gender: i32,
    equipment: &[daolib_sys::LookItem],
    record: i32,
) -> Vec<paragon_core::animation::trees::TreeSet> {
    use paragon_core::animation::trees::{AppearanceTrees, WieldModel, WieldTrees, built_trees};
    let data = crate::scripting::install_data::InstallData::new(install, None);
    let a = AppearanceTrees::of(&data, appearance.unwrap_or(1));
    let main = base_item_of(install, equipment, 0).map(|base| WieldModel::of(&data, base));
    let base = built_trees(
        &a,
        gender == 2,
        &crate::creature::trees::has_resource(install),
        false,
        &[],
        record,
        main.as_ref(),
    );
    let wield = WieldTrees::of(record, main.as_ref());
    let mut all = vec![base.clone()];
    for (on, equip) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut set = base.clone();
        set.set_combat_trees(on, &a, &[]);
        set.update_weapon_trees(equip, &a, &wield);
        all.push(set);
    }
    all
}

/// A creature template's equipment in its active weapon set (its Equip_ItemList: each entry's slot
/// its struct ID, its set its SetNumber, -1 for all): the slot and the item's `.uti`.
fn template_equipment(install: &Index, utc: &str) -> Vec<daolib_sys::LookItem> {
    let Some(file) = install
        .read(&format!("{utc}.utc"))
        .and_then(|b| daolib_sys::Creature::parse(&b))
        .ok()
    else {
        return Vec::new();
    };
    file.equipped()
        .into_iter()
        .filter_map(|e| {
            let set = e.set_number.map_or(-1, |v| v as i32);
            if set > 0 {
                return None;
            }
            let item = e.template.filter(|r| !r.is_empty())?;
            Some(daolib_sys::LookItem::of_template(e.id as i32, item))
        })
        .collect()
}

/// A creature's weapons, for drawing and sheathing them.
#[derive(Component, Clone, Debug)]
pub struct Weapons(pub Vec<Wielded>);

#[cfg(test)]
impl crate::creature::figure::Holds for Weapons {
    fn held(&self) -> Vec<Entity> {
        self.0
            .iter()
            .flat_map(|w| [w.holder, w.sheathed.0].into_iter().chain(w.drawn.map(|d| d.0)))
            .collect()
    }
}

/// The appearance a creature was drawn with (apr_base's row; 0 for a model alone).
#[derive(Component)]
pub struct DrawnAs(pub i32);

/// What a creature's animations are looked up by (core's anb::ClipOf over its appearance's trees), kept
/// for the clips its commands ask for after it is drawn (scripting/performer.rs's `fetch_clips`).
#[derive(Component, Clone, Copy)]
pub struct ClipTree {
    pub appearance: i32,
    pub gender: i32,
}

/// The model-space bind places of a creature's eye nodes and head, by name in lower case (the blueprint's matrices that
/// `CCCreature::EyesLocal` 0x006A1BF0 reads through the node's slot 0x24, `GetBindMatrices` 0x0055DD70), from the nodes' rest.
#[derive(Component, Clone, Default)]
pub struct EyeBind(pub bevy::platform::collections::HashMap<String, Vec3>);

/// A creature's skeleton's rest translations as posed, by node in lower case: what a clip's
/// translation keys are deltas from, for clips made after it is drawn (a cutscene's).
#[derive(Component, Clone)]
pub struct ClipRest(pub bevy::platform::collections::HashMap<String, Vec3>);

/// A creature whose appearance the scripts changed (a shape taken, SetAppearanceType) let go, for
/// draw_made to draw again from its appearance; the hero is redrawn in place (redraw_hero).
pub fn redraw_changed(
    mut commands: Commands,
    world: Res<crate::scripting::ScriptWorld>,
    creatures: Query<(Entity, &crate::scripting::ScriptObject, &DrawnAs), Without<Player>>,
) {
    if !world.is_changed() {
        return;
    }
    for (entity, object, drawn) in &creatures {
        if let Some(o) = world.0.get(object.0)
            && o.appearance > 0
            && o.appearance != drawn.0
        {
            info!("{} changes shape: appearance {} to {}", o.tag, drawn.0, o.appearance);
            commands.entity(entity).despawn();
        }
    }
}

/// The inventory byte of the cut a creature is drawn for (`character::CUT_WORN`); absent for one drawn in everything.
#[derive(Component)]
pub struct DrawnWorn(Option<i32>);

/// The items in a creature's weapon hands (slots 0 and 1 of its active set) as its figure was drawn: its animation set, swing
/// events and draw clips are the weapon style's tree's (`ChooseWeaponSetRecord` 0x007C3500 from `RefreshWeaponStyleTrees`
/// 0x006B8D40), so a creature whose hands hold others than these is drawn again (`redraw_worn`), as `OnItemEquipped` rebuilds
/// the model and the trees (0x006C16E0).
#[derive(Component, PartialEq, Eq)]
pub struct DrawnHands(Vec<(i32, u32)>);

/// A creature to be drawn again where it stands (`redraw_worn`), its entity kept, as a cut holds it: `draw_figures` dresses
/// it, in these looks.
#[derive(Component)]
pub struct Redress(daolib_sys::Look);

/// A creature other than the hero whose cut changed what it wears, drawn again in place where that changes its looks
/// (Actor::Bind's IsDifferentFrom 0x00747EF0, then SetAppearance; a bareheaded creature in a cut that takes
/// helmets off stays as it is). The hero's is `redraw_hero`.
pub fn redraw_worn(
    mut commands: Commands,
    install: Res<Install>,
    world: Res<crate::scripting::ScriptWorld>,
    creatures: Query<
        (
            Entity,
            &crate::scripting::ScriptObject,
            Option<&DrawnWorn>,
            Option<&DrawnHands>,
        ),
        (With<DrawnAs>, Without<Player>),
    >,
) {
    use crate::creature::character::{template_look, worn_items};
    use paragon_core::animation::character::{CUT_WORN, cut_keeps, wears_otherwise};
    if !world.is_changed() {
        return;
    }
    for (entity, object, drawn, hands) in &creatures {
        let Some(o) = world.0.get(object.0) else { continue };
        let (now, was) = (o.state.get(CUT_WORN).copied(), drawn.and_then(|d| d.0));
        let held = DrawnHands(
            [0, 1]
                .into_iter()
                .filter_map(|slot| o.equipped.get(&slot).map(|&item| (slot, item)))
                .collect(),
        );
        // The first look at a creature takes the hands it was drawn with; a change after that is a weapon switch or an equip.
        let rearmed = match hands {
            Some(drawn) => *drawn != held,
            None => {
                commands.entity(entity).insert(DrawnHands(held.0.clone()));
                false
            }
        };
        if now == was && !rearmed {
            continue;
        }
        commands.entity(entity).insert(DrawnWorn(now));
        if rearmed {
            commands.entity(entity).insert(held);
        }
        // Its template in what it has equipped, whatever way it is drawn; a shape taken (no template's looks) is not touched.
        let Some(mut look) = template_look(&install.0, &o.resref, worn_items(&world.0, object.0)) else {
            continue;
        };
        if o.appearance > 0 && o.appearance != look.appearance {
            continue;
        }
        if !rearmed && !wears_otherwise(look.equipment.iter().map(|item| item.slot), now, was) {
            continue;
        }
        look.equipment
            .retain(|item| now.is_none_or(|i| cut_keeps(i, item.slot)));
        info!(
            "{} wears otherwise (a cut, or other weapons in hand): drawn again",
            o.tag
        );
        commands
            .entity(entity)
            .despawn_related::<Children>()
            .remove::<crate::creature::figure::Animation>()
            .insert(Redress(look));
    }
}

/// A creature drawn again with a performer and walker already made for the new figure (`animate_creature`): the old ones take the new
/// figure's clips and cycles (`refigure`), keeping its commands, its walk and its combat stance, and its new player starts in the
/// pause it should be in.
fn keep_through_redress(
    world: &mut World,
    entity: Entity,
    old: crate::scripting::performer::Performer,
    old_walk: Walker,
) {
    let install = world.get_resource::<Install>().cloned();
    let Ok(mut e) = world.get_entity_mut(entity) else {
        return;
    };
    let tree = e.get::<ClipTree>().copied();
    let Some(mut performer) = e.get_mut::<crate::scripting::performer::Performer>() else {
        return;
    };
    let new = std::mem::replace(&mut *performer, old);
    // The rows the animation set's list finds in the files, for the clips the figure made to be the list's.
    let shape_changed = performer.refigure(new, |set, row| {
        install
            .as_ref()
            .zip(tree.as_ref())
            .and_then(|(i, t)| crate::scripting::performer::tree_file(&i.0, t, set, row))
    });
    let stance = performer.in_combat().then_some(performer.fighting).flatten();
    if let Some(to) = stance {
        performer.pause = to.pause;
        if performer.walk.is_some() {
            performer.walk = to.walk;
            performer.run = to.run;
        }
    }
    let mut pause = performer.pause;
    // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): the controller takes the model's level now.
    let level = e
        .get::<crate::scripting::ScriptObject>()
        .map(|o| o.0)
        .zip(e.world().get_resource::<crate::scripting::ScriptWorld>())
        .map(|(id, w)| {
            paragon_core::rendering::model_node::lod_of_band(paragon_core::game::party::band(&w.0, id)) as i32
        });
    if let Some(mut walker) = e.get_mut::<Walker>() {
        let new = std::mem::replace(&mut *walker, old_walk);
        walker.refigure(new);
        walker.model_lod = level;
        if let Some(to) = stance {
            pause = to.pause;
            walker.walk = to.walk.map(|(node, _)| node);
            walker.run = to.run.map(|(node, _)| node);
            walker.pause = Some(to.pause);
            walker.walk_speed = to.speed;
            walker.clip_speed = to.clip_speed;
            walker.run_speed = to.run_speed;
            walker.run_clip_speed = to.run_clip_speed;
        }
    }
    // A new appearance row stops the movement controller hard (`SetAppearanceType` 0x00A63D10 → `HardStop` 0x00A63AF0); a cut's
    // clothes or other weapons keep the row, and the walk goes on.
    if shape_changed {
        if let Ok((mut performer, mut walker)) =
            e.get_components_mut::<(&mut crate::scripting::performer::Performer, &mut Walker)>()
        {
            crate::scripting::performer::stop_controller_hard(&mut performer, &mut walker);
        }
        e.remove::<crate::creature::root_motion::RootMotion>();
    }
    let mut player = AnimationPlayer::default();
    let mut transitions = install
        .as_ref()
        .map_or_else(crate::creature::clipset::ClipSet::new, |i| {
            crate::creature::clipset::ClipSet::of_install(&i.0)
        });
    transitions
        .play(
            &mut player,
            crate::creature::clipset::PAUSE_ROW,
            pause,
            std::time::Duration::ZERO,
        )
        .repeat();
    e.insert((player, transitions));
}

/// The hero redrawn where it stands when its looks change: its appearance (a shape taken) or what
/// it has equipped.
pub fn redraw_hero(world: &mut World) {
    // A hero made again (`ResetForCharGen` 0x0069E120 deletes the hero and makes a new creature) is the one walked.
    let hero = world.resource::<crate::scripting::ScriptWorld>().0.hero();
    let mut walked = world.query_filtered::<&mut crate::scripting::ScriptObject, With<Player>>();
    for mut o in walked.iter_mut(world) {
        if o.0 != hero {
            o.0 = hero;
        }
    }
    let look = crate::creature::character::hero_look(&world.resource::<crate::scripting::ScriptWorld>().0);
    let mut players = world.query_filtered::<(Entity, Option<&HeroDrawnFrom>), With<Player>>();
    let Some((entity, drawn)) = players.iter(world).next().map(|(e, d)| (e, d.map(|d| d.0.clone()))) else {
        return;
    };
    if !hero_needs_redraw(drawn.as_ref().and_then(Option::as_ref), look.as_ref()) {
        return;
    }
    info!("the hero's looks change: drawn again");
    // Only the figure goes (figure.rs): its meshes and skeleton, what is bound to its bones and every component that names
    // them, which are the figure's own, and the animation that played on it. The creature's entity stays with everything it
    // is doing (its commands' components, its walk, its pose: they name animations by row), and spawn_character dresses it
    // again (#129's follow-up: a shape taken mid-cast restarted the cast and undid the form).
    crate::creature::figure::take_away(world, entity);
    world.insert_resource(Redraw(entity));
    if let Err(e) = world.run_system_cached(spawn_character) {
        warn!("the hero drawn again: {e}");
    }
    world.remove_resource::<Redraw>();
}

/// The hero being drawn again (`redraw_hero`): spawn_character dresses this entity instead of making one.
#[derive(Resource)]
pub struct Redraw(Entity);

/// The looks the hero was drawn from: none where it was drawn before the scripts made it (a game begun directly in an
/// area is made a second in, after the level's stand-in figure, which has no appearance and so no pause clip: a
/// creature the scripts' commands cannot move, issue #129).
#[derive(Component)]
pub struct HeroDrawnFrom(pub Option<daolib_sys::Look>);

/// Whether the hero is drawn again: its looks now are not what it was drawn from (a stand-in, a shape taken, an
/// item changed). Never for no looks (a level shown without scripts keeps its figure).
fn hero_needs_redraw(drawn: Option<&daolib_sys::Look>, now: Option<&daolib_sys::Look>) -> bool {
    now.is_some() && drawn != now
}

/// What drawing a placed object takes: the loader, the commands and assets, the creatures' clips
/// made so far, the level's lights and the root (spawn_area at an area's load, draw_made after).
struct Drawing<'l, 'a, 'w, 's> {
    loader: &'l mut Loader<'a>,
    commands: &'l mut Commands<'w, 's>,
    bindposes: &'l mut Assets<SkinnedMeshInverseBindposes>,
    clips: &'l mut Assets<AnimationClip>,
    names: &'l mut crate::audio::creature_sound::ClipNames,
    graphs: &'l mut Assets<AnimationGraph>,
    idles: &'l mut HashMap<(String, String), Option<(Handle<AnimationClip>, f32)>>,
    lights: Option<&'l LevelLights>,
    ambient: Vec3,
    fills_from: usize,
    root: Entity,
    /// Clips being made on the pool, under handles reserved in `clips` and filled when the drawing ends (issue #93).
    made_clips: Vec<(Handle<AnimationClip>, crate::world::pool::Waiting<AnimationClip>)>,
}

/// The clips made on the pool put into the assets when the drawing that asked for them ends, so that a load that returns
/// has them all, as when they were made where they were asked for.
impl Drop for Drawing<'_, '_, '_, '_> {
    fn drop(&mut self) {
        let _phase = daolib_sys::profile::phase("waiting for the pool's clips");
        for (handle, waiting) in std::mem::take(&mut self.made_clips) {
            match waiting.wait() {
                Some(clip) => _ = self.clips.insert(handle.id(), clip),
                None => warn!("a clip was not made"),
            }
        }
    }
}

impl Drawing<'_, '_, '_, '_> {
    fn place(&mut self, name: String, at: &crate::world::area::Placed) -> Entity {
        let entity = self.commands.spawn_empty().id();
        self.place_into(entity, name, at)
    }

    /// An entity made already put where an object is placed, under the root.
    fn place_into(&mut self, entity: Entity, name: String, at: &crate::world::area::Placed) -> Entity {
        self.commands.entity(entity).insert((
            Name::new(name),
            Transform::from_translation(at.at).with_rotation(at.turn),
            Visibility::default(),
            ChildOf(self.root),
        ));
        entity
    }

    /// An object's light: the lamps reaching a ball of a metre and a half about its middle (a metre
    /// above its place), its nearest probe, the area's ambient.
    fn lighting_at(&self, at: Vec3) -> ObjectLighting {
        match self.lights {
            Some(lights) => lights.for_object(at + Vec3::Z, 1.5, self.ambient),
            None => ObjectLighting {
                lamps: Vec::new(),
                ambient: self.ambient,
                probe: None,
                owner_prop: false,
            },
        }
    }

    /// A placeable's model where it is placed; none for one with no model. The entity and the
    /// meshes drawn.
    fn draw_placeable(&mut self, placed: &crate::world::area::Placed) -> Option<(Entity, usize)> {
        let model = crate::world::area::placeable_model(self.loader.install, &placed.template)?;
        Some(self.draw_placeable_as(placed, &model))
    }

    /// A placeable drawn as the model named (a body bag's corpse model, `draw_made`).
    ///
    /// Left: the model's light subset. `CCPlaceable::AddToScene` (0x0074F7A0, 0x0074F86C to 0x0074F8EA) hands the model
    /// (its slot 0x38, `AnimBase::SetFlaggedMeshValue` 0x00A61920) the light subset of the walk grid's cell under the
    /// placeable's place (`Pathfinding::World::GetCellData` 0x00A46870, core's `WalkGrid::light_subset`; -1 with no area
    /// or no pathfinding world), which `AnimBase::SetMeshes28` (0x00A61500) writes into each mesh where the model's
    /// Object is flagged 0x10000 (`ObjectLighting::owner_prop`) or the mesh itself 0x4000. Its only reader is the light
    /// manager's choice for a drawn mesh, each frame (`LightSubsetOf` 0x004622C0, from `ChooseForLevel` 0x00464310 for
    /// such an Object and from `ChooseForMoving` 0x00464560): the share of the sun (`SetSunOf` 0x00462470) and the
    /// subset given to the static lights' choice. A placeable here is lit once, as it is drawn (`lighting_at`, through
    /// [`level_choice`]), by a material that holds the whole sun for every object drawn with it: the state's eased share
    /// of the sun is not kept, so the index that would shade it is not either.
    fn draw_placeable_as(&mut self, placed: &crate::world::area::Placed, model: &str) -> (Entity, usize) {
        let model = model.to_owned();
        let entity = self.place(format!("placeable {}", placed.template), placed);
        let lighting = self.lighting_at(placed.at);
        let mut own = Assembly::default();
        // Its nodes animated by it (a door's leaf, a chest's lid: rigid nodes its state's clips move,
        // doors.rs), their rest translations kept for the clips' offsets.
        let _phase = daolib_sys::profile::phase("draw_placeable (self)");
        let drawn = spawn_model_tree(
            self.loader,
            self.commands,
            self.bindposes,
            entity,
            &model,
            &lighting,
            Some(entity),
            &mut own,
            true,
        );
        self.commands
            .entity(entity)
            .insert(crate::world::doors::PlaceableRest(own.translations.clone()));
        (entity, drawn)
    }

    /// A creature assembled from its template where it is placed.
    fn draw_creature(
        &mut self,
        placed: &crate::world::area::Placed,
        look: Option<&daolib_sys::Look>,
    ) -> (Entity, Creature) {
        let entity = self.commands.spawn_empty().id();
        self.draw_creature_into(entity, placed, look)
    }

    /// The same into an entity made already (a cutscene's figure).
    fn draw_creature_into(
        &mut self,
        entity: Entity,
        placed: &crate::world::area::Placed,
        look: Option<&daolib_sys::Look>,
    ) -> (Entity, Creature) {
        let entity = self.place_into(entity, format!("creature {}", placed.template), placed);
        let lighting = match self.lights {
            Some(lights) => lights.for_figure(placed.at + Vec3::Z, self.ambient, self.fills_from),
            None => self.lighting_at(placed.at),
        };
        let built = spawn_creature(
            self.loader,
            self.commands,
            self.bindposes,
            entity,
            &placed.template,
            look,
            &lighting,
            Some(entity),
        );
        self.commands
            .entity(entity)
            .insert(DrawnAs(built.appearance.unwrap_or(0)));
        (entity, built)
    }

    /// A creature's clips and its Performer and Walker, for the commands the scripts give it;
    /// whether it plays an ambient pattern.
    fn animate_creature(&mut self, entity: Entity, placed: &crate::world::area::Placed, built: &Creature) {
        let _phase = daolib_sys::profile::phase("animate_creature (self)");
        let install = self.loader.install;
        // Animated by its trees, a humanoid or not (the rat, the wolves, the wisps), where it has
        // a skeleton and an appearance.
        if built.models.is_empty() || built.appearance.is_none() {
            return;
        }
        // Each clip as Bevy's once, with its length, for the creatures it is made the same for (anim::rest_key).
        // Made on the pool (a pure function of the clip, the rest and the clip's events file), under a handle reserved now.
        let shared = self.loader.shared.clone();
        // The clips that are not the normal tree's by their own flags (AnimationIsAdditive, AnimationIsOverride): the additive
        // and override layers' (creature::anim::Layers).
        let mut sampled: HashMap<AssetId<AnimationClip>, Sampling> = HashMap::default();
        let mut make = |name: String| -> Option<(Handle<AnimationClip>, f32)> {
            let clip = crate::creature::anim::read_clip(install, &name).ok()?;
            let sampling = Sampling::of(clip.additive, clip.is_override);
            self.idles
                .entry((
                    name.to_ascii_lowercase(),
                    crate::creature::anim::rest_key(&clip, &built.rest),
                ))
                .or_insert_with(|| {
                    let handle = self.clips.reserve_handle();
                    self.names.insert(&handle, &name, clip.length);
                    let (length, rest, install) = (clip.length, built.rest.clone(), shared.clone());
                    let waiting = crate::world::pool::spawn(move || {
                        daolib_sys::profile::on_pool(|| {
                            let mut c = {
                                let _phase = daolib_sys::profile::phase("anim::bevy_clip");
                                crate::creature::anim::bevy_clip(&clip, &rest)
                            };
                            let _phase = daolib_sys::profile::phase("creature_sound::add_events");
                            crate::audio::creature_sound::add_events(&install, &name, &mut c);
                            c
                        })
                    });
                    self.made_clips.push((handle.clone(), waiting));
                    Some((handle, length))
                })
                .clone()
                .inspect(|(handle, _)| {
                    sampled.insert(handle.id(), sampling);
                })
        };
        // Each animation's clip from the creature's trees (core's anb::ClipOf): 1 the pause, where its trees have one. A
        // creature with a model plays its rows whatever its trees hold (`CCCreature::AnimationStepLength` 0x006957A0 tests
        // only for the model's AnimBase), so one without a pause still has all its other rows (`anim::creature_graph`).
        let appearance = built.appearance.unwrap_or(1);
        // Its movement trees and speeds (apr_base, `MovementAnimController::LoadAppearance` 0x00A6B2B0).
        let moves = paragon_core::ai::movement::load_appearance(
            &crate::scripting::install_data::InstallData::new(install, None),
            appearance,
            built.gender,
            &crate::creature::trees::has_resource(install),
        );
        let clip_of = |id: i32| install.anim_clip(appearance, built.gender, id);
        let pause_file_name = clip_of(1);
        let pause = pause_file_name.clone().and_then(&mut make);
        // Its other clips, in the order of their rows in `ids`.
        let mut chosen = Vec::new();
        let mut ids = Vec::new();
        // Its combat stance: its combat trees' pause and run (anim_base rows 1 and 70), where they
        // differ from exploring's.
        let combat_of = |id: i32| install.anim_clip_combat(appearance, built.gender, id);
        // The clip of a row in the creature's animation set as its list holds it (`creature::trees`): the first tree of the list
        // that has the row, else core's lookup (the row's Replacement). The weapons' trees (OW.anb, WS.anb, Staff.anb and
        // the rest, with anim_combat's rows: the ready pause, swings and casts) come before the creature's own CombatModelTree
        // (the unarmed one) once the weapons are drawn (`UpdateWeaponTrees` 0x006A56B0), whatever the combat trees.
        let ctree = ClipTree {
            appearance,
            gender: built.gender,
        };
        let file_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
            crate::scripting::performer::tree_file(install, &ctree, set, id)
        };
        let tree_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
            crate::scripting::performer::tree_clip(install, set, id)
        };
        // The stamps of the arrangements the list can be in, for the clips made for each.
        let stamps: Vec<u64> = built.arrangements.iter().map(|s| s.stamp()).collect();
        // The first is the built list; the second the combat trees on with the weapons drawn.
        let (base, fighting) = (&built.arrangements[0], &built.arrangements[1]);
        let combat_pause = tree_in(fighting, 1)
            .or_else(|| combat_of(1))
            .filter(|f| Some(f) != clip_of(1).as_ref())
            .and_then(&mut make);
        let combat_run = combat_of(70).and_then(&mut make);
        // #34: the run cycle, its trees' runf (anim_base row 70), for the moves that run.
        let run = clip_of(70).and_then(&mut make);
        // The walk cycle, for the moves its commands ask: its trees' walkf (anim_base row 56),
        // else the humanoid one; kept apart from the animations by row.
        let walk = clip_of(56)
            .and_then(&mut make)
            .or_else(|| make("mov.walkf.ani".to_owned()));
        // S5: the swings of its attack commands (scripting/attack.rs), anim_combat's Attack v1 and Miss
        // v1; the rows the engine picks by the results (0x0069F530) are not read yet.
        // S5: the conjures and casts of its abilities (scripting/abilities.rs).
        // sf-creatures: and its death (scripting/death.rs, `die`).
        let mut swing_events: HashMap<i32, paragon_core::game::swing::SwingEvents> = HashMap::default();
        let mut other_files: Vec<(i32, u64, String)> = Vec::new();
        let mut cast_events = HashMap::default();
        for id in crate::scripting::attack::swings(install)
            .iter()
            .copied()
            .chain(paragon_core::game::performing::CASTS)
            .chain(paragon_core::game::performing::DEATHS)
            .chain(paragon_core::game::performing::TWITCHES)
            .chain(paragon_core::game::performing::OVERLAYS)
        {
            // An ability's clip is the creature's own: core's lookup falls back to the pause where its trees have
            // none (the rat's and the stone golem's have no cast), and the engine plays nothing then, so no
            // impact comes (the use ends at once, cost paid: seen in Eluvian, a mage in mouse form).
            let file = paragon_core::game::performing::own_clip(id, file_in(base, id), pause_file_name.as_deref());
            // A row several trees have is another clip as the list is moved (`SetCombatTrees` 0x006A7F30, `UpdateWeaponTrees`
            // 0x006A56B0: a dual wielder's die), kept for each arrangement it differs in.
            for set in &built.arrangements[1..] {
                let other = paragon_core::game::performing::own_clip(id, file_in(set, id), pause_file_name.as_deref());
                if other != file
                    && let Some(other) = other
                {
                    other_files.push((id, set.stamp(), other));
                }
            }
            if crate::scripting::attack::swings(install).contains(&id)
                && let Some(file) = &file
            {
                swing_events.insert(id, crate::scripting::attack::swing_events(install, file));
            }
            if paragon_core::game::performing::CASTS.contains(&id)
                && let Some(file) = &file
            {
                cast_events.insert(id, crate::scripting::abilities::cast_events(install, file));
            }
            if let Some(made) = file.and_then(&mut make) {
                chosen.push(made);
                ids.push(id);
            }
        }
        // Its draw and its sheathing (anim_combat 100, 101, and 177, 178 while fighting) in the tree of
        // its weapon set, with the events that move its weapons (scripting/performer.rs's `move_weapons`).
        let mut draw_events = HashMap::default();
        for row in paragon_core::game::performing::DRAWS {
            let Some(file) = tree_in(base, row) else {
                continue;
            };
            if let Some(made) = make(file.clone()) {
                chosen.push(made);
                ids.push(row);
                draw_events.insert(row, crate::scripting::performer::weapon_events(install, &file));
            }
        }
        // The moving draw and sheathe: the upper body's equip and unequip (108, 109) in the weapon set's overlay tree.
        for row in paragon_core::game::performing::UPPER {
            let Some(file) = tree_in(base, row) else {
                continue;
            };
            if let Some(made) = make(file.clone()) {
                chosen.push(made);
                ids.push(row);
                draw_events.insert(row, crate::scripting::performer::weapon_events(install, &file));
            }
        }
        let walk_at = walk.map(|w| {
            chosen.push(w);
            chosen.len() - 1
        });
        let combat_pause_at = combat_pause.map(|c| {
            chosen.push(c);
            chosen.len() - 1
        });
        let combat_run_at = combat_run.map(|c| {
            chosen.push(c);
            chosen.len() - 1
        });
        let mut stop_ids = Vec::new();
        for row in paragon_core::game::performing::TRANSITIONS {
            if let Some(made) = clip_of(row).and_then(&mut make) {
                chosen.push(made);
                stop_ids.push((row, chosen.len() - 1));
            }
        }
        let run_at = run.map(|r| {
            chosen.push(r);
            chosen.len() - 1
        });
        // The run's lean clips (0x00A6A9A0 asks the trees for anims 66 and 65).
        let lean_at = match (clip_of(66).and_then(&mut make), clip_of(65).and_then(&mut make)) {
            (Some(left), Some(right)) => {
                chosen.push(left);
                chosen.push(right);
                Some((chosen.len() - 2, chosen.len() - 1))
            }
            _ => None,
        };
        // The combat movement tree's strafe leaves (apr_base's CombatMoveTree as `LoadAppearance` names it, a female's `_fem`
        // tree where the install has it; by node name), for the moves it makes facing its target in combat
        // (movement/walk.rs; `paragon_core::ai::strafe`).
        let strafe_at: Option<[usize; 6]> = 'strafe: {
            let Some(tree) = moves.combat_move_tree_file() else {
                break 'strafe None;
            };
            let mut at = [0usize; 6];
            for (slot, name) in ["walkf", "walkfl", "walkfr", "walkb", "walkbl", "walkbr"]
                .into_iter()
                .enumerate()
            {
                let Some(made) = install.tree_node_clip(&tree, name).and_then(&mut make) else {
                    break 'strafe None;
                };
                chosen.push(made);
                at[slot] = chosen.len() - 1;
            }
            Some(at)
        };
        // The rows the list's arrangement changes, after every row the figure keeps by its place.
        let mut other_rows: Vec<(i32, u64, usize)> = Vec::new();
        // A swing row's other clip has its own file's events (a dual wielder's drawn off-hand swings: "|Left").
        let mut other_swing_events: Vec<(usize, paragon_core::game::swing::SwingEvents)> = Vec::new();
        for (id, stamp, file) in other_files {
            let events = crate::scripting::attack::swings(install)
                .contains(&id)
                .then(|| crate::scripting::attack::swing_events(install, &file));
            if let Some(made) = make(file) {
                chosen.push(made);
                other_rows.push((id, stamp, chosen.len() - 1));
                if let Some(events) = events {
                    other_swing_events.push((chosen.len() - 1, events));
                }
            }
        }
        let lengths: Vec<f32> = chosen.iter().map(|(_, l)| *l).collect();
        let sampling_of = |h: &Handle<AnimationClip>| sampled.get(&h.id()).copied().unwrap_or_default();
        let pause_length = pause.as_ref().map(|(_, length)| *length);
        let crate::creature::anim::CreatureGraph {
            graph,
            layers,
            pause: pause_node,
            nodes,
            kinds,
        } = crate::creature::anim::creature_graph(
            pause.map(|(h, _)| {
                let sampling = sampling_of(&h);
                (h, sampling)
            }),
            chosen.into_iter().map(|(h, _)| {
                let sampling = sampling_of(&h);
                (h, sampling)
            }),
        );
        let mut draw =
            crate::creature::ambient::Draw((u64::from(placed.at.x.to_bits()) << 32) ^ u64::from(placed.at.y.to_bits()));
        let mut player = AnimationPlayer::default();
        let mut transitions = crate::creature::clipset::ClipSet::of_install(&self.loader.shared);
        // A pause the trees lack has no clip to seek in.
        let start = pause_length.map_or(0.0, |length| {
            let phase = draw.pause_phase();
            if phase < 0.0 { length + phase } else { phase }
        });
        transitions
            .play(
                &mut player,
                crate::creature::clipset::PAUSE_ROW,
                pause_node,
                std::time::Duration::ZERO,
            )
            .repeat()
            .seek_to(start.max(0.0));
        // Its clips by animation for the commands it is given: its pause (row 1) where its trees have one, and the others.
        let clips_by_id = pause_length
            .map(|length| (1, (pause_node, length)))
            .into_iter()
            .chain(
                ids.iter()
                    .zip(nodes.iter().zip(&lengths))
                    .map(|(&id, (&node, &length))| (id, (node, length))),
            )
            .collect();
        // Its speeds (apr_base, as MovementAnimController::LoadAppearance 0x00A6B2B0 read them): it walks at Game_WalkSpeed,
        // its cycle covering Anim_WalkSpeed.
        // The speed with a move target is not `LoadAppearance`'s: `GetSpeed` (0x00A63120) reads Game_CbtStrFSpeed itself.
        let speed_of = |column: &str| {
            built
                .appearance
                .and_then(|a| install.table_number("apr_base.gda", a, column).ok())
                .map(|v| v as f32)
        };
        let walk_speed = moves.walk_speed;
        let clip_speed = moves.anim_walk_speed;
        let run_speed = moves.run_speed;
        let run_clip_speed = moves.anim_run_speed;
        let mut performer = crate::scripting::performer::Performer::new(pause_node, HashMap::default());
        performer.clips.set_trees(base.clone());
        // A row the figure was built with is its clip in each arrangement that finds the same file; the rows that differ come
        // after, for theirs.
        let clips_by_id: HashMap<i32, (AnimationNodeIndex, f32)> = clips_by_id;
        for (&row, &clip) in &clips_by_id {
            for &stamp in &stamps {
                performer.clips.insert_for(stamp, row, clip);
            }
        }
        performer.appearance_row = built.appearance.unwrap_or(0);
        performer.layers = Some(layers);
        performer.kinds = kinds;
        performer.events = draw_events;
        // Each swing clip's events by its node: the base arrangement's rows', then the other arrangements' clips'.
        performer.swing_events = clips_by_id
            .iter()
            .filter_map(|(row, &(node, _))| swing_events.remove(row).map(|events| (node, events)))
            .chain(other_swing_events.into_iter().map(|(at, events)| (nodes[at], events)))
            .collect();
        performer.cast_events = cast_events;
        performer.dual_wield = built.record == 3;
        performer.wield = match built.record {
            3 => 2,
            2 => 3,
            _ => 1,
        };
        for (row, stamp, at) in other_rows {
            performer.clips.insert_for(stamp, row, (nodes[at], lengths[at]));
        }
        for (row, at) in stop_ids {
            for &stamp in &stamps {
                performer.clips.insert_for(stamp, row, (nodes[at], lengths[at]));
            }
        }
        performer.walk = walk_at.map(|i| (nodes[i], walk_speed / clip_speed.max(0.01)));
        performer.run = run_at.map(|i| (nodes[i], run_speed / run_clip_speed.max(0.01)));
        performer.exploring = Some(crate::scripting::performer::Stance {
            pause: pause_node,
            walk: performer.walk,
            speed: walk_speed,
            clip_speed,
            run: performer.run,
            run_speed,
            run_clip_speed,
        });
        let combat_speed = moves.combat_speed;
        let combat_clip_speed = moves.anim_combat_speed;
        let fighting_walk = combat_run_at
            .map(|i| (nodes[i], combat_speed / combat_clip_speed.max(0.01)))
            .or(performer.walk);
        let (fighting_speed, fighting_clip_speed) = if combat_run_at.is_some() {
            (combat_speed, combat_clip_speed)
        } else {
            (walk_speed, clip_speed)
        };
        performer.fighting = Some(crate::scripting::performer::Stance {
            pause: combat_pause_at.map_or(pause_node, |i| nodes[i]),
            walk: fighting_walk,
            speed: fighting_speed,
            clip_speed: fighting_clip_speed,
            run: fighting_walk,
            run_speed: fighting_speed,
            run_clip_speed: fighting_clip_speed,
        });
        self.commands.entity(entity).insert((
            player,
            transitions,
            AnimationGraphHandle(self.graphs.add(graph)),
            ClipRest(built.rest.clone()),
            EyeBind(built.bind.clone()),
            ctree,
            performer,
            Walker {
                controller: paragon_core::ai::movement::movement_controller::MovementController {
                    walk_speed,
                    clip_speed,
                    run_speed,
                    run_clip_speed,
                    orientation: crate::vector::orientation_of(placed.turn),
                    ..Default::default()
                },
                run: run_at.map(|i| nodes[i]),
                run_lean: lean_at.map(|(l, r)| (nodes[l], nodes[r])),
                strafe: strafe_at
                    .zip(speed_of("Game_CbtStrFSpeed").filter(|v| *v > 0.0))
                    .map(|(at, speed)| StrafeClips {
                        nodes: at.map(|i| nodes[i]),
                        speed,
                        clip_speed: moves.anim_strafe_speed,
                    }),
                ..Walker::default()
            },
        ));
        // Its head and eyes turned toward what it looks at (lookat.rs), where its trees have the clips.
        let _look_phase = daolib_sys::profile::phase("lookat::make");
        if let Some(look) = crate::creature::lookat::make(
            install,
            appearance,
            built.gender,
            &built.look_bones,
            placed.at.x.to_bits() ^ placed.at.y.to_bits().rotate_left(13),
        ) {
            self.commands.entity(built.figure).insert(look);
        }
        if let Some(face) = built.face.clone() {
            self.commands.entity(built.figure).insert(face);
        }
        // Its batches are the scripts' (creature_core, rules_core, sys_ambient_h's
        // Ambient_DoSomething), given as commands; the clips of those are fetched as they are asked
        // for (scripting/performer.rs's `fetch_clips`).
    }
}

/// The looks a creature is drawn from where they are not its template's alone: its appearance as the scripts set it, where
/// that is not its template's (a shape taken), else its template in what it wears now (a loaded game's: Anora in her
/// disguise; a scaled item's material): the appearance's slots are its items' whoever it is (0x006C16E0 -> 0x00748DA0).
pub fn creature_look(install: &Index, world: &paragon_core::world::World, id: u32) -> Option<daolib_sys::Look> {
    // Its appearance as the scripts set it, where that is not its template's (a shape
    // taken): drawn from it alone.
    let look = world.get(id).filter(|o| o.appearance > 0).and_then(|o| {
        let template = install
            .read(&format!("{}.utc", o.resref))
            .and_then(|b| daolib_sys::Resolved::resolve(install, &b))
            .ok()
            .map(|r| r.appearance);
        (template != Some(o.appearance)).then(|| daolib_sys::Look {
            appearance: o.appearance,
            gender: o.state.get("gender").copied().unwrap_or(1),
            head_morph: String::new(),
            hair_color: 0,
            skin_tint: 0,
            eyes_color: 0,
            body_tint: 0,
            body_tint_mask: 0,
            tattoo_tint: 0,
            tattoo: 0,
            head_rows: [0xFF; 6],
            equipment: Vec::new(),
        })
    });
    // A creature wearing items is drawn in them (a loaded game's), not its template's; any creature a cut has bound in
    // what that cut leaves it (character::CUT_WORN).
    look.or_else(|| {
        let o = world.get(id)?;
        let worn = o.state.contains_key(paragon_core::animation::character::CUT_WORN);
        (!o.equipped.is_empty() || worn)
            .then(|| {
                let mut look = crate::creature::character::template_look(
                    install,
                    &o.resref,
                    crate::creature::character::worn_items(world, id),
                )?;
                crate::creature::character::worn_in_cut(o, &mut look.equipment);
                Some(look)
            })
            .flatten()
    })
}

/// A body bag's model once its corpse has decayed (`InitBodyBagFromCreature` 0x007526F0 names it, 0x0074CB80, and loads it
/// as the bag stops being a body bag, `SetIsBodyBag(0)` at 0x0075276D; a body bag still, +0x600, has none): apr_base's
/// CorpseModel of the appearance cached on it (+0x668), or PLC_BonePile_01_0 where it is empty. The bag is drawn and met
/// (ground.rs `placeable_shapes`: the model's `.phy`, plc_corpsehmn_01_0's Items box) by it.
pub fn corpse_model_of(install: &daolib_sys::Index, o: &paragon_core::world::Object) -> Option<String> {
    if o.state
        .get(paragon_core::world::objects::placeables::IS_BODY_BAG)
        .copied()
        .unwrap_or(0)
        != 0
    {
        return None;
    }
    let appearance = *o
        .state
        .get(paragon_core::world::doors::BODY_BAG_APPEARANCE)
        .filter(|&&a| a != 0)?;
    Some(
        install
            .worksheet_cell(2, appearance, "CorpseModel")
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| paragon_core::world::doors::BONE_PILE_MODEL.to_owned()),
    )
}

/// The creatures and placeables the scripts made in the area shown after its load (CreateObject,
/// a body bag): each drawn where the script world has it, with its clips, once.
pub fn draw_made(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    shown: Res<AreaToShow>,
    level_lights: Option<Res<LevelLights>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut assets: DrawAssets,
    (mut bindposes, mut clips, mut graphs): (
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
        crate::audio::creature_sound::NamedClips,
        ResMut<Assets<AnimationGraph>>,
    ),
    mut world: ResMut<crate::scripting::ScriptWorld>,
    shown_area: Res<ShownArea>,
    objects: Query<(
        Entity,
        &crate::scripting::ScriptObject,
        Has<crate::world::interact::Usable>,
    )>,
    mut idles: Local<HashMap<(String, String), Option<(Handle<AnimationClip>, f32)>>>,
    // Each object drawn once whether or not it came out (a party member of an add-in whose files cannot be read has
    // no model, and was tried every frame).
    mut tried: Local<(Option<Entity>, std::collections::HashSet<(u32, String)>)>,
) {
    let (Some(_), Ok(root)) = (&shown.0, roots.single()) else {
        return;
    };
    let Some(area_object) = shown_area.0 else {
        return;
    };
    // A body bag's model once its corpse has decayed.
    let corpse_model = |id: u32| world.0.get(id).and_then(|o| corpse_model_of(&install.0, o));
    // Such a bag drawn as nothing before (no model while its corpse lay there) is drawn again with it.
    let mut drawn = std::collections::HashSet::new();
    for (entity, o, usable) in &objects {
        if !usable && corpse_model(o.0).is_some() {
            commands.entity(entity).despawn();
        } else {
            drawn.insert(o.0);
        }
    }
    // An object drawn now is not "tried": when it is let go (redraw_changed: a shape taken, and taken back) it is drawn
    // again. Only an object that came out as nothing stays tried, so as not to be tried every frame.
    tried.1.retain(|(id, _)| !drawn.contains(id));
    let hero = world.0.hero();
    let made: Vec<(u32, crate::world::area::Placed, bool)> = world
        .0
        .ids()
        .into_iter()
        .filter(|id| *id != hero && !drawn.contains(id))
        .filter_map(|id| {
            let o = world.0.get(id)?;
            let creature = match o.kind {
                paragon_core::world::ObjectType::Creature => true,
                paragon_core::world::ObjectType::Placeable => false,
                _ => return None,
            };
            (o.area == area_object && !o.resref.is_empty()).then(|| {
                (
                    id,
                    crate::world::area::Placed {
                        template: o.resref.clone(),
                        tag: o.tag.clone(),
                        at: o.position.glam(),
                        turn: Quat::from_rotation_z(o.facing().to_radians()),
                        active: o.active,
                        vars: Vec::new(),
                        floats: Vec::new(),
                        texts: Vec::new(),
                        importance: None,
                        weapons_drawn: false,
                        state: 0,
                        rooms: (-1, -1),
                        map_note: None,
                        fields: Default::default(),
                        reactions: Default::default(),
                        saved: None,
                    },
                    creature,
                )
            })
        })
        .collect();
    // A level shown again (a new root) has everything to draw anew.
    if tried.0 != Some(root) {
        *tried = (Some(root), Default::default());
    }
    let made: Vec<_> = made
        .into_iter()
        .map(|(id, placed, creature)| (id, placed, creature, (!creature).then(|| corpse_model(id)).flatten()))
        .filter(|(id, placed, _, model)| {
            tried
                .1
                .insert((*id, model.clone().unwrap_or_else(|| placed.template.clone())))
        })
        .collect();
    if made.is_empty() {
        return;
    }
    let (lamps, fills_from) = level_lights
        .as_ref()
        .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut assets.meshes,
        standard: &mut assets.standard,
        statics: &mut assets.statics,
        terrains: &mut assets.terrains,
        skies: &mut assets.skies,
        clouds: &mut assets.clouds,
        vistas: &mut assets.vistas,
        distortions: &mut assets.distortions,
        waters: &mut assets.waters,
        flows: &mut assets.flows,
        lavas: &mut assets.lavas,
        characters: &mut assets.characters,
        images: &mut assets.images,
        defaults: &defaults,
        lamps,
        probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
        look: *look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    // Each creature's looks, and its files made ready on the pool while those before it are drawn.
    let looks: Vec<Option<daolib_sys::Look>> = made
        .iter()
        .map(|(id, _, creature, model)| {
            (model.is_none() && *creature)
                .then(|| creature_look(&install.0, &world.0, *id))
                .flatten()
        })
        .collect();
    loader.prepare_creatures(
        made.iter()
            .zip(&looks)
            .filter(|((_, _, creature, model), _)| model.is_none() && *creature)
            .map(|((_, placed, _, _), look)| (placed.template.clone(), look.clone())),
    );
    let mut d = Drawing {
        loader: &mut loader,
        commands: &mut commands,
        bindposes: &mut bindposes,
        clips: &mut clips.assets,
        names: &mut clips.names,
        graphs: &mut graphs,
        idles: &mut idles,
        lights: level_lights.as_deref(),
        ambient: light.ambient,
        fills_from,
        root,
        made_clips: Vec::new(),
    };
    // The placeables whose model was made here, for `CCPlaceable::OnModelReady` (0x00751FB0) once all are drawn.
    let mut modelled: Vec<u32> = Vec::new();
    for ((id, placed, creature, model), look) in made.into_iter().zip(looks) {
        let entity = if let Some(model) = model {
            let (entity, _) = d.draw_placeable_as(&placed, &model);
            d.commands.entity(entity).insert(crate::world::interact::Usable);
            modelled.push(id);
            entity
        } else if creature {
            let (entity, built) = d.draw_creature(&placed, look.as_ref());
            d.animate_creature(entity, &placed, &built);
            entity
        } else {
            match d.draw_placeable(&placed) {
                Some((entity, _)) => {
                    d.commands.entity(entity).insert(crate::world::interact::Usable);
                    modelled.push(id);
                    entity
                }
                // Drawn as nothing, but known, so as not to be tried again.
                None => d.place(format!("placeable {}", placed.template), &placed),
            }
        };
        d.commands.entity(entity).insert(crate::scripting::ScriptObject(id));
        if !placed.active {
            d.commands.entity(entity).insert(Visibility::Hidden);
        }
        info!(
            "drawn as made: {} {}",
            if creature { "creature" } else { "placeable" },
            placed.template
        );
    }
    for id in modelled {
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| f.on_model_ready(id, false));
    }
}

/// A model drawn whole under its entity once it is added, lit as an object at `at` (the game's space): an arrow's
/// (arrows.rs, prj_base's ModelName), whose mesh an effect's model (render/vfx/start.rs's ModelEffect: its emitters and lights)
/// does not draw.
#[derive(Component, Clone, Debug)]
pub struct DrawModel {
    pub model: String,
    pub at: Vec3,
}

/// Each `DrawModel` added: its model's tree spawned under it, as a placeable's is.
pub fn draw_models(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    level_lights: Option<Res<LevelLights>>,
    mut assets: DrawAssets,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    added: Query<(Entity, &DrawModel), Added<DrawModel>>,
) {
    if added.is_empty() {
        return;
    }
    let (lamps, _) = level_lights
        .as_ref()
        .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut assets.meshes,
        standard: &mut assets.standard,
        statics: &mut assets.statics,
        terrains: &mut assets.terrains,
        skies: &mut assets.skies,
        clouds: &mut assets.clouds,
        vistas: &mut assets.vistas,
        distortions: &mut assets.distortions,
        waters: &mut assets.waters,
        flows: &mut assets.flows,
        lavas: &mut assets.lavas,
        characters: &mut assets.characters,
        images: &mut assets.images,
        defaults: &defaults,
        lamps,
        probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
        look: *look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    for (entity, drawn) in &added {
        let lighting = match level_lights.as_deref() {
            Some(lights) => lights.for_object(drawn.at + Vec3::Z, 1.5, light.ambient),
            None => ObjectLighting {
                lamps: Vec::new(),
                ambient: light.ambient,
                probe: None,
                owner_prop: false,
            },
        };
        let mut own = Assembly::default();
        spawn_model_tree(
            &mut loader,
            &mut commands,
            &mut bindposes,
            entity,
            &drawn.model,
            &lighting,
            None,
            &mut own,
            true,
        );
    }
}

/// A cutscene's figures (cutscene.rs's `Figure`: an actor with no creature of the area's) drawn into
/// their own entities, each from its template assembled and animated as an area's creature is, or as
/// its model alone; no object of the script world's.
pub fn draw_figures(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    level_lights: Option<Res<LevelLights>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut assets: DrawAssets,
    (mut bindposes, mut clips, mut graphs): (
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
        crate::audio::creature_sound::NamedClips,
        ResMut<Assets<AnimationGraph>>,
    ),
    mut figures: Query<(Entity, &mut crate::conversation::cutscene::Figure)>,
    mut paperdolls: Query<(Entity, &mut Paperdoll)>,
    mut idles: Local<HashMap<(String, String), Option<(Handle<AnimationClip>, f32)>>>,
    redressed: Query<(Entity, &Redress, &Transform, &crate::scripting::ScriptObject)>,
    mut doing: Query<(&mut crate::scripting::performer::Performer, &mut Walker), With<Redress>>,
    world: Option<Res<crate::scripting::ScriptWorld>>,
) {
    let Ok(root) = roots.single() else { return };
    if figures.iter().all(|(_, f)| f.drawn) && paperdolls.iter().all(|(_, p)| p.drawn) && redressed.is_empty() {
        return;
    }
    let (lamps, fills_from) = level_lights
        .as_ref()
        .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut assets.meshes,
        standard: &mut assets.standard,
        statics: &mut assets.statics,
        terrains: &mut assets.terrains,
        skies: &mut assets.skies,
        clouds: &mut assets.clouds,
        vistas: &mut assets.vistas,
        distortions: &mut assets.distortions,
        waters: &mut assets.waters,
        flows: &mut assets.flows,
        lavas: &mut assets.lavas,
        characters: &mut assets.characters,
        images: &mut assets.images,
        defaults: &defaults,
        lamps,
        probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
        look: *look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    let mut d = Drawing {
        loader: &mut loader,
        commands: &mut commands,
        bindposes: &mut bindposes,
        clips: &mut clips.assets,
        names: &mut clips.names,
        graphs: &mut graphs,
        idles: &mut idles,
        lights: level_lights.as_deref(),
        ambient: light.ambient,
        fills_from,
        root,
        made_clips: Vec::new(),
    };
    for (entity, mut figure) in &mut figures {
        if figure.drawn {
            continue;
        }
        figure.drawn = true;
        let placed = crate::world::area::Placed {
            template: figure.template.clone(),
            tag: figure.template.clone(),
            at: figure.at,
            turn: figure.turn,
            active: true,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: None,
        };
        // A figure of a template wears what its actor keeps on of that template's items (Actor::Bind's unmapped branch:
        // LoadFromCreatureTemplate, then ClearUnmaskedSlots, at 0x007E3928; the file's 255 keeps them all).
        let look = (figure.inventory != 255)
            .then(|| crate::creature::character::template_look(&install.0, &figure.template, Vec::new()))
            .flatten()
            .map(|mut look| {
                let inventory = i32::from(figure.inventory);
                look.equipment
                    .retain(|item| paragon_core::animation::character::cut_keeps(inventory, item.slot));
                look
            });
        let (entity, built) = d.draw_creature_into(entity, &placed, look.as_ref());
        // The scale its actor's bind gives the model (Actor::Bind 0x007E36B0, the model's slot 0xAC at 0x007E3B5F).
        if let Some(scale) = figure.scale {
            d.commands.entity(entity).insert(
                Transform::from_translation(figure.at)
                    .with_rotation(figure.turn)
                    .with_scale(Vec3::splat(scale)),
            );
        }
        d.animate_creature(entity, &placed, &built);
        info!("cutscene figure {}: {} meshes", figure.template, built.drawn);
    }
    // A creature a cut's actor dressed otherwise (`redraw_worn`), its figure drawn again on the entity the cut holds, where it
    // stands. Its walker and pause are made anew: it is frozen with no commands, as the bind and the release leave it.
    for (entity, redress, at, object) in &redressed {
        let Some(o) = world.as_ref().and_then(|w| w.0.get(object.0)) else {
            continue;
        };
        let placed = crate::world::area::Placed {
            template: o.resref.clone(),
            tag: o.tag.clone(),
            at: at.translation,
            turn: at.rotation,
            active: o.active,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: None,
        };
        // What it is doing goes through its new figure (as the hero's does, `refigure`): its commands, its walk, its drawn state.
        let kept = doing.get_mut(entity).ok().map(|(mut p, mut w)| {
            (
                std::mem::replace(
                    &mut *p,
                    crate::scripting::performer::Performer::new(AnimationNodeIndex::new(0), Default::default()),
                ),
                std::mem::take(&mut *w),
            )
        });
        let (entity, built) = d.draw_creature_into(entity, &placed, Some(&redress.0));
        d.animate_creature(entity, &placed, &built);
        d.commands.entity(entity).remove::<Redress>();
        if let Some((performer, walker)) = kept {
            d.commands
                .queue(move |world: &mut World| keep_through_redress(world, entity, performer, walker));
        }
    }
    // The character creation stage's paperdoll: the hero's looks as the scripts have them, standing in its pause. It has no
    // look-at (the paperdoll's own update never runs one, lib-agent-2's reading of 0x007B4BB0).
    for (entity, mut paper) in &mut paperdolls {
        if paper.drawn {
            continue;
        }
        paper.drawn = true;
        let placed = crate::world::area::Placed {
            template: if paper.look.is_some() {
                "paperdoll"
            } else {
                "default_player"
            }
            .into(),
            tag: "paperdoll".into(),
            at: paper.at,
            turn: paper.turn,
            active: true,
            vars: Vec::new(),
            floats: Vec::new(),
            texts: Vec::new(),
            importance: None,
            weapons_drawn: false,
            state: 0,
            rooms: (-1, -1),
            map_note: None,
            fields: Default::default(),
            reactions: Default::default(),
            saved: None,
        };
        let (entity, built) = d.draw_creature_into(entity, &placed, paper.look.as_ref());
        d.animate_creature(entity, &placed, &built);
        // The walker leaves it be (walk.rs): the stage turns it.
        d.commands
            .entity(built.figure)
            .remove::<crate::creature::lookat::LookAt>();
        d.commands.entity(entity).insert(crate::conversation::cutscene::Acting);
        info!("paperdoll: {} meshes", built.drawn);
    }
}

/// The figure of character creation's paperdoll (GUIPaperdoll's `PaperCreature`, tag "paperdoll"): drawn by `draw_figures`
/// from the looks it is given, a creature of its own and not the hero's model.
#[derive(Component, Clone)]
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub struct Paperdoll {
    /// The hero's looks; none before a race is chosen, when the figure is the default player's template (as the game shows
    /// a human man in the first page).
    pub look: Option<daolib_sys::Look>,
    /// Its appearance and gender (the template's, for no look).
    pub appearance: i32,
    pub gender: i32,
    pub at: Vec3,
    pub turn: Quat,
    pub drawn: bool,
}

/// The figure a portrait photographs (gui_portrait.rs): drawn by `draw_sitters` into its entity from the looks given, a
/// creature of its own that nothing moves or lights (no clips, no walker, no look-at, no level of detail chosen: its
/// level 0 meshes alone, inferred, #169), on the parent the studio puts it under. A party picker's stage clone
/// (picker_stage.rs) is one too, `posed`.
#[derive(Component)]
pub struct Sitter {
    /// The template or model named where there are no looks.
    pub file: String,
    pub look: Option<daolib_sys::Look>,
    /// The portrait probe's reflection cube, its only probe (whose irradiance is zero).
    pub cube: String,
    pub drawn: bool,
    /// Whether its owner plays clips on it and runs its look-at (`GameModePartyPicker::CreateStageClone` 0x007662A0: the
    /// clone's animation base and its look-at, enabled): its bones are clip targets of a player on its own entity, which
    /// is given its [`ClipTree`], and its figure its look-at (`LookAt::enabled_by_owner`). The portrait's sitter has neither.
    pub posed: bool,
}

/// Each sitter not yet drawn: its figure under it, lit by no lamp and its probe's cube alone (the studio sets its
/// materials' lights), its rest translations kept for the pose the studio gives its bones.
pub fn draw_sitters(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    look: Res<AreaLook>,
    mut assets: DrawAssets,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut sitters: Query<(Entity, &mut Sitter)>,
) {
    if sitters.iter().all(|(_, s)| s.drawn) {
        return;
    }
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut assets.meshes,
        standard: &mut assets.standard,
        statics: &mut assets.statics,
        terrains: &mut assets.terrains,
        skies: &mut assets.skies,
        clouds: &mut assets.clouds,
        vistas: &mut assets.vistas,
        distortions: &mut assets.distortions,
        waters: &mut assets.waters,
        flows: &mut assets.flows,
        lavas: &mut assets.lavas,
        characters: &mut assets.characters,
        images: &mut assets.images,
        defaults: &defaults,
        lamps: Vec::new(),
        probes: Vec::new(),
        look: *look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    for (entity, mut sitter) in &mut sitters {
        if sitter.drawn {
            continue;
        }
        sitter.drawn = true;
        loader.probes = vec![LevelProbe {
            at: Vec3::ZERO,
            irradiance: [0.0; 48],
            cube: sitter.cube.clone(),
            room: None,
        }];
        let lighting = ObjectLighting {
            lamps: Vec::new(),
            ambient: Vec3::ZERO,
            probe: Some(0),
            owner_prop: false,
        };
        let built = spawn_creature(
            &mut loader,
            &mut commands,
            &mut bindposes,
            entity,
            &sitter.file,
            sitter.look.as_ref(),
            &lighting,
            sitter.posed.then_some(entity),
        );
        commands
            .entity(built.figure)
            .remove::<crate::creature::model_lod::ModelLods>();
        commands.entity(entity).insert(ClipRest(built.rest.clone()));
        if let Some(appearance) = built.appearance.filter(|_| sitter.posed) {
            commands.entity(entity).insert(ClipTree {
                appearance,
                gender: built.gender,
            });
            // No seed: `make` draws nothing from it.
            let look = crate::creature::lookat::make(&install.0, appearance, built.gender, &built.look_bones, 0);
            if let Some(look) = look {
                commands.entity(built.figure).insert(look.enabled_by_owner());
            }
        }
        info!("portrait sitter {}: {} meshes", sitter.file, built.drawn);
    }
}

fn spawn_creature(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    parent: Entity,
    file: &str,
    look: Option<&daolib_sys::Look>,
    lighting: &ObjectLighting,
    animated_by: Option<Entity>,
) -> Creature {
    let _phase = daolib_sys::profile::phase("spawn_creature (self)");
    let install = loader.install;
    // A creature's template (PARAGON_CHARACTER naming a .utc) is assembled from its parts; any
    // other name is one model.
    let mut assembly = Assembly::default();
    let mut appearance = None;
    // Whether the head's setup reached its tail (core's `HeadPartsSetup::built`), where the model is scaled.
    let mut head_built = false;
    let mut gender = 1;
    let mut weapons: Vec<crate::creature::character::WeaponPart> = Vec::new();
    let mut models = vec![file.to_owned()];
    // How many of the models are the body's; the head's parts follow.
    let mut body = usize::MAX;
    // The names its holder draws nothing for at a level (the head's eyes and lashes at 2 and 3); a weapon's own holder has none.
    let mut lod_undrawn = paragon_core::rendering::model_node::LodUndrawn::default();
    let no_undrawn = paragon_core::rendering::model_node::LodUndrawn::default();
    // Or, given its looks as the scripts left them, from those.
    let parts = match loader.prepared_parts(file, look) {
        Some(parts) => parts,
        None => match look {
            Some(look) => Some(crate::creature::character::assemble_look(install, look)),
            None => crate::creature::character::has_template(install, file).then(|| {
                let _phase = daolib_sys::profile::phase("character::assemble");
                crate::creature::character::assemble(install, file)
            }),
        },
    };
    if let Some(parts) = parts {
        match parts {
            Ok(parts) => {
                info!("{file}: {parts:?}");
                lod_undrawn = parts.lod_undrawn.clone();
                for (model, tint, slot) in &parts.tints {
                    if let Ok(read) = install.read(tint).and_then(|b| convert::tint(&b)) {
                        assembly.item_tints.insert(model.to_ascii_lowercase(), read);
                        if let Some(slot) = slot {
                            assembly.item_slots.insert(model.to_ascii_lowercase(), *slot);
                        }
                    }
                }
                appearance = parts.appearance;
                gender = parts.gender;
                weapons = parts.weapons.clone();
                models = parts.skeleton.into_iter().chain(parts.pieces).collect();
                let skin_of = |name: Option<&String>| {
                    name.filter(|t| !t.is_empty())
                        .map(|t| if t.contains('.') { t.clone() } else { format!("{t}.tnt") })
                        .and_then(|f| install.read(&f).and_then(|b| convert::tint(&b)).ok())
                };
                assembly.morph_skin = skin_of(parts.head.as_ref().and_then(|h| h.tints.first()));
                // The head's setup once the model is loaded (CAppearance::SetupHeadParts 0x006BFCD0): the tint files
                // of the template's rows, and what they are written on by the model's kind.
                {
                    use paragon_core::animation::character::{
                        HeadTintFiles, MODEL_KIND_S, MODEL_KIND_W, model_kind_of_row, setup_head_parts,
                    };
                    let [skin, hair, eyes, tattoo, tattoo_mask, body_tint, body_mask] = &parts.head_tints;
                    let colours = |name: &String| skin_of(Some(name)).map(|t| t.map(|v| v.to_array()));
                    let files = HeadTintFiles {
                        body: colours(body_tint),
                        skin: colours(skin),
                        eyes: colours(eyes),
                        hair: colours(hair),
                        tattoo: colours(tattoo),
                    };
                    let kind = appearance.map_or(0, |row| {
                        model_kind_of_row(row, || {
                            install
                                .worksheet_cell(2, row, "ModelType")
                                .ok()
                                .and_then(|c| c.text().map(str::to_owned))
                        })
                    });
                    // The one model's nodes, which a whole model's setup looks its body's mesh up in.
                    let body_nodes: Vec<String> = if matches!(kind, MODEL_KIND_S | MODEL_KIND_W) {
                        models
                            .first()
                            .and_then(|m| loader.model(m))
                            .map(|m| m.nodes().into_iter().map(|n| n.name).collect())
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    let setup = setup_head_parts(kind, parts.head.is_some(), &files, body_mask, tattoo_mask, |node| {
                        body_nodes.iter().any(|n| n.eq_ignore_ascii_case(node))
                    });
                    head_built = setup.built;
                    // Which nodes carry a part's block is BodyModels' (0x0074B7E0): where no file gave the body's block
                    // a skin, the parts are left with their own.
                    assembly.skin = setup
                        .parts_skin
                        .filter(|_| files.body.is_some() || files.skin.is_some())
                        .map(|block| block.map(Vec4::from_array));
                    assembly.morphless_head = setup.built && parts.head.is_none();
                    assembly.head_setup = setup;
                }
                if let Some(head) = parts.head {
                    // The morph's tints by the part they colour: by the part's name, as lib-agent read
                    // the slots (0 skin for the head, 2 eyes, 3 hair). The neck piece (apr_base's
                    // Neck_Model) is loaded and tinted as the head's, but its meshes are spawned
                    // hidden (`is_stump`).
                    let necks = models.iter().filter(|m| m.to_ascii_lowercase().contains("_hed_"));
                    for part in head.parts.iter().filter(|p| !p.is_empty()).chain(necks) {
                        let lower = part.to_ascii_lowercase();
                        let Some(slot) = tint_slot(&lower) else { continue };
                        if let Some(name) = head.tints.get(slot).filter(|t| !t.is_empty())
                            && let Ok(tint) = install.read(&format!("{name}.tnt")).and_then(|b| convert::tint(&b))
                        {
                            assembly.tints.insert(lower, tint);
                        }
                    }
                    // A tint slot not named leaves its block at the constructor's defaults (`TintBlock::TintBlock` 0x00748280: an empty
                    // name, (0,0,0,0) at +0x1C and +0x2C, (1,1,1,1) in the eight from +0x3C to +0xAC; DAOLib dev/CHARACTERS.md, "A tint
                    // block's defaults", lib-agent-3 2026-11-06), so the tattoo's four colours are white where its slot is empty.
                    let slot_tint = |slot: usize| {
                        head.tints.get(slot).filter(|t| !t.is_empty()).and_then(|name| {
                            install
                                .read(&format!("{name}.tnt"))
                                .and_then(|b| convert::tint(&b))
                                .ok()
                        })
                    };
                    // The tattoo's tint block is block 6 itself (`ApplyTattooTintParameters` 0x006AB170 at 0x006BDB06, DAOLib dev/CHARACTERS.md,
                    // "The tattoo's block"): its +0x4C, +0x5C, +0x6C and +0x3C, the file's labels 14000, 14001, 14002 and 14006
                    // (`TintFile::Load` 0x00749600), go into elements 1 to 4 of `mml_vTattooParameters`.
                    let white = paragon_core::animation::character::TINT_BLOCK_DEFAULT_COLOUR;
                    assembly.tattoo_colours = Some(slot_tint(6).map_or([white; 4], |t| {
                        paragon_core::animation::character::TATTOO_TINT_LABELS
                            .map(|label| convert::tint_label(&t, label).map_or(white, |v| v.to_array()))
                    }));
                    // Each facial-hair mesh's colour (`ApplyFacialHairColor` 0x006A0FA0): its block's +0x4C, the file's label
                    // 14000 (the tint's vector 2 here), white where the slot names no file; set over the morph's own.
                    for (node, slot) in paragon_core::animation::character::FACIAL_HAIR_SLOTS {
                        let colour = paragon_core::animation::character::apply_facial_hair_color(
                            slot_tint(slot).map(|t| t[2].to_array()),
                        );
                        assembly
                            .facial_hair
                            .insert(node.to_owned(), Vec4::from_array(colour).truncate());
                    }
                    assembly.offsets = head
                        .bones
                        .iter()
                        .map(|(name, at)| (name.to_ascii_lowercase(), Vec3::from_array(*at)))
                        .collect();
                    assembly.parameters = head
                        .parameters
                        .into_iter()
                        .map(|(name, p)| (name.to_ascii_lowercase(), morph_node_parameters(&p)))
                        .collect();
                    body = models.len();
                    models.extend(head.parts.into_iter().filter(|p| !p.is_empty()));
                    assembly.places = head
                        .meshes
                        .into_iter()
                        .map(|(name, places)| (name.to_ascii_lowercase(), places))
                        .collect();
                }
            }
            Err(e) => warn!("{file}: {e}"),
        }
    }
    // The models hang from a body node, which the tilt turns (tilt.rs): the creature's own
    // transform stays its place and facing.
    //
    // The appearance's ModelScaleX/Y/Z (apr_base) scale it, as the exe scales the model's root node once its head is built
    // (CAppearance::ApplyModelScale 0x006A13C0 -> Object::SetRootNodeScale 0x00542FE0): the hook nodes, weapons and effects
    // hang under it and take the scale; the walk capsule is not in it. SetupHeadParts calls it only where it reaches its
    // tail (0x006BFCD0, core's `HeadPartsSetup::built`): the model kinds h and p, and s and w with a `mesh1` node.
    let model_scale = appearance
        .filter(|_| head_built)
        .and_then(|row| {
            paragon_core::animation::character::model_scale(|column| {
                install
                    .worksheet_cell(2, row, column)
                    .ok()
                    .and_then(|c| c.number())
                    .map(|n| n as f32)
            })
        })
        .map_or(Vec3::ONE, Vec3::from_array);
    let body_node = commands
        .spawn((
            Name::new("body"),
            Transform::from_scale(model_scale),
            Visibility::default(),
            crate::creature::tilt::Body::default(),
            crate::creature::figure::FigureOf(parent),
            ChildOf(parent),
        ))
        .id();
    let mut drawn = 0;
    // Each mesh drawn and the levels of detail it is drawn at (model_lod.rs).
    let mut lods: Vec<(Entity, u8)> = Vec::new();
    for (i, model) in models.iter().enumerate() {
        // Its physics file, for the effects whose particles are born on the creature (vfx.rs).
        commands.spawn((
            crate::creature::model_parts::PhysicsPart {
                model: model.clone(),
                scope: body_node,
                order: i as u32,
                item: false,
            },
            ChildOf(body_node),
        ));
        assembly.head_part = i >= body;
        drawn += spawn_model_tree(
            loader,
            commands,
            bindposes,
            body_node,
            model,
            lighting,
            animated_by,
            &mut assembly,
            i == 0,
        );
        let meshes = std::mem::take(&mut assembly.meshes);
        // The part's files at levels 2 and 3, each spawned as a part over the skeleton's bones, its meshes drawn at
        // the levels it serves. A head part's lower files take the morph as its level 0 file does, by mesh node name
        // (`Assembly::parameters`, `places`): in the engine a morph node's material parameters are set on the node at
        // every level (0x005696E0, from ObjectNodeMesh's slot 20, 0x0055B540), but its vertices only where their count
        // is the mesh's (0x0057D430: the node's count against the chunk's +0x4C), which a lower head's never is
        // (Morrigan's FaceM1: 2280 in hf_genfl_morrigan.mor, 594 in hf_uhm_basa_2), so a head further off has its
        // model's own shape and the morph's textures, tints and bone offsets. The lower file's face bones are the
        // level 0 head's: the engine loads the lower head anew with its own rest, taken here to be the level 0 head's
        // (inferred, #169).
        let mut files = vec![(model.clone(), meshes)];
        for lod in [2, 3] {
            let Some(file) = crate::creature::character::lod_file(install, &lod_undrawn, model, lod) else {
                continue;
            };
            if files.iter().any(|(f, _)| *f == file) || !lod_drawable(loader, &file) {
                continue;
            }
            if let Some(slot) = assembly.item_slots.get(&model.to_ascii_lowercase()).copied() {
                assembly.item_slots.insert(file.to_ascii_lowercase(), slot);
            }
            for tints in [&mut assembly.item_tints, &mut assembly.tints] {
                if let Some(tint) = tints.get(&model.to_ascii_lowercase()).copied() {
                    tints.insert(file.to_ascii_lowercase(), tint);
                }
            }
            assembly.head_part = false;
            assembly.lower_head = i >= body;
            drawn += spawn_model_tree(
                loader,
                commands,
                bindposes,
                body_node,
                &file,
                lighting,
                animated_by,
                &mut assembly,
                false,
            );
            assembly.lower_head = false;
            files.push((file, std::mem::take(&mut assembly.meshes)));
        }
        lods.extend(lod_masks(install, &lod_undrawn, model, files));
    }
    // Weapons, sheathed: each model's tree under the body's prop node it hangs from.
    // Each weapon held by a holder under its sheathed node, and moved to its drawn node in combat
    // (scripting/commands.rs's `stance`).
    let mut wielded = Vec::new();
    let equipment = match look {
        Some(look) => look.equipment.clone(),
        None => template_equipment(install, file),
    };
    // A table's cell as a number: apr_base 2, bitm_base 6 and weaponparts 91, as the exe numbers them.
    let cell = |table: i32, row: Option<i32>, column: &str| {
        install
            .worksheet_cell(table, row?, column)
            .ok()
            .and_then(|c| c.number())
    };
    // The base item in a slot of the equipment (0 the main hand, 1 the off hand, 4 the chest): the look's own where it
    // gives one, else its template's.
    let base_of = |slot: i32| {
        equipment
            .iter()
            .find(|i| i.slot == slot && i.base_item > 0)
            .map(|i| i.base_item)
            .or_else(|| base_item_of(install, &equipment, slot))
    };
    const CHEST: i32 = 4;
    let chest_base = base_of(CHEST);
    for weapon in &weapons {
        // The push off the body on a node (`weapon_offset`): the node's row of weaponparts is its base item's Wear or
        // Wield cell of its hand, as AttachWeaponPart's callers read it (DAOLib dev/CHARACTERS.md, "Where a weapon hangs").
        let weapon_base = base_of(weapon.slot - MAIN_HAND_SLOT);
        let offset = |table: i32, row: Option<i32>| cell(table, row, "WeaponOffset");
        let push_on = |column: &str| {
            let part = cell(6, weapon_base, column).map(|row| row as i32);
            paragon_core::animation::character::weapon_offset(
                offset(91, part).map(|flag| flag != 0.0),
                gender,
                offset(2, appearance).map(|v| v as f32),
                offset(6, chest_base).map(|v| v as f32),
                offset(6, weapon_base).map(|v| v as f32),
            )
        };
        let (wear, wield) = if weapon.slot == MAIN_HAND_SLOT {
            ("WearR", "WieldR")
        } else {
            ("WearL", "WieldL")
        };
        // A body without the node (the revenant's cn_bdy_reva_0 has no prop10 or prop11: its sword and shield are its
        // own RightSpawn and LeftSpawn meshes): AttachWeaponToNode (0x00A66B70) finds no node and attaches nothing, no
        // fallback, its callers going on (DAOLib dev/CHARACTERS.md, "A node the body lacks", 44788f4). Inferred
        // (#169): a weapon attached nowhere is not drawn.
        // The node and the push along the creature's +y, in the node's own frame, a translation only
        // (`attach_weapon_to_node`): the node's turn is its rest's in the model's space, where the creature's is none.
        let push = |node: &str, push: f32| {
            let bone = assembly.bones.get(node).copied();
            let turn = bone.map(|_| {
                let rest = assembly
                    .rest
                    .get(node)
                    .map_or(Quat::IDENTITY, |m| m.to_scale_rotation_translation().1);
                paragon_core::math::Quat::from_array(rest.to_array())
            });
            let at = paragon_core::animation::character::attach_weapon_to_node(
                turn,
                paragon_core::math::Quat::IDENTITY,
                push,
            )?;
            Some((bone?, Transform::from_translation(Vec3::from_array(at.to_array()))))
        };
        let Some((sheathed, at_sheathed)) = push(&weapon.sheathed, push_on(wear)) else {
            debug!(
                "{}: the body has no {}, so it is not attached",
                weapon.model, weapon.sheathed
            );
            continue;
        };
        let holder = commands
            .spawn((
                Name::new(format!("{} held", weapon.model)),
                at_sheathed,
                Visibility::default(),
                ChildOf(sheathed),
            ))
            .id();
        commands.spawn((
            crate::creature::model_parts::PhysicsPart {
                model: weapon.model.clone(),
                scope: holder,
                order: 0,
                item: true,
            },
            ChildOf(holder),
        ));
        // Its tint and heraldry, its slot's (EquipWeaponModel 0x006A6940), at each of its models.
        let weapon_tint = weapon
            .tint
            .as_ref()
            .and_then(|tint| install.read(tint).and_then(|b| convert::tint(&b)).ok());
        let weapon_assembly = |model: &str| Assembly {
            item_tints: weapon_tint
                .iter()
                .map(|tint| (model.to_ascii_lowercase(), *tint))
                .collect(),
            heraldry: weapon.heraldry.clone(),
            ..Assembly::default()
        };
        let mut own = weapon_assembly(&weapon.model);
        drawn += spawn_model_tree(
            loader,
            commands,
            bindposes,
            holder,
            &weapon.model,
            lighting,
            None,
            &mut own,
            true,
        );
        // A weapon's model is changed with the body's (AnimBaseWield's slot 0x44, 0x00A669C0: the body's, then its two
        // held items').
        let mut files = vec![(weapon.model.clone(), std::mem::take(&mut own.meshes))];
        for lod in [2, 3] {
            let Some(file) = crate::creature::character::lod_file(install, &no_undrawn, &weapon.model, lod) else {
                continue;
            };
            if files.iter().any(|(f, _)| *f == file) || !lod_drawable(loader, &file) {
                continue;
            }
            let mut variant = weapon_assembly(&file);
            drawn += spawn_model_tree(
                loader,
                commands,
                bindposes,
                holder,
                &file,
                lighting,
                None,
                &mut variant,
                true,
            );
            files.push((file, variant.meshes));
        }
        lods.extend(lod_masks(install, &no_undrawn, &weapon.model, files));
        let drawn_at = push(&weapon.drawn, push_on(wield));
        wielded.push(Wielded {
            holder,
            slot: weapon.slot,
            sheathed: (sheathed, at_sheathed),
            drawn: drawn_at,
        });
    }
    let record = weapon_record(install, appearance, &equipment);
    let arrangements = built_arrangements(install, appearance, gender, &equipment, record);
    if !wielded.is_empty() {
        info!("{file}: fights in the weapon set record {record}");
    }
    if !wielded.is_empty() {
        commands.entity(body_node).insert(Weapons(wielded));
    }
    // Drawn at level 0 until the first choice; the other levels' meshes hidden.
    for &(mesh, levels) in &lods {
        if levels & paragon_core::rendering::model_node::level_bit(0) == 0 {
            commands.entity(mesh).insert(Visibility::Hidden);
        }
    }
    commands
        .entity(body_node)
        .insert(crate::creature::model_lod::ModelLods::new(lods));
    let face = {
        let mut all = assembly.bones.clone();
        all.extend(assembly.face_bones.iter().map(|(k, v)| (k.clone(), *v)));
        crate::creature::face::rig(loader.install, &models, &all, &assembly.parent_of, &assembly.written)
    };
    Creature {
        figure: body_node,
        models,
        appearance,
        gender,
        drawn,
        bind: paragon_core::game_modes::staging::EYE_NODES
            .iter()
            .filter_map(|name| Some((name.to_string(), assembly.rest.get(*name)?.w_axis.truncate())))
            .collect(),
        rest: assembly.translations.into_iter().collect(),
        record,
        arrangements,
        look_bones: crate::creature::lookat::BONES
            .iter()
            .filter_map(|n| assembly.bones.get(*n).map(|e| ((*n).to_owned(), *e)))
            .collect(),
        face,
    }
}

/// The asset stores a level's drawing adds to, as one system parameter.
#[derive(bevy::ecs::system::SystemParam)]
pub struct DrawAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    standard: ResMut<'w, Assets<StandardMaterial>>,
    statics: ResMut<'w, Assets<DaoStatic>>,
    terrains: ResMut<'w, Assets<crate::render::material::DaoTerrain>>,
    skies: ResMut<'w, Assets<crate::render::material::DaoSky>>,
    clouds: ResMut<'w, Assets<crate::render::material::DaoClouds>>,
    vistas: ResMut<'w, Assets<crate::render::material::DaoVista>>,
    distortions: ResMut<'w, Assets<crate::render::material::DaoDistortion>>,
    waters: ResMut<'w, Assets<crate::render::material::DaoWater>>,
    flows: ResMut<'w, Assets<crate::render::material::DaoFlowingWater>>,
    lavas: ResMut<'w, Assets<crate::render::material::DaoLava>>,
    characters: ResMut<'w, Assets<crate::render::material::DaoCharacter>>,
    images: ResMut<'w, Assets<Image>>,
}

/// What the area places, on its level: its placeables by their models and its active creatures
/// assembled from their templates, each where the area puts it and turned as it says, in the
/// level's (the game's) space. A humanoid stands in the humanoid blend tree's "pause", the rest
/// every animation returns to (mh_m.p.ani, from a random phase), and one whose template enables
/// the ambient system plays its pattern's batches (ambient.rs). The overlay tree's head and eyes
/// (mh_o.headmid) are not layered on yet.
///
/// The area is one of an area list (`CSAreaList`, module +0x2CC): a list's load builds every area of it (the swap's step 9,
/// `CSAreaList::LoadAreas` called at 0x006C8D5F; each area made at 0x006FAD72 and loaded at 0x006FAD84, its struct in the save
/// tree found at 0x006FACBB and an area already made found at 0x006FACDF), the one shown drawn and the others made alone.
pub fn spawn_area(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    shown: Res<AreaToShow>,
    level_lights: Option<Res<LevelLights>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut assets: DrawAssets,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut clips: crate::audio::creature_sound::NamedClips,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    (mut module_loaded, mut shown_area, warm, mut script_cache, mut fixtures, mut kept, tree, mut camera): (
        ResMut<ModuleLoaded>,
        ResMut<ShownArea>,
        Option<Res<WarmUp>>,
        ResMut<crate::scripting::ScriptCache>,
        ResMut<crate::world::area::Fixtures>,
        ResMut<crate::world::area::KeptAreas>,
        Res<crate::save::savegame::SaveTree>,
        MessageWriter<crate::camera::CameraTarget>,
    ),
) {
    let (Some(area), Ok(root)) = (&shown.0, roots.single()) else {
        return;
    };
    if let Some(handle) = warm.and_then(|w| w.0.lock().ok()?.take()) {
        let _phase = daolib_sys::profile::phase("waiting for the warm-up");
        let _ = handle.join();
    }
    let _phase = daolib_sys::profile::phase("spawn_area (self)");
    // An area of the list in memory is entered as it is: every area of a list is built at the list's load
    // (`CSAreaList::LoadAreas` 0x006FABB0) and kept until the list is dropped (0x006FBEE0), so a transition within the list
    // finds its objects made (`draw_made` draws them). Another list's area is built from the save tree's struct
    // (transition.rs), as a first visit is from its file, under the ids the tree kept.
    let kept_area =
        paragon_core::world::transition::area_named(&world.0, &area.tag).filter(|id| kept.0.contains_key(id));
    let area_object = match kept_area {
        Some(id) => id,
        None => make_area_object(&mut world.0, area), // CALL 0x006FAD72
    };
    shown_area.0 = Some(area_object);
    // The module's load, as the engine raises it (lib-agent-2, 0x00605430): MODULE_LOAD (20) and,
    // for a new game, MODULE_START (19), to the module (world::area::send_module_events queues them with the module as the
    // target and no script of their own, so the queue's drain runs the target's event script). That script is the campaign's
    // (singleplayer.cif through core's CampaignOf, scripting::world_of_campaign: sp_module), so they reach it.
    // The hero's event script is default_player.utc's, given when the world is made
    // (scripting::world_of_campaign).
    // The hero in it, and its area list the current one, which GetObjectByTag searches (World::by_tag).
    paragon_core::world::area::enter_area(&mut world.0, area_object);
    if module_loaded.from_save {
        paragon_core::game::party::adopt_party(&mut world.0, area_object);
        // The load runs in mode 9 (Loading), state 2 (a saved game's load), until the area's last load event has run
        // (savegame::end_loading).
        world.0.begin_loading(2);
        // The save's load worker ends by setting the loading mode's LOD gate (`GameModeLoading::Worker` 0x006C65C6).
        world.0.set_loading_lod();
    }
    if paragon_core::world::area::module_events_due(module_loaded.sent, module_loaded.held) {
        module_loaded.sent = true;
        let (from_save, cache) = (module_loaded.from_save, &mut *script_cache);
        send_module_events(&mut world.0, from_save, &install.0, cache, None); // CALL 0x00605430 at 0x006C7B83
        // The game load's step 0xB, once a load (CALL 0x0069DBB0 at 0x006C7F2B): the hero's module ENTER (and DEATH).
        if !paragon_core::game::party::selection::load_from_savegame(&mut world.0) {
            // `FailLoad(0x23)`, the CALL of 0x006C5A60 in `UpdateGameLoad` (0x006C76F0).
            let failure = world.0.fail_load(paragon_core::gui::mode_effects::FAIL_CHARACTER);
            warn!(
                "game load: the party's hero is not made ({})",
                failure.reason.unwrap_or_default()
            );
        }
    }
    if let Some(kept_area) = kept_area.and_then(|id| kept.0.get(&id)) {
        // Its script triggers' outlines, the regions a creature is sought in while it is shown (aoe.rs `regions_at`).
        world.0.triggers = kept_area.outlines.clone();
        info!("area {}: entered as the list in memory keeps it", area.tag);
    } else {
        let (lamps, fills_from) = level_lights
            .as_ref()
            .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
        let mut loader = Loader {
            install: &install.0,
            shared: install.0.clone(),
            definitions: &definitions.0,
            meshes: &mut assets.meshes,
            standard: &mut assets.standard,
            statics: &mut assets.statics,
            terrains: &mut assets.terrains,
            skies: &mut assets.skies,
            clouds: &mut assets.clouds,
            vistas: &mut assets.vistas,
            distortions: &mut assets.distortions,
            waters: &mut assets.waters,
            flows: &mut assets.flows,
            lavas: &mut assets.lavas,
            characters: &mut assets.characters,
            images: &mut assets.images,
            defaults: &defaults,
            lamps,
            probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
            look: *look,
            cache: Cache::default(),
            pending: Vec::new(),
        };
        // Each creature's looks, a save's where a save keeps it (`character::saved_look`), and its files made ready on the
        // pool while the placeables are drawn.
        let creature_looks = creature_looks_of(&install.0, area);
        loader.prepare_creatures(
            area.creatures
                .iter()
                .zip(&creature_looks)
                .map(|(placed, look)| (placed.template.clone(), look.clone())),
        );
        // Each idle clip as Bevy's, by the clip and the creature whose rest it is made against.
        let mut idles: HashMap<(String, String), Option<(Handle<AnimationClip>, f32)>> = HashMap::default();
        let mut d = Drawing {
            loader: &mut loader,
            commands: &mut commands,
            bindposes: &mut bindposes,
            clips: &mut clips.assets,
            names: &mut clips.names,
            graphs: &mut graphs,
            idles: &mut idles,
            lights: level_lights.as_deref(),
            ambient: light.ambient,
            fills_from,
            root,
            made_clips: Vec::new(),
        };

        // The list's areas, each loaded in its entry's turn (`CSAreaList::LoadAreas` 0x006FABB0, the swap's step 9): the one
        // shown drawn, the others' objects made and none drawn, their waiting objects added with their SPAWNs before the
        // area's load events (step 0xB, `IsAnyObjectLoading` 0x006C6EE0 for every area of the list).
        let detail = world.0.interface.graphics_detail_level;
        let to_build = paragon_core::world::transition::areas_to_build(&world.0, area_object); // CALL 0x006C8D5F
        for tag in to_build {
            if paragon_core::world::transition::area_named(&world.0, &tag) == Some(area_object) {
                let made = make_area_contents(
                    &mut world,
                    &install,
                    &mut script_cache,
                    area,
                    area_object,
                    &creature_looks,
                    Some(&mut d),
                );
                info!(
                    "area {}: {} placeables and {} creatures placed, {} meshes",
                    area.tag, made.placeables, made.creatures, made.drawn
                );
                // The area's script triggers and their outlines, which a creature's regions are sought among (aoe.rs
                // `regions_at`).
                world.0.triggers = made.outlines.clone();
                keep_area(&mut fixtures, &mut kept, area_object, area.clone(), made, Vec::new());
                continue;
            }
            let mut other = match crate::world::area::Area::read(&install.0, &tag) {
                Ok(other) => other,
                Err(e) => {
                    warn!("area list: {tag}: {e}");
                    continue;
                }
            };
            let rooms = match tree.area(&other.tag) {
                Some(saved) => {
                    crate::save::savegame::overlay_area(&mut other, &saved, detail); // CALL 0x0068B383
                    saved.rooms_viewed.clone()
                }
                None => {
                    other.select_creatures(detail); // CALL 0x00688691
                    Vec::new()
                }
            };
            let other_object = make_area_object(&mut world.0, &other); // CALL 0x006FAD72
            let looks = creature_looks_of(&install.0, &other);
            let made = make_area_contents(
                &mut world,
                &install,
                &mut script_cache,
                &other,
                other_object,
                &looks,
                None,
            );
            info!(
                "area list: {} built with {} placeables and {} creatures, not shown",
                other.tag, made.placeables, made.creatures
            );
            keep_area(&mut fixtures, &mut kept, other_object, other, made, rooms);
        }
    }
    // After the creatures' SPAWNs: the hero ENTERs the area, then the area's load steps follow.
    // The module's ENTER is the game load's (`CCPlayer::LoadFromSavegame` 0x0069DBB0, with the module's events above), not
    // an area's.
    // The load's routine is over and the area's load steps follow: the kind 6 set (`SetLoadKind` 0x006C63F0 from the routine's
    // end), whose `BeginFade` (0x006C60F0) re-targets the explore camera at the controlled creature, sets its reset and lands it
    // with one long step: `Camera::begin_fade`, which waits in the camera for the creature to be followed (spawned after the
    // area in a transition). `SetTarget` 0x007EE840 is called at 0x006C610B, `CameraRig::Update` 0x006C4C60 at 0x006C613D.
    if world.0.begin_area_load_steps() {
        camera.write(crate::camera::CameraTarget::Faded);
    }
    // CCArea::AddObject (0x0068BF90) queues the area's ENTER only where the area has it enabled (`IsEventTypeEnabled`
    // 0x006800F0, tested at 0x0068C06F, the jump to SetCurrent past the queueing).
    if !world
        .0
        .get(area_object)
        .is_some_and(|a| a.disabled_events.contains(&EVENT_ENTER))
    {
        let mut e = paragon_core::scripting::events::EventData::new(EVENT_ENTER);
        e.target = area_object;
        // ENTER's creator is the controlled creature, as CCArea::AddObject 0x0068BF90 queues it for that one alone
        // (CCPlayer::GetControlledCreature 0x0069D2E0, the field GetControlledCreatureId 0x005D5CA0 does; paragon-agent-2's
        // reading with #292); at a first load it is the hero.
        e.creator = paragon_core::game::party::controlled(&world.0);
        let at = world.0.now;
        world.0.queue(paragon_core::scripting::events::Queued {
            at,
            event: e,
            script: None,
        });
    }
    // The area's load steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0, the CALL at 0x006C9705): the world map's pins
    // and POSTTRANSITION, then the area's SPECIAL, PRELOADEXIT and POSTLOADEXIT (40, 38 and 39; 41, 42 and 43 after a saved
    // game's load). Paragon has its rooms in at once.
    paragon_core::world::area::area_load_steps(&mut world.0, area_object, module_loaded.from_save);
    // The load is over for the areas that follow (a transition sends 38 and 39).
    module_loaded.from_save = false;
}

/// script.ldf's `EVENT_TYPE_ENTER`: stored by `CCArea::AddObject` at 0x0068C0A4.
const EVENT_ENTER: i32 = 0x8;

/// What an area's load made of its objects ([`make_area_contents`]).
struct MadeObjects {
    triggers: std::collections::HashMap<u32, crate::world::area::TriggerShape>,
    outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The objects of the area's own sound list, in its order.
    sounds: Vec<u32>,
    placeables: usize,
    creatures: usize,
    drawn: usize,
}

/// The area as an object of the script world (`CCArea::CCArea`, made by `CSAreaList::LoadAreas` 0x006FABB0 under the id the save
/// tree's struct holds, else the one its entry of the list holds, else a new one: core's `area_id_asked`): its file's whole
/// VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...), then what the save tree kept of it over those.
fn make_area_object(world: &mut paragon_core::world::World, area: &crate::world::area::Area) -> u32 {
    let now = world.now;
    let asked = paragon_core::world::transition::area_id_asked(world, &area.tag, area.saved_id); // 0x006FAC4F, 0x006FACD1
    let id = paragon_core::world::area::add_area_object(
        world,
        asked,
        &area.tag,
        &area.script,
        area.declared_locals(),
        area.name_strref.map(|s| s as i32),
    );
    // The area's minimum creature importance (+0x23C), which its save writes (`CCArea::WriteToSave` 0x00683C80).
    if let (Some(min), Some(a)) = (area.min_importance, world.get_mut(id)) {
        a.state
            .insert(paragon_core::world::area_index::AREA_MIN_IMPORTANCE, min);
    }
    // What the save tree kept of the area object itself: its variables and effects, over the file's.
    if let Some((vars, effects)) = &area.saved_state
        && let Some(a) = world.get_mut(id)
    {
        crate::save::savegame::apply_area_state(a, vars, effects, now);
    }
    id
}

/// Each creature's looks, a save's where a save keeps it (`character::saved_look`).
fn creature_looks_of(install: &Index, area: &crate::world::area::Area) -> Vec<Option<daolib_sys::Look>> {
    area.creatures
        .iter()
        .map(|placed| match &placed.saved {
            Some(crate::save::savegame::SavedObject::Creature(saved)) => {
                crate::creature::character::saved_look(install, &placed.template, saved) // CALL 0x006C1D1D
            }
            _ => None,
        })
        .collect()
}

/// A creature's appearance where it is not drawn: its looks', else its template's (what the drawing's parts answer).
fn creature_appearance(install: &Index, template: &str, look: Option<&daolib_sys::Look>) -> Option<i32> {
    look.map(|l| l.appearance).or_else(|| {
        install
            .read(&format!("{template}.utc"))
            .and_then(|b| daolib_sys::Resolved::resolve(install, &b))
            .ok()
            .map(|r| r.appearance)
    })
}

/// An area's load kept: its triggers' shapes for the saves and its file for its showing and its audio ([`KeptAreas`]).
fn keep_area(
    fixtures: &mut crate::world::area::Fixtures,
    kept: &mut crate::world::area::KeptAreas,
    area_object: u32,
    area: crate::world::area::Area,
    made: MadeObjects,
    rooms_viewed: Vec<u32>,
) {
    fixtures.areas.insert(area_object);
    fixtures.triggers.extend(made.triggers);
    kept.0.insert(
        area_object,
        crate::world::area::KeptArea {
            area,
            outlines: made.outlines,
            sounds: made.sounds,
            rooms_viewed,
        },
    );
}

/// An area's objects as its load makes them (`CCArea::Load` 0x0068B1B0, `CCArea::ReadFromSave` 0x006882C0), in its order:
/// waypoints, placeables, triggers, creatures, stores, then the areas of effect the save tree kept. Drawn with `d` where the area
/// is the one shown; an area of the list in memory not shown has its objects made alone, as the engine builds every area of a
/// list at its load (`CSAreaList::LoadAreas` 0x006FABB0), and `draw_made` draws them when the party enters it.
fn make_area_contents(
    world: &mut crate::scripting::ScriptWorld,
    install: &Install,
    script_cache: &mut crate::scripting::ScriptCache,
    area: &crate::world::area::Area,
    area_object: u32,
    creature_looks: &[Option<daolib_sys::Look>],
    mut d: Option<&mut Drawing<'_, '_, '_, '_>>,
) -> MadeObjects {
    let mut made = MadeObjects {
        triggers: Default::default(),
        outlines: Vec::new(),
        sounds: Vec::new(),
        placeables: 0,
        creatures: 0,
        drawn: 0,
    };
    // The waypoints, objects the scripts find by tag (a transition's destination, a patrol's).
    for wp in &area.waypoints {
        let id = paragon_core::world::area::add_waypoint(
            &mut world.0,
            area_object,
            wp.saved.as_ref().map(|s| s.id()),
            &wp.tag,
            &wp.template,
            wp.at.core(),
            wp.active,
            wp.turn.core(),
        );
        // The rest of CCObject's reader over the instance (`CCWayPoint::Load` 0x007C4520 calls `CCObject::ReadFields`
        // 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction block, GroupId,
        // AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(id, &wp.instance_reactions());
        // Its map note, which the area map shows while it is enabled (CCWayPoint load, exe 0x007C4522).
        if let Some(o) = world.0.get_mut(id) {
            crate::ui::fog::set_map_note(o, wp.map_note);
        }
        if let Some(saved) = &wp.saved {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::apply_saved(f, id, saved)
            });
        }
    }
    // sf-objects: the inactive too, hidden (show_active), as creatures are: a script wakes them with
    // SetObjectActive (the Fade's exit, bhm600ip_exit_fade, by bhm600pt_harrowing's
    // DEMON_FIGHTS_MOUSE_ENDING).
    for placed in &area.placeables {
        // A placeable with no model (a body bag: its appearance's ModelName is empty) is an object all the same: one
        // the save kept comes back with what it held and its link to its corpse (the area's struct lists every object
        // of the area, 0x00683C80); an entity with no mesh stands for it, as `draw_made`'s does.
        let mut bare = false;
        let model = crate::world::area::placeable_model(&install.0, &placed.template);
        if model.is_none() {
            if placed.saved.is_none() {
                warn!("placeable {}: no model", placed.template);
                continue;
            }
            bare = true;
        }
        // Drawn where the area is shown; an area of the list not shown holds its objects alone, which `draw_made` draws
        // when it is.
        let entity = d.as_deref_mut().map(|d| match &model {
            Some(model) => {
                let (entity, count) = d.draw_placeable_as(placed, model);
                made.drawn += count;
                entity
            }
            None => d.place(format!("placeable {}", placed.template), placed),
        });
        // As an object of the script world: its template's script and variables, its own ints
        // over them, usable with E.
        let object = world.0.add_as(
            placed.saved.as_ref().map(|s| s.id()),
            paragon_core::world::ObjectType::Placeable,
            &placed.tag,
            &placed.template,
            area_object,
            placed.at.core(),
        );
        if let Some(o) = world.0.get_mut(object) {
            o.active = placed.active;
            // Its facing from the area's orientation, as a waypoint's above, before anything reads it (#284). Its shapes
            // go into the physics scene turned by it once, the first frame `ground::placeable_shapes` sees the object (the
            // engine's AddToScene 0x0074F7A0, DAOLib dev/PLACEABLES.md); `places_to_world`, which until now gave a
            // placeable its facing from its drawn turn, runs in that frame in no set order. So Haven's bricked doorway
            // (facing -90, a wall-wide box) could be put in with facing 0, its box laid along the alcove, where it held
            // the hero's walk to the use spot. The walk grid's patch was right: `doors::placeable_patches` stamps again
            // when the facing changes (#80). INFERRED: that the engine's load sets the orientation before AddToScene
            // (the order inside CCPlaceable's load is not read).
            o.load_rotation(placed.turn.core());
            // Its state from the area's InitialState, as the engine's load sets it
            // (SetPlaceableState(InitialState, 1): no transition, the state's idle and patch).
            o.state
                .insert(paragon_core::world::objects::PLACEABLE_STATE, placed.state.max(0));
            // The rooms it stands between (RoomIDs): a door's registration for the room visibility (rooms.rs).
            o.state.insert(paragon_core::world::rooms::ROOM_1, placed.rooms.0);
            o.state.insert(paragon_core::world::rooms::ROOM_2, placed.rooms.1);
            if bare {
                o.state.insert(paragon_core::world::NO_MODEL, 1);
            }
        }
        // Its template's items, made by the template's load before the object is added to the area (exe 0x007503a0
        // calling 0x00761ec0); a restored one's inventory is the save's.
        if placed.saved.is_none() {
            crate::scripting::install_data::give_placeable_items(&mut world.0, &install.0, object, &placed.template);
        }
        let template = {
            let _phase = daolib_sys::profile::phase("template_script utp");
            crate::world::area::template_script(&install.0, &format!("{}.utp", placed.template))
        };
        if let (Some(o), Some(t)) = (world.0.get_mut(object), template) {
            // sf-creatures: its conversation (the template's Conversation, the object's +0x3D8, `CCObject::ReadFields`
            // 0x0069AAD0), which BeginConversation with none named plays, and HasConversation's answer (paragon-core's
            // has_conversation), which placeable_core asks before BeginConversation (the basement's talking statue).
            if !t.dialog.is_empty() {
                o.strings.insert("dialog", t.dialog.clone());
                o.state.insert("has_conversation", 1);
            }
            o.script = t.script;
            o.locals = t.locals;
            o.state.extend(t.state);
            o.strings.extend(t.strings);
            // Its Appearance, for its state controller (paragon-core's objects.rs).
            o.appearance = t.appearance.unwrap_or(0);
            // Its BaseType, read at the template's load into the byte +0x638 (`GetPlaceableBaseType` 0x0065EFC0): the door test of
            // slot 33's arrival (0x0074D0A0's caller 0x007AA893) and of `HasLosMask` (0x0074D28E) read it.
            if let Some(base) = crate::movement::ground::base_type(&install.0, o.appearance) {
                o.state.insert("base_type", base);
            }
            placed.set_vars(&mut o.locals);
        }
        // Its own fields over its template's, as the engine's load sets them: 0x0074EFE0 reads the template
        // (slot +0x1C0, 0x0074F0BE), then the .are instance's struct with CCPlaceable's field reader (slot +0x5C, flag 2,
        // 0x0074F0FA) = 0x00750370, whose CCObject part 0x0069AAD0 reads TeamId (to +0x3C0/+0x3C4) and whose own part
        // reads Rank (to +0x6BC), PickLock, TreasureCategory, the trap difficulties and Useable, each with the current
        // value as the default (0x00A37050), so a field the instance has replaces the template's and one it lacks leaves
        // it (area.rs's instance_state; #275). The Circle tower's second floor's barriers are team 134 in the .are and -1
        // in cir210ip_barrier.utp; the area script drops them on the blood mages' TEAM_DESTROYED with
        // UT_TeamAppears(134, FALSE, OBJECT_TYPE_PLACEABLE), which finds them by GetTeam (#268). Useable is the engine's
        // interactive flag (+0x42C), which a script reads with GetObjectInteractive (the Fade's portal, fire and weapon
        // racks are 0 in the .are; Eluvian's GetObjectInteractive agrees): the portal's spawn script picks its effect on
        // it (cir000ip_raw_fade_jump: 4045 active, 4046 inactive).
        if let Some(o) = world.0.get_mut(object) {
            o.state.extend(placed.instance_state());
            // Its InteractRadius (+0x3CC), which CCObject's part of the reader (0x0069AAD0) reads with the current value as
            // the default: the instance's where it has one (no .utp has the field), else the constructor's 0.
            if let Some(r) = placed.fields.interact_radius {
                o.interaction_radius = r;
            }
        }
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the placeable's ReadFields at 0x007503C9) over the
        // template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction
        // block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(object, &placed.instance_reactions()); // call 0x007503C9
        // One a save restored: `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0) with the save's struct loads the template
        // (slot +0x1C0 at 0x0074F193), then the saved state over it (`LoadFromStruct` 0x0074FE30, slot +0x88 at 0x0074F1A3),
        // and only then `FinishLoad` (slot +0x1C4 at 0x0074F1D2): its action labels are those of the state as saved (a chest
        // opened, a lock picked), not the template's.
        if let Some(saved) = &placed.saved {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::apply_saved(f, object, saved) // CALL 0x0074F1A3
            });
        }
        // `CCPlaceable::FinishLoad` (0x007528D0, slot +0x1C4 at 0x0074F1D2) ends with `RefreshActionLabels(true)` (0x0075298B).
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            f.refresh_action_labels(object, true) // CALL 0x0075298B in 0x007528D0
        });
        // Its SPAWN (3), once, on the area's first visit (lib-agent-2: placed objects are added from the area's waiting list
        // before the party is placed; one restored gets none). Added after its load (0x0074EFE0) is done, as
        // `CCArea::ReadPlaceableList` (0x00683380) adds it: an instance whose EnabledEvents switches SPAWN off gets none.
        if placed.saved.is_none() {
            world.0.add_to_area(object);
        } else {
            world.0.mark_spawned(object);
        }
        let (Some(d), Some(entity)) = (d.as_deref_mut(), entity) else {
            made.placeables += 1;
            continue;
        };
        if !world.0.get(object).is_some_and(|o| o.active) {
            d.commands.entity(entity).insert(Visibility::Hidden);
        }
        d.commands.entity(entity).insert(crate::scripting::ScriptObject(object));
        // One with no model is not drawn as a placeable is: a body bag whose corpse has decayed is drawn by `draw_made`
        // once the save's LootableCreatureAppearanceType (+0x668) names its model (`corpse_model_of`), which it does
        // for an entity that is not `Usable`.
        if !bare {
            // With the areas' restore still to come for it (`CCArea::RestoreStateOnObjects` 0x0067C0D0).
            d.commands
                .entity(entity)
                .insert((crate::world::interact::Usable, crate::world::doors::RestoreState));
            // Its model made: `CCPlaceable::OnModelReady` (0x00751FB0), which the model's load calls back.
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                f.on_model_ready(object, false)
            });
        }
        made.placeables += 1;
    }
    // After the waypoints and placeables, as the area's load reads them (`CCArea::ReadFromSave` 0x006882C0 calls waypoints at
    // 0x00688533, placeables 0x0068867F, triggers 0x00688688, creatures 0x00688691, sounds 0x0068869A, stores 0x006886A3,
    // areas of effect 0x006886AC), so that the new ids each trigger takes come in the same order.
    // Every trigger is an object of the area, the reverb and sounds regions (3, 4) too, as the area's load makes each
    // (`CCArea::ReadTriggerList` 0x00687AC0: every class reaches the add to the area, slot 62, `CALL EDX` at 0x00687C82,
    // and only the classes whose slot 0x1d0 answers go on the crossing list +0x338, 0x00687CE6-0x00687D03). The ones the
    // creatures cross
    // (interact.rs) are those placed from a template (its .utt's script) and the music regions (kind 5, their script empty
    // in every area), each with its outline; the reverb and sounds regions are left out, as `CCTrigger::SetLocation`
    // 0x0079B6B0 leaves them off the area's +0x1C0 (DAOLib dev/AUDIO.md, 28e94d5). What a save keeps of each that its
    // object does not hold is kept by its id (`Fixtures`).
    for t in &area.triggers {
        let template = (t.kind < 0)
            .then(|| crate::world::area::template_script(&install.0, &format!("{}.utt", t.placed.template)))
            .flatten();
        let id = paragon_core::world::area::add_trigger(
            &mut world.0,
            area_object,
            paragon_core::world::area::TriggerObject {
                restored: t.placed.saved.is_some(),
                tag: &t.placed.tag,
                template: &t.placed.template,
                at: t.placed.at.core(),
                active: t.placed.active,
                template_locals: template.map(|tt| paragon_core::world::area::TemplateLocals {
                    script: tt.script,
                    locals: tt.locals,
                }),
                region_script: &t.script,
                reactions: &t.placed.instance_reactions(),
            },
            |locals| t.placed.set_vars(locals),
        );
        // Its orientation as placed or saved (the common read 0x00698ED0), which a save writes back. A music region is a
        // `CCTriggerAudioMusicVolume` (its class's slot 115 answers 5, 0x0046E640), the one class `SetMusicVolumeStateByTag`
        // (0x00799350, over the triggers of the tag) gives the state to.
        if let Some(o) = world.0.get_mut(id) {
            o.load_rotation(t.placed.turn.core());
            if t.kind == paragon_core::world::area::MUSIC_REGION {
                o.state.insert(paragon_core::gui::sound::MUSIC_VOLUME_TRIGGER, 1);
            }
        }
        if let Some(saved) = &t.placed.saved {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::apply_saved(f, id, saved)
            });
        }
        if paragon_core::world::area::on_area_trigger_list(t.kind) && t.outline.len() >= 3 {
            made.outlines.push((id, t.outline.iter().map(|p| p.core()).collect()));
        }
        made.triggers.insert(id, t.shape());
    }
    info!("area {}: {} script triggers", area.tag, made.outlines.len());
    for (placed, look) in area.creatures.iter().zip(creature_looks) {
        // A saved creature whose id the world already holds (a party member) is not made again (core's
        // `saved_creature_is_made`, `CCArea::ReadCreatureList` 0x00683820).
        if let Some(crate::save::savegame::SavedObject::Creature(c)) = &placed.saved
            && !paragon_core::world::area_index::saved_creature_is_made(&world.0, c.id)
        {
            continue;
        }
        debug!("creature {} at {:?}", placed.template, placed.at);
        let drawn_as = d.as_deref_mut().map(|d| d.draw_creature(placed, look.as_ref()));
        // Its appearance as drawn, else as its looks or its template give it.
        let appearance = match &drawn_as {
            Some((_, built)) => {
                made.drawn += built.drawn;
                built.appearance
            }
            None => creature_appearance(&install.0, &placed.template, look.as_ref()),
        };
        made.creatures += 1;
        // Every creature is an object of the script world, drawn or not, active or not (a script
        // wakes the inactive with SetObjectActive: the Fade's demons, Mouse's other shapes).
        let object = world.0.add_as(
            placed.saved.as_ref().map(|s| s.id()),
            paragon_core::world::ObjectType::Creature,
            &placed.tag,
            &placed.template,
            area_object,
            placed.at.core(),
        );
        // Its script and its template's variables, the instance's ints over them; then the
        // engine's EVENT_TYPE_SPAWN (3), which the creature's script (creature_core) handles.
        let template = {
            let _phase = daolib_sys::profile::phase("template_script utc");
            crate::world::area::template_script(&install.0, &format!("{}.utc", placed.template))
        };
        // The template load's sound set (0x006C06F0): its default and its set, a save's laid over them below.
        if let Some(t) = &template {
            paragon_core::world::creature::load_sound_set(&mut world.0, object, &t.sound_set);
        }
        if let Some(o) = world.0.get_mut(object) {
            // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9), a
            // save's laid over it below.
            if let Some(t) = &template {
                o.creature.morph_name = paragon_core::animation::character::set_morph_name(&t.head_morph).to_owned();
            }
            o.active = placed.active;
            o.appearance = appearance.unwrap_or(0);
            if let Some(a) = appearance {
                o.state
                    .extend(crate::scripting::install_data::body_states(&install.0, a));
            }
            if let Some(t) = template {
                // sf-creatures (#18): kept with the object, as CreateObject keeps a made one's, so that it is drawn
                // with it in another area (draw_made): the camp's recruits in the Wilds, where
                // pre200pt_dying_soldier's UT_Talk(oJory, oPC) found none. With HasConversation's answer, as a
                // placeable's, and in lower case (0x006C0B87).
                paragon_core::world::area::load_template_dialog(o, &t.dialog);
                o.script = t.script;
                o.locals = t.locals;
                o.state.extend(t.state);
                o.abilities.extend(t.abilities);
                // Its perception range: ranges.gda's PrimaryRange at its PerceptionClass (the
                // script crate's default where it has none).
                if let Some(range) = t
                    .perception_class
                    .and_then(|c| install.0.worksheet_cell(134, c, "PrimaryRange").ok()?.number())
                {
                    o.creature.perception_range = range as f32;
                }
            }
            placed.set_vars(&mut o.locals);
            // Its own TeamId, Rank, TreasureCategory and IsSelectable over its template's, as CCCreature::ReadFields
            // 0x006C06F0 reads the .are instance (area.rs's instance_state; #275).
            o.state.extend(placed.instance_state());
            // Its InteractRadius (+0x3CC, CCObject's part of the reader 0x0069AAD0): the instance's where it has one.
            if let Some(r) = placed.fields.interact_radius {
                o.interaction_radius = r;
            }
            // Its Importance (+0xCF8): the instance's (`CCCreature::ReadFields` 0x006C06F0, 0x006C076A) or the save's
            // (`LoadFromStruct` 0x006BE980, 0x3F87), which its save writes again (`SaveToStruct` 0x006B2470).
            if let Some(importance) = placed.importance {
                o.state
                    .insert(paragon_core::world::area_index::CREATURE_IMPORTANCE, importance);
            }
            // Its WeaponsDrawn (the instance's, combat data +0xA): read by `CCCreature::ReadFields` (0x006C06F0, the store at
            // 0x006C0AE5); its model's load (`OnModelLoaded` 0x006C04C0) then draws its weapons at once with no clip
            // (0x006A8580(1, 0), below, once its equipment is on); kept for the idle re-check (`scripting::idle_twitch`).
            if placed.weapons_drawn {
                o.state.insert(paragon_core::world::creature::TEMPLATE_DRAWN, 1);
            }
        }
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the creature's ReadFields at 0x006C0745) over the
        // template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction
        // block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(object, &placed.instance_reactions()); // call 0x006C0745
        // Its GroupId, read by `CCCreature::ReadFields` (0x006C0833) through `SetGroupId`: its IsHostile is cached then.
        paragon_core::game::combat::perception::cache_hostility(&mut world.0, object);
        if let Some(saved) = &placed.saved {
            // Restored from a save: its values as saved over its template's, and no SPAWN, no template items
            // (its equipment and backpack are the save's) and no CREATURE_SPAWN_DEAD.
            world.0.mark_spawned(object);
            // With the scripts: the restore of its equipment delivers EQUIP at once to its script, as the exe's Equipment
            // loader does (0x00797D10 -> 0x006C16E0), and player_core's handler puts a worn item set's bonus on it (#422).
            crate::scripting::with_functions(world, &install.0, script_cache, None, |f| {
                crate::save::savegame::apply_saved(f, object, saved)
            });
        } else {
            // Its first entry (add-to-area 0x006B6BC0: +0xC54 still 0, as an area's placed creatures keep it): SPAWN,
            // creator and target itself (DAOLib dev/LOAD_EVENTS.md "SPAWN at the first entry").
            world.0.add_to_area(object);
            {
                let _phase = daolib_sys::profile::phase("give_template_items");
                // With the scripts: an equipped item's property effects (a weapon's -1 Dexterity, its armour
                // penetration) are scripted effects, whose APPLY_EFFECT runs rules_core's handler (the modifier
                // is that script's ApplyEffectModifyProperty), as on any equip. The area load's equip is any equip:
                // the creature's read of its template (`CCCreature::ReadFields` 0x006C06F0, which ends in
                // `LoadEquipItemList` 0x006BCC30 with bReplaceInventory) makes each `Equip_ItemList` item and calls
                // `CCCreature::Equip` (0x006BC7F0), whose add to the equipment runs the on-equip
                // (`CCCreature::OnItemEquipped` 0x006C16E0) for the active set: the item's stats (0x0071B3C0) and its
                // properties' effects (`CCItem::ApplyProperties` 0x00759A40) while the creature's +0xC58 is 0 (it is 1
                // only inside a saved game's `CCCreature::Load` 0x006ABE40, so that a restored creature's stats are
                // not doubled), then EQUIP, delivered at once to the creature's script. Without a script
                // runner the effect was listed and its modifier never made; the later material scaling
                // (`scale_equipped_items`: stats off, stats on) then took off what was never put on, and the native
                // came out at the template's base. Vanilla's native alpha: Dexterity 18 on base 19, armour
                // penetration 0.5 (DAOParagonEngine #22).
                crate::scripting::with_functions(world, &install.0, script_cache, None, |f| {
                    paragon_core::game::items::give_template_items(f, object, &placed.template);
                    // `CCArea::CreateObjectFromTemplate` (0x0068631A) ends in `RestoreState` (0x006A8AC0).
                    paragon_core::game::party::restore_state(f.world, object);
                });
            }
            // CREATURE_SPAWN_DEAD read after the instance (0x006BF710), before its SPAWN is delivered.
            world.0.spawn_dead_pending.push(object);
            // Its ambient idle (`ChooseAmbientIdle` 0x006A26D0, at the end of the template's read, 0x006C0BB1): the first pose
            // of its AMBIENT_ANIM_PATTERN as its next animation, where its ambient state has ENABLED and SPAWNSTART.
            let data = crate::scripting::install_data::InstallData::new(&install.0, None);
            let row = paragon_core::game::creature_update::ambient_idle_row(
                &world.0,
                &data,
                object,
                &|r| paragon_core::game::performing::row_loops(&data, r),
                &|r| paragon_core::game::performing::row_transition(&data, r),
            );
            if let (Some(row), Some(d), Some((entity, _))) = (row, d.as_deref_mut(), &drawn_as) {
                d.commands
                    .entity(*entity)
                    .insert(crate::scripting::performer::StartRow(row));
            }
        }
        // The load's last step (`CCCreature::OnCreated` 0x006C2010), after the equipment, whose equip events sheathe
        // (`refresh_wielded_weapons`): the PHYSICS_DISABLED local's controller count, its model loaded (`OnModelLoaded`
        // 0x006C04C0 in its first mode: a template with WeaponsDrawn raises the draws of both hands at once, with no clip, and
        // the statue byte is given again to SetIsStatue) and a restored body's interactive effect.
        crate::scripting::with_functions(world, &install.0, script_cache, None, |f| {
            paragon_core::world::creature::on_created(f, object)
        });
        if let (Some(d), Some((entity, built))) = (d.as_deref_mut(), drawn_as) {
            d.commands.entity(entity).insert(crate::scripting::ScriptObject(object));
            if !placed.active {
                d.commands.entity(entity).insert(Visibility::Hidden);
            }
            d.animate_creature(entity, placed, &built);
        }
    }
    // After the creatures, as the area's load reads them (`CCArea::ReadFromSave` 0x006882C0: creatures 0x00688691, sounds
    // 0x0068869A, stores 0x006886A3, then areas of effect 0x006886AC), so that the new ids a store and a creature the .are
    // adds take come in the same order.
    // The sound objects of the area's own list (`CCArea::ReadSoundList` 0x0067DA40), objects of the area under the ids
    // they were read with, which the scripts' sound commands reach and the audio host follows (ambience.rs). A sounds
    // region's objects stay the audio host's: they are never added to the area (0x0079A620).
    for s in &area.sounds {
        let id = paragon_core::world::area::add_sound(
            &mut world.0,
            area_object,
            paragon_core::world::area::SoundObject {
                // An entry without an ObjectId (0) takes a new one, as the exe's -1 does (`CGameObject`'s constructor).
                id: (s.id != 0).then_some(s.id),
                tag: &s.tag,
                at: paragon_core::math::Vec3::from_array(s.at),
                turn: paragon_core::math::Quat::from_array(s.turn),
                active: s.active,
            },
        );
        made.sounds.push(id);
    }
    // The stores (#148): objects the merchants' plots find by tag (`store_` and the merchant's), with their template's
    // script, variables, mark-up and mark-down and stock; one a save restored (#154) is its template's with what the save
    // kept laid over, its stock the save's. A store reads no ObjectID from a save: it gets a new id at each load (SAVES.md).
    // One whose template does not load is not placed, its id spent (`add_store`, `CCArea::ReadStoreList` 0x0067AC00).
    for st in &area.stores {
        let Some(id) = paragon_core::world::area::add_store(
            &mut world.0,
            area_object,
            &st.tag,
            &st.template,
            st.at.core(),
            st.active,
            crate::world::area::template_script(&install.0, &format!("{}.utm", st.template)).map(|tt| {
                paragon_core::world::area::TemplateLocals {
                    script: tt.script,
                    locals: tt.locals,
                }
            }),
            |locals| st.set_vars(locals),
        ) else {
            continue;
        };
        // The rest of CCObject's reader over the instance (`Store::ReadFields` 0x007EBDD0, slot +0x5C at 0x007EB94E, calls
        // `CCObject::ReadFields` 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the
        // reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(id, &st.instance_reactions());
        let template = crate::world::area::store_template(&install.0, &st.template);
        if let Some(saved) = &st.saved {
            if let Some(o) = world.0.get_mut(id) {
                o.store = Some(template.map(|t| t.data).unwrap_or_default());
            }
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::apply_saved(f, id, saved)
            });
        } else if let Some(t) = template {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                paragon_core::game::store::stock(f, id, &t)
            });
        }
    }
    if !area.stores.is_empty() {
        info!("area {}: {} stores", area.tag, area.stores.len());
    }
    // The areas of effect the save tree kept (#322): put back under their ids, so the effects that made them still
    // name them; the creatures inside cross into them again (savegame::restore_aoe).
    for saved in &area.saved_aoes {
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            crate::save::savegame::restore_aoe(f, area_object, saved)
        });
    }
    made
}

/// A clip hung on its list's layer of the graph (creature::anim::Layers), its node's list recorded.
fn layered(
    graph: &mut AnimationGraph,
    layers: crate::creature::anim::Layers,
    kinds: &mut ClipKinds,
    clip: Handle<AnimationClip>,
    sampling: Sampling,
) -> AnimationNodeIndex {
    let node = graph.add_clip(clip, 1.0, layers.parent(sampling));
    kinds.insert(node, sampling);
    node
}

/// The walked creature's (the hero's) player, graph and what its clips are made by: its ClipRest and, as any placed
/// creature's (`animate_creature`: apr_base's row, 1 when none), its ClipTree. The systems that load a row of its trees
/// when asked (scripting/performer.rs's `deathblow`, `fetch_clips`, `play_rows`, `appear_clips`, and performer/effects.rs's `effect_poses`) take only creatures
/// that have one: without it the hero's CommandDeathBlow was never carried out, begun again each frame with the hero
/// immortal the while (IsImmortal answers true in a deathblow) and its target never killed (#223: Vaughan at 3.41 HP).
fn walker_clips(
    graph: Handle<AnimationGraph>,
    rest: &bevy::platform::collections::HashMap<String, Vec3>,
    appearance: Option<i32>,
    gender: i32,
) -> (AnimationPlayer, AnimationGraphHandle, ClipRest, ClipTree) {
    (
        AnimationPlayer::default(),
        AnimationGraphHandle(graph),
        ClipRest(rest.clone()),
        ClipTree {
            appearance: appearance.unwrap_or(1),
            gender,
        },
    )
}

/// A creature to walk the level with, at the start: PARAGON_CHARACTER's model (a man in heavy
/// armour, hm_arm_hvya_0, unless said), at PARAGON_START ("x,y" in the level) or the walkable cell
/// nearest the grid's middle, with PARAGON_WALK's clip as its walk cycle (mov.walkf.ani, the
/// humanoid walk, unless said; the ogre's own are in enciphered add-in archives).
pub fn spawn_character(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    area: Res<AreaLight>,
    look: Res<AreaLook>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut assets: DrawAssets,
    level_lights: Option<Res<LevelLights>>,
    (mut bindposes, mut clips, mut graphs): (
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
        crate::audio::creature_sound::NamedClips,
        ResMut<Assets<AnimationGraph>>,
    ),
    script_world: Option<Res<crate::scripting::ScriptWorld>>,
    // Where it starts, and the hero's entity where it is drawn again (`redraw_hero`).
    (start_at, redraw): (Option<Res<StartAt>>, Option<Res<Redraw>>),
    mut drawn: Query<(
        &Transform,
        Option<&mut crate::scripting::performer::Performer>,
        Option<&mut Walker>,
    )>,
) {
    let (Some(grid), Ok(root)) = (grid, roots.single()) else {
        return;
    };
    let redraw = redraw.map(|r| r.0);
    let _phase = daolib_sys::profile::phase("spawn_character (self)");
    let grid = &grid.0;
    let turn = start_at.as_ref().and_then(|s| s.1);
    let start = start_at.and_then(|s| s.0).or_else(|| {
        std::env::var("PARAGON_START")
            .ok()
            .and_then(|s| {
                let v: Vec<f32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
                (v.len() == 2).then(|| Vec2::new(v[0], v[1]))
            })
            .or_else(|| {
                let middle = (grid.rows / 2, grid.columns / 2);
                (0..grid.rows)
                    .flat_map(|r| (0..grid.columns).map(move |c| (r, c)))
                    .filter(|&(r, c)| grid.walkable(r, c))
                    .min_by_key(|&(r, c)| (r - middle.0).pow(2) + (c - middle.1).pow(2))
                    .map(|(r, c)| grid.centre(r, c).xy().glam())
            })
    });
    let Some(start) = start else { return };
    let (row, column) = grid.cell_of(start.core());
    let mut at = start.extend(grid.height(row, column));
    if let Some(ground) = &ground {
        at.z = ground.height(at.to_array());
    }
    // Drawn again where it stands.
    if let Some(Ok((placed, ..))) = redraw.map(|e| drawn.get(e)) {
        at = placed.translation;
    }
    // PARAGON_CHARACTER's model or template, else the hero as character creation made it, else a
    // stand-in.
    let chosen = std::env::var("PARAGON_CHARACTER").ok();
    let current_look = script_world
        .as_ref()
        .and_then(|w| crate::creature::character::hero_look(&w.0));
    let hero_look = chosen.is_none().then(|| current_look.clone()).flatten();
    let file = chosen.unwrap_or_else(|| {
        if hero_look.is_some() {
            "hero".into()
        } else {
            "hm_arm_hvya_0".into()
        }
    });
    let walk_file = std::env::var("PARAGON_WALK").unwrap_or_else(|_| "mov.walkf.ani".into());
    let walk = crate::creature::anim::read_clip(&install.0, &walk_file);
    let (lamps, fills_from) = level_lights
        .as_ref()
        .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut assets.meshes,
        standard: &mut assets.standard,
        statics: &mut assets.statics,
        terrains: &mut assets.terrains,
        skies: &mut assets.skies,
        clouds: &mut assets.clouds,
        vistas: &mut assets.vistas,
        distortions: &mut assets.distortions,
        waters: &mut assets.waters,
        flows: &mut assets.flows,
        lavas: &mut assets.lavas,
        characters: &mut assets.characters,
        images: &mut assets.images,
        defaults: &defaults,
        lamps,
        probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
        look: *look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    let walker = match redraw {
        Some(entity) => {
            commands
                .entity(entity)
                .insert((Name::new(format!("character {file}")), HeroDrawnFrom(current_look)));
            entity
        }
        None => commands
            .spawn((
                Name::new(format!("character {file}")),
                Player,
                HeroDrawnFrom(current_look),
                Transform::from_translation(at),
                Visibility::default(),
                ChildOf(root),
            ))
            .id(),
    };
    // The creature walked is the scripts' hero (GetHero, the party, the player conversations speak
    // to), its place theirs.
    if let Some(world) = &script_world {
        commands
            .entity(walker)
            .insert(crate::scripting::ScriptObject(world.0.hero()));
    }
    let lighting = match &level_lights {
        Some(lights) => lights.for_figure(at + Vec3::Z, area.ambient, fills_from),
        None => ObjectLighting {
            lamps: Vec::new(),
            ambient: area.ambient,
            probe: None,
            owner_prop: false,
        },
    };
    let built = spawn_creature(
        &mut loader,
        &mut commands,
        &mut bindposes,
        walker,
        &file,
        hero_look.as_ref(),
        &lighting,
        Some(walker),
    );
    let mut state = Walker::default();
    // Turned as the waypoint it arrives at is, as a creature an area places is (not one drawn again: it keeps its turn).
    if let Some(turn) = turn.filter(|_| redraw.is_none()) {
        state.orientation = crate::vector::orientation_of(turn);
        commands
            .entity(walker)
            .insert(Transform::from_translation(at).with_rotation(crate::vector::yaw_rotation(state.orientation)));
    }
    // PARAGON_FACING: the game's facing in degrees (0 along -y, 90 along -x, as Eluvian reads a
    // creature's); the model looks along its +y at a bearing of 0, so the bearing is 180 less it.
    if let Some(facing) = std::env::var("PARAGON_FACING")
        .ok()
        .and_then(|f| f.trim().parse::<f32>().ok())
    {
        state.orientation = paragon_core::math::Vec3::from_angle(paragon_core::math::angle::HALF_TURN - facing);
        commands
            .entity(walker)
            .insert(Transform::from_translation(at).with_rotation(crate::vector::yaw_rotation(state.orientation)));
    }
    // The walk cycle and the pause (animation 1 from the creature's trees), each a clip on the
    // skeleton's rest translations as posed (the face's the head's), for their deltas.
    let pause_file = built.appearance.and_then(|a| install.0.anim_clip(a, built.gender, 1));
    let pause = pause_file
        .as_ref()
        .and_then(|f| crate::creature::anim::read_clip(&install.0, f).ok());
    let mut graph = AnimationGraph::new();
    let layers = crate::creature::anim::Layers::new(&mut graph);
    // The clips that are not the normal tree's by their own flags (creature::anim::Layers).
    let mut kinds = ClipKinds::default();
    let mut animated = false;
    match walk {
        Ok(clip) => {
            let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
            crate::audio::creature_sound::add_events(&install.0, &walk_file, &mut bevy_clip);
            let handle = clips.add(bevy_clip, &walk_file, clip.length);
            state.walk = Some(layered(
                &mut graph,
                layers,
                &mut kinds,
                handle,
                Sampling::of(clip.additive, clip.is_override),
            ));
            animated = true;
            info!(
                "walk cycle {walk_file}: {} s, {} channels",
                clip.length,
                clip.channels.len()
            );
        }
        Err(e) => warn!("{walk_file}: {e}"),
    }
    if let Some(clip) = &pause {
        let mut bevy_clip = crate::creature::anim::bevy_clip(clip, &built.rest);
        if let Some(f) = &pause_file {
            crate::audio::creature_sound::add_events(&install.0, f, &mut bevy_clip);
        }
        let handle = match &pause_file {
            Some(f) => clips.add(bevy_clip, f, clip.length),
            None => clips.assets.add(bevy_clip),
        };
        state.pause = Some(layered(
            &mut graph,
            layers,
            &mut kinds,
            handle,
            Sampling::of(clip.additive, clip.is_override),
        ));
        animated = true;
    } else if built.appearance.is_some() && !built.models.is_empty() {
        // A hero whose trees have no pause plays its other rows all the same, its pause a row it lacks (`anim::creature_graph`,
        // `CCCreature::AnimationStepLength` 0x006957A0 tests only for the model's AnimBase). The figure a level draws for the
        // hero before the scripts make it has no appearance and so no trees: it is drawn again once they do (#129).
        state.pause = Some(layers.missing_row(&mut graph));
        animated = true;
    }
    // Its swings, casts and death from its trees, as any creature's, for the commands it is given
    // and its death (scripting/death.rs), in the trees of its animation set (animate_creature's).
    let mut own_clips: HashMap<i32, (AnimationNodeIndex, f32)> = HashMap::default();
    let mut other_clips: Vec<(i32, u64, (AnimationNodeIndex, f32))> = Vec::new();
    let ctree = ClipTree {
        appearance: built.appearance.unwrap_or(1),
        gender: built.gender,
    };
    let file_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
        crate::scripting::performer::tree_file(&install.0, &ctree, set, id)
    };
    let tree_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
        crate::scripting::performer::tree_clip(&install.0, set, id)
    };
    let stamps: Vec<u64> = built.arrangements.iter().map(|s| s.stamp()).collect();
    let (base, fighting) = (&built.arrangements[0], &built.arrangements[1]);
    let mut swing_events = HashMap::default();
    let mut cast_events = HashMap::default();
    if built.appearance.is_some() {
        for id in crate::scripting::attack::swings(&install.0)
            .iter()
            .copied()
            .chain(paragon_core::game::performing::CASTS)
            .chain(paragon_core::game::performing::DEATHS)
            .chain(paragon_core::game::performing::TWITCHES)
            .chain(paragon_core::game::performing::OVERLAYS)
        {
            // An ability's clip is the creature's own, not core's fallback to the pause (see animate_creature).
            let file = paragon_core::game::performing::own_clip(id, file_in(base, id), pause_file.as_deref());
            // A row several trees have is another clip as the list is moved (`SetCombatTrees` 0x006A7F30, `UpdateWeaponTrees`
            // 0x006A56B0), kept for each arrangement it differs in.
            for set in &built.arrangements[1..] {
                let other = paragon_core::game::performing::own_clip(id, file_in(set, id), pause_file.as_deref());
                if other != file
                    && let Some(off) = &other
                    && let Ok(clip) = crate::creature::anim::read_clip(&install.0, off)
                {
                    let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
                    crate::audio::creature_sound::add_events(&install.0, off, &mut bevy_clip);
                    let handle = clips.add(bevy_clip, off, clip.length);
                    let node = layered(
                        &mut graph,
                        layers,
                        &mut kinds,
                        handle,
                        Sampling::of(clip.additive, clip.is_override),
                    );
                    // The other clip's own events (a dual wielder's drawn off-hand swings: "|Left").
                    if crate::scripting::attack::swings(&install.0).contains(&id) {
                        swing_events.insert(node, crate::scripting::attack::swing_events(&install.0, off));
                    }
                    other_clips.push((id, set.stamp(), (node, clip.length)));
                }
            }
            if paragon_core::game::performing::CASTS.contains(&id)
                && let Some(file) = &file
            {
                cast_events.insert(id, crate::scripting::abilities::cast_events(&install.0, file));
            }
            let clip = file
                .as_ref()
                .and_then(|f| crate::creature::anim::read_clip(&install.0, f).ok());
            if let Some(clip) = clip {
                let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
                if let Some(f) = &file {
                    crate::audio::creature_sound::add_events(&install.0, f, &mut bevy_clip);
                }
                let node = layered(
                    &mut graph,
                    layers,
                    &mut kinds,
                    clips.assets.add(bevy_clip),
                    Sampling::of(clip.additive, clip.is_override),
                );
                if crate::scripting::attack::swings(&install.0).contains(&id)
                    && let Some(file) = &file
                {
                    swing_events.insert(node, crate::scripting::attack::swing_events(&install.0, file));
                }
                own_clips.insert(id, (node, clip.length));
            }
        }
    }
    // Its draw and its sheathing from the tree of its weapon style, with their events.
    let mut draw_events = HashMap::default();
    for row in paragon_core::game::performing::DRAWS {
        let Some(file) = tree_in(base, row) else {
            continue;
        };
        if let Ok(clip) = crate::creature::anim::read_clip(&install.0, &file) {
            let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
            crate::audio::creature_sound::add_events(&install.0, &file, &mut bevy_clip);
            own_clips.insert(
                row,
                (
                    layered(
                        &mut graph,
                        layers,
                        &mut kinds,
                        clips.assets.add(bevy_clip),
                        Sampling::of(clip.additive, clip.is_override),
                    ),
                    clip.length,
                ),
            );
            draw_events.insert(row, crate::scripting::performer::weapon_events(&install.0, &file));
        }
    }
    // The upper body's equip and unequip (108, 109) of its weapon set's overlay tree, for a draw on the move.
    for row in paragon_core::game::performing::UPPER {
        let Some(file) = tree_in(base, row) else {
            continue;
        };
        if let Ok(clip) = crate::creature::anim::read_clip(&install.0, &file) {
            let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
            crate::audio::creature_sound::add_events(&install.0, &file, &mut bevy_clip);
            own_clips.insert(
                row,
                (
                    layered(
                        &mut graph,
                        layers,
                        &mut kinds,
                        clips.assets.add(bevy_clip),
                        Sampling::of(clip.additive, clip.is_override),
                    ),
                    clip.length,
                ),
            );
            draw_events.insert(row, crate::scripting::performer::weapon_events(&install.0, &file));
        }
    }
    // The movement tree's transition clips (the run's stops and starts, the standing turns).
    for row in paragon_core::game::performing::TRANSITIONS {
        let transition = install.0.anim_clip(built.appearance.unwrap_or(1), built.gender, row);
        let clip = transition
            .as_ref()
            .and_then(|f| crate::creature::anim::read_clip(&install.0, f).ok());
        if let Some(clip) = clip {
            let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
            if let Some(f) = &transition {
                crate::audio::creature_sound::add_events(&install.0, f, &mut bevy_clip);
            }
            own_clips.insert(
                row,
                (
                    layered(
                        &mut graph,
                        layers,
                        &mut kinds,
                        clips.assets.add(bevy_clip),
                        Sampling::of(clip.additive, clip.is_override),
                    ),
                    clip.length,
                ),
            );
        }
    }
    // Its combat stance from its combat trees: their pause and run (anim_base rows 1 and 70).
    let mut combat_node = |id: i32| -> Option<AnimationNodeIndex> {
        let appearance = built.appearance?;
        // The pause is the weapons' drawn, the combat trees on; the run is the movement controller's own combat tree's.
        let file = (id == 1)
            .then(|| tree_in(fighting, id))
            .flatten()
            .or_else(|| install.0.anim_clip_combat(appearance, built.gender, id))?;
        let clip = crate::creature::anim::read_clip(&install.0, &file).ok()?;
        let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
        crate::audio::creature_sound::add_events(&install.0, &file, &mut bevy_clip);
        Some(layered(
            &mut graph,
            layers,
            &mut kinds,
            clips.assets.add(bevy_clip),
            Sampling::of(clip.additive, clip.is_override),
        ))
    };
    let combat_pause = combat_node(1);
    let combat_run = combat_node(70);
    // #34: its run cycle, its trees' runf (anim_base row 70), for the moves that run.
    let run_file = built.appearance.and_then(|a| install.0.anim_clip(a, built.gender, 70));
    if let Some(clip) = run_file
        .as_ref()
        .and_then(|f| crate::creature::anim::read_clip(&install.0, f).ok())
    {
        let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
        if let Some(f) = &run_file {
            crate::audio::creature_sound::add_events(&install.0, f, &mut bevy_clip);
        }
        state.run = Some(layered(
            &mut graph,
            layers,
            &mut kinds,
            clips.assets.add(bevy_clip),
            Sampling::of(clip.additive, clip.is_override),
        ));
    }
    // The run's lean clips (anim_base 66 runleanl, 65 runleanr), where its trees have both.
    let mut lean_node = |row: i32| -> Option<AnimationNodeIndex> {
        let file = built
            .appearance
            .and_then(|a| install.0.anim_clip(a, built.gender, row))?;
        let clip = crate::creature::anim::read_clip(&install.0, &file).ok()?;
        let bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
        Some(layered(
            &mut graph,
            layers,
            &mut kinds,
            clips.assets.add(bevy_clip),
            Sampling::of(clip.additive, clip.is_override),
        ))
    };
    state.run_lean = lean_node(66).zip(lean_node(65));
    // The appearance's movement trees and speeds (apr_base, `MovementAnimController::LoadAppearance` 0x00A6B2B0): the
    // template's, else PARAGON_APPEARANCE's, else 1, the humanoids'.
    let appearance: i32 = built
        .appearance
        .or_else(|| std::env::var("PARAGON_APPEARANCE").ok().and_then(|s| s.parse().ok()))
        .unwrap_or(1);
    let moves = paragon_core::ai::movement::load_appearance(
        &crate::scripting::install_data::InstallData::new(&install.0, None),
        appearance,
        built.gender,
        &crate::creature::trees::has_resource(&install.0),
    );
    // The combat movement tree's strafe leaves (the tree as `LoadAppearance` names it, by node name) and its strafe speeds.
    state.strafe = {
        let tree = moves.combat_move_tree_file();
        // The speed with a move target is `GetSpeed`'s own read (0x00A63120), not `LoadAppearance`'s.
        let number = |column: &str| {
            install
                .0
                .table_number("apr_base.gda", appearance, column)
                .ok()
                .map(|v| v as f32)
                .filter(|v| *v > 0.0)
        };
        let leaf = |name: &str| -> Option<AnimationNodeIndex> {
            let file = install.0.tree_node_clip(tree.as_deref()?, name)?;
            let clip = crate::creature::anim::read_clip(&install.0, &file).ok()?;
            let mut bevy_clip = crate::creature::anim::bevy_clip(&clip, &built.rest);
            crate::audio::creature_sound::add_events(&install.0, &file, &mut bevy_clip);
            Some(layered(
                &mut graph,
                layers,
                &mut kinds,
                clips.assets.add(bevy_clip),
                Sampling::of(clip.additive, clip.is_override),
            ))
        };
        let nodes = ["walkf", "walkfl", "walkfr", "walkb", "walkbl", "walkbr"].map(leaf);
        match (nodes, number("Game_CbtStrFSpeed")) {
            ([Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)], Some(speed)) => Some(StrafeClips {
                nodes: [a, b, c, d, e, f],
                speed,
                clip_speed: moves.anim_strafe_speed,
            }),
            _ => None,
        }
    };
    if animated {
        commands.entity(walker).insert((
            walker_clips(graphs.add(graph), &built.rest, built.appearance, built.gender),
            EyeBind(built.bind.clone()),
        ));
    }
    // The appearance's speeds, as `LoadAppearance` read them.
    state.walk_speed = moves.walk_speed;
    state.clip_speed = moves.anim_walk_speed;
    state.run_speed = moves.run_speed;
    state.run_clip_speed = moves.anim_run_speed;
    // The commands the scripts (and the remote control) give the hero are carried out as any
    // creature's: its pause between them; its walk cycle is walk's, as for a click. Its stances,
    // exploring's and combat's (scripting/commands.rs's `stance` swaps them).
    let mut shape_changed = false;
    if let Some(pause) = state.pause {
        let mut performer = crate::scripting::performer::Performer::new(pause, HashMap::default());
        performer.clips.set_trees(base.clone());
        for (&row, &clip) in &own_clips {
            for &stamp in &stamps {
                performer.clips.insert_for(stamp, row, clip);
            }
        }
        performer.appearance_row = appearance;
        performer.layers = Some(layers);
        performer.kinds = kinds;
        for (row, stamp, clip) in other_clips {
            performer.clips.insert_for(stamp, row, clip);
        }
        performer.events = draw_events;
        performer.swing_events = swing_events;
        performer.cast_events = cast_events;
        performer.dual_wield = built.record == 3;
        performer.wield = match built.record {
            3 => 2,
            2 => 3,
            _ => 1,
        };
        // Each cycle at its rate: the speed it moves at over the speed it was authored at
        // (animmove: `rate = x / Anim_*Speed`; the game's human row walks at 1.0, runs at 6.0 / 3.62).
        let walk_rate = state.walk_speed / state.clip_speed.max(0.01);
        let run_rate = state.run_speed / state.run_clip_speed.max(0.01);
        performer.walk = state.walk.map(|w| (w, walk_rate));
        performer.run = state.run.map(|r| (r, run_rate));
        performer.exploring = Some(crate::scripting::performer::Stance {
            pause,
            walk: performer.walk,
            speed: state.walk_speed,
            clip_speed: state.clip_speed,
            run: performer.run,
            run_speed: state.run_speed,
            run_clip_speed: state.run_clip_speed,
        });
        let combat_speed = moves.combat_speed;
        let combat_clip_speed = moves.anim_combat_speed;
        let (fighting_speed, fighting_clip_speed) = if combat_run.is_some() {
            (combat_speed, combat_clip_speed)
        } else {
            (state.walk_speed, state.clip_speed)
        };
        let fighting_walk = combat_run.or(state.walk).map(|w| (w, 1.0));
        performer.fighting = Some(crate::scripting::performer::Stance {
            pause: combat_pause.unwrap_or(pause),
            walk: fighting_walk,
            speed: fighting_speed,
            clip_speed: fighting_clip_speed,
            run: fighting_walk,
            run_speed: fighting_speed,
            run_clip_speed: fighting_clip_speed,
        });
        // A figure drawn again keeps what the creature is doing; only its figure's clips are new.
        match redraw.and_then(|e| drawn.get_mut(e).ok()).and_then(|(_, p, _)| p) {
            Some(mut kept) => {
                shape_changed = kept.refigure(performer, |set, row| {
                    crate::scripting::performer::tree_file(&install.0, &ctree, set, row)
                });
                // The new figure's player starts in its pause: the kept Performer is not new, so nothing else would start a
                // clip on it, and the figure stood in its rest pose until the next command's clip.
                let mut player = AnimationPlayer::default();
                let mut transitions = crate::creature::clipset::ClipSet::of_install(&install.0);
                transitions
                    .play(
                        &mut player,
                        crate::creature::clipset::PAUSE_ROW,
                        pause,
                        std::time::Duration::ZERO,
                    )
                    .repeat();
                commands.entity(walker).insert((player, transitions));
            }
            None => {
                commands
                    .entity(walker)
                    .insert((performer, crate::creature::clipset::ClipSet::of_install(&install.0)));
            }
        }
        if let Some(look) = built
            .appearance
            .and_then(|a| crate::creature::lookat::make(&install.0, a, built.gender, &built.look_bones, 0x4A31_77C5))
        {
            commands.entity(built.figure).insert(look);
        }
        if let Some(face) = built.face.clone() {
            commands.entity(built.figure).insert(face);
        }
    }
    info!(
        "appearance {appearance}: walks at {} m/s, its cycle covering {} m/s",
        state.walk_speed, state.clip_speed
    );
    info!(
        "appearance {appearance} clips: pause {:?}, walk {:?}, run {:?}",
        install.0.anim_clip(appearance, built.gender, 1),
        install.0.anim_clip(appearance, built.gender, 56),
        install.0.anim_clip(appearance, built.gender, 70)
    );
    match redraw.and_then(|e| drawn.get_mut(e).ok()) {
        Some((_, performer, Some(mut kept))) => {
            kept.refigure(state);
            // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): the controller takes the model's level now.
            kept.model_lod = script_world.as_ref().map(|w| {
                paragon_core::rendering::model_node::lod_of_band(paragon_core::game::party::band(&w.0, w.0.hero()))
                    as i32
            });
            // A new appearance row stops the movement controller hard (`SetAppearanceType` 0x00A63D10 → `HardStop`
            // 0x00A63AF0): a shape taken ends the walk; a new figure of the same row walks on.
            if shape_changed && let Some(mut performer) = performer {
                crate::scripting::performer::hard_stop(&mut commands, walker, &mut performer, &mut kept);
            }
        }
        _ => {
            commands.entity(walker).insert(state);
        }
    }
    info!(
        "character {file} at {at:?}: {} models, {} meshes",
        built.models.len(),
        built.drawn
    );
}

#[cfg(test)]
mod walker_clips_tests {
    use super::{ClipRest, ClipTree, walker_clips};
    use bevy::prelude::*;

    /// #223: the walked hero carries what the row-loading systems ask of a creature (scripting/performer.rs's `deathblow` among
    /// them: AnimationGraphHandle, ClipRest and ClipTree), so its deathblow is carried out; its ClipTree is its appearance's,
    /// 1 when it has none, as `animate_creature` gives a placed creature's.
    #[test]
    fn the_walked_hero_has_the_clip_tree_its_deathblow_needs() {
        let mut world = World::new();
        let rest = bevy::platform::collections::HashMap::default();
        let hero = world.spawn(walker_clips(Handle::default(), &rest, Some(15), 2)).id();
        let stand_in = world.spawn(walker_clips(Handle::default(), &rest, None, 1)).id();
        let mut q = world.query::<(Entity, &AnimationGraphHandle, &ClipRest, &ClipTree)>();
        let trees: Vec<(Entity, i32, i32)> = q.iter(&world).map(|(e, _, _, t)| (e, t.appearance, t.gender)).collect();
        assert!(trees.contains(&(hero, 15, 2)), "{trees:?}");
        assert!(trees.contains(&(stand_in, 1, 1)), "{trees:?}");
    }
}

#[cfg(test)]
mod hero_redraw_tests {
    use super::hero_needs_redraw;
    use daolib_sys::Look;

    fn look(appearance: i32) -> Look {
        Look {
            appearance,
            gender: 1,
            head_morph: String::new(),
            hair_color: 0,
            skin_tint: 0,
            eyes_color: 0,
            body_tint: 0,
            body_tint_mask: 0,
            tattoo_tint: 0,
            tattoo: 0,
            head_rows: [1, 1, 1, 0xFF, 0xFF, 0xFF],
            equipment: Vec::new(),
        }
    }

    /// Issue #129: a hero drawn as the level's stand-in (no looks) before the scripts made it is drawn again once they
    /// have; one drawn from its looks is not, until they change; a level with no scripts keeps its figure.
    #[test]
    fn the_hero_is_redrawn_when_its_looks_differ_from_what_it_was_drawn_from() {
        let made = look(15);
        assert!(
            hero_needs_redraw(None, Some(&made)),
            "a stand-in gives way to the made hero"
        );
        assert!(
            !hero_needs_redraw(Some(&made), Some(&made)),
            "drawn from these looks already"
        );
        assert!(hero_needs_redraw(Some(&made), Some(&look(16))), "a shape taken");
        assert!(!hero_needs_redraw(None, None), "no scripts, no looks");
    }
}

/// What `CAppearance::SetupHeadParts` (0x006BFCD0, core's `setup_head_parts`) sets on the material instance `own` of the
/// mesh node `node`: the tint mask of a call that names the node (`AnimBase::SetTintMask` 0x00A5D210, `mml_tTintMask`) and
/// the colours of each call whose name stands for it (core's `tint_mask_colour_nodes`, 0x00A5D070; `mml_vTintMaskColours`
/// whole, `AnimBase::SetTintMaskColors` 0x00A604A0), a later call's over an earlier's. `has_node` is whether the model has a
/// node of that name. The answer is the mask set, if any, and whether colours were.
fn setup_head_parts_on_node(
    setup: &paragon_core::animation::character::HeadPartsSetup,
    node: &str,
    has_node: impl Fn(&str) -> bool,
    own: &mut MorphNodeParameters,
) -> (Option<String>, bool) {
    use paragon_core::animation::character::tint_mask_colour_nodes;
    use paragon_core::rendering::material_instance::ParameterKind;
    let mut mask = None;
    for (name, file) in &setup.masks {
        if name.eq_ignore_ascii_case(node) {
            own.insert(
                (ParameterKind::Texture, "mml_ttintmask".to_owned()),
                MorphValue::Texture(file.clone()),
            );
            mask = Some(file.clone());
        }
    }
    let mut colours = false;
    for (name, block) in &setup.colours {
        if tint_mask_colour_nodes(name, &has_node)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(node))
        {
            own.insert(
                (ParameterKind::Vector4Array, "mml_vtintmaskcolours".to_owned()),
                MorphValue::Vectors(block.to_vec()),
            );
            colours = true;
        }
    }
    (mask, colours)
}

/// Whether the mesh node `node` is one of a head part's (core's `HEAD_PART_NAMES`, each a numbered run:
/// `tint_mask_colour_nodes`). `has_node` is whether the model has a node of that name.
fn is_head_part_node(node: &str, has_node: impl Fn(&str) -> bool) -> bool {
    use paragon_core::animation::character::{HEAD_PART_NAMES, tint_mask_colour_nodes};
    HEAD_PART_NAMES.iter().any(|part| {
        tint_mask_colour_nodes(part, &has_node)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(node))
    })
}

/// Whether an item's tint block tints the mesh node `node`: a block names one mesh. `slot` is the appearance slot of an item
/// that names its block so; an item with none (a weapon's tint) is the whole part's.
fn tint_block_names(slot: Option<usize>, nodes: &[daolib_sys::Node], node: &str) -> bool {
    let Some(slot) = slot else { return true };
    let has = |n: &str| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(n));
    // ApplyMaterialOverrides 0x00A5DEC0 looks the block's name up among the part's nodes (`<chest>` is the first of ArmorM1,
    // RobeM1 and ClothesM1 the model has, the loop 0x00A5DF39..0x00A5DF5E) and tints that node alone, none where it finds none.
    let named = paragon_core::animation::character::tinted_node(slot, has); // 0x00A5DEC0
    named.is_some_and(|n| n.eq_ignore_ascii_case(node))
}

#[cfg(test)]
mod tint_block_tests {
    use super::tint_block_names;

    fn node(name: &str) -> daolib_sys::Node {
        daolib_sys::Node {
            name: name.to_owned(),
            kind: String::new(),
            parent: None,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            mesh: None,
            trail: None,
        }
    }

    /// ApplyMaterialOverrides (0x00A5DEC0): `<chest>` is the first of ArmorM1, RobeM1 and ClothesM1 the model has.
    #[test]
    fn a_chest_block_tints_the_first_chest_node_the_model_has() {
        let nodes = [node("RobeM1"), node("ClothesM1"), node("GlovesM1")];
        assert!(tint_block_names(Some(0), &nodes, "robem1"));
        assert!(!tint_block_names(Some(0), &nodes, "ClothesM1"));
        assert!(!tint_block_names(Some(0), &nodes, "GlovesM1"));
    }

    /// The exe's lookup finds no node and the block is applied to none: the part is not tinted as a whole.
    #[test]
    fn a_block_whose_node_the_model_lacks_tints_nothing() {
        let nodes = [node("ArmorM1")];
        assert!(!tint_block_names(Some(1), &nodes, "ArmorM1"));
        assert!(!tint_block_names(Some(5), &nodes, "ArmorM1"));
    }

    #[test]
    fn an_item_with_no_slot_tints_the_whole_part() {
        assert!(tint_block_names(None, &[node("Any")], "Any"));
    }
}

#[cfg(test)]
mod volume_sampler_tests {
    use super::read_volume;
    use bevy::image::{ImageAddressMode, ImageSampler};

    /// A DDS volume of one 8-bit luminance channel, 1 x 1 x 2, as `gore_default.dds` is made.
    fn volume() -> Vec<u8> {
        let mut bytes = vec![0u8; 128 + 2];
        bytes[..4].copy_from_slice(b"DDS ");
        bytes[12..16].copy_from_slice(&1u32.to_le_bytes());
        bytes[16..20].copy_from_slice(&1u32.to_le_bytes());
        bytes[24..28].copy_from_slice(&2u32.to_le_bytes());
        bytes[80..84].copy_from_slice(&0x0002_0000u32.to_le_bytes());
        bytes[88..92].copy_from_slice(&8u32.to_le_bytes());
        bytes[112..116].copy_from_slice(&0x0020_0000u32.to_le_bytes());
        bytes
    }

    /// smpGore in every `.sta` that has it (states.erf): wrap in U and V, clamp in W.
    #[test]
    fn the_gore_volume_wraps_in_u_and_v_and_clamps_in_w() {
        let image = read_volume(&volume()).expect("a luminance volume reads");
        let ImageSampler::Descriptor(sampler) = &image.sampler else {
            panic!("the volume has its own sampler");
        };
        assert_eq!(sampler.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(sampler.address_mode_v, ImageAddressMode::Repeat);
        assert_eq!(sampler.address_mode_w, ImageAddressMode::ClampToEdge);
    }
}

#[cfg(test)]
mod set_max_anisotropy_tests {
    use super::{Sampler, picture_sampler};
    use bevy::image::{ImageAddressMode, ImageSampler};

    /// D3DGraphicsDriver::SetMaxAnisotropy (slot 94, 0x0086B510) has no caller, so the driver's +0x10C stays at the 1 of
    /// the constructor (0x0086BAD5) and every sampler is reset to it (0x0086FD5E): a picture's sampler has a maximum
    /// anisotropy of 1, however it is addressed. D3DGraphicsDriver::GetMaxAnisotropy (slot 95, 0x0086B520) gives that
    /// +0x10C as it stands, unclamped, so the 1 is the one value every sampler carries.
    #[test]
    fn every_picture_sampler_keeps_the_constructors_anisotropy_of_one() {
        for (sampler, mode) in [
            (Sampler::LINEAR_WRAP, ImageAddressMode::Repeat),
            (Sampler::LINEAR_CLAMP, ImageAddressMode::ClampToEdge),
        ] {
            let ImageSampler::Descriptor(sampler) = picture_sampler(sampler) else {
                panic!("a picture has its own sampler");
            };
            assert_eq!(sampler.anisotropy_clamp, 1);
            assert_eq!(sampler.address_mode_u, mode);
            assert_eq!(sampler.address_mode_v, mode);
        }
    }
}

#[cfg(test)]
mod texture_sampler_tests {
    use super::{Sampler, texture_samplers};
    use daolib_sys::{Pass, PassParameter, SAMPLER_STATE_COUNT, TextureSampler};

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
    /// texture takes that sampler by its parameter's name, and a texture the shader does not sample (no unit) has none, so
    /// the object gives it DefaultState.sta's.
    #[test]
    fn a_texture_takes_the_sampler_its_pass_gives_its_unit() {
        // By sta::SamplerType (0 ADDRESSU, 1 ADDRESSV, 3 MAGFILTER, 4 MINFILTER, 5 MIPFILTER) the sta::SamplerValue codes
        // (2 TEXADD_CLAMP, 6 TEXFILT_POINT, 5 TEXFILT_NONE) DAMshOpqe1S.sta gives smpFresnelMask.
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
mod apply_morph_vertices_tests {
    use super::apply_morph_vertices;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
    use bevy::platform::collections::HashMap;
    use bevy::prelude::*;

    /// A chunk of three vertices with positions, normals and texture coordinates.
    fn chunk() -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]])
    }

    fn morph(node: &str, places: Vec<[f32; 4]>) -> HashMap<String, Vec<[f32; 4]>> {
        HashMap::from_iter([(node.to_owned(), places)])
    }

    fn positions(mesh: &Mesh) -> Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.clone(),
            other => panic!("positions are {other:?}"),
        }
    }

    const MOVED: [[f32; 4]; 3] = [[5.0, 6.0, 7.0, 1.0], [8.0, 9.0, 10.0, 1.0], [11.0, 12.0, 13.0, 1.0]];

    #[test]
    fn a_morph_node_of_the_chunks_vertex_count_gives_its_positions() {
        let morphed = apply_morph_vertices(&morph("facem1", MOVED.to_vec()), "FaceM1", &chunk()).expect("morphed");
        assert_eq!(
            positions(&morphed),
            [[5.0, 6.0, 7.0], [8.0, 9.0, 10.0], [11.0, 12.0, 13.0]]
        );
    }

    #[test]
    fn only_the_position_is_the_morphs() {
        let original = chunk();
        let morphed = apply_morph_vertices(&morph("facem1", MOVED.to_vec()), "FaceM1", &original).expect("morphed");
        assert_eq!(morphed.count_vertices(), 3);
        for attribute in [Mesh::ATTRIBUTE_NORMAL, Mesh::ATTRIBUTE_UV_0] {
            assert_eq!(
                morphed.attribute(attribute).map(|v| v.get_bytes().to_vec()),
                original.attribute(attribute).map(|v| v.get_bytes().to_vec())
            );
        }
    }

    #[test]
    fn a_morph_node_of_another_vertex_count_leaves_the_chunks_vertices() {
        let chunk = chunk();
        assert!(apply_morph_vertices(&morph("facem1", MOVED[..2].to_vec()), "FaceM1", &chunk).is_none());
        let mut more = MOVED.to_vec();
        more.push([0.0, 0.0, 0.0, 1.0]);
        assert!(apply_morph_vertices(&morph("facem1", more), "FaceM1", &chunk).is_none());
    }

    #[test]
    fn a_morph_node_without_vertices_or_another_nodes_leaves_the_chunks_vertices() {
        let chunk = chunk();
        assert!(apply_morph_vertices(&morph("facem1", Vec::new()), "FaceM1", &chunk).is_none());
        assert!(apply_morph_vertices(&morph("hairm1", MOVED.to_vec()), "FaceM1", &chunk).is_none());
        // A chunk of no vertices and a node of none: the node has no vertex buffer (+0x10), so nothing is applied.
        let empty = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        assert!(apply_morph_vertices(&morph("facem1", Vec::new()), "FaceM1", &empty).is_none());
    }

    #[test]
    fn no_morph_leaves_the_chunks_vertices() {
        assert!(apply_morph_vertices(&HashMap::default(), "FaceM1", &chunk()).is_none());
    }
}

#[cfg(test)]
mod set_root_node_scale_tests {
    use bevy::prelude::*;
    use bevy::transform::TransformPlugin;
    use paragon_core::animation::character::model_scale;

    /// A creature's body node at a row's scale with a hook node under it, as `spawn_creature` spawns them; the hook's
    /// global transform once propagated.
    fn hook_under_root(cell: impl Fn(&str) -> Option<f32>) -> GlobalTransform {
        let mut app = App::new();
        app.add_plugins(TransformPlugin);
        let scale = model_scale(cell).map_or(Vec3::ONE, Vec3::from_array);
        let root = app.world_mut().spawn(Transform::from_scale(scale)).id();
        let hook = app
            .world_mut()
            .spawn((Transform::from_xyz(1.0, 1.0, 1.0), ChildOf(root)))
            .id();
        app.update();
        *app.world().get::<GlobalTransform>(hook).unwrap()
    }

    /// `Object::SetRootNodeScale` 0x00542FE0 stores the scale on the root node and marks it dirty (0x00542FEF, 0x00542FF5), so
    /// a node under the root, a hook a weapon or effect hangs from, is scaled with it, its place under the root too.
    #[test]
    fn set_root_node_scale_0x00542fe0_scales_every_node_under_the_root() {
        let at = hook_under_root(|c| match c {
            "ModelScaleX" => Some(2.0),
            "ModelScaleY" => Some(3.0),
            "ModelScaleZ" => Some(4.0),
            _ => None,
        });
        assert!(at.scale().abs_diff_eq(Vec3::new(2.0, 3.0, 4.0), 1e-6));
        assert!(at.translation().abs_diff_eq(Vec3::new(2.0, 3.0, 4.0), 1e-6));
    }

    /// With no scale stored (ApplyModelScale 0x006A13C0 not reaching slot 0x7C, or SetRootNodeScale 0x00542FE0 with no root at
    /// 0x00542FEB), the model is left as it was: the nodes under the root at unit scale.
    #[test]
    fn set_root_node_scale_0x00542fe0_not_called_leaves_the_model_unscaled() {
        let at = hook_under_root(|_| None);
        assert!(at.scale().abs_diff_eq(Vec3::ONE, 1e-6));
        assert!(at.translation().abs_diff_eq(Vec3::ONE, 1e-6));
    }
}

#[cfg(test)]
mod lamp_tests {
    use super::LevelLamp;
    use bevy::prelude::*;

    /// `Instantiate` (0x0055FAC0) gives the node the blueprint's colour (`SetColor`, 0x0055FB0C), radius (0x0055FB11) and
    /// Version (0x0055FB41), and the lamp keeps its flicker values for the controller (0x0055FC31-0x0055FC50).
    #[test]
    fn a_layout_lamp_takes_its_blueprints_colour_radius_version_and_flicker() {
        let layout = daolib_sys::Lamp {
            name: "torch".into(),
            at: [1.0, 2.0, 3.0],
            colour: [0.8, 0.4, 0.2],
            radius: 6.5,
            variation: 0.3,
            period: 0.075,
            period_delta: 0.025,
            is_static: false,
            affect_domain: 2,
            can_be_occluded: true,
            version: 1,
        };
        let at = Vec3::new(10.0, 20.0, 30.0);
        let lamp = LevelLamp::of(&layout, at, Some(4));
        assert_eq!(lamp.colour, Vec3::new(0.8, 0.4, 0.2));
        assert_eq!(lamp.radius, 6.5);
        assert_eq!(lamp.version, 1);
        assert_eq!((lamp.variation, lamp.period, lamp.period_delta), (0.3, 0.075, 0.025));
        assert_eq!((lamp.at, lamp.room), (at, Some(4)));
    }
}
