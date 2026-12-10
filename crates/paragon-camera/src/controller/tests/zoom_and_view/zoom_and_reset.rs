use super::*;

/// The constructors (`CameraControllerBase` 0x007EE9B0, `CameraControllerExplore` 0x0076F890): no script zoom,
/// the rig's blocked flag clear, the key turn's rate and the eased height 0, the close pitch 85 degrees, no
/// pitch kept, not a level of rooms, no tactical block, both pan offsets zero with no drag, the pull's speed
/// and the party's height 0, no focus ease and no height ramp. With the flag clear a first frame of no zoom
/// input sends no tutorial event though the setting is at its most.
#[test]
fn camera_controller_explore_0x0076f890_starts_with_nothing_pending_kept_or_eased() {
    let mut c = CameraController::default();
    assert_eq!(c.script_zoom, None);
    assert!(!c.blocked);
    assert_eq!(c.key_turn, 0.0);
    assert_eq!(c.height, 0.0);
    assert_eq!(c.close_pitch_degrees, RESET_PITCH);
    assert_eq!(c.kept_pitch, None);
    assert!(!c.room_level && !c.tactical_blocked);
    assert_eq!((c.pan, c.drag, c.drag_anchor), (Vec3::ZERO, Vec3::ZERO, None));
    assert_eq!(c.pull_speed, 0.0);
    assert_eq!(c.party_height, 0.0);
    assert!(!c.focus_ease.active);
    assert!(!c.height_ramp.active);
    let stage = Stage::default();
    assert!(!c.apply_zoom_delta(&CameraRig::default(), &stage.frame(), 0.0));
    assert_eq!(c.setting, 1.0);
}

/// One case of the zoom's change: the controller before, whether the level meets every sphere, the option, the
/// change, and what is left: the setting, the tactical block, whether the tutorial's event is due and whether
/// the level was asked.
struct ZoomCase {
    name: &'static str,
    start: CameraController,
    level_blocked: bool,
    sensitivity: f32,
    change: f32,
    setting: f32,
    tactical_blocked: bool,
    event: bool,
    asked: bool,
}

/// `ApplyZoomDelta` (0x007EDBD0) with `CameraControllerExplore::OnZoomChanged` (0x0076FAA0) and the base's
/// (0x007EE680). The setting moves by the change times `MouseZoomSensitivity` x 0.05. In the tactical view a
/// change the rig's flag let through lifts the setting to 0.5 at least and marks the view blocked; with no flag
/// nothing is tested or lifted. In the close view a change out asks the level and stops at 0.5 where it is met,
/// a change in lifts the block without asking, and a zero change does neither. Every path then clamps the
/// setting to -1..1 and clears the flag, and the event is due when the setting is at its most or the change was
/// in.
#[test]
fn apply_zoom_delta_0x007edbd0_moves_the_setting_and_tells_on_zoom_changed() {
    let cases = [
        ZoomCase {
            name: "a flagged tactical view is lifted to the close view's edge and blocked",
            start: zoomed(-1.0, true, true, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 0.0,
            setting: CLOSE_VIEW_ZOOM,
            tactical_blocked: true,
            event: false,
            asked: false,
        },
        ZoomCase {
            name: "a flagged tactical view keeps a higher setting",
            start: zoomed(0.8, true, true, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 0.0,
            setting: 0.8,
            tactical_blocked: true,
            event: false,
            asked: false,
        },
        ZoomCase {
            name: "an unflagged tactical view's notch out only clamps",
            start: zoomed(-1.0, true, false, false),
            level_blocked: true,
            sensitivity: ZOOM_SENSITIVITY,
            change: -1.0,
            setting: -1.0,
            tactical_blocked: false,
            event: false,
            asked: false,
        },
        ZoomCase {
            name: "an unflagged tactical view's notch in does not lift the block",
            start: zoomed(-1.0, true, false, true),
            level_blocked: true,
            sensitivity: ZOOM_SENSITIVITY,
            change: 1.0,
            setting: -1.0 + notch(1.0, ZOOM_SENSITIVITY),
            tactical_blocked: true,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "a notch in from the close view lifts the block without the clearance test",
            start: zoomed(0.2, false, false, true),
            level_blocked: true,
            sensitivity: ZOOM_SENSITIVITY,
            change: 1.0,
            setting: 0.2 + notch(1.0, ZOOM_SENSITIVITY),
            tactical_blocked: false,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "a zero change in the close view neither tests nor lifts",
            start: zoomed(0.2, false, true, true),
            level_blocked: true,
            sensitivity: ZOOM_SENSITIVITY,
            change: 0.0,
            setting: 0.2,
            tactical_blocked: true,
            event: false,
            asked: false,
        },
        ZoomCase {
            name: "a flagged tactical view past the most is clamped",
            start: zoomed(0.95, true, true, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 1.0,
            setting: 1.0,
            tactical_blocked: true,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "the close view past the most is clamped",
            start: zoomed(0.95, false, true, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 1.0,
            setting: 1.0,
            tactical_blocked: false,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "the close view past the least is clamped",
            start: zoomed(-0.95, false, false, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: -1.0,
            setting: -1.0,
            tactical_blocked: false,
            event: false,
            asked: true,
        },
        ZoomCase {
            name: "a setting at the most is due the event on a zero change",
            start: zoomed(1.0, false, true, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 0.0,
            setting: 1.0,
            tactical_blocked: false,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "below the most a zero change is due no event",
            start: zoomed(0.2, false, true, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 0.0,
            setting: 0.2,
            tactical_blocked: false,
            event: false,
            asked: false,
        },
        ZoomCase {
            name: "below the most a change out is due no event",
            start: zoomed(0.2, false, false, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: -1.0,
            setting: 0.2 + notch(-1.0, ZOOM_SENSITIVITY),
            tactical_blocked: false,
            event: false,
            asked: true,
        },
        ZoomCase {
            name: "below the most a change in is due the event",
            start: zoomed(0.2, false, false, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 1.0,
            setting: 0.2 + notch(1.0, ZOOM_SENSITIVITY),
            tactical_blocked: false,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "a notch is the option times the step",
            start: zoomed(0.2, false, false, false),
            level_blocked: false,
            sensitivity: 3.0,
            change: 1.0,
            setting: 0.2 + 3.0 * ZOOM_STEP,
            tactical_blocked: false,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "two notches are twice the step",
            start: zoomed(0.2, false, false, false),
            level_blocked: false,
            sensitivity: ZOOM_SENSITIVITY,
            change: 2.0,
            setting: 0.2 + notch(2.0, ZOOM_SENSITIVITY),
            tactical_blocked: false,
            event: true,
            asked: false,
        },
        ZoomCase {
            name: "a notch scaled to nothing is a zero change",
            start: zoomed(0.2, false, false, true),
            level_blocked: true,
            sensitivity: 0.0,
            change: 1.0,
            setting: 0.2,
            tactical_blocked: true,
            event: false,
            asked: false,
        },
        ZoomCase {
            name: "a notch out asks the level and stops where it is met",
            start: zoomed(0.2, false, false, false),
            level_blocked: true,
            sensitivity: ZOOM_SENSITIVITY,
            change: -1.0,
            setting: CLOSE_VIEW_ZOOM,
            tactical_blocked: false,
            event: false,
            asked: true,
        },
    ];
    for case in cases {
        let name = case.name;
        let mut stage = level(case.level_blocked.then_some(EVERY_SPHERE), false);
        stage.options.zoom_sensitivity = case.sensitivity;
        let mut c = case.start;
        let event = c.apply_zoom_delta(&CameraRig::default(), &stage.frame(), case.change);
        assert_eq!(c.setting, case.setting, "{name}");
        assert_eq!(c.tactical_blocked, case.tactical_blocked, "{name}");
        assert!(!c.blocked, "{name}: the flag is cleared");
        assert_eq!(event, case.event, "{name}");
        assert_eq!(!stage.asked().is_empty(), case.asked, "{name}");
    }
}

/// A controller at `setting` with a script's zoom toward `target`, after one base update of `dt` seconds with
/// `wheel` notches: the setting and the target left.
fn script_zoomed(setting: f32, target: f32, dt: f32, wheel: i32) -> (f32, Option<f32>) {
    let mut c = CameraController {
        setting,
        script_zoom: Some(target),
        ..CameraController::default()
    };
    let mut stage = Stage::default();
    stage.input.wheel = wheel;
    c.base_update(&mut CameraRig::default(), &stage.frame(), dt);
    (c.setting, c.script_zoom)
}

/// `CameraControllerBase::Update` (0x007EEB70), a script's zoom (+0x50): the setting moves by the frame's
/// seconds toward the target's side, down when the target is the setting itself, the player's notches dropped
/// and the target kept; it ends only past an end of the range, where the setting is that end and the target is
/// gone; a target inside the range is swung about without end; the load-time step of 65505 s moves nothing.
#[test]
fn update_0x007eeb70_runs_a_scripts_zoom_by_dt_to_an_end_of_the_range() {
    let dt = 0.1;
    for (row, (setting, target, dt, wheel, want)) in [
        // A target below moves down.
        (0.2, 0.0, dt, 3, (0.2 - dt, Some(0.0))),
        // A target at the setting moves down.
        (0.2, 0.2, dt, 3, (0.2 - dt, Some(0.2))),
        // A target above moves up.
        (0.2, 0.9, dt, 3, (0.2 + dt, Some(0.9))),
        // Past the most it ends at 1.
        (0.95, 1.0, dt, 0, (1.0, None)),
        // Past the least it ends at -1.
        (-0.95, -1.0, dt, 0, (-1.0, None)),
        // Short of the least it stays pending.
        (-0.85, -1.0, dt, 0, (-0.85 - dt, Some(-1.0))),
        // The load-time step moves nothing.
        (0.2, -1.0, SETTLE_STEP, 0, (0.2, Some(-1.0))),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(script_zoomed(setting, target, dt, wheel), want, "row {row}");
    }
    // A target inside the range is never reached: the setting passes it, turns back the frame after (the side
    // is read anew each frame, 0x007EEBF4), and swings about it within a frame's step for as long as the game
    // runs.
    let mut c = CameraController {
        setting: 0.5,
        script_zoom: Some(0.0),
        ..CameraController::default()
    };
    let (mut rig, stage) = (CameraRig::default(), Stage::default());
    for _ in 0..100 {
        c.base_update(&mut rig, &stage.frame(), dt);
        assert_eq!(c.script_zoom, Some(0.0));
        assert!(c.setting.abs() <= 0.5 + 1e-3, "{}", c.setting);
    }
    assert!(c.setting.abs() < dt + 0.01, "{}", c.setting);
}

/// `CameraControllerBase::Update` (0x007EEB70): under the pitch lock (+0x5C) the pitch rate handed to the rig
/// is 0 while the yaw rate goes through, negated; without the lock the pitch rate goes through too. Read as the
/// orbit's lag speeds after one substep of the rig.
#[test]
fn update_0x007eeb70_drops_the_tilt_while_the_pitch_is_locked() {
    let speeds = |pitch_lock: bool| {
        let mut c = CameraController {
            pitch_lock,
            ..CameraController::default()
        };
        let mut rig = CameraRig::default();
        rig.start_orbit(NO_OBJECT, Vec3::ZERO, CLOSE_RADIUS, FAR_RADIUS, 1.0, Some(Vec3::ZERO));
        let mut stage = Stage::default();
        stage.input.look = true;
        stage.input.latched = true;
        stage.input.mouse = [10, 10];
        c.base_update(&mut rig, &stage.frame(), STEP);
        rig.update_blends(STEP);
        let orbit = rig.orbit().expect("the orbit started");
        (orbit.yaw_speed, orbit.pitch_speed)
    };
    let (yaw, pitch) = speeds(true);
    assert!(yaw < 0.0, "{yaw}");
    assert_eq!(pitch, 0.0);
    let (yaw, pitch) = speeds(false);
    assert!(yaw < 0.0 && pitch < 0.0, "{yaw} {pitch}");
}

/// `UpdateTargetHeight` (0x007EEA70): a gap under 1e-6 is put on the creature's height; else the height moves
/// toward it by gap / 0.15 x dt, the whole gap at most, up or down; a gap of 1e-6 itself is eased.
#[test]
fn update_target_height_0x007eea70_eases_by_the_gap_over_its_time() {
    /// Fixture: a creature's height, and a frame at 60 a second.
    const CREATURE: f32 = 1.75;
    const FRAME: f32 = 1.0 / 60.0;
    let after = |height: f32, tall: f32, dt: f32| {
        let mut c = CameraController {
            height,
            ..CameraController::default()
        };
        c.update_target_height(tall, dt);
        c.height
    };
    let step = CREATURE / TARGET_HEIGHT_EASE_SECONDS * FRAME;
    assert_eq!(TARGET_HEIGHT_EASE_SECONDS, 0.15);
    for (row, (height, tall, dt, want)) in [
        // A gap under the epsilon from below snaps.
        (CREATURE - TARGET_HEIGHT_SNAP / 2.0, CREATURE, 0.001, CREATURE),
        // A gap under the epsilon from above snaps.
        (CREATURE + TARGET_HEIGHT_SNAP / 2.0, CREATURE, 0.001, CREATURE),
        // It rises by the gap over the ease's seconds.
        (0.0, CREATURE, FRAME, step),
        // It falls by the same step.
        (2.0, 0.25, FRAME, 2.0 - step),
        // It rises the whole gap at most.
        (0.0, CREATURE, 1.0, CREATURE),
        // It falls the whole gap at most.
        (2.0, 0.25, 1.0, 0.25),
    ]
    .into_iter()
    .enumerate()
    {
        assert_ne!(height, tall, "row {row}: the fixture has a gap");
        assert_eq!(after(height, tall, dt), want, "row {row}");
    }
    let eased = after(0.0, TARGET_HEIGHT_SNAP, FRAME);
    assert!(eased > 0.0 && eased < TARGET_HEIGHT_SNAP, "{eased}");
}

/// `GetNormalizedZoom` (0x007EE7D0, over `NormalizeZoom` 0x007EE770 and `GetZoomRange` 0x007EE750): the setting
/// over the span of two from -1.
#[test]
fn get_zoom_range_0x007ee750_normalizes_the_setting_over_a_span_of_two() {
    for (setting, want) in [(-1.0, 0.0), (1.0, 1.0), (0.0, 0.5), (0.5, 0.75)] {
        assert_eq!(
            zoomed(setting, false, false, false).normalized_zoom(),
            want,
            "setting {setting}"
        );
    }
}

/// `SetPitchLockForView` (0x0076EA90) inside `UpdateViewSwitch` (0x0076FBF0): the lock is written from the view
/// flag each frame, whatever it was: free in the close view, locked in the tactical one, locked the frame the
/// rig's zoom is found under 0.5 and freed the frame it is found at 0.5 again.
#[test]
fn set_pitch_lock_for_view_0x0076ea90_locks_the_tactical_view_and_frees_the_close_one() {
    for (row, (z, setting, flag, was_locked, want)) in [
        // Held in the close view.
        (0.9, 0.9, false, true, (false, false)),
        // Held in the tactical view.
        (-1.0, -1.0, true, false, (true, true)),
        // Crossing under the line.
        (CLOSE_VIEW_ZOOM - 0.01, 0.8, false, false, (true, true)),
        // Back at the line.
        (CLOSE_VIEW_ZOOM, 0.8, true, true, (false, false)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut c = CameraController {
            pitch_lock: was_locked,
            ..zoomed(setting, flag, false, false)
        };
        c.update_view_switch(&mut rig_zoomed(z), STEP);
        assert_eq!((c.tactical, c.pitch_lock), want, "row {row}");
    }
}

/// `UpdateViewSwitch` (0x0076FBF0) sets the lock before `UpdatePitch` (0x0076F1B0): with a pitch kept and the
/// zoom off -1 `UpdatePitch` lets the lock go again; at -1 the kept pitch is cleared and the lock stays.
#[test]
fn set_pitch_lock_for_view_0x0076ea90_runs_before_update_pitch_clears_it() {
    /// Fixture: a pitch kept on the way out, degrees.
    const KEPT: f32 = 60.0;
    let mut c = CameraController {
        kept_pitch: Some(KEPT),
        ..zoomed(-0.5, true, false, false)
    };
    c.update_view_switch(&mut rig_zoomed(-0.5), STEP);
    assert!(c.tactical);
    assert!(!c.pitch_lock);
    c.setting = -1.0;
    c.update_view_switch(&mut rig_zoomed(-1.0), STEP);
    assert_eq!(c.kept_pitch, None);
    assert!(c.pitch_lock);
}

/// `UpdateFieldOfView` (0x0076F120) inside `UpdateViewSwitch` (0x0076FBF0): under 0.5 of the rig's zoom the
/// field of view is (1 - t) x 60 + t x 42.5 by the view's blend t, 51.25 degrees at -0.25; and it is set at
/// once (`SetFOV` with no seconds), a blend under way dropped.
#[test]
fn update_field_of_view_0x0076f120_blends_close_to_tactical_at_once() {
    let fov_at = |z: f32| {
        let mut rig = rig_zoomed(z);
        CameraController::default().update_view_switch(&mut rig, STEP);
        rig.fov
    };
    for z in [0.0, -0.5, 0.25, 0.49] {
        let t = get_view_blend(CameraController::default().zoom(&rig_zoomed(z)));
        assert_eq!(fov_at(z), (1.0 - t) * FOV_CLOSE + t * FOV_TACTICAL, "zoom {z}");
    }
    assert!(
        (fov_at(0.0) - (60.0 * 2.0 / 3.0 + 42.5 / 3.0)).abs() < 1e-4,
        "{}",
        fov_at(0.0)
    );
    assert!((fov_at(-0.25) - 51.25).abs() < 1e-4, "{}", fov_at(-0.25));
    // At once: a blend toward another field of view is dropped and the value is on the rig the same update.
    let mut rig = CameraRig::default();
    rig.set_fov(30.0, 1.0, 0);
    assert!(!rig.behaviours().is_empty());
    for (z, want) in [(-1.0, FOV_TACTICAL), (1.0, FOV_CLOSE), (-1.0, FOV_TACTICAL)] {
        rig.set_zoom((z + 1.0) / 2.0);
        CameraController::default().update_view_switch(&mut rig, STEP);
        assert_eq!(rig.fov, want, "zoom {z}");
        assert!(rig.behaviours().is_empty(), "zoom {z}");
    }
}

/// `SetPitchFromZoom` (0x0076F550) from `ResetBehind` (0x00770FF0): the rig's pitch is (1 - n) x 45 + n x the
/// close pitch in degrees (+0x94, as it stands) for the normalised setting n, whatever the rig's eased zoom.
#[test]
fn set_pitch_from_zoom_0x0076f550_weighs_the_close_pitch_by_the_setting() {
    let reset = |z: f32, setting: f32, close: f32| {
        let mut c = CameraController {
            close_pitch_degrees: close,
            ..zoomed(setting, false, false, false)
        };
        let mut rig = rig_zoomed(z);
        c.reset_behind(&mut rig, &Stage::default().frame());
        rig.measured_pitch()
    };
    for (row, (z, setting, close, want)) in [
        // The tactical setting under a close zoom.
        (1.0, -1.0, RESET_PITCH, TACTICAL_PITCH),
        // The tactical setting under a far zoom.
        (-1.0, -1.0, RESET_PITCH, TACTICAL_PITCH),
        // The close setting under a far zoom.
        (-1.0, 1.0, RESET_PITCH, RESET_PITCH),
        // The tactical setting, close pitch 30.
        (0.0, -1.0, 30.0, TACTICAL_PITCH),
        // The tactical setting, close pitch 120.
        (0.0, -1.0, 120.0, TACTICAL_PITCH),
        // The close setting, close pitch 30.
        (0.0, 1.0, 30.0, 30.0),
        // The close setting, close pitch 60.
        (0.0, 1.0, 60.0, 60.0),
        // The close setting, close pitch 120.
        (0.0, 1.0, 120.0, 120.0),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(reset(z, setting, close), degrees_to_radians(want), "row {row}");
    }
}

/// `SetPitchFromZoom` (0x0076F550) sets the pitch through `CameraRig::SetPitch` (0x006C2BC0): the orbit's live
/// pitch, the rig's measured pitch and the pitch kept for the far place, so `GetOrbitPlace` (0x006C3270) after
/// a reset is at the reset's pitch.
#[test]
fn set_pitch_from_zoom_0x0076f550_sets_both_the_pitch_and_the_far_pitch() {
    /// Fixture: a close pitch, degrees, and a setting whose normalised value is 0.75.
    const CLOSE: f32 = 70.0;
    const SETTING: f32 = 0.5;
    let mut c = CameraController {
        close_pitch_degrees: CLOSE,
        ..zoomed(SETTING, false, false, false)
    };
    let mut rig = CameraRig::default();
    rig.start_orbit(NO_OBJECT, Vec3::ZERO, CLOSE_RADIUS, FAR_RADIUS, 1.0, Some(Vec3::ZERO));
    let stage = Stage::default();
    c.reset_behind(&mut rig, &stage.frame());
    let want = degrees_to_radians(0.25 * TACTICAL_PITCH + 0.75 * CLOSE);
    assert_eq!(rig.measured_pitch(), want);
    assert_eq!(rig.orbit().expect("the orbit started").pitch, want);
    assert_eq!(
        rig.orbit_place(&stage.around()),
        from_spherical(FAR_RADIUS, rig.measured_yaw(), want)
    );
}

/// `ResetBehind` (0x00770FF0): the party's height is put on its goal at once only in the tactical view
/// (`EaseTacticalHeight` 0x00770030 with the step of 65505 s), and stays where no member is listed.
#[test]
fn reset_behind_0x00770ff0_snaps_the_party_height_in_the_tactical_view_alone() {
    /// Fixture: the party's height before the reset, and two members whose mean height, 7, is over the highest
    /// less the margin.
    const BEFORE: f32 = 3.0;
    const MEAN: f32 = 7.0;
    let members = vec![
        member_at(Vec3::new(0.0, 0.0, 10.0), true),
        member_at(Vec3::new(2.0, 0.0, 4.0), false),
    ];
    assert_eq!(party_height(&members), Some(MEAN));
    for (name, tactical, members, want) in [
        ("outside the tactical view it stays", false, members.clone(), BEFORE),
        ("in the tactical view it is on the goal", true, members, MEAN),
        ("with no member it stays", true, Vec::new(), BEFORE),
    ] {
        let mut c = CameraController {
            party_height: BEFORE,
            ..zoomed(1.0, tactical, false, false)
        };
        let mut stage = Stage::default();
        stage.party.members = members;
        c.reset_behind(&mut CameraRig::default(), &stage.frame());
        assert!((c.party_height - want).abs() < 1e-5, "{name}: {}", c.party_height);
    }
}

/// `ResetBehind` (0x00770FF0): both pan offsets are zeroed (`ClearPan` 0x0076EC00) and a drag's anchor stays; a
/// focus ease and a height ramp under way are left as they are.
#[test]
fn reset_behind_0x00770ff0_clears_the_pan_and_leaves_a_running_ease() {
    /// Fixture: a drag's anchor, pixels.
    const ANCHOR: [i32; 2] = [100, 50];
    let mut c = CameraController {
        pan: Vec3::new(3.0, -2.0, 1.5),
        drag: Vec3::new(1.0, 1.0, 0.0),
        drag_anchor: Some(ANCHOR),
        ..CameraController::default()
    };
    c.focus_ease
        .start(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 2.0, 3.0), 0.5);
    c.focus_ease.update(0.1);
    c.height_ramp.begin(1.8, 1.2, 0.5);
    c.height_ramp.advance(0.1);
    let (ease, ramp) = (c.focus_ease, c.height_ramp);
    c.reset_behind(&mut CameraRig::default(), &Stage::default().frame());
    assert_eq!((c.pan, c.drag, c.drag_anchor), (Vec3::ZERO, Vec3::ZERO, Some(ANCHOR)));
    assert!(ease.active && ramp.active);
    assert_eq!((c.focus_ease, c.height_ramp), (ease, ramp));
}

/// `CameraControllerExplore::Update` (0x007714B0) calls `UpdateRoofFade(false)` (0x0076F5A0) after
/// `ApplyOrbit`, and the rig's update comes after the controller's (`GameModeExplore::UpdateCamera`
/// 0x0070B6C0): the rise it tests (`IsCameraAboveRoofCutoff` 0x0076F6E0) is the final place the rig's last
/// update left over the focus this update set. A reset's test (`ResetBehind` 0x00770FF0,
/// `UpdateRoofFade(true)`) is made before the reset, over the focus as it stood.
#[test]
fn update_0x007714b0_tests_the_roof_with_the_place_before_the_rigs_update() {
    /// Fixture: the final place's height before the frame, and the focus's before the reset.
    const PLACE_Z: f32 = 9.0;
    const FOCUS_Z: f32 = -3.0;
    let stage = Stage::default();
    let mut c = CameraController {
        focus: Vec3::new(0.0, 0.0, FOCUS_Z),
        ..CameraController::default()
    };
    c.request_reset();
    let mut rig = CameraRig::default();
    rig.place = [0.0, 0.0, PLACE_Z, 0.0];
    let told = crate::update(&mut c, &mut rig, &stage.frame(), STEP);
    assert_eq!(told.reset, Some(PLACE_Z - FOCUS_Z));
    assert_eq!(told.rise, PLACE_Z - c.focus().z);
    assert_ne!(c.focus().z, FOCUS_Z, "the update set the focus");
    let before = rig.place[2];
    let told = crate::update(&mut c, &mut rig, &stage.frame(), STEP);
    assert_eq!(told.reset, None);
    assert_eq!(told.rise, before - c.focus().z);
}

/// `GameModeController::RequestCameraReset` (0x006949C0) sets a byte (+0x25): asked twice before an update it
/// is one reset, which the next base update runs and clears, in either view.
#[test]
fn request_camera_reset_0x006949c0_asked_twice_is_one_reset() {
    for tactical in [false, true] {
        let mut stage = Stage::default();
        stage.party.members = vec![member_at(Vec3::new(0.0, 0.0, 10.0), true)];
        let run = |asks: u32| {
            let mut c = CameraController {
                party_height: 3.0,
                ..zoomed(1.0, tactical, false, false)
            };
            let mut rig = CameraRig::default();
            rig.set_yaw(0.4);
            for _ in 0..asks {
                c.request_reset();
            }
            let first = c.base_update(&mut rig, &stage.frame(), STEP).reset;
            let second = c.base_update(&mut rig, &stage.frame(), STEP).reset;
            (c, rig, first, second)
        };
        let (once, twice) = (run(1), run(2));
        assert!(once.2.is_some() && once.3.is_none(), "tactical {tactical}");
        assert_eq!(once, twice, "tactical {tactical}");
    }
}

/// The load-time placing ([`crate::settle`]: `GameModeLoading::BeginFade` 0x006C60F0) runs both updates
/// with a step of 65505 s, which ends every ease at once: the pivot's height is the creature's.
#[test]
fn begin_fade_0x006c60f0_puts_the_pivot_height_on_the_creatures_at_once() {
    let (mut c, mut rig) = (CameraController::default(), CameraRig::default());
    let stage = Stage::default();
    crate::settle(&mut c, &mut rig, &stage.frame(), false);
    assert_eq!(c.height, TALL);
    assert_eq!(c.pivot_height(&rig), TALL);
}

/// The load-time placing ([`crate::settle`]: `GameModeLoading::BeginFade` 0x006C60F0): a focus ease and
/// its height ramp under way are ended by the step of 65505 s, the focus on the creature's place and the
/// pivot's height the creature's.
#[test]
fn begin_fade_0x006c60f0_ends_the_focus_ease_and_its_height_ramp() {
    /// Fixture: the creature's place.
    const LIVE: Vec3 = Vec3::new(10.0, 20.0, 1.0);
    let (mut c, mut rig) = (CameraController::default(), CameraRig::default());
    c.focus_ease.start(Vec3::new(4.0, 5.0, 0.0), LIVE, 0.5);
    c.focus_ease.update(0.1);
    c.height_ramp.begin(1.0, TALL, 0.5);
    c.height_ramp.advance(0.1);
    assert!(c.focus_ease.active && c.height_ramp.active);
    let stage = Stage {
        target: Some(target_at(LIVE)),
        ..Stage::default()
    };
    crate::settle(&mut c, &mut rig, &stage.frame(), false);
    assert!(!c.focus_ease.active && !c.height_ramp.active);
    assert_eq!(c.focus(), LIVE);
    assert_eq!(c.pivot_height(&rig), TALL);
}

/// `CameraControllerExplore::Update` (0x007714B0) switches the view before the base update reads the input: a
/// close view found under 0.5 goes to -1 first, and the frame's notch in is added to that.
#[test]
fn camera_controller_explore_update_0x007714b0_switches_the_view_before_the_input() {
    let mut c = zoomed(0.4, false, false, false);
    let mut stage = Stage::default();
    stage.input.wheel = 1;
    c.update(&mut rig_zoomed(0.4), &stage.frame(), STEP);
    assert!(c.tactical);
    assert_eq!(c.setting, -1.0 + notch(1.0, ZOOM_SENSITIVITY));
}

/// `CameraControllerExplore::Update` (0x007714B0) releases a block (`ReleaseBlockedTactical` 0x0076FBC0) after
/// the base update made it: a tactical view the rig flagged is blocked at 0.5 where the level is still met, and
/// over a clear level is blocked and released in the same update, ending at -1.
#[test]
fn camera_controller_explore_update_0x007714b0_releases_the_block_after_the_input() {
    for (name, met, want) in [
        ("the level still met", Some(EVERY_SPHERE), (CLOSE_VIEW_ZOOM, true)),
        ("the level clear", None, (-1.0, false)),
    ] {
        let mut c = zoomed(-1.0, true, false, false);
        c.flag_blocked();
        c.update(&mut rig_zoomed(-1.0), &level(met, false).frame(), STEP);
        assert_eq!((c.setting, c.tactical_blocked), want, "{name}");
    }
}

/// The load-time placing ([`crate::settle`]: `GameModeLoading::BeginFade` 0x006C60F0) comes after the arrival
/// hard-stopped the controlled creature (`PlaceParty` 0x006C74C9), whose `UpdateMovement` (0x006BB890) then cleared the
/// trail: the trail a click's walk to the way out left on is gone, and the view is behind the creature at its new place
/// (#475, #593: kept, the settle's step of 65505 s swung the view round to where the old camera stood).
#[test]
fn begin_fade_0x006c60f0_settles_behind_the_creature_with_no_trail() {
    let mut c = CameraController::default();
    let mut rig = CameraRig::default();
    let walking = |x: f32| Stage {
        target: Some(Target {
            forward: Vec3::new(1.0, 0.0, 0.0),
            ..target_at(Vec3::new(x, -20.0, 0.0))
        }),
        ..Stage::default()
    };
    crate::settle(&mut c, &mut rig, &walking(40.0).frame(), false);
    // A click's walk to the way out: the trail armed and on (`UpdateMovement` 0x006BB890, the orbit's countdown).
    rig.trail.arm();
    for step in 0..40 {
        crate::update(&mut c, &mut rig, &walking(40.0 + step as f32 * 0.2).frame(), 0.05);
    }
    assert!(rig.trail.following);
    let arrived = Stage {
        target: Some(Target {
            forward: Vec3::new(0.0, -1.0, 0.0),
            ..target_at(Vec3::new(-3.0, 12.0, 0.0))
        }),
        ..Stage::default()
    };
    crate::settle(&mut c, &mut rig, &arrived.frame(), false);
    assert_eq!(rig.trail, crate::camera_rig::Trail::default());
    let behind = crate::projection::turn_behind(Vec3::new(0.0, -1.0, 0.0));
    assert!((rig.yaw() - behind).abs() < 1e-4, "{} against {behind}", rig.yaw());
}

/// Loading a saved game mid-walk (`CCArea::ReadFromSave` 0x006882C0 -> `GameModeLoading::BeginFade` 0x006C60F0 ->
/// [`crate::settle`]) clears both an already-following trail and a still-armed countdown trail, settles behind the
/// loaded creature in both outdoor and room levels, and leaves no countdown to fire on subsequent explore frames.
#[test]
fn read_from_save_settle_clears_armed_or_following_trail_before_framing() {
    for (case, room_level, steps, expect_following) in [
        ("armed countdown into room level", true, 4, false),
        ("following trail into room level", true, 20, true),
        ("armed countdown into outdoor level", false, 4, false),
        ("following trail into outdoor level", false, 20, true),
    ] {
        let mut c = CameraController::default();
        let mut rig = CameraRig::default();
        let before = |x: f32| Stage {
            target: Some(Target {
                forward: Vec3::new(0.0, 1.0, 0.0),
                ..target_at(Vec3::new(x, 30.0, 2.0))
            }),
            ..Stage::default()
        };
        crate::settle(&mut c, &mut rig, &before(10.0).frame(), false);
        rig.trail.arm();
        for step in 0..steps {
            crate::update(&mut c, &mut rig, &before(10.0 + step as f32 * 0.25).frame(), 0.05);
        }
        assert_eq!(rig.trail.following, expect_following, "{case}");

        let loaded_forward = Vec3::new(-1.0, 0.0, 0.0);
        let loaded = Stage {
            target: Some(Target {
                forward: loaded_forward,
                ..target_at(Vec3::new(-45.0, -15.0, 1.0))
            }),
            ..Stage::default()
        };
        crate::settle(&mut c, &mut rig, &loaded.frame(), room_level);
        assert_eq!(rig.trail, crate::camera_rig::Trail::default(), "{case}");
        let behind = crate::projection::turn_behind(loaded_forward);
        assert!(
            (rig.yaw() - behind).abs() < 1e-4,
            "{case}: settled yaw {} against {behind}",
            rig.yaw()
        );

        // Subsequent explore frames stay behind the loaded creature with no leftover trail countdown expiring.
        for _ in 0..20 {
            crate::update(&mut c, &mut rig, &loaded.frame(), 0.05);
        }
        assert_eq!(rig.trail, crate::camera_rig::Trail::default(), "{case} after frames");
        assert!(
            (rig.yaw() - behind).abs() < 1e-4,
            "{case}: post-frame yaw {} against {behind}",
            rig.yaw()
        );
    }
}
