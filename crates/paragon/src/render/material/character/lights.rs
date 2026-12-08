//! Collect character point lights into the shared storage buffer.

use super::{DaoCharacter, DaoCharacterParams};
use crate::render::material::static_mesh::PointLight;
use bevy::asset::AssetId;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

/// A point light in the shared GPU buffer, with the same layout as a static scene light.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterLightData {
    pub pos_reach: Vec4,
    pub color: Vec4,
}

impl From<PointLight> for CharacterLightData {
    fn from(light: PointLight) -> Self {
        Self {
            pos_reach: light.position.extend(light.reach),
            color: light.colour.extend(1.0),
        }
    }
}

impl CharacterLightData {
    const BYTES: usize = 32;

    fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        for (dst, component) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.pos_reach.to_array().into_iter().chain(self.color.to_array()))
        {
            *dst = component.to_ne_bytes();
        }
        bytes
    }
}

impl DaoCharacterParams {
    /// Gives the figure all of its point lights.
    pub fn set_lights(&mut self, lights: &[PointLight]) {
        let inline_count = lights.len().min(self.light_position_reach.len());
        self.light_position_reach.fill(Vec4::ZERO);
        self.light_color.fill(Vec4::ZERO);
        for (i, light) in lights[..inline_count]
            .iter()
            .copied()
            .map(CharacterLightData::from)
            .enumerate()
        {
            self.light_position_reach[i] = light.pos_reach;
            self.light_color[i] = light.color;
        }
        self.extra_lights.clear();
        self.extra_lights
            .extend(lights[inline_count..].iter().copied().map(CharacterLightData::from));
        self.misc.z = lights.len() as f32;
    }

    fn lights(&self) -> impl Iterator<Item = CharacterLightData> + '_ {
        let count = self.misc.z as usize;
        self.light_position_reach
            .into_iter()
            .zip(self.light_color)
            .map(|(pos_reach, color)| CharacterLightData { pos_reach, color })
            .chain(self.extra_lights.iter().copied())
            .take(count)
    }
}

/// The point light rows for all character materials.
pub const CHARACTER_LIGHTS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("ec62122b-39a2-44b8-aab8-6b9d2eec99c2");

#[derive(Resource, Default)]
pub(in crate::render::material) struct CharacterLights {
    rows: Vec<[u8; CharacterLightData::BYTES]>,
    changed_slices: Vec<(AssetId<DaoCharacter>, UVec4)>,
}

pub(in crate::render::material) fn sync_character_lights(
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut lights: ResMut<CharacterLights>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let existing = buffers.get(&CHARACTER_LIGHTS);
    if !materials.is_changed() && existing.is_some() {
        return;
    }

    let CharacterLights { rows, changed_slices } = &mut *lights;
    rows.clear();
    for (id, material) in materials.iter() {
        let start = rows.len();
        rows.extend(material.params.lights().map(CharacterLightData::to_bytes));
        let count = rows.len() - start;
        let light_slice = if count == 0 {
            UVec4::ZERO
        } else {
            UVec4::new(
                u32::try_from(start).expect("character light offset fits u32"),
                u32::try_from(count).expect("character light count fits u32"),
                0,
                0,
            )
        };
        if material.params.light_slice != light_slice {
            changed_slices.push((id, light_slice));
        }
    }

    // A runtime-sized storage binding needs room for at least one row, even in an unlit scene.
    if rows.is_empty() {
        rows.push([0; CharacterLightData::BYTES]);
    }
    if let Some(buffer) = existing {
        if buffer
            .cast_slice::<[u8; CharacterLightData::BYTES]>()
            .and_then(|data| data.get(..rows.len()))
            != Some(rows.as_slice())
        {
            let capacity = buffer
                .buffer_size()
                .max((rows.len().next_power_of_two() * CharacterLightData::BYTES) as u64);
            let mut buffer = buffers
                .get_mut(&CHARACTER_LIGHTS)
                .expect("character light buffer exists");
            buffer.clear();
            buffer.extend_from_slice(rows);
            buffer.resize(capacity);
        }
    } else {
        let mut buffer = ShaderBuffer::with_size((rows.len() * CharacterLightData::BYTES) as u64, default());
        buffer.extend_from_slice(rows);
        buffers
            .insert(CHARACTER_LIGHTS.id(), buffer)
            .expect("character light buffer uses a UUID handle");
    }

    for (id, light_slice) in changed_slices.drain(..) {
        if let Some(mut material) = materials.get_mut(id) {
            material.params.light_slice = light_slice;
        }
    }
}

#[cfg(test)]
mod light_tests {
    use super::super::DaoCharacterUniform;
    use super::*;
    use crate::render::state::Draw;
    use bevy::render::render_resource::ShaderType;

    #[test]
    fn packs_unbounded_and_legacy_character_lights() {
        let mut app = App::new();
        app.init_resource::<CharacterLights>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .add_systems(PostUpdate, sync_character_lights);

        app.update();
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        assert_eq!(buffers.get(&CHARACTER_LIGHTS).unwrap().buffer_size(), 32);
        assert_eq!(size_of::<CharacterLightData>(), 32);
        assert_eq!(std::mem::offset_of!(CharacterLightData, color), 16);
        assert_eq!(DaoCharacterUniform::min_size().get(), 848);

        let inputs: Vec<_> = (0..128)
            .map(|i| PointLight {
                position: Vec3::new(i as f32, 2.0, 3.0),
                reach: 10.0,
                colour: Vec3::splat(i as f32 + 0.5),
            })
            .collect();
        let mut materials = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
        let mut params = DaoCharacterParams::default();
        params.set_lights(&inputs);
        let material = DaoCharacter {
            params,
            decal: default(),
            tint_mask: default(),
            normal_map: default(),
            specular_mask: default(),
            noise: default(),
            reflection: default(),
            emissive: default(),
            emotions_mask0: default(),
            emotions_mask1: default(),
            emotions_normal: default(),
            age_normal: default(),
            brow_stubble: default(),
            brow_stubble_normal: default(),
            gore: default(),
            remote_decal: default(),
            state: Draw::opaque(),
            order: 0.0,
            after_opaque: false,
        };
        let mut legacy = material.clone();
        legacy.params.misc.z = 4.0;
        legacy.params.light_position_reach = [Vec4::new(5.0, 0.0, 0.0, 10.0); 4];
        legacy.params.light_color = [Vec4::ONE; 4];
        let many = materials.add(material);
        let few = materials.add(legacy);

        app.update();
        let materials = app.world().resource::<Assets<DaoCharacter>>();
        let many_slice = materials.get(&many).unwrap().params.light_slice;
        let few_slice = materials.get(&few).unwrap().params.light_slice;
        assert_eq!(many_slice.y, 128);
        assert_eq!(few_slice.y, 4);
        assert_ne!(many_slice.x, few_slice.x);
        let buffers = app.world().resource::<Assets<ShaderBuffer>>();
        let bytes = buffers
            .get(&CHARACTER_LIGHTS)
            .unwrap()
            .cast_slice::<[u8; 32]>()
            .unwrap();
        let row_at = |i: usize| {
            let chunks = bytes[i].as_chunks::<4>().0;
            std::array::from_fn::<_, 8, _>(|component| f32::from_ne_bytes(chunks[component]))
        };
        let rows = (0..bytes.len()).map(row_at).collect::<Vec<_>>();
        for (row, light) in rows[many_slice.x as usize..][..128].iter().zip(&inputs) {
            assert_eq!(row[..4], light.position.extend(light.reach).to_array());
            assert_eq!(row[4..], light.colour.extend(1.0).to_array());
        }
        assert_eq!(
            rows[few_slice.x as usize..][..4],
            [[5.0, 0.0, 0.0, 10.0, 1.0, 1.0, 1.0, 1.0]; 4]
        );

        let mut materials = app.world_mut().resource_mut::<Assets<DaoCharacter>>();
        materials.get_mut(&many).unwrap().params.set_lights(&[]);
        app.update();
        let materials = app.world().resource::<Assets<DaoCharacter>>();
        assert_eq!(materials.get(&many).unwrap().params.light_slice, UVec4::ZERO);
        assert_eq!(materials.get(&few).unwrap().params.light_slice, UVec4::new(0, 4, 0, 0));
    }
}
