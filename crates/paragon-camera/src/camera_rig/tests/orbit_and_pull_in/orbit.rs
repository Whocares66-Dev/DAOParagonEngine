use super::*;

/// `SetCollisionMode` (0x006C2890) writes the mode; with the clear asked, `ClearPullIn` (0x006C2350) zeroes the
/// pull and its release speed, and nothing else of the rig changes either way.
#[test]
fn set_collision_mode_0x006c2890_clears_the_pull_and_its_release_only_when_asked() {
    let mut rig = pulled(2.0, 5.0);
    rig.set_yaw(1.25);
    let mut kept = rig.clone();
    kept.collision_mode = CollisionMode::Band;
    rig.set_collision_mode(CollisionMode::Band, false);
    assert_eq!(rig, kept);
    let mut cleared = kept;
    cleared.collision_mode = CollisionMode::Close;
    cleared.pull_in = 0.0;
    cleared.release_speed = 0.0;
    rig.set_collision_mode(CollisionMode::Close, true);
    assert_eq!(rig, cleared);
}

/// `UpdateOrbit` (0x006C2C20, its end at 0x006C2FAB): the place the behaviours write is the centre plus
/// `Vector3::FromSpherical` of the radius, the yaw last placed with plus the substep's turn, and the record's
/// pitch plus its speed's step; the lag's speed after one substep from rest is 60 x the rate x h.
#[test]
fn update_orbit_0x006c2c20_places_the_camera_about_the_centre_at_the_lagged_yaw_and_pitch() {
    let centre = Vec3::new(5.0, -2.0, 1.8);
    let mut rig = CameraRig::default();
    rig.set_yaw(0.4);
    rig.set_pitch(1.1);
    rig.start_orbit(NO_OBJECT, Vec3::ZERO, 7.0, 7.0, CLOSE_PITCH, Some(centre));
    rig.update_blends(SHORT);
    assert!(
        near_point(point(rig.blended), centre + from_spherical(7.0, 0.4, 1.1)),
        "{:?}",
        rig.blended
    );
    rig.set_input(false, 1.0, 0.5);
    rig.update_blends(SHORT);
    let (turn, tilt) = (SHORT * (60.0 * 1.0 * SHORT), SHORT * (60.0 * 0.5 * SHORT));
    assert!(close_to(rig.yaw(), 0.4 + turn), "{}", rig.yaw());
    let pitch = rig.orbit().unwrap().pitch;
    assert!(close_to(pitch, 1.1 + tilt), "{pitch}");
    assert!(
        near_point(point(rig.blended), centre + from_spherical(7.0, rig.yaw(), pitch)),
        "{:?}",
        rig.blended
    );
}

/// `UpdateOrbit`'s trail (0x006C2F2E..0x006C2FAB): while the trail is on, the yaw is not the one last placed
/// with but the azimuth of the camera's last place about the centre, plus the substep's turn. A countdown that
/// runs out in a frame's first substep gives it from that substep; one that runs out in the second measures the
/// place the first substep wrote, which is at the yaw last placed with.
#[test]
fn update_orbit_0x006c2c20_the_trails_yaw_is_the_azimuth_of_the_last_place_about_the_centre() {
    /// Fixture: the yaw the camera was last placed with, the camera's last place and the creature's new centre.
    const PLACED_YAW: f32 = 0.7;
    const LAST_PLACE: Vec3 = Vec3::new(-3.0, 0.0, 5.0);
    const NEW_CENTRE: Vec3 = Vec3::new(1.0, 2.0, 1.8);
    let run = |trail: Trail, yaw_rate: f32, dt: f32| {
        let mut rig = CameraRig::default();
        rig.set_yaw(PLACED_YAW);
        rig.start_orbit(NO_OBJECT, Vec3::ZERO, 3.0, 3.0, CLOSE_PITCH, Some(NEW_CENTRE));
        rig.place = lanes(LAST_PLACE);
        rig.trail = trail;
        rig.set_input(false, yaw_rate, 0.0);
        rig.update_blends(dt);
        rig.yaw()
    };
    let azimuth = (LAST_PLACE.y - NEW_CENTRE.y).atan2(LAST_PLACE.x - NEW_CENTRE.x);
    let on = Trail {
        following: true,
        wait: -1.0,
    };
    let counting = |wait: f32| Trail { following: false, wait };
    // A frame of 0.02 s is two substeps, 0.015 s and the rest.
    for (name, trail, yaw) in [
        ("on", on, azimuth),
        ("on in the first substep", counting(0.01), azimuth),
        ("on only in the second substep", counting(0.016), PLACED_YAW),
        ("off", Trail::default(), PLACED_YAW),
    ] {
        let got = run(trail, 0.0, 0.02);
        assert!(close_to(got, yaw), "{name}: {got} against {yaw}");
    }
    // The substep's turn is added: one substep from rest turns by 60 x the rate x h x h.
    let turned = run(on, 1.0, SHORT);
    assert!(close_to(turned, azimuth + 60.0 * SHORT * SHORT), "{turned}");
}

/// `UpdateOrbit`'s countdown (0x006C2F46..0x006C2F76): a countdown not negative falls by each substep's
/// seconds, and the substep it passes below 0 in turns the trail on; a negative one does not run.
#[test]
fn update_orbit_0x006c2c20_the_trail_counts_down_in_the_substeps() {
    let after = |wait: f32| {
        let mut rig = orbit_rig();
        rig.trail.wait = wait;
        rig.update_blends(0.02);
        rig.trail
    };
    let out = after(0.016);
    assert!(out.following && out.wait < 0.0, "{out:?}");
    let short = after(0.03);
    assert!(!short.following && close_to(short.wait, 0.01), "{short:?}");
    assert_eq!(after(-1.0), Trail::default());
    let zero = after(0.0);
    assert!(zero.following && zero.wait < 0.0, "{zero:?}");
}

/// `UpdateOrbit` (0x006C2CE8..0x006C2D2A) holds the pitch to the rig's limits in each substep, the lag's speed
/// running on: a pitch at the top with a speed upward stays there for the first substep and comes down by the
/// later ones alone.
#[test]
fn update_orbit_0x006c2c20_clamps_the_pitch_in_each_substep() {
    /// Fixture: the rig's pitch limits, radians.
    const LOW: f32 = 0.5;
    const TOP: f32 = 2.6;
    let mut rig = CameraRig::default();
    rig.set_pitch_limits(LOW, TOP);
    rig.set_pitch(TOP);
    rig.start_orbit(NO_OBJECT, Vec3::ZERO, RADIUS, RADIUS, CLOSE_PITCH, Some(CENTRE));
    rig.orbit_mut().unwrap().pitch_speed = 2.0;
    rig.set_input(false, 0.0, -1.0);
    rig.update_blends(0.04);
    let (mut speed, mut pitch) = (2.0_f32, TOP);
    for h in substeps(0.04) {
        speed += (-60.0 - 20.0 * speed) * h;
        pitch = (pitch + speed * h).min(TOP);
    }
    let orbit = rig.orbit().unwrap();
    assert!((orbit.pitch - pitch).abs() < 1e-6, "{} {pitch}", orbit.pitch);
    assert!(close_to(orbit.pitch_speed, speed));
    // The first substep's 0.0075 upward is held at the top; the two after come down.
    assert!(pitch < TOP - 0.005, "{pitch}");
}

/// `UpdateOrbit`'s zoom ease (0x006C2DA0..0x006C2E2B), on the rig's 0 to 1: within 1e-6 of the record's target
/// the zoom is the target and the speed 0; else the speed is min(speed + 20 x gap x h, 2) and the zoom moves by
/// min(speed x h, gap) toward the target, so never past it.
#[test]
fn update_orbit_0x006c2c20_eases_the_zoom_to_its_target() {
    /// Fixture: a target under 1e-6 from a zoom of 0.5.
    const WITHIN: f32 = 0.5 + 5e-7;
    let eased = |zoom: f32, speed: f32, target: f32| {
        let mut rig = orbit_rig();
        rig.zoom = zoom;
        let orbit = rig.orbit_mut().unwrap();
        orbit.zoom_target = target;
        orbit.zoom_speed = speed;
        orbit_step(&mut rig, SHORT);
        (rig.zoom, rig.orbit().unwrap().zoom_speed)
    };
    assert_eq!(eased(0.5, 1.5, WITHIN), (WITHIN, 0.0), "within the least gap");
    let (zoom, speed) = eased(1.0, 0.0, 0.0);
    assert!(
        (speed - 20.0 * SHORT).abs() < 1e-6 && (zoom - (1.0 - 20.0 * SHORT * SHORT)).abs() < 1e-6,
        "from rest: {zoom} {speed}"
    );
    let (zoom, speed) = eased(1.0, 1.95, 0.0);
    assert_eq!(speed, ZOOM_EASE_MAX, "the top speed");
    assert!((zoom - (1.0 - ZOOM_EASE_MAX * SHORT)).abs() < 1e-6, "{zoom}");
    let (zoom, _) = eased(0.0, ZOOM_EASE_MAX, 0.005);
    assert!((zoom - 0.005).abs() < 1e-7, "never past the target: {zoom}");
    assert_eq!((ZOOM_EASE_GAIN, ZOOM_EASE_MAX), (20.0, 2.0));
}

/// `CameraRig::Update` (0x006C4C60) runs the orbit in each substep, so the zoom ease's speed is carried from
/// one substep to the next within a frame.
#[test]
fn camera_rig_update_0x006c4c60_the_zoom_ease_runs_in_the_substeps() {
    let mut rig = orbit_rig();
    rig.set_zoom(1.0);
    rig.update_blends(0.02);
    let (mut zoom, mut speed) = (0.0_f32, 0.0_f32);
    for h in substeps(0.02) {
        let gap = 1.0 - zoom;
        speed = (speed + h * 20.0 * gap).min(2.0);
        zoom += (speed * h).min(gap);
    }
    let got = (rig.zoom(), rig.orbit().unwrap().zoom_speed);
    assert!(
        (got.0 - zoom).abs() < 1e-6 && (got.1 - speed).abs() < 1e-6,
        "{got:?} against {zoom} {speed}"
    );
}

/// `CameraRig::Update` (0x006C4C60, the store at 0x006C4C9E) starts the place the behaviours write from the
/// final one, the pull included: the trail's yaw is measured from where the camera was, not from where the
/// orbit had put it before the pull.
#[test]
fn camera_rig_update_0x006c4c60_the_trail_swings_about_the_cameras_last_place() {
    /// Fixture: the pull, and the centre the creature has walked to.
    const PULL: f32 = 4.0;
    const WALKED_TO: Vec3 = Vec3::new(3.0, 3.0, 0.0);
    let mut rig = orbit_rig();
    rig.pull_in = PULL;
    rig.set_release_allowed(false);
    rig.update_blends(SHORT);
    let (last, unpulled) = (point(rig.place), point(rig.blended));
    assert!(near_point(last, Vec3::new(RADIUS - PULL, 0.0, 0.0)), "{last:?}");
    rig.trail = Trail {
        following: true,
        wait: -1.0,
    };
    rig.set_orbit(Vec3::ZERO, RADIUS, RADIUS, CLOSE_PITCH, WALKED_TO);
    rig.update_blends(SHORT);
    let about = |from: Vec3| (from.y - WALKED_TO.y).atan2(from.x - WALKED_TO.x);
    assert!(close_to(rig.yaw(), about(last)), "{}", rig.yaw());
    assert!(!close_to(rig.yaw(), about(unpulled)));
}

/// `CameraRig::Update` (0x006C4C82) caps the frame's seconds at the manager's step (0x00C038F4, the float
/// 0x3E199999, 0.14999999 s) before anything else: a 5 s frame lets the pull out, and grows the release's
/// speed, by that step only, which is eleven substeps, the last of no length (its quotient by the substep is
/// 10 in the x87's single precision under D3D9).
#[test]
fn camera_rig_update_0x006c4c60_caps_the_step_at_the_managers() {
    let run = |dt: f32| {
        let mut rig = orbit_rig();
        rig.pull_in = 5.0;
        rig.release_speed = 4.0;
        rig.update_blends(dt);
        (rig.pull_in, rig.release_speed)
    };
    let (pull, release) = run(5.0);
    assert!(close_to(pull, 5.0 - 4.0 * MANAGER_STEP), "{pull}");
    assert!(close_to(release, 4.0 + RELEASE_GAIN * MANAGER_STEP), "{release}");
    assert_eq!(run(5.0), run(MANAGER_STEP));
    assert_eq!(MANAGER_STEP.to_bits(), 0x3E19_9999);
    assert_eq!(substeps(MANAGER_STEP).count(), 11);
}

/// The constructor (0x006C3E80) takes the pitch's limits from `s_defaultLimits` (0x00B107EC): the maximum is
/// the float 0x4047F1DC and the minimum 0x3C8EFA2E, by their bits.
#[test]
fn camera_rig_0x006c3e80_takes_the_default_limits_bits() {
    let rig = CameraRig::default();
    assert_eq!(rig.pitch_max.to_bits(), 0x4047_F1DC);
    assert_eq!(rig.pitch_min.to_bits(), 0x3C8E_FA2E);
}

/// `CameraRig::Update` (0x006C4E2F..0x006C4E6A): the final place is the place the behaviours wrote plus the
/// pull along `GetOrbitDirection` (0x006C31F0), the unit way from that place to the orbit's centre, +x where
/// the way has no length (`Vector3::Normalized` 0x00451A30); it is set before the release lets the pull out.
/// With no pull it is the behaviours' place itself.
#[test]
fn camera_rig_update_0x006c4c60_places_the_camera_by_the_pull_toward_the_centre() {
    let mut rig = orbit_rig();
    rig.pull_in = 2.0;
    rig.release_speed = 5.0;
    rig.update_blends(DT);
    let raw = point(rig.blended);
    let way = (CENTRE - raw).normalized();
    assert!(near_point(point(rig.place), raw + way * 2.0), "{:?}", rig.place);
    assert!(near_point(point(rig.place), Vec3::new(RADIUS - 2.0, 0.0, 0.0)));
    assert!(
        close_to(rig.pull_in, 2.0 - 5.0 * DT),
        "the release ran after the place was set"
    );
    // An orbit of no radius leaves the camera on its centre: the pull then runs along +x.
    let on_centre = Vec3::new(5.0, 6.0, 7.0);
    let mut rig = CameraRig::default();
    rig.start_orbit(NO_OBJECT, Vec3::ZERO, 0.0, 0.0, CLOSE_PITCH, Some(on_centre));
    rig.pull_in = 1.0;
    rig.set_release_allowed(false);
    rig.update_blends(DT);
    assert!(
        near_point(point(rig.place), on_centre + Vec3::new(1.0, 0.0, 0.0)),
        "{:?}",
        rig.place
    );
    // No orbit and no pull.
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 2.0, 3.0, 0.0], 1.0, 0);
    rig.update_blends(0.05);
    assert_eq!(rig.place, rig.blended);
}

/// `CameraRig::Update`'s order in the close view (0x006C4DF5 `UpdatePullIn`, then the final place, then
/// 0x006C4E86 `ReleasePullIn`): the pull-in sweeps from the centre to the behaviours' place first, and the
/// release sweeps after it from the camera's new final place.
#[test]
fn camera_rig_update_0x006c4c60_the_release_sweeps_from_the_new_place() {
    let stage = Stage::with_scene();
    let mut rig = orbit_rig();
    rig.set_collision_mode(CollisionMode::Close, false);
    rig.pull_in = 2.0;
    rig.release_speed = 5.0;
    rig.update_around(DT, &stage.around());
    let asked = stage.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    let Asked::Sweep { from, to, .. } = asked[0] else {
        panic!("{asked:?}");
    };
    assert_eq!((from, to), (CENTRE, point(rig.blended)), "the pull-in first");
    let Asked::Sweep { from, .. } = asked[1] else {
        panic!("{asked:?}");
    };
    assert_eq!(from, point(rig.place), "then the release, from the final place");
}

/// `CameraRig::Update` (0x006C4E8B..0x006C4E97) zeroes the frame's yaw and pitch rates at its end: a rate is
/// spent in the frame it was handed in, and the next frame's lag only dies away.
#[test]
fn camera_rig_update_0x006c4c60_zeroes_the_input_rates() {
    let mut rig = orbit_rig();
    rig.set_input(false, 1.0, 0.5);
    rig.update_blends(SHORT);
    assert_eq!((rig.yaw_rate, rig.pitch_rate), (0.0, 0.0));
    let speed = rig.orbit().unwrap().yaw_speed;
    assert!(close_to(speed, 60.0 * SHORT), "{speed}");
    rig.update_blends(SHORT);
    let after = rig.orbit().unwrap().yaw_speed;
    assert!(close_to(after, speed - 20.0 * speed * SHORT), "{after}");
}

/// `CameraRig::Update`'s switch on the collision mode (0x006C4DE9..0x006C4E06): mode 1 sweeps the pull-in's
/// capsule, mode 3 asks the tactical view's sphere, modes 0 and 2 ask the scene nothing.
#[test]
fn camera_rig_update_0x006c4c60_runs_the_collision_of_its_mode() {
    for (mode, sweeps, spheres) in [
        (CollisionMode::Close, 1, 0),
        (CollisionMode::Tactical, 0, 1),
        (CollisionMode::Band, 0, 0),
        (CollisionMode::Off, 0, 0),
    ] {
        let stage = Stage::with_scene();
        let mut rig = orbit_rig();
        rig.set_collision_mode(mode, false);
        rig.update_around(DT, &stage.around());
        let asked = stage.asked();
        let swept = asked.iter().filter(|a| matches!(a, Asked::Sweep { .. })).count();
        let sphered = asked.iter().filter(|a| matches!(a, Asked::Sphere { .. })).count();
        assert_eq!(
            (swept, sphered, asked.len()),
            (sweeps, spheres, sweeps + spheres),
            "{mode:?}"
        );
    }
    assert_eq!(
        [
            CollisionMode::Off as i32,
            CollisionMode::Close as i32,
            CollisionMode::Band as i32,
            CollisionMode::Tactical as i32
        ],
        [0, 1, 2, 3]
    );
}

/// `UpdateTacticalCollision` (0x006C3180), mode 3's: a 0.25 m sphere under 0x1024 at the place the behaviours
/// wrote; where it meets the level the update answers that the controller is to be flagged
/// (`FlagControllerBlocked` 0x006C2930), and a clear place, a world with no scene or another mode answer no.
#[test]
fn update_tactical_collision_0x006c3180_flags_a_place_in_the_level() {
    let frame = |mode: CollisionMode, stage: &Stage| {
        let mut rig = orbit_rig();
        rig.set_collision_mode(mode, false);
        let blocked = rig.update_around(DT, &stage.around());
        (blocked, point(rig.blended))
    };
    let mut solid = Stage::with_scene();
    solid.scene_mut().sphere_blocked_from = Some(0.0);
    let (blocked, raw) = frame(CollisionMode::Tactical, &solid);
    assert!(blocked);
    assert_eq!(
        solid.asked(),
        vec![Asked::Sphere {
            at: raw,
            radius: PULL_RADIUS,
            mask: PULL_MASK
        }]
    );
    assert!(!frame(CollisionMode::Tactical, &Stage::with_scene()).0, "a clear place");
    assert!(!frame(CollisionMode::Tactical, &Stage::default()).0, "no scene");
    let mut rooms = Stage::with_scene();
    rooms.scene_mut().sphere_blocked_from = Some(0.0);
    assert!(!frame(CollisionMode::Off, &rooms).0, "mode 0 asks nothing");
    assert!(rooms.asked().is_empty());
}

/// `CameraRig::Update`'s dispatch (0x006C4CE0..0x006C4DD0): in one update each record steps by its own kind,
/// and a kind with no updater stays in the list and does nothing.
#[test]
fn camera_rig_update_0x006c4c60_dispatches_each_record_by_its_kind() {
    /// Fixture: a kind past the six the rig has, and a key of its own.
    const NO_SUCH_KIND: u32 = 6;
    const ITS_KEY: i32 = 9;
    let mut rig = CameraRig::default();
    rig.update_blends(0.0);
    assert!(rig.behaviours().is_empty());
    rig.add_behaviour(NO_SUCH_KIND, ITS_KEY);
    let before = rig.clone();
    rig.update_blends(DT);
    assert_eq!(rig.behaviours(), before.behaviours());
    assert_eq!(
        (rig.place, rig.orientation, rig.fov),
        (before.place, before.orientation, before.fov)
    );
    rig.release_all_behaviours();
    let focus = [-10.0, 0.0, 0.0, 0.0];
    rig.set_position([1.0, 0.0, 0.0, 0.0], 1.0, 0);
    rig.set_orientation(z_turn(90.0), 1.0, true);
    rig.set_fov(30.0, 1.0, 0);
    rig.start_look_at(5, [0.0; 4], Some(focus));
    assert_eq!(rig.behaviours().len(), 4);
    rig.update_blends(DT);
    // A tenth of each blend's second has gone.
    assert!(close_to(rig.place[0], 0.1), "{}", rig.place[0]);
    assert!((rig.fov - 57.0).abs() < 1e-4, "{}", rig.fov);
    let turned = rig.behaviours().iter().find_map(|b| match b.data {
        Data::Rotation { progress, .. } => Some(progress),
        _ => None,
    });
    assert!(turned.is_some_and(|progress| close_to(progress, 0.1)), "{turned:?}");
    // The look-at, later in the list, has the last word on the orientation.
    let aim = Vec3::new(focus[0] - rig.blended[0], 0.0, 0.0);
    assert!(same_turn(rig.orientation, looking_along(aim)), "{:?}", rig.orientation);
    assert_eq!(rig.behaviours().len(), 4);
}

/// `CameraRig::Update` (0x006C4D9B..0x006C4DC6) takes a record that ends out of the list and goes on with the
/// ones after it, which still run every substep: the seven substeps of 0.1 s sum to a tenth of a second's
/// blend.
#[test]
fn camera_rig_update_0x006c4c60_removes_a_finished_record_and_goes_on() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 0.0, 0.0, 0.0], 0.001, 0);
    rig.set_fov(30.0, 1.0, 0);
    rig.update_blends(DT);
    assert!(!rig.is_position_blending());
    assert_eq!(rig.place[0], 1.0);
    assert!((rig.fov - 57.0).abs() < 1e-4, "{}", rig.fov);
}
