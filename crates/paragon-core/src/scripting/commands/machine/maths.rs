//! The maths and vector script commands' handlers (abs, the float functions, pow, the vector's magnitude and angle),
//! each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::script_commands;
use crate::math::Vec3;
use crate::math::angle::RADIANS_PER_DEGREE;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{ACOS, ASIN, ATAN, COS, FABS, FEET_TO_METERS, LOG, SIN, SQRT, TAN};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

/// FeetToMeters' factor (FEETTOMETERS 0x0064FD70): the double at 0x00B07D98, the float 0.3048 widened.
const FEET_TO_METERS_FACTOR: f64 = 0.304_800_003_767_013_55;
/// YardsToMeters' factor (YARDSTOMETERS 0x0064FDD0): the double at 0x00B07DA0, the float 0.9114 widened (a yard is
/// 0.9144 m: the exe's own error, as script.ldf's).
const YARDS_TO_METERS_FACTOR: f64 = 0.911_400_020_122_528_1;

#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    // abs 0x0064EB80: (x ^ x>>31) - x>>31, so abs(i32::MIN) wraps.
    pub(crate) fn abs(&self, m: &mut Machine) -> Result<(), String> {
        let i = m.pop_int()?;
        m.push(Value::Int(i.wrapping_abs()));
        Ok(())
    }

    /// The handler of `27..=LOG | SQRT | FEET_TO_METERS | YARDS_TO_METERS`.
    pub(crate) fn fabs(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        let f = m.pop_float()?;
        // fabs 0x0064EBD0, cos 0x0064EC30, sin 0x0064EC90, tan 0x0064ECF0, acos 0x0064ED50 (radians, no
        // conversion); asin 0x0064EDB0 and atan 0x0064EE20 take the argument times pi/180 (k, 0x00AF14C0, though
        // script.ldf says radians), their results in radians; log 0x0064EE90 and sqrt 0x0064EFA0 answer 0.0 unless
        // the argument is greater than 0 (a NaN too). The x87 works in double and the result is stored as a float.
        let d = f64::from(f);
        let (k, positive) = (RADIANS_PER_DEGREE, f > 0.0);
        m.push(Value::Float(match command {
            FABS => f.abs(),
            // cos 0x0064EC30: the float is loaded onto the x87 (`FLD float` at 0x0064EC51), `_CIcos` takes its
            // cosine in double, and the result is rounded once to a float (`FSTP float` at 0x0064EC59).
            COS => d.cos() as f32,
            // sin 0x0064EC90: the float is loaded onto the x87 (`FLD float` at 0x0064ECB1), `_CIsin` takes its
            // sine in double, and the result is rounded once to a float (`FSTP float` at 0x0064ECB9).
            SIN => d.sin() as f32,
            // tan 0x0064ECF0: the float is loaded onto the x87 (`FLD float` at 0x0064ED11), `_CItan` takes its
            // tangent in double, and the result is rounded once to a float (`FSTP float` at 0x0064ED19).
            TAN => d.tan() as f32,
            // acos 0x0064ED50: the float is loaded onto the x87 (`FLD float` at 0x0064ED71), `_CIacos` takes its
            // arc cosine in double, and the result is rounded once to a float (`FSTP float` at 0x0064ED79).
            ACOS => d.acos() as f32,
            ASIN => (f64::from((d * k) as f32)).asin() as f32,
            ATAN => (f64::from((d * k) as f32)).atan() as f32,
            // log 0x0064EE90: `FCOM` of the argument against 0 and `TEST AH,0x41` (0x0064EEC1) skip the log when
            // C0 or C3 is set, for less, equal or a NaN; `_CIlog` (0x008E33E0) takes the natural log in double and
            // the result is rounded once to a float (`FSTP float` at 0x0064EECB).
            LOG => {
                if positive {
                    d.ln() as f32
                } else {
                    0.0
                }
            }
            SQRT => {
                if positive {
                    f.sqrt()
                } else {
                    0.0
                }
            }
            // The product is made in double (`FMUL qword ptr` at 0x0064FD95 and 0x0064FDF5) and rounded once to a
            // float.
            FEET_TO_METERS => (d * FEET_TO_METERS_FACTOR) as f32,
            _ => (d * YARDS_TO_METERS_FACTOR) as f32,
        }));
        Ok(())
    }

    pub(crate) fn pow(&self, m: &mut Machine) -> Result<(), String> {
        let f = m.pop_float()?;
        let e = m.pop_float()?;
        // pow 0x0064EF00: a zero base to a negative exponent is 0.0, not infinity; the rest is the CRT's.
        // The test is `FCOM` of the exponent against 0 and `TEST AH,1` (0x0064EF4D): C0 is set for a NaN as for less,
        // so a NaN exponent answers 0.0 too. A NaN base fails the zero test (`FUCOM`, `TEST AH,0x44 / JP` at
        // 0x0064EF44) and goes to the CRT. `_CIpow` (0x0064EF60) raises the base, ST1 after the `FXCH`, to the exponent
        // in double, and the result is rounded once to a float (`FSTP float` at 0x0064EF65).
        m.push(Value::Float(if f == 0.0 && (e.is_nan() || e < 0.0) {
            0.0
        } else {
            f64::from(f).powf(f64::from(e)) as f32
        }));
        Ok(())
    }

    // GetDistanceBetweenLocations 0x00655B70: the 3D distance when both areas' ids are equal, else -1.0.
    pub(crate) fn get_distance_between_locations(&self, m: &mut Machine) -> Result<(), String> {
        let a = script_commands::pop_location(m)?;
        let b = script_commands::pop_location(m)?;
        let d = a.position.distance(b.position);
        m.push(Value::Float(if a.area == b.area { d } else { -1.0 }));
        Ok(())
    }

    // IsVectorEmpty 0x0064F010: each component exactly 0.0, no tolerance.
    pub(crate) fn is_vector_empty(&self, m: &mut Machine) -> Result<(), String> {
        let v = m.pop_vector()?;
        m.push(Value::Int((v == Vec3::ZERO).into()));
        Ok(())
    }

    // GetVectorMagnitude 0x0064F120.
    pub(crate) fn get_vector_magnitude(&self, m: &mut Machine) -> Result<(), String> {
        let v = m.pop_vector()?;
        m.push(Value::Float(v.length()));
        Ok(())
    }

    pub(crate) fn get_vector_normalize(&self, m: &mut Machine) -> Result<(), String> {
        let v = m.pop_vector()?;
        // GetVectorNormalize 0x0064F1B0 normalizes only when x, y and z are ALL non-zero (the exe's test is
        // `!= 0` on each, so (3, 4, 0) answers the zero vector); the normalize is 0x00451A30.
        m.push_vector(if v.x == 0.0 || v.y == 0.0 || v.z == 0.0 {
            Vec3::ZERO
        } else {
            v.normalized()
        });
        Ok(())
    }

    pub(crate) fn angle_to_vector(&self, m: &mut Machine) -> Result<(), String> {
        // AngleToVector 0x0064F260: a' = -angle * k (degrees), the vector (sin a', cos a', 0): 0 degrees is +Y and 90
        // is -X, counter-clockwise. The product is stored to a float before `FSINCOS` (`FSTP dword ptr` at 0x0064F2B4),
        // so the angle is rounded to f32.
        let a = f64::from((-f64::from(m.pop_float()?) * RADIANS_PER_DEGREE) as f32);
        m.push_vector(Vec3::new(a.sin() as f32, a.cos() as f32, 0.0));
        Ok(())
    }

    pub(crate) fn vector_to_angle(&self, m: &mut Machine) -> Result<(), String> {
        let v = m.pop_vector()?;
        // VectorToAngle 0x0064F310: `Vector3::ToAngle` (CALL 0x004EE570 at 0x0064F362) of the normalized vector
        // (CALL 0x00451A30 at 0x0064F350), 0 degrees being +Y; the range is (-180, 180], not 0..360.
        m.push(Value::Float(v.normalized().to_angle()));
        Ok(())
    }
}
