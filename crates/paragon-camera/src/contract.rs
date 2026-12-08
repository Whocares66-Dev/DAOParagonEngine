//! The camera's contract (the area's page, part 5): one test a property, at the area's boundary, which is a frame of
//! the explore camera run on the player's input and the scene's answers, and the pose that comes out. Each test says
//! whether its property is exact (an integer, a tie, a threshold or an order) or held to a tolerance (a continuous
//! value).
//!
//! [`Bench`] is that boundary: a creature on open ground, the controller and the rig, and one explore frame
//! ([`update`]).

use super::fixture::{CLIENT, GROUND_SCALE, SENSITIVITY, TALL, close, ground, member_at, options, target_at};
use super::look_latch::LookLatch;
use super::*;

/// Fixture: the scene camera's near plane.
const NEAR: f32 = 0.15;
/// Fixture: a frame at 60 a second, and one shorter than a substep (0.015 s), which is one substep.
const FRAME: f32 = 1.0 / 60.0;
const SHORT: f32 = 0.01;

/// A frame's input, as the numbered inputs give it.
#[derive(Clone, Copy, Default)]
struct In {
    /// Input 14, the look button, and 16, the pan button; the latch as the input's side keeps it.
    look: bool,
    pan: bool,
    latched: bool,
    /// The mouse's movement, mickeys.
    mouse: [i32; 2],
    /// The wheel's notches since the last frame, in positive.
    wheel: i32,
    zoom_in: bool,
    zoom_out: bool,
    /// The pan keys: x -1 left, 1 right; y 1 up, -1 down.
    arrows: [i32; 2],
    cursor: Option<[i32; 2]>,
    /// The turn keys, -1 left and 1 right, and the pitch keys, 1 up and -1 down.
    turn: i32,
    tilt: i32,
    /// The cursor against the client rectangle, for the screen's edge.
    edge: Option<[f32; 2]>,
}

/// The scene's answers: a wall as a sphere about `centre` that a sweep leaving it stops at, the rays blocked or not,
/// and where a sphere meets the level (past `blocked_far` metres from the centre, or past `blocked_beyond_x`).
#[derive(Default)]
struct FakeScene {
    centre: Vec3,
    wall: Option<f32>,
    ray_blocked: bool,
    blocked_far: Option<f32>,
    blocked_beyond_x: Option<f32>,
}

impl Sweeps for FakeScene {
    fn camera_sweep(&self, from: Vec3, to: Vec3, _radius: f32, _mask: u32) -> Option<Vec3> {
        let wall = self.wall?;
        let (a, b) = ((from - self.centre).length(), (to - self.centre).length());
        (a <= wall + 1e-3 && b > wall + 1e-3).then(|| from + (to - from) * ((wall - a) / (b - a)).max(0.0))
    }

    fn ray_clear(&self, _from: Vec3, _to: Vec3, _mask: u32) -> bool {
        !self.ray_blocked
    }

    fn sphere_clear(&self, at: Vec3, _radius: f32, _mask: u32) -> bool {
        self.blocked_far.is_none_or(|far| (at - self.centre).length() <= far)
            && self.blocked_beyond_x.is_none_or(|x| at.x <= x)
    }
}

/// The explore camera over one creature on open ground.
struct Bench {
    controller: CameraController,
    rig: CameraRig,
    scene: FakeScene,
    /// The controlled creature: its place and its forward.
    at: Vec3,
    forward: Vec3,
    tall: f32,
    /// The places of the hostile targets the tactical view keeps in its centre.
    hostile: Vec<Vec3>,
    /// The options' axis inversions and edge panning.
    invert: [bool; 2],
    edge_panning: bool,
    /// The rig's place and the orbit's centre after the last frame.
    eye: Vec3,
    pivot: Vec3,
}

impl Bench {
    /// The creature at the origin facing +y, the camera reset behind it as a load leaves it, one frame run.
    fn new() -> Self {
        let mut bench = Self {
            controller: CameraController::default(),
            rig: CameraRig::default(),
            scene: FakeScene::default(),
            at: Vec3::ZERO,
            forward: Vec3::new(0.0, 1.0, 0.0),
            tall: TALL,
            hostile: Vec::new(),
            invert: [false; 2],
            edge_panning: false,
            eye: Vec3::ZERO,
            pivot: Vec3::ZERO,
        };
        bench.reset();
        bench.frame(In::default(), FRAME);
        bench.scene.centre = bench.pivot;
        bench
    }

    fn target(&self) -> Target {
        Target {
            forward: self.forward,
            height: self.tall,
            ..target_at(self.at)
        }
    }

    /// Runs `run` on the controller and the rig with the frame the host would hand for the input.
    fn with_frame<R>(&mut self, i: In, run: impl FnOnce(&mut CameraController, &mut CameraRig, &Frame) -> R) -> R {
        let party = Party {
            members: vec![member_at(self.at, true)],
            hostile_targets: self.hostile.clone(),
        };
        let frame = Frame {
            input: Input {
                look: i.look,
                pan: i.pan,
                latched: i.latched,
                mouse: i.mouse,
                wheel: wheel_notch(i.wheel, i.zoom_in),
                zoom_in: i.zoom_in,
                zoom_out: i.zoom_out,
                pan_left: i.arrows[0] < 0,
                pan_right: i.arrows[0] > 0,
                pan_up: i.arrows[1] > 0,
                pan_down: i.arrows[1] < 0,
                cursor: i.cursor,
                turn_left: i.turn < 0,
                turn_right: i.turn > 0,
                pitch_up: i.tilt > 0,
                pitch_down: i.tilt < 0,
                edge: i.edge.map(|at| (at, CLIENT)),
            },
            options: Options {
                invert_x: self.invert[0],
                invert_y: self.invert[1],
                edge_panning: self.edge_panning,
                ..options()
            },
            target: Some(self.target()),
            party: &party,
            near: NEAR,
            client: CLIENT,
            around: Around {
                scene: Some(&self.scene),
                ..Around::nothing()
            },
            ground_under: &ground,
        };
        run(&mut self.controller, &mut self.rig, &frame)
    }

    /// The load-time reset behind the creature (`GameModeLoading::BeginFade` 0x006C60F0), in the loading mode, the
    /// switch into which cleared the rig's behaviours.
    fn reset(&mut self) {
        self.rig.clear_behaviours();
        self.with_frame(In::default(), |controller, rig, frame| {
            settle(controller, rig, frame, false)
        });
    }

    /// Control goes to a creature at `to` (`CameraControllerBase::SetTarget` 0x007EE840).
    fn switch_to(&mut self, to: Vec3) {
        let old = self.at;
        self.at = to;
        self.controller.target_changed(&self.target(), Some(old));
    }

    /// A script's `SetZoomLevel`, as the command leaves it on the setting's scale.
    fn script_zoom(&mut self, target: f32) {
        self.controller.set_script_zoom(target);
    }

    /// One explore frame; whether the tutorial's zoom-in event was sent.
    fn frame(&mut self, i: In, dt: f32) -> bool {
        let told = self.with_frame(i, |controller, rig, frame| update(controller, rig, frame, dt));
        self.eye = Vec3::new(self.rig.place[0], self.rig.place[1], self.rig.place[2]);
        self.pivot = self.rig.orbit_centre(&Around::nothing());
        told.zoom_in
    }

    fn frames(&mut self, i: In, dt: f32, count: u32) {
        for _ in 0..count {
            self.frame(i, dt);
        }
    }

    /// The zoom setting (-1 tactical to 1 close) and the rig's eased zoom on the same scale.
    fn setting(&self) -> f32 {
        self.controller.setting()
    }

    fn zoom(&self) -> f32 {
        self.controller.zoom(&self.rig)
    }

    fn focus(&self) -> Vec3 {
        self.controller.focus()
    }

    /// The rig's field of view, degrees, and the orbit's yaw, radians.
    fn fov(&self) -> f32 {
        self.rig.fov
    }

    fn yaw(&self) -> f32 {
        self.rig.yaw()
    }

    /// The camera's distance from its pivot and its pitch from straight above, as placed.
    fn distance(&self) -> f32 {
        (self.eye - self.pivot).length()
    }

    fn pitch(&self) -> f32 {
        ((self.eye.z - self.pivot.z) / self.distance()).acos()
    }

    /// Zoomed all the way out and settled there.
    fn tactical() -> Self {
        let mut bench = Self::new();
        bench.frame(
            In {
                wheel: -6,
                ..In::default()
            },
            FRAME,
        );
        bench.frames(In::default(), FRAME, 300);
        assert_eq!(bench.setting(), -1.0);
        assert!((bench.zoom() + 1.0).abs() < 1e-6);
        bench
    }
}

fn wheel(notches: i32) -> In {
    In {
        wheel: notches,
        ..In::default()
    }
}

/// The orbit's lag over a frame of `dt` (one substep of 0.015 s and the rest): the turn a rate gives.
fn lagged(rate: f32, dt: f32) -> f32 {
    let (mut speed, mut turned) = (0.0, 0.0);
    for h in [0.015, dt - 0.015] {
        speed += (60.0 * rate - 20.0 * speed) * h;
        turned += speed * h;
    }
    turned
}

mod core_properties;
mod tactical_and_input;
