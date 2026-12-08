//! Ballistic launch angles and the heading of missed shots.

use super::{Flying, LONGEST_FLIGHT};
use crate::game::combat::ability::Flight;
use crate::math::{Quat, Vec3};

/// Gravity as the double `ComputeLaunchAngle` multiplies the mass by (0xC0239EB860000000 at 0x00B23A80, -9.81 as a
/// float widened).
const LAUNCH_GRAVITY: f64 = -9.810_000_419_616_7;
/// The factor to degrees `ComputeLaunchAngle` ends with (the FMUL at 0x007E7EAB by the double 0x404CA5DDA0000000 at
/// 0x00AF0E50: the float 57.295826, not exactly 180/pi).
const LAUNCH_DEGREES: f64 = 57.29582595825195;
/// The horizontal distance at or under which `ComputeLaunchAngle` gives up on an arc, tested before the discriminant
/// (0x007E7D9A; the float 0x358637BD at 0x00B23A64).
const LAUNCH_MIN_HORIZONTAL: f32 = 1e-6;

/// The launch angle of a ballistic shot, in degrees (`CProjectile::ComputeLaunchAngle`, 0x007E7CF0; DAOLib
/// dev/EFFECTS.md, "Flight integration"): `speed` is `InitialSpeed`, `mass` the row's, `x` the horizontal distance to
/// the aim and `y` its height above the projectile. A horizontal distance of 1e-6 or less is tested first (`JNZ`
/// 0x007E7D9A to 0x007E7F00) and answers the angle's starting 0 (`FLDZ / FSTP [ESP+0x14]` at 0x007E7CF9) with no
/// removal, as does a distance not a number (the unordered compare takes the `JNZ`). Then disc = v^4 - g (g x^2 - 2 y
/// v^2) with g = -9.81 `mass` rounded to a float (0x007E7DB6), worked by the float unit wide: v^4 `pow`'s (0x007E7DCC)
/// as a float, g x and v^2 kept as doubles (0x007E7DBE, 0x007E7E29), the whole rounded to a float once (0x007E7DF9).
/// None where disc <= 0 or is not a number (`JNZ` 0x007E7E0C: the aim is out of range, the projectile marked for
/// removal). The two angles are |atan((v^2 + sqrt(disc)) / (g x))| and |atan((v^2 - sqrt(disc)) / (g x))|, each
/// quotient rounded to a float before its `atan` (0x007E7E35, 0x007E7E64), the divide by 0 of a row of no mass left to
/// the float unit (0x007E7E31), the smaller answered unless `wide` (+0x4B9), the
/// larger then; the compare's unordered answer is the minus root's either way (0x007E7E9A; for `wide`, 0x007E7EBE's
/// `TEST AH,0x5 / JNP` at 0x007E7EC1 takes the plus root only when the minus is strictly below it).
pub fn launch_angle(speed: f32, mass: f32, x: f32, y: f32, wide: bool) -> Option<f32> {
    if x <= LAUNCH_MIN_HORIZONTAL || x.is_nan() {
        return Some(0.0);
    }
    // No guard for a mass of 0: the divides by g x below are the float unit's (0x007E7E31).
    let g = (f64::from(mass) * LAUNCH_GRAVITY) as f32;
    let gx = f64::from(x) * f64::from(g);
    let v = f64::from(speed);
    let v2 = v * v;
    let v4 = v.powi(4) as f32;
    // The rise is doubled by `FADD ST0, ST0` (0x007E7DE5).
    let rise = f64::from(y) + f64::from(y);
    let disc = (f64::from(v4) - (f64::from(x) * gx - rise * v2) * f64::from(g)) as f32;
    if disc <= 0.0 || disc.is_nan() {
        return None;
    }
    let root = f64::from(disc.sqrt());
    // `_CIatan` works the rounded quotient wide and its answer is rounded to a float (0x007E7E42, 0x007E7E71).
    let angle = |quotient: f64| (f64::from(quotient as f32).atan() as f32).abs();
    let plus = angle((v2 + root) / gx);
    let minus = angle((v2 - root) / gx);
    let chosen = if wide {
        if minus < plus { plus } else { minus }
    } else if minus <= plus || plus.is_nan() || minus.is_nan() {
        minus
    } else {
        plus
    };
    Some((f64::from(chosen) * LAUNCH_DEGREES) as f32)
}

impl Flying {
    /// `CProjectile::GetLaunchRotation` (0x007E7F20) toward `aim`: `Quaternion::FromYawPitchRoll` of two angles in
    /// degrees, the yaw `ToAngle` of the normalized direction to the aim (`Vector3::Normalized` 0x00451A30, the call at
    /// 0x007E7F56: one straight above or below answers 0, along +y) and the pitch `ComputeLaunchAngle`'s for a solved
    /// arc, else the direction's `Elevation`. None where a ballistic arc cannot reach the aim.
    pub(super) fn launch_rotation(&self, flight: &Flight, aim: Vec3) -> Option<Quat> {
        let d = aim - self.at;
        let n = d.normalized();
        let pitch = if flight.simulation {
            // The horizontal distance as `ComputeLaunchAngle` takes it: the squares summed wide and rounded to a float,
            // then its root (0x007E7D52 to 0x007E7D7B).
            let x = ((f64::from(d.x) * f64::from(d.x) + f64::from(d.y) * f64::from(d.y)) as f32).sqrt();
            launch_angle(flight.initial, flight.mass, x, d.z, self.wide_angle)?
        } else {
            n.elevation()
        };
        Some(Quat::from_yaw_pitch_roll(n.to_angle(), pitch, 0.0))
    }
}

/// The distance over which a miss's scatter grows to its full size (the double 10.0 at 0x00AE7D48, divided at
/// 0x007E785D).
const MISS_SCATTER_SPAN: f32 = 10.0;
/// The least a miss's scatter is, in metres (compared with the double at 0x00AF7608 at 0x007E78DE, the float 0.2 at
/// 0x00B23A44 put in its place at 0x007E78ED).
const MISS_SCATTER_LEAST: f32 = 0.2;
/// How far out a miss's destination is put (the double 1000.0 at 0x00AEBC00, multiplied at 0x007E794A): the flight's
/// own longest.
const MISS_DISTANCE: f32 = LONGEST_FLIGHT;

/// The unit way from `p` to a miss's destination, normalize(a + offset - p) (0x007E7941), which the
/// model is also turned along (0x007E798D to 0x007E79BC).
fn miss_way(p: Vec3, a: Vec3, angle_degrees: f32, unit: f32) -> Vec3 {
    let d = a - p;
    let dn = d.normalized();
    let back = -dn;
    let across = back.cross(Vec3::Z).normalized();
    // About -dn by -angle, the degrees negated before they are made radians (the `NEG` at 0x007E77D1, the `FMUL` at
    // 0x007E77DF), by the exe's own two calls (0x007E77F1, 0x007E780B).
    let turn = Quat::from_axis_angle(back, crate::math::angle::degrees_to_radians(-angle_degrees));
    let offset = turn.rotate(across);
    let length = d.length();
    let size = (unit * (length / MISS_SCATTER_SPAN).min(1.0)).max(MISS_SCATTER_LEAST);
    // The offset is added to the aim before the place is taken off (`ADDPS` 0x007E7934, `SUBPS` 0x007E7939).
    let aim = offset * size + a;
    (aim - p).normalized()
}

/// The degrees a miss's scatter is turned by are drawn below this (`MOV ECX, 0xb4` at 0x007E77C0, the `IDIV` at
/// 0x007E77C5).
const MISS_SCATTER_TURN: u32 = 180;
/// The C runtime's greatest `rand()`, which the scatter's size is drawn over (the double 32767.0 at 0x00AF7078, the
/// `FDIV` at 0x007E78C4).
const RAND_MAX: f32 = 32767.0;

/// `CProjectile::ScatterMissAim` (0x007E76D0), run within `Launch` (0x007E822A) for an attack of result 3, on `arrow`
/// not yet launched, `a` the usual aim (`GetDestination` 0x007E76E4): its draws, the turn `rand() % 180` (the call at
/// 0x007E77BA) and then the size `rand() / 32767` (the call at 0x007E78B7), both the C runtime's `rand` (0x008E6A8E),
/// into the miss's destination, which it answers (+0x4E0, 0x007E7985). The model is turned along the way there,
/// `FromYawPitchRoll(ToAngle, Elevation, 0)` (`SetModelRotation` 0x007E79BC, after the launch's own turn), and the
/// launch takes its velocity from that turn ([`Flying::update`]). For an arrow not held ([`Flying::held_in`]),
/// `GetLaunchRotation` (0x007E7F20, 0x007E8205) has run first toward `a`: a ballistic `flight` whose arc cannot reach
/// it marks the arrow for removal (0x007E6850), and the draws are made all the same; a held one took its model's turn
/// instead (0x007E81D9) and solves no arc. The target the arrow ignores (+0x4C0) is cleared (0x007E79C1): the caller
/// flies it at the destination with none.
pub fn scatter_miss_aim(
    random: &mut crate::random::Randoms,
    arrow: &mut Flying,
    flight: Option<&Flight>,
    a: Vec3,
) -> Vec3 {
    if arrow.held.is_none() && flight.is_some_and(|flight| arrow.launch_rotation(flight, a).is_none()) {
        arrow.unreachable = true;
    }
    let angle = (random.crt_rand() % MISS_SCATTER_TURN) as f32;
    let unit = random.crt_rand() as f32 / RAND_MAX;
    let way = miss_way(arrow.at, a, angle, unit);
    arrow.heading = way;
    arrow.at + way * MISS_DISTANCE
}
