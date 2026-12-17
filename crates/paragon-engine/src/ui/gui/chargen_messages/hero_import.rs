use crate::conversation::dialogue::talks::Talks;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::sound_set_messages::refresh_paper_voice;
use paragon_core::gui::tree::{SaveEntry, Tree};

/// The import page's first two words, the hero's and the save's places in their lists (+4, +8).
fn hero_and_save(tokens: &[&str]) -> (usize, usize) {
    let mut n = tokens.iter().map(|t| t.parse::<usize>().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// Read the selected file and give the imported character a fresh save folder identity.
fn read_import_slot(
    entry: &SaveEntry,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    appearance_only: bool,
) -> Option<String> {
    let save = crate::save::savegame::open(&entry.load)
        .map_err(|e| warn!("character creation: import: {e}"))
        .ok()?
        .save;
    if !crate::save::savegame::world_restore::import_hero(world, install, talks, &save, appearance_only) {
        return None;
    }
    let name = world
        .get(world.hero())
        .and_then(|h| h.name.text.as_deref())
        .unwrap_or_default();
    // Clear the source folder (0x006D1A00) and reserve a name using the writer's collision check.
    // Publication of the folder itself stays with the first save.
    let folder = crate::save::savewrite::new_hero_folder(&paragon_assets::save::own_characters_dir(), name)();
    world
        .ecs_mut()
        .insert_resource(crate::save::savewrite::HeroFolder(Some(folder.clone())));
    Some(folder)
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
    import_message_with(
        name,
        tokens,
        state,
        tree,
        world,
        |world, tree, hero, save, refresh, appearance_only| {
            let list = paragon_data::save::catalog::save_listing(tree, world, install, talks);
            tree.saves.import_hero_from_save(hero, save, refresh, list, |entry| {
                read_import_slot(entry, world, install, talks, appearance_only)
            })
        },
    )
}

fn import_message_with(
    name: &str,
    tokens: &[&str],
    state: &mut super::CharGenState,
    tree: &mut Tree,
    world: &mut paragon_core::world::World,
    import_selected: impl FnOnce(&mut paragon_core::world::World, &mut Tree, usize, usize, bool, bool) -> bool,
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
                    import_selected(w, tree, hero, save, true, false)
                });
            if import.handled {
                clear_appearance_editor(state, tree);
            }
            for step in import.steps {
                match step {
                    ImportHeroStep::ClearCharGenCreature => tree.chargen_creature = None,
                    ImportHeroStep::RefreshPaperdoll(_) => refresh_paper_voice(world, &mut state.paper_voice),
                    ImportHeroStep::SetCharGenCreature(imported) => {
                        info!("character creation: the hero imported from save {save} of hero {hero} ({imported})");
                    }
                }
            }
            import.handled
        }
        // `UpdateHeroAppearance <hero> <save> <refresh>` (HeroImportScene.as), as a hero or a save is picked
        // (0x00738550, core's `handle_message_update_hero_appearance_message`): the looks alone. The paperdoll's
        // refresh keeps the preset. As for a full import, the new paper creature copies the hero's
        // current voice (0x007C0BF0). A failed import leaves the existing preview alone.
        "GUICharGen.UpdateHeroAppearance" => {
            use paragon_core::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
            let (hero, save) = hero_and_save(tokens);
            let refresh_word = tokens.get(2).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            let update = paragon_core::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message(
                world,
                refresh_word,
                |w, refresh| import_selected(w, tree, hero, save, refresh, true),
            );
            if update.handled {
                clear_appearance_editor(state, tree);
            }
            for step in update.steps {
                match step {
                    UpdateHeroAppearanceStep::ClearCharGenCreature => tree.chargen_creature = None,
                    UpdateHeroAppearanceStep::RefreshPaperdoll(_) => refresh_paper_voice(world, &mut state.paper_voice),
                    UpdateHeroAppearanceStep::SetCharGenCreature(_) => {}
                }
            }
            update.handled
        }

        _ => false,
    }
}

#[test]
fn only_successful_imports_replace_the_voice_being_auditioned() {
    use paragon_core::game_modes::chargen::sound_set_messages::{
        handle_message_set_sound_set, handle_message_test_sound_set,
    };
    use paragon_core::gui::sound::SoundRequest;
    use paragon_core::world::creature::set_sound_set::set_sound_set;

    for name in ["GUICharGen.UpdateHeroAppearance", "GUICharGen.ImportHero"] {
        let mut world = paragon_core::world::World::default();
        let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).unwrap();
        let mut state = super::CharGenState::default();
        let mut tree = Tree::default();
        assert!(handle_message_set_sound_set(
            &mut world,
            true,
            Some(&mut state.paper_voice),
            "preview"
        ));
        for success in [false, true] {
            let handled = import_message_with(
                name,
                &["0", "1", "0"],
                &mut state,
                &mut tree,
                &mut world,
                |world, _, _, _, _, _| {
                    if success {
                        set_sound_set(world, hero, "imported", true);
                    }
                    success
                },
            );
            assert_eq!(handled, success, "{name}");
            world.forget_told::<SoundRequest>();
            assert!(handle_message_test_sound_set(
                &mut world,
                true,
                Some(&state.paper_voice),
                7
            ));
            let expected = if success { "imported" } else { "preview" };
            assert!(
                matches!(world.told::<SoundRequest>().as_slice(), [SoundRequest::SoundSet { set, .. }] if set == expected),
                "{name}"
            );
        }
    }
}
