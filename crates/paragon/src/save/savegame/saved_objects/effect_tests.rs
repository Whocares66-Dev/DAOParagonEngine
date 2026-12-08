use super::*;

/// `CGameEffect::ReadFromSave` (0x00A656F0) takes each of the effect's fields from the save, one sentence a field:
#[test]
fn read_from_save_each_field_is_the_saves() {
    let e = effect_of(&saved_effect());
    // The id is the save's (0x40E5 into +0x20, 0x00A6574F), not one drawn anew, and the type the save's (0x40E6
    // into +0x24, 0x00A6575C).
    assert_eq!((e.id, e.kind), (41, 1014));
    assert_eq!(effect_of(&saved_effect()).id, 41, "a second read draws no new id");
    // The duration type (0x40E7 into +0x28, 0x00A65775) and the duration (0x40E8 into +0x2C, 0x00A657A0) are the
    // save's: +0x2C is stored as read, so the duration is not fitted to a visual again.
    assert_eq!((e.duration_type, e.duration_ms), (DURATION_TEMPORARY, 12_000));
    assert_eq!(e.visual, Visual::None, "no visual, so no fit, until its list is filled");
    // The saved time (0x40EA into +0x30, 0x00A657AA) is the effect's elapsed time, read as it is whatever the
    // duration type: 5 seconds into 12 is 5,000 ms elapsed, and the load starts no effect's time again.
    assert_eq!(e.elapsed_ms, 5000);
    let lasting = SavedEffect {
        duration_type: DURATION_INNATE,
        ..saved_effect()
    };
    assert_eq!(effect_of(&lasting).elapsed_ms, 5000);
    // The animation (0x40EB into +0x34, 0x00A657C9) and the priority (0x40EC into +0x38, 0x00A657E9) are the
    // save's, each in its own field.
    assert_eq!((e.animation, e.priority), (148, 981));
    // The creator (0x40ED through `SetCreator` 0x00A65250 into +0x40, 0x00A65804) and the ability (0x40EE into
    // +0x44, 0x00A65828) are the save's.
    assert_eq!((e.creator, e.ability), (77, 10_001));
    // The flags word is the save's (0x40F3 into +0x3C, 0x00A6587B).
    assert_eq!(e.flags, 0x30);
}

/// The script data comes from struct 0x4100 into the effect's own arrays (0x00A659A4) and the engine data from
/// struct 0x40F0 into the second arrays at +0x54 (0x00A658E6): the two are kept apart, each array as saved.
#[test]
fn read_from_save_the_script_data_and_the_engine_data_are_kept_apart() {
    use paragon_core::math::Vec3;
    let e = effect_of(&saved_effect());
    assert_eq!(e.script.ints(), [7, 8]);
    assert_eq!(e.script.floats(), [1.5, 2.5]);
    assert_eq!(e.script.objects(), [21, 22]);
    assert_eq!(e.script.strings(), ["script"]);
    assert_eq!(
        e.script.vectors(),
        [Vec3::from_array([4.0, 5.0, 6.0]), Vec3::from_array([0.25, 0.0, 0.0])]
    );
    assert_eq!(e.engine.ints(), [1, 2, 3]);
    assert_eq!(e.engine.floats(), [0.5]);
    assert_eq!(e.engine.objects(), [9]);
    assert_eq!(e.engine.vectors(), [Vec3::from_array([1.0, 2.0, 3.0])]);
    assert_eq!(e.script.flags(), [0, 1]);
    assert_eq!(
        e.script
            .to_lists()
            .quaternions
            .iter()
            .map(|q| q.to_array())
            .collect::<Vec<_>>(),
        [[1.0, 0.0, 0.0, 0.0]]
    );
    assert_eq!(e.engine.flags(), [1], "the engine set's bools are its flag list");
    assert_eq!(e.engine.strings(), ["engine"]);
    assert_eq!(
        e.engine
            .to_lists()
            .quaternions
            .iter()
            .map(|q| q.to_array())
            .collect::<Vec<_>>(),
        [[0.0, 0.0, 0.0, 1.0]]
    );
}

/// The read only fills the effect (the function calls field readers, `SetCreator` and `CDataArrays::ReadFromSave`
/// alone): it comes back valid, its engine flags the save's and no other set, and nothing stopped or skipped.
#[test]
fn read_from_save_the_effect_is_only_filled() {
    let e = effect_of(&saved_effect());
    assert!(!e.invalid && !e.top_skipped && !e.visual.is_made());
    assert_eq!(e.engine.flags(), saved_effect().engine.bools);
}

/// The engine set's flags are one list (`CDataArrays` +0xC of the effect's second set at +0x54):
/// `CDataArrays::ReadFromSave` fills the list `GetFlag` (0x00A5A280) reads, so after a load a rule sees the flag
/// the save holds. A visual effect saved with its held flag (flag 5) is still held to `IsHeldOrNonVisualEffect`
/// (0x0079F380).
#[test]
fn read_from_save_a_saved_engine_flag_is_the_one_the_rules_read() {
    use paragon_core::game::effects::{HELD_MARK, TYPE_VISUAL_EFFECT};
    let mut held = paragon_core::game::data_arrays::DataArrays::default();
    held.set(HELD_MARK, 1);
    let bools = paragon_data::saved_effects::saved_arrays(&held).bools;
    let saved = SavedEffect {
        kind: TYPE_VISUAL_EFFECT,
        engine: paragon_assets::save::DataArrays {
            bools,
            ..saved_effect().engine
        },
        ..saved_effect()
    };
    assert!(effect_of(&saved).keeps_its_duration());
    let unheld = SavedEffect {
        kind: TYPE_VISUAL_EFFECT,
        ..saved_effect()
    };
    assert!(!effect_of(&unheld).keeps_its_duration());
}

/// The same list is the one a save writes (`CDataArrays::WriteToSave` 0x00A5AA60 writes +0xC as the set's bools,
/// and `SetFlag` 0x00A5B890 writes +0xC): a flag a rule sets after a load is in the next save, beside the flags
/// loaded.
#[test]
fn write_to_save_a_flag_set_after_a_load_is_in_the_next_save() {
    const FLAG: usize = 3;
    let mut e = effect_of(&saved_effect());
    e.engine.set_flag(FLAG, 1);
    let written = crate::save::capture::object_records::effects_of(&vec![e].into());
    assert_eq!(written[0].engine.bools, [1, 0, 0, 1]);
}
