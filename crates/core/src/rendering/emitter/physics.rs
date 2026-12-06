//! A physics emitter's particles as bodies (`PhysicsSpriteParticle`: `CreatePhysicsActor` 0x00554080,
//! `UpdateFromPhysics` 0x00554220, `OnContact` 0x00554280).
//!
//! The area's rule is short: a birth makes a body of the physics scene (a sphere of radius 0.1, of the emitter's
//! material, falling or not); each step the body is pushed by the emitter's world-axis acceleration and the particle
//! takes only its position from it; a body of an emitter that can splat lands where it touches the world, and the
//! particle goes, leaving a splat. The exe hands all of this to PhysX. Paragon's level has no scene that simulates
//! particles, so [`step_body`] stands for it: a sphere swept over the level's statics through the host's
//! [`ParticleScene`], with a bounce from the material's restitution and friction (the response is Paragon's; the exe's
//! is PhysX's).

use super::blueprint::{AgeKey, Emitter};
use super::fill::evaluate_age_map;
use super::particle::{Particle, life_share};
use super::sim::{Live, ParticleScene};
use crate::math::Vec3;

/// The static friction every physics emitter's material is given (the float at 0x00AE7104, stored at 0x00550440).
pub const PARTICLE_STATIC_FRICTION: f32 = 0.5;

/// The contact material a physics emitter's particles are made of (`Physics::MaterialPrototype` 0x0081CCF0;
/// `RegisterPhysics` 0x00550370 registers it for a physics emitter only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleMaterial {
    /// The emitter's Friction.
    pub dynamic_friction: f32,
    /// [`PARTICLE_STATIC_FRICTION`], whatever the emitter.
    pub static_friction: f32,
    /// The emitter's Bounciness.
    pub restitution: f32,
}

/// `RegisterPhysics` (0x00550370): a physics emitter's material, none for any other.
pub fn register_physics(is_physics_emitter: bool, bounciness: f32, friction: f32) -> Option<ParticleMaterial> {
    is_physics_emitter.then_some(ParticleMaterial {
        dynamic_friction: friction,
        static_friction: PARTICLE_STATIC_FRICTION,
        restitution: bounciness,
    })
}

/// How far off the contact a landed particle is put, along the reversed contact normal (the double at 0x00AE7FF0).
const CONTACT_OFFSET: f32 = 0.01;

/// `OnContact` (0x00554280): where a particle that touched something lands, which its splat is laid at: the contact
/// point plus the reversed contact `normal` times 0.01.
pub fn on_contact(point: Vec3, normal: Vec3) -> Vec3 {
    point - normal * CONTACT_OFFSET
}

/// Where a body of `radius` touching with its centre at `centre` lands: its touch, the centre less the radius along the
/// touch's `outward` normal, put off the surface as [`on_contact`] puts it. The sweep's touch stands for the contact
/// record the exe's scene reports (BeginUpdate 0x0046E040).
pub fn landing(centre: Vec3, outward: Vec3, radius: f32) -> Vec3 {
    on_contact(centre - outward * radius, -outward)
}

/// The radius a body is made with (`CreatePhysicsActor` 0x00554080).
pub const BIRTH_RADIUS: f32 = 0.1;

/// The least radius Paragon sweeps a body with, so that a particle the age map shrinks to nothing still meets the
/// world: the exe's actor keeps whatever radius its fill gives it.
const LEAST_SWEPT_RADIUS: f32 = 1e-3;

/// The fall a body has when its emitter's gravity is on: the physics scene's gravity, taken as the -9.8 m/s² the
/// sprite's own fall uses (`SpriteParticle::Update` 0x0057BF30).
pub const SCENE_GRAVITY: f32 = 9.8;

/// The radius a body is given by its emitter's fill (`SetActorRadius` 0x00553FB0, from the fills at 0x00551908 and
/// 0x00551EFE): the larger of its two half-extents, the age map's scales at its share of life times the live
/// multipliers and its size, times `scale` ([`actor_radius_scale`]).
pub fn set_actor_radius(age_map: &[AgeKey], live: &Live, p: &Particle, scale: f32) -> f32 {
    let (_, sa, sb) = evaluate_age_map(age_map, life_share(p));
    (sa.abs() * live.scale_x.abs()).max(sb.abs() * live.scale_y.abs()) * p.size.abs() * scale
}

/// The object's scale a body's radius takes: once from the plain vertex's fill (0x00551908), not at all from the
/// tangent vertex's (0x00551990).
pub fn actor_radius_scale(tangents: bool, scale: f32) -> f32 {
    if tangents { 1.0 } else { scale }
}

/// Whether a body made under an emitter's `gravity` falls (`PhysicsParticleActor::Create` 0x0081AD50:
/// `if (gravity <= 0.0f) raiseBodyFlag(NX_BF_DISABLE_GRAVITY)`, the gravity being the emitter's multiplier as
/// `CreatePhysicsActor` 0x00554080 reads it then). A NaN is not 0 or under: it falls.
pub fn body_falls(gravity: f32) -> bool {
    gravity > 0.0 || gravity.is_nan()
}

/// One step of a body (`UpdateFromPhysics` 0x00554220 and the physics scene behind it): pushed by `acceleration` (the
/// emitter's world-axis acceleration, `AddForce` 0x00819E30 in acceleration mode, 0x00554243) and, where the body was
/// made to fall, the scene's gravity ([`body_falls`]: decided once, with the emitter's gravity as it is when the body is
/// made, and kept whatever the gravity becomes; Paragon makes the body at the particle's first step); the particle takes
/// the body's place. Gives the landing place where the body touched the world and its emitter can splat: the particle is
/// then dead. Its velocity stays its birth velocity, which its facing reads; the body keeps its own.
///
/// The body is the scene's and moves only as the scene steps (`PhysicsScene::Simulate` 0x0082CCC0, fixed 1/30 s
/// substeps, [`crate::physics::physics_scene::SceneClock`]): `physics` is the time the scene stepped by this frame, and
/// a frame with none leaves the body where it is and touches nothing (the scene's contacts come with its step). `dt` is
/// the emitter's own step, whose first marks the body's birth radius.
pub fn step_body(
    p: &mut Particle,
    emitter: &Emitter,
    live: &Live,
    acceleration: Vec3,
    radius_scale: f32,
    scene: Option<&dyn ParticleScene>,
    dt: f32,
    physics: f32,
) -> Option<Vec3> {
    let material = register_physics(true, emitter.bounciness, emitter.friction)?;
    let falls = *p.falls.get_or_insert_with(|| body_falls(live.gravity));
    if physics <= 0.0 {
        return None;
    }
    let gravity = if falls { -SCENE_GRAVITY } else { 0.0 };
    let pushed = p.body + (acceleration + Vec3::new(0.0, 0.0, gravity)) * physics;
    let to = p.position + pushed * physics;
    let radius = if p.age <= dt {
        BIRTH_RADIUS
    } else {
        set_actor_radius(&emitter.age_map, live, p, radius_scale).max(LEAST_SWEPT_RADIUS)
    };
    if emitter.can_particles_splat && scene.is_some_and(|s| s.particle_touches(p.position, radius)) {
        return Some(landing(p.position, Vec3::Z, radius));
    }
    let Some((centre, normal)) = scene.and_then(|s| s.particle_sweep(p.position, to, radius)) else {
        p.position = to;
        p.body = pushed;
        return None;
    };
    if emitter.can_particles_splat {
        return Some(landing(centre, normal, radius));
    }
    let along = pushed.dot(normal);
    let tangent = pushed - normal * along;
    p.position = centre;
    p.body = tangent * (1.0 - material.dynamic_friction).clamp(0.0, 1.0) - normal * along * material.restitution;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `OnContact` 0x00554280 (0x005543DB-0x00554413): the particle goes at the contact point plus the reversed normal
    /// times 0.01.
    #[test]
    fn on_contact_puts_the_particle_off_the_point_against_the_normal() {
        assert_eq!(
            on_contact(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.0, -1.0)),
            Vec3::new(1.0, 2.0, 3.0 + 0.01_f32)
        );
        assert_eq!(
            on_contact(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(-0.01, 0.0, 0.0)
        );
    }

    /// `OnContact` 0x00554280: a zero normal leaves the particle on the contact point.
    #[test]
    fn on_contact_with_no_normal_stays_on_the_point() {
        assert_eq!(
            on_contact(Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO),
            Vec3::new(4.0, 5.0, 6.0)
        );
    }

    /// A body's gravity is decided when it is made: `0x0081AD50` disables it for a gravity of 0 or under, a NaN falls.
    #[test]
    fn a_body_falls_unless_its_emitters_gravity_is_zero_or_under() {
        assert!(body_falls(1.0));
        assert!(body_falls(f32::NAN));
        assert!(!body_falls(0.0));
        assert!(!body_falls(-2.0));
    }

    #[test]
    fn an_emitter_that_is_not_physics_registers_no_material() {
        assert_eq!(register_physics(false, 0.5, 0.25), None);
    }

    #[test]
    fn a_physics_emitters_dynamic_friction_is_its_friction() {
        let m = register_physics(true, 0.75, 0.25).unwrap();
        assert_eq!(m.dynamic_friction, 0.25);
    }

    #[test]
    fn a_physics_emitters_static_friction_is_half_whatever_its_numbers() {
        for (bounciness, friction) in [(0.75, 0.25), (0.0, 0.0), (2.0, 3.0)] {
            let m = register_physics(true, bounciness, friction).unwrap();
            assert_eq!(m.static_friction, PARTICLE_STATIC_FRICTION);
        }
    }

    #[test]
    fn a_physics_emitters_restitution_is_its_bounciness() {
        let m = register_physics(true, 0.75, 0.25).unwrap();
        assert_eq!(m.restitution, 0.75);
    }

    #[test]
    fn a_physics_emitters_numbers_pass_unclamped() {
        let m = register_physics(true, -0.5, 1.5).unwrap();
        assert_eq!(
            m,
            ParticleMaterial {
                dynamic_friction: 1.5,
                static_friction: PARTICLE_STATIC_FRICTION,
                restitution: -0.5,
            }
        );
    }
}
