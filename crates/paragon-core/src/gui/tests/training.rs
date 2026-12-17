//! Tests of the training mode and its steps, the sky and the script target.

use super::*;

/// SetTrainingMode(nMode) run once on `world` (SETTRAININGMODE 0x006636F0 over `ForScript_SetTrainingMode` 0x00692E90),
/// with `scripts` for the events it delivers; what the run logged.
fn set_training<'a>(
    world: &'a mut World,
    mode: i32,
    scripts: Option<&'a mut dyn crate::scripting::events::Scripts>,
) -> Vec<String> {
    let script = Arc::new(Script::assemble(
        "test",
        vec![int(mode), action(SET_TRAINING_MODE, 1), Op::Retn],
    ));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.scripts = scripts;
    machine.run(&script, &mut functions).unwrap();
    functions.game.take_printed()
}

/// A world in explore with the tutorials shown and no creature controlled.
fn training_world() -> World {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.interface_mut().tutorials.show = true;
    world.party_state_mut().selection.put(&[]);
    world
}

/// `ForScript_SetTrainingMode` drops a session to 0 with `ShowTutorials` off (0x00692ED6) or above 32 (`JG` at
/// 0x00692EDD): nothing is begun and the game is not paused.
#[test]
fn set_training_mode_0x00692e90_drops_a_session_with_tutorials_off_or_above_32() {
    let mut world = training_world();
    world.interface_mut().tutorials.show = false;
    set_training(&mut world, 1, None);
    assert_eq!(world.interface().training_mode, 0);
    world.interface_mut().tutorials.show = true;
    set_training(&mut world, 33, None);
    assert_eq!(world.interface().training_mode, 0);
    assert!(!world.paused());
    set_training(&mut world, 32, None);
    assert_eq!(world.interface().training_mode, 32, "32 is the last session taken");
}

/// A session whose bit (1 << (session - 1)) is set in `CompletedTraining` is dropped (0x00692EDF-0x00692EF8); another's
/// bit does not drop it.
#[test]
fn set_training_mode_0x00692e90_drops_a_completed_session() {
    let mut world = training_world();
    world.interface_mut().completed_training = 1 << 2;
    set_training(&mut world, 3, None);
    assert_eq!(world.interface().training_mode, 0);
    assert!(!world.paused());
    set_training(&mut world, 2, None);
    assert_eq!(world.interface().training_mode, 2);
}

/// The session under way asked again changes nothing (`JZ` at 0x00692F00): no completed bit, the highlights and the
/// step waited for kept, the pause as it is.
#[test]
fn set_training_mode_0x00692e90_the_same_session_changes_nothing() {
    let mut world = training_world();
    set_training(&mut world, 3, None);
    world.interface_mut().gui_highlights[3] = Some(7);
    let waiting = crate::gui::tutorials::Waiting {
        step: 1,
        kind: 2,
        event: 0,
    };
    world.interface_mut().tutorials.waiting = Some(waiting);
    assert!(world.set_paused(true, false));
    set_training(&mut world, 3, None);
    assert_eq!(world.interface().completed_training, 0);
    assert_eq!(world.interface().gui_highlights[3], Some(7));
    assert_eq!(world.interface().tutorials.waiting, Some(waiting));
    // Nothing asked while none runs is the same: 0 again ends nothing.
    let mut idle = training_world();
    idle.interface_mut().gui_highlights[1] = Some(4);
    set_training(&mut idle, 0, None);
    assert_eq!(idle.interface().gui_highlights[1], Some(4));
}

/// Any change resets the step and the event waited for (0x00692F18-0x00692F28), a change to another session as the
/// ending.
#[test]
fn set_training_mode_0x00692e90_a_change_resets_the_step_waited_for() {
    let mut world = training_world();
    set_training(&mut world, 3, None);
    let waiting = crate::gui::tutorials::Waiting {
        step: 1,
        kind: 2,
        event: 5,
    };
    world.interface_mut().tutorials.waiting = Some(waiting);
    set_training(&mut world, 1, None);
    assert_eq!(world.interface().tutorials.waiting, None);
    world.interface_mut().tutorials.waiting = Some(waiting);
    set_training(&mut world, 0, None);
    assert_eq!(world.interface().tutorials.waiting, None);
}

/// Each change ends with the GUI system's `OnGameModeChanged` (0x0060BC60, called at 0x0069316A), the HUD set for the
/// mode as it stands: a HUD the Escape menu's show hid (`HideHud` 0x00606D50) is up again after a session begun and
/// after one ended; the same session again changes nothing, the HUD left hidden.
#[test]
fn set_training_mode_0x00692e90_ends_each_change_with_on_game_mode_changed() {
    let mut world = training_world();
    for (mode, what) in [(3, "a session begun"), (0, "the session ended")] {
        world.interface_mut().hide_hud();
        assert_eq!(world.interface().hud, views::Hud::Down);
        set_training(&mut world, mode, None);
        assert_eq!(world.interface().hud, views::Hud::Up, "{what}");
    }
    world.interface_mut().hide_hud();
    set_training(&mut world, 0, None);
    assert_eq!(world.interface().hud, views::Hud::Down, "no change, no call");
}

/// A change from a session under way OR-s its bit into `CompletedTraining` (0x00692F30-0x00692F57), whether the change
/// is to another session or the ending; a change from none marks nothing.
#[test]
fn set_training_mode_0x00692e90_a_change_marks_the_old_session_completed() {
    let mut world = training_world();
    set_training(&mut world, 3, None);
    assert_eq!(
        world.interface().completed_training,
        0,
        "begun from none: nothing marked"
    );
    set_training(&mut world, 1, None);
    assert_eq!(
        (world.interface().training_mode, world.interface().completed_training),
        (1, 1 << 2)
    );
    set_training(&mut world, 0, None);
    assert_eq!(
        (world.interface().training_mode, world.interface().completed_training),
        (0, 0b101)
    );
}

/// A session begun in explore or combat pauses the game (`SetPaused(1, 0)`, 0x00692F9B); in any other mode the pause is
/// as it was.
#[test]
fn set_training_mode_0x00692e90_a_session_begun_pauses_in_explore_or_combat() {
    for mode in [GameMode::Explore, GameMode::Combat] {
        let mut world = training_world();
        world.ask_and_take(mode, true);
        set_training(&mut world, 3, None);
        assert!(world.paused(), "{mode:?}");
    }
    let mut world = training_world();
    world.ask_and_take(GameMode::Gui, true);
    let before = world.paused();
    set_training(&mut world, 3, None);
    assert_eq!(world.interface().training_mode, 3);
    assert_eq!(world.paused(), before, "the GUI mode's pause is not touched");
}

/// Scripts that answer genev_tutorial with one that prints its event's type and int 0.
struct TutorialScript;

impl crate::scripting::events::Scripts for TutorialScript {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
        };
        (name == crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT).then(|| {
            Arc::new(Script::assemble(
                name,
                vec![
                    int(0),
                    action(GET_CURRENT_EVENT, 0),
                    action(GET_EVENT_TYPE, 1),
                    action(INT_TO_STRING, 1),
                    action(PRINT_STRING, 2),
                    int(0),
                    int(0),
                    action(GET_CURRENT_EVENT, 0),
                    action(GET_EVENT_INTEGER, 2),
                    action(INT_TO_STRING, 1),
                    action(PRINT_STRING, 2),
                    Op::Retn,
                ],
            ))
        })
    }
}

/// A session begun is kept (+0x88, 0x00692FD0) and EVENT_TYPE_TRAINING_BEGIN (0x423) with the session as int 0 is
/// delivered at once to the controlled creature's genev_tutorial (0x00693015-0x0069304D); with no creature controlled
/// none is.
#[test]
fn set_training_mode_0x00692e90_a_session_begun_tells_the_controlled_creature() {
    let mut world = training_world();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    world.party_state_mut().selection.put(&[c]);
    let log = set_training(&mut world, 3, Some(&mut TutorialScript));
    assert_eq!(world.interface().training_mode, 3);
    assert_eq!(log, [0x423.to_string(), "3".to_owned()]);
    let mut none = training_world();
    let log = set_training(&mut none, 3, Some(&mut TutorialScript));
    assert_eq!(none.interface().training_mode, 3, "kept with no creature to tell");
    assert!(log.is_empty(), "no event: {log:?}");
}

/// The ending clears the session and every GUI highlight (0x00693064, 0x0069307B); a change to another session leaves
/// the highlights as they are.
#[test]
fn set_training_mode_0x00692e90_the_ending_clears_the_highlights() {
    let mut world = training_world();
    set_training(&mut world, 3, None);
    world.interface_mut().gui_highlights[3] = Some(7);
    set_training(&mut world, 1, None);
    assert_eq!(world.interface().gui_highlights[3], Some(7));
    set_training(&mut world, 0, None);
    assert_eq!(world.interface().training_mode, 0);
    assert!(world.interface().gui_highlights.iter().all(Option::is_none));
}

/// The ending in explore or combat unpauses (`SetPaused(0, 0)` at 0x00693140), the session cleared first (0x00693064)
/// so the training's refusal of an unpause (`World::set_paused`) does not keep its own pause.
#[test]
fn set_training_mode_0x00692e90_the_ending_unpauses_in_explore_or_combat() {
    for mode in [GameMode::Explore, GameMode::Combat] {
        let mut world = training_world();
        world.ask_and_take(mode, true);
        set_training(&mut world, 3, None);
        assert!(
            !world.set_paused(false, false),
            "the training refuses another's unpause"
        );
        assert!(world.paused());
        set_training(&mut world, 0, None);
        assert!(!world.paused(), "{mode:?}");
    }
}

/// The ending in the full-screen GUI mode (3) forgets the pause the mode kept (+0x94, 0x006930E6) and touches neither
/// the pause itself nor character creation's kept pause; in explore the GUI mode's stays.
#[test]
fn set_training_mode_0x00692e90_the_ending_forgets_the_gui_kept_pause() {
    let mut world = training_world();
    world.ask_and_take(GameMode::Gui, true);
    set_training(&mut world, 3, None);
    world.interface_mut().gui_was_paused = true;
    world.interface_mut().chargen.was_paused = true;
    let before = world.paused();
    set_training(&mut world, 0, None);
    assert!(!world.interface().gui_was_paused);
    assert!(world.interface().chargen.was_paused, "only the mode current is touched");
    assert_eq!(world.paused(), before);
    // In explore neither is touched.
    let mut world = training_world();
    set_training(&mut world, 3, None);
    world.interface_mut().gui_was_paused = true;
    set_training(&mut world, 0, None);
    assert!(world.interface().gui_was_paused);
}

/// The ending in character creation (0xB) forgets the pause that mode kept (+0x85, 0x00693109) and touches neither the
/// pause itself nor the GUI mode's kept pause.
#[test]
fn set_training_mode_0x00692e90_the_ending_forgets_the_chargen_kept_pause() {
    let mut world = training_world();
    world.ask_and_take(GameMode::CharGen, true);
    set_training(&mut world, 3, None);
    world.interface_mut().gui_was_paused = true;
    world.interface_mut().chargen.was_paused = true;
    let before = world.paused();
    set_training(&mut world, 0, None);
    assert!(!world.interface().chargen.was_paused);
    assert!(world.interface().gui_was_paused, "only the mode current is touched");
    assert_eq!(world.paused(), before);
}

/// The ending in the party picker's mode (0xC) clears the pause the picker's scene kept as it was shown
/// (`GUIPartyPicker` +0xC0, 0x0069312F); in another mode it stays.
#[test]
fn set_training_mode_0x00692e90_the_ending_forgets_the_picker_kept_pause() {
    let ended_in = |mode: GameMode| {
        let mut world = training_world();
        world.game_mode_controller_mut().set_mode_for_test(mode);
        set_training(&mut world, 3, None);
        world.interface_mut().gui_was_paused = true;
        world.interface_mut().chargen.was_paused = true;
        world.interface_mut().picker_was_paused = true;
        let before = world.paused();
        set_training(&mut world, 0, None);
        assert_eq!(world.interface().training_mode, 0);
        assert_eq!(world.paused(), before, "{mode:?}: the pause itself is not touched");
        world
    };
    let world = ended_in(GameMode::PartyPicker);
    assert!(!world.interface().picker_was_paused);
    assert!(world.interface().gui_was_paused, "only the mode current is touched");
    assert!(world.interface().chargen.was_paused);
    for mode in [GameMode::Gui, GameMode::CharGen, GameMode::Cutscene] {
        assert!(ended_in(mode).interface().picker_was_paused, "{mode:?}");
    }
}

/// Saving is off while a session runs and on again once it ends (`PublishSavingEnabled` at 0x00693151 after each
/// change).
#[test]
fn set_training_mode_0x00692e90_saving_is_off_while_a_session_runs() {
    let mut world = training_world();
    world.interface_mut().saving_flag = true;
    assert!(crate::save::ask::saving_enabled(&world));
    set_training(&mut world, 3, None);
    assert!(!crate::save::ask::saving_enabled(&world));
    set_training(&mut world, 0, None);
    assert!(crate::save::ask::saving_enabled(&world));
}

/// SETTRAININGMODE (0x006636F0): a top cell that is no int fails the command (-639, `JNZ` at 0x0066370A), and no
/// session is set.
#[test]
fn set_training_mode_0x006636f0_fails_on_a_cell_that_is_no_int() {
    let mut world = World::default();
    world.interface_mut().tutorials.show = true;
    world.enter_mode(GameMode::Explore);
    assert!(call(&mut world, vec![float(3.0)], SET_TRAINING_MODE, 1).is_err());
    assert_eq!(world.interface().training_mode, 0);
    assert!(!world.paused());
}

/// SETTRAININGMODE (0x006636F0): with a module the int goes as given to `ForScript_SetTrainingMode` (CALL 0x00692E90 at
/// 0x00663751), which begins that session and pauses in explore; the command leaves nothing on the stack.
#[test]
fn set_training_mode_0x006636f0_hands_the_int_to_the_tutorial_control_with_a_module() {
    let mut world = World::default();
    world.interface_mut().tutorials.show = true;
    world.enter_mode(GameMode::Explore);
    let (_, stack) = run(&mut world, vec![int(3), action(SET_TRAINING_MODE, 1), Op::Retn]);
    assert!(stack.is_empty());
    assert_eq!(world.interface().training_mode, 3);
    assert!(world.paused());
}

/// SETTRAININGMODE (0x006636F0): with no module (`GetModule` null, the jump at 0x00663726) the int is popped and
/// nothing else is done: no session, no pause, no completed bit.
#[test]
fn set_training_mode_0x006636f0_does_nothing_without_a_module() {
    let mut world = World::default();
    world.interface_mut().tutorials.show = true;
    world.enter_mode(GameMode::Explore);
    let module = world.module();
    world.destroy(module);
    let (_, stack) = run(&mut world, vec![int(3), action(SET_TRAINING_MODE, 1), Op::Retn]);
    assert!(stack.is_empty());
    assert_eq!(
        (
            world.interface().training_mode,
            world.interface().completed_training,
            world.paused()
        ),
        (0, 0, false)
    );
}

/// SETTRAININGMODE (0x006636F0) answers 0 (0x00663756) whatever the session's fate: a session refused (`ShowTutorials`
/// off) does not stop the script, which goes on with nothing left on the stack by the command.
#[test]
fn set_training_mode_0x006636f0_answers_0_and_the_script_goes_on() {
    let mut world = World::default();
    world.interface_mut().tutorials.show = false;
    let (_, stack) = run(&mut world, vec![int(1), action(SET_TRAINING_MODE, 1), int(9), Op::Retn]);
    assert_eq!(world.interface().training_mode, 0);
    assert!(matches!(stack.as_slice(), [Value::Int(9)]));
}

/// The scoreboards, the training step and the highlights are the exe's: a bracket id past its slots is dropped
/// (unsigned), a training step waits for its event until a step or mode change, and a highlight is never turned off by
/// itself (0x00663380, 0x006634B0, 0x00663760, 0x00663D30). Arguments are pushed last first, as the compiler does.
#[test]
fn bracket_ids_are_bounded_and_a_training_step_clears_the_highlights() {
    let mut w = World::default();
    let bracket =
        |id: i32, name: &str, command: u16| vec![int(0), int(1), s(name), int(id), action(command, 4), Op::Retn];
    run(&mut w, bracket(30, "Champ", SET_CHAMPIONSHIP_SCOREBOARD_ENTRY));
    run(&mut w, bracket(31, "Out", SET_CHAMPIONSHIP_SCOREBOARD_ENTRY));
    run(&mut w, bracket(-1, "Neg", SET_TOURNAMENT_SCOREBOARD_ENTRY));
    assert_eq!(w.interface().championship_scoreboard[30].name, "Champ");
    assert_eq!(
        w.interface()
            .championship_scoreboard
            .iter()
            .filter(|e| !e.name.is_empty())
            .count(),
        1
    );
    assert!(w.interface().tournament_scoreboard.iter().all(|e| e.name.is_empty()));
    run(&mut w, vec![int(7), int(3), action(HIGHLIGHT_GUI_ELEMENT, 2), Op::Retn]);
    // Past the array's 0x20 slots (0x00613B40), the setter (0x0060EA60) writes nothing.
    let past = i32::try_from(crate::gui::GUI_HIGHLIGHTS).expect("a small count");
    run(
        &mut w,
        vec![int(1), int(past), action(HIGHLIGHT_GUI_ELEMENT, 2), Op::Retn],
    );
    assert_eq!(w.interface().gui_highlights[3], Some(7));
    assert_eq!(w.interface().gui_highlights.iter().filter(|h| h.is_some()).count(), 1);
    run(
        &mut w,
        vec![int(0), int(1050), int(2), action(BEGIN_TRAINING_STEP, 3), Op::Retn],
    );
    assert!(w.interface().gui_highlights.iter().all(Option::is_none));
    assert_eq!(w.interface().tutorials.send_event(2, 1050, 0), Some(2));
}

/// With the controlled creature in no area (its area id names an object that is not an area, so `GetControlledArea`
/// 0x0062FD10 answers 0), SetAtmosphere (0x00664A52), SetAtmosphereRGB (0x00664DCA) and ResetAtmosphere (0x00664E8D)
/// leave the sky as it is, and a parameter that is no float fails nothing.
#[test]
fn the_sky_commands_do_nothing_without_a_controlled_area() {
    let mut w = World::default();
    let controlled = w.hero();
    w.party_state_mut().selection.put(&[controlled]);
    let module = w.module();
    w.put_in_area(controlled, module);
    assert_eq!(crate::game::party::selection::get_controlled_area(&w), None);
    w.interface_mut().atmosphere.push((3, [0.25, 0.0, 0.0]));
    let before = w.interface().atmosphere.clone();
    run(
        &mut w,
        vec![
            Op::Const(Value::Float(0.5)),
            int(4),
            action(SET_ATMOSPHERE, 2),
            Op::Const(Value::Float(0.5)),
            int(8),
            action(SET_ATMOSPHERE, 2),
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Float(0.5)),
            Op::Const(Value::Float(1.0)),
            int(20),
            action(SET_ATMOSPHERE_RGB, 4),
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Float(0.5)),
            Op::Const(Value::Float(1.0)),
            int(22),
            action(SET_ATMOSPHERE_RGB, 4),
            action(RESET_ATMOSPHERE, 0),
            Op::Retn,
        ],
    );
    assert_eq!(w.interface().atmosphere, before);
}

/// SetAtmosphere fails the script for a colour id or one past the block (0x00664A10 returns -640), and ResetAtmosphere
/// undoes every set (0x00664E80).
#[test]
fn the_sky_takes_float_parameters_only_and_a_reset_restores_it() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    w.party_state_mut().selection.put(&[hero]);
    // The controlled creature in that area (`GetControlledArea` 0x0062FD10 finds it), for the sky commands to act.
    let controlled = crate::game::party::selection::controlled(w.party_state());
    w.put_in_area(controlled, area);
    let set = |param: i32| {
        vec![
            Op::Const(Value::Float(0.5)),
            int(param),
            action(SET_ATMOSPHERE, 2),
            Op::Retn,
        ]
    };
    for bad in [8, 20, 30, -1] {
        assert!(run_status(&mut w, set(bad)).is_err(), "parameter {bad}");
    }
    run(&mut w, set(3));
    assert_eq!(w.interface().atmosphere.len(), 1);
    run(&mut w, vec![action(RESET_ATMOSPHERE, 0), Op::Retn]);
    assert!(w.interface().atmosphere.is_empty());
}

/// RequestTarget (860, 0x00664840) pops its arguments in the exe's order and asks for the script aim, in explore alone.
#[test]
fn request_target_asks_for_the_script_aim_in_explore_only() {
    let mut world = World::default();
    let area = world.module();
    let receiver = world.add(ObjectType::Placeable, "r", "r", area, Vec3::ZERO);
    let ops = || {
        vec![
            // Popped last first: the string, the object, the event, the two floats, the mask.
            s("tag"),
            Op::Const(Value::Object(receiver)),
            int(1001),
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Float(6.0)),
            int(4),
            action(REQUEST_TARGET, 6),
            Op::Retn,
        ]
    };
    world.enter_mode(GameMode::Explore);
    run(&mut world, ops());
    let asked = world
        .input()
        .aim
        .aim()
        .and_then(|a| a.script.clone())
        .expect("a request");
    assert_eq!(
        (
            asked.target_type,
            asked.size,
            asked.event,
            asked.receiver,
            asked.text.as_str()
        ),
        (4, 6.0, 1001, receiver, "tag")
    );
    world.input_mut().aim.end();
    world.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
    run(&mut world, ops());
    assert!(!world.input().aim.is_in_targeting_mode());
}

/// RequestTarget 0x00664840 calls BeginScriptTargeting 0x0070BB70 before returning to the VM.
#[test]
fn proof_camera_script_target_mask_is_live_when_request_target_returns() {
    let mut world = World::default();
    world.enter_mode(GameMode::Explore);
    let receiver = world.module();
    run(
        &mut world,
        vec![
            s("tag"),
            Op::Const(Value::Object(receiver)),
            int(1001),
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Float(6.0)),
            int(4),
            action(REQUEST_TARGET, 6),
            Op::Retn,
        ],
    );
    assert_eq!(world.input().aim.aim_target_type(), 4);
}

/// 0x00664840 begins targeting immediately. Explore::Leave 0x00711480 ends it on entry to GUI.
#[test]
fn proof_camera_leaving_explore_before_the_host_update_cancels_a_script_aim() {
    let mut world = World::default();
    world.enter_mode(GameMode::Explore);
    let receiver = world.module();
    run(
        &mut world,
        vec![
            s("tag"),
            Op::Const(Value::Object(receiver)),
            int(1001),
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Float(6.0)),
            int(4),
            action(REQUEST_TARGET, 6),
            Op::Retn,
        ],
    );
    world.enter_mode(GameMode::Gui);
    assert!(!world.input().aim.is_in_targeting_mode());
}
