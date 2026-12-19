//! Living-particle aging, culling, motion, and orientation stepping (`UpdateParticles` 0x005528E0, 0x005523E0,
//! 0x00584C20, 0x00584FC0).

use super::super::blueprint::{Emitter, NodeKind};
use super::super::orientation::{spread_axes, sprite_particle_update_orientation};
use super::super::particle::{Particle, Pull, apply_movement_spread, mesh_spread_axes};
use super::super::physics::{actor_radius_scale, step_body};
use super::super::sim::{Lcg, Live, ParticleScene};
use super::Step;
use paragon_math::math::Vec3;

/// The least step a particle is carried with its emitter's frame over (the float 1e-6 at 0x00AFA63C, 0x0057BF55).
const LEAST_CARRIED_STEP: f32 = 1e-6;

/// Stack-first buffer for physics particle landing positions within a single step, avoiding per-frame heap allocations
/// for typical frames while spilling cleanly if more than 8 particles land in one step.
pub(super) struct Landed {
    inline: [Vec3; 8],
    len: usize,
    overflow: Vec<Vec3>,
}

impl Landed {
    pub(super) fn new() -> Self {
        Self {
            inline: [Vec3::ZERO; 8],
            len: 0,
            overflow: Vec::new(),
        }
    }

    fn push(&mut self, at: Vec3) {
        if self.len < self.inline.len() {
            self.inline[self.len] = at;
            self.len += 1;
        } else {
            self.overflow.push(at);
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.inline[..self.len].iter().chain(self.overflow.iter()).copied()
    }
}

/// What every living particle of the step is moved by, gathered once for the step.
pub(super) struct Motion {
    kind: NodeKind,
    physics: bool,
    /// Carried with the carrying frame this step.
    carries: bool,
    /// The world-axis acceleration in the level, turned by the Object where it is object-space; a mesh emitter's is 0
    /// (its update never writes it, 0x00583F80).
    world_acceleration: Vec3,
    pull: Option<Pull>,
    /// The flipbook's advance this step: frames a second over rows times columns, unclamped, times the step's time for
    /// a sprite (0x0055290D-0x0055293A) and times the graphics' frame seconds for a mesh particle, whatever the step
    /// (`ObjectNodeEmitterMesh::Update` 0x00583F80: `FMUL [ECX+0x3C]` at 0x00584300, the divide at 0x00584315).
    flipbook: f32,
    radius_scale: f32,
}

impl Motion {
    pub(super) fn of(kind: NodeKind, tangents: bool, emitter: &Emitter, live: &Live, step: &Step) -> Self {
        let frame = step.frame;
        let physics = emitter.is_physics_emitter;
        let inherits = emitter.particle_inheritance != 0 && !emitter.inherit_velocity_instead_of_pos;
        let world_acceleration = match kind {
            NodeKind::Mesh => Vec3::ZERO,
            _ if emitter.object_space_acceleration => frame.orientation.rotate(live.world_acceleration),
            _ => live.world_acceleration,
        };
        let flipbook = if emitter.flipbook_type != 0 {
            let seconds = if kind == NodeKind::Mesh {
                frame.real_seconds
            } else {
                step.dt
            };
            emitter.flipbook_frames_per_second * seconds
                / emitter.flipbook_rows.wrapping_mul(emitter.flipbook_columns) as f32
        } else {
            0.0
        };
        Self {
            kind,
            physics,
            // A physics particle is not carried: its body is the physics scene's (0x005523E0 calls no 0x0057BF30).
            carries: inherits && !physics && step.dt > LEAST_CARRIED_STEP,
            world_acceleration,
            pull: frame.target.map(|position| Pull {
                position,
                attraction: live.attraction,
                radius: live.radius,
                kill_when_hit: emitter.kill_particle_when_target_hit,
                mesh_particle: kind == NodeKind::Mesh,
            }),
            flipbook,
            radius_scale: actor_radius_scale(tangents, frame.scale),
        }
    }
}

/// A sprite or mesh emitter's living particles (0x005528E0; 0x00584340-0x005843D1): each aged; a dead one replaced
/// by the last, which is then stepped in its place; the rest moved and their flipbooks advanced. Records where any
/// physics particle landed when `landed` is provided.
pub(super) fn step_living(
    particles: &mut Vec<Particle>,
    emitter: &Emitter,
    live: &Live,
    motion: &Motion,
    step: &Step,
    scene: Option<&dyn ParticleScene>,
    random: &mut Lcg,
    updated: Option<&mut usize>,
    mut landed: Option<&mut Landed>,
) {
    let mut limit = updated.as_deref().map_or(particles.len(), |&n| n.min(particles.len()));
    let mut i = 0;
    while i < limit {
        let p = &mut particles[i];
        p.age_by(step.dt);
        if p.dies() {
            particles.swap_remove(i);
            limit -= 1;
            continue;
        }
        p.frame += motion.flipbook;
        if let Some(at) = move_particle(p, emitter, live, motion, step, scene, random) {
            if let Some(out) = landed.as_deref_mut() {
                out.push(at);
            }
            particles.swap_remove(i);
            limit -= 1;
            continue;
        }
        i += 1;
    }
    if let Some(updated) = updated {
        *updated = limit;
    }
}

/// A ribbon's living joints (`ObjectNodeEmitterSpriteLinked::UpdateParticles` 0x00584C20, 0x00584FC0): each aged in
/// birth order; a death takes every older joint with it; the rest moved. Linked emitters never spawn splats and keep
/// landed physics joints alive in place. A ribbon's one frame is its fill's to move.
pub(super) fn step_ribbon(
    particles: &mut Vec<Particle>,
    emitter: &Emitter,
    live: &Live,
    motion: &Motion,
    step: &Step,
    scene: Option<&dyn ParticleScene>,
    random: &mut Lcg,
) {
    let mut dead = None;
    for (i, p) in particles.iter_mut().enumerate() {
        p.age_by(step.dt);
        if p.dies() {
            dead = Some(i);
        }
    }
    if let Some(i) = dead {
        particles.drain(..=i);
    }
    for p in particles.iter_mut() {
        let _ = move_particle(p, emitter, live, motion, step, scene, random);
    }
}

/// One living particle's motion and turn for the step, by its emitter's kind. Gives where a physics particle landed.
fn move_particle(
    p: &mut Particle,
    emitter: &Emitter,
    live: &Live,
    motion: &Motion,
    step: &Step,
    scene: Option<&dyn ParticleScene>,
    random: &mut Lcg,
) -> Option<Vec3> {
    let eye = &step.frame.eye;
    if motion.physics {
        // `UpdateFromPhysics` (0x00554220), then the sprite's turn (0x005523E0).
        let landed = step_body(
            p,
            emitter,
            live,
            motion.world_acceleration,
            motion.radius_scale,
            scene,
            step.dt,
            step.physics,
        );
        if landed.is_some() {
            return landed;
        }
        turn_sprite(p, emitter, live, step, random);
        return None;
    }
    if motion.carries {
        p.carry(step.carrier_before, step.frame.carrier);
    }
    p.advance(
        live.acceleration,
        motion.world_acceleration,
        live.gravity,
        motion.pull,
        step.dt,
    );
    if motion.kind == NodeKind::Mesh {
        // `UpdateSpinAndMovementSpread` (0x005ACCE0): the spread about axes from the camera, then the spin.
        if live.movement_spread != [0.0, 0.0] {
            let (first, second) = mesh_spread_axes(p.velocity, eye.forward);
            p.velocity = apply_movement_spread(
                p.velocity,
                first,
                second,
                live.movement_delay,
                live.movement_spread,
                step.dt,
                random,
            );
        }
        p.spin_by(live.spin_acceleration, step.dt);
    } else {
        turn_sprite(p, emitter, live, step, random);
    }
    None
}

/// A sprite's turn after its motion (`UpdateOrientation` 0x0057C7B0): its movement spread about its own axes, then its
/// spin and its axes by its facing.
fn turn_sprite(p: &mut Particle, emitter: &Emitter, live: &Live, step: &Step, random: &mut Lcg) {
    if live.movement_spread != [0.0, 0.0] {
        let (first, second) = spread_axes(emitter.orientation_behavior, &p.axes);
        p.velocity = apply_movement_spread(
            p.velocity,
            first,
            second,
            live.movement_delay,
            live.movement_spread,
            step.dt,
            random,
        );
    }
    sprite_particle_update_orientation(
        emitter.orientation_behavior,
        live.spin_acceleration,
        step.dt,
        &step.frame.eye,
        p.position,
        p.velocity,
        &mut p.spin,
        &mut p.angle,
        &mut p.axes,
    );
}
