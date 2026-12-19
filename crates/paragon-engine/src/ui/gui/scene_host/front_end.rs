//! Front-end transitions and character creation.

use super::FrontEndState;
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game::party::selection;
use paragon_core::game_modes::game_mode_loading::{ArrivalPoint, LoadingRequest};
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::views::CHARGEN_MOVIE;
use paragon_core::gui::{GameMode, Interface, ModeData, mode_effects::game_mode_char_gen_entered};
use paragon_core::scripting::event_types::module_load;
use paragon_core::world::area::DEFAULT_CHAR_STAGE_NAME;

/// The front end's steps the engine takes outside the movies: the module's load New Game asked for (MODULE_LOAD and
/// MODULE_START sent to the module, whose start plays the intro), creation opened when a script starts it
/// (StartCharGen, mode 0, at the intro's end: sp_module_start's `GEN_START_CHARGEN`, DAOLib dev/CHARGEN.md), and the
/// hero list the menu's Load Game and Resume are enabled by. Then follow character creation's mode.
pub(in crate::ui::gui) fn front_end(
    tree: Option<Res<SharedTree>>,
    module: Option<Res<crate::world::level::module_events::ModuleLoaded>>,
    video: Option<Res<crate::ui::video::Movies>>,
    p: FrontEndState,
    switches: Option<MessageReader<StateTransitionEvent<GameMode>>>,
    (mut pregame_entered, mut chargen_entered_asked): (Local<bool>, Local<bool>),
    mut commands: Commands,
) {
    // The switches core made, read every frame whatever returns below: the pregame's enter waits for the start menu,
    // creation's is the host's at its switch.
    for entered in switches
        .into_iter()
        .flat_map(|mut s| s.read().map(|s| s.entered).collect::<Vec<_>>())
    {
        match entered {
            Some(GameMode::Pregame) => *pregame_entered = true,
            Some(GameMode::CharGen) => *chargen_entered_asked = true,
            _ => {}
        }
    }
    let (Some(tree), Some(module), Some(video)) = (tree, module, video) else {
        return;
    };
    let FrontEndState {
        object_table,
        objects,
        install,
        talks,
        mode,
        interface,
        party,
        chargen,
        mut hero_morphs,
        events,
        lists,
        shown_area,
        active_module,
        settings,
    } = p;
    let (Some(object_table), Some(_), Some(_), Some(mut mode), Some(mut interface), Some(party), Some(mut chargen)) =
        (object_table, install, talks, mode, interface, party, chargen)
    else {
        return;
    };
    let request = interface.start_chargen.take();
    let pending_module_events = events.as_ref().is_some_and(|queue| {
        queue
            .0
            .iter()
            .any(|(_, queued, _, _)| matches!(queued.event.kind, module_load::LOAD | module_load::START))
    });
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
        let skip_chargen = settings.as_deref().is_some_and(|s| s.startup.new_game.is_some());
        match request {
            Some((creature, 0)) if !skip_chargen && t.front_end != 0 => {
                t.front_end = 1;
                t.chargen_import = interface.chargen_import_enabled;
                *chargen = CharGenState::for_creature(creature);
                if let Some(morphs) = hero_morphs.as_deref_mut() {
                    morphs.make_head(None);
                }
                info!("front end: character creation ({creature})");
            }
            // The level-up (0x0066B0E0, mode 1; an auto level-up core has answered in the command and asks nothing):
            // scene 0x2E's object, which the GUI system's slot 0x60 answers (the CALL at 0x0066B32B), is given the
            // creature (its +0xC0, 0x0066B335), and the mode asked for shows the scene as it is entered
            // (`chargen_entered`).
            Some((creature, 1)) => {
                t.levelup = creature;
            }
            Some((creature, mode)) => debug!("front end: StartCharGen {creature} mode {mode} not answered"),
            None => {}
        }
        // Campaigns without character creation (e.g. `dao_prc_lel` Leliana's Song, `dao_prc_drk` Darkspawn
        // Chronicles) finish `MODULE_LOAD`/`MODULE_START` directly in `GameMode::Explore` without calling
        // `StartCharGen`, playing a movie, or requesting a cutscene/transition. Enter `IN_GAME` (`front_end = 2`)
        // and transition from the held `char_stage` into the campaign `.cif`'s `entry_area`.
        if t.front_end == 3
            && module.sent
            && !module.held
            && mode.mode() == GameMode::Explore
            && mode.requests().is_empty()
            && !video.busy()
            && !interface.movie.active
            && !pending_module_events
        {
            t.front_end = 2;
            let on_char_stage = shown_area
                .as_ref()
                .and_then(|s| s.0)
                .and_then(|id| object_table.entity(id))
                .and_then(|entity| objects.get(entity).ok())
                .is_some_and(|area| area.tag.eq_ignore_ascii_case(DEFAULT_CHAR_STAGE_NAME));
            if on_char_stage
                && let Some(entry_area) = lists
                    .as_ref()
                    .map(|l| l.entry_area.as_str())
                    .filter(|area| !area.is_empty() && !area.eq_ignore_ascii_case(DEFAULT_CHAR_STAGE_NAME))
            {
                let caller = active_module.as_ref().map_or(1, |m| m.0);
                mode.set_game_mode(
                    GameMode::Loading,
                    true,
                    Some(ModeData::Loading(LoadingRequest::AreaTransition(ArrivalPoint {
                        area: entry_area.to_owned(),
                        waypoint: String::new(),
                        caller,
                    }))),
                );
                info!(area = entry_area, "front end: entering campaign entry area directly");
            }
        }
        t.front_end
    };
    // The hero list, and its first character chosen, as the start menu comes up after the pregame mode's enter
    // (`GameModePregame::Enter` 0x0064CB50 → `ResetForPregame` 0x006D0720), once a switch.
    if front == 0 && std::mem::take(&mut *pregame_entered) {
        commands.run_system_cached(refresh_pregame_saves);
    }
    // Creation's enter (`GameModeCharGen::Enter` 0x00719540), at each switch into the mode, a forced re-entry included.
    if std::mem::take(&mut *chargen_entered_asked) && mode.mode() == GameMode::CharGen {
        chargen_entered(&tree, selection::controlled(&party), &mut interface);
    }
}

fn refresh_pregame_saves(world: &World, tree: Res<SharedTree>, install: Res<Install>, talks: Res<Talks>) {
    crate::ui::saves::refresh(
        &tree,
        paragon_core::world::World::from_ecs(world),
        &install.0,
        &talks,
        crate::ui::saves::Choose::ResetForPregame,
    );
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
pub(super) fn chargen_entered(tree: &SharedTree, controlled: u32, interface: &mut Interface) {
    let mut tree = tree.lock();
    let entered = game_mode_char_gen_entered(controlled, &interface.chargen, &mut tree);
    if entered.screen == Screen::LevelUp.id() {
        tree.full_screens.show_only(Screen::LevelUp);
        interface.open_container = None;
    } else if !tree.screen_open(CHARGEN_MOVIE) {
        interface.chargen.finish();
    }
}

/// Part of `GameModeCharGen::Leave` (0x00719690): scene 1 closed. Its close (0x007355D0) clears the creature token and
/// shuts down the paperdoll. The movie and the stage both follow the scene's visibility.
pub(in crate::ui::gui) fn chargen_left(tree: Res<SharedTree>) {
    let mut tree = tree.lock();
    if tree.close_creation() {
        tree.chargen_creature = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::gui::chargen_messages::CharGenState;
    use crate::world::level::{Install, ShownArea, module_events::ModuleLoaded};
    use paragon_core::scripting::events::{EventData, Queued};
    use paragon_core::world::World as Rules;
    use paragon_core::world::state::object::ObjectType;

    fn front_end_test_app(entry_area: &str, queue_module_start: bool) -> (App, SharedTree) {
        let mut rules = Rules::default();
        let stage = rules.add(
            ObjectType::Area,
            DEFAULT_CHAR_STAGE_NAME,
            DEFAULT_CHAR_STAGE_NAME,
            rules.module(),
            paragon_core::math::Vec3::ZERO,
        );
        rules.module_lists_mut().entry_area = entry_area.to_owned();
        if queue_module_start {
            let module_id = rules.module();
            rules
                .ecs_mut()
                .resource_mut::<paragon_core::world::resources::EventQueue>()
                .0
                .push_back((
                    module_id,
                    Queued {
                        at: 0,
                        event: EventData::new(module_load::START),
                        script: None,
                    },
                    module_id,
                    None,
                ));
        }

        let tree = SharedTree::default();
        tree.lock().front_end = 3;
        let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
        let install = paragon_assets::Index::build(&empty, None, None).unwrap();

        let mut app = App::new();
        rules.move_into(app.world_mut());
        app.insert_resource(tree.clone())
            .insert_resource(ModuleLoaded {
                sent: true,
                held: false,
            })
            .insert_resource(crate::ui::video::Movies::default())
            .insert_resource(Install(std::sync::Arc::new(install)))
            .init_resource::<Talks>()
            .init_resource::<CharGenState>()
            .insert_resource(ShownArea(Some(stage)))
            .add_systems(Update, front_end);
        (app, tree)
    }

    #[test]
    fn direct_entry_campaign_enters_game_and_requests_entry_area_after_module_start() {
        let (mut app, tree) = front_end_test_app("lel100ar_market", false);
        app.update();

        assert_eq!(tree.lock().front_end, 2);
        let req = app
            .world()
            .resource::<paragon_core::game_modes::game_mode_controller::GameModeController>()
            .requests()
            .back()
            .expect("area transition queued");
        assert_eq!(req.mode, GameMode::Loading);
        match &req.data {
            Some(ModeData::Loading(LoadingRequest::AreaTransition(arrival))) => {
                assert_eq!(arrival.area, "lel100ar_market");
                assert!(arrival.waypoint.is_empty());
            }
            other => panic!("expected AreaTransition, got {other:?}"),
        }
    }

    #[test]
    fn direct_entry_waits_for_pending_module_start_event() {
        let (mut app, tree) = front_end_test_app("lel100ar_market", true);
        app.update();

        assert_eq!(tree.lock().front_end, 3);
        assert!(
            app.world()
                .resource::<paragon_core::game_modes::game_mode_controller::GameModeController>()
                .requests()
                .is_empty()
        );
    }

    #[test]
    fn start_chargen_mode_zero_works_in_game_and_records_target_creature() {
        let (mut app, tree) = front_end_test_app("lel100ar_market", false);
        tree.lock().front_end = 2;
        app.world_mut().resource_mut::<Interface>().start_chargen = Some((42, 0));
        app.update();

        assert_eq!(tree.lock().front_end, 1);
        assert_eq!(app.world().resource::<CharGenState>().creature, Some(42));
    }

    #[test]
    fn start_chargen_mode_zero_is_skipped_under_new_game_cli_override() {
        let (mut app, tree) = front_end_test_app("lel100ar_market", false);
        tree.lock().front_end = 2;
        let mut settings = crate::settings::Settings::default();
        settings.startup.new_game = Some("human_noble".into());
        app.insert_resource(settings);
        app.world_mut().resource_mut::<Interface>().start_chargen = Some((42, 0));
        app.update();

        assert_eq!(tree.lock().front_end, 2);
        assert_eq!(app.world().resource::<CharGenState>().creature, None);
    }
}
