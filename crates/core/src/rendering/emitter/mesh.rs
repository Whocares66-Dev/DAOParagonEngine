//! A mesh emitter's particles as drawn (`ObjectNodeEmitterMesh<MeshParticle>::Render` 0x00583640): each particle is
//! the emitter's model, placed at the particle, turned from the emitter's up axis onto its velocity and rolled by its
//! angle, scaled and coloured by its age map. Their motion is the one particle rule (`particle`); this is their look.

use super::blueprint::AgeKey;
use super::fill::{Colour, evaluate_age_map};
use super::particle::{Particle, life_share};
use super::sim::Live;
use crate::math::{Quat, Vec3};

/// How a mesh particle is drawn: its model's colour, one uniform scale, place and turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshParticleLook {
    pub colour: Colour,
    pub scale: f32,
    pub at: Vec3,
    pub turn: Quat,
}

/// How many of `count` particles are drawn (0x00583674-0x00583681): none with an opacity of 0 or below, else all of
/// them, in order (a NaN opacity is not turned away).
pub fn object_node_emitter_mesh_shown(opacity: f32, count: usize) -> usize {
    if opacity <= 0.0 { 0 } else { count }
}

/// One particle's look (0x00583640): its colour the age map's at its share of life times the emitter's colour
/// multiplier, its alpha times the opacity (not saturated), then every channel times the owner's tint where the emitter
/// takes it (UseVariationTint); its scale the age map's ScaleX times its multiplier and the particle's size; its place
/// the particle's; its turn [`get_orientation`] with the emitter's up axis.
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

/// `MeshParticle::GetOrientation` (0x005ACA20): the turn of a mesh particle's model. A moving particle's up axis is
/// turned onto its velocity; a still one (or a NaN velocity) has unit z turned onto the up axis. That turn is then
/// rolled by the angle about the roll axis as it is, not made unit (turn * roll).
pub fn get_orientation(velocity: Vec3, up_axis: Vec3, roll_axis: Vec3, angle: f32) -> Quat {
    let turn = if velocity.length_squared() > 0.0 {
        Quat::from_to(up_axis, velocity)
    } else {
        Quat::from_to(Vec3::Z, up_axis)
    };
    turn * Quat::from_axis_angle(roll_axis, angle)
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

    /// 0x005ACAD2-0x005ACAD9: `Multiply` (0x004CB640) of the turn by the roll, turn on the left; with the velocity
    /// along the up axis there is no turn and the result is the roll.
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
        let mut p = Particle {
            position: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::new(0.0, 1.0, 0.0),
            age,
            inv_life,
            size,
            angle: 0.5,
            frame: 4.0,
            ..Particle::default()
        };
        (p.axes.a, p.axes.b) = (Vec3::Z, Vec3::X);
        p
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

    /// 0x005837A4-0x005837B5, 0x00583946 (RenderPasses 0x00583AC4-0x00583AD5, 0x00583C66): the share is age x inverse
    /// life, held at 1 from 1 up; a negative inverse life (not -1) gives a negative share, read as key 0; a NaN share
    /// is passed on, and the age map reads its last key.
    #[test]
    fn the_share_is_age_times_inverse_life_held_at_1() {
        assert_eq!(scale_at(0.25, 2.0), 2.0);
        assert_eq!(scale_at(1.0, 2.0), 3.0);
        assert_eq!(scale_at(0.5, -0.5), 1.0);
        assert_eq!(scale_at(f32::NAN, 0.5), 3.0);
    }

    /// The EvaluateAgeMap tail 0x0056098A (called at 0x00583802, RenderPasses 0x00583B22), written to the submission's
    /// +0xD0 (0x00583869, RenderPasses 0x00583B89): the age map's colour times the colour multiplier, channel by
    /// channel, not clamped.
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

    /// 0x005838AC-0x005838BC (RenderPasses 0x00583BCC-0x00583BDC): the turn is GetOrientation of the particle's
    /// velocity, the emitter's up axis (+0x280), and the particle's roll axis and angle.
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
