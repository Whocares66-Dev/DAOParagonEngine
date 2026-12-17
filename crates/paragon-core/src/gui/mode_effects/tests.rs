use super::*;
use crate::game::party::selection::controlled;
use crate::gui::game_mode::GameMode;
use crate::gui::tree::Tree;
use crate::math::Vec3;

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// ReturnToStartMenu (0x005DD310) probes the module's credits if there is a module.
/// It falls back to dao without another resource lookup.
#[test]
fn return_to_start_menu_uses_the_modules_credits_only_if_present() {
    for (module, language, probe, present, expected) in [
        (None, "en-us", None, false, "dao_en-us.cre"),
        (
            Some("My Campaign"),
            "de-de",
            Some("mycampaign_de-de.cre"),
            true,
            "mycampaign_de-de.cre",
        ),
        (
            Some("Single Player"),
            "en-us",
            Some("singleplayer_en-us.cre"),
            false,
            "dao_en-us.cre",
        ),
    ] {
        let asked = std::cell::Cell::new(false);
        let name = return_to_start_menu_credits_name(module, language, |file| {
            assert_eq!(Some(file), probe);
            assert!(!asked.replace(true), "only one probe");
            present
        });
        assert_eq!(asked.get(), probe.is_some());
        assert_eq!(name, expected);
    }
}

/// `GameModeFlyCam::Leave` (0x0076D560): the camera's slot 0x18 (0x0076D5F6) is given near 0.25 (0x00AFF3E8) and
/// far 4000 (0x00ADEEAC) on leaving the fly camera for any mode; not the area camera's own near. Only the fly
/// camera's Leave (and its Enter) sets the planes: a stay in it or a switch between other modes sets none.
#[test]
fn game_mode_fly_cam_leave_0x0076d560_sets_near_and_far() {
    for next in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Loading,
    ] {
        assert_eq!(
            fly_cam_clip_change(Some(GameMode::FlyCam), next),
            Some((0.25, 4000.0)),
            "{next:?}"
        );
    }
    assert_ne!(fly_cam_clip(false).0, crate::camera::AREA_NEAR);
    assert_eq!(fly_cam_clip_change(Some(GameMode::FlyCam), GameMode::FlyCam), None);
    assert_eq!(fly_cam_clip_change(Some(GameMode::Explore), GameMode::Gui), None);
    assert_eq!(fly_cam_clip_change(Some(GameMode::Dialog), GameMode::Explore), None);
    assert_eq!(fly_cam_clip_change(None, GameMode::Explore), None);
}

/// 0x0071F8D0, 0x0071F8D7, 0x0071F8DF: each CR followed by an LF counts one; 0x0071F8D5, 0x0071F8DD: a lone CR, a
/// lone LF and LF CR count nothing; 0x0071F8CA, 0x0071F8E5: the last unit is never a pair's start, so a trailing CR
/// counts nothing; 0x0071F8CA SUB EDX,1 then 0x0071F8CD JZ: a text of one unit counts 0; 0x0071F8E2: the scan steps
/// one unit at a time, so adjacent pairs each count, and a pair ending the text counts; 0x0071F8C6: the count
/// starts at 0 and only a pair raises it.
#[test]
fn count_newlines_counts_each_cr_lf_pair_and_nothing_else() {
    let (cr, lf) = (0xD, 0xA);
    let a = u16::from(b'a');
    assert_eq!(count_newlines(&[a, cr, lf, a, a, cr, lf, a]), 2, "two pairs");
    for (case, text, pairs) in [
        ("credits lines", "Producer\r\nDesigner\r\nWriter", 2),
        ("lone CR, lone LF, LF CR", "a\rb\nc\n\rd", 0),
        ("trailing CR", "a\r\nb\r", 1),
        ("adjacent pairs", "\r\n\r\n", 2),
        ("CR CR LF LF", "\r\r\n\n", 1),
        ("no pair", "Dragon Age", 0),
    ] {
        assert_eq!(count_newlines(&utf16(text)), pairs, "{case}");
    }
    assert_eq!(count_newlines(&[cr]), 0, "one CR");
    assert_eq!(count_newlines(&[lf]), 0, "one LF");
}

/// `CameraRig::SetCollisionMode(0, true)` (0x006C2890) is called by the loading mode's enter (0x006C596D),
/// character creation's (0x00719675, reached by creation and the level-up alike: both screens' paths join at
/// 0x0071966F), the dialogue mode's (`GameModeDialog::Enter` 0x0068FE40, at 0x0068FEDB, on both paths of
/// `PlayStartLine`'s answer), the cutscene mode's (`GameModeCutscene::Enter` 0x00692980, directly and through
/// `SetCutscenePlayer` 0x006C4AF0), the death mode's (`GameModeDead::Enter` 0x0076E0F0) and the fly camera's
/// (`GameModeFlyCam::Enter` 0x0076D4A0): each clears the pull-in, so the camera a cut, the death screen or the fly
/// camera shows is not drawn toward the orbit's centre by the explore view's pull. Explore's enter (0x0070E820)
/// calls no `SetCollisionMode`: the pull-in is left as it is. The party picker's enter
/// (`GameModePartyPicker::Enter` 0x0076CF40) and combat's (`GameModeCombat::Enter` 0x0076E5B0, explore's enter and
/// its input group) call none either: the picker's clear is its stage camera's (`SetStageCamera` 0x007672C0), made
/// from its update once the cover is up.
#[test]
fn the_enters_that_clear_the_cameras_pull_in_are_the_exes() {
    for mode in [
        GameMode::Loading,
        GameMode::CharGen,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Dead,
        GameMode::FlyCam,
    ] {
        assert!(enter_clears_pull_in(mode), "{mode:?} clears");
    }
    for mode in [GameMode::Explore, GameMode::PartyPicker, GameMode::Combat] {
        assert!(!enter_clears_pull_in(mode), "{mode:?} leaves");
    }
}

/// `GameModeLoading::Enter` (0x006C5950, 0x006C59BB): only a load of kind 3 (+0x84 against 3, 0x006C5991) entered
/// from the dialogue or the cutscene (5 or 4, 0x006C59AD and 0x006C59B2) re-targets the camera: both tests must
/// hold; every other kind and every other left mode leaves the camera's target.
#[test]
fn game_mode_loading_enter_retargets_the_camera_for_kind_three_from_dialogue_or_cutscene() {
    for left in [GameMode::Dialog, GameMode::Cutscene] {
        assert!(loading_enter_retargets_camera(left, 3));
        assert!(!loading_enter_retargets_camera(left, 4));
    }
    for left in [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Gui,
        GameMode::Dead,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
        GameMode::FlyCam,
        GameMode::Fixed,
    ] {
        assert!(!loading_enter_retargets_camera(left, 3), "{left:?}");
    }
    for kind in [0, 2, 4, 5, 6, 7, 8] {
        for left in [GameMode::Dialog, GameMode::Cutscene] {
            assert!(!loading_enter_retargets_camera(left, kind), "kind {kind} from {left:?}");
        }
    }
}

/// FailLoad (0x006C5A60) chooses a reason by error code and a fallback string by load kind.
#[test]
fn a_failed_load_names_its_message_by_code_then_kind() {
    // A bad save: its own string whatever the kind.
    assert_eq!(
        fail_load(2, FAIL_BAD_SAVE),
        LoadFailure {
            reason: Some("BAD SAVE GAME"),
            string: 0x5B697
        }
    );
    assert_eq!(fail_load(8, FAIL_VERSION).string, 0x609F7);
    assert_eq!(fail_load(7, FAIL_CHARACTER).string, 0x609F7);
    // The area's codes keep the kind's: a game load's or an area change's.
    assert_eq!(fail_load(2, FAIL_LOAD_AREA).string, 0x609F6);
    assert_eq!(fail_load(7, FAIL_LOAD_AREA).string, 0x609F8);
    assert_eq!(fail_load(7, FAIL_NO_IFO).reason, Some("COULD NOT LOAD IFO"));
    // A save, or no kind, and a code with no reason: no message box.
    assert_eq!(
        fail_load(3, 99),
        LoadFailure {
            reason: None,
            string: 0
        }
    );
    assert_eq!(fail_load(0, FAIL_LOAD_AREA).string, 0);
    assert_eq!(fail_load(0, FAIL_LOAD_AREA).popup(), None);
}

/// The modes a base request can name (their slot +0x28).
const BASE_MODES: [GameMode; 5] = [
    GameMode::Explore,
    GameMode::Combat,
    GameMode::Dead,
    GameMode::FlyCam,
    GameMode::Fixed,
];

/// A controller whose base request is for `base` and whose queue holds a request where `waiting`.
fn controller(base: GameMode, waiting: bool) -> crate::game_modes::game_mode_controller::GameModeController {
    let mut controller = crate::game_modes::game_mode_controller::GameModeController::default();
    controller.set_game_mode(base, false, None);
    if waiting {
        controller.set_game_mode(GameMode::Movie, false, None);
    }
    controller
}

/// GameModeLoading::AcceptData (0x006C6D90) always accepts game and area requests.
/// Only Explore allows saves, and only the post-campaign save (3) bypasses a waiting request.
#[test]
fn accept_data_checks_the_base_mode_and_queue_for_saves_only() {
    for mode in BASE_MODES {
        for waiting in [false, true] {
            let controller = controller(mode, waiting);
            for request in [LoadRequest::Game, LoadRequest::Area] {
                assert!(
                    accepts_load_request(request, &controller),
                    "{request:?} {mode:?} {waiting}"
                );
            }
            let accepted = match (mode, waiting) {
                (GameMode::Explore, false) => [true; 4],
                (GameMode::Explore, true) => [false, false, false, true],
                _ => [false; 4],
            };
            for (save_kind, expected) in (0..=3).zip(accepted) {
                assert_eq!(
                    accepts_load_request(LoadRequest::Save { save_kind }, &controller),
                    expected,
                    "{mode:?} save kind {save_kind} waiting={waiting}"
                );
            }
        }
    }
}

fn save(save_kind: i32) -> LoadRequest {
    LoadRequest::for_kind(LoadKind::Save as i32, save_kind)
}

/// `AcceptData` (0x006C6D90) reads the mode of the controller's base request (+0x8C at 0x006C6DEE), not the current
/// mode (+0x78): a save asked from a GUI standing over explore is taken, and one asked in explore once combat has
/// been asked for is refused.
#[test]
fn accept_data_judges_a_save_by_the_base_requests_mode_not_the_current() {
    let manual = save(crate::save::ask::SaveKind::Manual.number());
    let mut world = crate::world::World::default();
    world.enter_gui_mode(false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    assert_eq!(world.game_mode_controller().base_request_mode(), GameMode::Explore);
    assert!(accepts_load_request(manual, world.game_mode_controller()));

    let mut world = crate::world::World::default();
    world.set_game_mode(GameMode::Combat, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(world.game_mode_controller().base_request_mode(), GameMode::Combat);
    assert!(!accepts_load_request(manual, world.game_mode_controller()));
}

/// Fixture: a kind no `LoadKind` has, below the table.
const KIND_NEGATIVE: i32 = -1;
/// Fixture: no kind.
const KIND_NONE: i32 = 0;
/// Fixture: the kind `UpdateAreaTransition` sets when the arrival point is read, which no request carries.
const KIND_ARRIVED: i32 = 1;
/// Fixture: a kind past the table's last (8).
const KIND_PAST_TABLE: i32 = 9;
/// Fixture: a save's kind that is not the post-campaign one.
const SAVE_KIND_AUTO: i32 = 1;

/// `SetLoadKind` (0x006C63F0): the area load steps' kind (6) alone runs `BeginFade` (0x006C64C4); every other case
/// begins the load's state or clears it, and the jump table's default (0x006C64F5) does nothing.
#[test]
fn begin_fade_is_the_area_load_steps_kind_alone() {
    assert!(LoadKind::AreaLoadSteps.begins_fade());
    for kind in [
        LoadKind::GameLoad,
        LoadKind::Save,
        LoadKind::AreaListSwap,
        LoadKind::LightLoading,
        LoadKind::AreaTransition,
        LoadKind::NewGame,
    ] {
        assert!(!kind.begins_fade(), "{kind:?}");
    }
}

/// `AcceptData` (0x006C6D90): the jump table 0x006C6EC0 (JMP at 0x006C6E0B) indexed by kind - 2 sends 2 and 8 to the
/// game's case, 3 to the save's and 4, 5 and 7 to the area's; its entry for 6, and a kind outside 2 to 8 (JA at
/// 0x006C6E09), return false: the request is refused.
#[test]
fn accept_data_refuses_kind_six_and_kinds_out_of_range() {
    for kind in [
        LoadKind::AreaLoadSteps as i32,
        KIND_NONE,
        KIND_ARRIVED,
        KIND_PAST_TABLE,
        KIND_NEGATIVE,
    ] {
        let request = LoadRequest::for_kind(kind, 0);
        assert_eq!(request, LoadRequest::Refused);
        assert!(!accepts_load_request(request, &controller(GameMode::Explore, false)));
    }
    for kind in [LoadKind::GameLoad, LoadKind::NewGame] {
        assert_eq!(LoadRequest::for_kind(kind as i32, 0), LoadRequest::Game);
    }
    assert_eq!(
        LoadRequest::for_kind(LoadKind::Save as i32, SAVE_KIND_AUTO),
        LoadRequest::Save {
            save_kind: SAVE_KIND_AUTO
        }
    );
    for kind in [LoadKind::AreaListSwap, LoadKind::LightLoading, LoadKind::AreaTransition] {
        assert_eq!(LoadRequest::for_kind(kind as i32, 0), LoadRequest::Area);
    }
}

/// AcceptData (0x006C6D90) calls SetLoadKind (0x006C63F0) for the actual request.
/// Kinds 4 and 5 are subsequent transition steps in Paragon, covered by the area transition tests.
#[test]
fn accept_data_sets_the_load_kind_to_the_taken_requests() {
    use crate::save::ask::{SaveAsked, SaveKind};
    use crate::world::World;
    let requests: [(i32, fn(&mut World)); 4] = [
        (2, World::ask_game_load),
        (3, |world| {
            world.ask_save(SaveAsked {
                kind: SaveKind::Manual,
                slot: 1,
                description: String::new(),
            });
        }),
        (7, |world| world.ask_area_transition("area", "wp", 7)),
        (8, World::ask_new_game),
    ];
    for (kind, ask) in requests {
        let mut world = World::default();
        ask(&mut world);
        world.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
        assert_eq!(world.interface().loading_kind, kind);
    }
}

/// A world whose controlled creature is its hero, and a tree whose screens' creature is another.
fn char_gen_world(level_up: bool) -> (crate::world::World, Tree, u32) {
    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    w.interface_mut().chargen.level_up = level_up;
    let tree = Tree {
        selected_char: Some(hero + 1000),
        ..Default::default()
    };
    (w, tree, hero)
}

/// GameModeCharGen::Enter (0x00719540) clears the finished byte, selects the input group
/// and remembers whether it needs to unpause the game on Leave (0x00719690).
#[test]
fn char_gen_enter_resets_the_mode_and_remembers_the_pause() {
    for (level_up, group) in [(false, "GameModeCharGen"), (true, "GameModeCharGen_LevelUp")] {
        for was_paused in [false, true] {
            let mut mode = CharGenMode {
                level_up,
                ..Default::default()
            };
            mode.finish();
            assert!(!mode.is_interruptible());
            let entered = mode.enter(was_paused);
            assert!(!mode.finished);
            assert!(mode.is_interruptible());
            assert_eq!(entered.input_group, group);
            assert_eq!(
                crate::input::contexts::mode_group(GameMode::CharGen, level_up)
                    .unwrap()
                    .name(),
                group
            );
            assert_eq!(mode.was_paused, was_paused);
            assert_eq!(mode.leave(true), !was_paused);
            assert!(!mode.leave(false));
        }
    }
}

/// Character creation entered as the game enters it: the mode asked for and the controller's update.
fn enter_char_gen(w: &mut crate::world::World) {
    w.set_game_mode(GameMode::CharGen, false);
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    assert_eq!(w.game_mode_controller().mode(), GameMode::CharGen);
}

/// `SetPaused(1, 0)` at 0x00719610 for both kinds: the world clocks stop, and with them the animation manager
/// (`SetWorldClocksStopped` 0x005D5540), which the level-up leaves paused.
#[test]
fn game_mode_char_gen_enter_0x00719540_pauses_the_game() {
    let (mut w, _, _) = char_gen_world(true);
    assert!(!w.clock().animation_pause.paused());
    enter_char_gen(&mut w);
    assert!(w.paused());
    assert!(w.clock().animation_pause.paused());
    // The clocks are stopped: stopping them again hands nothing on.
    w.clock_mut().animation_pause.set_paused(false);
    w.clock_mut().set_world_clocks_stopped(true);
    assert!(!w.clock().animation_pause.paused());
}

/// GameModeCharGen::Enter (0x00719540) selects the controlled creature and pauses the game.
/// Only character creation unpauses animations (0x0071966D), even over a previous pause.
#[test]
fn char_gen_enter_selects_the_creature_and_runs_animations_only_in_creation() {
    for (level_up, screen, animate) in [(false, 1, true), (true, 0x2E, false)] {
        for paused in [false, true] {
            let (mut w, mut tree, hero) = char_gen_world(level_up);
            if paused {
                assert!(w.set_paused(true, false));
                assert!(w.clock().animation_pause.paused());
            }
            enter_char_gen(&mut w);
            let enter = game_mode_char_gen_entered(controlled(w.party_state()), &w.interface().chargen, &mut tree);
            assert_eq!(tree.selected_char, Some(hero));
            assert_eq!(enter.screen, screen);
            assert_eq!(enter.unpause_animations, animate);
            assert_eq!(w.clock().animation_pause.paused(), !animate);
            assert_eq!(w.interface().chargen.was_paused, paused);
            assert!(w.paused(), "the game stays paused");
        }
    }
}

/// `CharGen::ReleaseRims` (0x007B1880) is the tail of character creation's leave (0x00719746, then the JMP at
/// 0x007BC81E): no argument, no result, only the resource manager's hold on the creation archives given back
/// (0x007B18D5). So the leave answers by the pause rule alone (0x0071972E to 0x00719741) and the mode is as it was,
/// for creation and the level-up alike.
#[test]
fn releasing_the_creation_rims_adds_nothing_to_the_leave() {
    for level_up in [false, true] {
        for was_paused in [false, true] {
            let mut mode = CharGenMode {
                level_up,
                ..Default::default()
            };
            mode.enter(was_paused);
            let entered = mode;
            for paused_now in [false, true] {
                assert_eq!(mode.leave(paused_now), paused_now && !was_paused);
                assert_eq!(mode, entered);
            }
        }
    }
}

/// `GameModePartyPicker::Enter` 0x0076CF40: +0x98 cleared (0x0076D022), +0xD4 zeroed (0x0076D15A), +0xA0 set
/// (0x0076D160) and +0xA1 cleared (0x0076D167), whatever an earlier visit left: the new wait runs from 0.
#[test]
fn game_mode_party_picker_enter_0x0076cf40_resets_to_opening_with_the_wait_at_zero() {
    let mut picker = PartyPickerPhase::entered();
    assert!(picker.opening && !picker.closing && !picker.finished);
    assert_eq!(picker.waited, 0.0);
    assert_eq!(picker.update(1.0, false), PickerStep::Wait);
    assert_eq!(picker.waited, 1.0);
}

/// `GameModePartyPicker::Update` 0x0076C720, opening (+0xA0): dt added to +0xD4 (0x0076C795), Wait while the cover
/// is not ready and the sum is below 2 s (0x00B1D0E4); the flag stays. The wait over: Open, +0xA0 cleared
/// (0x0076C8A2), +0x98 not set; the next update runs.
#[test]
fn update_0x0076c720_opening_waits_adding_dt_then_opens_and_clears_the_flag() {
    let mut picker = PartyPickerPhase::entered();
    assert_eq!(picker.update(0.5, false), PickerStep::Wait);
    assert_eq!(picker.waited, 0.5);
    assert_eq!(picker.update(0.75, false), PickerStep::Wait);
    assert_eq!(picker.waited, 1.25);
    assert!(picker.opening && !picker.closing && !picker.finished);

    let mut picker = PartyPickerPhase::entered();
    assert_eq!(picker.update(0.5, true), PickerStep::Open);
    assert!(!picker.opening && !picker.closing && !picker.finished);
    assert_eq!(picker.update(0.25, false), PickerStep::Run);

    let mut slow = PartyPickerPhase::entered();
    assert_eq!(slow.update(1.5, false), PickerStep::Wait);
    assert_eq!(slow.update(1.0, false), PickerStep::Open);
    assert!(!slow.opening && !slow.finished);
}

/// GameModePartyPicker::Update (0x0076C720) adds dt before checking cover readiness or
/// the two-second timeout in both phases (0x0076C795, 0x0076C7AF and 0x0076C8D4).
#[test]
fn the_picker_opens_or_closes_on_cover_ready_or_exactly_two_seconds() {
    use PickerStep::{Close, Open};
    for (step, elapsed, dt, ready, total) in [
        (Open, 1.0, 1.0, false, 2.0),
        (Close, 0.0, 2.0, false, 2.0),
        (Open, 0.0, 0.0, true, 0.0),
        (Close, 0.5, 0.25, true, 0.75),
    ] {
        let mut picker = PartyPickerPhase {
            opening: step == Open,
            closing: step == Close,
            waited: elapsed,
            finished: false,
        };
        assert_eq!(picker.update(dt, ready), step);
        assert_eq!(picker.waited, total);
    }
}

/// +0xA0 is tested first (0x0076C771): both flags set, the opening branch runs and +0xA1 is left set.
#[test]
fn update_0x0076c720_opening_comes_before_closing() {
    let mut picker = PartyPickerPhase {
        opening: true,
        closing: true,
        ..PartyPickerPhase::default()
    };
    assert_eq!(picker.update(0.5, true), PickerStep::Open);
    assert!(!picker.opening && picker.closing && !picker.finished);
    assert_eq!(picker.update(0.5, true), PickerStep::Close);
}

/// Closing (+0xA1) alone: dt added, Wait until the cover is ready or 2 s; the wait over: Close, +0xA1 cleared
/// (0x0076C912), +0x98 set (0x0076C919).
#[test]
fn update_0x0076c720_closing_waits_adding_dt_then_ends_finished() {
    let mut picker = PartyPickerPhase {
        closing: true,
        ..PartyPickerPhase::default()
    };
    assert_eq!(picker.update(1.0, false), PickerStep::Wait);
    assert_eq!(picker.update(0.5, false), PickerStep::Wait);
    assert_eq!(picker.waited, 1.5);
    assert!(picker.closing && !picker.finished);
    assert_eq!(picker.update(0.5, false), PickerStep::Close);
    assert!(picker.finished && !picker.closing && !picker.opening);
}

/// Neither flag: Run, the wait and the flags untouched.
#[test]
fn update_0x0076c720_neither_flag_runs_and_changes_nothing() {
    let mut picker = PartyPickerPhase {
        waited: 0.5,
        ..PartyPickerPhase::default()
    };
    let before = picker;
    assert_eq!(picker.update(0.25, true), PickerStep::Run);
    assert_eq!(picker.update(5.0, false), PickerStep::Run);
    assert_eq!(picker, before);
}

/// The run (the pick at 0x0076C927 to the area's update at 0x0076CC60) is reached with neither flag only: +0xA0
/// (0x0076C771) and +0xA1 (0x0076C8AE) each branch away from it. The function tests no other byte: +0x98 is only
/// written (0x0076C919).
#[test]
fn update_0x0076c720_runs_the_picker_with_neither_flag_only() {
    assert!(PartyPickerPhase::default().runs());
    assert!(!PartyPickerPhase::entered().runs());
    let closing = PartyPickerPhase {
        closing: true,
        ..PartyPickerPhase::default()
    };
    assert!(!closing.runs());
    let both = PartyPickerPhase {
        opening: true,
        closing: true,
        ..PartyPickerPhase::default()
    };
    assert!(!both.runs());
    let finished = PartyPickerPhase {
        finished: true,
        waited: 1.0,
        ..PartyPickerPhase::default()
    };
    assert!(finished.runs());
    // The run begins the update after the opening's wait ends, and ends as the closing begins.
    let mut picker = PartyPickerPhase::entered();
    assert_eq!(picker.update(0.5, true), PickerStep::Open);
    assert!(picker.runs());
    picker.closing = true;
    assert!(!picker.runs());
    assert_eq!(picker.update(0.5, false), PickerStep::Wait);
    assert!(!picker.runs());
}

/// The event the opening sends the module is 0x68 (`MOV dword ptr [EAX + 0x20], 0x68` at 0x0076C807).
#[test]
fn update_0x0076c720_opening_sends_the_module_event_0x68() {
    assert_eq!(crate::game_modes::screens::PARTYPICKER_INIT, 0x68);
}

/// The mouse-over description (0x0076C9E1 to 0x0076CADB): the label, a space, the level, a space, the class's name.
#[test]
fn update_0x0076c720_description_is_label_level_class() {
    assert_eq!(
        PartyPickerPhase::mouse_over_description("Level", 7, "Warrior"),
        "Level 7 Warrior"
    );
    assert_eq!(PartyPickerPhase::mouse_over_description("L", 12, "Mage"), "L 12 Mage");
}

/// The description's parts (0x0076C9E1 to 0x0076CADB): the level is the total of property 15 truncated
/// (`GetLevel` 0x00630460), the class's name the Classes row of property 27's NameStrRef, the label string
/// 0x4F7B7's text; a part the tables or the talk table do not have is empty.
#[test]
fn update_0x0076c720_description_reads_the_level_the_class_and_the_label() {
    use crate::test_support::{Fixture, Strings, TableRows};
    use crate::world::properties::BASE;
    let mut w = crate::world::World::default();
    let hero = w.hero();
    let properties = w.properties_mut(hero).unwrap();
    properties.store(crate::game::creature_update::LEVEL, BASE, 7.9);
    properties.store(crate::game::abilities::gate::CURRENT_CLASS, BASE, 2.0);
    let data = Fixture::default()
        .tables(TableRows::default().int(crate::tables::cla_data::ID, "NameStrRef", 2, 42))
        .strings(Strings::default().string(42, "Mage").string(0x4F7B7, "Level"));
    assert_eq!(PartyPickerPhase::entry_description(&w, &data, hero), "Level 7 Mage");
    let none = Fixture::default();
    assert_eq!(PartyPickerPhase::entry_description(&w, &none, hero), " 7 ");
}

/// `GameModes::DistanceToFocus2D` (0x007C4A10): with no rig (any of the three null tests, JZ 0x007C4A58) it answers
/// the 0 it loaded first (FLDZ 0x007C4A19), however far the position is; else `Distance2D` (CALL 0x0067A000 at
/// 0x007C4A4C) to the rig's focus (vtable slot +0x30, 0x007C4A45): x and y alone, the heights change nothing, and
/// swapping the position and the focus gives the same distance (each difference is squared). `Distance2D` stores
/// the sum of squares as a float before its root (0x0067A033), so a sum past a float's range comes back infinite
/// (FSTP float 0x007C4A51), though each difference is finite.
#[test]
fn distance_to_focus_2d_is_the_distance_in_the_plane_to_the_focus_and_zero_with_no_rig() {
    assert_eq!(distance_to_focus_2d(Vec3::new(3e19, 0.0, 0.0), None), 0.0);
    assert_eq!(distance_to_focus_2d(Vec3::new(30.0, -40.0, 7.0), None), 0.0);
    assert_eq!(
        distance_to_focus_2d(Vec3::new(1.0, 2.0, 50.0), Some(Vec3::new(-2.0, -2.0, -7.0))),
        5.0
    );
    assert_eq!(
        distance_to_focus_2d(Vec3::new(1.0, 2.0, 0.0), Some(Vec3::new(-2.0, -2.0, 0.0))),
        5.0
    );
    assert_eq!(
        distance_to_focus_2d(Vec3::new(2.0, 3.0, 0.0), Some(Vec3::new(2.0, 3.0, 100.0))),
        0.0
    );
    assert_eq!(
        distance_to_focus_2d(Vec3::new(3e19, 0.0, 0.0), Some(Vec3::ZERO)),
        f32::INFINITY
    );
    assert_eq!(
        distance_to_focus_2d(Vec3::new(2f32.powi(63), 0.0, 0.0), Some(Vec3::ZERO)),
        2f32.powi(63)
    );
    let (a, b) = (Vec3::new(4.0, -1.0, 3.0), Vec3::new(-2.0, 7.0, -9.0));
    assert_eq!(distance_to_focus_2d(a, Some(b)), 10.0);
    assert_eq!(distance_to_focus_2d(b, Some(a)), 10.0);
}

/// IsFinished (0x006C51E0) and IsInterruptible (0x006C58C0) independently control whether
/// TakeRequest (0x00640C60) can leave Loading for the base mode or for a queued movie.
#[test]
fn loading_flags_gate_base_and_queued_requests_independently() {
    assert!(LoadingFlags::default().is_finished());
    for (active, interruptible, base, queued) in [
        (false, false, true, true),
        (false, true, true, true),
        (true, false, false, false),
        (true, true, false, true),
    ] {
        let mut w = crate::world::World::default();
        w.begin_loading(7);
        w.interface_mut().loading = LoadingFlags { active, interruptible };
        // IsInterruptible 0x006C58C0 (`MOV AL, [ECX+0x148]`) answers its byte and IsFinished 0x006C51E0 the active
        // byte clear, each whatever the other holds.
        assert_eq!(w.interface().loading.is_interruptible(), interruptible);
        assert_eq!(w.interface().loading.is_finished(), !active);
        w.set_game_mode(GameMode::Movie, false);
        assert_eq!(w.takes_base_request_now(), base);
        assert_eq!(w.takes_request_now(), queued);
        w.tick(1.0);
        let expected = if queued { GameMode::Movie } else { GameMode::Loading };
        assert_eq!(w.game_mode_controller().mode(), expected);
    }
}

/// `GameModeController::RequestCameraReset` (0x006949C0) is called by `GameModeMovie::Leave` (0x006DBE20, at
/// 0x006DBE46) and `GameModeCutscene::Leave` (0x00692450) with no condition; no other mode's leave calls it (its
/// third caller, `GameModeLoading::AreaLoadSteps` 0x006C8EF0, is no leave).
#[test]
fn request_camera_reset_0x006949c0_is_asked_by_the_movie_and_cutscene_leaves_alone() {
    let resets: Vec<_> = GameMode::ALL
        .into_iter()
        .filter(|&mode| leave_resets_camera(mode))
        .collect();
    assert_eq!(resets, [GameMode::Cutscene, GameMode::Movie]);
}

/// 0x006C7F61, 0x006C7F6A, 0x006C7F70: `LoadPhase::NewSave` makes a new game with no start arrival interruptible; a
/// saved game, or one with a start cutscene or start area, leaves the byte unchanged.
#[test]
fn update_game_load_new_save_sets_interruptible_only_for_plain_new_game() {
    let mut flags = LoadingFlags::default();
    flags.update_game_load(LoadPhase::NewSave, false, false);
    assert!(flags.is_interruptible());

    for (saved_game, start_arrival) in [(true, false), (false, true), (true, true)] {
        let mut flags = LoadingFlags::default();
        flags.update_game_load(LoadPhase::NewSave, saved_game, start_arrival);
        assert!(
            !flags.is_interruptible(),
            "saved_game={saved_game}, start_arrival={start_arrival}"
        );
    }

    let mut already = LoadingFlags {
        active: true,
        interruptible: true,
    };
    already.update_game_load(LoadPhase::NewSave, true, false);
    assert!(already.is_interruptible(), "NewSave leaves an already-set byte");
}

/// 0x006C7F9F: `LoadPhase::AreaList` clears the interruptible byte; `LoadPhase::LoadPlayer` leaves it.
#[test]
fn update_game_load_area_list_clears_interruptible() {
    let mut flags = LoadingFlags {
        active: true,
        interruptible: true,
    };
    flags.update_game_load(LoadPhase::LoadPlayer, false, false);
    assert!(flags.is_interruptible());
    flags.update_game_load(LoadPhase::AreaList, false, false);
    assert!(!flags.is_interruptible());
}
