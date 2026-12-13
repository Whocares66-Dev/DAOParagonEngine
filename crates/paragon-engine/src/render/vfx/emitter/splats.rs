//! A physics emitter's splats: where its particles land they leave a decal (the blood pools, the grease), at most five
//! live to an emitter, each a grid of vertices laid on the ground and aged by its own life (`SpawnSplat` 0x005405E0,
//! `FillSplats` 0x00540090).

use crate::render::dynamic_mesh::VertexWrites;
use crate::render::frame_space::srgb_to_linear_rgba;
use crate::render::material::effects::ATTRIBUTE_VFX_FRAME;
use bevy::camera::primitives::Aabb;
use bevy::mesh::{Indices, MeshVertexAttribute, VertexAttributeValues};
use bevy::prelude::*;
use paragon_core::rendering::emitter::blueprint::Emitter;
use paragon_core::rendering::emitter::splats::{SplatRecord, fill_splats};
use paragon_core::rendering::splat_object_vertex_pool::splat_object_vertex_pool;

const SPLAT_NORMAL: [f32; 3] = [0.0, 0.0, 1.0];
const SPLAT_TANGENT: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// Double-buffered with the splat mesh's attributes so steady-state updates reuse storage and skip constant
/// UV/normal/tangent/index rebuilds.
pub(crate) struct SplatScratch {
    attributes: [(MeshVertexAttribute, VertexAttributeValues); 6],
    pool_key: Option<(u32, u32, usize)>,
}

impl Default for SplatScratch {
    fn default() -> Self {
        Self {
            attributes: [
                (Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new().into()),
                (ATTRIBUTE_VFX_FRAME, Vec::<[f32; 2]>::new().into()),
                (Mesh::ATTRIBUTE_COLOR, Vec::<[f32; 4]>::new().into()),
                (Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new().into()),
                (Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new().into()),
                (Mesh::ATTRIBUTE_TANGENT, Vec::<[f32; 4]>::new().into()),
            ],
            pool_key: None,
        }
    }
}

fn clear_vec2(values: &mut VertexAttributeValues) -> &mut Vec<[f32; 2]> {
    if !matches!(values, VertexAttributeValues::Float32x2(_)) {
        *values = Vec::<[f32; 2]>::new().into();
    }
    let VertexAttributeValues::Float32x2(vec) = values else {
        unreachable!()
    };
    vec.clear();
    vec
}

fn clear_vec3(values: &mut VertexAttributeValues) -> &mut Vec<[f32; 3]> {
    if !matches!(values, VertexAttributeValues::Float32x3(_)) {
        *values = Vec::<[f32; 3]>::new().into();
    }
    let VertexAttributeValues::Float32x3(vec) = values else {
        unreachable!()
    };
    vec.clear();
    vec
}

fn clear_vec4(values: &mut VertexAttributeValues) -> &mut Vec<[f32; 4]> {
    if !matches!(values, VertexAttributeValues::Float32x4(_)) {
        *values = Vec::<[f32; 4]>::new().into();
    }
    let VertexAttributeValues::Float32x4(vec) = values else {
        unreachable!()
    };
    vec.clear();
    vec
}

/// An emitter's splats into their mesh (`FillSplats` 0x00540090, `SetSlotColour` 0x00562C90): a slot of the vertex pool
/// to each live splat, its uvs and triangles as the pool lays them out ([`splat_object_vertex_pool`] 0x00562760), the
/// frame the record's, the colour [`fill_splats`]' bytes (out of 255, decoded from sRGB to linear for the HDR VFX
/// shader). With no splats, or an age map that colours none, nothing is drawn. Written over the mesh's own buffer
/// while the splats keep their count (`render::dynamic_mesh`, #400). Returns the splats' bounding box when drawn so
/// transparent sorting uses the splats' world centre rather than the level origin.
pub(crate) fn draw_splats(
    records: &[SplatRecord],
    colour_multiplier: [f32; 4],
    drawn: Option<&(Entity, Handle<Mesh>)>,
    emitter: &Emitter,
    meshes: &mut Assets<Mesh>,
    writes: &mut VertexWrites,
    scratch: &mut SplatScratch,
    visibility: &mut Query<&mut Visibility>,
) -> Option<Aabb> {
    let (Some((entity, handle)), Some(splat)) = (drawn, emitter.splat.as_ref()) else {
        return None;
    };
    let raw_colours = if records.is_empty() {
        None
    } else {
        fill_splats(records, splat, colour_multiplier)
    };
    crate::render::vfx::emitter::show(visibility, *entity, raw_colours.is_some());
    let raw_colours = raw_colours?;
    let [positions_attr, frames_attr, colours_attr, ..] = &mut scratch.attributes;
    let positions = clear_vec3(&mut positions_attr.1);
    let frames = clear_vec2(&mut frames_attr.1);
    let colours = clear_vec4(&mut colours_attr.1);
    colours.reserve(raw_colours.len());
    for c in raw_colours {
        let authored = Vec4::from_array(c.map(|x| f32::from(x) / f32::from(u8::MAX)));
        colours.push(srgb_to_linear_rgba(authored).to_array());
    }
    positions.reserve(colours.len());
    frames.reserve(colours.len());
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for record in records {
        for (place, _) in &record.vertices {
            let p = place.to_array();
            let v = Vec3::from_array(p);
            min = min.min(v);
            max = max.max(v);
            positions.push(p);
            frames.push([record.frame, 0.0]);
        }
    }
    let n = positions.len();
    let pool_key = (splat.samples_width, splat.samples_height, records.len());
    let same_pool =
        scratch.pool_key == Some(pool_key) && meshes.get(handle).is_some_and(|mesh| mesh.count_vertices() == n);
    if same_pool {
        writes.write_reusing(meshes, handle, &mut scratch.attributes[..3], None);
    } else {
        let pool = splat_object_vertex_pool(splat.samples_width, splat.samples_height, records.len() as u32);
        let [_, _, _, uvs_attr, normals_attr, tangents_attr] = &mut scratch.attributes;
        let uvs = clear_vec2(&mut uvs_attr.1);
        uvs.extend_from_slice(&pool.uvs);
        let normals = clear_vec3(&mut normals_attr.1);
        normals.resize(n, SPLAT_NORMAL);
        let tangents = clear_vec4(&mut tangents_attr.1);
        tangents.resize(n, SPLAT_TANGENT);
        writes.write_reusing(
            meshes,
            handle,
            &mut scratch.attributes,
            Some(Indices::U16(pool.indices)),
        );
        scratch.pool_key = Some(pool_key);
    }
    (n > 0).then(|| Aabb::from_min_max(min, max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::rendering::emitter::blueprint::{AgeKey, Splat};
    use paragon_core::rendering::emitter::splats::SplatRecord;

    /// A 2 by 2 splat a metre square, its life a second.
    fn small_splat() -> Splat {
        Splat {
            width: 1.0,
            height: 1.0,
            samples_width: 2,
            samples_height: 2,
            life: 1.0,
            ..Default::default()
        }
    }

    /// A 2 by 2 splat's record: `frame` and its four vertices' validity, `age` into a life of 1.
    fn record(age: f32, frame: f32, valid: [f32; 4]) -> SplatRecord {
        SplatRecord {
            age,
            inv_life: 1.0,
            frame,
            vertices: valid.iter().map(|&v| (paragon_core::math::Vec3::ZERO, v)).collect(),
        }
    }

    /// An emitter whose 2 by 2 splat is coloured by `keys`, its multiplier 1.
    fn splat_emitter(keys: Vec<AgeKey>) -> Emitter {
        Emitter {
            splat: Some(Splat {
                age_map: keys,
                colour_multiplier: [1.0; 4],
                ..small_splat()
            }),
            ..Emitter::default()
        }
    }

    /// An age key with `colour` at `life_elapsed`.
    fn key(life_elapsed: f32, colour: [f32; 4]) -> AgeKey {
        AgeKey {
            life_elapsed,
            colour,
            ..Default::default()
        }
    }

    /// The splats `records` of `emitter` drawn into a mesh whose entity starts `shown`: the world, the entity and its
    /// mesh.
    fn draw(emitter: &Emitter, records: Vec<SplatRecord>, shown: Visibility) -> (World, Entity, Handle<Mesh>) {
        use bevy::asset::RenderAssetUsages;
        use bevy::ecs::system::RunSystemOnce;
        use bevy::mesh::PrimitiveTopology;
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        let handle = world
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
        let entity = world.spawn(shown).id();
        let mesh = (entity, handle);
        world
            .run_system_once_with(
                |(InRef(emitter), InRef(records), InRef(mesh)): (
                    InRef<Emitter>,
                    InRef<[SplatRecord]>,
                    InRef<(Entity, Handle<Mesh>)>,
                ),
                 mut meshes: ResMut<Assets<Mesh>>,
                 mut visibility: Query<&mut Visibility>| {
                    draw_splats(
                        records,
                        paragon_core::rendering::emitter::sim::Live::of(emitter).splat_colour,
                        Some(mesh),
                        emitter,
                        &mut meshes,
                        &mut VertexWrites::default(),
                        &mut SplatScratch::default(),
                        &mut visibility,
                    );
                },
                (emitter, records.as_slice(), &mesh),
            )
            .unwrap();
        (world, entity, mesh.1)
    }

    /// The splats `records` of `emitter` drawn: each vertex's frame and colour.
    fn drawn(emitter: &Emitter, records: Vec<SplatRecord>) -> (Vec<[f32; 2]>, Vec<[f32; 4]>) {
        use bevy::mesh::VertexAttributeValues;
        let (world, _, handle) = draw(emitter, records, Visibility::Hidden);
        let mesh = world.resource::<Assets<Mesh>>().get(&handle).unwrap();
        let Some(VertexAttributeValues::Float32x2(frames)) = mesh.attribute(ATTRIBUTE_VFX_FRAME) else {
            panic!("no frames")
        };
        let Some(VertexAttributeValues::Float32x4(colours)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else {
            panic!("no colours")
        };
        (frames.clone(), colours.clone())
    }

    #[test]
    fn every_vertex_of_a_slot_gets_its_splats_frame() {
        let emitter = splat_emitter(vec![key(0.0, [1.0; 4])]);
        let (frames, _) = drawn(&emitter, vec![record(0.0, 0.25, [1.0; 4]), record(0.0, 0.75, [1.0; 4])]);
        let frames: Vec<f32> = frames.iter().map(|f| f[0]).collect();
        assert_eq!(frames, [0.25, 0.25, 0.25, 0.25, 0.75, 0.75, 0.75, 0.75]);
    }

    /// Whether the splats' mesh, shown before, is still shown once `records` of `emitter` are drawn.
    fn shown_after(emitter: &Emitter, records: Vec<SplatRecord>) -> Visibility {
        let (world, entity, _) = draw(emitter, records, Visibility::Inherited);
        *world.get::<Visibility>(entity).unwrap()
    }

    /// FillSplats 0x005400AF, 0x00540173: with no live splat, or an age map with no keys, nothing is filled, and the
    /// mesh is not drawn; a live splat with keys is.
    #[test]
    fn nothing_is_drawn_with_no_splat_or_no_age_keys() {
        let keyed = splat_emitter(vec![key(0.0, [1.0; 4])]);
        assert_eq!(shown_after(&keyed, Vec::new()), Visibility::Hidden);
        let keyless = splat_emitter(Vec::new());
        assert_eq!(
            shown_after(&keyless, vec![record(0.0, 0.0, [1.0; 4])]),
            Visibility::Hidden
        );
        assert_eq!(
            shown_after(&keyed, vec![record(0.0, 0.0, [1.0; 4])]),
            Visibility::Inherited
        );
    }

    /// A vertex's D3DCOLOR byte as the shader reads it: out of 255.
    fn byte(n: u8) -> f32 {
        f32::from(n) / 255.0
    }

    /// FillSplats 0x00540090: the vertex's colour is the splat's bytes (0.5, 0.25, 0.75 cut to 127, 63, 191) out
    /// of 255, decoded from sRGB to linear for the HDR VFX shader.
    #[test]
    fn a_vertex_keeps_its_splats_red_green_and_blue() {
        let emitter = splat_emitter(vec![key(0.0, [0.5, 0.25, 0.75, 1.0])]);
        let (_, colours) = drawn(&emitter, vec![record(0.0, 0.0, [1.0, 0.0, 1.0, 0.0])]);
        let expected = srgb_to_linear_rgba(Vec4::new(byte(127), byte(63), byte(191), 1.0)).truncate();
        for c in colours {
            assert!(Vec3::from_slice(&c[..3]).abs_diff_eq(expected, 1e-6));
        }
    }

    /// SetSlotColor 0x00562C90: a vertex's alpha is the splat's alpha byte by its validity.
    #[test]
    fn a_vertexs_alpha_is_its_splats_by_its_validity() {
        let emitter = splat_emitter(vec![key(0.0, [1.0, 1.0, 1.0, 0.5])]);
        let (_, colours) = drawn(&emitter, vec![record(0.0, 0.0, [1.0, 0.0, 1.0, 0.0])]);
        let alphas: Vec<f32> = colours.iter().map(|c| c[3]).collect();
        assert_eq!(alphas, [byte(127), 0.0, byte(127), 0.0]);
    }

    /// FillSplats 0x005401B2-0x005402F0: each slot holds its own splat's vertices, coloured by that splat's age.
    #[test]
    fn each_slot_holds_its_own_splats_vertices_and_colour() {
        // Black at birth to white at the life's end: a splat at half its life is grey.
        let emitter = splat_emitter(vec![key(0.0, [0.0, 0.0, 0.0, 1.0]), key(1.0, [1.0; 4])]);
        let (frames, colours) = drawn(&emitter, vec![record(0.0, 0.0, [1.0; 4]), record(0.5, 0.5, [1.0; 4])]);
        assert_eq!(frames.len(), 8);
        assert_eq!(colours.len(), 8);
        for c in &colours[..4] {
            assert_eq!(*c, [0.0, 0.0, 0.0, 1.0]);
        }
        let mid = srgb_to_linear_rgba(Vec4::new(byte(127), byte(127), byte(127), 1.0));
        for c in &colours[4..] {
            assert!(Vec4::from_array(*c).abs_diff_eq(mid, 1e-6));
        }
    }

    #[test]
    fn steady_state_splats_update_in_place_reusing_scratch() {
        use bevy::asset::RenderAssetUsages;
        use bevy::ecs::system::RunSystemOnce;
        use bevy::mesh::PrimitiveTopology;

        let emitter = splat_emitter(vec![key(0.0, [0.5, 0.5, 0.5, 1.0])]);
        let records = vec![record(0.0, 0.25, [1.0; 4])];
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        let handle = world
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
        let entity = world.spawn(Visibility::Hidden).id();
        let mesh = (entity, handle);
        let in_place = world
            .run_system_once_with(
                |(InRef(emitter), InRef(records), InRef(mesh)): (
                    InRef<Emitter>,
                    InRef<[SplatRecord]>,
                    InRef<(Entity, Handle<Mesh>)>,
                ),
                 mut meshes: ResMut<Assets<Mesh>>,
                 mut visibility: Query<&mut Visibility>| {
                    let colour = paragon_core::rendering::emitter::sim::Live::of(emitter).splat_colour;
                    let mut scratch = SplatScratch::default();
                    let mut first_writes = VertexWrites::default();
                    draw_splats(
                        records,
                        colour,
                        Some(mesh),
                        emitter,
                        &mut meshes,
                        &mut first_writes,
                        &mut scratch,
                        &mut visibility,
                    );
                    let mut second_writes = VertexWrites::default();
                    draw_splats(
                        records,
                        colour,
                        Some(mesh),
                        emitter,
                        &mut meshes,
                        &mut second_writes,
                        &mut scratch,
                        &mut visibility,
                    );
                    (first_writes.is_empty(), !second_writes.is_empty())
                },
                (&emitter, records.as_slice(), &mesh),
            )
            .unwrap();
        assert_eq!(in_place, (true, true));
    }
}
