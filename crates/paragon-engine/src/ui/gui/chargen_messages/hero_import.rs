use crate::conversation::dialogue::talks::Talks;
use bevy::prelude::*;
use paragon_core::gui::tree::{Member, Tree};

/// The import page's first two words, the hero's and the save's places in their lists (+4, +8).
fn hero_and_save(tokens: &[&str]) -> (usize, usize) {
    let mut n = tokens.iter().map(|t| t.parse::<usize>().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// What `SaveLoadProxy::ImportHeroFromSave` (0x006D1850) is asked: the hero's and the save's places in their lists,
/// whether the saves are listed again first, and whether the looks alone are taken.
#[derive(Clone, Copy)]
struct HeroImport {
    hero: usize,
    save: usize,
    refresh: bool,
    appearance_only: bool,
}

/// `SaveLoadProxy::ImportHeroFromSave` (0x006D1850, core's `SaveView::import_hero_from_save`) with the host's save
/// reading: the saves listed again with the hero's class where `refresh`, then the save opened and its hero put on
/// creation's hero, the looks alone where `appearance_only`. True where the hero was imported.
fn import_hero_from_save(
    saves: &mut paragon_core::gui::views::SaveView,
    members: &[Member],
    party_hero: u32,
    world: &mut paragon_core::world::World,
    asked: HeroImport,
    install: &paragon_assets::Index,
    talks: &Talks,
) -> bool {
    let HeroImport {
        hero,
        save,
        refresh,
        appearance_only,
    } = asked;
    let class_id = members
        .iter()
        .find(|m| m.id == party_hero)
        .and_then(|m| m.attributes.get(&paragon_core::game::abilities::gate::CURRENT_CLASS))
        .map_or(0, |a| a.1 as i32);
    let play_time = world.play_time();
    saves.import_hero_from_save(
        hero,
        save,
        refresh,
        |saves| crate::ui::saves::list_saves(saves, class_id, play_time, install, talks),
        |entry| {
            let save = crate::save::savegame::open(&entry.load)
                .map_err(|e| warn!("character creation: import: {e}"))
                .ok()?
                .save;
            crate::save::savegame::world_restore::import_hero(world, install, talks, &save, appearance_only).then(
                || {
                    let name = world
                        .get(world.hero())
                        .and_then(|h| h.name.text.as_deref())
                        .unwrap_or_default();
                    // The save's folder name emptied (0x006D1A00), `CreateCharacterFolder` (0x00645FC0, the call at
                    // 0x006D1A11) names an unused one (`MakeNewHeroFolderName` 0x00645A60, 0x00645FFC): the one the
                    // save writer gives the hero's first save, which makes the folder itself (savewrite.rs).
                    let folder = crate::save::savewrite::make_new_hero_folder_name(
                        &paragon_assets::save::own_characters_dir(),
                        name,
                    );
                    world
                        .ecs_mut()
                        .insert_resource(crate::save::savewrite::HeroFolder(Some(folder.clone())));
                    folder
                },
            )
        },
    )
}

fn clear_appearance_editor(state: &mut super::CharGenState, tree: &mut Tree) {
    tree.appearance = Default::default();
    tree.written
        .retain(|path, _| !path.starts_with("GUICharGen.AppearanceSliders."));
    state.sliders_for = None;
    state.head_made = None;
    state.preset.clear();
    state.loaded.clear();
    state.last_head_error = None;
}

pub(super) fn import_message(
    name: &str,
    tokens: &[&str],
    state: &mut super::CharGenState,
    tree: &mut Tree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
) -> bool {
    match name {
        // `ImportHero <hero> <save>` (HeroImportScene.as), as the import page is left with Import (0x007386B0, core's
        // `handle_message_import_hero_message`): the whole hero, the saves listed again. Creation's screen always has
        // its paperdoll, whose refresh keeps the preset (the figure follows the hero's looks, stage.rs);
        // `CharGenCreature` is republished from the world's hero each frame (`chargen_creature` above). A failed import
        // is unhandled.
        "GUICharGen.ImportHero" => {
            use paragon_core::game_modes::chargen::gui_char_gen::ImportHeroStep;
            let (hero, save) = hero_and_save(tokens);
            let import =
                paragon_core::game_modes::chargen::gui_char_gen::handle_message_import_hero_message(world, true, |w| {
                    let (saves, members, party_hero) = (&mut tree.saves, &tree.members, tree.hero);
                    let asked = HeroImport {
                        hero,
                        save,
                        refresh: true,
                        appearance_only: false,
                    };
                    import_hero_from_save(saves, members, party_hero, w, asked, install, talks)
                });
            if import.handled {
                clear_appearance_editor(state, tree);
            }
            for step in import.steps {
                match step {
                    ImportHeroStep::ClearCharGenCreature => tree.chargen_creature = None,
                    ImportHeroStep::RefreshPaperdoll(_) => {}
                    ImportHeroStep::SetCharGenCreature(imported) => {
                        info!("character creation: the hero imported from save {save} of hero {hero} ({imported})");
                    }
                }
            }
            import.handled
        }
        // `UpdateHeroAppearance <hero> <save> <refresh>` (HeroImportScene.as), as a hero or a save is picked
        // (0x00738550, core's `handle_message_update_hero_appearance_message`): the looks alone. The paperdoll's
        // refresh keeps the preset (the figure follows the hero's looks, stage.rs), and `CharGenCreature` is
        // republished from the world's hero each frame (`chargen_creature` above), so those two steps have nothing to
        // do here. A failed import is unhandled.
        "GUICharGen.UpdateHeroAppearance" => {
            use paragon_core::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
            let (hero, save) = hero_and_save(tokens);
            let refresh_word = tokens.get(2).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            let update = paragon_core::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message(
                world,
                refresh_word,
                |w, refresh| {
                    let (saves, members, party_hero) = (&mut tree.saves, &tree.members, tree.hero);
                    let asked = HeroImport {
                        hero,
                        save,
                        refresh,
                        appearance_only: true,
                    };
                    import_hero_from_save(saves, members, party_hero, w, asked, install, talks)
                },
            );
            if update.handled {
                clear_appearance_editor(state, tree);
            }
            for step in update.steps {
                match step {
                    UpdateHeroAppearanceStep::ClearCharGenCreature => tree.chargen_creature = None,
                    UpdateHeroAppearanceStep::RefreshPaperdoll(_) | UpdateHeroAppearanceStep::SetCharGenCreature(_) => {
                    }
                }
            }
            update.handled
        }

        _ => false,
    }
}
