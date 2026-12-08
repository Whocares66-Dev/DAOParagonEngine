use super::*;

/// `ReleasePullIn` (0x006C35A0): a pull above 1e-6 lets out by min(speed, 15) x dt, never under 0, and the
/// speed grows by 10 a second, 30 times that in mode 2 alone; a let-out that changes nothing still grows the
/// speed.
#[test]
fn release_pull_in_0x006c35a0_lets_the_pull_out_and_grows_the_speed_by_its_mode() {
    use CollisionMode::{Band, Close, Off, Tactical};
    for (row, (pull, speed, mode, out, grown)) in [
        // By the speed.
        (2.0, 5.0, Close, 2.0 - 5.0 * DT, 5.0 + RELEASE_GAIN * DT),
        // By the top speed at most.
        (2.0, 100.0, Close, 2.0 - RELEASE_MAX * DT, 100.0 + RELEASE_GAIN * DT),
        // Never under 0.
        (1.0, 50.0, Close, 0.0, 50.0 + RELEASE_GAIN * DT),
        // Mode 3.
        (2.0, 5.0, Tactical, 2.0 - 5.0 * DT, 5.0 + RELEASE_GAIN * DT),
        // Mode 0.
        (2.0, 5.0, Off, 2.0 - 5.0 * DT, 5.0 + RELEASE_GAIN * DT),
        // Mode 2.
        (2.0, 5.0, Band, 2.0 - 5.0 * DT, 5.0 + RELEASE_BAND * RELEASE_GAIN * DT),
        // From rest.
        (2.0, 0.0, Close, 2.0, RELEASE_GAIN * DT),
    ]
    .into_iter()
    .enumerate()
    {
        let mut rig = pulled(pull, speed);
        rig.set_collision_mode(mode, false);
        rig.release_pull_in(DT, &Around::nothing());
        assert!(
            close_to(rig.pull_in, out) && close_to(rig.release_speed, grown),
            "row {row}: {} {}",
            rig.pull_in,
            rig.release_speed
        );
    }
    assert_eq!((RELEASE_MAX, RELEASE_GAIN, RELEASE_BAND), (15.0, 10.0, 30.0));
}

/// `ReleasePullIn`'s sweep (0x006C3618..0x006C3660), mode 1's alone and only where the let-out changes the
/// pull: a 0.25 m capsule under 0x1024 from the final place to the behaviours' place plus the way times the
/// let-out pull; a hit zeroes the speed and keeps the pull.
#[test]
fn release_pull_in_0x006c35a0_sweeps_the_way_out_in_the_close_view() {
    let way = (CENTRE - RAW).normalized();
    let released = |mode: CollisionMode, speed: f32, solid: bool| {
        let mut stage = Stage::with_scene();
        stage.scene_mut().sweep = solid.then_some(RAW);
        let mut rig = pulled(2.0, speed);
        rig.place = lanes(RAW + way * 2.0);
        rig.set_collision_mode(mode, false);
        rig.release_pull_in(DT, &stage.around());
        (rig.pull_in, rig.release_speed, stage.asked())
    };
    let (pull, _, asked) = released(CollisionMode::Close, 5.0, false);
    assert!(close_to(pull, 2.0 - 5.0 * DT));
    assert_eq!(asked.len(), 1);
    let Asked::Sweep { from, to, radius, mask } = asked[0] else {
        panic!("{asked:?}");
    };
    assert_eq!((from, radius, mask), (RAW + way * 2.0, PULL_RADIUS, PULL_MASK));
    assert!(near_point(to, RAW + way * (2.0 - 5.0 * DT)), "{to:?}");
    let (pull, speed, _) = released(CollisionMode::Close, 5.0, true);
    assert_eq!((pull, speed), (2.0, 0.0), "a hit holds the pull");
    for mode in [CollisionMode::Band, CollisionMode::Tactical, CollisionMode::Off] {
        let (pull, _, asked) = released(mode, 5.0, true);
        assert!(asked.is_empty() && close_to(pull, 2.0 - 5.0 * DT), "{mode:?}");
    }
    let (pull, speed, asked) = released(CollisionMode::Close, 0.0, true);
    assert!(asked.is_empty(), "a let-out of nothing sweeps nothing");
    assert!(pull == 2.0 && close_to(speed, RELEASE_GAIN * DT));
}

/// `ReleasePullIn` (0x006C35A0): nothing moves while the release is not allowed (+0x3C, 0x006C35AC); a pull at
/// or under 1e-6 is cleared with its speed (`ClearPullIn` 0x006C2350).
#[test]
fn release_pull_in_0x006c35a0_is_held_by_the_controller_and_clears_a_pull_of_nothing() {
    let mut rig = pulled(2.0, 5.0);
    rig.set_collision_mode(CollisionMode::Close, false);
    rig.set_release_allowed(false);
    let stage = Stage::with_scene();
    rig.release_pull_in(DT, &stage.around());
    assert_eq!((rig.pull_in, rig.release_speed), (2.0, 5.0));
    assert!(stage.asked().is_empty());
    for pull in [PULL_EPSILON, 1e-7, 0.0] {
        let mut rig = pulled(pull, 5.0);
        rig.release_pull_in(DT, &Around::nothing());
        assert_eq!((rig.pull_in, rig.release_speed), (0.0, 0.0), "pull {pull}");
    }
}

/// The scene's side of a hit handed to `ApplyPullInHit` with [`CENTRE`] as the orbit's centre.
fn apply_hit(rig: &mut CameraRig, stage: &Stage, hit: Vec3, dt: f32) {
    rig.apply_pull_in_hit(hit, CENTRE, dt, stage.scene.as_ref().expect("a stage with a scene"));
}

/// `ApplyPullInHit` (0x006C32C0): the pull wanted is the distance from the behaviours' place to the hit, at
/// most the distance to the centre less 0.25, never under 0; a want at, under or within 1e-6 of the pull is
/// taken at once.
#[test]
fn apply_pull_in_hit_0x006c32c0_wants_the_hits_distance_capped_short_of_the_centre() {
    let stage = Stage::with_scene();
    for (row, (raw, hit, pull, want)) in [
        // The hit's distance.
        (RAW, Vec3::new(0.0, 7.0, 0.0), 9.9, 3.0),
        // Short of the centre.
        (RAW, Vec3::new(0.0, -5.0, 0.0), 12.0, 10.0 - PULL_RADIUS),
        // Never under 0.
        (Vec3::new(0.0, 0.1, 0.0), Vec3::new(0.0, 0.05, 0.0), 0.5, 0.0),
        // A pull further in.
        (RAW, Vec3::new(0.0, 7.0, 0.0), 5.0, 3.0),
        // A pull on the want.
        (RAW, Vec3::new(0.0, 7.0, 0.0), 3.0, 3.0),
        // A pull within the least gap.
        (RAW, Vec3::new(0.0, 7.0, 0.0), 2.999_999_5, 3.0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut rig = pulled(pull, 0.0);
        rig.blended = lanes(raw);
        rig.place = lanes(raw);
        apply_hit(&mut rig, &stage, hit, SHORT);
        assert_eq!(rig.pull_in, want, "row {row}");
    }
    assert!(stage.asked().is_empty(), "no ray where the want is taken at once");
}

/// `ApplyPullInHit`'s back-move test (0x006C33F5..0x006C3478): where taking the want would move the camera from
/// its final place against the way it looks, nothing changes; a move along the look, or one of under 1e-6
/// squared, goes on (here to the 15 m/s approach, the release's speed zeroed).
#[test]
fn apply_pull_in_hit_0x006c32c0_a_move_back_against_the_look_changes_nothing() {
    let stage = Stage::with_scene();
    let hit = Vec3::new(0.0, 7.0, 0.0);
    for (row, (place, pull, release)) in [
        // Behind the camera.
        (Vec3::new(0.0, 5.0, 0.0), 1.0, 7.0),
        // Ahead of it.
        (Vec3::new(0.0, 8.0, 0.0), 1.0 + PULL_IN * DT, 0.0),
        // No move to speak of.
        (Vec3::new(0.0, 6.9995, 0.0), 1.0 + PULL_IN * DT, 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut rig = pulled(1.0, 7.0);
        rig.place = lanes(place);
        apply_hit(&mut rig, &stage, hit, DT);
        assert_eq!((rig.pull_in, rig.release_speed), (pull, release), "row {row}");
    }
}

/// `ApplyPullInHit`'s ray (0x006C3574, `World::IsRayClear` 0x00648DA0): asked once, under 0x1024, from the
/// behaviours' place moved toward the centre by the pull as just eased to the centre; and every path that sets
/// the pull zeroes the release's speed.
#[test]
fn apply_pull_in_hit_0x006c32c0_asks_the_ray_from_the_eased_place_and_zeroes_the_release() {
    let stage = Stage::with_scene();
    let hit = Vec3::new(0.0, 7.0, 0.0);
    let mut rig = pulled(0.0, 7.0);
    apply_hit(&mut rig, &stage, hit, DT);
    assert_eq!((rig.pull_in, rig.release_speed), (PULL_IN * DT, 0.0));
    let asked = stage.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let Asked::Ray { from, to, mask } = asked[0] else {
        panic!("{asked:?}");
    };
    assert!(near_point(from, Vec3::new(0.0, RAW.y - PULL_IN * DT, 0.0)), "{from:?}");
    assert_eq!((to, mask), (CENTRE, PULL_MASK));
    assert_eq!(PULL_IN, 15.0);
    for (pull, blocked) in [(0.0, true), (5.0, false)] {
        let mut stage = Stage::with_scene();
        stage.scene_mut().ray_blocked = blocked;
        let mut rig = pulled(pull, 7.0);
        apply_hit(&mut rig, &stage, hit, DT);
        assert_eq!(
            (rig.pull_in, rig.release_speed),
            (3.0, 0.0),
            "from {pull}, blocked {blocked}"
        );
    }
}

/// `UpdatePullIn` (0x006C3710): one capsule of 0.25 m under 0x1024 swept from the orbit's centre
/// (`GetBehaviourCentre` 0x006C2950) to the place the behaviours wrote (`World::SweepCapsuleNearest`
/// 0x006490B0); a sweep that touches nothing, or a world with no scene, leaves the pull and its speed.
#[test]
fn update_pull_in_0x006c3710_sweeps_from_the_centre_to_the_place() {
    let stage = Stage::with_scene();
    let mut rig = pulled(2.0, 7.0);
    rig.update_pull_in(DT, &stage.around());
    assert_eq!(
        stage.asked(),
        vec![Asked::Sweep {
            from: CENTRE,
            to: RAW,
            radius: PULL_RADIUS,
            mask: PULL_MASK
        }]
    );
    assert_eq!((rig.pull_in, rig.release_speed), (2.0, 7.0));
    rig.update_pull_in(DT, &Around::nothing());
    assert_eq!((rig.pull_in, rig.release_speed), (2.0, 7.0));
    assert_eq!((PULL_RADIUS, PULL_MASK), (0.25, 0x1024));
}

/// `IsSphereClear` (0x006C28B0): one sphere at the place given under 0x1024, of 0.25 m or, wide, ten times that
/// (10.0 at 0x00C038F0); clear where it meets nothing (`World::OverlapSphereNearest` 0x006493E0), and in a
/// world with no scene.
#[test]
fn is_sphere_clear_0x006c28b0_asks_a_quarter_metre_sphere_or_ten_times_it_under_0x1024() {
    let at = Vec3::new(1.0, 2.0, 20.0);
    for (wide, radius) in [(false, 0.25), (true, 2.5)] {
        let stage = Stage::with_scene();
        assert!(CameraRig::is_sphere_clear(&stage.around(), at, wide));
        assert_eq!(
            stage.asked(),
            vec![Asked::Sphere {
                at,
                radius,
                mask: 0x1024
            }]
        );
        let mut solid = Stage::with_scene();
        solid.scene_mut().sphere_blocked_from = Some(0.0);
        assert!(!CameraRig::is_sphere_clear(&solid.around(), at, wide));
        assert!(CameraRig::is_sphere_clear(&Around::nothing(), at, wide));
    }
}

/// `GetBehaviourCentre` (0x006C2950) and `GetOrbitCentre` (0x006C31A0): the orbited object's place where its id
/// finds one, else the record's focus; plus the pivot's offset. With no orbit record, the zero vector.
#[test]
fn get_behaviour_centre_0x006c2950_is_the_object_or_the_focus_plus_the_offset() {
    /// Fixture: an object's id and its place.
    const OBJECT: u32 = 7;
    const OBJECT_AT: [f32; 4] = [10.0, 0.0, 0.0, 0.0];
    let (focus, offset) = (Vec3::new(3.0, -4.0, 2.0), Vec3::new(0.0, 0.0, 1.5));
    let mut rig = CameraRig::default();
    assert_eq!(rig.orbit_centre(&Around::nothing()), Vec3::ZERO);
    rig.start_orbit(OBJECT, offset, CLOSE_RADIUS, FAR_RADIUS, CLOSE_PITCH, Some(focus));
    assert_eq!(rig.orbit_centre(&Around::nothing()), focus + offset);
    let found = Around {
        scene: None,
        find: &|id| (id == OBJECT).then_some(OBJECT_AT),
    };
    assert_eq!(rig.orbit_centre(&found), point(OBJECT_AT) + offset);
}

/// `GetOrbitPlace` (0x006C3270): the centre plus `OrbitFarOffset` (0x006C29D0), the far radius at the measured
/// yaw and the pitch kept: the same place whatever the zoom, and not moved by the player's tilt, which changes
/// the orbit record's live pitch alone.
#[test]
fn get_orbit_place_0x006c3270_is_at_the_far_radius_and_the_pitch_kept() {
    let centre = Vec3::new(1.0, 2.0, 3.0);
    let rig_at = |zoom: f32| {
        let mut rig = CameraRig::default();
        rig.set_yaw(0.3);
        rig.set_pitch(1.0);
        rig.start_orbit(
            NO_OBJECT,
            Vec3::ZERO,
            CLOSE_RADIUS,
            FAR_RADIUS,
            CLOSE_PITCH,
            Some(centre),
        );
        rig.zoom = zoom;
        rig
    };
    let far = centre + from_spherical(FAR_RADIUS, 0.3, 1.0);
    for zoom in [1.0, 0.5, 0.0] {
        let place = rig_at(zoom).orbit_place(&Around::nothing());
        assert!(near_point(place, far), "zoom {zoom}: {place:?}");
    }
    let mut rig = rig_at(1.0);
    for _ in 0..10 {
        rig.set_input(false, 0.0, 0.5);
        rig.update_blends(SHORT);
    }
    assert!(rig.orbit().unwrap().pitch > 1.01, "the tilt moved the live pitch");
    let place = rig.orbit_place(&Around::nothing());
    assert!((place - far).length() < 1e-4, "{place:?}");
    assert_eq!(FAR_RADIUS, 20.0);
}

/// `SetPitch` (0x006C2BC0) writes the orbit record's live pitch, the rig's measured pitch and the pitch kept
/// (+0x50), which is the far pitch `GetOrbitPlace` (0x006C3270) reads; with no orbit record, the rig's two
/// alone.
#[test]
fn set_pitch_0x006c2bc0_sets_the_live_the_measured_and_the_kept_pitch() {
    let centre = Vec3::new(5.0, 6.0, 0.0);
    let mut rig = CameraRig::default();
    rig.set_pitch(0.4);
    assert_eq!((rig.measured_pitch(), rig.pitch_kept), (0.4, 0.4));
    rig.set_yaw(1.2);
    rig.start_orbit(
        NO_OBJECT,
        Vec3::ZERO,
        CLOSE_RADIUS,
        FAR_RADIUS,
        CLOSE_PITCH,
        Some(centre),
    );
    rig.set_pitch(0.9);
    assert_eq!(
        (rig.orbit().unwrap().pitch, rig.measured_pitch(), rig.pitch_kept),
        (0.9, 0.9, 0.9)
    );
    let place = rig.orbit_place(&Around::nothing());
    assert!(
        near_point(place, centre + from_spherical(FAR_RADIUS, 1.2, 0.9)),
        "{place:?}"
    );
}

/// `CCObject::ApplyCameraShake` (0x00695FE0): a float the effect has not is 0.0 (`CDataArrays::GetFloat`
/// 0x00A5A250, the `FLDZ` at 0x00A5A279), so a shake of fewer than four floats has zero for the rest.
#[test]
fn apply_camera_shake_0x00695fe0_a_missing_float_is_0() {
    let (mut one, mut expected) = (CameraShake::default(), CameraShake::default());
    assert!(one.apply_camera_shake_params(1000, &[2.0]));
    assert!(expected.start([2.0, 0.0], [0.0, 0.0], 1.0));
    assert_eq!(one, expected);
    let (mut none, mut zeros) = (CameraShake::default(), CameraShake::default());
    assert!(none.apply_camera_shake_params(1000, &[]));
    assert!(zeros.start([0.0, 0.0], [0.0, 0.0], 1.0));
    assert_eq!(none, zeros);
}

/// `CCObject::ApplyCameraShake` (0x00695FE0) answers `CameraRig::StartShake` (0x006C2390): refused, and nothing
/// changed, while a shake runs; taken once it is over.
#[test]
fn apply_camera_shake_0x00695fe0_is_refused_while_a_shake_runs() {
    let mut shake = CameraShake::default();
    assert!(shake.apply_camera_shake_params(500, &[1.0, 1.0, 1.0, 1.0]));
    shake.update(DT);
    let before = shake;
    assert!(!shake.apply_camera_shake_params(2000, &[7.0, 7.0, 7.0, 7.0]));
    assert_eq!(shake, before);
    for _ in 0..5 {
        shake.update(DT);
    }
    assert!(!shake.running());
    assert!(shake.apply_camera_shake_params(2000, &[7.0, 7.0, 7.0, 7.0]));
    assert!(shake.running());
}

/// `CameraRig::StartShake` (0x006C2390) writes the frequencies, the amplitudes, the length and the time, not
/// the offset (+0x20): a shake taken after another starts with that one's last offset until its first update.
#[test]
fn a_start_leaves_the_offset_as_it_was() {
    let mut shake = CameraShake::default();
    assert!(shake.start([0.0, 0.0], [0.0, 1.0], 0.2));
    shake.update(DT);
    shake.update(DT);
    let last = shake.offset();
    assert!(!shake.running());
    assert!((last.y - 0.5).abs() < 1e-6, "{last:?}");
    assert!(shake.start([3.0, 3.0], [5.0, 5.0], 1.0));
    assert_eq!(shake.offset(), last);
}

/// The rig's update with no scene, the look-at finding objects by `find`.
fn update_finding(rig: &mut CameraRig, dt: f32, find: &dyn Fn(u32) -> Option<[f32; 4]>) {
    rig.update_around(dt, &Around { scene: None, find });
}

/// `UpdateLookAt` (0x006C3010, the turn at 0x006C309E): the rig is turned to look from the place the behaviours
/// wrote to the object's place plus the record's offset (yaw the bearing, pitch the elevation, no roll), and
/// the record stays. An object at -x is a quarter turn about z; one straight above is pitched a quarter turn.
#[test]
fn camera_rig_update_look_at_0x006c3010_turns_the_rig_to_the_object() {
    /// Fixture: the object looked at.
    const OBJECT: u32 = 5;
    let mut rig = CameraRig::default();
    rig.start_look_at(OBJECT, [0.0; 4], None);
    update_finding(&mut rig, SHORT, &|id| (id == OBJECT).then_some([-10.0, 0.0, 0.0, 0.0]));
    assert!(same_turn(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
    update_finding(&mut rig, SHORT, &|id| (id == OBJECT).then_some([0.0, 0.0, 10.0, 0.0]));
    assert!(
        same_turn(rig.orientation, Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0)),
        "{:?}",
        rig.orientation
    );
    assert!(rig.has_look_at());
    // The offset is added to the object's place.
    rig.start_look_at(OBJECT, [-10.0, 0.0, -10.0, 0.0], None);
    update_finding(&mut rig, SHORT, &|id| (id == OBJECT).then_some([0.0, 0.0, 10.0, 0.0]));
    assert!(same_turn(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
}

/// `UpdateLookAt` (0x006C3027): an id that finds no object looks at the record's focus; a way of no length
/// looks along +x (`Vector3::Normalized` 0x00451A30), a quarter turn back from the +y an unturned rig looks
/// along.
#[test]
fn camera_rig_update_look_at_0x006c3010_without_an_object_uses_the_focus() {
    let mut rig = CameraRig::default();
    rig.start_look_at(5, [0.0; 4], Some([0.0, -10.0, 0.0, 0.0]));
    rig.update_blends(SHORT);
    assert!(same_turn(rig.orientation, z_turn(180.0)), "{:?}", rig.orientation);
    rig.start_look_at(5, [0.0; 4], Some([0.0; 4]));
    rig.update_blends(SHORT);
    assert!(same_turn(rig.orientation, z_turn(-90.0)), "{:?}", rig.orientation);
}

/// `UpdateLookAt` (0x006C3010) aims from the place the behaviours wrote in this substep (the position's record,
/// key 0, steps before the look-at, key 1), not from the final place of the frame before.
#[test]
fn camera_rig_update_look_at_0x006c3010_aims_from_the_blended_place() {
    let mut rig = CameraRig::default();
    rig.set_position([20.0, 0.0, 0.0, 0.0], SHORT, 0);
    rig.start_look_at(NO_OBJECT, [0.0; 4], Some([10.0, 0.0, 0.0, 0.0]));
    rig.update_blends(SHORT);
    // From (20, 0, 0) the focus is at -x; from the origin it would be at +x.
    assert_eq!(rig.blended, [20.0, 0.0, 0.0, 0.0]);
    assert!(same_turn(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
}
