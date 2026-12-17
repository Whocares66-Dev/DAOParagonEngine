use super::*;

/// 0x00691FA3: the place is set to itself at once, so the camera stays where the cut left it.
#[test]
fn mark_finished_0x00691f40_keeps_the_place() {
    let mut rig = CameraRig::default();
    rig.set_position([1.0, 2.0, 3.0, 0.0], 0.0, 0);
    rig.hold_pose();
    assert_eq!(rig.place, [1.0, 2.0, 3.0, 0.0]);
    assert!(!rig.is_position_blending());
}

/// 0x00691FB8: a turn under way is replaced by a rotation to the present orientation at rate 0, which runs out at
/// once: the orientation is where the turn had come to and no rotation record is left.
#[test]
fn mark_finished_0x00691f40_ends_a_turn_where_it_stands() {
    let mut rig = CameraRig::default();
    rig.set_orientation(Quat::from_rotation_z(1.0), 1.0, true);
    for _ in 0..30 {
        rig.update_blends(0.01);
    }
    assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    let midway = rig.orientation;
    rig.hold_pose();
    assert_eq!(rig.orientation, midway);
    assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    for _ in 0..100 {
        rig.update_blends(0.01);
    }
    assert_eq!(rig.orientation, midway, "nothing turns it on");
}

/// 0x00691FD2: a field-of-view blend under way is dropped (its scalar record removed) and the field of view stays
/// at the value it had come to.
#[test]
fn mark_finished_0x00691f40_drops_a_field_of_view_blend() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(30.0, 2.0, 0);
    for _ in 0..50 {
        rig.update_blends(0.01);
    }
    let midway = rig.fov;
    assert!(midway < 60.0 && midway > 30.0, "{midway}");
    rig.hold_pose();
    assert_eq!(rig.fov, midway);
    assert!(!rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
    for _ in 0..300 {
        rig.update_blends(0.01);
    }
    assert_eq!(rig.fov, midway);
}

/// `GameModeCutscene::Leave` (0x00692450)'s calls on the rig: the place, orientation and field of view kept at the
/// cut's enter, each given back at once (`SetPosition` 0x006924C7 with 0 seconds, `SetOrientation` 0x006924DD with
/// rate 0 not in seconds, `SetFOV` 0x006924F8 with 0 seconds).
fn leave(rig: &mut CameraRig, kept: ([f32; 4], Quat, f32)) {
    rig.set_position(kept.0, 0.0, 0);
    rig.set_orientation(kept.1, 0.0, false);
    rig.set_fov(kept.2, 0.0, 0);
}

/// 0x006924C7..0x006924F8: a turn and a field-of-view blend under way in the cut are dropped and the rig stands at
/// once on what the enter kept, and stays there as it updates. (A 0-second `SetPosition` sets the place and leaves
/// a position blend in the list, 0x006C45F0's early return; the cut leaves none.)
#[test]
fn leave_0x00692450_gives_the_rig_back_the_kept_pose_at_once() {
    let mut rig = CameraRig::default();
    let kept = ([1.0, 2.0, 3.0, 0.0], Quat::from_rotation_z(0.5), 50.0);
    rig.set_position(kept.0, 0.0, 0);
    rig.set_orientation(kept.1, 0.0, true);
    rig.set_fov(kept.2, 0.0, 0);
    rig.set_position([9.0, 9.0, 9.0, 0.0], 0.0, 0);
    rig.set_orientation(Quat::from_rotation_z(2.0), 3.0, true);
    rig.set_fov(20.0, 3.0, 0);
    rig.update_blends(0.5);
    leave(&mut rig, kept);
    assert_eq!(rig.place, kept.0);
    assert_eq!(rig.orientation, kept.1);
    assert_eq!(rig.fov, kept.2);
    assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    assert!(!rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
    rig.update_blends(0.5);
    assert_eq!(rig.orientation, kept.1);
    assert_eq!(rig.fov, kept.2);
}

/// Math::SineEaseLookup 0x004EDF40, by its index trunc(t x 1000) (0x004EDF44 the double 1000, 0x004EDF4E the
/// truncating `CVTTSS2SI`, 0x004EDF73 the read):
/// - a t between two steps reads the lower one;
/// - a negative index is masked to 0, entry 0 (0x004EDF59, 0x004EDF5B-65);
/// - an index above 1000 is entry 1000, which is 1 (0x004EDF67-6E);
/// - `CVTTSS2SI` of a NaN or of a value past the int range is 0x80000000, a negative index, so entry 0
///   (0x004EDF5B), not entry 1000.
#[test]
fn math_sine_ease_lookup_0x004edf40_reads_the_entry_at_the_truncated_clamped_index() {
    let (lower, zero, top, indefinite) = ("the lower step", "entry 0", "entry 1000", "the indefinite index");
    for (name, t, want) in [
        (lower, 0.2559, 0.152_043_6),
        (lower, 0.5, 0.5),
        (lower, 0.5009, 0.5),
        (lower, 0.9995, 0.999_997_56),
        (zero, -0.002, 0.0),
        (zero, -0.5, 0.0),
        (zero, -3.0, 0.0),
        (zero, -1000.0, 0.0),
        (top, 1.0, 1.0),
        (top, 1.5, 1.0),
        (top, 7.0, 1.0),
        (top, 1000.0, 1.0),
        // An index of 2e9, still inside the int range.
        (top, 2.0e6, 1.0),
        (indefinite, f32::NAN, 0.0),
        (indefinite, 2.2e6, 0.0),
        (indefinite, 3.0e6, 0.0),
        (indefinite, -3.0e6, 0.0),
        (indefinite, f32::INFINITY, 0.0),
        (indefinite, f32::NEG_INFINITY, 0.0),
    ] {
        assert_eq!(sine_ease_lookup(t), want, "{name}: {t}");
    }
    assert!(sine_ease_lookup(0.9995) < 1.0);
}

/// SineEaseLookup (0x004EDF40) truncates both inputs to index 1. The dword at
/// 0x00AF16AC in the GOG table is 0x3625959C (Core/Math.cpp, s_sineEaseTable).
#[test]
fn sine_ease_lookup_reads_the_first_nonzero_entry_exactly() {
    for t in [0.0015, 0.0019] {
        assert_eq!(sine_ease_lookup(t).to_bits(), 0x3625_959c);
    }
}

/// The table at 0x00AF16A8 is increasing and symmetric around entry 500.
#[test]
fn sine_ease_lookup_preserves_the_table_shape() {
    for t in [0.0015, 0.0019] {
        assert!((sine_ease_lookup(t) - f32::from_bits(0x3625_959c)).abs() < 3e-8);
    }
    assert_eq!(sine_ease_lookup(0.0), 0.0);
    let mut last = -1.0;
    for i in 0..=TABLE_STEPS {
        // Nudged into the step so the float product does not fall below i.
        let got = sine_ease_lookup((i as f32 + 0.25) / 1000.0);
        assert!(got > last, "{i}");
        last = got;
        let mirror = sine_ease_lookup(((TABLE_STEPS - i) as f32 + 0.25) / 1000.0);
        assert!((got + mirror - 1.0).abs() < 1e-6, "{i}");
    }
}

/// The ease kinds of a blend (the record's +0x90): 1 is the sine table of the progress, 2 the mean of it and the
/// progress, 3 the second half of the sine stretched to 0..1, and anything else (0, 9) linear.
#[test]
fn ease_kinds() {
    assert_eq!(eased(0, 0.3), 0.3);
    assert_eq!(eased(9, 0.3), 0.3);
    assert_eq!(eased(1, 0.5), 0.5);
    assert!((eased(1, 0.25) - 0.146_446_6).abs() < 1e-5);
    assert!((eased(2, 0.25) - (0.25 + 0.146_446_6) / 2.0).abs() < 1e-5);
    // Kind 3 is the second half of the sine, stretched: 0 at 0, 1 at 1.
    assert!(eased(3, 0.0).abs() < 1e-6);
    assert!((eased(3, 1.0) - 1.0).abs() < 1e-6);
    assert!((eased(3, 0.5) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
}

/// `StartLookAt` (0x006C4A00) with no object (-1) and no focus removes the look-at (`RemoveBehaviour(3, 1)` at
/// 0x006C4A1E); the other records stay.
#[test]
fn start_look_at_with_nothing_removes_the_look_at_alone() {
    let mut rig = CameraRig::default();
    rig.start_look_at(7, [0.0, 0.0, 1.0, 0.0], None);
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    rig.start_look_at(NO_OBJECT, [0.0; 4], None);
    assert_eq!(
        kinds_and_keys(&rig),
        [(POSITION_BLEND, POSITION_KEY), (SCALAR_BLEND, FOV_KEY)]
    );
}

/// `StartLookAt` (0x006C4A00) with no object and no focus on a list holding no look-at changes nothing.
#[test]
fn start_look_at_with_nothing_and_no_look_at_changes_nothing() {
    let mut rig = CameraRig::default();
    rig.start_look_at(u32::MAX, [1.0, 2.0, 3.0, 0.0], None);
    assert!(rig.behaviours().is_empty());
    rig.add_behaviour(ORBIT, 2);
    let before = rig.clone();
    rig.start_look_at(u32::MAX, [1.0, 2.0, 3.0, 0.0], None);
    assert_eq!(rig, before);
}

fn look_at_of(rig: &CameraRig) -> LookAt {
    match rig.find_behaviour(LOOK_AT, LOOK_AT_KEY).map(|b| b.data) {
        Some(Data::LookAt(look)) => look,
        other => panic!("no look-at: {other:?}"),
    }
}

/// An object makes the look-at record (kind 3, key 1, 0x006C4A30) with the object (+0x90, 0x006C4A5E) and the
/// offset (+0x10, 0x006C4A96), all four lanes.
#[test]
fn start_look_at_records_the_object_and_the_offset() {
    let mut rig = CameraRig::default();
    rig.start_look_at(42, [1.0, 2.0, 3.0, 4.0], None);
    assert_eq!(kinds_and_keys(&rig), [(LOOK_AT, LOOK_AT_KEY)]);
    let look = look_at_of(&rig);
    assert_eq!((look.object, look.offset), (42, [1.0, 2.0, 3.0, 4.0]));
}

/// A focus is written to +0x20 (0x006C4ABF), all four lanes, also with no object: -1 with a focus makes the record.
#[test]
fn start_look_at_with_a_focus_records_it_even_with_no_object() {
    let mut rig = CameraRig::default();
    rig.start_look_at(u32::MAX, [0.5, 0.0, 0.0, 0.0], Some([7.0, 8.0, 9.0, 1.0]));
    let look = look_at_of(&rig);
    assert_eq!(
        (look.object, look.offset, look.focus),
        (u32::MAX, [0.5, 0.0, 0.0, 0.0], [7.0, 8.0, 9.0, 1.0])
    );
    rig.start_look_at(5, [0.0; 4], Some([1.0, 1.0, 1.0, 1.0]));
    assert_eq!(look_at_of(&rig).focus, [1.0, 1.0, 1.0, 1.0]);
}

/// A second look-at takes the first one's place (`AddBehaviour` drops it, its mask meeting itself): one record, the
/// new values, nothing of the old one's offset or object.
#[test]
fn start_look_at_again_replaces_the_look_at() {
    let mut rig = CameraRig::default();
    rig.start_look_at(1, [1.0, 1.0, 1.0, 1.0], Some([2.0, 2.0, 2.0, 2.0]));
    rig.start_look_at(3, [4.0, 5.0, 6.0, 0.0], Some([7.0, 7.0, 7.0, 0.0]));
    assert_eq!(rig.behaviours().len(), 1);
    assert_eq!(
        look_at_of(&rig),
        LookAt {
            object: 3,
            offset: [4.0, 5.0, 6.0, 0.0],
            focus: [7.0, 7.0, 7.0, 0.0]
        }
    );
}

/// The look-at goes by its key 1 between the key-0 blends and the field of view's key 3, which all stay.
#[test]
fn start_look_at_sits_between_the_blends_by_key() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
    rig.start_look_at(8, [0.0; 4], None);
    assert_eq!(
        kinds_and_keys(&rig),
        [
            (ROTATION_BLEND, POSITION_KEY),
            (POSITION_BLEND, POSITION_KEY),
            (LOOK_AT, LOOK_AT_KEY),
            (SCALAR_BLEND, FOV_KEY)
        ]
    );
}

/// A record of the key but another kind, or of the kind under another key, is passed by (0x006C2A3D, 0x006C2A68):
/// with none that has both the answer is false (0x006C2A7B).
#[test]
fn has_behaviour_needs_both_the_kind_and_the_key() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(ORBIT, 2);
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    assert!(!rig.has_behaviour(ORBIT, FOV_KEY));
    assert!(!rig.has_behaviour(SCALAR_BLEND, 2));
    assert!(!rig.has_behaviour(LOOK_AT, 2));
    assert!(!rig.has_behaviour(ORBIT, 7));
    // A rotation blend under the position blend's key is not a position blend.
    rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
    assert!(!rig.is_position_blending());
}

/// An empty list answers false: never filled (0x006C2A08) or emptied (0x006C2A17).
#[test]
fn has_behaviour_of_an_empty_list_is_false() {
    let mut rig = CameraRig::default();
    assert!(!rig.has_behaviour(POSITION_BLEND, POSITION_KEY));
    rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
    rig.release_all_behaviours();
    assert!(!rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
    rig.add_behaviour(ORBIT, 2);
    rig.remove_behaviour(ORBIT, 2);
    assert!(!rig.has_behaviour(ORBIT, 2));
}

/// The walk goes over the whole list (0x006C29FE to 0x006C2A6A), so a record is found at any place: first, between
/// and last, after records of lower keys.
#[test]
fn has_behaviour_searches_the_whole_list() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    rig.add_behaviour(ORBIT, 2);
    rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(CUTSCENE_CAMERA, 9);
    let keys: Vec<i32> = rig.behaviours().iter().map(|b| b.key).collect();
    assert_eq!(keys, [POSITION_KEY, LOOK_AT_KEY, 2, FOV_KEY, 9]);
    for b in rig.behaviours().to_vec() {
        assert!(rig.has_behaviour(b.kind, b.key), "{b:?}");
    }
}

/// No other record counts: other kinds under key 0, other kinds under other keys.
#[test]
fn position_blending_counts_no_other_record() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
    rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    rig.add_behaviour(CUTSCENE_CAMERA, 5);
    assert!(!rig.is_position_blending());
    let mut orbit = CameraRig::default();
    orbit.add_behaviour(ORBIT, POSITION_KEY);
    assert!(!orbit.is_position_blending());
}

/// `RemoveBehaviour` (0x006C3960) takes out the record of the kind (+0, 0x006C39D5) and the key (+4, 0x006C39AB)
/// asked.
#[test]
fn remove_behaviour_takes_out_the_record_of_that_kind_and_key() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
    rig.remove_behaviour(LOOK_AT, LOOK_AT_KEY);
    assert!(!rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
    assert_eq!(rig.behaviours().len(), 1);
    rig.remove_behaviour(POSITION_BLEND, POSITION_KEY);
    assert!(rig.behaviours().is_empty());
}

/// Records of only the key or only the kind stay (0x006C39AE, 0x006C39D7), in their order by key.
#[test]
fn remove_behaviour_keeps_the_others_in_order() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
    rig.add_behaviour(ORBIT, 2);
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    rig.remove_behaviour(ORBIT, POSITION_KEY);
    rig.remove_behaviour(POSITION_BLEND, 2);
    assert_eq!(rig.behaviours().len(), 4);
    rig.remove_behaviour(ORBIT, 2);
    assert_eq!(
        kinds_and_keys(&rig),
        [
            (POSITION_BLEND, POSITION_KEY),
            (LOOK_AT, LOOK_AT_KEY),
            (SCALAR_BLEND, FOV_KEY)
        ]
    );
}

/// No match, or an empty list (0x006C3977, 0x006C3987): nothing changes.
#[test]
fn remove_behaviour_with_no_match_changes_nothing() {
    let mut rig = CameraRig::default();
    rig.remove_behaviour(LOOK_AT, LOOK_AT_KEY);
    assert!(rig.behaviours().is_empty());
    rig.set_fov(30.0, 2.0, 1);
    rig.add_behaviour(ORBIT, 2);
    let before = rig.behaviours().to_vec();
    rig.remove_behaviour(CUTSCENE_CAMERA, 2);
    rig.remove_behaviour(SCALAR_BLEND, 2);
    assert_eq!(rig.behaviours(), &before[..]);
}

/// The index goes on by 1 after a removal too (0x006C3A16): of two matches side by side the second, moved into the
/// emptied place, is not looked at and stays; matches apart are all taken out.
#[test]
fn remove_behaviour_passes_over_the_match_after_one_it_removes() {
    // A kind past 5 excludes nothing, so two of it under one key sit side by side.
    let mut rig = CameraRig::default();
    // Seed adjacent matches directly. AddBehaviour only defines six kinds (0..5).
    rig.add_behaviour(ORBIT, POSITION_KEY);
    let first = rig.behaviours[0];
    rig.behaviours.push(first);
    assert_eq!(rig.behaviours().len(), 2);
    rig.remove_behaviour(ORBIT, POSITION_KEY);
    assert_eq!(rig.behaviours().len(), 1);
    assert!(rig.has_behaviour(ORBIT, POSITION_KEY));
    // The orbit (mask 3) and the scalar blend (mask 4) do not exclude each other: orbit, scalar, orbit under one
    // key.
    let mut rig = CameraRig::default();
    rig.add_behaviour(ORBIT, 5);
    rig.add_behaviour(SCALAR_BLEND, 5);
    rig.add_behaviour(ORBIT, 5);
    let kinds: Vec<u32> = rig.behaviours().iter().map(|b| b.kind).collect();
    assert_eq!(kinds, [ORBIT, SCALAR_BLEND, ORBIT]);
    rig.remove_behaviour(ORBIT, 5);
    let kinds: Vec<u32> = rig.behaviours().iter().map(|b| b.kind).collect();
    assert_eq!(kinds, [SCALAR_BLEND]);
}

/// `ReleaseAllBehaviours` (0x006C3D60) empties the list whatever it holds (`ECDynArray::Clear` at 0x006C3DC3); an
/// empty list stays empty.
#[test]
fn release_all_behaviours_empties_the_list() {
    let mut rig = CameraRig::default();
    rig.release_all_behaviours();
    assert!(rig.behaviours().is_empty());
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
    rig.add_behaviour(ORBIT, 2);
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    rig.add_behaviour(CUTSCENE_CAMERA, 9);
    rig.release_all_behaviours();
    assert!(rig.behaviours().is_empty());
}

/// Only the list is touched: the place, orientation and field of view keep the values the blends under way had
/// given them, and the next update moves nothing.
#[test]
fn release_all_behaviours_leaves_the_camera_where_it_is() {
    let mut rig = CameraRig::default();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_position([4.0, 0.0, 0.0, 0.0], 1.0, 0);
    rig.set_fov(20.0, 1.0, 0);
    rig.set_orientation(Quat::from_rotation_z(1.0), 1.0, true);
    for _ in 0..5 {
        rig.update_blends(0.1);
    }
    let (place, fov, orientation) = (rig.place, rig.fov, rig.orientation);
    assert!(
        (place[0] - 2.0).abs() < 1e-3 && (fov - 40.0).abs() < 1e-2,
        "{place:?} {fov}"
    );
    rig.release_all_behaviours();
    assert_eq!((rig.place, rig.fov, rig.orientation), (place, fov, orientation));
    rig.update_blends(0.1);
    assert_eq!(
        (rig.place, rig.blended, rig.fov, rig.orientation),
        (place, place, fov, orientation)
    );
}

/// The rig works on after it: records are added and run as on a new rig.
#[test]
fn release_all_behaviours_leaves_the_rig_usable() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(ORBIT, 2);
    rig.set_fov(30.0, 1.0, 0);
    rig.release_all_behaviours();
    rig.set_fov(60.0, 0.0, 0);
    rig.set_fov(30.0, 1.0, 0);
    assert_eq!(rig.behaviours().len(), 1);
    for _ in 0..11 {
        rig.update_blends(0.1);
    }
    assert_eq!(rig.fov, 30.0);
    assert!(rig.behaviours().is_empty());
}

/// The rotation blend's end (+0x60) and start (+0x70) begin as the unit quaternion, w = 1 at +0x6C and +0x7C
/// (0x006C242C, 0x006C242F), with no progress: a blend from the rig's first orientation to that quaternion starts
/// and stays on it.
#[test]
fn a_new_rotation_blend_starts_on_the_unit_quaternion() {
    let mut rig = CameraRig::default();
    rig.set_orientation(Quat::IDENTITY, 1.0, true);
    let Some(Behaviour {
        data: Data::Rotation { to, from, progress, .. },
        ..
    }) = rig.find_behaviour(ROTATION_BLEND, POSITION_KEY).copied()
    else {
        panic!("no rotation blend")
    };
    assert_eq!((to, from, progress), (Quat::IDENTITY, Quat::IDENTITY, 0.0));
    for _ in 0..5 {
        rig.update_blends(0.1);
        assert!(rig.orientation.dot(Quat::IDENTITY) > 0.999_99, "{:?}", rig.orientation);
    }
}

/// The look-at's focus (+0x20) is written by `StartLookAt` (0x006C4A00) only when one is given (0x006C4A9A); else
/// it is the zero of the new record (0x006C23FD), also when it replaces a look-at that had a focus.
#[test]
fn a_look_at_given_no_focus_has_the_zero_focus() {
    let mut rig = CameraRig::default();
    rig.start_look_at(u32::MAX, [0.0; 4], Some([4.0, 5.0, 6.0, 0.0]));
    rig.start_look_at(9, [0.0; 4], None);
    assert_eq!(&look_at_of(&rig).focus[..3], &[0.0, 0.0, 0.0]);
    assert_eq!(rig.behaviours().len(), 1);
    // With no object found the aim is at that focus: from (0, -1, 0) it looks along +y, bearing 0 and no elevation,
    // the unit orientation.
    rig.place = [0.0, -1.0, 0.0, 0.0];
    rig.update_blends(0.1);
    assert!(
        rig.orientation.dot(Quat::IDENTITY).abs() > 0.999_99,
        "{:?}",
        rig.orientation
    );
}

/// AddBehaviour (0x006C4430) reports the insertion index. Signed keys place -1 first.
#[test]
fn add_behaviour_orders_signed_keys_and_reports_the_inserted_slot() {
    for (existing, kind, key, slot, keys) in [
        (&[][..], ORBIT, 2, 0, &[2][..]),
        (
            &[(POSITION_BLEND, 0), (LOOK_AT, 1), (SCALAR_BLEND, 3)][..],
            CUTSCENE_CAMERA,
            5,
            3,
            &[0, 1, 3, 5][..],
        ),
        (
            &[(POSITION_BLEND, 0), (SCALAR_BLEND, 3)][..],
            LOOK_AT,
            1,
            1,
            &[0, 1, 3][..],
        ),
        (
            &[(POSITION_BLEND, 0), (LOOK_AT, 1), (SCALAR_BLEND, 3)][..],
            ORBIT,
            -1,
            0,
            &[-1, 0, 1, 3][..],
        ),
    ] {
        let mut rig = CameraRig::default();
        for &(k, at) in existing {
            rig.add_behaviour(k, at);
        }
        assert_eq!(rig.add_behaviour(kind, key), slot);
        assert_eq!(rig.behaviours().iter().map(|b| b.key).collect::<Vec<_>>(), keys);
        assert_eq!(rig.behaviours()[slot].kind, kind);
    }
}
/// At the first record of its key whose kind's mask meets the new kind's (0x006C44FA), that record is removed
/// (0x006C4529) and the new one put at its index: the length stays.
#[test]
fn add_behaviour_replaces_a_record_of_its_key_whose_mask_meets() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(ORBIT, POSITION_KEY);
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    assert_eq!(rig.add_behaviour(POSITION_BLEND, POSITION_KEY), 0);
    assert_eq!(
        kinds_and_keys(&rig),
        [(POSITION_BLEND, POSITION_KEY), (SCALAR_BLEND, FOV_KEY)]
    );
    // Its own kind always meets itself.
    assert_eq!(rig.add_behaviour(SCALAR_BLEND, FOV_KEY), 1);
    assert_eq!(
        kinds_and_keys(&rig),
        [(POSITION_BLEND, POSITION_KEY), (SCALAR_BLEND, FOV_KEY)]
    );
}

/// Masks that do not meet (0x006C4501) keep both: the new record goes before the old one at its index.
#[test]
fn add_behaviour_keeps_a_record_of_its_key_whose_mask_does_not_meet() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
    assert_eq!(rig.add_behaviour(ROTATION_BLEND, POSITION_KEY), 0);
    assert_eq!(
        kinds_and_keys(&rig),
        [
            (ROTATION_BLEND, POSITION_KEY),
            (POSITION_BLEND, POSITION_KEY),
            (LOOK_AT, LOOK_AT_KEY)
        ]
    );
}

/// Only the first record of the key is weighed (the return at 0x006C454B): a later one of that key stays even when
/// its mask meets the new kind's.
#[test]
fn add_behaviour_weighs_only_the_first_record_of_its_key() {
    let mut rig = CameraRig::default();
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
    // The orbit's mask (3) meets the rotation blend's (2) and the position blend's (1); only the first goes.
    assert_eq!(rig.add_behaviour(ORBIT, POSITION_KEY), 0);
    assert_eq!(
        kinds_and_keys(&rig),
        [(ORBIT, POSITION_KEY), (POSITION_BLEND, POSITION_KEY)]
    );
}

/// Adding a record touches only the list: the place, the orientation and the field of view stay.
#[test]
fn add_behaviour_leaves_the_camera_where_it_is() {
    let mut rig = CameraRig {
        place: [1.0, 2.0, 3.0, 0.0],
        blended: [4.0, 5.0, 6.0, 0.0],
        orientation: Quat::from_rotation_z(0.5),
        fov: 45.0,
        ..CameraRig::default()
    };
    let before = (rig.place, rig.blended, rig.orientation, rig.fov);
    rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
    rig.add_behaviour(ORBIT, POSITION_KEY);
    rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
    assert_eq!((rig.place, rig.blended, rig.orientation, rig.fov), before);
}
