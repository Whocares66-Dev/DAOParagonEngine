//! A particle's birth (0x00552AF0, 0x0057C520, a ribbon's joint 0x00584A90, through 0x0053F980): where it is born, on
//! the emitter's move, in a spawn volume or on the owner's shapes, and the direction and speed it leaves with.

mod volume;

#[cfg(test)]
mod dispatch_tests;
#[cfg(test)]
mod emitter_birth_tests;
#[cfg(test)]
mod spawn_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod volume_box_mesh_tests;
#[cfg(test)]
mod volume_sphere_cylinder_tests;

use super::blueprint::Emitter;
use super::particle::Particle;
use super::sim::{Lcg, Live, NodeFrame};
use crate::emitter::orientation::{Axes, Eye};
use paragon_math::math::Vec3;
use volume::sample_volume;

pub use volume::sample_shape;

/// `GraphicsStructures::ObjectNodeEmitter::Birth` (0x0053F980): a particle's place and velocity.
/// - With a spawn volume (the blueprint's +0x130 bit 0x40), its sample (`SampleSpawnVolume` 0x00560010) through the
///   node's matrix (+0x60, `MultiplyVector4` 0x004D3730 of (p, 1) over its w, 0x004D4650), its normal turned by the
///   node's orientation (+0x490, `Quaternion::RotateVector` 0x004CB6D0). Else the place given, and the direction given
///   (here an owner's shape's) or the matrix times (0, 0, 1, 0), not normalised (0x0053FA72-0x0053FA95): a scaled
///   model's particles fly the faster. The matrix at +0x60 is the node's world, scale and all (0x0055E9D0 makes the
///   node's world with it).
/// - SpawnDirectionTracksTarget (+0x131 bit 0x80): the direction is replaced by (target (+0x380) - place) normalised
///   (`Vector3::Normalized` 0x00451A30, (1, 0, 0) for one at the place).
/// - The spreads, X then Y, each unless exactly 0 (a NaN spreads, `TEST AH, 0x44`/`JNP` at 0x0053FAE7, 0x0053FB9F): a
///   draw s, the angle the float s * spread, about the node's turned unit x, then y (`Vector3::RotateAboutAxis`
///   0x0053DFA0, [`Vec3::rotate_about_axis`]).
/// - The speed, a draw always: the float s * SpeedRange (+0x350) + Speed (+0x34C), the direction times it.
/// - InheritVelocityInsteadOfPos (+0x131 bit 0x08): plus the frame's move times the step's float reciprocal
///   (`DivideScalar` 0x004D47E0, [`Vec3::divide_scalar`]), the caller's `inherited`.
fn object_node_emitter_birth(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: NodeFrame,
    (x_axis, y_axis): (Vec3, Vec3),
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> (Vec3, Vec3) {
    let (position, direction) = match (&emitter.spawn_volume, placed) {
        (Some(volume), _) => {
            let (p, n) = sample_volume(volume, random);
            (now.matrix.transform_point(p), now.orientation.rotate(n))
        }
        // On an owner's shape: a point and the direction, both in the level's space.
        (None, Some((p, d))) => (p, d),
        (None, None) => (at, now.matrix.transform_vector(Vec3::Z)),
    };
    let mut direction = aim.map_or(direction, |target| (target - position).normalized());
    let mut spread = |direction: Vec3, axis: Vec3, by: f32| {
        let angle = random.signed_unit() * by;
        direction.rotate_about_axis(axis, angle)
    };
    let [spread_x, spread_y] = live.spawn_spread;
    if spread_x != 0.0 {
        direction = spread(direction, x_axis, spread_x);
    }
    if spread_y != 0.0 {
        direction = spread(direction, y_axis, spread_y);
    }
    let speed = random.signed_unit() * live.speed_range + live.speed;
    (position, direction * speed + inherited)
}

/// A particle's birth (0x00552AF0 and 0x0057C520 for a sprite, 0x00584A90 for a ribbon's joint,
/// both through 0x0053F980): at `at` on the emitter's move, or with a spawn volume at its sample
/// in the emitter's space; its direction the emitter's +z or the volume's normal, spread.
pub fn birth(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: NodeFrame,
    x_axis: Vec3,
    y_axis: Vec3,
    linked: bool,
    aim: Option<Vec3>,
    inherited: Vec3,
    eye: &Eye,
    random: &mut Lcg,
) -> Particle {
    if linked {
        return object_node_emitter_sprite_linked_spawn_particle(
            emitter,
            live,
            at,
            placed,
            now,
            (x_axis, y_axis),
            aim,
            inherited,
            random,
        );
    }
    object_node_emitter_sprite_spawn_particle(
        emitter,
        live,
        at,
        placed,
        now,
        (x_axis, y_axis),
        aim,
        inherited,
        eye,
        random,
    )
}

/// A value drawn about `base`: `s * range + base`, `s` a signed draw.
fn drawn(random: &mut Lcg, range: f32, base: f32) -> f32 {
    random.signed_unit() * range + base
}

/// A ribbon's joint (`ObjectNodeEmitterSpriteLinked::SpawnParticle` 0x00584A90): its life the blueprint's Life alone
/// (its inverse unguarded), age 0; two draws, its spin `s * range + spin` and its size `s * ScaleRange + 1`; then its
/// place and velocity ([`object_node_emitter_birth`]) with no direction given: an owner's shape gives its point, never
/// its direction, which is the node's z. A joint has no angle, frame or axes of its own.
fn object_node_emitter_sprite_linked_spawn_particle(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: NodeFrame,
    axes: (Vec3, Vec3),
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> Particle {
    let spin = drawn(random, live.spin_range, live.spin);
    let size = drawn(random, live.scale_range, 1.0);
    let at = placed.map_or(at, |(p, _)| p);
    let (position, velocity) = object_node_emitter_birth(emitter, live, at, None, now, axes, aim, inherited, random);
    Particle {
        position,
        velocity,
        body: velocity,
        falls: None,
        age: 0.0,
        inv_life: 1.0 / live.life,
        size,
        spin,
        angle: 0.0,
        frame: 0.0,
        axes: Axes::default(),
    }
}

/// A sprite particle's birth (`ObjectNodeEmitterSprite::SpawnParticle` 0x00552AF0), its draws in the exe's order: its
/// life `s * LifeRange + Life`, Life itself where that is not above 0 (a Life of 0 gives an infinite inverse); its
/// spin; its size `s * ScaleRange + 1`; its start frame, a unit draw with FlipbookRandomStartFrame, else 0; its place
/// and velocity ([`object_node_emitter_birth`]); then its angle and axes (`InitOrientation` 0x0057C520).
fn object_node_emitter_sprite_spawn_particle(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: NodeFrame,
    (x_axis, y_axis): (Vec3, Vec3),
    aim: Option<Vec3>,
    inherited: Vec3,
    eye: &Eye,
    random: &mut Lcg,
) -> Particle {
    let mut life = drawn(random, live.life_range, live.life);
    if life <= 0.0 {
        life = live.life;
    }
    let spin = drawn(random, live.spin_range, live.spin);
    let size = drawn(random, live.scale_range, 1.0);
    let frame = if emitter.flipbook_random_start_frame {
        random.unit()
    } else {
        0.0
    };
    let (position, velocity) =
        object_node_emitter_birth(emitter, live, at, placed, now, (x_axis, y_axis), aim, inherited, random);
    // The initial rotation last (`InitOrientation` 0x0057C520, after `Birth`).
    let angle = sprite_particle_init_orientation(emitter, random);
    // InitOrientation's axes; facing 1's are the node's turned x, y and z (GetXAxis, GetYAxis, GetZAxis of +0x490), the
    // node's matrix `now` turning each, made unit, as the birth's x and y are.
    let z_axis = now.orientation.z_axis();
    let mut axes = Axes::default();
    crate::emitter::orientation::sprite_particle_init_orientation(
        emitter.orientation_behavior,
        eye,
        position,
        velocity,
        [x_axis, y_axis, z_axis],
        angle,
        &mut axes,
    );
    Particle {
        position,
        velocity,
        body: velocity,
        falls: None,
        age: 0.0,
        inv_life: 1.0 / life,
        size,
        spin,
        angle,
        frame,
        axes,
    }
}

/// A sprite's starting angle (`InitOrientation` 0x0057C520): `s * InitialRotationRange + InitialRotation`, the
/// blueprint's values, not the live ones. Its axes are
/// [`crate::emitter::orientation::sprite_particle_init_orientation`]'s at this angle.
fn sprite_particle_init_orientation(emitter: &Emitter, random: &mut Lcg) -> f32 {
    random.signed_unit() * emitter.initial_rotation_range + emitter.initial_rotation
}
