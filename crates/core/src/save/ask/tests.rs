//! The proxy's answers to a save, a load and a resume, as tables of named cases.

use super::*;
use crate::gui::GameMode;
use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// The game a message arrives in.
#[derive(Clone, Copy, Debug)]
enum Setting {
    Explore,
    /// A mode that turns saving off: combat, a conversation, a cutscene, the death screen, a movie.
    Mode(GameMode),
    /// A training session running in explore.
    Training,
    /// A save under way (the loading mode's kind 3): the controller's gate is shut.
    SaveUnderWay,
}

fn world_in(setting: Setting) -> World {
    let mut w = World::default();
    match setting {
        Setting::Explore => {}
        Setting::Mode(mode) => {
            w.switch_mode_at_once(GameMode::Explore, true);
            w.switch_mode_at_once(mode, true);
            assert_eq!(w.game_mode_controller.mode(), mode);
        }
        Setting::Training => w.interface.training_mode = 3,
        Setting::SaveUnderWay => w.begin_loading(crate::gui::mode_effects::LoadKind::Save as i32),
    }
    w
}

fn clicks(w: &World) -> Vec<i32> {
    w.interface
        .sounds
        .iter()
        .filter_map(|s| match s {
            crate::gui::sound::SoundRequest::Gui { row, column: "Click" } => Some(*row),
            _ => None,
        })
        .collect()
}

/// A save asked for in each setting, by kind and slot: the slot it is begun at (none where refused) and the clicks heard.
#[test]
fn a_save_is_begun_at_its_slot_or_refused_with_its_click_first() {
    use Setting::*;
    let max = MANUAL_SAVE_SLOT_MAX as i32;
    let manual = MANUAL_SAVE_CLICK;
    let quick = QUICK_SAVE_CLICK;
    #[rustfmt::skip]
    let cases: &[(&str, Setting, i32, i32, i32, Option<i32>, &[i32])] = &[
        // (case, setting, kind, message's slot, proxy's next slot, begun at, clicks)
        ("a manual save takes the message's slot", Explore, 0, 7, 3, Some(7), &[manual]),
        ("a manual save of slot 0 is taken", Explore, 0, 0, 3, Some(0), &[manual]),
        ("a manual save of no slot takes the proxy's next", Explore, 0, -1, 3, Some(3), &[manual]),
        ("a manual save goes up to slot 500", Explore, 0, max, 1, Some(max), &[manual]),
        ("a manual save past slot 500 is refused, heard", Explore, 0, max + 1, 1, None, &[manual]),
        ("a manual save with no free slot is refused, heard", Explore, 0, -1, -1, None, &[manual]),
        ("an autosave takes the proxy's autosave slot", Explore, 1, -1, 2, Some(2), &[]),
        ("an autosave's slot 4 is the last", Explore, 1, -1, 4, Some(4), &[]),
        ("an autosave's slot 0 is none", Explore, 1, -1, 0, None, &[]),
        ("an autosave's slot 5 is none", Explore, 1, -1, 5, None, &[]),
        ("a quick save goes to slot 1 whatever the message says", Explore, 2, 9, 1, Some(SINGLE_SAVE_SLOT), &[quick]),
        ("a quick save is refused unless its slot is 1", Explore, 2, -1, 2, None, &[quick]),
        ("a post-campaign save goes to slot 1", Explore, 3, 7, 1, Some(SINGLE_SAVE_SLOT), &[]),
        ("a post-campaign save is refused unless its slot is 1", Explore, 3, -1, 2, None, &[]),
        ("a kind above 3 does nothing, not even a click", Explore, 4, 1, 1, None, &[]),
        ("a manual save in combat is refused, heard", Mode(GameMode::Combat), 0, 1, 1, None, &[manual]),
        ("a quick save in combat is refused, heard", Mode(GameMode::Combat), 2, -1, 1, None, &[quick]),
        ("an autosave in combat is made", Mode(GameMode::Combat), 1, -1, 1, Some(1), &[]),
        ("a manual save in a conversation is refused", Mode(GameMode::Dialog), 0, 1, 1, None, &[manual]),
        ("an autosave in a conversation is made", Mode(GameMode::Dialog), 1, -1, 1, Some(1), &[]),
        ("a manual save in a cutscene is refused", Mode(GameMode::Cutscene), 0, 1, 1, None, &[manual]),
        ("a manual save on the death screen is refused", Mode(GameMode::Dead), 0, 1, 1, None, &[manual]),
        ("a manual save in a movie is refused", Mode(GameMode::Movie), 0, 1, 1, None, &[manual]),
        ("a manual save in training is refused", Training, 0, 1, 1, None, &[manual]),
        ("an autosave in training is made", Training, 1, -1, 1, Some(1), &[]),
        ("a manual save while a save is under way does nothing", SaveUnderWay, 0, 1, 1, None, &[]),
        ("an autosave while a save is under way does nothing", SaveUnderWay, 1, -1, 1, None, &[]),
        ("a quick save while a save is under way does nothing", SaveUnderWay, 2, -1, 1, None, &[]),
        ("a post-campaign save passes a save under way", SaveUnderWay, 3, -1, 1, Some(SINGLE_SAVE_SLOT), &[]),
    ];
    for &(case, setting, kind, slot, proxy_slot, begun, heard) in cases {
        let mut w = world_in(setting);
        let got = ask_for_save(&mut w, kind, slot, proxy_slot, String::new()).map(|a| a.slot);
        assert_eq!(got, begun, "{case}");
        assert_eq!(clicks(&w), heard, "{case}: the clicks");
    }
}

/// A manual save is begun with the description the save screen wrote; every other kind with none (0x006D1DD4).
#[test]
fn only_a_manual_save_keeps_its_description() {
    let text = || "Before the Landsmeet".to_owned();
    for (kind, slot, kept) in [(0, 1, true), (1, 1, false), (2, 1, false), (3, 1, false)] {
        let mut w = World::default();
        let asked = ask_for_save(&mut w, kind, -1, slot, text()).expect("begun");
        assert_eq!(asked.description.is_empty(), !kept, "kind {kind}");
        assert_eq!(asked.kind.number(), kind);
    }
}

/// `SavingEnabled` (0x006CB6F0) is the word the last mode left, off in any training session: a full-screen menu keeps the
/// word of the mode under it, so a menu opened in combat stays refused and one opened in explore stays allowed.
#[test]
fn saving_is_enabled_by_the_mode_under_a_menu_and_off_in_training() {
    let mut w = World::default();
    w.switch_mode_at_once(GameMode::Gui, true);
    assert!(saving_enabled(&w), "a menu over explore");
    w.leave_gui_mode();
    w.switch_mode_at_once(GameMode::Combat, true);
    w.switch_mode_at_once(GameMode::Gui, true);
    assert!(!saving_enabled(&w), "a menu over combat");
    w.leave_gui_mode();
    w.switch_mode_at_once(GameMode::Explore, true);
    assert!(saving_enabled(&w), "explore again");
    for session in [1, 3, 32] {
        w.interface.training_mode = session;
        assert!(!saving_enabled(&w), "training session {session}");
        assert!(!save_allowed(&w, SaveKind::Manual) && save_allowed(&w, SaveKind::Auto));
    }
}

/// A world whose module runs `module_core`, with a creature `a` controlled (not the hero).
fn presave_world() -> (World, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let here = w.get(hero).unwrap().area;
    let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
    assert!(crate::game::party::selection::set_selection(&mut w, a, false));
    let module = w.module();
    w.get_mut(module).unwrap().script = "module_core".into();
    (w, a)
}

/// Scripts by name, from a table.
struct Table(std::collections::HashMap<String, std::sync::Arc<crate::scripting::machine::Script>>);

impl crate::scripting::events::Scripts for Table {
    fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        self.0.get(name).cloned()
    }
}

/// A module script printing its event's type, then its creator.
fn module_printer() -> Table {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, INT_TO_STRING, PRINT_OBJECT, PRINT_STRING,
    };
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    let current = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let script = Script::assemble(
        "module_core",
        vec![
            Op::Const(Value::Int(0)),
            current(),
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            current(),
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
            Op::Action {
                command: PRINT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    Table(
        [("module_core".to_owned(), std::sync::Arc::new(script))]
            .into_iter()
            .collect(),
    )
}

/// What the module's script printed, whether the event was raised, and the events left queued.
fn raise(w: &mut World) -> (Vec<String>, bool, usize) {
    let mut scripts = module_printer();
    let mut f = crate::scripting::commands::Functions::new(w);
    f.scripts = Some(&mut scripts);
    let raised = raise_module_presave(&mut f);
    let log = std::mem::take(&mut f.log);
    drop(f);
    (log, raised, w.queue_len())
}

/// The save's start runs the module's script with MODULE_PRESAVE inside the call (`DeliverNow` 0x0064AD80), its creator
/// the controlled creature, not the hero; nothing is left queued.
#[test]
fn a_save_tells_the_modules_script_at_once_from_the_controlled_creature() {
    let (mut w, a) = presave_world();
    assert_ne!(a, w.hero());
    let before = w.queue_len();
    let (log, raised, queued) = raise(&mut w);
    assert!(raised);
    assert_eq!(log, [MODULE_PRESAVE.to_string(), format!("{a:x}")]);
    assert_eq!(queued, before);
}

/// No controlled creature (0x005D6C73) or no module (0x005D6CCA): no PRESAVE, nothing run.
#[test]
fn no_presave_without_a_controlled_creature_or_a_module() {
    let (mut no_one, _) = presave_world();
    no_one.party_state.selection.put(&[]);
    let (mut no_module, _) = presave_world();
    let module = no_module.module();
    no_module.destroy(module);
    for (case, mut w) in [("no controlled creature", no_one), ("no module", no_module)] {
        let before = w.queue_len();
        let (log, raised, queued) = raise(&mut w);
        assert!(!raised && log.is_empty(), "{case}");
        assert_eq!(queued, before, "{case}");
    }
}

/// A load asked for with the gate open, by kind and slot: what it comes to. Every one clicks; the hero is chosen again
/// unless the load screen is up.
#[test]
fn a_load_is_asked_inside_its_kinds_slots() {
    use LoadGameAsk::{Nothing, Resume, Slot};
    let max = MANUAL_SAVE_SLOT_MAX as i32;
    #[rustfmt::skip]
    let cases: &[(&str, i32, i32, LoadGameAsk)] = &[
        // (case, slot, kind, asked)
        ("a manual load of slot 0", 0, 0, Slot { slot: 0, kind: SaveKind::Manual }),
        ("a manual load of slot 500", max, 0, Slot { slot: max, kind: SaveKind::Manual }),
        ("a manual load past 500", max + 1, 0, Nothing),
        ("a manual load of no slot", -1, 0, Nothing),
        ("an autoload of slot 4", 4, 1, Slot { slot: 4, kind: SaveKind::Auto }),
        ("an autoload of slot 5", 5, 1, Nothing),
        ("a quick load of no slot resumes", -1, 2, Resume),
        ("a quick load of slot 1", 1, 2, Slot { slot: 1, kind: SaveKind::Quick }),
        ("a quick load of slot 2", 2, 2, Nothing),
        ("a post-campaign load of slot 0", 0, 3, Slot { slot: 0, kind: SaveKind::PostCampaign }),
        ("a post-campaign load of no slot", -1, 3, Nothing),
        ("a kind above 3", 0, 9, Nothing),
    ];
    let w = World::default();
    for &(case, slot, kind, asked) in cases {
        for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD, 7] {
            let r = load_game_message(&w, mode, slot, kind);
            assert_eq!(r.ask, asked, "{case}, mode {mode}");
            assert!(r.click, "{case}: the click plays");
            assert_eq!(r.choose_hero, mode != MODE_LOAD, "{case}, mode {mode}");
        }
    }
}

/// Behind a shut gate (a game loading, a save under way, a transition asked) a load does nothing, not even a click.
#[test]
fn a_load_behind_a_shut_gate_does_nothing_at_all() {
    let mut loading = World::default();
    loading.switch_mode_at_once(GameMode::Loading, true);
    loading.interface.loading_kind = crate::gui::mode_effects::LoadKind::GameLoad as i32;
    let saving = world_in(Setting::SaveUnderWay);
    let mut travelling = World::default();
    travelling.ask_area_transition("a", "b", crate::scripting::value::OBJECT_INVALID);
    for (case, w) in [
        ("loading", loading),
        ("saving", saving),
        ("a transition asked", travelling),
    ] {
        for (slot, kind) in [(-1, 2), (3, 0), (1, 1)] {
            let r = load_game_message(&w, MODE_LOAD, slot, kind);
            let nothing = LoadGameMessage {
                click: false,
                choose_hero: false,
                ask: LoadGameAsk::Nothing,
            };
            assert_eq!(r, nothing, "{case}, slot {slot} kind {kind}");
        }
    }
}

/// A proxy view in `mode` whose hero list is `heroes` (folders), the hero `chosen` and one stale save listed.
fn resume_view(mode: i32, heroes: &[&str], chosen: &str) -> crate::gui::views::SaveView {
    crate::gui::views::SaveView {
        mode,
        hero: chosen.into(),
        heroes: heroes
            .iter()
            .map(|f| crate::gui::views::HeroEntry {
                folder: (*f).into(),
                ..Default::default()
            })
            .collect(),
        files: vec![save_listed("stale")],
        ..Default::default()
    }
}

fn save_listed(load: &str) -> crate::gui::views::SaveEntry {
    crate::gui::views::SaveEntry {
        load: load.into(),
        ..Default::default()
    }
}

/// [`resume_game`] with the listing giving `listed` for the hero chosen (and recording that hero), the last game played
/// `last` and the files in `opens` the only ones that open: the path loaded and the hero listed.
fn resume(
    w: &World,
    view: &mut crate::gui::views::SaveView,
    party_hero: Option<&str>,
    listed: &[&str],
    last: Option<&str>,
    opens: &[&str],
) -> (Option<String>, Option<String>) {
    let mut listed_for = None;
    let load = resume_game(
        w,
        view,
        party_hero.map(|folder| crate::gui::views::PartyHero {
            folder: folder.into(),
            name: folder.into(),
        }),
        |s| {
            listed_for = Some(s.hero.clone());
            s.files = listed.iter().map(|l| save_listed(l)).collect();
        },
        || last.map(str::to_owned),
        |p| opens.contains(&p),
    );
    (load, listed_for)
}

/// Resume behind a shut gate or in the save screen's mode chooses no hero, lists nothing and loads nothing.
#[test]
fn resume_does_nothing_behind_the_gate_or_on_the_save_screen() {
    let shut = world_in(Setting::SaveUnderWay);
    let open = World::default();
    for (case, w, mode) in [("a shut gate", &shut, MODE_LOAD), ("the save screen", &open, MODE_SAVE)] {
        let mut view = resume_view(mode, &["a"], "b");
        let (load, listed) = resume(w, &mut view, Some("p"), &["x"], Some("x"), &["x"]);
        assert_eq!((load, listed), (None, None), "{case}");
        assert_eq!(view.hero, "b", "{case}");
        assert_eq!(view.files[0].load, "stale", "{case}");
    }
}

/// Resume chooses the party's hero where there is one, else the hero list's first, and that hero's saves become the
/// proxy's own list (`ChooseHeroAndRefreshSaves` 0x006D15D0).
#[test]
fn resume_chooses_the_hero_and_lists_its_saves() {
    let w = World::default();
    for mode in [MODE_NONE, MODE_LOAD] {
        let mut view = resume_view(mode, &["first", "second"], "old");
        let (_, listed) = resume(&w, &mut view, Some("party"), &["s1", "s2"], None, &[]);
        assert_eq!(listed.as_deref(), Some("party"), "mode {mode}");
        let files: Vec<_> = view.files.iter().map(|e| e.load.as_str()).collect();
        assert_eq!((view.hero.as_str(), files), ("party", vec!["s1", "s2"]));
        let mut view = resume_view(mode, &["first", "second"], "old");
        let (_, listed) = resume(&w, &mut view, None, &["s1"], None, &[]);
        assert_eq!((listed.as_deref(), view.hero.as_str()), (Some("first"), "first"));
    }
}

/// The save Resume loads, by the chosen hero's list, the last game played and the files that open: the last game
/// played where it opens, of any character; else the list's head where it opens, never a later save; nothing with an
/// empty list (0x006D15E0, `FindResumePath` 0x006CC8C0).
#[test]
fn resume_loads_the_last_game_played_or_the_newest_save() {
    #[rustfmt::skip]
    let cases: &[(&str, &[&str], Option<&str>, &[&str], Option<&str>)] = &[
        // (case, listed, last played, opens, loaded)
        ("the last played opens, not listed", &["head", "older"], Some("other/3"), &["other/3", "head"], Some("other/3")),
        ("no last played: the head", &["head", "older"], None, &["head", "older"], Some("head")),
        ("the last played gone: the head", &["head", "older"], Some("gone"), &["head", "older"], Some("head")),
        ("neither opens, a later save would", &["head", "older"], Some("gone"), &["older"], None),
        ("nothing listed, the last played opens", &[], Some("last"), &["last"], None),
    ];
    let w = World::default();
    for &(case, listed, last, opens, loaded) in cases {
        let mut view = resume_view(MODE_LOAD, &["a"], "");
        let (load, _) = resume(&w, &mut view, None, listed, last, opens);
        assert_eq!(load.as_deref(), loaded, "{case}");
    }
}

/// `FindResumePath` (0x006CC8C0) asks the file test only as far as it must: the last played first, then the head alone.
#[test]
fn the_resume_path_tests_no_more_files_than_it_must() {
    let listed = |loads: &[&str]| crate::gui::views::SaveView {
        hero: "a".into(),
        files: loads.iter().map(|l| save_listed(l)).collect(),
        ..Default::default()
    };
    #[rustfmt::skip]
    let cases: &[(&str, &[&str], Option<&str>, &[&str], Option<&str>, &[&str])] = &[
        // (case, listed, last played, opens, path, files asked)
        ("the last played that opens wins", &["a/1", "a/2"], Some("a/2"), &["a/1", "a/2"], Some("a/2"), &["a/2"]),
        ("no last played: the head alone", &["a/1", "a/2"], None, &["a/1", "a/2"], Some("a/1"), &["a/1"]),
        ("the last played gone: then the head", &["a/1", "a/2"], Some("gone"), &["a/1"], Some("a/1"), &["gone", "a/1"]),
        ("the head shut: no later save", &["a/1", "a/2"], Some("gone"), &["a/2"], None, &["gone", "a/1"]),
        ("an empty list asks the last played alone", &[], Some("gone"), &[], None, &["gone"]),
        ("an empty list and no last played ask nothing", &[], None, &[], None, &[]),
    ];
    for &(case, loads, last, opens, path, asked) in cases {
        let view = listed(loads);
        let tried = std::cell::RefCell::new(Vec::new());
        let got = find_resume_path(
            &view,
            || last.map(str::to_owned),
            |p| {
                tried.borrow_mut().push(p.to_owned());
                opens.contains(&p)
            },
        );
        assert_eq!(got.as_deref(), path, "{case}");
        assert_eq!(tried.into_inner(), asked, "{case}");
    }
}
