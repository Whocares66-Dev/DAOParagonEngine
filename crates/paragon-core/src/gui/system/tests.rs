/// The travel state on the way to the destination, as the interface reads it.
const TO_DESTINATION: u8 = 2;

use super::movies::gui_movie_set_time_scale;
use super::objects::object_and_number;
use super::*;
use crate::math::Vec3;

/// MoviesUnderPoint (0x00515560) asks each active view once, in order, for visible shapes
/// (3). Hits append to the caller's list, preserving any earlier entries.
#[test]
fn movies_under_point_checks_only_active_views_and_appends_hits_in_order() {
    for (point, active, hits, asked, appended) in [
        ((10, 20), &[true][..], &[0][..], &[0][..], &[0][..]),
        ((10, 20), &[false, true, false], &[0, 1, 2], &[1], &[1]),
        ((10, 20), &[true; 3], &[0, 2], &[0, 1, 2], &[0, 2]),
        ((0, 0), &[true; 4], &[0, 1, 2, 3], &[0, 1, 2, 3], &[0, 1, 2, 3]),
        ((-5, 37), &[true; 2], &[], &[0, 1], &[]),
        ((1, 1), &[], &[], &[], &[]),
        ((1, 1), &[false, true], &[0, 1], &[1], &[1]),
    ] {
        let mut seen = Vec::new();
        let mut out = vec![7];
        movies_under_point(point, active, &mut out, |i, at, kind| {
            assert_eq!((at, kind), (point, 3));
            seen.push(i);
            hits.contains(&i)
        });
        assert_eq!(seen, asked, "{active:?}");
        assert_eq!(out.first(), Some(&7));
        assert_eq!(&out[1..], appended, "{active:?}");
    }
}

/// `PickUnderCursor` (0x0070EC46-0x0070EC88): the one selected member is passed over only while the camera is not
/// the tactical one (`IsTacticalCamera` 0x0076EF50) and nothing is aimed (the targeting attribute at 0,
/// 0x0070EC81); with the tactical camera, an aim, or a selection of any other size, nothing is.
#[test]
fn pick_skips_the_one_selected_member_only_outside_the_tactical_camera_and_an_aim() {
    let mut w = crate::world::World::default();
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    assert_eq!(pick_skips(&w, false, false), hero);
    assert_eq!(pick_skips(&w, true, false), crate::scripting::value::OBJECT_INVALID);
    assert_eq!(pick_skips(&w, false, true), crate::scripting::value::OBJECT_INVALID);
    assert_eq!(pick_skips(&w, true, true), crate::scripting::value::OBJECT_INVALID);
    let other = w.add(
        crate::world::state::object::ObjectType::Creature,
        "m",
        "m",
        1,
        Vec3::ZERO,
    );
    w.party_state_mut().selection.put(&[hero, other]);
    assert_eq!(pick_skips(&w, false, false), crate::scripting::value::OBJECT_INVALID);
    w.party_state_mut()
        .selection
        .put(&[crate::scripting::value::OBJECT_INVALID, hero]);
    assert_eq!(pick_skips(&w, false, false), hero);
    w.party_state_mut().selection.put(&[]);
    assert_eq!(pick_skips(&w, false, false), crate::scripting::value::OBJECT_INVALID);
}

/// `UpdateCursor` (0x0070F2A7, 0x0070F2AB): GUITargetedPlayer at 0 or -1 is no portrait's creature, so the pick
/// decides; any other id is the creature.
#[test]
fn update_cursor_0x0070f270_targeted_player_0_or_minus_1_is_none() {
    assert_eq!(targeted_player(0), None);
    assert_eq!(targeted_player(-1), None);
    assert_eq!(targeted_player(i64::from(u32::MAX)), None);
    assert_eq!(targeted_player(9), Some(9));
}

/// 0x00714024: the id is the number truncated toward zero, not rounded, its low 32 bits a negative one's wrap.
#[test]
fn gui_external_id_truncates_toward_zero() {
    assert_eq!(gui_external_id(7.9), 7);
    assert_eq!(gui_external_id(-0.5), 0);
    assert_eq!(gui_external_id(-1.0), u32::MAX);
    assert_eq!(gui_external_id(f64::NAN), 0);
}

/// `GuiExternal AbilityExists`. 0x0051D155: with no arguments the exe does not call `GuiAbilityRecords::Find` and
/// answers 0. 0x0051D16C, 0x0051D17D: Find is asked about the first argument truncated toward zero, its low 32
/// bits. 0x0051D190, 0x0051D1A3: a record found answers 1, none answers 0. 0x0051D1A7: the answer is a number (GFx
/// type 3), exactly 1 or 0 whatever the id.
#[test]
fn ability_exists_asks_find_with_the_truncated_argument_and_answers_one_or_zero() {
    let mut asked = false;
    assert_eq!(
        gui_external_ability_exists(None, |_| {
            asked = true;
            true
        }),
        0.0,
        "no arguments"
    );
    assert!(!asked, "no arguments: Find is not asked");

    let mut asked = Vec::new();
    for n in [410000.9, -1.0, -0.5, 7.0] {
        gui_external_ability_exists(Some(n), |id| {
            asked.push(id);
            false
        });
    }
    assert_eq!(asked, vec![410000, -1, 0, 7], "the argument truncated");

    assert_eq!(
        gui_external_ability_exists(Some(410000.0), |id| id == 410000),
        1.0,
        "found"
    );
    assert_eq!(
        gui_external_ability_exists(Some(410001.0), |id| id == 410000),
        0.0,
        "not found"
    );
    for n in [None, Some(0.0), Some(-3.2), Some(f64::NAN), Some(1e30)] {
        let yes = gui_external_ability_exists(n, |_| true);
        let no = gui_external_ability_exists(n, |_| false);
        assert_eq!(no, 0.0, "{n:?}");
        assert_eq!(yes, if n.is_some() { 1.0 } else { 0.0 }, "{n:?}");
    }
}

/// `GetCurrentModuleName` 0x0051EE10: with a module (0x0051EE46) the answer is its name (`ForScript_GetName`
/// 0x0051B370, module +0x230), a string (type 5, 0x0051EE84). An empty name is still a string, not null: nothing
/// tests the name between 0x0051EE60 and the type-5 store at 0x0051EE84. The name is copied as the module holds it
/// (`ForScript_GetName` 0x0051B370's copy, 0x004C2510), its case and spaces kept; nothing folds or trims it.
#[test]
fn get_current_module_name_answers_the_modules_name_as_a_string() {
    for name in ["single player", "", " Single Player "] {
        let mut w = crate::world::World::default();
        w.module_lists_mut().module_name = name.into();
        assert_eq!(
            gui_external_get_current_module_name(&w),
            Some(name.to_owned()),
            "{name:?}"
        );
    }
}

/// 0x0051EE10: with no module (`GetModule` 0x005D4FC0 null, the jump at 0x0051EE48) the answer is null (type 1,
/// 0x0051EEEC), whatever name the world still holds.
#[test]
fn get_current_module_name_without_a_module_is_null() {
    let mut w = crate::world::World::default();
    w.module_lists_mut().module_name = "single player".into();
    let module = w.module();
    w.destroy(module);
    assert_eq!(gui_external_get_current_module_name(&w), None);
}

/// The script the tests' module runs its events with.
const MODULE_SCRIPT: &str = "module_events";

/// Scripts answering the module's script and genev_tutorial with one that prints its event's type, int 0, creator
/// and target (`ObjectToString`, -1 for none), one line each.
struct Recorder;

impl crate::scripting::events::Scripts for Recorder {
    fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_TARGET, GET_EVENT_TYPE, INT_TO_STRING,
            OBJECT_TO_STRING, PRINT_STRING,
        };
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        if name != MODULE_SCRIPT && name != "genev_tutorial" {
            return None;
        }
        let action = |command, args| Op::Action { command, args };
        let int = |i| Op::Const(Value::Int(i));
        let mut ops = vec![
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
        ];
        for read in [GET_EVENT_CREATOR, GET_EVENT_TARGET] {
            ops.extend([
                int(0),
                action(GET_CURRENT_EVENT, 0),
                action(read, 1),
                action(OBJECT_TO_STRING, 1),
                action(PRINT_STRING, 2),
            ]);
        }
        ops.push(Op::Retn);
        Some(std::sync::Arc::new(Script::assemble(name, ops)))
    }
}

/// A world whose module runs [`MODULE_SCRIPT`], the hero controlled, in a training mode whose step waits for
/// `training` where one is given.
fn scene_world(training: Option<i32>) -> crate::world::World {
    let mut w = crate::world::World::default();
    let module = w.module();
    w.script_state_mut(module).unwrap().script = MODULE_SCRIPT.into();
    let hero = w.hero();
    crate::game::party::selection::set_selection(&mut w, hero, false);
    if let Some(kind) = training {
        w.interface_mut().training_mode = 2;
        w.interface_mut().tutorials.waiting = crate::gui::tutorials::Waiting {
            step: 1,
            kind,
            event: 0,
        };
    }
    w
}

/// `ShowScene(scene)` with the inventory a container's view or not: the lines the scripts printed.
fn show_scene(w: &mut crate::world::World, scene: i32, container: bool) -> Vec<String> {
    let mut scripts = Recorder;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.scripts = Some(&mut scripts);
    gui_opened(&mut f.game, scene, container);
    f.game.take_printed()
}

/// GUI_OPENED's lines as the recorder prints them: its type, its int 0, the module as creator, no target (0x0060B023).
fn opened_lines(w: &crate::world::World, int0: i32) -> Vec<String> {
    vec![
        "84".to_owned(),
        int0.to_string(),
        w.module().to_string(),
        "-1".to_owned(),
    ]
}

/// 0x0060AEB0: scene -1 is no scene (`CMP EBP,-1`, `JZ 0x0060b169` at 0x0060AEF2): nothing is raised, not even a
/// training event a step waits for.
#[test]
fn show_scene_of_no_scene_does_nothing() {
    let mut w = scene_world(Some(1063));
    assert!(show_scene(&mut w, -1, false).is_empty());
    assert!(w.interface().gui_shown.is_empty());
}

/// 0x0060AEB0: a scene already shown (its byte +0xBC, 0x0060AFA3) raises nothing (`JNZ 0x0060b165`): neither
/// GUI_OPENED nor its training event. Once it is hidden, its next showing raises both again.
#[test]
fn show_scene_raises_nothing_for_a_scene_already_shown() {
    let mut w = scene_world(Some(1061));
    let first = show_scene(&mut w, 23, false);
    assert_eq!(&first[..4], opened_lines(&w, 23).as_slice());
    assert_eq!(first.len(), 8, "GUI_OPENED and the training event: {first:?}");
    assert!(show_scene(&mut w, 23, false).is_empty());
    gui_closed(&mut w, 23);
    let again = show_scene(&mut w, 23, false);
    assert_eq!(again, first);
}

/// 0x0060AEB0: a scene newly shown raises EVENT_TYPE_GUI_OPENED (84, 0x0060B023) at once (`DeliverNow` 0x0064AD80
/// at 0x0060B065) with the module its sender and receiver (EDI pushed twice, 0x0060B063), its int 0 the scene's id
/// (`SetInteger(0, scene)` at 0x0060B04B); nothing is left queued.
#[test]
fn show_scene_raises_gui_opened_on_the_module_with_the_scenes_id() {
    let mut w = scene_world(None);
    let queued = w.queue_len();
    assert_eq!(show_scene(&mut w, 22, false), opened_lines(&w, 22));
    assert_eq!(w.queue_len(), queued, "delivered inside the call, not queued");
    assert_eq!(show_scene(&mut w, 8, false), opened_lines(&w, 8));
}

/// 0x0060AEB0: the inventory (8) as a container's view (its byte +0x22C, 0x0060B039) sends int 0 = 2 (`PUSH 0x2` at
/// 0x0060B042), not 8. The container's byte is read only for scene 8 (`CMP EBP,0x8` at 0x0060B015).
#[test]
fn show_scene_of_a_containers_inventory_sends_2() {
    let mut w = scene_world(None);
    assert_eq!(show_scene(&mut w, 8, true), opened_lines(&w, 2));
    let mut w = scene_world(None);
    assert_eq!(show_scene(&mut w, 22, true), opened_lines(&w, 22));
}

/// 0x0060AEB0: after GUI_OPENED, the scene's training event goes to the tutorial control (`SendEvent(kind, 0)`
/// 0x00693290), which runs genev_tutorial on the controlled creature: the inventory 0x427 (0x0060B0C6), level-up
/// (46) 0x426 (0x0060B116), tactics (23) 0x425 (0x0060B15B). It has no creator and the creature as its target, and
/// its int 0 is the training mode.
#[test]
fn show_scene_sends_the_scenes_training_event_after_gui_opened() {
    for (scene, kind) in [(8, 1063), (46, 1062), (23, 1061)] {
        let mut w = scene_world(Some(kind));
        let hero = w.hero().to_string();
        let mut expected = opened_lines(&w, scene);
        expected.extend([kind.to_string(), "2".to_owned(), "-1".to_owned(), hero]);
        assert_eq!(show_scene(&mut w, scene, false), expected, "scene {scene}");
    }
}

/// 0x0060AEB0: the inventory as a container's view sends no training event (its byte read again, `JNZ 0x0060b165`
/// at 0x0060B086), even to a step waiting for the inventory's.
#[test]
fn show_scene_of_a_containers_inventory_sends_no_training_event() {
    let mut w = scene_world(Some(1063));
    assert_eq!(show_scene(&mut w, 8, true), opened_lines(&w, 2));
}

/// 0x0060AEB0: any scene but 8, 46 and 23 raises GUI_OPENED alone (`CMP EBP,0x17`, `JNZ 0x0060b165` at 0x0060B124),
/// whichever training event a step waits for.
#[test]
fn show_scene_of_another_scene_sends_no_training_event() {
    for kind in [1063, 1062, 1061] {
        for scene in [0, 9, 22, 32] {
            let mut w = scene_world(Some(kind));
            assert_eq!(
                show_scene(&mut w, scene, false),
                opened_lines(&w, scene),
                "{scene} {kind}"
            );
        }
    }
}

/// `UseWorldMapAsScreen` 0x006C6060 answers 1 (0x006C60DA) only with the world map's scene shown (+0xBC,
/// 0x006C6077) and a travel state that is not 0 (`TEST EAX,EAX` at 0x006C6092): any non-zero state counts. A scene
/// that is not shown, or a state of 0, answers 0 (0x006C60DE).
#[test]
fn use_world_map_as_screen_wants_the_scene_shown_and_any_travel_state() {
    for state in [1, TO_DESTINATION, 3, u8::MAX] {
        assert!(keeps_world_map_up(true, true, state), "state {state}");
        assert!(
            !keeps_world_map_up(true, false, state),
            "scene not shown, state {state}"
        );
    }
    assert!(!keeps_world_map_up(true, true, 0));
    assert!(!keeps_world_map_up(true, false, 0));
}

/// GameModeGUI::Leave (0x007188C0) pops the stack unless UseWorldMapAsScreen (0x006C6060)
/// keeps the visible map through an area transition. Exercise the host's actual leave path: the leave's pop is told
/// ([`crate::gui::PopAllFullScreens`]) and the host carries it out on the screens (`pop_full_screens_on_leave`).
#[test]
fn a_travelling_world_map_survives_the_gui_modes_leave_for_an_area_change() {
    use crate::gui::GameMode;
    use crate::gui::full_screen::{GuiModeFollow, Screen};
    use crate::gui::tree::{IN_GAME, Tree};
    for (screen, travelling, kind, kept) in [
        (Screen::WorldMap, true, 7, true),
        (Screen::WorldMap, false, 7, false),
        (Screen::Inventory, true, 7, false),
        (Screen::WorldMap, true, 3, false),
    ] {
        let mut w = crate::world::World::default();
        w.ask_and_take(GameMode::Explore, true);
        let mut t = Tree {
            front_end: IN_GAME,
            ..Default::default()
        };
        t.full_screens.show_and_push(screen);
        // The host's scene sync records the scene shown in the rules' world, which `UseWorldMapAsScreen` reads.
        w.interface_mut().gui_shown.insert(screen.id());
        let mut follow = GuiModeFollow::default();
        t.follow_gui_mode(&mut w, &mut follow);
        w.tick(0.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Gui);
        t.follow_gui_mode(&mut w, &mut follow);
        if travelling {
            w.world_map_complete_random_encounter();
        }
        // AcceptData (0x006C6D90) sets the kind from the actual request.
        if kind == 3 {
            w.ask_save(crate::save::ask::SaveAsked {
                kind: crate::save::ask::SaveKind::Manual,
                slot: 1,
                description: String::new(),
            });
        } else {
            w.ask_area_transition("area", "wp", 7);
        }
        w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Loading);
        assert_eq!(w.interface().loading_kind, kind);
        for _ in w.take_told::<crate::gui::PopAllFullScreens>() {
            t.pop_full_screens();
        }
        t.follow_gui_mode(&mut w, &mut follow);
        assert_eq!(t.up(screen), kept, "{screen:?} {travelling} {kind}");
    }
}

/// `UseWorldMapAsScreen` 0x006C6060 makes the world map the load's screen (`SetScreen(0x10)` at 0x006C60B3) only
/// with its scene up and a travel state that is not 0 when the kind is set, and only for a kind that calls it. A state
/// of 0 leaves the load its own screen.
#[test]
fn use_world_map_as_screen_makes_the_map_the_loads_screen_only_with_a_travel() {
    let mut w = crate::world::World::default();
    w.interface_mut()
        .gui_shown
        .insert(crate::gui::full_screen::Screen::WorldMap.id());
    w.set_load_kind(7);
    assert!(!w.loading_screen_is_world_map(), "no travel: the load's own screen");
    w.world_map_complete_random_encounter();
    assert!(
        !w.loading_screen_is_world_map(),
        "a journey after the kind changes nothing"
    );
    w.set_load_kind(7);
    assert!(w.loading_screen_is_world_map());
    w.world_map_start_travelling("ran270ar", "start", None);
    w.set_load_kind(7);
    assert!(w.loading_screen_is_world_map(), "any state but 0");
}

/// `UseWorldMapAsScreen` 0x006C6060 sets the book backing's ShowBlack (`SetShowBlack(true)` 0x00716A00 at
/// 0x006C60D5) when the map is the load's screen and its scene is up. A load whose screen is not the map leaves
/// ShowBlack as it was, on or off.
#[test]
fn use_world_map_as_screen_turns_the_black_backing_on_only_for_the_maps_load() {
    use crate::gui::full_screen::Screen;
    use crate::gui::tree::Tree;
    let mut t = Tree {
        loading_map: true,
        loading_up: true,
        ..Tree::default()
    };
    t.full_screens.show_and_push(Screen::WorldMap);
    let changes = t.full_screens.take_changes();
    t.book_scene(&changes);
    assert!(t.bookback.show_black, "the map as the load's screen");

    for before in [false, true] {
        let mut t = Tree {
            loading_map: false,
            loading_up: true,
            ..Tree::default()
        };
        t.full_screens.show_and_push(Screen::WorldMap);
        t.bookback.show_black = before;
        let changes = t.full_screens.take_changes();
        t.book_scene(&changes);
        assert_eq!(t.bookback.show_black, before, "another screen: untouched");
    }
}

/// `SetLoadKind` 0x006C63F0, the one caller, calls `UseWorldMapAsScreen` 0x006C6060 only for the kinds 4, 5 and 7
/// (CALLs 0x006C647A, 0x006C64AC, 0x006C64CF). Any other kind keeps no map up, even with the scene shown and a
/// travel.
#[test]
fn use_world_map_as_screen_is_asked_only_for_the_kinds_4_5_and_7() {
    use crate::gui::mode_effects::LoadKind;
    for kind in -1..=10 {
        let asked = matches!(kind, 4 | 5 | 7);
        assert_eq!(LoadKind::uses_world_map_as_screen(kind), asked, "kind {kind}");
        assert_eq!(keeps_world_map_up(asked, true, TO_DESTINATION), asked, "kind {kind}");
    }
    let mut w = crate::world::World::default();
    w.world_map_complete_random_encounter();
    for kind in [2, 3, 8] {
        w.set_load_kind(kind);
        assert!(!w.loading_screen_is_world_map(), "kind {kind}");
    }
}

/// 0x0051B370: the name is copied into the caller's own string (0x0051B387, 0x004C2510): reading it leaves the
/// module's name as it was, and a later rename does not reach an answer already taken.
#[test]
fn get_current_module_name_answers_a_copy() {
    let mut w = crate::world::World::default();
    w.module_lists_mut().module_name = "single player".into();
    let first = gui_external_get_current_module_name(&w);
    assert_eq!(w.module_lists().module_name, "single player");
    w.module_lists_mut().module_name = "another module".into();
    assert_eq!(first, Some("single player".to_owned()));
    assert_eq!(
        gui_external_get_current_module_name(&w),
        Some("another module".to_owned())
    );
}

/// 0x00520870 asks GetCellTypeByIndices and the matching typed getter by row and column
/// position. GetM2DAValue (0x00520AD0) instead uses a row ID and column hash.
#[test]
fn get_m2da_value_by_index_uses_a_column_position() {
    for (args, column) in [("89 2 5", 5), ("89 2 3735928559", 0xDEAD_BEEF)] {
        assert_eq!(
            gui_fs_command_cell_ask("GetM2DAValueByIndex", args),
            Some(CellAsk {
                table: 89,
                row: 2,
                row_is_index: true,
                column: CellColumn::Place(column),
                typed: true,
            })
        );
    }
}

/// 2DA commands distinguish row IDs from positions and column names from hashes or indices.
/// Even a numeric word is a name for Get2DAValueByRowIndexColumnName.
#[test]
fn cell_requests_distinguish_names_hashes_and_indices() {
    use CellColumn::{Hash, Name, Place};
    for (command, args, table, row, row_is_index, column, typed) in [
        // 0x00521320, 0x00521120, 0x00520F80
        (
            "Get2DAValueByColumnName",
            "109 3 Label",
            109,
            3,
            false,
            Name("Label"),
            false,
        ),
        (
            "Get2DAValueByRowIndexColumnName",
            "109 0 12",
            109,
            0,
            true,
            Name("12"),
            false,
        ),
        (
            "Get2DAValueByRowIndexColumnHash",
            "109 3 12",
            109,
            3,
            true,
            Hash(12),
            false,
        ),
        // 0x00520AD0 and 0x00520D30 use the same row ID and unsigned hash but return different types.
        ("GetM2DAValue", "89 7 3735928559", 89, 7, false, Hash(0xDEAD_BEEF), true),
        ("GetM2DAValue", "89 2 5", 89, 2, false, Hash(5), true),
        ("GetM2DAValue", "89 2 12", 89, 2, false, Hash(12), true),
        ("Get2DAValue", "89 2 12", 89, 2, false, Hash(12), false),
        (
            "Get2DAValue",
            "  109\t-3 3735928559",
            109,
            -3,
            false,
            Hash(0xDEAD_BEEF),
            false,
        ),
        ("Get2DAValue", "109 3 5x", 109, 3, false, Hash(5), false),
        // 0x005215D0 reads the last number as an unsigned column position.
        ("Get2DAValueByIndex", "  109\t4 3", 109, 4, true, Place(3), false),
        ("Get2DAValueByIndex", "109 4 3x", 109, 4, true, Place(3), false),
        ("Get2DAValueByIndex", "109 4 -1", 109, 4, true, Place(u32::MAX), false),
        ("Get2DAValueByIndex", "89 2 5", 89, 2, true, Place(5), false),
    ] {
        assert_eq!(
            gui_fs_command_cell_ask(command, args),
            Some(CellAsk {
                table,
                row,
                row_is_index,
                column,
                typed,
            }),
            "{command} {args:?}"
        );
    }
}

/// Failed stream reads leave this field and all later fields at their presets
/// (0x00520AD0, 0x00520D30, 0x00520F80, 0x00521320, 0x005215D0).
#[test]
fn incomplete_cell_requests_stop_at_the_first_failed_read() {
    use CellColumn::{Hash, Name, Place};
    for (command, args, table, row, column) in [
        ("GetM2DAValue", "89", 89, 0, Hash(0)),
        ("GetM2DAValue", "89 x 5", 89, 0, Hash(0)),
        ("GetM2DAValue", "", 0, 0, Hash(0)),
        ("Get2DAValueByRowIndexColumnHash", "109", 109, 0, Hash(0)),
        ("Get2DAValueByColumnName", "x 3 Label", 0, 0, Name("")),
        ("Get2DAValue", "x 3 5", 0, 0, Hash(0)),
        ("Get2DAValue", "109 x 5", 109, 0, Hash(0)),
        ("Get2DAValue", "109", 109, 0, Hash(0)),
        ("Get2DAValue", "", 0, 0, Hash(0)),
        ("Get2DAValueByIndex", "x 4 3", 0, 0, Place(0)),
        ("Get2DAValueByIndex", "109 x 3", 109, 0, Place(0)),
        ("Get2DAValueByIndex", "109 4", 109, 4, Place(0)),
        ("Get2DAValueByIndex", "109 4 Label", 109, 4, Place(0)),
        ("Get2DAValueByIndex", "", 0, 0, Place(0)),
    ] {
        let ask = gui_fs_command_cell_ask(command, args).unwrap();
        assert_eq!(
            (ask.table, ask.row, ask.column),
            (table, row, column),
            "{command} {args:?}"
        );
    }
    assert_eq!(gui_fs_command_cell_ask("GetNum2DARows", "1 2 3"), None);
}

/// 0x00520AD0: no table (the JZ at 0x00520BC6) or no cell of a known type (the type left -1, 0x00520BE2) answers
/// null (type 1, preset at 0x00520BA5), not the empty string.
#[test]
fn get_m2da_value_0x00520ad0_answers_null_without_a_cell() {
    assert_eq!(gui_fs_command_get_m2da_value(None), M2daValue::Null);
}

/// 0x00520AD0 answers a cell by its column's type: an int column's cell (type 1) is a number (`FILD`, 0x00520C0D),
/// negatives included; a float column's cell (type 2) is its single float widened (`FLD float`, 0x00520C41), so 0.1
/// answers the f32's value, not the double 0.1; a bool column's cell (type 3) is a bool (type 2, 0x00520C74), not
/// the number 0 or 1; a string or resource column's cell (types 0 and 4) is its text as it is (type 5, 0x00520CBA),
/// a numeric-looking text and the empty text included.
#[test]
fn get_m2da_value_0x00520ad0_answers_a_cell_by_its_columns_type() {
    let answer = |cell| gui_fs_command_get_m2da_value(Some(cell));
    assert_eq!(answer(M2daCell::Int(42)), M2daValue::Number(42.0));
    assert_eq!(answer(M2daCell::Int(-3)), M2daValue::Number(-3.0));
    assert_eq!(answer(M2daCell::Float(1.5)), M2daValue::Number(1.5));
    assert_eq!(
        answer(M2daCell::Float(0.1)),
        M2daValue::Number(0.100_000_001_490_116_12)
    );
    assert_ne!(answer(M2daCell::Float(0.1)), M2daValue::Number(0.1));
    assert_eq!(answer(M2daCell::Bool(true)), M2daValue::Bool(true));
    assert_eq!(answer(M2daCell::Bool(false)), M2daValue::Bool(false));
    assert_eq!(
        answer(M2daCell::Text("Gen_Im Sword")),
        M2daValue::String("Gen_Im Sword".to_owned())
    );
    assert_eq!(answer(M2daCell::Text("12")), M2daValue::String("12".to_owned()));
    assert_eq!(answer(M2daCell::Text("")), M2daValue::String(String::new()));
}

/// 0x005215D0 and 0x00520D30 write the cell by its column's type (`Gui_Get2DACellAsString` 0x0051C580): an int in
/// decimal (`IntToString` at 0x00520E6D), a float as `FloatToString`'s `%f`, six decimals (0x00520EA5), a bool as
/// "1" or "0" (`SETNZ` at 0x00520ECF, then `IntToString`), not "true"/"false", a text as it is (slot +0x20 at
/// 0x00520EFF); the answer is always a string (type 5, 0x005216F3), empty with no table (0x005216B7; `JZ` at
/// 0x00520E1A for 0x00520D30) or no cell of a known type (0x00520EE8).
#[test]
fn get_2da_value_writes_the_cell_by_its_columns_type() {
    let write = |cell| gui_fs_command_get_2da_value(Some(cell));
    assert_eq!(write((Some(-7.0), None, false)), "-7");
    assert_eq!(write((Some(42.0), None, false)), "42");
    assert_eq!(write((Some(1.5), None, true)), "1.500000");
    assert_eq!(write((Some(2.0), None, true)), "2.000000");
    assert_eq!(write((Some(1.0), None, false)), "1");
    assert_eq!(write((Some(0.0), None, false)), "0");
    assert_eq!(write((None, Some("Gen_Im Sword"), false)), "Gen_Im Sword");
    assert_eq!(write((None, Some(" Mixed Case.tga "), false)), " Mixed Case.tga ");
    assert_eq!(write((None, Some(""), false)), "");
    assert_eq!(write((None, None, false)), "");
    assert_eq!(gui_fs_command_get_2da_value(None), "");
}

/// A creature holding talent [`HELD`] and running it as its one modal ability.
fn holder() -> (crate::world::World, u32) {
    use crate::game::abilities::held::AbilityType;
    let mut w = crate::world::World::default();
    let c = w.add(
        crate::world::state::object::ObjectType::Creature,
        "c",
        "c",
        w.module(),
        Vec3::ZERO,
    );
    w.abilities_mut(c).unwrap().give(AbilityType::Talent, HELD);
    w.creature_data_mut(c).modal = vec![HELD];
    (w, c)
}

/// Fixture: the ability the creature holds and runs.
const HELD: i32 = 300;

/// 0x00715CA0: the creature and the ability are the argument's two unsigned ints, the ability asked of that
/// creature's own lists; no creature answers nothing.
#[test]
fn has_ability_0x00715ca0_asks_the_creature_of_its_ability() {
    let (w, c) = holder();
    assert_eq!(gui_fs_command_has_ability(&w, &format!("{c} {HELD}")), Some(true));
    assert_eq!(gui_fs_command_has_ability(&w, &format!("{c} 301")), Some(false));
    assert_eq!(gui_fs_command_has_ability(&w, &format!("{} {HELD}", c + 1000)), None);
}

/// 0x00716250: the creature and the ability are the argument's two unsigned ints, the ability looked for in that
/// creature's active modal list; no such creature answers `None` (the movie's false), whatever the ability.
#[test]
fn is_modal_ability_active_0x00716250_asks_the_creature_of_its_ability() {
    let (w, c) = holder();
    assert_eq!(
        gui_fs_command_is_modal_ability_active(&w, &format!("{c} {HELD}")),
        Some(true)
    );
    assert_eq!(
        gui_fs_command_is_modal_ability_active(&w, &format!("{c} 301")),
        Some(false)
    );
    assert_eq!(
        gui_fs_command_is_modal_ability_active(&w, &format!("{} {HELD}", c + 1000)),
        None
    );
}

/// 0x0071630B: an argument with no ability asks about ability 0; 0x007162F1: one with no number asks for creature
/// 0xFFFFFFFF, and ability 0.
#[test]
fn object_and_number_0x00716250_reads_missing_numbers_as_preset() {
    assert_eq!(object_and_number("7"), (7, 0));
    assert_eq!(object_and_number("x 5"), (u32::MAX, 0));
}

/// GoToGuiWithFollower (0x0060B430) opens the requested scene only for a creature of the party pool.
#[test]
fn go_to_gui_with_follower_requires_a_pool_member() {
    for (args, expected) in [
        ("Inventory 7", Some(("Inventory", 7))),
        ("CharacterRecord 3.0", Some(("CharacterRecord", 3))),
        ("Inventory 9", None),
        ("Inventory", None),
    ] {
        assert_eq!(go_to_gui_with_follower(args, &[3, 7]), expected, "{args}");
    }
}

/// A talk table of plain strings: id 7 is "Seven", id 0 is "Zero", id 255 is "Hex", id u32::MAX is "Max".
fn talk(id: u32) -> Option<String> {
    match id {
        0 => Some("Zero".into()),
        7 => Some("Seven".into()),
        8 => Some("Eight".into()),
        255 => Some("Hex".into()),
        u32::MAX => Some("Max".into()),
        _ => None,
    }
}

/// GetTlkString (0x0051EAE0) reads a base-zero unsigned ID before the first space, even
/// when it finds no digits. A tab is not a separator. Each request does exactly one lookup.
#[test]
fn get_tlk_string_looks_up_the_unsigned_id_before_the_first_space() {
    for (args, id, expected) in [
        ("7 fallback text", 7, "Seven"),
        ("7 8", 7, "Seven"),
        ("7 255 0", 7, "Seven"),
        ("7 ", 7, "Seven"),
        ("7", 7, "Seven"),
        ("255", 255, "Hex"),
        ("\t7", 7, "Seven"),
        ("0xff", 255, "Hex"),
        ("0377", 255, "Hex"),
        ("010", 8, "Eight"),
        ("7abc", 7, "Seven"),
        ("7\tthen", 7, "Seven"),
        ("-1", u32::MAX, "Max"),
        ("99999999999", u32::MAX, "Max"),
        (" 7", 0, "Zero"),
        ("", 0, "Zero"),
        ("abc 7", 0, "Zero"),
        (" ", 0, "Zero"),
        ("x", 0, "Zero"),
        ("7 8 9", 7, "Seven"),
        ("  ", 0, "Zero"),
        ("-", 0, "Zero"),
        ("0x", 0, "Zero"),
    ] {
        let mut asked = Vec::new();
        let text = gui_fs_command_get_tlk_string(args, |i| {
            asked.push(i);
            talk(i)
        });
        assert_eq!(asked, [id], "{args:?}");
        assert_eq!(text, expected, "{args:?}");
    }
}

/// An id the table has answers its text (GetText 0x0051EBAE, resolved); an id the table lacks answers the empty
/// string (DAT_00ADEF14, 0x0051EBE8), never the text after the space.
#[test]
fn get_tlk_string_0x0051eae0_answers_the_tables_text_or_empty() {
    assert_eq!(gui_fs_command_get_tlk_string("7", talk), "Seven");
    assert_eq!(
        gui_fs_command_get_tlk_string("12 x", |_| Some("Anything".into())),
        "Anything"
    );
    assert_eq!(gui_fs_command_get_tlk_string("12", |_| Some(String::new())), "");
    assert_eq!(gui_fs_command_get_tlk_string("12 Fallback", talk), "");
    assert_eq!(gui_fs_command_get_tlk_string("12", talk), "");
    assert_eq!(gui_fs_command_get_tlk_string("7 x", |_| None), "");
}

/// One string argument: the attribute the path names answers its number (slot +0x34, 0x0051D073), looked up by that
/// path (`Find` 0x005C6E80).
#[test]
fn get_number_0x0051cfd0_answers_the_named_attributes_number() {
    let mut asked = None;
    let answer = gui_external_get_number(1, Some("GUI.Gold"), |path| {
        asked = Some(path.to_owned());
        Some(42.5)
    });
    assert_eq!(answer, Some(42.5));
    assert_eq!(asked.as_deref(), Some("GUI.Gold"));
}

/// Null answers of `GetNumber`: a path naming no attribute (`Find` null or `g_nullAttribute`,
/// 0x0051D04E/0x0051D056); any count but one (0x0051CFFE), even with the first argument a string, and one argument
/// that is not a string (0x0051D00B), both without a lookup.
#[test]
fn get_number_0x0051cfd0_answers_null_for_no_attribute_and_without_a_lookup_otherwise() {
    assert_eq!(gui_external_get_number(1, Some("GUI.Nothing"), |_| None), None);
    for (count, path) in [(0, None), (2, Some("GUI.Gold")), (3, Some("GUI.Gold")), (1, None)] {
        let mut looked = false;
        let answer = gui_external_get_number(count, path, |_| {
            looked = true;
            Some(1.0)
        });
        assert_eq!(answer, None, "count {count}, path {path:?}");
        assert!(!looked, "count {count}, path {path:?}");
    }
}

/// GetValue (0x0051EC60) passes the whole path to Find and distinguishes empty and absent text.
#[test]
fn get_value_returns_the_named_attributes_text_including_empty() {
    for (path, value) in [
        ("GUI.Name", Some("Alistair")),
        ("GUI.Name", Some("")),
        ("GUI.SelectedChar.Name", None),
        (" GUI.Name ", None),
        ("", None),
    ] {
        let mut asked = None;
        let result = gui_external_get_value(1, Some(path), |p| {
            asked = Some(p.to_owned());
            value.map(str::to_owned)
        });
        assert_eq!(asked.as_deref(), Some(path));
        assert_eq!(result.as_deref(), value, "{path:?}");
    }
}

/// Null answers of `GetValue`: a path naming no attribute (`Find` null or `g_nullAttribute`,
/// 0x0051ECE2/0x0051ECEA); any count but one (0x0051EC8B), even with the first argument a string, and one argument
/// that is not a string (0x0051EC9F), both without a lookup.
#[test]
fn get_value_0x0051ec60_answers_null_for_no_attribute_and_without_a_lookup_otherwise() {
    assert_eq!(gui_external_get_value(1, Some("GUI.Nothing"), |_| None), None);
    for (count, path) in [(0, None), (2, Some("GUI.Name")), (3, Some("GUI.Name")), (1, None)] {
        let mut looked = false;
        let answer = gui_external_get_value(count, path, |_| {
            looked = true;
            Some("x".to_owned())
        });
        assert_eq!(answer, None, "count {count}, path {path:?}");
        assert!(!looked, "count {count}, path {path:?}");
    }
}

/// The table number `GetNum2DARows` 0x0051C4B0 looks up: the whole argument read by `ForScript_StringToInt`
/// (0x0051C50E, `wcstol` base 0).
fn table_asked(args: &str) -> i32 {
    let mut asked = None;
    gui_fs_command_get_num_2da_rows(args, |t| {
        asked = Some(t);
        Some(1)
    });
    asked.expect("FindTable is always asked (0x0051C516)")
}

/// The argument is read as `wcstol(s, &end, 0)` reads it (0x0051C50E): leading blanks skipped, the base from the
/// prefix, what follows the digits ignored, no digits 0.
#[test]
fn get_num_2da_rows_0x0051c4b0_reads_the_table_as_wcstol_base_0() {
    assert_eq!(table_asked("42"), 42);
    assert_eq!(table_asked("  42"), 42);
    assert_eq!(table_asked("42 7"), 42);
    assert_eq!(table_asked("42abc"), 42);
    assert_eq!(table_asked("0x10"), 16);
    assert_eq!(table_asked("010"), 8);
    assert_eq!(table_asked("-3"), -3);
    assert_eq!(table_asked("abc"), 0);
    assert_eq!(table_asked(""), 0);
}

/// A table found answers its row count (slot +0x14, 0x0051C526), for the table the argument names; no such table:
/// the count stays at the 0 stored at 0x0051C506 (`JZ` at 0x0051C51D skips slot +0x14). The answer is always a
/// number (`FILD` 0x0051C52C, type 3 at 0x0051C53B): the int count made a double, found table or not.
#[test]
fn get_num_2da_rows_0x0051c4b0_answers_the_found_tables_row_count_or_0_always_as_a_number() {
    let rows = |t: i32| match t {
        5 => Some(12),
        6 => Some(0),
        _ => None,
    };
    assert_eq!(gui_fs_command_get_num_2da_rows("5", rows), 12.0);
    assert_eq!(gui_fs_command_get_num_2da_rows("6", rows), 0.0);
    assert_eq!(gui_fs_command_get_num_2da_rows("0x5", rows), 12.0);
    assert_eq!(gui_fs_command_get_num_2da_rows("7", |_| None), 0.0);
    assert_eq!(gui_fs_command_get_num_2da_rows("junk", |_| None), 0.0);
    let n: f64 = gui_fs_command_get_num_2da_rows("1", |_| Some(300));
    assert_eq!(n, 300.0);
    let none: f64 = gui_fs_command_get_num_2da_rows("", |_| None);
    assert_eq!(none, 0.0);
}

/// Both SetValue (0x0051BD40) and SetValueUnicode (0x0051F6E0) split on the first space
/// without trimming. When the separator is missing, npos + 1 wraps to zero.
#[test]
fn set_value_commands_split_at_the_first_space_without_trimming() {
    for (args, path, value) in [
        ("GUI.X 1", "GUI.X", "1"),
        ("GUI.Name Two Words ", "GUI.Name", "Two Words "),
        ("GUI.X  1", "GUI.X", " 1"),
        ("GUI.Y 2", "GUI.Y", "2"),
        (" GUI.X 1", "", "GUI.X 1"),
        ("GUI.X ", "GUI.X", ""),
        (" ", "", ""),
        ("GUI.X\t1", "GUI.X\t1", "GUI.X\t1"),
        ("GUI.X", "GUI.X", "GUI.X"),
        ("", "", ""),
    ] {
        assert_eq!(gui_fs_command_set_value(args), (path, value), "{args:?}");
        assert_eq!(
            gui_fs_command_set_value_unicode(args),
            (path.into(), value.into()),
            "{args:?}"
        );
    }
}

/// 0x0051F6E0 reads its argument only up to the first NUL (the length loop at 0x0051F740, copied at 0x0051F751): a
/// space after it is no cut, and nothing after it reaches the path or the value.
#[test]
fn set_value_unicode_0x0051f6e0_reads_up_to_the_first_nul() {
    for (args, path, value) in [
        ("GUI.X 1\x002", "GUI.X", "1"),
        ("GUI.X\0 2", "GUI.X", "GUI.X"),
        ("\0GUI.X 2", "", ""),
    ] {
        assert_eq!(
            gui_fs_command_set_value_unicode(args),
            (path.into(), value.into()),
            "{args:?}"
        );
    }
}

/// SetValueUnicode (0x0051F6E0) uses DecodeString (0x0090ED00) for the value. Noncharacters
/// U+FFFE and U+FFFF and supplementary code points each produce one replacement character.
#[test]
fn set_value_unicode_decodes_values_to_wide_characters() {
    for (value, expected) in [
        ("Ça ß 日本 \u{FFFD}", "Ça ß 日本 \u{FFFD}"),
        ("\u{FFFC}", "\u{FFFC}"),
        ("\u{FFFE}", "\u{FFFD}"),
        ("a\u{FFFE}b\u{FFFF}c\u{10000}\u{1F600}\u{10FFFF}", "a�b�c���"),
    ] {
        assert_eq!(
            gui_fs_command_set_value_unicode(&format!("GUI.Name {value}")),
            ("GUI.Name".into(), expected.into())
        );
    }
}

/// SetValueUnicode (0x0051F6E0) makes the path with ECString(const char*) (0x004C4140),
/// assigning one wide unit per input byte. The value alone goes through DecodeString.
#[test]
fn set_value_unicode_widens_each_byte_of_the_path() {
    for (args, units, expected) in [
        ("GUI.A\u{A0}b", 8, "GUI.A\u{A0}b"),
        ("GUI.\u{1F600} x", 8, "x"),
        ("GUI.\u{1F600}", 8, "GUI.�"),
    ] {
        let (path, value) = gui_fs_command_set_value_unicode(args);
        assert_eq!(value, expected);
        assert_eq!(path.encode_utf16().count(), units, "{args:?}");
    }
}

/// `GuiFSCommand::SetTimeScale` 0x0051BEE0 reads the whole argument as `wcstod` does (0x0051BF2D): blanks skipped,
/// the number as far as it goes, junk after it ignored, nothing cut at a space. Its only effect is the scale it
/// sets: the movie is given no answer. No number in the argument: wcstod gives 0, and 0 is the scale set.
#[test]
fn set_time_scale_0x0051bee0_reads_the_whole_argument_as_wcstod_does() {
    assert_eq!(gui_fs_command_set_time_scale("2.5"), 2.5);
    assert_eq!(gui_fs_command_set_time_scale("2.5x"), 2.5);
    assert_eq!(gui_fs_command_set_time_scale(" 0.5 1"), 0.5);
    assert_eq!(gui_fs_command_set_time_scale("\t3"), 3.0);
    assert_eq!(gui_fs_command_set_time_scale("-1"), -1.0);
    for args in ["", "fast", " "] {
        assert_eq!(gui_fs_command_set_time_scale(args), 0.0, "{args:?}");
    }
}

/// `GuiMovie::SetTimeScale` 0x005184E0: a scale above the limit (0x00AE7308) is set to the limit, also through the
/// fscommand's argument. At the limit or under it the scale stays as given (the jump at 0x005184F6 taken unless C0
/// alone): the limit itself, 0, negatives, and a NaN (unordered).
#[test]
fn gui_movie_set_time_scale_0x005184e0_caps_above_the_limit_and_keeps_the_rest() {
    assert_eq!(gui_movie_set_time_scale(5.5), 5.0);
    assert_eq!(gui_movie_set_time_scale(100.0), 5.0);
    assert_eq!(gui_movie_set_time_scale(f32::INFINITY), 5.0);
    assert_eq!(gui_fs_command_set_time_scale("9"), 5.0);
    assert_eq!(gui_fs_command_set_time_scale("1e3"), 5.0);
    assert_eq!(gui_movie_set_time_scale(5.0), 5.0);
    assert_eq!(gui_movie_set_time_scale(4.99), 4.99);
    assert_eq!(gui_movie_set_time_scale(1.0), 1.0);
    assert_eq!(gui_movie_set_time_scale(0.0), 0.0);
    assert_eq!(gui_movie_set_time_scale(-3.0), -3.0);
    assert_eq!(gui_movie_set_time_scale(f32::NEG_INFINITY), f32::NEG_INFINITY);
    assert!(gui_movie_set_time_scale(f32::NAN).is_nan());
    assert_eq!(gui_fs_command_set_time_scale("5"), 5.0);
}

/// `GuiMovie::GuiMovie` 0x0051A040 makes the scale 1.0 (`FLD1`, 0x0051A096): a movie that never sets it steps at
/// the frame's own dt.
#[test]
fn gui_movie_0x0051a040_starts_at_real_speed() {
    assert_eq!(GUI_MOVIE_TIME_SCALE, 1.0);
    assert_eq!(movie_record_step_dt(0.1, GUI_MOVIE_TIME_SCALE), 0.1);
    assert_eq!(movie_record_step_dt(0.016, GUI_MOVIE_TIME_SCALE), 0.016);
}

/// `MovieRecord::Step` 0x0051ADA0 advances the movie by dt times its scale (0x0051AE26): what SetTimeScale set,
/// capped, a 0 freezing it.
#[test]
fn movie_record_step_0x0051ada0_advances_by_dt_times_the_scale() {
    assert_eq!(movie_record_step_dt(0.1, gui_fs_command_set_time_scale("2")), 0.2);
    assert_eq!(movie_record_step_dt(0.1, gui_fs_command_set_time_scale("0.5")), 0.05);
    assert_eq!(movie_record_step_dt(0.1, gui_fs_command_set_time_scale("50")), 0.5);
    assert_eq!(movie_record_step_dt(0.1, gui_fs_command_set_time_scale("stop")), 0.0);
}

/// `StopMovie` 0x0051CBF0: a non-empty argument is the name posted, whole (0x0051CC2C, copied by 0x0051B130):
/// blanks, case, an extension and inner spaces all kept. With an empty argument (length 0, 0x0051CC31) the sending
/// movie's own name is assigned (0x0051CC45). The length alone is checked (0x0051CC31): blanks are a name, not the
/// sender's.
#[test]
fn stop_movie_posts_the_argument_whole_or_the_sender_for_none() {
    for name in [
        "load_town",
        "LoadScreen",
        "load_town.gfx",
        "load.swf",
        " load_town",
        "load_town ",
        "a b",
        " ",
        "  ",
        "\t",
        "\n",
    ] {
        assert_eq!(gui_fs_command_stop_movie("sender", name), name, "{name:?}");
    }
    assert_eq!(gui_fs_command_stop_movie("load_town", ""), "load_town");
    assert_eq!(gui_fs_command_stop_movie("LoadScreen.gfx", ""), "LoadScreen.gfx");
}

/// 0x0051CBF0 always posts (0x0051CC7E), and the handler `HandleMessage_StopMovieMessage` 0x00511A50 finds the
/// movie by the posted name exactly: an unknown name is still posted and handled, and stops nothing.
#[test]
fn stop_movie_is_posted_and_handled_whatever_the_name() {
    let loaded = ["tooltips", "load_town"];
    for args in ["nothing_loaded", "", "load_town"] {
        let name = gui_fs_command_stop_movie("sender", args);
        assert!(
            crate::gui::views::handle_message_stop_movie_message(name, &loaded).1,
            "{args:?}"
        );
    }
    let unknown = gui_fs_command_stop_movie("sender", "nothing_loaded");
    assert_eq!(
        crate::gui::views::handle_message_stop_movie_message(unknown, &loaded).0,
        None
    );
}

/// 0x0051CBF0 into 0x00511A50: the stop reaches the movie only by its exact name. A sender's empty argument stops
/// the sender, and a name another case, padded or with an extension stops no movie.
#[test]
fn stop_movie_reaches_only_the_exactly_named_movie() {
    let loaded = ["tooltips", "load_town"];
    let stop = |sender, args| {
        crate::gui::views::handle_message_stop_movie_message(gui_fs_command_stop_movie(sender, args), &loaded).0
    };
    assert_eq!(stop("load_town", ""), Some(1));
    assert_eq!(stop("tooltips", "load_town"), Some(1));
    assert_eq!(stop("load_town", "tooltips"), Some(0));
    for near in [
        "Load_Town",
        "load_town.gfx",
        "load_town.swf",
        " load_town",
        "load_town ",
    ] {
        assert_eq!(stop("tooltips", near), None, "{near:?}");
    }
}

/// `AdvanceFrame` 0x0051CCC0 below a count of 2: a step by no time (`FLDZ` 0x0051CCFA), the count up by one
/// (0x0051CD2F). The rule reads the movie's count alone: the command's argument is never read. From the third on,
/// no step and the count left as it is (`JGE` 0x0051CCEC to the epilogue). A movie made again starts at 0
/// (`GuiMovie::GuiMovie` 0x0051A186): two steps again, whatever the last one had.
#[test]
fn advance_frame_steps_by_no_time_twice_and_then_never() {
    let mut advanced = 0;
    assert_eq!(gui_fs_command_advance_frame(&mut advanced), Some(0.0));
    assert_eq!(advanced, 1);
    assert_eq!(gui_fs_command_advance_frame(&mut advanced), Some(0.0));
    assert_eq!(advanced, 2);
    for _ in 0..3 {
        assert_eq!(gui_fs_command_advance_frame(&mut advanced), None);
        assert_eq!(advanced, 2);
    }
    let mut past = 7;
    assert_eq!(gui_fs_command_advance_frame(&mut past), None);
    assert_eq!(past, 7);
    let mut new = 0;
    let steps = (0..5)
        .filter(|_| gui_fs_command_advance_frame(&mut new).is_some())
        .count();
    assert_eq!(steps, 2, "a new movie");
}

/// The tests' `replace`, two of the replacements `ReplaceDesignerTags` 0x0051F110 makes: a dialog_tags row's tag
/// replaced everywhere, here `<emp>` by `<b>`, then a tag the engine knows expanded, here `<FirstName/>` by "Ana".
fn designer_tags(text: &str) -> String {
    text.replace("<emp>", "<b>").replace("<FirstName/>", "Ana")
}

/// 0x0051F2F0: 0x0051F110 is called once (0x0051F375) on the first argument's text, and what it leaves is answered
/// as it is, nothing added or cut after the call.
#[test]
fn gui_external_replace_designer_tags_0x0051f2f0_answers_what_the_replace_leaves() {
    assert_eq!(
        gui_external_replace_designer_tags(Some("Hail, <emp><FirstName/></emp>!"), designer_tags),
        "Hail, <b>Ana</emp>!"
    );
    let long = format!("  Ça ß <FirstName/> ñ {} ", "x".repeat(300));
    assert_eq!(
        gui_external_replace_designer_tags(Some(&long), designer_tags),
        format!("  Ça ß Ana ñ {} ", "x".repeat(300))
    );
    let mut calls = Vec::new();
    let answer = gui_external_replace_designer_tags(Some("<FirstName/>"), |text| {
        calls.push(text.to_owned());
        " what 0x0051F110 leaves ".to_owned()
    });
    assert_eq!(calls, ["<FirstName/>"]);
    assert_eq!(answer, " what 0x0051F110 leaves ");
}

/// ReplaceDesignerTags (0x0051F2F0) decodes the input with GUTF8Util::DecodeString
/// (0x0090ED00) before calling the replacement function (0x0051F110). The decoder
/// writes one U+FFFD for a code point outside the basic plane.
#[test]
fn replace_designer_tags_decodes_supplementary_characters_before_replacement() {
    let text = format!("  Ça ß \u{1F600} <FirstName/> ñ {} ", "x".repeat(300));
    let answer = gui_external_replace_designer_tags(Some(&text), |t| {
        assert_eq!(t, format!("  Ça ß � <FirstName/> ñ {} ", "x".repeat(300)));
        designer_tags(t)
    });
    assert_eq!(answer, format!("  Ça ß � Ana ñ {} ", "x".repeat(300)));
}

/// 0x0051F2F0: no branch stands between the call of 0x0051F110 and the type-5 answer (0x0051F3A2, 0x0051F3B9): a
/// text with nothing to replace comes back as it was, and an empty text, or one that becomes empty, is the empty
/// string.
#[test]
fn gui_external_replace_designer_tags_0x0051f2f0_always_answers_a_string() {
    assert_eq!(
        gui_external_replace_designer_tags(Some("plain > words"), designer_tags),
        "plain > words"
    );
    assert_eq!(gui_external_replace_designer_tags(Some(""), designer_tags), "");
    assert_eq!(
        gui_external_replace_designer_tags(Some("<DogName/>"), |_| String::new()),
        ""
    );
}

/// The node files three names alone (0x00720612, 0x00720673, 0x007206D2): no other name is answered by them.
#[test]
fn gui_item_examine_0x00720460_files_three_names_only() {
    for name in ["Name", "itemtoken", "Rightside", "ShowItemExamineMessage", ""] {
        assert_eq!(gui_item_examine(name), None, "{name}");
    }
}

/// `HandleMessage_ShowContainerGuiMessage` 0x0060C670 sets the container flag (0x0060C6B3): the inventory opens as
/// the view of the message's object. The panel's canAdd is the message's byte (+8 to +0xC, 0x0060C6BC) for a
/// creature or a store too, not only a placeable: a store or the hero opened read-only shows read-only. The byte is
/// the message's, not the placeable's +0x618: a chest marked cannot-add (a body bag's decay) opened with canAdd 1
/// shows can-add, and one marked can-add opened with 0 shows read-only. A later message replaces the earlier one:
/// the same container opened again with another canAdd shows the latest.
#[test]
fn handle_message_show_container_gui_message_0x0060c670_shows_the_messages_container_and_can_add() {
    use crate::scripting::commands::names::OPEN_INVENTORY;
    use crate::scripting::value::Value::{Int, Object};
    let (mut w, hero, chest, store) = containers();
    assert_eq!(handle_message_show_container_gui_message(&w), None);
    // OpenInventory (0x0065FA40) sends the actual message read by the panel.
    for (container, can_add) in [
        (chest, true),
        (store, false),
        (store, true),
        (hero, false),
        (hero, true),
        (chest, true),
        (chest, false),
        (chest, true),
        (chest, false),
        (store, false),
    ] {
        crate::test_support::call(
            &mut w,
            hero,
            OPEN_INVENTORY,
            &[Object(container), Object(hero), Int(i32::from(can_add))],
        );
        if container == chest {
            // A later change to the placeable must not override the byte already sent.
            w.placeable_mut(chest).unwrap().container.cannot_add_items = can_add;
        }
        assert_eq!(
            handle_message_show_container_gui_message(&w),
            Some((container, can_add))
        );
    }
    w.destroy(store);
    assert_eq!(handle_message_show_container_gui_message(&w), None);
}

/// GoToLevelUp (0x0060C700) prefers an eligible controlled creature only when flagged.
#[test]
fn a_level_up_goes_to_who_the_handler_says() {
    let yes = |_| true;
    let no = |_| false;
    // The alert's flag and the controlled creature's own may: the controlled one.
    assert_eq!(levelup_target(1, true, true, Some(2), no), Some(1));
    // The record's button, or a controlled creature that may not: the message's, if it can.
    assert_eq!(levelup_target(1, true, false, Some(2), yes), Some(2));
    assert_eq!(levelup_target(1, false, true, Some(2), yes), Some(2));
    assert_eq!(levelup_target(1, true, false, Some(2), no), None);
    assert_eq!(levelup_target(1, false, false, None, yes), None);
}

/// `FirstPrereqOf` 0x00715F70: the root of the ability's prerequisite line. 0x00716029: at most 20 steps up the
/// line. 0x00716018: an argument with no number leaves the id 0, so 0's line is answered, whatever follows.
/// 0x00454190: blanks skipped, the digits up to the first other character. 0x0071603A..0x00716040: the answer is
/// unsigned; an id past 2^31 (or "-1", read as 0xFFFFFFFF) is answered as it is.
#[test]
fn first_prereq_of_0x00715f70_answers_the_root_of_the_line() {
    let d = line(100, 103);
    assert_eq!(first_prereq_of(&d, "103"), 100);
    assert_eq!(first_prereq_of(&d, "101"), 100);
    assert_eq!(first_prereq_of(&d, "100"), 100);

    let d = line(100, 130);
    assert_eq!(first_prereq_of(&d, "130"), 110, "twenty steps");
    assert_eq!(first_prereq_of(&d, "120"), 100);

    let d = line(0, 3);
    assert_eq!(first_prereq_of(&d, ""), 0, "no number");
    assert_eq!(first_prereq_of(&d, "abc 3"), 0, "no number");
    let d = line(100, 103);
    assert_eq!(first_prereq_of(&d, "abc 103"), 0, "no number");

    assert_eq!(first_prereq_of(&d, "  103"), 100, "blanks skipped");
    assert_eq!(first_prereq_of(&d, "103xyz"), 100, "digits only");

    assert_eq!(first_prereq_of(&d, "2147483648"), 2_147_483_648);
    assert_eq!(first_prereq_of(&d, "-1"), u32::MAX);
}

/// A world with the hero, a chest (placeable) and a store, none of them opened.
fn containers() -> (crate::world::World, u32, u32, u32) {
    let mut w = crate::world::World::default();
    let hero = w.hero();
    let chest = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "chest",
        "",
        0,
        Vec3::ZERO,
    );
    let store = w.add(
        crate::world::state::object::ObjectType::Store,
        "store",
        "",
        0,
        Vec3::ZERO,
    );
    (w, hero, chest, store)
}

/// Fixture: one ability line, rows `from..=to` of abi_base each with a GUI record (GUIType 1, whose guitypes row
/// has CombatTraining), each row's PrereqAbility the one before it, `from` the root.
fn line(from: i32, to: i32) -> crate::test_support::TableRows {
    (from..=to).fold(
        crate::test_support::TableRows::default().int(0x6F, "CombatTraining", 1, 0),
        |table, row| {
            table
                .int(1, "GUIType", row, 1)
                .int(1, "PrereqAbility", row, if row == from { 0 } else { row - 1 })
        },
    )
}

#[test]
fn unescape_preserves_malformed_escapes_and_unicode_text() {
    assert_eq!(
        unescape("é%41%u03A9%+F%u+0a9%uD800%uFFFF%é%1%"),
        "éAΩ\u{f}©%uD800\u{ffff}%é%1%"
    );
}
