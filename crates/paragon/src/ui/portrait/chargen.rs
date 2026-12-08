//! Saving the character-creation portraits and hero stats.

use super::{PAPERDOLL, PortraitNames, Registered};
use crate::scripting::rules;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::ActiveHero;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_gui::gfx::Image as Picture;

/// `GUICharGen::HandleMessage_CharGenSaveInfoMessage` (0x007371C0, core's
/// [`paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_save_info_message`]) where the review
/// page's Save has come (`CharGenState::save_info_due`): the steps carried out with the game's hero folder
/// ([`crate::save::savewrite::HeroFolder`]) in Paragon's own characters folder. The mode controller has its creation
/// mode while the game is in it. The Saving scene is shown and closed within the one call, so it goes straight to its
/// Outro (saving.rs: the scene's hide plays it and the movie closes itself), and only where its movie is played. The
/// paperdoll's pictures are [`update_character_portrait`]'s, which runs next.
///
/// Not done: the character file itself. `GUIPaperdoll::WriteCharFile` (0x007BE490) makes a GFF4 `CHAR` file with the
/// head's recipe, and Paragon has no GFF4 writer nor the recipe whole (core's `CharData::for_writing`), so the step
/// only says where the file would go. The steps are [`save_info_steps`]'s, made over the rules.
pub(super) fn char_gen_save_info(
    In(made): In<Option<(SaveInfoSteps, Option<String>)>>,
    mut chargen: ResMut<crate::ui::gui::chargen_messages::CharGenState>,
    mut folder: ResMut<crate::save::savewrite::HeroFolder>,
    mut saving: Option<ResMut<crate::save::saving::Saving>>,
) {
    use paragon_core::game_modes::chargen::gui_char_gen::SaveInfoStep;
    let Some((steps, named)) = made else {
        return;
    };
    chargen.save_info_due = false;
    folder.0 = named;
    for step in steps {
        match step {
            SaveInfoStep::ShowScene(_) => {
                if let Some(saving) = saving.as_mut().filter(|s| s.screen.movie) {
                    saving.screen.up = true;
                }
            }
            SaveInfoStep::RefreshPaperdoll => chargen.character_portrait_due = true,
            SaveInfoStep::WriteCharFile(path) => {
                if let Some(path) = path {
                    info!("character file: {} is not written (no GFF4 writer)", path.display());
                } else {
                    warn!("character file: the hero's name cannot name a file");
                }
            }
            SaveInfoStep::CloseScene(_) => {
                if let Some(saving) = saving.as_mut().filter(|s| s.screen.movie) {
                    saving.screen.outro = true;
                }
            }
        }
    }
}

/// The hero's name as the scripts have it, empty where it has none: what a new hero folder is named from.
fn name_of(hero: Option<&paragon_core::world::state::object::Object>) -> &str {
    hero.and_then(|h| h.name.text.as_deref()).unwrap_or_default()
}

/// The hero's folder made where it is new, its failure logged under `what`: whether it is there.
fn make_folder(path: &std::path::Path, what: &str) -> bool {
    std::fs::create_dir_all(path)
        .map_err(|e| warn!("{what}: {}: {e}", path.display()))
        .is_ok()
}

/// The steps of creation's save, in order (core's `handle_message_char_gen_save_info_message`).
pub(super) type SaveInfoSteps = Vec<paragon_core::game_modes::chargen::gui_char_gen::SaveInfoStep>;

/// [`char_gen_save_info`]'s steps, made over the rules where the review page's Save has come: the hero's folder as the
/// steps name it (made in the characters folder where it is new) answered with them, for the caller to keep.
pub(super) fn save_info_steps(
    chargen: Res<crate::ui::gui::chargen_messages::CharGenState>,
    controller: Res<GameModeController>,
    hero: Res<ActiveHero>,
    table: Res<Objects>,
    objects: Query<&Object>,
    folder: Res<crate::save::savewrite::HeroFolder>,
) -> Option<(SaveInfoSteps, Option<String>)> {
    use paragon_core::game_modes::chargen::gui_char_gen::{SAVE_INFO_SCENE, SaveInfoStep, chr_path};
    if !chargen.save_info_due {
        return None;
    }
    let mut named = folder.0.clone();
    if controller.mode() != paragon_core::gui::GameMode::CharGen {
        return Some((Vec::new(), named));
    }
    let players = paragon_assets::save::own_characters_dir();
    let hero_object = table.entity(hero.0).and_then(|e| objects.get(e).ok());
    let hero_name = name_of(hero_object);
    let mut steps = vec![SaveInfoStep::ShowScene(SAVE_INFO_SCENE)];
    if paragon_core::gui::panels::saves::create_character_folder(
        &mut named,
        &players,
        || crate::save::savewrite::make_new_hero_folder_name(&players, hero_name),
        |path| make_folder(path, "character file"),
    ) {
        steps.push(SaveInfoStep::RefreshPaperdoll);
    }
    let creature_name = hero_object
        .filter(|c| c.kind == ObjectType::Creature)
        .map(|c| c.name.text.as_deref().unwrap_or(""));
    let path = chr_path(&players, named.as_deref().unwrap_or_default(), creature_name);
    steps.push(SaveInfoStep::WriteCharFile(path));
    steps.push(SaveInfoStep::CloseScene(SAVE_INFO_SCENE));
    Some((steps, named))
}

/// `GUIPaperdoll::UpdateCharacterPortrait` (0x007B2AF0, [`paragon_core::gui::paperdoll::update_character_portrait`])
/// where creation's end has asked for it (`CharGenState::character_portrait_due`, 0x007FCD02): the hero's folder named
/// where the game has none yet ([`crate::save::savewrite::HeroFolder`], the name the save writer would give it) and
/// made in Paragon's own characters folder, and the paper creature's portrait written there as a PNG. The portrait
/// renderer's surface is the picture the studio registered for the paperdoll, written as it stands, as the exe writes
/// its target (`SaveQueuedScreenshots` 0x0045A500 with the renderer's own surface); the creation screen had its paper
/// creature when the end came. Where the paperdoll has its screenshot paperdoll (+0x30C: `UpdateCharGenScreenshot`
/// 0x007C0190 has made it, the stage's `screenshot`), the figure's `<folder>.jpg` is written from that paperdoll's
/// renderer's target (ui/paperdoll.rs, `CharGenScreenshot::save`).
pub(super) fn update_character_portrait(
    mut commands: Commands,
    mut chargen: ResMut<crate::ui::gui::chargen_messages::CharGenState>,
    table: Res<Objects>,
    objects: Query<&Object>,
    hero: Res<ActiveHero>,
    mut folder: ResMut<crate::save::savewrite::HeroFolder>,
    names: Res<PortraitNames>,
    registered: Res<Registered>,
    stage: Res<crate::ui::stage::Stage>,
    screenshot: Option<Res<crate::ui::paperdoll::CharGenScreenshot>>,
) {
    if !chargen.character_portrait_due {
        return;
    }
    chargen.character_portrait_due = false;
    let players = paragon_assets::save::own_characters_dir();
    let picture = names.0.get(&PAPERDOLL).and_then(|name| {
        registered
            .0
            .lock()
            .unwrap()
            .get(&name.to_ascii_lowercase())
            .map(Picture::png)
    });
    let hero_name = name_of(table.entity(hero.0).and_then(|e| objects.get(e).ok()));
    let written = paragon_core::gui::paperdoll::update_character_portrait(
        &mut folder.0,
        &players,
        || crate::save::savewrite::make_new_hero_folder_name(&players, hero_name),
        |path| make_folder(path, "character portrait"),
        true,
        picture.is_some(),
        stage.screenshot.is_some(),
    );
    if let (Some(request), Some(png)) = (written.portrait, picture) {
        match std::fs::write(&request.path, png) {
            Ok(()) => info!("character portrait: {}", request.path.display()),
            Err(e) => warn!("character portrait: {}: {e}", request.path.display()),
        }
    }
    if let Some(request) = written.screenshot
        && !screenshot.is_some_and(|s| s.save(&mut commands, request))
    {
        warn!("character portrait: the screenshot paperdoll has no target to write");
    }
}

/// `GUI::WriteHeroStatsXml` (0x007B8ED0, [`paragon_core::gui::hero_stats::write_hero_stats_xml`]) where creation's end
/// has asked for it (`CharGenState::hero_stats_due`, 0x007FCD0D, right after the pictures at 0x007FCD02): the hero's
/// stats saved as `<folder>.xml` in the hero's folder of Paragon's own characters folder. It runs after
/// [`update_character_portrait`], which names and makes that folder, so the stats are read when the pictures are
/// written. The file is opened as the exe opens it, with no folder made for it (`fopen_s` at 0x004B53E0): where that
/// fails nothing is written. Whether it was asked for is answered for [`hero_stats_taken`], which takes the ask.
pub(super) fn hero_stats_xml(
    chargen: Res<crate::ui::gui::chargen_messages::CharGenState>,
    world: &World,
    install: Option<Res<Install>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    folder: Res<crate::save::savewrite::HeroFolder>,
) -> bool {
    if !chargen.hero_stats_due {
        return false;
    }
    // The tables name the stats' elements: a run without the install has no creation screen to end.
    let Some(install) = install else { return true };
    let players = paragon_assets::save::own_characters_dir();
    let data = crate::scripting::install_data::InstallData::new(&install.0, talks.as_deref());
    let folder = folder.0.as_deref().unwrap_or_default();
    let stats = paragon_core::gui::hero_stats::write_hero_stats_xml(rules::rules(world), Some(&data), &players, folder);
    let Some(stats) = stats else { return true };
    match std::fs::write(&stats.path, stats.file_bytes()) {
        Ok(()) => info!("hero stats: {}", stats.path.display()),
        Err(e) => warn!("hero stats: {}: {e}", stats.path.display()),
    }
    true
}

/// The hero stats' ask taken where [`hero_stats_xml`] answered it.
pub(super) fn hero_stats_taken(
    In(taken): In<bool>,
    mut chargen: ResMut<crate::ui::gui::chargen_messages::CharGenState>,
) {
    if taken {
        chargen.hero_stats_due = false;
    }
}
