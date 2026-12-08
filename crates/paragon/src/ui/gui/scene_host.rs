//! The host's side of the scenes' and screens' rules: the HUD's set on a mode change, the scenes' events, the
//! book, the pause of a full-screen screen, the front end and character creation's mode.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::ui::gui::movies::MovieNode;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game::party::{PartyData, selection};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::game_modes::game_mode_loading::LoadingRequest;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::{GameMode, Interface, ModeData};
use paragon_core::world::WorldState;
use paragon_core::world::state::{effects_holder::Effects, object_table::Objects};
use paragon_core::world::worldmap::WorldMap;

/// The world behind a full-screen screen blurred and desaturated (da_blurdesaturate, switched on by the scene's
/// book-frame bit): in over 0.25 s, out over 1 s (lib-agent-2), off on the book back's close (`GUIBookback::Close`
/// 0x00717090), the rule [`paragon_core::rendering::frame_effects::FrameEffects::follow_book`].
pub(super) fn book_blur(
    tree: Res<SharedTree>,
    mut effects: ResMut<paragon_core::rendering::frame_effects::FrameEffects>,
) {
    let (up, back_up) = {
        let t = tree.lock();
        (t.book_up(), t.bookback.back_up)
    };
    effects.follow_book(up, back_up);
}

pub(super) fn screens(tree: Res<SharedTree>, mut nodes: Query<(&MovieNode, &mut Visibility)>) {
    let tree = tree.lock();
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

/// The HUD for the movies (`Tree::hud`), as core's mode switch left it
/// ([`paragon_core::gui::Interface::on_game_mode_changed`], `OnGameModeChanged` 0x0060BC60), with what that switch asks
/// of the screens reported first: whether one of the twelve panels is up (`IsFullScreenPanelShown` 0x00606DB0) and
/// whether a box is. A training mode's change runs the rule again (`SetTrainingMode` 0x00692E90 calls
/// `OnGameModeChanged` after every change, 0x0069316A). The Escape menu's show hides the HUD whatever the mode's change
/// left (`GUIMainMenu::OnShow` 0x0072E130 → HideHud), and nothing undoes that until the next change; the same show
/// turns the tutorials off first ([`paragon_core::world::World::gui_main_menu_on_show`]).
pub(super) fn hud_on_mode_change(
    tree: Option<Res<SharedTree>>,
    world: Option<rules::Rules>,
    mut interface: Option<ResMut<Interface>>,
    mode: Option<Res<GameModeController>>,
    mut last_training: Local<Option<i32>>,
    mut menu_was_up: Local<bool>,
) {
    let (Some(tree), Some(world), Some(interface), Some(mode)) = (tree, world, interface.as_deref_mut(), mode) else {
        return;
    };
    let training = interface.training_mode;
    let mut t = tree.lock();
    t.training = training != 0;
    t.report_screens(interface);
    if last_training.is_some_and(|last| last != training) {
        interface.on_game_mode_changed(mode.mode());
    }
    *last_training = Some(training);
    let menu = t.up(Screen::MainMenu);
    if menu && !*menu_was_up {
        if world.get(world.module()).is_some() {
            interface.tutorials.enabled = false;
        }
        interface.hide_hud();
    }
    *menu_was_up = menu;
    t.hud = interface.hud;
}

/// The engine's ShowScene and its hide, told to the scripts: a scene that has come up raises EVENT_TYPE_GUI_OPENED (and
/// the inventory's, the level-up's and the tactics' their training events; paragon_core::gui::system::gui_opened), a
/// scene gone lets go of its shown flag (gui_closed). The rules' `gui_shown` is the one record of what is up as the
/// scripts know it. Exclusive: the events run the scripts at once.
pub(super) fn scene_events(world: &mut World) {
    let Some(tree) = world.get_resource::<SharedTree>() else {
        return;
    };
    if !super::scripts_ready(world) {
        return;
    }
    let up = scene_snapshot(&tree.lock());
    let shown = |scene: &i32| up.iter().flatten().any(|&(id, _)| id == *scene);
    if world
        .resource::<Interface>()
        .gui_shown
        .iter()
        .any(|scene| !shown(scene))
    {
        world.resource_mut::<Interface>().gui_shown.retain(|scene| {
            if shown(scene) {
                true
            } else {
                debug!("gui: scene {scene} hidden");
                false
            }
        });
    }
    for (scene, container) in up.into_iter().flatten() {
        if world.resource::<Interface>().gui_shown.contains(&scene) {
            continue;
        }
        rules::with_game(world, |f| paragon_core::gui::system::gui_opened(f, scene, container));
        info!("gui: scene {scene} shown (GUI_OPENED)");
    }
}

/// `Tree::scenes_up` in a fixed buffer: snapshot before scripts can change the tree, without a frame allocation.
fn scene_snapshot(
    tree: &paragon_core::gui::tree::Tree,
) -> [Option<(i32, bool)>; paragon_core::gui::scenes::SCENES.len()] {
    use paragon_core::gui::scenes;

    std::array::from_fn(|i| {
        let scene = &scenes::SCENES[i];
        let shown = tree.front_end != 0
            && match Screen::of_id(scene.id) {
                Screen::None => {
                    matches!(
                        scene.id,
                        scenes::FLOATY_LAYER
                            | scenes::NAV_BAR
                            | scenes::ARMY_CONTROL
                            | scenes::MINIMAP
                            | scenes::PORTRAITS
                            | scenes::QUICKBAR
                            | scenes::NOTIFICATIONS
                            | scenes::CONVERSATION
                            | scenes::SLIDESHOW
                            | scenes::DEATH_SCREEN
                            | scenes::LOADING
                            | scenes::LIGHT_LOADING
                            | scenes::SAVING
                            | scenes::BOOK_BACK
                            | scenes::BOOK_FRONT
                            | scenes::CHARGEN
                    ) && tree.screen_open(scene.movie)
                }
                Screen::PopupLayer => false,
                screen => tree.up(screen),
            };
        shown.then_some((scene.id, scene.id == scenes::INVENTORY && tree.container.is_some()))
    })
}

/// `QuickSave`'s `SaveGameMessage -1 2` (F5), which only the explore mode's group lets through
/// (`Input::RegisterInputMessages` 0x006DC900: the explore group and the training tutorial's, not combat's), asked
/// with no screen or message box up (`screen_keys`), for the save, which needs the whole world.
#[derive(Resource, Default)]
pub struct QuickSaveKey(pub(super) bool);

/// The Saving scene's state between the save (saving.rs) and the tree the movie is shown by, and the quicksave key.
pub(super) fn saving_scene(
    tree: Res<SharedTree>,
    mut key: ResMut<QuickSaveKey>,
    saving: ResMut<crate::save::saving::Saving>,
    mut commands: Commands,
) {
    if key.0 {
        key.0 = false;
        // A quicksave can run MODULE_PRESAVE. Publish the scene after that handler returns.
        let tree = tree.clone();
        commands.queue(move |world: &mut World| {
            crate::save::saving::quicksave(world);
            sync_saving_scene(&tree, world.resource_mut::<crate::save::saving::Saving>());
        });
    } else {
        sync_saving_scene(&tree, saving.into());
    }
}

fn sync_saving_scene(tree: &SharedTree, mut saving: Mut<crate::save::saving::Saving>) {
    let mut t = tree.lock();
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

/// The book's show and hide on `GUIBookback`'s switches: going away, or going up on a back not shown, it starts with
/// its contents hidden (`SetShowBookBack(false)` 0x0060B1CD, OnShow 0x007169D0, Close 0x00717090), until its frame 2
/// asks for them ([`book_message`]). The world map serving as the loading screen
/// (`GameModeLoading::UseWorldMapAsScreen` 0x006C60D5) turns the black backing on, its close (0x0072EF61) off.
pub(super) fn book_scene(tree: Res<SharedTree>, mut was_up: Local<bool>, mut was_map: Local<bool>) {
    tree.lock().book_scene(&mut was_up, &mut was_map);
}

/// The book's messages, which bookback.gfx and bookfront.gfx send: `GUIBookback.ShowBookContents` (0x00716A40: the
/// pages may show), `ShowBookFront` (0x007170C0), `HideBookFront` (0x00717100) and `HideBookBack` (0x00717120, at the
/// end of the book's outro). True where it was one of them.
///
/// `GUI::GUIBookback::RegisterHandler_ShowBookContentsMessage` (0x007172A0) is this routing for its message: the class
/// `ShowBookContentsMessage` (its name, `GetName` 0x00716C90) is registered to GUIBookback's `HandleMessage`
/// (0x00716A40). `GUI::GUIBookback::RegisterHandler_ShowBookFrontMessage` (0x00717320) is the same for
/// `ShowBookFrontMessage`: it is registered to GUIBookback's `HandleMessage` (0x007170C0,
/// [`paragon_core::gui::views::BookBack::show_book_front`]). `GUI::GUIBookback::RegisterHandler_HideBookFrontMessage`
/// (0x007173A0) is the same for `HideBookFrontMessage`: it is registered to GUIBookback's `HandleMessage` (0x00717100,
/// [`paragon_core::gui::views::BookBack::hide_book_front`]). `GUI::GUIBookback::RegisterHandler_HideBookBackMessage`
/// (0x00717420) is the same for `HideBookBackMessage`: it is registered to GUIBookback's `HandleMessage` (0x00717120,
/// [`paragon_core::gui::views::BookBack::hide_book_back`]).
pub(super) fn book_message(message: &str, tree: &SharedTree, world: &paragon_core::world::World) -> bool {
    let state = world.world_map().travel_state().number();
    tree.lock().book_message(message, state)
}

/// Exit Game (the Escape menu's): the application quits.
pub(super) fn quit_asked(tree: Res<SharedTree>, mut exit: MessageWriter<AppExit>) {
    if tree.lock().quit {
        exit.write(AppExit::Success);
    }
}

// Keep the host's screen-stack rules in step with Tree::follow_gui_mode.
const IN_GAME: u8 = 2;
const SUMMON_LINK: i32 = 0x3F1;

/// What the screens asked of the GUI mode, and whether that mode has entered since the request.
#[derive(Default)]
pub(super) struct GuiModeFollow {
    asked: bool,
    entered: bool,
    over_death: bool,
}

/// Follow the full-screen stack and report its panels before filing a mode change.
pub(super) fn screen_pause(
    state: Option<Res<WorldState>>,
    tree: Option<Res<SharedTree>>,
    mut mode: Option<ResMut<GameModeController>>,
    mut interface: Option<ResMut<Interface>>,
    map: Option<Res<WorldMap>>,
    party: Option<Res<PartyData>>,
    objects: Option<Res<Objects>>,
    effects: Query<&Effects>,
    mut follow: Local<GuiModeFollow>,
    mut commands: Commands,
) {
    let (Some(_), Some(tree), Some(mode), Some(interface), Some(map), Some(party), Some(objects)) =
        (state, tree, mode.as_mut(), interface.as_mut(), map, party, objects)
    else {
        return;
    };
    let mut tree = tree.lock();
    let current = mode.mode();
    let any_screen = tree.any_screen();
    follow.over_death = paragon_core::game_modes::screens::pushed_over_death(follow.over_death, current, any_screen);
    let asks = tree.front_end == IN_GAME
        && (tree.full_screens.ids().contains(&Screen::PopupLayer)
            || (!matches!(tree.full_screens.base(), Screen::PartyPicker | Screen::LevelUp)
                && any_screen
                && !follow.over_death));
    let panel_shown = tree.is_full_screen_panel_shown();
    if interface.full_screen_panel != panel_shown {
        interface.full_screen_panel = panel_shown;
    }
    if std::mem::replace(&mut follow.asked, asks) != asks {
        follow.entered = false;
        if asks && current != GameMode::Gui {
            mode.set_game_mode(GameMode::Gui, false, None);
        } else if !asks && current == GameMode::Gui {
            // Core owns the GUI mode's private finished flag.
            commands.queue(|world: &mut World| {
                paragon_core::world::World::from_ecs_mut(world).finish_gui_mode();
            });
        }
        return;
    }
    if !asks {
        return;
    }
    if current == GameMode::Gui && !follow.entered {
        follow.entered = true;
        let controlled = selection::controlled(&party);
        let redirect = objects
            .entity(controlled)
            .and_then(|entity| effects.get(entity).ok())
            .and_then(|effects| summoned_default(&party, controlled, effects));
        tree.select_default_character(redirect);
    } else if current != GameMode::Gui && follow.entered {
        follow.entered = false;
        let map_loading = current == GameMode::Loading && interface.loading_world_map_asked;
        if !paragon_core::gui::system::keeps_world_map_up(
            map_loading,
            tree.up(Screen::WorldMap),
            map.travel_state().number(),
        ) {
            tree.pop_full_screens();
        }
    }
}

/// The GUI mode selects a controlled party summon's summoner when it has exactly one summon link.
fn summoned_default(party: &PartyData, controlled: u32, effects: &Effects) -> Option<u32> {
    use paragon_core::scripting::value::OBJECT_INVALID;

    if !party.membership.pool().contains(&controlled) {
        return None;
    }
    let mut links = effects
        .with_invalid()
        .iter()
        .filter(|effect| effect.kind == SUMMON_LINK);
    let link = links.next()?;
    if links.next().is_some() {
        return None;
    }
    let summoner = *link.script.objects().first()?;
    (summoner != controlled && summoner != OBJECT_INVALID).then_some(summoner)
}

/// `GameModeExplore::Enter` (0x0070E820, the combat mode's enter too) has the GUI system select its default character
/// (0x0070E959, [`paragon_core::gui::tree::Tree::select_default_character`]): a follower the screens' arrows left
/// selected goes back to the controlled creature. Not in the GUI mode, so no summon's redirect (0x0060C8FF). Run at the
/// enter of explore or combat (crate::modes).
pub(super) fn explore_select_default(tree: Res<SharedTree>) {
    tree.lock().select_default_character(None);
}

/// The front end's steps the engine takes outside the movies: the module's load New Game asked for (MODULE_LOAD and
/// MODULE_START sent to the module, whose start plays the intro), creation opened when a script starts it
/// (StartCharGen, mode 0, at the intro's end: sp_module_start's `GEN_START_CHARGEN`, DAOLib dev/CHARGEN.md), and the
/// hero list the menu's Load Game and Resume are enabled by. Then follow character creation's mode.
pub(super) fn front_end(
    tree: Option<Res<SharedTree>>,
    module: Option<Res<crate::world::level::module_events::ModuleLoaded>>,
    video: Option<Res<crate::ui::video::Movies>>,
    p: FrontEndState,
    mut listed: Local<bool>,
    mut in_chargen: Local<bool>,
    mut commands: Commands,
) {
    let (Some(tree), Some(module), Some(video)) = (tree, module, video) else {
        return;
    };
    let FrontEndState {
        state,
        install,
        talks,
        mode,
        interface,
        party,
        chargen,
    } = p;
    let (Some(_), Some(_), Some(_), Some(mut mode), Some(mut interface), Some(party), Some(mut chargen)) =
        (state, install, talks, mode, interface, party, chargen)
    else {
        return;
    };
    let request = interface.start_chargen;
    if request.is_some() {
        interface.start_chargen = None;
    }
    let front = {
        let mut t = tree.lock();
        t.movie_playing = video.busy();
        // New Game's module load is a forced kind 8 request.
        if std::mem::take(&mut t.module_asked) && module.held {
            mode.set_game_mode(
                GameMode::Loading,
                true,
                Some(ModeData::Loading(LoadingRequest::Game { from_save: false })),
            );
        }
        match request {
            Some((_, 0)) if t.front_end == 3 => {
                t.front_end = 1;
                t.chargen_import = interface.chargen_import_enabled;
                *chargen = CharGenState::default();
                crate::creature::character::make_head(None);
                info!("front end: character creation");
            }
            // The level-up (0x0066B0E0, mode 1; an auto level-up core has answered in the command and asks nothing):
            // scene 0x2E's object, which the GUI system's slot 0x60 answers (the CALL at 0x0066B32B), is given the
            // creature (its +0xC0, 0x0066B335), and the mode asked for shows the scene as it is entered
            // (`chargen_mode`).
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
        commands.queue(|world: &mut World| {
            crate::ui::saves::refresh(
                world.resource::<SharedTree>(),
                rules::rules(world),
                &world.resource::<Install>().0,
                world.resource::<Talks>(),
                crate::ui::saves::Choose::ResetForPregame,
            );
        });
    }
    *listed = front == 0;
    let now = mode.mode() == GameMode::CharGen;
    if now && !*in_chargen {
        chargen_entered(&tree, selection::controlled(&party), &mut interface);
    }
    *in_chargen = now;
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct FrontEndState<'w> {
    state: Option<Res<'w, WorldState>>,
    install: Option<Res<'w, Install>>,
    talks: Option<Res<'w, Talks>>,
    mode: Option<ResMut<'w, GameModeController>>,
    interface: Option<ResMut<'w, Interface>>,
    party: Option<Res<'w, PartyData>>,
    chargen: Option<ResMut<'w, CharGenState>>,
}

/// Character creation's mode (11, `GameModeCharGen`) as the host sees it entered, the controller's switch having made
/// the enter's world part (core's `enter_leave`: the pause remembered, `SetPaused(1, 0)` at 0x00719610, the animation
/// manager unpaused for creation at 0x0071966D) and, on the way out, the leave's unpause (0x00719741).
///
/// The host's part of the enter (`GameModeCharGen::Enter` 0x00719540, core's
/// [`paragon_core::gui::mode_effects::game_mode_char_gen_entered`]): the selected character the controlled one
/// (`SetSelectedChar` 0x0060C830 at 0x00719641); the one full-screen screen shown (`ShowOnlyFullScreen` 0x00611740):
/// the level-up's (0x2E, 0x00719652), or for creation the creation screen (1, 0x0071965B), already up from the request.
/// The input group and the camera's collision are contexts.rs's.
///
/// A creation the front end did not open (front_end not 1: the hero PARAGON_NEW_GAME makes, which has no creation
/// screen) has no screen whose hide (`HideFullScreenGUIMessage` 0x0060B2E0) finishes the mode, so it is finished at its
/// enter (`World::finish_chargen`), and the controller's next update leaves it.
fn chargen_entered(tree: &SharedTree, controlled: u32, interface: &mut Interface) {
    let mut tree = tree.lock();
    tree.set_selected_char(Some(controlled));
    if interface.chargen.entered().screen == Screen::LevelUp.id() {
        tree.full_screens.show_only(Screen::LevelUp);
        interface.open_container = None;
    } else if tree.front_end != 1 {
        interface.chargen.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game_modes::game_mode_controller::NoHost;
    use paragon_core::gui::tree::Hud;
    use paragon_core::gui::views::BookBack;

    #[test]
    fn scene_snapshot_matches_core_for_modes_screens_and_visibility() {
        let mut tree = paragon_core::gui::tree::Tree::default();
        for front_end in 0..=3 {
            tree.front_end = front_end;
            for mode in GameMode::ALL {
                tree.game_mode = mode;
                for scene in paragon_core::gui::scenes::SCENES {
                    tree.full_screens.show_only(Screen::of_id(scene.id));
                    for visible in [false, true] {
                        tree.hud = if visible { Hud::Up } else { Hud::Down };
                        tree.interface_hidden = !visible;
                        tree.training = visible;
                        tree.saving_up = visible;
                        tree.loading_up = visible;
                        tree.bookback.front_up = visible;
                        tree.bookback.back_up = visible;
                        tree.container = visible.then(Default::default);
                        let snapshot: Vec<_> = scene_snapshot(&tree).into_iter().flatten().collect();
                        assert_eq!(
                            snapshot,
                            tree.scenes_up(),
                            "front {front_end}, {mode:?}, scene {}",
                            scene.id
                        );
                    }
                }
            }
        }
    }

    /// `GameModeExplore::Enter` (0x0070E820) calls `SelectDefaultCharacter` (0x0060C890, at 0x0070E959): entering
    /// explore from a screen, or combat from explore, puts the screens' creature back on the controlled one.
    #[test]
    fn game_mode_explore_enter_0x0070e820_selects_the_default_character() {
        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
        rules::rules_into(app.world_mut(), world);
        app.init_resource::<SharedTree>().add_plugins(crate::modes::ModesPlugin);
        crate::ui::gui::add_mode_hooks(&mut app);
        app.update();
        let tree = app.world().resource::<SharedTree>().clone();
        tree.lock().set_selected_char(Some(2));
        app.update();
        assert_eq!(tree.lock().selected_char, Some(2), "still in the GUI mode");
        crate::modes::enter_for_test(app.world_mut(), GameMode::Explore);
        app.update();
        assert_eq!(tree.lock().selected_char, None);
        tree.lock().set_selected_char(Some(2));
        crate::modes::enter_for_test(app.world_mut(), GameMode::Combat);
        app.update();
        assert_eq!(tree.lock().selected_char, None);
    }

    /// The front end run for one frame on a StartCharGen level-up request (mode 1) for `creature`, with the creature's
    /// auto level-up as `auto` (none: never set), and with character creation's mode entered as the controller enters
    /// it where StartCharGen asked for it (`entered`, the level-up byte set): the screen up, the creature it works on
    /// and whether the clock is paused after. None without the install.
    fn level_up_request(creature: u32, auto: Option<i32>, entered: bool) -> Option<(Screen, u32, bool)> {
        let install = crate::test_support::install()?;
        let mut world = paragon_core::world::World::default();
        world.interface_mut().start_chargen = Some((creature, 1));
        if let Some(a) = auto {
            world.interface_mut().auto_level_up.insert(creature, a);
        }
        if entered {
            world.interface_mut().chargen.level_up = true;
            world.set_game_mode(GameMode::CharGen, true);
            world.update_game_mode(&mut NoHost);
        }
        let tree = SharedTree::default();
        // Past the start menu (0 lists the heroes) and not waiting on creation (3).
        tree.lock().front_end = 2;
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.insert_resource(tree.clone())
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
            rules::rules(app.world()).interface().start_chargen,
            None,
            "the request is taken"
        );
        let paused = rules::rules(app.world()).paused();
        let t = tree.lock();
        Some((t.full_screens.base(), t.levelup, paused))
    }

    /// STARTCHARGEN (0x0066B0E0) takes the GetValue path only with auto level-up on (`GetAutoLevelUp` not 0): with it
    /// off, or never set, the level-up screen's object is given the creature (0x0066B335), and the screen is shown, the
    /// game paused, by character creation's mode as it is entered (0x00719652, 0x00719610).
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

    /// The level-up's request alone shows nothing (0x0066B0E0 gives the screen's object its creature and asks for the
    /// mode); the screen comes with the mode's enter (`ShowOnlyFullScreen(0x2E)` at 0x00719652), not GameModeGUI's.
    #[test]
    fn a_level_up_request_waits_for_its_mode_to_show_the_screen() {
        let Some((screen, levelup, paused)) = level_up_request(7, None, false) else {
            return;
        };
        assert_eq!(screen, Screen::None);
        assert_eq!(levelup, 7);
        assert!(!paused);
    }

    /// A world in explore that has asked for character creation's mode (the controller enters it at the tick), with the
    /// level-up byte `level_up` and paused by `paused`; the tree's front end at `front_end`.
    fn chargen_asked(front_end: u8, level_up: bool, paused: bool) -> (SharedTree, paragon_core::world::World) {
        let tree = SharedTree::default();
        tree.lock().front_end = front_end;
        let mut world = paragon_core::world::World::default();
        world.set_game_mode(GameMode::Explore, true);
        world.update_game_mode(&mut NoHost);
        world.interface_mut().chargen.level_up = level_up;
        if paused {
            assert!(world.set_paused(true));
        }
        world.set_game_mode(GameMode::CharGen, false);
        world.tick(0.0);
        (tree, world)
    }

    /// Character creation's mode entered by the controller (core's take): the enter pauses the game (0x00719610),
    /// remembering it was not (0x00719602), and unpauses the animation manager for creation (0x0071966D); the creation
    /// screen's hide finishes the mode (0x0060B200 → 0x00719290), the controller's next update leaves it for the base
    /// mode, and the leave unpauses what the enter paused (0x00719741).
    #[test]
    fn creations_mode_pauses_the_world_but_not_its_figure_and_its_leave_unpauses() {
        let (tree, mut world) = chargen_asked(1, false, false);
        let controlled = selection::controlled(world.party_state());
        chargen_entered(&tree, controlled, world.interface_mut());
        assert!(world.paused());
        assert!(!world.clock().animation_pause.paused(), "creation's figure moves");
        assert!(!world.interface().chargen.finished, "the creation screen ends it");
        assert!(world.finish_chargen(true));
        world.tick(0.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
        assert!(!world.paused());
    }

    /// A level-up entered over a paused game: its screen shown (0x2E, 0x00719652), the animation manager left paused
    /// (the level-up's enter jumps past the unpause, 0x00719657), and its leave leaves the game paused (the byte +0x85
    /// set, 0x00719739).
    #[test]
    fn a_level_up_entered_paused_shows_its_screen_and_leaves_the_game_paused() {
        let (tree, mut world) = chargen_asked(2, true, true);
        let controlled = selection::controlled(world.party_state());
        chargen_entered(&tree, controlled, world.interface_mut());
        assert_eq!(tree.lock().full_screens.base(), Screen::LevelUp);
        assert!(world.clock().animation_pause.paused());
        assert!(world.finish_chargen(true));
        world.tick(0.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
        assert!(world.paused());
    }

    /// A creation the front end did not open (a hero already made, as PARAGON_NEW_GAME makes one) has no screen to end
    /// it: it is finished at its enter, and the controller's next update leaves it, the pause let go.
    #[test]
    fn a_creation_with_no_screen_up_is_finished_at_its_enter() {
        let (tree, mut world) = chargen_asked(2, false, false);
        let controlled = selection::controlled(world.party_state());
        chargen_entered(&tree, controlled, world.interface_mut());
        assert!(world.interface().chargen.finished);
        world.tick(0.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
        assert!(!world.paused());
    }

    /// `GUIMainMenu::OnShow` 0x0072E130: the Escape menu's show turns the tutorials off (0x0072E169) and hides the HUD
    /// (0x0072E179, HideHud) whatever the mode's change left: here explore's shown HUD, the mode not yet switched.
    #[test]
    fn the_escape_menus_show_hides_the_hud_and_turns_the_tutorials_off() {
        let mut world = paragon_core::world::World::default();
        world.set_game_mode(GameMode::Combat, false);
        world.update_game_mode(&mut NoHost);
        world.set_game_mode(GameMode::Explore, false);
        world.update_game_mode(&mut NoHost);
        assert!(world.interface().tutorials.enabled);
        let tree = SharedTree::default();
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.insert_resource(tree.clone())
            .add_systems(Update, hud_on_mode_change);
        app.update();
        assert_eq!(tree.lock().hud, Hud::Up);
        assert!(rules::rules(app.world()).interface().tutorials.enabled);
        tree.lock().full_screens.show_and_push(Screen::MainMenu);
        app.update();
        assert_eq!(tree.lock().hud, Hud::Down);
        assert!(!rules::rules(app.world()).interface().hud_closed, "hidden, not closed");
        assert!(!rules::rules(app.world()).interface().tutorials.enabled);
        // Only the show does it: the menu left up, a tutorial switched back on stays on.
        app.world_mut().resource_mut::<Interface>().tutorials.enabled = true;
        app.update();
        assert!(rules::rules(app.world()).interface().tutorials.enabled);
    }

    /// A tree past the start menu with `screen` alone up.
    fn tree_with(screen: Screen) -> SharedTree {
        let tree = SharedTree::default();
        let mut t = tree.lock();
        t.front_end = 2;
        t.full_screens.show_only(screen);
        drop(t);
        tree
    }

    /// The app that runs the GUI mode's enter and leave (`screen_pause`, GameModeGUI's enter 0x007187D0) over `tree`,
    /// then the head of the world's frame as `world_pass::world_frame` makes it: the controller's update.
    fn gui_mode_app(tree: &SharedTree) -> App {
        fn frame_head(world: &mut World) {
            paragon_core::world::World::from_ecs_mut(world).update_game_mode(&mut NoHost);
        }
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(tree.clone())
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, (screen_pause, frame_head).chain());
        app
    }

    fn paused(app: &App) -> bool {
        rules::rules(app.world()).paused()
    }

    fn mode(app: &App) -> GameMode {
        rules::rules(app.world()).game_mode_controller().mode()
    }

    /// `GameModeGUI::Enter` (0x007187D0) pauses the game (`SetPaused(1, 0)` at 0x0071887E) after keeping that it was
    /// not paused (+0x94, 0x00718870), so the leave unpauses it (0x007189A4).
    #[test]
    fn game_mode_gui_enter_0x007187d0_pauses_a_running_game() {
        let tree = tree_with(Screen::Inventory);
        let mut app = gui_mode_app(&tree);
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        assert!(paused(&app));
        assert!(!rules::rules(app.world()).interface().gui_was_paused);
        tree.lock().full_screens.pop_all();
        app.update();
        assert_ne!(mode(&app), GameMode::Gui);
        assert!(!paused(&app), "the leave unpauses");
    }

    /// Entered with the game paused already, the enter's pause changes nothing and +0x94 is set (0x00718870), so the
    /// leave leaves the game paused (0x007189A4).
    #[test]
    fn game_mode_gui_enter_0x007187d0_keeps_a_pause_already_there() {
        let tree = tree_with(Screen::Inventory);
        let mut app = gui_mode_app(&tree);
        paragon_core::world::World::from_ecs_mut(app.world_mut()).set_paused(true);
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        assert!(paused(&app));
        assert!(rules::rules(app.world()).interface().gui_was_paused);
        tree.lock().full_screens.pop_all();
        app.update();
        assert_ne!(mode(&app), GameMode::Gui);
        assert!(paused(&app), "the pause stays");
    }

    /// The enter's `SelectDefaultCharacter` (0x0060C890 at 0x00718895): the follower asked for is selected and the
    /// request taken; with none asked for, the controlled creature (`None`).
    #[test]
    fn game_mode_gui_enter_0x007187d0_selects_the_default_character() {
        let tree = tree_with(Screen::Inventory);
        tree.lock().gui_follower = Some(4);
        let mut app = gui_mode_app(&tree);
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        // The selection is the enter's, made once the mode is entered.
        app.update();
        {
            let t = tree.lock();
            assert_eq!(t.selected_char, Some(4));
            assert_eq!(t.gui_follower, None, "the request taken");
        }
        // Left and entered again with none asked for: the controlled creature.
        tree.lock().full_screens.pop_all();
        app.update();
        tree.lock().full_screens.show_only(Screen::Inventory);
        app.update();
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        assert_eq!(tree.lock().selected_char, None);
    }

    #[test]
    fn gui_mode_uses_the_controlled_summons_single_link_including_invalid_effects() {
        use paragon_core::game::data_arrays::{DataArrays, Lists};
        use paragon_core::game::effects::EffectData;
        use paragon_core::game::party::membership::{ACTIVE, set_follower_state};
        use paragon_core::math::Vec3;
        use paragon_core::world::state::object::ObjectType;

        for link_count in [0, 1, 2] {
            let tree = tree_with(Screen::Inventory);
            let mut app = gui_mode_app(&tree);
            let world = paragon_core::world::World::from_ecs_mut(app.world_mut());
            let area = world.module();
            let summoner = world.add(ObjectType::Creature, "summoner", "", area, Vec3::ZERO);
            let summon = world.add(ObjectType::Creature, "summon", "", area, Vec3::ZERO);
            set_follower_state(world, summon, ACTIVE);
            selection::restore_selected(world, summon, summoner);
            let link = EffectData {
                kind: SUMMON_LINK,
                script: DataArrays::from(Lists {
                    objects: vec![summoner],
                    ..Default::default()
                }),
                invalid: true,
                ..Default::default()
            };
            *world.effects_mut(summon).unwrap() = vec![link; link_count].into();

            app.update();
            app.update();
            assert_eq!(mode(&app), GameMode::Gui);
            assert_eq!(tree.lock().selected_char, (link_count == 1).then_some(summoner));
        }
    }

    #[test]
    fn ui_plugins_build_in_the_frame_schedule() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_plugins((
            bevy::asset::AssetPlugin::default(),
            crate::frame::FrameOrderPlugin,
            crate::ui::gui::GuiPlugin(Vec::new()),
            crate::ui::video::VideoPlugin,
        ));
        app.world_mut()
            .schedule_scope(Update, |world, schedule| schedule.initialize(world).unwrap());
    }

    /// The book backing after `message` is given a fresh tree whose backing is `before`, with no travel: whether the
    /// book took the message, and the backing.
    fn book_after(message: &str, before: BookBack) -> (bool, BookBack) {
        let tree = SharedTree::default();
        tree.lock().bookback = before;
        let taken = book_message(message, &tree, &paragon_core::world::World::default());
        let after = tree.lock().bookback;
        (taken, after)
    }

    /// The backings the "touches nothing else" tests start from: of the three fields other than the one the message
    /// sets, all off, all on, and the second off.
    fn others() -> [(bool, bool, bool); 3] {
        [(false, false, false), (true, true, true), (true, false, true)]
    }

    /// `GUIBookback::GUIBookback` (0x007178B0) registers the texts ShowBookContentsMessage, ShowBookFrontMessage,
    /// HideBookFrontMessage and HideBookBackMessage (0x00717ACF, 0x00717B03, 0x00717B37, 0x00717B6B): each, by that
    /// name, reaches its handler and is taken; text it did not register is not.
    #[test]
    fn gui_bookback_0x007178b0_registers_the_four_book_messages_by_text() {
        let (taken, after) = book_after("ShowBookContentsMessage", BookBack::default());
        assert!(taken);
        assert!(after.show_contents, "0x00716A40 ran");

        let (taken, after) = book_after("ShowBookFrontMessage", BookBack::default());
        assert!(taken);
        assert!(after.front_up, "0x007170C0 ran");

        let front = BookBack {
            front_up: true,
            ..default()
        };
        let (taken, after) = book_after("HideBookFrontMessage", front);
        assert!(taken);
        assert!(!after.front_up, "0x00717100 ran");

        let back = BookBack {
            back_up: true,
            ..default()
        };
        let (taken, after) = book_after("HideBookBackMessage", back);
        assert!(taken);
        assert!(!after.back_up, "0x00717120 ran");

        for other in ["ShowBookBackMessage", "SetShowBlackMessage", "BookBack", ""] {
            let (taken, after) = book_after(other, BookBack::default());
            assert!(!taken, "{other:?} is not registered");
            assert_eq!(after, BookBack::default(), "{other:?} changes nothing");
        }
    }

    /// `RegisterHandler_ShowBookContentsMessage` (0x007172A0) binds the class `ShowBookContentsMessage` (its name from
    /// `GetName` 0x00716C90) to GUIBookback's `HandleMessage` (0x00716A40, stored at 0x007172BF), which sets
    /// ShowContents: the message under that name shows the book's contents, read back as the `GUIBookback.ShowContents`
    /// attribute.
    #[test]
    fn register_handler_show_book_contents_message_0x007172a0_routes_the_message_to_show_contents() {
        let world = paragon_core::world::World::default();
        for message in ["ShowBookContentsMessage", "GUIBookback.ShowBookContentsMessage"] {
            let tree = SharedTree::default();
            assert_eq!(tree.lock().get("GUIBookback.ShowContents").as_deref(), Some("0"));
            book_message(message, &tree, &world);
            let t = tree.lock();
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
        for (front_up, back_up, show_black) in others() {
            let before = BookBack {
                show_contents: false,
                show_black,
                front_up,
                back_up,
            };
            let (taken, after) = book_after("ShowBookContentsMessage", before);
            assert!(taken, "the book backing takes the message");
            let expected = BookBack {
                show_contents: true,
                ..before
            };
            assert_eq!(after, expected);
        }
    }

    /// Puts the world map's journey in the travel state the interface reads as `state`: 1 on the way to an encounter, 2
    /// to the destination.
    fn in_travel_state(world: &mut paragon_core::world::World, state: u8) {
        match state {
            1 => world.world_map_start_travelling("ran270ar", "start", None),
            2 => world.world_map_complete_random_encounter(),
            _ => {}
        }
        assert_eq!(world.world_map().travel_state().number(), state);
    }

    /// `RegisterHandler_ShowBookFrontMessage` (0x00717320) binds the class `ShowBookFrontMessage` to GUIBookback's
    /// `HandleMessage` (0x007170C0, stored at 0x0071733F): away from travel to the destination, the front scene shows.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_routes_the_message_to_show_the_front() {
        for state in [0, 1] {
            let mut world = paragon_core::world::World::default();
            in_travel_state(&mut world, state);
            for message in ["ShowBookFrontMessage", "GUIBookback.ShowBookFrontMessage"] {
                let tree = SharedTree::default();
                assert!(!tree.lock().bookback.front_up);
                assert!(
                    book_message(message, &tree, &world),
                    "{message}: the book backing takes it"
                );
                assert!(
                    tree.lock().bookback.front_up,
                    "{message}, travel state {state}: 0x007170C0 shows scene 0x3C"
                );
            }
        }
    }

    /// While the world map travels to its destination (travel state 2), the handler 0x007170C0 still takes the
    /// message but leaves the front scene as it was.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_is_taken_but_shows_nothing_while_travelling() {
        let mut world = paragon_core::world::World::default();
        in_travel_state(&mut world, 2);
        for front_up in [false, true] {
            let tree = SharedTree::default();
            tree.lock().bookback.front_up = front_up;
            assert!(
                book_message("ShowBookFrontMessage", &tree, &world),
                "the message is handled"
            );
            assert_eq!(tree.lock().bookback.front_up, front_up);
        }
    }

    /// 0x00717320 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, and its handler
    /// (0x007170C0) touches the front scene alone, leaving the contents, ShowBlack and the back scene as they were.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_is_taken_by_the_book_and_touches_nothing_else() {
        for (show_contents, show_black, back_up) in others() {
            let before = BookBack {
                show_contents,
                show_black,
                front_up: false,
                back_up,
            };
            let (taken, after) = book_after("ShowBookFrontMessage", before);
            assert!(taken, "the book backing takes the message");
            assert_eq!(
                after,
                BookBack {
                    front_up: true,
                    ..before
                }
            );
        }
    }

    /// `RegisterHandler_HideBookFrontMessage` (0x007173A0) binds the class `HideBookFrontMessage` to GUIBookback's
    /// `HandleMessage` (0x00717100, stored at 0x007173BF), which hides scene 0x3C. Unlike the show handler
    /// (0x007170C0), it does not check the world map's travel state.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_routes_the_message_to_hide_the_front() {
        for state in [0, 1, 2] {
            let mut world = paragon_core::world::World::default();
            in_travel_state(&mut world, state);
            for message in ["HideBookFrontMessage", "GUIBookback.HideBookFrontMessage"] {
                let tree = SharedTree::default();
                tree.lock().bookback.front_up = true;
                book_message(message, &tree, &world);
                assert!(
                    !tree.lock().bookback.front_up,
                    "{message}, travel state {state}: 0x00717100 hides scene 0x3C"
                );
            }
        }
    }

    /// 0x007173A0 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, and the handler
    /// returns 1 (0x00717114), whether or not the front scene was up.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_is_taken_by_the_book() {
        for front_up in [false, true] {
            let (taken, after) = book_after("HideBookFrontMessage", BookBack { front_up, ..default() });
            assert!(taken, "front_up {front_up}: the book backing takes the message");
            assert!(!after.front_up);
        }
    }

    /// The handler 0x00717100 hides only scene 0x3C: the contents, ShowBlack and the back scene (0x3B) stay as they
    /// were.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_touches_nothing_else() {
        for (show_contents, show_black, back_up) in others() {
            let before = BookBack {
                show_contents,
                show_black,
                front_up: true,
                back_up,
            };
            let (_, after) = book_after("HideBookFrontMessage", before);
            assert_eq!(
                after,
                BookBack {
                    front_up: false,
                    ..before
                }
            );
        }
    }

    /// `RegisterHandler_HideBookBackMessage` (0x00717420) binds the class `HideBookBackMessage` to GUIBookback's
    /// `HandleMessage` (0x00717120, stored at 0x0071743F). With no book screen up, `GetShowBookBack` (slot 0x68, called
    /// at 0x00717130) is false, so the handler hides scene 0x3B (slot 0x38 with 0x3B at 0x00717147).
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_hides_the_back_with_no_book_screen_up() {
        let world = paragon_core::world::World::default();
        for (front_end, screen) in [(2, Screen::None), (2, Screen::MainMenu), (0, Screen::Journal)] {
            for message in ["HideBookBackMessage", "GUIBookback.HideBookBackMessage"] {
                let tree = tree_with(screen);
                {
                    let mut t = tree.lock();
                    t.front_end = front_end;
                    t.bookback.back_up = true;
                }
                book_message(message, &tree, &world);
                assert!(
                    !tree.lock().bookback.back_up,
                    "{message}, front end {front_end}, {screen:?}: 0x00717120 hides scene 0x3B"
                );
            }
        }
    }

    /// While a book screen is up, `GetShowBookBack` is true and 0x00717120 jumps past the hide (0x00717134): the back
    /// scene 0x3B stays up, and the book backing still takes the message.
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_keeps_the_back_while_a_book_screen_is_up() {
        let world = paragon_core::world::World::default();
        for screen in [Screen::Journal, Screen::Inventory, Screen::WorldMap] {
            let tree = tree_with(screen);
            tree.lock().bookback.back_up = true;
            assert!(
                book_message("HideBookBackMessage", &tree, &world),
                "{screen:?}: the book backing takes the message"
            );
            assert!(
                tree.lock().bookback.back_up,
                "{screen:?}: GetShowBookBack is true, so 0x3B stays up"
            );
        }
    }

    /// 0x00717420 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, since the
    /// handler returns 1 (0x0071714B). The handler 0x00717120 closes only scene 0x3B, whose close (`GUIBookback::Close`
    /// 0x00717090) puts ShowContents to 0 (0x007170BB): ShowBlack and the front scene (0x3C) stay as they were.
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_is_taken_and_touches_nothing_else() {
        for (show_contents, show_black, front_up) in others() {
            let before = BookBack {
                show_contents,
                show_black,
                front_up,
                back_up: true,
            };
            let (taken, after) = book_after("HideBookBackMessage", before);
            assert!(taken, "the book backing takes the message");
            let expected = BookBack {
                show_contents: false,
                back_up: false,
                ..before
            };
            assert_eq!(after, expected);
        }
    }

    /// The app that runs the book's switches ([`book_scene`]) over `tree`.
    fn book_app(tree: &SharedTree) -> App {
        let mut app = App::new();
        app.insert_resource(tree.clone()).add_systems(Update, book_scene);
        app
    }

    /// `GUIWorldMap::Close` (0x0072EF40) then sets the book backing's ShowBlack false (0x0072EF5D, 0x00716A00): the
    /// black the map as the loading screen turned on (0x006C60D5) stays while the map is up and is off once it is
    /// closed; off stays off.
    #[test]
    fn close_0x0072ef40_turns_the_black_backing_off() {
        let tree = tree_with(Screen::WorldMap);
        {
            let mut t = tree.lock();
            t.loading_map = true;
            t.loading_up = true;
        }
        let mut app = book_app(&tree);
        app.update();
        assert!(tree.lock().bookback.show_black, "on under the load");
        tree.lock().loading_up = false;
        app.update();
        assert!(tree.lock().bookback.show_black, "the map still up");
        tree.lock().pop_full_screens();
        app.update();
        assert!(!tree.lock().bookback.show_black, "off at the close");

        // Already off: the close leaves it off.
        let tree = tree_with(Screen::WorldMap);
        let mut app = book_app(&tree);
        app.update();
        assert!(!tree.lock().bookback.show_black);
        tree.lock().pop_full_screens();
        app.update();
        assert!(!tree.lock().bookback.show_black);
    }

    /// SetShowBlack (0x00716A00) writes ShowBlack (+0xD0) alone: the world map closed off a book screen still up leaves
    /// ShowContents and the two book scenes (0x3B, 0x3C) as they were.
    #[test]
    fn close_0x0072ef40_changes_only_show_black() {
        let tree = tree_with(Screen::Journal);
        tree.lock().full_screens.show_and_push(Screen::WorldMap);
        let mut app = book_app(&tree);
        app.update();
        let before = {
            let mut t = tree.lock();
            t.bookback.show_contents = true;
            t.bookback.show_black = true;
            t.bookback
        };
        app.update();
        tree.lock().full_screens.hide_and_unstack(Screen::WorldMap);
        app.update();
        let after = tree.lock().bookback;
        assert!(!after.show_black);
        assert_eq!(
            after,
            BookBack {
                show_black: false,
                ..before
            }
        );
    }
}
