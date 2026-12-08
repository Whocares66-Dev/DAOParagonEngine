use paragon_math::random::Randoms;

use super::bags_tests::{drain_expecting, holding, tables};
use super::*;

/// `SoundManager::LoadSoundSet` 0x005B80B0 (the lookup at 0x005B80F3, the property's getter called at 0x005B8109)
/// and `SetSoundSet` 0x006BD1EB: only a found property of 1 raises the creature's flag. 0x005B80CD / 0x005B80F3: a
/// set whose project is not held (or held as null) answers false (0x005B8111) before the getter is called, so
/// nothing is read and the flag stays down. 0x005B8109: a held project's answer is its `GetGroupProperty`'s,
/// forwarded unchanged. The value as found, a float property's bits included (1.0's are not 1), decides; a group or
/// property that is not there is `None`.
#[test]
fn load_sound_set_0x005b80b0_raises_the_flag_only_for_a_found_property_of_one() {
    for value in [-1, 0, 1, 2, 0x100, i32::MIN, i32::MAX] {
        assert_eq!(disables_2da_probabilities(Some(value)), value == 1);
    }
    assert!(!disables_2da_probabilities(Some(1.0f32.to_bits() as i32)));
    assert!(
        !disables_2da_probabilities(None),
        "no project or property: the value is never written"
    );
}

/// A line never plays twice in a row (a bag holds each line once, and a refill leaves out the line played last,
/// 0x005B8970), and every line comes up.
#[test]
fn a_line_never_repeats_at_once() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    let t = tables(4);
    let plays: Vec<i32> = (0..200)
        .map(|_| choose_line(&mut bags, &mut r, "ss_x", 1, &t).expect("probability 1 always plays"))
        .collect();
    assert!(plays.windows(2).all(|w| w[0] != w[1]));
    for line in 100..104 {
        assert!(plays.contains(&line));
    }
}

/// An entry of one line plays it, bag or no bag; of none, nothing.
#[test]
fn a_single_line_entry_plays_its_line() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(1)), Some(100));
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(0)), None);
}

/// A probability of 0 never plays; the creature that ignores probabilities always does (0x006B5740).
#[test]
fn probabilities_gate_the_line() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    let mut t = tables(1);
    t.override_probability = 0.0;
    t.type_probability = Some(0.0);
    for _ in 0..50 {
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    }
    t.ignores_probabilities = true;
    for _ in 0..50 {
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), Some(100));
    }
}

/// `ForScript_PlaySoundSet` 0x006B5740: a probability that is NaN (0x006B5A74, `TEST AH,5 / JP`) returns before the
/// roll is drawn, so the shared generator stays where it was.
#[test]
fn for_script_play_sound_set_0x006b5740_a_nan_probability_draws_no_roll() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    let before = r;
    let mut t = tables(1);
    t.override_probability = f32::NAN;
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    assert_eq!(r, before);
    t.override_probability = 0.0;
    t.type_probability = Some(f32::NAN);
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    assert_eq!(r, before);
}

/// Plays `t` (an entry of one line, 100) many times, asserting each plays exactly when the roll the exe draws,
/// `(RandomBelow(100) + 1) / 100` (0x006B5A78..0x006B5A9B), is not above `p` (0x006B5AAA), one roll drawn each.
fn plays_exactly_at_or_below(t: &EntryTables, p: f32) {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    let (mut played, mut refused) = (0, 0);
    for _ in 0..300 {
        let mut model = r;
        let roll = (model.random_below(100) + 1) as f32 / 100.0;
        let got = choose_line(&mut bags, &mut r, "ss_x", 1, t);
        assert_eq!(got, (roll <= p).then_some(100), "roll {roll} against {p}");
        assert_eq!(r, model, "one roll drawn");
        if got.is_some() {
            played += 1;
        } else {
            refused += 1;
        }
    }
    assert!(played > 0 && refused > 0, "both sides of the roll seen");
}

/// `ForScript_PlaySoundSet` 0x006B5740's gate, a row each (entry, the caller's force, the voice playing, the set):
/// - 0x006B5774 / 0x006B578C: entry 18 is forced whatever the caller's force, so the voice playing does not stop
///   it; any other keeps the caller's;
/// - 0x006B579F..0x006B57B6: an unforced line stops while the creature's voice plays; a forced one goes on;
/// - 0x006B57BC: a creature with no set stops, forced or not.
#[test]
fn for_script_play_sound_set_0x006b5740_forces_combat_death_and_stops_for_the_voice_or_no_set() {
    let death = SOUND_SET_COMBAT_DEATH;
    for (entry, force, voice_playing, set, goes_on) in [
        (death, false, false, "ss_x", Some(true)),
        (death, false, true, "ss_x", Some(true)),
        (5, false, false, "ss_x", Some(false)),
        (5, true, false, "ss_x", Some(true)),
        (5, false, true, "ss_x", None),
        (5, true, true, "ss_x", Some(true)),
        (5, false, false, "", None),
        (5, true, false, "", None),
        (death, false, false, "", None),
    ] {
        let gate = for_script_play_sound_set_gate(entry, force, voice_playing, set);
        assert_eq!(gate, goes_on, "{entry} {force} {voice_playing} {set:?}");
    }
}

/// 0x006B5860: a Count of 0 or below (a missing one reads 0) plays nothing and draws nothing, rows or no rows.
#[test]
fn for_script_play_sound_set_0x006b5740_no_count_plays_nothing() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
    let before = r;
    let mut t = tables(2);
    for count in [0, -1] {
        t.count = count;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    }
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(0)), None);
    assert_eq!(r, before, "nothing drawn");
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[7, 8]);
}

/// 0x006B58A1: row entry*100 with no StrID (or no sse_ table) plays nothing and draws nothing, a Count above 1 and
/// a bag ready included: the bag is not drawn.
#[test]
fn for_script_play_sound_set_0x006b5740_no_first_row_plays_nothing() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
    let before = r;
    for count in [1, 3] {
        let mut t = tables(count);
        t.lines[0] = None;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        t.lines.clear();
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    }
    assert_eq!(r, before, "nothing drawn");
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[7, 8]);
}

/// 0x006B58AC / 0x006B5982: a Count of 1 plays row entry*100's StrID without the bag; a StrID below 1 plays nothing
/// and draws no roll.
#[test]
fn for_script_play_sound_set_0x006b5740_one_line_plays_its_row_without_the_bag() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[7]);
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(1)), Some(100));
    let mut t = tables(1);
    for strid in [0, -3] {
        t.lines[0] = Some(strid);
        let before = r;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        assert_eq!(r, before, "no roll");
    }
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[7]);
}

/// 0x006B58BB / 0x006B58C6: with a Count above 1 the bag's line plays, not the rows', and no refill is asked.
#[test]
fn for_script_play_sound_set_0x006b5740_several_lines_play_the_bags() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
    let mut model = r;
    let mut left = vec![7, 8];
    let first = left.remove(model.crt_rand() as usize % 2);
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)), Some(first));
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)), Some(left[0]));
}

/// 0x006B58F0..0x006B5987: the bag is refilled from the rows only where every one of the Count rows has a StrID;
/// a row missing leaves no bag and plays nothing. A bag's line below 1 is drawn again after the refill call, which
/// leaves a bag that is there as it is (0x005B8970).
#[test]
fn for_script_play_sound_set_0x006b5740_refills_only_from_every_row() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    let mut t = tables(3);
    t.lines[2] = None;
    let before = r;
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    assert_eq!(r, before, "no bag made: nothing drawn");
    let line = choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)).expect("every row: refilled");
    assert!((100..103).contains(&line));

    bags.add_sound_set_entries("ss_x", 2, &[0, 0]);
    assert_eq!(
        choose_line(&mut bags, &mut r, "ss_x", 2, &tables(3)),
        None,
        "0, then the kept bag's 0"
    );
    // The bag is empty now: dropped, refilled from the rows (none is the last played 0) and drawn.
    let line = choose_line(&mut bags, &mut r, "ss_x", 2, &tables(3)).expect("refilled");
    assert!((100..103).contains(&line));
}

/// 0x006B59A6 / 0x006B5A66: an override other than 0 is the probability, over the tables and the creature's flag;
/// at or below 0 it plays nothing and draws no roll.
#[test]
fn for_script_play_sound_set_0x006b5740_an_override_is_the_probability() {
    let mut t = tables(1);
    t.override_probability = 0.4;
    t.type_probability = Some(1.0);
    t.ignores_probabilities = true;
    plays_exactly_at_or_below(&t, 0.4);
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    let before = r;
    for p in [-0.5, -1.0] {
        t.override_probability = p;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    }
    assert_eq!(r, before, "no roll");
}

/// 0x006B59B7 / 0x006B5ACB: with an override of 0, the creature that ignores probabilities plays at 1 whatever the
/// tables say, a roll still drawn.
#[test]
fn for_script_play_sound_set_0x006b5740_the_flag_plays_at_one() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    let mut t = tables(1);
    t.override_probability = 0.0;
    t.ignores_probabilities = true;
    for type_probability in [None, Some(0.0), Some(-1.0)] {
        t.type_probability = type_probability;
        let mut model = r;
        model.random_below(100);
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), Some(100));
        assert_eq!(r, model, "one roll drawn");
    }
}

/// 0x006B59E8..0x006B5A5F: with an override of 0 and the flag clear, the probability is ss_types' (0 where missing:
/// nothing plays, no roll), times the modifier at row Count where BUseProbablityModifier is above 0 (a missing
/// modifier leaves it); a product at or below 0 plays nothing.
#[test]
fn for_script_play_sound_set_0x006b5740_the_tables_probability() {
    let mut t = tables(1);
    t.override_probability = 0.0;
    t.type_probability = Some(0.5);
    t.use_modifier = 0;
    t.modifier = Some(0.0);
    plays_exactly_at_or_below(&t, 0.5);
    t.use_modifier = 1;
    t.type_probability = Some(0.25);
    t.modifier = Some(2.0);
    plays_exactly_at_or_below(&t, 0.5);
    t.modifier = None;
    t.type_probability = Some(0.3);
    plays_exactly_at_or_below(&t, 0.3);

    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    let before = r;
    t.type_probability = None;
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    t.type_probability = Some(0.5);
    t.modifier = Some(-1.0);
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    t.modifier = Some(0.0);
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
    assert_eq!(r, before, "no roll");
}

/// 0x006B5A78..0x006B5AC4: the line plays when (RandomBelow(100) + 1) / 100 is not above the probability, one draw
/// of the shared generator; a probability of 1 always plays, one of 0.01 only on the lowest roll.
#[test]
fn for_script_play_sound_set_0x006b5740_the_roll() {
    let mut t = tables(1);
    t.override_probability = 0.37;
    plays_exactly_at_or_below(&t, 0.37);
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    t.override_probability = 0.01;
    for _ in 0..300 {
        let mut model = r;
        let low = model.random_below(100) == 0;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t).is_some(), low);
    }
    t.override_probability = 1.0;
    for _ in 0..50 {
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), Some(100));
    }
}

/// 0x006B5AB3..0x006B5AC4: `PlaySoundSetVoice` is handed the force byte as 0x006B578C left it, so entry 18's line
/// stops the creature's voice though the caller forced nothing; another entry's stops it only on the caller's
/// force.
#[test]
fn for_script_play_sound_set_0x006b5740_hands_the_voice_the_adjusted_force() {
    let stops = |entry: i32, force: bool| {
        let forced = for_script_play_sound_set_gate(entry, force, false, "ss_x").expect("goes on");
        play_sound_set_voice("ss_x", 100, forced, false, |_| true, "").stop_previous
    };
    assert!(stops(SOUND_SET_COMBAT_DEATH, false));
    assert!(stops(5, true));
    assert!(!stops(5, false));
}

/// 0x006B57B6 / 0x006B57BF jump past every table read and draw (to 0x006B5B00): played in the exe's order, the
/// gate then the line, a line stopped for the voice or for the empty set leaves the bag and both generators as they
/// were, where the same line let through draws from them.
#[test]
fn for_script_play_sound_set_0x006b5740_the_gates_come_before_the_draws() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
    let play = |bags: &mut SoundSetBags, r: &mut Randoms, voice_playing: bool, set: &str| {
        for_script_play_sound_set_gate(1, false, voice_playing, set)?;
        choose_line(bags, r, "ss_x", 1, &tables(2))
    };
    let before = r;
    assert_eq!(play(&mut bags, &mut r, true, "ss_x"), None);
    assert_eq!(play(&mut bags, &mut r, false, ""), None);
    assert_eq!(r, before, "nothing drawn");
    let line = play(&mut bags, &mut r, false, "ss_x").expect("let through");
    assert!(line == 7 || line == 8);
    assert_ne!(r, before, "the bag's draw and the roll");
    let other = play(&mut bags, &mut r, false, "ss_x").expect("the bag was whole: its other line");
    assert_eq!(line + other, 15);
}

/// 0x0069FED3 (`BuildVoiceOverName` 0x007F2B70): `_f` where the leader is a woman and that event exists, else `_m`.
#[test]
fn play_sound_set_voice_0x0069fe50_event_follows_the_leader_and_the_f_event() {
    let v = play_sound_set_voice("ss_x", 12, false, true, |_| true, "");
    assert_eq!(v.event, "ss_x/VO/12_f");
    let v = play_sound_set_voice("ss_x", 12, false, true, |p| p.ends_with("_m"), "");
    assert_eq!(v.event, "ss_x/VO/12_m", "no _f event: _m");
    let v = play_sound_set_voice("ss_x", 12, false, false, |_| true, "");
    assert_eq!(v.event, "ss_x/VO/12_m", "a man leads: _m");
    let v = play_sound_set_voice("ss_x", 12, false, false, |_| false, "");
    assert_eq!(v.event, "ss_x/VO/12_m", "_m is not looked for");
}

/// 0x0069FF54: the line is played as the creature's voice whatever the force or the events there are: the function
/// has no gate of its own, and the line's event is the same forced or not. 0x0069FEFA..0x0069FF12: a forced line
/// stops the creature's voice, even where its own event is missing; 0x0069FF40: an unforced line does not stop the
/// voice itself (PlayVoice keeps it unless the line plays). 0x0069FF3F: the voice is given the reverb preset name
/// the body emitter (+0x870) holds, none where it has none.
#[test]
fn play_sound_set_voice_0x0069fe50_plays_as_the_creatures_voice_ungated() {
    for force in [false, true] {
        for exists in [false, true] {
            for reverb in ["hall", ""] {
                let v = play_sound_set_voice("ss_y", 1, force, false, |_| exists, reverb);
                let want = SoundSetVoice {
                    event: "ss_y/VO/1_m".into(),
                    stop_previous: force,
                    reverb: reverb.into(),
                };
                assert_eq!(v, want);
            }
        }
    }
    assert!(!play_sound_set_voice("ss_x", 3, false, true, |_| true, "").stop_previous);
}

/// `BuildVoiceOverName` (0x007F2B70) as 0x0069FED3 calls it: `EventExists` is asked of the `_f` event alone
/// (0x007F2C57), and only where a woman leads (0x007F2C2A).
#[test]
fn play_sound_set_voice_0x0069fe50_asks_only_for_the_f_event() {
    let asked = std::cell::RefCell::new(Vec::new());
    let exists = |p: &str| {
        asked.borrow_mut().push(p.to_owned());
        false
    };
    play_sound_set_voice("ss_x", 12, false, false, exists, "");
    assert!(asked.borrow().is_empty(), "a man leads: nothing asked");
    play_sound_set_voice("ss_x", 12, true, true, exists, "");
    assert_eq!(*asked.borrow(), ["ss_x/VO/12_f"]);
}

/// 0x0069FED3 asks `BuildVoiceOverName` (0x007F2B70) for both names (the event path's string at 0x0069FEC7, the
/// line name's at 0x0069FEC2): the voice's event is the event path, bank and all, not the bare line name.
#[test]
fn play_sound_set_voice_0x0069fe50_plays_the_event_path_not_the_line_name() {
    let v = play_sound_set_voice("ss_x", 12, false, true, |_| true, "");
    let name = crate::voice_play::build_voice_over_name("ss_x", 12, true, |_| true);
    assert_eq!(v.event, name.event);
    assert_ne!(v.event, name.line);
}
