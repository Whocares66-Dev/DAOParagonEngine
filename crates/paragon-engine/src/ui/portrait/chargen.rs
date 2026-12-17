//! Character creation's review-page save and end-of-creation files.

use super::{PAPERDOLL, PortraitNames, Registered};
use crate::save::savewrite::{HeroFolder, new_hero_folder};
use crate::scripting::rules;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::app::screenshot::Request;
use paragon_core::game_modes::chargen::gui_char_gen::{SaveInfoStep, handle_message_char_gen_save_info_message};
use paragon_core::gui::GameMode;
use paragon_core::gui::hero_stats::{HeroStatsXml, write_hero_stats_xml};
use paragon_core::gui::paperdoll::update_character_portrait;
use std::path::{Path, PathBuf};

pub(super) struct CreationFiles {
    folder: Option<String>,
    steps: Vec<SaveInfoStep>,
    portrait: Option<(PathBuf, Vec<u8>)>,
    screenshot: Option<Request>,
    stats: Option<HeroStatsXml>,
}

pub(super) fn files_due(state: Res<CharGenState>) -> bool {
    state.save_info_due || state.character_portrait_due || state.hero_stats_due
}

/// Read the rules once for both the review-page Save (0x007371C0) and creation's end
/// (0x007FCD02, 0x007FCD0D). The portrait and XML share the folder named by the first request.
pub(super) fn creation_files(
    world: &World,
    state: Res<CharGenState>,
    mode: Res<State<GameMode>>,
    folder: Res<HeroFolder>,
    names: Res<PortraitNames>,
    registered: Res<Registered>,
    stage: Res<crate::ui::stage::Stage>,
    install: Option<Res<Install>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
) -> CreationFiles {
    let rules = rules::rules(world);
    let players = paragon_assets::save::own_characters_dir();
    let hero_name = rules
        .get(rules.hero())
        .and_then(|h| h.name.text.as_deref())
        .unwrap_or_default();
    let mut folder = folder.0.clone();
    let make_folder = |path: &Path| {
        std::fs::create_dir_all(path)
            .map_err(|e| warn!("character folder {}: {e}", path.display()))
            .is_ok()
    };
    let steps = if state.save_info_due {
        handle_message_char_gen_save_info_message(
            rules,
            *mode.get() == GameMode::CharGen,
            &mut folder,
            &players,
            new_hero_folder(&players, hero_name),
            make_folder,
        )
    } else {
        Vec::new()
    };
    let (portrait, screenshot) = if state.character_portrait_due || steps.contains(&SaveInfoStep::RefreshPaperdoll) {
        // The paper creature existed when creation ended. Its surface remains registered after the stage closes.
        let png = names.0.get(&PAPERDOLL).and_then(|name| {
            registered
                .0
                .lock()
                .unwrap()
                .get(&name.to_ascii_lowercase())
                .map(paragon_gui::gfx::encode_png)
        });
        let pictures = update_character_portrait(
            &mut folder,
            &players,
            new_hero_folder(&players, hero_name),
            make_folder,
            true,
            png.is_some(),
            stage.screenshot.is_some(),
        );
        (
            pictures.portrait.zip(png).map(|(request, bytes)| (request.path, bytes)),
            pictures.screenshot,
        )
    } else {
        (None, None)
    };
    let stats = install.filter(|_| state.hero_stats_due).and_then(|install| {
        let data = crate::scripting::install_data::InstallData::new(&install.0, talks.as_deref());
        write_hero_stats_xml(rules, &data, &players, folder.as_deref().unwrap_or_default())
    });
    CreationFiles {
        folder,
        steps,
        portrait,
        screenshot,
        stats,
    }
}

/// Apply the requests in order. Only the screenshot needs a GPU readback. The character
/// file (0x007BE490) still lacks a GFF4 writer and complete head recipe.
pub(super) fn write_creation_files(
    In(files): In<CreationFiles>,
    mut commands: Commands,
    mut state: ResMut<CharGenState>,
    mut folder: ResMut<HeroFolder>,
    saving: Option<ResMut<crate::save::saving::Saving>>,
    screenshot: Option<Res<crate::ui::paperdoll::CharGenScreenshot>>,
) {
    state.save_info_due = false;
    state.character_portrait_due = false;
    state.hero_stats_due = false;
    folder.0 = files.folder;
    let write = |path: &Path, bytes: &[u8]| match std::fs::write(path, bytes) {
        Ok(()) => info!("character creation: {}", path.display()),
        Err(e) => warn!("character creation: {}: {e}", path.display()),
    };
    let mut pictures = Some(|| {
        if let Some((path, png)) = files.portrait {
            write(&path, &png);
        }
        if let Some(request) = files.screenshot
            && !screenshot.is_some_and(|s| s.save(&mut commands, request))
        {
            warn!("character portrait: the screenshot paperdoll has no target to write");
        }
    });
    let mut saving = saving.filter(|s| s.screen.movie);
    for step in files.steps {
        match step {
            SaveInfoStep::ShowScene(_) => {
                if let Some(saving) = saving.as_mut() {
                    saving.screen.up = true;
                }
            }
            SaveInfoStep::RefreshPaperdoll => {
                if let Some(save) = pictures.take() {
                    save();
                }
            }
            SaveInfoStep::WriteCharFile(Some(path)) => {
                info!("character file: {} is not written (no GFF4 writer)", path.display());
            }
            SaveInfoStep::WriteCharFile(None) => warn!("character file: the hero's name cannot name a file"),
            SaveInfoStep::CloseScene(_) => {
                if let Some(saving) = saving.as_mut() {
                    saving.screen.outro = true;
                }
            }
        }
    }
    if let Some(save) = pictures {
        save();
    }
    if let Some(stats) = files.stats {
        write(&stats.path, &stats.file_bytes());
    }
}
