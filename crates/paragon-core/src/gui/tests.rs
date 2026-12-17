//! Tests of the interface: its script functions, the game mode, GUIs, sounds, quickbars and the console.

use super::system::{gui_closed, gui_opened, gui_opened_int, training_event};
use super::*;
use crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
use crate::gui::console::console_command;
use crate::gui::full_screen::Screen;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    BEGIN_SLIDESHOW, BEGIN_TRAINING_STEP, CHAR_GEN_CLEAR_ABILITY_LIST, DISPLAY_FLOATY_MESSAGE, DISPLAY_STATUS_MESSAGE,
    DO_AUTO_SAVE, FB_SET_EFFECT_ENABLED, FB_SET_EFFECT_RESOURCE, GET_ACHIEVEMENT_COUNT_BY_ID, GET_AUTO_LEVEL_UP,
    GET_CAN_LEVEL_UP, GET_GAME_MODE, GET_GAME_PLOT_ASSIST, GET_HAS_ACHIEVEMENT, GET_HAS_ACHIEVEMENT_BY_ID,
    GET_M2DA_COLUMNS, GET_MAP_PIN_STATE, GET_MAX_LEVEL, GET_PARTY_PICKER_GUI_STATUS, GET_PLATFORM, GET_PLAY_TIME,
    GET_PRC_ENABLED, GET_QUICKSLOT, GET_STRING_BY_STRING_ID, GET_TIME, GET_TLK_TABLE_STRING, HIGHLIGHT_GUI_ELEMENT,
    INCREMENT_ACHIEVEMENT_COUNT_BY_ID, IS_PACKAGE_LOADED, IS_PRC_AVAILABLE, LOAD_CUTSCENE, LOCK_QUICKSLOT_BAR,
    LOG_STORY_EVENT, OPEN_FADE_MAP, OPEN_INVENTORY, OPEN_ITEM_UPGRADE_GUI, OPEN_STORE, PLAY_MOVIE, PLAY_MUSIC,
    PRINT_STRING, READ_INI_ENTRY, REQUEST_TARGET, RESET_ATMOSPHERE, REVEAL_CURRENT_MAP, SEND_ONLINE_TELEMETRY,
    SET_ATMOSPHERE, SET_ATMOSPHERE_RGB, SET_AUTO_LEVEL_UP, SET_CAN_LEVEL_UP, SET_CHAMPIONSHIP_SCOREBOARD_ENTRY,
    SET_DEATH_HINT, SET_GAME_COMPLETION_PERCENTAGE, SET_GAME_MODE, SET_LOC_NAME, SET_MAP_PATCH_STATE,
    SET_MAP_PIN_STATE, SET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_STAGE, SET_PHYSICS_CONTROLLER, SET_PLOT_GIVER,
    SET_QUICKSLOT, SET_QUICKSLOT_BAR, SET_TOURNAMENT_SCOREBOARD_ENTRY, SET_TRAINING_MODE, SET_ZOOM_LEVEL,
    SHOW_AREA_UNLOCKED_NOTIFICATION, SHOW_DEATH_SCREEN, SHOW_FLOATY_ICON, SHOW_PARTY_PICKER_GUI, SHOW_POPUP,
    SHOW_SPEC_UNLOCKED_NOTIFICATION, SHOW_START_MENU, SHOW_TUTORIAL, SIGNAL_DAMAGE, START_CHAR_GEN, TOGGLE_GAME_PAUSE,
    UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID, UPDATE_ONLINE_STATISTIC,
};
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::tests_support::Conversations;
use std::sync::Arc;

mod achievements;
mod chargen;
mod cutscene;
mod game_modes;
mod host_screens;
mod hud;
mod load_twice;
mod plot_givers;
mod popup;
mod scoreboard;
mod telemetry;
mod training;

#[test]
fn a_scene_raises_gui_opened_once_until_closed() {
    let mut w = World::default();
    let mut f = crate::scripting::delivery::functions(&mut w);
    assert!(gui_opened(&mut f.game, 22, false));
    assert!(!gui_opened(&mut f.game, 22, false));
    assert!(gui_opened(&mut f.game, 9, false));
    gui_closed(f.game.world, 22);
    assert!(gui_opened(&mut f.game, 22, false));
    assert!(!gui_opened(&mut f.game, -1, false));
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

/// Runs `ops` on `world` (over `tables` when given): what the script printed and the stack after, or the run's error.
fn execute(
    world: &mut World,
    tables: Option<&dyn crate::world::game::Data>,
    ops: Vec<Op>,
) -> Result<(Vec<String>, Vec<Value>), String> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = tables.unwrap_or(&crate::game::NO_TABLES);
    machine.run(&script, &mut functions).map_err(|e| e.to_string())?;
    Ok((functions.game.take_printed(), machine.stack().to_vec()))
}

pub(super) fn run(world: &mut World, ops: Vec<Op>) -> (Vec<String>, Vec<Value>) {
    execute(world, None, ops).unwrap()
}

/// [`run`] over the tables given.
fn run_over(world: &mut World, tables: &dyn crate::world::game::Data, ops: Vec<Op>) -> (Vec<String>, Vec<Value>) {
    execute(world, Some(tables), ops).unwrap()
}

/// `ops` run on `world`: the stack after, or the error the command failed with.
fn run_status(world: &mut World, ops: Vec<Op>) -> Result<Vec<Value>, String> {
    execute(world, None, ops).map(|(_, stack)| stack)
}

/// `command` called with `args` over the cells `pushed`: the stack left, or the run's error.
fn call(world: &mut World, pushed: Vec<Op>, command: u16, args: u8) -> Result<Vec<Value>, String> {
    let mut ops = pushed;
    ops.push(action(command, args));
    ops.push(Op::Retn);
    run_status(world, ops)
}

/// A call of `command` with `args` cells popped.
pub(super) fn action(command: u16, args: u8) -> Op {
    Op::Action { command, args }
}

pub(super) fn int(i: i32) -> Op {
    Op::Const(Value::Int(i))
}

/// LOGSTORYEVENT (0x00666DA0) run on `world` with `pushed` under the call: the stack after, or the command's error.
fn log_story_event(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    call(world, pushed, LOG_STORY_EVENT, 1)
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

/// After its pop the command pushes nothing and answers 0 (0x00666E4C), logged or not: the cell under the id stays
/// alone. Each call with an id above 0 appends again, with no dedup.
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

pub(super) fn s(text: &str) -> Op {
    Op::Const(Value::String(Arc::from(text)))
}

/// Console::AddRecipe (0x00616C70): with no argument (0x004C0E80 against "") the answer is its usage and nothing is
/// learnt; whitespace alone after the word is no argument (the console's Execute 0x008426AF). With no party (GetParty
/// 0x005D57C0 null, 0x00616D20) the answer is the usage even with an id, and nothing is learnt.
#[test]
fn addrecipe_without_an_argument_or_a_party_answers_its_usage_and_learns_nothing() {
    let mut world = World::default();
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(
        console_command(&mut f.game, "addrecipe").unwrap(),
        "AddRecipe [recipe ID]"
    );
    assert_eq!(
        console_command(&mut f.game, "addrecipe   ").unwrap(),
        "AddRecipe [recipe ID]"
    );
    assert!(f.game.world.party_recipes().is_empty());
    let party = world.party();
    world.destroy(party);
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(
        console_command(&mut f.game, "addrecipe 12").unwrap(),
        "AddRecipe [recipe ID]"
    );
    assert!(f.game.world.party_recipes().is_empty());
}

/// Console::AddRecipe (0x00616C70): the id is the argument's leading int as wcstol with base 0 reads it
/// (ForScript_StringToInt 0x004C0950): the base from the prefix, a sign, the rest ignored, 0 for no digits; the answer
/// gives it in decimal.
#[test]
fn addrecipe_learns_the_arguments_leading_int_as_wcstol_reads_it() {
    let mut world = World::default();
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(
        console_command(&mut f.game, "addrecipe 0x10").unwrap(),
        "Added recipe 16"
    );
    assert_eq!(console_command(&mut f.game, "addrecipe 010").unwrap(), "Added recipe 8");
    assert_eq!(
        console_command(&mut f.game, "addrecipe -3z").unwrap(),
        "Added recipe -3"
    );
    assert_eq!(console_command(&mut f.game, "addrecipe 7 9").unwrap(), "Added recipe 7");
    assert_eq!(console_command(&mut f.game, "addrecipe abc").unwrap(), "Added recipe 0");
    assert_eq!(f.game.world.party_recipes(), [16, 8, -3, 7, 0]);
}

/// Console::AddRecipe (0x00616C70) through `Inventory::LearnRecipe` (0x007408B0): an id the party's list has, however
/// learnt, is not appended again (0x00768B80), yet the answer is still "Added recipe"; ids keep the order learnt.
#[test]
fn addrecipe_appends_an_id_once_in_the_order_learnt_and_answers_added_regardless() {
    let mut world = World::default();
    *world.party_recipes_mut() = vec![5];
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(console_command(&mut f.game, "addrecipe 12").unwrap(), "Added recipe 12");
    assert_eq!(console_command(&mut f.game, "addrecipe 5").unwrap(), "Added recipe 5");
    assert_eq!(console_command(&mut f.game, "addrecipe 12").unwrap(), "Added recipe 12");
    assert_eq!(f.game.world.party_recipes(), [5, 12]);
}

/// Console::AddRecipe (0x00616C70) is reached by its word in any case (the console's Execute lower-cases it).
#[test]
fn addrecipe_is_reached_by_its_word_in_any_case() {
    let mut world = World::default();
    let mut f = crate::scripting::delivery::functions(&mut world);
    assert_eq!(console_command(&mut f.game, "AddRecipe 12").unwrap(), "Added recipe 12");
    assert_eq!(console_command(&mut f.game, "ADDRECIPE 7").unwrap(), "Added recipe 7");
    assert_eq!(f.game.world.party_recipes(), [12, 7]);
}

/// An install with one mounted add-in, DAO_PRC_CP_1.
struct AddIns;

impl crate::world::game::Data for AddIns {
    fn prc(&self) -> Option<Arc<crate::app::add_ins::Prc>> {
        use crate::app::add_ins::Prc;
        use paragon_formats::addins::AddInRecord;
        let record = AddInRecord {
            uid: "DAO_PRC_CP_1".into(),
            module: "Single Player".into(),
            enabled: true,
            meets_requirements: true,
            ..Default::default()
        };
        Some(Arc::new(Prc::for_campaign(vec![record], false, "Single Player")))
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
        ops.extend([s(label), s(heading), action(READ_INI_ENTRY, 2)]);
    }
    ops.push(Op::Retn);
    execute(&mut world, Some(data), ops).unwrap().1
}

fn ini_text(t: &str) -> Value {
    Value::String(Arc::from(t))
}

/// `ScriptCommand::READINIENTRY` (0x00674E90), one row a rule, each over (heading, label) entries and the answers:
///
/// - the heading is popped first (0x00674F1D), then the label (0x00674F81), and one string is pushed (0x00675142) for
///   each call;
/// - the heading "OnlineOptions" (the compare at 0x00674FAB, the `JZ` at 0x00674FC5) answers "Access Denied"
///   (0x00675102) without the file being read, whatever it holds there;
/// - that compare (0x004C0E50, `wstring::compare`) is ordinal and case-sensitive, so the heading in another case is
///   read from the file as any other;
/// - any other heading answers DragonAge.ini's value (`ReadIniString` 0x004E1BF0, called at 0x0067500D);
/// - a failed read answers "" (0x00675016 to 0x00675035): a missing value, one of exactly 254 or 255 characters
///   (0x004E1C66, 0x004E1C6E), or "(UNASSIGNED)" (0x004E1C8B);
/// - in a run started with runcutscene (EclipseGame +0x251, 0x006750C5), ("DebugOptions", "SkipCharGen"), compared
///   without case (0x006750D7, 0x006750E9), answers "1" (0x00AE8078) over the file's "0"; without runcutscene (the `JZ`
///   at 0x006750CC) it answers the file's value as any entry does.
#[test]
fn read_ini_entry_0x00674e90_answers_as_the_exe_reads_each_heading() {
    let long = "x".repeat(253);
    let rows: [(&str, &dyn crate::world::game::Data, Vec<(&str, &str)>, Vec<Value>); 8] = [
        (
            "one string a call",
            &AddIns,
            vec![("GameOptions", "Locale")],
            vec![ini_text("en")],
        ),
        (
            "a missing label",
            &AddIns,
            vec![("GameOptions", "Locale"), ("GameOptions", "Missing")],
            vec![ini_text("en"), ini_text("")],
        ),
        (
            "online options denied",
            &AddIns,
            vec![("OnlineOptions", "Locale"), ("OnlineOptions", "Missing")],
            vec![ini_text("Access Denied"), ini_text("Access Denied")],
        ),
        (
            "online options in another case",
            &AddIns,
            vec![("onlineoptions", "Locale"), ("ONLINEOPTIONS", "Locale")],
            vec![ini_text("de"), ini_text("")],
        ),
        (
            "the file's value",
            &AddIns,
            vec![("GameOptions", "Locale"), ("GameOptions", "Shorter")],
            vec![ini_text("en"), ini_text(&long)],
        ),
        (
            "a failed read",
            &AddIns,
            vec![
                ("GameOptions", "Missing"),
                ("GameOptions", "Long"),
                ("GameOptions", "Longer"),
                ("GameOptions", "Unset"),
            ],
            vec![ini_text(""), ini_text(""), ini_text(""), ini_text("")],
        ),
        (
            "skip char gen under runcutscene",
            &RunCutscene,
            vec![
                ("DebugOptions", "SkipCharGen"),
                ("DEBUGOPTIONS", "skipchargen"),
                ("GameOptions", "Locale"),
            ],
            vec![ini_text("1"), ini_text("1"), ini_text("en")],
        ),
        (
            "skip char gen without runcutscene",
            &AddIns,
            vec![("DebugOptions", "SkipCharGen")],
            vec![ini_text("0")],
        ),
    ];
    for (case, data, entries, answers) in rows {
        assert_eq!(read_ini_entries(data, &entries), answers, "{case}");
    }
}
/// Runs IsPRCAvailable (0x0066D930, command 836) over `below`, values the script pushed before the call, and returns
/// the stack after it.
fn is_prc_available(data: Option<&dyn crate::world::game::Data>, below: &[Value]) -> Vec<Value> {
    let mut world = World::default();
    let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
    ops.push(action(IS_PRC_AVAILABLE, 0));
    ops.push(Op::Retn);
    execute(&mut world, data, ops).unwrap().1
}

/// IsPRCAvailable answers TRUE where the add-in manager lists an add-in (its count above 0, `SETG` at 0x0066D97E), and
/// FALSE where neither manager lists anything (0x0066D9CE): an install with none, and no install. It pops nothing: what the
/// script pushed before the call stays under its answer (StackPushInteger at 0x0066D9DF is its one stack operation).
#[test]
fn is_prc_available_0x0066d930_answers_whether_an_add_in_is_listed_and_pops_nothing() {
    assert_eq!(is_prc_available(Some(&AddIns), &[]), [Value::Int(1)]);
    assert_eq!(is_prc_available(Some(&RunCutscene), &[]), [Value::Int(0)]);
    assert_eq!(is_prc_available(None, &[]), [Value::Int(0)]);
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
        action(GET_PRC_ENABLED, 1),
        s("DAO_PRC_CP_2"),
        action(GET_PRC_ENABLED, 1),
        s(""),
        action(GET_PRC_ENABLED, 1),
        s("dao_prc_cp_1"),
        action(IS_PACKAGE_LOADED, 1),
        s("CORE_ep1"),
        action(IS_PACKAGE_LOADED, 1),
        Op::Retn,
    ];
    let (_, stack) = run_over(&mut world, &AddIns, ops);
    assert_eq!(
        stack,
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
    let mode = vec![action(GET_GAME_MODE, 0), Op::Retn];
    let (_, stack) = run(&mut world, mode.clone());
    assert_eq!(stack, [Value::Int(1)]);
    world.ask_and_take(GameMode::FlyCam, true);
    let (_, stack) = run(&mut world, mode);
    assert_eq!(stack, [Value::Int(6)]);
    world.set_paused(true, false);
    let (log, _) = run(&mut world, vec![int(1), action(SHOW_START_MENU, 1), Op::Retn]);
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
    let _ = run(&mut world, vec![int(0), action(SHOW_START_MENU, 1), Op::Retn]);
    assert!(!world.interface().end_credits_music);
    assert_eq!(world.pregame_asked().map(|d| d.scene), Some(-1));
}

/// ShowStartMenu with the given cells pushed and `args` as the instruction's count: the stack left, or the run's error.
fn show_start_menu(world: &mut World, pushed: Vec<Op>, args: u8) -> Result<Vec<Value>, String> {
    call(world, pushed, SHOW_START_MENU, args)
}

/// `ScriptCommand::SHOWSTARTMENU` 0x0066A5A0: bShowCredits non-zero (any, SETNZ at 0x0066A61A) sets the music's
/// end-credits byte (0x0066A61D) and the pregame scene 62 (ReturnToStartMenu 0x005DD310 with 1, the CALL at
/// 0x0066A633). 0x0066A61D: bShowCredits 0 clears the byte an earlier credits call set, and the scene asked for is -1,
/// none.
#[test]
fn showstartmenu_0x0066a5a0_credits_set_the_music_byte_and_scene_62_and_none_clear_them() {
    let mut world = World::default();
    show_start_menu(&mut world, vec![int(5)], 1).unwrap();
    assert!(world.interface().end_credits_music);
    assert_eq!(world.pregame_asked().map(|d| d.scene), Some(62));
    show_start_menu(&mut world, vec![int(0)], 1).unwrap();
    assert!(!world.interface().end_credits_music);
    assert_eq!(world.pregame_asked().map(|d| d.scene), Some(-1));
}
/// `CMP argc,0 / JLE` at 0x0066A5DC, the local zeroed at 0x0066A5D4: with no argument nothing is popped (the caller's
/// cell below stays) and the call is one with FALSE.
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
    assert!(world.set_paused(true, false));
    assert!(world.paused());
    show_start_menu(&mut world, vec![int(1)], 1).unwrap();
    assert!(!world.paused());
}

/// SetPaused's rule holds and the command writes no pause state of its own: with a training mode on the unpause is
/// refused, the game stays paused and ToggleGamePause's flag is as it was, but the start menu is asked for all the
/// same.
#[test]
fn showstartmenu_0x0066a5a0_a_training_mode_keeps_the_pause() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    assert!(world.set_paused(true, false));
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
    assert!(world.set_paused(true, false));
    assert!(show_start_menu(&mut world, vec![s("1")], 1).is_err());
    assert!(!world.interface().end_credits_music);
    assert_eq!(world.pregame_asked(), None, "nothing filed");
    assert!(world.paused());
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
}

/// It pushes nothing (the return 0 at 0x0066A771 is the command's status): the script goes on, the cell below the
/// argument untouched.
#[test]
fn showstartmenu_0x0066a5a0_pushes_nothing() {
    let mut world = World::default();
    assert_eq!(
        show_start_menu(&mut world, vec![int(9), int(1)], 1).unwrap(),
        [Value::Int(9)]
    );
}

/// ToggleGamePause with the given cells pushed (one argument, as script.ldf declares it): the stack left, or the run's
/// error.
fn toggle_game_pause(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    call(world, pushed, TOGGLE_GAME_PAUSE, 1)
}

/// `ScriptCommand::TOGGLEGAMEPAUSE` 0x0066A7A0: an int that is not 0 pauses the game, SetPaused(1, 0) at 0x0066A7EB,
/// whatever its value. 0x0066A7F8: an int of 0 unpauses, SetPaused(0, 0); a game already unpaused stays so.
#[test]
fn togglegamepause_0x0066a7a0_an_int_sets_the_pause() {
    let mut world = World::default();
    toggle_game_pause(&mut world, vec![int(5)]).unwrap();
    assert!(world.paused());
    toggle_game_pause(&mut world, vec![int(1)]).unwrap();
    assert!(world.paused(), "an int sets, it does not toggle");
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
/// neither an int 0 nor a toggle of a paused game unpauses it, and the command answers 0 all the same. A pause goes
/// through.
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

/// ShowPartyPickerGUI is asked whatever the mode (inventory.md "Which modes take it"): no test of the mode; the request
/// is filed on the controller's stack (0x007183B1) and taken by its update.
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
        let _ = run(&mut world, vec![action(SHOW_PARTY_PICKER_GUI, 0), Op::Retn]);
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
    call(world, under, DO_AUTO_SAVE, 0).unwrap()
}

/// 0x00660B20 pops nothing and pushes nothing (it answers 0, XOR EAX,EAX at 0x00660BBC): the cells under the call stay.
/// Each call sends one SaveGameMessage of kind 1 (0x00660B85) through Messages::Send (0x00660BA3): the host takes one
/// autosave request per call, and none is left once taken.
#[test]
fn autosave_0x00660b20_pops_and_pushes_nothing_and_asks_the_host_once_per_call() {
    let mut world = World::default();
    assert!(!crate::gui::interface_queues::take_autosave(&mut world));
    let stack = do_auto_save(&mut world, vec![int(4), s("x")]);
    assert_eq!(stack, [Value::Int(4), Value::String(Arc::from("x"))]);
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

/// DisplayPortraitMessage (`ScriptCommand::DISPLAYPORTRAITMESSAGE` 0x00661F40) over the given cells (pushed in order,
/// so the last is popped first): the stack left, or the run's error.
fn display_portrait_message(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    call(
        world,
        pushed,
        crate::scripting::commands::names::DISPLAY_PORTRAIT_MESSAGE,
        3,
    )
}

/// The arguments as a script pushes them for `DisplayPortraitMessage(object, text, colour)`: the colour first, so the
/// object is on top.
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

/// Popped object (0x00661FAA), string (0x00661FD7), int (0x00662008): the top cell is the object, the next the text,
/// the third the colour.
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

/// ShowDeathScreen (`ScriptCommand::SHOWDEATHSCREEN` 0x00660D60) over the given cells: the stack left, or the run's
/// error.
fn show_death_screen(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    call(world, pushed, SHOW_DEATH_SCREEN, 1)
}

/// CapturedOnDeath is `bCaptured == 1` (CMP / SETZ at 0x00660D85): 1 alone sets it; 2, -1 and 0 clear it, an earlier
/// TRUE included.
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

/// A pop that fails (StackPopInteger 0x00A2F3C0 on a cell that is no int, or none) returns -639 (0x00660D7C): the
/// script fails, CapturedOnDeath is left and no mode is filed.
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
/// flag it is passed: TRUE sets it from false. The setter stores the flag, it does not OR into it: FALSE after TRUE
/// clears it, and TRUE after FALSE sets it again. It writes CapturedOnDeath alone: the death hint SetDeathHint left
/// stays as it was. A success answers 0 (0x00660DB6) and pushes nothing: the cells under the argument stay.
#[test]
fn forscript_showdeathscreen_0x0062eba0_stores_the_flag_alone_and_pushes_nothing() {
    let mut world = World::default();
    world.interface_mut().captured_on_death = false;
    show_death_screen(&mut world, vec![int(1)]).unwrap();
    assert!(world.interface().captured_on_death);
    show_death_screen(&mut world, vec![int(0)]).unwrap();
    assert!(!world.interface().captured_on_death);
    show_death_screen(&mut world, vec![int(1)]).unwrap();
    assert!(world.interface().captured_on_death);
    world.interface_mut().death_hint = Some(7);
    let stack = show_death_screen(&mut world, vec![int(9), int(1)]).unwrap();
    assert_eq!(stack, [Value::Int(9)]);
    assert_eq!(world.interface().death_hint, Some(7));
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
            action(SHOW_POPUP, 5),
            int(0),
            int(0),
            Op::Const(Value::Object(owner)),
            int(0),
            int(5),
            action(SHOW_POPUP, 5),
            // ShowPartyPickerGUI(); SetDeathHint(3, 272); ShowDeathScreen(TRUE).
            action(SHOW_PARTY_PICKER_GUI, 0),
            int(272),
            int(3),
            action(SET_DEATH_HINT, 2),
            int(1),
            action(SHOW_DEATH_SCREEN, 1),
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
    let outcome = call(&mut world, pushed, SET_ZOOM_LEVEL, 1);
    (outcome, world.interface().camera_zoom)
}

/// The pending zoom SETCAMERAZOOM stores for the float `z`.
fn camera_zoom_of(z: f32) -> Option<f32> {
    set_camera_zoom(vec![Op::Const(Value::Float(z))]).1
}

/// A float strictly between 0 and 1 is stored as z + z - 1.0 (0x006667E1..0x006667EC) in the controller's +0x50.
/// A float at or below 0 takes the `TEST AH,0x41` jump at 0x006667CC and stores 0 + 0 - 1; the test is also true for an
/// unordered compare, so a NaN stores -1 too. A float at or above 1 takes the jump at 0x006667DB and stores
/// 1 + 1 - 1 = 1, exactly 1 included.
#[test]
fn setcamerazoom_0x00666790_stores_the_zoom_as_2z_minus_1_clamped() {
    for (z, stored) in [
        (0.75, 0.5),
        (0.5, 0.0),
        (0.25, -0.5),
        (0.0, -1.0),
        (-0.0, -1.0),
        (-3.0, -1.0),
        (f32::NEG_INFINITY, -1.0),
        (f32::NAN, -1.0),
        (1.0, 1.0),
        (3.0, 1.0),
        (f32::INFINITY, 1.0),
    ] {
        assert_eq!(camera_zoom_of(z), Some(stored), "zoom {z}");
    }
}
/// A top cell that is no float, or an empty stack, fails StackPopFloat (0x00A2F410): -639 (0x006667A4), the script
/// fails and no zoom is stored.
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
    // SetCanLevelUp works the flag out from the points (UpdateCanLevelUp 0x006ACA10), its argument unused: one
    // attribute point.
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
            action(SET_GAME_MODE, 1),
            action(GET_GAME_MODE, 0),
            // SetCanLevelUp(hero, TRUE); GetCanLevelUp(hero).
            int(1),
            Op::Const(Value::Object(hero)),
            action(SET_CAN_LEVEL_UP, 2),
            Op::Const(Value::Object(hero)),
            action(GET_CAN_LEVEL_UP, 1),
            // SetAutoLevelUp(hero, 2); GetAutoLevelUp(hero).
            int(2),
            Op::Const(Value::Object(hero)),
            action(SET_AUTO_LEVEL_UP, 2),
            Op::Const(Value::Object(hero)),
            action(GET_AUTO_LEVEL_UP, 1),
            // GetMapPinState(pin) before and after SetMapPinState(pin, TRUE).
            Op::Const(Value::Object(pin)),
            action(GET_MAP_PIN_STATE, 1),
            int(1),
            Op::Const(Value::Object(pin)),
            action(SET_MAP_PIN_STATE, 2),
            Op::Const(Value::Object(pin)),
            action(GET_MAP_PIN_STATE, 1),
            // SetPartyPickerGUIStatus(2); GetPartyPickerGUIStatus().
            int(2),
            action(SET_PARTY_PICKER_GUI_STATUS, 1),
            action(GET_PARTY_PICKER_GUI_STATUS, 0),
            // UnlockAchievementByID(7); GetHasAchievementByID(7), (8).
            int(7),
            action(UNLOCK_ACHIEVEMENT_BY_ID, 1),
            int(7),
            action(GET_HAS_ACHIEVEMENT_BY_ID, 1),
            int(8),
            action(GET_HAS_ACHIEVEMENT_BY_ID, 1),
            // UnlockAchievement("ACH_X"); GetHasAchievement("ACH_X").
            s("ACH_X"),
            action(UNLOCK_ACHIEVEMENT, 1),
            s("ACH_X"),
            action(GET_HAS_ACHIEVEMENT, 1),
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
            action(DISPLAY_FLOATY_MESSAGE, 5),
            // OpenStore(hero): not a store, nothing.
            Op::Const(Value::Object(hero)),
            action(OPEN_STORE, 1),
            // PlayMusic("x"): nothing.
            s("x"),
            action(PLAY_MUSIC, 1),
            // GetStringByStringId(100) with no talk table, ReadIniEntry, GetTime,
            // GetPlayTime, GetMaxLevel, IncrementAchievementCountByID(3, 1), GetPRCEnabled.
            int(100),
            action(GET_STRING_BY_STRING_ID, 1),
            s("SkipCharGen"),
            s("DebugOptions"),
            action(READ_INI_ENTRY, 2),
            action(GET_TIME, 0),
            action(GET_PLAY_TIME, 0),
            action(GET_MAX_LEVEL, 0),
            int(1),
            int(3),
            action(INCREMENT_ACHIEVEMENT_COUNT_BY_ID, 2),
            s(""),
            action(GET_PRC_ENABLED, 1),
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
            action(GET_STRING_BY_STRING_ID, 1),
            // GetTlkTableString(42, 1), (42, 0): the exe hands CTlkTable::GetString the id with a constant 0 (PUSH EBX
            // at 0x00654C1A), so both answer the same string; GetM2DAColumns(98).
            int(1),
            int(42),
            action(GET_TLK_TABLE_STRING, 2),
            int(0),
            int(42),
            action(GET_TLK_TABLE_STRING, 2),
            int(98),
            action(GET_M2DA_COLUMNS, 1),
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = &talk;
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
            action(SET_QUICKSLOT, 4),
            int(2),
            Op::Const(Value::Object(hero)),
            action(GET_QUICKSLOT, 2),
            int(3),
            Op::Const(Value::Object(hero)),
            action(GET_QUICKSLOT, 2),
            // IncrementAchievementCountByID(5, 3) twice; GetAchievementCountByID(5).
            int(3),
            int(5),
            action(INCREMENT_ACHIEVEMENT_COUNT_BY_ID, 2),
            Op::MovSp(-4),
            int(3),
            int(5),
            action(INCREMENT_ACHIEVEMENT_COUNT_BY_ID, 2),
            Op::MovSp(-4),
            int(5),
            action(GET_ACHIEVEMENT_COUNT_BY_ID, 1),
            // GetPlatform, GetGamePlotAssist; ShowTutorial(12), ShowDeathScreen(FALSE).
            action(GET_PLATFORM, 0),
            action(GET_GAME_PLOT_ASSIST, 0),
            int(12),
            action(SHOW_TUTORIAL, 1),
            int(0),
            action(SHOW_DEATH_SCREEN, 1),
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
    use crate::test_support::call;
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
    ops.extend([action(SET_ATMOSPHERE_RGB, 4), Op::Retn]);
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

use Value::{Int as I, Object as O};

/// Whether a script asked the GUI system for the screen (its `SetFullScreenGUIMessage` filed for the host).
fn asked(world: &World, screen: Screen) -> bool {
    world
        .interface()
        .screen_asks
        .contains(&crate::gui::panels::openers::ScreenAsk::FullScreen(screen))
}

/// A slideshow's resource cell.
fn slides(name: &str) -> Value {
    Value::Resource(Arc::from(name))
}

/// A party's max level as `CCParty::CCParty` (0x0063B76E-0x0063B801) works it out and GetMaxLevel answers it: the rows
/// of the experience table (0xA4) are walked from index 0 while each XP cell is read and at most the properties table's
/// (0x62) row 19 Max; the last index passed is the answer. `xp` gives each row's XP (none: the cell unread), `cap` the
/// Max cell.
fn max_level(xp: &'static [Option<i32>], cap: Option<f32>) -> Vec<Value> {
    max_level_after(xp, cap, vec![action(GET_MAX_LEVEL, 0)])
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
    functions.game.tables = &tables;
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// 0x0063B7C3-0x0063B801: the last row index whose XP is at most the cap; the walk stops at the first row above it
/// (`JG` at 0x0063B7F2) or whose cell is unread (`JZ` at 0x0063B7DD), so a later row under the cap is not reached.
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

/// `ScriptCommand::GETMAXLEVEL` 0x00662F00 pops nothing and pushes one int (StackPushInteger at 0x00662F1F) over the
/// cells already there.
#[test]
fn getmaxlevel_0x00662f00_pops_nothing_and_pushes_one_int() {
    let stack = max_level_after(
        &[Some(0), Some(100)],
        Some(300.0),
        vec![int(7), s("x"), action(GET_MAX_LEVEL, 0)],
    );
    assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("x")), Value::Int(1)]);
}

/// 0x00662F12 reads the party's stored +0xC4 at each call: two calls in a row answer the same level.
#[test]
fn getmaxlevel_0x00662f00_answers_the_same_level_each_call() {
    let call = || action(GET_MAX_LEVEL, 0);
    let stack = max_level_after(&[Some(0), Some(100), Some(200)], Some(250.0), vec![call(), call()]);
    assert_eq!(stack, [Value::Int(2), Value::Int(2)]);
}

/// The max level stays the constructor's 0 (+0xC4 at 0x0063A4D8) where the Max cell is unread (`JZ` at 0x0063B7AD) or
/// the first row is already above the cap.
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

fn float(x: f32) -> Op {
    Op::Const(Value::Float(x))
}

/// The dialogue mode's leave (`GameModeDialog::Leave` 0x006910D0) zeroes the box walkers are kept out of, so nothing is
/// inside it, and answers each walker kept (the vector at +0x2F4, which only the destructor clears) for its wait's
/// timer to be set to 0: the walker is held for a conversation's length (state 4, timer 0x7FFFFFFF,
/// `KeepWalkerOutOfConversation` 0x007A3B90) and lets go at the leave, its wait running out into a search of its way
/// again.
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

/// The vector is the mode's own and no leave empties it: a later conversation's leave answers a walker kept in an
/// earlier one too, and sets the timer of what it waits for at that leave (0x006910D0's loop, no clear in any
/// `GameModeDialog` function but the destructor).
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

/// GetStat (0x00652050) with the cells as given, under its two arguments, over a world of its own: the run's result,
/// the stack it leaves and the world after.
fn get_stat_over_cells(cells: &[Value]) -> (bool, Vec<Value>, World) {
    two_argument_command_over_cells(crate::scripting::commands::names::GET_ONLINE_STATISTIC, cells)
}

/// A command of two arguments with the cells as given, over a world of its own: the run's result, the stack it leaves
/// and the world after.
fn two_argument_command_over_cells(command: u16, cells: &[Value]) -> (bool, Vec<Value>, World) {
    let mut world = World::default();
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(action(command, 2));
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

/// GetStat (0x00652050): the string is popped first (StackPopString at 0x0065209A), the int second (StackPopInteger at
/// 0x006520C9), nothing more: the cell beneath the two stays, under the one answer. A first cell that is no string (an
/// int, a resource) or an empty stack returns -0x27F (`JNZ` at 0x006520A1): the script fails and nothing is pushed. A
/// second cell that is no int, or none at all, returns -0x27F (`JZ` at 0x006520D0): the script fails, nothing pushed.
/// Whatever the name and the int, the answer is the one float 0.0 (`FLDZ` at 0x00652110, StackPushFloat at 0x0065211C):
/// the online request (0x00480980) puts nothing in it, and no achievement state changes.
#[test]
fn get_stat_0x00652050_pops_a_string_and_an_int_and_answers_0() {
    let (ok, stack, _) = get_stat_over_cells(&[Value::Int(9), Value::Int(3), Value::String("kills".into())]);
    assert!(ok);
    assert_eq!(stack, [Value::Int(9), Value::Float(0.0)]);
    for cells in [
        vec![],
        vec![Value::String("kills".into()), Value::Int(3)],
        vec![Value::Int(3), Value::Resource("kills".into())],
        vec![Value::String("kills".into())],
        vec![Value::String("x".into()), Value::String("kills".into())],
        vec![Value::Float(3.0), Value::String("kills".into())],
    ] {
        let (ok, stack, _) = get_stat_over_cells(&cells);
        assert!(!ok, "cells {cells:?}");
        assert!(!stack.contains(&Value::Float(0.0)), "cells {cells:?}");
    }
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

/// IsPRC (0x00652260): the string is popped first (StackPopString at 0x006522B2), the int second (StackPopInteger at
/// 0x006522DE), nothing more: the cell beneath the two stays, under the one answer. A first cell that is no string (an
/// int, a resource) or an empty stack returns -0x27F (`JNZ` at 0x006522B9): the script fails and nothing is pushed. A
/// second cell that is no int, or none at all, returns -0x27F (`JZ` at 0x006522E5): the script fails, nothing pushed.
/// Whatever the string and the int, the answer is the one int 0 (`PUSH 0x0` at 0x006522ED, StackPushInteger at
/// 0x006522EF), and the interface is as it was.
#[test]
fn is_prc_0x00652260_pops_a_string_and_an_int_and_answers_false() {
    let (ok, stack, _) = is_prc_over_cells(&[Value::Int(9), Value::Int(3), Value::String("dlc".into())]);
    assert!(ok);
    assert_eq!(stack, [Value::Int(9), Value::Int(0)]);
    for cells in [
        vec![],
        vec![Value::String("dlc".into()), Value::Int(3)],
        vec![Value::Int(3), Value::Resource("dlc".into())],
    ] {
        let (ok, stack, _) = is_prc_over_cells(&cells);
        assert!(!ok, "cells {cells:?}");
        assert!(stack.len() <= cells.len(), "cells {cells:?}: nothing pushed");
    }
    for cells in [
        vec![Value::String("dlc".into())],
        vec![Value::String("x".into()), Value::String("dlc".into())],
        vec![Value::Float(3.0), Value::String("dlc".into())],
    ] {
        let (ok, stack, _) = is_prc_over_cells(&cells);
        assert!(!ok, "cells {cells:?}");
        assert!(!stack.contains(&Value::Int(0)), "cells {cells:?}");
    }
    for (name, n) in [("dlc", 0), ("", -1), ("pack_1", 1)] {
        let (ok, stack, world) = is_prc_over_cells(&[Value::Int(n), Value::String(name.into())]);
        assert!(ok);
        assert_eq!(stack, [Value::Int(0)], "{name} {n}");
        assert!(world.interface().achievement_counts.is_empty());
        assert!(world.interface().achievements.is_empty());
        assert!(world.told::<crate::gui::views::Invoke>().is_empty());
    }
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

/// An object cell.
fn object(o: u32) -> Op {
    Op::Const(Value::Object(o))
}

/// A living creature standing in an area, active, as the physics controller's gates want it.
fn physics_creature(world: &mut World) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    crate::test_support::set_health(world, c, 10.0);
    c
}

/// Case 0x149 into `CCCreatureStats::SetQuickbarLocked` (0x00719AC0): locked when the int is above 0 (`SETG` at
/// 0x0066BF00), so a negative one unlocks.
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
