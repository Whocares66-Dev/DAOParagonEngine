//! `CClientExoApp::UnloadModule` and `ReturnToStartMenu`.

use crate::gui::GameMode;
use crate::input::modes::Slot;
use crate::world::World;

impl World {
    /// `CClientExoApp::UnloadModule` (0x005D6A50): the module let go, with everything that is its own. `made` is the
    /// world of the module that comes next (a save's, or a new game's under the start menu), which stands in this one's
    /// place: a world here is one module's, so the exe's deletions are this world's objects and state let go whole, in
    /// place (the Bevy world is kept; its objects are despawned and `made`'s moved in under their ids), with what it
    /// told the host that the host has not taken, `made`'s told in its place ([`crate::world::told`]). That is the
    /// module and its objects (the scalar deleting destructor at 0x005D6A78, the id set to -1 at 0x005D6A80); every
    /// event waiting (`AIMaster::ClearEvents` 0x0064AC80 at 0x005D6A8A empties the list at +0x64, so none of the old
    /// module's is delivered in the next); the groups' hostility (`GroupHostility` deleted, +0x1B0 nulled, 0x005D6AB4
    /// to 0x005D6AC4); and the GUI's highlights (the GUI system's slot 0x28, `DragonAgeGUISystem::Unload` 0x0060EBD0 at
    /// 0x005D6A6E: `SetAllGuiHighlights(false)` 0x0060EAE0, scene 0x29 of the HUD closed). What is the process's and
    /// not the module's is carried into `made`: the random streams, which no code of the unload touches, and the
    /// achievements, the online features' records (`EclipseGame`'s, not the app's module).
    ///
    /// The host's: the loaded save (+0x14C), deleted unless the loading mode is loading a saved game (`GetLoadingData`
    /// 0x005D5EA0 and its byte +0x68, 0x005D6ACE to 0x005D6B00), which is its `LoadedGame`, replaced by a load and
    /// removed by the start-over; what is shown of the old module, which it despawns.
    ///
    /// Left: the return where there is no module (`GetModule` 0x005D4FC0 null, `JZ` at 0x005D6A5D): a world here always
    /// has its module, and the host unloads only from a game (a load, the way back to the start menu). `ClearEvents`
    /// delivers the destroy events (kind 0xB, `ProcessEvent` 0x0064A8C0 at 0x0064ACB0) where it frees the rest: they
    /// destroy objects that outlived the module's destructor, and none outlives this world. The files and caches let
    /// go, which Paragon reads through the install's index and keeps none of per module: the rim tree
    /// (`RIMTreeManager::Clear` 0x00A59C50), `UnloadModuleResources` (0x005D5290: `moduleglobal.rim`,
    /// `extradesignerscripts.rim`, the module's talk table), the GUI's cached scenes (`UncacheAllScenes` 0x005241A0),
    /// the ability chains' cache (`AbilityChains::Clear` 0x0062DA80: each answer here is made from the data) and the
    /// animation cache (`AnimationManager::FlushCache` 0x0080E2E0, slot 0x54 at 0x005D6B1B). The time-in-modes
    /// telemetry (`SendTimeInModesTelemetry` 0x00694390): no online service.
    pub fn unload_module(&mut self, mut made: Self) {
        self.replace_objects(&mut made);
        crate::world::told::replace(self.ecs_mut(), made.ecs_mut());
        self.replace_module_concerns(&mut made);
        let gone_clock = std::mem::replace(self.clock_mut(), std::mem::take(made.clock_mut()));
        self.take_resource::<crate::ai::pathfinding::area_grids::AreaGrids>(&mut made);
        self.take_resource::<crate::world::creature::group_hostility::GroupHostility>(&mut made);
        self.take_resource::<crate::game_modes::enter_leave::ModeStates>(&mut made);
        self.take_resource::<crate::world::area::creature_tree::SceneCreatures>(&mut made);
        self.take_resource::<crate::world::module::TagIndex>(&mut made);
        self.take_resource::<crate::game::effects::Running>(&mut made);
        self.take_resource::<crate::world::plots::Plots>(&mut made);
        self.take_resource::<crate::game::party::PartyData>(&mut made);
        self.take_resource::<crate::conversation::state::ConversationState>(&mut made);
        self.take_resource::<crate::world::state::death_effect::Deaths>(&mut made);
        self.take_resource::<crate::game::combat::perception::Tracking>(&mut made);
        // The frame clock is the application's (`EclipseGame` +0xB4): a made world with none goes on with the one it
        // had.
        self.clock_mut().keep_frame_clock(&gone_clock);
        // So is the world timer (+0xD4), which the unload does not touch and a saved game's load alone sets (step 5,
        // `WorldTimer::Load` 0x00A36010, under the loading state's from-a-save byte +0x68 in `UpdateGameLoad`
        // 0x006C76F0): the host makes a save's world, its timer loaded, before this unload, so the made world's timer
        // is taken only while a saved game's load is under way; every other made world (a new game's under the start
        // menu) goes on with the application's.
        let saved_game_loading = self.interface().loading.active && self.save_marks().loaded_from_save();
        if !saved_game_loading {
            self.clock_mut().keep_world_timer(&gone_clock);
        }
        // The random streams are the process's ([`crate::random::Randoms`]): this world's stay, the made world's are
        // dropped with it.
        // The frame effects are the application's, kept across a module; the module's areas, and their lists, are not.
        self.frame_effects_mut().drop_area_lists();
        let records = self.take_resource::<crate::gui::Interface>(&mut made);
        self.take_resource::<crate::world::worldmap::WorldMap>(&mut made);
        // Unloading a module does not change the application’s input mode.
        // Keep its input group (including no group during loading). Cursor, targeting
        // and movie contexts belong to the world being replaced.
        let previous = self.take_resource::<crate::input::InputState>(&mut made);
        let modes = &mut self.input_mut().modes;
        if let Some(group) = modes.slot(Slot::GameMode) {
            modes.deactivate(Slot::GameMode, group);
        }
        if let Some(group) = previous.modes.slot(Slot::GameMode) {
            modes.activate(Slot::GameMode, group);
        }
        self.take_resource::<crate::world::area_list::ModuleLists>(&mut made);
        self.take_resource::<crate::ai::ai_slice::SliceState>(&mut made);
        self.take_resource::<crate::game::combat::attack::swing_row::CombatAnimPicker>(&mut made);
        self.take_resource::<crate::game::combat::attack::combat_anim_table::DeathblowAnimTable>(&mut made);
        self.take_resource::<crate::game::chanters::ChanterBoardKept>(&mut made);
        self.take_resource::<crate::game::performing::LayoutOrigin>(&mut made);
        let ui = self.interface_mut();
        ui.achievements = records.achievements;
        ui.achievement_names = records.achievement_names;
        ui.achievement_counts = records.achievement_counts;
        // Client options belong to the process-wide `g_ClientOptions` singleton (0x00C32938), never the module:
        // `CClientExoApp::UnloadModule` (0x005D6A50) does not touch them, so they survive module unloads intact.
        (
            ui.completed_training,
            ui.game_difficulty,
            ui.show_gore,
            ui.loot_shimmer,
            ui.graphics_detail_level,
            ui.creature_show_distance,
            ui.auto_pause_combat,
            ui.target_required,
            ui.show_special_move_floaties,
            ui.plot_assist,
            ui.tutorials.show,
        ) = (
            records.completed_training,
            records.game_difficulty,
            records.show_gore,
            records.loot_shimmer,
            records.graphics_detail_level,
            records.creature_show_distance,
            records.auto_pause_combat,
            records.target_required,
            records.show_special_move_floaties,
            records.plot_assist,
            records.tutorials.show,
        );
        // The controller and its loading mode are `CClientExoApp`'s, made once (0x005DC030), not the module's: the game
        // stays in the mode it was in (the pregame mode whose enter unloads, or the loading mode of a saved game's
        // load, with the load's kind, state and marks), and so does the save proxy's saving flag. The controller and
        // the marks stay as they stood; the made world's are dropped with it.
        (
            ui.loading_kind,
            ui.loading,
            ui.loading_lod,
            ui.loading_error,
            ui.loading_world_map_asked,
            ui.saving_flag,
        ) = (
            records.loading_kind,
            records.loading,
            records.loading_lod,
            records.loading_error,
            records.loading_world_map_asked,
            records.saving_flag,
        );
        // The movie mode is the controller's too: its no-movies byte, set once by its constructor, stays.
        ui.movie.disabled = records.movie.disabled;
        // Keep the user's ControlledTactics enabled setting, but drop per-creature poke timestamps from the unloaded
        // module so stale object IDs cannot throttle creatures in the next session.
        self.ecs_mut()
            .resource_mut::<crate::ai::tactics::controlled::ControlledTactics>()
            .clear_pokes();
        self.ecs_mut()
            .resource_mut::<crate::gui::detailed_stats::DetailedStats>()
            .clear_cache();
    }

    /// `CClientExoApp::ReturnToStartMenu` (0x005DD310): the game unpaused first (`SetPaused(0, 0)`, 0x005DD34A), then
    /// GM_PREGAME asked for with the pregame data whose scene is 62, the credits, when `credits` is asked and -1 else
    /// (0x005DD4F4: `(credits ? 0x3f : 0) - 1`). The start-up list ends with it (`GameModeMovie::Finish` 0x006DC040,
    /// once; no list at all `PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0 goes there directly), the start menu's
    /// own command (362) does the same with the script's flag. With credits the module's name is kept for the credits
    /// file (0x005DD440 to 0x005DD4A1: the module's own credits where the install has them,
    /// [`crate::gui::mode_effects::return_to_start_menu_credits_name`], named by the host's enter, which has the
    /// resources and the language). The module's teardown is the pregame enter's, the host's.
    ///
    /// Left: the module-info list's refresh (0x005DD354 to 0x005DD381: `DeleteAll`, `RefreshModuleInfoList` 0x005DCD00
    /// and the +0x58 attribute's notify), a list Paragon does not keep: its start menu reads the install's add-ins as
    /// it asks. The pending module loaded in PREGAME's place (EclipseGame +0x104, +0xF0; 0x005DD388 to 0x005DD3EE):
    /// only a command line option writes that name (`ProcessCommandLineOption` 0x00404B10, at 0x00404BE2), so shipped
    /// play has none. The credits scene's null test (slot 0x60 with 0x3E, `JZ` at 0x005DD4C2): the GUI system's
    /// constructor always adds the scene. The data's failed allocation (`JZ` at 0x005DD4F4). The online offers' reset
    /// (0x005DD524 to 0x005DD568, `DADM::RequestOfferReset` 0x004A52B0): Paragon makes no online connection and keeps
    /// no offers.
    pub fn return_to_start_menu(&mut self, credits: bool) {
        self.set_paused(false, false);
        // `GetModule` (0x005D4FC0 at 0x005DD442, `JZ` at 0x005DD449), then its name (`ForScript_GetName`, CALL at
        // 0x005DD452).
        let module = self.get(self.module()).map(|_| self.module_lists().module_name.clone());
        let data = crate::gui::PregameData {
            scene: if credits { 62 } else { -1 }, // 0x005DD4F4
            popup: None,
            credits_module: module.filter(|_| credits), // `TEST EDI` at 0x005DD3FB
        };
        // Filed with its data, not switched (`SetGameMode(8, 0, data)`, the CALL at 0x005DD51F): the controller's
        // update takes it.
        self.game_mode_controller_mut().set_game_mode(
            GameMode::Pregame,
            false,
            Some(crate::gui::ModeData::Pregame(data)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::events::Queued;
    use crate::world::state::object::ObjectType;

    /// An event of `kind` due at once, with no script of its own.
    fn waiting(kind: i32) -> Queued {
        Queued {
            at: 0,
            event: crate::scripting::events::EventData::new(kind),
            script: None,
        }
    }

    /// `UnloadModule` (0x005D6A50): the module is deleted with its objects (the deleting destructor at 0x005D6A78, the
    /// id -1 at 0x005D6A80), so none of them is found after, and the next module's are.
    #[test]
    fn unload_module_0x005d6a50_lets_the_old_modules_objects_go() {
        let mut w = World::default();
        let area = w.module();
        for _ in 0..3 {
            w.add(ObjectType::Creature, "old_thing", "old", area, Vec3::ZERO);
        }
        assert_eq!(w.tagged("old_thing").len(), 3);
        let mut made = World::default();
        let new_thing = made.add(ObjectType::Placeable, "new_thing", "new", made.module(), Vec3::ZERO);
        w.unload_module(made);
        assert!(w.tagged("old_thing").is_empty());
        assert_eq!(w.by_tag("new_thing", 0), Some(new_thing));
        assert_eq!(w.get(new_thing).map(|o| o.kind), Some(ObjectType::Placeable));
    }

    /// `AIMaster::ClearEvents` (0x0064AC80, called at 0x005D6A8A) empties the event list: nothing the old module queued
    /// waits, or is delivered, after the unload.
    #[test]
    fn unload_module_0x005d6a50_clears_the_events_waiting() {
        let mut w = World::default();
        let to = w.module();
        w.queue_to(to, waiting(1001));
        w.queue_to(
            to,
            Queued {
                at: i64::MAX,
                ..waiting(1002)
            },
        );
        assert!(w.has_queued(1001) && w.has_queued(1002));
        w.unload_module(World::default());
        assert!(!w.has_queued(1001));
        assert!(!w.has_queued(1002));
        w.tick(60.0);
        assert!(
            w.next_due_to().is_none(),
            "none of the old module's events is delivered"
        );
    }

    /// The group hostility is destroyed (0x005D6AB4 to 0x005D6AC4): a pair a script set hostile in the old module is
    /// not hostile after.
    #[test]
    fn unload_module_0x005d6a50_forgets_the_groups_hostility() {
        let mut w = World::default();
        assert!(!w.hostile(5, 6));
        w.set_group_hostility(5, 6, 1);
        assert!(w.hostile(5, 6));
        w.unload_module(World::default());
        assert!(!w.hostile(5, 6));
        assert!(!w.hostile(6, 5));
    }

    /// `DragonAgeGUISystem::Unload` (0x0060EBD0, the GUI system's slot 0x28 at 0x005D6A6E) turns every GUI highlight
    /// off (`SetAllGuiHighlights(false)` 0x0060EAE0).
    #[test]
    fn unload_module_0x005d6a50_turns_the_gui_highlights_off() {
        let mut w = World::default();
        w.interface_mut().gui_highlights[0] = Some(1);
        w.interface_mut().gui_highlights[crate::gui::GUI_HIGHLIGHTS - 1] = Some(7);
        w.unload_module(World::default());
        assert_eq!(w.interface().gui_highlights, [None; crate::gui::GUI_HIGHLIGHTS]);
    }

    /// No instruction of the unload touches the scripts' random streams: the next module draws what the old one would
    /// have drawn next, not the streams it was made with.
    #[test]
    fn unload_module_0x005d6a50_leaves_the_random_streams_where_they_stood() {
        let mut w = World::default();
        w.random_mut().seed([11, 22, 33, 44]);
        w.random_below(100);
        let stood = *w.random();
        let mut made = World::default();
        made.random_mut().seed([5, 6, 7, 8]);
        assert_ne!(*made.random(), stood);
        w.unload_module(made);
        assert_eq!(*w.random(), stood);
    }

    /// The achievements are the online features' records, which the unload does not touch: those unlocked by id and by
    /// name and each count go on, and are the old ones alone (the next module's world brings none of its own).
    #[test]
    fn unload_module_0x005d6a50_keeps_the_achievements() {
        let mut w = World::default();
        w.interface_mut().unlock_achievement(3, "first".to_owned());
        w.interface_mut().achievement_counts.insert(9, 4);
        let mut made = World::default();
        made.interface_mut().unlock_achievement(8, "made".to_owned());
        made.interface_mut().achievement_counts.insert(2, 1);
        w.unload_module(made);
        let (names, ids, counts) = w.interface().achievements_sorted();
        assert_eq!(names, ["first"]);
        assert_eq!(ids, [3]);
        assert_eq!(counts, [(9, 4)]);
    }

    /// What the next module's world was made with stands as made: its events, its groups' hostility and its highlights
    /// are not the old module's. Its clock is the old one's, the application's world timer, which the unload leaves
    /// (+0xD4; the test `unload_module_0x005d6a50_keeps_the_applications_world_timer`).
    #[test]
    fn unload_module_0x005d6a50_keeps_the_next_module_as_made() {
        let mut w = World::default();
        w.tick(500.0);
        w.set_group_hostility(5, 6, 1);
        let mut made = World::default();
        made.tick(12.0);
        made.set_group_hostility(7, 8, 1);
        made.interface_mut().gui_highlights[2] = Some(3);
        let to = made.module();
        made.queue_to(to, waiting(1003));
        w.unload_module(made);
        assert_eq!(w.clock().now, 500.0);
        assert!(w.hostile(7, 8));
        assert!(!w.hostile(5, 6));
        assert_eq!(w.interface().gui_highlights[2], Some(3));
        assert!(w.has_queued(1003));
        assert_eq!(w.next_due_to().map(|(_, q)| q.event.kind), Some(1003));
    }

    /// The controller is the application's (`CClientExoApp::Initialize` 0x005DC030), which `UnloadModule` never
    /// touches: the pregame mode whose enter unloads the module is still the mode after it, with what it had queued,
    /// not a new game's explore.
    #[test]
    fn unload_module_0x005d6a50_keeps_the_game_mode_controller() {
        let mut w = World::default();
        w.ask_and_take(GameMode::Pregame, true);
        w.set_game_mode(GameMode::Movie, false);

        w.unload_module(World::default());
        assert_eq!(w.game_mode_controller().mode(), GameMode::Pregame);
        assert_eq!(
            w.input().modes.slot(Slot::GameMode),
            Some(crate::input::tables::Group::GameModePregame.into()),
            "switching campaigns at the title screen keeps the active mode's input group"
        );
        let pending = w.game_mode_controller().requests();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].mode, GameMode::Movie);
        assert!(!pending[0].force);
    }

    /// The module's lists and name, its world map and the Chanter's board are the module's: after the unload they are
    /// the next module's as made, and the old module's are gone; the save marks, like the controller, are the
    /// application's and stay as they stood.
    #[test]
    fn unload_module_0x005d6a50_takes_the_next_modules_lists_and_keeps_the_save_marks() {
        let mut w = World::default();
        w.module_lists_mut().module_name = "old".to_owned();
        w.save_marks_mut().saved_game_accepted();
        let mut made = World::default();
        made.module_lists_mut().module_name = "next".to_owned();
        w.unload_module(made);
        assert_eq!(w.module_lists().module_name, "next");
        assert!(w.save_marks().loaded_from_save(), "the marks stand");
    }

    /// `UnloadModule` (0x005D6A50) leaves the world timer, the application's (+0xD4, made once by 0x00A35F30): the
    /// module made next (a new game's under the start menu) reads on from the time the one let go had reached, whatever
    /// its own clock was made at.
    #[test]
    fn unload_module_0x005d6a50_keeps_the_applications_world_timer() {
        let mut w = World::default();
        w.clock_mut().now = 50.0;
        w.set_clocks(450_331, 1_234, 0.0);
        let before = w.world_timer();
        w.unload_module(World::default());
        assert_eq!(w.world_timer(), before);
        assert_eq!(w.clock().now, 50.0, "the time the timer runs by goes on");
    }

    /// Under a saved game's load (the loading state begun and its from-a-save byte +0x68 set) the made world's timer is
    /// the one taken: its step 5 (`WorldTimer::Load` 0x00A36010, `UpdateGameLoad` 0x006C76F0) set it from the save.
    #[test]
    fn unload_module_0x005d6a50_takes_a_saved_games_loaded_timer() {
        let mut w = World::default();
        w.set_clocks(450_331, 1_234, 0.0);
        w.interface_mut().loading.active = true;
        w.save_marks_mut().saved_game_accepted();
        let mut made = World::default();
        made.set_clocks(12, 3_000, 0.0);
        w.unload_module(made);
        assert_eq!(w.world_timer(), (12, 3_000));
    }

    /// ReturnToStartMenu (0x005DD310) unpauses immediately and files an unforced
    /// pregame request. The controller changes mode on the next update.
    #[test]
    fn return_to_start_menu_0x005dd310_unpauses_and_queues_pregame() {
        for (credits, scene) in [(false, -1), (true, 62)] {
            let mut w = World::default();
            w.ask_and_take(GameMode::Explore, true);
            assert!(w.set_paused(true, false));
            w.return_to_start_menu(credits);
            assert!(!w.paused());
            assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
            let request = w.game_mode_controller().requests().back().expect("a request filed");
            assert_eq!(request.mode, GameMode::Pregame);
            assert!(!request.force);
            assert_eq!(w.pregame_asked().map(|d| d.scene), Some(scene));
            w.tick(w.clock().now);
            assert_eq!(w.game_mode_controller().mode(), GameMode::Pregame);
        }
    }

    /// `ReturnToStartMenu` (0x005DD310): the pregame data's scene is the credits' with bShowCredits and none without
    /// (0x005DD4F6..0x005DD4FD).
    #[test]
    fn a_second_menu_request_clears_the_pending_credits_scene() {
        use crate::gui::{full_screen::Screen, screens::NO_PREGAME_SCENE};
        let mut w = World::default();
        w.return_to_start_menu(true);
        assert_eq!(w.pregame_asked().map(|d| d.scene), Some(Screen::Credits.id()));
        w.return_to_start_menu(false);
        assert_eq!(w.pregame_asked().map(|d| d.scene), Some(NO_PREGAME_SCENE));
    }

    /// `UnloadModule` preserves the user's `ControlledTactics::enabled` setting while clearing `last_poke_ms` so
    /// creature IDs from the unloaded module cannot throttle pokes in the next session.
    #[test]
    fn unload_module_preserves_controlled_tactics_option_and_clears_poke_throttle() {
        use crate::ai::tactics::controlled::ControlledTactics;
        let mut w = World::default();
        w.set_controlled_tactics(true);
        w.ecs_mut()
            .resource_mut::<ControlledTactics>()
            .record_poke_for_test(42, 1234);
        assert!(w.ecs().resource::<ControlledTactics>().has_pokes());

        w.unload_module(World::default());
        assert!(w.controlled_tactics(), "user setting stays enabled across unload");
        assert!(
            !w.ecs().resource::<ControlledTactics>().has_pokes(),
            "stale creature poke timestamps must be cleared on unload"
        );
    }

    /// `CClientExoApp::UnloadModule` (0x005D6A50) does not reset `g_ClientOptions` (0x00C32938): training completion,
    /// difficulty, gore, loot shimmer, graphics detail, creature show distance, combat auto-pause, controller
    /// targeting, special-move floaties, plot assist and tutorial display all survive unloading the module.
    #[test]
    fn unload_module_0x005d6a50_keeps_client_options_across_modules() {
        let mut w = World::default();
        let ui = w.interface_mut();
        ui.completed_training = 0b1011;
        ui.game_difficulty = 3;
        ui.show_gore = false;
        ui.loot_shimmer = false;
        ui.graphics_detail_level = 1;
        ui.creature_show_distance = 42.0;
        ui.auto_pause_combat = true;
        ui.target_required = true;
        ui.show_special_move_floaties = false;
        ui.plot_assist = 2;
        ui.tutorials.show = false;

        w.unload_module(World::default());

        let ui = w.interface();
        assert_eq!(ui.completed_training, 0b1011);
        assert_eq!(ui.game_difficulty, 3);
        assert!(!ui.show_gore);
        assert!(!ui.loot_shimmer);
        assert_eq!(ui.graphics_detail_level, 1);
        assert_eq!(ui.creature_show_distance, 42.0);
        assert!(ui.auto_pause_combat);
        assert!(ui.target_required);
        assert!(!ui.show_special_move_floaties);
        assert_eq!(ui.plot_assist, 2);
        assert!(!ui.tutorials.show);
    }
}
