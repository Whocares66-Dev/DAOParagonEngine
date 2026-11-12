//! The body tilt's rules (issue #72, #392; creature/tilt.rs is the Bevy side): lib-agent-2's reading of the engine (GOG exe):
//! the per-frame routine 0x006A7AE0 over the target 0x006A7520, DAOLib dev/PATHFINDING.md (the tilt section).
//!
//! - **The target:** each ground normal n gives q = ShortestArc(Z, n) * Rz(heading); the pitch is the elevation of q's forward
//!   axis, the roll the twist left once the yaw and pitch are peeled off (positive pitch nose up, positive roll right side
//!   down). Precision 0: the one normal at the creature. Precision 1: GroundHeight's normals at pos +- facing * PerSpace,
//!   from the creature's height up, the two (pitch, roll) pairs averaged; a missed ray gives 0 and 0. Clamped to the limits.
//! - **The slew,** per axis: cur += sign(d) * min(w * k * dt, |d|), w = 180 (1 - t) + 720 t degrees a second, t = min(|d| /
//!   180, 1); k 0.2 running, 0.8 walking, 0.1 at rest with a root-motion clip held, 1 otherwise.
//!
//! - **When the target is taken:** only while the creature's placement mark is set ([`Tilt`]); after `BuildModel` the tilt snaps.
//!
//! The rate factor is chosen by the creature's movement mode (+0xB20) at 0x006A7AF7 to 0x006A7B26: mode 2 the float at 0x00C021E4
//! (0.2), mode 1 the one at 0x00C021E8 (0.8), and mode 0 with a root-motion clip held (`IsRootMotionClipHeld` 0x00695670, the
//! animation set's +0xC0) the one at 0x00C021EC (0.1); else 1.

use super::quat::{Quat, normalize_or_zero};

/// The limit corpses and sleepers take, degrees.
pub const LYING: f32 = 60.0;

/// What an appearance's row gives the tilt.
#[derive(Clone, Copy, Debug, Default)]
pub struct Params {
    pub pitch: f32,
    pub roll: f32,
    pub precision: i32,
    pub space: f32,
    pub height: f32,
}

/// The yaw of an orientation in the engine's measure (0x004EE310): degrees, the rotated +Y's bearing.
pub fn yaw_of(q: Quat) -> f32 {
    let f = q.rotate([0.0, 1.0, 0.0]);
    (-f[0]).atan2(f[1]).to_degrees()
}

/// The elevation of the rotated +Y (0x004EE370), degrees.
pub fn pitch_of(q: Quat) -> f32 {
    let f = q.rotate([0.0, 1.0, 0.0]);
    f[2].atan2(f[0].hypot(f[1])).to_degrees()
}

/// The twist left about +Y after the yaw and pitch are peeled off (0x004EE420), degrees.
pub fn roll_of(q: Quat) -> f32 {
    let q1 = Quat::from_rotation_z((-yaw_of(q)).to_radians()) * q;
    let q2 = Quat::from_rotation_x((-pitch_of(q1)).to_radians()) * q1;
    let r = q2.rotate([1.0, 0.0, 0.0]);
    (-r[2]).atan2(r[0]).to_degrees()
}

/// The (pitch, roll) a ground normal gives a creature heading `yaw` (radians about z, 0 along +y).
pub fn sample(normal: [f32; 3], yaw: f32) -> (f32, f32) {
    let n = normalize_or_zero(normal);
    let n = if n == [0.0; 3] { [0.0, 0.0, 1.0] } else { n };
    let q = Quat::from_rotation_arc([0.0, 0.0, 1.0], n) * Quat::from_rotation_z(yaw);
    (pitch_of(q), roll_of(q))
}

/// The slew's weight: 180 degrees a second for a small distance, 720 for a half turn or more.
pub fn weight(distance: f32) -> f32 {
    let t = (distance.abs() / 180.0).min(1.0);
    180.0 * (1.0 - t) + 720.0 * t
}

/// An axis's step toward its target, degrees.
pub fn step(current: f32, target: f32, w: f32, rate: f32, dt: f32) -> f32 {
    let d = target - current;
    if d.abs() < 1e-6 {
        return target;
    }
    current + d.signum() * (w * rate * dt).min(d.abs())
}

/// The slew's rate factor in movement mode 2, running (`s_bodyTiltRateScaleMode2`, 0x00C021E4: bytes CD CC 4C 3E).
pub const RATE_RUNNING: f32 = 0.2;
/// In movement mode 1, walking (`s_bodyTiltRateScaleMode1`, 0x00C021E8: CD CC 4C 3F).
pub const RATE_WALKING: f32 = 0.8;
/// At rest while a root-motion clip is held (`s_bodyTiltRateScaleRootMotion`, 0x00C021EC: CD CC CC 3D).
pub const RATE_ROOT_MOTION: f32 = 0.1;

/// The slew's rate factor (`UpdateBodyTilt` 0x006A7AE0, 0x006A7AF7 to 0x006A7B26): 0.2 running, 0.8 walking, 0.1 at rest with a
/// root-motion clip held, 1 otherwise (`moving` is a speed over 0.01).
pub fn rate(moving: bool, running: bool, root_motion_clip_held: bool) -> f32 {
    match (moving, running, root_motion_clip_held) {
        (true, true, _) => RATE_RUNNING,
        (true, false, _) => RATE_WALKING,
        (false, _, true) => RATE_ROOT_MOTION,
        _ => 1.0,
    }
}

/// The (pitch, roll) in degrees a creature at `at` heading `yaw` is to tilt to: its limits (raised to [`LYING`] with a
/// precision of 1 while it lies dying), by the normal `probe` finds under a point (the physics scene's), clamped.
pub fn target(
    probe: impl Fn([f32; 3]) -> Option<[f32; 3]>,
    p: Params,
    at: [f32; 3],
    yaw: f32,
    limits: (f32, f32),
    precision: i32,
) -> (f32, f32) {
    let (pitch, roll) = match precision {
        0 => probe(at).map_or((0.0, 0.0), |n| sample(n, yaw)),
        1 => {
            let forward = [-yaw.sin() * p.space, yaw.cos() * p.space, 0.0];
            let lift = [at[0], at[1], at[2] + p.height];
            let ahead = [lift[0] + forward[0], lift[1] + forward[1], lift[2]];
            let behind = [lift[0] - forward[0], lift[1] - forward[1], lift[2]];
            match [probe(ahead), probe(behind)] {
                [Some(a), Some(b)] => {
                    let (pa, ra) = sample(a, yaw);
                    let (pb, rb) = sample(b, yaw);
                    ((pa + pb) * 0.5, (ra + rb) * 0.5)
                }
                _ => (0.0, 0.0),
            }
        }
        _ => (0.0, 0.0),
    };
    (pitch.clamp(-limits.0, limits.0), roll.clamp(-limits.1, limits.1))
}

/// The limits and precision a creature tilts by: its appearance's, or while it lies dying at least [`LYING`] and precision 1.
pub fn limits_of(p: &Params, lying: bool) -> ((f32, f32), i32) {
    if lying {
        ((p.pitch.max(LYING), p.roll.max(LYING)), 1)
    } else {
        ((p.pitch, p.roll), p.precision)
    }
}

/// A creature's body tilt as `CCCreature` keeps it: the tilt now (read from the model's orientation in the exe), the target
/// (+0xB30, +0xB34), the slew weights (+0xB38, +0xB3C) and the placement mark (+0xB40 dirty, +0xB41 apply at once).
///
/// The target is not found every frame: `UpdateTerrainTilt` (0x006A7520) takes it only while the mark is set, on a full update
/// outside the dialog and cutscene modes, and clears it at its end (0x006A7ACB). The mark is set by
/// [`mark_placement_dirty`](Self::mark_placement_dirty) (`CCCreature::MarkPlacementDirty` 0x0069EE60, the only setter), which
/// the exe calls from `Play` on a change of the animation's `State` ([`played`](Self::played), 0x006AA884), from
/// `OnPositionChanged` (0x006B60F1) and `OnOrientationChanged` (0x006A019C) with no snap, and from `BuildModel` (0x006BE1E1)
/// with it ([`built`](Self::built)). With the snap set the weights are left alone and `UpdateBodyTilt` (0x006A7AE0) puts the
/// tilt on its target (0x006A7BCD, 0x006A7C57) instead of slewing; the snap flag is never cleared but by the next mark.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tilt {
    pitch: f32,
    roll: f32,
    wanted: (f32, f32),
    weights: (f32, f32),
    dirty: bool,
    at_once: bool,
}

impl Tilt {
    /// A creature as `BuildModel` leaves it (0x006BE1E1: marked, to apply at once); the constructor's (0x006BA523 to 0x006BA549)
    /// target, weights and tilt are 0.
    pub fn built() -> Self {
        let mut tilt = Self::default();
        tilt.mark_placement_dirty(true);
        tilt
    }

    /// `CCCreature::MarkPlacementDirty` (0x0069EE60): the target is to be found again, and `at_once` rewrites the snap flag.
    pub fn mark_placement_dirty(&mut self, at_once: bool) {
        self.dirty = true;
        self.at_once = at_once;
    }

    /// Part of `CCCreature::Play`: `CCCreature::Play` (0x006AA7E0) of an animation the creature has: the mark (0x006AA884, no snap) when the animation it
    /// leaves has `State` 1 or a `State` other than the new one's (`GetAnimState`, [`super::rows::state_of`]).
    pub fn mark_placement_on_state_change(&mut self, old_state: i32, new_state: i32) {
        if old_state == super::rows::STATE_LYING || old_state != new_state {
            self.mark_placement_dirty(false);
        }
    }

    /// The tilt now, degrees.
    pub fn current(&self) -> (f32, f32) {
        (self.pitch, self.roll)
    }

    /// One full update of the creature (`UpdateBodyTilt` 0x006A7AE0, whose first call is `UpdateTerrainTilt` 0x006A7520): with the
    /// mark set, no dialog or cutscene mode (0x006A7548) and an area (0x006A75EB), `target` finds the target, the weights follow
    /// it unless the snap flag is set, and the mark is cleared; then the tilt slews to the target at `rate`, or snaps to it.
    /// Answers the tilt when it moved.
    pub fn update(
        &mut self,
        mode: crate::GameMode,
        has_area: bool,
        rate: f32,
        dt: f32,
        target: impl FnOnce() -> (f32, f32),
    ) -> Option<(f32, f32)> {
        if self.dirty && !matches!(mode, crate::GameMode::Dialog | crate::GameMode::Cutscene) && has_area {
            self.wanted = target();
            if !self.at_once {
                self.weights = (weight(self.wanted.0 - self.pitch), weight(self.wanted.1 - self.roll));
            }
            self.dirty = false;
        }
        let (pitch, roll) = if self.at_once {
            self.wanted
        } else {
            (
                step(self.pitch, self.wanted.0, self.weights.0, rate, dt),
                step(self.roll, self.wanted.1, self.weights.1, rate, dt),
            )
        };
        let moved = (pitch, roll) != (self.pitch, self.roll);
        (self.pitch, self.roll) = (pitch, roll);
        moved.then_some((pitch, roll))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_ground_is_level() {
        let (p, r) = sample([0.0, 0.0, 1.0], 0.7);
        assert!(p.abs() < 1e-3 && r.abs() < 1e-3);
    }

    #[test]
    fn a_rise_ahead_is_nose_up() {
        // Heading +y (yaw 0); the ground rises along +y, so its normal leans back (-y).
        let (p, r) = sample([0.0, -0.2, 1.0], 0.0);
        assert!((p - 11.31).abs() < 0.1, "{p}");
        assert!(r.abs() < 1e-3);
    }

    #[test]
    fn lower_on_the_right_is_roll_positive() {
        // The ground falls toward +x (the right of a creature heading +y): the normal leans to +x.
        let (p, r) = sample([0.2, 0.0, 1.0], 0.0);
        assert!((r - 11.31).abs() < 0.1, "{r}");
        assert!(p.abs() < 1e-3);
    }

    #[test]
    fn the_slew_is_capped_by_its_distance() {
        assert_eq!(step(0.0, 1.0, 720.0, 1.0, 1.0), 1.0);
        assert!((step(0.0, 10.0, 180.0, 0.8, 0.01) - 1.44).abs() < 1e-4);
        assert_eq!(weight(180.0), 720.0);
    }

    /// A lying creature tilts by at least 60 degrees at precision 1, whatever its appearance; the rates are 0.2 running, 0.8
    /// walking, 1 still.
    #[test]
    fn a_dying_creature_lies_along_the_slope() {
        let p = Params {
            pitch: 16.0,
            roll: 4.0,
            precision: 0,
            ..Params::default()
        };
        assert_eq!(limits_of(&p, false), ((16.0, 4.0), 0));
        assert_eq!(limits_of(&p, true), ((60.0, 60.0), 1));
        assert_eq!(
            (
                rate(true, true, false),
                rate(true, false, false),
                rate(false, true, false)
            ),
            (0.2, 0.8, 1.0)
        );
    }

    /// The target of precision 0 is the one normal at the creature, clamped to the limits; a missed ray is level.
    #[test]
    fn the_target_is_clamped_to_the_limits_and_a_miss_is_level() {
        let steep = |_: [f32; 3]| Some([0.0, -0.6, 1.0]);
        let (pitch, _) = target(steep, Params::default(), [0.0; 3], 0.0, (16.0, 4.0), 0);
        assert_eq!(pitch, 16.0);
        let missed = |_: [f32; 3]| None;
        assert_eq!(
            target(missed, Params::default(), [0.0; 3], 0.0, (16.0, 4.0), 1),
            (0.0, 0.0)
        );
    }
}
