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

fn rig_of(records: &[Behaviour]) -> CameraRig {
    CameraRig {
        behaviours: records.to_vec(),
        ..CameraRig::default()
    }
}

fn tag_of(found: Option<&Behaviour>) -> Option<u32> {
    found.map(|b| match b.data {
        Data::LookAt(look) => look.object,
        other => panic!("not a tagged record: {other:?}"),
    })
}

/// 0x006C2AE2 and 0x006C2B0E: the first argument is the kind (+0), the second the key (+4); the record matching
/// both is answered, wherever it stands in the list.
#[test]
fn find_behaviour_0x006c2a90_answers_the_record_of_that_kind_and_key() {
    let rig = rig_of(&[
        tagged(POSITION_BLEND, POSITION_KEY, 1),
        tagged(LOOK_AT, LOOK_AT_KEY, 2),
        tagged(SCALAR_BLEND, FOV_KEY, 3),
    ]);
    assert_eq!(tag_of(rig.find_behaviour(POSITION_BLEND, POSITION_KEY)), Some(1));
    assert_eq!(tag_of(rig.find_behaviour(LOOK_AT, LOOK_AT_KEY)), Some(2));
    assert_eq!(tag_of(rig.find_behaviour(SCALAR_BLEND, FOV_KEY)), Some(3));
}

/// 0x006C2AE5 and 0x006C2B10: a record of the kind under another key, or of the key with another kind, is passed
/// over; the kind and the key are not taken for each other.
#[test]
fn find_behaviour_0x006c2a90_needs_both_the_kind_and_the_key() {
    let rig = rig_of(&[tagged(SCALAR_BLEND, FOV_KEY, 1), tagged(LOOK_AT, 5, 2)]);
    assert_eq!(rig.find_behaviour(SCALAR_BLEND, LOOK_AT_KEY), None);
    assert_eq!(rig.find_behaviour(LOOK_AT, FOV_KEY), None);
    // The kind 5 and key 3 swapped: kind 3 under key 5 is the second record, not the first.
    assert_eq!(tag_of(rig.find_behaviour(FOV_KEY as u32, SCALAR_BLEND as i32)), Some(2));
}

/// 0x006C2AA0..0x006C2B15: the walk is from index 0, so of two matching records the first in the list is answered.
#[test]
fn find_behaviour_0x006c2a90_answers_the_first_match() {
    let rig = rig_of(&[
        tagged(ORBIT, POSITION_KEY, 1),
        tagged(SCALAR_BLEND, FOV_KEY, 2),
        tagged(SCALAR_BLEND, FOV_KEY, 3),
    ]);
    assert_eq!(tag_of(rig.find_behaviour(SCALAR_BLEND, FOV_KEY)), Some(2));
}

/// 0x006C2AA8 and 0x006C2ABB to 0x006C2B4A: an empty list, or a walk past the last record, answers none.
#[test]
fn find_behaviour_0x006c2a90_with_no_match_answers_none() {
    assert_eq!(CameraRig::default().find_behaviour(POSITION_BLEND, POSITION_KEY), None);
    let rig = rig_of(&[tagged(POSITION_BLEND, POSITION_KEY, 1)]);
    assert_eq!(rig.find_behaviour(ROTATION_BLEND, POSITION_KEY), None);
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

/// 0x006C45F9..0x006C4622 to 0x006C4782: with 0 seconds the final place is the given one at once, all four lanes,
/// and no record is made.
#[test]
fn set_position_0x006c45f0_with_0_seconds_sets_the_place_at_once() {
    let mut rig = CameraRig::default();
    rig.set_position([4.0, -5.0, 6.0, 7.0], 0.0, 1);
    assert_eq!(rig.place, [4.0, -5.0, 6.0, 7.0]);
    assert!(rig.behaviours().is_empty());
}

/// 0x006C4628..0x006C4664: a move shorter than 1e-6 (the float at 0x00B107FC), measured over x, y and z only, is
/// set at once whatever the seconds; one of 2e-6 blends; a move in the fourth lane alone is of no length and is set
/// at once.
#[test]
fn set_position_0x006c45f0_a_move_under_1e_6_is_set_at_once() {
    let mut rig = CameraRig::default();
    rig.set_position([5e-7, 5e-7, 5e-7, 0.0], 2.0, 0);
    assert_eq!(rig.place, [5e-7, 5e-7, 5e-7, 0.0]);
    assert!(!rig.is_position_blending());

    let mut rig = CameraRig::default();
    rig.set_position([0.0, 0.0, 0.0, 9.0], 2.0, 0);
    assert_eq!(rig.place, [0.0, 0.0, 0.0, 9.0]);
    assert!(!rig.is_position_blending());

    let mut rig = CameraRig::default();
    rig.set_position([0.0, 2e-6, 0.0, 0.0], 2.0, 0);
    assert_eq!(rig.place, [0.0; 4]);
    assert!(rig.is_position_blending());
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
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(20.0, 4.0, 1);
    assert!(fov_record(&rig).is_some());
    rig.set_fov(45.0, 0.0, 2);
    assert_eq!(rig.fov, 45.0);
    assert_eq!(fov_record(&rig), None);
}

/// 0x006C4B23..0x006C4B2E: -0 compares equal to 0 (C3 alone, odd parity, no jump), so it is at once too.
#[test]
fn set_fov_0x006c4b20_negative_zero_seconds_is_at_once() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(20.0, 4.0, 1);
    rig.set_fov(35.0, -0.0, 0);
    assert_eq!(rig.fov, 35.0);
    assert_eq!(fov_record(&rig), None);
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
