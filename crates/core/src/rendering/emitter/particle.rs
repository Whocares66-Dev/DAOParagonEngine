//! One particle and its motion (`SpriteParticle` and `MeshParticle`: `SpriteParticle::Update` 0x0057BF30,
//! `MeshParticle::Update` 0x005AC5E0, `ApplyMovementSpread` 0x0057C340 and 0x005ACB00, the spin of
//! `UpdateOrientation` 0x0057C7B0 and `UpdateSpinAndMovementSpread` 0x005ACCE0).
//!
//! A step of a living particle, in order: carried with its emitter's frame where the emitter inherits one; moved (its
//! acceleration along its velocity and the world-axis acceleration into it, the position by the new velocity and half
//! the change, then the fall of gravity, which never enters the velocity); pulled toward the emitter's target, where it
//! has one (the position moved, the velocity not), and dead at the next step once it hits a target that kills; its
//! velocity now and then turned by the movement spread; its spin and angle stepped. The exe writes the sprite's and the
//! mesh particle's steps as two functions that differ in their square roots and in two cases of the pull ([`Pull`]):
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
    /// Whether it dies at this step, its age just moved on (`UpdateParticles` 0x005528E0): an age below 0, or a share
    /// of life of 1 or more for one that ages out.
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

    /// One step of its motion (0x0057BF30 from 0x0057BFCE; 0x005AC5E0 from 0x005AC69A): `acceleration` along its
    /// velocity and `world_acceleration` into it, the position moved by `(v' + (0.5 a dt v + 0.5 W dt) dt) dt`, then
    /// the fall, `-4.9 gravity (age² - (age - dt)²)` on z, then the pull, where there is a target.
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
/// (0x0057C16E-0x0057C22D): on the target (a squared distance under [`ON_TARGET_SQUARED`]), the particle's velocity
/// made unit with no guard, so a still particle on its target gets a NaN direction; else the line to the target made
/// unit (a NaN distance takes this branch).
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

    /// One `ApplyMovementSpread` of `velocity` about +z then `second`, the unit draw `unit` and the signed draws
    /// `signed` given in turn: the velocity after, and the unit and signed draws made.
    fn spread_once(
        velocity: Vec3,
        second: Vec3,
        delay: f32,
        spread: [f32; 2],
        dt: f32,
        unit: f32,
        signed: &[f32],
    ) -> (Vec3, (usize, usize)) {
        let mut draws = Draws {
            unit: vec![unit],
            signed: signed.to_vec(),
            ..Draws::default()
        };
        let v = apply_movement_spread(velocity, Vec3::Z, second, delay, spread, dt, &mut draws);
        (v, (draws.unit_made, draws.signed_made))
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C39E): one unit draw; the delay times dt below it leaves the
    /// velocity alone, with no other draw.
    #[test]
    fn apply_movement_spread_below_the_draw_leaves_the_velocity() {
        let v = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(spread_once(v, Vec3::X, 1.0, [1.0, 1.0], 0.25, 0.5, &[]), (v, (1, 0)));
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C385): one unit draw a call, whether it turns or not, and
    /// with both spreads 0 no other.
    #[test]
    fn apply_movement_spread_makes_one_unit_draw_a_call() {
        for (delay, spread) in [(0.0, [1.0, 1.0]), (1.0, [1.0, 1.0]), (1.0, [0.0, 0.0])] {
            let (_, (unit, _)) = spread_once(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::X,
                delay,
                spread,
                1.0,
                0.5,
                &[0.25, 0.25],
            );
            assert_eq!(unit, 1, "{delay} {spread:?}");
        }
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): a NaN delay times dt is unordered with the draw, the
    /// `FCOMPP`'s C0 set: the velocity is left, with no other draw.
    #[test]
    fn apply_movement_spread_with_a_nan_delay_leaves_the_velocity() {
        let v = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(
            spread_once(v, Vec3::X, f32::NAN, [1.0, 1.0], 0.25, 0.0, &[1.0, 1.0]),
            (v, (1, 0))
        );
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): the delay times dt equal to the draw turns.
    #[test]
    fn apply_movement_spread_at_the_draw_turns() {
        let (v, made) = spread_once(Vec3::X, Vec3::X, 1.0, [RIGHT_ANGLE, 0.0], 0.5, 0.5, &[1.0, 1.0]);
        assert!(near(v, Vec3::Y), "{v:?}");
        assert_eq!(made, (1, 1));
    }

    /// `ApplyMovementSpread` 0x0057C340: a delay of 0 turns on a draw of exactly 0.
    #[test]
    fn apply_movement_spread_with_no_delay_turns_on_a_zero_draw() {
        let (v, _) = spread_once(Vec3::X, Vec3::X, 0.0, [RIGHT_ANGLE, 0.0], 0.1, 0.0, &[1.0]);
        assert!(near(v, Vec3::Y), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340: the first axis's turn, then the second's on its result.
    #[test]
    fn apply_movement_spread_turns_about_the_first_axis_then_the_second() {
        // X about Z is Y; Y about X is Z. The other order would give Y.
        let (v, _) = spread_once(Vec3::X, Vec3::X, 1.0, [RIGHT_ANGLE, RIGHT_ANGLE], 1.0, 0.0, &[1.0, 1.0]);
        assert!(near(v, Vec3::Z), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C3E5-0x0057C3ED, 0x0057C45B-0x0057C463): a spread of 0 neither turns nor
    /// draws; a NaN spread is not 0 and turns.
    #[test]
    fn apply_movement_spread_skips_a_zero_spread_and_turns_a_nan_one() {
        // About Y alone: X goes to -Z.
        let (v, (_, signed)) = spread_once(Vec3::X, Vec3::Y, 1.0, [0.0, RIGHT_ANGLE], 1.0, 0.0, &[1.0]);
        assert!(near(v, -Vec3::Z), "{v:?}");
        assert_eq!(signed, 1);
        let (v, (_, signed)) = spread_once(Vec3::X, Vec3::Y, 1.0, [f32::NAN, 0.0], 1.0, 0.0, &[1.0]);
        assert!(v.to_array().iter().all(|x| x.is_nan()), "{v:?}");
        assert_eq!(signed, 1);
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C415-0x0057C437): the angle is the signed draw times the spread, rounded
    /// to a float.
    #[test]
    fn apply_movement_spread_angle_is_the_draw_times_the_spread_as_a_float() {
        let (v, _) = spread_once(Vec3::X, Vec3::X, 1.0, [0.3, 0.0], 1.0, 0.0, &[0.5]);
        let angle = (0.5_f64 * f64::from(0.3_f32)) as f32;
        assert_eq!(v, Vec3::X.rotate_about_axis(Vec3::Z, angle));
    }

    /// The mesh particle's step as the exe writes it (`MeshParticle::Update` 0x005AC5E0, `ApplyMovementSpread`
    /// 0x005ACB00, `UpdateSpinAndMovementSpread` 0x005ACCE0), asked of the one particle rule. Its carry (0x005AC605:
    /// inheritance and a step over 1e-6 s) is the step's, tested there.
    mod mesh_particle {
        use super::super::*;
        use crate::rendering::emitter::particle::{
            FALL as MESH_PARTICLE_FALL, Pull as MeshParticleTarget, REACHES_EVERYWHERE as MESH_PARTICLE_EVERYWHERE,
        };
        use crate::rendering::emitter::test_frames::{MESH_PARTICLE_HALF, assert_close, sprite_particle_update};

        const MESH_PARTICLE_SIGNED_SHIFT: f32 = 1.0;

        /// The draws of a closure of raw bits, as the mesh particles' stream gives them.
        struct Bits<'a, F: FnMut() -> u32>(&'a mut F);

        impl<F: FnMut() -> u32> crate::rendering::emitter::spawn_count::SpawnDraws for Bits<'_, F> {
            fn signed_unit(&mut self) -> f32 {
                crate::rendering::emitter::spawn_count::random_signed_unit_float((self.0)())
            }

            fn unit(&mut self) -> f32 {
                crate::rendering::emitter::spawn_count::random_unit_float((self.0)())
            }
        }

        fn mesh_particle_apply_movement_spread(
            velocity: &mut Vec3,
            forward: Vec3,
            spread: [f32; 2],
            delay: f32,
            dt: f32,
            draw: &mut impl FnMut() -> u32,
        ) {
            let (first, second) = mesh_spread_axes(*velocity, forward);
            *velocity = apply_movement_spread(*velocity, first, second, delay, spread, dt, &mut Bits(draw));
        }

        fn mesh_particle_update_spin_and_movement_spread(
            velocity: &mut Vec3,
            spin: &mut f32,
            angle: &mut f32,
            forward: Vec3,
            spread: [f32; 2],
            delay: f32,
            spin_acceleration: f32,
            dt: f32,
            draw: &mut impl FnMut() -> u32,
        ) {
            if spread != [0.0, 0.0] {
                mesh_particle_apply_movement_spread(velocity, forward, spread, delay, dt, draw);
            }
            step_spin(spin, angle, spin_acceleration, dt);
        }

        /// One step: the position, velocity and age after.
        fn step(
            position: Vec3,
            velocity: Vec3,
            age: f32,
            acceleration: f32,
            world: Vec3,
            gravity: f32,
            target: Option<MeshParticleTarget>,
            dt: f32,
        ) -> (Vec3, Vec3, f32) {
            let (mut p, mut v, mut a) = (position, velocity, age);
            sprite_particle_update(&mut p, &mut v, &mut a, acceleration, world, gravity, target, dt);
            (p, v, a)
        }

        /// One step of a particle aged 0.5 from the origin at `velocity`, with no acceleration and no gravity, toward
        /// `target`.
        fn moved(velocity: Vec3, target: Option<MeshParticleTarget>, dt: f32) -> (Vec3, Vec3, f32) {
            step(Vec3::ZERO, velocity, 0.5, 0.0, Vec3::ZERO, 0.0, target, dt)
        }

        /// One spread of `velocity` under the camera's `forward`, the draws given in turn: the velocity after and how
        /// many were drawn.
        fn spread_with(
            velocity: Vec3,
            forward: Vec3,
            spread: [f32; 2],
            delay: f32,
            dt: f32,
            draws: &[u32],
        ) -> (Vec3, usize) {
            let mut v = velocity;
            let mut used = 0;
            mesh_particle_apply_movement_spread(&mut v, forward, spread, delay, dt, &mut || {
                used += 1;
                draws[used - 1]
            });
            (v, used)
        }

        /// The turn's share for a draw: rand x [`crate::random::SIGNED_UNIT_SCALE`] - [`MESH_PARTICLE_SIGNED_SHIFT`] as
        /// a float.
        fn share(draw: u32) -> f32 {
            (f64::from(draw) * crate::random::SIGNED_UNIT_SCALE - f64::from(MESH_PARTICLE_SIGNED_SHIFT)) as f32
        }

        /// 0x005ACB09-0x005ACB5B: the first draw x [`crate::random::UNIT_SCALE`] at or under delay x dt runs the
        /// spread; over it the velocity is left, that one draw made. A delay of 0 still passes a draw of 0.
        #[test]
        fn the_spread_runs_when_its_draw_is_at_or_under_the_delay_times_dt() {
            let v = Vec3::new(2.0, 0.0, 0.0);
            let forward = Vec3::new(0.0, 0.0, 1.0);
            let under = (0.5 / crate::random::UNIT_SCALE) as u32;
            assert!(((f64::from(under) * crate::random::UNIT_SCALE) as f32) <= 0.5);
            assert!(((f64::from(under + 1) * crate::random::UNIT_SCALE) as f32) > 0.5);
            let (turned, used) = spread_with(v, forward, [1.0, 0.0], 1.0, 0.5, &[under, 0]);
            assert_eq!(used, 2);
            assert_ne!(turned, v);
            assert_eq!(spread_with(v, forward, [1.0, 0.0], 1.0, 0.5, &[under + 1, 0]), (v, 1));
            assert_eq!(spread_with(v, forward, [1.0, 0.0], 0.0, 0.5, &[0, 0]).1, 2);
            assert_eq!(spread_with(v, forward, [1.0, 0.0], 0.0, 0.5, &[1, 0]), (v, 1));
        }

        /// 0x005ACB61-0x005ACBE9: c1 = forward x v and c2 = v x c1, from the unturned v, neither made unit: v = (2,
        /// 0, 0) under forward +z gives c1 = (0, 2, 0) and c2 = (0, 0, 4).
        #[test]
        fn the_axes_are_forward_cross_v_and_v_cross_that_not_made_unit() {
            let v = Vec3::new(2.0, 0.0, 0.0);
            let forward = Vec3::new(0.0, 0.0, 1.0);
            let (x, _) = spread_with(v, forward, [0.5, 0.0], 1.0, 1.0, &[0, 30000]);
            assert_eq!(x, v.rotate_about_axis(Vec3::new(0.0, 2.0, 0.0), share(30000) * 0.5));
            let (y, _) = spread_with(v, forward, [0.0, 0.5], 1.0, 1.0, &[0, 30000]);
            assert_eq!(y, v.rotate_about_axis(Vec3::new(0.0, 0.0, 4.0), share(30000) * 0.5));
        }

        /// 0x005ACBEE-0x005ACC61: with spread x not 0, one draw's share s and v turned about c1 by s x spread x.
        #[test]
        fn the_x_spread_turns_about_c1_by_its_drawn_share() {
            let v = Vec3::new(1.0, 0.0, 0.0);
            let forward = Vec3::new(0.0, 0.0, 1.0);
            for draw in [0, 9000, 32767] {
                let (x, used) = spread_with(v, forward, [0.25, 0.0], 1.0, 1.0, &[0, draw]);
                assert_eq!(used, 2);
                assert_eq!(x, v.rotate_about_axis(Vec3::new(0.0, 1.0, 0.0), share(draw) * 0.25));
            }
            assert_eq!(share(0), -1.0);
        }

        /// 0x005ACC64-0x005ACCCC: spread y's own draw turns the already turned v, about c2 made from the unturned v.
        #[test]
        fn the_y_spread_turns_the_turned_velocity_about_the_unturned_c2() {
            let v = Vec3::new(1.0, 0.0, 0.0);
            let forward = Vec3::new(0.0, 0.0, 1.0);
            let (both, used) = spread_with(v, forward, [0.5, 0.75], 1.0, 1.0, &[0, 5000, 25000]);
            assert_eq!(used, 3);
            let first = v.rotate_about_axis(Vec3::new(0.0, 1.0, 0.0), share(5000) * 0.5);
            assert_close!(
                both,
                first.rotate_about_axis(Vec3::new(0.0, 0.0, 1.0), share(25000) * 0.75)
            );
        }

        /// 0x005ACBFD, 0x005ACC6E: a spread of exactly 0 draws nothing and turns nothing; a NaN one is not 0 and turns.
        #[test]
        fn a_zero_spread_draws_nothing_and_a_nan_one_turns() {
            let v = Vec3::new(1.0, 0.0, 0.0);
            let forward = Vec3::new(0.0, 0.0, 1.0);
            assert_eq!(spread_with(v, forward, [0.0, 0.0], 1.0, 1.0, &[0]), (v, 1));
            let (nan, used) = spread_with(v, forward, [f32::NAN, 0.0], 1.0, 1.0, &[0, 100]);
            assert_eq!(used, 2);
            assert!(nan.to_array().iter().any(|c| c.is_nan()));
        }

        /// One `UpdateSpinAndMovementSpread` of a particle moving at `velocity` with `spin` and `angle`, under the
        /// camera's forward +z, the draws given in turn: the velocity, spin and angle after, and how many were drawn.
        fn spin_step(
            velocity: Vec3,
            spin: f32,
            angle: f32,
            spread: [f32; 2],
            delay: f32,
            spin_acceleration: f32,
            dt: f32,
            draws: &[u32],
        ) -> (Vec3, f32, f32, usize) {
            let (mut v, mut s, mut a) = (velocity, spin, angle);
            let mut used = 0;
            mesh_particle_update_spin_and_movement_spread(
                &mut v,
                &mut s,
                &mut a,
                Vec3::new(0.0, 0.0, 1.0),
                spread,
                delay,
                spin_acceleration,
                dt,
                &mut || {
                    used += 1;
                    draws[used - 1]
                },
            );
            (v, s, a, used)
        }

        /// 0x005ACCF4-0x005ACD06: with the spread exactly 0 in both x and y ApplyMovementSpread is not called: nothing
        /// is drawn, not even its chance draw, and the velocity is left, however sure the delay makes the spread.
        #[test]
        fn a_zero_spread_in_x_and_y_calls_no_spread_and_draws_nothing() {
            let (v, _, _, used) = spin_step(Vec3::new(1.0, 2.0, 3.0), 0.0, 0.0, [0.0, 0.0], 1000.0, 0.0, 0.5, &[]);
            assert_eq!(used, 0);
            assert_eq!(v, Vec3::new(1.0, 2.0, 3.0));
        }

        /// 0x005ACD08-0x005ACD14: a spread in x or in y, a NaN one too, calls ApplyMovementSpread with the velocity,
        /// forward, spreads, delay and dt; its velocity is the particle's, its chance draw over the delay included.
        #[test]
        fn a_spread_in_x_or_y_calls_the_spread_with_the_particles_values() {
            let v = Vec3::new(1.0, 0.0, 0.0);
            let draws = [0, 5000, 25000];
            for spread in [[0.5, 0.0], [0.0, 0.75], [0.5, 0.75], [f32::NAN, 0.0], [0.0, f32::NAN]] {
                let (got, _, _, used) = spin_step(v, 0.0, 0.0, spread, 1.0, 0.0, 0.5, &draws);
                let (want, want_used) = spread_with(v, Vec3::new(0.0, 0.0, 1.0), spread, 1.0, 0.5, &draws);
                assert_eq!(used, want_used, "{spread:?}");
                assert_eq!(
                    got.to_array().map(f32::to_bits),
                    want.to_array().map(f32::to_bits),
                    "{spread:?}"
                );
                assert!(used >= 1);
            }
            // The chance draw over delay x dt: the one draw made, the velocity left.
            let over = (0.6 / crate::random::UNIT_SCALE) as u32;
            assert_eq!(
                spin_step(v, 0.0, 0.0, [0.5, 0.0], 1.0, 0.0, 0.5, &[over]),
                (v, 0.0, 0.0, 1)
            );
        }

        /// 0x005ACD14 before 0x005ACD1F: the spread turns the velocity as it would alone, whatever the spin and its
        /// acceleration; the spin's step changes no velocity.
        #[test]
        fn the_spread_runs_first_and_the_spin_never_moves_the_velocity() {
            let v = Vec3::new(1.0, 0.0, 0.0);
            let draws = [0, 9000];
            let (want, _) = spread_with(v, Vec3::new(0.0, 0.0, 1.0), [0.25, 0.0], 1.0, 0.5, &draws);
            let (still, ..) = spin_step(v, 0.0, 0.0, [0.25, 0.0], 1.0, 0.0, 0.5, &draws);
            let (spun, ..) = spin_step(v, 3.0, 1.0, [0.25, 0.0], 1.0, 4.0, 0.5, &draws);
            assert_eq!(still, want);
            assert_eq!(spun, want);
            let (unspread, ..) = spin_step(v, 3.0, 1.0, [0.0, 0.0], 1.0, 4.0, 0.5, &[]);
            assert_eq!(unspread, v);
        }

        /// 0x005ACD1F-0x005ACD31: an acceleration not exactly 0 (a NaN too) makes the spin acceleration x dt + spin;
        /// one of 0 leaves it as it was, bit for bit (-0 stays -0).
        #[test]
        fn the_spin_gains_its_acceleration_times_dt_unless_that_is_0() {
            let (_, spin, ..) = spin_step(Vec3::new(1.0, 0.0, 0.0), 0.5, 0.0, [0.0, 0.0], 0.0, 2.0, 0.25, &[]);
            assert_eq!(spin, 1.0);
            let (_, spin, ..) = spin_step(Vec3::new(1.0, 0.0, 0.0), 0.5, 0.0, [0.0, 0.0], 0.0, -4.0, 0.25, &[]);
            assert_eq!(spin, -0.5);
            let (_, spin, ..) = spin_step(Vec3::new(1.0, 0.0, 0.0), -0.0, 0.0, [0.0, 0.0], 0.0, 0.0, 0.25, &[]);
            assert_eq!(spin.to_bits(), (-0.0f32).to_bits());
            let (_, spin, ..) = spin_step(Vec3::new(1.0, 0.0, 0.0), 0.5, 0.0, [0.0, 0.0], 0.0, f32::NAN, 0.25, &[]);
            assert!(spin.is_nan());
        }

        /// 0x005ACD34-0x005ACD41: the angle gains dt x the spin after its acceleration x [`TWO_PI`].
        #[test]
        fn the_angle_gains_dt_times_the_new_spin_times_two_pi() {
            let (_, spin, angle, _) = spin_step(Vec3::new(1.0, 0.0, 0.0), 0.5, 1.0, [0.0, 0.0], 0.0, 2.0, 0.25, &[]);
            assert_eq!(spin, 1.0);
            let want = (0.25 * 1.0 * f64::from(TWO_PI) + 1.0) as f32;
            assert_eq!(angle, want);
            // With the spin before its acceleration it would be a half of that turn.
            let old = (0.25 * 0.5 * f64::from(TWO_PI) + 1.0) as f32;
            assert_ne!(angle, old);
            let (_, _, angle, _) = spin_step(Vec3::new(1.0, 0.0, 0.0), -2.0, 0.5, [0.0, 0.0], 0.0, 0.0, 0.5, &[]);
            assert_eq!(angle, (0.5 * -2.0 * f64::from(TWO_PI) + 0.5) as f32);
            assert_eq!(TWO_PI, std::f32::consts::TAU);
        }

        /// 0x005ACD1F-0x005ACD41: no spin and no acceleration leave both the spin and the angle.
        #[test]
        fn no_spin_and_no_acceleration_leave_the_spin_and_the_angle() {
            let (v, spin, angle, used) = spin_step(Vec3::new(1.0, 0.0, 0.0), 0.0, 0.75, [0.0, 0.0], 1.0, 0.0, 0.5, &[]);
            assert_eq!((v, spin, angle, used), (Vec3::new(1.0, 0.0, 0.0), 0.0, 0.75, 0));
        }

        /// A target at `position`, its pull `attraction` within `radius`, killing on a hit or not.
        fn aim(position: Vec3, attraction: f32, radius: f32, kill_when_hit: bool) -> MeshParticleTarget {
            MeshParticleTarget {
                position,
                attraction,
                radius,
                kill_when_hit,
                mesh_particle: true,
            }
        }

        /// 0x005AC974 compares the speed's step with the distance taken before the pull (0x005AC868), not what the pull
        /// left.
        #[test]
        fn the_hit_reads_the_distance_from_before_the_pull() {
            // Moved to 0.5, the target 1 m on; pulled 0.75 m, 0.25 m left; the step of 0.5 m passes that but not the 1
            // m.
            let target = Some(aim(Vec3::new(1.5, 0.0, 0.0), 6.0, MESH_PARTICLE_EVERYWHERE, true));
            let (p, v, age) = moved(Vec3::new(4.0, 0.0, 0.0), target, 0.125);
            assert_eq!(p, Vec3::new(1.25, 0.0, 0.0));
            assert_eq!(v, Vec3::new(4.0, 0.0, 0.0));
            assert_eq!(age, 0.5);
        }

        /// 0x005AC69A-0x005AC762: v' = (v + v a dt) + A dt, the two additions in that order.
        #[test]
        fn the_velocity_takes_its_own_acceleration_then_the_worlds() {
            let (_, v, _) = step(
                Vec3::ZERO,
                Vec3::new(1.0, 2.0, 4.0),
                0.25,
                0.5,
                Vec3::new(1.0, 0.0, -2.0),
                0.0,
                None,
                0.25,
            );
            assert_eq!(v, Vec3::new(1.375, 2.25, 4.0));
            // 1 + 2^-24 rounds back to 1 before the world's 2^-24 is added; the other order would reach 1 + 2^-23.
            let tiny = f32::EPSILON / 2.0;
            let (_, v, _) = step(
                Vec3::ZERO,
                Vec3::new(1.0, 0.0, 0.0),
                1.0,
                tiny,
                Vec3::new(tiny, 0.0, 0.0),
                0.0,
                None,
                1.0,
            );
            assert_eq!(v.x, 1.0);
        }

        /// 0x005AC765-0x005AC7E4: the position moves by (v' + (v a dt / 2 + A dt / 2) dt) dt.
        #[test]
        fn the_position_moves_by_the_new_velocity_and_half_the_change() {
            let (p, _, _) = step(
                Vec3::ZERO,
                Vec3::new(1.0, 2.0, 4.0),
                0.25,
                0.5,
                Vec3::new(1.0, 0.0, -2.0),
                0.0,
                None,
                0.25,
            );
            assert_eq!(p, Vec3::new(0.355_468_75, 0.570_312_5, 1.0));
        }

        /// 0x005AC7D1-0x005AC81E: z falls by (t^2 - (t - dt)^2) / 2 x -9.8 x gravity, t being the age given (already
        /// aged); the velocity is left.
        #[test]
        fn gravity_drops_the_place_between_the_age_less_dt_and_the_age() {
            let (p, v, _) = step(Vec3::ZERO, Vec3::ZERO, 1.0, 0.0, Vec3::ZERO, 2.0, None, 0.5);
            let fall = (1.0 - 0.25) * MESH_PARTICLE_HALF * MESH_PARTICLE_FALL * 2.0;
            assert_eq!(p, Vec3::new(0.0, 0.0, fall));
            assert_eq!(v, Vec3::ZERO);
        }

        /// 0x005AC821: without a target there is neither a pull nor a hit.
        #[test]
        fn without_a_target_there_is_no_pull_and_no_hit() {
            let (p, v, age) = moved(Vec3::new(8.0, 0.0, 0.0), None, 0.5);
            assert_eq!(p, Vec3::new(4.0, 0.0, 0.0));
            assert_eq!(v, Vec3::new(8.0, 0.0, 0.0));
            assert_eq!(age, 0.5);
        }

        /// 0x005AC86C-0x005AC8B9: from 1e-6 off the pull runs along d times the float reciprocal of the distance;
        /// nearer, along the velocity normalised (`Vector3::Normalized`), (1, 0, 0) for none.
        #[test]
        fn the_pull_runs_along_the_target_or_nearer_along_the_velocity() {
            let (p, _, _) = moved(Vec3::ZERO, Some(aim(Vec3::new(3.0, 4.0, 0.0), 10.0, -1.0, false)), 0.5);
            let k = 1.0f32 / 5.0;
            assert_eq!(p, Vec3::new(5.0 * (k * 3.0), 5.0 * (k * 4.0), 0.0));
            // Moved onto the target by its velocity: the pull goes on along the velocity.
            let (p, _, _) = moved(
                Vec3::new(0.0, 2.0, 0.0),
                Some(aim(Vec3::new(0.0, 1.0, 0.0), 2.0, -1.0, false)),
                0.5,
            );
            assert_eq!(p, Vec3::new(0.0, 2.0, 0.0));
            let (p, _, _) = moved(Vec3::ZERO, Some(aim(Vec3::ZERO, 2.0, -1.0, false)), 0.5);
            assert_eq!(p, Vec3::new(1.0, 0.0, 0.0));
        }

        /// 0x005AC8BE-0x005AC937: radius -1 pulls by attraction x dt anywhere; else only strictly within the radius
        /// (never for one of 0 or less), (1 - distance / radius) x attraction x dt; a negative attraction pushes; the
        /// velocity is left.
        #[test]
        fn the_pull_falls_off_to_the_radius_and_reaches_everywhere_at_minus_1() {
            let pulled = |radius: f32, attraction: f32| {
                moved(
                    Vec3::ZERO,
                    Some(aim(Vec3::new(2.0, 0.0, 0.0), attraction, radius, false)),
                    0.5,
                )
            };
            assert_eq!(pulled(4.0, 2.0).0, Vec3::new(0.5, 0.0, 0.0));
            assert_eq!(pulled(4.0, 2.0).1, Vec3::ZERO);
            assert_eq!(pulled(2.0, 2.0).0, Vec3::ZERO, "at the radius: none");
            assert_eq!(pulled(-3.0, 2.0).0, Vec3::ZERO, "a negative radius: none");
            assert_eq!(pulled(0.0, 2.0).0, Vec3::ZERO);
            assert_eq!(pulled(MESH_PARTICLE_EVERYWHERE, 2.0).0, Vec3::new(1.0, 0.0, 0.0));
            assert_eq!(pulled(MESH_PARTICLE_EVERYWHERE, -2.0).0, Vec3::new(-1.0, 0.0, 0.0));
        }

        /// 0x005AC93A-0x005AC985: with the kill flag, a speed x dt past the distance (taken before the pull) ages the
        /// particle -1, even with no pull; equal does not.
        #[test]
        fn a_hit_is_the_speeds_step_past_the_distance() {
            // Moved to -1, the target 0.5 on: 1 m in the step passes it.
            let hit = |target: f32, kill: bool| {
                moved(
                    Vec3::new(-1.0, 0.0, 0.0),
                    Some(aim(Vec3::new(target, 0.0, 0.0), 0.0, 0.0, kill)),
                    1.0,
                )
                .2
            };
            assert_eq!(hit(-1.5, true), MESH_PARTICLE_EVERYWHERE);
            assert_eq!(hit(-2.0, true), 0.5, "equal is no hit");
            assert_eq!(hit(-1.5, false), 0.5);
        }
    }
}
