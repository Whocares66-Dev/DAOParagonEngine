//! A mesh emitter's particle (`GraphicsStructures::MeshParticle`): the turn its model is drawn at.

use crate::animation::quat::{Quat, Vec3};

/// The axis a particle with no velocity turns onto its emitter's up axis: `Vector3::UnitZ`'s static at 0x00C1EED0,
/// (0, 0, 1) as `GetOrientation` itself fills it (0x005ACA75-0x005ACA83).
pub const UNIT_Z: Vec3 = [0.0, 0.0, 1.0];

/// `GraphicsStructures::MeshParticle::GetOrientation` (0x005ACA20): the turn of a mesh particle's model. Where its velocity's
/// squared length (y² + x² + z² on the x87 stack, stored as a float, 0x005ACA3E) is over 0 the emitter's up axis is turned
/// onto the velocity (`Quaternion::FromTo` 0x004EDF80 from the up axis to the velocity, the call at 0x005ACA9C); at 0 or a
/// NaN (the `jp` at 0x005ACA51) it is [`UNIT_Z`] turned onto the up axis instead. That turn is then multiplied by the roll,
/// `FromAxisAngle` (0x004CBC40) of the roll axis as it is, not made unit, and the angle (`Multiply` 0x004CB640: turn * roll,
/// 0x005ACAD9).
pub fn get_orientation(velocity: Vec3, up_axis: Vec3, roll_axis: Vec3, angle: f32) -> Quat {
    let [x, y, z] = velocity.map(f64::from);
    let squared = ((y * y + x * x) + z * z) as f32;
    let turn = if squared > 0.0 {
        Quat::from_to(up_axis, velocity)
    } else {
        Quat::from_to(UNIT_Z, up_axis)
    };
    turn * Quat::from_axis_angle(roll_axis, angle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::quat::{
        FROM_TO_OPPOSITE_DOT, FROM_TO_OPPOSITE_TOLERANCE, NORMALIZE_MIN_LENGTH_SQUARED, normalized_or_x_axis,
    };

    const NO_ROLL_AXIS: Vec3 = [0.0, 0.0, 1.0];

    fn near(a: Vec3, b: Vec3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
    }

    fn close(a: Quat, b: Quat) -> bool {
        (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5 && (a.w - b.w).abs() < 1e-5
    }

    /// 0x005ACA53-0x005ACA9C: with a velocity, `FromTo` runs from the up axis to the velocity, so the up axis turned
    /// points along the velocity.
    #[test]
    fn a_moving_particle_turns_the_up_axis_onto_its_velocity() {
        let q = get_orientation([3.0, 0.0, 0.0], [0.0, 0.0, 1.0], NO_ROLL_AXIS, 0.0);
        assert!(near(q.rotate([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]), "{q:?}");
        let q = get_orientation([0.0, -2.0, 2.0], [1.0, 0.0, 0.0], NO_ROLL_AXIS, 0.0);
        let s = std::f32::consts::FRAC_1_SQRT_2;
        assert!(near(q.rotate([1.0, 0.0, 0.0]), [0.0, -s, s]), "{q:?}");
    }

    /// 0x005ACA62-0x005ACA9C: with no velocity `FromTo` runs from (0, 0, 1) to the up axis: (0, 0, 1)
    /// turned points along the up axis, and the up axis is not turned onto (0, 0, 1).
    #[test]
    fn a_still_particle_turns_unit_z_onto_the_up_axis() {
        let q = get_orientation([0.0; 3], [1.0, 0.0, 0.0], NO_ROLL_AXIS, 0.0);
        assert!(near(q.rotate(UNIT_Z), [1.0, 0.0, 0.0]), "{q:?}");
        assert!(
            near(q.rotate([1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]),
            "not the up axis onto +z: {q:?}"
        );
    }

    /// 0x005ACA51: a NaN squared length is unordered against 0 and takes the `jp`, the no-velocity case.
    #[test]
    fn a_nan_velocity_is_no_velocity() {
        let up = [1.0, 0.0, 0.0];
        let nan = get_orientation([f32::NAN, 0.0, 0.0], up, NO_ROLL_AXIS, 0.5);
        assert_eq!(nan, get_orientation([0.0; 3], up, NO_ROLL_AXIS, 0.5));
        assert!(nan.to_array().iter().all(|c| c.is_finite()), "{nan:?}");
    }

    /// 0x004EDE85-0x004EDE8E: `NormalizedOrXAxis` gives +X only at or under `NORMALIZE_MIN_LENGTH_SQUARED`; on greater
    /// and on a NaN (unordered, the `jp` taken) the vector is scaled, so a NaN stays one.
    #[test]
    fn normalized_or_x_axis_scales_a_nan_and_gives_x_only_for_a_short_vector() {
        let least = NORMALIZE_MIN_LENGTH_SQUARED.sqrt();
        assert_eq!(normalized_or_x_axis([0.0, least * 0.9, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(normalized_or_x_axis([0.0; 3]), [1.0, 0.0, 0.0]);
        assert!(near(normalized_or_x_axis([0.0, least * 2.0, 0.0]), [0.0, 1.0, 0.0]));
        let nan = normalized_or_x_axis([f32::NAN, 1.0, 0.0]);
        assert!(nan.iter().all(|c| c.is_nan()), "{nan:?}");
    }

    /// 0x005ACA3E: a velocity squaring to 0 as a float is no velocity; one squaring past 0 but 0.001 long or less is
    /// made +X by `NormalizedOrXAxis` (0x004EDE50) inside `FromTo`.
    #[test]
    fn a_tiny_velocity_is_none_or_the_x_axis() {
        let up = [0.0, 1.0, 0.0];
        let none = get_orientation([0.0, 1e-30, 0.0], up, NO_ROLL_AXIS, 0.0);
        assert_eq!(none, get_orientation([0.0; 3], up, NO_ROLL_AXIS, 0.0));
        assert!(near(none.rotate(UNIT_Z), up));
        let short = get_orientation([0.0, 0.0, 0.0005], [0.0, 0.0, 1.0], NO_ROLL_AXIS, 0.0);
        assert!(near(short.rotate([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]), "{short:?}");
    }

    /// 0x005ACAD2-0x005ACAD9: `Multiply` (0x004CB640) of the turn by the roll, turn on the left; with the velocity along
    /// the up axis there is no turn and the result is the roll.
    #[test]
    fn the_roll_is_multiplied_on_the_right_of_the_turn() {
        let (velocity, up, axis, angle) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 0.8);
        let turn = Quat::from_to(up, velocity);
        let roll = Quat::from_axis_angle(axis, angle);
        let q = get_orientation(velocity, up, axis, angle);
        assert!(close(q, turn * roll), "{q:?}");
        assert!(!close(q, roll * turn), "not the roll on the left");
        let alone = get_orientation([0.0, 0.0, 4.0], up, axis, angle);
        assert!(close(alone, roll), "{alone:?}");
    }

    /// 0x004CBC40: the roll axis is scaled by sin(angle / 2) as it is, not made unit.
    #[test]
    fn the_roll_axis_is_not_made_unit() {
        let q = get_orientation([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 2.0], 1.0);
        assert!((q.z - 2.0 * 0.5f32.sin()).abs() < 1e-6, "{q:?}");
        assert!((q.w - 0.5f32.cos()).abs() < 1e-6, "{q:?}");
        assert_eq!((q.x, q.y), (0.0, 0.0));
    }

    /// 0x004EE000, 0x004EE015: `FromTo` makes both vectors unit, so their lengths do not change the turn.
    #[test]
    fn the_lengths_of_the_up_axis_and_velocity_do_not_matter() {
        let axis = [1.0, 0.0, 0.0];
        let unit = get_orientation([0.6, 0.8, 0.0], [0.0, 0.0, 1.0], axis, 0.4);
        let long = get_orientation([3.0, 4.0, 0.0], [0.0, 0.0, 7.0], axis, 0.4);
        assert!(close(unit, long), "{unit:?} {long:?}");
        let still_unit = get_orientation([0.0; 3], [0.0, 1.0, 0.0], axis, 0.4);
        let still_long = get_orientation([0.0; 3], [0.0, 9.0, 0.0], axis, 0.4);
        assert!(close(still_unit, still_long));
    }

    /// 0x004EE071-0x004EE0FB: an up axis opposite the velocity is a half turn about +z where it is exactly (0, 1, 0)
    /// (`Vector3::Equals` 0x004D4EB0 on the vector as passed), else about +y.
    #[test]
    fn an_up_axis_opposite_the_velocity_is_a_fixed_half_turn() {
        let half_z = Quat::from_xyzw(0.0, 0.0, 1.0, 0.0);
        let half_y = Quat::from_xyzw(0.0, 1.0, 0.0, 0.0);
        assert_eq!(
            get_orientation([0.0, -2.0, 0.0], [0.0, 1.0, 0.0], NO_ROLL_AXIS, 0.0),
            half_z
        );
        assert_eq!(
            get_orientation([0.0, -2.0, 0.0], [0.0, 2.0, 0.0], NO_ROLL_AXIS, 0.0),
            half_y,
            "not exactly UnitY"
        );
        assert_eq!(
            get_orientation([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], NO_ROLL_AXIS, 0.0),
            half_y
        );
        assert_eq!(
            get_orientation([-1.0, 0.0, 0.0], [0.0; 3], NO_ROLL_AXIS, 0.0),
            half_y,
            "a zero up axis is +X, opposite the velocity"
        );
    }

    /// 0x004EE069-0x004EE095: the dot is opposite within `FROM_TO_OPPOSITE_TOLERANCE` of `FROM_TO_OPPOSITE_DOT`; a
    /// velocity further off opposite is turned onto as usual.
    #[test]
    fn opposite_is_within_the_tolerance() {
        assert_eq!(FROM_TO_OPPOSITE_DOT, -1.0);
        let up = [1.0, 0.0, 0.0];
        let half_y = Quat::from_xyzw(0.0, 1.0, 0.0, 0.0);
        let nearly = get_orientation([-1.0, 1e-4, 0.0], up, NO_ROLL_AXIS, 0.0);
        assert_eq!(nearly, half_y);
        let off = (2.0 * (FROM_TO_OPPOSITE_TOLERANCE * 100.0)).sqrt() as f32;
        let q = get_orientation([-1.0, off, 0.0], up, NO_ROLL_AXIS, 0.0);
        assert_ne!(q, half_y);
        let turned = q.rotate(up);
        assert!(
            turned[0] < -0.99 && turned[1] > 0.0 && turned[2].abs() < 1e-3,
            "{turned:?}"
        );
    }

    /// 0x005ACADE-0x005ACAF5: all four components are the product's, from the inputs alone: a whole unit quaternion,
    /// the same for the same inputs.
    #[test]
    fn the_result_depends_on_the_inputs_alone() {
        let (velocity, up, axis, angle) = ([0.3, -0.5, 0.8], [0.1, 0.2, 0.9], [0.0, 1.0, 0.0], 1.3);
        let first = get_orientation(velocity, up, axis, angle);
        let _other = get_orientation([1.0, 1.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], -2.0);
        assert_eq!(first, get_orientation(velocity, up, axis, angle));
        assert!((first.dot(first) - 1.0).abs() < 1e-5, "{first:?}");
    }
}
