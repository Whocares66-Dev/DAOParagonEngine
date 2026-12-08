//! static.mat's family: [`DaoStatic`], its uniform block and the per-draw instance rows.

use crate::render::material::TakesDynamicLight;
use crate::render::state::Draw;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

/// Maximum local lights per static draw in the storage buffer.
pub const MAX_STATIC_LIGHTS: usize = 16;

/// A point light given to an object (g_vLightParams).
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
/// object drawn, not of its material object (`MaterialObjectInstance::Render` takes the drawn node, +0xE4, DAOLib
/// SCENE.md section 7; the game-side parameter provider 0x004F8A10 reads the drawn object from it). A material here is
/// one per material object, lightmap atlas, ambient and probe cube, so that the meshes of one object batch; each mesh's
/// lightmap place, lamps and room probe's irradiance are a row of a storage buffer, found by its `MeshTag`
/// (`shaders/dao_static.wesl`'s `StaticInstance`). That the engine's provider reads these three from the drawn node is
/// inferred (#169).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticInstance {
    /// mml_vLightmapOffsetAndScale: u and v offset, u and v scale.
    pub lightmap_offset_scale: Vec4,
    /// The point lights the engine chose for the object (g_vLightParams[0], [5], [7]): place and reach, then colour.
    pub light_position_reach: [Vec4; MAX_STATIC_LIGHTS],
    pub light_color: [Vec4; MAX_STATIC_LIGHTS],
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
            light_position_reach: [Vec4::ZERO; MAX_STATIC_LIGHTS],
            light_color: [Vec4::ZERO; MAX_STATIC_LIGHTS],
            irradiance: [Vec4::ZERO; 12],
            lamp_count: Vec4::ZERO,
        }
    }
}

impl StaticInstance {
    /// Lightmap, two arrays of local lights, twelve probe rows and the light count.
    const BYTES: usize = (1 + 2 * MAX_STATIC_LIGHTS + 12 + 1) * 16;
    /// Byte offset of `light_color[0]` inside a serialized row (`lightmap_offset_scale` + `light_position_reach`).
    const LIGHT_COLOR_OFFSET: usize = (1 + MAX_STATIC_LIGHTS) * 16;

    /// Gives the object its lights, up to the storage buffer limit.
    pub fn set_lights(&mut self, lights: &[PointLight]) {
        let given = lights.len().min(MAX_STATIC_LIGHTS);
        for (i, light) in lights.iter().take(given).enumerate() {
            self.light_position_reach[i] = light.position.extend(light.reach);
            self.light_color[i] = light.colour.extend(1.0);
        }
        self.lamp_count.x = given as f32;
    }

    fn write_at(&self, dst: &mut [u8]) {
        let mut cursor = 0;
        let mut put = |v: Vec4| {
            for f in v.to_array() {
                dst[cursor..cursor + 4].copy_from_slice(&f.to_ne_bytes());
                cursor += 4;
            }
        };
        put(self.lightmap_offset_scale);
        for v in self.light_position_reach {
            put(v);
        }
        for v in self.light_color {
            put(v);
        }
        for v in self.irradiance {
            put(v);
        }
        put(self.lamp_count);
    }
}

/// The buffer of every static mesh's [`StaticInstance`], found by the same handle in every [`DaoStatic`].
pub const STATIC_INSTANCES: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("6c1d6d0a-2f5e-4d5b-9d0b-3a2d5c1e7f10");

/// Every static mesh's [`StaticInstance`] row, and which of them a flickering lamp feeds (render/lights.rs
/// `flicker_statics`: the lamps of its registers in order): given at the level's load, uploaded as [`STATIC_INSTANCES`]
/// when a row changed.
///
/// Serialized row bytes are maintained incrementally so per-frame lamp flickering patches only the changed 16-byte
/// `light_color` slots instead of re-serializing every static mesh in the level.
#[derive(Resource)]
pub struct StaticInstances {
    rows: Vec<StaticInstance>,
    bytes: Vec<u8>,
    feeds: Vec<(u32, Vec<usize>)>,
    dirty: bool,
}

impl Default for StaticInstances {
    /// Row 0 is the default, what a mesh with no row of its own reads (tag 0).
    fn default() -> Self {
        let row0 = StaticInstance::default();
        let mut bytes = vec![0u8; 64 * StaticInstance::BYTES];
        row0.write_at(&mut bytes[..StaticInstance::BYTES]);
        Self {
            rows: vec![row0],
            bytes,
            feeds: Vec::new(),
            dirty: true,
        }
    }
}

impl StaticInstances {
    fn patch_color_bytes(bytes: &mut [u8], row_index: usize, register: usize, colour: Vec4) {
        let base = row_index * StaticInstance::BYTES + StaticInstance::LIGHT_COLOR_OFFSET + register * 16;
        for (i, f) in colour.to_array().into_iter().enumerate() {
            bytes[base + i * 4..base + (i + 1) * 4].copy_from_slice(&f.to_ne_bytes());
        }
    }

    /// Gives a mesh its row; `fed_by` the level's lamps of its registers where any of them flickers. The tag to set.
    pub fn add(&mut self, row: StaticInstance, fed_by: Vec<usize>) -> u32 {
        let at = self.rows.len() as u32;
        self.rows.push(row);
        let capacity = self.rows.len().next_power_of_two().max(64);
        let needed = capacity * StaticInstance::BYTES;
        if self.bytes.len() < needed {
            self.bytes.resize(needed, 0);
        }
        let start = at as usize * StaticInstance::BYTES;
        self.rows[at as usize].write_at(&mut self.bytes[start..start + StaticInstance::BYTES]);
        if !fed_by.is_empty() {
            self.feeds.push((at, fed_by));
        }
        self.dirty = true;
        at
    }

    /// Updates each flickering row's colour registers in place without allocating a temporary `Vec` per mesh.
    pub fn feed(&mut self, mut has_flicker: impl FnMut(&[usize]) -> bool, mut colour_of: impl FnMut(usize) -> Vec4) {
        let Self {
            rows,
            bytes,
            feeds,
            dirty,
        } = self;
        for (at, fed_by) in feeds.iter() {
            if !has_flicker(fed_by.as_slice()) {
                continue;
            }
            let Some(row) = rows.get_mut(*at as usize) else {
                continue;
            };
            for (register, &lamp) in fed_by.iter().take(MAX_STATIC_LIGHTS).enumerate() {
                let colour = colour_of(lamp);
                if row.light_color[register] != colour {
                    row.light_color[register] = colour;
                    Self::patch_color_bytes(bytes, *at as usize, register, colour);
                    *dirty = true;
                }
            }
        }
    }

    /// The buffer as the rows are now, padded to a power of two rows so that it keeps its size (a buffer of another
    /// size is a new buffer and each material's bind group is made again; the same size is written in place).
    pub(super) fn buffer(&mut self) -> ShaderBuffer {
        self.dirty = false;
        ShaderBuffer::new(self.bytes.clone(), RenderAssetUsages::default())
    }
}

pub(super) fn upload_static_instances(
    mut instances: ResMut<StaticInstances>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    if !instances.dirty {
        return;
    }
    if let Some(mut existing) = buffers.get_mut(STATIC_INSTANCES.id()) {
        existing.clear();
        existing.extend_from_slice(&instances.bytes);
        instances.dirty = false;
    } else if let Err(e) = buffers.insert(STATIC_INSTANCES.id(), instances.buffer()) {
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

    state_pipeline!();
}

impl TakesDynamicLight for DaoStatic {
    fn dynamic_light(&self) -> [Vec4; 2] {
        self.params.dynamic_light
    }

    fn set_dynamic_light(&mut self, light: [Vec4; 2]) {
        self.params.dynamic_light = light;
    }
}

#[cfg(test)]
mod static_instance_tests {
    use super::*;

    /// The serialized row matches the shader's storage layout, including both sixteen-light arrays.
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
        let mut bytes = vec![0u8; StaticInstance::BYTES];
        row.write_at(&mut bytes);
        assert_eq!(bytes.len(), StaticInstance::BYTES);
        let floats: Vec<f32> = bytes
            .chunks(4)
            .map(|c| f32::from_ne_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(&floats[0..4], &[0.25, 0.5, 0.125, 0.0625]);
        assert_eq!(&floats[4..8], &[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(&floats[4 * 17..4 * 18], &[0.5, 0.25, 0.125, 1.0]);
        assert_eq!(&floats[4 * 44..4 * 45], &[7.0; 4]);
        assert_eq!(floats[4 * 45], 1.0);
    }

    #[test]
    fn lights_are_capped_at_sixteen_and_flicker_updates_the_last_slot() {
        let lights: Vec<_> = (0..20)
            .map(|i| PointLight {
                position: Vec3::splat(i as f32),
                reach: 10.0,
                colour: Vec3::ONE,
            })
            .collect();
        let mut row = StaticInstance::default();
        row.set_lights(&lights);
        assert_eq!(row.lamp_count.x, 16.0);
        assert_eq!(row.light_position_reach[15], Vec4::new(15.0, 15.0, 15.0, 10.0));
        let mut instances = StaticInstances::default();
        let index = instances.add(row, (0..16).collect());
        instances.buffer();
        instances.feed(|_| true, |_| Vec4::splat(0.5));
        assert!(instances.dirty);
        assert_eq!(instances.rows[index as usize].light_color[15], Vec4::splat(0.5));
        for count in 0..=4 {
            row.set_lights(&lights[..count]);
            assert_eq!(row.lamp_count.x, count as f32);
        }
    }

    /// The buffer is padded to a power of two rows, so that adding a row to it does not make it a new buffer (each
    /// material's bind group would be made again) until it is full.
    #[test]
    fn the_buffer_keeps_its_size_while_rows_are_added() {
        let mut instances = StaticInstances::default();
        let before = instances.buffer().buffer_size();
        instances.add(StaticInstance::default(), Vec::new());
        assert_eq!(instances.buffer().buffer_size(), before);
        assert_eq!(before as usize % StaticInstance::BYTES, 0);
    }
}
