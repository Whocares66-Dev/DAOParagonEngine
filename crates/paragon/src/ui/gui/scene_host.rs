//! The host's side of the scenes' and screens' rules: the HUD's set on a mode change, the scenes' events, the
//! book, the pause of a full-screen screen, the front end and character creation's mode.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::ui::gui::movies::MovieNode;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::GameMode;
use paragon_core::gui::system::keeps_world_map_up;
use paragon_core::gui::tree::Screen;

/// The world behind a full-screen screen blurred and desaturated (da_blurdesaturate, switched on by the scene's book-frame
/// bit): in over 0.25 s, out over 1 s (lib-agent-2), off on the book back's close (`GUIBookback::Close` 0x00717090), the rule
/// [`paragon_core::rendering::frame_effects::lists::FrameEffects::book_blur`].
pub(super) fn book_blur(
    tree: Res<SharedTree>,
    mut was_up: Local<bool>,
    mut was_back: Local<bool>,
    effects: Option<ResMut<crate::render::frame::FrameEffects>>,
) {
    let Some(mut effects) = effects else { return };
    let (up, back_up) = {
        let t = tree.0.lock().unwrap();
        (t.book_up(), t.bookback.back_up)
    };
    effects.book_blur(up, &mut was_up, back_up, &mut was_back);
}

pub(super) fn screens(tree: Res<SharedTree>, mut nodes: Query<(&MovieNode, &mut Visibility)>) {
    let tree = tree.0.lock().unwrap();
    for (node, mut visibility) in &mut nodes {
        let want = if tree.screen_open(&node.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// The HUD for the movies (`Tree::hud`), as core's mode switch left it ([`paragon_core::gui::Interface::on_game_mode_changed`],
/// `OnGameModeChanged` 0x0060BC60), with what that switch asks of the screens reported first: whether one of the twelve panels
/// is up (`IsFullScreenPanelShown` 0x00606DB0) and whether a box is. A training mode's change runs the rule again (`SetTrainingMode`
/// 0x00692E90 calls `OnGameModeChanged` after every change, 0x0069316A). The Escape menu's show hides the HUD whatever the mode's
/// change left (`GUIMainMenu::OnShow` 0x0072E130 → HideHud), and nothing undoes that until the next change; the same show turns
/// the tutorials off first ([`paragon_core::world::World::gui_main_menu_on_show`]).
pub(super) fn hud_on_mode_change(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    mut last_training: Local<Option<i32>>,
    mut menu_was_up: Local<bool>,
) {
    let training = world.0.interface.training_mode;
    let mut t = tree.0.lock().unwrap();
    t.training = training != 0;
    let mode = world.0.game_mode_controller.mode();
    let ui = &mut world.0.interface;
    t.report_screens(ui);
    if last_training.is_some_and(|last| last != training) {
        ui.on_game_mode_changed(mode);
    }
    *last_training = Some(training);
    let menu = t.up(Screen::MainMenu);
    if menu && !*menu_was_up {
        world.0.gui_main_menu_on_show();
        world.0.interface.hide_hud();
    }
    *menu_was_up = menu;
    t.hud = world.0.interface.hud;
}

/// The engine's ShowScene and its hide, told to the scripts: a scene that has come up raises EVENT_TYPE_GUI_OPENED (and the
/// inventory's, the level-up's and the tactics' their training events; paragon_core::gui::system::gui_opened), a scene gone lets go of
/// its shown flag (gui_closed). The rules' `gui_shown` is the one record of what is up as the scripts know it.
pub(super) fn scene_events(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<Talks>,
) {
    let up = tree.0.lock().unwrap().scenes_up();
    let gone: Vec<i32> = world
        .0
        .interface
        .gui_shown
        .iter()
        .copied()
        .filter(|s| !up.iter().any(|&(u, _)| u == *s))
        .collect();
    for scene in gone {
        paragon_core::gui::system::gui_closed(&mut world.0, scene);
        debug!("gui: scene {scene} hidden");
    }
    for (scene, container) in up {
        if world.0.interface.gui_shown.contains(&scene) {
            continue;
        }
        crate::scripting::with_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
            paragon_core::gui::system::gui_opened(f, scene, container)
        });
        info!("gui: scene {scene} shown (GUI_OPENED)");
    }
}

/// `QuickSave`'s `SaveGameMessage -1 2` (F5), which only the explore mode's group lets through
/// (`Input::RegisterInputMessages` 0x006DC900: the explore group and the training tutorial's, not combat's), asked
/// with no screen or message box up (`screen_keys`), for the save, which needs the whole world.
#[derive(Resource, Default)]
pub struct QuickSaveKey(pub(super) bool);

/// The Saving scene's state between the save (saving.rs) and the tree the movie is shown by, and the quicksave key.
pub(super) fn saving_scene(world: &mut World) {
    let tree = world.resource::<SharedTree>().clone();
    if std::mem::take(&mut world.resource_mut::<QuickSaveKey>().0) {
        crate::save::saving::quicksave(world);
    }
    let mut saving = world.resource_mut::<crate::save::saving::Saving>();
    let mut t = tree.0.lock().unwrap();
    if std::mem::take(&mut t.saving_key_frame) {
        saving.screen.key_frame = true;
    }
    if std::mem::take(&mut t.saving_closed) {
        saving.screen.up = false;
        saving.screen.outro = false;
    }
    t.saving_up = saving.screen.up;
    t.saving_outro = saving.screen.outro;
}

/// The book's show and hide on `GUIBookback`'s switches: going away, or going up on a back not shown, it starts with its contents
/// hidden (`SetShowBookBack(false)` 0x0060B1CD, OnShow 0x007169D0, Close 0x00717090), until its frame 2 asks for them ([`book_message`]). The
/// world map serving as the loading screen (`GameModeLoading::UseWorldMapAsScreen` 0x006C60D5) turns the black backing on, its
/// close (0x0072EF61) off.
pub(super) fn book_scene(tree: Res<SharedTree>, mut was_up: Local<bool>, mut was_map: Local<bool>) {
    tree.0.lock().unwrap().book_scene(&mut was_up, &mut was_map);
}

/// The book's messages, which bookback.gfx and bookfront.gfx send: `GUIBookback.ShowBookContents` (0x00716A40: the pages
/// may show), `ShowBookFront` (0x007170C0), `HideBookFront` (0x00717100) and `HideBookBack` (0x00717120, at the end of
/// the book's outro). True where it was one of them.
///
/// `GUI::GUIBookback::RegisterHandler_ShowBookContentsMessage` (0x007172A0) is this routing for its message: the class
/// `ShowBookContentsMessage` (its name, `GetName` 0x00716C90) is registered to GUIBookback's `HandleMessage` (0x00716A40).
/// `GUI::GUIBookback::RegisterHandler_ShowBookFrontMessage` (0x00717320) is the same for `ShowBookFrontMessage`: it is
/// registered to GUIBookback's `HandleMessage` (0x007170C0, [`paragon_core::gui::views::BookBack::show_book_front`]).
/// `GUI::GUIBookback::RegisterHandler_HideBookFrontMessage` (0x007173A0) is the same for `HideBookFrontMessage`: it is
/// registered to GUIBookback's `HandleMessage` (0x00717100, [`paragon_core::gui::views::BookBack::hide_book_front`]).
/// `GUI::GUIBookback::RegisterHandler_HideBookBackMessage` (0x00717420) is the same for `HideBookBackMessage`: it is
/// registered to GUIBookback's `HandleMessage` (0x00717120, [`paragon_core::gui::views::BookBack::hide_book_back`]).
pub(super) fn book_message(message: &str, tree: &SharedTree, world: &ScriptWorld) -> bool {
    let state = world.0.world_map.travel_state().number();
    tree.0.lock().unwrap().book_message(message, state)
}

/// Exit Game (the Escape menu's): the application quits.
pub(super) fn quit_asked(tree: Res<SharedTree>, mut exit: MessageWriter<AppExit>) {
    if tree.0.lock().unwrap().quit {
        exit.write(AppExit::Success);
    }
}

/// A full-screen screen up runs GameModeGUI (3, #202): its coming enters the mode (`World::ask_gui_mode`, 0x007187D0,
/// which pauses, recording whether the game was paused already) and its going leaves it for the standing base mode
/// (`World::finish_gui_mode`, 0x007188C0: the tutorial box goes off, #200), unpausing unless the game was paused at the
/// entry (0x007189A4). A mode that takes 3 away by itself (a conversation, a cutscene, a load) is that leave too: the
/// screens popped ([`pop_full_screens`]) and the pause let go, but for a load whose loading screen is the world map
/// (kinds 4, 5, 7), which keeps the map up and the pause its own.
pub(super) fn screen_pause(
    tree: Res<SharedTree>,
    mut time: ResMut<Time<Virtual>>,
    mut world: ResMut<ScriptWorld>,
    mut ours: Local<bool>,
    mut was_up: Local<bool>,
    mut entered: Local<bool>,
    mut over_death: Local<bool>,
) {
    let up = {
        let tree = tree.0.lock().unwrap();
        // The load screen the death screen pushed over itself asks no GUI mode (core's `pushed_over_death`): the dead mode
        // stays under it, and its leave (0x0076E2D0) is what pops it.
        *over_death = paragon_core::game_modes::screens::pushed_over_death(
            *over_death,
            world.0.game_mode_controller.mode(),
            tree.any_screen(),
        );
        // The party picker is its own mode (12, gui_party.rs), not GameModeGUI, and the level-up screen is character
        // creation's (11), shown by its enter (`ShowOnlyFullScreen(0x2E)` at 0x00719652, `chargen_mode`), which asks for no
        // GUI mode. A script's box switches to this mode to be shown (`ShowPendingDialogBox` 0x0060BA80).
        tree.front_end == 2
            && (tree.popup_gui
                || (!matches!(tree.screen, Screen::PartyPicker | Screen::LevelUp)
                    && ((tree.any_screen() && !*over_death) || tree.container.is_some())))
    };
    // The screens as they stand now, which the switch the enter or the leave below makes asks of them (`OnGameModeChanged`
    // runs after the scene is shown: the exe's show comes first, its mode request is taken at the controller's next update).
    tree.0.lock().unwrap().report_screens(&mut world.0.interface);
    if std::mem::replace(&mut *was_up, up) == up {
        let interface = &world.0.interface;
        if up && *entered && world.0.game_mode_controller.mode() != GameMode::Gui {
            *entered = false;
            // GameModeGUI::Leave (0x007188C0) unpauses what entering paused in every case; a world map's load (loading
            // kinds 4, 5, 7, kept through the area load steps' kind 6) only keeps its screens up for the load's own steps.
            let mut t = tree.0.lock().unwrap();
            let map_loading =
                world.0.game_mode_controller.mode() == GameMode::Loading && interface.loading_world_map_asked;
            let map_loading = keeps_world_map_up(
                map_loading,
                t.screen == Screen::WorldMap,
                world.0.world_map.travel_state().number(),
            );
            if !map_loading {
                t.pop_full_screens();
            }
            drop(t);
            if *ours && !interface.gui_was_paused {
                time.unpause();
            }
            *ours = false;
        }
        return;
    }
    if up {
        *entered = true;
        world.0.ask_gui_mode(time.is_paused());
        world.0.switch_mode_now();
        // The enter's `SelectDefaultCharacter` (0x0060C890, at 0x007188A3): the follower asked for, once, else the controlled
        // creature.
        {
            let mut t = tree.0.lock().unwrap();
            // With none asked for, the controlled creature unless it is a summon (0x0060C906: `GetSummonEffectObject`).
            let controlled = paragon_core::game::party::selection::controlled(&world.0);
            let redirect = world.0.get(controlled).and_then(|o| {
                // The summon link is collected by its type alone (`GetSummonEffectObject` 0x006BCE50): no validity asked.
                paragon_core::game::effects::holder::summon_redirect(
                    o.effects.with_invalid(),
                    controlled,
                    paragon_core::game::party::membership::in_pool(&world.0, controlled),
                    world.0.game_mode_controller.mode() == GameMode::Gui,
                )
            });
            t.select_default_character(redirect);
        }
        if !time.is_paused() {
            time.pause();
            *ours = true;
        }
    } else {
        *entered = false;
        // A mode that took 3 away in the frame the screen went (Take All's acquire starting a conversation, the Shield of
        // Aeducan's UT_Talk) has made the leave already (`World::switch_mode`), and that leave unpauses as this one would
        // (0x007189A4): without this the pause outlived the screen and froze the conversation.
        let unpause = if world.0.game_mode_controller.mode() == GameMode::Gui {
            let unpause = world.0.finish_gui_mode();
            world.0.switch_mode_now();
            unpause
        } else {
            !world.0.interface.gui_was_paused
        };
        if unpause && std::mem::take(&mut *ours) {
            time.unpause();
        } else {
            *ours = false;
        }
    }
}

/// `GameModeExplore::Enter` (0x0070E820, the combat mode's enter too) has the GUI system select its default character
/// (0x0070E959, [`Tree::select_default_character`]): a follower the screens' arrows
/// left selected goes back to the controlled creature. Not in the GUI mode, so no summon's redirect (0x0060C8FF).
pub(super) fn explore_select_default(tree: Res<SharedTree>, world: Res<ScriptWorld>, mut mode: Local<GameMode>) {
    let now = world.0.game_mode_controller.mode();
    let left = std::mem::replace(&mut *mode, now);
    if left != now && now.is_explore_or_combat() {
        tree.0.lock().unwrap().select_default_character(None);
    }
}

/// The front end's steps the engine takes outside the movies: the module's load New Game asked for (MODULE_LOAD and
/// MODULE_START sent to the module, whose start plays the intro), creation opened when a script starts it (StartCharGen,
/// mode 0, at the intro's end: sp_module_start's `GEN_START_CHARGEN`, DAOLib dev/CHARGEN.md), and the hero list the menu's
/// Load Game and Resume are enabled by. (The screens the menu pushes show its buttons again themselves as they close:
/// SaveLoad.as:295, the options' likewise.) Then character creation's mode as it is entered and left (`chargen_mode`).
pub(super) fn front_end(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    mut module: ResMut<crate::world::level::module_events::ModuleLoaded>,
    video: Res<crate::ui::video::Movies>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut state: ResMut<CharGenState>,
    mut listed: Local<bool>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    mut time: ResMut<Time<Virtual>>,
    mut in_chargen: Local<bool>,
) {
    let request = world.0.interface.start_chargen.take();
    let front = {
        let mut t = tree.0.lock().unwrap();
        t.movie_playing = video.busy();
        if std::mem::take(&mut t.module_asked) && module.held {
            module.held = false;
            module.sent = true;
            // The game load's first step resets the play time (`GameModeLoading::UpdateGameLoad` 0x006C76F0, its call to
            // `ResetPlayTime` at 0x006C7892, the total put to 0 at 0x0069D2B3), so the menus and the start-up movies
            // before New Game are not played time.
            world.0.reset_play_time();
            crate::world::level::module_events::send_module_events(
                &mut world.0,
                false,
                &install.0,
                &mut cache,
                Some(&talks),
            ); // CALL 0x00605430 at 0x006C7B83
            // Step 0xB of the load (CALL 0x0069DBB0 at 0x006C7F2B): the hero's module ENTER.
            if !paragon_core::game::party::player::load_from_savegame(&mut world.0) {
                // `FailLoad(0x23)`, the CALL of 0x006C5A60 in `UpdateGameLoad` (0x006C76F0).
                let failure = world.0.fail_load(paragon_core::gui::mode_effects::FAIL_CHARACTER);
                warn!(
                    "game load: the party's hero is not made ({})",
                    failure.reason.unwrap_or_default()
                );
            }
        }
        match request {
            Some((_, 0)) if t.front_end == 3 => {
                t.front_end = 1;
                t.chargen_import = world.0.interface.chargen_import_enabled;
                *state = CharGenState::default();
                crate::creature::character::make_head(None);
                state.gender = 1;
                info!("front end: character creation");
            }
            // The level-up (0x0066B0E0, mode 1; an auto level-up core has answered in the command and asks nothing): scene
            // 0x2E's object, which the GUI system's slot 0x60 answers (the CALL at 0x0066B32B), is given the creature (its
            // +0xC0, 0x0066B335), and the mode asked for shows the scene as it is entered (`chargen_mode`).
            Some((creature, 1)) => {
                t.levelup = creature;
            }
            Some((creature, mode)) => debug!("front end: StartCharGen {creature} mode {mode} not answered"),
            None => {}
        }
        t.front_end
    };
    // The hero list, and its first character chosen, as the start menu comes up (GameModePregame's start, 0x0064CB50 →
    // 0x006D0720).
    if front == 0 && !*listed {
        let reset = crate::ui::saves::Choose::ResetForPregame;
        crate::ui::saves::refresh(&tree, &world, &install.0, &talks, reset); // CALL 0x0064CC20
    }
    *listed = front == 0;
    chargen_mode(&tree, &mut world.0, &mut time, &mut in_chargen);
}

/// Character creation's mode (11, `GameModeCharGen`) as the host makes its enter and leave, the controller having switched it
/// (core's `World::switch_mode`, which clears the finished byte). It runs after the GUI mode's own (`screen_pause`, before it in
/// the frame's chain), so a screen's leave has let its pause go before this enter remembers the pause, as the exe's switch
/// leaves the old mode before it enters the new (`GameModeController::SwitchMode` 0x00641D30).
///
/// - The leave (`GameModeCharGen::Leave` 0x00719690): the game unpaused where it is paused now and was not as the mode was
///   entered (0x0071972E to 0x00719741). Its input group is contexts.rs's; the creation screen's hide (the GUI system's slot
///   0x38 with 1) and `GUIPaperdoll::Shutdown` are the creation screen's own end (`CharGenEnd`, front_end 2).
/// - The enter (`GameModeCharGen::Enter` 0x00719540, core's [`paragon_core::gui::mode_effects::game_mode_char_gen_enter`], which makes
///   all of it but the game's pause and the screen's show, made here from its answer): the pause remembered,
///   then `SetPaused(1, 0)` (0x00719610), which stops the world clocks and with them the animation manager
///   (`SetWorldClocksStopped` 0x005D5540); the selected character the controlled one (`SetSelectedChar` 0x0060C830 at
///   0x00719641); the one full-screen screen shown (`ShowOnlyFullScreen` 0x00611740): the level-up's (0x2E, 0x00719652), or for
///   creation the creation screen (1, 0x0071965B), already up from the request, and the animation manager unpaused
///   (0x0071966D) so the creation's figure moves over the paused world. The input group and the camera's collision are
///   contexts.rs's.
///
/// A creation the front end did not open (front_end not 1: the hero PARAGON_NEW_GAME makes, which has no creation screen) has
/// no screen whose hide (`HideFullScreenGUIMessage` 0x0060B2E0) finishes the mode, so it is finished at its enter
/// (`World::finish_chargen`), and the controller's next update leaves it.
fn chargen_mode(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    time: &mut Time<Virtual>,
    inside: &mut bool,
) {
    let now = world.game_mode_controller.mode() == GameMode::CharGen;
    if *inside && !now && world.interface.chargen.leave(time.is_paused()) {
        time.unpause(); // CALL SetPaused 0x005D6740 at 0x00719741
    }
    if now && !*inside {
        let mut t = tree.0.lock().unwrap();
        let enter = paragon_core::gui::mode_effects::game_mode_char_gen_enter(world, &mut t, time.is_paused());
        time.pause(); // CALL SetPaused 0x005D6740 at 0x00719610
        if enter.screen == paragon_core::gui::scenes::def(Screen::LevelUp).id {
            t.show_screen(Screen::LevelUp);
            world.interface.open_container = None;
        } else if t.front_end != 1 {
            drop(t);
            world.finish_chargen(true);
        }
    }
    *inside = now;
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::tree::{Hud, Tree};
    use paragon_core::gui::views::BookBack;
    use std::sync::{Arc, Mutex};

    /// `GameModeExplore::Enter` (0x0070E820) calls `SelectDefaultCharacter` (0x0060C890, at 0x0070E959): entering explore
    /// from a screen, or combat from explore, puts the screens' creature back on the controlled one.
    #[test]
    fn game_mode_explore_enter_0x0070e820_selects_the_default_character() {
        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller.set_mode_for_test(GameMode::Gui);
        app.insert_resource(ScriptWorld(world))
            .init_resource::<SharedTree>()
            .add_systems(Update, explore_select_default);
        app.update();
        let tree = app.world().resource::<SharedTree>().clone();
        tree.0.lock().unwrap().set_selected_char(Some(2));
        app.update();
        assert_eq!(tree.0.lock().unwrap().selected_char, Some(2), "still in the GUI mode");
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .game_mode_controller
            .set_mode_for_test(GameMode::Explore);
        app.update();
        assert_eq!(tree.0.lock().unwrap().selected_char, None);
        tree.0.lock().unwrap().set_selected_char(Some(2));
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .game_mode_controller
            .set_mode_for_test(GameMode::Combat);
        app.update();
        assert_eq!(tree.0.lock().unwrap().selected_char, None);
    }

    /// The front end run for one frame on a StartCharGen level-up request (mode 1) for `creature`, with the creature's
    /// auto level-up as `auto` (none: never set), and with character creation's mode entered as the controller enters it
    /// where StartCharGen asked for it (`entered`, the level-up byte set): the screen up, the creature it works on and whether
    /// the clock is paused after. None without the install.
    fn level_up_request(creature: u32, auto: Option<i32>, entered: bool) -> Option<(Screen, u32, bool)> {
        let install = crate::test_support::install()?;
        let mut world = paragon_core::world::World::default();
        world.interface.start_chargen = Some((creature, 1));
        if let Some(a) = auto {
            world.interface.auto_level_up.insert(creature, a);
        }
        if entered {
            world.interface.chargen.level_up = true;
            world.set_game_mode(GameMode::CharGen, true);
            world.switch_mode_now();
        }
        let tree = SharedTree::default();
        // Past the start menu (0 lists the heroes) and not waiting on creation (3).
        tree.0.lock().unwrap().front_end = 2;
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld(world))
            .insert_resource(crate::world::level::Install(install))
            .init_resource::<crate::world::level::module_events::ModuleLoaded>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Talks>()
            .init_resource::<CharGenState>()
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, front_end);
        app.update();
        assert_eq!(
            app.world().resource::<ScriptWorld>().0.interface.start_chargen,
            None,
            "the request is taken"
        );
        let paused = app.world().resource::<Time<Virtual>>().is_paused();
        let t = tree.0.lock().unwrap();
        Some((t.screen, t.levelup, paused))
    }

    /// STARTCHARGEN (0x0066B0E0) takes the GetValue path only with auto level-up on (`GetAutoLevelUp` not 0): with it off,
    /// or never set, the level-up screen's object is given the creature (0x0066B335), and the screen is shown, the game
    /// paused, by character creation's mode as it is entered (0x00719652, 0x00719610).
    #[test]
    fn get_value_0x00650f70_is_not_reached_with_auto_level_up_off() {
        for auto in [Some(0), None] {
            let Some((screen, levelup, paused)) = level_up_request(7, auto, true) else {
                return;
            };
            assert_eq!(screen, Screen::LevelUp, "auto {auto:?}");
            assert_eq!(levelup, 7, "auto {auto:?}");
            assert!(paused, "auto {auto:?}");
        }
    }

    /// The level-up's request alone shows nothing (0x0066B0E0 gives the screen's object its creature and asks for the mode);
    /// the screen comes with the mode's enter (`ShowOnlyFullScreen(0x2E)` at 0x00719652), not GameModeGUI's.
    #[test]
    fn a_level_up_request_waits_for_its_mode_to_show_the_screen() {
        let Some((screen, levelup, paused)) = level_up_request(7, None, false) else {
            return;
        };
        assert_eq!(screen, Screen::None);
        assert_eq!(levelup, 7);
        assert!(!paused);
    }

    /// Character creation's mode entered by the controller (core's take): the enter pauses the game (0x00719610), remembering it
    /// was not (0x00719602), and unpauses the animation manager for creation (0x0071966D); the creation screen's hide finishes
    /// the mode (0x0060B200 → 0x00719290), the controller's next update leaves it for the base mode, and the leave unpauses
    /// what the enter paused (0x00719741).
    #[test]
    fn creations_mode_pauses_the_world_but_not_its_figure_and_its_leave_unpauses() {
        let tree = SharedTree::default();
        tree.0.lock().unwrap().front_end = 1;
        let mut world = paragon_core::world::World::default();
        world.set_game_mode(GameMode::Explore, true);
        world.switch_mode_now();
        world.set_game_mode(GameMode::CharGen, false);
        world.tick(0.0);
        let mut time = Time::<Virtual>::default();
        let mut inside = false;
        chargen_mode(&tree, &mut world, &mut time, &mut inside);
        assert!(time.is_paused());
        assert!(!world.interface.animation_pause.paused(), "creation's figure moves");
        assert!(!world.interface.chargen.finished, "the creation screen ends it");
        assert!(world.finish_chargen(true));
        world.tick(0.0);
        assert_eq!(world.game_mode_controller.mode(), GameMode::Explore);
        chargen_mode(&tree, &mut world, &mut time, &mut inside);
        assert!(!time.is_paused());
    }

    /// A level-up entered over a paused game: its screen shown (0x2E, 0x00719652), the animation manager left paused (the
    /// level-up's enter jumps past the unpause, 0x00719657), and its leave leaves the game paused (the byte +0x85 set, 0x00719739).
    #[test]
    fn a_level_up_entered_paused_shows_its_screen_and_leaves_the_game_paused() {
        let tree = SharedTree::default();
        tree.0.lock().unwrap().front_end = 2;
        let mut world = paragon_core::world::World::default();
        world.set_game_mode(GameMode::Explore, true);
        world.switch_mode_now();
        world.interface.chargen.level_up = true;
        world.set_game_mode(GameMode::CharGen, false);
        world.tick(0.0);
        let mut time = Time::<Virtual>::default();
        time.pause();
        let mut inside = false;
        chargen_mode(&tree, &mut world, &mut time, &mut inside);
        assert_eq!(tree.0.lock().unwrap().screen, Screen::LevelUp);
        assert!(world.interface.animation_pause.paused());
        assert!(world.finish_chargen(true));
        world.tick(0.0);
        chargen_mode(&tree, &mut world, &mut time, &mut inside);
        assert_eq!(world.game_mode_controller.mode(), GameMode::Explore);
        assert!(time.is_paused());
    }

    /// A creation the front end did not open (a hero already made, as PARAGON_NEW_GAME makes one) has no screen to end it: it
    /// is finished at its enter, and the controller's next update leaves it, the pause let go.
    #[test]
    fn a_creation_with_no_screen_up_is_finished_at_its_enter() {
        let tree = SharedTree::default();
        tree.0.lock().unwrap().front_end = 2;
        let mut world = paragon_core::world::World::default();
        world.set_game_mode(GameMode::Explore, true);
        world.switch_mode_now();
        world.set_game_mode(GameMode::CharGen, false);
        world.tick(0.0);
        let mut time = Time::<Virtual>::default();
        let mut inside = false;
        chargen_mode(&tree, &mut world, &mut time, &mut inside);
        assert!(world.interface.chargen.finished);
        world.tick(0.0);
        assert_eq!(world.game_mode_controller.mode(), GameMode::Explore);
        chargen_mode(&tree, &mut world, &mut time, &mut inside);
        assert!(!time.is_paused());
    }

    /// `GUIMainMenu::OnShow` 0x0072E130: the Escape menu's show turns the tutorials off (0x0072E169) and hides the HUD
    /// (0x0072E179, HideHud) whatever the mode's change left: here explore's shown HUD, the mode not yet switched.
    #[test]
    fn the_escape_menus_show_hides_the_hud_and_turns_the_tutorials_off() {
        let mut world = paragon_core::world::World::default();
        world.set_game_mode(GameMode::Combat, false);
        world.switch_mode_now();
        world.set_game_mode(GameMode::Explore, false);
        world.switch_mode_now();
        assert!(world.interface.tutorials.enabled);
        let tree = SharedTree::default();
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld(world))
            .add_systems(Update, hud_on_mode_change);
        app.update();
        assert_eq!(tree.0.lock().unwrap().hud, Hud::Up);
        assert!(app.world().resource::<ScriptWorld>().0.interface.tutorials.enabled);
        tree.0.lock().unwrap().pushed.push(Screen::MainMenu);
        app.update();
        {
            let t = tree.0.lock().unwrap();
            assert_eq!(t.hud, Hud::Down);
            assert!(
                !app.world().resource::<ScriptWorld>().0.interface.hud_closed,
                "hidden, not closed"
            );
        }
        assert!(!app.world().resource::<ScriptWorld>().0.interface.tutorials.enabled);
        // Only the show does it: the menu left up, a tutorial switched back on stays on.
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .interface
            .tutorials
            .enabled = true;
        app.update();
        assert!(app.world().resource::<ScriptWorld>().0.interface.tutorials.enabled);
    }

    /// A game past the start menu with these screens up, its GUI mode entered (`screen_pause`, GameModeGUI's enter
    /// 0x007187D0), the app that runs the mode's enter and leave.
    fn screens_up(screen: Screen, pushed: &[Screen]) -> (SharedTree, App) {
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = screen;
            t.pushed = pushed.to_vec();
        }
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld::default())
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, screen_pause);
        app.update();
        assert_eq!(
            app.world().resource::<ScriptWorld>().0.game_mode_controller.mode(),
            GameMode::Gui
        );
        (tree, app)
    }

    /// The hide of a name, as the message gives it.
    fn hide(tree: &SharedTree, name: &str) {
        tree.0.lock().unwrap().handle_message_hide_gui_screen_message(name);
    }

    fn mode(app: &App) -> GameMode {
        app.world().resource::<ScriptWorld>().0.game_mode_controller.mode()
    }

    /// `GameModeGUI::Enter` (0x007187D0) pauses the game (`SetPaused(1, 0)` at 0x0071887E) after keeping that it was not
    /// paused (+0x94, 0x00718870), so the leave unpauses it (0x007189A4).
    #[test]
    fn game_mode_gui_enter_0x007187d0_pauses_a_running_game() {
        let (tree, mut app) = screens_up(Screen::Inventory, &[]);
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert!(!app.world().resource::<ScriptWorld>().0.interface.gui_was_paused);
        tree.0.lock().unwrap().screen = Screen::None;
        app.update();
        assert_ne!(mode(&app), GameMode::Gui);
        assert!(
            !app.world().resource::<Time<Virtual>>().is_paused(),
            "the leave unpauses"
        );
    }

    /// Entered with the game paused already, the enter's pause changes nothing and +0x94 is set (0x00718870), so the leave
    /// leaves the game paused (0x007189A4).
    #[test]
    fn game_mode_gui_enter_0x007187d0_keeps_a_pause_already_there() {
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::Inventory;
        }
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld::default())
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, screen_pause);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert!(app.world().resource::<ScriptWorld>().0.interface.gui_was_paused);
        tree.0.lock().unwrap().screen = Screen::None;
        app.update();
        assert_ne!(mode(&app), GameMode::Gui);
        assert!(app.world().resource::<Time<Virtual>>().is_paused(), "the pause stays");
    }

    /// The enter's `SelectDefaultCharacter` (0x0060C890 at 0x00718895): the follower asked for is selected and the request
    /// taken; with none asked for, the controlled creature (`None`).
    #[test]
    fn game_mode_gui_enter_0x007187d0_selects_the_default_character() {
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::Inventory;
            t.gui_follower = Some(4);
        }
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld::default())
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, screen_pause);
        app.update();
        {
            let t = tree.0.lock().unwrap();
            assert_eq!(t.selected_char, Some(4));
            assert_eq!(t.gui_follower, None, "the request taken");
        }
        // Left and entered again with none asked for: the controlled creature.
        tree.0.lock().unwrap().screen = Screen::None;
        app.update();
        tree.0.lock().unwrap().screen = Screen::Inventory;
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        assert_eq!(tree.0.lock().unwrap().selected_char, None);
    }

    /// A name that is no scene (`SceneIdByName` -1, 0x0060FB04) comes to nothing: no screen closed or taken off, and the GUI
    /// mode stays.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_a_name_that_is_no_scene_does_nothing() {
        let (tree, mut app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad]);
        hide(&tree, "NoSuchScene");
        hide(&tree, "");
        {
            let t = tree.0.lock().unwrap();
            assert_eq!((t.screen, t.pushed.clone()), (Screen::MainMenu, vec![Screen::SaveLoad]));
            assert!(!t.closing);
        }
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
    }

    /// The scene on top is closed (`HideAndUnstack` 0x0060FAC0: the GUI's slot 0x38): told its `FinishScene` as it goes, then
    /// taken off, the one under it on top again.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_closes_the_scene_on_top() {
        let (tree, _app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad]);
        hide(&tree, Screen::SaveLoad.name());
        let mut t = tree.0.lock().unwrap();
        assert!(t.closing, "the top screen is closed");
        assert_eq!(t.top(), Screen::SaveLoad, "told its FinishScene before it goes");
        // Its movie told, the frame's pop (`actions`): what was under it is on top.
        t.pop_full_screen();
        t.closing = false;
        assert_eq!(t.top(), Screen::MainMenu);
    }

    /// A scene under the top is taken off the stack wherever it is (`Core::VectorRemoveValue` on +0x1E4, 0x0060FADC); the
    /// screen on top stays up and is not closed.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_takes_a_scene_below_the_top_off() {
        let (tree, _app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad, Screen::Options]);
        hide(&tree, Screen::SaveLoad.name());
        {
            let t = tree.0.lock().unwrap();
            assert_eq!((t.screen, t.pushed.clone()), (Screen::MainMenu, vec![Screen::Options]));
            assert!(!t.closing);
        }
        hide(&tree, Screen::MainMenu.name());
        let t = tree.0.lock().unwrap();
        assert!(!t.up(Screen::MainMenu));
        assert_eq!(t.top(), Screen::Options);
        assert!(!t.closing);
    }

    /// A hide that leaves the full-screen stack empty finishes GameModeGUI (0x0060FB17 the stack's empty test, 0x0060FB35
    /// `SetFinished`): the game leaves the GUI mode.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_an_empty_stack_finishes_the_gui_mode() {
        let (tree, mut app) = screens_up(Screen::Inventory, &[]);
        hide(&tree, Screen::Inventory.name());
        assert!(tree.0.lock().unwrap().closing);
        // Its movie told, the frame's pop (`actions`): nothing is left on the stack.
        {
            let mut t = tree.0.lock().unwrap();
            t.screen = Screen::None;
            t.closing = false;
        }
        app.update();
        assert_ne!(mode(&app), GameMode::Gui);
    }

    /// While a scene is still on the stack after the hide, GameModeGUI is not finished (0x0060FB1E jumps past `SetFinished`).
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_a_scene_left_keeps_the_gui_mode() {
        let (tree, mut app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad]);
        hide(&tree, Screen::MainMenu.name());
        assert!(tree.0.lock().unwrap().any_screen());
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
    }

    /// A fresh tree, shared as the book's messages are given it.
    fn book_tree() -> SharedTree {
        SharedTree(Arc::new(Mutex::new(Tree::default())))
    }

    /// A fresh tree behind the lock the message routing takes.
    fn shared_tree() -> SharedTree {
        SharedTree(Arc::new(Mutex::new(Tree::default())))
    }

    /// `GUIBookback::GUIBookback` (0x007178B0) registers the texts ShowBookContentsMessage, ShowBookFrontMessage,
    /// HideBookFrontMessage and HideBookBackMessage (0x00717ACF, 0x00717B03, 0x00717B37, 0x00717B6B): each, by that name,
    /// reaches its handler and is taken; text it did not register is not.
    #[test]
    fn gui_bookback_0x007178b0_registers_the_four_book_messages_by_text() {
        let world = ScriptWorld::default();
        let tree = shared_tree();
        assert!(book_message("ShowBookContentsMessage", &tree, &world));
        assert!(tree.0.lock().unwrap().bookback.show_contents, "0x00716A40 ran");

        let tree = shared_tree();
        assert!(book_message("ShowBookFrontMessage", &tree, &world));
        assert!(tree.0.lock().unwrap().bookback.front_up, "0x007170C0 ran");

        let tree = shared_tree();
        tree.0.lock().unwrap().bookback.front_up = true;
        assert!(book_message("HideBookFrontMessage", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.front_up, "0x00717100 ran");

        let tree = shared_tree();
        tree.0.lock().unwrap().bookback.back_up = true;
        assert!(book_message("HideBookBackMessage", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.back_up, "0x00717120 ran");

        for other in ["ShowBookBackMessage", "SetShowBlackMessage", "BookBack", ""] {
            let tree = shared_tree();
            assert!(!book_message(other, &tree, &world), "{other:?} is not registered");
            assert_eq!(
                tree.0.lock().unwrap().bookback,
                BookBack::default(),
                "{other:?} changes nothing"
            );
        }
    }

    /// `RegisterHandler_ShowBookContentsMessage` (0x007172A0) binds the class `ShowBookContentsMessage` (its name from
    /// `GetName` 0x00716C90) to GUIBookback's `HandleMessage` (0x00716A40, stored at 0x007172BF), which sets ShowContents:
    /// the message under that name shows the book's contents, read back as the `GUIBookback.ShowContents` attribute.
    #[test]
    fn register_handler_show_book_contents_message_0x007172a0_routes_the_message_to_show_contents() {
        let world = ScriptWorld::default();
        for message in ["ShowBookContentsMessage", "GUIBookback.ShowBookContentsMessage"] {
            let tree = shared_tree();
            assert_eq!(
                tree.0.lock().unwrap().get("GUIBookback.ShowContents").as_deref(),
                Some("0")
            );
            book_message(message, &tree, &world);
            let t = tree.0.lock().unwrap();
            assert!(
                t.bookback.show_contents,
                "{message}: HandleMessage 0x00716A40 sets ShowContents"
            );
            assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("1"), "{message}");
        }
    }

    /// 0x007172A0 registers the message to GUIBookback's class (0x00C082CC): the book backing takes it, and its handler
    /// (0x00716A40) sets ShowContents alone, leaving the scenes shown and ShowBlack as they were.
    #[test]
    fn register_handler_show_book_contents_message_0x007172a0_is_taken_by_the_book_and_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (front_up, back_up, show_black) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents: false,
                show_black,
                front_up,
                back_up,
            };
            assert!(
                book_message("ShowBookContentsMessage", &tree, &world),
                "the book backing takes the message"
            );
            let expected = BookBack {
                show_contents: true,
                show_black,
                front_up,
                back_up,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    /// Puts the world map's journey in the travel state the interface reads as `state`: 1 on the way to an encounter, 2 to
    /// the destination.
    fn in_travel_state(world: &mut ScriptWorld, state: u8) {
        match state {
            1 => world.0.world_map_start_travelling("ran270ar", "start", None),
            2 => world.0.world_map_complete_random_encounter(),
            _ => {}
        }
        assert_eq!(world.0.world_map.travel_state().number(), state);
    }

    /// `RegisterHandler_ShowBookFrontMessage` (0x00717320) binds the class `ShowBookFrontMessage` to GUIBookback's
    /// `HandleMessage` (0x007170C0, stored at 0x0071733F): away from travel to the destination, the front scene shows.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_routes_the_message_to_show_the_front() {
        for state in [0, 1] {
            let mut world = ScriptWorld::default();
            in_travel_state(&mut world, state);
            for message in ["ShowBookFrontMessage", "GUIBookback.ShowBookFrontMessage"] {
                let tree = shared_tree();
                assert!(!tree.0.lock().unwrap().bookback.front_up);
                assert!(
                    book_message(message, &tree, &world),
                    "{message}: the book backing takes it"
                );
                assert!(
                    tree.0.lock().unwrap().bookback.front_up,
                    "{message}, travel state {state}: 0x007170C0 shows scene 0x3C"
                );
            }
        }
    }

    /// While the world map travels to its destination (travel state 2), the handler 0x007170C0 still takes the
    /// message but leaves the front scene as it was.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_is_taken_but_shows_nothing_while_travelling() {
        let mut world = ScriptWorld::default();
        in_travel_state(&mut world, 2);
        for front_up in [false, true] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback.front_up = front_up;
            assert!(
                book_message("ShowBookFrontMessage", &tree, &world),
                "the message is handled"
            );
            assert_eq!(tree.0.lock().unwrap().bookback.front_up, front_up);
        }
    }

    /// 0x00717320 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, and its handler
    /// (0x007170C0) touches the front scene alone, leaving the contents, ShowBlack and the back scene as they were.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_is_taken_by_the_book_and_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (show_contents, show_black, back_up) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents,
                show_black,
                front_up: false,
                back_up,
            };
            assert!(
                book_message("ShowBookFrontMessage", &tree, &world),
                "the book backing takes the message"
            );
            let expected = BookBack {
                show_contents,
                show_black,
                front_up: true,
                back_up,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    /// `RegisterHandler_HideBookFrontMessage` (0x007173A0) binds the class `HideBookFrontMessage` to GUIBookback's
    /// `HandleMessage` (0x00717100, stored at 0x007173BF), which hides scene 0x3C. Unlike the show handler (0x007170C0),
    /// it does not check the world map's travel state.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_routes_the_message_to_hide_the_front() {
        for state in [0, 1, 2] {
            let mut world = ScriptWorld::default();
            in_travel_state(&mut world, state);
            for message in ["HideBookFrontMessage", "GUIBookback.HideBookFrontMessage"] {
                let tree = shared_tree();
                tree.0.lock().unwrap().bookback.front_up = true;
                book_message(message, &tree, &world);
                assert!(
                    !tree.0.lock().unwrap().bookback.front_up,
                    "{message}, travel state {state}: 0x00717100 hides scene 0x3C"
                );
            }
        }
    }

    /// 0x007173A0 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, and the handler
    /// returns 1 (0x00717114), whether or not the front scene was up.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_is_taken_by_the_book() {
        let world = ScriptWorld::default();
        for front_up in [false, true] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback.front_up = front_up;
            assert!(
                book_message("HideBookFrontMessage", &tree, &world),
                "front_up {front_up}: the book backing takes the message"
            );
            assert!(!tree.0.lock().unwrap().bookback.front_up);
        }
    }

    /// The handler 0x00717100 hides only scene 0x3C: the contents, ShowBlack and the back scene (0x3B) stay as they were.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (show_contents, show_black, back_up) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents,
                show_black,
                front_up: true,
                back_up,
            };
            book_message("HideBookFrontMessage", &tree, &world);
            let expected = BookBack {
                show_contents,
                show_black,
                front_up: false,
                back_up,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    /// `RegisterHandler_HideBookBackMessage` (0x00717420) binds the class `HideBookBackMessage` to GUIBookback's
    /// `HandleMessage` (0x00717120, stored at 0x0071743F). With no book screen up, `GetShowBookBack` (slot 0x68, called
    /// at 0x00717130) is false, so the handler hides scene 0x3B (slot 0x38 with 0x3B at 0x00717147).
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_hides_the_back_with_no_book_screen_up() {
        let world = ScriptWorld::default();
        for (front_end, screen) in [(2, Screen::None), (2, Screen::MainMenu), (0, Screen::Journal)] {
            for message in ["HideBookBackMessage", "GUIBookback.HideBookBackMessage"] {
                let tree = shared_tree();
                {
                    let mut t = tree.0.lock().unwrap();
                    t.front_end = front_end;
                    t.screen = screen;
                    t.bookback.back_up = true;
                }
                book_message(message, &tree, &world);
                assert!(
                    !tree.0.lock().unwrap().bookback.back_up,
                    "{message}, front end {front_end}, {screen:?}: 0x00717120 hides scene 0x3B"
                );
            }
        }
    }

    /// While a book screen is up, `GetShowBookBack` is true and 0x00717120 jumps past the hide (0x00717134): the back
    /// scene 0x3B stays up, and the book backing still takes the message.
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_keeps_the_back_while_a_book_screen_is_up() {
        let world = ScriptWorld::default();
        for screen in [Screen::Journal, Screen::Inventory, Screen::WorldMap] {
            let tree = shared_tree();
            {
                let mut t = tree.0.lock().unwrap();
                t.front_end = 2;
                t.screen = screen;
                t.bookback.back_up = true;
            }
            assert!(
                book_message("HideBookBackMessage", &tree, &world),
                "{screen:?}: the book backing takes the message"
            );
            assert!(
                tree.0.lock().unwrap().bookback.back_up,
                "{screen:?}: GetShowBookBack is true, so 0x3B stays up"
            );
        }
    }

    /// 0x00717420 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, since the handler
    /// returns 1 (0x0071714B). The handler 0x00717120 closes only scene 0x3B, whose close (`GUIBookback::Close` 0x00717090)
    /// puts ShowContents to 0 (0x007170BB): ShowBlack and the front scene (0x3C) stay as they were.
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_is_taken_and_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (show_contents, show_black, front_up) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents,
                show_black,
                front_up,
                back_up: true,
            };
            assert!(
                book_message("HideBookBackMessage", &tree, &world),
                "the book backing takes the message"
            );
            let expected = BookBack {
                show_contents: false,
                show_black,
                front_up,
                back_up: false,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    /// The app that runs the book's switches ([`book_scene`]) over `tree`.
    fn book_app(tree: &SharedTree) -> App {
        let mut app = App::new();
        app.insert_resource(tree.clone()).add_systems(Update, book_scene);
        app
    }

    /// `GUIWorldMap::Close` (0x0072EF40) first runs `GUIScene`'s Close (0x00A55910): the map has no outro, so it is taken
    /// away at once and its movie told to finish (whose `FinishScene` sends `WorldMapClosed`).
    #[test]
    fn close_0x0072ef40_takes_the_world_map_away_at_once_and_finishes_it() {
        let mut t = Tree {
            front_end: 2,
            screen: Screen::WorldMap,
            ..Tree::default()
        };
        t.pop_full_screens();
        assert!(!t.up(Screen::WorldMap));
        assert!(!t.closing, "no outro to wait for");
        assert_eq!(t.finishing, [Screen::WorldMap]);
    }

    /// `GUIWorldMap::Close` (0x0072EF40) then sets the book backing's ShowBlack false (0x0072EF5D, 0x00716A00): the black the
    /// map as the loading screen turned on (0x006C60D5) stays while the map is up and is off once it is closed; off stays off.
    #[test]
    fn close_0x0072ef40_turns_the_black_backing_off() {
        let tree = book_tree();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::WorldMap;
            t.loading_map = true;
            t.loading_up = true;
        }
        let mut app = book_app(&tree);
        app.update();
        assert!(tree.0.lock().unwrap().bookback.show_black, "on under the load");
        tree.0.lock().unwrap().loading_up = false;
        app.update();
        assert!(tree.0.lock().unwrap().bookback.show_black, "the map still up");
        tree.0.lock().unwrap().pop_full_screens();
        app.update();
        assert!(!tree.0.lock().unwrap().bookback.show_black, "off at the close");

        // Already off: the close leaves it off.
        let tree = book_tree();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::WorldMap;
        }
        let mut app = book_app(&tree);
        app.update();
        assert!(!tree.0.lock().unwrap().bookback.show_black);
        tree.0.lock().unwrap().pop_full_screens();
        app.update();
        assert!(!tree.0.lock().unwrap().bookback.show_black);
    }

    /// SetShowBlack (0x00716A00) writes ShowBlack (+0xD0) alone: the world map closed off a book screen still up leaves
    /// ShowContents and the two book scenes (0x3B, 0x3C) as they were.
    #[test]
    fn close_0x0072ef40_changes_only_show_black() {
        let tree = book_tree();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::Journal;
            t.pushed = vec![Screen::WorldMap];
        }
        let mut app = book_app(&tree);
        app.update();
        let before = {
            let mut t = tree.0.lock().unwrap();
            t.bookback.show_contents = true;
            t.bookback.show_black = true;
            (t.bookback.show_contents, t.bookback.front_up, t.bookback.back_up)
        };
        app.update();
        tree.0.lock().unwrap().pushed.clear();
        app.update();
        let t = tree.0.lock().unwrap();
        assert!(!t.bookback.show_black);
        assert_eq!(
            (t.bookback.show_contents, t.bookback.front_up, t.bookback.back_up),
            before
        );
    }
}
