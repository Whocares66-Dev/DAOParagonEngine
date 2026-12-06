//! The party's requirements: the picker's rows, their tints, and its stage (the figures' order, their opening poses,
//! their clips' events and their effects), the party's other half.

use super::*;
use crate::game::party::picker_entry::{
    PICKER_TINT_COLOUR, PICKER_UNAVAILABLE_TINT, PickerEntry, party_picker_entries, refresh_tint, set_tint,
};
use crate::game::party::picker_stage::{
    CrustStep, STAGE_NO_ROW_KEY, crust_step, event_passed, order_stage_entries, set_opening_poses,
};
use crate::game::party::tests_support::party_of_three;
use crate::rendering::scene_object::ObjectTint;
use crate::world::game::Data;

/// The table's tags as plain strings.
fn tags(t: &[&str]) -> Vec<String> {
    t.iter().map(|s| (*s).to_owned()).collect()
}

/// When the picker's list is built, the party shall immediately list the hero first, locked, then for each tag of the
/// module's table the pool members of that tag, or an empty seat; only creatures count. [BuildPartyPickerList 0x00638580: 0x006385B8,
/// 0x0063863F, 0x006387DF, 0x00638790, 0x00638869, 0x006388C9, 0x006388ED]
#[test]
fn the_picker_lists_the_hero_then_a_seat_a_tag() {
    let (mut w, hero, a, b) = party_of_three();
    w.get_mut(hero).unwrap().tag = "player".into();
    w.get_mut(a).unwrap().tag = "a".into();
    w.get_mut(b).unwrap().tag = "b".into();
    set_state(&mut w, b, AVAILABLE);
    let here = w.place(hero).unwrap().area;
    let outside = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
    w.get_mut(outside).unwrap().tag = "c".into();
    let none = OBJECT_INVALID;
    let entry = |creature, tag: &str, state| PickerEntry {
        creature,
        tag: tag.into(),
        state,
    };
    let me = entry(hero, "player", LOCKED_ACTIVE);
    // (case, the table's tags, the list)
    let cases = [
        ("no table: the hero alone", tags(&[]), vec![me.clone()]),
        (
            "each row filled in the table's order",
            tags(&["b", "a"]),
            vec![me.clone(), entry(b, "b", AVAILABLE), entry(a, "a", ACTIVE)],
        ),
        (
            "an unmatched row is an empty seat",
            tags(&["nobody", "a"]),
            vec![me.clone(), entry(none, "nobody", 0), entry(a, "a", ACTIVE)],
        ),
        (
            "tags compared with case",
            tags(&["A"]),
            vec![me.clone(), entry(none, "A", 0)],
        ),
        (
            "only pool members",
            tags(&["c", "a"]),
            vec![me.clone(), entry(none, "c", 0), entry(a, "a", ACTIVE)],
        ),
        (
            "the hero under its own row",
            tags(&["player"]),
            vec![me.clone(), entry(hero, "player", ACTIVE)],
        ),
    ];
    for (case, table, list) in cases {
        assert_eq!(party_picker_entries(&w, &table), list, "{case}");
        assert_eq!(party_picker_entries(&w, &table), list, "{case}: built again");
    }
    w.get_mut(b).unwrap().tag = "a".into();
    let shared: Vec<u32> = party_picker_entries(&w, &tags(&["a"]))
        .iter()
        .map(|e| e.creature)
        .collect();
    let in_pool_order: Vec<u32> = pool(&w).into_iter().filter(|&o| o == a || o == b).collect();
    assert_eq!(
        shared[1..],
        in_pool_order[..],
        "a shared tag lists every member, in the pool's order"
    );
    assert_eq!(shared.len(), 3, "and no empty seat");
    w.get_mut(b).unwrap().kind = ObjectType::Placeable;
    assert_eq!(
        party_picker_entries(&w, &tags(&["a"])),
        [me.clone(), entry(a, "a", ACTIVE)],
        "a pool member that is no creature is passed over (`GetObjectById(id)->GetCreature()`)"
    );
    w.get_mut(hero).unwrap().kind = ObjectType::Placeable;
    assert_eq!(
        party_picker_entries(&w, &tags(&["a"])),
        [entry(a, "a", ACTIVE)],
        "a hero that is no creature has no row (`GetCreatureById`)"
    );
}

/// When a picker entry's tint is set, each of its models shall immediately hold that colour with the amount as its
/// alpha. [PartyPickerEntry::SetTint 0x00765470: 0x0076548A, 0x00765495; AnimBaseWield::SetTintColor 0x00A67010,
/// SetColorAlpha 0x00A67080; AnimBase::SetTintColor 0x00A5D730, 0x00A5D74E]
#[test]
fn a_picker_entrys_tint_is_the_colour_and_the_amount_given() {
    let tint = |rgb, alpha| ObjectTint { rgb, alpha };
    // (case, the model's tint before, the colour and amount given)
    let cases = [
        ("a body", tint([0.5; 3], 0.25), [0.1, 0.2, 0.3], 0.85),
        ("a weapon", tint([0.9, 0.1, 0.1], 0.5), PICKER_TINT_COLOUR, 0.85),
        ("a bare weapon", tint([0.0; 3], 0.0), PICKER_TINT_COLOUR, 0.85),
        (
            "the colour held, a new amount",
            tint(PICKER_TINT_COLOUR, 0.85),
            PICKER_TINT_COLOUR,
            0.0,
        ),
        (
            "the amount held, a new colour",
            tint([0.4; 3], 0.1),
            [0.7, 0.8, 0.9],
            0.1,
        ),
        ("the same again", tint([0.7, 0.8, 0.9], 0.1), [0.7, 0.8, 0.9], 0.1),
    ];
    for (case, before, rgb, amount) in cases {
        let mut model = before;
        let applied = set_tint(&mut model, rgb, amount);
        assert_eq!(applied, [rgb[0], rgb[1], rgb[2], amount], "{case}");
        assert_eq!(model, tint(rgb, amount), "{case}");
    }
}

/// When a picker entry's tint is refreshed, its models shall immediately hold black at 0.85 for an UNAVAILABLE entry
/// and at 0 for any other. [PartyPickerEntry::RefreshTint 0x00765830: 0x00765839, 0x00765842, 0x0076584C; 0x00C374B0,
/// 0x00C0D700; SelectEntry 0x00766040, DeselectEntry 0x007661B0, SetOpeningPoses 0x00766B39]
#[test]
fn a_picker_entrys_refreshed_tint_marks_the_unavailable() {
    assert_eq!(PICKER_TINT_COLOUR, [0.0; 3]);
    assert_eq!(PICKER_UNAVAILABLE_TINT, 0.85);
    // (case, the state, the amount)
    let cases = [
        ("unavailable", UNAVAILABLE, 0.85),
        ("chosen", ACTIVE, 0.0),
        ("available", AVAILABLE, 0.0),
        ("suspended", SUSPENDED, 0.0),
        ("locked", LOCKED_ACTIVE, 0.0),
        ("an empty seat", 0, 0.0),
    ];
    for (case, state, amount) in cases {
        let mut body = ObjectTint {
            rgb: [0.5, 0.6, 0.7],
            alpha: 0.25,
        };
        assert_eq!(refresh_tint(&mut body, state), [0.0, 0.0, 0.0, amount], "{case}");
        assert_eq!((body.rgb, body.alpha), ([0.0; 3], amount), "{case}");
    }
    let mut body = ObjectTint {
        rgb: [0.5; 3],
        alpha: 0.0,
    };
    refresh_tint(&mut body, UNAVAILABLE);
    assert_eq!(
        refresh_tint(&mut body, AVAILABLE),
        [0.0; 4],
        "a later refresh clears it"
    );
}

/// When the picker's stage places its figures, it shall immediately order them by their table row's ID, those with no
/// row last. [SortAndPlaceEntries 0x0076AE90; operator< 0x007657C0; the insertion sort 0x00769F60; BuildEntries
/// 0x0076C170]
#[test]
fn the_stage_places_figures_by_their_table_row() {
    let mut entries = [
        (10, STAGE_NO_ROW_KEY),
        (11, 3),
        (12, 0),
        (13, STAGE_NO_ROW_KEY),
        (14, 1),
    ];
    order_stage_entries(&mut entries);
    assert_eq!(entries.map(|e| e.0), [12, 14, 11, 10, 13]);
}

/// The Animations table of the tests: TransitionTo sends 10 to 11, 11 to 12 and 20 to 21, row 40's cell is 0, row 30
/// has other columns only and row 50 a TransitionTo in another table only.
struct Transitions;

impl Data for Transitions {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (crate::tables::anim_base::ID, "TransitionTo", 10) => Some(11),
            (crate::tables::anim_base::ID, "TransitionTo", 11) => Some(12),
            (crate::tables::anim_base::ID, "TransitionTo", 20) => Some(21),
            (crate::tables::anim_base::ID, "TransitionTo", 40) => Some(0),
            (crate::tables::anim_base::ID, "Type" | "State", 30) => Some(31),
            (t, "TransitionTo", 50) if t != crate::tables::anim_base::ID => Some(51),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// When the picker opens, each figure shall immediately rest in the TransitionTo of its AddAnimation if chosen or
/// locked, else of its RemoveAnimation. [SetOpeningPoses 0x00766AB0: 0x00766B4B, 0x00766B72, 0x00766BCC;
/// GetAnimTransitionTo 0x005CA6B0]
#[test]
fn a_figure_opens_resting_after_its_add_or_remove_animation() {
    use crate::game::performing::PAUSE_ROW;
    // (case, the state, AddAnimation, RemoveAnimation, the row it rests in)
    let cases = [
        ("chosen: after its add", ACTIVE, 10, 20, 11),
        ("locked: after its add", LOCKED_ACTIVE, 10, 0, 11),
        ("available: after its remove", AVAILABLE, 10, 20, 21),
        ("unavailable: after its remove", UNAVAILABLE, 0, 20, 21),
        ("suspended", SUSPENDED, 10, 20, 21),
        ("an empty seat", 0, 10, 20, 21),
        ("read once, not followed", AVAILABLE, 0, 10, 11),
        ("a 0 cell: the pause", ACTIVE, 40, 20, PAUSE_ROW),
        ("other columns only", ACTIVE, 30, 20, PAUSE_ROW),
        ("no row", AVAILABLE, 10, 999, PAUSE_ROW),
        ("row 0", AVAILABLE, 10, 0, PAUSE_ROW),
        ("another table's only", ACTIVE, 50, 0, PAUSE_ROW),
    ];
    for (case, state, add, remove, rests) in cases {
        assert_eq!(set_opening_poses(&Transitions, state, add, remove), rests, "{case}");
    }
}

/// When a figure's clip advances, the stage shall immediately count an event as passed exactly when its time lies after
/// the old time and at or before the new. [PartyPickerEntry::Update 0x00765880, the clone's advance by dt, slot +0x110]
#[test]
fn a_clips_event_is_passed_once_per_crossing() {
    // (case, before, after, length, looping, the event's time, passed)
    const CASES: [(&str, f32, f32, f32, bool, f32, bool); 10] = [
        ("crossed", 0.1, 0.2, 1.0, false, 0.15, true),
        ("behind", 0.2, 0.3, 1.0, false, 0.15, false),
        ("the first step", 0.0, 0.016, 1.0, false, 0.0, true),
        ("crossed by dt", 0.5, 0.6, 2.0, false, 0.55, true),
        ("ahead", 0.5, 0.6, 2.0, false, 0.7, false),
        ("passed before", 0.5, 0.6, 2.0, false, 0.4, false),
        ("a wrap, before the end", 0.95, 0.02, 1.0, true, 0.98, true),
        ("a wrap, after the start", 0.95, 0.02, 1.0, true, 0.01, true),
        ("a wrap, in the middle", 0.95, 0.02, 1.0, true, 0.5, false),
        ("held at the end", 0.99, 0.99, 1.0, false, 0.99, false),
    ];
    for (case, before, after, len, repeat, at, passed) in CASES {
        assert_eq!(event_passed(before, after, len, repeat, at), passed, "{case}");
    }
}

/// The effect's cases: (case, has a row, opening, picked, was picked, holds an effect, the event's flag, what the
/// frame asks).
fn effect_cases() -> [(&'static str, bool, bool, bool, bool, bool, bool, CrustStep); 13] {
    let step = |place, start, remove| CrustStep { place, start, remove };
    // (case, has a row, opening, picked, was picked, holds an effect, the event's flag, what the frame asks)
    [
        (
            "opening chosen",
            true,
            true,
            true,
            true,
            false,
            false,
            step(true, true, false),
        ),
        (
            "opening chosen, an effect held",
            true,
            true,
            true,
            true,
            true,
            false,
            step(false, true, false),
        ),
        (
            "opening available",
            true,
            true,
            false,
            false,
            false,
            false,
            CrustStep::default(),
        ),
        (
            "picked: placed, held",
            true,
            false,
            true,
            false,
            false,
            false,
            step(true, false, false),
        ),
        (
            "picked, an effect held",
            true,
            false,
            true,
            false,
            true,
            false,
            CrustStep::default(),
        ),
        (
            "picked on the event's frame",
            true,
            false,
            true,
            false,
            false,
            true,
            step(true, true, false),
        ),
        (
            "the event, chosen",
            true,
            false,
            true,
            true,
            true,
            true,
            step(false, true, false),
        ),
        (
            "the event, let go",
            true,
            false,
            false,
            true,
            true,
            true,
            step(false, false, true),
        ),
        (
            "the event, never picked",
            true,
            false,
            false,
            false,
            true,
            true,
            step(false, false, true),
        ),
        (
            "the event, no effect",
            true,
            false,
            false,
            false,
            false,
            true,
            CrustStep::default(),
        ),
        (
            "chosen, the flag cleared",
            true,
            false,
            true,
            true,
            true,
            false,
            CrustStep::default(),
        ),
        (
            "let go alone",
            true,
            false,
            false,
            true,
            true,
            false,
            CrustStep::default(),
        ),
        ("idle", true, false, false, false, true, false, CrustStep::default()),
    ]
}

/// On the picker's opening frame, the stage shall immediately place and start the effect of a chosen or locked entry
/// whose row names one, and give any other entry none. [SetOpeningPoses 0x00766AB0, 0x00766BA3; PlaceEffect
/// 0x00765F90: 0x00765FBA, 0x00765FC1, 0x00766013]
#[test]
fn an_opening_entrys_effect_is_placed_and_started_at_once() {
    for (case, row, opening, picked, was, has, flag, asks) in effect_cases().into_iter().filter(|c| c.2) {
        assert_eq!(crust_step(row, opening, picked, was, has, flag), asks, "{case}");
    }
    for bits in 0..16u8 {
        let [opening, picked, was, flag] = [0, 1, 2, 3].map(|i| bits & (1 << i) != 0);
        assert_eq!(
            crust_step(false, opening, picked, was, false, flag),
            CrustStep::default(),
            "no row: {bits:04b}"
        );
    }
}

/// After the opening, when a picked entry's pose event sets the flag, the stage shall immediately start its held effect
/// for an entry chosen and remove it for any other. [SelectEntry 0x007660FD; PartyPickerEntry::Update 0x00765880:
/// 0x007658C4, 0x007658CA; EndEffect 0x00765400; StartHeldEffect 0x0079D810]
#[test]
fn a_picked_entrys_effect_is_placed_then_started_at_its_event() {
    for (case, row, opening, picked, was, has, flag, asks) in effect_cases().into_iter().filter(|c| !c.2) {
        assert_eq!(crust_step(row, opening, picked, was, has, flag), asks, "{case}");
    }
}
