use super::*;

/// Property 1, two views and nothing between (`UpdateViewSwitch` 0x0076FBF0, `UpdatePitch` 0x0076F1B0,
/// `UpdateFieldOfView` 0x0076F120, `UpdateOrbit` 0x006C2C20). Exact: the setting's snap to -1 and its lift to 0.5. To a
/// tolerance: the radius, the pitch and the field of view.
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
    // The close view takes over at s = 0.75: the field of view 60, the radius between the two, the pitch as the band
    // left it.
    assert_eq!(b.setting(), 0.5);
    assert!(close(b.zoom(), 0.5, 1e-5));
    assert!(close(b.fov(), 60.0, 1e-3));
    assert!(close(b.distance(), 0.75 * 3.0 + 0.25 * 20.0, 1e-3), "{}", b.distance());
    assert!(close(b.pitch(), 75f32.to_radians(), 1e-2), "{}", b.pitch());
}

/// Property 1's end: where the far place is inside the level the zoom-out stops at 0.5 (`IsTacticalViewClear`
/// 0x0076F380, `OnZoomChanged` 0x0076FAA0). Exact.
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
/// `SetPitchFromZoom` 0x0076F550). Exact: the setting kept. To a tolerance: the yaw, the pitch, the pan and the pull
/// gone.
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
/// `PanClearsLevel` 0x0076F420, `EaseFocusBackToTarget` 0x0076F470). Exact: no pan off the tactical view. To a
/// tolerance: the pan's speed, where it is refused, the ease back.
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
