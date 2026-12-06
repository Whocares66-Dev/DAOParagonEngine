//! Tests of the achievement commands: records, unlocks, counters, notifications, completion and the offline table.

use super::*;

/// An achievement unlocks when its count reaches the threshold the table gives, once, and its count stops there
/// (`ForScript_IncrementAchievementCountByID` 0x0047EB30); an id the table has no row for does nothing.
#[test]
fn an_achievement_counter_unlocks_at_its_threshold_once() {
    const TABLE: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(268, "UnlockedAt", 7, 5)],
        strings: &[(268, "AchievementID", 7, "ACH"), (268, "AchievementID", 8, "ACH")],
        ..crate::test_support::Tables::NONE
    };
    let mut world = World::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(&TABLE);
    // (id, by) per call, the answer of each collected.
    let mut answers = Vec::new();
    for (id, by) in [(7, 3), (7, 3), (7, 3), (8, 1), (9, 1)] {
        let script = Arc::new(Script::assemble(
            "test",
            vec![int(by), int(id), action(INCREMENT_ACHIEVEMENT_COUNT_BY_ID, 2), Op::Retn],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        answers.extend(machine.stack().iter().cloned());
    }
    assert_eq!(
        answers,
        [
            Value::Int(0),
            Value::Int(1),
            Value::Int(0),
            Value::Int(1),
            Value::Int(0)
        ]
    );
    assert!(world.interface().achievements.contains(&7));
    assert_eq!(world.interface().achievement_counts[&7], 5);
    assert!(!world.interface().achievement_counts.contains_key(&9));
}

/// One record serves an achievement's row and its name (`UnlockAchievementByIndex` 0x0047DAC0 sets the one byte both
/// `GetHasAchievementByID` and `GetHasAchievement` read): unlocking by id makes it had by name, and by name had by id; a name
/// the table lacks, or a row with no name, is no record and unlocks nothing.
#[test]
fn an_achievement_unlocked_by_id_is_had_by_name_and_the_other_way() {
    struct Table;
    impl crate::world::game::Data for Table {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            let names = ["ACH_A", "ACH_B", ""];
            (table == 268 && column == "AchievementID")
                .then(|| names.get((row - 7) as usize).map(|n| (*n).to_owned()))
                .flatten()
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == 268).then_some(3)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == 268).then_some(7 + index)
        }
    }
    let mut world = World::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(&Table);
    let mut ask = |ops: Vec<Op>| {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    };
    ask(vec![int(7), action(UNLOCK_ACHIEVEMENT_BY_ID, 1), Op::Retn]);
    ask(vec![s("ACH_B"), action(UNLOCK_ACHIEVEMENT, 1), Op::Retn]);
    ask(vec![s("NOT_A_RECORD"), action(UNLOCK_ACHIEVEMENT, 1), Op::Retn]);
    ask(vec![int(9), action(UNLOCK_ACHIEVEMENT_BY_ID, 1), Op::Retn]);
    let mut by_name = |n: &str| ask(vec![s(n), action(GET_HAS_ACHIEVEMENT, 1), Op::Retn]);
    assert_eq!(by_name("ACH_A"), [Value::Int(1)], "unlocked by id, had by name");
    assert_eq!(by_name("NOT_A_RECORD"), [Value::Int(0)]);
    let mut by_id = |id| ask(vec![int(id), action(GET_HAS_ACHIEVEMENT_BY_ID, 1), Op::Retn]);
    assert_eq!(by_id(8), [Value::Int(1)], "unlocked by name, had by id");
    assert_eq!(by_id(9), [Value::Int(0)], "a row with no name has no record");
}

/// The achievements table of the `UnlockAchievementByIndex` (0x0047DAC0) tests: row 7 named `ACH_A`, row 9 with an empty
/// name, no row 8; so the records run from 0 to 9, 8 the default one (no name) and none past 9. `UnlockedAt` is empty (1).
fn achievement_rows() -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .text(crate::gui::script_commands::ACHIEVEMENTS, "AchievementID", 7, "ACH_A")
        .text(crate::gui::script_commands::ACHIEVEMENTS, "AchievementID", 9, "")
        .ids(crate::gui::script_commands::ACHIEVEMENTS, &[7, 9])
}

/// Runs one command with its arguments over the achievements table above; the stack it leaves.
fn achievement_command(world: &mut World, command: u16, args: Vec<Op>) -> Vec<Value> {
    let rows = achievement_rows();
    let n = args.len() as u8;
    let mut ops: Vec<Op> = args.into_iter().rev().collect();
    ops.push(action(command, n));
    ops.push(Op::Retn);
    execute(world, Some(&rows), ops).unwrap().1
}

/// GetHasAchievementByID's answer for an id.
fn has_achievement_by_id(world: &mut World, id: i32) -> Vec<Value> {
    achievement_command(world, GET_HAS_ACHIEVEMENT_BY_ID, vec![int(id)])
}

/// A record with a name is unlocked (+0x10C, 0x0047DB69), had by id and by name alike.
#[test]
fn unlock_achievement_by_index_unlocks_a_named_record() {
    let mut world = World::default();
    achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(7)]);
    assert_eq!(has_achievement_by_id(&mut world, 7), [Value::Int(1)]);
    assert_eq!(
        achievement_command(&mut world, GET_HAS_ACHIEVEMENT, vec![s("ACH_A")]),
        [Value::Int(1)]
    );
}

/// A record whose name is empty (+0x14 == 0, 0x0047DB53) stays locked: one whose row names nothing, and the default record
/// of an id with no row below the largest.
#[test]
fn unlock_achievement_by_index_leaves_a_nameless_record_locked() {
    let mut world = World::default();
    achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(9)]);
    achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(8)]);
    assert_eq!(has_achievement_by_id(&mut world, 9), [Value::Int(0)]);
    assert_eq!(has_achievement_by_id(&mut world, 8), [Value::Int(0)]);
    assert!(world.interface().achievements.is_empty());
    assert!(world.interface().achievement_names.is_empty());
}

/// An id at or past the records' count, or negative (compared unsigned, 0x0047DB29), unlocks nothing.
#[test]
fn unlock_achievement_by_index_past_the_records_does_nothing() {
    let mut world = World::default();
    for id in [10, 11, -1] {
        achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(id)]);
    }
    assert!(world.interface().achievements.is_empty());
    assert!(world.interface().achievement_names.is_empty());
    assert!(world.interface().achievement_counts.is_empty());
}

/// A record already unlocked (0x0047DB3E) stays as it is: unlocked again, still had once, by id and by name.
#[test]
fn unlock_achievement_by_index_leaves_an_unlocked_record_as_it_is() {
    let mut world = World::default();
    achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(7)]);
    achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(7)]);
    assert_eq!(has_achievement_by_id(&mut world, 7), [Value::Int(1)]);
    assert_eq!(world.interface().achievements.len(), 1);
    assert_eq!(world.interface().achievement_names.len(), 1);
}

/// IncrementAchievementCountByID (0x0047EB30) answers TRUE where the record was locked before its call (+0x10C read at
/// 0x0047EB79), even when the unlock refuses a record with no name: that record stays locked and answers TRUE again.
#[test]
fn an_increment_on_a_nameless_record_answers_true_each_time_and_it_stays_locked() {
    let mut world = World::default();
    for id in [8, 9] {
        for _ in 0..2 {
            assert_eq!(
                achievement_command(&mut world, INCREMENT_ACHIEVEMENT_COUNT_BY_ID, vec![int(id), int(1)]),
                [Value::Int(1)],
                "record {id}"
            );
        }
        assert_eq!(has_achievement_by_id(&mut world, id), [Value::Int(0)], "record {id}");
    }
}

/// A record UnlockAchievementByID unlocked is no longer locked for IncrementAchievementCountByID: reaching its target
/// answers FALSE (0x0047EBD8).
#[test]
fn an_increment_on_a_record_unlocked_by_id_answers_false() {
    let mut world = World::default();
    achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(7)]);
    assert_eq!(
        achievement_command(&mut world, INCREMENT_ACHIEVEMENT_COUNT_BY_ID, vec![int(7), int(1)]),
        [Value::Int(0)]
    );
    assert_eq!(has_achievement_by_id(&mut world, 7), [Value::Int(1)]);
}

/// UnlockAchievementByID (0x00651CB0) drops the unlock's answer: the script gets nothing back.
#[test]
fn unlock_achievement_by_id_pushes_nothing() {
    let mut world = World::default();
    assert!(achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(7)]).is_empty());
    assert!(achievement_command(&mut world, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(9)]).is_empty());
}

/// The achievements table of `UnlockAchievementByName`'s tests: rows in the order ids 9, 3, 5, 7, named "DUP", "ACH_A",
/// "DUP" and "" (a row with no name).
fn named_achievements() -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .text(268, "AchievementID", 9, "DUP")
        .text(268, "AchievementID", 5, "DUP")
        .text(268, "AchievementID", 3, "ACH_A")
        .text(268, "AchievementID", 7, "")
        .ids(268, &[9, 3, 5, 7])
}

/// Runs `UnlockAchievement(name)` against [`named_achievements`] and answers what it left on the script's stack.
fn unlock_by_name(world: &mut World, name: &str) -> Vec<Value> {
    let ops = vec![s(name), action(UNLOCK_ACHIEVEMENT, 1), Op::Retn];
    execute(world, Some(&named_achievements()), ops).unwrap().1
}

/// An empty name unlocks nothing (`UnlockAchievementByName` 0x0047D7C0 returns at once on a length of 0, 0x0047D7F9), even
/// with a row of the table whose name is empty. A name no record has unlocks nothing (the records' walk ends at
/// 0x0047D837 and returns). The name is compared exactly (`std::operator==` 0x004C0DE0 at 0x0047D872): another case is no
/// record.
#[test]
fn unlock_achievement_by_a_name_no_record_has_unlocks_nothing() {
    for name in ["", "ACH_NONE", "ach_a"] {
        let mut world = World::default();
        unlock_by_name(&mut world, name);
        assert!(world.interface().achievements.is_empty(), "{name:?}");
        assert!(world.interface().achievement_names.is_empty(), "{name:?}");
    }
}

/// A record's name unlocks that record (+0x10C set at 0x0047D912): its id and its name are both had. Of two records with
/// the same name, the smaller id is unlocked whatever the rows' order: the records are walked from index 0 up
/// (0x0047D80C..0x0047D884), each at its row's id, and the first match ends the walk. A record already unlocked is left as
/// it is (0x0047D8C4: +0x10C set returns at once): unlocking it again unlocks no other. UnlockAchievement answers the
/// script nothing: its handler drops the result (CALL 0x0047D7C0 at 0x00651C72, then 0x00651CB5), found or not.
#[test]
fn unlock_achievement_by_name_unlocks_the_first_record_of_the_name_once_and_pushes_nothing() {
    let mut world = World::default();
    assert!(unlock_by_name(&mut world, "ACH_A").is_empty());
    assert_eq!(world.interface().achievements.iter().copied().collect::<Vec<_>>(), [3]);
    assert!(world.interface().achievement_names.contains("ACH_A"));
    assert!(unlock_by_name(&mut world, "ACH_A").is_empty());
    assert!(unlock_by_name(&mut world, "ACH_NONE").is_empty());
    let mut world = World::default();
    unlock_by_name(&mut world, "DUP");
    assert_eq!(world.interface().achievements.iter().copied().collect::<Vec<_>>(), [5]);
    unlock_by_name(&mut world, "DUP");
    assert_eq!(world.interface().achievements.iter().copied().collect::<Vec<_>>(), [5]);
    assert_eq!(world.interface().achievement_names.len(), 1);
}

/// `OnlineFeatures::HasAchievementByName` (0x0047A610) over [`named_achievements`].
fn has_by_name(world: &World, name: &str) -> bool {
    world
        .interface()
        .has_achievement_by_name(Some(&named_achievements()), name)
}

/// A record whose name is the string answers its unlocked byte (+0x10C, 0x0047A6D4): still locked, false; unlocked, true.
/// The name is compared exactly (`std::operator==` 0x004C0DE0 at 0x0047A68A): another case, or a prefix, is no record.
#[test]
fn has_achievement_by_name_answers_the_unlocked_byte_of_the_record_named_exactly() {
    let mut world = World::default();
    assert!(!has_by_name(&world, "ACH_A"));
    unlock_by_name(&mut world, "ACH_A");
    assert!(has_by_name(&world, "ACH_A"));
    assert!(!has_by_name(&world, "ach_a"));
    assert!(!has_by_name(&world, "ACH"));
    assert!(!has_by_name(&world, "ACH_A "));
}

/// A name no record has is false (the walk ends at the records' count, `XOR AL, AL` at 0x0047A6F5), even where the name
/// is among the names held (a profile's unlocked name the table lacks).
#[test]
fn has_achievement_by_a_name_no_record_has_is_false() {
    let mut world = World::default();
    world
        .interface_mut()
        .set_achievements(&["ACH_NONE".to_owned()], &[], &[]);
    assert!(!has_by_name(&world, "ACH_NONE"));
}

/// Of two records with the same name the first by index, the smallest id, answers (the walk from index 0, ending at the
/// first match, 0x0047A691): the other being unlocked does not count.
#[test]
fn has_achievement_by_a_shared_name_answers_the_smallest_ids_record() {
    let mut world = World::default();
    world.interface_mut().unlock_achievement(9, "DUP".to_owned());
    assert!(!has_by_name(&world, "DUP"), "id 9 unlocked, id 5 locked");
    world.interface_mut().unlock_achievement(5, "DUP".to_owned());
    assert!(has_by_name(&world, "DUP"));
}

/// With no records (no achievements table: the array's pointer, +0x6EF4, null at 0x0047A628) every name is false, whatever
/// the sets hold.
#[test]
fn has_achievement_by_name_with_no_records_is_false() {
    const NO_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        ..crate::test_support::Tables::NONE
    };
    let mut world = World::default();
    world.interface_mut().unlock_achievement(3, "ACH_A".to_owned());
    assert!(!world.interface().has_achievement_by_name(Some(&NO_TABLES), "ACH_A"));
}

/// GetHasAchievement (0x00651CF0) answers `HasAchievementByName`'s rule as an int: of a shared name the smallest id's record,
/// so a larger id unlocked alone answers 0, and the smallest unlocked answers 1.
#[test]
fn get_has_achievement_answers_has_achievement_by_name() {
    let ask = |world: &mut World, name: &str| {
        let ops = vec![s(name), action(GET_HAS_ACHIEVEMENT, 1), Op::Retn];
        execute(world, Some(&named_achievements()), ops).unwrap().1
    };
    let mut world = World::default();
    world.interface_mut().unlock_achievement(9, "DUP".to_owned());
    assert_eq!(ask(&mut world, "DUP"), [Value::Int(0)]);
    world
        .interface_mut()
        .set_achievements(&["ACH_NONE".to_owned()], &[], &[]);
    assert_eq!(ask(&mut world, "ACH_NONE"), [Value::Int(0)]);
    unlock_by_name(&mut world, "DUP");
    assert_eq!(ask(&mut world, "DUP"), [Value::Int(1)]);
}

/// A specialization unlocked raises a notification of its own kind with the class row's name and icon, an area unlocked one
/// with the name and image as given (`ForScript_ShowSpecUnlockedNotification` 0x00628E10, `ForScript_ShowAreaUnlockedNotification`
/// 0x00629360); neither is dropped as "nothing yet".
#[test]
fn unlock_notifications_reach_the_hosts_alerts() {
    use crate::gui::AlertRequest::UberNotification;
    let classes = crate::test_support::Fixture::default()
        .tables(
            crate::test_support::TableRows::default()
                .int(3, "NameStrRef", 5, 42)
                .text(3, "Icon", 5, "ico_spec"),
        )
        .strings(crate::test_support::Strings::default().string(42, "Templar"));
    let mut world = World::default();
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(&classes);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            int(5),
            action(SHOW_SPEC_UNLOCKED_NOTIFICATION, 1),
            int(99),
            action(SHOW_SPEC_UNLOCKED_NOTIFICATION, 1),
            s("img"),
            s("Orzammar"),
            action(SHOW_AREA_UNLOCKED_NOTIFICATION, 2),
            Op::Retn,
        ],
    ));
    machine.run(&script, &mut functions).unwrap();
    let kinds = |t: &str, i: &str| (t.to_owned(), i.to_owned());
    let got: Vec<(i32, (String, String))> = world
        .told::<crate::gui::AlertRequest>()
        .iter()
        .map(|r| match r {
            UberNotification { kind, text, icon } => (*kind, kinds(text, icon)),
            other => panic!("{other:?}"),
        })
        .collect();
    use crate::gui::panels::approval::{ALERT_AREA_UNLOCKED, ALERT_SPEC_UNLOCKED};
    assert_eq!(
        got,
        [
            (ALERT_SPEC_UNLOCKED, kinds("Templar", "ico_spec")),
            (ALERT_SPEC_UNLOCKED, kinds("", "")),
            (ALERT_AREA_UNLOCKED, kinds("Orzammar", "img")),
        ]
    );
}

/// ShowSpecUnlockedNotification (0x00663B80): a top cell that is no int, or an empty stack, fails StackPopInteger (`JNZ` at
/// 0x00663B9A not taken) and the command returns -639 before `ForScript_ShowSpecUnlockedNotification` is called: the script
/// fails and no notification is queued.
#[test]
fn show_spec_unlocked_notification_fails_on_a_cell_that_is_no_int() {
    for pushed in [vec![s("5")], vec![]] {
        let mut world = World::default();
        assert!(call(&mut world, pushed, SHOW_SPEC_UNLOCKED_NOTIFICATION, 1).is_err());
        assert!(
            world.told::<crate::gui::AlertRequest>().is_empty(),
            "{:?}",
            world.told::<crate::gui::AlertRequest>()
        );
    }
}

/// ShowAreaUnlockedNotification run over the given cells with `args` arguments: the stack left, or the run's error.
fn show_area_unlocked(world: &mut World, pushed: Vec<Op>, args: u8) -> Result<Vec<Value>, String> {
    call(world, pushed, SHOW_AREA_UNLOCKED_NOTIFICATION, args)
}

/// Whether the one alert queued is the area-unlocked notification of `text` and `icon`.
fn one_area_alert(world: &World, text: &str, icon: &str) -> bool {
    use crate::gui::AlertRequest::UberNotification;
    let kind = crate::gui::panels::approval::ALERT_AREA_UNLOCKED;
    matches!(
        world.told::<crate::gui::AlertRequest>().as_slice(),
        [UberNotification { kind: k, text: t, icon: i }] if *k == kind && t == text && i == icon
    )
}

/// ShowAreaUnlockedNotification (0x00663BD0): a name cell that is no string, or an empty stack, fails StackPopString (`JNZ`
/// at 0x00663C2E not taken): -639, the script fails and no notification is queued. With two arguments an image cell that
/// is no string fails the command too (`JZ` at 0x00663C6E to 0x00663C30), before any notification.
#[test]
fn show_area_unlocked_notification_fails_on_a_name_or_an_image_that_is_no_string() {
    for (case, pushed, args) in [
        ("name an int, image a string", vec![s("img"), int(5)], 2),
        ("name an int, no image", vec![int(5)], 1),
        ("empty stack", vec![], 2),
        ("image an int", vec![int(3), s("Orzammar")], 2),
    ] {
        let mut world = World::default();
        assert!(show_area_unlocked(&mut world, pushed, args).is_err(), "{case}");
        assert!(
            world.told::<crate::gui::AlertRequest>().is_empty(),
            "{case}: {:?}",
            world.told::<crate::gui::AlertRequest>()
        );
    }
}

/// ShowAreaUnlockedNotification (0x00663BD0): a call of one argument pops no image (`CMP argc,1 / JLE` at 0x00663C55): the
/// notification has the name and an empty icon, and the cell under the name stays.
#[test]
fn show_area_unlocked_notification_of_one_argument_has_an_empty_image() {
    let mut world = World::default();
    let stack = show_area_unlocked(&mut world, vec![s("under"), s("Orzammar")], 1).unwrap();
    assert_eq!(stack, [Value::String(Arc::from("under"))]);
    assert!(
        one_area_alert(&world, "Orzammar", ""),
        "{:?}",
        world.told::<crate::gui::AlertRequest>()
    );
}

/// ShowAreaUnlockedNotification (0x00663BD0): the first string popped (0x00663C27) is the notification's text and the second
/// (0x00663C67) its icon, as given, in a type 10 notification (`PUSH 0xa` at 0x006293B2 of 0x00629360, called at 0x00663C8B).
#[test]
fn show_area_unlocked_notification_queues_the_name_and_the_image_as_type_10() {
    let mut world = World::default();
    show_area_unlocked(&mut world, vec![s("img"), s("Orzammar")], 2).unwrap();
    assert!(
        one_area_alert(&world, "Orzammar", "img"),
        "{:?}",
        world.told::<crate::gui::AlertRequest>()
    );
}

/// ShowAreaUnlockedNotification (0x00663BD0) answers 0 (`XOR EAX,EAX` at 0x00663CAE) and pushes nothing: with both strings
/// popped the cell under them is all that is left.
#[test]
fn show_area_unlocked_notification_pushes_nothing() {
    let mut world = World::default();
    let stack = show_area_unlocked(&mut world, vec![int(7), s("img"), s("Orzammar")], 2).unwrap();
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(world.told::<crate::gui::AlertRequest>().len(), 1);
}

/// SetGameCompletionPercentage run over the given cells with one argument: the result and the stack left.
fn set_completion(world: &mut World, pushed: Vec<Op>) -> (Result<(), String>, Vec<Value>) {
    match call(world, pushed, SET_GAME_COMPLETION_PERCENTAGE, 1) {
        Ok(stack) => (Ok(()), stack),
        Err(e) => (Err(e), Vec::new()),
    }
}

/// SetGameCompletionPercentage (0x00663CD0): a cell that is no float, or an empty stack, fails StackPopFloat (`JNZ` at
/// 0x00663CE7 not taken): -639, and the completion stored before stays.
#[test]
fn set_game_completion_percentage_fails_on_a_cell_that_is_no_float() {
    for pushed in [vec![int(50)], vec![s("50")], vec![]] {
        let mut world = World::default();
        world.interface_mut().completion = 30.0;
        let (result, _) = set_completion(&mut world, pushed);
        assert!(result.is_err());
        assert_eq!(world.interface().completion, 30.0);
    }
}

/// SetGameCompletionPercentage (0x00663CD0 over 0x0073BF80): a value between 0 and 100 is stored as given. In
/// ForScript_SetGameCompletionPercentage (0x0073BF80) 0 or less (`TEST AH,0x41` at 0x0073BF8A and 0x0073BFB2) is stored as
/// the FLDZ's +0.0 (0x0073BF80): -0.0 too, so the record's percentage never reads "-0". A NaN compares unordered (C0 and
/// C3 set), so `TEST AH,0x41` at 0x0073BF8A takes it as not above 0 and +0.0 is stored. Each call replaces the
/// percentage (slot +0x54 at 0x0073BFE4), down as well as up. 100 or more is stored as 100 (`JP` at 0x0073BFAC, the
/// constant at 0x00AE752C). The command answers 0 (`XOR EAX,EAX` at 0x00663D1D) and pushes nothing: the cell under the
/// float is all that is left.
#[test]
fn set_game_completion_percentage_stores_the_value_clamped_to_0_to_100() {
    let mut world = World::default();
    for x in [0.5, 42.25, 99.75] {
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion, x);
    }
    for x in [0.0, -0.0, -5.0, f32::NEG_INFINITY, f32::NAN, -f32::NAN] {
        world.interface_mut().completion = 30.0;
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion.to_bits(), 0.0f32.to_bits(), "{x}");
        assert_eq!(world.interface().completion.to_string(), "0");
    }
    for (x, stored) in [(80.0, 80.0), (20.0, 20.0), (150.0, 100.0), (-1.0, 0.0), (55.5, 55.5)] {
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion, stored, "{x}");
    }
    for x in [100.0, 100.5, 1e9, f32::INFINITY] {
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion, 100.0, "{x}");
    }
    let (result, stack) = set_completion(&mut world, vec![int(7), float(40.0)]);
    result.unwrap();
    assert_eq!(stack, [Value::Int(7)]);
}

/// ShowSpecUnlockedNotification (0x00663B80) answers 0 (`XOR EAX,EAX` at 0x00663BBF) and pushes nothing: the cell under the
/// class is left as it was, and one notification is queued for one call, even with no tables.
#[test]
fn show_spec_unlocked_notification_pushes_nothing() {
    use crate::gui::AlertRequest::UberNotification;
    let mut world = World::default();
    let (_, stack) = run(
        &mut world,
        vec![int(7), int(3), action(SHOW_SPEC_UNLOCKED_NOTIFICATION, 1), Op::Retn],
    );
    assert_eq!(stack, [Value::Int(7)]);
    let kind = crate::gui::panels::approval::ALERT_SPEC_UNLOCKED;
    assert!(
        matches!(
            world.told::<crate::gui::AlertRequest>().as_slice(),
            [UberNotification { kind: k, text, icon }] if *k == kind && text.is_empty() && icon.is_empty()
        ),
        "{:?}",
        world.told::<crate::gui::AlertRequest>()
    );
}

/// An achievements table of the tests of `OnlineFeatures::InitializeOfflineAchievements` (0x00486B80): its rows in order,
/// each its `ID`, its `AchievementID` and its `UnlockedAt`; the default [`TableRows`](crate::test_support::TableRows) for no table at all.
fn offline_table(rows: Vec<(i32, String, Option<i32>)>) -> crate::test_support::TableRows {
    let ids: Vec<i32> = rows.iter().map(|r| r.0).collect();
    let mut table = crate::test_support::TableRows::default().ids(268, &ids);
    for (id, name, at) in rows {
        table = table.text(268, "AchievementID", id, &name);
        if let Some(at) = at {
            table = table.int(268, "UnlockedAt", id, at);
        }
    }
    table
}

/// [`offline_table`] of rows given as (ID, AchievementID, UnlockedAt).
fn offline_rows(rows: &[(i32, &str, Option<i32>)]) -> crate::test_support::TableRows {
    offline_table(rows.iter().map(|&(id, name, at)| (id, name.to_owned(), at)).collect())
}

/// Runs one achievement command with its arguments (pushed last first) against the table; what it left on the stack.
fn offline_achievement_command(
    world: &mut World,
    table: &crate::test_support::TableRows,
    command: u16,
    arguments: Vec<Op>,
) -> Vec<Value> {
    let args = arguments.len() as _;
    let mut ops = arguments;
    ops.push(action(command, args));
    ops.push(Op::Retn);
    execute(world, Some(table), ops).unwrap().1
}

/// `IncrementAchievementCountByID(id, by)` against the table: its answer.
fn offline_increment(world: &mut World, table: &crate::test_support::TableRows, id: i32, by: i32) -> Vec<Value> {
    offline_achievement_command(world, table, INCREMENT_ACHIEVEMENT_COUNT_BY_ID, vec![int(by), int(id)])
}

/// A table of 401 rows, one more than the initialiser reads: each row's id its index, but the last row's as given, and
/// each row's name "ACH_" and its index.
fn one_row_too_many(last_id: i32) -> crate::test_support::TableRows {
    let rows = crate::gui::script_commands::MAX_ACHIEVEMENTS;
    offline_table(
        (0..=rows)
            .map(|i| (if i == rows { last_id } else { i }, format!("ACH_{i}"), Some(1)))
            .collect(),
    )
}

/// With no achievements table nothing is made (`GdaStore::FindTable` answers null, `JZ` at 0x00486BD7): no id has a record
/// and no name finds one.
#[test]
fn offline_achievements_without_a_table_have_no_record() {
    let table = crate::test_support::TableRows::default();
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 0, 1), [Value::Int(0)]);
    offline_achievement_command(&mut world, &table, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(0)]);
    offline_achievement_command(&mut world, &table, UNLOCK_ACHIEVEMENT, vec![s("ACH_0")]);
    assert!(world.interface().achievement_counts.is_empty());
    assert!(world.interface().achievements.is_empty());
    assert!(world.interface().achievement_names.is_empty());
}

/// Only the first 400 rows are read (`CMP EDI, 0x190` at 0x00486BE8, the count set to 400 at 0x00486C8C): the row after
/// them gives no record, so neither its id nor its name unlocks anything, while the last row read does.
#[test]
fn offline_achievements_read_the_first_400_rows_only() {
    let rows = crate::gui::script_commands::MAX_ACHIEVEMENTS;
    let table = one_row_too_many(rows);
    let mut world = World::default();
    offline_achievement_command(&mut world, &table, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(rows)]);
    let late = format!("ACH_{rows}");
    offline_achievement_command(&mut world, &table, UNLOCK_ACHIEVEMENT, vec![s(&late)]);
    assert!(world.interface().achievements.is_empty(), "the 401st row has no record");
    assert!(world.interface().achievement_names.is_empty());
    offline_achievement_command(&mut world, &table, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(rows - 1)]);
    assert!(
        world.interface().achievements.contains(&(rows - 1)),
        "the 400th row has one"
    );
}

/// The array of records runs from 0 to the largest id of the rows read (0x00486CD5, resized to it plus one at 0x00486DCF):
/// an id below it that no row has still has a record, which counts; an id above it has none.
#[test]
fn offline_achievements_have_a_record_for_every_id_up_to_the_largest() {
    let table = offline_rows(&[(6, "ACH_F", Some(1)), (2, "ACH_B", Some(1))]);
    let mut world = World::default();
    offline_increment(&mut world, &table, 4, 1);
    assert!(
        world.interface().achievement_counts.contains_key(&4),
        "an id with no row counts"
    );
    assert_eq!(offline_increment(&mut world, &table, 7, 1), [Value::Int(0)]);
    assert!(
        !world.interface().achievement_counts.contains_key(&7),
        "none above the largest"
    );
}

/// A row past the first 400 does not raise the largest id (the loop at 0x00486CBC runs to the capped count): an id between
/// the largest of the rows read and that row's id has no record.
#[test]
fn offline_achievements_take_the_largest_id_from_the_rows_read() {
    let table = one_row_too_many(900);
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 500, 1), [Value::Int(0)]);
    assert!(world.interface().achievement_counts.is_empty());
}

/// The largest id is never below 0 (the running largest starts at 0, `XOR EBX, EBX` at 0x00486CA8, and only a larger id
/// replaces it, 0x00486CD5), so the array always has the record of id 0: with no rows, and with negative ids alone.
#[test]
fn offline_achievements_always_have_the_record_of_id_0() {
    for table in [offline_rows(&[]), offline_rows(&[(-3, "ACH_NEG", Some(1))])] {
        let mut world = World::default();
        offline_increment(&mut world, &table, 0, 1);
        assert!(world.interface().achievement_counts.contains_key(&0));
        assert_eq!(offline_increment(&mut world, &table, 1, 1), [Value::Int(0)]);
        assert!(!world.interface().achievement_counts.contains_key(&1));
    }
}

/// A row's record sits at its `ID` with its `AchievementID` as its name (0x00486FFD, 0x00487041), whatever the rows' order:
/// the id unlocks the record of that name, and the name the record of that id.
#[test]
fn offline_achievements_place_a_rows_record_at_its_id_with_its_name() {
    let table = offline_rows(&[(9, "ACH_NINE", Some(1)), (3, "ACH_THREE", Some(1))]);
    let mut world = World::default();
    offline_achievement_command(&mut world, &table, UNLOCK_ACHIEVEMENT_BY_ID, vec![int(3)]);
    assert!(world.interface().achievement_names.contains("ACH_THREE"));
    assert!(!world.interface().achievement_names.contains("ACH_NINE"));
    offline_achievement_command(&mut world, &table, UNLOCK_ACHIEVEMENT, vec![s("ACH_NINE")]);
    assert!(world.interface().achievements.contains(&9));
}

/// An `UnlockedAt` of 0 or more is the record's target (stored at 0x004873C6): the count unlocks on reaching it and stops
/// there (`ForScript_IncrementAchievementCountByID` 0x0047EB30).
#[test]
fn offline_achievements_take_unlocked_at_as_the_target() {
    let table = offline_rows(&[(2, "ACH_B", Some(3))]);
    let mut world = World::default();
    let mut answers = Vec::new();
    for _ in 0..3 {
        answers.extend(offline_increment(&mut world, &table, 2, 2));
    }
    assert_eq!(answers, [Value::Int(0), Value::Int(1), Value::Int(0)]);
    assert_eq!(world.interface().achievement_counts[&2], 3);
}

/// An `UnlockedAt` below 0, whatever its value, gives the target -1 (`JL` at 0x00487092, stored at 0x0048749B): a count
/// below -1 does not unlock, and one that reaches -1 unlocks and is held at -1.
#[test]
fn offline_achievements_take_a_negative_unlocked_at_as_a_target_of_minus_one() {
    let none = crate::gui::script_commands::NO_ACHIEVEMENT_TARGET;
    let table = offline_rows(&[(2, "ACH_B", Some(-7))]);
    let mut world = World::default();
    assert_eq!(
        offline_increment(&mut world, &table, 2, -5),
        [Value::Int(0)],
        "-5 is below -1"
    );
    assert_eq!(world.interface().achievement_counts[&2], -5);
    assert_eq!(offline_increment(&mut world, &table, 2, 9), [Value::Int(1)]);
    assert_eq!(world.interface().achievement_counts[&2], none);
    assert!(world.interface().achievements.contains(&2));
}

/// An index not below the records' count, compared unsigned (`JNC` at 0x0047EB69), so a negative id too, has no record:
/// FALSE (0x0047EBF8) and no count, no unlock.
#[test]
fn increment_achievement_count_by_id_without_a_record_changes_nothing() {
    let table = offline_rows(&[(2, "ACH_B", Some(1))]);
    let mut world = World::default();
    for id in [3, 100, -1] {
        assert_eq!(offline_increment(&mut world, &table, id, 5), [Value::Int(0)], "id {id}");
    }
    assert!(world.interface().achievement_counts.is_empty());
    assert!(world.interface().achievements.is_empty());
    assert!(world.interface().achievement_names.is_empty());
}

/// The amount is added to the count (0x0047EB8B); while the count is below the target (`JL` at 0x0047EBB5) it is kept as
/// added, nothing unlocks and the answer is FALSE. A count that passes the target is set to the target exactly
/// (0x0047EBD2): the overshoot is not kept. A record locked before the call that reaches its target is unlocked
/// (`UnlockAchievementByIndex`, CALL 0x0047DAC0 at 0x0047EBDF), by id and by name, and the answer is TRUE (0x0047EBE7). A
/// record already unlocked (+0x10C read at 0x0047EB79, `JNZ` at 0x0047EBD8) that reaches its target again answers FALSE,
/// its count still pinned to the target and the record unlocked once.
#[test]
fn increment_achievement_count_by_id_adds_pins_at_the_target_and_unlocks_once() {
    let table = offline_rows(&[(2, "ACH_B", Some(10)), (3, "ACH_C", Some(3))]);
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 2, 4), [Value::Int(0)]);
    assert_eq!(offline_increment(&mut world, &table, 2, 5), [Value::Int(0)]);
    assert_eq!(world.interface().achievement_counts[&2], 9);
    assert!(world.interface().achievements.is_empty());
    offline_increment(&mut world, &table, 2, 50);
    assert_eq!(
        world.interface().achievement_counts[&2],
        10,
        "the overshoot is not kept"
    );
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 3, 3), [Value::Int(1)]);
    assert!(world.interface().achievements.contains(&3));
    assert!(world.interface().achievement_names.contains("ACH_C"));
    assert_eq!(offline_increment(&mut world, &table, 3, 7), [Value::Int(0)]);
    assert_eq!(world.interface().achievement_counts[&3], 3);
    assert_eq!(world.interface().achievements.len(), 1);
    assert_eq!(world.interface().achievement_names.len(), 1);
}

/// A row whose `UnlockedAt` is empty, and an id in range with no row (the default record), have the target 1
/// (`FIRST_ACHIEVEMENT_TARGET`): one increment of 1 reaches it, and the count is held there.
#[test]
fn increment_achievement_count_by_id_takes_a_target_of_1_without_unlocked_at() {
    let first = crate::gui::script_commands::FIRST_ACHIEVEMENT_TARGET;
    let table = offline_rows(&[(2, "ACH_B", None), (6, "ACH_F", Some(9))]);
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 2, first), [Value::Int(1)]);
    assert_eq!(offline_increment(&mut world, &table, 4, first + 4), [Value::Int(1)]);
    assert_eq!(world.interface().achievement_counts[&2], first);
    assert_eq!(world.interface().achievement_counts[&4], first);
    assert!(world.interface().achievements.contains(&2));
    assert!(
        !world.interface().achievements.contains(&4),
        "the default record has no name"
    );
}

/// IncrementAchievementCountByID (0x00651E20) with the cells as given, under its two arguments: the run's result and the
/// stack it leaves.
fn increment_over_cells(
    world: &mut World,
    table: &crate::test_support::TableRows,
    cells: &[Value],
) -> (bool, Vec<Value>) {
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(table);
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(action(INCREMENT_ACHIEVEMENT_COUNT_BY_ID, 2));
    ops.push(Op::Retn);
    let mut machine = Machine::default();
    let ok = machine
        .run(&Arc::new(Script::assemble("test", ops)), &mut functions)
        .is_ok();
    (ok, machine.stack().to_vec())
}

/// The id is popped first (StackPopInteger at 0x00651E42), the amount second (0x00651E62), and the callee given (id, amount)
/// (0x00651E7C, 0x00651E7D): the amount goes to the record of the id, not the other way.
#[test]
fn increment_achievement_count_0x00651e20_pops_the_id_then_the_amount() {
    let table = offline_rows(&[(2, "ACH_B", Some(10)), (5, "ACH_E", Some(10))]);
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 2, 5), [Value::Int(0)]);
    assert_eq!(world.interface().achievement_counts.get(&2), Some(&5));
    assert!(!world.interface().achievement_counts.contains_key(&5));
}

/// Either pop failing (a cell that is no int, or an empty stack: `JNZ` at 0x00651E49, `JZ` at 0x00651E69) returns -0x27F:
/// the script fails, no count is changed and nothing is pushed.
#[test]
fn increment_achievement_count_0x00651e20_fails_the_script_when_a_pop_fails() {
    let table = offline_rows(&[(2, "ACH_B", Some(1))]);
    for cells in [
        vec![],
        vec![Value::String("2".into())],
        vec![Value::Int(1)],
        vec![Value::String("1".into()), Value::Int(2)],
        vec![Value::Float(1.0), Value::Int(2)],
    ] {
        let mut world = World::default();
        let (ok, _) = increment_over_cells(&mut world, &table, &cells);
        assert!(!ok, "cells {cells:?}");
        assert!(world.interface().achievement_counts.is_empty(), "cells {cells:?}");
        assert!(world.interface().achievements.is_empty(), "cells {cells:?}");
    }
}

/// Two pops that succeed take the two cells alone and push one int (StackPushInteger at 0x00651E9B), the cell beneath
/// untouched, and the script goes on.
#[test]
fn increment_achievement_count_0x00651e20_pushes_one_int_over_the_stack_beneath() {
    let table = offline_rows(&[(2, "ACH_B", Some(1))]);
    let mut world = World::default();
    let (ok, stack) = increment_over_cells(&mut world, &table, &[Value::Int(9), Value::Int(1), Value::Int(2)]);
    assert!(ok);
    assert_eq!(stack, [Value::Int(9), Value::Int(1)]);
}

/// The answer is the callee's low byte alone (`MOVZX ESI, AL` at 0x00651E91): 0 or 1 in every case, an unlock, a count
/// below the target, an unlocked record and an id with no record.
#[test]
fn increment_achievement_count_0x00651e20_answers_0_or_1_only() {
    let table = offline_rows(&[(2, "ACH_B", Some(3))]);
    let mut world = World::default();
    let mut answers = Vec::new();
    for (id, by) in [(2, 1), (2, 5), (2, 5), (40, 5), (-1, 5)] {
        answers.extend(offline_increment(&mut world, &table, id, by));
    }
    assert_eq!(
        answers,
        [
            Value::Int(0),
            Value::Int(1),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0)
        ]
    );
}

/// A profile holds the achievements sorted (0x0048A030 writes, 0x00481D30 reads), and what it gives back replaces the sets rather
/// than joining them.
#[test]
fn the_achievements_sorted_come_back_and_replace_the_sets() {
    let mut ui = Interface::default();
    ui.achievement_names.insert("ACH_FIRST_BLOOD".into());
    ui.achievement_names.insert("ACH_BEGIN".into());
    ui.achievements.insert(9);
    ui.achievements.insert(3);
    ui.achievement_counts.insert(3, 12);
    let (names, ids, counts) = ui.achievements_sorted();
    assert_eq!(names, ["ACH_BEGIN", "ACH_FIRST_BLOOD"]);
    assert_eq!(ids, [3, 9]);
    assert_eq!(counts, [(3, 12)]);
    let mut later = Interface::default();
    later.achievement_names.insert("FROM_THE_ORIGINAL".into());
    later.set_achievements(&names, &ids, &counts);
    assert_eq!(later.achievement_names, ui.achievement_names);
    assert_eq!(later.achievements, ui.achievements);
    assert_eq!(later.achievement_counts, ui.achievement_counts);
}
