//! The game modes' requirements: the roofs' fade, the game mode controller's (`SetRoofFade` 0x00640250, the
//! controller's `Math::SineFade` at +0xB0, stepped by `GameModeController::Update` 0x00641F90 at 0x00641FFA). A test
//! gives the fade the frames the host gives it, one call a frame as the controller's update makes it (whether a
//! conversation or a cutscene stands, the explore camera's cutoff test, a view's reset, the frame's seconds), and reads
//! the value the cut-away meshes are given. The fade needs no world: a case is its frames.

use crate::game_modes::roof_fade::{ROOF_FADE, RoofFade};

/// Fixture: the tolerance of an eased value after a float clock's steps.
const EASE_TOLERANCE: f32 = 1e-6;

/// Where the explore camera stands against the level's roof cutoff (its test, `UpdateRoofFade` 0x0076F5A0).
#[derive(Clone, Copy, PartialEq)]
enum Camera {
    Above,
    Below,
}

/// One frame's call of the fade.
#[derive(Clone, Copy)]
struct Frame {
    scene: bool,
    camera: Camera,
    reset: bool,
    dt: f32,
}

/// A frame out of a scene, the explore camera's test followed.
fn follow(camera: Camera, dt: f32) -> Frame {
    Frame {
        scene: false,
        camera,
        reset: false,
        dt,
    }
}

/// A frame out of a scene whose view is reset behind the leader (`ResetBehind` 0x00770FF0), with no time passed.
fn reset_to(camera: Camera) -> Frame {
    Frame {
        scene: false,
        camera,
        reset: true,
        dt: 0.0,
    }
}

/// A frame of a conversation or a cutscene.
fn in_scene(camera: Camera, dt: f32) -> Frame {
    Frame {
        scene: true,
        camera,
        reset: false,
        dt,
    }
}

/// A frame of a conversation or a cutscene whose view's reset is asked (`GameModeCutscene::Leave` 0x00692450 asks it).
fn reset_in_scene(camera: Camera, dt: f32) -> Frame {
    Frame {
        scene: true,
        camera,
        reset: true,
        dt,
    }
}

/// The value given the cut-away meshes after a new game's fade is given `frames`: a scene's beginning and its end call
/// `ShowRoofsForScene` as the scene modes call it (`BeginConversation` 0x006913E0, `GameModeCutscene::Enter`
/// 0x00692980; the two leaves), and the explore camera's controller runs out of a scene alone.
fn after(frames: &[Frame]) -> f32 {
    let mut fade = RoofFade::default();
    let mut in_scene = false;
    for f in frames {
        if f.scene != in_scene {
            fade.show_roofs_for_scene(!f.scene);
            in_scene = f.scene;
        }
        let above = f.camera == Camera::Above;
        fade.update(!f.scene, Some(above), f.reset.then_some(above), f.dt);
    }
    fade.value
}

/// `SineEase` (0x005CBC90): from + (to - from)(sin(pi t - pi/2) + 1)/2 at `t` of the way.
fn eased(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * ((std::f32::consts::PI * t - std::f32::consts::FRAC_PI_2).sin() + 1.0) / 2.0
}

/// A fade case: the frames given and the value after them.
struct Fade {
    case: &'static str,
    frames: Vec<Frame>,
    value: f32,
}

/// Each case's value, within [`EASE_TOLERANCE`].
fn check(cases: Vec<Fade>) {
    for case in cases {
        let got = after(&case.frames);
        assert!(
            (got - case.value).abs() < EASE_TOLERANCE,
            "{}: {got}, not {}",
            case.case,
            case.value
        );
    }
}

/// Out of a scene, when the cutoff test's answer changes, the game mode controller shall fade the roofs from where they
/// stand toward 0 (above) or 1 (below) for 200 ms, eased by the sine. [UpdateRoofFade 0x0076F5A0:
/// 0x0076F5BD..0x0076F633, 0x00C0E040; SetRoofFade 0x00640250: 0x0064025C, 0x00640278; SineFade::Advance 0x005CC4D0;
/// SineEase 0x005CBC90]
#[test]
fn a_change_of_the_cutoff_answer_fades_the_roofs_over_200_ms() {
    use Camera::{Above, Below};
    let half = ROOF_FADE / 2.0;
    #[rustfmt::skip]
    let cases = vec![
        Fade { case: "rising: 1 at the change", frames: vec![follow(Above, 0.0)], value: 1.0 },
        Fade { case: "rising: a quarter of the way", frames: vec![follow(Above, ROOF_FADE / 4.0)], value: eased(1.0, 0.0, 0.25) },
        Fade { case: "rising: halfway", frames: vec![follow(Above, 0.0), follow(Above, half)], value: eased(1.0, 0.0, 0.5) },
        Fade { case: "rising: the steps add up", frames: vec![follow(Above, half / 2.0), follow(Above, half / 2.0)], value: eased(1.0, 0.0, 0.5) },
        Fade { case: "rising: short of the end at 180 ms", frames: vec![follow(Above, 0.0), follow(Above, ROOF_FADE * 0.9)], value: eased(1.0, 0.0, 0.9) },
        Fade { case: "rising: on 0 at 200 ms", frames: vec![follow(Above, 0.0), follow(Above, ROOF_FADE)], value: 0.0 },
        Fade { case: "dropping: halfway", frames: vec![reset_to(Above), follow(Below, half)], value: eased(0.0, 1.0, 0.5) },
        Fade { case: "dropping: on 1 at 200 ms", frames: vec![reset_to(Above), follow(Below, 0.0), follow(Below, ROOF_FADE)], value: 1.0 },
        Fade { case: "turned round midway: from where it stood", frames: vec![follow(Above, half), follow(Below, half)], value: eased(0.5, 1.0, 0.5) },
        Fade { case: "started again after its end: the whole length", frames: vec![follow(Above, ROOF_FADE), follow(Below, half)], value: 0.5 },
    ];
    check(cases);
}

/// Out of a scene, when the view is reset, the game mode controller shall immediately set the roofs to 0 with the
/// camera above the cutoff or 1 below, a fade under way dropped. [ResetBehind 0x00770FF0 at 0x00771015; UpdateRoofFade
/// 0x0076F5A0: 0x0076F5B5..0x0076F5C6, 0x0076F606..0x0076F633; SetRoofFade 0x00640250: 0x006402CB..0x006402D1]
#[test]
fn a_reset_view_sets_the_roofs_at_once() {
    use Camera::{Above, Below};
    let little = ROOF_FADE / 4.0;
    #[rustfmt::skip]
    let cases = vec![
        Fade { case: "above", frames: vec![reset_to(Above)], value: 0.0 },
        Fade { case: "above, already above", frames: vec![reset_to(Above), reset_to(Above)], value: 0.0 },
        Fade { case: "above, a fade toward 0 under way", frames: vec![follow(Above, little), reset_to(Above)], value: 0.0 },
        Fade { case: "below", frames: vec![reset_to(Below)], value: 1.0 },
        Fade { case: "below after above", frames: vec![reset_to(Above), reset_to(Below)], value: 1.0 },
        Fade { case: "below, a fade toward 1 under way", frames: vec![reset_to(Above), follow(Below, little), reset_to(Below)], value: 1.0 },
    ];
    check(cases);
}

/// Out of a scene, whenever the cutoff test's answer is the one last followed, the game mode controller shall start no
/// fade: one under way runs on and lands on time, a landed one stays. [UpdateRoofFade 0x0076F5A0: 0x0076F5C8,
/// 0x0076F608, 0x0076F615; SineFade::Advance 0x005CC4D0: 0x005CC4EE..0x005CC533]
#[test]
fn an_unchanged_cutoff_answer_starts_no_fade() {
    use Camera::{Above, Below};
    let half = ROOF_FADE / 2.0;
    #[rustfmt::skip]
    let cases = vec![
        Fade { case: "under way, no time passed", frames: vec![follow(Above, half), follow(Above, 0.0)], value: eased(1.0, 0.0, 0.5) },
        Fade { case: "under way, it lands on time", frames: vec![follow(Above, half), follow(Above, 0.0), follow(Above, half)], value: 0.0 },
        Fade { case: "landed, it stays", frames: vec![follow(Above, ROOF_FADE), follow(Above, 0.5)], value: 0.0 },
        Fade { case: "below from the start", frames: vec![follow(Below, half)], value: 1.0 },
    ];
    check(cases);
}

/// When a conversation or a cutscene begins, the game mode controller shall immediately show the roofs (1), a fade
/// under way dropped. [ShowRoofsForScene 0x006403F0: 0x00640415..0x0064044A; GameModeCutscene::Enter 0x00692980 at
/// 0x006929F4; BeginConversation 0x006913E0]
#[test]
fn a_scenes_beginning_shows_the_roofs_at_once() {
    use Camera::Above;
    let half = ROOF_FADE / 2.0;
    #[rustfmt::skip]
    let cases = vec![
        Fade { case: "the roofs cut away", frames: vec![reset_to(Above), in_scene(Above, 0.0)], value: 1.0 },
        Fade { case: "halfway down", frames: vec![follow(Above, half), in_scene(Above, 0.0)], value: 1.0 },
        Fade { case: "halfway down, a frame on", frames: vec![follow(Above, half), in_scene(Above, 0.0), in_scene(Above, half)], value: 1.0 },
    ];
    check(cases);
}

/// When a conversation or a cutscene ends, the game mode controller shall immediately give the roofs back the value
/// kept as it began, the cutoff test's answer kept through it. [ShowRoofsForScene 0x006403F0: 0x006403F9..0x0064040F;
/// GameModeDialog::Leave 0x006910D0; GameModeCutscene::Leave 0x00692450; UpdateCamera 0x006942C0]
#[test]
fn a_scenes_end_gives_back_the_roofs_value_it_kept() {
    use Camera::{Above, Below};
    let half = ROOF_FADE / 2.0;
    #[rustfmt::skip]
    let cases = vec![
        Fade { case: "cut away before", frames: vec![reset_to(Above), in_scene(Above, half), follow(Above, 0.0)], value: 0.0 },
        Fade { case: "halfway down before: it stays there", frames: vec![follow(Above, half), in_scene(Above, 0.0), follow(Above, 0.0), follow(Above, 10.0)], value: 0.5 },
        Fade { case: "the camera dropped in the scene: kept, then fading", frames: vec![reset_to(Above), in_scene(Above, 0.0), in_scene(Below, half), follow(Below, 0.0)], value: 0.0 },
        Fade { case: "the camera dropped in the scene: a frame on", frames: vec![reset_to(Above), in_scene(Below, half), follow(Below, half)], value: 0.5 },
        Fade { case: "the answer kept: still above, no fade", frames: vec![reset_to(Above), in_scene(Above, 0.0), follow(Above, half)], value: 0.0 },
    ];
    check(cases);
}

/// When the view is reset, the game mode controller shall set the roofs at once by the camera as it stood before the
/// reset, then fade them for 200 ms toward the frame's own answer where that differs. [ResetBehind 0x00770FF0:
/// UpdateRoofFade(true) before the focus is set; CameraControllerExplore::Update 0x007714B0: UpdateRoofFade(false)
/// after ApplyOrbit; IsCameraAboveRoofCutoff 0x0076F6E0]
#[test]
fn a_reset_sets_the_roofs_by_the_camera_before_it_then_fades_to_the_frames_answer() {
    let near = |got: f32, want: f32| (got - want).abs() < EASE_TOLERANCE;
    let mut fade = RoofFade::default();
    fade.update(true, Some(true), Some(false), 0.0);
    assert!(near(fade.value, 1.0), "{}", fade.value);
    fade.update(true, Some(true), None, ROOF_FADE / 2.0);
    assert!(near(fade.value, eased(1.0, 0.0, 0.5)), "{}", fade.value);
    let mut fade = RoofFade::default();
    fade.update(true, Some(false), Some(true), 0.0);
    assert!(
        near(fade.value, 0.0),
        "set at once to the reset's answer: {}",
        fade.value
    );
    fade.update(true, Some(false), None, ROOF_FADE);
    assert!(near(fade.value, 1.0), "{}", fade.value);
}

/// When a view's reset is asked in a conversation or a cutscene, the game mode controller shall apply it at the first
/// update after the scene ends, not before. [GameModeCutscene::Leave 0x00692450, the reset asked before its
/// ShowRoofsForScene(true); UpdateRoofFade 0x0076F5A0; CameraControllerExplore::Update 0x007714B0]
#[test]
fn a_reset_asked_in_a_scene_is_applied_as_it_ends() {
    use Camera::Above;
    let half = ROOF_FADE / 2.0;
    #[rustfmt::skip]
    let cases = vec![
        Fade { case: "waiting while the scene lasts", frames: vec![in_scene(Above, 0.0), reset_in_scene(Above, half)], value: 1.0 },
        Fade { case: "applied as it ends", frames: vec![in_scene(Above, 0.0), reset_in_scene(Above, half), follow(Above, 0.0)], value: 0.0 },
    ];
    check(cases);
}
