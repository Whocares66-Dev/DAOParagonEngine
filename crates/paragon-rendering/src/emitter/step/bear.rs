//! Particle spawning within a step (`Update` 0x00553100-0x00553490; `ObjectNodeEmitterMesh::Update`
//! 0x00584451-0x005846B0), streaming unbound and shape-bound births with zero per-step heap allocations.

use super::super::birth::{birth, sample_shape};
use super::super::blueprint::{Emitter, NodeKind};
use super::super::particle::Particle;
use super::super::sim::{Lcg, Live, NodeFrame, Ribbon, WorldShape};
use super::super::spawn_count::{SpawnRates, compute_spawn_count, shape_share};
use super::Step;
use paragon_math::math::Vec3;

/// A sprite or mesh emitter's most particles: its index buffer's 256 quads (0x00552AFE).
pub(super) const MOST_PARTICLES: usize = 256;

/// A ribbon's most: a ring of 256 whose spawn is dropped when the next slot is its tail (0x00584AC9).
pub(super) const MOST_LINKED: usize = 255;

/// Shared per-step birth context computed once outside the particle spawn loop.
struct BirthContext<'a> {
    kind: NodeKind,
    emitter: &'a Emitter,
    live: &'a Live,
    step: &'a Step<'a>,
    now: NodeFrame,
    x_axis: Vec3,
    y_axis: Vec3,
    aim: Option<Vec3>,
    inherited: Vec3,
}

impl BirthContext<'_> {
    fn spawn_into(&self, particles: &mut Vec<Particle>, at: Vec3, placed: Option<(Vec3, Vec3)>, random: &mut Lcg) {
        let mut p = birth(
            self.emitter,
            self.live,
            at,
            placed,
            self.now,
            self.x_axis,
            self.y_axis,
            self.kind == NodeKind::Ribbon,
            self.aim,
            self.inherited,
            &self.step.frame.eye,
            random,
        );
        if self.kind == NodeKind::Mesh {
            // A mesh particle's roll axis, turned by the node at its birth (`InitRoll` 0x005AC9A0).
            p.axes.a = self
                .now
                .orientation
                .rotate(Vec3::from_array(self.emitter.mesh_roll_axis));
        }
        particles.push(p);
    }
}

/// The step's births (0x00553100-0x00553490; the mesh emitter's 0x00584451-0x005846B0, its `SpawnParticle`
/// 0x00583DC0).
pub(super) fn bear(
    kind: NodeKind,
    emitter: &Emitter,
    live: &Live,
    particles: &mut Vec<Particle>,
    carry: &mut f32,
    armed: &mut bool,
    ribbon: &mut Option<Ribbon>,
    shapes: &[WorldShape],
    shares: &mut [f32],
    step: &Step,
    random: &mut Lcg,
) {
    let now = step.frame.node;
    let (from, to) = (step.before.matrix.translation(), now.matrix.translation());
    let count = compute_spawn_count(
        &SpawnRates {
            emit_type: emitter.emit_type(),
            per_metre: emitter.birth_rate_per_meter,
            birth_rate: live.birth_rate,
            birth_rate_range: live.birth_rate_range,
        },
        carry,
        armed,
        to - from,
        step.dt,
        random,
    );
    // The exe's loops read the count unsigned (0x00553472): a negative one bears until the emitter is full, the
    // births past that dropped at once rather than the exe's four billion.
    let unbounded = count < 0;
    let count = count as u32;
    let attachment = emitter
        .attachment
        .filter(|_| emitter.spawn_volume.is_none() && !shapes.is_empty());
    let is_ribbon = kind == NodeKind::Ribbon;
    let most = if is_ribbon { MOST_LINKED } else { MOST_PARTICLES };
    // The carrying frame's velocity over `g_graphics->frameSeconds` (AgeMapKey.cpp:767-773): real render seconds
    // rather than animation substep `step.dt`, guarded against a zero frame step.
    let inherited = if emitter.inherit_velocity_instead_of_pos
        && emitter.particle_inheritance != 0
        && step.frame.real_seconds > 0.0
    {
        (step.frame.carrier.position - step.carrier_before.position).divide_scalar(step.frame.real_seconds)
    } else {
        Vec3::ZERO
    };
    let (x_axis, y_axis) = (now.orientation.x_axis(), now.orientation.y_axis());
    let ctx = BirthContext {
        kind,
        emitter,
        live,
        step,
        now,
        x_axis,
        y_axis,
        aim: step.frame.target.filter(|_| emitter.spawn_direction_tracks_target),
        inherited,
    };

    let Some(a) = attachment else {
        if count == 0 {
            return;
        }
        let total = u64::from(count);
        let add = (count as usize).min(most.saturating_sub(particles.len()));
        if add > 0 {
            particles.reserve(add);
        }
        let move_delta = to - from;
        let even_ribbon = is_ribbon && emitter.birth_rate_per_meter;
        for i in 0..count {
            let full = particles.len() >= most;
            if full && unbounded {
                count_ribbon_births(ribbon, emitter, total - u64::from(i));
                return;
            }
            let made = u64::from(i) + 1;
            // The place is drawn before the full test (slot 0x98 at 0x0055346D; the test is `SpawnParticle`'s,
            // 0x00552AFE), and a ribbon's UV counter moves on, so a dropped birth has taken both.
            let at = if even_ribbon {
                // A per-metre ribbon lays its joints evenly along the move, the last on its place.
                from + move_delta * (made as f32 / total as f32)
            } else {
                from + move_delta * random.unit()
            };
            count_ribbon_births(ribbon, emitter, 1);
            if full {
                continue;
            }
            ctx.spawn_into(particles, at, None, random);
        }
        return;
    };

    let total_volume: f32 = shapes.iter().map(|s| s.volume).sum();
    let fallback_normal = now.orientation.z_axis();
    let mut dropped_unbounded: u64 = 0;
    let mut stopped = false;
    for (shape, share) in shapes.iter().zip(shares.iter_mut()) {
        let (next_carry, whole) = shape_share(*share, count, shape.volume, total_volume);
        *share = next_carry;
        if stopped {
            dropped_unbounded += u64::from(whole);
            continue;
        }
        if whole == 0 {
            continue;
        }
        let add = (whole as usize).min(most.saturating_sub(particles.len()));
        if add > 0 {
            particles.reserve(add);
        }
        for j in 0..whole {
            let full = particles.len() >= most;
            if full && unbounded {
                stopped = true;
                dropped_unbounded += u64::from(whole - j);
                break;
            }
            let (p, n) = sample_shape(shape, a.surface, random);
            let placed = Some((p, if a.use_normal { n } else { fallback_normal }));
            count_ribbon_births(ribbon, emitter, 1);
            if full {
                continue;
            }
            ctx.spawn_into(particles, to, placed, random);
        }
    }
    if stopped {
        count_ribbon_births(ribbon, emitter, dropped_unbounded);
    }
}

/// A ribbon's UV counter moved on by `births` (0x00584AA6-0x00584AC3), modulo its UvDistributionSize.
fn count_ribbon_births(ribbon: &mut Option<Ribbon>, emitter: &Emitter, births: u64) {
    let size = i64::from(emitter.uv_distribution_size);
    if let Some(r) = ribbon.as_mut()
        && size > 0
    {
        r.uv_count = (r.uv_count + (births % size as u64) as i64).rem_euclid(size);
    }
}
