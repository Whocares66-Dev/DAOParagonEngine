//! The modes' parts the app holds, handed to the controller's update at the head of the world's frame
//! (`GameModeController::Update` 0x00641F90, [`crate::scripting::world_pass::world_frame`]): the dialogue mode's
//! conversation (its acceptance, its start line, its deletion, core's `DialogueHost`) and the cutscene mode's player
//! (its teardown and end script, [`CutsceneEnd`]). A cut a conversation's end action or a cut's end script loads is
//! read inside the leave, so its request is on the queue for the switch's second take. The same applies to
//! DoAutoSave (0x00660B20). Waiting for the post-frame save pass would insert a frame of exploration and
//! lose the mode left by the time GameModeLoading::Enter checks it (0x006C59BB).

use crate::conversation::cutscene::Cutscenes;
use crate::conversation::cutscene::loading::{CutsceneEnd, let_go_line_into};
use crate::conversation::dialogue::barks::Barks;
use crate::conversation::dialogue::open_conversation::{Dialogue, OpenAt};
use crate::conversation::dialogue::rules_host::{InstallFiles, Installed};
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptCache;
use bevy::ecs::world::CommandQueue;
use paragon_core::conversation::dialogue_mode::{DialogueHost, DialogueMode};
use paragon_core::game_modes::game_mode_controller::FrameHost;
use paragon_core::gui::ConversationRequest;
use paragon_core::world::World;

/// The frame's head over the app's world (core's `FrameRun::begin`: the clock advanced to `elapsed`, then the
/// controller's one switch, `GameModeController::Update` 0x00641F90, the CALL to `SwitchMode` at 0x00641F9A).
/// Only callbacks the switch takes need mutable access to conversation state. The queued changes to drawings apply
/// before the rest of the frame. A scripts-only app can run the switch with no conversation host.
pub(crate) fn begin_frame(
    world: &mut bevy::prelude::World,
    elapsed: f64,
    seconds: f32,
    frame_seconds: f32,
) -> Option<paragon_core::frame::FrameRun> {
    let mut queue = CommandQueue::default();
    let parts = world.contains_resource::<Dialogue>()
        && world.contains_resource::<Barks>()
        && world.contains_resource::<OpenAt>()
        && world.contains_resource::<Cutscenes>();
    let run = crate::scripting::rules::with_scripts(world, |rules, install, cache, talks| {
        if parts {
            let no_talks = Talks::default();
            let data = crate::scripting::install_data::InstallData::new(install, talks);
            let mut host = ModeHost {
                queue: &mut queue,
                install,
                cache,
                talks: talks.unwrap_or(&no_talks),
                data: &data,
            };
            paragon_core::frame::FrameRun::begin(rules, &mut host, elapsed, seconds, frame_seconds)
        } else {
            let mut none = paragon_core::game_modes::game_mode_controller::NoHost;
            paragon_core::frame::FrameRun::begin(rules, &mut none, elapsed, seconds, frame_seconds)
        }
    });
    queue.apply(world);
    run
}

/// What the controller's switch calls on in the app ([`FrameHost`]).
pub(crate) struct ModeHost<'a> {
    /// What the host's parts queue of the app, applied after core's call ([`begin_frame`]).
    pub queue: &'a mut CommandQueue,
    pub install: &'a paragon_assets::Index,
    pub cache: &'a mut ScriptCache,
    pub talks: &'a Talks,
    /// The install's tables, which a conversation's and a cut's enter read for the area's placeables
    /// ([`FrameHost::data`]).
    pub data: &'a dyn paragon_core::world::game::Data,
}

impl ModeHost<'_> {
    fn dialogue<R>(
        &mut self,
        world: &mut World,
        open_at: Option<u32>,
        rule: impl FnOnce(&mut DialogueHost<'_>, &mut World) -> R,
    ) -> R {
        let mut scripts = Installed {
            install: self.install,
            cache: self.cache,
            talks: Some(self.talks),
        };
        let files = InstallFiles {
            install: self.install,
            talks: self.talks,
        };
        with_ambient(world.ecs_mut(), |barks, world| {
            with_dialogue_mode(world, |mode, world| {
                let mut host = DialogueHost {
                    mode,
                    barks,
                    scripts: &mut scripts,
                    files: &files,
                    open_at,
                };
                rule(&mut host, World::from_ecs_mut(world))
            })
        })
    }
}

/// Lend only the mode's state to a core operation that can run scripts over the world. The app's dialogue resource
/// keeps its source file and presentation data throughout the call.
pub(crate) fn with_dialogue_mode<R>(
    world: &mut bevy::prelude::World,
    rule: impl FnOnce(&mut DialogueMode, &mut bevy::prelude::World) -> R,
) -> R {
    let mut mode = std::mem::take(&mut world.resource_mut::<Dialogue>().mode);
    let answer = rule(&mut mode, world);
    world.resource_mut::<Dialogue>().mode = mode;
    answer
}

/// Lend the ambient bark manager to a core operation that can run scripts over the world. Where the world holds no
/// [`Barks`] resource, an empty manager is lent and dropped afterward.
pub(crate) fn with_ambient<R>(
    world: &mut bevy::prelude::World,
    rule: impl FnOnce(&mut paragon_core::conversation::ambient::AmbientDialogs, &mut bevy::prelude::World) -> R,
) -> R {
    let mut ambient = world
        .get_resource_mut::<Barks>()
        .map_or_default(|mut b| std::mem::take(&mut b.0));
    let answer = rule(&mut ambient, world);
    if let Some(mut barks) = world.get_resource_mut::<Barks>() {
        barks.0 = ambient;
    }
    answer
}

impl FrameHost for ModeHost<'_> {
    fn cursor_position(&self, world: &World) -> (i32, i32) {
        world
            .ecs()
            .get_resource::<crate::input::Inputs>()
            .map_or((0, 0), |inputs| {
                inputs.axis_pair(paragon_core::input::tables::NumberedInput::CursorPosition)
            })
    }

    #[cfg(feature = "gui")]
    fn enter_gui(&mut self, world: &mut World) {
        use crate::ui::gui::{SharedTree, screen_messages::full_screen_shown};

        let Some(tree) = world.ecs().get_resource::<SharedTree>().cloned() else {
            return;
        };
        let shown = tree.lock().enter_gui_mode(world);
        if let Some(screen) = shown {
            full_screen_shown(&tree, world, self.install, self.cache, self.talks, screen);
        }
    }

    #[cfg(feature = "gui")]
    fn leave_gui(&mut self, world: &mut World) {
        let Some(tree) = world.ecs().get_resource::<crate::ui::gui::SharedTree>().cloned() else {
            return;
        };
        tree.lock().leave_gui_mode(world);
    }

    #[cfg(feature = "gui")]
    fn enter_chargen(&mut self, world: &mut World) {
        use paragon_core::gui::full_screen::Screen;

        let Some(tree) = world.ecs().get_resource::<crate::ui::gui::SharedTree>().cloned() else {
            return;
        };
        let controlled = paragon_core::game::party::selection::controlled(world.party_state());
        let mut tree = tree.lock();
        // The screens' creature the controlled one (`SetSelectedChar` 0x0060C830 at 0x00719641).
        let entered = paragon_core::gui::mode_effects::game_mode_char_gen_entered(
            controlled,
            &world.interface().chargen,
            &mut tree,
        );
        // `ShowOnlyFullScreen` (0x00611740) of the level-up's scene (0x2E, 0x00719652) or of creation's (1,
        // 0x0071965B). Creation's scene is no full-screen panel and is the front end's to show, so its show here is
        // the pop of every scene on the stack.
        if entered.screen == Screen::LevelUp.id() {
            tree.full_screens.show_only(Screen::LevelUp);
            world.interface_mut().open_container = None;
        } else {
            tree.full_screens.pop_all();
        }
        // Told the interface before the enter returns: the switch's `OnGameModeChanged` (0x0060BC60) then finds the
        // level-up's panel shown (`IsFullScreenPanelShown` 0x00606DB0) and keeps the HUD's scenes over it.
        tree.report_screens(world.interface_mut());
    }

    fn accept_conversation(&mut self, world: &mut World, request: ConversationRequest) -> bool {
        let open_at = world.ecs_mut().resource_mut::<OpenAt>().0.take();
        self.dialogue(world, open_at, |host, world| host.accept_conversation(world, request))
    }

    fn enter_dialogue(&mut self, world: &mut World) {
        self.dialogue(world, None, |host, world| host.enter_dialogue(world));
        // Read the owner while it is still the one the enter just selected.
        let mut dialogue = std::mem::take(&mut *world.ecs_mut().resource_mut::<Dialogue>());
        dialogue.follow_conversation(world, self.install);
        *world.ecs_mut().resource_mut::<Dialogue>() = dialogue;
    }

    fn delete_conversation(&mut self, world: &mut World) {
        self.dialogue(world, None, |host, world| host.delete_conversation(world));
        if let Some(mut input) = world
            .ecs_mut()
            .get_resource_mut::<crate::conversation::dialogue::DialogueInput>()
            && input.0.is_some()
        {
            input.0 = None;
        }
        crate::save::capture::save_slots::autosave(world.ecs_mut());
        let_go_line_into(world.ecs_mut(), self.queue);
    }

    // Core takes the failure popup before this call. Preserve the menu's scene and credits
    // across start_over, which replaces the old module's interface along with the world.
    #[cfg(feature = "gui")]
    fn pregame_unload(&mut self, world: &mut World) {
        use bevy::prelude::{FromWorld, error, info};

        let world = world.ecs_mut();
        let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>().cloned() else {
            return;
        };
        {
            let mut t = tree.lock();
            if t.front_end == 0 {
                return;
            }
            let i = world.resource::<paragon_core::gui::Interface>();
            info!(
                "front end: the pregame mode unloads the game (credits music {}, scene {})",
                i.end_credits_music, i.pregame.scene
            );
            t.end_credits = i.end_credits_music;
            t.pregame_scene = paragon_core::gui::full_screen::Screen::of_id(i.pregame.scene);
            t.pregame_credits_module = i.pregame.credits_module.clone();
        }
        crate::ui::saves::close_screens(world);
        match crate::save::savegame::loading::start_over(world) {
            Ok(()) => {
                let mut t = tree.lock();
                t.front_end = 0;
                t.saves.hero.clear();
                t.saves.hero_name = None;
                info!("front end: back to the start menu");
            }
            Err(e) => error!("{e}"),
        }
        if world.contains_resource::<crate::ui::stage::Stage>() {
            let stage = crate::ui::stage::Stage::from_world(world);
            world.insert_resource(stage);
        }
    }

    fn end_cutscene(&mut self, world: &mut World) {
        CutsceneEnd {
            queue: &mut *self.queue,
            playing: world.ecs_mut().resource_mut::<Cutscenes>().finished.take(),
            install: self.install,
            cache: &mut *self.cache,
            talks: Some(self.talks),
        }
        .end_cutscene(world);
        crate::save::capture::save_slots::autosave(world.ecs_mut());
    }

    fn data(&self) -> &dyn paragon_core::world::game::Data {
        self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::saving::Saving;
    use paragon_core::gui::{GameMode, mode_effects::LoadKind};

    // At the royal feast the final reply triggers a plot script that asks for an autosave. The loading
    // mode must see Dialog as the mode it left to retarget the camera (0x006C59BB).
    #[test]
    fn a_scene_autosave_replaces_the_base_request_in_the_same_switch() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let path = std::env::temp_dir().join(format!("paragon-scene-save-{}.ini", std::process::id()));
        for (scene, asked, enabled) in [
            (GameMode::Dialog, true, true),
            (GameMode::Cutscene, true, true),
            (GameMode::Dialog, false, true),
            (GameMode::Dialog, true, false),
        ] {
            std::fs::write(&path, format!("[GameOptions]\nAutoSave={}\n", u8::from(enabled))).unwrap();
            let mut world = World::default();
            world.ecs_mut().insert_resource(crate::settings::Settings {
                options_file: Some(path.clone()),
                ..Default::default()
            });
            world.ecs_mut().init_resource::<Saving>();
            world.ecs_mut().init_resource::<Dialogue>();
            world.ecs_mut().init_resource::<Barks>();
            world.ecs_mut().init_resource::<Cutscenes>();
            world.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
            world.game_mode_controller_mut().set_mode_for_test(scene);
            if scene == GameMode::Dialog {
                assert!(world.mark_dialogue_finished());
            } else {
                assert!(world.mark_cutscene_finished());
            }
            // Stand in for the end script's DoAutoSave. Only take the request, never write a save.
            world.interface_mut().autosave_asked = asked;
            let mut host = ModeHost {
                queue: &mut CommandQueue::default(),
                install: &install,
                cache: &mut ScriptCache::default(),
                talks: &Talks::default(),
                data: &paragon_core::game::NO_TABLES,
            };
            let switch = world.update_game_mode(&mut host).unwrap();
            assert_eq!(switch.left, scene);
            if asked && enabled {
                assert_eq!(switch.entered, GameMode::Loading);
                assert_eq!(world.interface().load_kind(), Some(LoadKind::Save));
            } else {
                assert_eq!(switch.entered, GameMode::Explore);
            }
            assert!(!world.interface().autosave_asked);
            assert!(!world.save_asked());
        }
        std::fs::remove_file(path).unwrap();
    }

    /// `GameModeCharGen::Enter` (0x00719540) inside the controller's switch: the screens' creature is the controlled
    /// one (0x00719641) and `ShowOnlyFullScreen` (0x00611740) leaves the level-up's scene alone on the stack
    /// (0x00719652) before `OnGameModeChanged` (0x0060BC60) asks `IsFullScreenPanelShown` (0x00606DB0), so the
    /// level-up keeps the HUD's scenes over its panel; creation's scene is no panel, a panel found up is popped
    /// (0x0071965B), and the HUD is closed.
    #[cfg(feature = "gui")]
    #[test]
    fn game_mode_char_gen_enter_0x00719540_shows_its_screen_before_the_switch_asks_of_the_hud() {
        use crate::ui::gui::SharedTree;
        use paragon_core::game_modes::game_mode_controller::NoHost;
        use paragon_core::gui::full_screen::Screen;
        use paragon_core::gui::views::Hud;

        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-mode-host-chargen"), None, None).unwrap();
        for (level_up, stack, panel, hud, closed) in [
            (true, vec![Screen::LevelUp], true, Hud::Panel, false),
            (false, Vec::new(), false, Hud::Down, true),
        ] {
            let tree = SharedTree::default();
            // A panel found up as the mode is entered: `ShowOnlyFullScreen` pops it.
            tree.lock().full_screens.show_and_push(Screen::Journal);
            let mut world = World::default();
            world.ecs_mut().insert_resource(tree.clone());
            world.set_game_mode(GameMode::Explore, true);
            world.update_game_mode(&mut NoHost);
            world.interface_mut().chargen.level_up = level_up;
            world.set_game_mode(GameMode::CharGen, false);
            let mut host = ModeHost {
                queue: &mut CommandQueue::default(),
                install: &install,
                cache: &mut ScriptCache::default(),
                talks: &Talks::default(),
                data: &paragon_core::game::NO_TABLES,
            };
            let switch = world.update_game_mode(&mut host).unwrap();
            assert_eq!(switch.entered, GameMode::CharGen);
            let controlled = paragon_core::game::party::selection::controlled(world.party_state());
            let tree = tree.lock();
            assert_eq!(tree.full_screens.ids(), stack.as_slice(), "level-up {level_up}");
            assert!(!tree.up(Screen::Journal), "level-up {level_up}");
            assert_eq!(tree.selected_asks, [controlled], "level-up {level_up}");
            let interface = world.interface();
            assert_eq!(interface.full_screen_panel, panel, "level-up {level_up}");
            assert_eq!(
                (interface.hud, interface.hud_closed),
                (hud, closed),
                "level-up {level_up}"
            );
        }
    }
}
