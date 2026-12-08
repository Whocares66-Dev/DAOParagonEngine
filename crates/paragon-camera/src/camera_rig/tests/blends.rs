use super::*;

/// The rotation record `SetOrientation` (0x006C4EC0) filled: (to, from, rate, angle, progress, in_seconds).
fn rotation(rig: &CameraRig) -> (Quat, Quat, f32, f32, f32, bool) {
    match rig.find_behaviour(ROTATION_BLEND, POSITION_KEY).map(|b| b.data) {
        Some(Data::Rotation {
            to,
            from,
            rate,
            angle,
            progress,
            in_seconds,
        }) => (to, from, rate, angle, progress, in_seconds),
        other => panic!("no rotation blend: {other:?}"),
    }
}

/// 0x006C4ECA: `AddBehaviour(1, 0)`. The rotation blend takes the place of an earlier rotation blend under key 0
/// (mask 2 meets mask 2, 0x00B107D0), but not of the position blend (mask 1): it goes in before it and both stand.
#[test]
fn set_orientation_0x006c4ec0_puts_one_rotation_record_under_key_0() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 2.0, 3.0, 0.0], 2.0, 0);
    assert!(rig.is_position_blending());
    rig.set_orientation(Quat::from_rotation_z(1.0), 2.0, true);
    rig.set_orientation(Quat::from_rotation_z(0.5), 3.0, true);
    assert_eq!(
        kinds_and_keys(&rig),
        [(ROTATION_BLEND, POSITION_KEY), (POSITION_BLEND, POSITION_KEY)]
    );
    assert_eq!(rotation(&rig).0, Quat::from_rotation_z(0.5));
    assert!(rig.is_position_blending());
}

/// 0x006C4EFA..0x006C4F13 and 0x006C4F9E..0x006C4FBF: the end is the given orientation, the start the rig's own at
/// the call.
#[test]
fn set_orientation_0x006c4ec0_blends_from_the_present_orientation_to_the_given_one() {
    let mut rig = CameraRig {
        orientation: Quat::from_rotation_z(0.3),
        ..CameraRig::default()
    };
    rig.set_orientation(Quat::from_rotation_z(1.2), 2.0, true);
    let (to, from, ..) = rotation(&rig);
    assert_eq!(to, Quat::from_rotation_z(1.2));
    assert_eq!(from, Quat::from_rotation_z(0.3));
}

/// 0x006C4F3F, 0x006C4F71: the record keeps the rate and whether it is seconds.
#[test]
fn set_orientation_0x006c4ec0_keeps_the_rate_and_its_unit() {
    let mut rig = CameraRig::default();
    rig.set_orientation(Quat::from_rotation_z(1.0), 2.5, true);
    let (_, _, rate, _, _, in_seconds) = rotation(&rig);
    assert_eq!((rate, in_seconds), (2.5, true));
    rig.set_orientation(Quat::from_rotation_z(1.0), 40.0, false);
    let (_, _, rate, _, _, in_seconds) = rotation(&rig);
    assert_eq!((rate, in_seconds), (40.0, false));
}

/// 0x006C4FC2..0x006C4FD5: a rate of 0 updates the rig by 0 seconds, which ends the blend on the target, in either
/// unit and over a turn under way.
#[test]
fn set_orientation_0x006c4ec0_with_rate_0_turns_at_once() {
    for in_seconds in [true, false] {
        let mut rig = CameraRig::default();
        rig.set_orientation(Quat::from_rotation_z(2.0), 1.0, true);
        rig.update_blends(0.1);
        rig.set_orientation(Quat::from_rotation_z(0.7), 0.0, in_seconds);
        assert_eq!(rig.orientation, Quat::from_rotation_z(0.7));
        assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        assert!(rig.behaviours().is_empty());
    }
}

/// 0x006C500B: with a rate the progress starts at 0, and the call itself does not turn the camera.
#[test]
fn set_orientation_0x006c4ec0_with_a_rate_starts_at_progress_0_and_does_not_turn() {
    for in_seconds in [true, false] {
        let start = Quat::from_rotation_z(0.2);
        let mut rig = CameraRig {
            orientation: start,
            ..CameraRig::default()
        };
        rig.set_orientation(Quat::from_rotation_z(1.5), 30.0, in_seconds);
        assert_eq!(rotation(&rig).4, 0.0);
        assert_eq!(rig.orientation, start);
    }
}

/// 0x006C5011/0x006C5015: in seconds the angle is 0 and the blend takes `rate` seconds.
#[test]
fn set_orientation_0x006c4ec0_in_seconds_has_no_angle_and_takes_the_rate() {
    let mut rig = CameraRig::default();
    let to = Quat::from_rotation_z(1.0);
    rig.set_orientation(to, 0.5, true);
    assert_eq!(rotation(&rig).3, 0.0);
    for _ in 0..45 {
        rig.update_blends(0.01);
    }
    assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    for _ in 0..10 {
        rig.update_blends(0.01);
    }
    assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    assert_eq!(rig.orientation, to);
}

/// 0x006C5019..0x006C5055: in degrees a second the angle is acos(dot4(from, to)) x 57.295826 (the double at
/// 0x00AF0E50).
#[test]
fn set_orientation_0x006c4ec0_in_degrees_measures_the_angle_by_the_dot() {
    let from = Quat::from_rotation_z(0.4);
    let to = Quat::from_rotation_z(1.4);
    let mut rig = CameraRig {
        orientation: from,
        ..CameraRig::default()
    };
    rig.set_orientation(to, 10.0, false);
    let angle = rotation(&rig).3;
    assert_eq!(angle, from.dot(to).min(1.0).acos() * 57.295_826);
    // The dot of two unit quaternions a turn of 1 rad apart is cos 0.5.
    assert!((angle - 0.5 * 57.295_826).abs() < 1e-3, "{angle}");
}

/// 0x006C501E..0x006C502C: a dot of 1 or more is taken as 1, so the same orientation is an angle of 0 (not a NaN);
/// the blend's first step (rate x dt / 0) then ends it on the target.
#[test]
fn set_orientation_0x006c4ec0_in_degrees_to_the_same_orientation_has_angle_0() {
    let mut rig = CameraRig::default();
    rig.set_orientation(Quat::IDENTITY, 10.0, false);
    assert_eq!(rotation(&rig).3, 0.0);
    rig.update_blends(0.01);
    assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    assert_eq!(rig.orientation, Quat::IDENTITY);
}

/// A rig holding one scalar blend (kind 5, key 3) of the field of view, filled by hand: from, to, progress,
/// duration, ease.
fn scalar_rig(from: f32, to: f32, progress: f32, duration: f32, ease: u32) -> CameraRig {
    CameraRig {
        fov: from,
        behaviours: vec![Behaviour {
            kind: SCALAR_BLEND,
            key: FOV_KEY,
            data: Data::Scalar {
                from,
                to,
                progress,
                duration,
                ease,
            },
        }],
        ..CameraRig::default()
    }
}

/// The scalar blend's progress (+0x80), none when the record is gone.
fn scalar_progress(rig: &CameraRig) -> Option<f32> {
    fov_record(rig).map(|record| record.2)
}

/// 0x006C2228..0x006C2243: for an ease kind of 3 or less the step adds dt / duration to the progress (one step of
/// 0.01 s, under the 0.015 s substep); for 4 or more the progress is left where it is.
#[test]
fn update_scalar_blend_0x006c2220_advances_the_progress_only_below_ease_4() {
    for ease in [0, 1, 2, 3] {
        let mut rig = scalar_rig(60.0, 30.0, 0.25, 2.0, ease);
        rig.update_blends(0.01);
        assert_eq!(scalar_progress(&rig), Some(0.25 + 0.01 / 2.0), "ease {ease}");
    }
    for ease in [4, 5, 9] {
        let mut rig = scalar_rig(60.0, 30.0, 0.25, 2.0, ease);
        rig.update_blends(0.01);
        assert_eq!(scalar_progress(&rig), Some(0.25), "ease {ease}");
        assert_eq!(rig.fov, 60.0 + (30.0 - 60.0) * 0.25, "ease {ease}");
    }
}

/// 0x006C2249..0x006C2256 to 0x006C2307: a duration of 0 ends the blend on its end value whatever the progress,
/// even a NaN one (0 / 0 with no time passing), and the record is taken out of the list.
#[test]
fn update_scalar_blend_0x006c2220_with_duration_0_ends_on_the_end_value() {
    let mut rig = scalar_rig(60.0, 30.0, 0.1, 0.0, 4);
    rig.update_blends(0.01);
    assert_eq!(rig.fov, 30.0);
    assert_eq!(scalar_progress(&rig), None);

    let mut rig = scalar_rig(60.0, 30.0, 0.0, 0.0, 0);
    rig.update_blends(0.0);
    assert_eq!(rig.fov, 30.0);
    assert_eq!(scalar_progress(&rig), None);
}

/// 0x006C225C..0x006C2269 to 0x006C2307: a progress of 1 or more, 1 itself included, ends the blend on the end
/// value and the record goes; just below 1 it stays.
#[test]
fn update_scalar_blend_0x006c2220_ends_at_progress_1_or_more() {
    // 0.5 + 0.01 / 0.02 is exactly 1.
    let mut rig = scalar_rig(60.0, 30.0, 0.5, 0.02, 0);
    rig.update_blends(0.01);
    assert_eq!(rig.fov, 30.0);
    assert_eq!(scalar_progress(&rig), None);

    for progress in [1.0, 1.5] {
        let mut rig = scalar_rig(60.0, 30.0, progress, 2.0, 4);
        rig.update_blends(0.01);
        assert_eq!(rig.fov, 30.0, "{progress}");
        assert_eq!(scalar_progress(&rig), None, "{progress}");
    }

    let mut rig = scalar_rig(60.0, 30.0, 0.999, 2.0, 4);
    rig.update_blends(0.01);
    assert_eq!(scalar_progress(&rig), Some(0.999));
    assert_eq!(rig.fov, 60.0 + (30.0 - 60.0) * 0.999);
}

/// 0x006C22E4..0x006C22FC: below 1 the field of view is (to - from) x eased + from and the blend goes on.
#[test]
fn update_scalar_blend_0x006c2220_below_1_sets_the_blended_value() {
    let mut rig = scalar_rig(60.0, 30.0, 0.5, 2.0, 4);
    rig.update_blends(0.01);
    assert_eq!(rig.fov, 45.0);
    assert!(rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
    // The start is the record's, not the field of view the rig holds.
    let mut rig = scalar_rig(20.0, 40.0, 0.25, 2.0, 4);
    rig.fov = 99.0;
    rig.update_blends(0.01);
    assert_eq!(rig.fov, 25.0);
}

/// 0x006C2275..0x006C22DD: the ease of the record's kind is applied to the advanced progress: 1 the sine table
/// (0x004EDF40), 2 the mean of the table and p, 3 twice (table(p / 2 + 0.5) - 0.5), any other kind p itself.
#[test]
fn update_scalar_blend_0x006c2220_eases_the_progress_by_its_kind() {
    let p: f32 = 0.25 + 0.01 / 2.0;
    let half = sine_ease_lookup(p * 0.5 + 0.5);
    for (ease, e) in [
        (0, p),
        (1, sine_ease_lookup(p)),
        (2, p * 0.5 + sine_ease_lookup(p) * 0.5),
        (3, (half - 0.5) + (half - 0.5)),
    ] {
        let mut rig = scalar_rig(60.0, 30.0, 0.25, 2.0, ease);
        rig.update_blends(0.01);
        let want = 60.0 + (30.0 - 60.0) * e;
        assert!((rig.fov - want).abs() < 1e-4, "ease {ease}: {} {want}", rig.fov);
        assert!(rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
    }
    // The kinds differ: at p = 0.255 the sine table is about 0.154, kind 3 about 0.39.
    let fovs: Vec<f32> = (0..4)
        .map(|ease| {
            let mut rig = scalar_rig(0.0, 1.0, 0.25, 2.0, ease);
            rig.update_blends(0.01);
            rig.fov
        })
        .collect();
    assert!(
        (fovs[1] - 0.154).abs() < 0.01 && (fovs[3] - 0.39).abs() < 0.01,
        "{fovs:?}"
    );
    assert!((fovs[2] - (fovs[0] + fovs[1]) / 2.0).abs() < 1e-6, "{fovs:?}");
}

/// 0x006C225C..0x006C2269: a NaN progress (a NaN duration: dt / NaN) is not 1 or more, so the blend goes on,
/// writing the NaN it computes, and its record stays.
#[test]
fn update_scalar_blend_0x006c2220_a_nan_progress_does_not_end_the_blend() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(30.0, f32::NAN, 0);
    for _ in 0..10 {
        rig.update_blends(0.1);
    }
    assert!(scalar_progress(&rig).unwrap().is_nan());
    assert!(rig.fov.is_nan());
    assert!(rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
}

/// A rig holding one position blend (kind 0, key 0), filled by hand: start, target, progress, duration, ease. The
/// rig's place is the start.
fn position_rig(start: [f32; 4], target: [f32; 4], progress: f32, duration: f32, ease: u32) -> CameraRig {
    CameraRig {
        place: start,
        blended: start,
        behaviours: vec![Behaviour {
            kind: POSITION_BLEND,
            key: POSITION_KEY,
            data: Data::Position {
                target,
                start,
                progress,
                duration,
                ease,
            },
        }],
        ..CameraRig::default()
    }
}

/// The position blend's progress (+0x80), none when the record is gone.
fn position_progress(rig: &CameraRig) -> Option<f32> {
    rig.is_position_blending().then(|| position_record(rig).2)
}

const START: [f32; 4] = [1.0, 2.0, 3.0, 0.0];
const TARGET: [f32; 4] = [5.0, -2.0, 7.0, 0.0];

/// 0x006C2590..0x006C25AA: for an ease kind of 3 or less the step adds dt / duration to the progress (one 0.01 s
/// step); for 4 or more the progress stays and the place is the lerp by it.
#[test]
fn update_position_blend_0x006c2580_advances_the_progress_only_below_ease_4() {
    for ease in [0, 1, 2, 3] {
        let mut rig = position_rig(START, TARGET, 0.25, 2.0, ease);
        rig.update_blends(0.01);
        assert_eq!(position_progress(&rig), Some(0.25 + 0.01 / 2.0), "ease {ease}");
    }
    for ease in [4, 5, 9] {
        let mut rig = position_rig(START, TARGET, 0.25, 2.0, ease);
        rig.update_blends(0.01);
        assert_eq!(position_progress(&rig), Some(0.25), "ease {ease}");
        assert_eq!(rig.blended[..3], [2.0, 1.0, 4.0], "ease {ease}");
    }
}

/// 0x006C25B0..0x006C25C5: a progress of 1 or more, 1 itself included, puts the blended place on the target and the
/// record goes; just below 1 it stays.
#[test]
fn update_position_blend_0x006c2580_ends_on_the_target_at_progress_1_or_more() {
    // 0.5 + 0.01 / 0.02 is exactly 1.
    let mut rig = position_rig(START, TARGET, 0.5, 0.02, 0);
    rig.update_blends(0.01);
    assert_eq!((rig.blended, rig.place), (TARGET, TARGET));
    assert_eq!(position_progress(&rig), None);
    assert!(!rig.is_position_blending());

    for progress in [1.0, 3.0] {
        let mut rig = position_rig(START, TARGET, progress, 2.0, 4);
        rig.update_blends(0.01);
        assert_eq!(rig.blended, TARGET, "{progress}");
        assert_eq!(position_progress(&rig), None, "{progress}");
    }

    let mut rig = position_rig(START, TARGET, 0.999, 2.0, 4);
    rig.update_blends(0.01);
    assert_eq!(position_progress(&rig), Some(0.999));
    assert_ne!(rig.blended, TARGET);
}

/// 0x006C2649..0x006C2669: below 1 the blended place is `Vector3::Lerp` (0x005B0DB0) of the record's start and
/// target, each lane (1 - t) a + t b in floats, and the blend goes on.
#[test]
fn update_position_blend_0x006c2580_below_1_lerps_start_to_target() {
    let mut rig = position_rig(START, TARGET, 0.5, 2.0, 4);
    rig.update_blends(0.01);
    assert_eq!(rig.blended[..3], [3.0, 0.0, 5.0]);
    assert_eq!(rig.place, rig.blended);
    assert!(rig.is_position_blending());
    // The form is (1 - t) a + t b, not a + (b - a) t.
    let (a, b, t) = (-19.5_f32, -19.75_f32, 0.3_f32);
    let mut rig = position_rig([a, 0.0, 0.0, 0.0], [b, 0.0, 0.0, 0.0], t, 2.0, 4);
    rig.update_blends(0.01);
    assert_eq!(rig.blended[0], (1.0 - t) * a + t * b);
    // The start is the record's, not the rig's place as it moves.
    let mut rig = position_rig(START, TARGET, 0.5, 2.0, 4);
    rig.place = [100.0, 100.0, 100.0, 0.0];
    rig.update_blends(0.01);
    assert_eq!(rig.blended[..3], [3.0, 0.0, 5.0]);
}

/// 0x006C25DA..0x006C2642: the advanced progress is eased by the record's kind: 1 the sine table (0x004EDF40), 2
/// the mean of the table and p, 3 twice (table(p / 2 + 0.5) - 0.5), any other p itself.
#[test]
fn update_position_blend_0x006c2580_eases_the_progress_by_its_kind() {
    let p: f32 = 0.25 + 0.01 / 2.0;
    let half = sine_ease_lookup(p * 0.5 + 0.5);
    for (ease, e) in [
        (0, p),
        (1, sine_ease_lookup(p)),
        (2, p * 0.5 + sine_ease_lookup(p) * 0.5),
        (3, (half - 0.5) + (half - 0.5)),
    ] {
        let mut rig = position_rig([0.0; 4], [1.0, 0.0, 0.0, 0.0], 0.25, 2.0, ease);
        rig.update_blends(0.01);
        assert_eq!(rig.blended[0], (1.0 - e) * 0.0 + e * 1.0, "ease {ease}");
        assert!(rig.is_position_blending());
    }
}

/// 0x006C25BD: a NaN progress (a NaN duration) is not 1 or more, so the blend goes on and its record stays; there
/// is no check of the duration, and a duration of 0 makes the progress infinite (dt / 0), which ends it on the
/// target.
#[test]
fn update_position_blend_0x006c2580_nan_goes_on_and_duration_0_ends() {
    let mut rig = position_rig(START, TARGET, 0.0, f32::NAN, 0);
    rig.update_blends(0.1);
    assert!(position_progress(&rig).unwrap().is_nan());
    assert!(rig.is_position_blending());

    let mut rig = position_rig(START, TARGET, 0.0, 0.0, 0);
    rig.update_blends(0.01);
    assert_eq!(rig.blended, TARGET);
    assert!(!rig.is_position_blending());
}

/// A rig holding one rotation blend (kind 1, key 0), filled by hand, its orientation the start.
fn rotation_rig(from: Quat, to: Quat, rate: f32, angle: f32, progress: f32, in_seconds: bool) -> CameraRig {
    CameraRig {
        orientation: from,
        behaviours: vec![Behaviour {
            kind: ROTATION_BLEND,
            key: POSITION_KEY,
            data: Data::Rotation {
                to,
                from,
                rate,
                angle,
                progress,
                in_seconds,
            },
        }],
        ..CameraRig::default()
    }
}

/// The rotation blend's progress (+0x88), none when the record is gone.
fn rotation_progress(rig: &CameraRig) -> Option<f32> {
    rig.has_behaviour(ROTATION_BLEND, POSITION_KEY).then(|| rotation(rig).4)
}

/// 0x006C26E0..0x006C271D: a rate of 0 ends the blend on the end orientation at once, whatever the progress; a NaN
/// rate is not 0 and goes on to the step.
#[test]
fn update_rotation_blend_0x006c2680_with_rate_0_ends_on_the_end() {
    let (from, to) = (Quat::from_rotation_z(0.2), Quat::from_rotation_z(1.2));
    for in_seconds in [true, false] {
        let mut rig = rotation_rig(from, to, 0.0, 30.0, 0.3, in_seconds);
        rig.update_blends(0.01);
        assert_eq!(rig.orientation, to);
        assert_eq!(rotation_progress(&rig), None);
    }
    let mut rig = rotation_rig(from, to, f32::NAN, 30.0, 0.3, true);
    rig.update_blends(0.01);
    assert!(rotation_progress(&rig).unwrap().is_nan());
}

/// 0x006C2729: in seconds (+0x90 nonzero) the step adds dt / rate to the progress.
#[test]
fn update_rotation_blend_0x006c2680_in_seconds_steps_by_dt_over_rate() {
    let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
    let mut rig = rotation_rig(from, to, 2.0, 50.0, 0.25, true);
    rig.update_blends(0.01);
    let p: f32 = 0.25 + 0.01 / 2.0;
    assert_eq!(rotation_progress(&rig), Some(p));
    assert_eq!(rig.orientation, from.slerp(to, sine_ease_lookup(p)));
}

/// 0x006C272F..0x006C2733: in degrees a second (+0x90 zero) the step adds rate x dt / angle to the progress.
#[test]
fn update_rotation_blend_0x006c2680_in_degrees_steps_by_rate_dt_over_angle() {
    let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
    let mut rig = rotation_rig(from, to, 30.0, 60.0, 0.25, false);
    rig.update_blends(0.01);
    let p: f32 = 0.25 + 30.0 * 0.01 / 60.0;
    assert_eq!(rotation_progress(&rig), Some(p));
    assert_eq!(rig.orientation, from.slerp(to, sine_ease_lookup(p)));
}

/// 0x006C274B..0x006C2754: a progress of 1 or more after the step, 1 itself included, ends the blend on the end
/// orientation; below 1 it goes on.
#[test]
fn update_rotation_blend_0x006c2680_ends_at_progress_1_or_more() {
    let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
    // 0.5 + 0.01 / 0.02 is exactly 1.
    let mut rig = rotation_rig(from, to, 0.02, 0.0, 0.5, true);
    rig.update_blends(0.01);
    assert_eq!(rig.orientation, to);
    assert_eq!(rotation_progress(&rig), None);

    let mut rig = rotation_rig(from, to, 2.0, 0.0, 1.5, true);
    rig.update_blends(0.01);
    assert_eq!(rig.orientation, to);
    assert_eq!(rotation_progress(&rig), None);

    let mut rig = rotation_rig(from, to, 2.0, 0.0, 0.9, true);
    rig.update_blends(0.01);
    assert_eq!(rotation_progress(&rig), Some(0.9 + 0.01 / 2.0));
    assert_ne!(rig.orientation, to);
}

/// 0x006C2756..0x006C27A0: below 1 the orientation is `Quaternion::Slerp` (0x004CBC10) from the record's start
/// (+0x70) to its end (+0x60) by the sine table (0x004EDF40) of the progress, never the progress itself, and from
/// the record's start rather than the rig's present orientation.
#[test]
fn update_rotation_blend_0x006c2680_slerps_by_the_sine_table() {
    let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
    let mut rig = rotation_rig(from, to, 2.0, 0.0, 0.25, true);
    rig.orientation = Quat::from_rotation_z(-2.0);
    rig.update_blends(0.01);
    let p: f32 = 0.25 + 0.01 / 2.0;
    assert_eq!(rig.orientation, from.slerp(to, sine_ease_lookup(p)));
    assert_ne!(rig.orientation, from.slerp(to, p));
    assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
}

/// 0x006C2754: a NaN progress is not 1 or more, so the blend goes on and its record stays: from a NaN rate, or in
/// degrees a second from an angle of 0 with no time passing (rate x 0 / 0).
#[test]
fn update_rotation_blend_0x006c2680_a_nan_progress_does_not_end_the_blend() {
    let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
    let mut rig = rotation_rig(from, to, f32::NAN, 0.0, 0.0, true);
    rig.update_blends(0.01);
    assert!(rotation_progress(&rig).unwrap().is_nan());

    let mut rig = rotation_rig(from, to, 10.0, 0.0, 0.0, false);
    rig.update_blends(0.0);
    assert!(rotation_progress(&rig).unwrap().is_nan());
    assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
}
