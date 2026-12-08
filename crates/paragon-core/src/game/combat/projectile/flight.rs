//! Integrating flight and sweeping each step.

use super::collision::Ray;
use super::{ARROW_MASK, ArrowStop, Flying, Roll, Struck, arrow_stopped_by, stuck_depth};
use crate::game::combat::ability::Flight;
use crate::math::Vec3;

/// The ground a ballistic flight falls on, the three floats at 0x00C11840 (0, 0, -9.81: read 2026-11-02), m/s². A
/// `Simulation` row's velocity gains `Mass` x this x dt (0x007E9170); the mass scales the fall, it is not a force.
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9.81);

/// A flight ends within this of its destination (0x00B23A4C, 0.01 m), and a step shorter than [`SHORTEST_STEP`] ends it
/// too.
const ARRIVED_WITHIN: f32 = 0.01;
const SHORTEST_STEP: f32 = 1e-6;

/// `v` with each component divided by `s`: a division of each, not `Vector3::DivideScalar`'s product with the
/// reciprocal.
fn divided(v: Vec3, s: f32) -> Vec3 {
    Vec3::new(v.x / s, v.y / s, v.z / s)
}

impl Flying {
    /// One update of `dt` seconds toward `aim`: the launch on the first, then the velocity, the move and the sweep.
    /// `skip` is the caster's `PerSpace` + 1.2 ([`super::arrow_sweep_skip`]), the distance flown before the static test runs,
    /// which a ballistic row never skips (0x007E6A10); the sweep runs only for a row with `StaticCollisions`. Answers
    /// where it stopped and what it stuck in, and whether the flight has ended (a stop does not say so itself: the
    /// engine ends it there). A paused frame (`dt` 0) does nothing once launched: the engine does not update a held
    /// world's projectiles.
    pub fn update(
        &mut self,
        flight: &Flight,
        dt: f32,
        aim: Vec3,
        skip: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, bool) {
        // The unit direction to the aim, `Vector3::Normalized` (0x00451A30) as `GetLaunchRotation` (the call at
        // 0x007E7F56) and `UpdateFlying` (0x007E92EF) take it: (1, 0, 0) within a millimetre of it.
        let toward = |from: Vec3| (aim - from).normalized();
        if !self.launched {
            self.launched = true;
            // `Launch` (0x007E80E0) turns the model by the held model's own world turn ([`Self::held_in`], 0x007E81D9)
            // or, with none, by `GetLaunchRotation` (0x007E7F20, 0x007E8205), and, for a miss, by `ScatterMissAim`'s
            // turn after it (0x007E822A, `scatter_miss_aim`, the heading it left): no arc is then flown. An arc out
            // of reach of the usual aim, which only `GetLaunchRotation` solves, marks it for removal either way
            // (0x007E6850).
            let turn = if self.unreachable {
                None
            } else if self.heading != Vec3::ZERO {
                // The scatter's turn was set over the hold's (0x007E79BC after 0x007E81D9).
                self.held = None;
                self.rotation()
            } else if let Some(held) = self.held {
                Some(held)
            } else {
                self.launch_rotation(flight, aim)
            };
            let Some(turn) = turn else {
                self.unreachable = true;
                return (None, true);
            };
            // The model leaves along its turn's y axis (`Quaternion::GetYAxis` 0x004CBD30 of `GetModelRotation`
            // 0x007E6D80), whatever its speed.
            let forward = turn.y_axis();
            self.velocity = forward * flight.initial;
            self.heading = forward;
            return (None, false);
        }
        if dt <= 0.0 {
            return (None, false);
        }
        if flight.simulation {
            self.velocity += GRAVITY * flight.mass * dt;
        } else {
            let speed = flight.step(self.speed(), dt);
            self.velocity = toward(self.at) * speed;
        }
        // The step is v x dt added to the position (`ADDPS` 0x007E93A6) and its length taken back off it (`SUBPS`
        // 0x007E93AE); the step's end is the aim where the aim is nearer than that (`FCOMPP` 0x007E9438, `JNZ`
        // 0x007E943F keeping the step on a tie or a NaN).
        let stepped = self.at + self.velocity * dt;
        let aim_distance = self.at.distance(aim);
        let step_distance = self.at.distance(stepped);
        let (to, distance) = if aim_distance < step_distance {
            (aim, aim_distance)
        } else {
            (stepped, step_distance)
        };
        let sweep = flight
            .static_collisions
            .then_some(if flight.simulation { 0.0 } else { skip });
        let (stop, moved) = self.travel(to, distance, sweep, flight.length, shooter, target, roll, ray);
        // The distance flown does not end it here: `CProjectile::Update` (0x007E9630) tests it before the next update.
        let arrived = moved < SHORTEST_STEP || (!flight.simulation && self.at.distance(aim) < ARRIVED_WITHIN);
        if stop.is_none() && !arrived {
            // The model's turn is the yaw and pitch of the velocity made unit (`Vector3::Normalized`, the call at
            // 0x007E95CE, then `Elevation`, `ToAngle` and `FromYawPitchRoll`, 0x007E95E0 to 0x007E95FA).
            self.heading = self.velocity.normalized();
            self.held = None;
        }
        (stop, arrived)
    }

    /// The rest of the path in one step, to `aim`, swept as an update's is (`sweep`: the skip, none for no sweep): the
    /// planned impact's finish of a shot, and a row the cache has not loaded. Answers as [`Flying::update`] does.
    pub fn finish(
        &mut self,
        aim: Vec3,
        sweep: Option<f32>,
        length: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, bool) {
        self.launched = true;
        let distance = self.at.distance(aim);
        let (stop, _) = self.travel(aim, distance, sweep, length, shooter, target, roll, ray);
        (stop, true)
    }

    /// The position moved to `to`, `distance` away, with the step swept once the distance flown before it has reached
    /// the skip (0x007E8C10, the ray under [`ARROW_MASK`]); a stop that counts ([`arrow_stopped_by`]) leaves it at the
    /// hit point moved forward by [`stuck_depth`] of the model's `length` (0x007E9474). The distance flown gains the
    /// length from the old position to the new one, wherever it was set, a stuck one too (`SUBPS` 0x007E94C7 after
    /// `SetPosition` 0x007E94BA, added at 0x007E9512). Answers the stop and that length.
    fn travel(
        &mut self,
        to: Vec3,
        distance: f32,
        sweep: Option<f32>,
        length: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, f32) {
        let swept = sweep
            .filter(|skip| self.flown >= *skip && distance > 0.0)
            .and_then(|_| ray(self.at, to, ARROW_MASK))
            .filter(|(_, struck)| arrow_stopped_by(*struck, shooter, target));
        if let Some((point, struck)) = swept {
            let forward = if self.heading == Vec3::ZERO {
                divided(to - self.at, distance)
            } else {
                self.heading
            };
            let depth = stuck_depth(length, roll());
            let stuck = point + forward * depth;
            let moved = stuck.distance(self.at);
            self.at = stuck;
            self.flown += moved;
            let (object, surface) = match struck {
                Struck::Wall { surface } => (None, surface),
                Struck::Object(id) => (Some(id), None),
            };
            return (
                Some(ArrowStop {
                    point,
                    stuck,
                    object,
                    surface,
                }),
                moved,
            );
        }
        self.at = to;
        self.flown += distance;
        (None, distance)
    }
}
