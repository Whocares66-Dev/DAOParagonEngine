use super::*;
use super::{front_end::chargen_entered, scenes::scene_snapshot};
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::ui::gui::chargen_messages::CharGenState;
use paragon_core::game::party::selection;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::{GameMode, Interface};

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
    let tree = SharedTree::default();
    // Past the start menu (0 lists the heroes) and not waiting on creation (3).
    tree.lock().front_end = 2;
    let mut world = paragon_core::world::World::default();
    world.ecs_mut().insert_resource(tree.clone());
    world.interface_mut().start_chargen = Some((creature, 1));
    if let Some(a) = auto {
        world.interface_mut().auto_level_up.insert(creature, a);
    }
    if entered {
        world.interface_mut().chargen.level_up = true;
        world.set_game_mode(GameMode::CharGen, true);
        let mut host = crate::conversation::mode_host::ModeHost {
            queue: &mut bevy::ecs::world::CommandQueue::default(),
            install: &install,
            cache: &mut crate::scripting::ScriptCache::default(),
            talks: &Talks::default(),
            data: &paragon_core::game::NO_TABLES,
        };
        world.update_game_mode(&mut host);
    }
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
        // The mode the world is in published as the app starts: creation's enter, where it was entered, is a switch.
        .add_plugins(crate::modes::ModesPlugin)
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

/// A world in explore that has asked for character creation's mode (the controller enters it with `ModeHost`), with
/// the level-up byte `level_up` and paused by `paused`; the tree's front end at `front_end`.
fn chargen_asked(front_end: u8, level_up: bool, paused: bool) -> (SharedTree, paragon_core::world::World) {
    let tree = SharedTree::default();
    tree.lock().front_end = front_end;
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let install = paragon_assets::Index::build(&empty, None, None).unwrap();
    let mut world = paragon_core::world::World::default();
    world.ecs_mut().insert_resource(tree.clone());
    world.set_game_mode(GameMode::Explore, true);
    world.update_game_mode(&mut NoHost);
    world.interface_mut().chargen.level_up = level_up;
    if paused {
        assert!(world.set_paused(true, false));
    }
    world.set_game_mode(GameMode::CharGen, false);
    let mut host = crate::conversation::mode_host::ModeHost {
        queue: &mut bevy::ecs::world::CommandQueue::default(),
        install: &install,
        cache: &mut crate::scripting::ScriptCache::default(),
        talks: &Talks::default(),
        data: &paragon_core::game::NO_TABLES,
    };
    world.update_game_mode(&mut host);
    (tree, world)
}

/// Character creation's mode entered by the controller (core's take): the enter pauses the game (0x00719610),
/// remembering it was not (0x00719602), and unpauses the animation manager for creation (0x0071966D); the creation
/// screen's hide finishes the mode (0x0060B200 → 0x00719290), the controller's next update leaves it for the base
/// mode, and the leave unpauses what the enter paused (0x00719741).
#[test]
fn creations_mode_pauses_the_world_but_not_its_figure_and_its_leave_unpauses() {
    let (tree, mut world) = chargen_asked(1, false, false);
    chargen_entered(&tree, world.interface_mut());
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
    chargen_entered(&tree, world.interface_mut());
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
    chargen_entered(&tree, world.interface_mut());
    assert!(world.interface().chargen.finished);
    world.tick(0.0);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(!world.paused());
}

#[test]
fn the_creation_movies_end_message_is_delivered_after_its_scene_closes() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let tree = SharedTree::default();
    tree.lock().front_end = 2;
    tree.lock().chargen_creature = Some(default());
    let mut world = paragon_core::world::World::default();
    let hero = world.hero();
    let mut state = CharGenState::default();
    assert!(crate::ui::gui::chargen_messages::chargen_message(
        &format!("GUICharGen.CharGenEnd {hero} 0 1"),
        &mut state,
        &tree,
        &mut world,
        &install,
        &crate::scripting::ScriptCache::default(),
        &Talks::default(),
    ));
    assert!(tree.lock().chargen_creature.is_none());
    assert!(state.character_portrait_due);
    assert!(state.hero_stats_due);
}

/// `GUIMainMenu::OnShow` 0x0072E130, the Escape menu's scene hook: its show turns the tutorials off (0x0072E169) and
/// hides the HUD (0x0072E179, HideHud) whatever the mode's change left: here explore's shown HUD, the mode not yet
/// switched; shown again over itself (closed and shown in one call), it does so again.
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
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    app.insert_resource(tree.clone())
        .insert_resource(crate::world::level::Install(std::sync::Arc::new(
            paragon_assets::Index::build(&empty, None, None).unwrap(),
        )))
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<Talks>()
        .init_resource::<crate::ui::saves::SaveJob>()
        .init_resource::<CharGenState>()
        .add_message::<crate::ui::scenes::SceneChange>()
        .add_systems(Update, (crate::ui::scenes::hooks, hud_on_mode_change).chain());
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
    // `ShowOnlyFullScreen` (0x00611740) of the menu up: its Close and its OnShow, so the tutorials off again.
    tree.lock().full_screens.show_only(Screen::MainMenu);
    app.update();
    assert!(!rules::rules(app.world()).interface().tutorials.enabled);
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

/// Runs the controller's mode switch through [`crate::conversation::mode_host::ModeHost`].
fn mode_host_switch(world: &mut World) -> Option<paragon_core::game_modes::game_mode_controller::Switch> {
    let install = crate::world::level::Install::of(world).unwrap();
    let mut host = crate::conversation::mode_host::ModeHost {
        queue: &mut bevy::ecs::world::CommandQueue::default(),
        install: &install,
        cache: &mut crate::scripting::ScriptCache::default(),
        talks: &Talks::default(),
        data: &paragon_core::game::NO_TABLES,
    };
    rules::rules_mut(world).update_game_mode(&mut host)
}

/// Request the mode at the end of one frame, then run the next frame's switch and HUD update.
fn gui_mode_app(tree: &SharedTree) -> App {
    fn frame_head(world: &mut World) {
        let _ = mode_host_switch(world);
    }
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let install = paragon_assets::Index::build(&empty, None, None).unwrap();
    app.insert_resource(tree.clone())
        .insert_resource(crate::world::level::Install(std::sync::Arc::new(install)))
        .init_resource::<Time<Virtual>>()
        .add_systems(
            Update,
            (
                screen_pause,
                frame_head,
                mode::pop_full_screens_on_leave,
                hud_on_mode_change,
            )
                .chain(),
        );
    app
}

/// GameModeGUI::Enter (0x007187D0) shows the waiting screen before OnGameModeChanged (0x0060BC60)
/// checks the panel. A panel already on the stack would miss this ordering bug.
#[test]
fn opening_a_waiting_panel_keeps_the_hud_on_the_first_frame() {
    for screen in [
        Screen::Inventory,
        Screen::CharacterRecord,
        Screen::Journal,
        Screen::MainMenu,
    ] {
        let tree = tree_with(Screen::None);
        let mut app = gui_mode_app(&tree);
        let w = rules::rules_mut(app.world_mut());
        tree.lock()
            .handle_message_toggle_full_screen_gui_message(w, screen.name(), 1);
        assert!(!tree.lock().up(screen));
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        let panel = screen != Screen::MainMenu;
        let hud = if panel { Hud::Panel } else { Hud::Down };
        assert_eq!(rules::rules(app.world()).interface().hud, hud, "{screen:?}");
        {
            let t = tree.lock();
            assert_eq!(t.top(), screen);
            assert_eq!(t.hud, hud);
            for movie in ["navbar", "armycontrol", "minimap", "portraits", "quickbar"] {
                assert_eq!(t.screen_open(movie), panel, "{screen:?} {movie}");
            }
            assert!(!t.screen_open("notifications") && !t.screen_open("floatylayer"));
        }
        app.update();
        assert_eq!(tree.lock().full_screens.take_changes(), [(screen, true)]);
        tree.lock().full_screens.pop_all();
        app.update();
        assert_eq!(tree.lock().hud, Hud::Up);
    }
}

fn paused(app: &App) -> bool {
    rules::rules(app.world()).paused()
}

fn mode(app: &App) -> GameMode {
    rules::rules(app.world()).game_mode_controller().mode()
}

/// GameModeGUI::Enter (0x007187D0) saves the previous pause at +0x94 for the leave (0x007189A4).
#[test]
fn inventory_pauses_the_game_then_restores_the_previous_pause() {
    for was_paused in [false, true] {
        let tree = tree_with(Screen::Inventory);
        let mut app = gui_mode_app(&tree);
        if was_paused {
            paragon_core::world::World::from_ecs_mut(app.world_mut()).set_paused(true, false);
        }
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
        assert!(paused(&app));
        assert_eq!(rules::rules(app.world()).interface().gui_was_paused, was_paused);
        tree.lock().full_screens.pop_all();
        app.update();
        assert_ne!(mode(&app), GameMode::Gui);
        assert_eq!(paused(&app), was_paused);
    }
}

/// A mode that takes the GUI mode's place (here at the frame's head) has `GameModeGUI::Leave` (0x007188C0) pop every
/// screen synchronously in `ModeHost::leave_gui`, letting the store go with its scene before any later system runs.
/// [GameModeGUI::Leave 0x007188C0: PopAllFullScreens; GUIStore::Close 0x00729820]
#[test]
fn game_mode_gui_leave_0x007188c0_pops_the_screens_in_the_frame_it_is_left() {
    let tree = tree_with(Screen::Store);
    let mut app = gui_mode_app(&tree);
    app.update();
    assert_eq!(mode(&app), GameMode::Gui);
    tree.lock().store = Some(Default::default());
    let w = rules::rules_mut(app.world_mut());
    w.set_game_mode(GameMode::Fixed, true);
    w.finish_gui_mode();
    // The switch runs `ModeHost::leave_gui` synchronously inside `GameModeGUI::Leave`.
    mode_host_switch(app.world_mut());
    assert_eq!(mode(&app), GameMode::Fixed);
    assert!(!tree.lock().any_screen());
    assert!(tree.lock().store.is_none());
    app.update();
    assert!(!tree.lock().any_screen());
    assert!(tree.lock().store.is_none());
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
    use paragon_core::game::effects::holder::SUMMON_LINK;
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

/// The four GUIBookback handlers (0x007172A0, 0x00717320, 0x007173A0, 0x00717420) consume
/// their messages. Hiding the back also hides the contents (0x00717120).
#[test]
fn book_messages_change_only_the_requested_layers() {
    for (a, b, c) in others() {
        let contents = BookBack {
            show_contents: false,
            front_up: a,
            back_up: b,
            show_black: c,
        };
        let front = BookBack {
            show_contents: a,
            show_black: b,
            back_up: c,
            front_up: false,
        };
        let shown = BookBack {
            front_up: true,
            ..front
        };
        let back = BookBack {
            show_contents: a,
            show_black: b,
            front_up: c,
            back_up: true,
        };
        for (message, before, expected) in [
            (
                "ShowBookContentsMessage",
                contents,
                BookBack {
                    show_contents: true,
                    ..contents
                },
            ),
            ("ShowBookFrontMessage", front, shown),
            ("HideBookFrontMessage", shown, front),
            ("HideBookFrontMessage", front, front),
            (
                "HideBookBackMessage",
                back,
                BookBack {
                    show_contents: false,
                    back_up: false,
                    ..back
                },
            ),
        ] {
            assert_eq!(book_after(message, before), (true, expected), "{message} on {before:?}");
        }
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

/// The app that runs the book's switches ([`book_scene`]) over `tree`, after the scene hooks that tell it the shows
/// and closes.
fn book_app(tree: &SharedTree) -> App {
    let mut app = App::new();
    app.insert_resource(tree.clone())
        .init_resource::<Talks>()
        .add_message::<crate::ui::scenes::SceneChange>()
        .add_systems(Update, (crate::ui::scenes::hooks, book_scene).chain());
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

/// SetShowBlack (0x00716A00) writes ShowBlack (+0xD0) alone; the world map's base close before it (`GUIScene::Close`
/// 0x00A55910 at 0x0072EF43) is a book scene's (bit 8), whose `SetShowBookBack(false)` (0x0060B1A0) hides the contents:
/// closed off a book screen still up, the map leaves the two book scenes (0x3B, 0x3C) as they were, the contents hidden
/// until the book asks again.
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
            show_contents: false,
            ..before
        }
    );
}

#[test]
fn character_record_opened_fires_synchronously_before_gui_opened() {
    use paragon_core::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_LOCAL_INT, SET_LOCAL_INT};
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;

    let mut rules_world = paragon_core::world::World::default();
    let module = rules_world.module();
    let state = rules_world.script_state_mut(module).unwrap();
    state.script = "mod_rec".into();
    state.locals.ints.declare("prev".into(), 0);
    state.locals.ints.declare("last".into(), 0);

    // On each module event: prev = last; last = GetEventType(GetCurrentEvent()).
    let code = vec![
        Op::Const(Value::String("last".into())),
        Op::Const(Value::Object(module)),
        Op::Action {
            command: GET_LOCAL_INT,
            args: 2,
        },
        Op::Const(Value::String("prev".into())),
        Op::Const(Value::Object(module)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(Value::String("last".into())),
        Op::Const(Value::Object(module)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
        Op::Retn,
    ];
    let cache = crate::scripting::ScriptCache::holding(Script::assemble("mod_rec", code));
    let dir = std::env::temp_dir().join(format!("paragon-char-rec-order-{}", std::process::id()));
    let install = paragon_assets::Index::build(&dir, None, None).unwrap();

    let tree = SharedTree::default();
    {
        let mut t = tree.lock();
        t.front_end = 2;
        t.full_screens.show_only(Screen::CharacterRecord);
    }
    // The game's other scenes are up with the record and each raises its own GUI_OPENED after the record's: they are
    // shown already here, so the record's two events are the last two the script hears.
    let others = scene_snapshot(&tree.lock())
        .into_iter()
        .flatten()
        .map(|(scene, _)| scene)
        .filter(|&scene| scene != paragon_core::gui::scenes::CHARACTER_RECORD);
    rules_world.interface_mut().gui_shown.extend(others);

    let mut app = App::new();
    rules::rules_into(app.world_mut(), rules_world);
    app.insert_resource(tree)
        .insert_resource(crate::world::level::Install(std::sync::Arc::new(install)))
        .insert_resource(cache)
        .init_resource::<Talks>()
        .add_systems(Update, scene_events);

    app.update();

    let locals = &rules::rules(app.world()).script_state(module).unwrap().locals.ints;
    assert_eq!(locals.get("prev").copied(), Some(95));
    assert_eq!(locals.get("last").copied(), Some(84));
}

/// Switching directly from `GameMode::Gui` (e.g. Character Record) to `GameMode::CharGen` (Level Up) through a full
/// frame (mode switch + deferred `pop_full_screens_on_leave` + `hooks` + `scene_events` + `PostDrive` `front_end`):
/// `GameModeGUI::Leave` (0x007188C0) pops Character Record synchronously before `GameModeCharGen::Enter` (0x00719540)
/// shows `Screen::LevelUp`, and `front_end` does not close or re-show `Screen::LevelUp` or re-call `SetSelectedChar`
/// (0x0060C830). Result: exactly one `(Screen::LevelUp, true)` transition, zero closes of `Screen::LevelUp`, one
/// `selected_asks` entry, and one `EVENT_TYPE_GUI_OPENED(46)` delivery across both the switch frame and the next frame.
#[test]
fn gui_to_level_up_switch_shows_level_up_once_without_closing_or_reshowing() {
    use crate::ui::scenes::SceneChange;
    use paragon_core::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, GET_LOCAL_INT, SET_LOCAL_INT,
    };
    use paragon_core::scripting::machine::{Op, Pair, Script};
    use paragon_core::scripting::value::Value;

    #[derive(Resource, Default)]
    struct Recorded {
        changes: Vec<SceneChange>,
        closed: Vec<Screen>,
    }

    fn frame_head_publish(world: &mut World) {
        if let Some(switch) = mode_host_switch(world) {
            crate::modes::publish_switch(world, switch);
        }
    }

    fn record_changes(mut reader: MessageReader<SceneChange>, mut recorded: ResMut<Recorded>) {
        recorded.changes.extend(reader.read().copied());
    }

    fn record_closed(tree: Res<SharedTree>, mut recorded: ResMut<Recorded>) {
        recorded.closed.extend(tree.lock().full_screens.take_closed());
    }

    let mut rules_world = paragon_core::world::World::default();
    let module = rules_world.module();
    let hero = rules_world.hero();
    let state = rules_world.script_state_mut(module).unwrap();
    state.script = "mod_lvl".into();
    state.locals.ints.declare("levelup_opened".into(), 0);

    // Count every EVENT_TYPE_GUI_OPENED (84) whose int 0 is GUI_LEVEL_UP (46).
    let code = vec![
        Op::Const(Value::String("levelup_opened".into())),
        Op::Const(Value::Object(module)),
        Op::Action {
            command: GET_LOCAL_INT,
            args: 2,
        },
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(Value::Int(84)),
        Op::Equal(Pair::IntInt),
        Op::Const(Value::Int(0)),
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_INTEGER,
            args: 2,
        },
        Op::Const(Value::Int(Screen::LevelUp.id())),
        Op::Equal(Pair::IntInt),
        Op::LogAnd,
        Op::Add(Pair::IntInt),
        Op::Const(Value::String("levelup_opened".into())),
        Op::Const(Value::Object(module)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
        Op::Retn,
    ];
    let cache = crate::scripting::ScriptCache::holding(Script::assemble("mod_lvl", code));
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let install = paragon_assets::Index::build(&empty, None, None).unwrap();

    let tree = tree_with(Screen::CharacterRecord);
    let mut app = App::new();
    rules::rules_into(app.world_mut(), rules_world);
    app.insert_resource(tree.clone())
        .insert_resource(crate::world::level::Install(std::sync::Arc::new(install)))
        .insert_resource(cache)
        .init_resource::<Talks>()
        .init_resource::<crate::world::level::module_events::ModuleLoaded>()
        .init_resource::<crate::ui::video::Movies>()
        .init_resource::<CharGenState>()
        .init_resource::<crate::ui::saves::SaveJob>()
        .init_resource::<Time<Virtual>>()
        .init_resource::<Recorded>()
        .add_message::<SceneChange>()
        .add_plugins(crate::modes::ModesPlugin)
        .add_systems(
            Update,
            (
                frame_head_publish,
                mode::pop_full_screens_on_leave,
                hud_on_mode_change,
                crate::ui::scenes::hooks,
                record_changes,
                record_closed,
                scene_events,
                screen_pause,
                front_end,
            )
                .chain(),
        );

    // Frame 1: enter GameMode::Gui for CharacterRecord.
    app.update();
    app.update();
    assert_eq!(mode(&app), GameMode::Gui);
    assert_eq!(tree.lock().full_screens.ids(), [Screen::CharacterRecord]);

    // Clear recordings before the GUI -> LevelUp switch.
    {
        let mut t = tree.lock();
        t.selected_asks.clear();
        t.full_screens.take_changes();
        t.full_screens.take_closed();
    }
    app.world_mut().resource_mut::<Recorded>().changes.clear();
    app.world_mut().resource_mut::<Recorded>().closed.clear();

    // Request LevelUp while in GameMode::Gui (as GoToLevelUp -> StartCharGen(hero, 1) does).
    {
        let w = rules::rules_mut(app.world_mut());
        w.interface_mut().start_chargen = Some((hero, 1));
        w.interface_mut().chargen.level_up = true;
        w.set_game_mode(GameMode::CharGen, false);
    }

    // Frame 2 (switch frame) and Frame 3 (follow-up frame).
    app.update();
    assert_eq!(mode(&app), GameMode::CharGen);
    app.update();
    assert_eq!(mode(&app), GameMode::CharGen);

    let recorded = app.world().resource::<Recorded>();
    assert_eq!(
        recorded.changes,
        [
            SceneChange {
                screen: Screen::CharacterRecord,
                shown: false,
            },
            SceneChange {
                screen: Screen::LevelUp,
                shown: true,
            },
        ],
        "LevelUp must be shown exactly once with no spurious close/re-show"
    );
    assert_eq!(
        recorded.closed,
        [Screen::CharacterRecord],
        "LevelUp must never be closed"
    );

    let t = tree.lock();
    assert_eq!(t.full_screens.ids(), [Screen::LevelUp]);
    assert!(t.up(Screen::LevelUp));
    assert!(!t.up(Screen::CharacterRecord));
    assert_eq!(t.levelup, hero);
    assert_eq!(t.hud, Hud::Panel);
    assert_eq!(t.selected_asks, [hero], "SetSelectedChar runs once on CharGen enter");

    let w = rules::rules(app.world());
    assert!(w.paused());
    assert!(w.interface().full_screen_panel);
    assert_eq!(
        w.script_state(module)
            .unwrap()
            .locals
            .ints
            .get("levelup_opened")
            .copied(),
        Some(1),
        "EVENT_TYPE_GUI_OPENED(46) must fire once"
    );
}
