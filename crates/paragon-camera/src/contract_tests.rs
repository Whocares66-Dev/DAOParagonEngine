//! Behavioral contracts audited against the GOG 1.05 DAOrigins.exe with:
//! `objdump -d --x86-asm-syntax=intel --start-address=0x... --stop-address=0x... <exe>`.
//! Secondary reference: daodecomp/src/Camera/{CameraControllerBase,CameraControllerExplore,
//! CameraRig,GameModeCombat}.cpp. Tests use the public camera boundary and deterministic inputs.
//!
//! Verified instruction ranges (addresses below are GOG virtual addresses):
//! - 0x007EDE74..0x007EE03D: instant latch, signed travel, tactical y suppression, release.
//! - 0x007EE10E..0x007EE1BF: mouse rate clamps; 0x007EE5B0..0x007EE671: edge bounds/sentinels.
//! - 0x0076FBF0..0x0076FCD0: view switch; 0x0076EAB0..0x0076EB9F: view blend.
//! - 0x0076FD30..0x0076FD62: roof table; 0x0076F6E9..0x0076F719: final z minus focus z.
//! - 0x0070B6E7..0x0070B6FB: controller before rig; 0x0076E5D3, 0x0076E69C,
//!   0x0076E6C8: combat delegates to explore (there is no distinct combat camera algorithm).
//! - 0x006C2390..0x006C23D3: shake start; 0x006C244C..0x006C250C: shake update.
//! - 0x006C4C66..0x006C4CB2, 0x006C4DDF..0x006C4DF1: cap and substeps;
//!   0x006C4E90: shake once per capped frame.
//! - 0x006C2C20..0x006C3003: orbit lag, zoom, pitch and trail; specifically
//!   0x006C2F46..0x006C2FA3: trail countdown and measured-position yaw.
//!
//! Exact assertions pin branches, state and thresholds. Continuous poses use explicit tolerances.

use super::camera_rig::NO_OBJECT;
use super::fixture::{Stage, member_at};
use super::look_latch::LookLatch;
use super::*;

const DT: f32 = 0.01;

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 2e-5, "{actual} != {expected}");
}

fn ready(tactical: bool) -> (Stage, CameraController, CameraRig) {
    let mut stage = Stage::default();
    stage.party.members.push(member_at(Vec3::ZERO, true));
    let mut controller = CameraController::default();
    let mut rig = CameraRig::default();
    controller.set_setting(if tactical { -1.0 } else { 1.0 });
    settle(&mut controller, &mut rig, &stage.frame(), false);
    update(&mut controller, &mut rig, &stage.frame(), DT);
    (stage, controller, rig)
}

fn frames(stage: &Stage, controller: &mut CameraController, rig: &mut CameraRig, count: usize) {
    for _ in 0..count {
        update(controller, rig, &stage.frame(), DT);
    }
}

/// 0x007EDEB7/DEDE add signed axes; 0x007EDF35/DF3C compare strictly beyond +/-30.
#[test]
fn latch_yaw_pitch_thresholds_and_signed_cancellation() {
    for sign in [-1.0, 1.0] {
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, false, [20.0 * sign, 10.0 * sign]);
        assert!(!latch.latched);
        assert_eq!(latch.travel, 30.0 * sign);
        latch.read_input(true, false, false, false, [0.0, sign]);
        assert!(latch.latched);
        assert_eq!(latch.travel, 0.0);
    }
    let mut latch = LookLatch::default();
    latch.read_input(true, false, false, false, [100.0, -100.0]);
    assert_eq!(latch, LookLatch::default());
    latch.read_input(true, false, false, false, [0.4, 0.0]);
    assert_eq!(latch, LookLatch::default());
}

/// 0x007EE008 preserves unlatched travel; 0x007EE028 keeps a pan hold; EE030 clears on release.
#[test]
fn latch_release_and_button_handoff_preserve_the_exe_state_machine() {
    let mut latch = LookLatch::default();
    latch.read_input(true, false, false, false, [25.0, 0.0]);
    latch.read_input(false, false, false, false, [100.0; 2]);
    assert_eq!(latch.travel, 25.0);
    latch.read_input(true, false, false, false, [6.0, 0.0]);
    assert!(latch.latched);
    latch.read_input(false, true, false, false, [0.0; 2]);
    assert!(latch.latched);
    latch.read_input(false, false, false, false, [0.0; 2]);
    assert_eq!(latch, LookLatch::default());
    for (look, pan, both) in [(false, true, false), (true, false, true)] {
        latch.read_input(true, false, false, false, [10.0, 0.0]);
        assert!(!latch.latched);
        latch.read_input(look, pan, both, false, [0.0; 2]);
        assert!(latch.latched);
        assert_eq!(latch.travel, 0.0);
        latch.read_input(false, false, false, false, [0.0; 2]);
    }
}

/// 0x007EDEC3 suppresses pitch travel in tactical; switching view does not clear yaw travel.
#[test]
fn latch_mode_switch_changes_axes_without_resetting_pending_travel() {
    let mut latch = LookLatch::default();
    latch.read_input(true, false, false, false, [10.0, 10.0]);
    latch.read_input(true, false, false, true, [10.0, 500.0]);
    assert_eq!(latch.travel, 30.0);
    assert!(!latch.latched);
    latch.read_input(true, false, false, false, [0.0, 1.0]);
    assert!(latch.latched);
    latch.read_input(true, false, false, true, [-100.0; 2]);
    assert!(latch.latched);
}

/// 0x007EE10E..1BF clamps each rate before inversion; unlatched mouse movement is ignored.
#[test]
fn latched_axes_clamp_rates_and_invert_before_orbit_lag() {
    for axis in [0, 1] {
        for sign in [-1, 1] {
            let (mut stage, mut controller, mut rig) = ready(false);
            let initial = if axis == 0 {
                rig.yaw()
            } else {
                rig.orbit().unwrap().pitch
            };
            stage.input.look = true;
            stage.input.mouse[axis] = sign * 1_000_000;
            update(&mut controller, &mut rig, &stage.frame(), DT);
            near(
                if axis == 0 {
                    rig.yaw()
                } else {
                    rig.orbit().unwrap().pitch
                },
                initial,
            );
            stage.input.latched = true;
            stage.options.invert_x = true;
            stage.options.invert_y = true;
            update(&mut controller, &mut rig, &stage.frame(), DT);
            let orbit = rig.orbit().unwrap();
            let speed = if axis == 0 { orbit.yaw_speed } else { orbit.pitch_speed };
            near(speed, sign as f32 * 20.0 * 60.0 * DT);
            near(if axis == 0 { rig.yaw() } else { orbit.pitch }, initial + speed * DT);
        }
    }
}

/// UpdatePitch 0x0076F1B0 and UpdateOrbit 0x006C2C20: close pitch stops at 30/150 degrees.
#[test]
fn held_pitch_input_hits_both_close_view_limits() {
    for (mouse, degrees) in [(1_000_000, 30.0f32), (-1_000_000, 150.0)] {
        let (mut stage, mut controller, mut rig) = ready(false);
        stage.input = Input {
            look: true,
            latched: true,
            mouse: [0, mouse],
            ..Input::default()
        };
        frames(&stage, &mut controller, &mut rig, 100);
        near(rig.orbit().unwrap().pitch, degrees.to_radians());
        stage.input = Input::default();
        frames(&stage, &mut controller, &mut rig, 100);
        near(rig.orbit().unwrap().pitch, degrees.to_radians());
    }
}

/// 0x0076FC13/FC27: crossing is based on eased zoom; tactical entry completes zoom to -1.
#[test]
fn explore_to_tactical_and_back_crosses_the_eased_view_boundary() {
    let (mut stage, mut controller, mut rig) = ready(false);
    stage.input.wheel = -11;
    update(&mut controller, &mut rig, &stage.frame(), DT);
    assert!(controller.setting() < 0.5);
    assert!(!controller.is_tactical_view());
    stage.input = Input::default();
    frames(&stage, &mut controller, &mut rig, 300);
    assert!(controller.is_tactical_view());
    assert_eq!(controller.setting(), -1.0);
    assert_eq!(rig.collision_mode(), CollisionMode::Tactical);
    near(rig.zoom(), 0.0);
    near(rig.fov, 42.5);
    stage.input.wheel = 1;
    update(&mut controller, &mut rig, &stage.frame(), DT);
    stage.input = Input::default();
    update(&mut controller, &mut rig, &stage.frame(), DT);
    assert_eq!(controller.setting(), 0.5);
    frames(&stage, &mut controller, &mut rig, 300);
    assert!(!controller.is_tactical_view());
    assert_eq!(rig.collision_mode(), CollisionMode::Close);
    near(rig.fov, 60.0);
}

/// Combat Enter/Leave/Update delegate to explore (0x0076E5D3/E69C/E6C8).
/// Model the host's shared rig clear and retarget, not a fictitious combat-only camera state.
#[test]
fn explore_combat_reentry_rebuilds_behaviours_and_preserves_zoom_setting() {
    for tactical in [false, true] {
        let (stage, mut controller, mut rig) = ready(tactical);
        let setting = controller.setting();
        rig.clear_behaviours(); // SwitchMode -> ClearBehaviours 0x006C4410.
        assert!(rig.behaviours().is_empty());
        assert_eq!(rig.zoom(), 0.0);
        controller.sync_zoom_to_scene(&mut rig, false, stage.target.map(|t| t.place));
        update(&mut controller, &mut rig, &stage.frame(), DT);
        assert_eq!(controller.setting(), setting);
        near(rig.zoom(), (setting + 1.0) * 0.5);
        assert!(rig.has_orbit() && rig.has_look_at());
        assert_eq!(controller.is_tactical_view(), tactical);
    }
}

/// GetViewBlend (0x0076EAB0) drives both GetPivotOffset (0x0076F640) and UpdateFieldOfView (0x0076F120).
#[test]
fn halfway_view_blend_sets_pivot_height_and_fov() {
    let (stage, mut controller, mut rig) = ready(true);
    rig.clear_behaviours();
    rig.set_zoom(0.375); // controller zoom -0.25: halfway through the view blend.
    near(
        controller.pivot_height(&rig),
        (stage.target.unwrap().height + 1.8) * 0.5,
    );
    controller.update(&mut rig, &stage.frame(), 0.0);
    near(rig.fov, 51.25);
}

/// 0x007EE5D1/5DC/5EA/5F9: strict comparisons leave the inner boundary unpanned.
#[test]
fn edge_panning_boundaries_corners_and_small_clients() {
    for (at, expected) in [
        ([0.0, 0.0], [-1.0, 1.0]),
        ([799.0, 599.0], [1.0, -1.0]),
        ([1.0, 1.0], [0.0, 0.0]),
        ([798.0, 598.0], [0.0, 0.0]),
        ([0.0, 300.0], [-1.0, 0.0]),
        ([400.0, 599.0], [0.0, -1.0]),
        ([400.0, 0.0], [0.0, 1.0]),
        ([799.0, 300.0], [1.0, 0.0]),
    ] {
        assert_eq!(edge_pan(at, [800.0, 600.0]), expected);
    }
    // Both sides true: left/top win, just as the conditional stores in ReadInput do.
    assert_eq!(edge_pan([0.0, 0.0], [1.0; 2]), [-1.0, 1.0]);
}

/// Regression: 0x007EE5B0/5BD compare either coordinate with -1; EE662..671 clear BOTH axes.
#[test]
fn unavailable_cursor_sentinel_clears_both_edge_pan_axes() {
    for at in [[-1.0, 0.0], [799.0, -1.0], [-1.0, -1.0]] {
        assert_eq!(edge_pan(at, [800.0, 600.0]), [0.0; 2], "cursor {at:?}");
    }
}

/// ReadInput 0x007EE515: keys win; pan button suppresses edge lookup; option/absent cursor gate it.
#[test]
fn tactical_edge_pan_obeys_option_button_key_and_missing_cursor() {
    let (mut stage, controller, rig) = ready(true);
    stage.input.cursor = Some([0, 300]);
    stage.input.edge = Some(([0.0, 300.0], [800.0, 600.0]));
    for (enabled, pan, key, edge, expected_x) in [
        (false, false, false, stage.input.edge, 0.0),
        (true, false, false, stage.input.edge, -0.2),
        (true, true, false, stage.input.edge, 0.0),
        (true, false, true, stage.input.edge, 0.2),
        (true, false, false, None, 0.0),
        (true, false, false, Some(([-1.0, 0.0], [800.0, 600.0])), 0.0),
    ] {
        let (mut c, mut r) = (controller.clone(), rig.clone());
        stage.options.edge_panning = enabled;
        stage.input.pan = pan;
        stage.input.pan_right = key;
        stage.input.edge = edge;
        update(&mut c, &mut r, &stage.frame(), DT);
        near(c.focus().x, expected_x);
    }
}

/// ReadInput 0x007EDC60 (`CameraControllerBase.cpp:186-197,281-307`): HoldCursor makes CursorPosition (-1, -1)
/// (`input.cursor == None`) during right-drag camera rotation, suppressing edge panning even when `input.edge`
/// still holds a window-edge position.
#[test]
fn tactical_edge_pan_is_suppressed_when_cursor_is_none() {
    for (look, latched) in [(false, false), (true, true)] {
        let (mut stage, mut controller, mut rig) = ready(true);
        stage.options.edge_panning = true;
        stage.input.look = look;
        stage.input.latched = latched;
        stage.input.cursor = None;
        stage.input.edge = Some(([0.0, 300.0], [800.0, 600.0]));
        update(&mut controller, &mut rig, &stage.frame(), DT);
        near(controller.focus().x, 0.0);
        near(controller.focus().y, 0.0);
    }
}

/// 0x0076FD41 gates rooms, FD52 uses unsigned JA above index 2; default/table last entry share 5.5.
#[test]
fn roof_cutoff_table_and_unsigned_out_of_range_fallback() {
    for (index, expected) in [(0, 3.0), (1, 4.0), (2, 5.5), (3, 5.5), (u32::MAX, 5.5)] {
        assert_eq!(get_roof_cutoff_height(true, index), expected);
        assert_eq!(get_roof_cutoff_height(false, index), 5.5);
    }
}

/// 0x0076F6E9..F6FB reads final position, not blended; 0x0070B6E7/B6FB order means previous eye.
#[test]
fn roof_rise_samples_previous_final_eye_over_current_focus_and_reset_over_old_focus() {
    let (mut stage, mut controller, mut rig) = ready(false);
    rig.place = [10.0, 20.0, 17.0, 0.0];
    rig.blended = [0.0, 0.0, 1000.0, 0.0];
    stage.target.as_mut().unwrap().place.z = 7.0;
    controller.request_reset();
    let told = update(&mut controller, &mut rig, &stage.frame(), DT);
    assert_eq!(told.reset, Some(17.0));
    assert_eq!(told.rise, 10.0);
    assert_ne!(rig.place[2] - controller.focus().z, told.rise);
}

/// 0x006C244C checks elapsed < duration before sampling; 0x006C2506 adds dt afterwards.
#[test]
fn shake_lifecycle_samples_before_time_and_retains_expired_offset() {
    let mut shake = CameraShake::default();
    assert!(shake.start([3.0, 5.0], [0.2, 0.4], 0.2));
    shake.update(0.1);
    near(shake.offset().x, 0.0);
    near(shake.offset().y, 0.4);
    let saved = shake;
    assert!(!shake.start([9.0; 2], [9.0; 2], 9.0));
    assert_eq!(shake, saved);
    shake.update(0.1);
    near(shake.offset().x, 1.5f32.sin() * 0.1);
    near(shake.offset().y, 2.5f32.cos() * 0.2);
    assert!(!shake.running());
    let last = shake.offset();
    shake.update(100.0);
    assert_eq!(shake.offset(), last);
    assert!(shake.start([1.0; 2], [1.0; 2], 1.0));
    assert_eq!(shake.offset(), last);
    shake.update(0.0);
    assert_eq!(shake.offset(), Vec3::new(0.0, 1.0, 0.0));
}

/// 0x006C23C0..23D0 stores caller parameters verbatim, no amplitude/duration clamp.
#[test]
fn shake_zero_negative_duration_and_large_signed_amplitude_are_not_sanitized() {
    for duration in [0.0, -1.0] {
        let mut shake = CameraShake::default();
        assert!(shake.start([1.0; 2], [200.0, -300.0], duration));
        shake.update(1.0);
        assert!(!shake.running());
        assert_eq!(shake.offset(), Vec3::ZERO);
    }
    let mut shake = CameraShake::default();
    assert!(shake.start([0.0; 2], [200.0, -300.0], 1.0));
    shake.update(0.01);
    assert_eq!(shake.offset().y, -300.0);
    assert_eq!(shake.view_turn(), (0.0, -15_000.0));
}

/// 0x006C4C82 caps the frame; 0x006C4E90 calls shake once (not once per orbit substep).
#[test]
fn manager_clamps_long_frames_for_shake_and_orbit_together() {
    let (_, _, mut rig) = ready(false);
    rig.shake.start([3.0, 5.0], [0.2, 0.4], 2.0);
    rig.set_input(false, 1.0, 0.4);
    let mut capped = rig.clone();
    rig.update_blends(10.0);
    capped.update_blends(MANAGER_STEP);
    assert_eq!(rig, capped);
    near(rig.shake.offset().y, 0.4);
    rig.update_blends(DT);
    let p = MANAGER_STEP / 2.0;
    near(rig.shake.offset().x, (3.0 * p).sin() * 0.2 * (1.0 - p));
}

/// 0x006C4CB2 computes 1 - trunc(dt / -0.015), including the extra zero-length step.
#[test]
fn substep_counts_remainders_zero_and_exact_multiples() {
    for (dt, expected) in [
        (0.0, &[0.0][..]),
        (0.01, &[0.01]),
        (0.015, &[0.015, 0.0]),
        (0.02, &[0.015, 0.005]),
        (0.03, &[0.015, 0.015, 0.0]),
        (0.04, &[0.015, 0.015, 0.009_999_999]),
    ] {
        assert_eq!(substeps(dt).collect::<Vec<_>>(), expected, "dt {dt}");
    }
    // At the cap (0x00C038F4), the quotient rounds to ten, but the repeated
    // float subtractions at 0x006C4DE0 leave a short tenth and a negative last step.
    assert_eq!(MANAGER_STEP.to_bits(), 0x3E19_9999);
    let steps: Vec<_> = substeps(MANAGER_STEP).collect();
    assert_eq!(steps[..9], [0.015; 9]);
    assert_eq!(steps[9..], [f32::from_bits(0x3C75_C281), f32::from_bits(0xB260_0000)]);
    near(steps.iter().sum(), MANAGER_STEP);
    assert_eq!(substeps(-0.03).count(), 0);
}

/// UpdateOrbit 0x006C2C20: v += (60*r - 20*v)*h, angle += v*h; frame end clears rates.
#[test]
fn orbit_lag_substeps_carry_velocity_but_input_rates_last_only_one_frame() {
    let (_, _, mut rig) = ready(false);
    let yaw = rig.yaw();
    rig.set_input(false, 1.0, 0.0);
    rig.update_blends(0.04);
    // The first two 15 ms steps leave speeds 0.9 and 1.53. The last 10 ms adds 0.294.
    near(rig.yaw(), yaw + 0.05469);
    near(rig.orbit().unwrap().yaw_speed, 1.824);
    rig.update_blends(DT);
    near(rig.orbit().unwrap().yaw_speed, 1.4592);
    near(rig.yaw(), yaw + 0.069282);
}

/// 0x006C2F46..2F76: reaching zero is not expiry; only a strictly negative countdown starts trail.
#[test]
fn trail_countdown_arm_idempotence_expiry_and_clear() {
    let mut trail = Trail::default();
    assert!(!trail.step(0.1));
    trail.arm();
    assert_eq!(trail.wait, 0.5);
    assert!(!trail.step(0.25));
    trail.arm();
    assert_eq!(trail.wait, 0.25);
    assert!(!trail.step(0.25));
    assert!(!trail.step(0.0));
    assert!(trail.step(0.01));
    assert!(trail.step(0.01) && trail.following);
    let following = trail;
    trail.arm();
    assert_eq!(trail, following);
    trail.clear();
    assert_eq!(trail, Trail::default());
}

/// 0x006C2F78..2FA3 trails about the measured previous eye, rather than the stored orbit yaw.
#[test]
fn trail_orbit_tracks_previous_eye_after_focus_moves() {
    let mut rig = CameraRig::default();
    rig.set_yaw(0.0);
    rig.set_pitch(std::f32::consts::FRAC_PI_2);
    rig.start_orbit(
        NO_OBJECT,
        Vec3::ZERO,
        3.0,
        3.0,
        std::f32::consts::FRAC_PI_2,
        Some(Vec3::ZERO),
    );
    rig.update_blends(DT);
    let mut fixed = rig.clone();
    rig.trail = Trail {
        following: true,
        wait: -1.0,
    };
    let focus = Vec3::new(0.0, 1.0, 0.0);
    for r in [&mut rig, &mut fixed] {
        r.set_orbit(Vec3::ZERO, 3.0, 3.0, std::f32::consts::FRAC_PI_2, focus);
        r.update_blends(DT);
    }
    near(rig.yaw(), (-1.0f32).atan2(3.0));
    near(fixed.yaw(), 0.0);
    near(
        (Vec3::new(rig.place[0], rig.place[1], rig.place[2]) - focus).length(),
        3.0,
    );
}

/// ReadInput 0x007EE460 clears both trail fields for latched input or the tactical camera.
#[test]
fn player_drag_and_tactical_view_cancel_trail_but_idle_explore_keeps_it() {
    for (tactical, latched, cleared) in [(false, false, false), (false, true, true), (true, false, true)] {
        let (mut stage, mut controller, mut rig) = ready(tactical);
        rig.trail.arm();
        stage.input.latched = latched;
        stage.input.look = latched;
        update(&mut controller, &mut rig, &stage.frame(), DT);
        if cleared {
            assert_eq!(rig.trail, Trail::default());
        } else {
            near(rig.trail.wait, 0.49);
        }
    }
}

/// 0x0076F0C9/F0F3: collision uses eased zoom, with rooms disabling only the tactical end.
#[test]
fn collision_transition_band_and_room_tactical_endpoint() {
    for (zoom, rooms, expected) in [
        (1.0, false, CollisionMode::Close),
        (0.75, true, CollisionMode::Close),
        (0.5, false, CollisionMode::Band),
        (0.0, false, CollisionMode::Tactical),
        (0.0, true, CollisionMode::Off),
    ] {
        let stage = Stage::default();
        let mut c = CameraController::default();
        let mut r = CameraRig::default();
        c.set_setting(zoom * 2.0 - 1.0);
        c.sync_zoom_to_scene(&mut r, rooms, stage.target.map(|t| t.place));
        // Keep an orbit live so SetZoom changes its goal without snapping the eased zoom.
        r.start_orbit(NO_OBJECT, Vec3::ZERO, 3.0, 20.0, 1.0, Some(Vec3::ZERO));
        r.start_look_at(NO_OBJECT, [0.0; 4], Some([0.0; 4]));
        c.update(&mut r, &stage.frame(), DT);
        assert_eq!(r.collision_mode(), expected);
    }
}

/// 0x0076FAB5/FADF takes a blocked tactical view to >=0.5; FBD3 releases only after wide clearance.
#[test]
fn blocked_tactical_view_moves_in_and_releases_after_clearance() {
    let (mut stage, mut controller, mut rig) = ready(true);
    stage.scene = Some(fixture::Scene {
        sphere_blocked_from: Some(0.0),
        ..fixture::Scene::default()
    });
    // The rig flags the controller after its update. The next controller frame consumes the flag.
    update(&mut controller, &mut rig, &stage.frame(), DT);
    assert_eq!(controller.setting(), -1.0);
    update(&mut controller, &mut rig, &stage.frame(), DT);
    assert_eq!(controller.setting(), 0.5);
    frames(&stage, &mut controller, &mut rig, 300);
    near(rig.zoom(), 0.75);
    assert_eq!(controller.setting(), 0.5);
    stage.scene_mut().sphere_blocked_from = None;
    update(&mut controller, &mut rig, &stage.frame(), DT);
    assert_eq!(controller.setting(), -1.0);
    frames(&stage, &mut controller, &mut rig, 300);
    near(rig.zoom(), 0.0);
}

/// 0x007EDEC3/DF95 ignore tactical mouse y; TacticalStep's second ReadInput is host-visible.
#[test]
fn tactical_pitch_motion_is_ignored_and_second_read_can_finish_a_latch() {
    let (mut stage, mut controller, mut rig) = ready(true);
    let pitch = rig.orbit().unwrap().pitch;
    stage.input = Input {
        look: true,
        latched: true,
        mouse: [0, 1000],
        ..Input::default()
    };
    update(&mut controller, &mut rig, &stage.frame(), DT);
    near(rig.orbit().unwrap().pitch, pitch);
    let mut latch = LookLatch::default();
    stage.input.latched = false;
    stage.input.mouse = [16, 0];
    latch.read_input(true, false, false, true, [16.0, 0.0]);
    assert!(!latch.latched);
    let told = update(&mut controller, &mut rig, &stage.frame(), DT);
    assert!(told.read_again);
    latch.read_input(true, false, false, true, [16.0, 0.0]);
    assert!(latch.latched);
}
