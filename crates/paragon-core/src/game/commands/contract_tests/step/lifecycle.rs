use super::*;
use crate::game::commands::START_REFUSED_END;
use crate::scripting::commands::names::COMMAND_UNEQUIP_ITEM;

/// When a script queues a command on an idle owner, the owner's step shall make it the current command at the next
/// update and not before. [QueueCommand 0x0073CD10, StepCommands 0x0073D320, StartNextCommand 0x0073C7D0]
#[test]
fn a_command_queued_on_an_idle_owner_is_current_from_its_next_step() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    assert_eq!(
        (s.current(c), s.waiting(c)),
        (0, vec![WAIT]),
        "not current in the queueing call"
    );
    assert_eq!(crate::game::commands::current_command_type(&s.w, c), 0);
    s.frame(FRAME_MS);
    assert_eq!((s.current(c), s.waiting(c)), (WAIT, vec![]), "current at the next step");
    assert_eq!(crate::game::commands::current_command_type(&s.w, c), WAIT);
}

/// When the owner's step starts a command whose type has no start handler (the invalid type 0, or 0x22 or 0x23), the
/// owner's step shall immediately drop it: it is not made current, no COMMAND_COMPLETE is ever sent for it, and the
/// command behind it starts at the next step. [CSCommandHandler::Start 0x00742DA0: the null test of the start table's
/// slot at 0x00742DBD, before the command is filed at 0x00742DCD; StartNextCommand 0x0073C7D0's PopFront]
#[test]
fn a_command_of_a_type_with_no_start_handler_is_dropped_at_its_start() {
    for kind in [0, 0x22, 0x23] {
        let (mut s, c) = alone();
        s.w.add_command(
            c,
            CommandData {
                kind,
                ..CommandData::default()
            },
        );
        let wait = s.wait(c, 5.0);
        s.give(c, &wait);
        s.frame(FRAME_MS);
        assert_eq!(
            (s.current(c), s.waiting(c)),
            (0, vec![WAIT]),
            "type {kind}: popped, not current"
        );
        s.frame(FRAME_MS);
        assert_eq!(
            (s.current(c), s.waiting(c)),
            (WAIT, vec![]),
            "type {kind}: the next starts"
        );
        assert!(completes(&mut s.w, c).is_empty(), "type {kind}: no COMMAND_COMPLETE");
    }
}

/// When the owner's step finds no command under way, the owner's step shall immediately start the queue's head alone,
/// the others left waiting in their order. [StepCommands 0x0073D38B, StartNextCommand 0x0073C7D0: one PopFront at
/// 0x0073C7E2, and nothing with the count +0x2D4 at 0, 0x0073C7D3]
#[test]
fn the_step_starts_the_queues_head_alone() {
    // (case, commands queued, the one started, the types left waiting)
    type Case = (&'static str, &'static [i32], i32, &'static [i32]);
    #[rustfmt::skip]
    const CASES: [Case; 3] = [
        ("nothing queued starts nothing", &[], 0, &[]),
        ("one queued starts", &[WAIT], WAIT, &[]),
        ("the head starts and the rest wait in order", &[WAIT, TURN, PLAY_ANIMATION], WAIT, &[TURN, PLAY_ANIMATION]),
    ];
    for (case, queued, current, left) in CASES {
        let (mut s, c) = alone();
        for &kind in queued {
            let command = match kind {
                WAIT => s.wait(c, 5.0),
                TURN => s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0),
                _ => s.cmd(c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0),
            };
            s.give(c, &command);
        }
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), current, "{case}");
        assert_eq!(s.waiting(c), left, "{case}");
        assert!(s.completes(c).is_empty(), "{case}: no command ends");
    }
    // The second queued starts once the head has ended, and only it.
    let (mut w, _, c) = owner();
    for seconds in [1.0, 2.0, 3.0] {
        w.add_command(c, wait_of(seconds));
    }
    w.start_next(c, &NoTables);
    w.complete(&NoTables, c, SUCCESSFUL);
    w.advance_step(&NoTables);
    assert_eq!(w.start_next(c, &NoTables).map(|q| q.floats.clone()), Some(vec![2.0]));
    let left: Vec<f32> = w.orders(c).unwrap().commands.iter().map(|q| q.floats[0]).collect();
    assert_eq!(left, [3.0], "the rest still waiting in order");
}

/// Whenever the owner is inactive, the owner's step shall never start, run or end a command.
/// [StepCommands 0x0073D320: the active byte +0x2C5 at 0x0073D34D; CCCreature::Update 0x006BE4B0 at 0x006BE4D9]
#[test]
fn an_inactive_owner_starts_runs_and_ends_nothing() {
    // Nothing starts, and a finished command is not ended.
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.w.activity_mut(c).unwrap().active = false;
    s.frames(3);
    assert_eq!((s.current(c), s.waiting(c)), (0, vec![WAIT]), "nothing starts");
    s.w.activity_mut(c).unwrap().active = true;
    s.frames(3);
    assert_eq!(s.current(c), WAIT);
    assert!(s.w.finished(c), "run out, waiting for the next step's head");
    s.w.activity_mut(c).unwrap().active = false;
    s.frames(3);
    assert_eq!(s.current(c), WAIT, "nothing ends");
    assert!(s.completes(c).is_empty());
    s.w.activity_mut(c).unwrap().active = true;
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
    // Nothing is run: a wait under way is not counted while its owner is inactive.
    let (mut s, c) = alone();
    let wait = s.wait(c, 0.1);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    s.w.activity_mut(c).unwrap().active = false;
    s.frames(5);
    assert!(!s.w.finished(c), "the wait is not run");
    s.w.activity_mut(c).unwrap().active = true;
    s.frames(3);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)], "it runs and ends once active");
}

/// Whenever a creature takes part in the dialogue under way, the owner's step shall never start or end its commands.
/// [CCCreature::Update 0x006BE4B0: IsParticipant at 0x006BE500, the return at 0x006BE515]
#[test]
fn a_dialogues_participant_starts_and_ends_nothing() {
    // (case, whether the first wait is under way when the dialogue begins: its end, else its start, is held)
    const CASES: [(&str, bool); 2] = [
        ("a queued command is not started", false),
        ("a finished command is not ended", true),
    ];
    for (case, under_way) in CASES {
        let (mut s, c) = alone();
        let (first, second) = (s.wait(c, 0.1), s.wait(c, 5.0));
        s.give(c, &first);
        s.give(c, &second);
        if under_way {
            s.frames(3);
            assert!(s.w.finished(c), "{case}: run out");
        }
        s.w.insert_frozen(c);
        s.frames(5);
        let expected = if under_way {
            (WAIT, vec![WAIT])
        } else {
            (0, vec![WAIT, WAIT])
        };
        assert_eq!((s.current(c), s.waiting(c)), expected, "{case}");
        assert!(s.completes(c).is_empty(), "{case}: nothing ends");
    }
}

/// After a dialogue a creature took part in, the owner's step shall tell its first step the whole time the dialogue
/// took. [CCCreature::Update 0x006BE4B0: the timer's step at 0x006BE58D is behind the participant's return at
/// 0x006BE515]
#[test]
fn a_dialogues_participant_is_told_the_whole_time_after() {
    let (mut s, c) = alone();
    let (first, second) = (s.wait(c, 0.3), s.wait(c, 5.0));
    s.give(c, &first);
    s.give(c, &second);
    s.frame(100.0);
    assert_eq!(s.current(c), WAIT);
    s.w.insert_frozen(c);
    s.frames(5);
    s.w.remove_frozen(c);
    // The first step after is told 600 ms, past the wait's 300: its last sub-action answers 1 in it.
    s.frame(100.0);
    assert!(s.w.finished(c), "the whole time counted in one step");
    assert!(s.completes(c).is_empty(), "ended only at the next head");
    s.frame(100.0);
    assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)]);
}

/// When a command whose start adds no sub-action is started, the owner's step shall end it with result 1 at the next
/// update, the command current until then. [StepCommands 0x0073D360: ClearCurrentCommand(1, 1, 1, 0); the stub start
/// 0x007421D0; MoveToObjectStart 0x00746F00; MoveToLocationStart 0x00745630 and ExecuteEffectStart 0x00742B70 for an
/// owner that is no creature]
#[test]
fn a_start_that_adds_no_sub_action_ends_with_success_at_the_next_step() {
    // (case, how the owner and its command are made: the owner and the type)
    type Make = fn(&mut Stage) -> (u32, i32);
    fn walk_to_gone(s: &mut Stage) -> (u32, i32) {
        let c = s.creature(Vec3::ZERO);
        let gone = s.creature(Vec3::new(5.0, 0.0, 0.0));
        let walk = s
            .cmd(c, COMMAND_MOVE_TO_OBJECT, &[O(gone), I(1), F(1.0), I(0), F(3.0)])
            .remove(0);
        s.w.destroy(gone);
        s.give(c, &walk);
        (c, MOVE_TO_OBJECT)
    }
    fn equip(s: &mut Stage) -> (u32, i32) {
        let c = s.creature(Vec3::ZERO);
        let item = s.w.add(ObjectType::Item, "i", "i", s.w.module(), Vec3::ZERO);
        let equip = s.cmd(c, COMMAND_EQUIP_ITEM, &[O(item), I(0), I(-1)]).remove(0);
        s.give(c, &equip);
        (c, EQUIP_ITEM)
    }
    fn unequip(s: &mut Stage) -> (u32, i32) {
        let c = s.creature(Vec3::ZERO);
        let item = s.w.add(ObjectType::Item, "i", "i", s.w.module(), Vec3::ZERO);
        let unequip = s.cmd(c, COMMAND_UNEQUIP_ITEM, &[O(item)]).remove(0);
        s.give(c, &unequip);
        (c, UNEQUIP_ITEM)
    }
    fn object(s: &mut Stage, kind: ObjectType, command: CommandData) -> u32 {
        let o = s.w.add(kind, "o", "o", s.area, Vec3::ZERO);
        s.w.activity_mut(o).unwrap().active = true;
        s.w.add_command(o, command);
        o
    }
    fn placeables_move(s: &mut Stage) -> (u32, i32) {
        let chest = s.w.add(ObjectType::Placeable, "chest", "chest", s.area, Vec3::ZERO);
        s.w.activity_mut(chest).unwrap().active = true;
        let here = crate::test_support::location_cell();
        let walk = s.cmd(chest, COMMAND_MOVE_TO_LOCATION, &[here, I(1), I(0)]).remove(0);
        s.give(chest, &walk);
        (chest, MOVE_TO_LOCATION)
    }
    fn placeables_effect(s: &mut Stage) -> (u32, i32) {
        (object(s, ObjectType::Placeable, of(EXECUTE_EFFECT)), EXECUTE_EFFECT)
    }
    const CASES: [(&str, Make); 5] = [
        ("a move to an object that is gone", walk_to_gone),
        ("an equip, whose start is the stub", equip),
        ("an unequip, whose start is the stub", unequip),
        ("a placeable's move to a location", placeables_move),
        ("a placeable's ExecuteEffect", placeables_effect),
    ];
    assert_eq!(
        START_REFUSED_END, SUCCESSFUL,
        "a start's refusal is the empty list's success"
    );
    for (case, make) in CASES {
        let mut s = Stage::new();
        let (o, kind) = make(&mut s);
        s.frame(FRAME_MS);
        assert_eq!(s.current(o), kind, "{case}: current for one step");
        assert!(s.completes(o).is_empty(), "{case}: nothing ends in the starting step");
        s.frame(FRAME_MS);
        assert_eq!((s.current(o), s.previous(o)), (0, kind), "{case}");
        assert_eq!(s.completes(o), [(kind, SUCCESSFUL)], "{case}");
    }
    // An equip leaves the item where it was.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let item = s.w.add(ObjectType::Item, "i", "i", s.w.module(), Vec3::ZERO);
    let equip = s.cmd(c, COMMAND_EQUIP_ITEM, &[O(item), I(0), I(-1)]).remove(0);
    s.give(c, &equip);
    s.frames(2);
    assert!(s.w.holdings(c).unwrap().equipped.is_empty(), "nothing equipped");
    assert_eq!(s.w.place(item).unwrap().area, s.w.module(), "the item where it was");
    // A placeable's or a trigger's finished wait ends at its next step as a creature's does (CCPlaceable::Update
    // 0x0074DA40, CCTrigger::Update 0x00798DB0).
    for kind in [ObjectType::Placeable, ObjectType::Trigger] {
        let (mut w, area, _) = owner();
        let t = w.add(kind, "t", "t", area, Vec3::ZERO);
        begin(&mut w, t, wait_of(1.0));
        w.complete(&NoTables, t, SUCCESSFUL);
        assert!(
            w.finished(t) && completes(&mut w, t).is_empty(),
            "{kind:?}: not in the step that finished it"
        );
        w.advance_step(&NoTables);
        assert_eq!(completes(&mut w, t), [(WAIT, SUCCESSFUL)], "{kind:?}'s wait");
    }
    // A command loaded with an empty list ends alike at the first step after the load.
    let (mut w, _, c) = owner();
    w.restore_commands(c, Some(wait_of(1.0)), Vec::new(), Some(Vec::new()));
    let _ = completes(&mut w, c);
    w.advance_step(&NoTables);
    assert_eq!(
        completes(&mut w, c),
        [(WAIT, SUCCESSFUL)],
        "a loaded command with no sub-action"
    );
}

/// When an ExecuteEffect starts on a creature, the owner's step shall immediately put its effect pose under way, the
/// command not finished by its start. [ExecuteEffectStart 0x00742B70: AddSubAction(0x33) at 0x00742BF4]
#[test]
fn an_execute_effect_on_a_creature_is_under_way_from_its_start() {
    let (mut w, _, c) = owner();
    begin(&mut w, c, of(EXECUTE_EFFECT));
    assert!(!w.finished(c), "not finished at its start");
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(EXECUTE_EFFECT));
    assert!(
        crate::game::effects::animation::executing_effect(&w, c),
        "the pose under way"
    );
    // An owner that is no creature has none: the effect is not executed.
    let (mut w, area, _) = owner();
    let p = placeable(&mut w, area);
    begin(&mut w, p, of(EXECUTE_EFFECT));
    assert!(w.finished(p) && !crate::game::effects::animation::executing_effect(&w, p));
}

/// When a command's last sub-action answers 1 in a step, the owner's step shall end it with result 1 at the next
/// update, before it starts the queue's next command. [RunCurrentCommand 0x0073CB60 never ends it; StepCommands
/// 0x0073D360 ClearCurrentCommand(1, 1, 1, 0), then StartNextCommand 0x0073D38B]
#[test]
fn a_finished_command_ends_with_success_at_the_head_of_the_next_step() {
    // (case, whether the wait is static)
    const CASES: [(&str, bool); 2] = [("a plain wait", false), ("a static wait, ended by the head too", true)];
    for (case, is_static) in CASES {
        let (mut s, c) = alone();
        let (first, second) = (s.wait(c, 0.1), s.wait(c, 5.0));
        s.add(c, &first, 0, i32::from(is_static), 0);
        s.give(c, &second);
        s.frame(100.0);
        assert!(!s.w.finished(c), "{case}: the starting step counts none of the wait");
        s.frame(100.0);
        assert_eq!(s.current(c), WAIT, "{case}: run out and still current");
        assert!(s.w.finished(c), "{case}");
        assert_eq!(s.waiting(c), [WAIT], "{case}: nothing begun behind it");
        assert!(
            s.completes(c).is_empty(),
            "{case}: nothing ends in the step that finished it"
        );
        s.frame(100.0);
        assert_eq!(s.previous(c), WAIT, "{case}");
        assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)], "{case}");
        assert_eq!(
            (s.current(c), s.waiting(c)),
            (WAIT, vec![]),
            "{case}: the next started in the same step"
        );
    }
}

/// If a clear comes between the step that finished a command and the next step, then the clear shall immediately end
/// it with -2 instead of 1, and it shall end once. [ClearCurrentCommand 0x0073C730: an empty list at 0x0073C76D]
#[test]
fn a_clear_before_the_next_step_ends_a_finished_command_as_cleared() {
    // (case, whether the clear is hard)
    const CASES: [(&str, bool); 2] = [("a soft clear", false), ("a hard clear", true)];
    for (case, hard) in CASES {
        let (mut s, c) = alone();
        let wait = s.wait(c, 0.1);
        s.give(c, &wait);
        s.frame(100.0);
        s.frame(100.0);
        assert!(s.w.finished(c), "{case}");
        s.clear(c, hard);
        assert_eq!((s.current(c), s.previous(c)), (0, WAIT), "{case}");
        s.frames(2);
        assert_eq!(s.completes(c), [(WAIT, CLEARED)], "{case}: once, as cleared");
    }
    // A scripted animation, which does not give way to a soft clear while it plays, gives way once finished.
    for hard in [1, 0] {
        let (mut w, _, c) = owner();
        let play = call(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
        call(&mut w, c, ADD_COMMAND, &[O(c), play, I(0), I(0), I(0)]);
        w.start_next(c, &NoTables);
        w.complete(&NoTables, c, SUCCESSFUL);
        call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(hard)]);
        w.advance_step(&NoTables);
        assert_eq!(
            completes(&mut w, c),
            [(PLAY_ANIMATION, CLEARED)],
            "a finished animation, hard {hard}"
        );
    }
}

/// When a sub-action answers a failure, the owner's step shall immediately end the command in that step with the
/// answer as its result, static or not. [StepCommands 0x0073D3C3..0x0073D436: ClearCurrentCommand(answer, 1, 1, 0)]
#[test]
fn a_failing_sub_action_ends_its_command_in_that_step_with_its_answer() {
    // (case, whether static, the failure)
    const CASES: [(&str, bool, i32); 3] = [
        ("a plain wait", false, FAILED),
        ("a static wait", true, FAILED),
        ("another failure", false, -4),
    ];

    // An attack's approach finding its target gone (ApproachMelee 0x007AA560, -7).
    let (mut s, c, target) = duel();
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    assert_eq!(s.current(c), ATTACK);
    s.w.destroy(target);
    s.frame(FRAME_MS);
    assert_eq!(
        (s.current(c), s.previous(c)),
        (0, ATTACK),
        "ended in the step that failed"
    );
    assert_eq!(s.completes(c), [(ATTACK, TARGET_DESTROYED)]);
    for (case, is_static, failure) in CASES {
        let (mut w, _, c) = owner();
        failed(
            &mut w,
            c,
            CommandData {
                is_static,
                ..wait_of(1.0)
            },
            failure,
        );
        assert!(
            w.orders(c).unwrap().current.is_none() && !w.finished(c),
            "{case}: no longer current"
        );
        assert_eq!(completes(&mut w, c), [(WAIT, failure)], "{case}");
    }
}

/// If the owner of a wait is dead, then the wait shall answer -1 at its first call, so the owner's step ends it with -1
/// in the step that starts it. [Wait 0x007A20C0; neither StepCommands 0x0073D320 nor CCCreature::Update 0x006BE4B0
/// asks the owner's death]
#[test]
fn a_dead_owners_wait_fails_with_minus_one_at_its_first_step() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    set_health(&mut s.w, c, 0.0);
    s.frame(FRAME_MS);
    assert_eq!((s.current(c), s.previous(c)), (0, WAIT));
    assert_eq!(s.completes(c), [(WAIT, FAILED)]);
}

/// When a Drive starts, its start shall immediately store the movement mode as its int 2: 1 in combat or with the
/// weapons kept drawn, else 2. [GetMovementMode 0x00745250, from Drive's start (type 0x21) of Initialize 0x00747480]
#[test]
fn a_drives_start_stores_the_movement_mode() {
    // (case, the combat state, the weapons kept drawn, the mode)
    const CASES: [(&str, i32, bool, i32); 4] = [
        ("in combat", 1, false, 1),
        ("weapons kept drawn", 0, true, 1),
        ("neither", 0, false, 2),
        ("a combat state other than 1 is not combat", 2, false, 2),
    ];
    for (case, combat, drawn, expected) in CASES {
        let (mut w, _, c) = owner();
        w.creature_data_mut(c)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::from_script(combat));
        w.creature_data_mut(c).combat.set_keeps_weapons_drawn(drawn);
        let mut command = of(DRIVE);
        crate::ai::drive::drive_start(&w, c, &mut command);
        assert_eq!(command.ints[crate::ai::drive::MOVEMENT_MODE], expected, "{case}");
    }
}

/// When the command handler reads the deathblow table (102), the command handler shall file a row only with all five of
/// its columns read. [Initialize 0x00747480: PUSH 0x66 at 0x00747AFB; Load 0x00A3B240, ReadRowColumns 0x00A3AEF0]
#[test]
fn the_deathblow_table_files_a_row_only_with_its_five_columns() {
    use crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH;
    use crate::tables::syncdeathanimations;
    static COLUMNS: [&str; 5] = ["PiercingType", "Position", "Appearance", "WeaponWield", "Partsbased"];
    // Row 1 of the table holds 3 in each of `columns`.
    let deaths = |columns: &[&str]| {
        columns
            .iter()
            .fold(crate::test_support::TableRows::default(), |table, column| {
                table.int(TABLE_SYNC_DEATH, column, 1, 3)
            })
    };
    let read = |d: &crate::test_support::TableRows| {
        crate::game::combat::attack::combat_anim_table::read_row_columns(
            d,
            1,
            &[
                syncdeathanimations::piercing_type,
                syncdeathanimations::position,
                syncdeathanimations::appearance,
                syncdeathanimations::weapon_wield,
                syncdeathanimations::partsbased,
            ],
        )
    };
    assert_eq!(TABLE_SYNC_DEATH, 102);
    // (case, the columns the row has, what is filed)
    let cases: [(&str, &[&str], Option<[u32; 5]>); 2] = [
        ("all five", &COLUMNS, Some([3; 5])),
        ("no Partsbased", &COLUMNS[..4], None),
    ];
    for (case, columns, filed) in cases {
        assert_eq!(read(&deaths(columns)), filed.map(|f| f.to_vec()), "{case}");
    }
}
