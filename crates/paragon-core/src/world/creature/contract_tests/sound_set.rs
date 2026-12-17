//! The creature's requirements: its sound set and its default, the projects the host's audio loads and unloads for
//! them, the message that sets them, and the set a model rebuild leaves (`CCCreature::ForScript_SetSoundSet`,
//! `HandleMessage_SetSoundSetMessage`, `BuildModel`).

use super::*;
use crate::audio::sound_set::{ProjectStep, loads_asked, steps_told};
use crate::world::creature::set_sound_set::{
    handle_message_set_sound_set_message, ignores_2da_probabilities, rebuild_sound_set, set_ignores_2da_probabilities,
    set_sound_set, sound_set,
};

/// The creature's default sound set (+0x988, the save's SavegameDefaultSoundSet), none where nothing stored one.
fn default_set(w: &World, c: u32) -> String {
    w.creature_data(c).voice.default_sound_set.clone()
}

/// The projects asked of the host's audio so far, in order.
fn steps(w: &mut World) -> Vec<ProjectStep> {
    steps_told(w.take_told::<crate::gui::sound::SoundRequest>())
}

/// ForScript_SetSoundSet (0x006BD0E0) skips equal names, including the default write. For a change
/// it unloads the old project (0x006BD14D), stores the names (0x006BD155..0x006BD16B), then requests
/// the new project (0x006BD182). Empty names have no project.
#[test]
fn set_sound_set_updates_the_default_and_orders_audio_projects() {
    use ProjectStep::{Load, Unload};
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let load = |name: &str| Load(c, name.to_owned());
    let unload = |name: &str| Unload(name.to_owned());
    // Successive changes to one creature. Even a missing project leaves the name stored.
    for (name, make_default, default_after, projects) in [
        ("ss_a", false, "", vec![load("ss_a")]),
        ("ss_a", true, "", vec![]),
        ("ss_b", false, "", vec![unload("ss_a"), load("ss_b")]),
        (
            "ss_missing",
            true,
            "ss_missing",
            vec![unload("ss_b"), load("ss_missing")],
        ),
        ("", false, "ss_missing", vec![unload("ss_missing")]),
        ("ss_c", false, "ss_missing", vec![load("ss_c")]),
        ("ss_a", true, "ss_a", vec![unload("ss_c"), load("ss_a")]),
        ("SS_A", false, "ss_a", vec![unload("ss_a"), load("SS_A")]),
        ("", true, "", vec![unload("SS_A")]),
    ] {
        set_sound_set(&mut w, c, name, make_default);
        assert_eq!(steps(&mut w), projects, "{name:?}");
        assert_eq!(sound_set(&w, c), name);
        assert_eq!(default_set(&w, c), default_after, "{name:?}");
    }

    // The script's SetSoundSet (0x00664350) may name a non-creature.
    let p = placeable(&mut w, area, Vec3::ZERO);
    let before = (w.object_records(c).unwrap(), w.object_records(p).unwrap());
    set_sound_set(&mut w, p, "ss_a", true);
    assert_eq!((w.object_records(c).unwrap(), w.object_records(p).unwrap()), before);
    assert!(steps(&mut w).is_empty());
}

/// While the creatures change their sets and are destroyed, the host's audio shall be asked for their projects' unloads
/// and loads in the order the calls were made: a destroyed creature's unload between the steps of the set changes made
/// before and after it, a change's unload before its load. [ForScript_SetSoundSet 0x006BD0E0: 0x006BD14D, 0x006BD182;
/// ~CCCreature 0x006BAFE0: 0x006BB3E4; SoundManager::UnloadProject 0x005B8630]
#[test]
fn the_projects_are_asked_in_the_order_of_the_calls() {
    use ProjectStep::{Load, Unload};
    let (mut w, area) = world();
    let first = creature(&mut w, area, 0, Vec3::ZERO);
    let bare = creature(&mut w, area, 0, Vec3::ZERO);
    let doomed = creature(&mut w, area, 0, Vec3::ZERO);
    let second = creature(&mut w, area, 0, Vec3::ZERO);
    set_sound_set(&mut w, doomed, "ss_x", false);
    set_sound_set(&mut w, second, "ss_y", false);
    steps(&mut w);
    set_sound_set(&mut w, first, "ss_a", false);
    w.destroy(bare); // No set to unload (0x006BB3CD).
    w.destroy(doomed);
    set_sound_set(&mut w, second, "ss_b", false);
    assert_eq!(
        steps(&mut w),
        [
            Load(first, "ss_a".to_owned()),
            Unload("ss_x".to_owned()),
            Unload("ss_y".to_owned()),
            Load(second, "ss_b".to_owned()),
        ]
    );
}

/// After the host raises a creature's Disable2DAProbabilities flag, the creature shall never lower it at a later
/// SetSoundSet, with `default`, without, or empty. [ForScript_SetSoundSet 0x006BD0E0: 0x006BD1EB, 0x006BD1ED]
#[test]
fn the_disable_2da_probabilities_flag_is_never_lowered() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_sound_set(&mut w, c, "ss_a", false);
    assert!(!ignores_2da_probabilities(&w, c), "no project flag yet");
    set_ignores_2da_probabilities(&mut w, c);
    for (name, default) in [("ss_b", false), ("ss_c", true), ("", false)] {
        set_sound_set(&mut w, c, name, default);
        assert!(ignores_2da_probabilities(&w, c), "after {name:?}");
    }
}

/// When the creature is sent SetSoundSetMessage with a name, the creature shall immediately make it its set as
/// SetSoundSet without `default` does, then its default whatever that did, and answer it handled.
/// [HandleMessage_SetSoundSetMessage 0x006BE480: 0x006BE48E, 0x006BE49A, 0x006BE4A0; Messages::Send 0x004D20C0:
/// 0x004D20DA; Dispatch 0x004D8330: 0x004D836C]
#[test]
fn the_set_sound_set_message_sets_the_set_and_the_default() {
    struct Row {
        case: &'static str,
        name: &'static str,
        loads: &'static [&'static str],
    }
    // Each row after the creature was given "ss_own" as its default and "ss_now" as its set.
    #[rustfmt::skip]
    let rows = [
        Row { case: "a new name, loaded once", name: "ss_new", loads: &["ss_new"] },
        Row { case: "the set it has: still the default, nothing loaded", name: "ss_now", loads: &[] },
        Row { case: "the empty name: nothing loaded", name: "", loads: &[] },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_sound_set(&mut w, c, "ss_own", true);
        set_sound_set(&mut w, c, "ss_now", false);
        w.forget_told::<crate::gui::sound::SoundRequest>();
        assert!(
            handle_message_set_sound_set_message(&mut w, c, row.name),
            "{}: handled",
            row.case
        );
        assert_eq!(sound_set(&w, c), row.name, "{}", row.case);
        assert_eq!(Some(default_set(&w, c)).as_deref(), Some(row.name), "{}", row.case);
        let loads: Vec<(u32, String)> = row.loads.iter().map(|n| (c, (*n).to_owned())).collect();
        assert_eq!(loads_asked(&w), loads, "{}", row.case);
    }
}

/// If SetSoundSetMessage is sent to an object that is not a creature, or to none, then the creature shall immediately
/// answer it not handled, storing, loading and unloading nothing. [Messages::Send 0x004D20C0: 0x004D20C4, 0x004D20DB;
/// MessageRegistry::Dispatch 0x004D8330: 0x004D8375; Find 0x004D82A0; the handler filed by 0x006BFC00]
#[test]
fn the_set_sound_set_message_to_no_creature_is_not_handled() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let p = placeable(&mut w, area, Vec3::ZERO);
    let before = (w.object_records(c).unwrap(), w.object_records(p).unwrap());
    for to in [p, OBJECT_INVALID] {
        assert!(!handle_message_set_sound_set_message(&mut w, to, "ss_a"), "{to}");
    }
    set_sound_set(&mut w, p, "ss_a", true);
    assert_eq!((w.object_records(c).unwrap(), w.object_records(p).unwrap()), before);
    assert!(steps_told(w.told::<crate::gui::sound::SoundRequest>()).is_empty());
}

/// When the model is rebuilt after its appearance changed, the creature shall immediately take its default sound set
/// for its original row, and for another row apr_base's Default_Sound_Set if it has one. [BuildModel 0x006BDC70:
/// 0x006BE021-0x006BE02C, 0x006BE063-0x006BE08A; SetAppearance 0x006C1400]
#[test]
fn a_rebuilt_model_takes_its_appearances_sound_set() {
    const ORIGINAL_ROW: i32 = 3;
    const OTHER_ROW: i32 = 7;
    const NO_SET_ROW: i32 = 9;
    const SETS: crate::test_support::Tables = crate::test_support::Tables {
        strings: &[(crate::TABLE_APPEARANCE, "Default_Sound_Set", OTHER_ROW, "ss_other")],
        ..crate::test_support::Tables::NONE
    };
    struct Row {
        case: &'static str,
        appearance: i32,
        set: &'static str,
    }
    // In this order, on one creature whose default is "ss_own" and whose set a script made "ss_scripted".
    #[rustfmt::skip]
    let rows = [
        Row { case: "another row with a set: its set", appearance: OTHER_ROW, set: "ss_other" },
        Row { case: "a row with none: kept", appearance: NO_SET_ROW, set: "ss_other" },
        Row { case: "the original row: the default again", appearance: ORIGINAL_ROW, set: "ss_own" },
    ];
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_sound_set(&mut w, c, "ss_own", true);
    set_sound_set(&mut w, c, "ss_scripted", false);
    for row in rows {
        of_appearance(&mut w, c, row.appearance);
        rebuild_sound_set(&mut w, &SETS, c, ORIGINAL_ROW);
        assert_eq!(sound_set(&w, c), row.set, "{}", row.case);
    }
}

/// When a script sets a creature's racial type, the creature shall immediately rebuild its model unchanged, keeping its
/// sound set and letting no stuck projectile go; a new gender lets them go. [SETCREATURERACIALTYPE 0x0065A600:
/// 0x0065A66F; SetAppearance 0x006C1400: 0x006C15AA; SetCreatureGender 0x0065A470]
#[test]
fn a_racial_type_rebuilds_unchanged_and_keeps_the_sound_set() {
    use crate::scripting::commands::names::{SET_CREATURE_GENDER, SET_CREATURE_RACIAL_TYPE};
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_sound_set(&mut w, c, "ss_scripted", false);
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    assert!(
        !crate::game::items::equipment::stuck_removals_told(&w).contains(&c),
        "unchanged: no stuck projectile let go"
    );
    assert_eq!(sound_set(&w, c), "ss_scripted");
    call(&mut w, c, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert!(
        crate::game::items::equipment::stuck_removals_told(&w).contains(&c),
        "a new gender: a change"
    );
}
