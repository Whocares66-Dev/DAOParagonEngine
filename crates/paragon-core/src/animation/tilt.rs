//! The body tilt's rules (issue #72, #392; creature/tilt.rs is the Bevy side): lib-agent-2's reading of the engine (GOG
//! exe): the per-frame routine 0x006A7AE0 over the target 0x006A7520, DAOLib dev/PATHFINDING.md (the tilt section).
//!
//! - **The target:** each ground normal n gives q = ShortestArc(Z, n) * Rz(heading); the pitch is the elevation of q's
//!   forward axis, the roll the twist left once the yaw and pitch are peeled off (positive pitch nose up, positive roll
//!   right side down). Precision 0: the one normal at the creature. Precision 1: GroundHeight's normals at pos +-
//!   facing * PerSpace, from the creature's height up, the two (pitch, roll) pairs averaged; a missed ray gives 0
//!   and 0. Clamped to the limits.
//! - **The slew,** per axis: cur += sign(d) * min(w * k * dt, |d|), w = 180 (1 - t) + 720 t degrees a second, t =
//!   min(|d| / 180, 1); k 0.2 running, 0.8 walking, 0.1 standing with a root-motion clip held, 1 otherwise ([`rate`]).
//!
//! - **When the target is taken:** only while the creature's placement mark is set ([`Tilt`]); after `BuildModel` the
//!   tilt snaps.
//!
//! The rate factor is chosen by the creature's movement mode (+0xB20) at 0x006A7AF7 to 0x006A7B26: mode 2 the float at
//! 0x00C021E4 (0.2), mode 1 the one at 0x00C021E8 (0.8), and mode 0 with a root-motion clip held
//! (`IsRootMotionClipHeld` 0x00695670, the animation set's +0xC0) the one at 0x00C021EC (0.1); else 1.

mod slew;
mod terrain;
#[cfg(test)]
mod tests;

pub use slew::{
    ON_TARGET, RATE_ROOT_MOTION, RATE_RUNNING, RATE_WALKING, STATE_RUNNING, STATE_STANDING, STATE_WALKING, rate, step,
    weight,
};
pub use terrain::{LYING, Params, clamp_to_limit, limits_of, sample, target};

/// A creature's body tilt as `CCCreature` keeps it: the tilt now (read from the model's orientation in the exe), the
/// target (+0xB30, +0xB34), the slew weights (+0xB38, +0xB3C) and the placement mark (+0xB40 dirty, +0xB41 apply at
/// once).
///
/// The target is not found every frame: `UpdateTerrainTilt` (0x006A7520) takes it only while the mark is set, on a full
/// update outside the dialog and cutscene modes, and clears it at its end (0x006A7ACB). The mark is set by
/// [`mark_placement_dirty`](Self::mark_placement_dirty) (`CCCreature::MarkPlacementDirty` 0x0069EE60, the only setter),
/// which the exe calls from `Play` on a change of the animation's `State` (`played`, 0x006AA884), from
/// `OnPositionChanged` (0x006B60F1) and `OnOrientationChanged` (0x006A019C) with no snap, and from `BuildModel`
/// (0x006BE1E1) with it ([`built`](Self::built)). With the snap set the weights are left alone and `UpdateBodyTilt`
/// (0x006A7AE0) puts the tilt on its target (0x006A7BCD, 0x006A7C57) instead of slewing; the snap flag is never cleared
/// but by the next mark.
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
    /// A creature as `BuildModel` leaves it (0x006BE1E1: marked, to apply at once); the constructor's (0x006BA523 to
    /// 0x006BA549) target, weights and tilt are 0.
    pub fn built() -> Self {
        let mut tilt = Self::default();
        tilt.mark_placement_dirty(true);
        tilt
    }

    /// `CCCreature::MarkPlacementDirty` (0x0069EE60): the target is to be found again, and `at_once` rewrites the snap
    /// flag.
    pub fn mark_placement_dirty(&mut self, at_once: bool) {
        self.dirty = true;
        self.at_once = at_once;
    }

    /// Part of `CCCreature::Play`: `CCCreature::Play` (0x006AA7E0) of an animation the creature has: the mark
    /// (0x006AA884, no snap) when the new animation's `State` is 1 (`iVar3 == 1`) or is not the one of the animation it
    /// leaves (`GetAnimState`, [`super::rows::state_of`](crate::world::objects::placeable::state_of)). Left: the app
    /// calls this for each play its clip set records, which counts a replacement's clip played for a row the creature
    /// lacks (no mark in the exe, the JZ at 0x006AA852) and the plays made on the animation base without this function;
    /// telling them apart needs each of the clip set's callers read against its own exe function.
    pub fn mark_placement_on_state_change(&mut self, old_state: i32, new_state: i32) {
        if new_state == super::rows::STATE_LYING || old_state != new_state {
            self.mark_placement_dirty(false);
        }
    }

    /// The tilt now, degrees.
    pub fn current(&self) -> (f32, f32) {
        (self.pitch, self.roll)
    }

    /// One full update of the creature (`UpdateBodyTilt` 0x006A7AE0, whose first call is `UpdateTerrainTilt`
    /// 0x006A7520): with the mark set, no dialog or cutscene mode (0x006A7548) and an area (0x006A75EB), `target` finds
    /// the target, the weights follow it unless the snap flag is set, and the mark is cleared; then the tilt slews to
    /// the target at `rate`, or snaps to it. Answers the tilt when it moved.
    pub fn update(
        &mut self,
        mode: crate::gui::GameMode,
        has_area: bool,
        rate: f32,
        dt: f32,
        target: impl FnOnce() -> (f32, f32),
    ) -> Option<(f32, f32)> {
        if self.dirty && !matches!(mode, crate::gui::GameMode::Dialog | crate::gui::GameMode::Cutscene) && has_area {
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
