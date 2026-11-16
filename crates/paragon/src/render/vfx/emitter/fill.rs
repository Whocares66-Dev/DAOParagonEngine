//! An emitter's quads into its mesh: core's fill (`paragon_core::rendering::emitter::fill`, 0x00550860) gives each quad's corners,
//! and this writes them as Bevy's vertices, with the facing the distortion's shader reads and the bounds the transparent
//! sort takes. The vertices are written over the mesh's own buffer while it holds enough quads
//! (`render::dynamic_mesh`), as the game fills its particle pool's one buffer each frame (#400).

use crate::render::dynamic_mesh::VertexWrites;
use crate::render::material::{effects::ATTRIBUTE_VFX_BINORMAL, effects::ATTRIBUTE_VFX_FRAME};
use crate::render::vfx::emitter::EmitterSim;
use crate::vector::{ToCore, ToGlam};
use bevy::camera::primitives::Aabb;
use bevy::mesh::Indices;
use bevy::prelude::*;
use paragon_core::rendering::emitter::blueprint::Emitter;
use paragon_core::rendering::emitter::fill as rules;

/// The particle pools' budget, each frame (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570): core's, as a resource.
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

/// An emitter's quads (the fill, 0x00550860) written into its mesh, the quads it holds past them collapsed. Returns the
/// quads' bounds and how many were filled, or none where there is nothing to draw: the bounds are the emitter's place for
/// the transparent sort, which orders emitters farthest first, per emitter (DAOLib EFFECTS.md, "Sorting"; #380).
pub(crate) fn fill(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    emitter_at: Vec3,
    scale: f32,
    opacity: f32,
    tangents: bool,
    linked: rules::LinkedFill,
    budget: &mut QuadBudget,
    meshes: &mut Assets<Mesh>,
    writes: &mut VertexWrites,
) -> Option<(Aabb, usize)> {
    if sim.particles.is_empty() {
        return None;
    }
    let held = meshes.get(&sim.mesh)?.count_vertices() / CORNERS;
    let quads = rules::quads(
        &mut sim.sim,
        emitter,
        emitter_at.core(),
        scale,
        opacity,
        tangents,
        linked,
        &mut budget.0,
    )?;
    let n = quads.len();
    let room = room_for(n, held);
    let vertices = room * CORNERS;
    let (mut positions, mut uvs, mut frames, mut colours) = (
        Vec::with_capacity(vertices),
        Vec::with_capacity(vertices),
        Vec::with_capacity(vertices),
        Vec::with_capacity(vertices),
    );
    let (mut normals, mut tangents, mut binormals) = (
        Vec::with_capacity(vertices),
        Vec::with_capacity(vertices),
        Vec::with_capacity(vertices),
    );
    for quad in quads {
        let (normal, tangent, binormal) = facing(&quad);
        for v in quad.corners {
            let [u, across, frame, alternate] = v.texcoord;
            positions.push(v.at.to_array());
            uvs.push([u, across]);
            frames.push([frame, alternate]);
            colours.push(v.colour);
            normals.push(normal.to_array());
            tangents.push(tangent.to_array());
            binormals.push(binormal.to_array());
        }
    }
    let bounds = bounds_of(&positions)?;
    positions.resize(vertices, UNUSED_POSITION);
    uvs.resize(vertices, UNUSED_UV);
    frames.resize(vertices, UNUSED_FRAME);
    colours.resize(vertices, UNUSED_COLOUR);
    normals.resize(vertices, UNUSED_NORMAL);
    tangents.resize(vertices, UNUSED_TANGENT);
    binormals.resize(vertices, UNUSED_BINORMAL);
    // The triangles stay while the mesh holds the same quads: given only when it is given more.
    let indices = (room != held).then(|| Indices::U32(quad_indices(room)));
    writes.write(
        meshes,
        &sim.mesh,
        vec![
            (Mesh::ATTRIBUTE_POSITION, positions.into()),
            (Mesh::ATTRIBUTE_UV_0, uvs.into()),
            (ATTRIBUTE_VFX_FRAME, frames.into()),
            (Mesh::ATTRIBUTE_COLOR, colours.into()),
            (Mesh::ATTRIBUTE_NORMAL, normals.into()),
            (Mesh::ATTRIBUTE_TANGENT, tangents.into()),
            (ATTRIBUTE_VFX_BINORMAL, binormals.into()),
        ],
        indices,
    );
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
    use paragon_core::rendering::emitter::blueprint::AgeKey;
    use paragon_core::rendering::emitter::fill::{MOST_QUADS_A_DRAW, POOL_QUADS};
    use paragon_core::rendering::emitter::sim::Particle;
    use paragon_core::rendering::emitter::sim::life_share;

    use paragon_core::rendering::emitter::sim::Live;

    use crate::vector::ToCore;

    use bevy::asset::RenderAssetUsages;

    use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};

    /// A ribbon's fill let through: its emitter's opacity 1, its object seen, no time passed.
    const SHOWN: rules::LinkedFill = rules::LinkedFill {
        emitter_opacity: 1.0,
        seen: true,
        frame_delta: 0.0,
    };

    /// A physics emitter flat to its birth axes (A along x, B along y) with one age key: `colour`, scales A and B.
    fn physics_emitter(colour: [f32; 4], sa: f32, sb: f32) -> Emitter {
        Emitter {
            is_physics_emitter: true,
            orientation_behavior: 1,
            age_map_colour_multiplier: [1.0; 4],
            age_map_scale_x_multiplier: 1.0,
            age_map_scale_y_multiplier: 1.0,
            age_map: vec![AgeKey {
                life_elapsed: 0.0,
                scale_x: sa,
                scale_y: sb,
                colour,
            }],
            ..Emitter::default()
        }
    }

    fn particle(at: Vec3, size: f32, frame: f32) -> Particle {
        Particle {
            position: at.core(),
            velocity: paragon_core::math::Vec3::ZERO,
            body: paragon_core::math::Vec3::ZERO,
            age: 0.5,
            inv_life: 1.0,
            size,
            spin: 0.0,
            angle: 0.0,
            frame,
            axes: paragon_core::rendering::particle_orientation::WORLD_AXES,
        }
    }

    /// What the fill wrote: positions, uvs, frames (TEXCOORD0.zw) and colours, by vertex; None where it filled nothing.
    struct Filled {
        positions: Vec<[f32; 3]>,
        uvs: Vec<[f32; 2]>,
        frames: Vec<[f32; 2]>,
        colours: Vec<[f32; 4]>,
        normals: Vec<[f32; 3]>,
        tangents: Vec<[f32; 4]>,
        binormals: Vec<[f32; 3]>,
        indices: Vec<u32>,
    }

    fn fill_of(emitter: &Emitter, particles: Vec<Particle>, scale: f32, opacity: f32) -> Option<Filled> {
        fill_with(emitter, particles, scale, opacity, false, &mut QuadBudget::default())
    }

    /// The fill of a material with tangents or without, against a given budget.
    fn fill_with(
        emitter: &Emitter,
        particles: Vec<Particle>,
        scale: f32,
        opacity: f32,
        tangents: bool,
        budget: &mut QuadBudget,
    ) -> Option<Filled> {
        let mut meshes = Assets::<Mesh>::default();
        let mut sim = EmitterSim::bare(emitter);
        sim.live = Live::of(emitter);
        sim.mesh = meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
        sim.particles = particles;
        let mut writes = VertexWrites::default();
        let (_, quads) = fill(
            &mut sim,
            emitter,
            Vec3::ZERO,
            scale,
            opacity,
            tangents,
            SHOWN,
            budget,
            &mut meshes,
            &mut writes,
        )?;
        let mut filled = held(&meshes, &sim.mesh);
        filled.keep(quads);
        Some(filled)
    }

    /// Everything the mesh holds, the collapsed quads past the filled ones too.
    fn held(meshes: &Assets<Mesh>, handle: &Handle<Mesh>) -> Filled {
        let mesh = meshes.get(handle).unwrap();
        let read3 = |id| match mesh.attribute(id) {
            Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
            _ => panic!("no positions"),
        };
        let read2 = |id| match mesh.attribute(id) {
            Some(VertexAttributeValues::Float32x2(v)) => v.clone(),
            _ => panic!("no pairs"),
        };
        let colours = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(v)) => v.clone(),
            _ => panic!("no colours"),
        };
        Filled {
            positions: read3(Mesh::ATTRIBUTE_POSITION),
            uvs: read2(Mesh::ATTRIBUTE_UV_0),
            frames: read2(ATTRIBUTE_VFX_FRAME),
            colours,
            normals: read3(Mesh::ATTRIBUTE_NORMAL),
            tangents: match mesh.attribute(Mesh::ATTRIBUTE_TANGENT) {
                Some(VertexAttributeValues::Float32x4(v)) => v.clone(),
                _ => panic!("no tangents"),
            },
            binormals: read3(ATTRIBUTE_VFX_BINORMAL),
            indices: match mesh.indices() {
                Some(Indices::U32(v)) => v.clone(),
                _ => panic!("no indices"),
            },
        }
    }

    impl Filled {
        /// The first `quads` quads alone: what the fill drew.
        fn keep(&mut self, quads: usize) {
            let corners = quads * CORNERS;
            self.positions.truncate(corners);
            self.uvs.truncate(corners);
            self.frames.truncate(corners);
            self.colours.truncate(corners);
            self.normals.truncate(corners);
            self.tangents.truncate(corners);
            self.binormals.truncate(corners);
            self.indices.truncate(quads * QUAD_TRIANGLES.len());
        }
    }

    /// An emitter's mesh as it is made (start.rs `empty_mesh`: one quad) and filled frame after frame with `counts`
    /// particles: the writes made in place, by frame, and the mesh after the last.
    fn frames_of(counts: &[usize]) -> (Vec<bool>, Filled) {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let mut meshes = Assets::<Mesh>::default();
        let mut sim = EmitterSim::bare(&emitter);
        sim.live = Live::of(&emitter);
        sim.mesh = meshes.add(
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![UNUSED_POSITION; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![UNUSED_UV; 4])
                .with_inserted_attribute(ATTRIBUTE_VFX_FRAME, vec![UNUSED_FRAME; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![UNUSED_COLOUR; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![UNUSED_NORMAL; 4])
                .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![UNUSED_TANGENT; 4])
                .with_inserted_attribute(ATTRIBUTE_VFX_BINORMAL, vec![UNUSED_BINORMAL; 4])
                .with_inserted_indices(Indices::U32(quad_indices(1))),
        );
        let mut in_place = Vec::new();
        for (i, &count) in counts.iter().enumerate() {
            sim.particles = (0..count)
                .map(|k| particle(Vec3::new(10.0 * (k + 1) as f32, i as f32, 0.0), 1.0, 0.0))
                .collect();
            let mut writes = VertexWrites::default();
            fill(
                &mut sim,
                &emitter,
                Vec3::ZERO,
                1.0,
                1.0,
                false,
                SHOWN,
                &mut QuadBudget::default(),
                &mut meshes,
                &mut writes,
            )
            .unwrap();
            in_place.push(!writes.0.is_empty());
        }
        (in_place, held(&meshes, &sim.mesh))
    }

    /// The particle pool's buffer is made once and filled each frame (`ParticleVertexPool::Unlock` 0x00562500): an
    /// emitter whose quads fit the mesh it holds is written over that mesh's buffer, not given a new one, and grows by
    /// powers of two when they do not fit.
    #[test]
    fn an_emitters_quads_are_written_over_its_buffer_while_they_fit() {
        // One quad fits the new mesh's one; three grow it to four; two and four then fit; five grow it to eight.
        let (in_place, filled) = frames_of(&[1, 3, 2, 4, 5, 1]);
        assert_eq!(in_place, [true, false, true, true, false, true]);
        assert_eq!(filled.positions.len(), 8 * CORNERS);
        assert_eq!(filled.indices, quad_indices(8));
    }

    /// The quads a frame leaves of the mesh's collapse to a point and are transparent, so the last frame's do not draw.
    #[test]
    fn the_quads_past_the_filled_ones_draw_nothing() {
        let (_, filled) = frames_of(&[4, 1]);
        assert_eq!(filled.positions.len(), 4 * CORNERS);
        // The one particle of the second frame, at (10, 1, 0), its corner P-A-B.
        assert_eq!(filled.positions[0], [9.0, 0.0, 0.0]);
        assert_eq!(&filled.positions[CORNERS..], [UNUSED_POSITION; 3 * CORNERS]);
        assert_eq!(&filled.colours[CORNERS..], [UNUSED_COLOUR; 3 * CORNERS]);
        assert_eq!(filled.indices, quad_indices(4));
    }

    fn tangent_fill(emitter: &Emitter, particles: Vec<Particle>, scale: f32, opacity: f32) -> Option<Filled> {
        fill_with(emitter, particles, scale, opacity, true, &mut QuadBudget::default())
    }

    /// FillQuadsTangentVertex 0x00551990: no particles (GetParticleCount 0, 0x005519AF), nothing filled.
    #[test]
    fn fill_quads_tangent_vertex_fills_nothing_without_particles() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        assert!(tangent_fill(&emitter, Vec::new(), 1.0, 1.0).is_none());
    }

    /// FillQuadsTangentVertex 0x00551990: the quads are the 68-byte tangent pool's (g_particleTangentVertexPool, Allocate
    /// 0x00562570 at 0x00551A67), whose 5000 quads a refusal stops (0x00551A72) with nothing drawn.
    #[test]
    fn fill_quads_tangent_vertex_asks_the_tangent_pool() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let mut budget = QuadBudget::default();
        let one = vec![particle(Vec3::ZERO, 1.0, 0.0); 2];
        assert!(fill_with(&emitter, one, 1.0, 1.0, true, &mut budget).is_some());
        assert_eq!(budget.0.used, [0, 2]);
        // Fill the tangent pool to its end: the next ask is refused, the 32-byte pool's untouched.
        budget.0.used[1] = POOL_QUADS[1];
        let one = vec![particle(Vec3::ZERO, 1.0, 0.0)];
        assert!(fill_with(&emitter, one.clone(), 1.0, 1.0, true, &mut budget).is_none());
        assert!(fill_with(&emitter, one, 1.0, 1.0, false, &mut budget).is_some());
    }

    /// FillQuadsTangentVertex 0x00551990: one quad a particle, in the particles' order (0x00551F07-0x00551F1A), six indices
    /// each, and the emitter filled (+0x50C, 0x00551F20).
    #[test]
    fn fill_quads_tangent_vertex_writes_a_quad_a_particle_in_order() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let particles = vec![
            particle(Vec3::new(10.0, 0.0, 0.0), 1.0, 0.0),
            particle(Vec3::new(20.0, 0.0, 0.0), 1.0, 0.0),
            particle(Vec3::new(30.0, 0.0, 0.0), 1.0, 0.0),
        ];
        let filled = tangent_fill(&emitter, particles, 1.0, 1.0).unwrap();
        assert_eq!(filled.positions.len(), 12);
        assert_eq!(filled.indices.len(), 18);
        let firsts: Vec<f32> = filled.positions.chunks(4).map(|q| q[0][0]).collect();
        assert_eq!(firsts, [9.0, 19.0, 29.0]);
    }

    /// FillQuadsTangentVertex 0x00551990, 0x00551B65-0x00551BA2: the life share the age map is read at is 0 for an inverse
    /// life of -1, 1 for a negative age or a share past 1, else age x inverse life.
    #[test]
    fn fill_quads_tangent_vertex_reads_the_age_map_at_the_life_share() {
        let mut emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let key = |t: f32, alpha: f32| AgeKey {
            life_elapsed: t,
            scale_x: 1.0,
            scale_y: 1.0,
            colour: [1.0, 1.0, 1.0, alpha],
        };
        emitter.age_map = vec![key(0.0, 0.0), key(1.0, 1.0)];
        let alpha = |age: f32, inv_life: f32| {
            let p = Particle {
                age,
                inv_life,
                ..particle(Vec3::ZERO, 1.0, 0.0)
            };
            tangent_fill(&emitter, vec![p], 1.0, 1.0).unwrap().colours[0][3]
        };
        assert_eq!(alpha(5.0, -1.0), 0.0);
        assert_eq!(alpha(-0.5, 1.0), 1.0);
        assert_eq!(alpha(3.0, 0.5), 1.0);
        assert_eq!(alpha(0.25, 2.0), 0.5);
    }

    /// FillQuadsTangentVertex 0x00551990: the age map's colour times the live multiplier (EvaluateAgeMap 0x005607C0 given
    /// +0x39C), its alpha times the opacity (0x00551BF4), clamped to 0..1 (Saturate 0x0053DD70, 0x00551C07).
    #[test]
    fn fill_quads_tangent_vertex_colours_by_the_age_map_and_opacity() {
        let mut emitter = physics_emitter([0.5, 4.0, 1.0, 0.5], 1.0, 1.0);
        emitter.age_map_colour_multiplier = [2.0, 0.5, 0.25, 1.0];
        let filled = tangent_fill(&emitter, vec![particle(Vec3::ZERO, 1.0, 0.0)], 1.0, 0.5).unwrap();
        assert_eq!(filled.colours, [[1.0, 1.0, 0.25, 0.25]; 4]);
        // Alpha clamped after the opacity: 4 x 0.5 is 2, drawn 1.
        let emitter = physics_emitter([1.0, 1.0, 1.0, 4.0], 1.0, 1.0);
        let filled = tangent_fill(&emitter, vec![particle(Vec3::ZERO, 1.0, 0.0)], 1.0, 0.5).unwrap();
        assert_eq!(filled.colours[0][3], 1.0);
    }

    /// FillQuadsTangentVertex 0x00551990, 0x00551C7A-0x00551CF0: a half-extent is the age map's scale times the live scale
    /// (+0x3AC, +0x3B0) along the particle's axis, the object's scale not taken.
    #[test]
    fn fill_quads_tangent_vertex_half_extents_take_no_object_scale() {
        let mut emitter = physics_emitter([1.0; 4], 2.0, 3.0);
        emitter.age_map_scale_x_multiplier = 2.0;
        let at = Vec3::new(10.0, 0.0, 0.0);
        let filled = tangent_fill(&emitter, vec![particle(at, 0.5, 0.0)], 2.0, 1.0).unwrap();
        // A = 2 x 2 x 0.5 along x, B = 3 x 1 x 0.5 along y; the object's 2 not taken.
        assert_eq!(
            filled.positions,
            [[8.0, -1.5, 0.0], [12.0, -1.5, 0.0], [12.0, 1.5, 0.0], [8.0, 1.5, 0.0]]
        );
    }

    /// FillQuadsTangentVertex 0x00551990, 0x00551D41-0x00551E93: corners P-A-B, P+A-B, P+A+B, P-A+B with uvs (0,0), (0,1),
    /// (1,1), (1,0) (0x00551AF4-0x00551B45).
    #[test]
    fn fill_quads_tangent_vertex_corners_and_uvs() {
        let emitter = physics_emitter([1.0; 4], 1.0, 2.0);
        let filled = tangent_fill(&emitter, vec![particle(Vec3::ZERO, 1.0, 0.0)], 1.0, 1.0).unwrap();
        assert_eq!(
            filled.positions,
            [[-1.0, -2.0, 0.0], [1.0, -2.0, 0.0], [1.0, 2.0, 0.0], [-1.0, 2.0, 0.0]]
        );
        assert_eq!(filled.uvs, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
    }

    /// FillQuadsTangentVertex 0x00551990: TEXCOORD0.z is the frame (+0x30, 0x00551D01) and .w 1.0 (0x00551B04-0x00551B37).
    #[test]
    fn fill_quads_tangent_vertex_writes_the_frame_and_one() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let filled = tangent_fill(&emitter, vec![particle(Vec3::ZERO, 1.0, 3.0)], 1.0, 1.0).unwrap();
        assert_eq!(filled.frames, [[3.0, 1.0]; 4]);
    }

    /// A tangent fill of one particle with axes A, B and normal as given, its half-sizes 3 and 4.
    fn axes_fill(a: Vec3, b: Vec3, normal: Vec3) -> Filled {
        let emitter = physics_emitter([1.0; 4], 3.0, 4.0);
        let mut p = particle(Vec3::ZERO, 1.0, 0.0);
        p.axes = paragon_core::rendering::particle_orientation::Axes {
            a: a.core(),
            b: b.core(),
            normal: normal.core(),
        };
        tangent_fill(&emitter, vec![p], 1.0, 1.0).unwrap()
    }

    /// SetParticleVertexTangent 0x005506B0 (0x0055070F-0x00550731): each of the four vertices' NORMAL is the particle's
    /// normal (+0x60) as stored, not made unit and not A x B, the fill handing the same one to all four calls.
    #[test]
    fn set_particle_vertex_tangent_writes_the_particles_normal_as_stored() {
        let filled = axes_fill(Vec3::X, Vec3::Y, Vec3::new(0.0, 0.0, -5.0));
        assert_eq!(filled.normals, [[0.0, 0.0, -5.0]; 4]);
        let filled = axes_fill(Vec3::X, Vec3::Y, Vec3::ZERO);
        assert_eq!(filled.normals, [[0.0; 3]; 4], "a zero normal stays zero");
    }

    /// SetParticleVertexTangent 0x005506B0 (0x00550734-0x00550756): each vertex's BINORMAL is axis B (+0x50) as stored,
    /// not rebuilt from the normal and tangent, nor scaled by the half-size.
    #[test]
    fn set_particle_vertex_tangent_writes_axis_b_as_the_binormal() {
        let filled = axes_fill(Vec3::new(2.0, 0.0, 0.0), Vec3::new(1.0, 3.0, 0.0), Vec3::Z);
        assert_eq!(filled.binormals, [[1.0, 3.0, 0.0]; 4]);
    }

    /// SetParticleVertexTangent 0x005506B0 (0x00550759-0x00550777): each vertex's TANGENT is axis A (+0x40) as stored,
    /// not scaled by the half-size the corners take.
    #[test]
    fn set_particle_vertex_tangent_writes_axis_a_as_the_tangent() {
        let filled = axes_fill(Vec3::new(0.0, 2.0, 0.0), Vec3::Z, Vec3::X);
        for t in filled.tangents {
            assert_eq!(t[..3], [0.0, 2.0, 0.0]);
        }
    }

    /// FillQuadsStandardVertex 0x00551450: no particles (GetParticleCount 0, 0x0055146F), nothing filled.
    #[test]
    fn fill_quads_standard_vertex_fills_nothing_without_particles() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        assert!(fill_of(&emitter, Vec::new(), 1.0, 1.0).is_none());
    }

    /// FillQuadsStandardVertex 0x00551450, 0x00551623-0x00551658: the life share is 0 for an inverse life of -1, 1 for a
    /// negative age or a share past 1, else age x inverse life.
    #[test]
    fn fill_quads_standard_vertex_takes_the_life_share() {
        let with = |age: f32, inv_life: f32| Particle {
            age,
            inv_life,
            ..particle(Vec3::ZERO, 1.0, 0.0)
        };
        assert_eq!(life_share(&with(5.0, -1.0)), 0.0);
        assert_eq!(life_share(&with(-0.5, 1.0)), 1.0);
        assert_eq!(life_share(&with(3.0, 0.5)), 1.0);
        assert_eq!(life_share(&with(0.25, 2.0)), 0.5);
    }

    /// FillQuadsStandardVertex 0x00551450: the age map's colour times the live multiplier, its alpha times the opacity
    /// (0x005516AB), clamped to 0..1 (Saturate 0x0053DD70).
    #[test]
    fn fill_quads_standard_vertex_colours_by_the_age_map_and_opacity() {
        let mut emitter = physics_emitter([0.5, 4.0, 1.0, 0.5], 1.0, 1.0);
        emitter.age_map_colour_multiplier = [2.0, 0.5, 0.25, 1.0];
        let filled = fill_of(&emitter, vec![particle(Vec3::ZERO, 1.0, 0.0)], 1.0, 0.5).unwrap();
        for c in filled.colours {
            assert_eq!(c, [1.0, 1.0, 0.25, 0.25]);
        }
    }

    /// FillQuadsStandardVertex 0x00551450, 0x00551711-0x0055177E: a half-extent is the age map's scale times the live
    /// scale and the size, then the object's scale twice; corners P -/+ A -/+ B with uvs (0,0), (0,1), (1,1), (1,0)
    /// (0x005517CB-0x005518A7).
    #[test]
    fn fill_quads_standard_vertex_corners_take_the_scale_twice() {
        let emitter = physics_emitter([1.0; 4], 2.0, 3.0);
        let at = Vec3::new(10.0, 0.0, 0.0);
        let filled = fill_of(&emitter, vec![particle(at, 0.5, 0.0)], 2.0, 1.0).unwrap();
        // A = 2 x 0.5 x 4 along x, B = 3 x 0.5 x 4 along y.
        assert_eq!(
            filled.positions,
            [[6.0, -6.0, 0.0], [14.0, -6.0, 0.0], [14.0, 6.0, 0.0], [6.0, 6.0, 0.0]]
        );
        assert_eq!(filled.uvs, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
    }

    /// FillQuadsStandardVertex 0x00551450: TEXCOORD0.z is the frame (+0x30, 0x005517B9) and .w the landed byte (+0x75,
    /// 0x00551600), 0 for a particle not landed; a landed one is removed before the fill (0x00552491).
    #[test]
    fn fill_quads_standard_vertex_writes_the_frame_and_the_landed_byte() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let filled = fill_of(&emitter, vec![particle(Vec3::ZERO, 1.0, 3.0)], 1.0, 1.0).unwrap();
        assert_eq!(filled.frames, [[3.0, 0.0]; 4]);
    }

    /// FillQuadsStandardVertex 0x00551450: a pool that refuses the quads (Allocate 0x00562570 null, 0x00551504) draws
    /// nothing this frame.
    #[test]
    fn fill_quads_standard_vertex_draws_nothing_when_the_pool_refuses() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let many = vec![particle(Vec3::ZERO, 1.0, 0.0); MOST_QUADS_A_DRAW as usize + 1];
        assert!(fill_of(&emitter, many, 1.0, 1.0).is_none());
    }

    #[test]
    fn the_sort_centre_is_the_middle_of_the_quads() {
        assert!(bounds_of(&[]).is_none());
        let aabb = bounds_of(&[[0.0, 2.0, -1.0], [4.0, 0.0, 1.0], [2.0, 1.0, 0.0]]).unwrap();
        assert_eq!(Vec3::from(aabb.center), Vec3::new(2.0, 1.0, 0.0));
        assert_eq!(Vec3::from(aabb.half_extents), Vec3::new(2.0, 1.0, 1.0));
    }

    /// `ObjectNodeEmitterSpriteLinked::Fill` 0x005850E0 through the mesh write: an unseen object's ribbon writes nothing
    /// and keeps its frame (0x00585141); seen, its frame moves by the frame delta times the frames a second over the
    /// cells (0x005851BF-0x005853F8) and every vertex written takes the moved frame.
    #[test]
    fn a_ribbons_fill_is_gated_by_its_object_and_writes_its_moved_frame() {
        let emitter = Emitter {
            link_particles_together: true,
            flipbook_type: 1,
            flipbook_frames_per_second: 8.0,
            flipbook_rows: 2,
            flipbook_columns: 2,
            ..physics_emitter([1.0; 4], 1.0, 1.0)
        };
        let mut meshes = Assets::<Mesh>::default();
        let mut sim = EmitterSim::bare(&emitter);
        sim.live = Live::of(&emitter);
        sim.mesh = meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
        sim.particles = vec![particle(Vec3::ZERO, 1.0, 0.0), particle(Vec3::X, 1.0, 0.0)];
        sim.ribbon = Some(paragon_core::rendering::emitter::sim::Ribbon {
            frame: 0.0,
            uv_count: -1,
        });
        let mut go = |sim: &mut EmitterSim, seen: bool| {
            fill(
                sim,
                &emitter,
                Vec3::ZERO,
                1.0,
                1.0,
                false,
                rules::LinkedFill {
                    emitter_opacity: 1.0,
                    seen,
                    frame_delta: 0.5,
                },
                &mut QuadBudget::default(),
                &mut meshes,
                &mut VertexWrites::default(),
            )
            .map(|(_, quads)| quads)
        };
        assert_eq!(go(&mut sim, false), None);
        assert_eq!(sim.ribbon.unwrap().frame, 0.0);
        assert_eq!(go(&mut sim, true), Some(2));
        assert_eq!(sim.ribbon.unwrap().frame, 1.0);
        let filled = held(&meshes, &sim.mesh);
        assert!(filled.frames[..2 * CORNERS].iter().all(|f| f[0] == 1.0));
    }
}
