//! The death screen's requirements (`GameModeDead`, mode 2; `GUIDeath`): the party raised, the screen's close and the
//! mode's leave, the screens pushed over it; and the script box's answer (the popup layer).

use super::*;
use crate::game_modes::screens::{
    DEATH_RES_PARTY, POPUP_RESULT, death_resurrect, game_mode_dead_leave, gui_death_close, popup_result,
    pushed_over_death,
};
use crate::gui::Interface;
use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;
use crate::scripting::value::OBJECT_INVALID;

/// The death screen up: the pool's world in the death mode, `controlled` the selection.
fn dead(controlled: &str) -> World {
    let mut w = picker_world(&POOL);
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Dead);
    let c = id(&w, controlled);
    w.party_state_mut().selection.put(&[c]);
    w
}

/// When the death screen's resurrect comes in the death mode, the death screen shall immediately queue DEATH_RES_PARTY
/// (61) from and to the module, due now, its one object the controlled creature.
/// [HandleMessage_DeathResurrectPartyMessage 0x0076E400: 0x0076E483, 0x0076E48B, 0x0076E48D, 0x0076E4A3;
/// GetControlledCreature 0x00694990]
#[test]
fn the_resurrect_queues_death_res_party_for_the_controlled_creature() {
    struct Raised {
        case: &'static str,
        controlled: &'static str,
        now: f64,
    }
    #[rustfmt::skip]
    let cases = [
        Raised { case: "the hero controlled", controlled: HERO, now: 0.0 },
        Raised { case: "another member controlled", controlled: "morrigan", now: 0.0 },
        Raised { case: "a later clock", controlled: HERO, now: 12.5 },
    ];
    for Raised { case, controlled, now } in cases {
        let mut w = dead(controlled);
        w.clock_mut().now = now;
        w.interface_mut().captured_on_death = true;
        assert!(death_resurrect(&mut w), "{case}");
        let (module, c) = (w.module(), id(&w, controlled));
        let pending = w.pending_events();
        let [(to, q)] = pending[..] else {
            panic!("{case}: {} events queued, not one", pending.len())
        };
        let e = &q.event;
        assert_eq!(
            (to, e.kind, e.creator, q.at, q.script.as_ref()),
            (module, DEATH_RES_PARTY, module, w.world_ms(), None),
            "{case}"
        );
        assert_eq!(e.data.objects(), [c], "{case}");
        assert!(
            e.data.ints().is_empty() && e.data.floats().is_empty() && e.data.strings().is_empty(),
            "{case}: object 0 alone"
        );
        assert!(
            e.data.vectors().is_empty() && e.resources.is_empty(),
            "{case}: object 0 alone"
        );
        assert_eq!(mode(&w), GameMode::Dead, "{case}");
        assert!(w.interface().captured_on_death, "{case}: CapturedOnDeath left");
    }
}

/// If the resurrect comes with no controlled creature or in another mode than the death mode, then the death screen
/// shall immediately queue nothing. [0x0076E400: the JZ at 0x0076E442; GetCreatureById 0x005D58C0 at 0x005D5CC6; the
/// handler is GameModeDead's]
#[test]
fn a_resurrect_with_no_controlled_creature_or_out_of_the_death_mode_queues_nothing() {
    /// The selection a case gives.
    #[derive(Clone, Copy)]
    enum Selected {
        Nothing,
        Invalid,
        Module,
        Hero,
    }
    struct Refused {
        case: &'static str,
        in_mode: GameMode,
        selected: Selected,
    }
    #[rustfmt::skip]
    let cases = [
        Refused { case: "no selection", in_mode: GameMode::Dead, selected: Selected::Nothing },
        Refused { case: "a selection of no object", in_mode: GameMode::Dead, selected: Selected::Invalid },
        Refused { case: "a selection of no creature", in_mode: GameMode::Dead, selected: Selected::Module },
        Refused { case: "explore", in_mode: GameMode::Explore, selected: Selected::Hero },
        Refused { case: "combat", in_mode: GameMode::Combat, selected: Selected::Hero },
        Refused { case: "a panel", in_mode: GameMode::Gui, selected: Selected::Hero },
        Refused { case: "a conversation", in_mode: GameMode::Dialog, selected: Selected::Hero },
        Refused { case: "a load", in_mode: GameMode::Loading, selected: Selected::Hero },
    ];
    for Refused {
        case,
        in_mode,
        selected,
    } in cases
    {
        let mut w = dead(HERO);
        w.game_mode_controller_mut().set_mode_for_test(in_mode);
        let selection = match selected {
            Selected::Nothing => vec![],
            Selected::Invalid => vec![OBJECT_INVALID],
            Selected::Module => vec![w.module()],
            Selected::Hero => vec![w.hero()],
        };
        w.party_state_mut().selection.put(&selection);
        assert!(!death_resurrect(&mut w), "{case}");
        assert!(w.pending_events().is_empty(), "{case}");
    }
}

/// When the death screen closes, by its own close or the death mode's leave, the death screen shall immediately hold no
/// hint, the movie's hint text gone with it, and leave CapturedOnDeath as it was. [GUIDeath::Close 0x0072E250 at
/// 0x0072E29C; GameModeDead::Leave 0x0076E2D0, CloseDeathScreen 0x00610A90 at 0x0076E309]
#[test]
fn the_death_screen_closes_with_no_hint() {
    /// What closes the screen.
    #[derive(Clone, Copy, PartialEq)]
    enum By {
        TheScreensClose,
        TheModesLeave,
    }
    struct Closed {
        case: &'static str,
        by: By,
        captured: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Closed { case: "the screen's close", by: By::TheScreensClose, captured: false },
        Closed { case: "the screen's close, captured", by: By::TheScreensClose, captured: true },
        Closed { case: "the mode's leave", by: By::TheModesLeave, captured: false },
        Closed { case: "the mode's leave, captured", by: By::TheModesLeave, captured: true },
    ];
    for Closed { case, by, captured } in cases {
        let mut ui = Interface {
            death_hint: Some(20503),
            captured_on_death: captured,
            ..Interface::default()
        };
        let mut tree = Tree {
            death_hint: "Use potions.".into(),
            ..Tree::default()
        };
        if by == By::TheModesLeave {
            game_mode_dead_leave(&mut ui, &mut tree);
            assert!(tree.death_hint.is_empty(), "{case}: the movie's hint text");
        } else {
            gui_death_close(&mut ui);
        }
        assert_eq!(ui.death_hint, None, "{case}");
        assert_eq!(ui.captured_on_death, captured, "{case}");
    }
}

/// When the death mode is left, the death screen shall immediately pop every full-screen screen, each told closed, the
/// top first. [GameModeDead::Leave 0x0076E2D0 at 0x0076E31C; PopAllFullScreens 0x0060F240]
#[test]
fn leaving_the_death_mode_pops_every_full_screen_top_first() {
    struct Popped {
        case: &'static str,
        pushed: &'static [Screen],
        closed: &'static [Screen],
    }
    use Screen::{Options, SaveLoad};
    #[rustfmt::skip]
    let cases = [
        Popped { case: "none up", pushed: &[], closed: &[] },
        Popped { case: "the load screen", pushed: &[SaveLoad], closed: &[SaveLoad] },
        Popped { case: "two, the top first", pushed: &[SaveLoad, Options], closed: &[Options, SaveLoad] },
    ];
    for Popped { case, pushed, closed } in cases {
        let mut ui = Interface::default();
        let mut tree = Tree::default();
        for &screen in pushed {
            tree.full_screens.show_and_push(screen);
        }
        game_mode_dead_leave(&mut ui, &mut tree);
        assert!(!tree.any_screen(), "{case}");
        assert_eq!(tree.top(), Screen::None, "{case}");
        assert_eq!(tree.full_screens.closed(), closed, "{case}");
    }
}

/// Whenever a screen was pushed under the death mode, the death screen shall hold it as its own, asking no panel mode,
/// until no screen is up. [PushGUIScreenMessage 0x00610D20, ShowAndPushScene 0x00610CE0; SetFullScreenGUIMessage
/// 0x0060B260; GameModeDead::Leave 0x0076E2D0 at 0x0076E31C]
#[test]
fn a_screen_pushed_under_the_death_mode_is_its_own_until_none_is_up() {
    /// Whether the screens up are held as the death screen's own.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Held {
        Own,
        NotOwn,
    }
    /// Whether a screen is up.
    #[derive(Clone, Copy, PartialEq)]
    enum Screens {
        Up,
        NoneUp,
    }
    struct Push {
        case: &'static str,
        before: Held,
        in_mode: GameMode,
        screens: Screens,
        after: Held,
    }
    use GameMode::{Dead, Explore, Gui, Loading};
    use Held::{NotOwn, Own};
    use Screens::{NoneUp, Up};
    #[rustfmt::skip]
    let cases = [
        Push { case: "pushed in the death mode", before: NotOwn, in_mode: Dead, screens: Up, after: Own },
        Push { case: "still up while the load closes it", before: Own, in_mode: Loading, screens: Up, after: Own },
        Push { case: "gone, in another mode", before: Own, in_mode: Loading, screens: NoneUp, after: NotOwn },
        Push { case: "gone, in the death mode", before: Own, in_mode: Dead, screens: NoneUp, after: NotOwn },
        Push { case: "none up in the death mode", before: NotOwn, in_mode: Dead, screens: NoneUp, after: NotOwn },
        Push { case: "up in explore", before: NotOwn, in_mode: Explore, screens: Up, after: NotOwn },
        Push { case: "up under a panel", before: NotOwn, in_mode: Gui, screens: Up, after: NotOwn },
    ];
    for case in cases {
        let held = pushed_over_death(case.before == Own, case.in_mode, case.screens == Up);
        assert_eq!(if held { Own } else { NotOwn }, case.after, "{}", case.case);
    }
    let mut ui = Interface::default();
    let mut tree = Tree::default();
    tree.handle_message_push_gui_screen_message(Screen::SaveLoad.name());
    assert!(
        pushed_over_death(false, GameMode::Dead, tree.any_screen()),
        "the death movie's load screen"
    );
    assert_eq!(tree.top(), Screen::SaveLoad);
    game_mode_dead_leave(&mut ui, &mut tree);
    assert!(!tree.up(Screen::SaveLoad), "popped by the leave");
}

/// When a script box's button is pressed, the popup layer shall immediately make POPUP_RESULT (76) for the module from
/// the controlled creature, carrying the owner, the row, the button and the input. [ScriptDialogResultMessage
/// 0x007098C0; GetControlledCreatureId 0x005D5CA0]
#[test]
fn a_script_boxs_button_makes_popup_result_for_the_module() {
    struct Answer {
        case: &'static str,
        controlled: &'static str,
        row: i32,
        button: i32,
        input: &'static str,
    }
    #[rustfmt::skip]
    let cases = [
        Answer { case: "the hero controlled", controlled: HERO, row: 1, button: 2, input: "Barkspawn" },
        Answer { case: "another member controlled", controlled: "morrigan", row: 7, button: 0, input: "" },
    ];
    for Answer {
        case,
        controlled,
        row,
        button,
        input,
    } in cases
    {
        let mut w = picker_world(&POOL);
        let c = id(&w, controlled);
        crate::game::party::selection::set_selection(&mut w, c, false);
        let owner = w.module();
        let e = popup_result(&w, owner, row, button, input).expect(case);
        assert_eq!((e.kind, e.target, e.creator), (POPUP_RESULT, w.module(), c), "{case}");
        assert_eq!(
            (
                e.data.objects().to_vec(),
                e.data.ints().to_vec(),
                e.data.strings().to_vec()
            ),
            (vec![owner], vec![row, button], vec![input.to_owned()]),
            "{case}"
        );
    }
}

/// If a script box's button is pressed with no module, then the popup layer shall immediately make no event.
/// [ScriptDialogResultMessage 0x007098C0: GetModule 0x005D4FC0, the JZ at 0x007098F8]
#[test]
fn with_no_module_a_script_boxs_button_makes_nothing() {
    let mut w = picker_world(&POOL);
    let owner = w.hero();
    w.ecs_mut().resource_mut::<crate::world::ActiveModule>().0 = OBJECT_INVALID;
    assert!(popup_result(&w, owner, 1, 2, "").is_none());
}
