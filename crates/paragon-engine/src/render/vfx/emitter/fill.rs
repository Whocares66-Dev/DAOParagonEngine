//! An emitter's quads into its mesh: core decides them (`EmitterSim::fill`: the pools' grant, each quad's corners,
//! colours and axes), and this writes them as Bevy's vertices, with the facing the distortion's shader reads and the
//! bounds the transparent sort takes. The vertices are written over the mesh's own buffer while it holds enough quads
//! (`render::dynamic_mesh`), as the game fills its particle pool's one buffer each frame (#400).

use crate::render::dynamic_mesh::VertexWrites;
use crate::render::frame_space::srgb_to_linear_rgba;
use crate::render::material::{effects::ATTRIBUTE_VFX_BINORMAL, effects::ATTRIBUTE_VFX_FRAME};
use crate::vector::ToGlam;
use bevy::camera::primitives::Aabb;
use bevy::mesh::{Indices, MeshVertexAttribute, VertexAttributeValues};
use bevy::prelude::*;
use paragon_core::rendering::emitter::fill as rules;

/// The particle pools' budget, each frame (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570): core's, as a
/// resource.
#[derive(Resource, Default)]
pub(crate) struct QuadBudget(pub(crate) rules::QuadBudget);

impl QuadBudget {
    /// `Unlock` and `Reset`: the next frame's share.
    pub(crate) fn next_frame(&mut self) {
        self.0.next_frame();
    }
}

/// A quad's corners: P-A-B, P+A-B, P+A+B, P-A+B.
const CORNERS: usize = 4;

/// A quad's two triangles over its corners, as the fill indexes them.
const QUAD_TRIANGLES: [u32; 6] = [0, 1, 2, 2, 3, 0];

/// A corner of a quad the frame did not fill is at the origin with its three fellows, so its triangles have no area and
/// draw nothing.
const UNUSED_POSITION: [f32; 3] = [0.0; 3];
/// Its texture coordinates, frame and colour are zero (transparent).
const UNUSED_UV: [f32; 2] = [0.0; 2];
const UNUSED_FRAME: [f32; 2] = [0.0; 2];
const UNUSED_COLOUR: [f32; 4] = [0.0; 4];
/// Its normal, tangent and binormal are a new emitter's mesh's (start.rs `emitter_mesh`).
const UNUSED_NORMAL: [f32; 3] = [0.0, 0.0, 1.0];
const UNUSED_TANGENT: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const UNUSED_BINORMAL: [f32; 3] = [0.0, 1.0, 0.0];

/// The triangles of `quads` quads, each over its own four corners.
fn quad_indices(quads: usize) -> Vec<u32> {
    (0..quads as u32)
        .flat_map(|q| QUAD_TRIANGLES.map(|i| q * CORNERS as u32 + i))
        .collect()
}

/// The quads an emitter's mesh holds to draw `filled`, having held `held`: as many as before while they are enough, so
/// the mesh keeps its buffer; else the next power of two, so a growing emitter is given a new buffer a few times, not
/// each frame.
fn room_for(filled: usize, held: usize) -> usize {
    if filled <= held {
        held
    } else {
        filled.next_power_of_two()
    }
}

/// A quad's normal, tangent and binormal, for the distortion's vertex. A sprite's are the 68-byte vertex's as
/// `SetParticleVertexTangent` (0x005506B0) writes them: the particle's normal, axis A and axis B, raw (core's quad). A
/// ribbon's (whose 32-byte vertex has none) are made from its half-width and its joint's velocity.
fn facing(quad: &rules::Quad) -> (Vec3, Vec4, Vec3) {
    let (across, along) = (quad.across.glam(), quad.along.glam());
    if let Some(normal) = quad.normal {
        return (normal.glam(), across.extend(1.0), along);
    }
    // Across is u, along v; the facing their cross.
    let tangent = across.normalize_or(Vec3::X);
    let normal = tangent.cross(along).normalize_or(Vec3::Z);
    (normal, tangent.extend(1.0), tangent.cross(normal))
}

/// Double-buffered with the mesh's attributes so steady-state fills retain their capacity.
pub(crate) struct QuadScratch([(MeshVertexAttribute, VertexAttributeValues); 7]);

impl Default for QuadScratch {
    fn default() -> Self {
        Self([
            (Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new().into()),
            (Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new().into()),
            (ATTRIBUTE_VFX_FRAME, Vec::<[f32; 2]>::new().into()),
            (Mesh::ATTRIBUTE_COLOR, Vec::<[f32; 4]>::new().into()),
            (Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new().into()),
            (Mesh::ATTRIBUTE_TANGENT, Vec::<[f32; 4]>::new().into()),
            (ATTRIBUTE_VFX_BINORMAL, Vec::<[f32; 3]>::new().into()),
        ])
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

/// An emitter's quads written into its mesh, the quads it holds past them collapsed. Returns the quads' bounds and how
/// many were written, or none where there is nothing to draw: the bounds are the emitter's place for the transparent
/// sort, which orders emitters farthest first, per emitter (DAOLib EFFECTS.md, "Sorting"; #380).
pub(crate) fn write_quads(
    mesh: &Handle<Mesh>,
    quads: Vec<rules::Quad>,
    meshes: &mut Assets<Mesh>,
    writes: &mut VertexWrites,
    scratch: &mut QuadScratch,
) -> Option<(Aabb, usize)> {
    let held = meshes.get(mesh)?.count_vertices() / CORNERS;
    let n = quads.len();
    let room = room_for(n, held);
    let vertices = room * CORNERS;
    if n == 0 {
        return None;
    }
    let [positions, uvs, frames, colours, normals, tangents, binormals] = &mut scratch.0;
    let positions = clear_vec3(&mut positions.1);
    let uvs = clear_vec2(&mut uvs.1);
    let frames = clear_vec2(&mut frames.1);
    let colours = clear_vec4(&mut colours.1);
    let normals = clear_vec3(&mut normals.1);
    let tangents = clear_vec4(&mut tangents.1);
    let binormals = clear_vec3(&mut binormals.1);
    for quad in quads {
        let (normal, tangent, binormal) = facing(&quad);
        for v in quad.corners {
            let [u, across, frame, alternate] = v.texcoord;
            positions.push(v.at.to_array());
            uvs.push([u, across]);
            frames.push([frame, alternate]);
            colours.push(srgb_to_linear_rgba(Vec4::from_array(v.colour)).to_array());
            normals.push(normal.to_array());
            tangents.push(tangent.to_array());
            binormals.push(binormal.to_array());
        }
    }
    let bounds = bounds_of(positions)?;
    positions.resize(vertices, UNUSED_POSITION);
    uvs.resize(vertices, UNUSED_UV);
    frames.resize(vertices, UNUSED_FRAME);
    colours.resize(vertices, UNUSED_COLOUR);
    normals.resize(vertices, UNUSED_NORMAL);
    tangents.resize(vertices, UNUSED_TANGENT);
    binormals.resize(vertices, UNUSED_BINORMAL);
    // The triangles stay while the mesh holds the same quads: given only when it is given more.
    let indices = (room != held).then(|| Indices::U32(quad_indices(room)));
    writes.write_reusing(meshes, mesh, &mut scratch.0, indices);
    Some((bounds, n))
}

/// The box around some positions, in the mesh's own space (which is the level's): the centre Bevy sorts a transparent
/// mesh by, since the entity itself sits at the root's origin (`NoFrustumCulling` leaves `calculate_bounds` out).
fn bounds_of(positions: &[[f32; 3]]) -> Option<Aabb> {
    let (first, rest) = positions.split_first()?;
    let first = Vec3::from_array(*first);
    let (min, max) = rest.iter().fold((first, first), |(min, max), p| {
        let p = Vec3::from_array(*p);
        (min.min(p), max.max(p))
    });
    Some(Aabb::from_min_max(min, max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
    use paragon_core::rendering::emitter::fill::{Corner, Quad};

    #[test]
    fn written_particle_vertices_decode_signed_hdr_rgb_and_keep_alpha_bits() {
        let mut meshes = Assets::<Mesh>::default();
        let mesh = one_quad_mesh(&mut meshes);
        for (authored, expected) in [
            (
                [0.04045, 0.5, 1.5, 0.35],
                Vec3::new(0.000_861_431_5, 0.217_637_64, 2.440_061_6),
            ),
            (
                [-0.25, 0.5, 2.0, -0.0],
                Vec3::new(-0.047_366_142, 0.217_637_64, 4.594_793_3),
            ),
        ] {
            let mut quad = quad_at(Vec3::ZERO);
            for corner in &mut quad.corners {
                corner.colour = authored;
            }
            write_quads(
                &mesh,
                vec![quad],
                &mut meshes,
                &mut VertexWrites::default(),
                &mut QuadScratch::default(),
            )
            .unwrap();
            let Some(VertexAttributeValues::Float32x4(colours)) =
                meshes.get(&mesh).unwrap().attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                panic!("missing particle colours");
            };
            assert_eq!(colours.len(), CORNERS);
            for &colour in colours {
                let actual = Vec4::from_array(colour);
                assert!(actual.truncate().abs_diff_eq(expected, 5e-7), "{actual:?}");
                assert_eq!(actual.w.to_bits(), authored[3].to_bits());
            }
        }
    }

    /// A quad of half-size 1 about `at`, flat in x and y, white.
    fn quad_at(at: Vec3) -> Quad {
        let corner = |dx: f32, dy: f32, u: f32, v: f32| Corner {
            at: (at + Vec3::new(dx, dy, 0.0)).core(),
            texcoord: [u, v, 0.0, 0.0],
            colour: [1.0; 4],
        };
        Quad {
            corners: [
                corner(-1.0, -1.0, 0.0, 0.0),
                corner(1.0, -1.0, 0.0, 1.0),
                corner(1.0, 1.0, 1.0, 1.0),
                corner(-1.0, 1.0, 1.0, 0.0),
            ],
            across: paragon_core::math::Vec3::X,
            along: paragon_core::math::Vec3::Y,
            normal: Some(paragon_core::math::Vec3::Z),
        }
    }

    fn one_quad_mesh(meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        meshes.add(
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![UNUSED_POSITION; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![UNUSED_UV; 4])
                .with_inserted_attribute(ATTRIBUTE_VFX_FRAME, vec![UNUSED_FRAME; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![UNUSED_COLOUR; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![UNUSED_NORMAL; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![UNUSED_TANGENT; 4])
                .with_inserted_attribute(ATTRIBUTE_VFX_BINORMAL, vec![UNUSED_BINORMAL; 4])
                .with_inserted_indices(Indices::U32(quad_indices(1))),
        )
    }

    /// An emitter's mesh as it is made (start.rs `empty_mesh`: one quad) and written frame after frame with `counts`
    /// quads: whether each frame's write was made in place, and the mesh's positions, colours and indices after the
    /// last.
    fn frames_of(counts: &[usize]) -> (Vec<bool>, Vec<[f32; 3]>, Vec<[f32; 4]>, Vec<u32>) {
        let mut meshes = Assets::<Mesh>::default();
        let mesh = one_quad_mesh(&mut meshes);
        let mut in_place = Vec::new();
        let mut scratch = QuadScratch::default();
        for (i, &count) in counts.iter().enumerate() {
            let quads = (0..count)
                .map(|k| quad_at(Vec3::new(10.0 * (k + 1) as f32, i as f32, 0.0)))
                .collect();
            let mut writes = VertexWrites::default();
            write_quads(&mesh, quads, &mut meshes, &mut writes, &mut scratch).unwrap();
            in_place.push(!writes.is_empty());
        }
        let m = meshes.get(&mesh).unwrap();
        let positions = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
            _ => panic!("no positions"),
        };
        let colours = match m.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(v)) => v.clone(),
            _ => panic!("no colours"),
        };
        let indices = match m.indices() {
            Some(Indices::U32(v)) => v.clone(),
            _ => panic!("no indices"),
        };
        (in_place, positions, colours, indices)
    }

    /// The particle pool's buffer is made once and filled each frame (`ParticleVertexPool::Unlock` 0x00562500): an
    /// emitter whose quads fit the mesh it holds is written over that mesh's buffer, not given a new one, and grows by
    /// powers of two when they do not fit.
    #[test]
    fn an_emitters_quads_are_written_over_its_buffer_while_they_fit() {
        // One quad fits the new mesh's one; three grow it to four; two and four then fit; five grow it to eight.
        let (in_place, positions, _, indices) = frames_of(&[1, 3, 2, 4, 5, 1]);
        assert_eq!(in_place, [true, false, true, true, false, true]);
        assert_eq!(positions.len(), 8 * CORNERS);
        assert_eq!(indices, quad_indices(8));
    }

    /// The quads a frame leaves of the mesh's collapse to a point and are transparent, so the last frame's do not draw.
    #[test]
    fn the_quads_past_the_filled_ones_draw_nothing() {
        let (_, positions, colours, indices) = frames_of(&[4, 1]);
        assert_eq!(positions.len(), 4 * CORNERS);
        // The one quad of the second frame, about (10, 1, 0), its corner P-A-B.
        assert_eq!(positions[0], [9.0, 0.0, 0.0]);
        assert_eq!(&positions[CORNERS..], [UNUSED_POSITION; 3 * CORNERS]);
        assert_eq!(&colours[CORNERS..], [UNUSED_COLOUR; 3 * CORNERS]);
        assert_eq!(indices, quad_indices(4));
    }

    /// No quads, nothing written: the emitter is hidden for the frame.
    #[test]
    fn no_quads_write_nothing() {
        let mut meshes = Assets::<Mesh>::default();
        let mesh = meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
        assert!(
            write_quads(
                &mesh,
                Vec::new(),
                &mut meshes,
                &mut VertexWrites::default(),
                &mut QuadScratch::default()
            )
            .is_none()
        );
    }

    /// A sprite's quad carries its particle's axes to the distortion's vertex as stored; a ribbon's (no normal) are
    /// made from its half-width and its joint's velocity.
    #[test]
    fn a_quads_facing_is_its_particles_axes_or_a_ribbons_made_ones() {
        let sprite = quad_at(Vec3::ZERO);
        assert_eq!(facing(&sprite), (Vec3::Z, Vec4::new(1.0, 0.0, 0.0, 1.0), Vec3::Y));
        let ribbon = Quad {
            across: paragon_core::math::Vec3::new(2.0, 0.0, 0.0),
            normal: None,
            ..sprite
        };
        let (normal, tangent, binormal) = facing(&ribbon);
        assert_eq!(tangent, Vec4::new(1.0, 0.0, 0.0, 1.0));
        assert_eq!(normal, Vec3::Z);
        assert_eq!(binormal, Vec3::X.cross(Vec3::Z));
    }

    #[test]
    fn the_sort_centre_is_the_middle_of_the_quads() {
        assert!(bounds_of(&[]).is_none());
        let aabb = bounds_of(&[[0.0, 2.0, -1.0], [4.0, 0.0, 1.0], [2.0, 1.0, 0.0]]).unwrap();
        assert_eq!(Vec3::from(aabb.center), Vec3::new(2.0, 1.0, 0.0));
        assert_eq!(Vec3::from(aabb.half_extents), Vec3::new(2.0, 1.0, 1.0));
    }
}
