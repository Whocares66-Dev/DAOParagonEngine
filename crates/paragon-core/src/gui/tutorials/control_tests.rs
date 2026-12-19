use super::{Consume, GameMode, Tutorial, TutorialControl, Waiting};
use crate::world::World;

fn page(title: u32, codex: &str) -> Tutorial {
    Tutorial {
        title,
        text: 0,
        codex: codex.into(),
        allow_pausing: false,
    }
}

fn titles(t: &TutorialControl) -> Vec<u32> {
    t.entries.iter().map(|e| e.title).collect()
}

#[test]
fn an_insert_below_the_size_goes_at_that_index_and_moves_the_rest_up() {
    let mut t = TutorialControl {
        entries: vec![page(1, "a"), page(2, "a"), page(3, "b"), page(4, "c")],
        ..TutorialControl::default()
    };
    // The first entry of another codex than "a" is at index 2: the new one goes there.
    t.add_tutorial(page(5, "a"), GameMode::Explore);
    assert_eq!(titles(&t), [1, 2, 5, 3, 4]);
}

#[test]
fn each_add_adds_one_entry_and_replaces_none() {
    let mut t = TutorialControl::default();
    t.add_tutorial(page(1, "a"), GameMode::Explore);
    assert_eq!(t.entries, [page(1, "a")], "an empty list: the sole entry");
    t.add_tutorial(page(1, "a"), GameMode::Explore);
    assert_eq!(t.entries, [page(1, "a"), page(1, "a")]);
    t.add_tutorial(page(1, "b"), GameMode::Explore);
    assert_eq!(t.entries, [page(1, "b"), page(1, "a"), page(1, "a")]);
}

#[test]
fn enabled_follows_the_game_mode() {
    let mut world = World::default();
    let enabled = |w: &World| w.interface().tutorials.enabled;
    assert!(!enabled(&world));
    world.ask_and_take(GameMode::Combat, false);
    assert!(enabled(&world));
    world.ask_and_take(GameMode::Explore, false);
    assert!(enabled(&world));
    // Into the GUI mode: kept; out of it into dialogue: off.
    world.ask_and_take(GameMode::Gui, false);
    assert!(enabled(&world));
    world.ask_and_take(GameMode::Dialog, false);
    assert!(!enabled(&world));
    // The conversation's end (`MarkFinished`: it takes no request before) back to explore: on; leaving it for a
    // cutscene: off.
    world.leave_dialogue();
    assert!(enabled(&world));
    world.ask_and_take(GameMode::Cutscene, false);
    assert!(!enabled(&world));
    // The cut's end (`MarkFinished`: it takes no request before), then the GUI mode, and explore asked under it: on
    // throughout.
    world.leave_cutscene();
    world.ask_and_take(GameMode::Gui, false);
    world.ask_and_take(GameMode::Explore, false);
    assert!(enabled(&world));
    // The GUI mode, interruptible, left for the start menu.
    world.ask_and_take(GameMode::Pregame, false);
    assert!(!enabled(&world));
}

/// `GUIMainMenu::OnShow` 0x0072E130 then the menu's close: the flag stays off while the menu is up, and leaving the
/// GUI mode (0x007188C0) back to explore turns it on again with explore's enter (0x0070E820).
#[test]
fn the_tutorials_come_back_when_the_escape_menu_closes_to_explore() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Combat, false);
    world.ask_and_take(GameMode::Explore, false);
    world.enter_gui_mode(false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    assert!(world.interface().tutorials.enabled);
    world.gui_main_menu_on_show();
    assert!(!world.interface().tutorials.enabled);
    // A tutorial added under the menu: kept, not shown, no pause outside explore or combat.
    let current = world.game_mode_controller().mode();
    world.interface_mut().tutorials.add_tutorial(page(1, "a"), current);
    assert!(!world.interface().tutorials.enabled);
    assert!(!world.interface().tutorials.paused);
    assert_eq!(world.interface().tutorials.entries.len(), 1);
    world.leave_gui_mode();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(world.interface().tutorials.enabled);
}

/// `GUIMainMenu::OnShow` 0x0072E130 with no module (`GetModule` null, the jump at 0x0072E140 past `SetEnabled`):
/// the tutorials are left as they were.
#[test]
fn with_no_module_the_escape_menus_show_leaves_the_tutorials() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Combat, false);
    assert!(world.interface().tutorials.enabled);
    let module = world.module();
    world.destroy(module);
    assert!(world.get(module).is_none());
    world.gui_main_menu_on_show();
    assert!(world.interface().tutorials.enabled);
    assert_eq!(world.interface().hud, crate::gui::views::Hud::Down);
    assert!(!world.interface().hud_closed);
}

/// `GUIMainMenu::OnShow` 0x0072E130 writes only the enabled flag (`SetEnabled` 0x00692E60: the control's +0x74):
/// the pages, the control's pause and the training step stay, and a second show changes nothing.
#[test]
fn the_escape_menus_show_touches_only_the_enabled_flag() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Combat, false);
    let waiting = Waiting {
        step: 2,
        kind: 5,
        event: 0,
    };
    {
        let t = &mut world.interface_mut().tutorials;
        t.entries = vec![page(1, "x"), page(2, "y")];
        t.paused = true;
        t.waiting = waiting;
    }
    assert!(world.interface().tutorials.enabled);
    let show = world.interface().tutorials.show;
    for _ in 0..2 {
        world.gui_main_menu_on_show();
        let t = &world.interface().tutorials;
        assert!(!t.enabled);
        assert_eq!(titles(t), [1, 2]);
        assert!(t.paused);
        assert_eq!(t.waiting, waiting);
        assert_eq!(t.show, show);
    }
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
}

/// `GameModeCombat::Leave` (0x0076E630) runs explore's leave (the CALL 0x00711480 at 0x0076E69C) with the mode left
/// for: combat left for the start menu (8, neither 3 nor 9) turns the tutorials off (`SetEnabled(0)` at
/// 0x0071150B).
#[test]
fn combat_left_for_the_start_menu_turns_the_tutorials_off() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Combat, false);
    assert!(world.interface().tutorials.enabled);
    world.ask_and_take(GameMode::Pregame, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert!(!world.interface().tutorials.enabled);
}

/// `GameModeGUI::Leave` (0x007188C0): `SetEnabled(0)` (0x0071898A) whatever the mode left for. Into a conversation
/// or a load the flag stays off; into explore or combat their enter (0x0070E820) turns it on again.
#[test]
fn gui_leave_0x007188c0_turns_the_tutorials_off_but_explore_or_combat_turns_them_on() {
    for (next, force) in [(GameMode::Dialog, false), (GameMode::Loading, true)] {
        let mut world = World::default();
        world.ask_and_take(GameMode::Combat, false);
        world.ask_and_take(GameMode::Explore, false);
        world.enter_gui_mode(false);
        assert!(
            world.interface().tutorials.enabled,
            "the GUI mode's enter keeps the flag"
        );
        world.ask_and_take(next, force);
        assert_eq!(world.game_mode_controller().mode(), next);
        assert!(!world.interface().tutorials.enabled, "{next:?}");
    }
    for base in [GameMode::Explore, GameMode::Combat] {
        let mut world = World::default();
        world.ask_and_take(GameMode::Combat, false);
        world.ask_and_take(base, false);
        world.enter_gui_mode(false);
        world.gui_main_menu_on_show();
        assert!(!world.interface().tutorials.enabled);
        world.leave_gui_mode();
        assert_eq!(world.game_mode_controller().mode(), base);
        assert!(world.interface().tutorials.enabled, "{base:?}");
    }
}

/// `GameModeGUI::Leave` (0x007188C0, 0x007189A4): the game is unpaused (`SetPaused(0, 0)` at 0x007189B3) only where
/// it was not already paused at the mode's enter (+0x94); entered paused, the leave leaves the pause.
#[test]
fn gui_leave_0x007188c0_unpauses_only_what_its_enter_paused() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, false);
    world.enter_gui_mode(false);
    assert!(world.leave_gui_mode(), "entered unpaused: the leave unpauses");
    world.enter_gui_mode(true);
    assert!(!world.leave_gui_mode(), "entered paused: the pause stays");
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
}

/// `GameModeGUI::Leave` (0x007188C0) is the controller's call on any switch out of mode 3: a conversation taking
/// the mode makes the leave (the tutorials off), and the screens' later close finds the mode no longer 3 and makes
/// no second one (`World::finish_gui_mode` answers no unpause of its own and leaves the conversation's mode).
#[test]
fn gui_leave_0x007188c0_is_made_once_when_another_mode_takes_the_gui_mode() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Combat, false);
    world.ask_and_take(GameMode::Explore, false);
    world.enter_gui_mode(false);
    assert!(world.interface().tutorials.enabled);
    world.ask_and_take(GameMode::Dialog, false);
    assert!(!world.interface().tutorials.enabled);
    assert!(!world.leave_gui_mode());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert!(!world.interface().tutorials.enabled);
}

/// A full-screen screen stands for the GUI mode (#200): the world map's travel leaves it for the load, so the box
/// is off through a conversation the new area starts at once, and on again in explore; a screen closed back to
/// explore keeps it.
#[test]
fn the_world_maps_travel_leaves_the_gui_mode() {
    let mut world = World::default();
    let enabled = |w: &World| w.interface().tutorials.enabled;
    world.ask_and_take(GameMode::Combat, false);
    world.ask_and_take(GameMode::Explore, false);
    world.enter_gui_mode(false);
    assert!(enabled(&world));
    // The travel's load, then the arrival's conversation, the map gone after the load, then explore.
    world.ask_and_take(GameMode::Loading, true);
    assert!(!enabled(&world));
    world.ask_and_take(GameMode::Dialog, true);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Loading,
        "the load takes none"
    );
    world.leave_loading();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    world.leave_gui_mode();
    assert!(!enabled(&world));
    world.leave_dialogue();
    assert!(enabled(&world));
    // The map closed with no travel: the GUI mode left for explore.
    world.enter_gui_mode(false);
    world.leave_gui_mode();
    assert!(enabled(&world));
}

/// AddTutorial 0x00693F10: the codex compare is `wstring::compare != 0` (0x004C0E50), case-sensitive: a resref
/// differing only in case is another codex, so the page goes before it.
#[test]
fn the_codex_compare_is_case_sensitive() {
    let mut t = TutorialControl::default();
    t.add_tutorial(page(1, "tut"), GameMode::Explore);
    t.add_tutorial(page(2, "TUT"), GameMode::Explore);
    assert_eq!(titles(&t), [2, 1]);
}

fn pausing(title: u32) -> Tutorial {
    Tutorial {
        allow_pausing: true,
        ..page(title, "a")
    }
}

/// AddTutorial (0x00693F10) always adds the page. Only a pausing page in explore or combat
/// marks the control paused and asks the world to pause (0x006940DD..0x006940EC).
#[test]
fn tutorial_pause_depends_on_the_page_and_mode() {
    for (mode, entry, pauses) in [
        (GameMode::Explore, pausing(1), true),
        (GameMode::Combat, pausing(1), true),
        (GameMode::Combat, page(1, "a"), false),
        (GameMode::Dialog, pausing(1), false),
        (GameMode::Gui, pausing(1), false),
        (GameMode::Cutscene, pausing(1), false),
        (GameMode::Loading, pausing(1), false),
    ] {
        let mut t = TutorialControl::default();
        assert_eq!(t.add_tutorial(entry, mode), pauses, "{mode:?}");
        assert_eq!(t.paused, pauses, "{mode:?}");
        assert_eq!(titles(&t), [1], "{mode:?}");
    }
}

/// +0x84 is only ever written 1 by the add (0x006940DD): a later page that does not pause keeps the control's
/// pause, and the consume that empties the list then lifts it.
#[test]
fn an_add_never_clears_the_controls_pause() {
    let mut t = TutorialControl::default();
    t.add_tutorial(pausing(1), GameMode::Explore);
    t.add_tutorial(page(2, "a"), GameMode::Explore);
    t.add_tutorial(pausing(3), GameMode::Dialog);
    assert!(t.paused);
    assert!(t.consume_in(Consume::All, GameMode::Explore));
}

/// The tree's view of a control, as the host's refresh fills it (crates/paragon/src/ui/tutorials.rs `refresh`).
fn tree_of(t: &TutorialControl) -> crate::gui::tree::Tree {
    use crate::gui::panels::tutorials::{Entry, View};
    crate::gui::tree::Tree {
        tutorials: View {
            enabled: t.enabled,
            entries: t
                .entries
                .iter()
                .map(|e| Entry {
                    title: e.title.to_string(),
                    text: e.text.to_string(),
                    codex: e.codex.clone(),
                })
                .collect(),
            training_step: t.training_step(),
        },
        ..crate::gui::tree::Tree::default()
    }
}

/// TutorialControl::TutorialControl 0x006939E0: the list (+0x58) is made from an empty vector (0x00693A3A); +0x74
/// from a byte of 0 (0x00693A60); +0x84 = 0 (0x00693A74), so a consume that empties the list lifts no pause the
/// control never took; +0x88, +0x8C, +0x9C and +0xA0 from 0 (0x00693A7A..0x00693A9D): no step, no event waited for,
/// so SendEvent sends nothing: the type is compared, 0 too, but the training mode (+0x88) is 0 (0x00693A7A,
/// 0x006932D3).
#[test]
fn a_new_control_is_empty_off_not_pausing_and_waits_for_no_training_event() {
    let mut t = TutorialControl::default();
    assert!(t.entries.is_empty());
    assert!(!t.enabled);
    assert!(!t.paused);
    t.entries = vec![page(1, "a")];
    assert!(!t.consume_in(Consume::All, GameMode::Explore));
    assert_eq!(t.waiting, Waiting::default());
    assert_eq!(t.training_step(), 0);
    let mode = World::default().interface().training_mode;
    assert_eq!(mode, 0);
    for kind in [0, 5, crate::world::TRAINING_UNPAUSE] {
        assert_eq!(t.send_event(mode, kind, 0), None, "event {kind}");
    }
}

/// SetTrainingMode (0x00692E90) clears waitEventKind and waitEventArg to zero. SendEvent
/// (0x00693290) compares the type directly, even before BeginTrainingStep sets a new kind.
#[test]
fn training_before_the_first_step_accepts_event_type_zero() {
    use crate::scripting::commands::names::SET_TRAINING_MODE;
    use crate::scripting::value::Value::Int;
    let (mut world, _) = crate::test_support::world();
    let hero = world.hero();
    crate::test_support::call(&mut world, hero, SET_TRAINING_MODE, &[Int(2)]);
    let ui = world.interface();
    assert_eq!(ui.training_mode, 2);
    assert_eq!(ui.tutorials.send_event(ui.training_mode, 0, 0), Some(2));
}

/// The attribute the constructor files as TrainingStep (+0x8C, 0x00693B95) is the one the script commands write:
/// BeginTrainingStep stores its step through the attribute's setter (0x006931B8), SetTrainingMode to the mode
/// already set leaves it (the jump at 0x00692F00), and a change of mode sets it back to 0 (0x00692F18).
#[test]
fn the_tokens_training_step_follows_the_script_commands() {
    use crate::scripting::commands::names::{BEGIN_TRAINING_STEP, SET_TRAINING_MODE};
    use crate::scripting::value::Value::Int as I;
    use crate::test_support::call;
    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    let step = |w: &World| tree_of(&w.interface().tutorials).get("Tutorials.TrainingStep");
    call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
    assert_eq!(w.interface().training_mode, 3);
    assert_eq!(step(&w).as_deref(), Some("0"));
    call(&mut w, hero, BEGIN_TRAINING_STEP, &[I(4), I(7)]);
    assert_eq!(step(&w).as_deref(), Some("4"));
    call(&mut w, hero, SET_TRAINING_MODE, &[I(3)]);
    assert_eq!(step(&w).as_deref(), Some("4"), "the same mode resets nothing");
    call(&mut w, hero, SET_TRAINING_MODE, &[I(0)]);
    assert_eq!(step(&w).as_deref(), Some("0"));
}

/// Enabled (+0x74, 0x00693B36) reads the flag, 0 at first; TutorialList (+0x58, 0x00693AD5) reads the list.
#[test]
fn the_tokens_enabled_and_list_read_the_control() {
    let mut t = TutorialControl::default();
    let tree = tree_of(&t);
    assert_eq!(tree.get("Tutorials.Enabled").as_deref(), Some("0"));
    assert_eq!(tree.get("Tutorials.TutorialList.0.CodexResRef"), None);
    t.enabled = true;
    t.entries = vec![page(1, "x"), page(2, "y")];
    let tree = tree_of(&t);
    assert_eq!(tree.get("Tutorials.Enabled").as_deref(), Some("1"));
    assert_eq!(tree.get("Tutorials.TutorialList.1.CodexResRef").as_deref(), Some("y"));
}

fn paused_with(titles: &[u32]) -> TutorialControl {
    TutorialControl {
        entries: titles.iter().map(|&t| page(t, "a")).collect(),
        paused: true,
        ..TutorialControl::default()
    }
}

/// ConsumeTutorial (0x00693630) removes the head or repeats until empty. The flag clears only
/// on taking the last entry, and only explore and combat also request the world's unpause.
#[test]
fn consume_preserves_order_and_releases_the_pause_only_when_empty() {
    use GameMode::{Combat, Cutscene, Dialog, Explore, Gui};
    for (mode, what, pages, left, unpause) in [
        (Explore, 0, &[1, 2, 3][..], &[2, 3][..], false),
        (Explore, 1, &[1, 2, 3, 4], &[], true),
        (Combat, 0, &[1, 2], &[2], false),
        (Explore, 0, &[1], &[], true),
        (Combat, 0, &[1], &[], true),
        (Explore, 1, &[1, 2], &[], true),
        (Combat, 1, &[1, 2], &[], true),
        (Dialog, 1, &[1, 2], &[], false),
        (Gui, 1, &[1, 2], &[], false),
        (Cutscene, 1, &[1, 2], &[], false),
    ] {
        let mut t = paused_with(pages);
        assert_eq!(t.consume_in(Consume::of(what), mode), unpause, "{mode:?} {pages:?}");
        assert_eq!(titles(&t), left, "{mode:?} {pages:?}");
        assert_eq!(t.paused, !left.is_empty(), "{mode:?} {pages:?}");
    }
}

/// An empty list jumps straight to the return (0x00693650..0x00693663): no flag cleared, no unpause.
#[test]
fn consume_on_an_empty_list_changes_nothing() {
    for what in [Consume::Head, Consume::All] {
        let mut t = paused_with(&[]);
        assert!(!t.consume_in(what, GameMode::Explore));
        assert!(t.paused, "the flag is cleared only after an entry is taken");
        assert!(t.entries.is_empty());
    }
}

/// +0x84 clear (0x006936D3): an emptied list does not unpause a game the control did not pause.
#[test]
fn an_emptied_list_without_the_controls_pause_does_not_unpause() {
    let mut t = paused_with(&[1, 2]);
    t.paused = false;
    assert!(!t.consume_in(Consume::All, GameMode::Explore));
    assert!(!t.paused);
    assert!(t.entries.is_empty());
}

/// The unpause is SetPaused(0, byPlayer 0) (0x006936FA): a training mode refuses it (0x005D6780), the game stays
/// paused.
#[test]
fn a_training_mode_refuses_the_consumes_unpause() {
    let mut world = World::default();
    world.set_paused(true, false);
    world.interface_mut().training_mode = 2;
    world.interface_mut().tutorials.entries = vec![page(1, "a")];
    world.interface_mut().tutorials.paused = true;
    world.consume_tutorial(Consume::All);
    assert!(world.interface().tutorials.entries.is_empty());
    assert!(!world.interface().tutorials.paused);
    assert!(world.paused());
    // A refused unpause reaches RefreshPopup (0x006931E0). This also catches a skipped SetPaused.
    assert_eq!(world.told::<crate::gui::views::Invoke>().len(), 1);
    // Outside a training mode the same unpause goes on.
    world.interface_mut().training_mode = 0;
    assert!(world.set_paused(false, false));
    assert!(!world.paused());
}

/// A consume touches only the list and the pause flag: nothing is marked seen, no codex entry, the rest of the
/// control stays.
#[test]
fn a_consume_touches_only_the_list_and_the_pause_flag() {
    let mut t = paused_with(&[1, 2]);
    t.enabled = true;
    t.show = false;
    t.waiting = Waiting {
        step: 1,
        kind: 5,
        event: 0,
    };
    let before = t.clone();
    t.consume_in(Consume::All, GameMode::Explore);
    assert_eq!(
        (t.enabled, t.show, t.waiting),
        (before.enabled, before.show, before.waiting)
    );
}

/// Leaving explore into the GUI mode does nothing; into loading, nothing only if the controller call answers 3.
#[test]
fn leaving_explore_into_loading_asks_the_controller() {
    let mut t = TutorialControl::default();
    for (new, answer, on) in [
        (GameMode::Gui, 0, true),
        (GameMode::Loading, 3, true),
        (GameMode::Loading, 0, false),
    ] {
        t.enabled = true;
        t.mode_changed_by(GameMode::Explore, new, answer);
        assert_eq!(t.enabled, on, "into {new:?}, answer {answer}");
    }
}

/// `GameModeExplore::Enter` (0x0070E820) enables tutorials unconditionally, including on forced same-mode re-entry
/// (`Explore -> Explore` or `Combat -> Combat`) after `GUIMainMenu::OnShow` disabled them.
#[test]
fn mode_changed_by_re_enables_tutorials_on_same_mode_explore_or_combat_reentry() {
    for mode in [GameMode::Explore, GameMode::Combat] {
        let mut t = TutorialControl::default();
        assert!(!t.enabled);
        t.mode_changed_by(mode, mode, 0);
        assert!(t.enabled, "{mode:?} -> {mode:?}");
    }
    let mut t = TutorialControl::default();
    t.mode_changed_by(GameMode::Dialog, GameMode::Dialog, 0);
    assert!(!t.enabled);
}

/// `TutorialControl::AddTutorial` (0x00693F10): adding a tutorial increments `popup_generation`, and
/// `Tree::sync_tutorials_popup` reopens `Screen::PopupLayer` if closed without pushing it onto the full-screen stack.
#[test]
fn add_tutorial_signals_reopening_closed_popup_layer() {
    use crate::gui::full_screen::Screen;

    let mut control = TutorialControl::default();
    let mut tree = crate::gui::tree::Tree::default();
    assert!(!tree.up(Screen::PopupLayer));
    assert!(!tree.sync_tutorials_popup(control.popup_generation));
    assert!(!tree.up(Screen::PopupLayer));

    control.add_tutorial(page(1, "a"), GameMode::Explore);
    assert_eq!(control.popup_generation, 1);
    assert!(tree.sync_tutorials_popup(control.popup_generation));
    assert!(tree.up(Screen::PopupLayer));
    assert!(!tree.full_screens.ids().contains(&Screen::PopupLayer));

    // Syncing again with the same generation or while PopupLayer is already up does nothing.
    assert!(!tree.sync_tutorials_popup(control.popup_generation));
    control.add_tutorial(page(2, "a"), GameMode::Explore);
    assert!(!tree.sync_tutorials_popup(control.popup_generation));
    assert!(tree.up(Screen::PopupLayer));
}
