use super::{Action, Actor, ActorState, Ctx, Host, JumpPose, PlayerState, advance};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::tests_support::cut;
use crate::conversation::cutscene::tests_support::{FakeHost, NOWHERE};
use crate::math::{Quat, Vec3};

#[path = "tests_action_updates.rs"]
mod action_updates;
#[path = "tests_animation.rs"]
mod animation;
#[path = "tests_headtracking.rs"]
mod headtracking;
#[path = "tests_jumps.rs"]
mod jumps;
#[path = "tests_placement.rs"]
mod placement;
#[path = "tests_shake.rs"]
mod shake;
#[path = "tests_timeline.rs"]
mod timeline;
#[path = "tests_tracks.rs"]
mod tracks;

/// A host with no files and no scene, whose curves all read `value`.
struct Flat {
    value: f32,
    ground: Option<f32>,
}

/// Fixture: a [`Flat`] host whose curves are all 0, with no ground.
const FLAT: Flat = Flat {
    value: 0.0,
    ground: None,
};

impl FakeHost for Flat {
    fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
        self.value
    }
    fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
        (Some(Vec3::new(1.0, 0.0, 0.0)), None)
    }
    fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
        (Some(Vec3::new(1.0, 0.0, 0.0)), None)
    }
    fn shake_tables(&self, _: usize, _: usize) -> Vec<Vec<f32>> {
        vec![vec![10.0], vec![0.0], vec![0.0]]
    }
    fn trace_ground_height(&self, _: Vec3, _: f32) -> Option<f32> {
        self.ground
    }
}

fn actor(id: u32, actions: Vec<Action>) -> Actor {
    Actor {
        id,
        origin_position: Vec3::ZERO,
        origin_orientation: Quat::IDENTITY,
        pose: None,
        previous_pose: None,
        camera_target: None,
        actions,
    }
}

fn action(kind: ActionKind, category: u8, start: f32, stop: f32) -> Action {
    Action {
        kind_type: kind as u8,
        category,
        start,
        stop,
        text: u32::MAX,
        ..Action::default()
    }
}

/// One actor's step at `t` over `actors`, with the stage at the origin unturned.
fn run(actors: &[Actor], host: &dyn Host, t: f32, state: &mut ActorState, player: &mut PlayerState) {
    let ctx = Ctx {
        auto_lift: 0.25,
        ..cut(actors, host)
    };
    advance(&ctx, 0, t, true, &NOWHERE, state, player);
}

/// A host whose stage file has `camera` for every JumpToCamera, counting how often it is asked.
#[derive(Default)]
struct Cameras {
    camera: Option<JumpPose>,
    asked: std::cell::Cell<usize>,
}

impl FakeHost for Cameras {
    fn has_stage_file(&self) -> bool {
        true
    }
    fn stage_camera(&self, _: usize, _: usize) -> Option<JumpPose> {
        self.asked.set(self.asked.get() + 1);
        self.camera
    }
}

/// [`run`] from a fresh actor and player: their states after the step.
fn ran(actors: &[Actor], host: &dyn Host, t: f32) -> (ActorState, PlayerState) {
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    run(actors, host, t, &mut state, &mut player);
    (state, player)
}

/// A camera actor (id 7) whose one JumpToCamera is live from 0 to 10, stepped at `t` over `host`.
fn jump_to_camera_at(host: &Cameras, t: f32, state: &mut ActorState) {
    let actors = [actor(7, vec![action(ActionKind::JumpToCamera, 10, 0.0, 10.0)])];
    let ctx = Ctx {
        stage: (Vec3::new(5.0, 0.0, 0.0), Quat::from_rotation_z(0.5)),
        ..cut(&actors, host)
    };
    advance(&ctx, 0, t, true, &[None], state, &mut PlayerState::default());
}

/// Fixture: the pose the host's stage camera is placed at.
fn stage_camera_pose() -> JumpPose {
    JumpPose {
        position: Vec3::new(1.0, 2.0, 3.0),
        orientation: Quat::from_rotation_z(1.0),
        fov: Some(35.0),
    }
}

/// A host whose curve number c reads, at a time, 100 c plus that time: the value tells which curve was read and
/// when.
struct Curves;

impl FakeHost for Curves {
    fn value(&self, _: usize, _: usize, curve: usize, time: f32) -> f32 {
        100.0 * curve as f32 + time
    }
}

/// An animation action from `start` to `stop` with PlayGad, BlendGad and ExtendGad as given.
fn gad_clip(start: f32, stop: f32, play: bool, blend: bool, extend: bool) -> Action {
    Action {
        play_gad: play,
        blend_gad: blend,
        extend_gad: extend,
        ..action(ActionKind::PlayAnimation, 20, start, stop)
    }
}

/// A host whose shakes have the given noise tables.
struct Noisy(Vec<Vec<f32>>);

impl FakeHost for Noisy {
    fn shake_tables(&self, _: usize, _: usize) -> Vec<Vec<f32>> {
        self.0.clone()
    }
}

/// A placed and turned actor's state.
fn placed(position: Vec3, orientation: Quat) -> ActorState {
    ActorState {
        position: Some(position),
        orientation: Some(orientation),
        ..ActorState::default()
    }
}

/// Fixture: a walk grid of two 1 m cells along x from the origin, the first of subset 4, the second of none (0xFF).
fn two_cell_grid() -> WalkGrid {
    WalkGrid::new(crate::ai::pathfinding::grid::Grid {
        columns: 2,
        rows: 1,
        cell_size: 1.0,
        padding: 0.5,
        cells: vec![0; 2],
        heights: vec![0; 2],
        sounds: vec![0; 2],
        light_subsets: vec![4, 0xFF],
        ..Default::default()
    })
}

/// One actor's step at `t` on a stage, with a lift for AutoAdjustHeight and the place already set.
fn step_placed(actors: &[Actor], host: &Flat, stage: (Vec3, Quat), lift: f32, place: Vec3) -> ActorState {
    let ctx = Ctx {
        stage,
        auto_lift: lift,
        ..cut(actors, host)
    };
    let mut state = ActorState {
        position: Some(place),
        ..ActorState::default()
    };
    let mut player = PlayerState::default();
    advance(&ctx, 0, 0.5, true, &[None], &mut state, &mut player);
    state
}

/// Asserts that `got` is a place near `want`.
#[track_caller]
fn assert_at(got: Option<Vec3>, want: Vec3) {
    assert!(got.is_some_and(|p| near(p, want)), "{got:?}, not {want:?}");
}

/// Asserts that `got` is the turn `want`.
#[track_caller]
fn assert_turned(got: Option<Quat>, want: Quat) {
    assert!(got.is_some_and(|q| same_turn(q, want)), "{got:?}, not {want:?}");
}

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-4
}

fn same_turn(a: Quat, b: Quat) -> bool {
    a.dot(b).abs() > 1.0 - 1e-4
}

/// A host whose curve 0 reads `weight` everywhere and whose clip travel is `position` and `orientation` at any
/// time.
struct Travel {
    weight: f32,
    position: Vec3,
    orientation: Quat,
}

impl FakeHost for Travel {
    fn value(&self, _: usize, _: usize, _: usize, _: f32) -> f32 {
        self.weight
    }
    fn travel_at(&self, _: usize, _: usize, _: f32) -> (Option<Vec3>, Option<Quat>) {
        (Some(self.position), Some(self.orientation))
    }
    fn travel_last_keys(&self, _: usize, _: usize) -> (Option<Vec3>, Option<Quat>) {
        (Some(self.position), Some(self.orientation))
    }
}

/// `f` over a context of the one actor in `actors`, over `host`, on the stage `stage`, the actor bound standing at
/// `bound` (none for an unbound one).
fn with_ctx(actors: &[Actor], host: &dyn Host, stage: (Vec3, Quat), bound: Option<(Vec3, Quat)>, f: impl FnOnce(&Ctx)) {
    let bound_at = [bound];
    let ctx = Ctx {
        stage,
        bound_at: &bound_at,
        ..cut(actors, host)
    };
    f(&ctx);
}

/// A host with no travel and no curves.
struct Still;

impl FakeHost for Still {}
