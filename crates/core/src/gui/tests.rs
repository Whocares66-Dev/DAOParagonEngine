//! Tests of the interface: its script functions, the game mode, GUIs, sounds, quickbars and the console.

use super::quickbar::{QuickSlot, quickslot_usable, set_quickslot};
use super::sound::SoundRequest;
use super::system::{gui_closed, gui_opened, gui_opened_int, training_event};
use super::*;
use crate::gui::full_screen::Screen;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    ACTIVATE_SOUND_BY_TAG, BEGIN_SLIDESHOW, BEGIN_TRAINING_STEP, CHAR_GEN_CLEAR_ABILITY_LIST, DEBUG_CONSOLE_COMMAND,
    DISPLAY_FLOATY_MESSAGE, DISPLAY_STATUS_MESSAGE, DO_AUTO_SAVE, GET_ACHIEVEMENT_COUNT_BY_ID, GET_AUTO_LEVEL_UP,
    GET_CAN_LEVEL_UP, GET_GAME_MODE, GET_GAME_PLOT_ASSIST, GET_HAS_ACHIEVEMENT, GET_HAS_ACHIEVEMENT_BY_ID,
    GET_M2DA_COLUMNS, GET_MAP_PIN_STATE, GET_MAX_LEVEL, GET_PARTY_PICKER_GUI_STATUS, GET_PLATFORM, GET_PLAY_TIME,
    GET_PRC_ENABLED, GET_QUICKSLOT, GET_STRING_BY_STRING_ID, GET_TIME, GET_TLK_TABLE_STRING, HIGHLIGHT_GUI_ELEMENT,
    INCREMENT_ACHIEVEMENT_COUNT_BY_ID, IS_PACKAGE_LOADED, IS_PRC_AVAILABLE, LOAD_CUTSCENE, LOCK_QUICKSLOT_BAR,
    LOG_STORY_EVENT, OPEN_FADE_MAP, OPEN_INVENTORY, OPEN_ITEM_UPGRADE_GUI, OPEN_STORE, PLAY_MOVIE, PLAY_MUSIC,
    PLAY_SOUND, PLAY_SOUND_OBJECT, PLAY_SOUND_SET, PRINT_STRING, READ_INI_ENTRY, REQUEST_TARGET, RESET_ATMOSPHERE,
    REVEAL_CURRENT_MAP, SEND_ONLINE_TELEMETRY, SET_ATMOSPHERE, SET_ATMOSPHERE_RGB, SET_AUTO_LEVEL_UP, SET_CAN_LEVEL_UP,
    SET_CHAMPIONSHIP_SCOREBOARD_ENTRY, SET_DEATH_HINT, SET_GAME_COMPLETION_PERCENTAGE, SET_GAME_MODE, SET_LOC_NAME,
    SET_MAP_PATCH_STATE, SET_MAP_PIN_STATE, SET_MUSIC_INTENSITY, SET_MUSIC_VOLUME_STATE_BY_TAG,
    SET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_STAGE, SET_PHYSICS_CONTROLLER, SET_PLOT_GIVER, SET_QUICKSLOT,
    SET_QUICKSLOT_BAR, SET_SOUND_SET, SET_TOURNAMENT_SCOREBOARD_ENTRY, SET_TRAINING_MODE, SET_ZOOM_LEVEL,
    SHOW_AREA_UNLOCKED_NOTIFICATION, SHOW_DEATH_SCREEN, SHOW_FLOATY_ICON, SHOW_PARTY_PICKER_GUI, SHOW_POPUP,
    SHOW_SPEC_UNLOCKED_NOTIFICATION, SHOW_START_MENU, SHOW_TUTORIAL, SIGNAL_DAMAGE, START_CHAR_GEN, STOP_SOUND,
    TOGGLE_GAME_PAUSE, UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID, UPDATE_ONLINE_STATISTIC,
};
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::objects::trigger::{Trigger, TriggerClass};
use crate::world::state::object::ObjectType;
use crate::world::state::tests_support::Conversations;
use std::sync::Arc;

#[test]
fn a_scene_raises_gui_opened_once_until_closed() {
    let mut w = World::default();
    let mut f = crate::scripting::delivery::functions(&mut w);
    assert!(gui_opened(&mut f, 22, false));
    assert!(!gui_opened(&mut f, 22, false));
    assert!(gui_opened(&mut f, 9, false));
    gui_closed(f.game.world, 22);
    assert!(gui_opened(&mut f, 22, false));
    assert!(!gui_opened(&mut f, -1, false));
    assert_eq!(
        (
            gui_opened_int(8, true),
            gui_opened_int(8, false),
            gui_opened_int(9, true)
        ),
        (2, 8, 9)
    );
    assert_eq!(training_event(8, false), Some(1063));
    assert_eq!(training_event(8, true), None);
    assert_eq!(
        (training_event(46, false), training_event(23, false)),
        (Some(1062), Some(1061))
    );
    assert_eq!(training_event(22, false), None);
}

fn run(world: &mut World, ops: Vec<Op>) -> (Vec<String>, Vec<Value>) {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    machine.run(&script, &mut functions).unwrap();
    let log = functions.game.take_printed();
    (log, machine.stack().to_vec())
}

/// [`run`] over the tables given.
fn run_over(world: &mut World, tables: &dyn crate::world::game::Data, ops: Vec<Op>) -> (Vec<String>, Vec<Value>) {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(tables);
    machine.run(&script, &mut functions).unwrap();
    let log = functions.game.take_printed();
    (log, machine.stack().to_vec())
}

fn int(i: i32) -> Op {
    Op::Const(Value::Int(i))
}

/// LOGSTORYEVENT (0x00666DA0) run on `world` with `pushed` under the call: the stack after, or the command's error.
fn log_story_event(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: LOG_STORY_EVENT,
        args: 1,
    });
    ops.push(Op::Retn);
    run_status(world, ops)
}

/// An id above 0 is logged once through `ForScript_LogStoryEvent(id, L"")` (0x00643BF0, CALL at 0x00666E36; the empty
/// string built at 0x00666E13): the id, the play time's whole seconds and an empty text.
#[test]
fn logstoryevent_0x00666da0_logs_an_id_above_0_with_an_empty_text() {
    let mut world = World::default();
    world.tick(5.5);
    log_story_event(&mut world, vec![int(7)]).unwrap();
    let events = &world.interface().story_so_far.events;
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(
        (events[0].id, events[0].play_time, events[0].screenshot.as_str()),
        (7, 5, "")
    );
    // The smallest id that passes the test.
    log_story_event(&mut world, vec![int(1)]).unwrap();
    assert_eq!(world.interface().story_so_far.events.len(), 2);
    assert_eq!(world.interface().story_so_far.events[1].id, 1);
}

/// `JLE` at 0x00666DF6 is a signed compare against 0: 0 and any negative id (i32::MIN included) are not logged, and the
/// command still answers 0.
#[test]
fn logstoryevent_0x00666da0_logs_nothing_at_or_below_0() {
    let mut world = World::default();
    for id in [0, -3, i32::MIN] {
        assert!(log_story_event(&mut world, vec![int(id)]).is_ok(), "{id}");
    }
    assert!(
        world.interface().story_so_far.events.is_empty(),
        "{:?}",
        world.interface().story_so_far.events
    );
}

/// A top cell that is no int, or an empty stack, fails StackPopInteger (0x00A2F3C0): -639 (0x00666DEA), the script
/// fails and nothing is logged.
#[test]
fn logstoryevent_0x00666da0_a_failed_pop_fails_and_logs_nothing() {
    for pushed in [vec![s("7")], vec![Op::Const(Value::Float(7.0))], vec![]] {
        let mut world = World::default();
        assert!(log_story_event(&mut world, pushed).is_err());
        assert!(world.interface().story_so_far.events.is_empty());
    }
}

/// After its pop the command pushes nothing and answers 0 (0x00666E4C), logged or not: the cell under the id stays alone.
/// Each call with an id above 0 appends again, with no dedup.
#[test]
fn logstoryevent_0x00666da0_pushes_nothing_and_appends_every_call() {
    let mut world = World::default();
    assert_eq!(
        log_story_event(&mut world, vec![int(9), int(4)]).unwrap(),
        [Value::Int(9)]
    );
    assert_eq!(
        log_story_event(&mut world, vec![int(9), int(0)]).unwrap(),
        [Value::Int(9)]
    );
    log_story_event(&mut world, vec![int(4)]).unwrap();
    let ids: Vec<u32> = world.interface().story_so_far.events.iter().map(|e| e.id).collect();
    assert_eq!(ids, [4, 4]);
}

fn s(text: &str) -> Op {
    Op::Const(Value::String(Arc::from(text)))
}

struct Bark;

impl crate::scripting::events::Scripts for Bark {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == "bark").then(|| {
            Arc::new(Script::assemble(
                "bark",
                vec![
                    int(0),
                    s("barked"),
                    Op::Action {
                        command: PRINT_STRING,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ))
        })
    }
}

/// #44: DEBUG_ConsoleCommand (704) answers as the console's Execute (0x008425C0): an unknown command the error with
/// the whole line, the three registered ones their own answers (0x00616A90, 0x00616C70, 0x006D8130).
#[test]
fn console_commands_answer_as_the_exe_registers_them() {
    let mut world = World::default();
    let (_, stack) = run(
        &mut world,
        vec![
            s("textfield 1 2 hello"),
            Op::Action {
                command: DEBUG_CONSOLE_COMMAND,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        stack,
        [Value::String(Arc::from(
            "ERROR: Cannot execute function \"textfield 1 2 hello\""
        ))]
    );
    let (_, stack) = run(
        &mut world,
        vec![
            s(""),
            Op::Action {
                command: DEBUG_CONSOLE_COMMAND,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::String(Arc::from(""))]);
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(
        f.console_command("RefreshModuleResources").unwrap(),
        "Module Resources Refreshed"
    );
    assert_eq!(f.console_command("addrecipe 12").unwrap(), "Added recipe 12");
    let mut bark = Bark;
    f.game.scripts = Some(&mut bark);
    assert_eq!(f.console_command("runscript howl").unwrap(), "Failure: No such script");
    assert_eq!(
        f.console_command("runscript bark.ncs").unwrap(),
        "Failure: No such script"
    );
    f.game.take_printed();
    assert_eq!(f.console_command("runscript bark loudly").unwrap(), "Success");
    assert_eq!(f.game.printed(), ["barked", "console: runscript bark loudly: Success"]);
}

/// Console::AddRecipe (0x00616C70): with no argument (0x004C0E80 against "") the answer is its usage and nothing is
/// learnt; whitespace alone after the word is no argument (the console's Execute 0x008426AF).
#[test]
fn addrecipe_with_no_argument_answers_its_usage_and_learns_nothing() {
    let mut world = World::default();
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(f.console_command("addrecipe").unwrap(), "AddRecipe [recipe ID]");
    assert_eq!(f.console_command("addrecipe   ").unwrap(), "AddRecipe [recipe ID]");
    assert!(f.game.world.party_recipes().is_empty());
}

/// Console::AddRecipe (0x00616C70): with no party (GetParty 0x005D57C0 null, 0x00616D20) the answer is the usage even
/// with an id, and nothing is learnt.
#[test]
fn addrecipe_with_no_party_answers_its_usage_and_learns_nothing() {
    let mut world = World::default();
    let party = world.party();
    world.destroy(party);
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(f.console_command("addrecipe 12").unwrap(), "AddRecipe [recipe ID]");
    assert!(f.game.world.party_recipes().is_empty());
}

/// Console::AddRecipe (0x00616C70): the id is the argument's leading int as wcstol with base 0 reads it
/// (ForScript_StringToInt 0x004C0950): the base from the prefix, a sign, the rest ignored, 0 for no digits; the answer
/// gives it in decimal.
#[test]
fn addrecipe_learns_the_arguments_leading_int_as_wcstol_reads_it() {
    let mut world = World::default();
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(f.console_command("addrecipe 0x10").unwrap(), "Added recipe 16");
    assert_eq!(f.console_command("addrecipe 010").unwrap(), "Added recipe 8");
    assert_eq!(f.console_command("addrecipe -3z").unwrap(), "Added recipe -3");
    assert_eq!(f.console_command("addrecipe 7 9").unwrap(), "Added recipe 7");
    assert_eq!(f.console_command("addrecipe abc").unwrap(), "Added recipe 0");
    assert_eq!(f.game.world.party_recipes(), [16, 8, -3, 7, 0]);
}

/// Console::AddRecipe (0x00616C70) through `Inventory::LearnRecipe` (0x007408B0): an id the party's list has, however
/// learnt, is not appended again (0x00768B80), yet the answer is still "Added recipe"; ids keep the order learnt.
#[test]
fn addrecipe_appends_an_id_once_in_the_order_learnt_and_answers_added_regardless() {
    let mut world = World::default();
    *world.party_recipes_mut() = vec![5];
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(f.console_command("addrecipe 12").unwrap(), "Added recipe 12");
    assert_eq!(f.console_command("addrecipe 5").unwrap(), "Added recipe 5");
    assert_eq!(f.console_command("addrecipe 12").unwrap(), "Added recipe 12");
    assert_eq!(f.game.world.party_recipes(), [5, 12]);
}

/// Console::AddRecipe (0x00616C70) is reached by its word in any case (the console's Execute lower-cases it).
#[test]
fn addrecipe_is_reached_by_its_word_in_any_case() {
    let mut world = World::default();
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(f.console_command("AddRecipe 12").unwrap(), "Added recipe 12");
    assert_eq!(f.console_command("ADDRECIPE 7").unwrap(), "Added recipe 7");
    assert_eq!(f.game.world.party_recipes(), [12, 7]);
}

#[test]
fn set_sound_set_gives_a_creature_its_set_and_default_and_a_save_only_its_set() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    // The template load: both (0x006C06F0).
    crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_default");
    assert_eq!(
        crate::world::creature::set_sound_set::sound_set(&world, hero),
        "ss_pc_default"
    );
    // SetSoundSet(oCreature, sSoundSet): the object popped first, the name as given, set and default.
    let set = |o: u32, name: &str| {
        vec![
            s(name),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: SET_SOUND_SET,
                args: 2,
            },
            Op::Retn,
        ]
    };
    let (log, stack) = run(&mut world, set(hero, "ss_pc_mHuman_wise"));
    assert!(log.is_empty() && stack.is_empty(), "{log:?} {stack:?}");
    let voice = &world.creature_data(hero).voice;
    assert_eq!(voice.sound_set, "ss_pc_mHuman_wise");
    assert_eq!(voice.default_sound_set, "ss_pc_mHuman_wise");
    // Not a creature: nothing.
    run(&mut world, set(chest, "ss_x"));
    assert!(world.creature(chest).is_none_or(|c| c.voice.sound_set.is_empty()));
    // The save load's 16951 (and the GUI's message): the set alone, the default kept.
    crate::world::creature::set_sound_set::set_sound_set(&mut world, hero, "ss_pc_mhuman_cocky", false);
    let voice = &world.creature_data(hero).voice;
    assert_eq!(voice.sound_set, "ss_pc_mhuman_cocky");
    assert_eq!(voice.default_sound_set, "ss_pc_mHuman_wise");
    // The template's name cut at its first '.' (0x006C0972).
    crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_mhuman_cocky.fev");
    assert_eq!(
        crate::world::creature::set_sound_set::sound_set(&world, hero),
        "ss_pc_mhuman_cocky"
    );
    // The template load stores its default even when the set is the same name (+0x988 before the call).
    crate::world::creature::set_sound_set::set_sound_set(&mut world, hero, "ss_pc_default", false);
    crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_default");
    assert_eq!(world.creature_data(hero).voice.default_sound_set, "ss_pc_default");
}

/// An install with one whole add-in, DAO_PRC_CP_1.
struct AddIns;

impl crate::world::game::Data for AddIns {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn addin_whole(&self, uid: &str) -> bool {
        uid.eq_ignore_ascii_case("DAO_PRC_CP_1")
    }
    fn addin_count(&self) -> usize {
        1
    }
    fn ini_value(&self, section: &str, key: &str) -> Option<String> {
        match (section, key) {
            ("GameOptions", "Locale") => Some("en".into()),
            ("GameOptions", "Long") => Some("x".repeat(254)),
            ("GameOptions", "Longer") => Some("x".repeat(255)),
            ("GameOptions", "Shorter") => Some("x".repeat(253)),
            ("GameOptions", "Unset") => Some("(UNASSIGNED)".into()),
            ("OnlineOptions", "Locale") => Some("fr".into()),
            ("onlineoptions", "Locale") => Some("de".into()),
            ("DebugOptions", "SkipCharGen") => Some("0".into()),
            _ => None,
        }
    }
}

/// An `AddIns` host whose game was started with the command line's runcutscene.
struct RunCutscene;

impl crate::world::game::Data for RunCutscene {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ini_value(&self, section: &str, key: &str) -> Option<String> {
        AddIns.ini_value(section, key)
    }
    fn run_cutscene_launch(&self) -> bool {
        true
    }
}

/// Runs ReadIniEntry (0x00674E90) over each (heading, label) and returns the answers.
fn read_ini_entries(data: &dyn crate::world::game::Data, entries: &[(&str, &str)]) -> Vec<Value> {
    let mut world = World::default();
    let mut ops = Vec::new();
    for (heading, label) in entries {
        ops.extend([
            s(label),
            s(heading),
            Op::Action {
                command: READ_INI_ENTRY,
                args: 2,
            },
        ]);
    }
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(data);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

fn ini_text(t: &str) -> Value {
    Value::String(Arc::from(t))
}

/// `ScriptCommand::READINIENTRY` (0x00674E90): the heading is popped first (0x00674F1D), then the label (0x00674F81), and
/// one string is pushed (0x00675142) for each call.
#[test]
fn read_ini_entry_0x00674e90_pops_the_heading_then_the_label_and_pushes_one_string() {
    assert_eq!(
        read_ini_entries(&AddIns, &[("GameOptions", "Locale")]),
        [ini_text("en")]
    );
    assert_eq!(
        read_ini_entries(&AddIns, &[("GameOptions", "Locale"), ("GameOptions", "Missing")]),
        [ini_text("en"), ini_text("")]
    );
}

/// 0x00674E90: the heading "OnlineOptions" (the compare at 0x00674FAB, the `JZ` at 0x00674FC5) answers "Access Denied"
/// (0x00675102) without the file being read, whatever it holds there.
#[test]
fn read_ini_entry_0x00674e90_answers_access_denied_for_online_options() {
    assert_eq!(
        read_ini_entries(&AddIns, &[("OnlineOptions", "Locale"), ("OnlineOptions", "Missing")]),
        [ini_text("Access Denied"), ini_text("Access Denied")]
    );
}

/// 0x00674E90: the OnlineOptions compare (0x004C0E50, `wstring::compare`) is ordinal and case-sensitive, so the heading
/// in another case is read from the file as any other.
#[test]
fn read_ini_entry_0x00674e90_reads_online_options_in_another_case_from_the_file() {
    assert_eq!(
        read_ini_entries(&AddIns, &[("onlineoptions", "Locale")]),
        [ini_text("de")]
    );
    assert_eq!(
        read_ini_entries(&AddIns, &[("ONLINEOPTIONS", "Locale")]),
        [ini_text("")]
    );
}

/// 0x00674E90: any other heading answers DragonAge.ini's value (`ReadIniString` 0x004E1BF0, called at 0x0067500D).
#[test]
fn read_ini_entry_0x00674e90_answers_the_files_value() {
    assert_eq!(
        read_ini_entries(&AddIns, &[("GameOptions", "Locale"), ("GameOptions", "Shorter")]),
        [ini_text("en"), ini_text(&"x".repeat(253))]
    );
}

/// 0x00674E90: a failed read answers "" (0x00675016 to 0x00675035): a missing value, one of exactly 254 or 255
/// characters (0x004E1C66, 0x004E1C6E), or "(UNASSIGNED)" (0x004E1C8B).
#[test]
fn read_ini_entry_0x00674e90_answers_empty_for_a_failed_read() {
    let entries = [
        ("GameOptions", "Missing"),
        ("GameOptions", "Long"),
        ("GameOptions", "Longer"),
        ("GameOptions", "Unset"),
    ];
    assert_eq!(
        read_ini_entries(&AddIns, &entries),
        [ini_text(""), ini_text(""), ini_text(""), ini_text("")]
    );
}

/// 0x00674E90: in a run started with runcutscene (EclipseGame +0x251, 0x006750C5), ("DebugOptions", "SkipCharGen"),
/// compared without case (0x006750D7, 0x006750E9), answers "1" (0x00AE8078) over the file's "0".
#[test]
fn read_ini_entry_0x00674e90_answers_1_for_skip_char_gen_under_runcutscene() {
    let entries = [("DebugOptions", "SkipCharGen"), ("DEBUGOPTIONS", "skipchargen")];
    assert_eq!(read_ini_entries(&RunCutscene, &entries), [ini_text("1"), ini_text("1")]);
    assert_eq!(
        read_ini_entries(&RunCutscene, &[("GameOptions", "Locale")]),
        [ini_text("en")]
    );
}

/// 0x00674E90: without runcutscene (the `JZ` at 0x006750CC), SkipCharGen answers the file's value as any entry does.
#[test]
fn read_ini_entry_0x00674e90_reads_skip_char_gen_from_the_file_without_runcutscene() {
    assert_eq!(
        read_ini_entries(&AddIns, &[("DebugOptions", "SkipCharGen")]),
        [ini_text("0")]
    );
}

/// Runs IsPRCAvailable (0x0066D930, command 836) over `below`, values the script pushed before the call, and returns the
/// stack after it.
fn is_prc_available(data: Option<&dyn crate::world::game::Data>, below: &[Value]) -> Vec<Value> {
    let mut world = World::default();
    let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: IS_PRC_AVAILABLE,
        args: 0,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = data;
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// IsPRCAvailable answers TRUE where the add-in manager lists an add-in (its count above 0, `SETG` at 0x0066D97E).
#[test]
fn is_prc_available_0x0066d930_is_true_where_an_add_in_is_listed() {
    assert_eq!(crate::world::game::Data::addin_count(&AddIns), 1);
    assert_eq!(is_prc_available(Some(&AddIns), &[]), [Value::Int(1)]);
}

/// IsPRCAvailable answers FALSE where the manager lists no add-in (0x0066D9CE): an install with none, and no install.
#[test]
fn is_prc_available_0x0066d930_is_false_where_none_is_listed() {
    assert_eq!(
        crate::world::game::Data::addin_count(&RunCutscene),
        0,
        "the fixture lists no add-in"
    );
    assert_eq!(is_prc_available(Some(&RunCutscene), &[]), [Value::Int(0)]);
    assert_eq!(is_prc_available(None, &[]), [Value::Int(0)]);
}

/// IsPRCAvailable pops nothing: what the script pushed before the call stays under its answer (StackPushInteger at
/// 0x0066D9DF is its one stack operation).
#[test]
fn is_prc_available_0x0066d930_pops_nothing() {
    let below = [Value::Int(7), Value::String(Arc::from("x"))];
    assert_eq!(
        is_prc_available(Some(&AddIns), &below),
        [Value::Int(7), Value::String(Arc::from("x")), Value::Int(1)]
    );
}

#[test]
fn get_prc_enabled_asks_the_install_and_is_package_loaded_the_campaigns_packages() {
    let mut world = World::default();
    world.set_packages(["Core_EP1".to_owned()]);
    let ops = vec![
        s("DAO_PRC_CP_1"),
        Op::Action {
            command: GET_PRC_ENABLED,
            args: 1,
        },
        s("DAO_PRC_CP_2"),
        Op::Action {
            command: GET_PRC_ENABLED,
            args: 1,
        },
        s(""),
        Op::Action {
            command: GET_PRC_ENABLED,
            args: 1,
        },
        s("dao_prc_cp_1"),
        Op::Action {
            command: IS_PACKAGE_LOADED,
            args: 1,
        },
        s("CORE_ep1"),
        Op::Action {
            command: IS_PACKAGE_LOADED,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(&AddIns);
    machine.run(&script, &mut functions).unwrap();
    assert_eq!(
        machine.stack(),
        [
            Value::Int(1),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
            Value::Int(1)
        ]
    );
}

/// GetGameMode hides FlyCam behind the mode it followed; ShowStartMenu unpauses and asks for
/// GM_PREGAME (game_modes.md).
#[test]
fn flycam_hidden_and_the_start_menu() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Combat, false);
    world.ask_and_take(GameMode::FlyCam, false);
    let mode = vec![
        Op::Action {
            command: GET_GAME_MODE,
            args: 0,
        },
        Op::Retn,
    ];
    let (_, stack) = run(&mut world, mode.clone());
    assert_eq!(stack, [Value::Int(1)]);
    world.ask_and_take(GameMode::FlyCam, true);
    let (_, stack) = run(&mut world, mode);
    assert_eq!(stack, [Value::Int(6)]);
    world.set_paused(true);
    let (log, _) = run(
        &mut world,
        vec![
            int(1),
            Op::Action {
                command: SHOW_START_MENU,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(log, ["gui: start menu, credits first"]);
    assert!(!world.paused(), "ReturnToStartMenu's SetPaused(0, 0), 0x005DD34A");
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::FlyCam,
        "filed, not switched (0x005DD51F)"
    );
    world.tick(world.clock().now); // the controller's update takes it (0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    // The music object's +0x94 (end-of-game credits) and the pregame data's scene: 62 with credits, -1 without.
    assert!(world.interface().end_credits_music);
    assert_eq!(world.interface().pregame.scene, 62, "the data the take handed the mode");
    let _ = run(
        &mut world,
        vec![
            int(0),
            Op::Action {
                command: SHOW_START_MENU,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert!(!world.interface().end_credits_music);
    assert_eq!(world.pregame_asked().map(|d| d.scene), Some(-1));
}

/// ShowStartMenu with the given cells pushed and `args` as the instruction's count: the stack left, or the run's error.
fn show_start_menu(world: &mut World, pushed: Vec<Op>, args: u8) -> Result<Vec<Value>, String> {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: SHOW_START_MENU,
        args,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    machine
        .run(&script, &mut functions)
        .map(|_| machine.stack().to_vec())
        .map_err(|e| e.to_string())
}

/// `ScriptCommand::SHOWSTARTMENU` 0x0066A5A0: bShowCredits non-zero (any, SETNZ at 0x0066A61A) sets the music's end-credits
/// byte (0x0066A61D) and the pregame scene 62 (ReturnToStartMenu 0x005DD310 with 1, the CALL at 0x0066A633).
#[test]
fn showstartmenu_0x0066a5a0_credits_set_the_music_byte_and_scene_62() {
    let mut world = World::default();
    show_start_menu(&mut world, vec![int(5)], 1).unwrap();
    assert!(world.interface().end_credits_music);
    assert_eq!(world.pregame_asked().map(|d| d.scene), Some(62));
}

/// 0x0066A61D: bShowCredits 0 clears the byte an earlier credits call set, and the scene asked for is -1, none.
#[test]
fn showstartmenu_0x0066a5a0_no_credits_clear_the_music_byte_and_the_scene() {
    let mut world = World::default();
    show_start_menu(&mut world, vec![int(1)], 1).unwrap();
    show_start_menu(&mut world, vec![int(0)], 1).unwrap();
    assert!(!world.interface().end_credits_music);
    assert_eq!(world.pregame_asked().map(|d| d.scene), Some(-1));
}

/// `CMP argc,0 / JLE` at 0x0066A5DC, the local zeroed at 0x0066A5D4: with no argument nothing is popped (the caller's cell
/// below stays) and the call is one with FALSE.
#[test]
fn showstartmenu_0x0066a5a0_no_argument_is_without_credits_and_pops_nothing() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.interface_mut().end_credits_music = true;
    let stack = show_start_menu(&mut world, vec![int(7)], 0).unwrap();
    assert_eq!(stack, [Value::Int(7)]);
    assert!(!world.interface().end_credits_music);
    assert_eq!(world.pregame_asked().map(|d| d.scene), Some(-1));
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
}

/// GM_PREGAME is asked for unforced and only filed (0x005DD51F): the mode is unchanged until the controller's update.
#[test]
fn showstartmenu_0x0066a5a0_files_pregame_for_the_controllers_update() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    show_start_menu(&mut world, vec![int(0)], 1).unwrap();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
}

/// The game is unpaused through SetPaused(0, 0) (0x005D6740, from ReturnToStartMenu at 0x005DD34A).
#[test]
fn showstartmenu_0x0066a5a0_unpauses_the_game() {
    let mut world = World::default();
    assert!(world.set_paused(true));
    assert!(world.paused());
    show_start_menu(&mut world, vec![int(1)], 1).unwrap();
    assert!(!world.paused());
}

/// SetPaused's rule holds and the command writes no pause state of its own: with a training mode on the unpause is refused,
/// the game stays paused and ToggleGamePause's flag is as it was, but the start menu is asked for all the same.
#[test]
fn showstartmenu_0x0066a5a0_a_training_mode_keeps_the_pause() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    assert!(world.set_paused(true));
    world.interface_mut().training_mode = 1;
    show_start_menu(&mut world, vec![int(0)], 1).unwrap();
    assert!(world.paused());
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
}

/// An argument that is no int fails the command (-639, 0x0066A5F2) before anything changes.
#[test]
fn showstartmenu_0x0066a5a0_a_non_int_fails_with_nothing_changed() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    assert!(world.set_paused(true));
    assert!(show_start_menu(&mut world, vec![s("1")], 1).is_err());
    assert!(!world.interface().end_credits_music);
    assert_eq!(world.pregame_asked(), None, "nothing filed");
    assert!(world.paused());
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
}

/// It pushes nothing (the return 0 at 0x0066A771 is the command's status): the script goes on, the cell below the argument
/// untouched.
#[test]
fn showstartmenu_0x0066a5a0_pushes_nothing() {
    let mut world = World::default();
    assert_eq!(
        show_start_menu(&mut world, vec![int(9), int(1)], 1).unwrap(),
        [Value::Int(9)]
    );
}

/// ToggleGamePause with the given cells pushed (one argument, as script.ldf declares it): the stack left, or the run's error.
fn toggle_game_pause(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: TOGGLE_GAME_PAUSE,
        args: 1,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    machine
        .run(&script, &mut functions)
        .map(|_| machine.stack().to_vec())
        .map_err(|e| e.to_string())
}

/// `ScriptCommand::TOGGLEGAMEPAUSE` 0x0066A7A0: an int that is not 0 pauses the game, SetPaused(1, 0) at 0x0066A7EB, whatever
/// its value.
#[test]
fn togglegamepause_0x0066a7a0_a_non_zero_int_pauses() {
    let mut world = World::default();
    toggle_game_pause(&mut world, vec![int(5)]).unwrap();
    assert!(world.paused());
    toggle_game_pause(&mut world, vec![int(1)]).unwrap();
    assert!(world.paused(), "an int sets, it does not toggle");
}

/// 0x0066A7F8: an int of 0 unpauses, SetPaused(0, 0); a game already unpaused stays so.
#[test]
fn togglegamepause_0x0066a7a0_zero_unpauses() {
    let mut world = World::default();
    assert!(world.set_paused(true));
    toggle_game_pause(&mut world, vec![int(0)]).unwrap();
    assert!(!world.paused());
    toggle_game_pause(&mut world, vec![int(0)]).unwrap();
    assert!(!world.paused());
}

/// StackPopInteger (0x00A2F3C0) answers 0 and pops nothing for a top cell that is no int: the command does not fail but
/// toggles the pause (SETZ at 0x0066A7C9 on the byte read at 0x0066A7C2), the cell left where it was.
#[test]
fn togglegamepause_0x0066a7a0_no_int_on_top_toggles_and_pops_nothing() {
    let mut world = World::default();
    let stack = toggle_game_pause(&mut world, vec![s("x")]).unwrap();
    assert_eq!(stack, [Value::String(Arc::from("x"))]);
    assert!(world.paused());
    let stack = toggle_game_pause(&mut world, vec![Op::Const(Value::Float(1.0))]).unwrap();
    assert_eq!(stack, [Value::Float(1.0)]);
    assert!(!world.paused());
}

/// An empty stack fails StackPopInteger as well (JNZ at 0x0066A7B2 not taken): the pause is toggled, both ways, and the
/// script goes on.
#[test]
fn togglegamepause_0x0066a7a0_an_empty_stack_toggles() {
    let mut world = World::default();
    assert_eq!(toggle_game_pause(&mut world, vec![]).unwrap(), []);
    assert!(world.paused());
    assert_eq!(toggle_game_pause(&mut world, vec![]).unwrap(), []);
    assert!(!world.paused());
}

/// byPlayer is 0 on every path (0x0066A7BB, 0x0066A7E5), so a training mode refuses the unpause (SetPaused 0x005D6780):
/// neither an int 0 nor a toggle of a paused game unpauses it, and the command answers 0 all the same. A pause goes through.
#[test]
fn togglegamepause_0x0066a7a0_a_training_mode_refuses_its_unpause() {
    let mut world = World::default();
    world.interface_mut().training_mode = 1;
    toggle_game_pause(&mut world, vec![int(1)]).unwrap();
    assert!(world.paused());
    toggle_game_pause(&mut world, vec![int(0)]).unwrap();
    assert!(world.paused());
    toggle_game_pause(&mut world, vec![s("x")]).unwrap();
    assert!(world.paused());
}

/// XOR EAX,EAX before each RET (0x0066A7D5, 0x0066A7F0, 0x0066A7FD): it pushes nothing and the script goes on, the cell
/// below the argument untouched.
#[test]
fn togglegamepause_0x0066a7a0_pushes_nothing() {
    let mut world = World::default();
    assert_eq!(
        toggle_game_pause(&mut world, vec![int(9), int(1)]).unwrap(),
        [Value::Int(9)]
    );
    assert_eq!(
        toggle_game_pause(&mut world, vec![int(9), int(0)]).unwrap(),
        [Value::Int(9)]
    );
}

/// abi_base's row 500 as an item ability (AbilityType 4).
const POTION_ROW: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(1, "AbilityType", 500, 4), (1, crate::test_support::ANY_COLUMN, 500, 0)],
    ..crate::test_support::Tables::NONE
};

/// SetQuickslot on a creature, as the script command makes it (no template).
fn put_slot(world: &mut World, o: u32, slot: i32, ability: i32, tag: &str) {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(&POTION_ROW);
    set_quickslot(&mut f, o, slot, ability, tag, "");
}

/// An item slot holds its item by object id with copies of its tag and template (DAOLib dev/GUI.md, "The quickbar:
/// ... a slot's item"): the item gone, the slot stays with its copies, greyed with CanUseAbility's 244342; another item
/// of the same tag does not take its place (the item is resolved by id only); ability 0 empties the slot and its copies.
#[test]
fn an_item_slot_keeps_its_copies_when_the_item_is_gone() {
    let mut world = World::default();
    let hero = world.hero();
    let potion = |w: &mut World| {
        let item = w.add(
            ObjectType::Item,
            "gen_im_potion",
            "gen_im_cns_pot",
            OBJECT_INVALID,
            Vec3::ZERO,
        );
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            stack: 1,
            ..Default::default()
        });
        data.ability = 500;
        data.owner = w.pack_of(hero);
        w.insert_part(item, data);
        let pack = w.pack_of(hero);
        w.holdings_mut(pack).unwrap().inventory.push(item);
        // The party's OnItemAdded gives the pool the item's ability (a quickbar slot is usable only with it).
        crate::test_support::install_item_ability_types(w);
        crate::game::party::item_abilities::on_item_added(w, item);
        item
    };
    let item = potion(&mut world);
    put_slot(&mut world, hero, 7, 500, "GEN_IM_POTION");
    let bar = &world.interface().quickbars[&hero];
    assert_eq!(
        bar.slots[&(0, 7)],
        QuickSlot {
            ability: 500,
            item,
            tag: "GEN_IM_POTION".into(),
            template: "gen_im_cns_pot".into(),
            reason: -1,
            // A new record is the constructor's, marked changed (`QuickslotEntry` 0x00629FD0, 0x0062A022).
            changed: true,
        }
    );
    let usable = |w: &mut World, slot: i32| {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&POTION_ROW);
        quickslot_usable(&mut f, hero, slot)
    };
    assert_eq!(usable(&mut world, 7), Ok(()));
    world.destroy(item);
    let bar = &world.interface().quickbars[&hero];
    assert_eq!(
        (bar.slots[&(0, 7)].ability, bar.slots[&(0, 7)].item),
        (500, item),
        "the id stays"
    );
    assert_eq!(bar.slots[&(0, 7)].tag, "GEN_IM_POTION", "the copies stay");
    // The item gone, its instance with it: no source of the ability for the slot's tag (`HasAbilitySource` 0x0071C0A0).
    assert_eq!(
        usable(&mut world, 7),
        Err(Some(crate::game::abilities::gate::REASON_NO_ITEM))
    );
    // Another of the tag in the pack gives the pool its instance again; the slot is asked by its tag (the record's, pushed
    // by 0x0071D1B0), not its item id, so it is usable.
    potion(&mut world);
    assert_eq!(usable(&mut world, 7), Ok(()));
    assert_eq!(usable(&mut world, 8), Err(None), "an empty slot");
    put_slot(&mut world, hero, 7, 0, "");
    let bar = &world.interface().quickbars[&hero];
    assert!(!bar.slots.contains_key(&(0, 7)));
}

/// The quickbars (inventory.md, 748 / 330 / 328 / 329): only a pool member has them; slot -1 takes the first free
/// slot and nothing for an ability already there, a slot above 49 is refused, ability 0 empties, the getter reads the
/// current bar, a bar of 5 is not taken, a negative lock unlocks; SetPhysicsController writes PHYSICS_DISABLED.
#[test]
fn quickbars_are_the_party_datas() {
    let mut world = World::default();
    let hero = world.hero();
    let stranger = world.add(ObjectType::Creature, "x", "x", world.module(), Vec3::ZERO);
    let o = |o: u32| Op::Const(Value::Object(o));
    let set = |c: u32, slot: i32, ability: i32| {
        vec![
            s(""),
            int(ability),
            int(slot),
            o(c),
            Op::Action {
                command: SET_QUICKSLOT,
                args: 4,
            },
        ]
    };
    let get = |c: u32, slot: i32| {
        vec![
            int(slot),
            o(c),
            Op::Action {
                command: GET_QUICKSLOT,
                args: 2,
            },
        ]
    };
    let two = |command: u16, c: u32, n: i32| vec![int(n), o(c), Op::Action { command, args: 2 }];
    let ops: Vec<Op> = [
        set(hero, -1, 200),
        set(hero, -1, 201),
        set(hero, -1, 200),
        set(hero, 50, 300),
        get(hero, 0),
        get(hero, 1),
        get(hero, 2),
        two(SET_QUICKSLOT_BAR, hero, 5),
        get(hero, 0),
        two(SET_QUICKSLOT_BAR, hero, 2),
        get(hero, 0),
        two(SET_QUICKSLOT_BAR, hero, 0),
        set(hero, 0, 0),
        get(hero, 0),
        get(hero, 1),
        set(stranger, 0, 7),
        get(stranger, 0),
        two(LOCK_QUICKSLOT_BAR, hero, 1),
        two(SET_PHYSICS_CONTROLLER, hero, 0),
        two(SET_PHYSICS_CONTROLLER, stranger, 0),
        vec![Op::Retn],
    ]
    .concat();
    // The hero has PHYSICS_DISABLED (as a template's load makes it); 839 writes it, and never makes it where there
    // is none (create 0, effect_access.md "The create flag").
    world
        .script_state_mut(hero)
        .unwrap()
        .locals
        .ints
        .insert(PHYSICS_DISABLED.to_owned(), 0);
    let (_, stack) = run(&mut world, ops);
    let ints: Vec<i32> = stack
        .iter()
        .map(|v| if let Value::Int(i) = v { *i } else { -99 })
        .collect();
    // An empty bar's first free slot is 1 (0x0062AD80), then 0 below the key 1.
    assert_eq!(ints, [201, 200, 0, 201, 0, 0, 200, 0]);
    assert!(world.interface().quickbars[&hero].locked);
    assert!(!world.interface().quickbars.contains_key(&stranger));
    assert_eq!(
        world.script_state(hero).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&1)
    );
    assert_eq!(
        world.script_state(stranger).unwrap().locals.ints.get(PHYSICS_DISABLED),
        None
    );
    let _ = run(&mut world, [two(LOCK_QUICKSLOT_BAR, hero, -1), vec![Op::Retn]].concat());
    assert!(!world.interface().quickbars[&hero].locked);
}

/// ShowPartyPickerGUI is asked whatever the mode (inventory.md "Which modes take it"): no test of the mode; the request is
/// filed on the controller's stack (0x007183B1) and taken by its update.
#[test]
fn the_party_picker_is_asked_in_any_mode() {
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
    ] {
        let mut world = World::default();
        world.enter_mode(mode);
        let _ = run(
            &mut world,
            vec![
                Op::Action {
                    command: SHOW_PARTY_PICKER_GUI,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        assert_eq!(
            world
                .game_mode_controller()
                .requests()
                .iter()
                .map(|r| r.mode)
                .collect::<Vec<_>>(),
            [GameMode::PartyPicker],
            "mode {mode:?}"
        );
    }
}

/// DoAutoSave (`ScriptCommand::AUTOSAVE` 0x00660B20) with the given cells under it: the run's stack.
fn do_auto_save(world: &mut World, under: Vec<Op>) -> Vec<Value> {
    let mut ops = under;
    ops.push(Op::Action {
        command: DO_AUTO_SAVE,
        args: 0,
    });
    ops.push(Op::Retn);
    run(world, ops).1
}

/// 0x00660B20 pops nothing and pushes nothing (it answers 0, XOR EAX,EAX at 0x00660BBC): the cells under the call stay.
#[test]
fn autosave_0x00660b20_pops_and_pushes_nothing() {
    let mut world = World::default();
    let stack = do_auto_save(&mut world, vec![int(4), s("x")]);
    assert_eq!(stack, [Value::Int(4), Value::String(Arc::from("x"))]);
}

/// Each call sends one SaveGameMessage of kind 1 (0x00660B85) through Messages::Send (0x00660BA3): the host takes one
/// autosave request per call, and none is left once taken.
#[test]
fn autosave_0x00660b20_asks_the_host_once_per_call() {
    let mut world = World::default();
    assert!(!crate::gui::interface_queues::take_autosave(&mut world));
    do_auto_save(&mut world, vec![]);
    assert!(crate::gui::interface_queues::take_autosave(&mut world));
    assert!(!crate::gui::interface_queues::take_autosave(&mut world));
    do_auto_save(&mut world, vec![]);
    assert!(crate::gui::interface_queues::take_autosave(&mut world));
}

/// The proxy asks the mode controller at once (0x006CB740), which refuses no mode but loading's states 2 and 3: combat,
/// a conversation, a cutscene, GM_DEAD and a transition's own loading (7) all let it.
#[test]
fn autosave_0x00660b20_is_taken_in_every_mode_away_from_a_load() {
    let mut world = World::default();
    for mode in [GameMode::Combat, GameMode::Dead, GameMode::Dialog, GameMode::Cutscene] {
        world.ask_and_take(mode, true);
        do_auto_save(&mut world, vec![]);
        assert!(crate::gui::interface_queues::take_autosave(&mut world), "mode {mode:?}");
    }
    let mut world = World::default();
    world.begin_loading(7);
    do_auto_save(&mut world, vec![]);
    assert!(crate::gui::interface_queues::take_autosave(&mut world));
}

/// DisplayPortraitMessage (`ScriptCommand::DISPLAYPORTRAITMESSAGE` 0x00661F40) over the given cells (pushed in order, so the
/// last is popped first): the stack left, or the run's error.
fn display_portrait_message(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: crate::scripting::commands::names::DISPLAY_PORTRAIT_MESSAGE,
        args: 3,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    machine
        .run(&script, &mut functions)
        .map(|_| machine.stack().to_vec())
        .map_err(|e| e.to_string())
}

/// The arguments as a script pushes them for `DisplayPortraitMessage(object, text, colour)`: the colour first, so the object
/// is on top.
fn portrait_args(object: u32, text: &str, colour: i32) -> Vec<Op> {
    vec![int(colour), s(text), Op::Const(Value::Object(object))]
}

/// One InvokeCallbackMessage for the movie Portraits (0xB03814) and SharedLibrary.Portrait.DisplayPortraitMessage
/// (0xB07EE8), sent at 0x006620EF.
#[test]
fn displayportraitmessage_0x00661f40_sends_one_call_to_the_portraits_movie() {
    let mut world = World::default();
    display_portrait_message(&mut world, portrait_args(7, "Hi", 3)).unwrap();
    let calls = &world.told::<crate::gui::views::Invoke>();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        (
            calls[0].movie.as_str(),
            calls[0].object.as_str(),
            calls[0].method.as_str()
        ),
        ("portraits", "SharedLibrary.Portrait", "DisplayPortraitMessage")
    );
}

/// The argument is "<id> <colour> <text>": the id in decimal (0x00662052), the colour by FromLong (0x004C3700) with its
/// sign, the text as given (0x00662099); an empty text keeps the trailing space.
#[test]
fn displayportraitmessage_0x00661f40_the_argument_is_id_colour_text() {
    let mut world = World::default();
    display_portrait_message(&mut world, portrait_args(42, "Some  text!", -5)).unwrap();
    display_portrait_message(&mut world, portrait_args(3, "", 16777215)).unwrap();
    let args: Vec<_> = world
        .told::<crate::gui::views::Invoke>()
        .iter()
        .map(|c| c.argument.clone())
        .collect();
    assert_eq!(
        args,
        [Some("42 -5 Some  text!".to_owned()), Some("3 16777215 ".to_owned())]
    );
}

/// Popped object (0x00661FAA), string (0x00661FD7), int (0x00662008): the top cell is the object, the next the text, the
/// third the colour.
#[test]
fn displayportraitmessage_0x00661f40_pops_object_then_text_then_colour() {
    let mut world = World::default();
    display_portrait_message(&mut world, vec![int(9), s("text"), Op::Const(Value::Object(5))]).unwrap();
    assert_eq!(
        world.told::<crate::gui::views::Invoke>()[0].argument,
        Some("5 9 text".to_owned())
    );
}

/// Any pop that fails answers -639 (0x00661FC6, 0x00661FF3): the script fails and no call is sent.
#[test]
fn displayportraitmessage_0x00661f40_a_failed_pop_fails_and_sends_nothing() {
    let cases = [
        vec![int(1), s("t"), int(5)],                      // no object on top
        vec![int(1), int(2), Op::Const(Value::Object(5))], // no string
        vec![s("x"), s("t"), Op::Const(Value::Object(5))], // no int
        vec![s("t"), Op::Const(Value::Object(5))],         // the colour missing
    ];
    for pushed in cases {
        let mut world = World::default();
        assert!(display_portrait_message(&mut world, pushed).is_err());
        assert!(world.told::<crate::gui::views::Invoke>().is_empty());
    }
}

/// The object is never looked up: an id naming no object, OBJECT_INVALID included, is sent as its number.
#[test]
fn displayportraitmessage_0x00661f40_sends_an_id_that_names_no_object() {
    let mut world = World::default();
    display_portrait_message(&mut world, portrait_args(OBJECT_INVALID, "x", 1)).unwrap();
    assert_eq!(
        world.told::<crate::gui::views::Invoke>()[0].argument,
        Some(format!("{OBJECT_INVALID} 1 x"))
    );
}

/// A success answers 0 (0x00662151) and pushes nothing: the cells under the arguments stay.
#[test]
fn displayportraitmessage_0x00661f40_pushes_nothing() {
    let mut world = World::default();
    let mut pushed = vec![int(8)];
    pushed.extend(portrait_args(1, "x", 2));
    assert_eq!(display_portrait_message(&mut world, pushed).unwrap(), [Value::Int(8)]);
}

/// ShowDeathScreen (`ScriptCommand::SHOWDEATHSCREEN` 0x00660D60) over the given cells: the stack left, or the run's error.
fn show_death_screen(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: SHOW_DEATH_SCREEN,
        args: 1,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    machine
        .run(&script, &mut functions)
        .map(|_| machine.stack().to_vec())
        .map_err(|e| e.to_string())
}

/// CapturedOnDeath is `bCaptured == 1` (CMP / SETZ at 0x00660D85): 1 alone sets it; 2, -1 and 0 clear it, an earlier TRUE
/// included.
#[test]
fn showdeathscreen_0x00660d60_captured_is_exactly_one() {
    let mut world = World::default();
    show_death_screen(&mut world, vec![int(1)]).unwrap();
    assert!(world.interface().captured_on_death);
    for v in [2, -1, 0] {
        world.interface_mut().captured_on_death = true;
        show_death_screen(&mut world, vec![int(v)]).unwrap();
        assert!(!world.interface().captured_on_death, "bCaptured {v}");
    }
}

/// SetGameMode(2, 0, 0) at 0x00660DB1, whatever the int: GM_DEAD, a base mode, filed in the base slot unforced
/// (0x006414A0), the mode itself not yet changed.
#[test]
fn showdeathscreen_0x00660d60_files_the_dead_mode_unforced() {
    for v in [1, 0, 5] {
        let mut world = World::default();
        show_death_screen(&mut world, vec![int(v)]).unwrap();
        let ui = world.game_mode_controller();
        assert_eq!(
            (ui.base_request_mode(), ui.base_request_force()),
            (GameMode::Dead, false),
            "bCaptured {v}"
        );
        assert_eq!(ui.mode(), GameMode::Explore);
    }
}

/// A pop that fails (StackPopInteger 0x00A2F3C0 on a cell that is no int, or none) returns -639 (0x00660D7C): the script
/// fails, CapturedOnDeath is left and no mode is filed.
#[test]
fn showdeathscreen_0x00660d60_a_failed_pop_fails_and_changes_nothing() {
    for pushed in [vec![s("x")], vec![]] {
        let mut world = World::default();
        world.interface_mut().captured_on_death = true;
        assert!(show_death_screen(&mut world, pushed).is_err());
        assert!(world.interface().captured_on_death);
        assert!(
            world.game_mode_controller().base_request_mode() == GameMode::Explore
                && world.game_mode_controller().requests().is_empty()
        );
    }
}

/// ForScript_ShowDeathScreen (0x0062EBA0) gives the party's CapturedOnDeath (party+0x1D0, its setter at slot +0x54) the
/// flag it is passed: TRUE sets it from false.
#[test]
fn forscript_showdeathscreen_0x0062eba0_sets_captured_from_false() {
    let mut world = World::default();
    world.interface_mut().captured_on_death = false;
    show_death_screen(&mut world, vec![int(1)]).unwrap();
    assert!(world.interface().captured_on_death);
}

/// The setter stores the flag, it does not OR into it: FALSE after TRUE clears it, and TRUE after FALSE sets it again.
#[test]
fn forscript_showdeathscreen_0x0062eba0_each_call_replaces_the_flag() {
    let mut world = World::default();
    show_death_screen(&mut world, vec![int(1)]).unwrap();
    show_death_screen(&mut world, vec![int(0)]).unwrap();
    assert!(!world.interface().captured_on_death);
    show_death_screen(&mut world, vec![int(1)]).unwrap();
    assert!(world.interface().captured_on_death);
}

/// The setter writes CapturedOnDeath alone: the death hint SetDeathHint left stays as it was.
#[test]
fn forscript_showdeathscreen_0x0062eba0_leaves_the_death_hint() {
    let mut world = World::default();
    world.interface_mut().death_hint = Some(7);
    show_death_screen(&mut world, vec![int(1)]).unwrap();
    assert_eq!(world.interface().death_hint, Some(7));
}

/// A success answers 0 (0x00660DB6) and pushes nothing: the cells under the argument stay.
#[test]
fn showdeathscreen_0x00660d60_pushes_nothing() {
    let mut world = World::default();
    let stack = show_death_screen(&mut world, vec![int(9), int(1)]).unwrap();
    assert_eq!(stack, [Value::Int(9)]);
}

/// 0x006CB740 refuses the save with a switch to loading queued (an area transition asked for, not begun) and in the
/// loading mode's state 2 (a saved game's load) or 3 (saving): no autosave is asked for.
#[test]
fn autosave_0x00660b20_is_refused_around_a_load() {
    let mut world = World::default();
    for kind in [2, 3] {
        world.begin_loading(kind);
        do_auto_save(&mut world, vec![]);
        assert!(
            !crate::gui::interface_queues::take_autosave(&mut world),
            "loading state {kind}"
        );
    }
    let mut world = World::default();
    world.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
    do_auto_save(&mut world, vec![]);
    assert!(!crate::gui::interface_queues::take_autosave(&mut world));
}

#[test]
fn popups_pickers_and_death_are_asked_of_the_host() {
    let mut world = World::default();
    let owner = world.add(ObjectType::Placeable, "exit", "exit", world.module(), Vec3::ZERO);
    let (log, _) = run_over(
        &mut world,
        &popup_labels(),
        vec![
            // ShowPopup(321167, 1, exit, FALSE, 0); a type 0 one shows nothing.
            int(0),
            int(0),
            Op::Const(Value::Object(owner)),
            int(1),
            int(321167),
            Op::Action {
                command: SHOW_POPUP,
                args: 5,
            },
            int(0),
            int(0),
            Op::Const(Value::Object(owner)),
            int(0),
            int(5),
            Op::Action {
                command: SHOW_POPUP,
                args: 5,
            },
            // ShowPartyPickerGUI(); SetDeathHint(3, 272); ShowDeathScreen(TRUE).
            Op::Action {
                command: SHOW_PARTY_PICKER_GUI,
                args: 0,
            },
            int(272),
            int(3),
            Op::Action {
                command: SET_DEATH_HINT,
                args: 2,
            },
            int(1),
            Op::Action {
                command: SHOW_DEATH_SCREEN,
                args: 1,
            },
            Op::Retn,
        ],
    );
    let ui = world.interface();
    assert_eq!(
        ui.popup_pending,
        Some(Popup {
            message: 321167,
            kind: 1,
            owner,
            input: false,
            default_input: 0,
            notice: None,
            argument: None,
        })
    );
    assert_eq!(
        world
            .game_mode_controller()
            .requests()
            .iter()
            .map(|r| r.mode)
            .collect::<Vec<_>>(),
        [GameMode::PartyPicker],
        "ShowPartyPickerMessage's handler files SetGameMode(12) (0x007183B1)"
    );
    assert!(!ui.autosave_asked);
    assert_eq!(ui.death_hint, None); // no host: the row is not found (0x00660E6A), no hint set
    assert!(ui.captured_on_death);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "filed, not switched (0x00660DB1)"
    );
    world.tick(world.clock().now); // the controller's update takes the stack first (0x00640AB0, 0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    assert_eq!(
        world.game_mode_controller().base_request_mode(),
        GameMode::Dead,
        "the death screen's base request stands"
    );
    assert!(log.contains(&"gui: party picker".to_owned()));
}

/// SETCAMERAZOOM (849, 0x00666790) run with `pushed` under the call: the stack after, or the command's error, and the
/// pending zoom it left.
fn set_camera_zoom(pushed: Vec<Op>) -> (Result<Vec<Value>, String>, Option<f32>) {
    let mut world = World::default();
    let mut ops = pushed;
    ops.push(Op::Action {
        command: SET_ZOOM_LEVEL,
        args: 1,
    });
    ops.push(Op::Retn);
    let outcome = run_status(&mut world, ops);
    (outcome, world.interface().camera_zoom)
}

/// The pending zoom SETCAMERAZOOM stores for the float `z`.
fn camera_zoom_of(z: f32) -> Option<f32> {
    set_camera_zoom(vec![Op::Const(Value::Float(z))]).1
}

/// A float strictly between 0 and 1 is stored as z + z - 1.0 (0x006667E1..0x006667EC) in the controller's +0x50.
#[test]
fn setcamerazoom_0x00666790_maps_the_open_interval_to_2z_minus_1() {
    assert_eq!(camera_zoom_of(0.75), Some(0.5));
    assert_eq!(camera_zoom_of(0.5), Some(0.0));
    assert_eq!(camera_zoom_of(0.25), Some(-0.5));
}

/// A float at or below 0 takes the `TEST AH,0x41` jump at 0x006667CC and stores 0 + 0 - 1; the test is also true for an
/// unordered compare, so a NaN stores -1 too.
#[test]
fn setcamerazoom_0x00666790_stores_minus_1_at_or_below_0_and_for_nan() {
    assert_eq!(camera_zoom_of(0.0), Some(-1.0));
    assert_eq!(camera_zoom_of(-0.0), Some(-1.0));
    assert_eq!(camera_zoom_of(-3.0), Some(-1.0));
    assert_eq!(camera_zoom_of(f32::NEG_INFINITY), Some(-1.0));
    assert_eq!(camera_zoom_of(f32::NAN), Some(-1.0));
}

/// A float at or above 1 takes the jump at 0x006667DB and stores 1 + 1 - 1 = 1, exactly 1 included.
#[test]
fn setcamerazoom_0x00666790_stores_1_at_or_above_1() {
    assert_eq!(camera_zoom_of(1.0), Some(1.0));
    assert_eq!(camera_zoom_of(3.0), Some(1.0));
    assert_eq!(camera_zoom_of(f32::INFINITY), Some(1.0));
}

/// A top cell that is no float, or an empty stack, fails StackPopFloat (0x00A2F410): -639 (0x006667A4), the script fails
/// and no zoom is stored.
#[test]
fn setcamerazoom_0x00666790_a_failed_pop_fails_and_stores_nothing() {
    for pushed in [vec![int(1)], vec![Op::Const(Value::String(Arc::from("0.5")))], vec![]] {
        let (outcome, zoom) = set_camera_zoom(pushed);
        assert!(outcome.is_err());
        assert_eq!(zoom, None);
    }
}

/// After its pop the command pushes nothing and answers 0 (0x00666806): the cell under the float stays alone and the
/// script goes on.
#[test]
fn setcamerazoom_0x00666790_pushes_nothing() {
    let (outcome, zoom) = set_camera_zoom(vec![int(9), Op::Const(Value::Float(0.75))]);
    assert_eq!(outcome.unwrap(), [Value::Int(9)]);
    assert_eq!(zoom, Some(0.5));
}

#[test]
fn setters_and_their_getters_agree() {
    let mut world = World::default();
    let hero = world.hero();
    let pin = world.add(ObjectType::Waypoint, "mp_pin", "mp_pin", world.module(), Vec3::ZERO);
    world.interface_mut().quickbars.insert(hero, Default::default()); // the party data SetAutoLevelUp needs (0x00719B17)
    // SetCanLevelUp works the flag out from the points (UpdateCanLevelUp 0x006ACA10), its argument unused: one attribute point.
    world
        .properties_mut(hero)
        .unwrap()
        .store(34, crate::world::properties::BASE, 1.0);
    // Achievement 7, named ACH_X: the record UnlockAchievementByID and UnlockAchievement both reach.
    let rows = crate::test_support::TableRows::default()
        .text(crate::tables::achievements::ID, "AchievementID", 7, "ACH_X")
        .ids(crate::tables::achievements::ID, &[7]);
    let (_, stack) = run_over(
        &mut world,
        &rows,
        vec![
            // SetGameMode(GM_COMBAT); GetGameMode().
            int(1),
            Op::Action {
                command: SET_GAME_MODE,
                args: 1,
            },
            Op::Action {
                command: GET_GAME_MODE,
                args: 0,
            },
            // SetCanLevelUp(hero, TRUE); GetCanLevelUp(hero).
            int(1),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_CAN_LEVEL_UP,
                args: 2,
            },
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: GET_CAN_LEVEL_UP,
                args: 1,
            },
            // SetAutoLevelUp(hero, 2); GetAutoLevelUp(hero).
            int(2),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_AUTO_LEVEL_UP,
                args: 2,
            },
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: GET_AUTO_LEVEL_UP,
                args: 1,
            },
            // GetMapPinState(pin) before and after SetMapPinState(pin, TRUE).
            Op::Const(Value::Object(pin)),
            Op::Action {
                command: GET_MAP_PIN_STATE,
                args: 1,
            },
            int(1),
            Op::Const(Value::Object(pin)),
            Op::Action {
                command: SET_MAP_PIN_STATE,
                args: 2,
            },
            Op::Const(Value::Object(pin)),
            Op::Action {
                command: GET_MAP_PIN_STATE,
                args: 1,
            },
            // SetPartyPickerGUIStatus(2); GetPartyPickerGUIStatus().
            int(2),
            Op::Action {
                command: SET_PARTY_PICKER_GUI_STATUS,
                args: 1,
            },
            Op::Action {
                command: GET_PARTY_PICKER_GUI_STATUS,
                args: 0,
            },
            // UnlockAchievementByID(7); GetHasAchievementByID(7), (8).
            int(7),
            Op::Action {
                command: UNLOCK_ACHIEVEMENT_BY_ID,
                args: 1,
            },
            int(7),
            Op::Action {
                command: GET_HAS_ACHIEVEMENT_BY_ID,
                args: 1,
            },
            int(8),
            Op::Action {
                command: GET_HAS_ACHIEVEMENT_BY_ID,
                args: 1,
            },
            // UnlockAchievement("ACH_X"); GetHasAchievement("ACH_X").
            s("ACH_X"),
            Op::Action {
                command: UNLOCK_ACHIEVEMENT,
                args: 1,
            },
            s("ACH_X"),
            Op::Action {
                command: GET_HAS_ACHIEVEMENT,
                args: 1,
            },
            Op::Retn,
        ],
    );
    let ints: Vec<i32> = stack.iter().map(|v| v.int().unwrap()).collect();
    // GetGameMode in the same run answers the old mode (0): SetGameMode only files the request (0x006414A0).
    assert_eq!(ints, [0, 1, 2, 0, 1, 2, 1, 0, 1]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    world.tick(1.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
}

#[test]
fn a_game_mode_change_is_told_to_the_module() {
    let mut world = World::default();
    let module = world.module();
    // SetGameMode(GM_COMBAT) twice, then SetGameMode(GM_EXPLORE) in one run: the base slot holds the last, the mode it
    // is already in, so the update's take switches nothing and tells no one (0x006414A0, 0x00640D45).
    let set = |world: &mut World, modes: &[i32]| {
        let mut ops = Vec::new();
        for m in modes {
            ops.push(int(*m));
            ops.push(Op::Action {
                command: SET_GAME_MODE,
                args: 1,
            });
        }
        ops.push(Op::Retn);
        run(world, ops);
    };
    set(&mut world, &[1, 1, 0]);
    world.tick(1.0);
    assert!(world.next_given_to().is_none());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    // Combat asked in one run is told at the next update: the new mode and the old.
    set(&mut world, &[1]);
    assert!(world.next_given_to().is_none());
    world.tick(2.0);
    let (to, q) = world.next_given_to().expect("event 60");
    assert_eq!(
        (to, q.event.kind, q.event.data.ints().to_vec()),
        (
            module,
            crate::game_modes::game_mode_controller::GAMEMODE_CHANGE,
            vec![1, 0]
        )
    );
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
}

/// SetGameMode with a number script.ldf does not name is dropped: the exe's controller would index its mode table past
/// its end (0x006414D8); GM_INVALID (-1) is a mode like the others here.
#[test]
fn set_game_mode_drops_a_number_with_no_mode() {
    let mut world = World::default();
    let (log, _) = run(
        &mut world,
        vec![
            int(13),
            Op::Action {
                command: SET_GAME_MODE,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(log, ["SetGameMode: no game mode 13, dropped"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(world.next_given_to().is_none());
}

/// SetGameMode(-1) switches nothing and files -1 in the base slot over a waiting base request (0x0064165A).
#[test]
fn set_game_mode_invalid_only_fills_the_base_slot() {
    let mut world = World::default();
    world.set_game_mode(GameMode::Invalid, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(world.game_mode_controller().base_request_mode(), GameMode::Invalid);
    assert!(world.next_given_to().is_none());
}

fn told(world: &mut World) -> Vec<(i32, GameMode, Vec<GameMode>)> {
    let module = world.module();
    let mut told = Vec::new();
    while let Some((to, q)) = world.next_given_to() {
        assert_eq!(to, module);
        told.push((q.event.kind, q.event.data.ints()[0], q.event.data.ints()[1]));
    }
    let mode = |n: i32| GameMode::try_from(n).unwrap();
    told.into_iter().map(|(k, a, b)| (k, mode(a), vec![mode(b)])).collect()
}

/// A full-screen screen is GameModeGUI (#202): GetGameMode answers 3, the event goes to the module on enter and on leave
/// (new, old), the standing base mode comes back, a second screen is no switch and the pause is given back only if the
/// mode took it (0x007189A4).
#[test]
fn a_full_screen_screen_is_the_gui_mode() {
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Combat, false);
    told(&mut world);
    world.enter_gui_mode(false);
    let ask = vec![
        Op::Action {
            command: GET_GAME_MODE,
            args: 0,
        },
        Op::Retn,
    ];
    assert_eq!(run(&mut world, ask.clone()).1, [Value::Int(3)]);
    world.enter_gui_mode(false);
    assert_eq!(told(&mut world), [(change, GameMode::Gui, vec![GameMode::Combat])]);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Combat);
    // A script's request for explore waits under the screen: it is the standing base the leave goes to.
    world.ask_and_take(GameMode::Explore, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    assert!(told(&mut world).is_empty());
    assert!(world.leave_gui_mode());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);
    assert_eq!(told(&mut world), [(change, GameMode::Explore, vec![GameMode::Gui])]);
    // Leaving again is nothing; a game paused before the screen stays paused.
    assert!(!world.leave_gui_mode());
    world.enter_gui_mode(true);
    assert!(!world.leave_gui_mode());
}

/// A conversation (a stacked mode) takes the mode from the screen at once; the host's later close is nothing.
#[test]
fn a_conversation_interrupts_the_gui_mode() {
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    world.enter_gui_mode(false);
    told(&mut world);
    world.ask_and_take(GameMode::Dialog, true);
    assert_eq!(told(&mut world), [(change, GameMode::Dialog, vec![GameMode::Gui])]);
    assert!(!world.leave_gui_mode());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    // The conversation ends (`MarkFinished` 0x0068D810): the take goes to the standing base.
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Explore, vec![GameMode::Dialog])]);
}

/// `GameModeGUI::SetFinished` (0x00717BA0) only marks the mode finished: the controller's take goes to the standing base
/// slot (+0x8C), so the screen entered from combat goes back to combat and one entered from explore to explore.
#[test]
fn set_finished_0x00717ba0_leaves_for_the_standing_base_mode() {
    for base in [GameMode::Explore, GameMode::Combat] {
        let mut world = World::default();
        world.ask_and_take(base, true);
        world.enter_gui_mode(false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        world.leave_gui_mode();
        assert_eq!(world.game_mode_controller().mode(), base);
    }
}

/// A base request filed under the screen (`SetGameMode` of combat into the base slot while GameModeGUI, not finished,
/// holds it) is what the finish leaves for: SetFinished chooses no mode of its own.
#[test]
fn set_finished_0x00717ba0_takes_a_base_filed_under_the_screen() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.enter_gui_mode(false);
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "the base waits under the screen"
    );
    world.leave_gui_mode();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
}

/// The finish is the GUI mode's: once a cutscene took mode 3 away there is no GUI mode to finish, and the cutscene stays.
#[test]
fn set_finished_0x00717ba0_finishes_nothing_once_the_gui_mode_is_gone() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    world.ask_and_take(GameMode::Cutscene, true);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(!world.leave_gui_mode());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
}

/// A script's cutscene takes no request while it plays (GameModeCutscene's slots 10 and 12 false, 11 only once ended:
/// DAOLib dev/CUTSCENES.md "Who takes it"): a conversation asked during it waits on the stack, the world stays held, and
/// the cut's end takes it before the base slot, cutscene to dialogue with no explore between (event 60: 4, 5). A base
/// request is filed and waits; with nothing on the stack the end takes the standing base.
#[test]
fn a_request_made_in_a_cutscene_waits_for_its_end() {
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    crate::world::state::tests_support::ask_conversation(&mut world);
    // Any request waits, a second cut's too (C5: `IsFinished` 0x006922D0 holds the take until the first has ended).
    assert!(!world.takes_request_now());
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(world.world_held(), "the hold stands");
    assert!(told(&mut world).is_empty());
    // The cut's end: the next update offers the conversation to the dialogue mode, which accepts it.
    assert!(world.mark_cutscene_finished());
    world.update_game_mode(&mut Conversations::default());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert!(!world.world_held());
    assert_eq!(told(&mut world), [(change, GameMode::Dialog, vec![GameMode::Cutscene])]);
    // The conversation's end (a cut asked in it would wait for it), to the base asked meanwhile (combat).
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Dialog])]);
    // A cut with only a base request filed: its end goes to the base asked meanwhile (combat).
    world.ask_and_take(GameMode::Cutscene, true);
    world.ask_and_take(GameMode::Combat, false);
    told(&mut world);
    world.leave_cutscene();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Cutscene])]);
    // A load asked during a cut waits for its end like any request, and what waited with it goes once it is entered.
    world.ask_and_take(GameMode::Cutscene, true);
    world.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
    world.set_game_mode(GameMode::Movie, false);
    world.update_game_mode(&mut Conversations::default());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(world.mark_cutscene_finished());
    world.update_game_mode(&mut Conversations::default());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(world.game_mode_controller().requests().is_empty() && !world.world_held());
}

/// `GameModeLoadingState::Begin` (0x006C50B0) returns at once where the active byte is set (0x006C50B9): a begin during a load
/// keeps the flags the load has set. The interruptible byte is the mode's, not Begin's: the forced request the begin files takes
/// the mode through `SwitchMode` (0x00641D30) again, and the loading mode's enter clears it (0x006C5966).
#[test]
fn game_mode_loading_state_begin_keeps_the_fields_of_a_load_under_way() {
    /// Fixture: a load's request kind.
    const FIXTURE_KIND: i32 = 7;
    let mut world = World::default();
    world.begin_loading(FIXTURE_KIND);
    world.interface_mut().loading.interruptible = true;
    world.begin_loading(FIXTURE_KIND);
    assert!(world.interface().loading.active);
    assert!(!world.interface().loading.interruptible);
}

/// A load's routine ends by setting the kind 6 (`SetLoadKind` 0x006C63F0 through the mode's slot +0x38: a game load's last phase
/// 0x006C8328, the light loading's end 0x006C868D, the area list swap's 0x006C8E57), whose case runs `BeginFade` (0x006C64C4):
/// the camera's re-target at the controlled creature is due, for a saved game's load and an area transition alike.
#[test]
fn the_area_load_steps_kind_runs_the_fade_after_every_load() {
    let area_load_steps = crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32;
    for begun in [
        crate::gui::mode_effects::LoadKind::GameLoad,
        crate::gui::mode_effects::LoadKind::AreaTransition,
    ] {
        let mut world = World::default();
        world.begin_loading(begun as i32);
        assert!(world.begin_area_load_steps(), "{begun:?}");
        assert_eq!(world.interface().loading_kind, area_load_steps);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Loading,
            "the steps run in the mode"
        );
    }
    // The kinds a load begins with run no fade.
    let mut world = World::default();
    for kind in 2..=8 {
        assert_eq!(world.set_load_kind(kind), kind == area_load_steps, "kind {kind}");
    }
}

/// Only the loading mode sets a kind: an area shown with no load under way runs no fade and keeps its kind.
#[test]
fn no_fade_without_a_load() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    assert!(!world.begin_area_load_steps());
    assert_eq!(world.interface().loading_kind, 0);
}

/// `SetLoadKind`'s case 6 calls neither `UseWorldMapAsScreen` (0x006C6060) nor `SetScreen`: a transition's world map stays the
/// load's screen through its load steps, and a saved game's load (its case sets screen 0x0E) never asks for it.
#[test]
fn the_area_load_steps_keep_the_screen_the_load_chose() {
    let mut world = World::default();
    world.begin_loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
    assert!(world.interface().loading_world_map_asked);
    world.begin_area_load_steps();
    assert!(world.interface().loading_world_map_asked, "kind 6 leaves the screen");
    world.mark_loading_finished();
    world.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32);
    assert!(!world.interface().loading_world_map_asked);
    world.begin_area_load_steps();
    assert!(!world.interface().loading_world_map_asked);
}

/// The game mode controller's save gate (0x006CB740) refuses the loading states 2 and 3 alone: once a saved game's load has
/// reached its area's load steps (kind 6), a script's DoAutoSave in the area's load events is taken, as in the game.
#[test]
fn an_autosave_is_taken_in_a_saved_games_load_steps() {
    let mut world = World::default();
    world.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32);
    assert!(!crate::gui::may_autosave(&world));
    world.begin_area_load_steps();
    assert!(crate::gui::may_autosave(&world));
}

/// `CanSaveOrLoad` (0x006CB740): a request for 9 on the controller's stack (`HasLoadingRequest` 0x00640360, the JNZ at
/// 0x006CB75C) shuts the gate, from explore as from any mode.
#[test]
fn can_save_or_load_0x006cb740_is_shut_by_a_loading_request_on_the_stack() {
    let mut world = World::default();
    assert!(crate::gui::may_autosave(&world));
    world.set_game_mode(GameMode::Loading, false);
    assert!(!crate::gui::may_autosave(&world));
}

/// `HasLoadingRequest` (0x00640360) walks the whole stack (the loop at 0x00640370 sets BL at 0x006403AC and goes on): a
/// request for 9 behind another mode's still shuts the gate.
#[test]
fn can_save_or_load_0x006cb740_finds_a_loading_request_behind_others() {
    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    world.set_game_mode(GameMode::Movie, false);
    world.set_game_mode(GameMode::Loading, false);
    assert_eq!(
        world.game_mode_controller().requests().front().map(|r| r.mode),
        Some(GameMode::PartyPicker)
    );
    assert!(!crate::gui::may_autosave(&world));
}

/// An area transition asked for and not yet begun is the engine's queued request for 9: the gate is shut.
#[test]
fn can_save_or_load_0x006cb740_is_shut_by_an_area_transition_asked_for() {
    let mut world = World::default();
    world.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
    assert!(!crate::gui::may_autosave(&world));
    world.game_mode_controller_mut().clear_requests();
    assert!(crate::gui::may_autosave(&world));
}

/// With no request for 9 and the current mode not loading (`IsLoading` 0x00640070 false), the gate is open (MOV AL,1 at
/// 0x006CB76A), whatever the mode.
#[test]
fn can_save_or_load_0x006cb740_is_open_in_every_mode_away_from_loading() {
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Gui,
        GameMode::PartyPicker,
    ] {
        let mut world = World::default();
        world.game_mode_controller_mut().set_mode_for_test(mode);
        assert!(crate::gui::may_autosave(&world), "mode {mode:?}");
    }
}

/// In loading, the kind 2, a saved game's load, shuts the gate (`CMP AX,0x2` / JZ at 0x006CB782).
#[test]
fn can_save_or_load_0x006cb740_is_shut_in_a_saved_games_load() {
    let mut world = World::default();
    world.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32);
    assert!(!crate::gui::may_autosave(&world));
}

/// In loading, the kind 3, saving, shuts the gate (`CMP AX,0x3` / JNZ at 0x006CB788).
#[test]
fn can_save_or_load_0x006cb740_is_shut_while_saving() {
    let mut world = World::default();
    world.begin_loading(crate::gui::mode_effects::LoadKind::Save as i32);
    assert!(!crate::gui::may_autosave(&world));
}

/// In loading, every other kind leaves the gate open (MOV AL,1 at 0x006CB78C): the area list swap, the light loading, the
/// area load steps, an area transition and a new game.
#[test]
fn can_save_or_load_0x006cb740_is_open_in_loading_of_any_other_kind() {
    use crate::gui::mode_effects::LoadKind;
    for kind in [
        LoadKind::AreaListSwap,
        LoadKind::LightLoading,
        LoadKind::AreaLoadSteps,
        LoadKind::AreaTransition,
        LoadKind::NewGame,
    ] {
        let mut world = World::default();
        world.begin_loading(kind as i32);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
        assert!(crate::gui::may_autosave(&world), "kind {kind:?}");
    }
}

/// `HasLoadingRequest` is asked before `IsLoading` (0x006CB755, then 0x006CB760): in a loading kind that lets a save, a second
/// request for 9 waiting on the stack still shuts the gate.
#[test]
fn can_save_or_load_0x006cb740_a_loading_request_shuts_it_in_an_open_loading_kind() {
    let mut world = World::default();
    world.begin_loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
    assert!(crate::gui::may_autosave(&world));
    world.set_game_mode(GameMode::Loading, false);
    assert!(!crate::gui::may_autosave(&world));
}

/// `GameModeLoading::GetLoadKind` (0x006C58D0, `MOV AX,[ECX+0x84]; RET`) answers the kind last set, as stored, and changes
/// nothing: the gate that reads it (0x006CB740) leaves it as it was, and asking twice answers the same.
#[test]
fn get_load_kind_0x006c58d0_answers_the_kind_last_set_and_changes_nothing() {
    use crate::gui::mode_effects::LoadKind;
    for kind in [
        LoadKind::GameLoad,
        LoadKind::Save,
        LoadKind::AreaTransition,
        LoadKind::NewGame,
    ] {
        let mut world = World::default();
        world.begin_loading(kind as i32);
        assert_eq!(world.interface().loading_kind, kind as i32);
        let first = crate::gui::may_autosave(&world);
        assert_eq!(crate::gui::may_autosave(&world), first, "kind {kind:?}");
        assert_eq!(world.interface().loading_kind, kind as i32);
        assert_eq!(LoadKind::from_i32(world.interface().loading_kind), Some(kind));
    }
    let mut world = World::default();
    world.begin_loading(LoadKind::Save as i32);
    world.set_load_kind(LoadKind::AreaTransition as i32);
    assert_eq!(world.interface().loading_kind, LoadKind::AreaTransition as i32);
    assert!(crate::gui::may_autosave(&world));
}

/// Only a request for 9 counts (`CMP dword ptr [EAX], 0x9` at 0x006403A7): a cutscene's, a movie's or the party picker's
/// waiting on the stack leaves the gate open.
#[test]
fn can_save_or_load_0x006cb740_ignores_requests_for_other_modes() {
    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    world.set_game_mode(GameMode::Movie, false);
    world.load_cutscene("c".into(), vec![]);
    assert_eq!(world.game_mode_controller().requests().len(), 3);
    assert!(crate::gui::may_autosave(&world));
}

/// `GameModeController::TakeRequest` (0x00640C60) with the loading mode current: it takes a request only when slot 11 (`IsFinished`
/// 0x006C51E0) or slot 12 (`IsInterruptible` 0x006C58C0, with the stack not empty) answers true; a load under way answers false to
/// both, so a stack mode's request waits on the stack and a base mode's in the base slot until the load ends, and the stack is
/// taken first.
#[test]
fn a_request_made_in_a_load_waits_for_the_loads_end() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    assert!(world.takes_base_request_now(), "a base mode gives way to any request");
    world.begin_loading(7);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(!world.takes_request_now(), "the load takes none");
    world.ask_and_take(GameMode::Movie, false);
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Loading,
        "neither is taken during the load"
    );
    // The load's end: the stack first (the movie), the base slot after.
    world.leave_loading();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    assert!(!world.interface().loading.active);
}

/// `GameModeDialog::AcceptData` (0x0068FDA0) answering false (no conversation in the data, 0x0068FDBE): the controller does not
/// switch, and a conversation asked in explore leaves the mode as it was, with no event 60.
#[test]
fn accept_data_0x0068fda0_refused_switches_no_mode() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    told(&mut world);
    world.ask_conversation(crate::gui::ConversationRequest {
        file: "gone".into(),
        ..Default::default()
    });
    let mut host = Conversations {
        refuse: vec!["gone"],
        ..Default::default()
    };
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["gone"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(told(&mut world).is_empty());
    assert!(world.game_mode_controller().requests().is_empty());
}

/// `AcceptData` (0x0068FDA0) answering true (`Conversation::Start` accepted it, 0x0068FE3A): the take's switch to dialogue
/// mode (4), forced, its event 60 telling the mode left.
#[test]
fn accept_data_0x0068fda0_accepted_enters_dialogue_mode() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    told(&mut world);
    world.ask_conversation(crate::gui::ConversationRequest {
        file: "talk".into(),
        ..Default::default()
    });
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "asked, not yet taken"
    );
    let mut host = Conversations::default();
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["talk"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert_eq!(
        told(&mut world),
        [(
            crate::game_modes::game_mode_controller::GAMEMODE_CHANGE,
            GameMode::Dialog,
            vec![GameMode::Explore]
        )]
    );
}

/// A conversation asked during a cut waits on the queue (the cut takes no request until it is finished, `IsFinished`
/// 0x006922D0) and is offered to the dialogue mode's acceptance at the cut's end, before the base request: accepted, it
/// follows the cut directly.
#[test]
fn accept_data_0x0068fda0_takes_a_request_off_the_queue_at_a_cuts_end() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    world.ask_conversation(crate::gui::ConversationRequest {
        file: "slides".into(),
        forced: true,
        ..Default::default()
    });
    let mut host = Conversations::default();
    world.update_game_mode(&mut host);
    assert!(host.offered.is_empty(), "it waits for the cut");
    assert!(world.mark_cutscene_finished());
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["slides"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert_eq!(
        told(&mut world),
        [(
            crate::game_modes::game_mode_controller::GAMEMODE_CHANGE,
            GameMode::Dialog,
            vec![GameMode::Cutscene]
        )]
    );
}

/// A refusal of a conversation taken off the queue (an ambient opening, or none, 0x0068FE33 false): the take drops it and
/// goes on to the next request on the queue, here a second conversation, accepted in the same take.
#[test]
fn accept_data_0x0068fda0_refused_off_the_queue_takes_the_next() {
    let mut world = World::default();
    let ask = |file: &str| crate::gui::ConversationRequest {
        file: file.into(),
        ..Default::default()
    };
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    world.ask_conversation(ask("bark"));
    world.ask_conversation(ask("talk"));
    assert!(world.mark_cutscene_finished());
    let mut host = Conversations {
        refuse: vec!["bark"],
        ..Default::default()
    };
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["bark", "talk"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert_eq!(
        told(&mut world),
        [(
            crate::game_modes::game_mode_controller::GAMEMODE_CHANGE,
            GameMode::Dialog,
            vec![GameMode::Cutscene]
        )]
    );
}

/// `GameModeDialog::EndConversation` (0x0068F640): the mode's own conversation gone ambient marks the mode finished
/// (`MarkFinished` 0x0068D810 at 0x0068F6A2), so the controller's take leaves dialogue mode for the mode asked during it,
/// and with nothing asked for the standing base slot.
#[test]
fn end_conversation_0x0068f640_finished_mode_is_left_for_the_next_request() {
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Dialog, true);
    world.ask_and_take(GameMode::Pregame, false);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![GameMode::Dialog])]);
    // The start menu is interruptible: a conversation asked there is taken, and its end goes to the standing base.
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(told(&mut world), [(change, GameMode::Explore, vec![GameMode::Dialog])]);
}

/// Conversations and cuts share the controller's one queue (#367 review 1.5): first in, first out across them, a
/// conversation asked during a cut taken at the cut's end with no explore between, one that `Conversation::Start`
/// refuses (0x0068FDA0) dropped with no switch and the take going on to the next.
#[test]
fn conversations_and_modes_share_one_queue() {
    use crate::gui::ConversationRequest;
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    let ask = |file: &str| ConversationRequest {
        file: file.into(),
        ..Default::default()
    };
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    world.ask_conversation(ask("first"));
    world.ask_and_take(GameMode::Pregame, false);
    world.ask_conversation(ask("second"));
    assert!(world.mark_cutscene_finished());
    let mut host = Conversations {
        refuse: vec!["first"],
        ..Default::default()
    };
    world.update_game_mode(&mut host);
    // The oldest request first: a conversation, refused, so the take goes on to the mode asked next.
    assert_eq!(host.offered, ["first"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(
        told(&mut world),
        [(change, GameMode::Pregame, vec![GameMode::Cutscene])]
    );
    // The second waited behind, and the pregame mode's enter dropped it (`ClearRequests`, 0x00641EA7).
    assert!(world.game_mode_controller().requests().is_empty());
    // One conversation waits for the one playing, and accepted enters mode 4 again once that one is finished (the first
    // asked at the start menu, which is interruptible).
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    world.ask_conversation(ask("third"));
    let mut host = Conversations::default();
    world.update_game_mode(&mut host);
    assert!(host.offered.is_empty(), "a conversation waits for the one playing");
    assert!(world.mark_dialogue_finished());
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["third"]);
    assert_eq!(told(&mut world), [(change, GameMode::Dialog, vec![GameMode::Dialog])]);
    // Asked in explore, the next update takes it.
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    world.ask_conversation(ask("fourth"));
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["third", "fourth"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
}

// LoadCutscene (0x0066D230) pops its cut's name as a resource (StackPopResource at 0x0066D2A3), as shipped scripts push
/// it: bhm000ar_generic_area's `bhmcs_intro.cut`, the Harrowing's intro, which stalled every new mage game when the name
/// was popped as a string.
#[test]
fn load_cutscene_0x0066d230_takes_the_cut_as_a_resource() {
    use crate::game::combat::tests::call;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    // The fourth and fifth arguments are arrays (StackPopArray at 0x0066D336 and 0x0066D34A), here empty.
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("bhmcs_intro.cut", c, 1, &[], &[], 0),
    );
    assert_eq!(w.cutscenes_asked().len(), 1, "the cut is asked for");
    assert_eq!(w.cutscenes_asked()[0].0, "bhmcs_intro.cut");
    assert!(w.cutscenes_asked()[0].1.is_empty(), "no tag, no binding (0x0066D491)");
}

/// LoadCutscene's arguments in the exe's pop order: a resource (0x0066D2A3), an object (0x0066D2E3), an int
/// (0x0066D322), the tags array (0x0066D336), the objects array (0x0066D34A) and an int (0x0066D35E).
fn load_cutscene_args(
    cut: &str,
    player: u32,
    immediately: i32,
    tags: &[&str],
    objects: &[u32],
    weapons: i32,
) -> Vec<Value> {
    vec![
        Value::Resource(Arc::from(cut)),
        Value::Object(player),
        Value::Int(immediately),
        Value::array(
            crate::scripting::strings::STRINGS,
            tags.iter().map(|t| Value::String(Arc::from(*t))).collect(),
        ),
        Value::array(
            crate::game::combat::OBJECTS,
            objects.iter().map(|&o| Value::Object(o)).collect(),
        ),
        Value::Int(weapons),
    ]
}

/// LoadCutscene (0x0066D230) pops its six arguments and no more: a value the script pushed below them stays on the stack,
/// and the script goes on to its end.
#[test]
fn load_cutscene_0x0066d230_pops_its_six_arguments_only() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let args = load_cutscene_args("cut", c, 1, &["a"], &[c], 0);
    let mut ops = vec![Op::Const(Value::Int(99))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command: LOAD_CUTSCENE,
        args: 6,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine
        .run(&script, &mut crate::scripting::delivery::functions(&mut w))
        .unwrap();
    assert_eq!(machine.stack(), [Value::Int(99)], "only the six arguments are popped");
    assert_eq!(w.cutscenes_asked(), [("cut".to_owned(), vec![("a".to_owned(), c)])]);
}

/// LoadCutscene binds each tag of the fourth argument to the object at the same index of the fifth (the loop at
/// 0x0066D493-0x0066D4EA, BindObjectIdToActorByTag 0x007E3390), in the tags' order.
#[test]
fn load_cutscene_0x0066d230_binds_each_tag_to_the_object_at_its_index() {
    use crate::game::combat::tests::call;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", c, 1, &["first", "second", "third"], &[b, a, c], 0),
    );
    assert_eq!(
        w.cutscenes_asked(),
        [(
            "cut".to_owned(),
            vec![
                ("first".to_owned(), b),
                ("second".to_owned(), a),
                ("third".to_owned(), c)
            ]
        )]
    );
}

/// LoadCutscene reads none of oPlayer, bPlayImmediately and bActorsHaveWeapons after popping them: the cut asked for and
/// its bindings are the same whatever they hold.
#[test]
fn load_cutscene_0x0066d230_ignores_its_player_and_flags() {
    use crate::game::combat::tests::call;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", c, 1, &["t"], &[c], 0),
    );
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", other, 0, &["t"], &[c], 1),
    );
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", OBJECT_INVALID, 7, &["t"], &[c], -3),
    );
    assert_eq!(w.cutscenes_asked().len(), 3);
    assert!(w.cutscenes_asked().iter().all(|r| *r == w.cutscenes_asked()[0]));
    assert_eq!(
        w.game_mode_controller().mode(),
        World::default().game_mode_controller().mode(),
        "asking switches no mode"
    );
}

/// LoadCutscene only asks: the mode is requested once the host has the cut loaded (#367 review 3.4), so a cut that
/// fails to read switches nothing and fires no event 60.
#[test]
fn a_cutscene_asked_switches_no_mode_until_loaded() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    told(&mut world);
    world.ask_cutscene("broken".into(), Vec::new());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(told(&mut world).is_empty());
    assert_eq!(world.cutscenes_asked().len(), 1);
    let (name, replacements) = world.cutscenes_asked_mut().remove(0);
    world.load_cutscene(name, replacements);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "filed, not switched (0x0066D467)"
    );
    world.tick(world.clock().now); // the controller's update takes it (0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("broken")
    );
}

/// A conversation takes no request until it is over (GameModeDialog's slots 10 and 12 false, 11 its +0x2BC; the
/// controller's take 0x00640C60): ShowStartMenu's unforced GM_PREGAME asked from the epilogue's last reply waits on the
/// stack, and the conversation's end takes it before the base slot (event 60: 8, 4), so the host sees mode 8 and goes
/// to the credits (#251). A base request made meanwhile is filed and waits; with nothing on the stack the end takes it.
#[test]
fn a_request_made_in_a_conversation_waits_for_its_end() {
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    assert!(
        !world.takes_request_now(),
        "the conversation takes no request until it ends"
    );
    let (log, _) = run(
        &mut world,
        vec![
            int(1),
            Op::Action {
                command: SHOW_START_MENU,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(log, ["gui: start menu, credits first"]);
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Dialog,
        "the conversation holds the mode"
    );
    assert!(told(&mut world).is_empty());
    // The conversation's end (the host's: dialogue.rs).
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Dialog);
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![GameMode::Dialog])]);
    assert!(world.game_mode_controller().requests().is_empty());
    assert_eq!(
        world.game_mode_controller().base_request_mode(),
        GameMode::Combat,
        "the base slot is kept"
    );
    // A conversation with only a base request filed: its end goes to the base asked meanwhile (combat). The start menu
    // is interruptible, so the conversation asked there is taken.
    world.ask_and_take(GameMode::Dialog, true);
    world.ask_and_take(GameMode::Combat, false);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Dialog])]);
    // Nothing filed: back to the standing base; leaving again is nothing.
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Dialog])]);
    world.leave_dialogue();
    assert!(told(&mut world).is_empty());
    // A cutscene a reply loads (LoadCutscene's forced 5) waits too, its cut with it, and so does a request for the
    // conversation's own mode: at the end the unforced 4 is dropped (the same mode) and the take goes on to the next,
    // the cut, handed to the host as the mode is entered (event 60: 5, 4); the request behind it stays for the cut's
    // end, which takes it before the base slot.
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    let cut = GameMode::Cutscene;
    world.ask_and_take(GameMode::Dialog, false);
    world.load_cutscene("intro_cutscene".into(), vec![("ALISTAIR".into(), 7)]);
    world.ask_and_take(GameMode::Pregame, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert!(
        world.conversation_state().cutscene_mode.request().is_none(),
        "the cut waits for the conversation's end"
    );
    assert!(!world.world_held());
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), cut);
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("intro_cutscene")
    );
    assert_eq!(
        world.conversation_state().cutscene_mode.request().unwrap().pairs,
        [("ALISTAIR".to_owned(), 7)]
    );
    assert!(world.world_held());
    assert_eq!(told(&mut world), [(change, cut, vec![GameMode::Dialog])]);
    assert_eq!(world.game_mode_controller().requests().len(), 1);
    world.leave_cutscene();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![cut])]);
    // Outside a conversation the cut is the host's at once.
    let mut world = World::default();
    world.load_cutscene("other".into(), Vec::new());
    world.tick(world.clock().now); // the controller's update takes it (0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), cut);
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("other")
    );
}

/// A queued cutscene request with no cut to play is refused by the mode (`GameModeCutscene::AcceptData` 0x00691D20) and the
/// take goes on to the next: the world never sits in cutscene mode with nothing to play.
#[test]
fn a_cutscene_request_without_its_cut_is_not_taken() {
    let mut world = World::default();
    world
        .game_mode_controller_mut()
        .insert_request(crate::gui::ModeRequest {
            mode: GameMode::Cutscene,
            force: true,
            ..Default::default()
        });
    world.ask_and_take(GameMode::Dialog, true);
    world.leave_dialogue();
    assert_ne!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(world.conversation_state().cutscene_mode.request().is_none());
}

#[test]
fn sounds_kept_on_their_objects_and_queued_for_the_host() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    let other = world.add(ObjectType::Area, "other", "other", world.module(), Vec3::ZERO);
    let fire = world.add(ObjectType::Sound, "fire", "fire", area, Vec3::new(1.0, 2.0, 3.0));
    let far = world.add(ObjectType::Sound, "fire", "fire", other, Vec3::ZERO);
    let music = world.add(ObjectType::Trigger, "mus", "mus", area, Vec3::ZERO);
    let plain = world.add(ObjectType::Trigger, "mus", "mus", area, Vec3::ZERO);
    world.insert_part(music, Trigger::made(crate::world::area::MUSIC_REGION));
    run(
        &mut world,
        vec![
            // PlaySound(fire, "amb/fire"); PlaySound(fire, ""); StopSound("amb/fire").
            s("amb/fire"),
            Op::Const(Value::Object(fire)),
            Op::Action {
                command: PLAY_SOUND,
                args: 2,
            },
            s(""),
            Op::Const(Value::Object(fire)),
            Op::Action {
                command: PLAY_SOUND,
                args: 2,
            },
            s("amb/fire"),
            Op::Action {
                command: STOP_SOUND,
                args: 1,
            },
            // ActivateSoundByTag("fire", FALSE) twice: the player's area alone, once.
            int(0),
            s("fire"),
            Op::Action {
                command: ACTIVATE_SOUND_BY_TAG,
                args: 2,
            },
            int(0),
            s("fire"),
            Op::Action {
                command: ACTIVATE_SOUND_BY_TAG,
                args: 2,
            },
            // PlaySoundObject(fire): playing, Active left off.
            Op::Const(Value::Object(fire)),
            Op::Action {
                command: PLAY_SOUND_OBJECT,
                args: 1,
            },
            // SetMusicIntensity(3); SetMusicVolumeStateByTag("mus", 2).
            int(3),
            Op::Action {
                command: SET_MUSIC_INTENSITY,
                args: 1,
            },
            int(2),
            s("mus"),
            Op::Action {
                command: SET_MUSIC_VOLUME_STATE_BY_TAG,
                args: 2,
            },
            // PlaySoundSet(hero, 18, 0.0); on a sound object, nothing.
            Op::Const(Value::Float(0.0)),
            int(18),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: PLAY_SOUND_SET,
                args: 3,
            },
            Op::Const(Value::Float(0.0)),
            int(18),
            Op::Const(Value::Object(fire)),
            Op::Action {
                command: PLAY_SOUND_SET,
                args: 3,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        world.told::<crate::gui::sound::SoundRequest>(),
        [
            SoundRequest::Play {
                event: "amb/fire".into(),
                area,
                position: Vec3::new(1.0, 2.0, 3.0)
            },
            SoundRequest::Stop {
                event: "amb/fire".into()
            },
            SoundRequest::ActivateObject {
                object: fire,
                active: false
            },
            SoundRequest::StartObject(fire),
            SoundRequest::MusicIntensity(3.0),
            SoundRequest::MusicVolumeState {
                trigger: music,
                state: 2
            },
            SoundRequest::SoundSet {
                creature: hero,
                entry: 18,
                probability: 0.0,
                force: false
            },
        ]
    );
    let flags = |id: u32| world.sound(id).cloned().map(|s| (s.active, s.playing));
    assert_eq!(flags(fire), Some((false, true)));
    assert_eq!(flags(far), Some((true, false)), "another area's, as it was made");
    let enter_state = |id: u32| match world.trigger(id).map(|t| &t.class) {
        Some(TriggerClass::MusicVolume(music)) => Some(music.enter_state),
        _ => None,
    };
    assert_eq!((enter_state(music), enter_state(plain)), (Some(2), None));
}

/// The area's load makes each sound object of its own list an object of the area (`CCArea::ReadSoundList` 0x0067DA40, each
/// added by `CCSoundObject::AddToArea` 0x007C3110), so `ActivateSoundByTag` (0x0065D0C0 over `CCArea::ActivateSoundByTag`
/// 0x0067C230, which walks the area's list) finds it under the id it was read with: the `.are`'s ObjectId or a save's.
/// Read Active, a script's FALSE switches it off once and queues the host's stop. Read inactive, the same FALSE is no
/// change (`SetActive` 0x007C2190) and nothing is queued.
#[test]
fn an_areas_sound_objects_are_the_ones_activate_sound_by_tag_reaches() {
    const FILE_ID: u32 = 0x7F00_0010;
    const SAVED_OFF_ID: u32 = 0x7F00_0011;
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    let sound = |id, active| crate::world::area::SoundObject {
        id: Some(id),
        tag: "amb_fire",
        at: Vec3::new(4.0, 5.0, 0.5),
        turn: crate::math::Quat::IDENTITY,
        active,
    };
    let lit = crate::world::area::add_sound(&mut world, area, sound(FILE_ID, true));
    let off = crate::world::area::add_sound(&mut world, area, sound(SAVED_OFF_ID, false));
    assert_eq!((lit, off), (FILE_ID, SAVED_OFF_ID), "the ids they were read with");
    let flags = |w: &World, id: u32| w.sound(id).cloned().map(|s| (s.active, s.playing));
    assert_eq!(
        flags(&world, lit),
        Some((true, false)),
        "Active as read, the playing flag clear (0x007C1F10)"
    );
    assert_eq!(world.place(lit).unwrap().area, area);
    run(
        &mut world,
        vec![
            int(0),
            s("amb_fire"),
            Op::Action {
                command: ACTIVATE_SOUND_BY_TAG,
                args: 2,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        world.told::<crate::gui::sound::SoundRequest>(),
        [SoundRequest::ActivateObject {
            object: lit,
            active: false
        }]
    );
    assert_eq!(
        (flags(&world, lit), flags(&world, off)),
        (Some((false, false)), Some((false, false)))
    );
}

/// A sound object's flags as the audio host and a save read them: Active 1 and playing clear where none is given, as the
/// constructor (0x007C1F10) leaves them; the host reaches a sound object of the area it follows only, not an object of
/// another area or kind under the id.
#[test]
fn a_sound_objects_flags_and_its_object_of_the_area() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
    let other_area = world.add(ObjectType::Area, "there", "there", world.module(), Vec3::ZERO);
    let bare = world.add(ObjectType::Sound, "amb", "", area, Vec3::ZERO);
    let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let flags = |w: &World| w.sound(bare).cloned().map(|s| (s.active, s.playing));
    assert_eq!(flags(&world), Some((true, false)), "none given: Active, not playing");
    let sound = world.sound_mut(bare).unwrap();
    (sound.active, sound.playing) = (false, true);
    assert_eq!(flags(&world), Some((false, true)));
    assert!(world.sound(creature).is_none(), "another class has no sound flags");
    assert!(world.sound_object_mut(bare, area).is_some());
    assert!(world.sound_object_mut(bare, other_area).is_none(), "another area's");
    assert!(world.sound_object_mut(creature, area).is_none(), "no sound object");
}

#[test]
fn plot_givers_names_stores_and_the_party_picker() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.place(hero).unwrap().area;
    let wp = world.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "st", "st", area, Vec3::ZERO);
    world.get_mut(hero).unwrap().name.text = Some("Named".into());
    let (log, _) = run(
        &mut world,
        vec![
            // SetPlotGiver(hero, 2); SetPlotGiver(wp, 1): a creature's, as 1; a waypoint's not.
            int(2),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_PLOT_GIVER,
                args: 2,
            },
            int(1),
            Op::Const(Value::Object(wp)),
            Op::Action {
                command: SET_PLOT_GIVER,
                args: 2,
            },
            // SetLocName(hero, 1234): SetName's name gone.
            int(1234),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_LOC_NAME,
                args: 2,
            },
            // OpenStore(hero): nothing; OpenStore(store).
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: OPEN_STORE,
                args: 1,
            },
            Op::Const(Value::Object(store)),
            Op::Action {
                command: OPEN_STORE,
                args: 1,
            },
            // SetPartyPickerStage("stage", "picker").
            s("picker"),
            s("stage"),
            Op::Action {
                command: SET_PARTY_PICKER_STAGE,
                args: 2,
            },
            Op::Retn,
        ],
    );
    let h = world.get(hero).unwrap();
    assert!(world.standing(hero).unwrap().map_marker.plot_giver);
    assert_eq!(h.name.text.as_ref(), None);
    assert_eq!(h.name.strref.as_ref(), Some(&1234));
    assert!(!world.standing(wp).unwrap().map_marker.plot_giver);
    assert_eq!(log, ["gui: store"]);
    let ui = world.interface();
    assert_eq!(ui.store, Some(store));
    assert_eq!(
        (ui.party_picker_area.as_str(), ui.party_picker_table.as_str()),
        ("stage", "picker")
    );
}

/// Runs `SetPartyPickerStage(area, table)` on the world.
fn set_party_picker_stage(world: &mut World, area: &str, table: &str) {
    let mut functions = crate::scripting::delivery::functions(world);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            s(table),
            s(area),
            Op::Action {
                command: SET_PARTY_PICKER_STAGE,
                args: 2,
            },
            Op::Retn,
        ],
    ));
    Machine::default().run(&script, &mut functions).unwrap();
}

/// `CCModule::SetSharedCharAreaName` (0x00652370) stores the area name in the module (+0x350, `operator=` at
/// 0x006523A3) exactly as given: case, spaces and dots kept, nothing checked.
#[test]
fn set_shared_char_area_name_0x00652370_stores_the_name_as_given() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, " My_Stage.ARE ", "picker");
    assert_eq!(world.interface().party_picker_area, " My_Stage.ARE ");
}

/// Each call overwrites the name (`operator=` at 0x006523A3, no test of the old one): the last stored wins.
#[test]
fn set_shared_char_area_name_0x00652370_keeps_the_last_name_stored() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "stage_a", "picker");
    set_party_picker_stage(&mut world, "stage_b", "picker");
    assert_eq!(world.interface().party_picker_area, "stage_b");
}

/// An empty name is assigned like any other (0x006523A3): the module's area name is cleared at the call.
#[test]
fn set_shared_char_area_name_0x00652370_stores_an_empty_name() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "stage_a", "picker");
    set_party_picker_stage(&mut world, "", "picker");
    assert_eq!(world.interface().party_picker_area, "");
}

/// `CCModule::SetSharedChar2DAName` (0x006523D0) stores the table name in the module (+0x36C, `operator=` at
/// 0x00652403) exactly as given: case, spaces and dots kept, nothing checked.
#[test]
fn set_shared_char_2da_name_0x006523d0_stores_the_name_as_given() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "stage", " Party_Picker.GDA ");
    assert_eq!(world.interface().party_picker_table, " Party_Picker.GDA ");
}

/// An empty name is assigned like any other (0x00652403): the module's table name is cleared at the call.
#[test]
fn set_shared_char_2da_name_0x006523d0_stores_an_empty_name() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "stage", "picker");
    set_party_picker_stage(&mut world, "stage", "");
    assert_eq!(world.interface().party_picker_table, "");
}

/// The table name (+0x36C) and the area name (+0x350) are two fields: each call writes the table's alone into the table
/// name, so the two never take each other's value.
#[test]
fn set_shared_char_2da_name_0x006523d0_writes_the_table_name_alone() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "the_area", "the_table");
    assert_eq!(world.interface().party_picker_table, "the_table");
    assert_eq!(world.interface().party_picker_area, "the_area");
}

/// `CCModule::GetPartyPicker` (0x0062EE20) answers the module's table name (+0x36C) as last stored: the default before
/// any SetPartyPickerStage, then exactly the name `SetSharedChar2DAName` (0x006523D0) wrote, case and all, the last call
/// winning.
#[test]
fn get_party_picker_answers_the_table_name_last_stored() {
    let mut world = World::default();
    assert_eq!(
        world.interface().party_picker_table,
        crate::world::area::DEFAULT_PARTY_PICKER_NAME
    );
    set_party_picker_stage(&mut world, "stage_a", "First_Table");
    assert_eq!(world.interface().party_picker_table, "First_Table");
    set_party_picker_stage(&mut world, "stage_b", "second");
    assert_eq!(world.interface().party_picker_table, "second");
}

/// SetPartyPickerStage with the given cells pushed (two arguments): the stack left, or the run's error.
fn set_party_picker_stage_with(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: SET_PARTY_PICKER_STAGE,
        args: 2,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    machine
        .run(&script, &mut functions)
        .map(|_| machine.stack().to_vec())
        .map_err(|e| e.to_string())
}

/// `ScriptCommand::SETSHAREDCHARAREANAME` 0x0065F8F0: a first cell that is no string fails StackPopString (JNZ at
/// 0x0065F953 not taken), so the command answers -639 (0x0065F970) and fails the script, with neither name changed.
#[test]
fn setsharedcharareaname_0x0065f8f0_a_failed_first_pop_fails_and_sets_nothing() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "old_area", "old_table");
    assert!(set_party_picker_stage_with(&mut world, vec![s("new_table"), int(3)]).is_err());
    assert_eq!(world.interface().party_picker_area, "old_area");
    assert_eq!(world.interface().party_picker_table, "old_table");
}

/// A second cell that is no string fails the second StackPopString (JNZ at 0x0065F988 not taken, the jump to
/// 0x0065F955): -639, and the area name is not set although its pop succeeded.
#[test]
fn setsharedcharareaname_0x0065f8f0_a_failed_second_pop_fails_and_sets_neither_name() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "old_area", "old_table");
    assert!(set_party_picker_stage_with(&mut world, vec![int(3), s("new_area")]).is_err());
    assert_eq!(world.interface().party_picker_area, "old_area");
    assert_eq!(world.interface().party_picker_table, "old_table");
}

/// The first string popped is the area name, the second the table's (0x0065F9A2 copies local 0x24, the first pop's, for
/// SetSharedCharAreaName; 0x0065F9D1 local 0x8, the second's, for SetSharedChar2DAName).
#[test]
fn setsharedcharareaname_0x0065f8f0_the_first_string_is_the_area_the_second_the_table() {
    let mut world = World::default();
    set_party_picker_stage_with(&mut world, vec![s("second"), s("first")]).unwrap();
    assert_eq!(world.interface().party_picker_area, "first");
    assert_eq!(world.interface().party_picker_table, "second");
}

/// A success answers 0 (XOR EAX,EAX at 0x0065FA1C) and pushes nothing: the cells under the two arguments are left as
/// they were, alone.
#[test]
fn setsharedcharareaname_0x0065f8f0_pushes_nothing() {
    let mut world = World::default();
    let stack = set_party_picker_stage_with(&mut world, vec![int(7), s("table"), s("area")]).unwrap();
    assert_eq!(stack, [Value::Int(7)]);
}

#[test]
fn messages_go_to_the_log_and_defaults_answer_nothing() {
    let mut world = World::default();
    world.clock_mut().now = 12.5;
    let hero = world.hero();
    // The campaign's level cap of 25: properties' experience Max (row 19) and 26 experience rows under it; and
    // achievement 3's record, unlocked at 100, whose count is kept.
    let levels: Vec<i32> = (0..26).collect();
    let rows = levels.iter().fold(
        crate::test_support::TableRows::default()
            .text(crate::tables::achievements::ID, "AchievementID", 3, "ACH_THREE")
            .int(crate::tables::achievements::ID, "UnlockedAt", 3, 100)
            .ids(crate::tables::achievements::ID, &[3])
            .float(crate::tables::properties::ID, "Max", 19, 0.0)
            .ids(crate::tables::exptable::ID, &levels),
        |rows, &level| rows.int(crate::tables::exptable::ID, "XP", level, 0),
    );
    let (log, stack) = run_over(
        &mut world,
        &rows,
        vec![
            // DisplayFloatyMessage(hero, "Hello", FLOATY_MESSAGE, white, 0.5).
            Op::Const(Value::Float(0.5)),
            int(16777215),
            int(0),
            s("Hello"),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: DISPLAY_FLOATY_MESSAGE,
                args: 5,
            },
            // OpenStore(hero): not a store, nothing.
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: OPEN_STORE,
                args: 1,
            },
            // PlayMusic("x"): nothing.
            s("x"),
            Op::Action {
                command: PLAY_MUSIC,
                args: 1,
            },
            // GetStringByStringId(100) with no talk table, ReadIniEntry, GetTime,
            // GetPlayTime, GetMaxLevel, IncrementAchievementCountByID(3, 1), GetPRCEnabled.
            int(100),
            Op::Action {
                command: GET_STRING_BY_STRING_ID,
                args: 1,
            },
            s("SkipCharGen"),
            s("DebugOptions"),
            Op::Action {
                command: READ_INI_ENTRY,
                args: 2,
            },
            Op::Action {
                command: GET_TIME,
                args: 0,
            },
            Op::Action {
                command: GET_PLAY_TIME,
                args: 0,
            },
            Op::Action {
                command: GET_MAX_LEVEL,
                args: 0,
            },
            int(1),
            int(3),
            Op::Action {
                command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
                args: 2,
            },
            s(""),
            Op::Action {
                command: GET_PRC_ENABLED,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(log, ["floaty: Hello"]);
    // The message goes to the host's floaty layer as popped (0x00662180).
    assert_eq!(
        world.interface().floaties,
        [crate::gui::FloatyRequest::Message {
            object: hero,
            text: "Hello".into(),
            style: 0,
            colour: 0xFF_FFFF,
            duration: 0.5,
        }]
    );
    assert_eq!(
        stack,
        [
            Value::String(Arc::from("")),
            Value::String(Arc::from("")),
            Value::Int(12),
            Value::Int(12),
            Value::Int(25),
            Value::Int(0),
            Value::Int(0),
        ]
    );
    assert_eq!(world.interface().achievement_counts[&3], 1);
}

#[test]
fn the_talk_table_answers_a_string_id() {
    let talk = crate::test_support::Fixture::default()
        .strings(crate::test_support::Strings::default().string(42, "Ostagar"))
        .tables(crate::test_support::TableRows::default().columns(98, 7));
    let mut world = World::default();
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            int(42),
            Op::Action {
                command: GET_STRING_BY_STRING_ID,
                args: 1,
            },
            // GetTlkTableString(42, 1), (42, 0): the exe hands CTlkTable::GetString the id with a constant 0 (PUSH EBX at
            // 0x00654C1A), so both answer the same string; GetM2DAColumns(98).
            int(1),
            int(42),
            Op::Action {
                command: GET_TLK_TABLE_STRING,
                args: 2,
            },
            int(0),
            int(42),
            Op::Action {
                command: GET_TLK_TABLE_STRING,
                args: 2,
            },
            int(98),
            Op::Action {
                command: GET_M2DA_COLUMNS,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(&talk);
    machine.run(&script, &mut functions).unwrap();
    assert_eq!(
        machine.stack(),
        [
            Value::String(Arc::from("Ostagar")),
            Value::String(Arc::from("Ostagar")),
            Value::String(Arc::from("Ostagar")),
            Value::Int(7),
        ]
    );
}

#[test]
fn quickslots_and_counts_are_kept() {
    let mut world = World::default();
    let hero = world.hero();
    // Achievement 5's record, unlocked at 100.
    let rows = crate::test_support::TableRows::default()
        .text(crate::tables::achievements::ID, "AchievementID", 5, "ACH_FIVE")
        .int(crate::tables::achievements::ID, "UnlockedAt", 5, 100)
        .ids(crate::tables::achievements::ID, &[5]);
    let (log, stack) = run_over(
        &mut world,
        &rows,
        vec![
            // SetQuickslot(hero, 2, 10100, ""); GetQuickslot(hero, 2), (hero, 3).
            s(""),
            int(10100),
            int(2),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_QUICKSLOT,
                args: 4,
            },
            int(2),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: GET_QUICKSLOT,
                args: 2,
            },
            int(3),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: GET_QUICKSLOT,
                args: 2,
            },
            // IncrementAchievementCountByID(5, 3) twice; GetAchievementCountByID(5).
            int(3),
            int(5),
            Op::Action {
                command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
                args: 2,
            },
            Op::MovSp(-4),
            int(3),
            int(5),
            Op::Action {
                command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
                args: 2,
            },
            Op::MovSp(-4),
            int(5),
            Op::Action {
                command: GET_ACHIEVEMENT_COUNT_BY_ID,
                args: 1,
            },
            // GetPlatform, GetGamePlotAssist; ShowTutorial(12), ShowDeathScreen(FALSE).
            Op::Action {
                command: GET_PLATFORM,
                args: 0,
            },
            Op::Action {
                command: GET_GAME_PLOT_ASSIST,
                args: 0,
            },
            int(12),
            Op::Action {
                command: SHOW_TUTORIAL,
                args: 1,
            },
            int(0),
            Op::Action {
                command: SHOW_DEATH_SCREEN,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        stack,
        [
            Value::Int(10100),
            Value::Int(0),
            Value::Int(6),
            Value::Int(1),
            Value::Int(0),
        ]
    );
    assert_eq!(log, ["tutorial: 12", "gui: death screen"]);
}

#[test]
fn atmosphere_colours_clear_abilities_completion() {
    use crate::game::combat::tests::call;
    use Value::{Float as F, Int as I, Object as O};
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    // The controlled creature in an area (`GetControlledArea` 0x0062FD10 finds it), for the sky commands to act.
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let controlled = crate::game::party::selection::controlled(w.party_state());
    w.put_in_area(controlled, area);
    // SetAtmosphereRGB: the sun's colour taken; any other parameter fails the script.
    call(&mut w, c, SET_ATMOSPHERE_RGB, &[I(20), F(1.0), F(0.5), F(0.0)]);
    let ops = [I(22), F(1.0), F(0.5), F(0.0)].into_iter().rev().map(Op::Const);
    let mut ops: Vec<Op> = ops.collect();
    ops.extend([
        Op::Action {
            command: SET_ATMOSPHERE_RGB,
            args: 4,
        },
        Op::Retn,
    ]);
    let error = Machine::default()
        .run(
            &Arc::new(Script::assemble("t", ops)),
            &mut crate::scripting::delivery::functions(&mut w),
        )
        .unwrap_err();
    assert!(error.what.contains("parameter 22"), "{error}");
    // SetGameCompletionPercentage clamped.
    call(&mut w, c, SET_GAME_COMPLETION_PERCENTAGE, &[F(250.0)]);
    assert_eq!(w.interface().completion, 100.0);
    call(&mut w, c, SET_GAME_COMPLETION_PERCENTAGE, &[F(-3.0)]);
    assert_eq!(w.interface().completion, 0.0);
    // SetAutoLevelUp (0x00719B17): a creature with party data alone (the hero here).
    let hero = w.hero();
    w.interface_mut().quickbars.insert(hero, Default::default());
    call(&mut w, c, SET_AUTO_LEVEL_UP, &[O(c), I(1)]);
    assert_eq!(call(&mut w, c, GET_AUTO_LEVEL_UP, &[O(c)]), [I(0)]);
    call(&mut w, c, SET_AUTO_LEVEL_UP, &[O(hero), I(1)]);
    assert_eq!(call(&mut w, c, GET_AUTO_LEVEL_UP, &[O(hero)]), [I(1)]);
    // CharGen_ClearAbilityList: kind 0 empties the talents' list.
    w.abilities_mut(c)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, 10500);
    call(&mut w, c, CHAR_GEN_CLEAR_ABILITY_LIST, &[O(c), I(0)]);
    assert!(!w.abilities(c).unwrap().holds(10500));
}

/// StartCharGen's bImportEnabled is the creation screen's import button alone (0x0066B0E0 stores it only for mode 0): a
/// script that asks for creation with it on shows the button, and the level-up, whatever it is given, leaves it as it was.
#[test]
fn start_chargen_import_flag_belongs_to_creation() {
    use crate::game::combat::tests::call;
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

use Value::{Int as I, Object as O};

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
            Op::Action {
                command: crate::scripting::commands::names::GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: crate::scripting::commands::names::GET_EVENT_TYPE,
                args: 1,
            },
            Op::Action {
                command: crate::scripting::commands::names::INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            Op::Action {
                command: crate::scripting::commands::names::GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: crate::scripting::commands::names::GET_EVENT_OBJECT,
                args: 2,
            },
            Op::Action {
                command: crate::scripting::commands::names::PRINT_OBJECT,
                args: 2,
            },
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
    ops.push(Op::Action {
        command: START_CHAR_GEN,
        args: args.len() as u8,
    });
    ops.extend([
        Op::Const(Value::Int(0)),
        s("after"),
        Op::Action {
            command: PRINT_STRING,
            args: 2,
        },
        Op::Retn,
    ]);
    let script = Arc::new(Script::assemble("test", ops));
    let mut functions = crate::scripting::delivery::functions(w);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = data;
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

/// STARTCHARGEN (0x0066B0E0): a level-up of a creature whose auto level-up is on sends AutoLevelUpMessage (Messages::Send
/// at 0x0066B22C), whose handler (0x007FCF60) delivers CHARGEN_AUTOLEVEL to the module at once, the creature its object 0:
/// the module's script has run before the command returns. Then it ends (0x0066B2C2): no screen, no level-up byte, no
/// mode, the import flag untouched, nothing queued.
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

/// STARTCHARGEN (0x0066B0E0) takes the auto level-up path in mode 1 alone (`CMP [ESP+0xC],1` at 0x0066B1D6) and only for a
/// non-zero GetAutoLevelUp (0x0066B1EA): creation of a creature with it on, or a level-up with it 0 or never set, sends no
/// event and gives the creature its screen and the mode.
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

/// STARTCHARGEN (0x0066B0E0) with a mode neither 0 nor 1: no screen is given the creature (the JNZ at 0x0066B322) and no
/// import flag is stored, but the level-up byte is still written (false, 0x0066B374) and character creation's mode is
/// still asked for (0x0066B38D).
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

/// StartCharGen (0x0066B0E0) asks for character creation's mode unforced (`SetGameMode(0xB, 0, 0)`, the CALL at 0x0066B38D) after
/// setting the mode's level-up byte to whether it is a level-up (0x0066B377); the controller's next update takes the request off
/// its stack, and the mode's enter clears the finished byte (0x0071956A). A level-up of a creature whose auto level-up is on
/// ends at its message (the jump to 0x0066B394) and asks for no mode.
#[test]
fn start_chargen_asks_for_character_creations_mode_and_the_controller_takes_it() {
    use crate::game::combat::tests::call;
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

/// `FinishFullScreenGUIForMode` (0x0060B200) in mode 11 with the hero's folder made sets the mode's finished byte (`SetFinished`
/// 0x00719290, the JMP at 0x0060B241): `IsInterruptible` (0x00719260) answers false, and the controller's next update takes
/// the standing base slot (`TakeRequest` 0x00640C60), so creation is left for explore.
#[test]
fn finish_full_screen_gui_for_mode_0x0060b200_finishes_character_creation_with_its_folder() {
    let mut w = in_chargen_from(GameMode::Explore);
    assert!(w.finish_chargen(true));
    assert!(!w.interface().chargen.is_interruptible());
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
}

/// The finish takes no base of its own: creation entered from combat is left for combat, the standing base slot.
#[test]
fn finish_full_screen_gui_for_mode_0x0060b200_leaves_character_creation_for_the_standing_base() {
    let mut w = in_chargen_from(GameMode::Combat);
    assert!(w.finish_chargen(true));
    w.tick(0.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Combat);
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

/// In a mode neither 3 nor 11 (the JNZ at 0x0060B217) nothing is finished: the mode stays, and creation entered after it
/// starts unfinished.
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

/// In the GUI mode (3, the JZ at 0x0060B212) the finish is the GUI mode's (`GameModeGUI::SetFinished` 0x00717BA0, the JMP
/// at 0x0060B250): the game goes back to the standing base, and the host is told to unpause only where the game was not
/// paused as the mode was entered. Creation's finish does nothing there.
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

/// SetMapPinState sets a waypoint's alone, any non-zero as 1; GetMapPinState is -1 for anything
/// else. SetMapPatchState aborts the script, as the exe's null function does (waypatches.md).
#[test]
fn map_pins_are_waypoints_and_patches_abort() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let pin = world.add(ObjectType::Waypoint, "wp", "wp", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    assert_eq!(call(&mut world, c, GET_MAP_PIN_STATE, &[O(pin)]), [I(0)]);
    call(&mut world, c, SET_MAP_PIN_STATE, &[O(pin), I(5)]);
    assert_eq!(call(&mut world, c, GET_MAP_PIN_STATE, &[O(pin)]), [I(1)]);
    call(&mut world, c, SET_MAP_PIN_STATE, &[O(c), I(1)]);
    assert_eq!(call(&mut world, c, GET_MAP_PIN_STATE, &[O(c)]), [I(-1)]);
    assert!(world.waypoint(c).is_none());
    let ops = vec![
        int(1),
        Op::Const(Value::Object(pin)),
        Op::Action {
            command: SET_MAP_PATCH_STATE,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let error = Machine::default()
        .run(&script, &mut crate::scripting::delivery::functions(&mut world))
        .unwrap_err();
    assert!(error.what.contains("-642"), "{error}");
}

/// OpenInventory(oObject, oPlayer, bCanAddItems), pushed last argument first.
fn open_inventory(world: &mut World, object: u32, player: u32, can_add: i32) {
    let o = |o: u32| Op::Const(Value::Object(o));
    run(
        world,
        vec![
            int(can_add),
            o(player),
            o(object),
            Op::Action {
                command: OPEN_INVENTORY,
                args: 3,
            },
            Op::Retn,
        ],
    );
}

/// The constructor's +0x618 is 1 (`CCPlaceable::InitFields` 0x0074EA90, 0x0074EC94); OpenInventory with bCanAddItems clears
/// it, so the container emptied after stays usable, while one opened read-only is made not interactive (0x0074E710).
#[test]
fn init_fields_0x0074ea90_cannot_add_is_cleared_only_by_open_inventory_with_can_add() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let flag = |w: &World, o: u32| {
        w.placeable(o)
            .map(|h| i32::from(h.container.cannot_add_items))
            .as_ref()
            .copied()
    };
    assert_eq!(flag(&world, chest), Some(1));
    open_inventory(&mut world, chest, hero, 1);
    assert_eq!(flag(&world, chest), Some(0));
    crate::game::items::loot::emptied(&mut crate::scripting::delivery::functions(&mut world).game, chest);
    assert!(world.standing(chest).unwrap().interaction.interactive);
    let other = world.add(ObjectType::Placeable, "other", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, other, hero, 0);
    assert_eq!(flag(&world, other), Some(1));
    crate::game::items::loot::emptied(&mut crate::scripting::delivery::functions(&mut world).game, other);
    assert!(!world.standing(other).unwrap().interaction.interactive);
}

#[test]
fn open_inventory_keeps_a_container_opened_by_a_creature_as_read() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    let waypoint = world.add(ObjectType::Waypoint, "wp", "", OBJECT_INVALID, Vec3::ZERO);
    // A placeable, by a creature, can add: kept, +0x618 = 0.
    open_inventory(&mut world, chest, hero, 1);
    assert_eq!(world.interface().open_container, Some(chest));
    assert!(world.interface().open_container_can_add);
    assert_eq!(
        world.placeable(chest).map(|h| i32::from(h.container.cannot_add_items)),
        Some(0)
    );
    // Read-only: the flag set, the message's byte clear.
    open_inventory(&mut world, chest, hero, 0);
    assert!(!world.interface().open_container_can_add);
    assert_eq!(
        world.placeable(chest).map(|h| i32::from(h.container.cannot_add_items)),
        Some(1)
    );
    // A store and a creature have an inventory (vtable +0x34); the flag is a placeable's alone.
    open_inventory(&mut world, store, hero, 0);
    assert_eq!(world.interface().open_container, Some(store));
    assert_eq!(
        world.placeable(store).map(|h| i32::from(h.container.cannot_add_items)),
        None
    );
    open_inventory(&mut world, hero, hero, 1);
    assert_eq!(world.interface().open_container, Some(hero));
    // Refused: an object without an inventory, an opener that is not a creature, an unknown object.
    world.interface_mut().open_container = None;
    open_inventory(&mut world, waypoint, hero, 1);
    open_inventory(&mut world, chest, store, 1);
    open_inventory(&mut world, 9999, hero, 1);
    assert_eq!(world.interface().open_container, None);
    assert_eq!(
        world.placeable(chest).map(|h| i32::from(h.container.cannot_add_items)),
        Some(1)
    );
}

/// `ShowContainerGUIMessage::ForScript_OpenInventory` 0x0064DC00: the message carries the container as given (+4,
/// 0x0064DC10), whichever object with an inventory it is.
#[test]
fn for_script_open_inventory_0x0064dc00_carries_the_container_as_given() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "other", "", OBJECT_INVALID, Vec3::ZERO);
    for container in [chest, store, other, hero] {
        open_inventory(&mut world, container, hero, 1);
        assert_eq!(world.interface().open_container, Some(container));
    }
}

/// 0x0064DC00 stores the canAdd byte (+8, 0x0064DC19) that OpenInventory makes of bCanAddItems != 0: any non-zero int
/// is can-add, 0 read-only, for every kind of container.
#[test]
fn for_script_open_inventory_0x0064dc00_carries_can_add_as_any_non_zero() {
    let mut world = World::default();
    let hero = world.hero();
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    for (given, can_add) in [(1, true), (7, true), (-1, true), (256, true), (0, false)] {
        open_inventory(&mut world, store, hero, given);
        assert_eq!(
            world.interface().open_container_can_add,
            can_add,
            "bCanAddItems {given}"
        );
    }
}

/// A later message replaces the earlier: the container and its flag are the last OpenInventory's, not kept from before.
#[test]
fn for_script_open_inventory_0x0064dc00_a_later_message_replaces_the_earlier() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, chest, hero, 1);
    open_inventory(&mut world, store, hero, 0);
    assert_eq!(world.interface().open_container, Some(store));
    assert!(!world.interface().open_container_can_add);
    open_inventory(&mut world, chest, hero, 1);
    assert_eq!(world.interface().open_container, Some(chest));
    assert!(world.interface().open_container_can_add);
}

/// OPENINVENTORY 0x0065FA40: a placeable's +0x618 is `bCanAddItems == 0` (`SETZ CL` at 0x0065FB24), so any non-zero
/// flag clears it and 0 sets it.
#[test]
fn open_inventory_0x0065fa40_a_placeable_s_cannot_add_is_the_flag_s_zero_test() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for (given, cannot) in [(5, 0), (0, 1), (-3, 0), (0, 1), (1, 0)] {
        open_inventory(&mut world, chest, hero, given);
        assert_eq!(
            world.placeable(chest).map(|h| i32::from(h.container.cannot_add_items)),
            Some(cannot),
            "bCanAddItems {given}"
        );
        assert_eq!(world.interface().open_container, Some(chest));
        assert_eq!(world.interface().open_container_can_add, given != 0);
    }
}

/// OPENINVENTORY 0x0065FA40: a creature opened as the container has an inventory (vtable +0x34) but is no placeable
/// (vtable +0x24 null, the JZ at 0x0065FB1C): it is opened and gets no cannot-add mark.
#[test]
fn open_inventory_0x0065fa40_a_creature_container_opens_without_the_mark() {
    let mut world = World::default();
    let hero = world.hero();
    let other = world.add(ObjectType::Creature, "other", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, other, hero, 0);
    assert_eq!(world.interface().open_container, Some(other));
    assert!(!world.interface().open_container_can_add);
    assert_eq!(
        world.placeable(other).map(|h| i32::from(h.container.cannot_add_items)),
        None
    );
}

/// OPENINVENTORY 0x0065FA40: an item and a waypoint have no inventory (vtable +0x34 null, the JZ at 0x0065FB0F): nothing is
/// opened and an open container stays.
#[test]
fn open_inventory_0x0065fa40_an_object_without_an_inventory_opens_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let item = world.add(ObjectType::Item, "item", "", OBJECT_INVALID, Vec3::ZERO);
    let waypoint = world.add(ObjectType::Waypoint, "wp", "", OBJECT_INVALID, Vec3::ZERO);
    for o in [item, waypoint] {
        open_inventory(&mut world, o, hero, 1);
        assert_eq!(world.interface().open_container, None);
        assert_eq!(
            world.placeable(o).map(|h| i32::from(h.container.cannot_add_items)),
            None
        );
    }
}

/// `CCObject::GetItemContainer` 0x00750EC0: the container is the object's own (`LEA EAX,[ECX+0x440]` at 0x00750EC4), so
/// two placeables are two containers: each opens as itself, and the mark OpenInventory puts on one is not on the other.
#[test]
fn get_item_container_0x00750ec0_each_object_is_its_own_container() {
    let mut world = World::default();
    let hero = world.hero();
    let a = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let b = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let mark = |w: &World, o: u32| {
        w.placeable(o)
            .map(|h| i32::from(h.container.cannot_add_items))
            .as_ref()
            .copied()
    };
    open_inventory(&mut world, a, hero, 1);
    assert_eq!(world.interface().open_container, Some(a));
    assert_eq!((mark(&world, a), mark(&world, b)), (Some(0), Some(1)));
    open_inventory(&mut world, b, hero, 1);
    assert_eq!(world.interface().open_container, Some(b));
    open_inventory(&mut world, a, hero, 0);
    assert_eq!(world.interface().open_container, Some(a));
    assert_eq!((mark(&world, a), mark(&world, b)), (Some(1), Some(0)));
}

/// OPENINVENTORY 0x0065FA40: an id that is no object (GetObjectById null, the JZ at 0x0065FADB) opens nothing.
#[test]
fn open_inventory_0x0065fa40_no_object_opens_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    open_inventory(&mut world, OBJECT_INVALID, hero, 1);
    open_inventory(&mut world, 9999, hero, 1);
    assert_eq!(world.interface().open_container, None);
    assert!(!world.interface().open_container_can_add);
}

/// OPENINVENTORY 0x0065FA40: a player that is no creature (GetCreatureById null, the JZ at 0x0065FAF3) leaves a placeable
/// unmarked and opens nothing, the placeable's mark as its constructor left it.
#[test]
fn open_inventory_0x0065fa40_a_player_that_is_no_creature_changes_nothing() {
    let mut world = World::default();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    let before = world
        .placeable(chest)
        .map(|h| i32::from(h.container.cannot_add_items))
        .as_ref()
        .copied();
    for player in [store, chest, OBJECT_INVALID] {
        open_inventory(&mut world, chest, player, 1);
    }
    assert_eq!(world.interface().open_container, None);
    assert_eq!(
        world
            .placeable(chest)
            .map(|h| i32::from(h.container.cannot_add_items))
            .as_ref()
            .copied(),
        before
    );
}

/// OPENINVENTORY 0x0065FA40: a first or second cell that is no object fails the command (-639, 0x0065FA80) before
/// anything is opened.
#[test]
fn open_inventory_0x0065fa40_a_cell_that_is_no_object_fails_the_command() {
    let o = |o: u32| Op::Const(Value::Object(o));
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for ops in [vec![int(1), o(hero), int(7)], vec![int(1), int(7), o(chest)]] {
        let mut ops = ops;
        ops.push(Op::Action {
            command: OPEN_INVENTORY,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        assert!(
            Machine::default()
                .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                .is_err()
        );
        assert_eq!(world.interface().open_container, None);
    }
}

/// OPENINVENTORY 0x0065FA40 answers 0 and pushes nothing (`XOR EAX,EAX` at 0x0065FB73), whether it opens or not.
#[test]
fn open_inventory_0x0065fa40_pushes_nothing() {
    let o = |o: u32| Op::Const(Value::Object(o));
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for (object, player) in [(chest, hero), (9999, hero), (chest, OBJECT_INVALID)] {
        let (_, stack) = run(
            &mut world,
            vec![
                int(1),
                o(player),
                o(object),
                Op::Action {
                    command: OPEN_INVENTORY,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        assert!(stack.is_empty());
    }
}

/// RevealCurrentMap: no arguments; its result (0) is the command's status, nothing pushed.
fn reveal_current_map(world: &mut World) -> Vec<Value> {
    run(
        world,
        vec![
            Op::Action {
                command: REVEAL_CURRENT_MAP,
                args: 0,
            },
            Op::Retn,
        ],
    )
    .1
}

/// `ScriptCommand::REVEALCURRENTMAP` 0x00665030: the controlled creature's area is filled (SetAllExplored(1) at
/// 0x0066504B), for the host to fill its grid.
#[test]
fn revealcurrentmap_0x00665030_reveals_the_controlled_creatures_area() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    reveal_current_map(&mut world);
    assert_eq!(world.interface().revealed_maps, [area]);
}

/// The area is the controlled creature's (GetControlledCreatureArea 0x005D6B30), not the hero's, and no other.
#[test]
fn revealcurrentmap_0x00665030_reveals_the_controlled_not_the_heros_area() {
    let mut world = World::default();
    let hero = world.hero();
    let heros = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let theirs = world.add(ObjectType::Area, "b", "b", world.module(), Vec3::ZERO);
    world.put_in_area(hero, heros);
    let alf = world.add(ObjectType::Creature, "alf", "alf", theirs, Vec3::ZERO);
    crate::game::party::selection::set_selection(&mut world, alf, false);
    assert_eq!(crate::game::party::selection::controlled(world.party_state()), alf);
    reveal_current_map(&mut world);
    assert_eq!(world.interface().revealed_maps, [theirs]);
}

/// No controlled creature, or an area id that is no area object (GetAreaById 0x005D5960 null): nothing (JZ at 0x0066503D).
#[test]
fn revealcurrentmap_0x00665030_needs_a_controlled_creature_in_an_area() {
    let mut world = World::default();
    let hero = world.hero();
    // The hero's area id names a placeable: no area.
    let chest = world.add(ObjectType::Placeable, "chest", "chest", world.module(), Vec3::ZERO);
    world.put_in_area(hero, chest);
    reveal_current_map(&mut world);
    // An id that is no object.
    world.put_in_area(hero, 9999);
    reveal_current_map(&mut world);
    // Nobody controlled.
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    world.party_state_mut().selection.put(&[]);
    assert_eq!(
        crate::game::party::selection::controlled(world.party_state()),
        OBJECT_INVALID
    );
    reveal_current_map(&mut world);
    assert!(world.interface().revealed_maps.is_empty());
}

/// It pops nothing and pushes nothing (the return 0 at 0x00665050 is the command's status): a value the script had on
/// the stack stays, alone.
#[test]
fn revealcurrentmap_0x00665030_pops_and_pushes_nothing() {
    let mut world = World::default();
    let (_, stack) = run(
        &mut world,
        vec![
            int(7),
            Op::Action {
                command: REVEAL_CURRENT_MAP,
                args: 0,
            },
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::Int(7)]);
    assert!(reveal_current_map(&mut world).is_empty());
}

/// A second reveal of the same area leaves it fully explored: one record, as filling every cell again changes nothing.
#[test]
fn revealcurrentmap_0x00665030_is_idempotent() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    reveal_current_map(&mut world);
    reveal_current_map(&mut world);
    assert_eq!(world.interface().revealed_maps, [area]);
}

/// Whether a script asked the GUI system for the screen (its `SetFullScreenGUIMessage` filed for the host).
fn asked(world: &World, screen: Screen) -> bool {
    world
        .interface()
        .screen_asks
        .contains(&crate::gui::panels::openers::ScreenAsk::FullScreen(screen))
}

#[test]
fn item_upgrade_and_fade_map_are_asked_of_the_host() {
    let mut world = World::default();
    let (log, stack) = run(
        &mut world,
        vec![
            Op::Action {
                command: OPEN_ITEM_UPGRADE_GUI,
                args: 0,
            },
            Op::Action {
                command: OPEN_FADE_MAP,
                args: 0,
            },
            Op::Retn,
        ],
    );
    assert!(stack.is_empty());
    assert!(asked(&world, Screen::ItemUpgrade));
    assert!(asked(&world, Screen::FadeMap));
    assert_eq!(log, ["gui: item upgrade", "gui: fade map"]);
}

/// OpenItemUpgradeGUI (0x0065AC40) pops nothing and pushes nothing (the return 0 at 0x0065ACC1 is the command's status):
/// a value the script had on the stack stays, alone.
#[test]
fn openitemupgradegui_0x0065ac40_pops_and_pushes_nothing() {
    let mut world = World::default();
    let (_, stack) = run(
        &mut world,
        vec![
            int(7),
            Op::Action {
                command: OPEN_ITEM_UPGRADE_GUI,
                args: 0,
            },
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::Int(7)]);
    assert!(asked(&world, Screen::ItemUpgrade));
}

/// The SetFullScreenGUIMessage("ItemUpgrade") is sent with no test of anything (Messages::Send, CALL at 0x0065AC9A):
/// even with no module, unlike OpenFadeMap, the screen is asked for.
#[test]
fn openitemupgradegui_0x0065ac40_asks_the_screen_unconditionally() {
    let mut world = World::default();
    let module = world.module();
    world.destroy(module);
    let (_, stack) = run(
        &mut world,
        vec![
            Op::Action {
                command: OPEN_ITEM_UPGRADE_GUI,
                args: 0,
            },
            Op::Action {
                command: OPEN_FADE_MAP,
                args: 0,
            },
            Op::Retn,
        ],
    );
    assert!(stack.is_empty());
    assert!(asked(&world, Screen::ItemUpgrade));
    assert!(!asked(&world, Screen::FadeMap));
}

/// OpenFadeMap (0x00665010) with a module: `GetWorldMap` (0x005D57E0) answers the module's map, the `JZ` at 0x0066501D
/// is not taken and `ForScript_OpenFadeMap` (0x007000A0) asks for the full-screen GUI FadeMap.
#[test]
fn openfademap_0x00665010_asks_the_fade_map_with_a_module() {
    let mut world = World::default();
    assert!(world.get(world.module()).is_some());
    assert!(!asked(&world, Screen::FadeMap));
    run(
        &mut world,
        vec![
            Op::Action {
                command: OPEN_FADE_MAP,
                args: 0,
            },
            Op::Retn,
        ],
    );
    assert!(asked(&world, Screen::FadeMap));
}

/// `ForScript_OpenFadeMap` (0x007000A0) sends one SetFullScreenGUIMessage("FadeMap") (Messages::Send at 0x00700112) and
/// nothing else: no game mode is filed by it, the open container stays, no other screen is asked for.
#[test]
fn for_script_open_fade_map_0x007000a0_asks_nothing_but_the_fade_map() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.interface_mut().open_container = Some(5);
    run(
        &mut world,
        vec![
            Op::Action {
                command: OPEN_FADE_MAP,
                args: 0,
            },
            Op::Retn,
        ],
    );
    assert!(asked(&world, Screen::FadeMap));
    assert_eq!(world.interface().open_container, Some(5));
    assert!(!asked(&world, Screen::ItemUpgrade));
    assert_eq!(world.interface().store, None);
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(asked(&world, Screen::FadeMap), "kept until the host takes it");
}

/// Without a module `GetWorldMap` answers null (0x005D57ED..0x005D57FF) and the `JZ` at 0x0066501D skips
/// `ForScript_OpenFadeMap`: no screen is asked for, and the command still returns 0, so the script goes on.
#[test]
fn openfademap_0x00665010_asks_nothing_without_a_module() {
    let mut world = World::default();
    let module = world.module();
    world.destroy(module);
    let (_, stack) = run(
        &mut world,
        vec![
            Op::Action {
                command: OPEN_FADE_MAP,
                args: 0,
            },
            int(3),
            Op::Retn,
        ],
    );
    assert!(!asked(&world, Screen::FadeMap));
    assert_eq!(stack, [Value::Int(3)]);
}

/// OpenFadeMap pops nothing and pushes nothing (`XOR EAX,EAX` at 0x00665026 is the command's status, `RET 0x8`): a
/// value the script had on the stack stays, alone, with a module and without one.
#[test]
fn openfademap_0x00665010_pops_and_pushes_nothing() {
    for with_module in [true, false] {
        let mut world = World::default();
        if !with_module {
            let module = world.module();
            world.destroy(module);
        }
        let (_, stack) = run(
            &mut world,
            vec![
                int(7),
                Op::Action {
                    command: OPEN_FADE_MAP,
                    args: 0,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack, [Value::Int(7)], "with module: {with_module}");
        assert_eq!(asked(&world, Screen::FadeMap), with_module);
    }
}

/// A host whose install has two conversations that open.
struct Slides;

impl crate::world::game::Data for Slides {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn conversation_opens(&self, name: &str) -> bool {
        matches!(name, "epi_slides" | "cir_slides")
    }
}

/// Runs BeginSlideshow over `arg` with the `Slides` install, a 7 under it; the run's outcome and the stack left.
fn begin_slideshow(world: &mut World, arg: Value) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            int(7),
            Op::Const(arg),
            Op::Action {
                command: BEGIN_SLIDESHOW,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(&Slides);
    let outcome = machine.run(&script, &mut functions);
    (outcome, machine.stack().to_vec())
}

/// BeginSlideshow (0x0065DC30): a cell that is no resource fails the command (-639 at 0x0065DC94), and no conversation is
/// asked for.
#[test]
fn beginslideshow_0x0065dc30_fails_without_a_resource() {
    let mut world = World::default();
    let (outcome, _) = begin_slideshow(&mut world, Value::Int(3));
    assert!(outcome.is_err());
    assert_eq!(world.interface().slideshow, None);
}

/// BeginSlideshow (0x0065DC30): the name is cut before its first '.' (find at 0x0065DCB5, Left at 0x0065DCC4).
#[test]
fn beginslideshow_0x0065dc30_cuts_the_name_at_its_first_dot() {
    let mut world = World::default();
    let (outcome, _) = begin_slideshow(&mut world, Value::Resource(Arc::from("cir_slides.dlg.x")));
    assert!(outcome.is_ok());
    assert_eq!(world.interface().slideshow.as_deref(), Some("cir_slides"));
}

/// BeginSlideshow (0x0065DC30): a name with no '.' is kept whole (find answers npos, Left(npos) keeps it all).
#[test]
fn beginslideshow_0x0065dc30_keeps_a_name_without_a_dot_whole() {
    let mut world = World::default();
    let (outcome, _) = begin_slideshow(&mut world, Value::Resource(Arc::from("epi_slides")));
    assert!(outcome.is_ok());
    assert_eq!(world.interface().slideshow.as_deref(), Some("epi_slides"));
}

/// BeginSlideshow (0x0065DC30): a conversation that opens is asked for (Create, then SetGameMode(4, 1, data) at
/// 0x0065DD0E); the command answers 0 and pushes nothing, the value under it left alone.
#[test]
fn beginslideshow_0x0065dc30_asks_for_a_conversation_that_opens_and_pushes_nothing() {
    let mut world = World::default();
    let (outcome, stack) = begin_slideshow(&mut world, Value::Resource(Arc::from("epi_slides.dlg")));
    assert!(outcome.is_ok());
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(world.interface().slideshow.as_deref(), Some("epi_slides"));
}

/// BeginSlideshow (0x0065DC30): a conversation that does not open (Create null, JZ at 0x0065DCFB) asks for nothing, and
/// the command still succeeds; an earlier request is not touched.
#[test]
fn beginslideshow_0x0065dc30_asks_nothing_for_a_conversation_that_does_not_open() {
    let mut world = World::default();
    let (outcome, stack) = begin_slideshow(&mut world, Value::Resource(Arc::from("nothing_here.dlg")));
    assert!(outcome.is_ok());
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(world.interface().slideshow, None);
    world.interface_mut().slideshow = Some("cir_slides".into());
    begin_slideshow(&mut world, Value::Resource(Arc::from("nothing_here")))
        .0
        .unwrap();
    assert_eq!(world.interface().slideshow.as_deref(), Some("cir_slides"));
}

/// `GameModeDialogData::Create` (0x0068CEE0): the force byte is the caller's (0x0068CF6A). BeginSlideshow passes 1, so its
/// conversation is filed as the forced slideshow request, never as an unforced BeginConversation one (`world.conversation`).
#[test]
fn game_mode_dialog_data_create_0x0068cee0_files_a_slideshow_forced() {
    let mut world = World::default();
    let (outcome, _) = begin_slideshow(&mut world, Value::Resource(Arc::from("epi_slides")));
    assert!(outcome.is_ok());
    assert_eq!(world.interface().slideshow.as_deref(), Some("epi_slides"));
    world.ask_slideshow();
    let filed: Vec<bool> = world
        .game_mode_controller()
        .requests()
        .iter()
        .map(|r| matches!(&r.data, Some(crate::gui::ModeData::Conversation(c)) if c.forced))
        .collect();
    assert_eq!(filed, [true], "one request, forced");
}

/// BeginSlideshow (0x0065DC30): the conversation is cut at its first dot, and one that does not open (`GameModeDialogData::Create`
/// 0x0068CEE0 answering null at 0x0068CF81) asks for no mode.
#[test]
fn begin_slideshow_keeps_the_conversation_cut_at_the_first_dot() {
    let mut world = World::default();
    let r = |n: &str| Op::Const(Value::Resource(Arc::from(n)));
    let slideshow = |world: &mut World, name: &str| {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                r(name),
                Op::Action {
                    command: BEGIN_SLIDESHOW,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.tables = Some(&Slides);
        machine.run(&script, &mut functions).unwrap();
        assert!(machine.stack().is_empty());
    };
    slideshow(&mut world, "epi_slides.dlg.bak");
    assert_eq!(world.interface().slideshow.as_deref(), Some("epi_slides"));
    slideshow(&mut world, "cir_slides");
    assert_eq!(world.interface().slideshow.as_deref(), Some("cir_slides"));
    world.interface_mut().slideshow = None;
    slideshow(&mut world, "nothing_here");
    assert_eq!(world.interface().slideshow, None);
}

/// `HideHud` (the GUI mode with neither a panel nor a box) hides the HUD's scenes, their movies kept; `CloseHud`
/// 0x00606CF0 (any other mode, `OnGameModeChanged` 0x0060BC60) closes them, their movies dropped.
#[test]
fn close_hud_closes_the_movies_where_hide_hud_hides_them_0x00610860() {
    assert!(!views::hud_closed_on_mode(GameMode::Gui, views::Hud::Down));
    for mode in [
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Dead,
        GameMode::CharGen,
        GameMode::Loading,
    ] {
        assert!(views::hud_closed_on_mode(mode, views::Hud::Down), "{mode:?}");
    }
    // A shown HUD is not closed, nor one kept over a panel.
    assert!(!views::hud_closed_on_mode(GameMode::Explore, views::Hud::Up));
    assert!(!views::hud_closed_on_mode(GameMode::Gui, views::Hud::Panel));
}

#[test]
fn the_hud_follows_the_mode_and_the_panels() {
    // Explore and combat show it; a panel keeps part of it; the Escape menu's mode, the options, hides it.
    assert_eq!(views::hud_on_mode(GameMode::Explore, false, false, 0), views::Hud::Up);
    assert_eq!(views::hud_on_mode(GameMode::Combat, true, false, 0), views::Hud::Up);
    assert_eq!(views::hud_on_mode(GameMode::Gui, true, false, 0), views::Hud::Panel);
    assert_eq!(views::hud_on_mode(GameMode::Gui, false, false, 0), views::Hud::Down);
    // A box keeps it in the GUI mode only; creation needs a panel.
    assert_eq!(views::hud_on_mode(GameMode::Gui, false, true, 0), views::Hud::Panel);
    assert_eq!(views::hud_on_mode(GameMode::CharGen, false, true, 0), views::Hud::Down);
    assert_eq!(views::hud_on_mode(GameMode::CharGen, true, false, 0), views::Hud::Panel);
    // A save's load keeps it, an area's closes it; so does any other mode.
    assert_eq!(
        views::hud_on_mode(GameMode::Loading, false, false, 3),
        views::Hud::Panel
    );
    assert_eq!(views::hud_on_mode(GameMode::Loading, false, false, 7), views::Hud::Down);
    assert_eq!(views::hud_on_mode(GameMode::Dialog, false, false, 0), views::Hud::Down);
    // The GUI mode's down HUD is hidden (`HideHud`), every other mode's closed (`CloseHud`).
    assert!(!views::hud_closed_on_mode(GameMode::Gui, views::Hud::Down));
    assert!(views::hud_closed_on_mode(GameMode::Dialog, views::Hud::Down));
    assert!(!views::hud_closed_on_mode(GameMode::Explore, views::Hud::Up));
}

/// `SwitchMode` (0x00641D30) tells the GUI system at the switch, after the enter: a load's mode closes the HUD before its
/// first event, so a status line the loading mode's POSTLOADEXIT sends (area_core's area name) is lost, as the exe's
/// `FindMovie` (0x0063C26E) finds no floaty layer; back in explore the HUD is up and a line is shown.
#[test]
fn the_switch_closes_the_hud_before_the_new_modes_events() {
    let mut world = World::default();
    world.begin_loading(7);
    assert!(world.interface().hud_closed);
    world.interface_mut().display_status_message("The Fade", 0x00ff_ffff);
    assert!(world.interface().floaties.is_empty(), "lost with the HUD closed");
    // The load's end: the take goes to the standing explore.
    world.leave_loading();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(world.interface().hud, views::Hud::Up);
    assert!(!world.interface().hud_closed);
    world
        .interface_mut()
        .display_status_message("Target Required", TARGET_REQUIRED_COLOUR);
    assert_eq!(world.interface().floaties.len(), 1);
}

/// DISPLAYSTATUSMESSAGE 0x006623E0 runs `ops` on `world`: the stack after, or the error the command failed with.
fn run_status(world: &mut World, ops: Vec<Op>) -> Result<Vec<Value>, String> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let result = machine.run(&script, &mut crate::scripting::delivery::functions(world));
    result.map(|_| machine.stack().to_vec()).map_err(|e| e.to_string())
}

/// DisplayStatusMessage(sMessage, nColour), pushed last argument first.
fn status_call(message: Op, colour: Op) -> Vec<Op> {
    vec![
        colour,
        message,
        Op::Action {
            command: DISPLAY_STATUS_MESSAGE,
            args: 2,
        },
        Op::Retn,
    ]
}

/// DISPLAYSTATUSMESSAGE 0x006623E0: the text and the colour, as popped, go to the GUI system's slot 0x5C (0x00662482),
/// the floaty layer's status line.
#[test]
fn display_status_message_0x006623e0_sends_the_text_and_colour_as_given() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    run_status(&mut world, status_call(s("Game saved"), int(0x00AB_CDEF))).unwrap();
    run_status(&mut world, status_call(s(""), int(0))).unwrap();
    assert_eq!(
        world.interface().floaties,
        [
            FloatyRequest::Status {
                text: "Game saved".into(),
                colour: 0x00AB_CDEF,
            },
            FloatyRequest::Status {
                text: String::new(),
                colour: 0,
            },
        ]
    );
}

/// DISPLAYSTATUSMESSAGE 0x006623E0 pops the string first (0x00662432) and the colour second (0x0066245E): the call's first
/// argument, on top, is the message.
#[test]
fn display_status_message_0x006623e0_pops_the_message_then_the_colour() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    // The colour under, the message on top: accepted.
    run_status(&mut world, status_call(s("a"), int(7))).unwrap();
    // The order swapped (an int on top): the string pop fails, nothing sent.
    assert!(run_status(&mut world, status_call(int(7), s("a"))).is_err());
    assert_eq!(
        world.interface().floaties,
        [FloatyRequest::Status {
            text: "a".into(),
            colour: 7,
        }]
    );
}

/// DISPLAYSTATUSMESSAGE 0x006623E0 pushes the colour dword as popped (0x00662473): a negative int keeps its bits.
#[test]
fn display_status_message_0x006623e0_keeps_a_negative_colour_s_bits() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    run_status(&mut world, status_call(s("x"), int(-1))).unwrap();
    run_status(&mut world, status_call(s("y"), int(i32::MIN))).unwrap();
    assert_eq!(
        world.interface().floaties,
        [
            FloatyRequest::Status {
                text: "x".into(),
                colour: u32::MAX,
            },
            FloatyRequest::Status {
                text: "y".into(),
                colour: 0x8000_0000,
            },
        ]
    );
}

/// DISPLAYSTATUSMESSAGE 0x006623E0: a first cell that is no string fails the command (-639, 0x0066244C) before the layer is
/// called.
#[test]
fn display_status_message_0x006623e0_a_first_cell_that_is_no_string_fails() {
    let mut world = World::default();
    let hero = world.hero();
    assert!(run_status(&mut world, status_call(Op::Const(Value::Object(hero)), int(1))).is_err());
    assert!(run_status(&mut world, status_call(Op::Const(Value::Float(1.0)), int(1))).is_err());
    assert!(world.interface().floaties.is_empty());
}

/// DISPLAYSTATUSMESSAGE 0x006623E0: a second cell that is no int fails the command (-639, the JZ at 0x00662465) and the
/// popped message is not sent.
#[test]
fn display_status_message_0x006623e0_a_second_cell_that_is_no_int_fails() {
    let mut world = World::default();
    assert!(run_status(&mut world, status_call(s("a"), s("b"))).is_err());
    assert!(run_status(&mut world, status_call(s("a"), Op::Const(Value::Float(2.0)))).is_err());
    assert!(world.interface().floaties.is_empty());
}

/// DISPLAYSTATUSMESSAGE 0x006623E0 answers a status alone (`XOR EAX,EAX` at 0x00662495): nothing pushed, the stack
/// below the arguments untouched.
#[test]
fn display_status_message_0x006623e0_pushes_nothing() {
    let mut world = World::default();
    let mut ops = vec![int(42)];
    ops.extend(status_call(s("a"), int(1)));
    assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    world.interface_mut().hud_closed = true;
    assert_eq!(run_status(&mut world, status_call(s("b"), int(1))).unwrap(), []);
}

/// area_core's POSTLOADEXIT (event 39) shows the area's name by DisplayStatusMessage (0x006623E0) while the loading mode has
/// closed the HUD (`CloseHud` 0x00606CF0): `GUIFloatyLayer::DisplayStatusMessage` (0x0063C260) finds no floaty movie and the
/// line is lost, never shown when the HUD comes back. With the HUD up, or only hidden, the line goes to the layer.
#[test]
fn a_status_line_is_lost_while_the_hud_is_closed() {
    use crate::gui::FloatyRequest;
    const WHITE: i32 = 0x00FF_FFFF; // area_core's colour for the area's name (its PUSH of 16777215 before command 747)
    let status = |world: &mut World| {
        run(
            world,
            vec![
                int(WHITE),
                s("The Fade"),
                Op::Action {
                    command: DISPLAY_STATUS_MESSAGE,
                    args: 2,
                },
                Op::Retn,
            ],
        );
    };
    let mut world = World::default();
    world.interface_mut().hud_closed = true;
    status(&mut world);
    assert!(world.interface().floaties.is_empty(), "no floaty movie, no line");
    // The HUD shown again: nothing was kept for it, and a new line goes through.
    world.interface_mut().hud_closed = false;
    assert!(world.interface().floaties.is_empty());
    status(&mut world);
    assert_eq!(
        world.interface().floaties,
        [FloatyRequest::Status {
            text: "The Fade".into(),
            colour: WHITE as u32,
        }]
    );
    // BeginTargeting's "Target Required" (0x0070BA30) goes the same way: refused either way, shown only with the HUD up.
    let mut ui = Interface {
        target_required: true,
        hud_closed: true,
        ..Interface::default()
    };
    assert!(ui.refuses_targeting());
    assert!(ui.floaties.is_empty());
    ui.hud_closed = false;
    assert!(ui.refuses_targeting());
    assert_eq!(ui.floaties.len(), 1);
}

/// `GUIFloatyLayer::DisplayStatusMessage` (0x0063C260) with the movie found: one call of two arguments, the text as given
/// and then the colour (PUSH 0x2 at 0x0063C2B6). The Escape menu's `HideHud` (0x00606D50) keeps the movies, so a line
/// shown under it still goes through.
#[test]
fn a_status_line_is_one_call_of_its_text_and_colour() {
    use crate::gui::FloatyRequest;
    let mut ui = Interface::default();
    ui.display_status_message("Lothering", 0x0012_3456);
    assert_eq!(
        ui.floaties,
        [FloatyRequest::Status {
            text: "Lothering".into(),
            colour: 0x0012_3456,
        }]
    );
    let mut hidden = Interface::default();
    hidden.hide_hud();
    hidden.display_status_message("Ostagar", 1);
    assert_eq!(
        hidden.floaties,
        [FloatyRequest::Status {
            text: "Ostagar".into(),
            colour: 1,
        }]
    );
}

/// The colour is read as unsigned (FILD, then FADD 2^32 at 0x0063C2B0 for a set sign bit): a script's -1 reaches the
/// movie as 4294967295, not -1.
#[test]
fn a_status_line_colour_is_unsigned() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    run(
        &mut world,
        vec![
            int(-1),
            s("Red"),
            Op::Action {
                command: DISPLAY_STATUS_MESSAGE,
                args: 2,
            },
            int(i32::MIN),
            s("Half"),
            Op::Action {
                command: DISPLAY_STATUS_MESSAGE,
                args: 2,
            },
            Op::Retn,
        ],
    );
    let colours: Vec<f64> = world
        .interface()
        .floaties
        .iter()
        .map(|r| match r {
            FloatyRequest::Status { colour, .. } => f64::from(*colour),
            other => panic!("not a status line: {other:?}"),
        })
        .collect();
    assert_eq!(colours, [4_294_967_295.0, 2_147_483_648.0]);
}

/// Every display is its own invoke: lines reach the movie in the order shown, the same line twice is two calls.
#[test]
fn status_lines_keep_their_order_and_repeats() {
    use crate::gui::FloatyRequest;
    let mut ui = Interface::default();
    ui.display_status_message("one", 1);
    ui.display_status_message("two", 2);
    ui.display_status_message("one", 1);
    let lines: Vec<(&str, u32)> = ui
        .floaties
        .iter()
        .map(|r| match r {
            FloatyRequest::Status { text, colour } => (text.as_str(), *colour),
            other => panic!("not a status line: {other:?}"),
        })
        .collect();
    assert_eq!(lines, [("one", 1), ("two", 2), ("one", 1)]);
}

/// A world whose current area's list holds da_tint, on, its float Amount at 0.
fn world_with_a_tint() -> World {
    use crate::rendering::frame_effects::effect_file::{EffectFiles, Program};
    struct Tint;
    impl EffectFiles for Tint {
        fn load_effect_file(
            &mut self,
            name: &str,
            _: &mut crate::rendering::frame_target::SharedTargets,
        ) -> Option<Arc<Program>> {
            Some(crate::rendering::frame_effects::effect::tests::program(
                name,
                &[("Amount", 0.0)],
            ))
        }
    }
    let mut world = World::default();
    let none: &[(String, f32)] = &[];
    world
        .frame_effects_mut()
        .load_area("area", [("da_tint", none)], None, &mut Tint);
    world.frame_effects_mut().set_scene_active("area");
    world
}

fn tint(world: &World) -> (bool, Option<f32>) {
    let effect = world.frame_effects().area_effect("area", "da_tint").expect("da_tint");
    (effect.enabled(), effect.float("Amount"))
}

/// `FB_SETEFFECTRESOURCE` (0x00651880): the effect's name, the resource's name, then the float popped, and the value set
/// before the command returns; a pop that fails (StackPopString 0x00A2F4C0, StackPopFloat 0x00A2F410) fails the command
/// with -639 (0x006518FE), nothing set.
#[test]
fn fb_set_effect_resource_0x00651880_pops_effect_resource_then_value() {
    let call = |world: &mut World, pushed: Vec<Op>| {
        let mut ops = pushed;
        ops.push(Op::Action {
            command: crate::scripting::commands::names::FB_SET_EFFECT_RESOURCE,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(world);
        machine.run(&script, &mut functions).map_err(|e| e.to_string())
    };
    let mut world = world_with_a_tint();
    let pushed = vec![Op::Const(Value::Float(0.5)), s("Amount"), s("da_tint")];
    assert!(call(&mut world, pushed).is_ok());
    assert_eq!(tint(&world), (true, Some(0.5)));
    for pushed in [
        vec![Op::Const(Value::Float(0.5)), s("Amount"), int(1)], // the effect no string
        vec![Op::Const(Value::Float(0.5)), int(1), s("da_tint")], // the resource no string
        vec![int(1), s("Amount"), s("da_tint")],                 // the value no float
        vec![s("Amount"), s("da_tint")],                         // the value missing
    ] {
        let mut world = world_with_a_tint();
        assert!(call(&mut world, pushed).is_err());
        assert_eq!(tint(&world), (true, Some(0.0)));
    }
}

/// Runs `FB_SETEFFECTENABLED` (0x006519B0) over the cells pushed, its two arguments declared; the machine is kept for its stack.
fn run_fb_set_effect_enabled(world: &mut World, pushed: Vec<Op>) -> (Result<(), String>, Machine) {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: crate::scripting::commands::names::FB_SET_EFFECT_ENABLED,
        args: 2,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    let result = machine.run(&script, &mut functions).map_err(|e| e.to_string());
    (result, machine)
}

/// `FB_SETEFFECTENABLED` (0x006519B0): the effect's name popped first (StackPopString, CALL 0x00A2F4C0 at 0x006519FA), then
/// the int (StackPopInteger, CALL 0x00A2F3C0 at 0x00651A26); any non-zero is on (`CMP` / `SETNZ` at 0x00651A47..0x00651A4C),
/// 0 off, switched before the command returns.
#[test]
fn fb_set_effect_enabled_0x006519b0_pops_the_effect_then_the_flag() {
    let mut world = world_with_a_tint();
    for (flag, on) in [(0, false), (1, true), (0, false), (-1, true), (0, false), (7, true)] {
        let (result, _) = run_fb_set_effect_enabled(&mut world, vec![int(flag), s("da_tint")]);
        assert!(result.is_ok());
        assert_eq!(tint(&world).0, on, "flag {flag}");
    }
}

/// A name that is no string (`JNZ` at 0x00651A01, 0x00651A14), or a flag that is no int (`JZ` at 0x00651A2D to 0x00651A03),
/// fails the command with -639; nothing is switched.
#[test]
fn fb_set_effect_enabled_0x006519b0_fails_on_a_cell_of_the_wrong_kind() {
    for pushed in [
        vec![int(0), int(1)],
        vec![],
        vec![s("off"), s("da_tint")],
        vec![s("da_tint")],
    ] {
        let mut world = world_with_a_tint();
        let (result, _) = run_fb_set_effect_enabled(&mut world, pushed);
        assert!(result.is_err());
        assert!(tint(&world).0);
    }
}

/// With both pops taken the command answers 0 (`XOR EAX,EAX` at 0x00651A68) and pushes nothing, whatever the effects hold:
/// the world here has no current list, and a name not found (0x00651A37, 0x00651A45) is passed over.
#[test]
fn fb_set_effect_enabled_0x006519b0_answers_zero_and_pushes_nothing() {
    let mut world = World::default();
    let (result, machine) = run_fb_set_effect_enabled(&mut world, vec![int(1), s("da_missing")]);
    assert!(result.is_ok());
    assert!(machine.stack().is_empty());
}

/// ShowFloatyIcon(oCreature, sIconName), pushed last argument first.
fn floaty_icon_call(creature: Op, icon: Op) -> Vec<Op> {
    vec![
        icon,
        creature,
        Op::Action {
            command: SHOW_FLOATY_ICON,
            args: 2,
        },
        Op::Retn,
    ]
}

/// SHOWFLOATYICON 0x00662DB0: a creature's icon asked of the layer with the name as given (ShowFloatyIcon 0x0063FCF0,
/// called at 0x00662E64), case and spaces kept.
#[test]
fn show_floaty_icon_0x00662db0_asks_the_layer_for_a_creature_s_icon_as_named() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    let foe = world.add(ObjectType::Creature, "foe", "", OBJECT_INVALID, Vec3::ZERO);
    run_status(
        &mut world,
        floaty_icon_call(Op::Const(Value::Object(foe)), s(" Plot Giver ")),
    )
    .unwrap();
    run_status(
        &mut world,
        floaty_icon_call(Op::Const(Value::Object(hero)), s("Merchant")),
    )
    .unwrap();
    assert_eq!(
        world.interface().floaties,
        [
            FloatyRequest::Icon {
                creature: foe,
                icon: " Plot Giver ".into(),
            },
            FloatyRequest::Icon {
                creature: hero,
                icon: "Merchant".into(),
            },
        ]
    );
}

/// SHOWFLOATYICON 0x00662DB0 pops the object first (0x00662E02) and the name second (0x00662E26): the arguments swapped
/// fail at the object's pop.
#[test]
fn show_floaty_icon_0x00662db0_pops_the_object_then_the_name() {
    let mut world = World::default();
    let hero = world.hero();
    assert!(
        run_status(
            &mut world,
            floaty_icon_call(s("PlotGiver"), Op::Const(Value::Object(hero)))
        )
        .is_err()
    );
    assert!(world.interface().floaties.is_empty());
    run_status(
        &mut world,
        floaty_icon_call(Op::Const(Value::Object(hero)), s("PlotGiver")),
    )
    .unwrap();
    assert_eq!(world.interface().floaties.len(), 1);
}

/// SHOWFLOATYICON 0x00662DB0: an object that is not a creature (GetCreatureById null, the JZ at 0x00662E55) asks
/// nothing: a placeable, a store, an unknown id, the invalid object.
#[test]
fn show_floaty_icon_0x00662db0_a_non_creature_asks_nothing() {
    let mut world = World::default();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    for o in [chest, store, 9999, OBJECT_INVALID] {
        run_status(
            &mut world,
            floaty_icon_call(Op::Const(Value::Object(o)), s("PlotGiver")),
        )
        .unwrap();
    }
    assert!(world.interface().floaties.is_empty());
}

/// SHOWFLOATYICON 0x00662DB0 passes an empty name to the layer as any other (no test of the name before 0x00662E64): the
/// layer's call is what removes the creature's icon.
#[test]
fn show_floaty_icon_0x00662db0_passes_an_empty_name_to_the_layer() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    run_status(&mut world, floaty_icon_call(Op::Const(Value::Object(hero)), s(""))).unwrap();
    assert_eq!(
        world.interface().floaties,
        [FloatyRequest::Icon {
            creature: hero,
            icon: String::new(),
        }]
    );
}

/// SHOWFLOATYICON 0x00662DB0: a first cell that is no object fails the command (-639, 0x00662E18), nothing asked.
#[test]
fn show_floaty_icon_0x00662db0_a_first_cell_that_is_no_object_fails() {
    let mut world = World::default();
    assert!(run_status(&mut world, floaty_icon_call(int(1), s("PlotGiver"))).is_err());
    assert!(
        run_status(
            &mut world,
            floaty_icon_call(Op::Const(Value::Float(1.0)), s("PlotGiver"))
        )
        .is_err()
    );
    assert!(world.interface().floaties.is_empty());
}

/// SHOWFLOATYICON 0x00662DB0: a second cell that is no string fails the command (-639, 0x00662E3C), nothing asked even
/// for a creature.
#[test]
fn show_floaty_icon_0x00662db0_a_second_cell_that_is_no_string_fails() {
    let mut world = World::default();
    let hero = world.hero();
    assert!(run_status(&mut world, floaty_icon_call(Op::Const(Value::Object(hero)), int(3))).is_err());
    assert!(
        run_status(
            &mut world,
            floaty_icon_call(Op::Const(Value::Object(hero)), Op::Const(Value::Object(hero)))
        )
        .is_err()
    );
    assert!(world.interface().floaties.is_empty());
}

/// SHOWFLOATYICON 0x00662DB0 answers a status alone (`XOR EAX,EAX` at 0x00662E76): nothing pushed, the cells under its
/// arguments untouched, whether it asks or not.
#[test]
fn show_floaty_icon_0x00662db0_pushes_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for o in [hero, chest] {
        let mut ops = vec![int(42)];
        ops.extend(floaty_icon_call(Op::Const(Value::Object(o)), s("PlotGiver")));
        assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    }
}

/// AddGeneralScoreboardEntry(sName, nVictories, nDefeats, nFatalities, bQualified, bDead), pushed last argument first:
/// `cells` in the order the command pops them.
fn scoreboard_call(cells: [Op; 6]) -> Vec<Op> {
    let mut ops: Vec<Op> = cells.into_iter().rev().collect();
    ops.push(Op::Action {
        command: crate::scripting::commands::names::ADD_GENERAL_SCOREBOARD_ENTRY,
        args: 6,
    });
    ops.push(Op::Retn);
    ops
}

/// A general scoreboard call with every cell of its kind.
fn scoreboard_entry_call(name: &str, ints: [i32; 5]) -> Vec<Op> {
    let [v, d, f, q, x] = ints;
    scoreboard_call([s(name), int(v), int(d), int(f), int(q), int(x)])
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210 pops the name (0x00663259), then the victories, the defeats and the fatalities
/// (0x0066328C, 0x006632A4, 0x006632BC), and hands them in that order to ForScript_AddGeneralScoreboardEntry
/// (0x0072D860, the pushes at 0x00663323 to 0x00663338): each lands in its own field, as given.
#[test]
fn add_general_scoreboard_entry_0x00663210_adds_the_name_and_three_counts_in_pop_order() {
    let mut world = World::default();
    run_status(
        &mut world,
        scoreboard_entry_call(" Ser Blackstone ", [7, -2, 300, 0, 0]),
    )
    .unwrap();
    assert_eq!(
        world.interface().general_scoreboard,
        [ScoreboardEntry {
            name: " Ser Blackstone ".into(),
            victories: 7,
            defeats: -2,
            fatalities: 300,
            qualified: false,
            dead: false,
        }]
    );
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210: the fourth int is the qualified flag and the fifth the dead flag, each any
/// non-zero (`SETNZ DL` at 0x00663320 over the fourth, `SETNZ CL` at 0x00663319 over the fifth).
#[test]
fn add_general_scoreboard_entry_0x00663210_takes_any_non_zero_as_qualified_and_as_dead() {
    let mut world = World::default();
    for (q, x) in [(1, 0), (0, 1), (-1, 0), (0, 256), (0, 0), (5, -7)] {
        run_status(&mut world, scoreboard_entry_call("a", [0, 0, 0, q, x])).unwrap();
    }
    let flags: Vec<(bool, bool)> = world
        .interface()
        .general_scoreboard
        .iter()
        .map(|e| (e.qualified, e.dead))
        .collect();
    assert_eq!(
        flags,
        [
            (true, false),
            (false, true),
            (true, false),
            (false, true),
            (false, false),
            (true, true)
        ]
    );
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210: ForScript_AddGeneralScoreboardEntry (0x0072D860) makes a new entry each call
/// and pushes it at the list's end (`push_back` 0x006F1340 at 0x0072D947) with no search and no cap: a name given twice
/// is two entries, the earlier ones as they were.
#[test]
fn add_general_scoreboard_entry_0x00663210_appends_without_merging_or_cap() {
    let mut world = World::default();
    run_status(&mut world, scoreboard_entry_call("first", [1, 2, 3, 1, 0])).unwrap();
    run_status(&mut world, scoreboard_entry_call("second", [4, 5, 6, 0, 1])).unwrap();
    run_status(&mut world, scoreboard_entry_call("first", [9, 9, 9, 0, 0])).unwrap();
    let board = &world.interface().general_scoreboard;
    let names: Vec<&str> = board.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["first", "second", "first"]);
    assert_eq!((board[0].victories, board[2].victories), (1, 9));
    for i in 0..200 {
        run_status(&mut world, scoreboard_entry_call("more", [i, 0, 0, 0, 0])).unwrap();
    }
    let board = &world.interface().general_scoreboard;
    assert_eq!(board.len(), 203);
    assert_eq!(board[202].victories, 199);
    assert_eq!(board[1].name, "second");
}

/// ForScript_AddGeneralScoreboardEntry (0x0072D860) has no compare before its `push_back` (0x006F1340 at 0x0072D947):
/// every call adds one entry however long the list is, the entries in call order.
#[test]
fn for_script_add_general_scoreboard_entry_0x0072d860_has_no_cap() {
    let mut world = World::default();
    for i in 0..1000 {
        run_status(&mut world, scoreboard_entry_call("x", [i, -i, 0, 0, 0])).unwrap();
        assert_eq!(world.interface().general_scoreboard.len(), (i + 1) as usize);
    }
    let board = &world.interface().general_scoreboard;
    assert!(
        board
            .iter()
            .enumerate()
            .all(|(i, e)| e.victories == i as i32 && e.defeats == -(i as i32))
    );
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210: a first cell that is no string fails the command (-639, `JNZ` at 0x00663260 not
/// taken, 0x00663273) and nothing is added.
#[test]
fn add_general_scoreboard_entry_0x00663210_a_first_cell_that_is_no_string_fails() {
    let mut world = World::default();
    for first in [int(1), Op::Const(Value::Float(1.0)), Op::Const(Value::Object(1))] {
        let call = scoreboard_call([first, int(1), int(2), int(3), int(0), int(0)]);
        assert!(run_status(&mut world, call).is_err());
    }
    assert!(world.interface().general_scoreboard.is_empty());
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210: a cell that is no int at any of the five int pops fails the command (-639, the
/// `JZ`s to 0x00663262 at 0x00663293, 0x006632AB, 0x006632C3, 0x006632DB and 0x006632F3) and nothing is added, the
/// cells before it of their kind or not.
#[test]
fn add_general_scoreboard_entry_0x00663210_a_cell_that_is_no_int_fails_at_each_of_the_five() {
    let mut world = World::default();
    for bad in 1..6 {
        for wrong in [s("x"), Op::Const(Value::Float(2.0))] {
            let mut cells = [s("name"), int(1), int(2), int(3), int(1), int(1)];
            cells[bad] = wrong;
            assert!(run_status(&mut world, scoreboard_call(cells)).is_err(), "cell {bad}");
        }
    }
    assert!(world.interface().general_scoreboard.is_empty());
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210 answers a status alone (`XOR EAX,EAX` at 0x00663351, no StackPush call): the
/// six cells are gone and what lay under them is left.
#[test]
fn add_general_scoreboard_entry_0x00663210_pushes_nothing() {
    let mut world = World::default();
    let mut ops = vec![int(42)];
    ops.extend(scoreboard_entry_call("name", [1, 2, 3, 1, 0]));
    assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    assert_eq!(world.interface().general_scoreboard.len(), 1);
}

/// SetChampionshipScoreboardEntry(nId, sName, bWinner, bIsPlayer), pushed last argument first: `cells` in the order the
/// command pops them.
fn championship_call(cells: [Op; 4]) -> Vec<Op> {
    let mut ops: Vec<Op> = cells.into_iter().rev().collect();
    ops.push(Op::Action {
        command: SET_CHAMPIONSHIP_SCOREBOARD_ENTRY,
        args: 4,
    });
    ops.push(Op::Retn);
    ops
}

/// A championship call with every cell of its kind.
fn championship_entry_call(id: i32, name: &str, winner: i32, is_player: i32) -> Vec<Op> {
    championship_call([int(id), s(name), int(winner), int(is_player)])
}

/// The championship slots that are not as the scene makes them, with their ids.
fn championship_set(world: &World) -> Vec<(usize, BracketEntry)> {
    let slots = world.interface().championship_scoreboard.iter().cloned().enumerate();
    slots.filter(|(_, e)| *e != BracketEntry::default()).collect()
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380 pops the id (0x006633C1), the name (0x006633E6), the winner flag
/// (0x00663419) and the is-player flag (0x00663435) and hands them in that order to
/// ForScript_SetChampionshipScoreboardEntry (0x0072C210, the pushes at 0x0066346B to 0x00663476), which writes the
/// slot's three attributes (0x0072C25B, 0x0072C292, 0x0072C2C9).
#[test]
fn set_championship_scoreboard_entry_0x00663380_writes_the_slots_name_and_flags_in_pop_order() {
    let mut world = World::default();
    run_status(&mut world, championship_entry_call(4, " Ser Blackstone ", 1, 0)).unwrap();
    run_status(&mut world, championship_entry_call(9, "Hero", 0, 1)).unwrap();
    let entry = |name: &str, flag, is_player| BracketEntry {
        name: name.into(),
        flag,
        is_player,
    };
    assert_eq!(
        championship_set(&world),
        [
            (4, entry(" Ser Blackstone ", true, false)),
            (9, entry("Hero", false, true))
        ]
    );
    assert!(
        world
            .interface()
            .tournament_scoreboard
            .iter()
            .all(|e| *e == BracketEntry::default())
    );
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380: each flag is any non-zero (`SETNZ DL` at 0x00663468 over the winner int,
/// `SETNZ CL` at 0x00663460 over the is-player int).
#[test]
fn set_championship_scoreboard_entry_0x00663380_takes_any_non_zero_as_a_flag() {
    let mut world = World::default();
    let cases = [(1, 0), (0, 1), (-1, 0), (0, 256), (0, 0), (5, -7)];
    for (id, (winner, is_player)) in (0..).zip(cases) {
        run_status(&mut world, championship_entry_call(id, "a", winner, is_player)).unwrap();
    }
    let flags: Vec<(bool, bool)> = world.interface().championship_scoreboard[..cases.len()]
        .iter()
        .map(|e| (e.flag, e.is_player))
        .collect();
    assert_eq!(
        flags,
        [
            (true, false),
            (false, true),
            (true, false),
            (false, true),
            (false, false),
            (true, true)
        ]
    );
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380: ForScript_SetChampionshipScoreboardEntry compares the id unsigned with
/// 0x1F (`CMP EDI,0x1F / JNC` at 0x0072C215): 0 and 30 are slots, 31, a larger id and a negative one write nothing, and
/// the command still answers 0 (0x0066348B).
#[test]
fn set_championship_scoreboard_entry_0x00663380_drops_an_id_outside_0_to_30() {
    let mut world = World::default();
    let last = i32::try_from(CHAMPIONSHIP_SLOTS).expect("a small count") - 1;
    assert_eq!(last, 30);
    for id in [0, last, last + 1, 1000, -1, i32::MIN, i32::MAX] {
        run_status(&mut world, championship_entry_call(id, &format!("n{id}"), 1, 1)).unwrap();
    }
    let set: Vec<(usize, String)> = championship_set(&world).into_iter().map(|(i, e)| (i, e.name)).collect();
    assert_eq!(set, [(0, "n0".to_owned()), (30, "n30".to_owned())]);
    assert_eq!(world.interface().championship_scoreboard.len(), CHAMPIONSHIP_SLOTS);
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380: the slot's three attributes are set anew each call (0x0072C25B,
/// 0x0072C292, 0x0072C2C9), so a later call on an id replaces its name and both flags, an empty name and 0 flags
/// included; the other slots stay.
#[test]
fn set_championship_scoreboard_entry_0x00663380_a_later_set_replaces_the_slot_alone() {
    let mut world = World::default();
    run_status(&mut world, championship_entry_call(2, "kept", 1, 1)).unwrap();
    run_status(&mut world, championship_entry_call(3, "first", 1, 1)).unwrap();
    run_status(&mut world, championship_entry_call(3, "second", 0, 1)).unwrap();
    let board = &world.interface().championship_scoreboard;
    assert_eq!(
        (board[3].name.as_str(), board[3].flag, board[3].is_player),
        ("second", false, true)
    );
    assert_eq!(
        (board[2].name.as_str(), board[2].flag, board[2].is_player),
        ("kept", true, true)
    );
    run_status(&mut world, championship_entry_call(3, "", 0, 0)).unwrap();
    assert_eq!(world.interface().championship_scoreboard[3], BracketEntry::default());
    assert_eq!(championship_set(&world).len(), 1);
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380: a cell of another kind at any of the four pops fails the command (-639,
/// 0x006633FC: the `JZ` at 0x006633C8, the `JNZ` at 0x006633ED not taken, the `JZ`s at 0x00663420 and 0x0066343C) and
/// no slot is written, the cells before it of their kind or not.
#[test]
fn set_championship_scoreboard_entry_0x00663380_a_cell_of_another_kind_fails_at_each_of_the_four() {
    let mut world = World::default();
    for bad in 0..4 {
        let wrongs = if bad == 1 {
            [int(7), Op::Const(Value::Float(2.0))]
        } else {
            [s("x"), Op::Const(Value::Float(2.0))]
        };
        for wrong in wrongs {
            let mut cells = [int(5), s("name"), int(1), int(1)];
            cells[bad] = wrong;
            assert!(run_status(&mut world, championship_call(cells)).is_err(), "cell {bad}");
        }
    }
    assert!(championship_set(&world).is_empty());
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380 answers a status alone (`XOR EAX,EAX` at 0x0066348B, no StackPush call):
/// the four cells are gone and what lay under them is left, for a slot written or an id dropped.
#[test]
fn set_championship_scoreboard_entry_0x00663380_pushes_nothing() {
    let mut world = World::default();
    for id in [6, 31] {
        let mut ops = vec![int(42)];
        ops.extend(championship_entry_call(id, "name", 1, 0));
        assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    }
    assert_eq!(championship_set(&world).len(), 1);
}

/// #356: ShowFloatyIcon (0x00662DB0) asks the layer for a creature's icon only; DisplayStatusMessage (0x006623E0) for the
/// status line; SignalDamage (0x00662310) for the arrow, damager first, only between two creatures.
#[test]
fn floaty_requests_queue_for_the_layer() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    let foe = world.add(
        crate::world::state::object::ObjectType::Creature,
        "foe",
        "",
        0,
        Vec3::ZERO,
    );
    let chest = world.add(
        crate::world::state::object::ObjectType::Placeable,
        "chest",
        "",
        0,
        Vec3::ZERO,
    );
    run(
        &mut world,
        vec![
            s("PlotGiver"),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SHOW_FLOATY_ICON,
                args: 2,
            },
            s("PlotGiver"),
            Op::Const(Value::Object(chest)),
            Op::Action {
                command: SHOW_FLOATY_ICON,
                args: 2,
            },
            int(255),
            s("Paused"),
            Op::Action {
                command: DISPLAY_STATUS_MESSAGE,
                args: 2,
            },
            Op::Const(Value::Object(hero)),
            Op::Const(Value::Object(foe)),
            Op::Action {
                command: SIGNAL_DAMAGE,
                args: 2,
            },
            Op::Const(Value::Object(hero)),
            Op::Const(Value::Object(chest)),
            Op::Action {
                command: SIGNAL_DAMAGE,
                args: 2,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        world.interface().floaties,
        [
            FloatyRequest::Icon {
                creature: hero,
                icon: "PlotGiver".into()
            },
            FloatyRequest::Status {
                text: "Paused".into(),
                colour: 255
            },
            FloatyRequest::Damage {
                damager: foe,
                target: hero
            },
        ]
    );
}

/// SetTrainingMode(nMode) run once on `world` (SETTRAININGMODE 0x006636F0 over `ForScript_SetTrainingMode` 0x00692E90),
/// with `scripts` for the events it delivers; what the run logged.
fn set_training<'a>(
    world: &'a mut World,
    mode: i32,
    scripts: Option<&'a mut dyn crate::scripting::events::Scripts>,
) -> Vec<String> {
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            int(mode),
            Op::Action {
                command: SET_TRAINING_MODE,
                args: 1,
            },
            Op::Retn,
        ],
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

/// `ForScript_SetTrainingMode` drops a session to 0 with `ShowTutorials` off (0x00692ED6) or above 32 (`JG` at 0x00692EDD):
/// nothing is begun and the game is not paused.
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

/// A session whose bit (1 << (session - 1)) is set in `CompletedTraining` is dropped (0x00692EDF-0x00692EF8); another's bit
/// does not drop it.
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

/// The session under way asked again changes nothing (`JZ` at 0x00692F00): no completed bit, the highlights and the step
/// waited for kept, the pause as it is.
#[test]
fn set_training_mode_0x00692e90_the_same_session_changes_nothing() {
    let mut world = training_world();
    set_training(&mut world, 3, None);
    world.interface_mut().gui_highlights[3] = Some(7);
    let waiting = crate::gui::tutorials::Waiting {
        step: 1,
        kind: 2,
        event: None,
    };
    world.interface_mut().tutorials.waiting = Some(waiting);
    assert!(world.set_paused(true));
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

/// Any change resets the step and the event waited for (0x00692F18-0x00692F28), a change to another session as the ending.
#[test]
fn set_training_mode_0x00692e90_a_change_resets_the_step_waited_for() {
    let mut world = training_world();
    set_training(&mut world, 3, None);
    let waiting = crate::gui::tutorials::Waiting {
        step: 1,
        kind: 2,
        event: Some(5),
    };
    world.interface_mut().tutorials.waiting = Some(waiting);
    set_training(&mut world, 1, None);
    assert_eq!(world.interface().tutorials.waiting, None);
    world.interface_mut().tutorials.waiting = Some(waiting);
    set_training(&mut world, 0, None);
    assert_eq!(world.interface().tutorials.waiting, None);
}

/// A change from a session under way OR-s its bit into `CompletedTraining` (0x00692F30-0x00692F57), whether the change is
/// to another session or the ending; a change from none marks nothing.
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

/// A session begun in explore or combat pauses the game (`SetPaused(1, 0)`, 0x00692F9B); in any other mode the pause is as
/// it was.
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
        let action = |command, args| Op::Action { command, args };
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

/// A session begun is kept (+0x88, 0x00692FD0) and EVENT_TYPE_TRAINING_BEGIN (0x423) with the session as int 0 is delivered at
/// once to the controlled creature's genev_tutorial (0x00693015-0x0069304D); with no creature controlled none is.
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

/// The ending clears the session and every GUI highlight (0x00693064, 0x0069307B); a change to another session leaves the
/// highlights as they are.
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

/// The ending in explore or combat unpauses (`SetPaused(0, 0)` at 0x00693140), the session cleared first (0x00693064) so the
/// training's refusal of an unpause (`World::set_paused`) does not keep its own pause.
#[test]
fn set_training_mode_0x00692e90_the_ending_unpauses_in_explore_or_combat() {
    for mode in [GameMode::Explore, GameMode::Combat] {
        let mut world = training_world();
        world.ask_and_take(mode, true);
        set_training(&mut world, 3, None);
        assert!(!world.set_paused(false), "the training refuses another's unpause");
        assert!(world.paused());
        set_training(&mut world, 0, None);
        assert!(!world.paused(), "{mode:?}");
    }
}

/// The ending in the full-screen GUI mode (3) forgets the pause the mode kept (+0x94, 0x006930E6) and touches neither the
/// pause itself nor character creation's kept pause; in explore the GUI mode's stays.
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

/// The ending in character creation (0xB) forgets the pause that mode kept (+0x85, 0x00693109) and touches neither the pause
/// itself nor the GUI mode's kept pause.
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

/// The ending in the party picker's mode (0xC) clears the pause the picker's scene kept as it was shown (`GUIPartyPicker`
/// +0xC0, 0x0069312F); in another mode it stays.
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

/// Saving is off while a session runs and on again once it ends (`PublishSavingEnabled` at 0x00693151 after each change).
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

/// SETTRAININGMODE (0x006636F0): a top cell that is no int fails the command (-639, `JNZ` at 0x0066370A), and no session
/// is set.
#[test]
fn set_training_mode_0x006636f0_fails_on_a_cell_that_is_no_int() {
    let mut world = World::default();
    world.interface_mut().tutorials.show = true;
    world.enter_mode(GameMode::Explore);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(Value::Float(3.0)),
            Op::Action {
                command: SET_TRAINING_MODE,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    assert!(machine.run(&script, &mut functions).is_err());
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
    let (_, stack) = run(
        &mut world,
        vec![
            int(3),
            Op::Action {
                command: SET_TRAINING_MODE,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert!(stack.is_empty());
    assert_eq!(world.interface().training_mode, 3);
    assert!(world.paused());
}

/// SETTRAININGMODE (0x006636F0): with no module (`GetModule` null, the jump at 0x00663726) the int is popped and nothing
/// else is done: no session, no pause, no completed bit.
#[test]
fn set_training_mode_0x006636f0_does_nothing_without_a_module() {
    let mut world = World::default();
    world.interface_mut().tutorials.show = true;
    world.enter_mode(GameMode::Explore);
    let module = world.module();
    world.destroy(module);
    let (_, stack) = run(
        &mut world,
        vec![
            int(3),
            Op::Action {
                command: SET_TRAINING_MODE,
                args: 1,
            },
            Op::Retn,
        ],
    );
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
    let (_, stack) = run(
        &mut world,
        vec![
            int(1),
            Op::Action {
                command: SET_TRAINING_MODE,
                args: 1,
            },
            int(9),
            Op::Retn,
        ],
    );
    assert_eq!(world.interface().training_mode, 0);
    assert!(matches!(stack.as_slice(), [Value::Int(9)]));
}

/// The scoreboards, the training step and the highlights are the exe's: a bracket id past its slots is dropped (unsigned),
/// a training step waits for its event until a step or mode change, and a highlight is never turned off by itself
/// (0x00663380, 0x006634B0, 0x00663760, 0x00663D30). Arguments are pushed last first, as the compiler does.
#[test]
fn bracket_ids_are_bounded_and_a_training_step_clears_the_highlights() {
    let mut w = World::default();
    let bracket = |id: i32, name: &str, command: u16| {
        vec![
            int(0),
            int(1),
            s(name),
            int(id),
            Op::Action { command, args: 4 },
            Op::Retn,
        ]
    };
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
    run(
        &mut w,
        vec![
            int(7),
            int(3),
            Op::Action {
                command: HIGHLIGHT_GUI_ELEMENT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    // Past the array's 0x20 slots (0x00613B40), the setter (0x0060EA60) writes nothing.
    let past = i32::try_from(crate::gui::GUI_HIGHLIGHTS).expect("a small count");
    run(
        &mut w,
        vec![
            int(1),
            int(past),
            Op::Action {
                command: HIGHLIGHT_GUI_ELEMENT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    assert_eq!(w.interface().gui_highlights[3], Some(7));
    assert_eq!(w.interface().gui_highlights.iter().filter(|h| h.is_some()).count(), 1);
    run(
        &mut w,
        vec![
            int(0),
            int(1050),
            int(2),
            Op::Action {
                command: BEGIN_TRAINING_STEP,
                args: 3,
            },
            Op::Retn,
        ],
    );
    assert!(w.interface().gui_highlights.iter().all(Option::is_none));
    assert_eq!(w.interface().tutorials.send_event(2, 1050, None), Some(2));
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
            Op::Action {
                command: SET_ATMOSPHERE,
                args: 2,
            },
            Op::Const(Value::Float(0.5)),
            int(8),
            Op::Action {
                command: SET_ATMOSPHERE,
                args: 2,
            },
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Float(0.5)),
            Op::Const(Value::Float(1.0)),
            int(20),
            Op::Action {
                command: SET_ATMOSPHERE_RGB,
                args: 4,
            },
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Float(0.5)),
            Op::Const(Value::Float(1.0)),
            int(22),
            Op::Action {
                command: SET_ATMOSPHERE_RGB,
                args: 4,
            },
            Op::Action {
                command: RESET_ATMOSPHERE,
                args: 0,
            },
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
            Op::Action {
                command: SET_ATMOSPHERE,
                args: 2,
            },
            Op::Retn,
        ]
    };
    for bad in [8, 20, 30, -1] {
        let script = Arc::new(Script::assemble("test", set(bad)));
        let mut machine = Machine::default();
        assert!(
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                .is_err(),
            "parameter {bad}"
        );
    }
    run(&mut w, set(3));
    assert_eq!(w.interface().atmosphere.len(), 1);
    run(
        &mut w,
        vec![
            Op::Action {
                command: RESET_ATMOSPHERE,
                args: 0,
            },
            Op::Retn,
        ],
    );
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
            Op::Action {
                command: REQUEST_TARGET,
                args: 6,
            },
            Op::Retn,
        ]
    };
    world.enter_mode(GameMode::Explore);
    run(&mut world, ops());
    let asked = world.interface_mut().target_request.take().expect("a request");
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
    world.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
    run(&mut world, ops());
    assert!(world.interface().target_request.is_none());
}

/// A party's max level as `CCParty::CCParty` (0x0063B76E-0x0063B801) works it out and GetMaxLevel answers it: the rows of the
/// experience table (0xA4) are walked from index 0 while each XP cell is read and at most the properties table's (0x62)
/// row 19 Max; the last index passed is the answer. `xp` gives each row's XP (none: the cell unread), `cap` the Max cell.
fn max_level(xp: &'static [Option<i32>], cap: Option<f32>) -> Vec<Value> {
    max_level_after(
        xp,
        cap,
        vec![Op::Action {
            command: GET_MAX_LEVEL,
            args: 0,
        }],
    )
}

/// The ops run (then `Retn`) over the same tables as [`max_level`]: the stack left.
fn max_level_after(xp: &'static [Option<i32>], cap: Option<f32>, mut ops: Vec<Op>) -> Vec<Value> {
    // Row ids are the indices plus 10, so an index is not taken for an id.
    let ids: Vec<i32> = (10..10 + xp.len() as i32).collect();
    let mut tables = crate::test_support::TableRows::default().ids(0xA4, &ids);
    for (row, cell) in ids.iter().zip(xp) {
        if let Some(value) = cell {
            tables = tables.int(0xA4, "XP", *row, *value);
        }
    }
    if let Some(cap) = cap {
        tables = tables.float(0x62, "Max", 19, cap);
    }
    let mut world = World::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(&tables);
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// 0x0063B7C3-0x0063B801: the last row index whose XP is at most the cap; the walk stops at the first row above it (`JG`
/// at 0x0063B7F2) or whose cell is unread (`JZ` at 0x0063B7DD), so a later row under the cap is not reached.
#[test]
fn ccparty_0x0063a3c0_max_level_is_the_last_row_index_under_the_cap() {
    assert_eq!(
        max_level(&[Some(0), Some(100), Some(300), Some(400)], Some(300.0)),
        [Value::Int(2)]
    );
    assert_eq!(
        max_level(&[Some(0), Some(100), Some(500), Some(200)], Some(300.0)),
        [Value::Int(1)]
    );
    assert_eq!(max_level(&[Some(0), None, Some(200)], Some(300.0)), [Value::Int(0)]);
}

/// `ScriptCommand::GETMAXLEVEL` 0x00662F00 pops nothing and pushes one int (StackPushInteger at 0x00662F1F) over the cells
/// already there.
#[test]
fn getmaxlevel_0x00662f00_pops_nothing_and_pushes_one_int() {
    let stack = max_level_after(
        &[Some(0), Some(100)],
        Some(300.0),
        vec![
            int(7),
            s("x"),
            Op::Action {
                command: GET_MAX_LEVEL,
                args: 0,
            },
        ],
    );
    assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("x")), Value::Int(1)]);
}

/// 0x00662F12 reads the party's stored +0xC4 at each call: two calls in a row answer the same level.
#[test]
fn getmaxlevel_0x00662f00_answers_the_same_level_each_call() {
    let call = || Op::Action {
        command: GET_MAX_LEVEL,
        args: 0,
    };
    let stack = max_level_after(&[Some(0), Some(100), Some(200)], Some(250.0), vec![call(), call()]);
    assert_eq!(stack, [Value::Int(2), Value::Int(2)]);
}

/// The max level stays the constructor's 0 (+0xC4 at 0x0063A4D8) where the Max cell is unread (`JZ` at 0x0063B7AD) or the
/// first row is already above the cap.
#[test]
fn ccparty_0x0063a3c0_max_level_is_0_without_a_cap_or_a_row_under_it() {
    assert_eq!(max_level(&[Some(0), Some(100)], None), [Value::Int(0)]);
    assert_eq!(max_level(&[Some(500), Some(600)], Some(300.0)), [Value::Int(0)]);
    // No rows (`JLE` at 0x0063B7C1).
    assert_eq!(max_level(&[], Some(300.0)), [Value::Int(0)]);
    // The cap is truncated to an int (`_ftol2_sse` at 0x0063B7E6): 300.9 passes 300 and stops at 301.
    assert_eq!(
        max_level(&[Some(0), Some(300), Some(301)], Some(300.9)),
        [Value::Int(1)]
    );
}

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
            vec![
                int(by),
                int(id),
                Op::Action {
                    command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
                    args: 2,
                },
                Op::Retn,
            ],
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
    ask(vec![
        int(7),
        Op::Action {
            command: UNLOCK_ACHIEVEMENT_BY_ID,
            args: 1,
        },
        Op::Retn,
    ]);
    ask(vec![
        s("ACH_B"),
        Op::Action {
            command: UNLOCK_ACHIEVEMENT,
            args: 1,
        },
        Op::Retn,
    ]);
    ask(vec![
        s("NOT_A_RECORD"),
        Op::Action {
            command: UNLOCK_ACHIEVEMENT,
            args: 1,
        },
        Op::Retn,
    ]);
    ask(vec![
        int(9),
        Op::Action {
            command: UNLOCK_ACHIEVEMENT_BY_ID,
            args: 1,
        },
        Op::Retn,
    ]);
    let mut by_name = |n: &str| {
        ask(vec![
            s(n),
            Op::Action {
                command: GET_HAS_ACHIEVEMENT,
                args: 1,
            },
            Op::Retn,
        ])
    };
    assert_eq!(by_name("ACH_A"), [Value::Int(1)], "unlocked by id, had by name");
    assert_eq!(by_name("NOT_A_RECORD"), [Value::Int(0)]);
    let mut by_id = |id| {
        ask(vec![
            int(id),
            Op::Action {
                command: GET_HAS_ACHIEVEMENT_BY_ID,
                args: 1,
            },
            Op::Retn,
        ])
    };
    assert_eq!(by_id(8), [Value::Int(1)], "unlocked by name, had by id");
    assert_eq!(by_id(9), [Value::Int(0)], "a row with no name has no record");
}

/// The achievements table of the `UnlockAchievementByIndex` (0x0047DAC0) tests: row 7 named `ACH_A`, row 9 with an empty
/// name, no row 8; so the records run from 0 to 9, 8 the default one (no name) and none past 9. `UnlockedAt` is empty (1).
fn achievement_rows() -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .text(super::script_commands::ACHIEVEMENTS, "AchievementID", 7, "ACH_A")
        .text(super::script_commands::ACHIEVEMENTS, "AchievementID", 9, "")
        .ids(super::script_commands::ACHIEVEMENTS, &[7, 9])
}

/// Runs one command with its arguments over the achievements table above; the stack it leaves.
fn achievement_command(world: &mut World, command: u16, args: Vec<Op>) -> Vec<Value> {
    let rows = achievement_rows();
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(&rows);
    let n = args.len() as u8;
    let mut ops: Vec<Op> = args.into_iter().rev().collect();
    ops.push(Op::Action { command, args: n });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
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
    let rows = named_achievements();
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(&rows);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            s(name),
            Op::Action {
                command: UNLOCK_ACHIEVEMENT,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// An empty name unlocks nothing (`UnlockAchievementByName` 0x0047D7C0 returns at once on a length of 0, 0x0047D7F9), even
/// with a row of the table whose name is empty.
#[test]
fn unlock_achievement_by_an_empty_name_unlocks_nothing() {
    let mut world = World::default();
    unlock_by_name(&mut world, "");
    assert!(world.interface().achievements.is_empty());
    assert!(world.interface().achievement_names.is_empty());
}

/// A name no record has unlocks nothing (the records' walk ends at 0x0047D837 and returns).
#[test]
fn unlock_achievement_by_a_name_no_record_has_unlocks_nothing() {
    let mut world = World::default();
    unlock_by_name(&mut world, "ACH_NONE");
    assert!(world.interface().achievements.is_empty());
    assert!(world.interface().achievement_names.is_empty());
}

/// A record's name unlocks that record (+0x10C set at 0x0047D912): its id and its name are both had.
#[test]
fn unlock_achievement_by_name_unlocks_its_record() {
    let mut world = World::default();
    unlock_by_name(&mut world, "ACH_A");
    assert_eq!(world.interface().achievements.iter().copied().collect::<Vec<_>>(), [3]);
    assert!(world.interface().achievement_names.contains("ACH_A"));
}

/// The name is compared exactly (`std::operator==` 0x004C0DE0 at 0x0047D872): another case is no record.
#[test]
fn unlock_achievement_by_name_compares_case() {
    let mut world = World::default();
    unlock_by_name(&mut world, "ach_a");
    assert!(world.interface().achievements.is_empty());
    assert!(world.interface().achievement_names.is_empty());
}

/// Of two records with the same name, the smaller id is unlocked whatever the rows' order: the records are walked from
/// index 0 up (0x0047D80C..0x0047D884), each at its row's id, and the first match ends the walk.
#[test]
fn unlock_achievement_by_a_shared_name_unlocks_the_smallest_id() {
    let mut world = World::default();
    unlock_by_name(&mut world, "DUP");
    assert_eq!(world.interface().achievements.iter().copied().collect::<Vec<_>>(), [5]);
}

/// A record already unlocked is left as it is (0x0047D8C4: +0x10C set returns at once): unlocking it again unlocks no other.
#[test]
fn unlock_achievement_by_name_twice_changes_nothing() {
    let mut world = World::default();
    unlock_by_name(&mut world, "DUP");
    unlock_by_name(&mut world, "DUP");
    assert_eq!(world.interface().achievements.iter().copied().collect::<Vec<_>>(), [5]);
    assert_eq!(world.interface().achievement_names.len(), 1);
}

/// UnlockAchievement answers the script nothing: its handler drops the result (CALL 0x0047D7C0 at 0x00651C72, then
/// 0x00651CB5), found or not.
#[test]
fn unlock_achievement_pushes_nothing() {
    let mut world = World::default();
    assert!(unlock_by_name(&mut world, "ACH_A").is_empty());
    assert!(unlock_by_name(&mut world, "ACH_A").is_empty());
    assert!(unlock_by_name(&mut world, "ACH_NONE").is_empty());
}

/// `OnlineFeatures::HasAchievementByName` (0x0047A610) over [`named_achievements`].
fn has_by_name(world: &World, name: &str) -> bool {
    world
        .interface()
        .has_achievement_by_name(Some(&named_achievements()), name)
}

/// A record whose name is the string answers its unlocked byte (+0x10C, 0x0047A6D4): unlocked, true.
#[test]
fn has_achievement_by_name_answers_an_unlocked_record_true() {
    let mut world = World::default();
    unlock_by_name(&mut world, "ACH_A");
    assert!(has_by_name(&world, "ACH_A"));
}

/// A record whose name is the string and which is still locked answers false (its +0x10C is 0).
#[test]
fn has_achievement_by_name_answers_a_locked_record_false() {
    let world = World::default();
    assert!(!has_by_name(&world, "ACH_A"));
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

/// The name is compared exactly (`std::operator==` 0x004C0DE0 at 0x0047A68A): another case, or a prefix, is no record.
#[test]
fn has_achievement_by_name_compares_exactly() {
    let mut world = World::default();
    unlock_by_name(&mut world, "ACH_A");
    assert!(!has_by_name(&world, "ach_a"));
    assert!(!has_by_name(&world, "ACH"));
    assert!(!has_by_name(&world, "ACH_A "));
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
        let rows = named_achievements();
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.tables = Some(&rows);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(name),
                Op::Action {
                    command: GET_HAS_ACHIEVEMENT,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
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
            Op::Action {
                command: SHOW_SPEC_UNLOCKED_NOTIFICATION,
                args: 1,
            },
            int(99),
            Op::Action {
                command: SHOW_SPEC_UNLOCKED_NOTIFICATION,
                args: 1,
            },
            s("img"),
            s("Orzammar"),
            Op::Action {
                command: SHOW_AREA_UNLOCKED_NOTIFICATION,
                args: 2,
            },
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
    use super::panels::approval::{ALERT_AREA_UNLOCKED, ALERT_SPEC_UNLOCKED};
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
        let mut ops = pushed;
        ops.push(Op::Action {
            command: SHOW_SPEC_UNLOCKED_NOTIFICATION,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(&mut world);
        assert!(machine.run(&script, &mut functions).is_err());
        assert!(
            world.told::<crate::gui::AlertRequest>().is_empty(),
            "{:?}",
            world.told::<crate::gui::AlertRequest>()
        );
    }
}

/// ShowAreaUnlockedNotification run over the given cells with `args` arguments: the result and the alerts queued.
fn show_area_unlocked(world: &mut World, pushed: Vec<Op>, args: u8) -> (Result<(), String>, Vec<Value>) {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: SHOW_AREA_UNLOCKED_NOTIFICATION,
        args,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    let result = machine.run(&script, &mut functions).map_err(|e| format!("{e:?}"));
    (result, machine.stack().to_vec())
}

/// ShowAreaUnlockedNotification (0x00663BD0): a name cell that is no string, or an empty stack, fails StackPopString (`JNZ`
/// at 0x00663C2E not taken): -639, the script fails and no notification is queued.
#[test]
fn show_area_unlocked_notification_fails_on_a_name_that_is_no_string() {
    for (pushed, args) in [(vec![s("img"), int(5)], 2), (vec![int(5)], 1), (vec![], 2)] {
        let mut world = World::default();
        let (result, _) = show_area_unlocked(&mut world, pushed, args);
        assert!(result.is_err());
        assert!(
            world.told::<crate::gui::AlertRequest>().is_empty(),
            "{:?}",
            world.told::<crate::gui::AlertRequest>()
        );
    }
}

/// ShowAreaUnlockedNotification (0x00663BD0): with two arguments an image cell that is no string fails the command too
/// (`JZ` at 0x00663C6E to 0x00663C30), before any notification.
#[test]
fn show_area_unlocked_notification_fails_on_an_image_that_is_no_string() {
    let mut world = World::default();
    let (result, _) = show_area_unlocked(&mut world, vec![int(3), s("Orzammar")], 2);
    assert!(result.is_err());
    assert!(
        world.told::<crate::gui::AlertRequest>().is_empty(),
        "{:?}",
        world.told::<crate::gui::AlertRequest>()
    );
}

/// ShowAreaUnlockedNotification (0x00663BD0): a call of one argument pops no image (`CMP argc,1 / JLE` at 0x00663C55): the
/// notification has the name and an empty icon, and the cell under the name stays.
#[test]
fn show_area_unlocked_notification_of_one_argument_has_an_empty_image() {
    use crate::gui::AlertRequest::UberNotification;
    let mut world = World::default();
    let (result, stack) = show_area_unlocked(&mut world, vec![s("under"), s("Orzammar")], 1);
    result.unwrap();
    assert_eq!(stack, [Value::String(Arc::from("under"))]);
    let kind = super::panels::approval::ALERT_AREA_UNLOCKED;
    assert!(
        matches!(
            world.told::<crate::gui::AlertRequest>().as_slice(),
            [UberNotification { kind: k, text, icon }] if *k == kind && text == "Orzammar" && icon.is_empty()
        ),
        "{:?}",
        world.told::<crate::gui::AlertRequest>()
    );
}

/// ShowAreaUnlockedNotification (0x00663BD0): the first string popped (0x00663C27) is the notification's text and the second
/// (0x00663C67) its icon, as given, in a type 10 notification (`PUSH 0xa` at 0x006293B2 of 0x00629360, called at 0x00663C8B).
#[test]
fn show_area_unlocked_notification_queues_the_name_and_the_image_as_type_10() {
    use crate::gui::AlertRequest::UberNotification;
    let mut world = World::default();
    let (result, _) = show_area_unlocked(&mut world, vec![s("img"), s("Orzammar")], 2);
    result.unwrap();
    let kind = super::panels::approval::ALERT_AREA_UNLOCKED;
    assert!(
        matches!(
            world.told::<crate::gui::AlertRequest>().as_slice(),
            [UberNotification { kind: k, text, icon }] if *k == kind && text == "Orzammar" && icon == "img"
        ),
        "{:?}",
        world.told::<crate::gui::AlertRequest>()
    );
}

/// ShowAreaUnlockedNotification (0x00663BD0) answers 0 (`XOR EAX,EAX` at 0x00663CAE) and pushes nothing: with both strings
/// popped the cell under them is all that is left.
#[test]
fn show_area_unlocked_notification_pushes_nothing() {
    let mut world = World::default();
    let (result, stack) = show_area_unlocked(&mut world, vec![int(7), s("img"), s("Orzammar")], 2);
    result.unwrap();
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(world.told::<crate::gui::AlertRequest>().len(), 1);
}

/// SetGameCompletionPercentage run over the given cells with one argument: the result and the stack left.
fn set_completion(world: &mut World, pushed: Vec<Op>) -> (Result<(), String>, Vec<Value>) {
    let mut ops = pushed;
    ops.push(Op::Action {
        command: SET_GAME_COMPLETION_PERCENTAGE,
        args: 1,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    let result = machine.run(&script, &mut functions).map_err(|e| format!("{e:?}"));
    (result, machine.stack().to_vec())
}

fn float(x: f32) -> Op {
    Op::Const(Value::Float(x))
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

/// SetGameCompletionPercentage (0x00663CD0 over 0x0073BF80): a value between 0 and 100 is stored as given.
#[test]
fn set_game_completion_percentage_keeps_a_value_inside_0_to_100() {
    let mut world = World::default();
    for x in [0.5, 42.25, 99.75] {
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion, x);
    }
}

/// ForScript_SetGameCompletionPercentage (0x0073BF80): 0 or less (`TEST AH,0x41` at 0x0073BF8A and 0x0073BFB2) is stored
/// as the FLDZ's +0.0 (0x0073BF80): -0.0 too, so the record's percentage never reads "-0".
#[test]
fn set_game_completion_percentage_stores_positive_0_for_0_or_less() {
    let mut world = World::default();
    for x in [0.0, -0.0, -5.0, f32::NEG_INFINITY] {
        world.interface_mut().completion = 30.0;
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion.to_bits(), 0.0f32.to_bits(), "{x}");
        assert_eq!(world.interface().completion.to_string(), "0");
    }
}

/// ForScript_SetGameCompletionPercentage (0x0073BF80): a NaN compares unordered (C0 and C3 set), so `TEST AH,0x41` at
/// 0x0073BF8A takes it as not above 0 and +0.0 is stored.
#[test]
fn set_game_completion_percentage_stores_positive_0_for_nan() {
    let mut world = World::default();
    for x in [f32::NAN, -f32::NAN] {
        world.interface_mut().completion = 30.0;
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion.to_bits(), 0.0f32.to_bits());
    }
}

/// ForScript_SetGameCompletionPercentage (0x0073BF80): each call replaces the percentage (slot +0x54 at 0x0073BFE4),
/// down as well as up.
#[test]
fn set_game_completion_percentage_replaces_the_value_before() {
    let mut world = World::default();
    for (x, stored) in [(80.0, 80.0), (20.0, 20.0), (150.0, 100.0), (-1.0, 0.0), (55.5, 55.5)] {
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion, stored, "{x}");
    }
}

/// ForScript_SetGameCompletionPercentage (0x0073BF80): 100 or more is stored as 100 (`JP` at 0x0073BFAC, the constant
/// at 0x00AE752C).
#[test]
fn set_game_completion_percentage_stores_100_for_100_or_more() {
    let mut world = World::default();
    for x in [100.0, 100.5, 1e9, f32::INFINITY] {
        set_completion(&mut world, vec![float(x)]).0.unwrap();
        assert_eq!(world.interface().completion, 100.0, "{x}");
    }
}

/// SetGameCompletionPercentage (0x00663CD0) answers 0 (`XOR EAX,EAX` at 0x00663D1D) and pushes nothing: the cell under the
/// float is all that is left.
#[test]
fn set_game_completion_percentage_pushes_nothing() {
    let mut world = World::default();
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
        vec![
            int(7),
            int(3),
            Op::Action {
                command: SHOW_SPEC_UNLOCKED_NOTIFICATION,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::Int(7)]);
    let kind = super::panels::approval::ALERT_SPEC_UNLOCKED;
    assert!(
        matches!(
            world.told::<crate::gui::AlertRequest>().as_slice(),
            [UberNotification { kind: k, text, icon }] if *k == kind && text.is_empty() && icon.is_empty()
        ),
        "{:?}",
        world.told::<crate::gui::AlertRequest>()
    );
}

/// A lost ability leaves the CURRENT bar only (`RemoveQuickslotsFor` 0x0062BFA0 walks the bar +0x1B0 names), and no other
/// ability's slot.
#[test]
fn a_lost_ability_is_emptied_from_the_current_quickbar_only() {
    use super::quickbar::remove_quickslots_for;
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "h", "h", area, Vec3::ZERO);
    let bar = world.interface_mut().quickbars.entry(hero).or_default();
    bar.current = 1;
    for key in [(1, 0), (1, 5), (0, 3)] {
        bar.slots.insert(key, QuickSlot::ability(300));
    }
    bar.slots.insert((1, 9), QuickSlot::ability(301));
    remove_quickslots_for(&mut world, hero, 300, None);
    let held: Vec<_> = {
        let mut k: Vec<_> = world.interface().quickbars[&hero].slots.keys().copied().collect();
        k.sort_unstable();
        k
    };
    assert_eq!(held, [(0, 3), (1, 9)]);
}

/// A second LoadCutscene while a cut plays waits on the controller's stack (GameModeCutscene's `IsFinished` 0x006922D0 holds
/// the take), and the first cut's end takes it straight: cutscene to cutscene, one event 60 (5, 5), the world held through,
/// and no explore between, so explore's enter (its auto level-up, 0x0070E966) does not run. That is also how a cut the first
/// one's end script loads follows it (`GameModeCutscene::Leave` 0x00692450 runs the script before the take).
#[test]
fn a_second_cut_waits_for_the_first_and_follows_it_with_no_explore_between() {
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.load_cutscene("first".into(), Vec::new());
    world.tick(world.clock().now); // the controller's update takes it (0x00641F9A)
    assert_eq!(
        world
            .conversation_state_mut()
            .cutscene_mode
            .take_request()
            .map(|r| r.name),
        Some("first".to_owned())
    );
    told(&mut world);
    world.interface_mut().auto_level_requests.clear();
    world.load_cutscene("second".into(), Vec::new());
    world.tick(world.clock().now);
    assert!(
        world.conversation_state().cutscene_mode.request().is_none(),
        "the first plays on"
    );
    assert!(told(&mut world).is_empty());
    world.leave_cutscene();
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("second")
    );
    assert_eq!(
        told(&mut world),
        [(change, GameMode::Cutscene, vec![GameMode::Cutscene])]
    );
    assert!(world.world_held());
    assert!(world.interface().auto_level_requests.is_empty());
}

/// PlayMovie (0x0065ECB0) pops its name with StackPopResource (0x0065ECFB): a top cell that is no resource (a string's tag
/// 5, an int, an empty stack) fails the command at the `JNZ` 0x0065ED02 with -639, before any movie is queued or mode asked for.
#[test]
fn play_movie_0x0065ecb0_fails_for_a_cell_that_is_no_resource() {
    for cells in [vec![Value::String("intro".into())], vec![Value::Int(1)], vec![]] {
        let mut world = World::default();
        world.ask_and_take(GameMode::Combat, false);
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(&mut world);
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: PLAY_MOVIE,
            args: 1,
        });
        ops.push(Op::Retn);
        assert!(
            machine
                .run(&Arc::new(Script::assemble("test", ops)), &mut functions)
                .is_err()
        );
        assert!(world.interface().movies.is_empty());
        assert!(!world.game_mode_controller().request_waiting());
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    }
}

/// The movie mode (GameModeMovie, vftable 0x00B11604: slots 10 and 12 false, 11 `IsFinished` 0x006DC3A0) takes no request
/// while its queue plays; its end (`Finish` 0x006DC040) is the controller's take, the stack first, then the base slot, not
/// the mode it was entered from. It holds no world clock (its Enter 0x006DBDA0 calls no `SetWorldClocksStopped`): the
/// world's time runs on through it, only its pass is skipped. PlayMovie asks for it whatever the name (0x006DC6CE).
#[test]
fn a_movie_holds_no_clock_waits_out_requests_and_ends_into_the_stack_then_the_base() {
    let mut world = World::default();
    let change = crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Combat, false);
    world.enter_gui_mode(false);
    let play = |name: &str| {
        vec![
            Op::Const(Value::Resource(name.into())),
            Op::Action {
                command: PLAY_MOVIE,
                args: 1,
            },
            Op::Retn,
        ]
    };
    run(&mut world, play(""));
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "filed, not switched (0x006DC6D0)"
    );
    world.tick(world.clock().now); // the open screen is interruptible: the controller's update takes it (0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    assert!(world.interface().movies.is_empty(), "an empty name queues nothing");
    told(&mut world);
    world.tick(10.0);
    world.tick(15.0);
    assert_eq!(world.clock().now, 15.0, "the world's clock runs through a movie");
    assert!(world.update_held(world.module()), "but its pass is skipped");
    world.ask_and_take(GameMode::Pregame, false);
    world.ask_and_take(GameMode::Explore, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    world.leave_movie();
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![GameMode::Movie])]);
    // With nothing on the stack, the base slot (explore, asked meanwhile), not the screen the movie came from.
    world.ask_and_take(GameMode::Movie, false);
    told(&mut world);
    world.leave_movie();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
}

/// The dialogue mode's leave (`GameModeDialog::Leave` 0x006910D0) zeroes the box walkers are kept out of, so nothing is inside
/// it, and answers each walker kept (the vector at +0x2F4, which only the destructor clears) for its wait's timer to be set to 0:
/// the walker is held for a conversation's length (state 4, timer 0x7FFFFFFF, `KeepWalkerOutOfConversation` 0x007A3B90) and lets
/// go at the leave, its wait running out into a search of its way again.
#[test]
fn the_leave_lets_the_kept_walkers_go_and_empties_the_box() {
    use crate::ai::in_way::Blocked;
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Dialog, true);
    world
        .conversation_state_mut()
        .keep_out
        .around(Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 0.0));
    assert!(
        world
            .conversation_state()
            .keep_out
            .is_point_in_bounds(Vec2::new(2.0, 1.0))
            && world
                .conversation_state()
                .keep_out
                .is_point_in_bounds(Vec2::new(-0.9, 2.9))
    );
    assert!(
        !world
            .conversation_state()
            .keep_out
            .is_point_in_bounds(Vec2::new(-1.1, 1.0)),
        "a metre wider on each side and no more"
    );
    let mut walker = Blocked::Clear;
    assert!(world.conversation_state_mut().keep_out.keep_walker_out_of_conversation(
        true,
        Some(walker.state()),
        7,
        Vec2::new(-3.0, 1.0),
        Vec2::new(1.0, 0.0),
        1.5
    ));
    walker.keep();
    assert_eq!(walker, Blocked::Waiting(i32::MAX));
    world.leave_dialogue();
    assert!(
        !world
            .conversation_state()
            .keep_out
            .is_point_in_bounds(Vec2::new(2.0, 1.0)),
        "the box is gone with the mode"
    );
    let released = world.take_released_walkers();
    assert_eq!(released, [7]);
    assert!(world.take_released_walkers().is_empty());
    walker.release();
    assert_eq!(walker, Blocked::Waiting(0));
    // The wait's clock then runs it out: a search of its way again (state 2).
    assert!(!walker.tick(16));
    assert_eq!(walker, Blocked::Repath);
}

/// The vector is the mode's own and no leave empties it: a later conversation's leave answers a walker kept in an earlier one
/// too, and sets the timer of what it waits for at that leave (0x006910D0's loop, no clear in any `GameModeDialog` function but the
/// destructor).
#[test]
fn a_later_leave_answers_the_walkers_of_an_earlier_conversation() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    for _ in 0..2 {
        world.ask_and_take(GameMode::Dialog, true);
        world
            .conversation_state_mut()
            .keep_out
            .around(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        world.conversation_state_mut().keep_out.kept.insert(9);
        world.leave_dialogue();
        assert_eq!(world.take_released_walkers(), [9]);
    }
}

/// `GameModeCharGen::IsInterruptible` (0x00719260, the CMP at 0x00719262): character creation takes a request filed on the
/// stack while its finished byte is clear, and not once it is finished, which `IsFinished` (0x00719250) takes instead. The byte is
/// set by `SetFinished` (0x00719290) and cleared by each enter (0x0071956A).
#[test]
fn game_mode_chargen_is_interruptible_lets_the_controller_take_a_request() {
    let mut world = World::default();
    world.ask_and_take(GameMode::CharGen, true);
    assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
    assert!(
        !world.interface().chargen.finished,
        "the enter clears the finished byte"
    );
    world.set_game_mode(GameMode::Movie, false);
    assert!(world.takes_request_now(), "interruptible with a request on the stack");
    world.game_mode_controller_mut().clear_requests();
    assert!(!world.takes_request_now(), "interruptible but nothing waits");

    // `SetFinished` (0x00719290) sets the byte: `SETZ` answers false from then on.
    assert!(world.interface().chargen.is_interruptible());
    assert!(world.finish_chargen(true));
    assert!(
        !world.interface().chargen.is_interruptible(),
        "finished: not interruptible"
    );
    // A finished mode takes nothing as interruptible; slot 11 alone takes it.
    assert!(!GameMode::CharGen.take_request(false, world.interface().chargen.is_interruptible(), true));
    // The enter clears the byte again (0x0071956A), so the mode is interruptible again.
    world.ask_and_take(GameMode::CharGen, true);
    assert!(
        world.interface().chargen.is_interruptible(),
        "entered again: interruptible"
    );
}

/// `GameModeCharGen::IsFinished` (0x00719250, `MOV AL, [ECX + 0x86]`) answers the mode's finished byte as it is: clear after the
/// enter (0x0071956A), so the take's gate (`TakeRequest` 0x00640C60, slot 11 at 0x00640C92) does not take a request on its word;
/// set by `SetFinished` (0x00719290, through the full screen's finish), so the gate takes it, with or without a request on the
/// stack, though the mode is no longer interruptible.
#[test]
fn game_mode_chargen_is_finished_answers_the_finished_byte() {
    let mut world = World::default();
    world.ask_and_take(GameMode::CharGen, true);
    assert!(!world.interface().chargen.finished);
    assert!(!world.takes_request_now(), "not finished, nothing on the stack");

    assert!(world.finish_chargen(true));
    assert!(world.interface().chargen.finished);
    assert!(!world.interface().chargen.is_interruptible());
    assert!(world.takes_request_now(), "finished: taken with nothing on the stack");
    world.set_game_mode(GameMode::Movie, false);
    assert!(world.takes_request_now(), "finished: taken with a request on the stack");
    world.tick(0.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Movie,
        "the stack's request is taken first"
    );
}

/// `GameModeLoading::IsInterruptible` (0x006C58C0, `MOV AL, [ECX+0x148]`) is the loading mode's slot 12, which the take's gate
/// (`TakeRequest` 0x00640C60, 0x00640CAE and 0x00640CC1) asks of a mode not finished: with the byte set, a request waiting on
/// the stack is taken during the load; with it clear, the request waits. With the stack empty the base slot still waits.
#[test]
fn game_mode_loading_is_interruptible_lets_the_take_have_a_stacked_request() {
    /// Fixture: a load's request kind.
    const FIXTURE_KIND: i32 = 7;
    let mut world = World::default();
    world.begin_loading(FIXTURE_KIND);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(!world.interface().loading.is_finished());

    world.set_game_mode(GameMode::Movie, false);
    assert!(!world.game_mode_controller().requests().is_empty());
    assert!(!world.takes_request_now(), "the byte clear: the request waits");

    world.interface_mut().loading.interruptible = true;
    assert!(world.takes_request_now(), "interruptible with a request on the stack");
    assert!(
        !world.takes_base_request_now(),
        "interruptible alone does not take the base slot"
    );

    world.game_mode_controller_mut().clear_requests();
    assert!(!world.takes_request_now(), "interruptible but nothing waits");
}

/// `GameModeLoading::Enter` (0x006C5950) clears the interruptible byte (+0x148, the store at 0x006C5966).
#[test]
fn game_mode_loading_enter_clears_the_interruptible_byte() {
    let mut world = World::default();
    world.interface_mut().loading.interruptible = true;
    world.ask_and_take(GameMode::Loading, true);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(!world.interface().loading.interruptible);
}

/// `DisplayFloatyMessage` (0x00662180) through its message's constructor (0x0064F5D0): the floaty request the script's
/// call yields, the one message the layer takes.
fn floaty_message(world: &mut World, args: &[Value]) -> crate::gui::FloatyRequest {
    let hero = world.hero();
    world.interface_mut().floaties.clear();
    crate::game::combat::tests::call(world, hero, DISPLAY_FLOATY_MESSAGE, args);
    assert_eq!(world.interface().floaties.len(), 1, "one message per call");
    world.interface_mut().floaties.pop().unwrap()
}

fn floaty_args(object: u32, text: &str, style: i32, colour: i32, duration: f32) -> [Value; 5] {
    [
        Value::Object(object),
        Value::String(Arc::from(text)),
        Value::Int(style),
        Value::Int(colour),
        Value::Float(duration),
    ]
}

/// 0x0064F617 stores the object as given (+0x4): a placeable's id as well as a creature's.
#[test]
fn display_floaty_message_names_the_object_given() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let chest = world.add(ObjectType::Placeable, "chest", "", 0, Vec3::ZERO);
    let foe = world.add(ObjectType::Creature, "foe", "", 0, Vec3::ZERO);
    for o in [chest, foe] {
        let FloatyRequest::Message { object, .. } = floaty_message(&mut world, &floaty_args(o, "x", 0, 1, 1.0)) else {
            panic!("a message")
        };
        assert_eq!(object, o);
    }
}

/// 0x0064F61A copies the text (+0x8) unaltered: case, spaces and the empty string kept.
#[test]
fn display_floaty_message_copies_the_text_unaltered() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    for t in ["  Mixed Case, punctuation!  ", ""] {
        let FloatyRequest::Message { text, .. } = floaty_message(&mut world, &floaty_args(hero, t, 0, 1, 1.0)) else {
            panic!("a message")
        };
        assert_eq!(text, t);
    }
}

/// 0x0064F631 stores the style (+0x24) with no range test: one past the five styles and a negative one kept.
#[test]
fn display_floaty_message_keeps_any_style() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    for st in [4, 5, -1, 1000] {
        let FloatyRequest::Message { style, .. } = floaty_message(&mut world, &floaty_args(hero, "x", st, 1, 1.0))
        else {
            panic!("a message")
        };
        assert_eq!(style, st);
    }
}

/// 0x0064F62E stores the colour's 32 bits (+0x28): the high byte kept.
#[test]
fn display_floaty_message_keeps_every_colour_bit() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    for c in [0xFF00_00FFu32, 0x8000_0000, 0, 0xFFFF_FFFF] {
        let FloatyRequest::Message { colour, .. } =
            floaty_message(&mut world, &floaty_args(hero, "x", 0, c as i32, 1.0))
        else {
            panic!("a message")
        };
        assert_eq!(colour, c);
    }
}

/// 0x0064F61F/0x0064F627 store the duration (+0x2C) as given: zero and negative kept.
#[test]
fn display_floaty_message_keeps_the_duration() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    for d in [0.0f32, -2.5, 3.25] {
        let FloatyRequest::Message { duration, .. } = floaty_message(&mut world, &floaty_args(hero, "x", 0, 1, d))
        else {
            panic!("a message")
        };
        assert_eq!(duration, d);
    }
}

/// The arguments land each in its own field (0x0064F617-0x0064F631), none swapped: distinct values come out where given.
#[test]
fn display_floaty_message_fields_are_not_swapped() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let foe = world.add(ObjectType::Creature, "foe", "", 0, Vec3::ZERO);
    assert_eq!(
        floaty_message(&mut world, &floaty_args(foe, "Ouch", 2, 7, 3.0)),
        FloatyRequest::Message {
            object: foe,
            text: "Ouch".into(),
            style: 2,
            colour: 7,
            duration: 3.0,
        }
    );
}

/// `ScriptCommand::DISPLAYFLOATYMESSAGE` (0x00662180): a call of 4 arguments pops no duration (`CMP argc,4 / JLE` at
/// 0x00662258) and sends 0.0 (`FLDZ` 0x006621C0); the value under its arguments stays on the stack, and nothing is pushed.
#[test]
fn display_floaty_message_0x00662180_four_arguments_take_a_duration_of_zero() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    let (_, stack) = run(
        &mut world,
        vec![
            Op::Const(Value::Float(9.0)),
            int(7),
            int(1),
            s("Hit"),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: DISPLAY_FLOATY_MESSAGE,
                args: 4,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        stack,
        [Value::Float(9.0)],
        "the value below is not popped as the duration"
    );
    assert_eq!(
        world.interface().floaties,
        [FloatyRequest::Message {
            object: hero,
            text: "Hit".into(),
            style: 1,
            colour: 7,
            duration: 0.0,
        }]
    );
}

/// 0x00662180 pushes nothing: a full call of 5 leaves only what lay under its arguments (the return at 0x006622EB is the
/// command's, not the script's).
#[test]
fn display_floaty_message_0x00662180_pushes_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let (_, stack) = run(
        &mut world,
        vec![
            int(42),
            Op::Const(Value::Float(2.0)),
            int(3),
            int(0),
            s("x"),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: DISPLAY_FLOATY_MESSAGE,
                args: 5,
            },
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::Int(42)]);
}

/// 0x00662180: a pop that fails (the object 0x006621F4, the string 0x00662217, either int 0x00662242/0x00662256, the
/// duration of a call of 5 0x00662274) fails the command with -639, and no message is sent.
#[test]
fn display_floaty_message_0x00662180_a_failed_pop_fails_the_command_and_sends_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let good = floaty_args(hero, "x", 0, 1, 1.0);
    for bad in 0..5 {
        let mut args = good.clone();
        // A cell of the wrong type in slot `bad`: an int where the object or the string is, a string elsewhere.
        args[bad] = if bad <= 1 {
            Value::Int(5)
        } else {
            Value::String(Arc::from("no"))
        };
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: DISPLAY_FLOATY_MESSAGE,
            args: 5,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        world.interface_mut().floaties.clear();
        let result = machine.run(&script, &mut crate::scripting::delivery::functions(&mut world));
        assert!(result.is_err(), "slot {bad}");
        assert!(world.interface().floaties.is_empty(), "slot {bad}");
    }
}

/// Runs SendOnlineTelemetry(type, category, text) and answers the log, the stack left, and whether the interface is
/// unchanged.
fn send_telemetry(kind: i32, category: i32, text: &str) -> (Vec<String>, Vec<Value>, bool) {
    let mut world = World::default();
    let before = format!("{:?}", world.interface());
    let (log, stack) = run(
        &mut world,
        vec![
            s(text),
            int(category),
            int(kind),
            Op::Action {
                command: SEND_ONLINE_TELEMETRY,
                args: 3,
            },
            Op::Retn,
        ],
    );
    let unchanged = format!("{:?}", world.interface()) == before;
    (log, stack, unchanged)
}

/// SendOnlineTelemetry's handler (0x00652170) calls `ForScript_SendOnlineTelemetry` (0x0047D4D0), which returns at once
/// when the online layer is off (the gates 0x0047D529..0x0047D586: no online service, no session): the interface and the
/// log are unchanged.
#[test]
fn send_online_telemetry_without_an_online_service_changes_nothing() {
    let (log, stack, unchanged) = send_telemetry(1, 2, "hello");
    assert!(log.is_empty());
    assert!(stack.is_empty());
    assert!(unchanged);
}

/// `ForScript_SendOnlineTelemetry` (0x0047D4D0) changes no game state on any path: its only effects are the send on the
/// service's session (0x0047D73F) and its own call for the rest of a long text (0x0047D76B). A text of 16 or more
/// characters (split at 0x0047D5DA), one of 15, or an empty one changes nothing.
#[test]
fn send_online_telemetry_changes_no_state_for_any_text() {
    for text in ["", "fifteen chars!!", "a text far longer than fifteen characters"] {
        let (log, stack, unchanged) = send_telemetry(3, 7, text);
        assert!(log.is_empty(), "{text:?}");
        assert!(stack.is_empty(), "{text:?}");
        assert!(unchanged, "{text:?}");
    }
}

/// The script command SendOnlineTelemetry (630, handler 0x00652170) takes its three arguments (the type, the category and
/// the text), pushes nothing, and the script runs on: a value below them stays on the stack.
#[test]
fn send_online_telemetry_takes_three_arguments_and_returns_nothing() {
    let mut world = World::default();
    let (_, stack) = run(
        &mut world,
        vec![
            int(42),
            s("text"),
            int(2),
            int(1),
            Op::Action {
                command: SEND_ONLINE_TELEMETRY,
                args: 3,
            },
            int(43),
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::Int(42), Value::Int(43)]);
}

/// Runs UpdateOnlineStatistic(name, type, id, value, text) with a value below its arguments and one pushed after, and
/// answers the stack left and whether the interface and the log are unchanged.
fn update_online_statistic(name: &str, kind: i32, id: i32, value: f32, text: &str) -> (Vec<Value>, bool) {
    let mut world = World::default();
    let before = format!("{:?}", world.interface());
    let (log, stack) = run(
        &mut world,
        vec![
            int(42),
            s(text),
            Op::Const(Value::Float(value)),
            int(id),
            int(kind),
            s(name),
            Op::Action {
                command: UPDATE_ONLINE_STATISTIC,
                args: 5,
            },
            int(43),
            Op::Retn,
        ],
    );
    let unchanged = log.is_empty() && format!("{:?}", world.interface()) == before;
    (stack, unchanged)
}

/// `ForScript_UpdateOnlineStatistic` (0x0047F5F0) does nothing with the online layer off (0x0047F62C: its byte +0xDE is 0,
/// JZ to the epilogue), as without an online service: no state changes, whatever the name's and the text's lengths (the
/// cuts to 64 and 255 characters are behind the gate) or the type.
#[test]
fn update_online_statistic_without_an_online_service_changes_nothing() {
    let long_name = "n".repeat(65);
    let long_text = "t".repeat(256);
    for (name, kind, text) in [
        ("STAT", 1, "text"),
        ("", 0, ""),
        (long_name.as_str(), 2, long_text.as_str()),
        ("STAT", 5, "text"),
    ] {
        let (_, unchanged) = update_online_statistic(name, kind, 7, 1.5, text);
        assert!(unchanged, "{name:?} {kind} {text:?}");
    }
}

/// The script command (handler `ScriptCommand::UPDATESTAT` 0x00651EC0) takes its five arguments (the name, two ints, the
/// float, the text), discards the function's answer (0x00652005, then XOR EAX,EAX at 0x00652028) and pushes nothing: the
/// value below them stays and the script runs on.
#[test]
fn update_online_statistic_takes_five_arguments_and_returns_nothing() {
    let (stack, _) = update_online_statistic("STAT", 1, 7, 1.5, "text");
    assert_eq!(stack, [Value::Int(42), Value::Int(43)]);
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
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(table);
    let args = arguments.len() as _;
    let mut ops = arguments;
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let mut machine = Machine::default();
    machine
        .run(&Arc::new(Script::assemble("test", ops)), &mut functions)
        .unwrap();
    machine.stack().to_vec()
}

/// `IncrementAchievementCountByID(id, by)` against the table: its answer.
fn offline_increment(world: &mut World, table: &crate::test_support::TableRows, id: i32, by: i32) -> Vec<Value> {
    offline_achievement_command(world, table, INCREMENT_ACHIEVEMENT_COUNT_BY_ID, vec![int(by), int(id)])
}

/// A table of 401 rows, one more than the initialiser reads: each row's id its index, but the last row's as given, and
/// each row's name "ACH_" and its index.
fn one_row_too_many(last_id: i32) -> crate::test_support::TableRows {
    let rows = super::script_commands::MAX_ACHIEVEMENTS;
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
    let rows = super::script_commands::MAX_ACHIEVEMENTS;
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
    let none = super::script_commands::NO_ACHIEVEMENT_TARGET;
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
/// added, nothing unlocks and the answer is FALSE.
#[test]
fn increment_achievement_count_by_id_below_the_target_keeps_the_count() {
    let table = offline_rows(&[(2, "ACH_B", Some(10))]);
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 2, 4), [Value::Int(0)]);
    assert_eq!(offline_increment(&mut world, &table, 2, 5), [Value::Int(0)]);
    assert_eq!(world.interface().achievement_counts[&2], 9);
    assert!(world.interface().achievements.is_empty());
}

/// A count that passes the target is set to the target exactly (0x0047EBD2): the overshoot is not kept.
#[test]
fn increment_achievement_count_by_id_pins_the_count_at_the_target() {
    let table = offline_rows(&[(2, "ACH_B", Some(3))]);
    let mut world = World::default();
    offline_increment(&mut world, &table, 2, 50);
    assert_eq!(world.interface().achievement_counts[&2], 3);
}

/// A record locked before the call that reaches its target is unlocked (`UnlockAchievementByIndex`, CALL 0x0047DAC0 at
/// 0x0047EBDF), by id and by name, and the answer is TRUE (0x0047EBE7).
#[test]
fn increment_achievement_count_by_id_unlocks_a_locked_record_on_reaching_its_target() {
    let table = offline_rows(&[(2, "ACH_B", Some(3))]);
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 2, 3), [Value::Int(1)]);
    assert!(world.interface().achievements.contains(&2));
    assert!(world.interface().achievement_names.contains("ACH_B"));
}

/// A record already unlocked (+0x10C read at 0x0047EB79, `JNZ` at 0x0047EBD8) that reaches its target again answers FALSE,
/// its count still pinned to the target and the record unlocked once.
#[test]
fn increment_achievement_count_by_id_on_an_unlocked_record_answers_false_and_pins() {
    let table = offline_rows(&[(2, "ACH_B", Some(3))]);
    let mut world = World::default();
    assert_eq!(offline_increment(&mut world, &table, 2, 3), [Value::Int(1)]);
    assert_eq!(offline_increment(&mut world, &table, 2, 7), [Value::Int(0)]);
    assert_eq!(world.interface().achievement_counts[&2], 3);
    assert_eq!(world.interface().achievements.len(), 1);
    assert_eq!(world.interface().achievement_names.len(), 1);
}

/// A row whose `UnlockedAt` is empty, and an id in range with no row (the default record), have the target 1
/// (`FIRST_ACHIEVEMENT_TARGET`): one increment of 1 reaches it, and the count is held there.
#[test]
fn increment_achievement_count_by_id_takes_a_target_of_1_without_unlocked_at() {
    let first = super::script_commands::FIRST_ACHIEVEMENT_TARGET;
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

/// GetStat (0x00652050) with the cells as given, under its two arguments, over a world of its own: the run's result, the
/// stack it leaves and the world after.
fn get_stat_over_cells(cells: &[Value]) -> (bool, Vec<Value>, World) {
    two_argument_command_over_cells(crate::scripting::commands::names::GET_ONLINE_STATISTIC, cells)
}

/// A command of two arguments with the cells as given, over a world of its own: the run's result, the stack it leaves
/// and the world after.
fn two_argument_command_over_cells(command: u16, cells: &[Value]) -> (bool, Vec<Value>, World) {
    let mut world = World::default();
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args: 2 });
    ops.push(Op::Retn);
    let mut machine = Machine::default();
    let ok = machine
        .run(
            &Arc::new(Script::assemble("test", ops)),
            &mut crate::scripting::delivery::functions(&mut world),
        )
        .is_ok();
    let stack = machine.stack().to_vec();
    (ok, stack, world)
}

/// The string is popped first (StackPopString at 0x0065209A), the int second (StackPopInteger at 0x006520C9), nothing
/// more: the cell beneath the two stays, under the one answer.
#[test]
fn get_stat_0x00652050_pops_the_string_then_the_int_alone() {
    let (ok, stack, _) = get_stat_over_cells(&[Value::Int(9), Value::Int(3), Value::String("kills".into())]);
    assert!(ok);
    assert_eq!(stack, [Value::Int(9), Value::Float(0.0)]);
}

/// A first cell that is no string (an int, a resource) or an empty stack returns -0x27F (`JNZ` at 0x006520A1): the
/// script fails and nothing is pushed.
#[test]
fn get_stat_0x00652050_fails_the_script_when_the_string_pop_fails() {
    for cells in [
        vec![],
        vec![Value::String("kills".into()), Value::Int(3)],
        vec![Value::Int(3), Value::Resource("kills".into())],
    ] {
        let (ok, stack, _) = get_stat_over_cells(&cells);
        assert!(!ok, "cells {cells:?}");
        assert!(!stack.contains(&Value::Float(0.0)), "cells {cells:?}");
    }
}

/// A second cell that is no int, or none at all, returns -0x27F (`JZ` at 0x006520D0): the script fails, nothing pushed.
#[test]
fn get_stat_0x00652050_fails_the_script_when_the_int_pop_fails() {
    for cells in [
        vec![Value::String("kills".into())],
        vec![Value::String("x".into()), Value::String("kills".into())],
        vec![Value::Float(3.0), Value::String("kills".into())],
    ] {
        let (ok, stack, _) = get_stat_over_cells(&cells);
        assert!(!ok, "cells {cells:?}");
        assert!(!stack.contains(&Value::Float(0.0)), "cells {cells:?}");
    }
}

/// Whatever the name and the int, the answer is the one float 0.0 (`FLDZ` at 0x00652110, StackPushFloat at 0x0065211C):
/// the online request (0x00480980) puts nothing in it, and no achievement state changes.
#[test]
fn get_stat_0x00652050_answers_0_whatever_it_is_asked() {
    for (stat, n) in [("kills", 0), ("", -1), ("gold", 1000)] {
        let (ok, stack, world) = get_stat_over_cells(&[Value::Int(n), Value::String(stat.into())]);
        assert!(ok);
        assert_eq!(stack, [Value::Float(0.0)], "{stat} {n}");
        assert!(world.interface().achievement_counts.is_empty());
        assert!(world.interface().achievements.is_empty());
    }
}

/// IsPRC (0x00652260) with the cells as given, under its two arguments.
fn is_prc_over_cells(cells: &[Value]) -> (bool, Vec<Value>, World) {
    two_argument_command_over_cells(crate::scripting::commands::names::IS_PRC, cells)
}

/// The string is popped first (StackPopString at 0x006522B2), the int second (StackPopInteger at 0x006522DE), nothing
/// more: the cell beneath the two stays, under the one answer.
#[test]
fn is_prc_0x00652260_pops_the_string_then_the_int_alone() {
    let (ok, stack, _) = is_prc_over_cells(&[Value::Int(9), Value::Int(3), Value::String("dlc".into())]);
    assert!(ok);
    assert_eq!(stack, [Value::Int(9), Value::Int(0)]);
}

/// A first cell that is no string (an int, a resource) or an empty stack returns -0x27F (`JNZ` at 0x006522B9): the
/// script fails and nothing is pushed.
#[test]
fn is_prc_0x00652260_fails_the_script_when_the_string_pop_fails() {
    for cells in [
        vec![],
        vec![Value::String("dlc".into()), Value::Int(3)],
        vec![Value::Int(3), Value::Resource("dlc".into())],
    ] {
        let (ok, stack, _) = is_prc_over_cells(&cells);
        assert!(!ok, "cells {cells:?}");
        assert!(stack.len() <= cells.len(), "cells {cells:?}: nothing pushed");
    }
}

/// A second cell that is no int, or none at all, returns -0x27F (`JZ` at 0x006522E5): the script fails, nothing pushed.
#[test]
fn is_prc_0x00652260_fails_the_script_when_the_int_pop_fails() {
    for cells in [
        vec![Value::String("dlc".into())],
        vec![Value::String("x".into()), Value::String("dlc".into())],
        vec![Value::Float(3.0), Value::String("dlc".into())],
    ] {
        let (ok, stack, _) = is_prc_over_cells(&cells);
        assert!(!ok, "cells {cells:?}");
        assert!(!stack.contains(&Value::Int(0)), "cells {cells:?}");
    }
}

/// Whatever the string and the int, the answer is the one int 0 (`PUSH 0x0` at 0x006522ED, StackPushInteger at
/// 0x006522EF), and the interface is as it was.
#[test]
fn is_prc_0x00652260_answers_false_whatever_it_is_asked() {
    for (name, n) in [("dlc", 0), ("", -1), ("pack_1", 1)] {
        let (ok, stack, world) = is_prc_over_cells(&[Value::Int(n), Value::String(name.into())]);
        assert!(ok);
        assert_eq!(stack, [Value::Int(0)], "{name} {n}");
        assert!(world.interface().achievement_counts.is_empty());
        assert!(world.interface().achievements.is_empty());
        assert!(world.told::<crate::gui::views::Invoke>().is_empty());
    }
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
    ops.push(Op::Action {
        command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
        args: 2,
    });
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

/// `GameModeController::SetGameMode` (0x006414A0) switches nothing in the call: a base mode and a stack mode are both
/// filed, and the current mode stays until the controller's update takes them.
#[test]
fn set_game_mode_0x006414a0_switches_nothing_in_the_call() {
    let mut w = World::default();
    let before = w.game_mode_controller().mode();
    w.set_game_mode(GameMode::Combat, true);
    w.set_game_mode(GameMode::Movie, false);
    assert_eq!(w.game_mode_controller().mode(), before);
}

/// `SetGameMode` (0x006414A0): a base mode (slot +0x28, `JNZ` at 0x006414E4) is written to the base slot with its force
/// (0x00641666..0x00641672), replacing the request it held; the next take acts on the last one.
#[test]
fn set_game_mode_0x006414a0_files_a_base_mode_in_the_base_slot_replacing_the_last() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Combat, true);
    w.set_game_mode(GameMode::Dead, false);
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force()
        ),
        (GameMode::Dead, false)
    );
    assert!(w.game_mode_controller().requests().is_empty());
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Dead);
}

/// `SetGameMode` (0x006414A0): a base mode whose +0x68 byte is set (combat) turns saving off as it is asked for, before any
/// take (0x006416B2..0x006416C8); explore's leaves the flag as it was.
#[test]
fn set_game_mode_0x006414a0_turns_saving_off_for_a_no_saving_base_mode_at_once() {
    let mut w = World::default();
    w.interface_mut().saving_flag = true;
    w.set_game_mode(GameMode::Explore, false);
    assert!(w.interface().saving_flag);
    w.set_game_mode(GameMode::Combat, false);
    assert!(!w.interface().saving_flag);
    assert_ne!(w.game_mode_controller().mode(), GameMode::Combat, "not taken yet");
    w.set_game_mode(GameMode::Explore, false);
    assert!(!w.interface().saving_flag, "explore's request does not turn it back on");
    w.interface_mut().saving_flag = true;
    w.set_game_mode(GameMode::Dead, false);
    assert!(!w.interface().saving_flag, "dead's byte is set too");
}

/// `SetGameMode(-1, ...)` (0x006414A0): straight to the base slot's store (`JZ` at 0x006414CF), its force word with it
/// (0x00641672), replacing a waiting request's force; no saving test (0x006416AA), nothing on the stack.
#[test]
fn set_game_mode_0x006414a0_files_minus_one_with_its_force_in_the_base_slot() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Combat, true);
    w.interface_mut().saving_flag = true;
    w.set_game_mode(GameMode::Invalid, false);
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force()
        ),
        (GameMode::Invalid, false)
    );
    assert!(w.interface().saving_flag);
    assert!(w.game_mode_controller().requests().is_empty());
}

/// `SetGameMode` (0x006414A0): a mode that is no base mode goes on the controller's stack with its force (`InsertRequest`
/// at 0x006415B6), and the base slot is left as it was.
#[test]
fn set_game_mode_0x006414a0_puts_a_stack_mode_on_the_stack_leaving_the_base_slot() {
    let mut w = World::default();
    let base = (
        w.game_mode_controller().base_request_mode(),
        w.game_mode_controller().base_request_force(),
    );
    w.set_game_mode(GameMode::PartyPicker, true);
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force(),
        ),
        base
    );
    let filed: Vec<_> = w
        .game_mode_controller()
        .requests()
        .iter()
        .map(|r| (r.mode, r.force))
        .collect();
    assert_eq!(filed, [(GameMode::PartyPicker, true)]);
}

/// `SetGameMode` (0x006414A0) files with `InsertRequest(request, 0)` (0x00641220: at the front of a non-empty stack) and the
/// take reads the back, so the stack is first in, first out: the first asked is the first taken.
#[test]
fn set_game_mode_0x006414a0_stack_requests_are_taken_first_in_first_out() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Movie, false);
    w.set_game_mode(GameMode::Pregame, false);
    let order: Vec<_> = w.game_mode_controller().requests().iter().map(|r| r.mode).collect();
    assert_eq!(order, [GameMode::Movie, GameMode::Pregame]);
}

/// A world in a conversation (which takes no request until it is over) with an empty stack.
fn in_dialogue_with_an_empty_stack() -> World {
    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    w.game_mode_controller_mut().clear_requests();
    w
}

/// `InsertRequest` (0x00641220) on an empty stack (no storage, `JZ` at 0x0064122D): `push_back` (0x00641285) files the
/// request, and it is the one the take hands over.
#[test]
fn insert_request_0x00641220_files_a_request_on_an_empty_stack() {
    let mut w = in_dialogue_with_an_empty_stack();
    w.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(
        w.game_mode_controller()
            .requests()
            .iter()
            .map(|r| r.mode)
            .collect::<Vec<_>>(),
        [GameMode::PartyPicker]
    );
    w.leave_dialogue();
    assert_eq!(w.game_mode_controller().mode(), GameMode::PartyPicker);
    assert!(w.game_mode_controller().requests().is_empty());
}

/// `InsertRequest(request, 0)` (0x00641220) puts a request in front of those waiting (`insert` at begin, 0x00641270), and
/// the take reads the back: the first asked is the first taken, the later one left waiting.
#[test]
fn insert_request_0x00641220_the_first_asked_is_the_first_taken() {
    for (first, second) in [
        (GameMode::PartyPicker, GameMode::Gui),
        (GameMode::Gui, GameMode::PartyPicker),
    ] {
        let mut w = in_dialogue_with_an_empty_stack();
        w.set_game_mode(first, false);
        w.set_game_mode(second, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller().mode(), first);
        assert_eq!(
            w.game_mode_controller()
                .requests()
                .iter()
                .map(|r| r.mode)
                .collect::<Vec<_>>(),
            [second]
        );
    }
}

/// `InsertRequest` (0x00641220) only inserts: a request for a mode already waiting is filed beside it, none is replaced.
#[test]
fn insert_request_0x00641220_never_drops_a_waiting_request() {
    let mut w = in_dialogue_with_an_empty_stack();
    for n in 1..=3 {
        w.set_game_mode(GameMode::Gui, false);
        assert_eq!(w.game_mode_controller().requests().len(), n);
    }
    w.set_game_mode(GameMode::Gui, true);
    assert_eq!(
        w.game_mode_controller()
            .requests()
            .iter()
            .map(|r| r.force)
            .collect::<Vec<_>>(),
        [false, false, false, true]
    );
}

/// `InsertRequest` (0x00641220) files the request whole (its pointer handed to `insert`/`push_back`, 0x00641262,
/// 0x0064127E): its force and its data are those it was asked with, and a cut's data reaches the take.
#[test]
fn insert_request_0x00641220_keeps_the_request_whole() {
    let mut w = in_dialogue_with_an_empty_stack();
    w.set_game_mode(GameMode::Gui, true);
    w.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(
        w.game_mode_controller()
            .requests()
            .iter()
            .map(|r| (r.mode, r.force))
            .collect::<Vec<_>>(),
        [(GameMode::Gui, true), (GameMode::PartyPicker, false)]
    );
    let mut w = in_dialogue_with_an_empty_stack();
    w.load_cutscene("a_cut".into(), vec![("ALISTAIR".into(), 7)]);
    w.leave_dialogue();
    assert_eq!(w.game_mode_controller().mode(), GameMode::Cutscene);
    assert_eq!(
        w.conversation_state().cutscene_mode.request().map(|r| r.name.as_str()),
        Some("a_cut")
    );
    assert_eq!(
        w.conversation_state().cutscene_mode.request().unwrap().pairs,
        [("ALISTAIR".to_owned(), 7)]
    );
}

/// The string every row of the popups table has as its Button1 in the tables [`popup_labels`] gives (vanilla's "Yes").
const BUTTON1: i32 = 321168;

/// Tables whose popups rows all have [`BUTTON1`] for their first button, and a talk table that has that string: the
/// label ShowPopup tests (`PopupData` +0x28, 0x00606BEB) resolves for every row.
fn popup_labels() -> crate::test_support::Fixture {
    use crate::test_support::{ANY, Fixture, Strings, TableRows};
    let button1 = crate::gui::panels::popup::BUTTON_COLUMNS[0];
    Fixture::default()
        .tables(TableRows::default().int(crate::gui::panels::popup::POPUPS_TABLE, button1, ANY, BUTTON1))
        .strings(Strings::default().string(BUTTON1, "Yes"))
}

/// ShowPopup (`ScriptCommand::SHOWPOPUP` 0x00663810) called with the five cells given, the message's on top (pushed last),
/// over `tables`: the run's stack, or the error the command failed with.
fn show_popup_over(
    world: &mut World,
    tables: &dyn crate::world::game::Data,
    cells: [Op; 5],
) -> Result<Vec<Value>, String> {
    let [message, kind, owner, input, default_input] = cells;
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            default_input,
            input,
            owner,
            kind,
            message,
            Op::Action {
                command: SHOW_POPUP,
                args: 5,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(tables);
    let result = machine.run(&script, &mut functions);
    result.map(|_| machine.stack().to_vec()).map_err(|e| e.to_string())
}

/// [`show_popup_over`] the tables [`popup_labels`] gives.
fn show_popup(world: &mut World, cells: [Op; 5]) -> Result<Vec<Value>, String> {
    show_popup_over(world, &popup_labels(), cells)
}

/// 0x00663A78: the command returns 0 with no push, so a box shown leaves the script's stack as it was.
#[test]
fn showpopup_0x00663810_pushes_nothing_when_it_shows_a_box() {
    let mut world = World::default();
    let stack = show_popup(&mut world, [int(7), int(1), object(OBJECT_INVALID), int(0), int(0)]).unwrap();
    assert!(stack.is_empty(), "{stack:?}");
    assert!(world.interface().popup_pending.is_some());
}

/// 0x00663946 and 0x00606BEB: the label ShowPopup tests is the row's Button1 (its hash 0x335F4422), not the message: a row
/// whose Button1 the talk table lacks gives no box though its message is there, and a row the table lacks reads the out
/// value's zero (0x0066394E), which resolves only where the talk table has string 0.
#[test]
fn showpopup_0x00663810_tests_the_rows_first_button_label() {
    use crate::test_support::{Fixture, Strings, TableRows};
    let button1 = crate::gui::panels::popup::BUTTON_COLUMNS[0];
    let popups = crate::gui::panels::popup::POPUPS_TABLE;
    let tables = |strings: Strings| {
        Fixture::default()
            .tables(
                TableRows::default()
                    .int(popups, button1, 1, 50)
                    .int(popups, button1, 2, 60),
            )
            .strings(strings)
    };
    let cells = |kind| [int(7), int(kind), object(OBJECT_INVALID), int(0), int(0)];
    for (strings, kind, shown) in [
        (Strings::default().string(7, "Leave?").string(60, "Yes"), 1, false),
        (Strings::default().string(50, "Yes"), 1, true),
        (Strings::default().string(7, "Leave?"), 3, false),
        (Strings::default().string(0, ""), 3, true),
    ] {
        let mut world = World::default();
        show_popup_over(&mut world, &tables(strings), cells(kind)).unwrap();
        assert_eq!(world.interface().popup_pending.is_some(), shown, "row {kind}");
    }
}

/// An object cell.
fn object(o: u32) -> Op {
    Op::Const(Value::Object(o))
}

/// 0x00663856, 0x00663874, 0x00663888, 0x006638AE, 0x006638CB: the message, the type (its popups row), the owner, the
/// input flag and the default input popped in that order, the box carrying each.
#[test]
fn showpopup_0x00663810_pops_message_type_owner_flag_and_default_in_order() {
    let mut world = World::default();
    let owner = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    show_popup(&mut world, [int(7), int(2), object(owner), int(1), int(9)]).unwrap();
    assert_eq!(
        world.interface().popup_pending,
        Some(Popup {
            message: 7,
            kind: 2,
            owner,
            input: true,
            default_input: 9,
            notice: None,
            argument: None,
        })
    );
}

/// 0x006638D4: a type of 0 jumps to the return of 0: no box, and the command succeeds with nothing pushed.
#[test]
fn showpopup_0x00663810_type_0_shows_nothing() {
    let mut world = World::default();
    let stack = show_popup(&mut world, [int(7), int(0), object(OBJECT_INVALID), int(0), int(0)]).unwrap();
    assert!(stack.is_empty(), "{stack:?}");
    assert_eq!(world.interface().popup_pending, None);
}

/// 0x00663A5F: any type but 0, a negative one too, asks the GUI system for its box.
#[test]
fn showpopup_0x00663810_a_nonzero_type_asks_for_its_box() {
    for kind in [1, 3, -1] {
        let mut world = World::default();
        show_popup(&mut world, [int(7), int(kind), object(OBJECT_INVALID), int(0), int(0)]).unwrap();
        assert_eq!(
            world.interface().popup_pending.as_ref().map(|p| p.kind),
            Some(kind),
            "type {kind}"
        );
    }
}

/// 0x00663919..0x00663924: the input flag is `SETNZ`, so any non-zero int turns the field on.
#[test]
fn showpopup_0x00663810_the_input_flag_is_any_nonzero() {
    for (flag, on) in [(1, true), (5, true), (-1, true), (0, false)] {
        let mut world = World::default();
        show_popup(&mut world, [int(7), int(1), object(OBJECT_INVALID), int(flag), int(0)]).unwrap();
        assert_eq!(
            world.interface().popup_pending.as_ref().map(|p| p.input),
            Some(on),
            "flag {flag}"
        );
    }
}

/// The jumps to 0x0066385F (-639): a cell of the wrong kind in any of the five places fails the command, and no box is
/// shown.
#[test]
fn showpopup_0x00663810_a_cell_of_the_wrong_kind_fails_and_shows_nothing() {
    for wrong in 0..5 {
        let mut world = World::default();
        let mut cells = [int(7), int(1), object(OBJECT_INVALID), int(0), int(0)];
        cells[wrong] = s("x");
        let result = show_popup(&mut world, cells);
        assert!(result.is_err(), "argument {wrong}");
        assert_eq!(world.interface().popup_pending, None, "argument {wrong}");
    }
}

/// A living creature standing in an area, active, as the physics controller's gates want it.
fn physics_creature(world: &mut World) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    crate::test_support::set_health(world, c, 10.0);
    c
}

/// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x347: the controller's interaction count is set to 1 when enabling
/// (0x0066C072) and 0 when not (0x0066C08D), whether or not the creature has PHYSICS_DISABLED to write.
#[test]
fn set_object_property_0x0066be50_physics_controller_sets_the_interaction_count() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(0)]);
    assert_eq!(crate::ai::movement::interaction_count(&world, c), 0);
    assert_eq!(
        world.script_state(c).unwrap().locals.ints.get(PHYSICS_DISABLED),
        None,
        "never created"
    );
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(7)]);
    assert_eq!(crate::ai::movement::interaction_count(&world, c), 1);
}

/// PHYSICS_DISABLED is written as whether the int is 0 (`SETZ` at 0x0066C025) where the creature has it; enabling a creature
/// it kept from a controller leaves it one (`CreatePhysicsController` at 0x0066C06D: `placement::has_controller`).
#[test]
fn set_object_property_0x0066be50_physics_controller_enabling_gives_the_creature_a_controller() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    world
        .script_state_mut(c)
        .unwrap()
        .locals
        .ints
        .insert(PHYSICS_DISABLED.to_owned(), 1);
    assert!(!crate::world::placement::has_controller(
        &world,
        &crate::game::NoTables,
        c
    ));
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(1)]);
    assert_eq!(
        world.script_state(c).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&0)
    );
    assert!(crate::world::placement::has_controller(
        &world,
        &crate::game::NoTables,
        c
    ));
    crate::test_support::call(&mut world, c, SET_PHYSICS_CONTROLLER, &[O(c), I(0)]);
    assert_eq!(
        world.script_state(c).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&1)
    );
    assert!(!crate::world::placement::has_controller(
        &world,
        &crate::game::NoTables,
        c
    ));
}

/// Case 0x347 is the creature cast's: a placeable's count and locals are left as they are.
#[test]
fn set_object_property_0x0066be50_physics_controller_leaves_a_placeable() {
    let mut world = World::default();
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    world
        .script_state_mut(p)
        .unwrap()
        .locals
        .ints
        .insert(PHYSICS_DISABLED.to_owned(), 0);
    crate::test_support::call(&mut world, p, SET_PHYSICS_CONTROLLER, &[O(p), I(0)]);
    assert_eq!(
        world.script_state(p).unwrap().locals.ints.get(PHYSICS_DISABLED),
        Some(&0)
    );
    assert!(world.creature(p).is_none_or(|c| c.controller.included.is_none()));
}

/// Case 0x325: the look-at asked enabled for any non-zero int (`SETNZ` at 0x0066BFDF), disabled for 0.
#[test]
fn set_object_property_0x0066be50_look_at_enabled_is_a_flag() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    use crate::scripting::commands::names::SET_LOOK_AT_ENABLED;
    crate::test_support::call(&mut world, c, SET_LOOK_AT_ENABLED, &[O(c), I(5)]);
    crate::test_support::call(&mut world, c, SET_LOOK_AT_ENABLED, &[O(c), I(0)]);
    assert_eq!(crate::test_support::asked_written(&world), [(c, true), (c, false)]);
}

/// Case 0x325 is the creature cast's (slot 0x10 at 0x0066BEB8, `JZ` at 0x0066BEC2): on a placeable or an item it falls through
/// to cases that do not take it, `CCCreature::SetLookAtEnabled` (0x0069EA50) is not reached, and the script goes on.
#[test]
fn set_object_property_0x0066be50_look_at_enabled_asks_nothing_of_another_object() {
    use crate::scripting::commands::names::SET_LOOK_AT_ENABLED;
    let mut world = World::default();
    let c = physics_creature(&mut world);
    let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
    let i = world.add(ObjectType::Item, "i", "i", world.module(), Vec3::ZERO);
    for o in [p, i, OBJECT_INVALID] {
        for on in [1, 0] {
            assert!(crate::test_support::call(&mut world, c, SET_LOOK_AT_ENABLED, &[O(o), I(on)]).is_empty());
        }
    }
    assert!(crate::test_support::asked_written(&world).is_empty());
}

/// Case 0x148 into `CCCreatureStats::SetQuickslotBar` (0x00719AE0): a bar below 5 (signed, so a negative one too) other than
/// the current becomes current and marks the bars dirty; 5 or more is refused; a creature with no party data is ignored.
#[test]
fn set_object_property_0x0066be50_quickslot_bar_takes_a_bar_below_5() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    let stranger = physics_creature(&mut world);
    world.interface_mut().quickbars.insert(c, Default::default());
    world.interface_mut().quickbars.get_mut(&c).unwrap().dirty = false;
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(c), I(5)]);
    assert_eq!(world.interface().quickbars[&c].current, 0);
    assert!(!world.interface().quickbars[&c].dirty);
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(c), I(4)]);
    assert_eq!(world.interface().quickbars[&c].current, 4);
    assert!(world.interface().quickbars[&c].dirty);
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(c), I(-1)]);
    assert_eq!(world.interface().quickbars[&c].current, -1);
    crate::test_support::call(&mut world, c, SET_QUICKSLOT_BAR, &[O(stranger), I(2)]);
    assert!(!world.interface().quickbars.contains_key(&stranger));
}

/// Case 0x149 into `CCCreatureStats::SetQuickbarLocked` (0x00719AC0): locked when the int is above 0 (`SETG` at 0x0066BF00),
/// so a negative one unlocks.
#[test]
fn set_object_property_0x0066be50_lock_quickslot_bar_locks_above_0() {
    let mut world = World::default();
    let c = physics_creature(&mut world);
    world.interface_mut().quickbars.insert(c, Default::default());
    for (n, locked) in [(3, true), (-2, false), (1, true), (0, false)] {
        crate::test_support::call(&mut world, c, LOCK_QUICKSLOT_BAR, &[O(c), I(n)]);
        assert_eq!(world.interface().quickbars[&c].locked, locked, "{n}");
    }
}
