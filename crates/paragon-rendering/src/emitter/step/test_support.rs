//! Shared fixtures and helpers for emitter step unit tests.

use super::super::blueprint::{Attachment, Emitter, ShapeKind};
use super::super::orientation::{Axes, Eye};
use super::super::particle::{DEAD, Particle};
use super::super::sim::{EmitterSim, Lcg, NodeFrame, ParticleScene, Pose, WorldShape};
use super::super::test_frames::{from_translation, particle, step_emitter_over};
use paragon_math::math::{Quat, Vec3};

/// Fixture: each step's length, s.
pub(super) const STEP: f32 = 0.1;
/// Fixture: how long a test particle lives, s.
pub(super) const LIFE: f32 = 10.0;

/// Fixture: a camera at the origin looking along -y, z up.
pub(super) const EYE: Eye = Eye {
    at: Vec3::new(0.0, 0.0, 0.0),
    forward: Vec3::new(0.0, -1.0, 0.0),
    up: Vec3::new(0.0, 0.0, 1.0),
    right: Vec3::new(1.0, 0.0, 0.0),
};

/// Fixture: one step's inputs ([`step_emitter_over`]'s), the Object unscaled.
#[derive(Clone, Copy)]
pub(super) struct Inputs<'a> {
    pub(super) h: f32,
    pub(super) from: NodeFrame,
    pub(super) to: NodeFrame,
    pub(super) carrier_from: Pose,
    pub(super) carrier_to: Pose,
    pub(super) orientation: Quat,
    pub(super) target: Option<Vec3>,
    pub(super) emit: bool,
    pub(super) ground: Option<&'a dyn ParticleScene>,
    pub(super) eye: Eye,
}

/// Fixture: a step of `h` at rest: every frame the identity, no target and no ground, the emit bit set, seen by
/// [`EYE`].
pub(super) fn at_rest<'a>(h: f32) -> Inputs<'a> {
    Inputs {
        h,
        from: NodeFrame::default(),
        to: NodeFrame::default(),
        carrier_from: Pose::default(),
        carrier_to: Pose::default(),
        orientation: Quat::IDENTITY,
        target: None,
        emit: true,
        ground: None,
        eye: EYE,
    }
}

/// Fixture: [`at_rest`] with the emit bit clear.
pub(super) fn idle<'a>(h: f32) -> Inputs<'a> {
    Inputs {
        emit: false,
        ..at_rest(h)
    }
}

impl Inputs<'_> {
    pub(super) fn run(&self, sim: &mut EmitterSim, emitter: &Emitter, random: &mut Lcg) {
        self.run_over(sim, emitter, random, None);
    }

    /// The step over only the first `updated` particles, where given.
    pub(super) fn run_over(
        &self,
        sim: &mut EmitterSim,
        emitter: &Emitter,
        random: &mut Lcg,
        updated: Option<&mut usize>,
    ) {
        let Self {
            h,
            from,
            to,
            carrier_from,
            carrier_to,
            orientation,
            target,
            emit,
            ground,
            eye,
        } = *self;
        step_emitter_over(
            sim,
            emitter,
            h,
            from,
            to,
            carrier_from,
            carrier_to,
            orientation,
            target,
            emit,
            ground,
            1.0,
            random,
            updated,
            &eye,
        );
    }
}

/// Fixture: a sim of `emitter` holding `particles`, its burst armed.
pub(super) fn armed(emitter: &Emitter, particles: Vec<Particle>) -> EmitterSim {
    let mut sim = holding(emitter, particles);
    sim.armed = true;
    sim
}

/// Fixture: a sim of `emitter` holding `particles`.
pub(super) fn holding(emitter: &Emitter, particles: Vec<Particle>) -> EmitterSim {
    let mut sim = EmitterSim::bare(emitter);
    sim.particles = particles;
    sim
}

/// Fixture: one step of `h` of `emitter`, emitting nothing, over `particles`.
pub(super) fn stepped(emitter: &Emitter, particles: Vec<Particle>, h: f32) -> EmitterSim {
    let mut sim = holding(emitter, particles);
    idle(h).run(&mut sim, emitter, &mut Lcg(1));
    sim
}

/// Fixture: a physics particle tagged by its inverse life (which a step leaves alone), dead when `dead`.
pub(super) fn tagged(tag: f32, dead: bool) -> Particle {
    Particle {
        axes: Axes::default(),
        ..particle(if dead { DEAD } else { 0.0 }, tag)
    }
}

/// Fixture: a physics emitter.
pub(super) fn physics_emitter() -> Emitter {
    Emitter {
        life: LIFE,
        is_physics_emitter: true,
        ..Emitter::default()
    }
}

/// Fixture: a sprite emitter (no physics, no ribbon).
pub(super) fn sprite_emitter() -> Emitter {
    Emitter {
        life: LIFE,
        ..Emitter::default()
    }
}

/// Fixture: a sprite particle tagged by its inverse life, of age `age`, moving along x at `vx`.
pub(super) fn sprite(tag: f32, age: f32, vx: f32) -> Particle {
    Particle {
        velocity: Vec3::new(vx, 0.0, 0.0),
        body: Vec3::new(vx, 0.0, 0.0),
        age,
        ..tagged(tag, false)
    }
}

/// Fixture: a live mesh particle at `position` moving at `velocity`, aged `age`.
pub(super) fn mesh_particle(position: Vec3, velocity: Vec3, age: f32) -> Particle {
    Particle {
        position,
        velocity,
        body: velocity,
        axes: Axes::default(),
        ..particle(age, 0.1)
    }
}

/// The tags (inverse lives) of a step's particles, oldest first.
pub(super) fn tags_of(sim: &EmitterSim) -> Vec<f32> {
    sim.particles.iter().map(|p| p.inv_life).collect()
}

/// Fixture: an emitter's place, `x` along the level's x.
pub(super) fn at_x(x: f32) -> NodeFrame {
    from_translation(Vec3::new(x, 0.0, 0.0))
}

/// Fixture: a burst of `count` (kind 1, no range: the count is the rate, truncated).
pub(super) fn burst(count: f32) -> Emitter {
    Emitter {
        kind: 1,
        birth_rate: count,
        life: LIFE,
        ..Emitter::default()
    }
}

/// Fixture: a sphere of no radius at `x` along the level's x, of `volume`: a birth on it lands on that point.
pub(super) fn point_shape(x: f32, volume: f32) -> WorldShape {
    WorldShape {
        kind: ShapeKind::Sphere,
        a: Vec3::new(x, 0.0, 0.0),
        b: Vec3::new(x, 0.0, 0.0),
        radius: 0.0,
        half: Vec3::ZERO,
        axes: [Vec3::X, Vec3::Y, Vec3::Z],
        volume,
    }
}

/// Fixture: a continuous emitter of 40/s bound to point spheres at (5, 5, 5) with `volumes`.
pub(super) fn on_shapes(volumes: &[f32], model: &str) -> (Emitter, EmitterSim) {
    let emitter = Emitter {
        mesh_particle_model: model.to_owned(),
        birth_rate: 40.0,
        life: 100.0,
        attachment: Some(Attachment {
            kind: 1,
            surface: false,
            use_normal: false,
        }),
        ..Emitter::default()
    };
    let mut sim = EmitterSim::bare(&emitter);
    let centre = Vec3::new(5.0, 5.0, 5.0);
    let shapes = volumes
        .iter()
        .map(|&volume| WorldShape {
            a: centre,
            b: centre,
            ..point_shape(0.0, volume)
        })
        .collect();
    sim.bind_shapes(shapes);
    (emitter, sim)
}
