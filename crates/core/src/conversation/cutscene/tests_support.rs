//! Fixtures the cutscene's tests share.

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_list::apply_henchman_actions;
use crate::math::Quat;
use crate::math::Vec3;

/// Whether two vectors agree to within float rounding.
pub(crate) fn near(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5
}

/// Whether two turns agree to within float rounding.
pub(crate) fn near_turn(a: Quat, b: Quat) -> bool {
    (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5 && (a.w - b.w).abs() < 1e-5
}

/// Fixture: the step's time before.
pub(crate) const PREV: f32 = 1.0;
/// Fixture: the step's time.
pub(crate) const TIME: f32 = 2.0;

/// Fixture: a frame's seconds fed to the clock.
pub(crate) const FRAME: f32 = 0.5;

/// Fixture: a short update's seconds.
pub(crate) const SHORT: f32 = 0.1;

/// Fixture: an action of the henchman tests, its type byte, its head-tracking target and a tag to tell it from the others.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Act {
    pub(super) kind: u8,
    pub(super) target: i32,
    pub(super) tag: char,
}

/// Fixture: the type of an action that is neither an animation nor head-tracking.
pub(crate) const OTHER_KIND: u8 = 23;
/// Fixture: the henchman actor's id.
pub(crate) const HENCHMAN_ID: i32 = 77;

/// Fixture: the index of the henchman actor in the lists, and of another actor.
pub(crate) const HENCHMAN: usize = 0;
pub(crate) const BYSTANDER: usize = 1;

pub(crate) fn act(kind: ActionKind, tag: char) -> Act {
    Act {
        kind: kind as u8,
        target: 0,
        tag,
    }
}

pub(crate) fn look(target: i32, tag: char) -> Act {
    Act {
        kind: ActionKind::Headtracking as u8,
        target,
        tag,
    }
}

pub(crate) fn apply(actors: &mut [Vec<Act>], henchman: usize, template: &[Act]) {
    apply_henchman_actions(
        actors,
        henchman,
        HENCHMAN_ID,
        template,
        |a| a.kind,
        |a| Some(&mut a.target),
    );
}
