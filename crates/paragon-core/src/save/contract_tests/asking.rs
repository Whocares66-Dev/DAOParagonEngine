//! The saves' requirements: the save proxy's answers to a save, a load and a resume (`SaveLoadProxy`), and the
//! save's start (PRESAVE) before the loading mode takes it.

use super::*;
use crate::gui::mode_effects::{LoadKind, LoadRequest, accepts_load_request};
use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
use crate::gui::views::{HeroEntry, PartyHero, SaveEntry, SaveView};
use crate::save::ask::{
    LoadGameAsk, LoadGameMessage, ask_for_save, find_resume_path, load_game_message, module_presave_event,
    raise_module_presave, resume_game, saving_enabled,
};
use crate::scripting::machine::Script;
use std::sync::Arc;

/// The save screen's clicks heard, by their row.
fn clicks(w: &World) -> Vec<i32> {
    w.told_iter::<crate::gui::sound::SoundRequest>()
        .filter_map(|s| match s {
            crate::gui::sound::SoundRequest::Gui { row, column: "Click" } => Some(*row),
            _ => None,
        })
        .collect()
}

/// A case of a save message: the setting, the message's kind and slot, the proxy's next slot, the slot begun at (none:
/// refused), the clicks heard.
struct Save {
    case: &'static str,
    setting: Setting,
    kind: i32,
    slot: i32,
    proxy: i32,
    begun: Option<i32>,
    clicks: &'static [i32],
}

/// When a save is asked for, the save proxy shall immediately begin it at its kind's slot or refuse it, the save
/// screen's click for a manual or quick save heard first. [HandleMessage_SaveGameMessage 0x006D1C60; CanSaveOrLoad
/// 0x006CB740; SavingEnabled 0x006CB6F0]
#[test]
fn a_save_is_begun_at_its_slot_or_refused_with_its_click_first() {
    use GameMode::{Combat, Cutscene, Dead, Dialog, Movie};
    use Setting::*;
    const M: &[i32] = &[0x46];
    const Q: &[i32] = &[0x47];
    const S: Option<i32> = Some(1);
    #[rustfmt::skip]
    let cases = [
        Save { case: "a manual save takes the message's slot", setting: Explore, kind: 0, slot: 7, proxy: 3, begun: Some(7), clicks: M },
        Save { case: "a manual save of slot 0 is taken", setting: Explore, kind: 0, slot: 0, proxy: 3, begun: Some(0), clicks: M },
        Save { case: "a manual save of no slot takes the proxy's next", setting: Explore, kind: 0, slot: -1, proxy: 3, begun: Some(3), clicks: M },
        Save { case: "slot zero returned by a full manual list", setting: Explore, kind: 0, slot: -1, proxy: 0, begun: Some(0), clicks: M },
        Save { case: "the last manual slot", setting: Explore, kind: 0, slot: 500, proxy: 1, begun: Some(500), clicks: M },
        Save { case: "a negative proxy slot is refused, heard", setting: Explore, kind: 0, slot: -1, proxy: -1, begun: None, clicks: M },
        Save { case: "an autosave takes the proxy's autosave slot", setting: Explore, kind: 1, slot: -1, proxy: 2, begun: Some(2), clicks: &[] },
        Save { case: "an autosave's slot 4 is the last", setting: Explore, kind: 1, slot: -1, proxy: 4, begun: Some(4), clicks: &[] },
        Save { case: "an autosave's slot 0 is none", setting: Explore, kind: 1, slot: -1, proxy: 0, begun: None, clicks: &[] },
        Save { case: "an autosave's slot 5 is none", setting: Explore, kind: 1, slot: -1, proxy: 5, begun: None, clicks: &[] },
        Save { case: "a quick save goes to slot 1 whatever the message says", setting: Explore, kind: 2, slot: 9, proxy: 1, begun: S, clicks: Q },
        Save { case: "a quick save is refused unless its slot is 1", setting: Explore, kind: 2, slot: -1, proxy: 2, begun: None, clicks: Q },
        Save { case: "a post-campaign save goes to slot 1", setting: Explore, kind: 3, slot: 7, proxy: 1, begun: S, clicks: &[] },
        Save { case: "a post-campaign save is refused unless its slot is 1", setting: Explore, kind: 3, slot: -1, proxy: 2, begun: None, clicks: &[] },
        Save { case: "a kind above 3 does nothing, not even a click", setting: Explore, kind: 4, slot: 1, proxy: 1, begun: None, clicks: &[] },
        Save { case: "a manual save in combat is refused, heard", setting: Mode(Combat), kind: 0, slot: 1, proxy: 1, begun: None, clicks: M },
        Save { case: "a quick save in combat is refused, heard", setting: Mode(Combat), kind: 2, slot: -1, proxy: 1, begun: None, clicks: Q },
        Save { case: "an autosave in combat is made", setting: Mode(Combat), kind: 1, slot: -1, proxy: 1, begun: Some(1), clicks: &[] },
        Save { case: "a manual save in a conversation is refused", setting: Mode(Dialog), kind: 0, slot: 1, proxy: 1, begun: None, clicks: M },
        Save { case: "an autosave in a conversation is made", setting: Mode(Dialog), kind: 1, slot: -1, proxy: 1, begun: Some(1), clicks: &[] },
        Save { case: "a manual save in a cutscene is refused", setting: Mode(Cutscene), kind: 0, slot: 1, proxy: 1, begun: None, clicks: M },
        Save { case: "a manual save on the death screen is refused", setting: Mode(Dead), kind: 0, slot: 1, proxy: 1, begun: None, clicks: M },
        Save { case: "a manual save in a movie is refused", setting: Mode(Movie), kind: 0, slot: 1, proxy: 1, begun: None, clicks: M },
        Save { case: "a manual save in training is refused", setting: Training, kind: 0, slot: 1, proxy: 1, begun: None, clicks: M },
        Save { case: "an autosave in training is made", setting: Training, kind: 1, slot: -1, proxy: 1, begun: Some(1), clicks: &[] },
        Save { case: "a manual save while a save is under way does nothing", setting: SaveUnderWay, kind: 0, slot: 1, proxy: 1, begun: None, clicks: &[] },
        Save { case: "an autosave while a game loads does nothing", setting: LoadUnderWay, kind: 1, slot: -1, proxy: 1, begun: None, clicks: &[] },
        Save { case: "a quick save while a save is under way does nothing", setting: SaveUnderWay, kind: 2, slot: -1, proxy: 1, begun: None, clicks: &[] },
        Save { case: "a post-campaign save passes a save under way", setting: SaveUnderWay, kind: 3, slot: -1, proxy: 1, begun: S, clicks: &[] },
    ];
    for Save {
        case,
        setting,
        kind,
        slot,
        proxy,
        begun,
        clicks: heard,
    } in cases
    {
        let mut w = world_in(setting);
        let got = ask_for_save(&mut w, kind, slot, proxy, String::new()).map(|a| a.slot);
        assert_eq!(got, begun, "{case}");
        assert_eq!(clicks(&w), heard, "{case}: the clicks");
    }
}

/// A manual save of a slot past 500 clicks and begins. Improvement over the exe (A33): `SaveLoadProxy::HandleMessage`
/// 0x006D1C60 refuses a slot at or past `ManualSlotCount` (501) after the click.
#[test]
fn manual_saves_above_slot_500_click_and_begin() {
    for slot in [501, 10_000] {
        let mut w = world();
        let asked = ask(&mut w, SaveKind::Manual, slot, 1);
        assert_eq!(clicks(&w), [0x46], "slot {slot}");
        assert_eq!(asked.map(|a| a.slot), Some(slot), "slot {slot}");
    }
}

/// RaiseModulePresave (0x005D6C40) sets the type and creator. DeliverNow (0x0064AD80)
/// takes the module as a separate recipient, leaving the target from 0x0069BAC0 intact.
#[test]
fn presave_leaves_the_script_event_target_invalid() {
    let (w, _) = presave_world();
    assert_eq!(module_presave_event(&w).unwrap().target, OBJECT_INVALID);
}

/// When a save is begun, the save proxy shall immediately give it the save screen's description for a manual save and
/// none for any other kind. [HandleMessage_SaveGameMessage 0x006D1C60: 0x006D1DD4]
#[test]
fn only_a_manual_save_keeps_its_description() {
    for (kind, description) in [
        (SaveKind::Manual, "Before the Landsmeet"),
        (SaveKind::Auto, ""),
        (SaveKind::Quick, ""),
        (SaveKind::PostCampaign, ""),
    ] {
        let mut w = world();
        let asked = ask_for_save(&mut w, kind.number(), -1, 1, "Before the Landsmeet".to_owned()).expect("begun");
        assert_eq!(asked.description, description, "{kind:?}");
        assert_eq!(asked.kind, kind);
    }
}

/// Whenever a panel stands over a mode, the save proxy shall answer saving enabled as that mode left it; in any
/// training session, never. [SavingEnabled 0x006CB6F0; GameMode::Enter 0x00694AE0]
#[test]
fn saving_is_enabled_by_the_mode_under_a_menu_and_off_in_training() {
    for (case, under, enabled) in [
        ("a menu over explore", GameMode::Explore, true),
        ("a menu over combat", GameMode::Combat, false),
    ] {
        let mut w = world();
        w.enter_mode(under);
        w.ask_gui_mode();
        update(&mut w, 1.0);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Gui, "{case}");
        assert_eq!(saving_enabled(&w), enabled, "{case}");
    }
    for session in [1, 3, 32] {
        let mut w = world();
        w.interface_mut().training_mode = session;
        assert!(!saving_enabled(&w), "training session {session}");
        let mut ask = |kind: SaveKind| ask_for_save(&mut w, kind.number(), -1, 1, String::new()).is_some();
        assert!(
            !ask(SaveKind::Manual) && ask(SaveKind::Auto),
            "training session {session}"
        );
    }
}

/// Scripts by name, from a table.
struct Table(std::collections::HashMap<String, Arc<Script>>);

impl crate::scripting::events::Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// The module's script `module_core`, printing its event's type, then its creator.
fn module_printer() -> Table {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, INT_TO_STRING, PRINT_OBJECT, PRINT_STRING,
    };
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;
    let action = |command, args| Op::Action { command, args };
    let ops = vec![
        Op::Const(Value::Int(0)),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        Op::Const(Value::Int(0)),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_CREATOR, 1),
        action(PRINT_OBJECT, 2),
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("module_core", ops));
    Table([("module_core".to_owned(), script)].into_iter().collect())
}

/// A world whose module runs `module_core`, a creature `a` other than the hero controlled.
fn presave_world() -> (World, u32) {
    let mut w = world();
    let here = w.place(w.hero()).unwrap().area;
    let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
    assert!(crate::game::party::selection::set_selection(&mut w, a, false));
    let module = w.module();
    w.script_state_mut(module).unwrap().script = "module_core".into();
    (w, a)
}

/// PRESAVE raised: what the module's script printed, whether it was raised, the events left queued.
fn raise(w: &mut World) -> (Vec<String>, bool, usize) {
    let mut scripts = module_printer();
    let mut f = crate::scripting::delivery::functions(w);
    f.game.scripts = Some(&mut scripts);
    let raised = raise_module_presave(&mut f.game);
    let log = f.game.take_printed();
    drop(f);
    (log, raised, w.queue_len())
}

/// When a save begins, the save proxy shall immediately run the module's script with PRESAVE (62), created by the
/// controlled creature, queuing nothing, before the loading mode is entered at the next update.
/// [CClientExoApp::RaiseModulePresave 0x005D6C40: DeliverNow 0x0064AD80; BeginSave 0x005D7FC0]
#[test]
fn a_save_runs_presave_at_once_from_the_controlled_creature_before_the_save_mode() {
    let (mut w, a) = presave_world();
    let before = w.queue_len();
    let (log, raised, queued) = raise(&mut w);
    assert!(raised);
    assert_eq!(log, ["62".to_owned(), format!("{a:x}")]);
    assert_eq!(queued, before, "run, not queued");

    let (mut w, a) = presave_world();
    let asked = ask(&mut w, SaveKind::Manual, 2, 1).expect("begun");
    let presave = module_presave_event(&w).expect("a controlled creature and a module");
    assert_eq!((presave.kind, presave.creator), (62, a));
    w.ask_save(asked);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Explore,
        "asked, not taken in the call"
    );
    update(&mut w, 1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Loading);
    assert!(w.save_worker_mut().is_some());
}

/// If there is no controlled creature or no module, then the save proxy shall never run PRESAVE.
/// [RaiseModulePresave 0x005D6C40: 0x005D6C73, 0x005D6CCA]
#[test]
fn no_presave_without_a_controlled_creature_or_a_module() {
    let (mut no_one, _) = presave_world();
    no_one.party_state_mut().selection.put(&[]);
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

/// If combat is asked for before the loading mode takes a save, then the loading mode shall drop the save at the next
/// update, its PRESAVE already run, and never mark a save as written. [GameModeLoading::AcceptData 0x006C6D90:
/// +0x8C at 0x006C6DEE; BeginSave 0x005D7FC0]
#[test]
fn a_save_over_a_base_mode_that_disables_saving_is_dropped_after_presave() {
    let (mut w, controlled) = presave_world();
    let asked = ask(&mut w, SaveKind::Auto, -1, 1).expect("begun");
    let (log, raised, _) = raise(&mut w);
    assert!(raised);
    assert_eq!(log, ["62".to_owned(), format!("{controlled:x}")]);
    w.set_game_mode(GameMode::Combat, false);
    w.ask_save(asked);
    update(&mut w, 1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Combat, "dropped over combat");
    assert!(!w.save_asked() && w.save_worker_mut().is_none());
    assert!(!w.save_marks().writing());
}

/// A case of a save judged: what is asked, whether the save is accepted.
struct Judged {
    case: &'static str,
    setting: fn(&mut World),
    accepted: bool,
}

/// When a save's request is offered, the loading mode shall accept it only where the base request's mode allows
/// saving, whatever mode is current. [GameModeLoading::AcceptData 0x006C6D90: +0x8C read at 0x006C6DEE, +0x69 at
/// 0x006C6DFE]
#[test]
fn a_save_is_judged_by_the_mode_of_the_base_request_not_the_current_mode() {
    let save = LoadRequest::for_kind(LoadKind::Save as i32, SaveKind::Manual.number());
    #[rustfmt::skip]
    let cases = [
        Judged { case: "a panel over explore", setting: |w| w.enter_mode(GameMode::Gui), accepted: true },
        Judged { case: "combat asked for, explore current", setting: |w| w.set_game_mode(GameMode::Combat, false), accepted: false },
        Judged { case: "in combat", setting: |w| w.enter_mode(GameMode::Combat), accepted: false },
        Judged { case: "explore asked for, combat current", setting: |w| { w.enter_mode(GameMode::Combat); w.set_game_mode(GameMode::Explore, false) }, accepted: true },
    ];
    for Judged {
        case,
        setting,
        accepted,
    } in cases
    {
        let mut w = world();
        setting(&mut w);
        assert_eq!(accepts_load_request(save, w.game_mode_controller()), accepted, "{case}");
    }
}

/// A case of a load message: its slot and kind, what it comes to.
struct Load {
    case: &'static str,
    slot: i32,
    kind: i32,
    asked: LoadGameAsk,
}

/// When a load is asked with the gate open, the save proxy shall immediately click, choose the hero again unless the
/// load screen is up, and load the slot only inside its kind's slots. [HandleMessage_LoadGameMessage 0x006D1E60]
#[test]
fn a_load_is_asked_inside_its_kinds_slots() {
    use LoadGameAsk::{Nothing, Resume, Slot};
    #[rustfmt::skip]
    let cases = [
        Load { case: "a manual load of slot 0", slot: 0, kind: 0, asked: Slot { slot: 0, kind: SaveKind::Manual } },
        Load { case: "the last manual slot", slot: 500, kind: 0, asked: Slot { slot: 500, kind: SaveKind::Manual } },
        Load { case: "a manual load of no slot", slot: -1, kind: 0, asked: Nothing },
        Load { case: "an autoload of slot 4", slot: 4, kind: 1, asked: Slot { slot: 4, kind: SaveKind::Auto } },
        Load { case: "an autoload of slot 5", slot: 5, kind: 1, asked: Nothing },
        Load { case: "a quick load of no slot resumes", slot: -1, kind: 2, asked: Resume },
        Load { case: "a quick load of slot 1", slot: 1, kind: 2, asked: Slot { slot: 1, kind: SaveKind::Quick } },
        Load { case: "a quick load of slot 2", slot: 2, kind: 2, asked: Nothing },
        Load { case: "a post-campaign load of slot 0", slot: 0, kind: 3, asked: Slot { slot: 0, kind: SaveKind::PostCampaign } },
        Load { case: "a post-campaign load of no slot", slot: -1, kind: 3, asked: Nothing },
        Load { case: "a kind above 3", slot: 0, kind: 9, asked: Nothing },
        // The host catalog adds 10 to distinguish read-only original-profile saves (FOLDER_KINDS).
        Load { case: "an original manual load", slot: 4, kind: 10, asked: Slot { slot: 4, kind: SaveKind::Manual } },
        Load { case: "an original autoload", slot: 4, kind: 11, asked: Slot { slot: 4, kind: SaveKind::Auto } },
        Load { case: "an original autoload out of range", slot: 5, kind: 11, asked: Nothing },
        Load { case: "an original quick load", slot: 1, kind: 12, asked: Slot { slot: 1, kind: SaveKind::Quick } },
        Load { case: "an original quick load of -1 does not resume", slot: -1, kind: 12, asked: Nothing },
        Load { case: "an original post-campaign load", slot: 1, kind: 13, asked: Slot { slot: 1, kind: SaveKind::PostCampaign } },
        Load { case: "a kind above 13", slot: 1, kind: 14, asked: Nothing },
    ];
    let w = world();
    for Load {
        case,
        slot,
        kind,
        asked,
    } in cases
    {
        for screen in [MODE_NONE, MODE_SAVE, MODE_LOAD, 7] {
            let r = load_game_message(&w, screen, slot, kind);
            assert_eq!(r.ask, asked, "{case}, screen {screen}");
            assert!(r.click, "{case}: the click plays");
            assert_eq!(r.choose_hero, screen != MODE_LOAD, "{case}, screen {screen}");
        }
    }
}

/// A manual load of a slot past 500 clicks and loads. Improvement over the exe (A33): `SaveLoadProxy::HandleMessage`
/// 0x006D1E60 refuses a slot at or past `ManualSlotCount` (501) before `LoadGameFromSlot`.
#[test]
fn manual_loads_above_slot_500_click_and_load() {
    let w = world();
    for slot in [501, 10_000] {
        for screen in [MODE_NONE, MODE_SAVE, MODE_LOAD, 7] {
            let result = load_game_message(&w, screen, slot, 0);
            assert!(result.click);
            assert_eq!(result.choose_hero, screen != MODE_LOAD);
            let want = LoadGameAsk::Slot {
                slot,
                kind: SaveKind::Manual,
            };
            assert_eq!(result.ask, want, "slot {slot}, screen {screen}");
        }
    }
}

/// If a load is asked while a game loads, a save is written or a transition is asked, then the save proxy shall do
/// nothing, not even a click. [HandleMessage_LoadGameMessage 0x006D1E60; CanSaveOrLoad 0x006CB740]
#[test]
fn a_load_behind_a_shut_gate_does_nothing_at_all() {
    let nothing = LoadGameMessage {
        click: false,
        choose_hero: false,
        ask: LoadGameAsk::Nothing,
    };
    for setting in [Setting::LoadUnderWay, Setting::SaveUnderWay, Setting::TransitionAsked] {
        let w = world_in(setting);
        for (slot, kind) in [(-1, 2), (3, 0), (1, 1)] {
            assert_eq!(
                load_game_message(&w, MODE_LOAD, slot, kind),
                nothing,
                "{setting:?}, slot {slot} kind {kind}"
            );
        }
    }
}

/// A proxy view on `screen` whose hero list is `heroes` (folders), the hero `chosen` and one stale save listed.
fn resume_view(screen: i32, heroes: &[&str], chosen: &str) -> SaveView {
    SaveView {
        mode: screen,
        hero: chosen.into(),
        heroes: heroes
            .iter()
            .map(|f| HeroEntry {
                folder: (*f).into(),
                ..Default::default()
            })
            .collect(),
        files: vec![save_listed("stale")],
        ..Default::default()
    }
}

fn save_listed(load: &str) -> SaveEntry {
    SaveEntry {
        load: load.into(),
        ..Default::default()
    }
}

/// [`resume_game`] with the listing giving `listed` for the hero chosen (and recording that hero), the last game played
/// `last` and the files in `opens` the only ones that open: the path loaded and the hero listed.
fn resume(
    w: &World,
    view: &mut SaveView,
    party_hero: Option<&str>,
    listed: &[&str],
    last: Option<&str>,
    opens: &[&str],
) -> (Option<String>, Option<String>) {
    let mut listed_for = None;
    let load = resume_game(
        w,
        view,
        party_hero.map(|folder| PartyHero {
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

/// If Resume is asked behind a shut gate or on the save screen, then the save proxy shall choose no hero, list nothing
/// and load nothing. [HandleMessage_ResumeGame 0x006D15E0; CanSaveOrLoad 0x006CB740]
#[test]
fn resume_does_nothing_behind_the_gate_or_on_the_save_screen() {
    for (case, setting, screen) in [
        ("a shut gate", Setting::SaveUnderWay, MODE_LOAD),
        ("the save screen", Setting::Explore, MODE_SAVE),
    ] {
        let w = world_in(setting);
        let mut view = resume_view(screen, &["a"], "b");
        let (load, listed) = resume(&w, &mut view, Some("p"), &["x"], Some("x"), &["x"]);
        assert_eq!((load, listed), (None, None), "{case}");
        assert_eq!(view.hero, "b", "{case}");
        assert_eq!(view.files[0].load, "stale", "{case}");
    }
}

/// When Resume is asked, the save proxy shall immediately choose the party's hero, else the hero list's first, and
/// make that hero's saves its list. [ChooseHeroAndRefreshSaves 0x006D15D0]
#[test]
fn resume_chooses_the_hero_and_lists_its_saves() {
    let w = world();
    for screen in [MODE_NONE, MODE_LOAD] {
        let mut view = resume_view(screen, &["first", "second"], "old");
        let (load, listed) = resume(&w, &mut view, Some("party"), &["s1", "s2"], None, &["s1", "stale"]);
        assert_eq!(listed.as_deref(), Some("party"), "screen {screen}");
        assert_eq!(view.hero, "party");
        assert_eq!(load.as_deref(), Some("s1"), "use the refreshed list");
        let mut view = resume_view(screen, &["first", "second"], "old");
        let (_, listed) = resume(&w, &mut view, None, &["s1"], None, &[]);
        assert_eq!((listed.as_deref(), view.hero.as_str()), (Some("first"), "first"));
    }
}

/// A case of Resume's choice: the hero's saves listed, the last game played, the files that open, the path loaded and
/// the files tested, in order.
struct Resumed {
    case: &'static str,
    listed: &'static [&'static str],
    last: Option<&'static str>,
    opens: &'static [&'static str],
    loaded: Option<&'static str>,
    tested: &'static [&'static str],
}

/// When Resume is asked with saves listed, the save proxy shall load the last game played if it opens, else the list's
/// head if it opens, testing in this order: the last played, the head; none listed, nothing. [HandleMessage_ResumeGame
/// 0x006D15E0, FindResumePath 0x006CC8C0]
#[test]
fn resume_loads_the_last_game_played_or_the_newest_save() {
    #[rustfmt::skip]
    let cases = [
        Resumed { case: "the last played that opens, of any character", listed: &["a/1", "a/2"], last: Some("other/3"), opens: &["other/3", "a/1"], loaded: Some("other/3"), tested: &["other/3"] },
        Resumed { case: "no last played: the head alone", listed: &["a/1", "a/2"], last: None, opens: &["a/1", "a/2"], loaded: Some("a/1"), tested: &["a/1"] },
        Resumed { case: "the last played gone: then the head", listed: &["a/1", "a/2"], last: Some("gone"), opens: &["a/1"], loaded: Some("a/1"), tested: &["gone", "a/1"] },
        Resumed { case: "the head shut: no later save", listed: &["a/1", "a/2"], last: Some("gone"), opens: &["a/2"], loaded: None, tested: &["gone", "a/1"] },
        Resumed { case: "an empty list: the last played alone, never loaded", listed: &[], last: Some("last"), opens: &[], loaded: None, tested: &["last"] },
        Resumed { case: "an empty list and no last played test nothing", listed: &[], last: None, opens: &[], loaded: None, tested: &[] },
    ];
    for Resumed {
        case,
        listed,
        last,
        opens,
        loaded,
        tested,
    } in cases
    {
        let view = SaveView {
            hero: "a".into(),
            files: listed.iter().map(|l| save_listed(l)).collect(),
            ..Default::default()
        };
        let tried = std::cell::RefCell::new(Vec::new());
        let got = find_resume_path(
            &view,
            || last.map(str::to_owned),
            |p| {
                tried.borrow_mut().push(p.to_owned());
                opens.contains(&p)
            },
        );
        assert_eq!(got.as_deref(), loaded, "{case}");
        assert_eq!(tried.into_inner(), tested, "{case}");
        let w = world();
        let mut view = resume_view(MODE_LOAD, &["a"], "");
        let (load, _) = resume(&w, &mut view, None, listed, last, opens);
        assert_eq!(load.as_deref(), loaded, "{case}: through Resume");
    }
    let mut view = resume_view(MODE_LOAD, &["a"], "");
    let (load, _) = resume(&world(), &mut view, None, &[], Some("last"), &["last"]);
    assert_eq!(
        load, None,
        "nothing listed: the last played is not loaded though it opens"
    );
}
