//! Path clearing, waypoint progress, and distance queries.

use super::MovementController;
use crate::ai::movement::{Motion, advance_waypoint};
use crate::math::Vec3;

impl<N> MovementController<N> {
    /// Only states 1 and 2 follow the path or drive (`MovementController::Update`, 0x00A644E0).
    pub fn is_walking(&self) -> bool {
        self.motion == Motion::Moving && (self.next < self.path.len() || self.driving().is_some())
    }

    /// `MovementPath::Clear` (0x00A62F30): the waypoints dropped and the search's record zeroed with them; the state,
    /// the stamp and the clips as they are. With the path the drive's direction goes, which the path stands for while
    /// driven.
    pub fn clear_path(&mut self) {
        self.path.clear();
        self.search = None;
        self.next = 0;
        self.desired = None;
    }

    /// `MovementController::DistanceToEnd` (0x00A63E80): the distance from a creature to its path's last point across
    /// the ground, 0 with no path (0x00A63EA2, 0x00A63EBF). The difference is taken in all four lanes (`SUBPS` at
    /// 0x00A63EFD), but only x and y are squared: the third term is `FLDZ; FMUL ST0` (0x00A63F15), 0. The squares and
    /// their sum stay on the x87 stack, rounded once to a float (0x00A63F1B) before the root, as
    /// [`crate::ai::in_way::length_2d`] does.
    pub fn distance_to_end(&self, at: Vec3) -> f32 {
        self.path
            .last()
            .map_or(0.0, |&end| crate::ai::in_way::length_2d(at - end))
    }

    /// The path walked to its end: a clip's root motion carries the creature the rest of the way, or the controller's
    /// own step put it there (`AdvanceAlongPath` 0x00A63F40).
    pub fn finish_path(&mut self) {
        self.next = self.path.len();
    }

    /// A waypoint passed (`AdvanceWaypoint` 0x00A63E10): the index moved on; at the last waypoint it refuses
    /// (0x00A63E4A), the path's end, which this controller marks by its index past the path.
    pub fn pass_waypoint(&mut self) {
        if self.next < self.path.len() {
            self.next = advance_waypoint(self.next, self.path.len()).unwrap_or(self.path.len());
        }
    }

    /// `MovementPath::HoldAtWaypoint` (0x00A62BC0): the waypoint a walk that is under way keeps while a new search runs
    /// (the held point at MovementPath +0x20, flag +0x18 = 1). The path's waypoint at its index
    /// (`Pathfinding::Path::GetWaypoint` 0x00A47620); nothing held (+0x18 = 0) when the path has no points. The
    /// engine's index never goes past the last waypoint (`AdvanceWaypoint` 0x00A63E10), so a walked path still holds
    /// its last one. This controller marks that end by an index past the path.
    pub fn hold_at_waypoint(&self) -> Option<Vec3> {
        self.path.get(self.next.min(self.path.len().saturating_sub(1))).copied()
    }

    /// `MovementPath::FinishDirectPath` (0x00A62C30): replaces the path with the held waypoint twice and sets `next` to
    /// 1 so the creature finishes walking only to that waypoint while a replacement search runs.
    pub fn finish_direct_path(&mut self, held: Vec3) {
        self.path.clear();
        self.path.extend([held, held]);
        self.next = 1;
    }
}
