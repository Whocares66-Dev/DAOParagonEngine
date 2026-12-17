use super::*;

/// A record of `kind` under `key`, told apart from others by `tag` (a look-at's object).
fn tagged(kind: u32, key: i32, tag: u32) -> Behaviour {
    Behaviour {
        kind,
        key,
        data: Data::LookAt(LookAt {
            object: tag,
            offset: [0.0; 4],
            focus: [0.0; 4],
        }),
    }
}

fn tag_of(found: Option<&Behaviour>) -> Option<u32> {
    found.map(|b| match b.data {
        Data::LookAt(look) => look.object,
        other => panic!("not a tagged record: {other:?}"),
    })
}

/// FindBehaviour 0x006C2A90 walks forward, requiring both the kind and the signed key.
#[test]
fn find_behaviour_answers_the_first_match_of_both_kind_and_key() {
    let mut rig = CameraRig::default();
    assert_eq!(rig.find_behaviour(POSITION_BLEND, POSITION_KEY), None);
    rig.behaviours = vec![
        tagged(POSITION_BLEND, POSITION_KEY, 1),
        tagged(LOOK_AT, LOOK_AT_KEY, 2),
        tagged(SCALAR_BLEND, FOV_KEY, 3),
        tagged(LOOK_AT, 5, 4),
        tagged(SCALAR_BLEND, FOV_KEY, 5),
    ];
    for (kind, key, want) in [
        (POSITION_BLEND, POSITION_KEY, Some(1)),
        (LOOK_AT, LOOK_AT_KEY, Some(2)),
        (SCALAR_BLEND, FOV_KEY, Some(3)),
        (FOV_KEY as u32, SCALAR_BLEND as i32, Some(4)),
        (SCALAR_BLEND, LOOK_AT_KEY, None),
        (LOOK_AT, FOV_KEY, None),
        (ROTATION_BLEND, POSITION_KEY, None),
    ] {
        assert_eq!(tag_of(rig.find_behaviour(kind, key)), want, "{kind}, {key}");
    }
}
/// `SetPosition` (0x006C45F0) run on through the blend: no seconds set the place at once, a move to where it
/// already is blends nothing, and a move with seconds blends linearly (ease 0) to land exactly on its target.
#[test]
fn a_position_with_no_seconds_is_set_at_once_and_one_with_seconds_blends() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 2.0, 3.0, 0.0], 0.0, 0);
    assert_eq!(rig.place, [1.0, 2.0, 3.0, 0.0]);
    assert!(!rig.is_position_blending());
    // A move to where it already is blends nothing.
    rig.set_position([1.0, 2.0, 3.0, 0.0], 2.0, 0);
    assert!(!rig.is_position_blending());
    rig.set_position([3.0, 2.0, 3.0, 0.0], 2.0, 0);
    assert!(rig.is_position_blending());
    // Linear: after 1 s of 2, half way (frames of 0.1 s).
    for _ in 0..10 {
        rig.update_blends(0.1);
    }
    assert!((rig.place[0] - 2.0).abs() < 1e-3, "{:?}", rig.place);
    for _ in 0..11 {
        rig.update_blends(0.1);
    }
    assert_eq!(rig.place, [3.0, 2.0, 3.0, 0.0]);
    assert!(!rig.is_position_blending());
}

/// SetPosition 0x006C45F0 tests the duration and a 1e-6 distance in xyz only.
#[test]
fn set_position_snaps_zero_duration_and_short_moves_in_all_four_lanes() {
    for (to, seconds, ease, blending) in [
        ([4.0, -5.0, 6.0, 7.0], 0.0, 1, false),
        ([5e-7, 5e-7, 5e-7, 0.0], 2.0, 0, false),
        ([0.0, 0.0, 0.0, 9.0], 2.0, 0, false),
        ([0.0, 2e-6, 0.0, 0.0], 2.0, 0, true),
    ] {
        let mut rig = CameraRig::default();
        rig.set_position(to, seconds, ease);
        assert_eq!(rig.place, if blending { [0.0; 4] } else { to });
        assert_eq!(rig.is_position_blending(), blending);
        assert_eq!(rig.behaviours().is_empty(), !blending);
    }
}
/// 0x006C4781: the at-once return leaves the list alone, so a position blend under way stays (with its target), and
/// the next update carries the place on from the new one towards it.
#[test]
fn set_position_0x006c45f0_at_once_keeps_a_blend_under_way() {
    let mut rig = CameraRig::default();
    rig.set_position([10.0, 0.0, 0.0, 0.0], 2.0, 0);
    rig.set_position([-3.0, 0.0, 0.0, 0.0], 0.0, 0);
    assert_eq!(rig.place, [-3.0, 0.0, 0.0, 0.0]);
    assert!(rig.is_position_blending());
    assert_eq!(position_record(&rig).0, [10.0, 0.0, 0.0, 0.0]);
    // A short move with seconds leaves it too.
    rig.set_position([-3.0, 0.0, 0.0, 0.0], 1.0, 0);
    assert_eq!(position_record(&rig).0, [10.0, 0.0, 0.0, 0.0]);
}

/// 0x006C466A..0x006C4754: the record (`AddBehaviour(0, 0)` 0x006C4430) has the given place as its target (+0x10),
/// the rig's final place as its start (+0x20), progress 0 (+0x80), the seconds as its duration (+0x84) and the ease
/// (+0x90).
#[test]
fn set_position_0x006c45f0_fills_the_blend_record() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 2.0, 3.0, 0.0], 0.0, 0);
    rig.set_position([4.0, 6.0, 3.0, 1.0], 2.5, 3);
    assert_eq!(
        position_record(&rig),
        ([4.0, 6.0, 3.0, 1.0], [1.0, 2.0, 3.0, 0.0], 0.0, 2.5, 3)
    );
}

/// 0x006C4670: `AddBehaviour(0, 0)` puts the new blend in the place of the one under way (mask 1 meets mask 1), its
/// start the final place as it stands, but beside a rotation blend under the same key (mask 2) that stays.
#[test]
fn set_position_0x006c45f0_replaces_a_position_blend_and_keeps_a_rotation() {
    let mut rig = CameraRig::default();
    rig.set_orientation(Quat::from_rotation_z(1.0), 2.0, true);
    rig.set_position([10.0, 0.0, 0.0, 0.0], 2.0, 0);
    rig.update_blends(0.01);
    let place = rig.place;
    rig.set_position([0.0, 8.0, 0.0, 0.0], 4.0, 1);
    assert_eq!(
        kinds_and_keys(&rig),
        [(POSITION_BLEND, POSITION_KEY), (ROTATION_BLEND, POSITION_KEY)]
    );
    assert_eq!(position_record(&rig), ([0.0, 8.0, 0.0, 0.0], place, 0.0, 4.0, 1));
}

/// 0x006C466A..0x006C475A: starting a blend leaves the final place where it was; the move is the blend's.
#[test]
fn set_position_0x006c45f0_with_seconds_does_not_move_the_place() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 1.0, 1.0, 0.0], 0.0, 0);
    rig.set_position([5.0, 1.0, 1.0, 0.0], 1.0, 0);
    assert_eq!(rig.place, [1.0, 1.0, 1.0, 0.0]);
    assert_eq!(rig.blended, [0.0; 4]);
}

/// 0x006C4617 and 0x006C4664: a NaN of seconds is not 0 and a NaN length is not under 1e-6, so each starts a blend.
#[test]
fn set_position_0x006c45f0_nan_seconds_or_length_blends() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 0.0, 0.0, 0.0], f32::NAN, 0);
    assert!(rig.is_position_blending());
    assert!(position_record(&rig).3.is_nan());
    assert_eq!(rig.place, [0.0; 4]);

    let mut rig = CameraRig::default();
    rig.set_position([f32::NAN, 0.0, 0.0, 0.0], 1.0, 0);
    assert!(rig.is_position_blending());
    assert_eq!(rig.place, [0.0; 4]);
}

/// 0x006C4B30..0x006C4B3E: with 0 seconds the field of view (+0xA0) is set at once and the scalar blend removed.
#[test]
fn set_fov_0x006c4b20_no_seconds_sets_at_once_and_drops_the_blend() {
    for (fov, seconds, ease) in [(45.0, 0.0, 2), (35.0, -0.0, 0)] {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(20.0, 4.0, 1);
        assert!(fov_record(&rig).is_some());
        rig.set_fov(fov, seconds, ease);
        assert_eq!(rig.fov, fov);
        assert_eq!(fov_record(&rig), None);
    }
}

/// 0x006C4B3E: `RemoveBehaviour(5, 3)` takes only the field of view's blend; other records stay as they were.
#[test]
fn set_fov_0x006c4b20_no_seconds_keeps_the_other_behaviours() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 2.0, 3.0, 0.0], 2.0, 0);
    rig.start_look_at(7, [0.0; 4], None);
    rig.set_fov(20.0, 4.0, 1);
    let before: Vec<Behaviour> = rig.behaviours().to_vec();
    rig.set_fov(50.0, 0.0, 0);
    let after: Vec<Behaviour> = before
        .into_iter()
        .filter(|b| !(b.kind == SCALAR_BLEND && b.key == FOV_KEY))
        .collect();
    assert_eq!(rig.behaviours(), after.as_slice());
    assert!(rig.is_position_blending());
    assert!(rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
}

/// 0x006C4B4C..0x006C4C51: with seconds the field of view is left as it is and a scalar record holds the present
/// field of view as its start (+0x88), `fov` as its end (+0x8c), progress 0 (+0x80), the seconds (+0x84) and the
/// ease (+0x90).
#[test]
fn set_fov_0x006c4b20_seconds_start_a_blend_from_the_present_field_of_view() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(30.0, 2.5, 3);
    assert_eq!(rig.fov, 60.0);
    assert_eq!(fov_record(&rig), Some((60.0, 30.0, 0.0, 2.5, 3)));
    assert_eq!(rig.behaviours().len(), 1);
}

/// 0x006C4B2E: a NaN of seconds compares unordered (C3 and C2, even parity), so the jump to the blend is taken.
#[test]
fn set_fov_0x006c4b20_nan_seconds_blends() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(30.0, f32::NAN, 0);
    assert_eq!(rig.fov, 60.0);
    let (from, to, progress, duration, ease) = fov_record(&rig).unwrap();
    assert_eq!((from, to, progress, ease), (60.0, 30.0, 0.0, 0));
    assert!(duration.is_nan());
}

/// 0x006C4B4C: `AddBehaviour` drops the blend under way (kind 5's mask meets itself), so a second call leaves one
/// record, starting from where the first had come to, its progress back at 0.
#[test]
fn set_fov_0x006c4b20_a_second_blend_replaces_the_first_from_where_it_stands() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(30.0, 2.0, 0);
    for _ in 0..50 {
        rig.update_blends(0.01);
    }
    let midway = rig.fov;
    assert!(midway < 60.0 && midway > 30.0, "{midway}");
    rig.set_fov(80.0, 1.0, 2);
    let records = rig
        .behaviours()
        .iter()
        .filter(|b| b.kind == SCALAR_BLEND && b.key == FOV_KEY)
        .count();
    assert_eq!(records, 1);
    assert_eq!(fov_record(&rig), Some((midway, 80.0, 0.0, 1.0, 2)));
}

/// The blend `SetFOV` starts, run by `UpdateScalarBlend` (0x006C2220) past its seconds, ends on `fov` with its
/// record gone.
#[test]
fn set_fov_0x006c4b20_the_blend_ends_on_the_target() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(25.0, 0.5, 2);
    for _ in 0..10 {
        rig.update_blends(0.1);
    }
    assert_eq!(rig.fov, 25.0);
    assert_eq!(fov_record(&rig), None);
}
