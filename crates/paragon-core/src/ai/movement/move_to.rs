//! `CCCreature::MoveTo` (0x006BBB70): where a clip's root motion takes a creature that is walking a path.
//!
//! `CCCreature::ApplyRootMotion` (0x006A3150) hands the place `RootMotion::Update` (0x00A65ED0) has just given to the
//! creature's `MoveTo` (slot 0x11C, called at 0x006A34BD) with the root motion itself. A creature that stands, or that
//! the keys drive, goes to that place by its controller. One that follows a path does not: the step is measured as how
//! much farther from the clip's origin the new place is than the creature, and the creature is advanced that far along
//! its path (`MovementController::AdvanceAlongPath` 0x00A63F40), so a start clip that does not head along the first leg
//! still carries the creature down the path. Then `UpdateController` (0x006B6880) moves the capsule there.

use crate::ai::movement::Motion;
use crate::ai::movement::STOP_RADIUS;
use crate::ai::movement::advance_along_path;
use crate::ai::movement::movement_controller::MovementController;
use crate::math::Vec2;
use crate::math::Vec3;
use std::cmp::Ordering;

/// How much farther from the clip's origin `requested` is than `current` (0x006BBB70: `Magnitude(origin - requested) -
/// Magnitude(origin - current)`, each `Vector3::Magnitude` 0x00451990 of an SSE difference): the step's growth of the
/// chord from where the clip began.
pub fn chord_growth(origin: Vec3, current: Vec3, requested: Vec3) -> f32 {
    (origin - requested).length() - (origin - current).length()
}

impl<N> MovementController<N> {
    /// `CCCreature::MoveTo` (0x006BBB70) up to its call of `UpdateController`: the place the controller is then moved
    /// to, none where the root motion's place is the creature's own (`Vector3::NotEquals` 0x004D4EF0 false: the
    /// function returns and the controller is not moved at all).
    ///
    /// `origin` is the root motion's place (`RootMotion` +0), `current` the creature's, `requested` the place the root
    /// motion gave, `orientation` the creature's. For a creature that is not driven (+0xF4), not idle (state +0xF0
    /// not 0) and whose path has points (`GetPathPointCount` above 0): where the chord grew ([`chord_growth`] above 0)
    /// the creature is advanced by that much along its path from where it stands, a waypoint reached passed as the walk
    /// passes it; where it did not, it stays. The direction `AdvanceAlongPath` leaves is the function's own local (a
    /// copy of the orientation) and is dropped. An advance also makes the path no longer new to the follower: on a
    /// path's first call (`NextWaypoint` 0 with the flag +8 clear, tested at 0x00A64048) `AdvanceAlongPath` moves the
    /// index past the start itself, so the `FollowPath` (0x00A64350) after it blends its heading as on any other frame
    /// ([`MovementController::followed`]). Any other creature goes to `requested`.
    pub fn move_to(&mut self, origin: Vec3, current: Vec3, requested: Vec3, orientation: Vec3) -> Option<Vec3> {
        if current == requested {
            return None;
        }
        if self.driven || self.motion == Motion::Idle || self.path.is_empty() {
            return Some(requested);
        }
        let advance = chord_growth(origin, current, requested);
        // `advance > 0.0f` (a NaN fails it): the creature stays where it is.
        if advance.partial_cmp(&0.0) != Some(Ordering::Greater) {
            return Some(current);
        }
        let points: Vec<Vec2> = self.path.iter().map(|p| p.xy()).collect();
        // The path's index as the exe keeps it: `AdvanceWaypoint` (0x00A63E10) never moves it past the last waypoint,
        // so a path walked to its end (this controller's index past the path, [`MovementController::finish_path`])
        // still aims at its last one, and a stop clip begun at the end carries the creature the rest of the way to it
        // (#582: a stop begun on the frame the last waypoint was passed dropped that frame's step, and the clip moved
        // nothing).
        let index = self.next.min(points.len() - 1);
        let walked_to = self.path.get(index).copied();
        let advanced = advance_along_path(
            current.xy(),
            &points,
            index,
            STOP_RADIUS,
            advance,
            orientation.xy(),
            false,
        );
        if advanced.passed {
            self.pass_waypoint();
        }
        self.followed = self.path.first().copied();
        let height = walked_to.filter(|_| advanced.passed).map_or(current.z, |w| w.z);
        Some(advanced.position.extend(height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A controller walking the path `points`, its next waypoint the second.
    fn walking(points: &[Vec3]) -> MovementController<()> {
        MovementController::<()> {
            path: points.to_vec(),
            next: 1,
            motion: Motion::Moving,
            ..MovementController::default()
        }
    }

    /// While a creature follows a path and the keys do not drive it, a root-motion step shall move it along its path by
    /// how much farther from the clip's origin the step's place is than the creature, not toward the clip's place; and
    /// a step that takes it no farther from the origin shall leave it where it is. [CCCreature::MoveTo 0x006BBB70;
    /// MovementController::AdvanceAlongPath 0x00A63F40]
    #[test]
    fn a_walkers_root_motion_step_goes_along_its_path_by_the_chords_growth() {
        let origin = Vec3::ZERO;
        let here = Vec3::new(1.0, 0.0, 0.0);
        // The clip heads sideways, the path straight on along x.
        let sideways = Vec3::new(1.0, 2.0, 0.0);
        let mut walker = walking(&[here, Vec3::new(9.0, 0.0, 0.0)]);
        let moved = walker
            .move_to(origin, here, sideways, Vec3::new(0.0, 1.0, 0.0))
            .unwrap();
        let growth = 5.0_f32.sqrt() - 1.0;
        assert!((moved.x - (1.0 + growth)).abs() < 1e-5, "{moved:?}");
        assert_eq!((moved.y, moved.z), (0.0, 0.0), "on the path, not at the clip's place");
        // A place nearer the origin than the creature stands: the creature is not moved back.
        let nearer = Vec3::new(0.5, 0.1, 0.0);
        assert_eq!(
            walker.move_to(origin, here, nearer, Vec3::new(0.0, 1.0, 0.0)),
            Some(here)
        );
    }

    /// When a creature's path has been walked to its end (the index past its last waypoint) but the creature stands
    /// short of that waypoint, its stop clip's root-motion steps shall carry it along the path to the last waypoint, by
    /// each step's chord growth, and onto it once within the path's stop radius. [CCCreature::MoveTo 0x006BBB70;
    /// MovementController::AdvanceWaypoint 0x00A63E10 never moves the index past the last waypoint, so
    /// MovementController::AdvanceAlongPath 0x00A63F40 still aims at it; #582: the stop begun on the frame the last
    /// waypoint was passed dropped that frame's step, 0.107 m short, and the clip moved nothing]
    #[test]
    fn a_stop_clip_carries_a_walked_path_onto_its_last_waypoint() {
        let last = Vec3::new(2.0, 0.0, 0.0);
        let mut walker = walking(&[Vec3::ZERO, last]);
        walker.finish_path();
        walker.motion = Motion::Stopping;
        let facing = Vec3::new(1.0, 0.0, 0.0);
        // The stop clip begins where the creature was held, 0.1 m short; its root motion goes on along x.
        let origin = Vec3::new(1.9, 0.0, 0.0);
        let first = walker
            .move_to(origin, origin, Vec3::new(1.96, 0.0, 0.0), facing)
            .unwrap();
        assert!(
            (first.x - 1.96).abs() < 1e-5 && first.y == 0.0,
            "carried along the path: {first:?}"
        );
        let second = walker.move_to(origin, first, Vec3::new(2.0, 0.0, 0.0), facing).unwrap();
        assert_eq!(second, last, "onto the last waypoint within the stop radius");
        assert_eq!(walker.next, walker.path.len(), "the path stays walked");
    }

    /// When a root-motion step advances a creature along a path the follower has not yet stepped along, the path shall
    /// be no longer new to the follower, so its next step blends its heading; a step that does not advance it shall
    /// leave the path new. [CCCreature::MoveTo 0x006BBB70; MovementController::AdvanceAlongPath 0x00A63F40:
    /// NextWaypoint 0 with the flag +8 clear, tested at 0x00A64048, moves the index on]
    #[test]
    fn a_root_motion_advance_takes_a_paths_first_call() {
        let (origin, here) = (Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
        let facing = Vec3::new(0.0, 1.0, 0.0);
        let mut walker = walking(&[here, Vec3::new(9.0, 0.0, 0.0)]);
        walker.move_to(origin, here, Vec3::new(0.5, 0.1, 0.0), facing);
        assert_eq!(walker.followed, None, "not advanced: still new");
        walker.move_to(origin, here, Vec3::new(1.0, 2.0, 0.0), facing);
        assert_eq!(walker.followed, Some(here), "advanced: no longer new");
    }

    /// While a creature stands, is driven by the keys or has no path, a root-motion step shall take it to the clip's
    /// place; and a step whose place is the creature's own shall move nothing. [CCCreature::MoveTo 0x006BBB70: the
    /// tests of +0xF4, +0xF0 and GetPathPointCount, and Vector3::NotEquals 0x004D4EF0 at its head]
    #[test]
    fn a_creature_not_walking_a_path_goes_to_the_clips_place() {
        let (origin, here, there) = (Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 0.0));
        let path = [here, Vec3::new(9.0, 0.0, 0.0)];
        let facing = Vec3::new(0.0, 1.0, 0.0);
        let mut standing = walking(&path);
        standing.motion = Motion::Idle;
        assert_eq!(standing.move_to(origin, here, there, facing), Some(there));
        let mut driven = walking(&path);
        driven.driven = true;
        assert_eq!(driven.move_to(origin, here, there, facing), Some(there));
        let mut pathless = walking(&[]);
        assert_eq!(pathless.move_to(origin, here, there, facing), Some(there));
        assert_eq!(walking(&path).move_to(origin, here, here, facing), None);
    }
}
