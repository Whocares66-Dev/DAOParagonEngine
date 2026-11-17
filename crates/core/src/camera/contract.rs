//! The camera's contract (the area's page, part 5): one test a property, at the area's boundary, which is a frame of the
//! explore camera run on the player's input and the scene's answers, and the pose that comes out. Each test says whether
//! its property is exact (an integer, a tie, a threshold or an order) or held to a tolerance (a continuous value).
//!
//! [`Bench`] is that boundary: a creature on open ground, the controller and the rig, and one explore frame ([`update`]).

use super::look_latch::LookLatch;
use super::*;

/// Fixture: the bench's options, the game's defaults (`MouseSensitivity` 1, `MouseZoomSensitivity` 2).
const SENSITIVITY: f32 = 1.0;
const ZOOM_SENSITIVITY: f32 = 2.0;
/// Fixture: the creature's height and its personal space.
const TALL: f32 = 1.7;
const SPACE: f32 = 0.35;
/// Fixture: the client's size, pixels, and the scene camera's near plane.
const CLIENT: [f32; 2] = [1280.0, 720.0];
const NEAR: f32 = 0.15;
/// Fixture: a frame at 60 a second, and one shorter than a substep (0.015 s), which is one substep.
const FRAME: f32 = 1.0 / 60.0;
const SHORT: f32 = 0.01;
/// Fixture: metres of ground a pixel of the fake unprojection.
const GROUND_SCALE: f32 = 0.01;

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

/// The scene's answers: a wall as a sphere about `centre` that a sweep leaving it stops at, the rays blocked or not, and
/// where a sphere meets the level (past `blocked_far` metres from the centre, or past `blocked_beyond_x`).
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
            place: self.at,
            forward: self.forward,
            height: self.tall,
            space: SPACE,
        }
    }

    /// Runs `run` on the controller and the rig with the frame the host would hand for the input.
    fn with_frame<R>(&mut self, i: In, run: impl FnOnce(&mut CameraController, &mut CameraRig, &Frame) -> R) -> R {
        let party = Party {
            members: vec![Member {
                place: self.at,
                selected: true,
                space: SPACE,
            }],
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
                sensitivity: SENSITIVITY,
                zoom_sensitivity: ZOOM_SENSITIVITY,
                invert_x: self.invert[0],
                invert_y: self.invert[1],
                edge_panning: self.edge_panning,
            },
            target: Some(self.target()),
            party: &party,
            near: NEAR,
            client: CLIENT,
            around: Around {
                scene: Some(&self.scene),
                find: &|_| None,
                cutscene_view: None,
            },
            ground_under: &|p, _| Some(Vec2::new(p[0] as f32 * GROUND_SCALE, -(p[1] as f32) * GROUND_SCALE)),
        };
        run(&mut self.controller, &mut self.rig, &frame)
    }

    /// The load-time reset behind the creature (`GameModeLoading::BeginFade` 0x006C60F0), in the loading mode, the switch
    /// into which cleared the rig's behaviours.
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

fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

/// Property 1, two views and nothing between (`UpdateViewSwitch` 0x0076FBF0, `UpdatePitch` 0x0076F1B0, `UpdateFieldOfView`
/// 0x0076F120, `UpdateOrbit` 0x006C2C20). Exact: the setting's snap to -1 and its lift to 0.5. To a tolerance: the radius,
/// the pitch and the field of view.
#[test]
fn two_views_and_nothing_between_0x0076fbf0() {
    let mut b = Bench::new();
    // Six notches out take the setting under 0.5; once the eased zoom has followed it down the setting is -1.
    b.frame(wheel(-6), FRAME);
    assert!(b.setting() < 0.5 && b.setting() > 0.3);
    let mut snapped = false;
    for _ in 0..300 {
        b.frame(In::default(), FRAME);
        if snapped {
            assert_eq!(b.setting(), -1.0, "the setting rests between the views");
        }
        snapped |= b.zoom() < 0.5;
    }
    assert!(snapped);
    assert!(close(b.distance(), 20.0, 1e-3), "{}", b.distance());
    assert!(close(b.pitch(), 45f32.to_radians(), 1e-3), "{}", b.pitch());
    assert!(close(b.fov(), 42.5, 1e-3), "{}", b.fov());
    // Any zoom in from the tactical view takes the setting to 0.5 at least.
    b.frame(wheel(1), FRAME);
    b.frame(In::default(), FRAME);
    assert_eq!(b.setting(), 0.5);
    // Coming in, the pitch is the rig's zoom s between 45 degrees and the close pitch it keeps, 85.
    let mut band = 0;
    for _ in 0..300 {
        b.frame(In::default(), FRAME);
        if b.zoom() < 0.5 {
            band += 1;
            let s = (b.zoom() + 1.0) / 2.0;
            let pitch = (s * 85.0 + (1.0 - s) * 45.0f32).to_radians();
            assert!(close(b.pitch(), pitch, 2e-3), "{} against {pitch} at {s}", b.pitch());
        }
    }
    assert!(band > 10);
    // The close view takes over at s = 0.75: the field of view 60, the radius between the two, the pitch as the band left it.
    assert_eq!(b.setting(), 0.5);
    assert!(close(b.zoom(), 0.5, 1e-5));
    assert!(close(b.fov(), 60.0, 1e-3));
    assert!(close(b.distance(), 0.75 * 3.0 + 0.25 * 20.0, 1e-3), "{}", b.distance());
    assert!(close(b.pitch(), 75f32.to_radians(), 1e-2), "{}", b.pitch());
}

/// Property 1's end: where the far place is inside the level the zoom-out stops at 0.5 (`IsTacticalViewClear` 0x0076F380,
/// `OnZoomChanged` 0x0076FAA0). Exact.
#[test]
fn a_zoom_out_into_the_level_stops_at_the_close_views_edge_0x0076f380() {
    let mut b = Bench::new();
    b.scene.blocked_far = Some(10.0);
    for _ in 0..8 {
        b.frame(wheel(-1), FRAME);
    }
    b.frames(In::default(), FRAME, 120);
    assert_eq!(b.setting(), 0.5);
    assert!(close(b.zoom(), 0.5, 1e-5));
}

/// Property 2, the zoom's steps and its ease (`AddWheelZoomIn` 0x007EDB60, `ApplyZoomDelta` 0x007EDBD0, `UpdateOrbit`
/// 0x006C2C20). To a tolerance.
#[test]
fn a_wheel_notch_and_a_held_key_move_the_setting_and_the_zoom_follows_0x007edb60() {
    // A notch is MouseZoomSensitivity x 0.05: a tenth at the default.
    let mut b = Bench::new();
    b.frame(wheel(-1), SHORT);
    assert!(close(b.setting(), 0.9, 1e-6), "{}", b.setting());
    // The rig's zoom in that one substep: speed = 20 x gap x h on the 0 to 1 scale, moved by speed x h.
    let gap = 0.05;
    let moved = (20.0 * gap * SHORT) * SHORT;
    assert!(close(b.zoom(), 1.0 - 2.0 * moved, 1e-6), "{}", b.zoom());
    // A held key moves it by sensitivity squared x 0.25 a second.
    let mut b = Bench::new();
    b.frames(
        In {
            zoom_out: true,
            ..In::default()
        },
        SHORT,
        30,
    );
    assert!(close(b.setting(), 1.0 - 4.0 * 0.25 * 0.3, 1e-4), "{}", b.setting());
    // The ease's speed tops at 2 a second and holds it until it arrives.
    let mut b = Bench::new();
    b.frame(wheel(-6), FRAME);
    let mut steps = Vec::new();
    let mut was = b.zoom();
    for _ in 0..300 {
        b.frame(In::default(), FRAME);
        steps.push((was - b.zoom()) / 2.0);
        was = b.zoom();
    }
    let top = steps.iter().copied().fold(0.0, f32::max);
    assert!(close(top, 2.0 * FRAME, 1e-4), "{top}");
    let arrival = steps.iter().rposition(|&s| s > 0.0).unwrap();
    assert!(
        close(steps[arrival - 1], 2.0 * FRAME, 1e-4),
        "it slowed before arriving"
    );
    assert!(close(b.zoom(), -1.0, 1e-6));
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

/// Property 3, the look drag (`ReadInput` 0x007EDC60, `UpdateOrbit` 0x006C2C20, `UpdatePitch` 0x0076F1B0). Exact: the
/// latch's threshold, the unlatched button turning nothing. To a tolerance: the rate, its clamp, the lag, the pitch's
/// limits.
#[test]
fn the_look_drag_turns_once_latched_at_a_clamped_rate_through_the_lag_0x007edc60() {
    // Nothing latches until the summed movement passes DelayCameraLookOffset, 30.
    let mut latch = LookLatch::default();
    latch.read_input(true, false, false, false, [20.0, 10.0]);
    assert!(!latch.latched);
    latch.read_input(true, false, false, false, [1.0, 0.0]);
    assert!(latch.latched);
    // The button held and not latched turns nothing.
    let mut b = Bench::new();
    let yaw = b.yaw();
    let held = In {
        look: true,
        mouse: [10, 0],
        ..In::default()
    };
    b.frame(held, FRAME);
    assert_eq!(b.yaw(), yaw);
    // Latched: d x sensitivity x 0.04 x 0.05 / dt, handed to the rig negated, through the lag.
    let drag = In { latched: true, ..held };
    b.frame(drag, FRAME);
    let rate = 10.0 * SENSITIVITY * 0.04 * 0.05 / FRAME;
    assert!(close(b.yaw() - yaw, lagged(-rate, FRAME), 1e-5), "{}", b.yaw() - yaw);
    // The rate is clamped to 20.
    let mut b = Bench::new();
    let yaw = b.yaw();
    b.frame(
        In {
            mouse: [100_000, 0],
            ..drag
        },
        FRAME,
    );
    assert!(close(b.yaw() - yaw, lagged(-20.0, FRAME), 1e-5), "{}", b.yaw() - yaw);
    // The pitch stays within 30 to 150 degrees in the close view.
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for dy in [5000, -5000] {
        let mut b = Bench::new();
        for _ in 0..120 {
            b.frame(In { mouse: [0, dy], ..drag }, FRAME);
            low = low.min(b.pitch());
            high = high.max(b.pitch());
        }
    }
    assert!(close(low, 30f32.to_radians(), 1e-3), "{low}");
    assert!(close(high, 150f32.to_radians(), 1e-3), "{high}");
    // The tactical view takes no pitch.
    let mut b = Bench::tactical();
    b.frames(
        In {
            mouse: [0, 500],
            ..drag
        },
        FRAME,
        30,
    );
    assert!(close(b.pitch(), 45f32.to_radians(), 1e-3), "{}", b.pitch());
}

/// Property 4, the reset behind the controlled creature (`ResetBehind` 0x00770FF0, `TurnBehind` 0x007EE880,
/// `SetPitchFromZoom` 0x0076F550). Exact: the setting kept. To a tolerance: the yaw, the pitch, the pan and the pull gone.
#[test]
fn after_a_load_the_camera_is_behind_the_controlled_creature_0x00770ff0() {
    let mut b = Bench::new();
    // The view turned, the zoom at 0.6, the camera pulled in by a wall.
    b.frames(
        In {
            look: true,
            latched: true,
            mouse: [40, 0],
            ..In::default()
        },
        FRAME,
        20,
    );
    b.frame(wheel(-4), FRAME);
    b.frames(In::default(), FRAME, 120);
    b.scene.centre = b.pivot;
    b.scene.wall = Some(2.0);
    b.frames(In::default(), FRAME, 30);
    assert!(b.distance() < 3.0);
    b.scene.wall = None;
    let setting = b.setting();
    b.forward = Vec3::new(1.0, 0.0, 0.0);
    b.reset();
    b.frame(In::default(), FRAME);
    assert_eq!(b.setting(), setting);
    // Behind: from the pivot to the camera is against the creature's forward.
    let back = b.eye - b.pivot;
    let flat = Vec2::new(back.x, back.y).normalized();
    assert!(close(flat.x, -1.0, 1e-3) && close(flat.y, 0.0, 1e-2), "{flat:?}");
    // The pitch from the normalised setting n: (1 - n) x 45 + n x the close pitch.
    let n = (setting + 1.0) / 2.0;
    assert!(
        close(b.pitch(), ((1.0 - n) * 45.0 + n * 85.0f32).to_radians(), 2e-3),
        "{}",
        b.pitch()
    );
    // No pan and no pull-in: the focus on the creature, the camera at the orbit's radius.
    assert!(close(b.focus().x, b.at.x, 1e-5) && close(b.focus().y, b.at.y, 1e-5));
    let s = (b.zoom() + 1.0) / 2.0;
    assert!(
        close(b.distance(), s * 3.0 + (1.0 - s) * 20.0, 1e-3),
        "{}",
        b.distance()
    );
}

/// Property 5, the pull-in (`UpdatePullIn` 0x006C3710, `ApplyPullInHit` 0x006C32C0, `ReleasePullIn` 0x006C35A0). To a
/// tolerance.
#[test]
fn the_pull_in_goes_in_at_fifteen_a_second_and_lets_out_from_rest_0x006c3710() {
    let mut b = Bench::new();
    assert!(close(b.distance(), 3.0, 1e-3), "{}", b.distance());
    // A wall 2 m from the pivot: the want is 1 m, approached at 15 m/s.
    b.scene.wall = Some(2.0);
    b.frame(In::default(), FRAME);
    assert!(close(b.distance(), 3.0 - 15.0 * FRAME, 1e-3), "{}", b.distance());
    b.frames(In::default(), FRAME, 30);
    assert!(close(b.distance(), 2.0, 1e-3), "{}", b.distance());
    // The wall gone, the pull lets out by min(speed, 15) x dt, the speed growing by 10 a second from the zero the last
    // hit left it at: that frame's own release already grew it once.
    b.scene.wall = None;
    b.frames(In::default(), SHORT, 7);
    let let_out: f32 = (0..6)
        .map(|frame| (10.0 * FRAME + 10.0 * SHORT * frame as f32) * SHORT)
        .sum();
    assert!(
        close(b.distance(), 2.0 + let_out, 5e-4),
        "{} against {}",
        b.distance(),
        2.0 + let_out
    );
    // Where the ray from the new place to the pivot is blocked the want is taken at once.
    let mut b = Bench::new();
    b.scene.wall = Some(2.0);
    b.scene.ray_blocked = true;
    b.frame(In::default(), FRAME);
    assert!(close(b.distance(), 2.0, 1e-3), "{}", b.distance());
    // A hit that would move the camera back against its look changes nothing: the wall gone further out, the pull is
    // let out by the release, not put on the new want.
    b.scene.wall = Some(2.5);
    b.frame(In::default(), FRAME);
    assert!(b.distance() < 2.1, "{}", b.distance());
}

/// Property 6, the tactical pan (`TacticalStep` 0x00771060, `PlayerPan` 0x007703F0, `PartyInView` 0x00770230,
/// `PanClearsLevel` 0x0076F420, `EaseFocusBackToTarget` 0x0076F470). Exact: no pan off the tactical view. To a tolerance:
/// the pan's speed, where it is refused, the ease back.
#[test]
fn the_tactical_pan_moves_the_focus_and_is_refused_out_of_sight_0x00771060() {
    let right = In {
        arrows: [1, 0],
        ..In::default()
    };
    // Off the tactical view the arrows move nothing.
    let mut b = Bench::new();
    b.frames(right, FRAME, 30);
    assert_eq!(b.focus().x, 0.0);
    // At it: 20 m/s along the camera's flat right, which behind a creature facing +y is +x.
    let mut b = Bench::tactical();
    b.frames(right, FRAME, 15);
    assert!(
        close(b.focus().x, 5.0, 2e-2) && close(b.focus().y, 0.0, 1e-3),
        "{:?}",
        b.focus()
    );
    b.frames(In::default(), FRAME, 10);
    assert!(close(b.focus().x, 5.0, 2e-2), "{:?}", b.focus());
    // Zooming in eases the focus back to the creature over max(0.3, 0.6 x (1 - d / 60)) s.
    let seconds = 0.6 * (1.0 - b.focus().x / 60.0);
    b.frame(wheel(1), SHORT);
    b.frames(In::default(), SHORT, (seconds / SHORT) as u32 / 2);
    assert!(b.focus().x > 1.0 && b.focus().x < 4.0, "{:?}", b.focus());
    b.frames(In::default(), SHORT, (seconds / SHORT) as u32 / 2 + 2);
    assert!(close(b.focus().x, 0.0, 1e-3), "{:?}", b.focus());
    // A pan that would leave no party member on the screen is refused.
    let mut b = Bench::tactical();
    b.frames(right, FRAME, 180);
    let stopped = b.focus().x;
    assert!(stopped > 8.0 && stopped < 14.5, "{stopped}");
    b.frames(right, FRAME, 10);
    assert!(close(b.focus().x, stopped, 1e-3));
    // So is one that would take the camera into the level.
    let mut b = Bench::tactical();
    b.scene.blocked_beyond_x = Some(2.0);
    b.frames(right, FRAME, 60);
    assert!(b.focus().x > 1.5 && b.focus().x <= 2.0 + 1e-3, "{:?}", b.focus());
    // A middle drag grabs the ground: the focus moves by the ground under the pointer's two places.
    let mut b = Bench::tactical();
    let drag = In {
        pan: true,
        latched: true,
        mouse: [-10, 0],
        cursor: Some([400, 300]),
        ..In::default()
    };
    b.frame(drag, FRAME);
    let first = b.focus();
    b.frame(
        In {
            cursor: Some([390, 300]),
            ..drag
        },
        FRAME,
    );
    assert!(
        close(b.focus().x - first.x, 10.0 * GROUND_SCALE, 1e-4),
        "{}",
        b.focus().x - first.x
    );
}

/// Property 7, a change of controlled creature (`SetTarget` 0x007EE840, `OnTargetChanged` 0x007709B0, `BeginFocusEase`
/// 0x007707D0). Exact: the cut beyond 15 m. To a tolerance: the ease and its length, the tactical view held still.
#[test]
fn a_change_of_controlled_creature_eases_cuts_or_holds_the_view_0x007709b0() {
    // Within 15 m in the close view: eased over max(0.3, 0.6 x (1 - d / 15)) s.
    let mut b = Bench::new();
    b.switch_to(Vec3::new(6.0, 0.0, 0.0));
    let seconds = 0.6 * (1.0 - 6.0 / 15.0);
    b.frame(In::default(), SHORT);
    assert!(b.focus().x < 0.5, "{:?}", b.focus());
    b.frames(In::default(), SHORT, (seconds / SHORT) as u32 / 2 - 1);
    assert!(b.focus().x > 2.0 && b.focus().x < 4.0, "{:?}", b.focus());
    b.frames(In::default(), SHORT, (seconds / SHORT) as u32 / 2 + 2);
    assert!(close(b.focus().x, 6.0, 1e-3), "{:?}", b.focus());
    // Beyond 15 m the camera cuts.
    let mut b = Bench::new();
    b.switch_to(Vec3::new(16.0, 0.0, 0.0));
    b.frame(In::default(), SHORT);
    assert_eq!(b.focus().x, 16.0);
    // In the tactical view the picture does not move.
    let mut b = Bench::tactical();
    let focus = b.focus();
    b.switch_to(Vec3::new(6.0, 0.0, 0.0));
    b.frames(In::default(), SHORT, 5);
    assert!(
        close(b.focus().x, focus.x, 1e-4) && close(b.focus().y, focus.y, 1e-4),
        "{:?}",
        b.focus()
    );
}

/// Property 9, a script's zoom and the tutorial's event (`ScriptCommand::SETCAMERAZOOM` 0x00666790, the base update
/// 0x007EEB70, `OnZoomChanged` 0x007EE680). Exact: the end of the range reached, the event's rule. To a tolerance: the
/// rate.
#[test]
fn a_scripts_zoom_runs_to_an_end_of_the_range_and_a_zoom_in_sends_the_tutorials_event_0x00666790() {
    let mut b = Bench::new();
    b.script_zoom(-1.0);
    // One a second toward the target's side, the player's zoom ignored meanwhile.
    b.frames(wheel(1), SHORT, 25);
    assert!(close(b.setting(), 0.75, 1e-4), "{}", b.setting());
    b.frames(In::default(), SHORT, 400);
    assert_eq!(b.setting(), -1.0);
    // At the end the player's zoom works again.
    b.frame(wheel(1), SHORT);
    b.frame(In::default(), SHORT);
    assert_eq!(b.setting(), 0.5);
    // Any zoom in sends the event, the setting at its most included; a zoom out or no zoom sends none.
    let mut b = Bench::new();
    assert!(b.frame(wheel(1), SHORT));
    assert!(!b.frame(In::default(), SHORT));
    assert!(!b.frame(wheel(-1), SHORT));
    assert!(b.frame(wheel(1), SHORT));
}

/// Property 10, the shake (`StartShake` 0x006C2390, `CameraRigShake::Update` 0x006C2440, `FrameUpdate` 0x005D7560).
/// Exact: a start while one runs is dropped; the position is not moved. To a tolerance: the turn.
#[test]
fn a_shake_turns_the_view_fades_out_and_is_not_replaced_0x006c2390() {
    let mut shake = CameraShake::default();
    assert!(shake.start([3.0, 5.0], [0.2, 0.4], 2.0));
    shake.update(0.1);
    shake.update(0.1);
    // The second update sees 0.1 s of 2 gone: the fraction 0.05.
    let fraction = 0.05f32;
    let turn = (
        (fraction * 3.0).sin() * 0.2 * (1.0 - fraction) * 50.0,
        (fraction * 5.0).cos() * 0.4 * (1.0 - fraction) * 50.0,
    );
    let (yaw, pitch) = shake.view_turn();
    assert!(close(yaw, turn.0, 1e-4) && close(pitch, turn.1, 1e-4), "{yaw} {pitch}");
    assert_eq!(shake.offset().z, 0.0);
    // A start while it runs is dropped, and changes nothing.
    let running = shake;
    assert!(!shake.start([9.0, 9.0], [9.0, 9.0], 9.0));
    assert_eq!(shake, running);
    // Past its length it is over, and another may start.
    for _ in 0..30 {
        shake.update(0.1);
    }
    assert!(shake.start([1.0, 1.0], [1.0, 1.0], 1.0));
}

/// The reshape's first property: the rig eases the zoom after the controller's whole update
/// (`GameModeExplore::UpdateCamera` 0x0070B6C0: `CameraControllerExplore::Update` 0x007714B0, then `CameraRig::Update`
/// 0x006C4C60), so the pivot's height a frame places the camera about is blended by the zoom as the frame found it, not as
/// the frame's ease left it. To a tolerance.
#[test]
fn the_rig_eases_the_zoom_after_the_controller_0x0070b6c0() {
    let mut b = Bench::tactical();
    b.frame(wheel(1), FRAME);
    b.frames(In::default(), FRAME, 6);
    let found = b.zoom();
    b.frame(In::default(), FRAME);
    assert!(b.zoom() > found && b.zoom() < 0.5);
    // `GetPivotOffset` (0x0076F640): under 0.5 the height goes to 1.8 by t = 1 - |z + 1| / 1.5.
    let t = 1.0 - (found + 1.0) / 1.5;
    let height = (1.0 - t) * TALL + t * 1.8;
    assert!(
        close(b.pivot.z - b.focus().z, height, 1e-5),
        "{} against {height}",
        b.pivot.z - b.focus().z
    );
}

// Rules of the area that the page's properties do not reach, pinned at the same boundary.

/// `PullToParty` (0x0076FDD0): with a pan kept and no party member in view, the pull's speed grows by 30 m/s a second and
/// the pan moves by it toward the member nearest the focus; back in view the speed falls by 900 a second to nothing. To a
/// tolerance.
#[test]
fn a_party_out_of_view_pulls_the_pan_back_0x0076fdd0() {
    let mut b = Bench::tactical();
    b.frames(
        In {
            arrows: [1, 0],
            ..In::default()
        },
        FRAME,
        15,
    );
    let pan = b.focus().x - b.at.x;
    // The creature gone 40 m off in one frame: out of the camera's view as it was drawn.
    b.at.x -= 40.0;
    b.frame(In::default(), SHORT);
    let pulled = 30.0 * SHORT * SHORT;
    assert!(
        close(b.focus().x - b.at.x, pan - pulled, 1e-4),
        "{} against {}",
        b.focus().x - b.at.x,
        pan - pulled
    );
    // The camera over the new focus shows it again: the speed is gone within the frame, and the pan stays.
    let pan = b.focus().x - b.at.x;
    b.frames(In::default(), SHORT, 3);
    assert!(close(b.focus().x - b.at.x, pan, 1e-4));
}

/// `KeepInView` (0x00770BB0) and `IsHostileTargetInCentre` (0x00770A10): the tactical view follows the creature, unless
/// a hostile target is in the screen's centre and the selected members are inside the margins, where it holds still. To
/// a tolerance.
#[test]
fn the_tactical_view_holds_still_about_a_hostile_target_in_its_centre_0x00770bb0() {
    let mut b = Bench::tactical();
    b.at.x += 1.0;
    b.frame(In::default(), SHORT);
    assert!(close(b.focus().x, 1.0, 1e-4), "the view follows: {:?}", b.focus());
    let mut b = Bench::tactical();
    b.hostile = vec![b.focus()];
    b.at.x += 1.0;
    b.frame(In::default(), SHORT);
    assert!(close(b.focus().x, 0.0, 1e-4), "the view holds: {:?}", b.focus());
}

/// `EaseTacticalHeight` (0x00770030): the height the tactical view looks at is the highest member's less the margin
/// (0.25 x 20 m x cos 45), and never under the members' mean. To a tolerance.
#[test]
fn the_partys_height_is_under_its_highest_member_and_not_under_its_mean_0x00770030() {
    let member = |z: f32| Member {
        place: Vec3::new(0.0, 0.0, z),
        selected: false,
        space: SPACE,
    };
    assert_eq!(party_height(&[]), None);
    let margin = 0.25 * 20.0 * 45f32.to_radians().cos();
    assert!(close(
        party_height(&[member(0.0), member(10.0)]).unwrap(),
        10.0 - margin,
        1e-4
    ));
    assert!(close(party_height(&[member(0.0), member(2.0)]).unwrap(), 1.0, 1e-6));
}

/// `SnapToTarget` (0x0076FCE0): the focus at the creature at once, the pan gone. Exact.
#[test]
fn a_snap_puts_the_focus_on_the_creature_and_drops_the_pan_0x0076fce0() {
    let mut b = Bench::tactical();
    b.frames(
        In {
            arrows: [1, 0],
            ..In::default()
        },
        FRAME,
        15,
    );
    assert!(b.focus().x > 4.0);
    b.controller.snap_to_target(b.at);
    assert_eq!(b.focus().x, b.at.x);
    b.frame(In::default(), FRAME);
    assert_eq!(b.focus().x, b.at.x);
}

/// The constructors (`CameraRig` 0x006C3E80, `CameraControllerExplore` 0x0076F890): a process starts with the setting at
/// the close end and the view close, the rig's field of view 60 degrees, no behaviours, no collision and no pull. Exact.
#[test]
fn a_process_starts_in_the_close_view_with_an_empty_rig_0x0076f890() {
    let (controller, rig) = (CameraController::default(), CameraRig::default());
    assert_eq!(controller.setting(), 1.0);
    assert!(!controller.is_tactical_view() && !controller.is_pan_dragging());
    assert_eq!(rig.fov, 60.0);
    assert!(rig.behaviours().is_empty());
    assert_eq!(
        (rig.collision_mode(), rig.pull_in(), rig.zoom()),
        (CollisionMode::Off, 0.0, 0.0)
    );
}

/// After a switch of mode the zoom is on the setting at once (`ClearBehaviours` 0x006C4410 zeroes the rig's zoom with its
/// records; `SetZoom` 0x006C2BF0, finding no orbit, writes it straight, from `SyncZoomToScene` 0x0076FD70 on the entry to
/// explore and from the update's base step before `ApplyOrbit` 0x0076EFA0 starts the orbit anew). To a tolerance.
#[test]
fn after_a_switch_of_mode_the_zoom_is_on_the_setting_at_once_0x006c2bf0() {
    let mut b = Bench::new();
    b.frame(wheel(-3), FRAME);
    assert!(b.zoom() > b.setting() + 0.1, "the ease has only begun");
    b.rig.clear_behaviours();
    assert!(!b.rig.has_orbit() && b.rig.zoom() == 0.0);
    b.controller.sync_zoom_to_scene(&mut b.rig, false, Some(b.at));
    b.frame(In::default(), FRAME);
    assert!(b.rig.has_orbit() && b.rig.has_look_at());
    assert!(
        close(b.zoom(), b.setting(), 1e-6),
        "{} against {}",
        b.zoom(),
        b.setting()
    );
}

/// `World::IsObjectOnScreen` (0x007C4D20) for the rig's camera: a point nearer than the near plane is off the screen; a
/// pixel within one left of the client still counts (the pixel is truncated toward zero); the margins are taken from both
/// ends. Exact.
#[test]
fn a_point_is_on_the_screen_past_the_near_plane_and_inside_the_margins_0x007c4d20() {
    let mut b = Bench::new();
    // A rig as made: at the origin, looking along +y, 60 degrees.
    b.rig = CameraRig::default();
    let seen = |b: &mut Bench, p: Vec3, margin: [f32; 2]| {
        b.with_frame(In::default(), |_, rig, frame| on_screen(rig, frame, p, margin))
    };
    assert!(seen(&mut b, Vec3::new(0.0, 1.0, 0.0), [0.0; 2]));
    assert!(!seen(&mut b, Vec3::new(0.0, NEAR / 2.0, 0.0), [0.0; 2]));
    assert!(!seen(&mut b, Vec3::new(0.0, -1.0, 0.0), [0.0; 2]));
    // A pixel's place at a metre's depth: x = ndc x tan(30 degrees) x aspect.
    let half = 30f32.to_radians().tan() * (CLIENT[0] / CLIENT[1]);
    let at = |pixel: f32| Vec3::new((pixel / CLIENT[0] * 2.0 - 1.0) * half, 1.0, 0.0);
    assert!(seen(&mut b, at(-0.5), [0.0; 2]));
    assert!(!seen(&mut b, at(-1.5), [0.0; 2]));
    assert!(seen(&mut b, at(320.5), [320.0, 0.0]));
    assert!(!seen(&mut b, at(319.5), [320.0, 0.0]));
    assert!(!seen(&mut b, at(960.5), [320.0, 0.0]));
}

/// `CameraRig::Update` (0x006C4C60) cuts a frame into 1 + trunc(dt / 0.015) substeps of at most 0.015 s that sum to it.
/// Exact: the count. To a tolerance: the lengths.
#[test]
fn a_frame_is_cut_into_substeps_of_fifteen_milliseconds_and_the_rest_0x006c4c60() {
    let steps: Vec<f32> = substeps(0.04).collect();
    assert_eq!(steps.len(), 3);
    assert!(close(steps[0], 0.015, 1e-7) && close(steps[1], 0.015, 1e-7) && close(steps[2], 0.01, 1e-6));
    assert_eq!(substeps(0.01).count(), 1);
    assert_eq!(substeps(0.0).count(), 1);
}

/// `ReadInput` (0x007EDC60), the keys: a turn key's rate is 0.1 at once and grows 3 a second to 1, left negative, and
/// is nothing while a drag is latched; `InvertXAxis` turns the yaw's rate over; a pitch key adds 0.4 to the pitch's. To a
/// tolerance (a settled rate r turns the camera by 3 x r a second through the lag).
#[test]
fn the_turn_keys_ramp_the_axes_invert_and_the_pitch_keys_tilt_0x007edc60() {
    let left = In {
        turn: -1,
        ..In::default()
    };
    // The first frame's rate is -0.1, handed to the rig negated.
    let mut b = Bench::new();
    let yaw = b.yaw();
    b.frame(left, FRAME);
    assert!(close(b.yaw() - yaw, lagged(0.1, FRAME), 1e-6), "{}", b.yaw() - yaw);
    // Held past a third of a second the rate is -1: three radians a second once the lag has settled.
    b.frames(left, FRAME, 90);
    let yaw = b.yaw();
    b.frame(left, FRAME);
    assert!(close(b.yaw() - yaw, 3.0 * FRAME, 1e-3), "{}", b.yaw() - yaw);
    // The other key turns the other way; latched, neither turns.
    let mut b = Bench::new();
    let yaw = b.yaw();
    b.frame(
        In {
            turn: 1,
            ..In::default()
        },
        FRAME,
    );
    assert!(close(b.yaw() - yaw, lagged(-0.1, FRAME), 1e-6));
    let mut b = Bench::new();
    let yaw = b.yaw();
    b.frame(In { latched: true, ..left }, FRAME);
    assert_eq!(b.yaw(), yaw);
    // InvertXAxis: the same drag turns the other way.
    let drag = In {
        look: true,
        latched: true,
        mouse: [10, 0],
        ..In::default()
    };
    let (mut plain, mut inverted) = (Bench::new(), Bench::new());
    inverted.invert[0] = true;
    let yaw = plain.yaw();
    plain.frame(drag, FRAME);
    inverted.frame(drag, FRAME);
    assert!(close(plain.yaw() - yaw, -(inverted.yaw() - yaw), 1e-6));
    // A pitch key: 0.4 on the pitch's rate, up lowering the angle from straight above.
    let mut b = Bench::new();
    b.frames(
        In {
            tilt: 1,
            ..In::default()
        },
        FRAME,
        30,
    );
    let pitch = b.pitch();
    b.frame(
        In {
            tilt: 1,
            ..In::default()
        },
        FRAME,
    );
    assert!(
        close(pitch - b.pitch(), 3.0 * 0.4 * FRAME, 1e-3),
        "{}",
        pitch - b.pitch()
    );
}

/// `ReadInput` (0x007EDC60), the screen's edge: with `ScreenEdgePanning` on, no pan key and the pan button up, a cursor
/// within a pixel of the client's left edge pans left as the left key does; a pan key wins over it. To a tolerance.
#[test]
fn the_screens_edge_pans_the_tactical_view_as_a_key_does_0x007edc60() {
    let at_edge = In {
        edge: Some([0.0, 300.0]),
        ..In::default()
    };
    // The option off: nothing.
    let mut b = Bench::tactical();
    b.frames(at_edge, FRAME, 15);
    assert_eq!(b.focus().x, 0.0);
    // On: 20 m/s to the camera's left.
    b.edge_panning = true;
    b.frames(at_edge, FRAME, 15);
    assert!(close(b.focus().x, -5.0, 2e-2), "{:?}", b.focus());
    // The pan button down keeps the edge out; a pan key is the pan.
    let x = b.focus().x;
    b.frames(In { pan: true, ..at_edge }, FRAME, 5);
    assert!(close(b.focus().x, x, 1e-4), "{:?}", b.focus());
    b.frames(
        In {
            arrows: [1, 0],
            ..at_edge
        },
        FRAME,
        15,
    );
    assert!(close(b.focus().x, x + 5.0, 2e-2), "{:?}", b.focus());
}

/// The blocked tactical view (`CameraRig::UpdateTacticalCollision` 0x006C3180, `OnZoomChanged` 0x0076FAA0,
/// `ReleaseBlockedTactical` 0x0076FBC0): a tactical camera whose place is in the level takes the setting back to 0.5 with
/// no input and holds it there; once the wide test of the far place passes the setting goes back to -1. Exact.
#[test]
fn a_tactical_camera_in_the_level_comes_in_until_its_far_place_is_clear_0x0076fbc0() {
    let mut b = Bench::tactical();
    b.scene.blocked_far = Some(10.0);
    b.frames(In::default(), FRAME, 200);
    assert_eq!(b.setting(), 0.5);
    assert!(close(b.zoom(), 0.5, 1e-5), "{}", b.zoom());
    b.scene.blocked_far = None;
    b.frames(In::default(), FRAME, 200);
    assert_eq!(b.setting(), -1.0);
    assert!(close(b.zoom(), -1.0, 1e-6), "{}", b.zoom());
}
