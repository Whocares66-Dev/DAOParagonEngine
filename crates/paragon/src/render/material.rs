//! The game's materials as Bevy materials, one per shader family as the game's `.mat` files
//! split them (dev/FEASIBILITY.md, "Rendering"). [`DaoStatic`] is static.mat's "Default"
//! semantic, the game's Static1 shaders ported (`shaders/dao_static.wesl` says from what);
//! [`DaoTerrain`] Terrain.mat's "HighLod", Terrain1 (`shaders/dao_terrain.wesl`); [`DaoTree`] the
//! SpeedTree materials' branches, fronds and leaf cards (`shaders/dao_tree.wesl`).

use crate::render::state::Draw;
use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

pub struct DaoMaterialPlugin;

/// Gives a material its pass's render state as the key its pipeline is specialised on (`state::Draw`, from
/// `MaterialObject.state`): the material holds `state` and has `#[bind_group_data(Draw)]`; its `specialize` calls
/// `state::apply` and its `alpha_mode` is the state's.
macro_rules! draw_state {
    ($material:ty) => {
        impl From<&$material> for crate::render::state::Draw {
            fn from(material: &$material) -> Self {
                material.state
            }
        }
    };
}

/// The game draws in the groups of `dadefaultsub.sub.xml` (packages/core/data/subqueuefiles.erf; core's SubmissionProgram,
/// DAOLib #293; dev/EFFECTS.md, "The draw order"), in the order the file lists them: among them the sky dome (`SkyDome`,
/// the clouds' draw among it), the water (`WaterPlanes`: "render water planes before everything else transparent"), and
/// `TransparentGeometry`, the emitters and the transparent class sorted farthest first. Bevy sorts its one transparent
/// phase by each mesh's view depth plus the material's bias (the sort key, `Transparent3d`'s distance), so a material is
/// given a bias of its group's distance in groups from `TransparentGeometry`, `GROUP_STEP` a group, past any depth a level
/// has: a water plane's middle can lie behind the camera (the Fade's, 1000 m square, put it after the anvil's fire and over
/// the flames, #212). `group` is the group the program puts the material in, the one that claims it
/// ([`daolib_sys::Materials::draw_group`]; a `keep copy` class draws it in an earlier group too) among `groups`
/// ([`daolib_sys::Materials::draw_groups`]); 0 where it is in none or the program has no `TransparentGeometry`.
pub fn order_bias(groups: &[String], group: Option<usize>) -> f32 {
    let Some(transparent) = groups.iter().position(|g| g == "TransparentGeometry") else {
        return 0.0;
    };
    group.map_or(0.0, |g| (g as f32 - transparent as f32) * GROUP_STEP)
}

/// The bias a group takes, per group from `TransparentGeometry` (see [`order_bias`]).
const GROUP_STEP: f32 = 1.0e5;

impl Plugin for DaoMaterialPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_static.wesl");
        embedded_asset!(app, "shaders/dao_character.wesl");
        embedded_asset!(app, "shaders/dao_terrain.wesl");
        embedded_asset!(app, "shaders/dao_sky.wesl");
        embedded_asset!(app, "shaders/dao_clouds.wesl");
        embedded_asset!(app, "shaders/dao_vista.wesl");
        embedded_asset!(app, "shaders/dao_water.wesl");
        embedded_asset!(app, "shaders/dao_flowing_water.wesl");
        embedded_asset!(app, "shaders/dao_lava.wesl");
        embedded_asset!(app, "shaders/dao_vfx.wesl");
        embedded_asset!(app, "shaders/dao_vfx_mesh.wesl");
        embedded_asset!(app, "shaders/dao_tree.wesl");
        if let Err(e) = app
            .world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(STATIC_INSTANCES.id(), instance_buffer())
        {
            error!("the static instances' buffer: {e}");
        }
        app.add_plugins((
            MaterialPlugin::<DaoStatic>::default(),
            MaterialPlugin::<DaoCharacter>::default(),
            MaterialPlugin::<DaoTerrain>::default(),
            MaterialPlugin::<DaoSky>::default(),
            MaterialPlugin::<DaoClouds>::default(),
            MaterialPlugin::<DaoVista>::default(),
            MaterialPlugin::<DaoWater>::default(),
            MaterialPlugin::<DaoFlowingWater>::default(),
            MaterialPlugin::<DaoLava>::default(),
            MaterialPlugin::<DaoVfx>::default(),
            MaterialPlugin::<DaoVfxMesh>::default(),
            MaterialPlugin::<DaoTree>::default(),
        ))
        .add_systems(PreStartup, make_defaults)
        .add_systems(PostUpdate, upload_static_instances)
        .add_systems(PostUpdate, face_heads.after(TransformSystems::Propagate));
    }
}

/// The value of each parameter a material object's pass reads, by lower-case name, as `MaterialObject::ApplyParamDefaults`
/// (0x005028C0) leaves them: the object's own where it has one of the pass parameter's kind (the engine keeps one table
/// per kind and asks `Has*Parameter` of that one, 0x004FF3F0 and its kin), else what the definition's parameter holds
/// unset (`Pass parameter::unset`: a Float its Default or 0, a Vector4f its one group or zeros, an array its groups cut
/// to Size or zeros, a matrix its Default or the identity, a texture its default's name). A parameter of the object the
/// pass does not have is kept as written. Internal parameters, which the engine fills, are left out. The instance's own
/// values, of the pass parameter's name and kind, are over the object's (`ApplyPassParameters` 0x004F3340, which asks
/// the instance first, 0x004F339A; core's `apply_pass_parameters`).
pub fn parameter_values(
    pass: &[daolib_sys::PassParameter],
    object: &[daolib_sys::MaoParameter],
    instance: &[daolib_sys::MaoParameter],
) -> bevy::platform::collections::HashMap<String, String> {
    let mut values = bevy::platform::collections::HashMap::default();
    for p in object {
        values.insert(p.name.to_ascii_lowercase(), p.value.clone());
    }
    for p in pass.iter().filter(|p| !p.internal) {
        let name = p.name.to_ascii_lowercase();
        let own = object
            .iter()
            .any(|o| o.name.eq_ignore_ascii_case(&p.name) && o.kind.eq_ignore_ascii_case(&p.kind));
        if !own && !p.unset.is_empty() {
            values.insert(name, p.unset.clone());
        }
    }
    let provided = paragon_core::material_instance::apply_pass_parameters(
        true,
        pass,
        |p| {
            instance
                .iter()
                .find(|i| i.name.eq_ignore_ascii_case(&p.name) && i.kind.eq_ignore_ascii_case(&p.kind))
                .map(|i| i.value.clone())
        },
        |p| values.get(&p.name.to_ascii_lowercase()).cloned(),
    );
    for (p, value) in provided {
        values.insert(p.name.to_ascii_lowercase(), value);
    }
    values
}

/// A face's surface, with the head bone its shader shadows about (Face0.psh's v_HeadBonePositionAndIndex).
#[derive(Component)]
pub struct FaceHead {
    pub head: Entity,
    pub material: Handle<DaoCharacter>,
}

/// Gives each face material its head bone's place, in Bevy's space, as the frame draws it.
fn face_heads(
    faces: Query<(Entity, &FaceHead)>,
    places: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    playing: Query<&crate::creature::face::FacePlay>,
    mut materials: ResMut<Assets<DaoCharacter>>,
) {
    for (entity, face) in &faces {
        // The weights of the face animation playing on the creature this face belongs to.
        let weights = std::iter::successors(Some(entity), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find_map(|e| playing.get(e).ok())
            .map_or([0.0; 8], crate::creature::face::FacePlay::emotions);
        let emotions = [
            Vec4::new(weights[0], weights[1], weights[2], weights[3]),
            Vec4::new(weights[4], weights[5], weights[6], weights[7]),
        ];
        if materials
            .get(&face.material)
            .is_some_and(|m| m.params.emotions != emotions)
            && let Some(mut m) = materials.get_mut(&face.material)
        {
            m.params.emotions = emotions;
        }
        let Ok(place) = places.get(face.head) else { continue };
        let head = place.translation().extend(1.0);
        if materials.get(&face.material).is_some_and(|m| m.params.head != head)
            && let Some(mut m) = materials.get_mut(&face.material)
        {
            m.params.head = head;
        }
    }
}

/// The textures a material's definition names as defaults ("Default_black", "Default_FlatNM",
/// "Default_SpecularMask"), for a material object that leaves a slot empty.
#[derive(Resource, Clone)]
pub struct DefaultTextures {
    /// default_black.dds as the install has it (core textures.erf, 4x4 B8G8R8A8, read 2026-10-24): every texel
    /// (0, 0, 0, 255). What every .mat's Default_Black (any case) is: the tint, emissive, heraldry, emotion, tattoo
    /// and decal masks, the lightmap of Static.mat. Not zero alpha (#257).
    pub black: Handle<Image>,
    /// default_blackzero.dds (every texel 0, alpha 0): named by no .mat of the install's materials.erf.
    pub black_zero: Handle<Image>,
    /// Default_Gray50 (default_gray50.dds, 24-bit, every texel 128): Static.mat's relief map.
    pub gray50: Handle<Image>,
    /// Default_White (the distortion modifiers' default): every texel (255, 255, 255, 255).
    pub white: Handle<Image>,
    pub flat_normal: Handle<Image>,
    /// Default_SpecularMask: the engine binds the install's default_specularmask.dds for it (the unmodified
    /// tower's frame captured by Eluvian's frame_capture, 2026-10-23: smpSpecularMask on the apprentice robe's
    /// ArmourSkinTint draw, whose .mao names none, and on the rugs' Static1 draws), every texel of which is
    /// (0, 0, 0, 12): no highlight colour of its own, and an exponent of 12/255 x 255 + 1 = 13.
    pub specular_mask: Handle<Image>,
    /// A cube of black, for an object with no probe's cube: no reflection.
    pub black_cube: Handle<Image>,
    /// Default_Missing, default_missing.dds as the install has it (32x32, read 2026-10-24): flat grey, texels
    /// (128, 128, 128, 255) (DAOLib dev/CHARACTERS.md "A model's level of detail", 9dfe1ce): the default of every
    /// .mat's diffuse, HairAlpha.mat's packed texture and tint noise (as uh_har_h01a_l3 names none), the terrain's
    /// palette, the vistas' lightmap.
    pub missing: Handle<Image>,
    /// A 1 x 1 x 1 volume of white, `smpGore` where the install's gore_default.dds does not read: no blood anywhere.
    pub gore: Handle<Image>,
}

impl DefaultTextures {
    /// The texture a .mat parameter's default names (`Default_Black`, any case), where it is one of the install's
    /// default_*.dds this resource holds.
    pub fn named(&self, name: &str) -> Option<&Handle<Image>> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "default_black" => &self.black,
            "default_blackzero" => &self.black_zero,
            "default_white" => &self.white,
            "default_missing" => &self.missing,
            "default_flatnm" => &self.flat_normal,
            "default_specularmask" => &self.specular_mask,
            "default_gray50" => &self.gray50,
            _ => return None,
        })
    }
}

fn make_defaults(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut black_cube = Image::new_fill(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    black_cube.texture_view_descriptor = Some(bevy::render::render_resource::TextureViewDescriptor {
        dimension: Some(bevy::render::render_resource::TextureViewDimension::Cube),
        ..default()
    });
    let black_cube = images.add(black_cube);
    let gore = images.add(Image::new_fill(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D3,
        &[255],
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let mut one = |rgba: [u8; 4]| {
        images.add(Image::new_fill(
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &rgba,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        ))
    };
    commands.insert_resource(DefaultTextures {
        gore,
        black_cube,
        black: one([0, 0, 0, 255]),
        black_zero: one([0, 0, 0, 0]),
        gray50: one([128, 128, 128, 255]),
        white: one([255, 255, 255, 255]),
        missing: one([128, 128, 128, 255]),
        // default_flatnm.dds, DXT5 (one block, read 2026-10-24): alpha 127 (x), the colour block's 2/3 point (126, 127,
        // 126) (y in green): the normal straight out.
        flat_normal: one([126, 127, 126, 127]),
        specular_mask: one([0, 0, 0, 12]),
    });
}

/// A point light given to an object, as the engine gives up to four (g_vLightParams).
#[derive(Clone, Copy, Debug, Default)]
pub struct PointLight {
    /// In Bevy's world space.
    pub position: Vec3,
    pub reach: f32,
    pub colour: Vec3,
}

/// The uniform block of [`DaoStatic`], laid out as `shaders/dao_static.wesl`'s `DaoStatic`.
#[derive(ShaderType, Clone, Debug)]
pub struct DaoStaticParams {
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    pub tint: Vec4,
    pub falloff: Vec4,
    pub misc: Vec4,
    /// x: the game's shader, as [`StaticVariant`]; y: mml_fReliefAspect (Static1_Relief); z: [`StaticModel`].
    pub variant: Vec4,
    /// The fog's colour, and in w its intensity squared (mml_vFogParams[0]).
    pub fog_colour: Vec4,
    /// x one less the fog's cap (mml_vFogParams[1].x); y 1 where the level has fog.
    pub fog: Vec4,
    /// The dynamic light (g_vLightParams[9] and [11], with g_bShaderControlBooleans[0]): an
    /// effect's light (vfx.rs), its place and reach in Bevy's space, its colour with
    /// Color's own w (`LightState::Fill`, 0x0046B4DE); both zero with none, which the shader reads as no reach.
    pub dynamic_light: [Vec4; 2],
    /// The pass state's alpha test (`state::AlphaTest::uniform`): x the function's code, y the reference over 255, z 1
    /// where there is one.
    pub alpha_test: Vec4,
}

/// Which of the game's static shaders a [`DaoStatic`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticVariant {
    /// Static1.psh: opaque.
    Opaque = 0,
    /// Static1_Alpha.psh: blended by the diffuse texture's alpha.
    Alpha = 1,
    /// Static1_Punch.psh: cut out where the diffuse texture's alpha is under 0.3.
    Punch = 2,
    /// Black.psh.
    Black = 3,
    /// Prop1.psh: no lightmap; the room probe's irradiance and an emissive mask.
    Prop = 4,
    /// PropAlpha1.psh: Prop1 blended by the diffuse texture's alpha.
    PropAlpha = 5,
    /// Prop1_Punch.psh: Prop1 cut out where the diffuse texture's alpha times the opacity is under 0.3.
    PropPunch = 6,
    /// Static1_Relief.psh: Static1 with the uv walked through a height map (smpReliefMap) first.
    Relief = 7,
    /// Static3.psh: the far level meshes' vertex-lit shader (static.mat's LOD3): lightmap, the
    /// lamps and sun worked out at the vertices, no normal map or highlight.
    Static3 = 8,
    /// Static3_Alpha.psh: Static3 with the diffuse texture's alpha times the opacity as its alpha (static.mat's LOD3Punch).
    Static3Alpha = 9,
}

/// The pixel shader whose family draws a given one: an SM2_ shader whose listing does the same arithmetic as its
/// shader model 3 twin (the constants and the instruction kinds compared, 2026-11-03; SM2 spells a `lrp`, an `abs` or a
/// `mov` where SM3 has another form) is drawn by the twin's family. INFERRED (#169) for the water pair's specular
/// guard, where SM3 has one `cmp` more than SM2, and for the vertex shaders' sameness, which is not compared.
pub fn family_shader(pixel_shader: &str) -> &str {
    const TWINS: &[&str] = &[
        "black.psh",
        "vista3.psh",
        "sky.psh",
        "clouds.psh",
        "water0.psh",
        "water0nospec.psh",
        "waterflowing0.psh",
        "lava0.psh",
        "vfxchunky0.psh",
        "reticle.psh",
        "reticletint.psh",
        "vfx0_addv.psh",
        "vfx0_addv_alt.psh",
        "vfx0_alt.psh",
        "vfx0_atm.psh",
        "vfx0_dba.psh",
        "vfx0_volumetexture.psh",
        "vfx0_vt_addv.psh",
    ];
    match pixel_shader.strip_prefix("sm2_") {
        Some(rest) if TWINS.contains(&rest) => rest,
        _ => pixel_shader,
    }
}

/// Which of the game's lighting models a static shader is, `DaoStaticParams::variant`'s z: the shader model and detail
/// level it belongs to (Static.mat's Default semantic picks Static1.psh at detail 2 and 3, Static1_Fast.psh at 1 and
/// SM2_Static3.psh at 0, through `SelectTechnique` 0x005073C0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticModel {
    /// The shader model 3 listings at detail 2 and 3.
    Full = 0,
    /// Static1_Fast.psh (detail 1): Static1.psh with the points' and the dynamic light's highlights left out and the
    /// shadow's maps read once.
    Fast = 1,
    /// The SM2_ shaders (detail 0): half-lambert diffuse from the first lamp and the sun, no normal map, no shadow.
    Sm2 = 2,
}

/// A static pixel shader of the game's: its [`StaticVariant`] and [`StaticModel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticShader {
    pub variant: StaticVariant,
    pub model: StaticModel,
}

impl StaticShader {
    /// The shader a pixel shader of the game's is, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        let (name, model) = match pixel_shader.strip_prefix("sm2_") {
            Some(rest) => (rest, StaticModel::Sm2),
            None if pixel_shader == "static1_fast.psh" => ("static1.psh", StaticModel::Fast),
            None => (pixel_shader, StaticModel::Full),
        };
        let variant = match name {
            "static3_alpha.psh" => StaticVariant::Static3Alpha,
            // SM2_Static1_Relief.psh's listing is SM2_Static1.psh's to the instruction (the walk is SM3's alone).
            other => StaticVariant::of(other)?,
        };
        Some(Self { variant, model })
    }
}

impl StaticVariant {
    /// The variant drawing with a pixel shader of the game's, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        match pixel_shader {
            "static1.psh" => Some(Self::Opaque),
            "static1_alpha.psh" => Some(Self::Alpha),
            "static1_punch.psh" => Some(Self::Punch),
            "black.psh" => Some(Self::Black),
            "prop1.psh" => Some(Self::Prop),
            "propalpha1.psh" => Some(Self::PropAlpha),
            "prop1_punch.psh" => Some(Self::PropPunch),
            "static1_relief.psh" => Some(Self::Relief),
            "static3.psh" => Some(Self::Static3),
            _ => None,
        }
    }
}

impl Default for DaoStaticParams {
    /// static.mat's defaults: the lightmap whole, no tint, falloff "0 0 1.5 1.5", opaque, a
    /// reflection multiplier of 1.
    fn default() -> Self {
        Self {
            ambient: Vec4::ZERO,
            sun_direction: Vec4::ZERO,
            sun_color: Vec4::ZERO,
            tint: Vec4::ZERO,
            falloff: Vec4::new(0.0, 0.0, 1.5, 1.5),
            misc: Vec4::new(1.0, 1.0, 0.0, 0.0),
            variant: Vec4::ZERO,
            fog_colour: Vec4::ZERO,
            fog: Vec4::ZERO,
            dynamic_light: [Vec4::ZERO; 2],
            alpha_test: Vec4::ZERO,
        }
    }
}

/// What the game sets per draw on a static mesh's material, apart from the material itself: the shader constants of the
/// object drawn, not of its material object (`MaterialObjectInstance::Render` takes the drawn node, +0xE4, DAOLib SCENE.md
/// section 7; the game-side parameter provider 0x004F8A10 reads the drawn object from it). A material here is one per material
/// object, lightmap atlas, ambient and probe cube, so that the meshes of one object batch; each mesh's lightmap place, lamps
/// and room probe's irradiance are a row of a storage buffer, found by its `MeshTag` (`shaders/dao_static.wesl`'s
/// `StaticInstance`). That the engine's provider reads these three from the drawn node is inferred (#169).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticInstance {
    /// mml_vLightmapOffsetAndScale: u and v offset, u and v scale.
    pub lightmap_offset_scale: Vec4,
    /// The point lights the engine chose for the object (g_vLightParams[0], [5], [7]): place and reach, then colour.
    pub light_position_reach: [Vec4; 4],
    pub light_color: [Vec4; 4],
    /// The room probe's irradiance: the red, green and blue matrices' rows (g_mLightParams).
    pub irradiance: [Vec4; 12],
    /// x: the point lights given.
    pub lamp_count: Vec4,
}

impl Default for StaticInstance {
    /// The lightmap whole, no lamps, no probe.
    fn default() -> Self {
        Self {
            lightmap_offset_scale: Vec4::new(0.0, 0.0, 1.0, 1.0),
            light_position_reach: [Vec4::ZERO; 4],
            light_color: [Vec4::ZERO; 4],
            irradiance: [Vec4::ZERO; 12],
            lamp_count: Vec4::ZERO,
        }
    }
}

impl StaticInstance {
    /// A row's size in the buffer: 22 vectors.
    const BYTES: usize = 22 * 16;

    /// Gives the object its lights, the first four.
    pub fn set_lights(&mut self, lights: &[PointLight]) {
        let given = lights.len().min(4);
        for (i, light) in lights.iter().take(given).enumerate() {
            self.light_position_reach[i] = light.position.extend(light.reach);
            self.light_color[i] = light.colour.extend(1.0);
        }
        self.lamp_count.x = given as f32;
    }

    fn write(&self, out: &mut Vec<u8>) {
        let rows = std::iter::once(&self.lightmap_offset_scale)
            .chain(&self.light_position_reach)
            .chain(&self.light_color)
            .chain(&self.irradiance)
            .chain(std::iter::once(&self.lamp_count));
        for row in rows {
            for v in row.to_array() {
                out.extend_from_slice(&v.to_ne_bytes());
            }
        }
    }
}

/// The buffer of every static mesh's [`StaticInstance`], found by the same handle in every [`DaoStatic`].
pub const STATIC_INSTANCES: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("6c1d6d0a-2f5e-4d5b-9d0b-3a2d5c1e7f10");

/// The rows, and which of them a flickering lamp feeds (render/lamp_flicker.rs: the lamps of its registers in order).
struct InstanceTable {
    rows: Vec<StaticInstance>,
    feeds: Vec<(u32, Vec<usize>)>,
    dirty: bool,
}

static INSTANCES: std::sync::Mutex<Option<InstanceTable>> = std::sync::Mutex::new(None);

fn with_table<R>(f: impl FnOnce(&mut InstanceTable) -> R) -> R {
    let mut guard = INSTANCES.lock().unwrap();
    f(guard.get_or_insert_with(|| InstanceTable {
        // Row 0 is the default, what a mesh with no row of its own reads (tag 0).
        rows: vec![StaticInstance::default()],
        feeds: Vec::new(),
        dirty: true,
    }))
}

/// Gives a mesh its row; `fed_by` the level's lamps of its registers where any of them flickers. The tag to set.
pub fn add_static_instance(row: StaticInstance, fed_by: Vec<usize>) -> u32 {
    with_table(|t| {
        let at = t.rows.len() as u32;
        t.rows.push(row);
        if !fed_by.is_empty() {
            t.feeds.push((at, fed_by));
        }
        t.dirty = true;
        at
    })
}

/// The rows a flickering lamp feeds and their lamps, for the flicker.
pub fn static_instance_feeds() -> Vec<(u32, Vec<usize>)> {
    with_table(|t| t.feeds.clone())
}

/// Sets the colour registers of a row (the lamps' colours times their flicker).
pub fn set_static_instance_colours(at: u32, colours: &[Vec4]) {
    with_table(|t| {
        if let Some(row) = t.rows.get_mut(at as usize) {
            for (register, colour) in colours.iter().take(4).enumerate() {
                if row.light_color[register] != *colour {
                    row.light_color[register] = *colour;
                    t.dirty = true;
                }
            }
        }
    });
}

/// The buffer as the rows are now, padded to a power of two rows so that it keeps its size (a buffer of another size is a
/// new buffer and each material's bind group is made again; the same size is written in place).
fn instance_buffer() -> ShaderBuffer {
    with_table(|t| {
        let capacity = t.rows.len().next_power_of_two().max(64);
        let mut bytes = Vec::with_capacity(capacity * StaticInstance::BYTES);
        for row in &t.rows {
            row.write(&mut bytes);
        }
        bytes.resize(capacity * StaticInstance::BYTES, 0);
        t.dirty = false;
        ShaderBuffer::new(bytes, RenderAssetUsages::default())
    })
}

fn upload_static_instances(mut buffers: ResMut<Assets<ShaderBuffer>>) {
    if with_table(|t| t.dirty)
        && let Err(e) = buffers.insert(STATIC_INSTANCES.id(), instance_buffer())
    {
        error!("the static instances' buffer: {e}");
    }
}

/// static.mat's "Default" semantic, Static1.vsh and Static1.psh, and the variants of it
/// ([`StaticVariant`]). Every texture is bound as stored
/// (not sRGB): the shader works in the game's gamma space. Drawn under its pass's render state (`state`): the blend and
/// the depth write are the state's, its alpha test the shader's (`params.alpha_test`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoStatic {
    #[uniform(0)]
    pub params: DaoStaticParams,
    /// [`STATIC_INSTANCES`], where each mesh's [`StaticInstance`] is.
    #[storage(15, read_only)]
    pub instances: Handle<ShaderBuffer>,
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub lightmap: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub normal_map: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    pub specular_mask: Handle<Image>,
    #[texture(9)]
    #[sampler(10)]
    pub emissive_mask: Handle<Image>,
    /// The object's room probe's reflection cube (smpCubemap0).
    #[texture(11, dimension = "cube")]
    #[sampler(12)]
    pub reflection: Handle<Image>,
    /// smpReliefMap (Static1_Relief): the height map, 1 at the surface and less as it goes in.
    #[texture(13)]
    #[sampler(14)]
    pub relief_map: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoStatic);

impl Material for DaoStatic {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_static.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoTerrain`], laid out as `shaders/dao_terrain.wesl`'s `DaoTerrain`.
#[derive(ShaderType, Clone, Debug, Default)]
pub struct DaoTerrainParams {
    pub lightmap_offset_scale: Vec4,
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    /// mml_vPalette_dimensions: a cell's width and height, the palette's columns and rows.
    pub palette_dimensions: Vec4,
    /// mml_vPalette_parameters: a cell's border's width and height, its inside's width and height.
    pub palette_parameters: Vec4,
    /// mml_mUVScaleValues' first two rows: the eight layers' tiling.
    pub uv_scale: [Vec4; 2],
    pub fog_colour: Vec4,
    pub fog: Vec4,
    /// mml_vSpecularColor: the eight layers' specular colour, w the power (0 to 1, 255 w + 1).
    pub specular: [Vec4; 8],
    /// x: which of the game's shaders, [`TerrainModel`].
    pub model: Vec4,
}

/// Which of the game's terrain pixel shaders a [`DaoTerrain`] is, `DaoTerrainParams::model`'s x.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainModel {
    /// Terrain1.psh with Terrain2.vsh (detail 2 and 3).
    Terrain1 = 0,
    /// Terrain3.psh with Terrain3.vsh (LowLod, and HighLod at detail 1).
    Terrain3 = 1,
    /// SM2_Terrain3.psh with SM2_Terrain3.vsh (every semantic at detail 0).
    Sm2Terrain3 = 2,
}

impl TerrainModel {
    /// The model drawing with a pixel shader of the game's, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        match pixel_shader {
            "terrain1.psh" => Some(Self::Terrain1),
            "terrain3.psh" => Some(Self::Terrain3),
            "sm2_terrain3.psh" => Some(Self::Sm2Terrain3),
            _ => None,
        }
    }
}

/// Terrain.mat's "HighLod" semantic, Terrain1.vsh and Terrain1.psh: a terrain tile's ground,
/// painted from the level's palette by its masks. Every texture is bound as stored (not sRGB).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoTerrain {
    #[uniform(0)]
    pub params: DaoTerrainParams,
    #[texture(1)]
    #[sampler(2)]
    pub palette: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub lightmap: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub mask_v: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    pub mask_a: Handle<Image>,
    #[texture(9)]
    #[sampler(10)]
    pub mask_a2: Handle<Image>,
    #[texture(11)]
    #[sampler(12)]
    pub normal_palette: Handle<Image>,
    /// The nearest probe's reflection cube (smpCubemap0).
    #[texture(13, dimension = "cube")]
    #[sampler(14)]
    pub reflection: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoTerrain);

impl Material for DaoTerrain {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_terrain.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoVista`], laid out as `shaders/dao_vista.wesl`'s `DaoVista`.
#[derive(ShaderType, Clone, Debug, Default)]
pub struct DaoVistaParams {
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    pub fog_colour: Vec4,
    pub fog: Vec4,
    /// x mml_fOpacityMultiplier.
    pub opacity: Vec4,
}

/// Vista.mat's "Default" semantic, Vista3.vsh and Vista3.psh: the distant scenery, a picture of far country. Every
/// texture is bound as stored (not sRGB).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoVista {
    #[uniform(0)]
    pub params: DaoVistaParams,
    /// smpLowLodDiffuse, s6.
    #[texture(1)]
    #[sampler(2)]
    pub diffuse: Handle<Image>,
    /// smpLightmap, s1.
    #[texture(3)]
    #[sampler(4)]
    pub lightmap: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoVista);

impl Material for DaoVista {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vista.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoSky`], laid out as `shaders/dao_sky.wesl`'s `DaoSky`: the sky's
/// constants as the engine reckons them from the area's sky (`sky_params`).
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoSkyParams {
    /// mml_vSkyParams[0..4].
    pub params: [Vec4; 5],
    pub disc_right: Vec4,
    pub disc_up: Vec4,
    pub disc_toward: Vec4,
    pub sun_direction: Vec4,
    pub fog_colour: Vec4,
    /// x one less the fog's cap, z its zenith (the .arl's AtmoFogZenith, in radians), w the dome's scale.
    pub fog: Vec4,
}

/// How large the sky dome is drawn about the eye: far beyond any level, behind all under Bevy's
/// infinite reverse-Z projection.
pub const SKY_SCALE: f32 = 2000.0;

/// The sky's constants from a level's atmosphere (its .arl's AtmoData, as dao/core/Sky.h names
/// the values), as lib-agent-2 read the engine's fill (0x0055BFA0): the air's and the haze's
/// scattering (Rayleigh, Mie by the turbidity), the Henyey-Greenstein lobe, the sun's colour by
/// its intensity, the moon's disc along the way to the sun, the fog's colour, cap and zenith.
/// `sun` is the way the sun's light travels, in the game's axes. The zenith is given as the .arl
/// has it (39.8 in the Fade): taken as radians it fogged the Fade's dome far too little against
/// the game's (seen side by side through Eluvian, 2026-10-18), whose sky there is the fog's dull
/// olive nearly to the top. Corrected 2026-10-20: the engine hands the shader radians (0.6946 in
/// elgara-agent's captures of the Fade's sky and clouds draws; dev/SKY.md; the shader's own
/// threshold, 0.0015708, is in radians), and the olive was the missing clouds.
pub fn sky_params(value: &dyn Fn(&str) -> Option<Vec<f32>>, sun: Vec3) -> DaoSkyParams {
    let one = |name: &str, default: f32| value(name).and_then(|v| v.first().copied()).unwrap_or(default);
    let three = |name: &str, default: Vec3| {
        value(name)
            .filter(|v| v.len() >= 3)
            .map_or(default, |v| Vec3::new(v[0], v[1], v[2]))
    };
    let sun_colour = three("AtmoSunColor", Vec3::ONE) * one("AtmoSunIntensity", 1.0);
    let turbidity = one("AtmoTurbidity", 1.0);
    // The file lacks AtmoHG in the Fade: elgara-agent's captures of its sky and clouds draws read
    // c0 = (1.25, -1, ...), a g of -0.5, which is the default taken where it is missing.
    let g = one("AtmoHG", -0.5);
    let rayleigh = Vec3::new(6.95e-6, 1.18e-5, 2.44e-5) * one("AtmoRayleighMultiplier", 1.0);
    let inverse_wavelength = Vec3::new(1_538_461.5, 1_754_386.0, 2_105_263.2);
    let c = (6.544 * turbidity - 6.51) * 1e-17;
    let pi = std::f32::consts::PI;
    let mie = inverse_wavelength
        * inverse_wavelength
        * (one("AtmoMieMultiplier", 1.0) * 0.67 * 0.434 * c * 4.0 * pi * pi * pi);
    let params = [
        Vec4::new(
            1.0 + g * g,
            2.0 * g,
            one("AtmoEarthReflectance", 1.0),
            one("AtmoDistanceMultiplier", 1.0),
        ),
        (rayleigh + mie).extend(sun_colour.x),
        (mie * ((1.0 - g * g) / (4.0 * pi))).extend(sun_colour.y),
        (rayleigh * (3.0 / (16.0 * pi))).extend(sun_colour.z),
        Vec4::new(one("MoonAlpha", 0.0), 0.0, 0.0, 0.0),
    ];
    // The disc: L the way to the sun, R = normalize(z x L), U = L x R, turned about L by the
    // moon's rotation, over its scale.
    let sun = sun.normalize_or(Vec3::NEG_Z);
    let toward = -sun;
    let right = Vec3::Z.cross(toward).normalize_or(Vec3::X);
    let up = toward.cross(right);
    let angle = one("MoonRotation", 0.0);
    let (s, co) = angle.sin_cos();
    let (right, up) = (right * co + up * s, up * co - right * s);
    let scale = one("MoonScale", 1.0).max(1e-3);
    let fog_colour = three("AtmoFogColor", Vec3::ZERO);
    DaoSkyParams {
        params,
        disc_right: right.extend(scale),
        disc_up: up.extend(scale),
        disc_toward: toward.extend(0.0),
        sun_direction: sun.extend(1.0),
        fog_colour: fog_colour.extend(1.0),
        fog: Vec4::new(
            1.0 - one("AtmoFogCap", 1.0),
            0.0,
            one("AtmoFogZenith", 0.0).to_radians(),
            SKY_SCALE,
        ),
    }
}

/// Sky.mat's "Sky" semantic, Sky.vsh and Sky.psh: a level's sky dome.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoSky {
    #[uniform(0)]
    pub params: DaoSkyParams,
    #[texture(1)]
    #[sampler(2)]
    pub disc: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoSky);

impl Material for DaoSky {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_sky.wesl".into()
    }
    /// Sky.sta: no culling (the dome is seen from inside), depth tested and not written.
    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoClouds`], laid out as `shaders/dao_clouds.wesl`'s `DaoClouds`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoCloudsParams {
    /// The area's sky as the sky dome has it (the scattering, the sun's way, the fog).
    pub sky: DaoSkyParams,
    /// mml_vCloudParams[0..2]: (density, sharpness, depth, range 1) and (colour, range 2).
    pub cloud: [Vec4; 2],
    /// x mml_fOpacityMultiplier.
    pub opacity: Vec4,
}

/// The clouds' constants from a level's clouds (its .arl's CloudData, as dao/core/Sky.h names the
/// values), as the engine hands them to the shader (DAOLib dev/SKY.md: cloud[0] = (density,
/// sharpness, depth, range multiplier 1), cloud[1] = (colour, range multiplier 2); checked
/// against a capture of the Fade's draw, 2026-10-19). A field the file lacks is 0.
pub fn clouds_params(value: &dyn Fn(&str) -> Option<Vec<f32>>, sky: DaoSkyParams) -> DaoCloudsParams {
    let one = |name: &str| value(name).and_then(|v| v.first().copied()).unwrap_or(0.0);
    let colour = value("CloudColor")
        .filter(|v| v.len() >= 3)
        .map_or(Vec3::ZERO, |v| Vec3::new(v[0], v[1], v[2]));
    DaoCloudsParams {
        sky,
        cloud: [
            Vec4::new(
                one("CloudDensity"),
                one("CloudSharpness"),
                one("CloudDepth"),
                one("CloudRangeMultiplier1"),
            ),
            colour.extend(one("CloudRangeMultiplier2")),
        ],
        opacity: Vec4::new(1.0, 0.0, 0.0, 0.0),
    }
}

/// Clouds.mat's "Clouds" semantic, Clouds.vsh and Clouds.psh: the clouds of a level's sky dome,
/// blended over the sky. Drawn under its pass's render state (Clouds.sta, `render/state.rs`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoClouds {
    #[uniform(0)]
    pub params: DaoCloudsParams,
    /// smpSkyTextureA, s0.
    #[texture(1)]
    #[sampler(2)]
    pub texture_a: Handle<Image>,
    /// smpSkyTextureB, s1.
    #[texture(3)]
    #[sampler(4)]
    pub texture_b: Handle<Image>,
    /// smpPerlinNoise, s2.
    #[texture(5)]
    #[sampler(6)]
    pub perlin: Handle<Image>,
    /// Its draw group's bias ([`order_bias`]).
    pub order: f32,
    /// Its pass's render state, mapped (`render::state::draw`).
    pub state: crate::render::state::Draw,
}

draw_state!(DaoClouds);

impl Material for DaoClouds {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_clouds.wesl".into()
    }

    /// Clouds.sta: SRCALPHA, INVSRCALPHA.
    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    /// The dome's draws are the `SkyDome` group's, before every other blended one ([`order_bias`]).
    fn depth_bias(&self) -> f32 {
        self.order
    }

    /// Clouds.sta, as the state file says it (`render/state.rs`): SRCALPHA over INVSRCALPHA, no culling, depth tested
    /// and not written. Its blend has no separate alpha (SEPARATEALPHABLENDENABLE 0 and the colour write mask 15 in
    /// elgara-agent's capture of the draw in Redcliffe), so the frame's alpha, which the bloom's mask reads where da_dof
    /// ran, is blended by the colour's factors: 1 - a + a^2 over the sky (DAOLib dev/FRAME_EFFECTS.md), where Bevy's
    /// blend keeps 1.
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoWater`], laid out as `shaders/dao_water.wesl`'s `DaoWater`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoWaterParams {
    /// mml_vSkyParams[0..3].
    pub sky: [Vec4; 4],
    /// g_vLightParams[2]: the way the sun's light travels, in the game's axes.
    pub sun_direction: Vec4,
    /// g_vLightParams[3].
    pub sun_color: Vec4,
    /// mat_vVSHWaterParams.
    pub vsh: [Vec4; 3],
    /// mat_vPSHWaterParams.
    pub psh: [Vec4; 2],
    /// mml_vFogParams[0].
    pub fog_colour: Vec4,
    /// mml_vWaterFogParams: x the density, y the least kept (a stand-in, see level.rs).
    pub water_fog: Vec4,
    /// The vertex colour the water's meshes lack: Direct3D's (0, 0, 0, 1).
    pub vertex_colour: Vec4,
    /// x 1 for Water0 (a sun highlight), 0 for Water0NoSpec.
    pub variant: Vec4,
}

/// Water.mat's "Default" and "NoSpec" semantics: Water0.vsh with Water0.psh or Water0NoSpec.psh
/// (`shaders/dao_water.wesl`), blended over what is behind. Drawn under Water.sta: not culled, depth written, a slope bias.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoWater {
    #[uniform(0)]
    pub params: DaoWaterParams,
    #[texture(1)]
    #[sampler(2)]
    pub normal_map: Handle<Image>,
    /// The nearest probe's reflection cube (smpCubemap0).
    #[texture(3, dimension = "cube")]
    #[sampler(4)]
    pub reflection: Handle<Image>,
    /// Its draw group's bias ([`order_bias`]).
    pub order: f32,
    /// Its pass's render state (`render::state::draw`).
    pub state: crate::render::state::Draw,
}

draw_state!(DaoWater);

impl Material for DaoWater {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_water.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }

    /// `WaterPlanes`, before the transparent geometry and the emitters ([`order_bias`]).
    fn depth_bias(&self) -> f32 {
        self.order
    }
}

/// The uniform block of [`DaoFlowingWater`], laid out as `shaders/dao_flowing_water.wesl`'s.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoFlowingWaterParams {
    /// g_vLightParams[2]: the way the sun's light travels, in the game's axes.
    pub sun_direction: Vec4,
    /// g_vLightParams[3].
    pub sun_color: Vec4,
    /// mat_vVSHWaterParams.
    pub vsh: [Vec4; 3],
    /// mat_vPSHWaterParams.
    pub psh: [Vec4; 2],
    /// mml_vVSHWaterDiffuseParams.
    pub diffuse: [Vec4; 2],
    /// mml_vVSHWaterAlphaMaskParams.
    pub mask: Vec4,
    /// mml_vFogParams[0].
    pub fog_colour: Vec4,
    /// mml_vWaterFogParams: x the density, y the least kept.
    pub water_fog: Vec4,
    /// The vertex colour a mesh lacks: Direct3D's (0, 0, 0, 1).
    pub vertex_colour: Vec4,
}

/// Water.mat's "FlowingWater" semantic: WaterFlowing0.vsh with WaterFlowing0.psh
/// (`shaders/dao_flowing_water.wesl`), blended over what is behind. Its distortion pass is not here.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoFlowingWater {
    #[uniform(0)]
    pub params: DaoFlowingWaterParams,
    #[texture(1)]
    #[sampler(2)]
    pub normal_map: Handle<Image>,
    /// The nearest probe's reflection cube (smpCubemap0).
    #[texture(3, dimension = "cube")]
    #[sampler(4)]
    pub reflection: Handle<Image>,
    /// smpDecal: the foam (mml_tDecal).
    #[texture(5)]
    #[sampler(6)]
    pub decal: Handle<Image>,
    /// smpWaterMask (mml_tWaterMask).
    #[texture(7)]
    #[sampler(8)]
    pub water_mask: Handle<Image>,
    /// Its draw group's bias ([`order_bias`]).
    pub order: f32,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoFlowingWater);

impl Material for DaoFlowingWater {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_flowing_water.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }

    /// `WaterPlanes` or, with the distortion class, `DistortionDiffuse_Water`: either way before the transparent geometry
    /// and the emitters ([`order_bias`]).
    fn depth_bias(&self) -> f32 {
        self.order
    }
}

/// The uniform block of [`DaoLava`], laid out as `shaders/dao_lava.wesl`'s.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoLavaParams {
    /// mml_vLavaTint.
    pub tint: Vec4,
    /// x mml_fLavaBrightness, y mml_fLavaContrast.
    pub lava: Vec4,
    /// mml_vUVScrollSpeed.
    pub scroll: Vec4,
    /// mml_vMaskUVScrollSpeed.
    pub mask_scroll: Vec4,
    /// The vertex colour a mesh lacks: Direct3D's (0, 0, 0, 1).
    pub vertex_colour: Vec4,
}

/// Lava.mat's "Opaque" semantic: Lava0.vsh with Lava0.psh (`shaders/dao_lava.wesl`), opaque and unlit.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoLava {
    #[uniform(0)]
    pub params: DaoLavaParams,
    /// smpDecal (mml_tDiffuse).
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    /// smpLavaNoise (mml_tNoise).
    #[texture(3)]
    #[sampler(4)]
    pub noise: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoLava);

impl Material for DaoLava {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_lava.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoCharacter`], laid out as `shaders/dao_character.wesl`'s.
#[derive(ShaderType, Clone, Debug)]
pub struct DaoCharacterParams {
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    pub tint: Vec4,
    pub falloff: Vec4,
    /// x mml_fOpacityMultiplier, y mml_fSpecularReflectionMult, z the point lights given,
    /// w g_vCameraPosition.w.
    pub misc: Vec4,
    pub light_position_reach: [Vec4; 4],
    pub light_color: [Vec4; 4],
    /// x: 0 Ch1ArmTnt, 1 Ch1NoTnt, 2 a colour baked and lit as Ch1NoTnt; 3 HairAlpha's hair cards (Hair0.psh); 4
    /// Face.mat's skin, its colour baked and lit by Face0.psh; 5 Ch1 (LerpedTint), its four mask channels lerping to
    /// their tints; 6 Eye.mat's eyeball (Eye0.psh); 7 Eye.mat's lashes (Eyelash0.psh); 8 HairAlpha.mat's lower hair
    /// (Hair2.psh). y 1 where cut out below half the texture's alpha; for hair cards (3), 0 for the solid cores
    /// (HairAlpha.mat's passes 1 and 2) and 1 for the blended edges (passes 3 and 4).
    pub variant: Vec4,
    pub irradiance: [Vec4; 12],
    /// mml_vTintMaskColours: the opacities, then a diffuse and a specular colour per mask channel.
    pub tint_mask: [Vec4; 10],
    pub fog_colour: Vec4,
    pub fog: Vec4,
    /// mml_vHairParameters (variant 3): x the white highlight's strength, y and z the two
    /// highlights' exponents (the first's times 8), w the noise texture's scale.
    pub hair: Vec4,
    /// The dynamic light, as [`DaoStaticParams::dynamic_light`].
    pub dynamic_light: [Vec4; 2],
    /// Face0.psh (variant 4): xyz the head bone's place in Bevy's space, w 1 where it is known
    /// (v_HeadBonePositionAndIndex), set each frame by `FaceHead`'s system.
    pub head: Vec4,
    /// g_vScatterData.
    pub scatter: Vec4,
    /// x g_fRimPower, y g_fBaseMultiplier.
    pub face: Vec4,
    /// mml_fEmotionsMapWeight, the eight weights a face animation writes (face.rs): against the two emotion masks
    /// (variant 4), how much of the emotions' normal map, the face's creases, is added to its own.
    pub emotions: [Vec4; 2],
    /// g_vSpecularExponents (variant 4): the face's roughness by region, the emotion masks' eight channels, then the
    /// tint mask's red (the lips) and the rest.
    pub specular_exponents: [Vec4; 3],
    /// mml_vRMPSettings, the remote material of an effect on the figure (vfx.rs): (tint x the effect's tint, the
    /// effect's tint.w), then (alpha, fresnel falloff, inverted fresnel, 1). Alpha 0 is none.
    pub rmp: [Vec4; 2],
    /// mml_vEyeSpecularParameters (variant 6): the cornea's power and mask, the sclera's power and mask.
    pub eye: Vec4,
    /// g_vFacialHairWeights (variant 4): against the brow and stubble texture, the brows' weights (where the second
    /// emotion mask covers) and the stubble's (elsewhere); how much of the brow and stubble normal map is added.
    pub facial_hair: [Vec4; 2],
    /// mml_fAgeBlendWeight[3] to [5] (variant 4): the age normal map's weight, [3] and [4] against the two emotion
    /// masks and [5].w everywhere.
    pub age_normal: [Vec4; 3],
    /// x 1 for the Ch2 family (Char2.vsh with a Ch2 pixel shader, Character.mat's L2 and L3 semantics) and for Face2.psh
    /// (Face.mat's LOD2 and LOD3, variant 4): lit by the vertex's normal, no normal map. y 1 where a cloth (variant 9)
    /// has a heraldry map (bound in the noise slot). z 1 for Weapon1.psh, whose gore is read at the UV times two without the
    /// model-space mirroring of the Ch1, Ch2 and Cloth families.
    pub family: Vec4,
    /// The pass state's alpha test (`state::AlphaTest::uniform`): x the function's code, y the reference over 255, z 1
    /// where tested.
    pub alpha_test: Vec4,
}

impl Default for DaoCharacterParams {
    /// Character.mat's defaults: no tint (the tint array's opacities 0, its colours 1), opaque, a
    /// reflection multiplier of 1.
    fn default() -> Self {
        let mut tint_mask = [Vec4::ONE; 10];
        tint_mask[0] = Vec4::ZERO;
        tint_mask[1] = Vec4::ZERO;
        Self {
            ambient: Vec4::ZERO,
            sun_direction: Vec4::ZERO,
            sun_color: Vec4::ZERO,
            tint: Vec4::ZERO,
            falloff: Vec4::new(0.0, 0.0, 1.5, 1.5),
            misc: Vec4::new(1.0, 1.0, 0.0, 0.0),
            light_position_reach: [Vec4::ZERO; 4],
            light_color: [Vec4::ZERO; 4],
            variant: Vec4::ZERO,
            irradiance: [Vec4::ZERO; 12],
            tint_mask,
            fog_colour: Vec4::ZERO,
            fog: Vec4::ZERO,
            hair: Vec4::new(1.0, 1.0, 1.0, 1.0),
            dynamic_light: [Vec4::ZERO; 2],
            head: Vec4::ZERO,
            // Face.mat's values as the unmodified game's draw gave them (elgara-agent's capture,
            // 2026-10-19).
            scatter: Vec4::new(1.0, 0.2, 0.2, 0.2),
            // g_fRimPower and g_fBaseMultiplier, which the pass of Face0 and Face2 gives (Face.mat: 2.00 and its own).
            face: Vec4::ZERO,
            emotions: [Vec4::ZERO; 2],
            // Face.mat's default (face.mat.xml, CommonFace).
            specular_exponents: [
                Vec4::new(0.17, 0.17, 0.15, 0.15),
                Vec4::new(0.10, 0.10, 0.20, 0.10),
                Vec4::new(0.10, 0.15, 0.0, 0.0),
            ],
            // The provider's values with no remote material (0x004F8F50).
            rmp: provide_remote_material_params(None, None),
            // Eye.mat's default.
            eye: Vec4::new(30.0, 0.75, 75.0, 0.75),
            // Face.mat's defaults: none.
            facial_hair: [Vec4::ZERO; 2],
            age_normal: [Vec4::ZERO; 3],
            family: Vec4::ZERO,
            alpha_test: Vec4::ZERO,
        }
    }
}

/// The tint and the owner's colour with no remote material, or no owner (0x004F8FC7, 0x004F8FFA): white.
pub const REMOTE_NO_COLOUR: Vec4 = Vec4::ONE;
/// The alpha with no remote material (0x004F9017): none.
pub const REMOTE_NO_ALPHA: f32 = 0.0;
/// The fresnel falloff with no remote material (0x004F901F).
pub const REMOTE_NO_FALLOFF: f32 = 1.0;
/// The inverted fresnel's value when set (0x004F905F); clear is 0 (0x004F9063).
pub const REMOTE_INVERTED: f32 = 1.0;
/// The second vector's w, always (0x004F91EC).
pub const REMOTE_SECOND_W: f32 = 1.0;

/// `Graphics::ProvideRemoteMaterialParams` 0x004F8F50: mml_vRMPSettings for the drawn figure's remote material (the
/// drawn node's +0x154, +0x2F8). The first vector is the material's tint times its owner's colour (the owner's +0x2D4;
/// white without an owner, 0x004F9030), but its w is the owner colour's w, not the tint's (0x004F914D). The second is
/// (alpha +0x34, fresnel falloff +0x2C, inverted fresnel +0x30 as 1 or 0, 1). With no remote material it is
/// (1, 1, 1, 1), (0, 1, 0, 1): the owner is reached only through the remote material's +0x38, behind the null test at
/// 0x004F9029, so an owner colour given with no remote material is ignored.
pub fn provide_remote_material_params(
    remote: Option<&daolib_sys::RemoteMaterial>,
    owner_colour: Option<Vec4>,
) -> [Vec4; 2] {
    let (tint, owner, alpha, falloff, inverted) = match remote {
        Some(r) => (
            Vec4::from_array(r.tint),
            owner_colour.unwrap_or(REMOTE_NO_COLOUR),
            r.alpha,
            r.falloff,
            if r.invert { REMOTE_INVERTED } else { 0.0 },
        ),
        None => (
            REMOTE_NO_COLOUR,
            REMOTE_NO_COLOUR,
            REMOTE_NO_ALPHA,
            REMOTE_NO_FALLOFF,
            0.0,
        ),
    };
    [
        (tint.truncate() * owner.truncate()).extend(owner.w),
        Vec4::new(alpha, falloff, inverted, REMOTE_SECOND_W),
    ]
}

impl DaoCharacterParams {
    /// Gives the figure its lights, the first four.
    pub fn set_lights(&mut self, lights: &[PointLight]) {
        let given = lights.len().min(4);
        for (i, light) in lights.iter().take(given).enumerate() {
            self.light_position_reach[i] = light.position.extend(light.reach);
            self.light_color[i] = light.colour.extend(1.0);
        }
        self.misc.z = given as f32;
    }
}

/// Character.mat's ArmourSkinTint and NoTint semantics: Char1.vsh with Ch1ArmTnt.psh or
/// Ch1NoTnt.psh (`shaders/dao_character.wesl`), on a skinned mesh, in the game's gamma space.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoCharacter {
    #[uniform(0)]
    pub params: DaoCharacterParams,
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub tint_mask: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub normal_map: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    /// (An eye's cornea normal map, Eye0.psh's smpCorneaNormalMap, s6: an eye has no specular mask.)
    pub specular_mask: Handle<Image>,
    /// A hair card's noise texture (mml_tTintNoise); unused by the other variants.
    #[texture(9)]
    #[sampler(10)]
    pub noise: Handle<Image>,
    /// The figure's room probe's reflection cube (smpCubemap0).
    #[texture(11, dimension = "cube")]
    #[sampler(12)]
    pub reflection: Handle<Image>,
    /// The emissive mask (smpEmissiveMask, s4) the `em` variants and Weapon1 add to the lit colour as light
    /// (`variant.w` 1); black where a material has none.
    #[texture(13)]
    #[sampler(14)]
    pub emissive: Handle<Image>,
    /// Face0.psh's smpEmotionsMask0 and smpEmotionsMask1 (s11, s14) and smpEmotionsNormalMap (s12): a face's
    /// regions for the emotion weights and its creases (variant 4); black, black and flat for the rest.
    #[texture(15)]
    #[sampler(16)]
    pub emotions_mask0: Handle<Image>,
    #[texture(17)]
    #[sampler(18)]
    pub emotions_mask1: Handle<Image>,
    #[texture(19)]
    #[sampler(20)]
    pub emotions_normal: Handle<Image>,
    /// Face0.psh's smpAgeNormalMap (s9), smpBrowStubble (s3) and smpBrowStubbleNormalMap (s4): the age's normal map,
    /// the brows' and stubble's cover and their normal map (variant 4); flat, black and flat for the rest.
    #[texture(21)]
    #[sampler(22)]
    pub age_normal: Handle<Image>,
    #[texture(23)]
    #[sampler(24)]
    pub brow_stubble: Handle<Image>,
    #[texture(25)]
    #[sampler(26)]
    pub brow_stubble_normal: Handle<Image>,
    /// smpGore (s8), the 3D map of the blood the creature's gore level reads (`creature/gore.rs`): gore_default.dds as stored.
    #[texture(27, dimension = "3d")]
    #[sampler(28)]
    pub gore: Handle<Image>,
    /// smpRemoteMaterialDecal (s11): the texture an effect's remote material lays on the figure (`mml_tRMPDecal`, laid by
    /// `vfx/remote.rs`): the model's decal as stored, which the lerp's colour is the tint times and its weight the alpha of.
    /// White where none is laid.
    #[texture(29)]
    #[sampler(30)]
    pub remote_decal: Handle<Image>,
    /// Its pass's render state (`render::state::draw`): the blend, the faces culled, the depth settings, the alpha test
    /// ([`DaoCharacterParams::alpha_test`]).
    pub state: Draw,
    /// Its draw group's bias ([`order_bias`]), plus a hair card's pass (`Loader::hair_passes`): the transparent phase's
    /// sort key.
    pub order: f32,
    /// Drawn in the transparent phase though the state does not blend, behind the opaque ones: HairAlphaPass2.sta draws
    /// where the depth equals what the first pass wrote, so it must follow that pass.
    pub after_opaque: bool,
}

draw_state!(DaoCharacter);

/// A face's own maps, as [`DaoCharacter`] binds them: the emotions' two masks and normal map, the age's normal map,
/// the brows' and stubble's cover and normal map.
pub struct FaceMaps {
    pub mask0: Handle<Image>,
    pub mask1: Handle<Image>,
    pub normal: Handle<Image>,
    pub age_normal: Handle<Image>,
    pub brow_stubble: Handle<Image>,
    pub brow_stubble_normal: Handle<Image>,
}

impl FaceMaps {
    /// Face.mat's defaults, for a surface with none of its own: no region, no crease, no age, no facial hair.
    pub fn none(defaults: &DefaultTextures) -> Self {
        Self {
            mask0: defaults.black.clone(),
            mask1: defaults.black.clone(),
            normal: defaults.flat_normal.clone(),
            age_normal: defaults.flat_normal.clone(),
            brow_stubble: defaults.black.clone(),
            brow_stubble_normal: defaults.flat_normal.clone(),
        }
    }
}

impl Material for DaoCharacter {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_character.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.after_opaque {
            AlphaMode::Blend
        } else {
            self.state.alpha_mode()
        }
    }

    fn depth_bias(&self) -> f32 {
        self.order
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// [`DaoCharacterParams::variant`]'s x for HairAlpha.mat's hair cards (Hair0.psh).
pub const HAIR_VARIANT: u8 = 3;

/// [`DaoCharacterParams::variant`]'s x for Eye.mat's eyeball (Eye0.psh) and its lashes (Eyelash0.psh).
pub const EYE_VARIANT: u8 = 6;
pub const EYELASH_VARIANT: u8 = 7;

/// [`DaoCharacterParams::variant`]'s x for HairAlpha.mat's LOD2 and LOD3 semantics (Hair2.vsh with Hair2.psh,
/// Character.sta: opaque), a head's lower hair (model_lod.rs).
pub const HAIR2_VARIANT: u8 = 8;

/// [`DaoCharacterParams::variant`]'s x for Cloth.mat's Cloth1.psh with Cloth1.vsh (DAOElgaraShaders out-asm cloth1.vsh.fxo
/// and cloth1.psh.fxo, fxc /dumpbin, read 2026-10-24), on a level's banners, flags and tent cloth: Ch1 (variant 5)'s four
/// tints with the vertex's normal in place of the normal map (as Ch2), a heraldry map (smpHeraldry, s6) under the colour.
/// DAMshOpqe2S.sta and, for the Blend semantic, DAMshNorm2S.sta: both cull nothing.
pub const CLOTH_VARIANT: u8 = 9;

/// [`DaoCharacterParams::variant`]'s x for the `multnt` shaders (Ch1MulTnt.psh and its Ch2, Alph and Em twins; listing of
/// ch1multnt.psh from the install's shaders.erf, read against ch1notnt.psh and ch1.psh): Ch1ArmTnt's skin and tinted colours
/// multiplied on the texture, `decal x skin x (1 + (tinted - 1) x (w.r + w.g + w.b))`, and Ch1's four-channel tinted highlight.
pub const MULTNT_VARIANT: u8 = 10;

/// Which of the game's character shaders draws a pixel shader (in lower case): 0 Ch1ArmTnt, 1 Ch1NoTnt, 5 Ch1
/// (LerpedTint: helmets, weapons), 10 Ch1MulTnt. Each comes also as its Ch1Alph twin, which differs only in taking the
/// decal's alpha times the opacity as its alpha (Ch1AlphArmTnt.psh against Ch1ArmTnt.psh), and as its Em twin, which adds the
/// emissive mask as light (`character_emissive`); the four tints with `em`, `alph`, and both (`ch1alphemmultnt.psh`) are
/// the install's. Each Ch2 shader is its Ch1 one's (`character_ch2`).
pub fn character_variant(pixel_shader: &str) -> Option<u8> {
    match pixel_shader {
        // Weapon1 (Weapon.mat) is Ch1 with a heraldry texture under the albedo (lerped to it by its alpha, the
        // highlight by the same) and an emissive mask added to the lit colour (weapon1.psh.asm lines 188-196):
        // the emissive mask by `character_emissive`, the heraldry in the noise slot (`dao_character.wesl`).
        "weapon1.psh" => return Some(5),
        "cloth1.psh" => return Some(CLOTH_VARIANT),
        _ => {}
    }
    let name = pixel_shader.strip_suffix(".psh")?;
    let rest = name.strip_prefix("ch1").or_else(|| name.strip_prefix("ch2"))?;
    let rest = rest.strip_prefix("alph").unwrap_or(rest);
    let rest = rest.strip_prefix("em").unwrap_or(rest);
    match rest {
        "armtnt" => Some(0),
        "notnt" => Some(1),
        "" => Some(5),
        "multnt" => Some(MULTNT_VARIANT),
        _ => None,
    }
}

/// Whether a character pixel shader reads the emissive mask (smpEmissiveMask, s4) and adds it to the lit colour as light:
/// the `em` variants of Ch1, Ch2 and Weapon1 (DAOElgaraShaders' survey of Character.mat: `D * albedo + emissive`, then the
/// highlights).
pub fn character_emissive(pixel_shader: &str) -> bool {
    ["ch1em", "ch2em", "ch1alphem", "ch2alphem"]
        .iter()
        .any(|prefix| pixel_shader.starts_with(prefix))
        || pixel_shader == "weapon1.psh"
}

/// Whether a character pixel shader writes the decal's alpha times the opacity (a Ch1Alph or Ch2Alph one), where the
/// others write the opacity alone; whether it is blended is its state's.
pub fn writes_decal_alpha(pixel_shader: &str) -> bool {
    pixel_shader.starts_with("ch1alph") || pixel_shader.starts_with("ch2alph")
}

/// Whether a character pixel shader is of the Ch2 family, which Char2.vsh feeds (Character.mat's L2 and L3 semantics, a
/// part's lower models: model_lod.rs). Each is its Ch1 twin with the normal map's lines taken out and the vertex's
/// normal, normalised, in their place (DAOElgaraShaders build/scratch/materials/listings: ch2armtnt.psh.asm against
/// ch1armtnt.psh.asm, and every other pair of the sixteen, differ in nothing else once the registers are set aside;
/// read 2026-10-23).
pub fn character_ch2(pixel_shader: &str) -> bool {
    pixel_shader.starts_with("ch2")
}

/// Reads a material object's "x y z w" vector parameter.
pub fn vector(value: &str) -> Option<Vec4> {
    let v: Vec<f32> = value.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    (v.len() == 4).then(|| Vec4::new(v[0], v[1], v[2], v[3]))
}

/// A particle vertex's TEXCOORD0.zw: the particle's frame (a share of its contact sheet's frames)
/// and the alternate decal's weight (vfx.rs, `shaders/dao_vfx.wesl`).
pub const ATTRIBUTE_VFX_FRAME: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Vfx_Frame",
    988_540_931,
    bevy::render::render_resource::VertexFormat::Float32x2,
);

/// The uniform block of [`DaoVfx`], laid out as `shaders/dao_vfx.wesl`'s `DaoVfx`.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoVfxParams {
    /// mml_vUserColorMultiplier.
    pub user_colour: Vec4,
    /// mml_vContactSheetParams (columns, rows, columns times rows), w 1 for a contact sheet.
    pub contact_sheet: Vec4,
    /// mml_vFogParams[0]: rgb, and w the intensity squared (0 where the level has no fog).
    pub fog_colour: Vec4,
    /// x one less the fog's cap (mml_vFogParams[1].x); y the family: 0 vfx0.psh, 1 vfx0_addv.psh, 2 SM2_VFX0.psh (no fog);
    /// z 1 for a volume texture's (vfx0_volumetexture.psh, vfx0_vt_addv.psh); w 1 where alpha is
    /// tested above 0 (the VolTex families' states).
    pub misc: Vec4,
}

impl Default for DaoVfxParams {
    /// VFX.mat's defaults: a multiplier of 1, no contact sheet, no fog.
    fn default() -> Self {
        Self {
            user_colour: Vec4::ONE,
            contact_sheet: Vec4::new(1.0, 1.0, 1.0, 0.0),
            fog_colour: Vec4::ZERO,
            misc: Vec4::ZERO,
        }
    }
}

/// The draw state of a pass by its state file's name ("Clouds.sta"): the file over DefaultState.sta mapped (`state::draw`),
/// or Direct3D's defaults where the install has no such file.
pub fn pass_draw(definitions: &daolib_sys::Materials, file: &str) -> Draw {
    definitions.state(file).map_or_else(
        || {
            crate::render::state::draw(&daolib_sys::RenderState {
                device: [None; daolib_sys::STATE_COUNT],
                samplers: [[None; daolib_sys::SAMPLER_STATE_COUNT]; daolib_sys::SAMPLER_STAGES],
            })
        },
        |state| crate::render::state::draw(&state),
    )
}

/// VFX.mat's sprite families (`shaders/dao_vfx.wesl` says which shaders): a particle emitter's
/// quads, built each frame in the level's space, drawn under their pass's render state (the families' states: no
/// culling, depth tested and not written, SRCALPHA over INVSRCALPHA or ONE), sorted with the transparent geometry. One
/// the game's effects are their own light.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoVfx {
    #[uniform(0)]
    pub params: DaoVfxParams,
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    /// The VolTex families' decal (smpDecalVolume), sampled at (u, v, the particle's frame); a
    /// stand-in for the others, as `decal` is for these.
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    pub volume: Handle<Image>,
    /// Its pass's render state (`pass_draw`).
    pub state: Draw,
}

draw_state!(DaoVfx);

impl Material for DaoVfx {
    fn vertex_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vfx.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vfx.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    /// No prepass nor shadow: a particle writes no depth and casts no shadow (the families'
    /// states), and its vertex is its own (the prepass's shader would want Bevy's).
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The particle's vertex (place, uv, frame, colour), and the pass's state (the shader's colour is not
    /// premultiplied).
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            ATTRIBUTE_VFX_FRAME.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// The uniform block of [`DaoVfxMesh`], laid out as `shaders/dao_vfx_mesh.wesl`'s `DaoVfxMesh`.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoVfxMeshParams {
    /// mml_vUserColorMultiplier.
    pub user_colour: Vec4,
    /// aur_vExternalColor: the object's colour, 1 for an effect's mesh (not driven yet).
    pub external_colour: Vec4,
    /// mml_vFogParams[0]: rgb, and w the intensity squared (0 where the level has no fog).
    pub fog_colour: Vec4,
    /// x one less the fog's cap (mml_vFogParams[1].x); y mml_fOpacityMultiplier; z mml_fStartAlphaFresnel;
    /// w mml_fEndAlphaFresnel.
    pub misc: Vec4,
    /// x mml_fInvertAlphaFresnel; y the family: 0 VFXChunky0.psh, 1 Reticle.psh (the texture alone), 2
    /// ReticleTint.psh (the texture times the multiplier); z 1 where alpha is tested above 0 (Reticle.sta).
    pub family: Vec4,
}

/// An effect model's mesh node (`mshh`) drawn by its material's family: VFX.mat's Chunky semantics (VFXChunky0.vsh
/// and VFXChunky0.psh) or GeneralGui.mat's (Reticle.vsh with Reticle.psh or ReticleTint.psh, the selection rings).
/// `shaders/dao_vfx_mesh.wesl` names the listings. Drawn under its pass's render state (Chunky.sta, ChunkyBlend.sta,
/// ChunkyAddv.sta; GeneralGui.mat's Reticle.sta with no depth test and CULL_CW, as the game's capture of the selection
/// rings' draws shows it: ZENABLE 0, ALPHATESTENABLE 1, ALPHAREF 0).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoVfxMesh {
    #[uniform(0)]
    pub params: DaoVfxMeshParams,
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    /// Its pass's render state (`pass_draw`).
    pub state: Draw,
}

draw_state!(DaoVfxMesh);

impl DaoVfxMesh {
    /// A selection ring (Reticle.psh, ReticleTint.psh: GeneralGui.mat, the `3dGUI` group): drawn in the opaque pass between
    /// the world and the figures (draw_order.rs), under its own blend and no depth test.
    pub fn is_ring(&self) -> bool {
        self.params.family.y > 0.5
    }
}

impl Material for DaoVfxMesh {
    fn vertex_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vfx_mesh.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_vfx_mesh.wesl".into()
    }

    /// A ring is queued in the opaque phase (its blend is the pipeline's, from the state), where draw_order.rs puts the `3dGUI`
    /// group after the world and before the figures; the other meshes sort with the transparent geometry.
    fn alpha_mode(&self) -> AlphaMode {
        if self.is_ring() {
            AlphaMode::Opaque
        } else {
            self.state.alpha_mode()
        }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The mesh's place, normal and uv; the pass's state.
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        crate::render::state::apply(descriptor, &key.bind_group_data);
        Ok(())
    }
}

/// A material that takes one dynamic light (vfx.rs gives each mesh its best effect light).
pub trait TakesDynamicLight: Material + Clone {
    fn dynamic_light(&self) -> [Vec4; 2];
    fn set_dynamic_light(&mut self, light: [Vec4; 2]);
}

impl TakesDynamicLight for DaoStatic {
    fn dynamic_light(&self) -> [Vec4; 2] {
        self.params.dynamic_light
    }

    fn set_dynamic_light(&mut self, light: [Vec4; 2]) {
        self.params.dynamic_light = light;
    }
}

impl TakesDynamicLight for DaoCharacter {
    fn dynamic_light(&self) -> [Vec4; 2] {
        self.params.dynamic_light
    }

    fn set_dynamic_light(&mut self, light: [Vec4; 2]) {
        self.params.dynamic_light = light;
    }
}

/// The uniform block of [`DaoDistortion`], laid out as `shaders/dao_distortion.wesl`'s.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoDistortionParams {
    /// mml_fdistortion_magnitude, mml_fdistortion_invert, mml_fdistortion_fade_distance,
    /// mml_fdistortion_fade_multiplier.
    pub params: Vec4,
    /// mml_vContactSheetParams (columns, rows, frames), w 1 for DistortionVFX_CS.vsh.
    pub contact_sheet: Vec4,
}

/// DADistortionMask.mat's Particle, Particle_CS and Default semantics with DistortionGeom.psh: what a distortion draw
/// holds, drawn into the DistortionMask target by distortion_mask.rs (not a Bevy `Material`: its draws are the mask's
/// pass of their own, `DistortionDraw`).
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoDistortion {
    pub params: DaoDistortionParams,
    /// mml_tDistortion, a normal map (x in alpha, y in green), bound as stored.
    pub distortion: Handle<Image>,
    /// mml_tDistortionModifiers (Default_White where none).
    pub modifiers: Handle<Image>,
    /// A level mesh's DistortionGeom.vsh (position, uv, normal, tangent) in place of an emitter's particle vertex.
    pub geometry: bool,
}

/// The uniform block of [`DaoTree`], laid out as `shaders/dao_tree.wesl`'s `DaoTree`.
#[derive(ShaderType, Clone, Debug)]
pub struct DaoTreeParams {
    /// g_vColorMultiplier: the colour added to the sun's (the shaders' c14, c12 and c5), and in w the weight of the
    /// shadow's blend. The instance's EnvTreeColorTint, as 0x52DFA0 writes it (DAOLib dev/TREES.md, 4).
    pub color_multiplier: Vec4,
    /// g_vLightDir as the way the light travels, in Bevy's space; w > 0 for a sun.
    pub sun_direction: Vec4,
    /// g_vLightDiffuse.
    pub sun_color: Vec4,
    pub fog_colour: Vec4,
    pub fog: Vec4,
    /// x the part, as [`TreePart`]; y above 0 where the part is cut by the alpha test (its reference is each
    /// instance's, by its MeshTag: trees.rs's tree_levels); w g_fAlphaMultiplier, 1 but for a cut-away tree's
    /// parts while the roofs fade.
    pub variant: Vec4,
    /// The 360° billboard's width and height (the tree's units), its number of images and their cross-fade
    /// (token 75005, spt_billboards0.vsh's v2.x).
    pub billboard_size: Vec4,
    /// The billboards' lighting scalars (spt_billboards0.psh's v6.x and v6.y; tools/spt_bake)
    pub billboard_light: Vec4,
    /// g_vLeafAngleScalars (spt_leafcards.vsh c59): x the leaf rock, y the leaf rustle scalar (SLeaf token 21000, 21001).
    pub leaf_scalars: Vec4,
    /// Each image's corners in the billboard atlas (g_v360TexCoords): right top and left top,
    /// then left bottom and right bottom, (u, v) each; [`BILLBOARD_IMAGES`] at most.
    pub billboard: [Vec4; 2 * BILLBOARD_IMAGES],
}

/// The most images of a tree's 360° billboard the material holds (the game's have 1, 4 or 8).
pub const BILLBOARD_IMAGES: usize = 16;

/// Which of a tree's parts a [`DaoTree`] draws, and so which of the SpeedTree shaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreePart {
    /// SPT_Branch.mat: spt_branch.vsh/psh, the bark with its normal map.
    Branch = 0,
    /// SPT_Fronds.mat: spt_fronds.vsh/psh, the composite map lit per vertex, cut by its alpha.
    Frond = 1,
    /// SPT_LeafCards.mat: spt_leafcards.vsh/psh, cards turned to the eye.
    Leaf = 2,
    /// SPT_Billboards.mat: spt_billboards0.vsh/psh, the far picture, turned about Z to the eye.
    Billboard = 3,
    /// SPT_LeafMesh.mat: spt_leafmeshes.vsh/psh, the leaves that are meshes, rocked by the wind.
    LeafMesh = 4,
}

impl Default for DaoTreeParams {
    fn default() -> Self {
        Self {
            color_multiplier: Vec4::ONE,
            sun_direction: Vec4::ZERO,
            sun_color: Vec4::ZERO,
            fog_colour: Vec4::ZERO,
            fog: Vec4::ZERO,
            variant: Vec4::new(0.0, 0.0, 0.0, 1.0),
            billboard_size: Vec4::ZERO,
            billboard_light: Vec4::ZERO,
            leaf_scalars: Vec4::ZERO,
            billboard: [Vec4::ZERO; 2 * BILLBOARD_IMAGES],
        }
    }
}

/// The SpeedTree materials (SPT_Branch.mat, SPT_Fronds.mat, SPT_LeafCards.mat, the billboards'), their vertex
/// shaders' placing and pixel shaders' lighting ported (`shaders/dao_tree.wesl`). Textures are
/// bound as stored (not sRGB).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(DaoTreeKey)]
pub struct DaoTree {
    #[uniform(0)]
    pub params: DaoTreeParams,
    /// smpDiffuseMap: the bark, or the level's composite map for fronds and leaves.
    #[texture(1)]
    #[sampler(2)]
    pub diffuse: Handle<Image>,
    /// smpNormalMap: the bark's, or the billboards' atlas of normals.
    #[texture(3)]
    #[sampler(4)]
    pub normal_map: Handle<Image>,
    /// The area's wind: five winds' matrices and leaf angles over a minute (trees.rs's wind table).
    #[texture(5, dimension = "2d_array", sample_type = "float", filterable = false)]
    pub wind: Handle<Image>,
}

/// A tree vertex's wind (the exe's TEXCOORD0 of branches and fronds, TEXCOORD3 of leaf cards): the two wind matrices'
/// indices and weights.
pub const ATTRIBUTE_TREE_WIND: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_Wind",
    988_540_941,
    bevy::render::render_resource::VertexFormat::Float32x4,
);

/// A leaf card vertex's TEXCOORD2: the card's two angle offsets (radians), its leaf angle index, its dimming.
pub const ATTRIBUTE_TREE_LEAF: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_Leaf",
    988_540_942,
    bevy::render::render_resource::VertexFormat::Float32x4,
);

/// A leaf mesh vertex's frame (the leaf's binormal and normal at corner 0, with its tangent in the tangent attribute)
/// and the leaf's centre (spt_leafmeshes.vsh's v3/v2/v4 rows and v5, 0x0052C8E0).
pub const ATTRIBUTE_TREE_B: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_B",
    988_540_943,
    bevy::render::render_resource::VertexFormat::Float32x3,
);
pub const ATTRIBUTE_TREE_N: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_N",
    988_540_944,
    bevy::render::render_resource::VertexFormat::Float32x3,
);
pub const ATTRIBUTE_TREE_CENTRE: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new(
    "Tree_Centre",
    988_540_945,
    bevy::render::render_resource::VertexFormat::Float32x3,
);

impl Material for DaoTree {
    fn vertex_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_tree.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_tree.wesl".into()
    }

    /// Cut out, not blended: the SpeedTree states test the alpha. Blended while the roofs' fade dims a cut-away
    /// tree's parts (`variant.w` below 1, g_fAlphaMultiplier: trees.rs's tree_cut_fade), under the tree mode's state.
    fn alpha_mode(&self) -> AlphaMode {
        if self.params.variant.w < 1.0 {
            AlphaMode::Blend
        } else if self.params.variant.y > 0.0 {
            AlphaMode::Mask(self.params.variant.y)
        } else {
            AlphaMode::Opaque
        }
    }

    /// The vertex layout the shader reads, and no culling for fronds and leaves, which are seen
    /// from both sides. A branch is culled as the game's are.
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        let vertex_layout = if key.bind_group_data.leaf_mesh {
            descriptor.vertex.shader_defs.push("LEAF_MESH".into());
            layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
                Mesh::ATTRIBUTE_TANGENT.at_shader_location(4),
                ATTRIBUTE_TREE_WIND.at_shader_location(5),
                ATTRIBUTE_TREE_LEAF.at_shader_location(6),
                ATTRIBUTE_TREE_B.at_shader_location(7),
                ATTRIBUTE_TREE_N.at_shader_location(8),
                ATTRIBUTE_TREE_CENTRE.at_shader_location(9),
            ])?
        } else {
            layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
                Mesh::ATTRIBUTE_UV_1.at_shader_location(3),
                Mesh::ATTRIBUTE_TANGENT.at_shader_location(4),
                ATTRIBUTE_TREE_WIND.at_shader_location(5),
                ATTRIBUTE_TREE_LEAF.at_shader_location(6),
            ])?
        };
        descriptor.vertex.buffers = vec![vertex_layout];
        if key.bind_group_data.two_sided {
            descriptor.primitive.cull_mode = None;
        }
        // The faded draw (`DrawFadedInstances` 0x00534CF0) turns on the override `SpeedTreeModel::CreateMaterials`
        // (0x0052D870) gave each of the four materials: mode 2's blend over the pass and no depth write.
        if key.bind_group_data.faded {
            let mode = crate::render::state::FadeMode::Tree;
            if let Some(depth) = descriptor.depth_stencil.as_mut() {
                depth.depth_write_enabled = Some(mode.depth_write(depth.depth_write_enabled.unwrap_or(true)));
            }
            if let Some(fragment) = descriptor.fragment.as_mut() {
                for target in fragment.targets.iter_mut().flatten() {
                    target.blend = Some(mode.blend());
                }
            }
        }
        Ok(())
    }
}

/// What [`DaoTree`]'s pipeline is keyed by: whether its part is seen from both sides, and whether it is faded.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct DaoTreeKey {
    two_sided: bool,
    leaf_mesh: bool,
    faded: bool,
}

impl From<&DaoTree> for DaoTreeKey {
    fn from(material: &DaoTree) -> Self {
        Self {
            two_sided: material.params.variant.x != TreePart::Branch as u8 as f32,
            leaf_mesh: material.params.variant.x == TreePart::LeafMesh as u8 as f32,
            faded: material.params.variant.w < 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DaoTree, DaoTreeKey, TreePart};
    use bevy::prelude::*;

    fn tree(part: TreePart, alpha_multiplier: f32) -> DaoTree {
        let mut material = DaoTree {
            params: default(),
            diffuse: default(),
            normal_map: default(),
            wind: default(),
        };
        material.params.variant.x = part as u8 as f32;
        material.params.variant.w = alpha_multiplier;
        material
    }

    const FOUR: [TreePart; 4] = [TreePart::Branch, TreePart::Frond, TreePart::Leaf, TreePart::LeafMesh];

    /// CreateMaterials (0x0052D870) gives all four materials the same mode-2 override: in the faded draw each part,
    /// the branch too, is blended and its pipeline keyed as faded.
    #[test]
    fn create_materials_0x0052d870_all_four_materials_take_the_same_override() {
        for part in FOUR {
            let faded = tree(part, 0.5);
            assert!(DaoTreeKey::from(&faded).faded, "{part:?}");
            assert!(matches!(faded.alpha_mode(), AlphaMode::Blend), "{part:?}");
        }
    }

    /// Outside the faded draw the override is off: the branch is opaque and not keyed as faded, the fronds and leaves
    /// cut by their alpha test, none blended.
    #[test]
    fn create_materials_0x0052d870_outside_the_faded_draw_each_part_has_its_own_state() {
        for part in FOUR {
            let own = tree(part, 1.0);
            assert!(!DaoTreeKey::from(&own).faded, "{part:?}");
            assert!(!matches!(own.alpha_mode(), AlphaMode::Blend), "{part:?}");
        }
        assert!(matches!(tree(TreePart::Branch, 1.0).alpha_mode(), AlphaMode::Opaque));
    }

    /// The override changes the blend and the depth write, not the cull: a faded branch is still culled, a faded frond
    /// still two-sided.
    #[test]
    fn create_materials_0x0052d870_the_override_leaves_the_cull() {
        assert!(!DaoTreeKey::from(&tree(TreePart::Branch, 0.5)).two_sided);
        assert!(DaoTreeKey::from(&tree(TreePart::Frond, 0.5)).two_sided);
    }
}

#[cfg(test)]
mod shader_tests {
    /// Every shader of ours parses as WESL (the WGSL with imports Bevy compiles them as), with no GPU: a syntax slip in a
    /// shader would otherwise show only when its family first draws. Names and types are not checked; wgpu does that.
    #[test]
    fn every_shader_of_ours_parses() {
        let shaders = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/render/shaders");
        let mut bad = Vec::new();
        for entry in std::fs::read_dir(&shaders).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "wesl") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            if let Err(e) = wgsl_parse::parse_str(&text) {
                bad.push(format!("{}: {e}", path.file_name().unwrap().to_string_lossy()));
            }
        }
        assert!(bad.is_empty(), "shaders that do not parse: {bad:#?}");
    }

    /// A shader's `import paragon::<path>::<module>::<item>` is the embedded file `src/<path>/<module>.wesl`
    /// (`embedded_asset!` keys each by its place under src/): a file moved without its importers fixed leaves the
    /// family that imports it uncompiled and its meshes undrawn (the rooms after #350's move), which nothing else checks.
    #[test]
    fn every_shader_import_of_ours_names_a_shader_there_is() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let shaders = src.join("render").join("shaders");
        let mut missing = Vec::new();
        for entry in std::fs::read_dir(&shaders).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "wesl") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for line in text.lines() {
                let Some(import) = line.trim().strip_prefix("import paragon::") else {
                    continue;
                };
                // The path up to the item: the last segment, or a `{...}` list of items, is not part of the file's.
                let import = import.split(['{', ';']).next().unwrap_or("").trim_end_matches("::");
                let segments: Vec<&str> = import.split("::").collect();
                let module = &segments[..segments.len().saturating_sub(1)];
                let file = module.iter().fold(src.clone(), |p, s| p.join(s)).with_extension("wesl");
                if !file.exists() {
                    missing.push(format!(
                        "{}: paragon::{import}",
                        path.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
        }
        assert!(missing.is_empty(), "shader imports naming no shader: {missing:?}");
    }
}

#[cfg(test)]
mod parameter_tests {
    use super::parameter_values;
    use daolib_sys::{MaoParameter, PassParameter};

    fn pass(name: &str, kind: &str, unset: &str) -> PassParameter {
        PassParameter {
            name: name.into(),
            kind: kind.into(),
            default: String::new(),
            unset: unset.into(),
            internal: false,
        }
    }

    fn object(name: &str, kind: &str, value: &str) -> MaoParameter {
        MaoParameter {
            kind: kind.into(),
            name: name.into(),
            value: value.into(),
        }
    }

    /// ApplyParamDefaults (0x005028C0): the object's value wins where it has one of the pass parameter's kind; a value of
    /// another kind is another table, so the definition's holds.
    #[test]
    fn an_objects_value_beats_the_definitions_by_kind() {
        let pass = [pass("mml_fA", "Float", "0.5"), pass("mml_vB", "Vector4f", "0 0 0 0")];
        let given = [object("mml_fA", "Float", "2"), object("mml_vB", "Float", "7")];
        let values = parameter_values(&pass, &given, &[]);
        assert_eq!(values["mml_fa"], "2");
        assert_eq!(values["mml_vb"], "0 0 0 0");
    }

    /// A parameter the object leaves out holds the definition's unset value; one the pass has not is kept as written;
    /// an internal one is left out, and a pass parameter with nothing unset adds nothing.
    #[test]
    fn what_the_object_leaves_out_is_the_definitions() {
        let mut internal = pass("mml_mWorld", "Matrix4x4f", "");
        internal.internal = true;
        let pass = [pass("mml_fA", "Float", "0"), pass("mml_tX", "Texture", ""), internal];
        let values = parameter_values(&pass, &[object("extra", "Float", "3")], &[]);
        assert_eq!(values["mml_fa"], "0");
        assert_eq!(values["extra"], "3");
        assert!(!values.contains_key("mml_tx") && !values.contains_key("mml_mworld"));
    }
}

#[cfg(test)]
mod order_tests {
    use super::{GROUP_STEP, order_bias};

    fn groups() -> Vec<String> {
        ["SkyDome", "WaterPlanes", "TransparentGeometry", "Overlay"]
            .map(String::from)
            .to_vec()
    }

    /// A group sorts by its distance in groups from TransparentGeometry, before it or after; a material no group takes
    /// takes no bias.
    #[test]
    fn an_earlier_group_is_biased_by_its_distance_from_the_transparent_geometry() {
        let groups = groups();
        assert_eq!(order_bias(&groups, Some(0)), -2.0 * GROUP_STEP);
        assert_eq!(order_bias(&groups, Some(1)), -GROUP_STEP);
        assert_eq!(order_bias(&groups, Some(2)), 0.0);
        assert_eq!(order_bias(&groups, Some(3)), GROUP_STEP);
        assert_eq!(order_bias(&groups, None), 0.0);
        assert_eq!(order_bias(&[], Some(0)), 0.0);
    }
}

#[cfg(test)]
mod character_shader_tests {
    use super::*;

    /// The install's character pixel shaders by family: every Ch1 and Ch2 name with its tint, `alph` and `em` parts.
    #[test]
    fn the_character_shaders_are_told_apart() {
        for (name, variant, emissive, alpha) in [
            ("ch1armtnt.psh", 0, false, false),
            ("ch2alphemarmtnt.psh", 0, true, true),
            ("ch1notnt.psh", 1, false, false),
            ("ch1alphemnotnt.psh", 1, true, true),
            ("ch1.psh", 5, false, false),
            ("ch1em.psh", 5, true, false),
            ("ch2alphem.psh", 5, true, true),
            ("ch1multnt.psh", MULTNT_VARIANT, false, false),
            ("ch1alphmultnt.psh", MULTNT_VARIANT, false, true),
            ("ch2emmultnt.psh", MULTNT_VARIANT, true, false),
            ("ch1alphemmultnt.psh", MULTNT_VARIANT, true, true),
        ] {
            assert_eq!(character_variant(name), Some(variant), "{name}");
            assert_eq!(character_emissive(name), emissive, "{name}");
            assert_eq!(writes_decal_alpha(name), alpha, "{name}");
        }
        assert_eq!(character_variant("ch1multnt_vl.psh"), None);
        assert_eq!(character_variant("eye0.psh"), None);
    }
}

#[cfg(test)]
mod static_instance_tests {
    use super::*;

    /// A row is 22 vectors in the order the shader's `StaticInstance` declares them: the lightmap's place, four lamps'
    /// place and reach, four colours, twelve rows of irradiance, the lamp count.
    #[test]
    fn a_row_is_laid_out_as_the_shader_reads_it() {
        let mut row = StaticInstance {
            lightmap_offset_scale: Vec4::new(0.25, 0.5, 0.125, 0.0625),
            ..default()
        };
        row.set_lights(&[PointLight {
            position: Vec3::new(1.0, 2.0, 3.0),
            reach: 4.0,
            colour: Vec3::new(0.5, 0.25, 0.125),
        }]);
        row.irradiance[11] = Vec4::splat(7.0);
        let mut bytes = Vec::new();
        row.write(&mut bytes);
        assert_eq!(bytes.len(), StaticInstance::BYTES);
        let floats: Vec<f32> = bytes
            .chunks(4)
            .map(|c| f32::from_ne_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(&floats[0..4], &[0.25, 0.5, 0.125, 0.0625]);
        assert_eq!(&floats[4..8], &[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(&floats[20..24], &[0.5, 0.25, 0.125, 1.0]);
        assert_eq!(&floats[4 * 20..4 * 21], &[7.0; 4]);
        assert_eq!(floats[4 * 21], 1.0);
    }

    /// The buffer is padded to a power of two rows, so that adding a row to it does not make it a new buffer (each
    /// material's bind group would be made again) until it is full.
    #[test]
    fn the_buffer_keeps_its_size_while_rows_are_added() {
        let before = instance_buffer().buffer_size();
        add_static_instance(StaticInstance::default(), Vec::new());
        assert_eq!(instance_buffer().buffer_size(), before);
        assert_eq!(before as usize % StaticInstance::BYTES, 0);
    }
}

#[cfg(test)]
mod remote_material_tests {
    use super::*;
    use daolib_sys::RemoteMaterial;

    fn remote(tint: [f32; 4], falloff: f32, invert: bool, alpha: f32) -> RemoteMaterial {
        RemoteMaterial {
            tint,
            falloff,
            invert,
            alpha,
        }
    }

    /// No remote material: (1, 1, 1, 1), then (0, 1, 0, 1).
    #[test]
    fn no_remote_material_gives_white_and_no_alpha() {
        let [first, second] = provide_remote_material_params(None, None);
        assert_eq!(first, REMOTE_NO_COLOUR);
        assert_eq!(
            second,
            Vec4::new(REMOTE_NO_ALPHA, REMOTE_NO_FALLOFF, 0.0, REMOTE_SECOND_W)
        );
        assert_eq!(second, Vec4::new(0.0, 1.0, 0.0, 1.0));
    }

    /// The owner's colour is read only through the remote material: with none, a colour given is ignored.
    #[test]
    fn no_remote_material_ignores_an_owner_colour() {
        assert_eq!(
            provide_remote_material_params(None, Some(Vec4::new(0.5, 0.25, 2.0, 0.1))),
            provide_remote_material_params(None, None)
        );
    }

    /// The tint's x, y and z, each times the owner colour's.
    #[test]
    fn the_tint_is_multiplied_by_the_owner_colour() {
        let r = remote([0.5, 2.0, 0.25, 0.75], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), Some(Vec4::new(2.0, 0.5, 4.0, 0.3)));
        assert_eq!(first.truncate(), Vec3::new(1.0, 1.0, 1.0));
    }

    /// The first vector's w is the owner colour's; the tint's own w is never used.
    #[test]
    fn the_first_w_is_the_owner_colours_not_the_tints() {
        let r = remote([0.5, 0.5, 0.5, 0.75], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), Some(Vec4::new(1.0, 1.0, 1.0, 0.3)));
        assert_eq!(first.w, 0.3);
    }

    /// No owner: its colour is white, so the tint's x, y and z with w 1, whatever the tint's w.
    #[test]
    fn no_owner_is_white() {
        let r = remote([0.2, 0.4, 0.6, 0.0], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), None);
        assert_eq!(first, Vec4::new(0.2, 0.4, 0.6, 1.0));
    }

    /// The second vector: alpha, falloff, the inverted fresnel as 1 or 0, then 1.
    #[test]
    fn the_second_is_alpha_falloff_inverted_and_one() {
        let [_, plain] = provide_remote_material_params(Some(&remote([1.0; 4], 3.0, false, 0.5)), None);
        assert_eq!(plain, Vec4::new(0.5, 3.0, 0.0, REMOTE_SECOND_W));
        let [_, inverted] = provide_remote_material_params(Some(&remote([1.0; 4], 2.5, true, 0.25)), None);
        assert_eq!(inverted, Vec4::new(0.25, 2.5, REMOTE_INVERTED, REMOTE_SECOND_W));
    }

    /// A character material starts with the pair the provider uploads with no remote material.
    #[test]
    fn a_character_material_starts_with_no_remote_material() {
        assert_eq!(
            DaoCharacterParams::default().rmp,
            provide_remote_material_params(None, None)
        );
    }

    /// `Graphics::ProvideBufferParameter` 0x004F8A10, usage 0x15: boolean 4, the shaders' switch for the remote material
    /// block, is the drawn object's byte +0x2FC (0x004F8C3E), clear until a remote material is laid (0x0054645C). Here the
    /// switch is the alpha in the second vector's x, which `dao_character.wesl`'s `remote` takes as off at 0 or less: a
    /// material that never had a remote material, and one whose remote material is taken off, have it off.
    #[test]
    fn the_remote_block_is_off_with_no_remote_material() {
        assert!(DaoCharacterParams::default().rmp[1].x <= 0.0);
        assert!(provide_remote_material_params(None, Some(Vec4::new(0.5, 0.25, 2.0, 0.75)))[1].x <= 0.0);
    }

    /// `Graphics::ProvideBufferParameter` 0x004F8A10, usage 0x15: with a remote material laid the object's +0x2FC is 1
    /// (0x0054645C) and boolean 4 carries it (0x004F8C4B), so the block runs. Here the laid material's alpha reaches the
    /// switch as it is, with or without an owner colour, whatever the tint, falloff and inversion.
    #[test]
    fn the_remote_block_is_on_with_a_remote_material_laid() {
        let r = remote([0.0, 0.0, 0.0, 0.0], 0.0, false, 0.5);
        assert!(provide_remote_material_params(Some(&r), None)[1].x > 0.0);
        assert!(provide_remote_material_params(Some(&r), Some(Vec4::ZERO))[1].x > 0.0);
        let faint = remote([1.0; 4], 3.0, true, 0.01);
        assert_eq!(provide_remote_material_params(Some(&faint), None)[1].x, 0.01);
    }
}
