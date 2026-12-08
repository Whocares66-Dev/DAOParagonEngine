//! Ribbon (linked sprite) quad generation (`ObjectNodeEmitterSpriteLinked::FillQuads` 0x005850E0).

use super::super::blueprint::Emitter;
use super::super::particle::{Particle, life_share};
use super::super::sim::EmitterSim;
use super::age_map::{Colour, evaluate_age_map, saturated, times, vertex_bytes};
use super::{Corner, Quad};
use paragon_math::math::Vec3;

/// What `ObjectNodeEmitterSpriteLinked::FillQuads` (0x005850E0) divides two joints' summed axes by
/// (`Vector3::DivideScalar` 0x004D47E0) before it makes the mean unit.
const JOINT_AXES: f32 = 2.0;

/// A ribbon's quads (0x005850E0): one between each pair of joints, oldest first, and one from the newest to the
/// emitter; the half-width each joint's axis B (two joints' halved by `Vector3::DivideScalar` 0x004D47E0 and made unit
/// by `Vector3::Normalized` 0x00451A30, the call at 0x005855E4) times the older's age-map ScaleY; u across (1 on +W), v
/// along, 0 to 1 over the ribbon or repeating every UvDistributionSize joints with the particles. As read, only the
/// oldest's colour is faded by the emitter and held to 0..1 (`Vector4f::Saturate` 0x0053DD70); the later ones are not,
/// so a channel past 0..1 wraps in its byte ([`vertex_bytes`]). The object's scale isn't applied.
pub fn ribbon_quads(sim: &EmitterSim, emitter: &Emitter, emitter_at: Vec3, opacity: f32) -> Vec<Quad> {
    ribbon_quads_capped(sim, emitter, emitter_at, opacity, sim.particles.len())
}

/// Builds at most `limit` ribbon quads while preserving the full ribbon's `count`-based UV progression and skipping
/// allocation/evaluation for truncated trailing joints.
pub(crate) fn ribbon_quads_capped(
    sim: &EmitterSim,
    emitter: &Emitter,
    emitter_at: Vec3,
    opacity: f32,
    limit: usize,
) -> Vec<Quad> {
    let live = &sim.live;
    let count = sim.particles.len();
    let take = limit.min(count);
    let Some(ribbon) = sim.ribbon else {
        return Vec::new();
    };
    if take == 0 {
        return Vec::new();
    }
    let n = i64::from(emitter.uv_distribution_size);
    let (d, mut k) = if n == 0 {
        (count as i64, 0)
    } else {
        (n, (ribbon.uv_count - (count as i64 % n) + n + 1).rem_euclid(n))
    };
    let sample = |p: &Particle| {
        // The linked fill's calls, 0x005852C4 and 0x00585675.
        let (colour, _, sy) = evaluate_age_map(&emitter.age_map, life_share(p));
        (vertex_bytes(times(colour, live.colour)), sy * live.scale_y * p.size)
    };
    let first = &sim.particles[0];
    let (raw, _, first_sy) = evaluate_age_map(&emitter.age_map, life_share(first));
    let mut sy = first_sy * live.scale_y * first.size;
    let [r, g, b, a] = times(raw, live.colour);
    let mut colour = vertex_bytes(saturated([r, g, b, a * opacity]));
    let mut w = first.axes.b * sy;
    let mut at = first.position;
    let mut u_prev = 0.0;
    let mut quads = Vec::with_capacity(take);
    for i in 0..take {
        let c = &sim.particles[i];
        let u0 = if n > 0 { k as f32 / d as f32 } else { u_prev };
        let u1 = (k + 1) as f32 / d as f32;
        u_prev = u1;
        let across = w;
        let corner = |at: Vec3, u: f32, v: f32, colour: Colour| Corner {
            at,
            texcoord: [u, v, ribbon.frame, 1.0],
            colour,
        };
        let v0 = corner(at + w, 1.0, u0, colour);
        let v1 = corner(at - w, 0.0, u0, colour);
        if let Some(next) = sim.particles.get(i + 1) {
            w = (c.axes.b + next.axes.b).divide_scalar(JOINT_AXES).normalized() * sy;
            at = next.position;
            (colour, sy) = sample(next);
        } else {
            w = c.axes.b * sy;
            at = emitter_at;
        }
        quads.push(Quad {
            corners: [v0, v1, corner(at - w, 0.0, u1, colour), corner(at + w, 1.0, u1, colour)],
            across,
            along: c.velocity,
            normal: None,
        });
        k = (k + 1) % d.max(1);
    }
    quads
}
