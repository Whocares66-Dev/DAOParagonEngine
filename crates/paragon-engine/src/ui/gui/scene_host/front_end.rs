//! Front-end transitions and character creation.

use super::FrontEndState;
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game::party::selection;
use paragon_core::game_modes::game_mode_loading::LoadingRequest;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::views::CHARGEN_MOVIE;
use paragon_core::gui::{GameMode, Interface, ModeData};

/// The front end's steps the engine takes outside the movies: the module's load New Game asked for (MODULE_LOAD and
/// MODULE_START sent to the module, whose start plays the intro), creation opened when a script starts it
/// (StartCharGen, mode 0, at the intro's end: sp_module_start's `GEN_START_CHARGEN`, DAOLib dev/CHARGEN.md), and the
/// hero list the menu's Load Game and Resume are enabled by. Then follow character creation's mode.
pub(in crate::ui::gui) fn front_end(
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
        object_table,
        install,
        talks,
        mode,
        interface,
        party,
        chargen,
        mut hero_morphs,
    } = p;
    let (Some(_), Some(_), Some(_), Some(mut mode), Some(mut interface), Some(party), Some(mut chargen)) =
        (object_table, install, talks, mode, interface, party, chargen)
    else {
        return;
    };
    let request = interface.start_chargen.take();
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
                if let Some(morphs) = hero_morphs.as_deref_mut() {
                    morphs.make_head(None);
                }
                info!("front end: character creation");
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
        t.front_end
    };
    // The hero list, and its first character chosen, as the start menu comes up (GameModePregame's start, 0x0064CB50 →
    // 0x006D0720).
    if front == 0 && !*listed {
        commands.run_system_cached(refresh_pregame_saves);
    }
    *listed = front == 0;
    let now = mode.mode() == GameMode::CharGen;
    if now && !*in_chargen {
        chargen_entered(&tree, selection::controlled(&party), &mut interface);
    }
    *in_chargen = now;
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
    tree.set_selected_char(Some(controlled));
    if interface.chargen.entered().screen == Screen::LevelUp.id() {
        tree.full_screens.show_only(Screen::LevelUp);
        interface.open_container = None;
    } else if !tree.screen_open(CHARGEN_MOVIE) {
        interface.chargen.finish();
    }
}

/// `GameModeCharGen::Leave` (0x00719690) closes scene 1. Its close (0x007355D0) clears the creature token and
/// shuts down the paperdoll. The movie and the stage both follow the scene's visibility.
pub(in crate::ui::gui) fn chargen_left(tree: Res<SharedTree>) {
    let mut tree = tree.lock();
    if tree.close_creation() {
        tree.chargen_creature = None;
    }
}
