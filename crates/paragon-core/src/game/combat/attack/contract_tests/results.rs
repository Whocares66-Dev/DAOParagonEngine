//! The attack's requirements: the two hands' results made one, the row of table 104 the swing plays for them, and the
//! swing's time (`GetSwingResults` 0x006A40D0, `Combat::MergeAttackResults` 0x0069F530, `PickNonRepeating` 0x00A3AFE0,
//! `PlayAttackAnimationRow` 0x006A41A0, `Commands::AttackEnd` 0x00746B30).

use super::*;
use crate::game::combat::attack::swing::{attack_end, merge_attack_results, swing_key, swing_results, swing_timing};
use crate::game::combat::attack::swing_row::CombatAnimPicker;
use crate::game::combat::attack::tests_support::{fight as scripted, swing_of};
use crate::game::combat::attack::turn_toward::TURN_DISABLED;
use crate::game::combat::combat_data::{WeaponSet, WeaponStyle};
use crate::game::combat::projectile::RESULT_BLOCKED;
use crate::game::swing::{NO_LIST_ANSWER, SWING_TABLE};
use crate::random::Randoms;
use crate::scripting::event_types::command_pending;
use crate::test_support::TableRows;

use crate::game::combat::attack::{RESULT_BACKSTAB as BACKSTAB, RESULT_CRITICAL as CRITICAL};
/// The weapon style of two weapons, whose mask names the hands that struck (`GetWeaponStyle` 0x006A3C30 answering 2).
const DUAL: i32 = 2;
/// The mask of every hand.
const EVERY_HAND: u8 = 3;

/// If a swing's COMMAND_PENDING leaves no result on either hand, or a deathblow on one, then the attack command shall
/// fail the command with -1 and play nothing. [GetSwingResults 0x006A40D0: 0x006A40F1, 0x006A40FD, 0x006A4106; Swing
/// 0x007A8963]
#[test]
fn a_swing_with_no_result_or_a_deathblow_fails_with_minus_one() {
    for (main, off) in [(0, 0), (RESULT_DEATHBLOW, 0), (HIT, RESULT_DEATHBLOW)] {
        for style in [0, 1, DUAL, 3] {
            assert_eq!(
                swing_results(main, off, WeaponStyle::of_number(style)),
                None,
                "{main} {off} style {style}"
            );
        }
    }
    for other in [
        0,
        HIT,
        CRITICAL,
        RESULT_MISS,
        RESULT_DEATHBLOW,
        RESULT_BLOCKED,
        BACKSTAB,
    ] {
        assert_eq!(
            swing_results(RESULT_DEATHBLOW, other, WeaponStyle::None),
            None,
            "main 4, off {other}"
        );
        assert_eq!(
            swing_results(other, RESULT_DEATHBLOW, WeaponStyle::None),
            None,
            "main {other}, off 4"
        );
    }
    // The key of a failure is result 0 over every hand, which plays nothing, a dual wielder's too (0x006A418A).
    let mut swing = swing_of(RESULT_DEATHBLOW);
    swing.hands[1].result = HIT;
    assert_eq!(swing_key(&swing, 0, WeaponStyle::of_number(DUAL)), (0, EVERY_HAND));
    for results in [None, Some((RESULT_DEATHBLOW, 0)), Some((HIT, RESULT_DEATHBLOW))] {
        let (mut s, a, t) = fight(CLOSE);
        match results {
            Some((main, off)) => answers(&mut s, a, main, off),
            None => s.listen(a, on(command_pending::KIND, command_result(1))),
        }
        attack(&mut s, a, t, 0);
        until_ended(&mut s, a);
        assert_eq!(result_heard(&mut s, a), FAILED, "{results:?}");
        assert!(s.fighters[&a].played.is_empty(), "{results:?}");
    }
}

/// When a swing's two hands have results, the attack command shall immediately merge them into the one result its clip
/// is picked by, a critical counted as a hit. [MergeAttackResults 0x0069F530; GetSwingResults 0x006A410B, 0x006A4115,
/// 0x006A4177]
#[test]
fn the_hands_results_merge_into_the_one_the_clip_is_picked_by() {
    // (case, main hand, off hand, merged)
    const CASES: [(&str, i32, i32, i32); 14] = [
        ("a lone hit", HIT, 0, HIT),
        ("a lone critical is a hit", CRITICAL, 0, HIT),
        ("a lone backstab stays one", BACKSTAB, 0, BACKSTAB),
        ("a lone off hand's backstab", 0, BACKSTAB, BACKSTAB),
        ("a lone off hand's miss", 0, RESULT_MISS, RESULT_MISS),
        ("a hit and a miss", HIT, RESULT_MISS, HIT),
        ("a critical and a miss", CRITICAL, RESULT_MISS, HIT),
        ("two misses", RESULT_MISS, RESULT_MISS, RESULT_MISS),
        ("a hit beside a backstab: no row", HIT, BACKSTAB, 0),
        ("a backstab beside a hit: no row", BACKSTAB, HIT, 0),
        ("a block and a hit: no row", RESULT_BLOCKED, HIT, 0),
        ("a lone block", RESULT_BLOCKED, 0, RESULT_BLOCKED),
        ("two criticals", CRITICAL, CRITICAL, HIT),
        ("a block and a critical: no row", RESULT_BLOCKED, CRITICAL, 0),
    ];
    for (case, main, off, merged) in CASES {
        let got = swing_results(main, off, WeaponStyle::None).map(|(result, _)| result);
        assert_eq!(got, Some(merged), "{case}");
    }
    // The merge itself, as the exe's branches give it.
    for (a, b, merged) in [
        (2, 0, 1),
        (9, 0, 9),
        (0, 3, 3),
        (1, 3, 1),
        (3, 2, 1),
        (3, 3, 3),
        (4, 3, 1),
        (1, 9, 0),
    ] {
        assert_eq!(merge_attack_results(a, b), merged, "{a} {b}");
    }
}

/// When a swing's results are taken, the attack command shall immediately give its key the mask of every hand, or for a
/// creature whose weapon style is now two weapons the hands that struck, a critical counted. [GetSwingResults
/// 0x006A4125, 0x006A412B, 0x006A4133; GetWeaponStyle 0x006A3C30]
#[test]
fn a_swings_mask_is_every_hand_but_a_dual_wielders_hands_that_struck() {
    /// Fixture: results no hand lands with (neither 1, 2, 3 nor 9).
    const OTHER: [i32; 2] = [6, 7];

    // (case, weapon style, main hand, off hand, mask)
    const CASES: [(&str, i32, i32, i32, u8); 8] = [
        ("one weapon, the main hand", 1, HIT, 0, EVERY_HAND),
        ("one weapon, the off hand", 1, 0, HIT, EVERY_HAND),
        ("no style, two backstabs", 0, BACKSTAB, BACKSTAB, EVERY_HAND),
        ("style 3, a block", 3, RESULT_BLOCKED, 0, EVERY_HAND),
        ("two weapons, the main hand", DUAL, HIT, 0, 1),
        ("two weapons, the off hand's critical", DUAL, 0, CRITICAL, 2),
        ("two weapons, a block and a critical", DUAL, RESULT_BLOCKED, CRITICAL, 2),
        ("two weapons, both", DUAL, CRITICAL, CRITICAL, EVERY_HAND),
    ];
    for (case, style, main, off, mask) in CASES {
        let got = swing_results(main, off, WeaponStyle::of_number(style)).map(|(_, mask)| mask);
        assert_eq!(got, Some(mask), "{case}");
    }
    // Two weapons: bit 0 for a main hand of 1, 2, 3 or 9, bit 1 for an off hand so; any other result sets no bit, so
    // the mask can be 0 (0x006A4135..0x006A4171).
    let dual = |main: i32, off: i32| swing_results(main, off, WeaponStyle::of_number(DUAL)).map(|(_, mask)| mask);
    for landed in [HIT, CRITICAL, RESULT_MISS, BACKSTAB] {
        assert_eq!(dual(landed, 0), Some(1), "main {landed}");
        assert_eq!(dual(0, landed), Some(2), "off {landed}");
        assert_eq!(dual(landed, RESULT_MISS), Some(EVERY_HAND), "main {landed}, off a miss");
        assert_eq!(dual(RESULT_BLOCKED, landed), Some(2), "main a block, off {landed}");
    }
    assert_eq!(dual(RESULT_BLOCKED, 0), Some(0));
    assert_eq!(dual(RESULT_BLOCKED, OTHER[1]), Some(0));
    assert_eq!(dual(OTHER[0], RESULT_BLOCKED), Some(0));
    assert_eq!(
        swing_results(RESULT_BLOCKED, 0, WeaponStyle::of_number(DUAL)),
        Some((RESULT_BLOCKED, 0))
    );
    // The style as it stands when the swing asks: a set changed to two weapons gets the per-hand mask.
    let (mut w, _, a, _) = scripted(HIT, 0);
    let swing = swing_of(HIT);
    let key = |w: &World| swing_key(&swing, 0, w.creature_data(a).combat.weapon_style());
    let mut keys = vec![key(&w)];
    for set in [WeaponSet::DualWield, WeaponSet::TwoHanded] {
        w.creature_data_mut(a).combat.set_weapon_set(set);
        keys.push(key(&w));
    }
    assert_eq!(keys, [(HIT, EVERY_HAND), (HIT, 1), (HIT, EVERY_HAND)]);
}

/// When a swing's clip is picked, the attack command shall immediately play a row of table 104 for its result and
/// hands, never the one this attacker last played for that key, each attacker its own. [PickNonRepeating 0x00A3AFE0,
/// 0x00A3B01C; Swing 0x007A8A2D]
#[test]
fn a_swing_plays_a_row_for_its_result_never_the_same_twice_running() {
    /// The table's WeaponWield of a main hand's row and of an off hand's.
    const MAIN_HAND: i32 = 1;
    const OFF_HAND: i32 = 2;
    /// The animation of the off hand's backstab row: the row makes the key's hands field two bits wide, as the game's
    /// table is (`ComputeColumnWidths` 0x00A3AE10).
    const OFF_HAND_ROW: i32 = 399;
    /// The animations of the table's three hit rows and of its one miss row.
    const HIT_ROWS: [i32; 3] = [301, 302, 303];
    const MISS_ROW: i32 = 310;
    /// The swings of the run of hits, and the picks of the two attackers' interleaved run.
    const SWINGS: usize = 12;
    const PICKS: usize = 50;
    let mut table = TableRows::default().float(crate::TABLE_APPEARANCE, "PerSpace", ANY, 0.35);
    let mut ids = vec![NO_LIST_ANSWER];
    let rows = HIT_ROWS
        .map(|row| (MAIN_HAND, row, HIT))
        .into_iter()
        .chain([(MAIN_HAND, MISS_ROW, RESULT_MISS), (OFF_HAND, OFF_HAND_ROW, BACKSTAB)]);
    for (hand, animation, result) in rows {
        let id = ids.len() as i32;
        ids.push(id);
        table = table
            .int(SWING_TABLE, "WeaponWield", id, hand)
            .int(SWING_TABLE, "AttackerResult", id, result)
            .int(SWING_TABLE, "AttackerAnimation", id, animation);
    }
    let table: &'static TableRows = Box::leak(Box::new(table.ids(SWING_TABLE, &ids)));
    // Two attackers asking the picker in turn: each never repeats its own last row.
    let mut picker = CombatAnimPicker::default();
    let mut random = Randoms::default();
    let (first, second) = (7, 8);
    let main = MAIN_HAND as u8;
    let mut last = picker.pick(table, first, HIT, main, &mut random);
    for _ in 0..PICKS {
        picker.pick(table, second, HIT, main, &mut random);
        let next = picker.pick(table, first, HIT, main, &mut random);
        assert!(HIT_ROWS.contains(&next), "a hit's row, not {next}");
        assert_ne!(next, last, "the first attacker repeats a row");
        last = next;
    }
    // Through the stage, one attack command a swing.
    let (mut s, a, t) = fight(CLOSE);
    s.data = Some(table);
    let body = s.fighters.get_mut(&a).unwrap();
    for row in HIT_ROWS.into_iter().chain([MISS_ROW]) {
        body.clips.insert(row, CLIP);
    }
    let swung = |s: &mut Stage, forced: i32| {
        s.fighters.get_mut(&a).unwrap().played.clear();
        attack(s, a, t, forced);
        until_swing(s, a);
        let played = s.fighters[&a].played.clone();
        until_ended(s, a);
        assert_eq!(played.len(), 1, "one clip a swing: {played:?}");
        played[0]
    };
    let mut last = None;
    for _ in 0..SWINGS {
        let row = swung(&mut s, HIT);
        assert!(HIT_ROWS.contains(&row), "a hit plays a hit's row, not {row}");
        assert_ne!(Some(row), last, "the same row twice running");
        last = Some(row);
    }
    assert_eq!(swung(&mut s, RESULT_MISS), MISS_ROW);
}

/// After the first swing reads table 104, the attack command shall pick every later swing's row from the rows first
/// filed, until the game ends, and play that row's AttackerAnimation. [CombatAnimTable::Load 0x00A3B240, from
/// Initialize 0x007AB8D0; the row's AttackerAnimation read at the swing, 0x007A8A47]
#[test]
fn the_swing_table_is_read_at_the_first_swing_and_kept() {
    /// A main hand's hit and the mask of a creature that holds one weapon.
    const MAIN_HAND: u8 = 1;
    /// Fixture: hands no swing of the attacker's has.
    const OFF_HAND: i32 = 2;
    /// The animations of the fixture's three rows for a main hand's hit.
    const HIT_ROWS: [i32; 3] = [10, 11, 12];
    /// Fixture: the attacker's id.
    const ATTACKER: u32 = 7;
    let table = |hands: i32| {
        let mut table = TableRows::default();
        let mut ids = vec![NO_LIST_ANSWER];
        for (index, animation) in HIT_ROWS.into_iter().enumerate() {
            let row = index as i32 + 1;
            ids.push(row);
            table = table
                .int(SWING_TABLE, "WeaponWield", row, hands)
                .int(SWING_TABLE, "AttackerResult", row, HIT)
                .int(SWING_TABLE, "AttackerAnimation", row, animation);
        }
        table.ids(SWING_TABLE, &ids)
    };
    let mut picker = CombatAnimPicker::default();
    let mut random = Randoms::default();
    picker.pick(&table(i32::from(MAIN_HAND)), ATTACKER, HIT, MAIN_HAND, &mut random);
    // Filed again from these cells, no row would be the main hand's.
    let later = picker.pick(&table(OFF_HAND), ATTACKER, HIT, MAIN_HAND, &mut random);
    assert!(HIT_ROWS.contains(&later), "{later}");
}

/// When a swing's clip begins, the attack command shall immediately give it the scripts' duration when above 0, else
/// the clip's length less a fifth truncated to whole ms, to within two steps. [PlayAttackAnimationRow 0x006A41A0,
/// 0x006A41FE, 0x006A423E; BlendLength 0x00694FE0; Swing 0x007A87C0]
#[test]
fn a_swing_lasts_the_scripts_duration_or_the_clip_less_its_blend() {
    /// Fixture: the float tolerance of a time in seconds.
    const TOLERANCE: f32 = 1e-6;
    // (case, the scripts' duration ms, the clip's length s, the swing's seconds, its fade s, its clip speed)
    #[rustfmt::skip]
    const CASES: [(&str, i32, Option<f32>, f32, Option<f32>, f32); 12] = [
        ("the clip less a fifth", 0, Some(2.0), 1.6, Some(0.4), 1.0),
        ("a duration fits the clip to it", 1500, Some(2.5), 1.5, Some(0.3), (2.5 - 0.3) / 1.5),
        ("a duration of 1000 fades a fifth of it", 1000, Some(2.0), 1.0, Some(0.2), (2.0 - 0.2) / 1.0),
        ("a duration below 0 is none", -1000, Some(2.0), 1.6, Some(0.4), 1.0),
        ("one millisecond is a duration", 1, Some(2.0), 0.001, Some(0.0), 2.0 / 0.001),
        ("a 1999 ms clip fades 399 ms", 0, Some(1.9995), 1.6, Some(0.399), 1.0),
        ("a 4 ms clip fades at once", 0, Some(0.004), 0.004, Some(0.0), 1.0),
        ("a 2.5 s clip less its fifth", 0, Some(2.5), 2.0, Some(0.5), 1.0),
        ("a clip shorter than the duration slowed to it", 1500, Some(0.5), 1.5, Some(0.3), 0.2 / 1.5),
        ("a clip longer than the duration sped to it", 1500, Some(4.0), 1.5, Some(0.3), 3.7 / 1.5),
        ("no clip: the duration", 1000, None, 1.0, None, 1.0),
        ("no clip, no duration: none", 0, None, 0.0, None, 1.0),
    ];
    for (case, duration, length, seconds, fade, speed) in CASES {
        let t = swing_timing(duration, length);
        assert_eq!(t.length_ms, (seconds * 1000.0).round() as i32, "{case}: {t:?}");
        match (t.fade, fade) {
            (Some(got), Some(want)) => assert!((got - want).abs() < TOLERANCE, "{case}: {t:?}"),
            (got, want) => assert_eq!(got, want, "{case}"),
        }
        if length.is_some() {
            assert!((t.speed - speed).abs() < speed * TOLERANCE, "{case}: {t:?}");
        }
    }
    assert_eq!(
        [1999, 2000, 4].map(|ms| crate::game::performing::blend_length(ms, crate::game::performing::BLEND_CODE_FIFTH)),
        [399, 400, 0]
    );
    // Through the stage: the clip less its blend, then the scripts' duration; the command ends with success after.
    let lasted = |s: &mut Stage, a: u32| {
        let began = until_swing(s, a);
        until_ended(s, a) - began
    };
    let steps = 2.0 * FRAME_MS / 1000.0;
    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    let time = lasted(&mut s, a);
    assert!((SWING..=SWING + steps).contains(&time), "{time}");
    assert_eq!(s.completes(a), [(ATTACK, SUCCESSFUL)]);
    let (mut s, a, t) = fight(CLOSE);
    let mut ops = set_results(HIT, 0);
    ops.extend(set_duration(DURATION));
    ops.extend(command_result(1));
    s.listen(a, on(command_pending::KIND, ops));
    attack(&mut s, a, t, 0);
    let time = lasted(&mut s, a);
    assert!((DURATION..=DURATION + steps).contains(&time), "{time}");
    assert_eq!(result_heard(&mut s, a), SUCCESSFUL);
}

/// When an attack command ends, the attack command shall immediately play the ranged pause only for an attacker with a
/// ranged weapon whose command did not succeed. [AttackEnd 0x00746B30]
#[test]
fn an_attacks_end_pauses_a_ranged_attacker_unless_it_succeeded() {
    // (case, the command's status, ranged, pauses)
    const CASES: [(&str, i32, bool, bool); 4] = [
        ("a failed shot", FAILED, true, true),
        ("a shot whose turn was disabled", TURN_DISABLED, true, true),
        ("a shot that succeeded", SUCCESSFUL, true, false),
        ("a failed melee attack", FAILED, false, false),
    ];
    for (case, status, ranged, pauses) in CASES {
        assert_eq!(attack_end(status, ranged), pauses, "{case}");
    }
}

#[test]
fn audit_ai_swing_without_anim_base_or_duration_has_zero_length() {
    // PlayAttackAnimationRow 0x006A41A0 falls back to 107. With no anim base AnimationLength
    // 0x00694E50 returns zero, as does BlendLength(0, -2) 0x00694FE0.
    assert_eq!(swing_timing(0, None).length_ms, 0);
}
