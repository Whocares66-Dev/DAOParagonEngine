use super::*;

// `SnapToTarget` (0x0076FCE0).

/// `SnapToTarget` (0x0076FCE0) writes the focus and the offsets only: the creature's last place (+0x80), which
/// `KeepInView` reads next frame, is left.
#[test]
fn snap_to_target_0x0076fce0_keeps_the_last_targets_place() {
    let was = Vec3::new(1.0, 2.0, 0.0);
    let mut c = CameraController {
        target_was: was,
        ..CameraController::default()
    };
    c.snap_to_target(Vec3::new(30.0, 40.0, 0.0));
    assert_eq!(c.target_was, was);
}

/// `SnapToTarget` (0x0076FCE0) through `ClearPan` (0x0076EC00): both offsets (+0x100, +0xF0) are zeroed, the
/// kept one's height with it, and the drag's anchor is left, so `IsPanDragging` (0x0076EF60) still answers
/// true.
#[test]
fn snap_to_target_0x0076fce0_clears_the_pan_and_the_grabs_drag() {
    let mut c = CameraController {
        pan: Vec3::new(3.0, -4.0, 0.5),
        drag: Vec3::new(1.0, 2.0, 0.0),
        drag_anchor: Some(ANCHOR),
        ..CameraController::default()
    };
    c.snap_to_target(Vec3::ZERO);
    assert_eq!((c.pan, c.drag), (Vec3::ZERO, Vec3::ZERO));
    assert_eq!(c.drag_anchor, Some(ANCHOR));
    assert!(c.is_pan_dragging());
}

/// `SnapToTarget` (0x0076FCE0) stops neither the focus ease nor the height ramp, and the next `UpdateFocus`
/// (0x00771250) takes the ease's value again, not the snapped creature's place.
#[test]
fn snap_to_target_0x0076fce0_a_running_ease_goes_on_and_takes_the_focus_back() {
    let mut c = easing_at(Vec3::new(1.0, 1.0, 1.0));
    let (ease, ramp) = (c.focus_ease, c.height_ramp);
    let at = Vec3::new(20.0, 0.0, 0.0);
    c.snap_to_target(at);
    assert_eq!(c.focus, at);
    assert_eq!((c.focus_ease, c.height_ramp), (ease, ramp));
    let stage = Stage {
        target: Some(target_at(at)),
        ..Stage::default()
    };
    c.update_focus(&mut rig_zoomed(1.0), &stage.frame(), 0.01);
    assert_ne!(c.focus, at, "the ease's place, not the snapped creature's");
    assert_eq!(c.focus, c.focus_ease.current);
}

// `BeginFocusEase` (0x007707D0).

/// `BeginFocusEase` (0x007707D0): with no ease running the ease begins at the old creature's place, nothing
/// elapsed, its value the start.
#[test]
fn begin_focus_ease_0x007707d0_near_begins_at_the_old_creature() {
    let from = Vec3::new(1.0, 2.0, 0.0);
    let mut c = CameraController::default();
    c.begin_focus_ease(&target_at(Vec3::new(4.0, 6.0, 0.0)), from);
    assert!(c.focus_ease.active);
    assert_eq!((c.focus_ease.from, c.focus_ease.elapsed), (from, 0.0));
    assert_eq!(c.focus_ease.current, from);
}

/// `BeginFocusEase` (0x007707D0): the length is max(0.3, 0.6 x (1 - d / 15)) for the distance d, and the
/// threshold is d <= 15: exactly 15 m still eases, over the floor, and ramps.
#[test]
fn begin_focus_ease_0x007707d0_length_falls_with_distance_to_a_floor() {
    let begun = |d: f32| {
        let mut c = CameraController::default();
        c.begin_focus_ease(&target_at(Vec3::new(d, 0.0, 0.0)), Vec3::ZERO);
        c
    };
    assert_eq!(begun(0.0).focus_ease.seconds, FOCUS_EASE_SECONDS);
    let third = begun(5.0).focus_ease.seconds;
    assert!(close(third, 0.4, 1e-6), "{third}");
    for (name, d) in [
        ("half the distance", 7.5),
        ("two thirds", 10.0),
        ("exactly the distance", FOCUS_EASE_MAX_DISTANCE),
    ] {
        let c = begun(d);
        assert!(c.focus_ease.active && c.height_ramp.active, "{name}");
        assert_eq!(c.focus_ease.seconds, FOCUS_EASE_MIN_SECONDS, "{name}");
    }
}

/// `BeginFocusEase` (0x007707D0): with no ease running the height ramp begins at the controller's eased height
/// (+0x2C), not at a value an old ramp left, toward the new creature's height over the ease's length.
#[test]
fn begin_focus_ease_0x007707d0_ramp_begins_at_the_cameras_height() {
    let mut c = CameraController {
        height: 1.7,
        height_ramp: HeightRamp {
            current: 0.9,
            ..HeightRamp::default()
        },
        ..CameraController::default()
    };
    let new = Target {
        height: 1.2,
        ..target_at(Vec3::new(3.0, 4.0, 0.0))
    };
    c.begin_focus_ease(&new, Vec3::ZERO);
    assert_eq!(
        c.height_ramp,
        HeightRamp {
            from: 1.7,
            to: 1.2,
            seconds: c.focus_ease.seconds,
            elapsed: 0.0,
            current: 1.7,
            active: true,
        }
    );
}

/// `BeginFocusEase` (0x007707D0): with an ease running the new one starts from the ease's present value, not
/// the old creature's place, its length by that distance, and the ramp from the ramp's present value.
#[test]
fn begin_focus_ease_0x007707d0_running_starts_from_the_eased_place() {
    let mut c = easing_at(Vec3::ZERO);
    c.begin_focus_ease(&target_at(Vec3::new(3.0, 4.0, 0.0)), Vec3::new(100.0, 0.0, 0.0));
    assert_eq!((c.focus_ease.from, c.focus_ease.elapsed), (Vec3::ZERO, 0.0));
    assert!(close(c.focus_ease.seconds, 0.4, 1e-6), "{}", c.focus_ease.seconds);
    assert_eq!(
        c.height_ramp,
        HeightRamp {
            from: 0.9,
            to: TALL,
            seconds: c.focus_ease.seconds,
            elapsed: 0.0,
            current: 0.9,
            active: true,
        }
    );
}

/// `BeginFocusEase` (0x007707D0): running and beyond 15 m, the ease and the ramp are both stopped, their
/// values left.
#[test]
fn begin_focus_ease_0x007707d0_running_and_far_stops_the_ease() {
    let mut c = easing_at(Vec3::ZERO);
    c.begin_focus_ease(&target_at(Vec3::new(20.0, 0.0, 0.0)), Vec3::new(19.0, 0.0, 0.0));
    assert!(!c.focus_ease.active && !c.height_ramp.active);
    assert_eq!((c.focus_ease.current, c.height_ramp.current), (Vec3::ZERO, 0.9));
}

/// `BeginFocusEase` (0x007707D0): idle and beyond 15 m nothing is written (the exit at 0x007709A1), and a ramp
/// still running with no ease is not stopped.
#[test]
fn begin_focus_ease_0x007707d0_idle_and_far_changes_nothing() {
    let far = target_at(Vec3::new(16.0, 0.0, 0.0));
    let idle = CameraController {
        height: 1.7,
        ..CameraController::default()
    };
    let mut c = idle.clone();
    c.begin_focus_ease(&far, Vec3::ZERO);
    assert_eq!(c, idle);
    let mut ramping = easing_at(Vec3::new(1.0, 1.0, 1.0));
    ramping.focus_ease.active = false;
    let mut c = ramping.clone();
    c.begin_focus_ease(&far, Vec3::ZERO);
    assert_eq!(c, ramping);
    assert!(c.height_ramp.active);
}

/// `BeginFocusEase` (0x007707D0): the distance is in three dimensions, from the ease's value when one runs:
/// 5 m of height shortens the ease, 12 m across and 12 m up cuts.
#[test]
fn begin_focus_ease_0x007707d0_distance_counts_height() {
    let mut c = CameraController::default();
    c.begin_focus_ease(&target_at(Vec3::new(0.0, 0.0, 5.0)), Vec3::ZERO);
    assert!(close(c.focus_ease.seconds, 0.4, 1e-6), "{}", c.focus_ease.seconds);
    let mut c = CameraController::default();
    c.begin_focus_ease(&target_at(Vec3::new(12.0, 0.0, 12.0)), Vec3::ZERO);
    assert!(!c.focus_ease.active && !c.height_ramp.active);
    let mut c = easing_at(Vec3::new(0.0, 0.0, -12.0));
    c.begin_focus_ease(&target_at(Vec3::new(12.0, 0.0, 0.0)), Vec3::ZERO);
    assert!(!c.focus_ease.active && !c.height_ramp.active);
}

/// `BeginFocusEase` (0x007707D0) over `VectorEase::Start` (0x0076EE00), which puts the ease's value on its
/// start: a second switch before any step starts where the first did.
#[test]
fn begin_focus_ease_0x007707d0_a_second_switch_before_a_step_starts_where_the_first_did() {
    let mut c = CameraController::default();
    c.begin_focus_ease(&target_at(Vec3::new(3.0, 0.0, 0.0)), Vec3::ZERO);
    c.begin_focus_ease(&target_at(Vec3::new(3.0, 4.0, 0.0)), Vec3::new(3.0, 0.0, 0.0));
    assert_eq!(c.focus_ease.from, Vec3::ZERO);
    assert!(close(c.focus_ease.seconds, 0.4, 1e-6), "{}", c.focus_ease.seconds);
}

// `OnTargetChanged` (0x007709B0).

/// The tactical view with a focus and a kept offset.
fn tactical_focused() -> CameraController {
    CameraController {
        tactical: true,
        focus: Vec3::new(10.0, 10.0, 3.0),
        pan: Vec3::new(1.0, 2.0, 0.5),
        ..CameraController::default()
    }
}

/// `OnTargetChanged` (0x007709B0), tactical: the kept offset becomes the focus less the new creature's place,
/// x and y exactly, and its height is written 0, whatever the focus's and the creature's heights and the height
/// it had.
#[test]
fn on_target_changed_0x007709b0_tactical_pan_is_focus_less_creature_at_height_0() {
    let mut c = tactical_focused();
    c.target_changed(&target_at(Vec3::new(4.0, 6.0, 1.0)), Some(Vec3::ZERO));
    assert_eq!(c.pan, Vec3::new(6.0, 4.0, 0.0));
}

/// `OnTargetChanged` (0x007709B0), tactical: only the kept offset (+0x100) is written; a drag under way
/// (+0xF0) and its anchor are left.
#[test]
fn on_target_changed_0x007709b0_tactical_keeps_a_grabs_drag() {
    let drag = Vec3::new(0.5, -1.0, 0.0);
    let mut c = CameraController {
        drag,
        drag_anchor: Some(ANCHOR),
        ..tactical_focused()
    };
    c.target_changed(&target_at(Vec3::new(4.0, 6.0, 1.0)), Some(Vec3::ZERO));
    assert_eq!((c.drag, c.drag_anchor), (drag, Some(ANCHOR)));
    assert_eq!(c.pan, Vec3::new(6.0, 4.0, 0.0));
}

/// `OnTargetChanged` (0x007709B0), close view: the ease begins from the old creature and the offsets are left.
#[test]
fn on_target_changed_0x007709b0_close_view_eases_and_leaves_the_pan() {
    let mut c = CameraController {
        tactical: false,
        ..tactical_focused()
    };
    c.target_changed(&target_at(Vec3::new(3.0, 4.0, 0.0)), Some(Vec3::ZERO));
    assert_eq!(c.pan, Vec3::new(1.0, 2.0, 0.5));
    assert!(c.focus_ease.active);
    assert_eq!((c.focus_ease.from, c.focus_ease.elapsed), (Vec3::ZERO, 0.0));
}

/// `OnTargetChanged` (0x007709B0), either view: the new creature's place is stored as its last (+0x80), so the
/// next `KeepInView` sees no move.
#[test]
fn on_target_changed_0x007709b0_stores_the_new_creatures_place() {
    let live = Vec3::new(40.0, -3.0, 1.0);
    for tactical in [false, true] {
        let mut c = CameraController {
            tactical,
            ..tactical_focused()
        };
        c.target_changed(&target_at(live), Some(Vec3::ZERO));
        assert_eq!(c.target_was, live, "tactical {tactical}");
    }
}

/// `OnTargetChanged` (0x007709B0), tactical: no ease begins, and one running, with its ramp, is left running
/// even past 15 m.
#[test]
fn on_target_changed_0x007709b0_tactical_begins_no_ease() {
    let mut c = tactical_focused();
    c.target_changed(&target_at(Vec3::new(3.0, 4.0, 0.0)), Some(Vec3::ZERO));
    assert!(!c.focus_ease.active && !c.height_ramp.active);
    let mut c = CameraController {
        tactical: true,
        ..easing_at(Vec3::new(1.0, 1.0, 1.0))
    };
    let (ease, ramp) = (c.focus_ease, c.height_ramp);
    c.target_changed(&target_at(Vec3::new(30.0, 0.0, 0.0)), Some(Vec3::ZERO));
    assert_eq!((c.focus_ease, c.height_ramp), (ease, ramp));
}

/// `OnTargetChanged` (0x007709B0): the branch is chosen by the view flag (+0x90) alone, not by the setting.
#[test]
fn on_target_changed_0x007709b0_the_view_flag_chooses_the_branch() {
    for setting in [-1.0, 1.0] {
        for tactical in [true, false] {
            let mut c = CameraController {
                tactical,
                setting,
                ..tactical_focused()
            };
            c.target_changed(&target_at(Vec3::new(4.0, 6.0, 1.0)), Some(Vec3::ZERO));
            let wrote_pan = c.pan == Vec3::new(6.0, 4.0, 0.0);
            let kept_pan = c.pan == Vec3::new(1.0, 2.0, 0.5);
            assert_eq!(
                (wrote_pan, kept_pan, c.focus_ease.active),
                (tactical, !tactical, !tactical),
                "tactical {tactical}, setting {setting}"
            );
        }
    }
}

// `UpdateViewSwitch` (0x0076FBF0).

/// `UpdateViewSwitch` (0x0076FBF0), by the rig's zoom z on the setting's scale, the setting and the view flag:
/// z and the setting both under 0.5 with the view close snaps the setting to -1 and keeps a pitch; z under 0.5
/// in the tactical view lifts a setting off -1 to 0.5 at least; else the setting is left. The flag after is
/// z < 0.5, the line itself being the close view.
#[test]
fn update_view_switch_0x0076fbf0_the_setting_and_the_flag_by_case() {
    for (row, (z, setting, tactical, want)) in [
        // Zooming out, the zoom not yet under the line.
        (0.9, 0.4, false, (0.4, false, false)),
        // Close and at rest on the line's setting.
        (0.6, 0.5, false, (0.5, false, false)),
        // Going out, the zoom just under the line.
        (0.49, 0.4, false, (-1.0, true, true)),
        // Going out, a setting just under the line.
        (0.3, 0.49, false, (-1.0, true, true)),
        // Going out, a setting at the middle.
        (0.3, 0.0, false, (-1.0, true, true)),
        // Going out, a setting near the end.
        (0.3, -0.9, false, (-1.0, true, true)),
        // Tactical, the setting at the end.
        (0.4, -1.0, true, (-1.0, true, false)),
        // Tactical in the band, the setting at the end.
        (0.0, -1.0, true, (-1.0, true, false)),
        // Coming in from the end of the zoom.
        (-1.0, -0.9, true, (0.5, true, false)),
        // Coming in, a setting under the line.
        (-0.5, 0.4, true, (0.5, true, false)),
        // Coming in, a setting under the middle.
        (0.0, -0.5, true, (0.5, true, false)),
        // Coming in, a setting above the line is left.
        (0.2, 0.8, true, (0.8, true, false)),
        // Coming in, a setting near the close end is left.
        (0.0, 0.9, true, (0.9, true, false)),
        // Close flag, the setting on the line.
        (0.0, CLOSE_VIEW_ZOOM, false, (CLOSE_VIEW_ZOOM, true, false)),
        // Close flag, the setting above the line.
        (0.49, 0.8, false, (0.8, true, false)),
        // The zoom on the line clears the flag.
        (0.5, 0.8, true, (0.8, false, false)),
        // On the line, a tactical setting is left.
        (CLOSE_VIEW_ZOOM, -1.0, true, (-1.0, false, false)),
        // Over the line, a low setting is left.
        (0.7, 0.2, false, (0.2, false, false)),
        // At the close end, a low setting is left.
        (1.0, -0.5, true, (-0.5, false, false)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut c = CameraController {
            setting,
            tactical,
            ..CameraController::default()
        };
        c.update_view_switch(&mut rig_zoomed(z), 0.0);
        assert_eq!((c.setting, c.tactical, c.kept_pitch.is_some()), want, "row {row}");
    }
}

/// `UpdateViewSwitch` (0x0076FBF0): the pitch kept on zooming out is the rig's measured pitch in degrees, and a
/// pitch already kept is not overwritten.
#[test]
fn update_view_switch_keeps_the_pitch_in_degrees_only_once() {
    for (name, kept, want) in [
        ("none kept", None, 1.0 * DEGREES_PER_RADIAN as f32),
        ("one kept", Some(30.0), 30.0),
    ] {
        let mut c = CameraController {
            setting: 0.3,
            tactical: false,
            kept_pitch: kept,
            ..CameraController::default()
        };
        let mut rig = rig_zoomed(0.4);
        rig.set_pitch(1.0);
        c.update_view_switch(&mut rig, 0.0);
        assert_eq!(c.setting, -1.0, "{name}");
        assert_eq!(c.kept_pitch, Some(want), "{name}");
    }
}

/// `SetPitchLockForView` (0x0076EA90) under `UpdateViewSwitch` (0x0076FBF0): the pitch lock is the new view
/// flag, cleared in the close view and set in the tactical one.
#[test]
fn update_view_switch_locks_the_pitch_by_the_flag() {
    let mut c = CameraController {
        setting: 0.9,
        tactical: true,
        pitch_lock: true,
        ..CameraController::default()
    };
    c.update_view_switch(&mut rig_zoomed(0.9), 0.0);
    assert_eq!((c.tactical, c.pitch_lock), (false, false));
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        pitch_lock: false,
        ..CameraController::default()
    };
    c.update_view_switch(&mut rig_zoomed(-1.0), 0.0);
    assert_eq!((c.tactical, c.pitch_lock), (true, true));
}

// `CameraControllerExplore::Update` (0x007714B0), its order.

/// `CameraControllerExplore::Update` (0x007714B0): the view switch steps the close pitch before the base
/// update's `OnZoomChanged` (0x0076FAA0) blocks the view, so the frame that blocks it still eases the close
/// pitch toward 85 degrees and only the next eases it toward 45.
#[test]
fn update_view_switch_steps_the_pitch_before_the_input_blocks_the_view() {
    let mut c = CameraController {
        setting: -1.0,
        tactical: true,
        close_pitch_degrees: 60.0,
        blocked: true,
        ..CameraController::default()
    };
    let mut rig = rig_zoomed(-1.0);
    c.apply_orbit(&mut rig);
    let stage = Stage {
        scene: Some(Scene {
            sphere_blocked_from: Some(0.0),
            ..Scene::default()
        }),
        ..Stage::default()
    };
    c.update(&mut rig, &stage.frame(), FRAME);
    assert!(c.tactical_blocked);
    let first = c.close_pitch_degrees;
    assert!(first > 60.0 && first < RESET_PITCH, "{first}");
    c.update(&mut rig, &stage.frame(), FRAME);
    assert!(c.close_pitch_degrees < first, "{}", c.close_pitch_degrees);
}

/// `CameraControllerExplore::Update` (0x007714B0) over `CameraRig::SetZoom` (0x006C2BF0): the base update
/// hands the setting to the rig before `ApplyOrbit` (0x0076EFA0) starts the orbit anew, so a notch in the
/// first update after a switch of mode is on the rig's zoom at once, and the orbit starts at rest on it.
#[test]
fn set_zoom_0x006c2bf0_a_notch_in_the_first_update_after_a_switch_is_not_eased() {
    let mut c = CameraController {
        setting: 0.9,
        ..CameraController::default()
    };
    let mut rig = rig_zoomed(0.9);
    let stage = Stage {
        input: Input {
            wheel: -1,
            ..Input::default()
        },
        ..Stage::default()
    };
    c.update(&mut rig, &stage.frame(), FRAME);
    assert!(c.setting < 0.9);
    assert!(
        close(c.zoom(&rig), c.setting, 1e-6),
        "{} against {}",
        c.zoom(&rig),
        c.setting
    );
    let orbit = rig.orbit().expect("the update starts the orbit");
    assert_eq!((orbit.zoom_target, orbit.zoom_speed), (rig.zoom(), 0.0));
}

// `UpdatePitch` (0x0076F1B0).

/// A pitch kept, a close pitch off its goals and the lock on; and a rig with no orbit whose pitch is 1 radian.
fn pitched() -> CameraController {
    CameraController {
        kept_pitch: Some(60.0),
        close_pitch_degrees: 50.0,
        pitch_lock: true,
        ..CameraController::default()
    }
}

fn rig_pitched() -> CameraRig {
    let mut rig = CameraRig::default();
    rig.set_pitch(1.0);
    rig
}

/// The cosine of the pitch the rig keeps for its far place (+0x50): the height of `GetOrbitPlace`
/// (0x006C3270) for a rig with no orbit, whose far radius is 1.
fn far_pitch_cosine(rig: &CameraRig) -> f32 {
    rig.orbit_place(&Around::nothing()).z
}

/// `UpdatePitch` (0x0076F1B0): at and above 0.5 it writes only the rig's limits: the rig's pitch, the kept
/// pitch, the close pitch and the lock are left.
#[test]
fn update_pitch_0x0076f1b0_leaves_the_close_view_alone() {
    for z in [CLOSE_VIEW_ZOOM, 0.9, 1.0] {
        let (mut c, mut rig) = (pitched(), rig_pitched());
        c.update_pitch(&mut rig, z, 0.1);
        assert_eq!(c, pitched(), "z {z}");
        assert_eq!(rig.measured_pitch(), 1.0, "z {z}");
    }
}

/// `UpdatePitch` (0x0076F1B0), going out with a pitch kept: the rig's pitch, measured and kept for the far
/// place alike, is (1 - t) x the kept pitch + 45 t degrees for the view's blend t.
#[test]
fn update_pitch_0x0076f1b0_blends_the_kept_pitch_to_the_tactical_one() {
    for (z, want) in [(-0.25, 52.5), (0.2, 57.0), (-0.999, 45.01)] {
        let (mut c, mut rig) = (pitched(), rig_pitched());
        c.update_pitch(&mut rig, z, 0.1);
        let want = degrees_to_radians(want);
        assert!(
            close(rig.measured_pitch(), want, 1e-5),
            "z {z}: {}",
            rig.measured_pitch()
        );
        assert!(close(far_pitch_cosine(&rig), want.cos(), 1e-5), "z {z}");
    }
}

/// `UpdatePitch` (0x0076F1B0): the kept branch clears the pitch lock and leaves the kept pitch and the close
/// pitch.
#[test]
fn update_pitch_0x0076f1b0_the_kept_branch_lets_the_lock_go() {
    let (mut c, mut rig) = (pitched(), rig_pitched());
    c.update_pitch(&mut rig, 0.0, 0.1);
    assert!(!c.pitch_lock);
    assert_eq!((c.kept_pitch, c.close_pitch_degrees), (Some(60.0), 50.0));
}

/// `UpdatePitch` (0x0076F1B0): at -1, with no pitch kept, or for a NaN zoom, the kept pitch is cleared and the
/// rig's pitch, measured and kept, is set to 45 degrees.
#[test]
fn update_pitch_0x0076f1b0_otherwise_clears_the_kept_pitch_and_sets_45() {
    for (z, kept) in [(-1.0, Some(60.0)), (0.0, None), (f32::NAN, Some(60.0))] {
        let mut c = CameraController {
            kept_pitch: kept,
            ..pitched()
        };
        let mut rig = rig_pitched();
        c.update_pitch(&mut rig, z, 0.1);
        assert_eq!(c.kept_pitch, None, "z {z}");
        let tactical = degrees_to_radians(TACTICAL_PITCH);
        assert_eq!(rig.measured_pitch(), tactical, "z {z}");
        assert!(close(far_pitch_cosine(&rig), tactical.cos(), 1e-6), "z {z}");
    }
}

/// The close pitch, degrees, after one `UpdatePitch` at the tactical end from `close`.
fn eased_close_pitch(close: f32, blocked: bool, dt: f32) -> f32 {
    let mut c = CameraController {
        close_pitch_degrees: close,
        tactical_blocked: blocked,
        ..CameraController::default()
    };
    c.update_pitch(&mut CameraRig::default(), -1.0, dt);
    c.close_pitch_degrees
}

/// `UpdatePitch` (0x0076F1B0): the close pitch eases toward 85 degrees, or 45 while the tactical view is
/// blocked, by the gap over 0.1 s times the frame, never past the goal.
#[test]
fn update_pitch_0x0076f1b0_eases_the_close_pitch_to_its_goal() {
    let step = |gap: f32, dt: f32| gap / CLOSE_PITCH_EASE * dt;
    let gap = RESET_PITCH - TACTICAL_PITCH;
    assert!(close(
        eased_close_pitch(TACTICAL_PITCH, false, 0.01),
        TACTICAL_PITCH + step(gap, 0.01),
        1e-4
    ));
    assert!(close(
        eased_close_pitch(RESET_PITCH, true, 0.01),
        RESET_PITCH - step(gap, 0.01),
        1e-4
    ));
    assert_eq!(eased_close_pitch(TACTICAL_PITCH, false, 1.0), RESET_PITCH);
    assert_eq!(eased_close_pitch(RESET_PITCH, true, 1.0), TACTICAL_PITCH);
}

/// `UpdatePitch` (0x0076F1B0): a close pitch on its goal stays there for any frame.
#[test]
fn update_pitch_0x0076f1b0_a_close_pitch_at_its_goal_stays() {
    for (close, blocked) in [(RESET_PITCH, false), (TACTICAL_PITCH, true)] {
        for dt in [0.0, 0.01, 1.0] {
            assert_eq!(eased_close_pitch(close, blocked, dt), close, "dt {dt}");
        }
    }
}

/// `UpdatePitch` (0x0076F1B0): the ease steps down from above the goal and up from below it.
#[test]
fn update_pitch_0x0076f1b0_eases_down_from_above_and_up_from_below() {
    let above = eased_close_pitch(100.0, false, 0.01);
    assert!(
        close(above, 100.0 - (100.0 - RESET_PITCH) / CLOSE_PITCH_EASE * 0.01, 1e-4),
        "{above}"
    );
    let below = eased_close_pitch(50.0, false, 0.01);
    assert!(
        close(below, 50.0 + (RESET_PITCH - 50.0) / CLOSE_PITCH_EASE * 0.01, 1e-4),
        "{below}"
    );
}

/// `UpdatePitch` (0x0076F1B0): the kept branch needs the zoom strictly above -1: at -1 the kept pitch is
/// cleared and the lock stays, a thousandth above it is kept and the lock let go.
#[test]
fn update_pitch_0x0076f1b0_the_kept_branch_is_strictly_above_the_end() {
    let (mut end, mut rig) = (pitched(), rig_pitched());
    end.update_pitch(&mut rig, -1.0, 0.1);
    assert_eq!((end.kept_pitch, end.pitch_lock), (None, true));
    let (mut above, mut rig) = (pitched(), rig_pitched());
    above.update_pitch(&mut rig, -0.999, 0.1);
    assert_eq!((above.kept_pitch, above.pitch_lock), (Some(60.0), false));
}

// `EaseTacticalHeight` (0x00770030).

/// The party's eased height after one `EaseTacticalHeight` of `dt` from `from`, the members at those heights.
fn eased_party_height(from: f32, heights: &[f32], dt: f32) -> f32 {
    let stage = Stage {
        party: Party {
            members: heights
                .iter()
                .map(|&z| member_at(Vec3::new(0.0, 0.0, z), false))
                .collect(),
            hostile_targets: Vec::new(),
        },
        ..Stage::default()
    };
    let mut c = CameraController {
        party_height: from,
        ..CameraController::default()
    };
    c.ease_tactical_height(dt, &stage.frame());
    c.party_height
}

/// `EaseTacticalHeight` (0x00770030): with no member the height is left; within 1e-6 of the goal it is put on
/// it; else it steps by the gap over 0.33 s times the frame, the whole gap at most, down as well as up.
#[test]
fn ease_tactical_height_0x00770030_the_step_by_case() {
    let within = 1.0 - PARTY_SNAP / 2.0;
    assert!(within != 1.0 && (1.0 - within).abs() < PARTY_SNAP);
    for (row, (from, heights, dt, want)) in [
        // No member leaves the height.
        (2.0, &[][..], FRAME, 2.0),
        // A height within the least gap is put on the goal.
        (within, &[1.0][..], FRAME, 1.0),
        // Eases by the gap over its time.
        (0.0, &[3.0][..], FRAME, 3.0 / PARTY_EASE * FRAME),
        // Never past the goal.
        (0.0, &[3.0][..], 1.0, 3.0),
        // A height above the goal steps down.
        (6.0, &[3.0][..], FRAME, 6.0 - 3.0 / PARTY_EASE * FRAME),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(eased_party_height(from, heights, dt), want, "row {row}");
    }
}
