//! One particle and its motion (`SpriteParticle` and `MeshParticle`: `SpriteParticle::Update` 0x0057BF30,
//! `MeshParticle::Update` 0x005AC5E0, `ApplyMovementSpread` 0x0057C340 and 0x005ACB00, the spin of
//! `UpdateOrientation` 0x0057C7B0 and `UpdateSpinAndMovementSpread` 0x005ACCE0).
//!
//! A step of a living particle, in order: carried with its emitter's frame where the emitter inherits one; moved
//! (its acceleration along its velocity and the world-axis acceleration into it, the position by the new velocity and
//! half the change, then the fall of gravity, which never enters the velocity); pulled toward the emitter's target,
//! where it has one (the position moved, the velocity not), and dead at the next step once it hits a target that kills;
//! its velocity now and then turned by the movement spread; its spin and angle stepped. The exe writes the sprite's and
//! the mesh particle's steps as two functions that differ in their square roots and in two cases of the pull ([`Pull`]):
//! this is the one rule for both.

use super::sim::Pose;
use super::spawn_count::SpawnDraws;
use crate::math::Vec3;
use crate::rendering::emitter::orientation::Axes;

/// A particle in the level's space (0x80 bytes in the exe; a mesh particle's 0x60).
#[derive(Clone, Copy, Debug, Default)]
pub struct Particle {
    pub position: Vec3,
    pub velocity: Vec3,
    /// A physics particle's body velocity: the particle reads only the body's position back (0x00554220), so `velocity`
    /// keeps its birth value, which its facing reads.
    pub body: Vec3,
    /// Whether a physics particle's body falls, decided once, when the body is made
    /// (`PhysicsParticleActor::Create` 0x0081AD50 turns gravity off on the actor where the emitter's gravity is 0 or
    /// under, and nothing turns it back on): none until its first step makes it ([`super::physics::step_body`]).
    pub falls: Option<bool>,
    pub age: f32,
    /// 1 / its life; -1 for one that never ages out.
    pub inv_life: f32,
    pub size: f32,
    /// Revolutions a second.
    pub spin: f32,
    /// Radians.
    pub angle: f32,
    /// Its place in its flipbook.
    pub frame: f32,
    /// Its quad's axes A and B and their normal; a mesh particle's A is its roll axis (`InitRoll` 0x005AC9A0).
    pub axes: Axes,
}

/// The age a particle is given to die at the next step: a hit on a target that kills (0x0057C31E).
pub const DEAD: f32 = -1.0;

impl Particle {
    /// Whether it dies at this step, its age just moved on (`UpdateParticles` 0x005528E0): an age below 0, or a share of
    /// life of 1 or more for one that ages out.
    pub fn dies(&self) -> bool {
        self.age < 0.0 || (self.inv_life >= 0.0 && self.age * self.inv_life >= 1.0)
    }

    /// Its age moved on by `dt`, unless it is already dead.
    pub fn age_by(&mut self, dt: f32) {
        if self.age >= 0.0 {
            self.age += dt;
        }
    }

    /// Carried with its emitter's frame from `before` to `now` (0x0057BF30's head; 0x005AC5F5-0x005AC697): its place
    /// and velocity kept relative to the frame as it moves and turns, with no scale.
    pub fn carry(&mut self, before: Pose, now: Pose) {
        let back = before.orientation.conjugate();
        let turned = |v: Vec3| now.orientation.rotate(back.rotate(v));
        self.position = turned(self.position - before.position) + now.position;
        self.velocity = turned(self.velocity);
    }

    /// One step of its motion (0x0057BF30 from 0x0057BFCE; 0x005AC5E0 from 0x005AC69A): `acceleration` along its velocity
    /// and `world_acceleration` into it, the position moved by `(v' + (0.5 a dt v + 0.5 W dt) dt) dt`, then the fall,
    /// `-4.9 gravity (age² - (age - dt)²)` on z, then the pull, where there is a target.
    pub fn advance(&mut self, acceleration: f32, world_acceleration: Vec3, gravity: f32, pull: Option<Pull>, dt: f32) {
        let v = self.velocity;
        let along = acceleration * dt;
        let world = world_acceleration * dt;
        let moved = v + v * along + world;
        let half_change = v * (HALF * along) + world * HALF;
        self.position += (moved + half_change * dt) * dt;
        self.velocity = moved;
        let before = self.age - dt;
        self.position.z += (self.age * self.age - before * before) * HALF * FALL * gravity;
        if let Some(pull) = pull {
            self.pull_toward(pull, dt);
        }
    }

    /// The pull toward a target (0x0057C15D-0x0057C31E): radius -1 pulls by the attraction times `dt` everywhere; any
    /// other only inside the radius, falling off linearly to it; a negative attraction repels. A target that kills
    /// marks the particle dead once it is nearer than its step `|v| dt`. A mesh particle's rule (0x005AC82B-0x005AC985)
    /// differs in two places: on its target a still particle runs along (1, 0, 0), not a NaN, and only a radius above
    /// the distance pulls, so a negative one (other than -1) never does.
    fn pull_toward(&mut self, pull: Pull, dt: f32) {
        let d = pull.position - self.position;
        let squared = d.length_squared();
        let direction = if pull.mesh_particle && squared < ON_TARGET_SQUARED {
            self.velocity.normalized()
        } else {
            target_pull_direction(d, self.velocity)
        };
        let inside = if pull.mesh_particle {
            pull.radius > squared.sqrt()
        } else {
            squared < pull.radius * pull.radius
        };
        let by = if pull.radius == REACHES_EVERYWHERE {
            Some(pull.attraction * dt)
        } else if inside {
            Some((1.0 - squared.sqrt() / pull.radius) * pull.attraction * dt)
        } else {
            None
        };
        if let Some(by) = by {
            self.position += direction * by;
        }
        if pull.kill_when_hit && squared < self.velocity.length_squared() * (dt * dt) {
            self.age = DEAD;
        }
    }

    /// Its spin stepped (0x0057C7FC-0x0057C82A; 0x005ACD1F-0x005ACD41): the spin gains its acceleration times `dt`, and
    /// the angle the spin times `dt` turned to radians. Gives the step's turn, in radians.
    pub fn spin_by(&mut self, spin_acceleration: f32, dt: f32) -> f32 {
        step_spin(&mut self.spin, &mut self.angle, spin_acceleration, dt)
    }
}

/// The float at 0x00BF8BF0 (`s_twoPi`) turning a spin's revolutions a second into radians (0x0057C81D, 0x0057C98A;
/// the mesh particle's 0x005ACD34).
pub const TWO_PI: f32 = std::f32::consts::TAU;

/// A spin and angle stepped by `dt` (see [`Particle::spin_by`]); gives the step's turn.
pub fn step_spin(spin: &mut f32, angle: &mut f32, spin_acceleration: f32, dt: f32) -> f32 {
    if spin_acceleration != 0.0 {
        *spin += spin_acceleration * dt;
    }
    let turn = *spin * dt * TWO_PI;
    *angle += turn;
    turn
}

/// A particle's place in its life, 0 at its birth and 1 at its death, for its age map (`GetPercentLifeElapsed`
/// 0x0053F380): 0 for one that never ages out, 1 for one aged below 0, else its age's share held at 1.
pub fn life_share(p: &Particle) -> f32 {
    if p.inv_life == -1.0 {
        0.0
    } else if p.age < 0.0 {
        1.0
    } else {
        let share = p.age * p.inv_life;
        if share >= 1.0 { 1.0 } else { share }
    }
}

/// Half: of the step's change of velocity the position also takes, and of the fall's `t²`.
const HALF: f32 = 0.5;

/// The fall's acceleration, in metres a second squared, which the gravity multiplier scales (the double -9.8 at
/// 0x00AFA648).
pub const FALL: f32 = -9.8;

/// The radius of a target that reaches everywhere (the float -1 at 0x00AE2E00).
pub const REACHES_EVERYWHERE: f32 = -1.0;

/// The squared distance to the target under which the pull goes along the particle's own velocity (the float 1e-12 at
/// 0x00AFA650: a distance of 1e-6 m).
pub const ON_TARGET_SQUARED: f32 = 1e-12;

/// An emitter's target as its particles' step reads it: its place, its TargetAttraction and TargetRadius, and whether
/// a hit kills (KillParticleWhenTargetHit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub position: Vec3,
    pub attraction: f32,
    pub radius: f32,
    pub kill_when_hit: bool,
    /// Pulled by the mesh particle's rule (see [`Particle::advance`]).
    pub mesh_particle: bool,
}

/// The direction of the pull from a particle toward its target, `delta` being the target less the particle
/// (0x0057C16E-0x0057C22D): on the target (a squared distance under [`ON_TARGET_SQUARED`]), the particle's velocity made
/// unit with no guard, so a still particle on its target gets a NaN direction; else the line to the target made unit
/// (a NaN distance takes this branch).
pub fn target_pull_direction(delta: Vec3, velocity: Vec3) -> Vec3 {
    let squared = delta.length_squared();
    if squared < ON_TARGET_SQUARED {
        velocity.normalized_unguarded()
    } else {
        delta * (1.0 / squared.sqrt())
    }
}

/// A particle's velocity turned now and then by its emitter's movement spread (`ApplyMovementSpread` 0x0057C340 and
/// 0x005ACB00): a unit draw; only where the delay times the step is at or above it (a NaN is not) is the velocity
/// turned, about `first` by `signed * spread[0]`, then about `second` by `signed * spread[1]`, each turn and its draw
/// made only for a spread other than 0. The axes are the kind's: a sprite's own, a mesh particle's from the camera.
pub fn apply_movement_spread(
    velocity: Vec3,
    first: Vec3,
    second: Vec3,
    delay: f32,
    spread: [f32; 2],
    dt: f32,
    draws: &mut impl SpawnDraws,
) -> Vec3 {
    let chance = draws.unit();
    let share = delay * dt;
    if share.partial_cmp(&chance).is_none_or(std::cmp::Ordering::is_lt) {
        return velocity;
    }
    let mut v = velocity;
    for (axis, spread) in [(first, spread[0]), (second, spread[1])] {
        if spread != 0.0 {
            v = v.rotate_about_axis(axis, draws.signed_unit() * spread);
        }
    }
    v
}

/// The axes a mesh particle's movement spread turns about (0x005ACB61-0x005ACBE9): the camera's forward across the
/// velocity, then the velocity across that; neither made unit.
pub fn mesh_spread_axes(velocity: Vec3, forward: Vec3) -> (Vec3, Vec3) {
    let first = forward.cross(velocity);
    (first, velocity.cross(first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::emitter::test_frames::Draws;

    /// 0x0057C209: past the squared distance 1e-12 the pull is the line to the target made unit, whatever the velocity.
    #[test]
    fn the_pull_runs_along_the_line_to_a_target_away() {
        assert_eq!(
            target_pull_direction(Vec3::new(0.0, 2.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        );
        let far = target_pull_direction(Vec3::new(3.0, 0.0, -4.0), Vec3::ZERO);
        assert!((far - Vec3::new(0.6, 0.0, -0.8)).length() < 1e-6);
    }

    /// 0x0057C1A8: on the target the pull goes along the particle's velocity, made unit by 0x0057BEC0.
    #[test]
    fn on_the_target_the_pull_runs_along_the_velocity() {
        assert_eq!(
            target_pull_direction(Vec3::ZERO, Vec3::new(0.0, 3.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        );
        let near = target_pull_direction(Vec3::new(1e-7, 0.0, 0.0), Vec3::new(0.0, 0.0, -2.0));
        assert!((near - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-6);
    }

    /// 0x0057BEC0 has no guard: on the target with no velocity the direction is NaN.
    #[test]
    fn a_still_particle_on_its_target_has_no_direction() {
        let d = target_pull_direction(Vec3::ZERO, Vec3::ZERO);
        assert!(d.x.is_nan() && d.y.is_nan() && d.z.is_nan());
    }

    /// 0x0057C193-0x0057C19C: a squared distance that does not compare takes the line's branch, never the velocity.
    #[test]
    fn a_nan_distance_takes_the_line_not_the_velocity() {
        let d = target_pull_direction(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::new(0.0, 0.0, 2.0));
        assert!(d.x.is_nan() && d.y.is_nan() && d.z.is_nan(), "{d:?}");
    }

    const RIGHT_ANGLE: f32 = std::f32::consts::FRAC_PI_2;

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-6 && d.y.abs() < 1e-6 && d.z.abs() < 1e-6
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C39E): one unit draw; the delay times dt below it leaves the
    /// velocity alone, with no other draw.
    #[test]
    fn apply_movement_spread_below_the_draw_leaves_the_velocity() {
        let mut draws = Draws {
            unit: vec![0.5],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [1.0, 1.0],
            0.25,
            &mut draws,
        );
        assert_eq!(v, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((draws.unit_made, draws.signed_made), (1, 0));
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C385): one unit draw a call, whether it turns or not, and
    /// with both spreads 0 no other.
    #[test]
    fn apply_movement_spread_makes_one_unit_draw_a_call() {
        for (delay, spread) in [(0.0, [1.0, 1.0]), (1.0, [1.0, 1.0]), (1.0, [0.0, 0.0])] {
            let mut draws = Draws {
                unit: vec![0.5],
                signed: vec![0.25, 0.25],
                ..Draws::default()
            };
            apply_movement_spread(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(0.0, 0.0, 1.0),
                Vec3::new(1.0, 0.0, 0.0),
                delay,
                spread,
                1.0,
                &mut draws,
            );
            assert_eq!(draws.unit_made, 1, "{delay} {spread:?}");
        }
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): a NaN delay times dt is unordered with the draw, the
    /// `FCOMPP`'s C0 set: the velocity is left, with no other draw.
    #[test]
    fn apply_movement_spread_with_a_nan_delay_leaves_the_velocity() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            f32::NAN,
            [1.0, 1.0],
            0.25,
            &mut draws,
        );
        assert_eq!(v, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((draws.unit_made, draws.signed_made), (1, 0));
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): the delay times dt equal to the draw turns.
    #[test]
    fn apply_movement_spread_at_the_draw_turns() {
        let mut draws = Draws {
            unit: vec![0.5],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [RIGHT_ANGLE, 0.0],
            0.5,
            &mut draws,
        );
        assert!(near(v, Vec3::new(0.0, 1.0, 0.0)), "{v:?}");
        assert_eq!((draws.unit_made, draws.signed_made), (1, 1));
    }

    /// `ApplyMovementSpread` 0x0057C340: a delay of 0 turns on a draw of exactly 0.
    #[test]
    fn apply_movement_spread_with_no_delay_turns_on_a_zero_draw() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            [RIGHT_ANGLE, 0.0],
            0.1,
            &mut draws,
        );
        assert!(near(v, Vec3::new(0.0, 1.0, 0.0)), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340: the first axis's turn, then the second's on its result.
    #[test]
    fn apply_movement_spread_turns_about_the_first_axis_then_the_second() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        // X about Z is Y; Y about X is Z. The other order would give Y.
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [RIGHT_ANGLE, RIGHT_ANGLE],
            1.0,
            &mut draws,
        );
        assert!(near(v, Vec3::new(0.0, 0.0, 1.0)), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C3E5-0x0057C3ED, 0x0057C45B-0x0057C463): a spread of 0 neither turns nor
    /// draws; a NaN spread is not 0 and turns.
    #[test]
    fn apply_movement_spread_skips_a_zero_spread_and_turns_a_nan_one() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0),
            1.0,
            [0.0, RIGHT_ANGLE],
            1.0,
            &mut draws,
        );
        // About Y alone: X goes to -Z.
        assert!(near(v, Vec3::new(0.0, 0.0, -1.0)), "{v:?}");
        assert_eq!(draws.signed_made, 1);
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0),
            1.0,
            [f32::NAN, 0.0],
            1.0,
            &mut draws,
        );
        assert!(v.to_array().iter().all(|x| x.is_nan()), "{v:?}");
        assert_eq!(draws.signed_made, 1);
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C415-0x0057C437): the angle is the signed draw times the spread, rounded
    /// to a float.
    #[test]
    fn apply_movement_spread_angle_is_the_draw_times_the_spread_as_a_float() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![0.5],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [0.3, 0.0],
            1.0,
            &mut draws,
        );
        let angle = (0.5_f64 * f64::from(0.3_f32)) as f32;
        assert_eq!(
            v,
            Vec3::new(1.0, 0.0, 0.0).rotate_about_axis(Vec3::new(0.0, 0.0, 1.0), angle)
        );
    }
}
