//! An emitter's quads (the fill, 0x00550860): each particle's colour and two scales from the age map, its axes by the
//! emitter's facing, and the particle pools' budget (`ParticleVertexPool`) the quads are asked of.

use crate::render::material::ATTRIBUTE_VFX_FRAME;
use crate::render::vfx::emitter::{EmitterSim, Particle, is_ribbon, life_share};
use bevy::camera::primitives::Aabb;
use bevy::mesh::Indices;
use bevy::prelude::*;
use daolib_sys::Emitter;

/// A particle pool's numbers (`ParticleVertexPool`, constructed at 0x0054FF1B and 0x0054FF59): the 32-byte vertices' quads
/// and the 68-byte's.
const POOL_QUADS: [u32; 2] = [0x3FFF, 5000];

/// The most quads one emitter asks of a pool (+0x40; a shared index buffer's 256).
const MOST_QUADS_A_DRAW: u32 = 0x100;

/// The particle pools' budget, each frame (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570).
#[derive(Resource)]
pub(crate) struct QuadBudget {
    /// This frame's share, from what the last frame asked.
    percentage: [u32; 2],
    requested: [u32; 2],
    used: [u32; 2],
}

impl Default for QuadBudget {
    fn default() -> Self {
        Self {
            percentage: [100; 2],
            requested: [0; 2],
            used: [0; 2],
        }
    }
}

impl QuadBudget {
    /// `Allocate`: an emitter's quads as granted, every ask counted, none past the pool's end or over the most a draw.
    fn allocate(&mut self, pool: usize, quads: u32) -> Option<u32> {
        if quads > MOST_QUADS_A_DRAW {
            return None;
        }
        self.requested[pool] += quads;
        let granted = (quads * self.percentage[pool] / 100).max(1);
        if self.used[pool] + granted > POOL_QUADS[pool] {
            return None;
        }
        self.used[pool] += granted;
        Some(granted)
    }

    /// `Unlock` and `Reset`: the next frame's share, a frame late, and the counts begun again.
    pub(crate) fn next_frame(&mut self) {
        for (pool, &capacity) in POOL_QUADS.iter().enumerate() {
            self.percentage[pool] = if self.requested[pool] > capacity {
                capacity * 100 / self.requested[pool]
            } else {
                100
            };
            self.requested[pool] = 0;
            self.used[pool] = 0;
        }
    }
}

/// `EvaluateAgeMap` (0x005607C0): the age map at a share of life, linear between keys, flat beyond the ends. The first key
/// whose time is past `t` (0x0056081A: `t < key.time`) is the upper one; none past `t` gives the last key (0x00560837),
/// and the first key past `t` gives key 0 (0x0056082D). Between two keys the factor is `(t - lower.time) * upper.inverse_gap`
/// (0x0056088E), unclamped, the inverse gap being the one `PrepareAgeMap` (0x00560620) stores in each key's +4 as
/// `1 / (key.time - previous.time)`, so it is computed here from the two keys, as the loader's own fill is; the file has no such field.
/// The callers apply the multipliers (the 0x005607C0 tail, 0x0056098A) where the keys are drawn.
pub(crate) fn evaluate_age_map(keys: &[daolib_sys::AgeKey], t: f32) -> (Vec4, f32, f32) {
    let value = |k: &daolib_sys::AgeKey| (Vec4::from_array(k.colour), k.scale_x, k.scale_y);
    let Some(first) = keys.first() else {
        // An empty map reads the game's all-zero default key (0x00560930, s_default 0x00C31BC4): clear and no size.
        return (Vec4::ZERO, 0.0, 0.0);
    };
    match keys.iter().position(|k| t < k.life_elapsed) {
        Some(0) => value(first),
        Some(upper) => {
            let (a, b) = (&keys[upper - 1], &keys[upper]);
            let inverse_gap = 1.0 / (b.life_elapsed - a.life_elapsed);
            let s = (t - a.life_elapsed) * inverse_gap;
            let (ca, xa, ya) = value(a);
            let (cb, xb, yb) = value(b);
            (
                cb * s + ca * (1.0 - s),
                xb * s + xa * (1.0 - s),
                yb * s + ya * (1.0 - s),
            )
        }
        None => value(&keys[keys.len() - 1]),
    }
}

/// A particle's axes A and B (+0x40, +0x50), as its birth and its steps left them (`InitOrientation` 0x0057C520,
/// `UpdateOrientation` 0x0057C7B0).
fn axes_of(p: &Particle) -> (Vec3, Vec3) {
    (Vec3::from_array(p.axes.a), Vec3::from_array(p.axes.b))
}

/// An emitter's quads (the fill, 0x00550860): each particle's colour and two scales from the age
/// map times the live multipliers and its size, its axes by the emitter's facing, corners
/// P -/+ A -/+ B; a ribbon's by its own fill. Returns the quads' bounds, or none where there is nothing to draw: the
/// emitter's place for the transparent sort, which orders emitters farthest first, per emitter (DAOLib EFFECTS.md,
/// "Sorting"; #380).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill(
    sim: &EmitterSim,
    emitter: &Emitter,
    emitter_at: Vec3,
    scale: f32,
    opacity: f32,
    tangents: bool,
    budget: &mut QuadBudget,
    meshes: &mut Assets<Mesh>,
) -> Option<Aabb> {
    if sim.particles.is_empty() {
        return None;
    }
    let mut mesh = meshes.get_mut(&sim.mesh)?;
    let mut quads = if is_ribbon(emitter) {
        ribbon_quads(sim, emitter, emitter_at, opacity)
    } else {
        sprite_quads(sim, emitter, scale, opacity, tangents)
    };
    // The pool's grant (0x00562570): the first so many particles; a refusal draws nothing this frame. A ribbon's are the
    // 32-byte pool's whatever its material (0x00585234).
    let pool = usize::from(tangents && !is_ribbon(emitter));
    let granted = budget.allocate(pool, quads.len() as u32)?;
    quads.truncate(granted as usize);
    let n = quads.len();
    let (mut positions, mut uvs, mut frames, mut colours) = (
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
    );
    let (mut normals, mut tangents) = (Vec::with_capacity(n * 4), Vec::with_capacity(n * 4));
    let mut indices = Vec::with_capacity(n * 6);
    for quad in quads {
        let base = positions.len() as u32;
        for v in quad {
            positions.push(v.at.to_array());
            uvs.push([v.texcoord.x, v.texcoord.y]);
            frames.push([v.texcoord.z, v.texcoord.w]);
            colours.push(v.colour.to_array());
            normals.push(v.normal.to_array());
            tangents.push(v.tangent.to_array());
        }
        indices.extend([base, base + 1, base + 2, base + 2, base + 3, base]);
    }
    let bounds = bounds_of(&positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(ATTRIBUTE_VFX_FRAME, frames);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    mesh.insert_indices(Indices::U32(indices));
    bounds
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

/// A vertex of the engine's 32-byte particle vertex: place, TEXCOORD0 (u, v, frame, alternate),
/// colour.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    texcoord: Vec4,
    colour: Vec4,
    /// The quad's facing and its u's way, for the distortion's vertex (the 68-byte vertex's normal
    /// and tangent; their contents in the exe aren't read).
    normal: Vec3,
    tangent: Vec4,
}

/// A sprite emitter's quads (0x00550860).
///
/// A material with tangents takes the 68-byte fill (0x00550D80): no object's scale, TEXCOORD0.w 1.0 (0x00550EEE), and each
/// vertex the particle's raw axes: TANGENT axis A (+0x40), BINORMAL axis B (+0x50), NORMAL the facing (+0x60).
fn sprite_quads(sim: &EmitterSim, emitter: &Emitter, scale: f32, opacity: f32, tangents: bool) -> Vec<[Corner; 4]> {
    let live = &sim.live;
    sim.particles
        .iter()
        .map(|p| {
            // The call at 0x00550A9F (0x00550FD9 for the tangent fill).
            let (colour, sa, sb) = evaluate_age_map(&emitter.age_map, life_share(p));
            let mut colour = colour * live.colour;
            colour.w *= opacity;
            let colour = colour.clamp(Vec4::ZERO, Vec4::ONE);
            // The object's scale twice, as read (0x00550B0A), for the 32-byte fill alone.
            let object = if tangents { 1.0 } else { scale * scale };
            let (sa, sb) = (sa * live.scale_x * p.size * object, sb * live.scale_y * p.size * object);
            let (axis_a, axis_b) = axes_of(p);
            let (a, b) = (axis_a * sa, axis_b * sb);
            let pc = p.position;
            let normal = axis_a.cross(axis_b).normalize_or(Vec3::Z);
            // Binormal is made in the vertex shader from the normal, the tangent and the tangent's w.
            let sign = if axis_a.cross(normal).dot(axis_b) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let tangent = axis_a.extend(sign);
            let alternate = if tangents { 1.0 } else { 0.0 };
            let corner = |at: Vec3, u: f32, v: f32| Corner {
                at,
                texcoord: Vec4::new(u, v, p.frame, alternate),
                colour,
                normal,
                tangent,
            };
            [
                corner(pc - a - b, 0.0, 0.0),
                corner(pc + a - b, 0.0, 1.0),
                corner(pc + a + b, 1.0, 1.0),
                corner(pc - a + b, 1.0, 0.0),
            ]
        })
        .collect()
}

/// A ribbon's quads (0x005850E0): one between each pair of joints, oldest first, and one from the
/// newest to the emitter; the half-width each joint's axis B (averaged and renormalised at a
/// joint) times the older's age-map ScaleY; u across (1 on +W), v along, 0 to 1 over the ribbon
/// or repeating every UvDistributionSize joints with the particles. As read, only the oldest's
/// colour is faded by the emitter and clamped; the later ones, which the engine leaves to wrap
/// in their bytes above 1, are clamped here (a departure: the wrap is a fault). The object's
/// scale isn't applied.
fn ribbon_quads(sim: &EmitterSim, emitter: &Emitter, emitter_at: Vec3, opacity: f32) -> Vec<[Corner; 4]> {
    let live = &sim.live;
    let count = sim.particles.len();
    let Some(ribbon) = sim.ribbon else {
        return Vec::new();
    };
    let n = i64::from(emitter.uv_distribution_size);
    let (d, mut k) = if n == 0 {
        (count as i64, 0)
    } else {
        (n, (ribbon.uv_count - (count as i64 % n) + n + 1).rem_euclid(n))
    };
    let sample = |p: &Particle| {
        // The linked fill's calls, 0x005852C4 and 0x00585675.
        let (colour, _, sy) = evaluate_age_map(&emitter.age_map, life_share(p));
        (
            (colour * live.colour).clamp(Vec4::ZERO, Vec4::ONE),
            sy * live.scale_y * p.size,
        )
    };
    let axis_b = |p: &Particle| axes_of(p).1;
    let first = &sim.particles[0];
    let (_, mut sy) = sample(first);
    let (raw, _, _) = evaluate_age_map(&emitter.age_map, life_share(first));
    let mut colour = raw * live.colour;
    colour.w *= opacity;
    colour = colour.clamp(Vec4::ZERO, Vec4::ONE);
    let mut w = axis_b(first) * sy;
    let mut at = first.position;
    let mut u_prev = 0.0;
    let mut quads = Vec::with_capacity(count);
    for i in 0..count {
        let c = &sim.particles[i];
        let u0 = if n > 0 { k as f32 / d as f32 } else { u_prev };
        let u1 = (k + 1) as f32 / d as f32;
        u_prev = u1;
        // Across is u, along v; the facing their cross.
        let tangent = w.normalize_or(Vec3::X);
        let normal = tangent.cross(c.velocity).normalize_or(Vec3::Z);
        let tangent = tangent.extend(1.0);
        let corner = |at: Vec3, u: f32, v: f32, colour: Vec4| Corner {
            at,
            texcoord: Vec4::new(u, v, ribbon.frame, 1.0),
            colour,
            normal,
            tangent,
        };
        let v0 = corner(at + w, 1.0, u0, colour);
        let v1 = corner(at - w, 0.0, u0, colour);
        if let Some(next) = sim.particles.get(i + 1) {
            w = ((axis_b(c) + axis_b(next)) / 2.0).normalize_or(Vec3::X) * sy;
            at = next.position;
            (colour, sy) = sample(next);
        } else {
            w = axis_b(c) * sy;
            at = emitter_at;
        }
        quads.push([v0, v1, corner(at - w, 0.0, u1, colour), corner(at + w, 1.0, u1, colour)]);
        k = (k + 1) % d.max(1);
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::vfx::emitter::Live;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};

    /// A physics emitter flat to its birth axes (A along x, B along y) with one age key: `colour`, scales A and B.
    fn physics_emitter(colour: [f32; 4], sa: f32, sb: f32) -> Emitter {
        Emitter {
            is_physics_emitter: true,
            orientation_behavior: 1,
            age_map_colour_multiplier: [1.0; 4],
            age_map_scale_x_multiplier: 1.0,
            age_map_scale_y_multiplier: 1.0,
            age_map: vec![daolib_sys::AgeKey {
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
            position: at,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age: 0.5,
            inv_life: 1.0,
            size,
            spin: 0.0,
            angle: 0.0,
            frame,
            axes: paragon_core::particle_orientation::WORLD_AXES,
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
        fill(&sim, emitter, Vec3::ZERO, scale, opacity, tangents, budget, &mut meshes)?;
        let mesh = meshes.get(&sim.mesh).unwrap();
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
        Some(Filled {
            positions: read3(Mesh::ATTRIBUTE_POSITION),
            uvs: read2(Mesh::ATTRIBUTE_UV_0),
            frames: read2(ATTRIBUTE_VFX_FRAME),
            colours,
            normals: read3(Mesh::ATTRIBUTE_NORMAL),
            tangents: match mesh.attribute(Mesh::ATTRIBUTE_TANGENT) {
                Some(VertexAttributeValues::Float32x4(v)) => v.clone(),
                _ => panic!("no tangents"),
            },
            indices: match mesh.indices() {
                Some(Indices::U32(v)) => v.clone(),
                _ => panic!("no indices"),
            },
        })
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
        assert_eq!(budget.used, [0, 2]);
        // Fill the tangent pool to its end: the next ask is refused, the 32-byte pool's untouched.
        budget.used[1] = POOL_QUADS[1];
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
        let key = |t: f32, alpha: f32| daolib_sys::AgeKey {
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

    /// FillQuadsTangentVertex 0x00551990, 0x00551D21-0x00551D3C: each vertex carries the particle's axis A as its tangent
    /// and its facing (A x B) as its normal, the binormal B made from them in the shader.
    #[test]
    fn fill_quads_tangent_vertex_carries_the_particles_axes() {
        let emitter = physics_emitter([1.0; 4], 1.0, 1.0);
        let mut p = particle(Vec3::ZERO, 1.0, 0.0);
        p.axes = paragon_core::particle_orientation::Axes {
            a: Vec3::Y.to_array(),
            b: Vec3::Z.to_array(),
            normal: Vec3::Y.cross(Vec3::Z).to_array(),
        };
        let filled = tangent_fill(&emitter, vec![p], 1.0, 1.0).unwrap();
        for t in filled.tangents {
            assert_eq!(t[..3], [0.0, 1.0, 0.0]);
        }
        assert_eq!(filled.normals, [[1.0, 0.0, 0.0]; 4]);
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

    #[test]
    fn the_age_map_is_linear_and_flat_past_its_ends() {
        let key = |t: f32, s: f32, a: f32| daolib_sys::AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [1.0, 1.0, 1.0, a],
        };
        // The wisp's glow: transparent at birth, opaque at a tenth, gone at its death.
        let keys = [key(0.0, 0.6, 0.0), key(0.1, 0.56, 1.0), key(1.0, 0.2, 0.0)];
        assert_eq!(evaluate_age_map(&keys, 0.0).0.w, 0.0);
        assert!((evaluate_age_map(&keys, 0.05).0.w - 0.5).abs() < 1e-5);
        assert!((evaluate_age_map(&keys, 0.55).1 - 0.38).abs() < 1e-5);
        assert_eq!(evaluate_age_map(&keys, 2.0).1, 0.2);
    }

    /// `EvaluateAgeMap` 0x005607C0: the first key past `t` is the upper one (0x0056081A, `t < key.time`) and the factor is
    /// `(t - lower.time)` over the gap (0x0056088E), so keys at one time are passed over and the value at a key's own time
    /// is that key's.
    #[test]
    fn evaluate_age_map_takes_the_first_key_past_t() {
        let key = |t: f32, s: f32| daolib_sys::AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [1.0; 4],
        };
        let keys = [key(0.2, 1.0), key(0.5, 2.0), key(0.5, 4.0), key(1.0, 6.0)];
        // Before the first key: key 0 (0x0056082D).
        assert_eq!(evaluate_age_map(&keys, 0.1).1, 1.0);
        // At a duplicated time: the segment after both, from the second at 0.5 (s = 0).
        assert_eq!(evaluate_age_map(&keys, 0.5).1, 4.0);
        assert_eq!(evaluate_age_map(&keys, 0.75).1, 5.0);
        // Past the last: the last key (0x00560837).
        assert_eq!(evaluate_age_map(&keys, 1.0).1, 6.0);
    }

    /// An emitter with no age keys reads the game's all-zero default key (EvaluateAgeMap 0x005607C0): clear, no size.
    #[test]
    fn an_empty_age_map_is_the_zero_key() {
        assert_eq!(evaluate_age_map(&[], 0.5), (Vec4::ZERO, 0.0, 0.0));
    }

    /// The budget: over the pool, the next frame's share falls, at least a quad each; a refusal past its end.
    #[test]
    fn the_quad_budget_thins_a_frame_late() {
        let mut budget = QuadBudget::default();
        assert_eq!(budget.allocate(1, 257), None);
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        assert_eq!(budget.allocate(1, 256), None, "past the 5000 quads");
        budget.next_frame();
        assert_eq!(budget.percentage[1], 5000 * 100 / (256 * 20));
        assert_eq!(budget.allocate(1, 256), Some(256 * 97 / 100));
        assert_eq!(budget.allocate(1, 1), Some(1));
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100);
    }

    /// `Unlock` 0x00562500: asked past the pool (`JA` at 0x00562536), the share is size * 100 / asked, rounded down
    /// (0x00562543-0x00562548).
    #[test]
    fn unlock_over_the_pool_shares_its_size_over_the_asks_rounded_down() {
        let mut budget = QuadBudget::default();
        for _ in 0..65 {
            budget.allocate(0, 256);
        }
        budget.next_frame();
        assert_eq!(budget.percentage[0], POOL_QUADS[0] * 100 / (65 * 256));
        assert_eq!(budget.percentage[0], 98);
    }

    /// `Unlock` 0x00562538: asks up to the pool's size, exactly its size, or none at all, give the whole share.
    #[test]
    fn unlock_at_or_under_the_pool_gives_the_whole_share() {
        let mut budget = QuadBudget::default();
        for _ in 0..19 {
            budget.allocate(1, 256);
        }
        budget.allocate(1, POOL_QUADS[1] - 19 * 256);
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100, "exactly the pool");
        for _ in 0..20 {
            budget.allocate(1, 256);
        }
        budget.next_frame();
        assert!(budget.percentage[1] < 100);
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100, "a frame of no asks");
    }

    /// `Unlock` reads the whole frame's asks (+0x34), refused ones too, before `Reset` 0x00562560 clears them; the next
    /// frame's grants take the share, and its own asks alone make the share after it.
    #[test]
    fn unlock_counts_the_frames_refused_asks_and_reset_begins_them_again() {
        let mut budget = QuadBudget::default();
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        // Refused past the pool's end, but asked (Allocate adds the ask at 0x00562570 before its end test).
        assert_eq!(budget.allocate(1, 256), None);
        assert_eq!(budget.allocate(1, 256), None);
        // Over the most a draw: refused before it is counted.
        assert_eq!(budget.allocate(1, MOST_QUADS_A_DRAW + 1), None);
        assert_eq!(
            budget.percentage[1], 100,
            "this frame's grants keep the last frame's share"
        );
        budget.next_frame();
        assert_eq!(budget.percentage[1], POOL_QUADS[1] * 100 / (21 * 256));
        assert_eq!(budget.allocate(1, 100), Some(100 * budget.percentage[1] / 100));
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100, "the last frame's asks were begun again");
    }

    /// Each pool's share comes from its own size and asks.
    #[test]
    fn unlock_shares_each_pool_by_its_own_asks() {
        let mut budget = QuadBudget::default();
        for _ in 0..21 {
            budget.allocate(1, 256);
            budget.allocate(0, 256);
        }
        budget.next_frame();
        assert_eq!(budget.percentage[0], 100, "21 * 256 is within 0x3FFF");
        assert_eq!(budget.percentage[1], POOL_QUADS[1] * 100 / (21 * 256));
    }

    /// `Reset` 0x00562560 zeroes the used quads (+0x44, 0x00562562): a pool spent to its end grants from its start again.
    /// The pool is spent by its used count, not by a refused ask: `Allocate` (0x00562570) counts every ask before it tests
    /// the pool's end, so a refused one would lower the next frame's share.
    #[test]
    fn reset_lets_a_spent_pool_grant_its_whole_size_again() {
        let mut budget = QuadBudget::default();
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        let rest = POOL_QUADS[1] - 19 * 256;
        assert_eq!(budget.allocate(1, rest), Some(rest));
        assert_eq!(budget.used[1], POOL_QUADS[1], "the pool is spent");
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100);
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        assert_eq!(budget.allocate(1, rest), Some(rest));
        assert_eq!(budget.allocate(1, 1), None);
    }

    /// `Reset` zeroes the asked quads (+0x34, 0x00562565): the share after the next frame is from that frame's asks alone.
    #[test]
    fn reset_makes_the_next_share_from_the_next_frames_asks_alone() {
        let mut budget = QuadBudget::default();
        for _ in 0..20 {
            budget.allocate(1, 256);
        }
        budget.next_frame();
        assert!(budget.percentage[1] < 100);
        // 4000 asked: within the pool alone, past it were the last frame's 5120 still counted.
        for _ in 0..40 {
            budget.allocate(1, 100);
        }
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100);
    }

    /// `Reset` leaves the share (+0x38): the grants after it take the share `Unlock` set.
    #[test]
    fn reset_keeps_the_share_unlock_set() {
        let mut budget = QuadBudget::default();
        for _ in 0..20 {
            budget.allocate(1, 256);
        }
        budget.next_frame();
        let share = POOL_QUADS[1] * 100 / (20 * 256);
        assert_eq!(budget.percentage[1], share);
        assert_eq!(budget.allocate(1, 100), Some(100 * share / 100));
        assert_eq!(budget.allocate(1, 200), Some(200 * share / 100));
    }

    /// A newborn particle at `at`, moving with `velocity`, its angle `angle` and its node's turned unit x and y `axes`
    /// (their cross the node's z), held in its A and B until InitOrientation sets them.
    fn newborn(at: Vec3, velocity: Vec3, angle: f32, axes: (Vec3, Vec3)) -> Particle {
        Particle {
            position: at,
            velocity,
            body: velocity,
            age: 0.0,
            inv_life: 1.0,
            size: 1.0,
            spin: 0.0,
            angle,
            frame: 0.0,
            axes: paragon_core::particle_orientation::Axes {
                a: axes.0.to_array(),
                b: axes.1.to_array(),
                normal: axes.0.cross(axes.1).to_array(),
            },
        }
    }

    /// The camera in the level's space: its place, forward, up and right.
    struct Eye {
        at: Vec3,
        forward: Vec3,
        up: Vec3,
        right: Vec3,
    }

    /// The A and B InitOrientation (0x0057C520) gives the newborn `p` by the emitter's facing.
    fn axes_of(emitter: &Emitter, p: &Particle, eye: &Eye) -> (Vec3, Vec3) {
        let eye = paragon_core::particle_orientation::Eye {
            at: eye.at.to_array(),
            forward: eye.forward.to_array(),
            up: eye.up.to_array(),
            right: eye.right.to_array(),
        };
        let node = [p.axes.a, p.axes.b, p.axes.normal];
        let mut axes = p.axes;
        paragon_core::particle_orientation::sprite_particle_init_orientation(
            emitter.orientation_behavior,
            &eye,
            p.position.to_array(),
            p.velocity.to_array(),
            node,
            p.angle,
            &mut axes,
        );
        (Vec3::from_array(axes.a), Vec3::from_array(axes.b))
    }

    fn facing(orientation_behavior: u32) -> Emitter {
        Emitter {
            life: 1.0,
            orientation_behavior,
            ..Default::default()
        }
    }

    /// An eye at (1, -5, 2) looking along +y, up +z, right +x.
    fn birth_eye() -> Eye {
        Eye {
            at: Vec3::new(1.0, -5.0, 2.0),
            forward: Vec3::Y,
            up: Vec3::Z,
            right: Vec3::X,
        }
    }

    /// `Vector3::RotateAboutAxis` (0x0053DFA0), as InitOrientation turns A and B (0x0057C761, 0x0057C77F).
    fn turned(v: Vec3, axis: Vec3, angle: f32) -> Vec3 {
        Vec3::from_array(paragon_core::math::angle::rotate_about_axis(
            v.to_array(),
            axis.to_array(),
            angle,
        ))
    }

    /// `Vector3::NormalizedPair` (0x0057BDF0): each of the two scaled to unit length.
    fn pair(a: Vec3, b: Vec3) -> (Vec3, Vec3) {
        (a.normalize(), b.normalize())
    }

    fn assert_near(got: Vec3, want: Vec3, what: &str) {
        assert!((got - want).length() < 1e-3, "{what}: {got} against {want}");
    }

    /// InitOrientation (0x0057C58E-0x0057C5DA), facing 0: A = -up (+0x20), B = right (+0x30), N = -forward (+0x10), A and
    /// B turned about N by the angle.
    #[test]
    fn a_screen_facing_newborn_is_minus_up_and_right_turned_about_minus_forward() {
        let e = birth_eye();
        let p = newborn(Vec3::new(3.0, 4.0, 5.0), Vec3::X, 0.7, (Vec3::ZERO, Vec3::ZERO));
        let (a, b) = axes_of(&facing(0), &p, &e);
        assert_near(a, turned(-e.up, -e.forward, 0.7), "A");
        assert_near(b, turned(e.right, -e.forward, 0.7), "B");
    }

    /// Facing 1 (0x0057C5DF-0x0057C61A): A, B and N the node's orientation's x, y and z axes, A and B turned about N.
    #[test]
    fn an_emitter_z_facing_newborn_takes_the_nodes_axes_turned_about_its_z() {
        // A node turned a quarter about +x: its x is +x, its y +z, its z -y.
        let (x, y, z) = (Vec3::X, Vec3::Z, Vec3::NEG_Y);
        let p = newborn(Vec3::ZERO, Vec3::X, 0.4, (x, y));
        let (a, b) = axes_of(&facing(1), &p, &birth_eye());
        assert_near(a, turned(x, z, 0.4), "A");
        assert_near(b, turned(y, z, 0.4), "B");
    }

    /// Facing 2 (0x0057C61F-0x0057C63C): the world's unit x and y, turned about its unit z.
    #[test]
    fn a_world_z_facing_newborn_is_the_worlds_x_and_y_turned_about_z() {
        let p = newborn(Vec3::ZERO, Vec3::X, -1.1, (Vec3::Y, Vec3::Z));
        let (a, b) = axes_of(&facing(2), &p, &birth_eye());
        assert_near(a, turned(Vec3::X, Vec3::Z, -1.1), "A");
        assert_near(b, turned(Vec3::Y, Vec3::Z, -1.1), "B");
    }

    /// Facing 3 (0x0057C641-0x0057C737): (A, B) = NormalizedPair(-v, (-v) x forward (+0x10)), N = A x B, A and B turned
    /// about N by the angle.
    #[test]
    fn a_velocity_facing_newborn_crosses_minus_its_velocity_with_the_forward() {
        let e = birth_eye();
        let v = Vec3::new(0.0, 0.0, 3.0);
        // Off the eye's line: the forward, not the way to the eye, is what is crossed.
        let p = newborn(Vec3::new(4.0, 2.0, 2.0), v, 0.6, (Vec3::ZERO, Vec3::ZERO));
        let (a0, b0) = pair(-v, (-v).cross(e.forward));
        let n = a0.cross(b0);
        let (a, b) = axes_of(&facing(3), &p, &e);
        assert_near(a, turned(a0, n, 0.6), "A");
        assert_near(b, turned(b0, n, 0.6), "B");
    }

    /// Facing 4 (0x0057C6B2-0x0057C737): (A, B) = NormalizedPair(-Z, (-Z) x (P - eye)), N = A x B, A and B turned about N.
    #[test]
    fn a_world_z_axis_newborn_crosses_minus_z_with_the_way_from_the_eye() {
        let e = birth_eye();
        let at = Vec3::new(4.0, 2.0, 2.0);
        let p = newborn(at, Vec3::X, 0.9, (Vec3::ZERO, Vec3::ZERO));
        let (a0, b0) = pair(Vec3::NEG_Z, Vec3::NEG_Z.cross(at - e.at));
        let n = a0.cross(b0);
        let (a, b) = axes_of(&facing(4), &p, &e);
        assert_near(a, turned(a0, n, 0.9), "A");
        assert_near(b, turned(b0, n, 0.9), "B");
    }

    /// The turn is skipped only for an angle of exactly 0 (`TEST AH, 0x44` / `JNP` at 0x0057C748): a NaN turns, and
    /// RotateAboutAxis by a NaN is NaN.
    #[test]
    fn a_nan_angle_turns_the_axes() {
        let p = newborn(Vec3::ZERO, Vec3::X, f32::NAN, (Vec3::X, Vec3::Y));
        let (a, b) = axes_of(&facing(2), &p, &birth_eye());
        assert!(
            Vec3::from_array(paragon_core::math::angle::rotate_about_axis(
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                f32::NAN
            ))
            .is_nan()
        );
        assert!(a.is_nan() && b.is_nan(), "{a} {b}");
    }

    /// An angle of exactly 0 leaves the facing's A and B (0x0057C74B).
    #[test]
    fn a_zero_angle_leaves_the_facings_axes() {
        let e = birth_eye();
        let p = newborn(Vec3::ZERO, Vec3::X, 0.0, (Vec3::X, Vec3::Z));
        assert_eq!(axes_of(&facing(2), &p, &e), (Vec3::X, Vec3::Y));
        assert_eq!(axes_of(&facing(1), &p, &e), (Vec3::X, Vec3::Z));
        assert_eq!(axes_of(&facing(0), &p, &e), (-e.up, e.right));
    }
}
