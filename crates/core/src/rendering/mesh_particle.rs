//! A mesh emitter's particle (`GraphicsStructures::MeshParticle`): the turn its model is drawn at.
//!
//! A mesh particle's step (`MeshParticle::Update` 0x005AC5E0, from `ObjectNodeEmitterMesh<MeshParticle>::Update`
//! 0x00583F80 after the particle has aged).

use crate::math::{Quat, Vec3};
use crate::rendering::emitter::blueprint::AgeKey;
use crate::rendering::emitter::fill::{Colour, evaluate_age_map};
use crate::rendering::emitter::sim::{Live, Particle, life_share};

/// How a mesh emitter's particle is drawn: its model's colour, one uniform scale, place and turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshParticleLook {
    /// The submission's +0xD0.
    pub colour: Colour,
    /// The model's scale (the +0xAC call at 0x005838E1).
    pub scale: f32,
    /// The particle's place (slot +0x14 with the particle, 0x005838AA).
    pub at: Vec3,
    /// The model's turn (slot +0x1C, 0x005838CD).
    pub turn: Quat,
}

/// `GraphicsStructures::ObjectNodeEmitterMesh<MeshParticle>::Render` (0x00583640), how many of `count` particles are
/// drawn: none with the opacity (+0x360) at 0 or below, else all of them, in order (0x0058370C-0x00583912). The test is
/// 0 against the opacity (`FLDZ` / `FCOMP` / `TEST AH, 0x1` / `JZ` at 0x00583674-0x00583681): only C0 clear leaves, so
/// an opacity that is not a number, comparing unordered with C0 set, is not turned away.
pub fn object_node_emitter_mesh_shown(opacity: f32, count: usize) -> usize {
    if opacity <= 0.0 { 0 } else { count }
}

/// `GraphicsStructures::ObjectNodeEmitterMesh<MeshParticle>::Render` (0x00583640), one particle's look:
/// - The particle's share of life as `GetPercentLifeElapsed` gives it, inlined (0x00583769-0x005837B5, [`life_share`]).
/// - The age map there ([`evaluate_age_map`], the call at 0x00583802), its tail (0x0056098A) multiplying the colour by
///   the emitter's colour multiplier (+0x21C) and ScaleX by its multiplier (+0x22C), then by the particle's size (+0x28);
///   the model's scale call (slot +0xAC, 0x005838E1) is passed that ScaleX alone (`FLD [ESP + 0x2c]` at 0x005838CF).
/// - The alpha times the opacity (0x00583807), not saturated; then, where the blueprint answers its slot +0x28 (its
///   UseVariationTint), every channel times the owner's tint (+0x2D4, 0x00583826-0x00583859), after the opacity.
/// - Its place the particle's, its turn [`get_orientation`] with the emitter's up axis (+0x280, 0x005838BC).
pub fn object_node_emitter_mesh_render(
    age_map: &[AgeKey],
    up_axis: Vec3,
    live: &Live,
    p: &Particle,
    opacity: f32,
    tint: Option<Colour>,
) -> MeshParticleLook {
    let (key, scale_x, _) = evaluate_age_map(age_map, life_share(p));
    let mut colour: Colour = std::array::from_fn(|i| live.colour[i] * key[i]);
    colour[3] *= opacity;
    if let Some(tint) = tint {
        colour = std::array::from_fn(|i| tint[i] * colour[i]);
    }
    MeshParticleLook {
        colour,
        scale: scale_x * live.scale_x * p.size,
        at: p.position,
        turn: get_orientation(p.velocity, up_axis, p.axes.a, p.angle),
    }
}

/// `GraphicsStructures::MeshParticle::GetOrientation` (0x005ACA20): the turn of a mesh particle's model. Where its velocity's
/// squared length (y² + x² + z² on the x87 stack, stored as a float, 0x005ACA3E) is over 0 the emitter's up axis is turned
/// onto the velocity (`Quaternion::FromTo` 0x004EDF80 from the up axis to the velocity, the call at 0x005ACA9C); at 0 or a
/// NaN (the `jp` at 0x005ACA51) it is [`Vec3::Z`] turned onto the up axis instead. That turn is then multiplied by the roll,
/// `FromAxisAngle` (0x004CBC40) of the roll axis as it is, not made unit, and the angle (`Multiply` 0x004CB640: turn * roll,
/// 0x005ACAD9).
pub fn get_orientation(velocity: Vec3, up_axis: Vec3, roll_axis: Vec3, angle: f32) -> Quat {
    let [x, y, z] = velocity.to_array().map(f64::from);
    let squared = ((y * y + x * x) + z * z) as f32;
    let turn = if squared > 0.0 {
        Quat::from_to(up_axis, velocity)
    } else {
        Quat::from_to(Vec3::Z, up_axis)
    };
    turn * Quat::from_axis_angle(roll_axis, angle)
}

/// The double 1.0 at 0x00ADE218 (`FSUB` at 0x005ACC31, 0x005ACCA2) centring a draw on 0.
pub const MESH_PARTICLE_SIGNED_SHIFT: f64 = 1.0;

/// `GraphicsStructures::MeshParticle::ApplyMovementSpread` (0x005ACB00): now and then, the velocity turned by a random
/// share of the spreads. `draw` gives the next 15 bits of the mesh particles' stream (MSVC's `rand`, 0x00C323A4).
/// - A first draw times [`crate::random::UNIT_SCALE`], as a float, against the delay (params +0x4C) times `dt`, as a float:
///   only at or under it does the rest run (`FCOMPP` / `TEST AH, 0x1` at 0x005ACB54; a NaN does not).
/// - Two axes from the velocity before any turn: c1 = forward x v (the update context's +0x10, the camera's forward),
///   then c2 = v x c1, each component a product difference on the x87 rounded to a float (0x005ACB61-0x005ACBE9); not
///   made unit.
/// - With the spread in x (params +0x44) not exactly 0 (a NaN is not, `TEST AH, 0x44` / `JNP` at 0x005ACBFD): a draw,
///   s = rand x [`crate::random::SIGNED_UNIT_SCALE`] - [`MESH_PARTICLE_SIGNED_SHIFT`] as a float, and v turned about c1 by
///   s x spread (`RotateAboutAxis` 0x0053DFA0, at 0x005ACC50).
/// - Then the same for the spread in y (+0x48) about c2 (0x005ACC64-0x005ACCCC), turning the turned v.
pub fn mesh_particle_apply_movement_spread(
    velocity: &mut Vec3,
    forward: Vec3,
    spread: [f32; 2],
    delay: f32,
    dt: f32,
    draw: &mut impl FnMut() -> u32,
) {
    let chance = (f64::from(draw()) * crate::random::UNIT_SCALE) as f32;
    // At or under the delay's share runs; over it, or a NaN, does not.
    let runs = chance <= delay * dt;
    if !runs {
        return;
    }
    let product_difference =
        |a: f32, b: f32, c: f32, d: f32| (f64::from(a) * f64::from(b) - f64::from(c) * f64::from(d)) as f32;
    let Vec3 { x: vx, y: vy, z: vz } = *velocity;
    let Vec3 { x: ox, y: oy, z: oz } = forward;
    let c1 = Vec3::new(
        product_difference(oy, vz, oz, vy),
        product_difference(vx, oz, vz, ox),
        product_difference(vy, ox, vx, oy),
    );
    let Vec3 { x: c1x, y: c1y, z: c1z } = c1;
    let c2 = Vec3::new(
        product_difference(vy, c1z, vz, c1y),
        product_difference(vz, c1x, vx, c1z),
        product_difference(vx, c1y, vy, c1x),
    );
    for (spread, axis) in [(spread[0], c1), (spread[1], c2)] {
        if spread != 0.0 {
            let s = (f64::from(draw()) * crate::random::SIGNED_UNIT_SCALE - MESH_PARTICLE_SIGNED_SHIFT) as f32;
            *velocity = (*velocity).rotate_about_axis(axis, s * spread);
        }
    }
}

/// The float at 0x00BF9380 (`s_twoPi`, `FMUL` at 0x005ACD38) turning a mesh particle's spin, revolutions a second, into
/// radians.
pub const MESH_PARTICLE_TWO_PI: f32 = std::f32::consts::TAU;

/// `GraphicsStructures::MeshParticle::UpdateSpinAndMovementSpread` (0x005ACCE0), from
/// `ObjectNodeEmitterMesh<MeshParticle>::Update` 0x00583F80 after `MeshParticle::Update`:
/// - with a spread in x or y (params +0x44, +0x48) not exactly 0 (a NaN is not, `TEST AH, 0x44` at 0x005ACCF4-0x005ACD06),
///   [`mesh_particle_apply_movement_spread`] (0x005ACD14). The particle's byte +0x54, which skips it (0x005ACCE9), is
///   zeroed by the particle's constructor (0x005AC5D0) and written by no spawn (0x00583DC0), and is not kept;
/// - the spin (+0x2C) gains the spin's acceleration (params +0x34) times `dt` when that is not exactly 0, the product
///   and sum on the x87 and stored once (0x005ACD1F-0x005ACD31);
/// - the angle (+0x50) gains `dt` x the stored spin x [`MESH_PARTICLE_TWO_PI`], on the x87 and stored once
///   (0x005ACD34-0x005ACD41).
pub fn mesh_particle_update_spin_and_movement_spread(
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
    if spread[0] != 0.0 || spread[1] != 0.0 {
        mesh_particle_apply_movement_spread(velocity, forward, spread, delay, dt, draw);
    }
    if spin_acceleration != 0.0 {
        *spin = (f64::from(spin_acceleration) * f64::from(dt) + f64::from(*spin)) as f32;
    }
    *angle = (f64::from(dt) * f64::from(*spin) * f64::from(MESH_PARTICLE_TWO_PI) + f64::from(*angle)) as f32;
}

/// The float 1e-6 at 0x00AFDD34: the distance to the target from which the pull runs along it (0x005AC86C).
pub const MESH_PARTICLE_NEAR: f32 = 1e-6;

/// The float 1e-6 at 0x00AFDD34 as the carry reads it (0x005AC605): the step a particle's carry with its emitter's frame
/// needs more than.
pub const MESH_PARTICLE_CARRY_STEP: f32 = 1e-6;

/// The double 0.5 at 0x00AE70F8: the half of the step's change the position also takes (0x005AC6B5).
pub const MESH_PARTICLE_HALF: f64 = 0.5;

/// The double -9.8 at 0x00AFA648: the fall gravity scales (0x005AC809).
pub const MESH_PARTICLE_FALL: f64 = -9.8;

/// The fall's x and y, the 0 `FLDZ` loads at 0x005AC7F1 (stored at 0x005AC7F3 and 0x005AC7F7), added with the fall's z
/// (`ADDPS` at 0x005AC81B).
pub const MESH_PARTICLE_FALL_ACROSS: f32 = 0.0;

/// The float -1 at 0x00AE2E00: the radius that reaches everywhere (0x005AC8BE), and the age that kills a particle
/// that hit its target (0x005AC97F).
pub const MESH_PARTICLE_EVERYWHERE: f32 = -1.0;

/// The emitter's target as a mesh particle's step reads it: its place (params +0x50), attraction (+0x60), radius (+0x64)
/// and whether a hit kills (params byte +2 bit 1). Present only with the target bit (params byte +1 bit 0x40).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshParticleTarget {
    pub position: Vec3,
    pub attraction: f32,
    pub radius: f32,
    pub kill_when_hit: bool,
}

/// Whether `MeshParticle::Update` (0x005AC5E0) first carries the particle with its emitter's frame (0x005AC618-0x005AC697:
/// the position less the previous translation, turned by the previous rotation's conjugate and the rotation now, plus
/// the translation now; the velocity turned the same): with the update context's inheritance byte (+0x40, 0x005AC5F5)
/// and a `dt` over [`MESH_PARTICLE_CARRY_STEP`] (`FCOMP` / `TEST AH, 0x5` / `JP` at 0x005AC60B-0x005AC612: at or under
/// it, or a NaN, none). The carry itself is the emitter step's, one affine move for sprites and mesh particles alike,
/// where the exe turns each vector by `Quaternion::RotateVector` (0x004CB6D0) four times.
pub fn mesh_particle_update_carries(inherits: bool, dt: f32) -> bool {
    inherits && dt > MESH_PARTICLE_CARRY_STEP
}

/// `MeshParticle::Update` (0x005AC5E0) from 0x005AC69A, after the carry with the emitter's frame (0x005AC5F5-0x005AC697,
/// the emitter's step, gated by [`mesh_particle_update_carries`]): `acceleration` (params +0x24) along the velocity and `world_acceleration` (+0xA0) into the
/// velocity, the position moved by the new velocity and half the change, then the fall (`gravity`, +0x28) between the
/// age less `dt` and the age, then the pull toward the target and its hit test.
pub fn mesh_particle_update(
    position: &mut Vec3,
    velocity: &mut Vec3,
    age: &mut f32,
    acceleration: f32,
    world_acceleration: Vec3,
    gravity: f32,
    target: Option<MeshParticleTarget>,
    dt: f32,
) {
    // 0x005AC69A-0x005AC6BF: a dt and half of it, each a float.
    let ad = acceleration * dt;
    let half_ad = (MESH_PARTICLE_HALF * f64::from(ad)) as f32;
    // 0x005AC6C3-0x005AC701: the world acceleration's step, and its half.
    let world = world_acceleration * dt;
    let half = |c: f32| (MESH_PARTICLE_HALF * f64::from(c)) as f32;
    let half_world = Vec3::new(half(world.x), half(world.y), half(world.z));
    let v = *velocity;
    // 0x005AC719-0x005AC762: v + v a dt, then the world's step (two ADDPS).
    let new_v = (v + v * ad) + world;
    // 0x005AC765-0x005AC77B: the half change, v (a dt / 2) + the world's half step.
    let half_dv = v * half_ad + half_world;
    // 0x005AC780-0x005AC7E4: the position moved by (v' + half change x dt) x dt.
    let moved = *position + (new_v + half_dv * dt) * dt;
    *velocity = new_v;
    // 0x005AC7D1-0x005AC81E: the fall, (t^2 - (t - dt)^2) / 2 x -9.8 x gravity on the x87, t - dt rounded to a float.
    let t = f64::from(*age);
    let before = f64::from(*age - dt);
    let fall = ((t * t - before * before) * MESH_PARTICLE_HALF * MESH_PARTICLE_FALL * f64::from(gravity)) as f32;
    let Vec3 { x: mx, y: my, z: mz } = moved;
    *position = Vec3::new(
        mx + MESH_PARTICLE_FALL_ACROSS,
        my + MESH_PARTICLE_FALL_ACROSS,
        mz + fall,
    );
    let Some(target) = target else {
        return;
    };
    // 0x005AC82B-0x005AC868: the distance, ((dx^2 + dy^2) + dz^2) rounded to a float, then its root.
    let d = target.position - *position;
    let [dx, dy, dz] = d.to_array().map(f64::from);
    let distance = ((dx * dx + dy * dy + dz * dz) as f32).sqrt();
    // 0x005AC86C-0x005AC8B9: nearer than 1e-6 the pull runs along the velocity normalised (CALL 0x00451A30 at
    // 0x005AC889); from it on (and for a NaN, `TEST AH, 0x5` / `JP` at 0x005AC87C) along d times the float reciprocal
    // of the distance.
    let near = distance < MESH_PARTICLE_NEAR;
    let direction = if near {
        (*velocity).normalized()
    } else {
        let k = 1.0 / distance;
        d * k
    };
    // 0x005AC8BE-0x005AC912: radius -1 pulls by the attraction, else only within the radius (not at it), falling off
    // linearly to it, all on the x87 and rounded once; either times dt.
    let pull = if target.radius == MESH_PARTICLE_EVERYWHERE {
        Some(target.attraction * dt)
    } else if target.radius > distance {
        let share = 1.0 - f64::from(distance) / f64::from(target.radius);
        Some((share * f64::from(target.attraction) * f64::from(dt)) as f32)
    } else {
        None
    };
    // 0x005AC916-0x005AC937: the position moved by the pull.
    if let Some(s) = pull {
        *position += direction * s;
    }
    // 0x005AC93A-0x005AC985: a hit is the speed's step (the length rounded to a float, times dt on the x87) past the
    // distance; the particle is then aged -1.
    if target.kill_when_hit {
        let [vx, vy, vz] = velocity.to_array().map(f64::from);
        let speed = ((vx * vx + vy * vy + vz * vz) as f32).sqrt();
        if f64::from(speed) * f64::from(dt) > f64::from(distance) {
            *age = MESH_PARTICLE_EVERYWHERE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{FROM_TO_OPPOSITE_DOT, FROM_TO_OPPOSITE_TOLERANCE, NORMALIZE_MIN_LENGTH_SQUARED};

    const NO_ROLL_AXIS: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    fn close(a: Quat, b: Quat) -> bool {
        (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5 && (a.w - b.w).abs() < 1e-5
    }

    /// 0x005ACA53-0x005ACA9C: with a velocity, `FromTo` runs from the up axis to the velocity, so the up axis turned
    /// points along the velocity.
    #[test]
    fn a_moving_particle_turns_the_up_axis_onto_its_velocity() {
        let q = get_orientation(Vec3::new(3.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0), NO_ROLL_AXIS, 0.0);
        assert!(
            near(q.rotate(Vec3::new(0.0, 0.0, 1.0)), Vec3::new(1.0, 0.0, 0.0)),
            "{q:?}"
        );
        let q = get_orientation(Vec3::new(0.0, -2.0, 2.0), Vec3::new(1.0, 0.0, 0.0), NO_ROLL_AXIS, 0.0);
        let s = std::f32::consts::FRAC_1_SQRT_2;
        assert!(near(q.rotate(Vec3::new(1.0, 0.0, 0.0)), Vec3::new(0.0, -s, s)), "{q:?}");
    }

    /// 0x005ACA62-0x005ACA9C: with no velocity `FromTo` runs from (0, 0, 1) to the up axis: (0, 0, 1)
    /// turned points along the up axis, and the up axis is not turned onto (0, 0, 1).
    #[test]
    fn a_still_particle_turns_unit_z_onto_the_up_axis() {
        let q = get_orientation(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), NO_ROLL_AXIS, 0.0);
        assert!(near(q.rotate(Vec3::Z), Vec3::new(1.0, 0.0, 0.0)), "{q:?}");
        assert!(
            near(q.rotate(Vec3::new(1.0, 0.0, 0.0)), Vec3::new(0.0, 0.0, -1.0)),
            "not the up axis onto +z: {q:?}"
        );
    }

    /// 0x005ACA51: a NaN squared length is unordered against 0 and takes the `jp`, the no-velocity case.
    #[test]
    fn a_nan_velocity_is_no_velocity() {
        let up = Vec3::new(1.0, 0.0, 0.0);
        let nan = get_orientation(Vec3::new(f32::NAN, 0.0, 0.0), up, NO_ROLL_AXIS, 0.5);
        assert_eq!(nan, get_orientation(Vec3::ZERO, up, NO_ROLL_AXIS, 0.5));
        assert!(nan.to_array().iter().all(|c| c.is_finite()), "{nan:?}");
    }

    /// 0x004EDE85-0x004EDE8E: `NormalizedOrXAxis` gives +X only at or under `NORMALIZE_MIN_LENGTH_SQUARED`; on greater
    /// and on a NaN (unordered, the `jp` taken) the vector is scaled, so a NaN stays one.
    #[test]
    fn normalized_or_x_axis_scales_a_nan_and_gives_x_only_for_a_short_vector() {
        let least = NORMALIZE_MIN_LENGTH_SQUARED.sqrt();
        assert_eq!(
            Vec3::new(0.0, least * 0.9, 0.0).normalized_or_x_axis(),
            Vec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(Vec3::ZERO.normalized_or_x_axis(), Vec3::new(1.0, 0.0, 0.0));
        assert!(near(
            Vec3::new(0.0, least * 2.0, 0.0).normalized_or_x_axis(),
            Vec3::new(0.0, 1.0, 0.0)
        ));
        let nan = Vec3::new(f32::NAN, 1.0, 0.0).normalized_or_x_axis();
        assert!(nan.to_array().iter().all(|c| c.is_nan()), "{nan:?}");
    }

    /// 0x005ACA3E: a velocity squaring to 0 as a float is no velocity; one squaring past 0 but 0.001 long or less is
    /// made +X by `NormalizedOrXAxis` (0x004EDE50) inside `FromTo`.
    #[test]
    fn a_tiny_velocity_is_none_or_the_x_axis() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let none = get_orientation(Vec3::new(0.0, 1e-30, 0.0), up, NO_ROLL_AXIS, 0.0);
        assert_eq!(none, get_orientation(Vec3::ZERO, up, NO_ROLL_AXIS, 0.0));
        assert!(near(none.rotate(Vec3::Z), up));
        let short = get_orientation(Vec3::new(0.0, 0.0, 0.0005), Vec3::new(0.0, 0.0, 1.0), NO_ROLL_AXIS, 0.0);
        assert!(
            near(short.rotate(Vec3::new(0.0, 0.0, 1.0)), Vec3::new(1.0, 0.0, 0.0)),
            "{short:?}"
        );
    }

    /// 0x005ACAD2-0x005ACAD9: `Multiply` (0x004CB640) of the turn by the roll, turn on the left; with the velocity along
    /// the up axis there is no turn and the result is the roll.
    #[test]
    fn the_roll_is_multiplied_on_the_right_of_the_turn() {
        let (velocity, up, axis, angle) = (
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.8,
        );
        let turn = Quat::from_to(up, velocity);
        let roll = Quat::from_axis_angle(axis, angle);
        let q = get_orientation(velocity, up, axis, angle);
        assert!(close(q, turn * roll), "{q:?}");
        assert!(!close(q, roll * turn), "not the roll on the left");
        let alone = get_orientation(Vec3::new(0.0, 0.0, 4.0), up, axis, angle);
        assert!(close(alone, roll), "{alone:?}");
    }

    /// 0x004CBC40: the roll axis is scaled by sin(angle / 2) as it is, not made unit.
    #[test]
    fn the_roll_axis_is_not_made_unit() {
        let q = get_orientation(
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, 2.0),
            1.0,
        );
        assert!((q.z - 2.0 * 0.5f32.sin()).abs() < 1e-6, "{q:?}");
        assert!((q.w - 0.5f32.cos()).abs() < 1e-6, "{q:?}");
        assert_eq!((q.x, q.y), (0.0, 0.0));
    }

    /// 0x004EE000, 0x004EE015: `FromTo` makes both vectors unit, so their lengths do not change the turn.
    #[test]
    fn the_lengths_of_the_up_axis_and_velocity_do_not_matter() {
        let axis = Vec3::new(1.0, 0.0, 0.0);
        let unit = get_orientation(Vec3::new(0.6, 0.8, 0.0), Vec3::new(0.0, 0.0, 1.0), axis, 0.4);
        let long = get_orientation(Vec3::new(3.0, 4.0, 0.0), Vec3::new(0.0, 0.0, 7.0), axis, 0.4);
        assert!(close(unit, long), "{unit:?} {long:?}");
        let still_unit = get_orientation(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), axis, 0.4);
        let still_long = get_orientation(Vec3::ZERO, Vec3::new(0.0, 9.0, 0.0), axis, 0.4);
        assert!(close(still_unit, still_long));
    }

    /// 0x004EE071-0x004EE0FB: an up axis opposite the velocity is a half turn about +z where it is exactly (0, 1, 0)
    /// (`Vector3::Equals` 0x004D4EB0 on the vector as passed), else about +y.
    #[test]
    fn an_up_axis_opposite_the_velocity_is_a_fixed_half_turn() {
        let half_z = Quat::from_xyzw(0.0, 0.0, 1.0, 0.0);
        let half_y = Quat::from_xyzw(0.0, 1.0, 0.0, 0.0);
        assert_eq!(
            get_orientation(Vec3::new(0.0, -2.0, 0.0), Vec3::new(0.0, 1.0, 0.0), NO_ROLL_AXIS, 0.0),
            half_z
        );
        assert_eq!(
            get_orientation(Vec3::new(0.0, -2.0, 0.0), Vec3::new(0.0, 2.0, 0.0), NO_ROLL_AXIS, 0.0),
            half_y,
            "not exactly UnitY"
        );
        assert_eq!(
            get_orientation(Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), NO_ROLL_AXIS, 0.0),
            half_y
        );
        assert_eq!(
            get_orientation(Vec3::new(-1.0, 0.0, 0.0), Vec3::ZERO, NO_ROLL_AXIS, 0.0),
            half_y,
            "a zero up axis is +X, opposite the velocity"
        );
    }

    /// 0x004EE069-0x004EE095: the dot is opposite within `FROM_TO_OPPOSITE_TOLERANCE` of `FROM_TO_OPPOSITE_DOT`; a
    /// velocity further off opposite is turned onto as usual.
    #[test]
    fn opposite_is_within_the_tolerance() {
        assert_eq!(FROM_TO_OPPOSITE_DOT, -1.0);
        let up = Vec3::new(1.0, 0.0, 0.0);
        let half_y = Quat::from_xyzw(0.0, 1.0, 0.0, 0.0);
        let nearly = get_orientation(Vec3::new(-1.0, 1e-4, 0.0), up, NO_ROLL_AXIS, 0.0);
        assert_eq!(nearly, half_y);
        let off = (2.0 * (FROM_TO_OPPOSITE_TOLERANCE * 100.0)).sqrt() as f32;
        let q = get_orientation(Vec3::new(-1.0, off, 0.0), up, NO_ROLL_AXIS, 0.0);
        assert_ne!(q, half_y);
        let turned = q.rotate(up);
        assert!(
            turned.x < -0.99 && turned.y > 0.0 && turned.z.abs() < 1e-3,
            "{turned:?}"
        );
    }

    /// 0x005ACADE-0x005ACAF5: all four components are the product's, from the inputs alone: a whole unit quaternion,
    /// the same for the same inputs.
    #[test]
    fn the_result_depends_on_the_inputs_alone() {
        let (velocity, up, axis, angle) = (
            Vec3::new(0.3, -0.5, 0.8),
            Vec3::new(0.1, 0.2, 0.9),
            Vec3::new(0.0, 1.0, 0.0),
            1.3,
        );
        let first = get_orientation(velocity, up, axis, angle);
        let _other = get_orientation(
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            -2.0,
        );
        assert_eq!(first, get_orientation(velocity, up, axis, angle));
        assert!((first.dot(first) - 1.0).abs() < 1e-5, "{first:?}");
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
        mesh_particle_update(&mut p, &mut v, &mut a, acceleration, world, gravity, target, dt);
        (p, v, a)
    }

    /// One spread of `velocity` under the camera's `forward`, the draws given in turn: the velocity after and how many were
    /// drawn.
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

    /// The turn's share for a draw: rand x [`crate::random::SIGNED_UNIT_SCALE`] - [`MESH_PARTICLE_SIGNED_SHIFT`] as a float.
    fn share(draw: u32) -> f32 {
        (f64::from(draw) * crate::random::SIGNED_UNIT_SCALE - MESH_PARTICLE_SIGNED_SHIFT) as f32
    }

    /// 0x005ACB09-0x005ACB5B: the first draw x [`crate::random::UNIT_SCALE`] at or under delay x dt runs the spread; over it
    /// the velocity is left, that one draw made. A delay of 0 still passes a draw of 0.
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

    /// 0x005ACB61-0x005ACBE9: c1 = forward x v and c2 = v x c1, from the unturned v, neither made unit: v = (2, 0, 0) under
    /// forward +z gives c1 = (0, 2, 0) and c2 = (0, 0, 4).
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
        assert_eq!(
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

    /// One `UpdateSpinAndMovementSpread` of a particle moving at `velocity` with `spin` and `angle`, under the camera's
    /// forward +z, the draws given in turn: the velocity, spin and angle after, and how many were drawn.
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

    /// 0x005ACCF4-0x005ACD06: with the spread exactly 0 in both x and y ApplyMovementSpread is not called: nothing is drawn,
    /// not even its chance draw, and the velocity is left, however sure the delay makes the spread.
    #[test]
    fn a_zero_spread_in_x_and_y_calls_no_spread_and_draws_nothing() {
        let (v, _, _, used) = spin_step(Vec3::new(1.0, 2.0, 3.0), 0.0, 0.0, [0.0, 0.0], 1000.0, 0.0, 0.5, &[]);
        assert_eq!(used, 0);
        assert_eq!(v, Vec3::new(1.0, 2.0, 3.0));
    }

    /// 0x005ACD08-0x005ACD14: a spread in x or in y, a NaN one too, calls ApplyMovementSpread with the velocity, forward,
    /// spreads, delay and dt; its velocity is the particle's, its chance draw over the delay included.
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

    /// 0x005ACD1F-0x005ACD31: an acceleration not exactly 0 (a NaN too) makes the spin acceleration x dt + spin; one of 0
    /// leaves it as it was, bit for bit (-0 stays -0).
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

    /// 0x005ACD34-0x005ACD41: the angle gains dt x the spin after its acceleration x [`MESH_PARTICLE_TWO_PI`].
    #[test]
    fn the_angle_gains_dt_times_the_new_spin_times_two_pi() {
        let (_, spin, angle, _) = spin_step(Vec3::new(1.0, 0.0, 0.0), 0.5, 1.0, [0.0, 0.0], 0.0, 2.0, 0.25, &[]);
        assert_eq!(spin, 1.0);
        let want = (0.25 * 1.0 * f64::from(MESH_PARTICLE_TWO_PI) + 1.0) as f32;
        assert_eq!(angle, want);
        // With the spin before its acceleration it would be a half of that turn.
        let old = (0.25 * 0.5 * f64::from(MESH_PARTICLE_TWO_PI) + 1.0) as f32;
        assert_ne!(angle, old);
        let (_, _, angle, _) = spin_step(Vec3::new(1.0, 0.0, 0.0), -2.0, 0.5, [0.0, 0.0], 0.0, 0.0, 0.5, &[]);
        assert_eq!(angle, (0.5 * -2.0 * f64::from(MESH_PARTICLE_TWO_PI) + 0.5) as f32);
        assert_eq!(MESH_PARTICLE_TWO_PI, std::f32::consts::TAU);
    }

    /// 0x005ACD1F-0x005ACD41: no spin and no acceleration leave both the spin and the angle.
    #[test]
    fn no_spin_and_no_acceleration_leave_the_spin_and_the_angle() {
        let (v, spin, angle, used) = spin_step(Vec3::new(1.0, 0.0, 0.0), 0.0, 0.75, [0.0, 0.0], 1.0, 0.0, 0.5, &[]);
        assert_eq!((v, spin, angle, used), (Vec3::new(1.0, 0.0, 0.0), 0.0, 0.75, 0));
    }

    /// A target at `position`, its pull `attraction` within `radius`, killing on a hit or not.
    fn aim(position: Vec3, attraction: f32, radius: f32, kill_when_hit: bool) -> Option<MeshParticleTarget> {
        Some(MeshParticleTarget {
            position,
            attraction,
            radius,
            kill_when_hit,
        })
    }

    /// 0x005AC5F5-0x005AC612: the carry needs the inheritance byte and a dt over 1e-6; at 1e-6 there is none.
    #[test]
    fn the_carry_needs_inheritance_and_a_step_over_its_least() {
        assert!(mesh_particle_update_carries(true, 0.5));
        assert!(mesh_particle_update_carries(true, MESH_PARTICLE_CARRY_STEP * 2.0));
        assert!(!mesh_particle_update_carries(true, MESH_PARTICLE_CARRY_STEP));
        assert!(!mesh_particle_update_carries(true, 0.0));
        assert!(!mesh_particle_update_carries(false, 0.5));
    }

    /// 0x005AC974 compares the speed's step with the distance taken before the pull (0x005AC868), not what the pull left.
    #[test]
    fn the_hit_reads_the_distance_from_before_the_pull() {
        // Moved to 0.5, the target 1 m on; pulled 0.75 m, 0.25 m left; the step of 0.5 m passes that but not the 1 m.
        let (p, v, age) = step(
            Vec3::ZERO,
            Vec3::new(4.0, 0.0, 0.0),
            0.5,
            0.0,
            Vec3::ZERO,
            0.0,
            aim(Vec3::new(1.5, 0.0, 0.0), 6.0, MESH_PARTICLE_EVERYWHERE, true),
            0.125,
        );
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

    /// 0x005AC7D1-0x005AC81E: z falls by (t^2 - (t - dt)^2) / 2 x -9.8 x gravity, t being the age given (already aged);
    /// the velocity is left.
    #[test]
    fn gravity_drops_the_place_between_the_age_less_dt_and_the_age() {
        let (p, v, _) = step(Vec3::ZERO, Vec3::ZERO, 1.0, 0.0, Vec3::ZERO, 2.0, None, 0.5);
        let fall = ((1.0 - 0.25) * MESH_PARTICLE_HALF * MESH_PARTICLE_FALL * 2.0) as f32;
        assert_eq!(p, Vec3::new(0.0, 0.0, fall));
        assert_eq!(v, Vec3::ZERO);
    }

    /// 0x005AC821: without a target there is neither a pull nor a hit.
    #[test]
    fn without_a_target_there_is_no_pull_and_no_hit() {
        let (p, v, age) = step(
            Vec3::ZERO,
            Vec3::new(8.0, 0.0, 0.0),
            0.5,
            0.0,
            Vec3::ZERO,
            0.0,
            None,
            0.5,
        );
        assert_eq!(p, Vec3::new(4.0, 0.0, 0.0));
        assert_eq!(v, Vec3::new(8.0, 0.0, 0.0));
        assert_eq!(age, 0.5);
    }

    /// 0x005AC86C-0x005AC8B9: from 1e-6 off the pull runs along d times the float reciprocal of the distance; nearer,
    /// along the velocity normalised (`Vector3::Normalized`), (1, 0, 0) for none.
    #[test]
    fn the_pull_runs_along_the_target_or_nearer_along_the_velocity() {
        let (p, _, _) = step(
            Vec3::ZERO,
            Vec3::ZERO,
            0.5,
            0.0,
            Vec3::ZERO,
            0.0,
            aim(Vec3::new(3.0, 4.0, 0.0), 10.0, -1.0, false),
            0.5,
        );
        let k = 1.0f32 / 5.0;
        assert_eq!(p, Vec3::new(5.0 * (k * 3.0), 5.0 * (k * 4.0), 0.0));
        // Moved onto the target by its velocity: the pull goes on along the velocity.
        let (p, _, _) = step(
            Vec3::ZERO,
            Vec3::new(0.0, 2.0, 0.0),
            0.5,
            0.0,
            Vec3::ZERO,
            0.0,
            aim(Vec3::new(0.0, 1.0, 0.0), 2.0, -1.0, false),
            0.5,
        );
        assert_eq!(p, Vec3::new(0.0, 2.0, 0.0));
        let (p, _, _) = step(
            Vec3::ZERO,
            Vec3::ZERO,
            0.5,
            0.0,
            Vec3::ZERO,
            0.0,
            aim(Vec3::ZERO, 2.0, -1.0, false),
            0.5,
        );
        assert_eq!(p, Vec3::new(1.0, 0.0, 0.0));
    }

    /// 0x005AC8BE-0x005AC937: radius -1 pulls by attraction x dt anywhere; else only strictly within the radius (never for
    /// one of 0 or less), (1 - distance / radius) x attraction x dt; a negative attraction pushes; the velocity is left.
    #[test]
    fn the_pull_falls_off_to_the_radius_and_reaches_everywhere_at_minus_1() {
        let pulled = |radius: f32, attraction: f32| {
            step(
                Vec3::ZERO,
                Vec3::ZERO,
                0.5,
                0.0,
                Vec3::ZERO,
                0.0,
                aim(Vec3::new(2.0, 0.0, 0.0), attraction, radius, false),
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

    /// 0x005AC93A-0x005AC985: with the kill flag, a speed x dt past the distance (taken before the pull) ages the particle
    /// -1, even with no pull; equal does not.
    #[test]
    fn a_hit_is_the_speeds_step_past_the_distance() {
        // Moved to -1, the target 0.5 on: 1 m in the step passes it.
        let hit = |target: f32, kill: bool| {
            step(
                Vec3::ZERO,
                Vec3::new(-1.0, 0.0, 0.0),
                0.5,
                0.0,
                Vec3::ZERO,
                0.0,
                aim(Vec3::new(target, 0.0, 0.0), 0.0, 0.0, kill),
                1.0,
            )
            .2
        };
        assert_eq!(hit(-1.5, true), MESH_PARTICLE_EVERYWHERE);
        assert_eq!(hit(-2.0, true), 0.5, "equal is no hit");
        assert_eq!(hit(-1.5, false), 0.5);
    }

    // ObjectNodeEmitterMesh<MeshParticle>::Render 0x00583640.

    fn live_with(colour: [f32; 4], scale_x: f32) -> Live {
        Live::of(&crate::rendering::emitter::blueprint::Emitter {
            age_map_colour_multiplier: colour,
            age_map_scale_x_multiplier: scale_x,
            age_map_scale_y_multiplier: 7.0,
            ..Default::default()
        })
    }

    fn mesh_particle(age: f32, inv_life: f32, size: f32) -> Particle {
        Particle {
            position: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::new(0.0, 1.0, 0.0),
            body: Vec3::ZERO,
            age,
            inv_life,
            size,
            spin: 0.0,
            angle: 0.5,
            frame: 4.0,
            axes: crate::rendering::particle_orientation::Axes {
                a: Vec3::Z,
                b: Vec3::X,
                normal: Vec3::ZERO,
            },
        }
    }

    fn key(life_elapsed: f32, scale_x: f32, colour: [f32; 4]) -> AgeKey {
        AgeKey {
            life_elapsed,
            scale_x,
            scale_y: 100.0,
            colour,
        }
    }

    /// An age map whose ScaleX is 1 + 2 x the share between 0 and 1, so the scale reads the share back.
    fn ramp() -> [AgeKey; 2] {
        [key(0.0, 1.0, [1.0; 4]), key(1.0, 3.0, [1.0; 4])]
    }

    fn scale_at(age: f32, inv_life: f32) -> f32 {
        object_node_emitter_mesh_render(
            &ramp(),
            Vec3::Z,
            &live_with([1.0; 4], 1.0),
            &mesh_particle(age, inv_life, 1.0),
            1.0,
            None,
        )
        .scale
    }

    /// 0x00583674-0x00583681 (RenderPasses 0x00583994-0x005839A1): an opacity (+0x360) of 0 or below draws none.
    #[test]
    fn nothing_is_drawn_with_an_opacity_of_0_or_below() {
        assert_eq!(object_node_emitter_mesh_shown(0.0, 3), 0);
        assert_eq!(object_node_emitter_mesh_shown(-0.0, 3), 0);
        assert_eq!(object_node_emitter_mesh_shown(-0.5, 3), 0);
    }

    /// 0x0058370C-0x00583912 (RenderPasses 0x00583A2C-0x00583C32): with an opacity over 0, every particle, 0 to
    /// count - 1; none of a count of 0 (0x00583691). The gate's `TEST AH, 0x1` / `JZ` (0x0058367E, RenderPasses
    /// 0x0058399E) leaves only with C0 clear, and an unordered compare sets it: an opacity that is not a number is not
    /// turned away.
    #[test]
    fn every_particle_is_drawn_with_an_opacity_over_0() {
        assert_eq!(object_node_emitter_mesh_shown(0.25, 3), 3);
        assert_eq!(object_node_emitter_mesh_shown(1.0, 0), 0);
        assert_eq!(object_node_emitter_mesh_shown(f32::NAN, 3), 3);
    }

    /// 0x00583769-0x00583789 (RenderPasses 0x00583A89-0x00583AA9): an inverse life of exactly -1 is a share of 0,
    /// tested before the age.
    #[test]
    fn an_inverse_life_of_minus_1_is_a_share_of_0() {
        assert_eq!(scale_at(0.75, -1.0), 1.0);
        assert_eq!(scale_at(-0.5, -1.0), 1.0);
    }

    /// 0x0058378F-0x0058379E, 0x00583944 (RenderPasses 0x00583AAF-0x00583ABE, 0x00583C64): a negative age is a share
    /// of 1.
    #[test]
    fn a_negative_age_is_a_share_of_1() {
        assert_eq!(scale_at(-0.5, 0.5), 3.0);
    }

    /// 0x005837A4-0x005837B5, 0x00583946 (RenderPasses 0x00583AC4-0x00583AD5, 0x00583C66): the share is age x inverse life, held at 1 from 1 up; a negative inverse life
    /// (not -1) gives a negative share, read as key 0; a NaN share is passed on, and the age map reads its last key.
    #[test]
    fn the_share_is_age_times_inverse_life_held_at_1() {
        assert_eq!(scale_at(0.25, 2.0), 2.0);
        assert_eq!(scale_at(1.0, 2.0), 3.0);
        assert_eq!(scale_at(0.5, -0.5), 1.0);
        assert_eq!(scale_at(f32::NAN, 0.5), 3.0);
    }

    /// The EvaluateAgeMap tail 0x0056098A (called at 0x00583802, RenderPasses 0x00583B22), written to the submission's
    /// +0xD0 (0x00583869, RenderPasses 0x00583B89): the age map's colour times the colour multiplier, channel by channel, not
    /// clamped.
    #[test]
    fn the_colour_is_the_age_maps_times_the_multiplier_unclamped() {
        let map = [key(0.0, 1.0, [2.0, 0.5, 1.0, 1.0])];
        let look = object_node_emitter_mesh_render(
            &map,
            Vec3::Z,
            &live_with([2.0, 3.0, 0.5, 4.0], 1.0),
            &mesh_particle(0.0, 1.0, 1.0),
            1.0,
            None,
        );
        assert_eq!(look.colour, [4.0, 1.5, 0.5, 4.0]);
    }

    /// 0x00583807-0x00583817 (RenderPasses 0x00583B27-0x00583B37): only the alpha takes the opacity.
    #[test]
    fn only_the_alpha_takes_the_opacity() {
        let look = object_node_emitter_mesh_render(
            &ramp(),
            Vec3::Z,
            &live_with([1.0; 4], 1.0),
            &mesh_particle(0.0, 1.0, 1.0),
            0.5,
            None,
        );
        assert_eq!(look.colour, [1.0, 1.0, 1.0, 0.5]);
    }

    /// 0x00583820-0x00583859 (RenderPasses 0x00583B40-0x00583B79, colour x tint there, the same product): with
    /// UseVariationTint every channel is times the owner's tint, after the opacity; without it the colour stands.
    #[test]
    fn the_tint_multiplies_every_channel_after_the_opacity() {
        let (a, opacity, tint) = (0.1_f32, 0.3_f32, 0.7_f32);
        let map = [key(0.0, 1.0, [1.0, 1.0, 1.0, a])];
        let live = live_with([1.0; 4], 1.0);
        let p = mesh_particle(0.0, 1.0, 1.0);
        let tinted = object_node_emitter_mesh_render(&map, Vec3::Z, &live, &p, opacity, Some([0.5, 2.0, 4.0, tint]));
        assert_eq!(tinted.colour, [0.5, 2.0, 4.0, tint * (a * opacity)]);
        let plain = object_node_emitter_mesh_render(&map, Vec3::Z, &live, &p, opacity, None);
        assert_eq!(plain.colour, [1.0, 1.0, 1.0, a * opacity]);
    }

    /// 0x005609AE-0x005609CC, 0x005838CF-0x005838E1 (RenderPasses 0x00583BEF-0x00583C01): one scale, the age map's
    /// ScaleX x its multiplier x the particle's size; the scale call is passed that alone (`FLD [ESP + 0x2c]` at
    /// 0x005838CF), so a ScaleY key or multiplier changes nothing.
    #[test]
    fn the_scale_is_scale_x_times_its_multiplier_times_the_size() {
        let map = [key(0.0, 2.0, [1.0; 4])];
        let look = object_node_emitter_mesh_render(
            &map,
            Vec3::Z,
            &live_with([1.0; 4], 3.0),
            &mesh_particle(0.0, 1.0, 0.5),
            1.0,
            None,
        );
        assert_eq!(look.scale, 3.0);
    }

    /// 0x005838AC-0x005838BC (RenderPasses 0x00583BCC-0x00583BDC): the turn is GetOrientation of the particle's velocity, the emitter's up axis (+0x280), and
    /// the particle's roll axis and angle.
    #[test]
    fn the_turn_is_get_orientation_with_the_emitters_up_axis() {
        let up = Vec3::X;
        let p = mesh_particle(0.0, 1.0, 1.0);
        let look = object_node_emitter_mesh_render(&ramp(), up, &live_with([1.0; 4], 1.0), &p, 1.0, None);
        assert_eq!(look.turn, get_orientation(p.velocity, up, p.axes.a, p.angle));
        let still = Particle {
            velocity: Vec3::ZERO,
            ..p
        };
        let look = object_node_emitter_mesh_render(&ramp(), up, &live_with([1.0; 4], 1.0), &still, 1.0, None);
        assert_eq!(look.turn, get_orientation(Vec3::ZERO, up, p.axes.a, p.angle));
    }

    /// 0x005838AA (RenderPasses 0x00583BCA): the model is placed at the particle's position.
    #[test]
    fn the_model_is_placed_at_the_particle() {
        let p = mesh_particle(0.0, 1.0, 1.0);
        let look = object_node_emitter_mesh_render(&ramp(), Vec3::Z, &live_with([1.0; 4], 1.0), &p, 1.0, None);
        assert_eq!(look.at, Vec3::new(1.0, 2.0, 3.0));
    }
}
