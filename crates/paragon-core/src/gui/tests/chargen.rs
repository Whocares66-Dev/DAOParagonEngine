//! Tests of StartCharGen and the finishing of character creation.

use super::*;

/// StartCharGen's bImportEnabled is the creation screen's import button alone (0x0066B0E0 stores it only for mode 0): a
/// script that asks for creation with it on shows the button, and the level-up, whatever it is given, leaves it as it
/// was.
#[test]
fn start_chargen_import_flag_belongs_to_creation() {
    use crate::test_support::call;
    use Value::{Int as I, Object as O};
    let mut w = World::default();
    let hero = w.hero();
    assert!(!w.interface().chargen_import_enabled, "off until a script asks");
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(0), I(1)]);
    assert!(w.interface().chargen_import_enabled);
    assert_eq!(w.interface().start_chargen, Some((hero, 0)));
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(1), I(0)]);
    assert!(
        w.interface().chargen_import_enabled,
        "a level-up does not touch the creation screen's button"
    );
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(0), I(0)]);
    assert!(!w.interface().chargen_import_enabled);
}

/// Scripts by name, for a run whose events are delivered at once.
struct Named(Vec<(String, Arc<Script>)>);

impl crate::scripting::events::Scripts for Named {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, s)| s.clone())
    }
}

/// A script printing its event's type, then its object 0.
fn event_printer(name: &str) -> Arc<Script> {
    Arc::new(Script::assemble(
        name,
        vec![
            Op::Const(Value::Int(0)),
            action(crate::scripting::commands::names::GET_CURRENT_EVENT, 0),
            action(crate::scripting::commands::names::GET_EVENT_TYPE, 1),
            action(crate::scripting::commands::names::INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            action(crate::scripting::commands::names::GET_CURRENT_EVENT, 0),
            action(crate::scripting::commands::names::GET_EVENT_OBJECT, 2),
            action(crate::scripting::commands::names::PRINT_OBJECT, 2),
            Op::Retn,
        ],
    ))
}

/// StartCharGen run with `args` (pushed as given, the first popped first) then a print of "after", with the module's
/// script printing each event it is given and `data` as the host: the run's answer and what was printed, in order.
fn start_char_gen_run(
    w: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    args: &[Value],
) -> (Result<(), crate::scripting::machine::Error>, Vec<String>) {
    let module = w.module();
    w.script_state_mut(module).unwrap().script = "m_core".into();
    let mut scripts = Named(vec![("m_core".into(), event_printer("m_core"))]);
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(action(START_CHAR_GEN, args.len() as u8));
    ops.extend([Op::Const(Value::Int(0)), s("after"), action(PRINT_STRING, 2), Op::Retn]);
    let script = Arc::new(Script::assemble("test", ops));
    let mut functions = crate::scripting::delivery::functions(w);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    let result = Machine::default().run(&script, &mut functions);
    let log = functions
        .game
        .take_printed()
        .into_iter()
        .filter(|l| !l.starts_with("gui:"))
        .collect();
    (result, log)
}

/// STARTCHARGEN (0x0066B0E0) pops the object, the mode, then bImportEnabled; a cell that is not of its type fails the
/// command (-639, 0x0066B136) before anything is done.
#[test]
fn start_char_gen_0x0066b0e0_fails_on_an_argument_of_the_wrong_type() {
    let mut w = World::default();
    let hero = w.hero();
    let (result, log) = start_char_gen_run(&mut w, None, &[O(hero), s_value("one"), I(1)]);
    assert!(result.is_err(), "a mode that is not an int fails the script");
    assert!(log.is_empty(), "the script ends at the command");
    assert_eq!(w.interface().start_chargen, None);
    assert!(!w.interface().chargen_import_enabled);
    assert!(w.game_mode_controller().requests().is_empty());
    let (result, _) = start_char_gen_run(&mut w, None, &[I(5), I(0), I(1)]);
    assert!(result.is_err(), "an object that is an int fails the script");
    assert!(w.game_mode_controller().requests().is_empty());
}

fn s_value(text: &str) -> Value {
    Value::String(Arc::from(text))
}

/// STARTCHARGEN (0x0066B0E0): creation (mode 0) in a run started with runcutscene (EclipseGame +0x251, 0x0066B19D) does
/// nothing at all; a level-up is not gated by it (the JNZ at 0x0066B16C).
#[test]
fn start_char_gen_0x0066b0e0_skips_creation_in_a_runcutscene_launch() {
    let mut w = World::default();
    let hero = w.hero();
    let (result, _) = start_char_gen_run(&mut w, Some(&RunCutscene), &[O(hero), I(0), I(1)]);
    assert!(result.is_ok());
    assert_eq!(w.interface().start_chargen, None);
    assert!(!w.interface().chargen_import_enabled);
    assert!(w.game_mode_controller().requests().is_empty());
    let (result, _) = start_char_gen_run(&mut w, Some(&RunCutscene), &[O(hero), I(1), I(0)]);
    assert!(result.is_ok());
    assert_eq!(w.interface().start_chargen, Some((hero, 1)));
    assert!(w.interface().chargen.level_up);
    assert!(!w.game_mode_controller().requests().is_empty());
    // Without the launch option creation goes ahead.
    let mut w = World::default();
    let hero = w.hero();
    let (result, _) = start_char_gen_run(&mut w, Some(&AddIns), &[O(hero), I(0), I(1)]);
    assert!(result.is_ok());
    assert_eq!(w.interface().start_chargen, Some((hero, 0)));
}

/// STARTCHARGEN (0x0066B0E0): an object that is no creature (GetCreatureById 0x005D58C0 null, 0x0066B1BD) gets nothing,
/// in any mode: no screen, no import flag, no level-up byte, no mode; the command succeeds.
#[test]
fn start_char_gen_0x0066b0e0_does_nothing_for_an_object_that_is_no_creature() {
    let mut w = World::default();
    let placeable = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for mode in [0, 1] {
        let (result, log) = start_char_gen_run(&mut w, None, &[O(placeable), I(mode), I(1)]);
        assert!(result.is_ok());
        assert_eq!(log, ["after"]);
        assert_eq!(w.interface().start_chargen, None);
        assert!(!w.interface().chargen_import_enabled);
        assert!(!w.interface().chargen.level_up);
        assert!(w.game_mode_controller().requests().is_empty());
    }
}

/// STARTCHARGEN (0x0066B0E0): a level-up of a creature whose auto level-up is on sends AutoLevelUpMessage
/// (Messages::Send at 0x0066B22C), whose handler (0x007FCF60) delivers CHARGEN_AUTOLEVEL to the module at once, the
/// creature its object 0: the module's script has run before the command returns. Then it ends (0x0066B2C2): no screen,
/// no level-up byte, no mode, the import flag untouched, nothing queued.
#[test]
fn start_char_gen_0x0066b0e0_delivers_the_auto_level_up_inside_the_command() {
    let mut w = World::default();
    let hero = w.hero();
    w.interface_mut().auto_level_up.insert(hero, 1);
    w.interface_mut().chargen_import_enabled = true;
    let queued = w.queue_len();
    let (result, log) = start_char_gen_run(&mut w, None, &[O(hero), I(1), I(0)]);
    assert!(result.is_ok());
    assert_eq!(
        log,
        [
            crate::gui::levelup::CHARGEN_AUTOLEVEL.to_string(),
            format!("{hero:x}"),
            "after".to_owned()
        ]
    );
    assert_eq!(w.queue_len(), queued, "delivered, not queued");
    assert_eq!(w.interface().start_chargen, None, "no level-up screen");
    assert!(w.interface().chargen_import_enabled, "the import flag untouched");
    assert!(!w.interface().chargen.level_up, "the level-up byte not written");
    assert!(w.game_mode_controller().requests().is_empty(), "no mode asked for");
}

/// STARTCHARGEN (0x0066B0E0): after the auto level-up's event, for the party's hero alone (0x0066B253) the story so far
/// records the level (`RecordStorySoFarLevelUp` 0x00646740); another creature's auto level-up records nothing.
#[test]
fn start_char_gen_0x0066b0e0_records_the_heros_auto_level_up_in_the_story() {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let other = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
    for c in [hero, other] {
        w.interface_mut().auto_level_up.insert(c, 1);
    }
    start_char_gen_run(&mut w, None, &[O(other), I(1), I(0)]).0.unwrap();
    assert!(w.interface().story_so_far.level_ups.is_empty(), "not the hero");
    start_char_gen_run(&mut w, None, &[O(hero), I(1), I(0)]).0.unwrap();
    assert_eq!(
        w.interface().story_so_far.level_ups.len(),
        1,
        "the hero's level recorded"
    );
}

/// STARTCHARGEN (0x0066B0E0) takes the auto level-up path in mode 1 alone (`CMP [ESP+0xC],1` at 0x0066B1D6) and only
/// for a non-zero GetAutoLevelUp (0x0066B1EA): creation of a creature with it on, or a level-up with it 0 or never set,
/// sends no event and gives the creature its screen and the mode.
#[test]
fn start_char_gen_0x0066b0e0_takes_the_auto_path_only_for_a_level_up_with_it_on() {
    for (mode, auto) in [(0, Some(1)), (1, Some(0)), (1, None)] {
        let mut w = World::default();
        let hero = w.hero();
        if let Some(a) = auto {
            w.interface_mut().auto_level_up.insert(hero, a);
        }
        let (_, log) = start_char_gen_run(&mut w, None, &[O(hero), I(mode), I(1)]);
        assert_eq!(log, ["after"], "mode {mode}, auto {auto:?}: no event");
        assert_eq!(w.interface().start_chargen, Some((hero, mode)));
        assert_eq!(w.interface().chargen.level_up, mode == 1);
        assert!(!w.game_mode_controller().requests().is_empty());
    }
}

/// STARTCHARGEN (0x0066B0E0) with a mode neither 0 nor 1: no screen is given the creature (the JNZ at 0x0066B322) and
/// no import flag is stored, but the level-up byte is still written (false, 0x0066B374) and character creation's mode
/// is still asked for (0x0066B38D).
#[test]
fn start_char_gen_0x0066b0e0_asks_for_the_mode_for_any_other_mode() {
    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    let hero = w.hero();
    w.interface_mut().chargen.level_up = true;
    let (result, _) = start_char_gen_run(&mut w, None, &[O(hero), I(2), I(1)]);
    assert!(result.is_ok());
    assert!(!w.interface().chargen_import_enabled);
    assert!(!w.interface().chargen.level_up);
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::CharGen);
}

/// StartCharGen (0x0066B0E0) asks for character creation's mode unforced (`SetGameMode(0xB, 0, 0)`, the CALL at
/// 0x0066B38D) after setting the mode's level-up byte to whether it is a level-up (0x0066B377); the controller's next
/// update takes the request off its stack, and the mode's enter clears the finished byte (0x0071956A). A level-up of a
/// creature whose auto level-up is on ends at its message (the jump to 0x0066B394) and asks for no mode.
#[test]
fn start_chargen_asks_for_character_creations_mode_and_the_controller_takes_it() {
    use crate::test_support::call;
    use Value::{Int as I, Object as O};
    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    let hero = w.hero();
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(1), I(0)]);
    assert!(w.interface().chargen.level_up);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Explore,
        "filed, not switched"
    );
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::CharGen);
    assert!(!w.interface().chargen.finished);
    assert!(w.game_mode_controller().requests().is_empty());

    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    let hero = w.hero();
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(0), I(0)]);
    assert!(!w.interface().chargen.level_up, "creation");
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::CharGen);

    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    let hero = w.hero();
    w.interface_mut().auto_level_up.insert(hero, 1);
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(1), I(0)]);
    assert!(
        w.game_mode_controller().requests().is_empty(),
        "the auto level-up asks for no mode"
    );
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
}

/// A world in character creation (mode 11) entered from `base`.
fn in_chargen_from(base: GameMode) -> World {
    let mut w = World::default();
    w.ask_and_take(base, true);
    w.set_game_mode(GameMode::CharGen, false);
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::CharGen);
    assert!(w.interface().chargen.is_interruptible());
    w
}

/// `FinishFullScreenGUIForMode` (0x0060B200) in mode 11 with the hero's folder made sets the mode's finished byte
/// (`SetFinished` 0x00719290, the JMP at 0x0060B241): `IsInterruptible` (0x00719260) answers false, and the
/// controller's next update takes the standing base slot (`TakeRequest` 0x00640C60), so creation is left for explore.
/// The finish takes no base of its own: creation entered from combat is left for combat, the standing base slot.
#[test]
fn finish_full_screen_gui_for_mode_0x0060b200_finishes_character_creation_with_its_folder() {
    for base in [GameMode::Explore, GameMode::Combat] {
        let mut w = in_chargen_from(base);
        assert!(w.finish_chargen(true), "{base:?}");
        assert!(!w.interface().chargen.is_interruptible(), "{base:?}");
        w.tick(0.0);
        assert_eq!(w.game_mode_controller().mode(), base);
    }
}

/// Without the hero's folder made (`CreateCharacterFolder` 0x00645FC0 false, the JZ at 0x0060B235) nothing is finished:
/// creation stays interruptible and stays through the next update.
#[test]
fn finish_full_screen_gui_for_mode_0x0060b200_without_the_folder_finishes_nothing() {
    let mut w = in_chargen_from(GameMode::Explore);
    assert!(!w.finish_chargen(false));
    assert!(w.interface().chargen.is_interruptible());
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::CharGen);
    assert!(w.interface().chargen.is_interruptible());
}

/// In a mode neither 3 nor 11 (the JNZ at 0x0060B217) nothing is finished: the mode stays, and creation entered after
/// it starts unfinished.
#[test]
fn finish_full_screen_gui_for_mode_0x0060b200_in_another_mode_finishes_nothing() {
    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    assert!(!w.finish_chargen(true));
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
    w.set_game_mode(GameMode::CharGen, false);
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::CharGen);
    assert!(w.interface().chargen.is_interruptible());
}

/// In the GUI mode (3, the JZ at 0x0060B212) the finish is the GUI mode's (`GameModeGUI::SetFinished` 0x00717BA0, the
/// JMP at 0x0060B250): the game goes back to the standing base, and the host is told to unpause only where the game was
/// not paused as the mode was entered. Creation's finish does nothing there.
#[test]
fn finish_full_screen_gui_for_mode_0x0060b200_finishes_the_gui_mode() {
    for (base, paused) in [(GameMode::Explore, false), (GameMode::Combat, true)] {
        let mut w = World::default();
        w.ask_and_take(base, true);
        w.enter_gui_mode(paused);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Gui);
        assert!(!w.finish_chargen(true), "the GUI mode is not creation");
        assert_eq!(w.game_mode_controller().mode(), GameMode::Gui);
        assert_eq!(w.leave_gui_mode(), !paused);
        assert_eq!(w.game_mode_controller().mode(), base);
    }
}
