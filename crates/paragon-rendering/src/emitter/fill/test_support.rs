//! Shared helpers for emitter fill unit tests.

use super::super::blueprint::{AgeKey, Emitter};
use super::super::orientation::WORLD_AXES;
use super::super::particle::Particle;
use super::super::sim::EmitterSim;
use super::{Colour, LinkedFill, Quad, QuadBudget, quads};
use paragon_math::math::Vec3;

/// A ribbon's fill let through: its emitter's opacity 1, its object seen, no time passed.
pub(super) const SHOWN: LinkedFill = LinkedFill {
    emitter_opacity: 1.0,
    seen: true,
    frame_delta: 0.0,
};

/// An age key at `life_elapsed` of these scales and colour.
pub(super) fn age_key(life_elapsed: f32, scale_x: f32, scale_y: f32, colour: Colour) -> AgeKey {
    AgeKey {
        life_elapsed,
        scale_x,
        scale_y,
        colour,
    }
}

/// The fill of an emitter at the origin, unscaled and opaque.
pub(super) fn fill(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    tangents: bool,
    linked: LinkedFill,
    budget: &mut QuadBudget,
) -> Option<Vec<Quad>> {
    quads(sim, emitter, Vec3::ZERO, 1.0, 1.0, tangents, linked, budget)
}

/// A sprite emitter whose age map holds the half-sizes `sx` and `sy` all its life, its multipliers 1.
pub(super) fn sized(sx: f32, sy: f32) -> Emitter {
    Emitter {
        life: 1.0,
        age_map_scale_x_multiplier: 1.0,
        age_map_scale_y_multiplier: 1.0,
        age_map: vec![age_key(0.0, sx, sy, [1.0; 4])],
        ..Default::default()
    }
}

/// The sim of `emitter` holding newborn particles at `places`, their axes the world's.
pub(super) fn holding(emitter: &Emitter, places: &[Vec3]) -> EmitterSim {
    let mut sim = EmitterSim::bare(emitter);
    sim.particles = places
        .iter()
        .map(|&position| Particle {
            position,
            inv_life: 1.0,
            size: 1.0,
            axes: WORLD_AXES,
            ..Particle::default()
        })
        .collect();
    sim
}

/// A sprite emitter of one particle at `at`, its axes +x and +y.
pub(super) fn one_at(emitter: &Emitter, at: Vec3) -> EmitterSim {
    let mut sim = holding(emitter, &[at]);
    sim.live.colour = [1.0; 4];
    sim.live.scale_x = 1.0;
    sim.live.scale_y = 1.0;
    sim
}
