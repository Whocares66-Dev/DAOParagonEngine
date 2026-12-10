//! Fixtures the cutscene's tests share.

use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor_list::apply_henchman_actions;
use crate::conversation::cutscene::step::{Actor, Ctx, Host, JumpPose};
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

/// Fixture: an action of the henchman tests, its type byte, its head-tracking target and a tag to tell it from the
/// others.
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

/// A step's host as a test gives it: each test host answers what its case reads, and the rest is a cut with no files,
/// no scene, no curves, no travel and no overlay clip (the [`Host`] it is, through the impl below).
pub(crate) trait FakeHost {
    fn value(&self, _actor: usize, _action: usize, _curve: usize, _time: f32) -> f32 {
        0.0
    }
    fn travel_at(&self, _actor: usize, _action: usize, _time: f32) -> (Option<Vec3>, Option<Quat>) {
        (None, None)
    }
    fn travel_last_keys(&self, _actor: usize, _action: usize) -> (Option<Vec3>, Option<Quat>) {
        (None, None)
    }
    fn shake_tables(&self, _actor: usize, _action: usize) -> Vec<Vec<f32>> {
        Vec::new()
    }
    fn trace_ground_height(&self, _place: Vec3, _range: f32) -> Option<f32> {
        None
    }
    fn room_at(&self, _place: Vec3) -> Option<i32> {
        None
    }
    fn has_stage_file(&self) -> bool {
        false
    }
    fn stage_place(&self, _tag: &str) -> Option<(Vec3, Quat)> {
        None
    }
    fn stage_camera(&self, _actor: usize, _action: usize) -> Option<JumpPose> {
        None
    }
}

impl<T: FakeHost> Host for T {
    fn value(&self, actor: usize, action: usize, curve: usize, time: f32) -> f32 {
        FakeHost::value(self, actor, action, curve, time)
    }
    fn travel_at(&self, actor: usize, action: usize, time: f32) -> (Option<Vec3>, Option<Quat>) {
        FakeHost::travel_at(self, actor, action, time)
    }
    fn travel_last_keys(&self, actor: usize, action: usize) -> (Option<Vec3>, Option<Quat>) {
        FakeHost::travel_last_keys(self, actor, action)
    }
    fn shake_tables(&self, actor: usize, action: usize) -> Vec<Vec<f32>> {
        FakeHost::shake_tables(self, actor, action)
    }
    fn trace_ground_height(&self, place: Vec3, range: f32) -> Option<f32> {
        FakeHost::trace_ground_height(self, place, range)
    }
    fn room_at(&self, place: Vec3) -> Option<i32> {
        FakeHost::room_at(self, place)
    }
    fn has_stage_file(&self) -> bool {
        FakeHost::has_stage_file(self)
    }
    fn stage_place(&self, tag: &str) -> Option<(Vec3, Quat)> {
        FakeHost::stage_place(self, tag)
    }
    fn stage_camera(&self, actor: usize, action: usize) -> Option<JumpPose> {
        FakeHost::stage_camera(self, actor, action)
    }
    fn clip_is_overlay(&self, _actor: usize, _action: usize) -> bool {
        false
    }
}

/// The most actors a test's cut has: the length of the per-actor answers [`cut`] gives.
const ACTORS: usize = 8;
/// No actor bound, with a look-at, driving a creature or with a transition clip.
const NO_FLAGS: [bool; ACTORS] = [false; ACTORS];
const NOT_BOUND: [Option<(Vec3, Quat)>; ACTORS] = [None; ACTORS];
const NO_CLIPS: [Option<f32>; ACTORS] = [None; ACTORS];
/// No actor placed by the step yet (`advance`'s positions).
pub(crate) const NOWHERE: [Option<Vec3>; ACTORS] = [None; ACTORS];
/// A stage at the world's origin, unturned.
pub(crate) const UNTURNED: (Vec3, Quat) = (Vec3::ZERO, Quat::IDENTITY);

/// A cut of `actors` over `host` on an [`UNTURNED`] stage at 30 frames a second: no henchman, lift, conversation, grid
/// or light occlusion, no actor bound, with a look-at, driving a creature or with a transition clip. A test sets over
/// it (`Ctx { stage, ..cut(actors, host) }`) what its case needs.
pub(crate) fn cut<'a>(actors: &'a [Actor], host: &'a dyn Host) -> Ctx<'a> {
    Ctx {
        actors,
        stage: UNTURNED,
        henchman: None,
        auto_lift: 0.0,
        conversation: false,
        incoming: Vec3::ZERO,
        fps: 30.0,
        grid: None,
        light_occlusion: false,
        has_look_at: &NO_FLAGS,
        drawn: &NO_FLAGS,
        mapped: &NO_FLAGS,
        transition_clip: &NO_CLIPS,
        bound_at: &NOT_BOUND,
        host,
    }
}
