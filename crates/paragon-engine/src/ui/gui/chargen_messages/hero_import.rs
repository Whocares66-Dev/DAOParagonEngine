use crate::conversation::dialogue::talks::Talks;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::sound_set_messages::refresh_paper_voice;
use paragon_core::gui::tree::Tree;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImportTarget {
    Slot { hero: usize, save: usize, refresh: bool },
    HeroNewest { hero: usize },
}

/// The import page's first two words, the hero's and the save's places in their lists (+4, +8).
fn hero_and_save(tokens: &[&str]) -> (usize, usize) {
    let mut n = tokens.iter().map(|t| t.parse::<usize>().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// Assign a fresh save folder identity for full hero imports, leaving `HeroFolder` untouched on appearance previews.
fn finalize_import_folder(
    world: &mut paragon_core::world::World,
    appearance_only: bool,
    preview_folder: &str,
) -> String {
    if appearance_only {
        return preview_folder.to_owned();
    }
    let name = world
        .get(world.hero())
        .and_then(|h| h.name.text.as_deref())
        .unwrap_or_default();
    // Clear the source folder (0x006D1A00) and reserve a name using the writer's collision check.
    // Publication of the folder itself stays with the first save.
    let own_chars = crate::save::capture::save_slots::own_characters_dir_in(world.ecs());
    let folder = crate::save::savewrite::new_hero_folder(&own_chars, name)();
    world
        .ecs_mut()
        .insert_resource(crate::save::savewrite::HeroFolder(Some(folder.clone())));
    folder
}

/// Read the selected file and give the imported character a fresh save folder identity when fully importing.
fn read_import_slot(
    load: &str,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    appearance_only: bool,
    preview_folder: &str,
) -> Option<String> {
    let save = crate::save::savegame::open_import_in(world.ecs(), load, !appearance_only)
        .map_err(|e| warn!("character creation: import: {e}"))
        .ok()?;
    if !crate::save::savegame::world_restore::import_hero(world, install, talks, &save, appearance_only) {
        return None;
    }
    Some(finalize_import_folder(world, appearance_only, preview_folder))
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
        |world, tree, target, appearance_only| {
            let hero = match target {
                ImportTarget::Slot { hero, .. } | ImportTarget::HeroNewest { hero } => hero,
            };
            let preview_folder = tree
                .saves
                .heroes
                .get(hero)
                .map_or_else(|| tree.saves.hero.clone(), |h| h.folder.clone());
            let list = paragon_data::save::catalog::save_listing(tree, world, install, talks);
            match target {
                ImportTarget::Slot { hero, save, refresh } => {
                    tree.saves.import_hero_from_save(hero, save, refresh, list, |entry| {
                        read_import_slot(&entry.load, world, install, talks, appearance_only, &preview_folder)
                    })
                }
                ImportTarget::HeroNewest { hero } => tree.saves.preview_hero_newest(hero, list, |load| {
                    read_import_slot(load, world, install, talks, appearance_only, &preview_folder)
                }),
            }
        },
    )
}

/// An import run, with the item warning its item lists' loads raise shown on the import page. The exe's loads write the
/// save and load proxy's ImportItemIssues themselves (`ItemLocation::LoadItemList` 0x007626C0 calling
/// `SaveLoadProxy::SetFlag_0x170` 0x006CBA90 at 0x00762880) after `ImportHeroFromSave` (0x006D1850) has cleared it at
/// its head (0x006D1863), so the page reads true once an imported item's template failed to load. Here the proxy is
/// the tree's, which the rules' loads do not reach: they leave their mark in the world
/// (`World::take_import_item_issues`), taken here once the import is over, whether it took or not. A mark left
/// before this import is no part of it, as the head's clear makes of the exe's flag.
fn import_with_item_issues(
    world: &mut paragon_core::world::World,
    tree: &mut Tree,
    import: impl FnOnce(&mut paragon_core::world::World, &mut Tree) -> bool,
) -> bool {
    world.take_import_item_issues();
    let imported = import(world, tree);
    if world.take_import_item_issues() {
        tree.saves.set_flag_0x170(true);
    }
    imported
}

fn update_hero_appearance(
    target: ImportTarget,
    refresh_word: i32,
    state: &mut super::CharGenState,
    tree: &mut Tree,
    world: &mut paragon_core::world::World,
    import_selected: impl FnOnce(&mut paragon_core::world::World, &mut Tree, ImportTarget, bool) -> bool,
) -> bool {
    use paragon_core::game_modes::chargen::gui_char_gen::UpdateHeroAppearanceStep;
    let update = paragon_core::game_modes::chargen::gui_char_gen::handle_message_update_hero_appearance_message(
        world,
        refresh_word,
        |w, refresh| {
            let resolved = match target {
                ImportTarget::Slot { hero, save, .. } => ImportTarget::Slot { hero, save, refresh },
                ImportTarget::HeroNewest { hero } => ImportTarget::HeroNewest { hero },
            };
            import_with_item_issues(w, tree, |w, tree| import_selected(w, tree, resolved, true))
        },
    );
    if update.handled {
        clear_appearance_editor(state, tree);
    }
    for step in update.steps {
        match step {
            UpdateHeroAppearanceStep::ClearCharGenCreature => tree.chargen_creature = None,
            UpdateHeroAppearanceStep::RefreshPaperdoll(_) => refresh_paper_voice(world, &mut state.paper_voice),
            UpdateHeroAppearanceStep::SetCharGenCreature(hero) => {
                state.creature = Some(hero);
            }
        }
    }
    update.handled
}

fn import_message_with(
    name: &str,
    tokens: &[&str],
    state: &mut super::CharGenState,
    tree: &mut Tree,
    world: &mut paragon_core::world::World,
    import_selected: impl FnOnce(&mut paragon_core::world::World, &mut Tree, ImportTarget, bool) -> bool,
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
                    import_with_item_issues(w, tree, |w, tree| {
                        import_selected(
                            w,
                            tree,
                            ImportTarget::Slot {
                                hero,
                                save,
                                refresh: true,
                            },
                            false,
                        )
                    })
                });
            if import.handled {
                clear_appearance_editor(state, tree);
            }
            for step in import.steps {
                match step {
                    ImportHeroStep::ClearCharGenCreature => tree.chargen_creature = None,
                    ImportHeroStep::RefreshPaperdoll(_) => refresh_paper_voice(world, &mut state.paper_voice),
                    ImportHeroStep::SetCharGenCreature(imported) => {
                        state.creature = Some(imported);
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
            let (hero, save) = hero_and_save(tokens);
            let refresh_word = tokens.get(2).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            update_hero_appearance(
                ImportTarget::Slot {
                    hero,
                    save,
                    refresh: refresh_word == 1,
                },
                refresh_word,
                state,
                tree,
                world,
                import_selected,
            )
        }
        // Console `gp_chargen.gfx` (`HeroImportScene`) sends `SaveLoad.HeroHighlighted <hero>` instead of
        // `GUICharGen.UpdateHeroAppearance <hero> 0 1`, and gates description text & A-confirm on
        // `SaveLoad.CanImportCharacter`. Preview directly via `HeroEntry::newest_load` without scanning every save.
        "SaveLoad.HeroHighlighted" if tree.front_end == 1 => {
            let handled = match tokens.first().and_then(|t| t.parse::<usize>().ok()) {
                Some(hero) if hero < tree.saves.heroes.len() => update_hero_appearance(
                    ImportTarget::HeroNewest { hero },
                    0,
                    state,
                    tree,
                    world,
                    import_selected,
                ),
                _ => false,
            };
            tree.saves.can_import_character = handled;
            true
        }
        // Console `gp_chargen.gfx` (`HeroImportScene` in Advanced save list) sends `SaveLoad.SaveHighlighted <save>`
        // instead of `GUICharGen.UpdateHeroAppearance <hero> <save> 0`.
        "SaveLoad.SaveHighlighted" if tree.front_end == 1 => {
            let hero = tree.saves.heroes.iter().position(|h| h.folder == tree.saves.hero);
            let handled = match (hero, tokens.first().and_then(|t| t.parse::<usize>().ok())) {
                (Some(hero), Some(save)) if save < tree.saves.files.len() => update_hero_appearance(
                    ImportTarget::Slot {
                        hero,
                        save,
                        refresh: false,
                    },
                    0,
                    state,
                    tree,
                    world,
                    import_selected,
                ),
                _ => false,
            };
            tree.saves.can_import_character = handled;
            true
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
                |world, _, _, _| {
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

/// When an import's item lists lose a named item in character creation, the import page's `SaveLoad.ImportItemIssues`
/// shall read true once the import is over, for a whole import and for the looks alone; an import that loses none shall
/// leave it as the import's head cleared it, and a loss before the import is not the import's.
/// [`ItemLocation::LoadItemList` 0x007626C0 raising `SaveLoadProxy::SetFlag_0x170` 0x006CBA90 at 0x00762880 in mode 11;
/// `SaveLoadProxy::ImportHeroFromSave` 0x006D1850 clearing it at 0x006D1863]
#[test]
fn an_import_that_loses_an_item_raises_the_import_pages_item_warning() {
    use paragon_core::game::items::saved::{Holding, SavedItem, restore_item};
    use paragon_core::game_modes::game_mode_controller::NoHost;
    use paragon_core::gui::GameMode;

    /// An item of a template no table holds put back into the hero's pack, as the import's load does it.
    fn lose_an_item(world: &mut paragon_core::world::World) {
        let hero = world.hero();
        let lost = SavedItem {
            resref: "gone_item".into(),
            stack: 1,
            ..SavedItem::default()
        };
        let made = restore_item(&mut paragon_core::game::Game::bare(world), hero, &lost, Holding::Pack);
        assert_eq!(made, None, "fixture: no template, no item");
    }

    for name in ["GUICharGen.UpdateHeroAppearance", "GUICharGen.ImportHero"] {
        for (case, lost_before, lost_within, warned) in [
            ("an item lost in the import", false, true, true),
            ("every item loaded", false, false, false),
            ("an item lost before the import", true, false, false),
        ] {
            let mut world = paragon_core::world::World::default();
            paragon_core::game::party::player::create_hero(&mut world, |_, _| true).unwrap();
            world.set_game_mode(GameMode::CharGen, false);
            world.update_game_mode(&mut NoHost);
            assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen, "fixture");
            let mut state = super::CharGenState::default();
            let mut tree = Tree::default();
            if lost_before {
                lose_an_item(&mut world);
            }
            let handled = import_message_with(
                name,
                &["0", "1", "0"],
                &mut state,
                &mut tree,
                &mut world,
                |world, _, _, _| {
                    if lost_within {
                        lose_an_item(world);
                    }
                    true
                },
            );
            assert!(handled, "{name}: {case}");
            assert_eq!(tree.saves.import_item_issues, warned, "{name}: {case}");
            assert!(!world.take_import_item_issues(), "{name}: {case}: the mark is taken");
        }
    }
}

#[test]
fn appearance_only_preview_leaves_hero_folder_untouched() {
    let mut world = paragon_core::world::World::default();
    let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).unwrap();
    if let Some(obj) = world.get_mut(hero) {
        obj.name.text = Some("Aeducan".into());
    }
    world
        .ecs_mut()
        .insert_resource(crate::save::savewrite::HeroFolder::default());

    let preview = finalize_import_folder(&mut world, true, "ExistingSaveHero");
    assert_eq!(preview, "ExistingSaveHero");
    assert_eq!(
        world.ecs().resource::<crate::save::savewrite::HeroFolder>().0,
        None,
        "appearance-only preview must not reserve a HeroFolder"
    );

    let full = finalize_import_folder(&mut world, false, "ExistingSaveHero");
    assert!(!full.is_empty());
    assert_eq!(
        world
            .ecs()
            .resource::<crate::save::savewrite::HeroFolder>()
            .0
            .as_deref(),
        Some(full.as_str())
    );
}

#[test]
fn console_hero_and_save_highlighted_preview_appearance_and_update_can_import() {
    use paragon_core::gui::tree::{HeroEntry, SaveEntry};

    let mut world = paragon_core::world::World::default();
    paragon_core::game::party::player::create_hero(&mut world, |_, _| true).unwrap();
    let mut state = super::CharGenState::default();
    let mut tree = Tree {
        front_end: 1,
        ..Tree::default()
    };

    // Empty import list disables CanImportCharacter.
    paragon_data::save::catalog::heroes_for_import(&mut tree, Vec::new());
    assert_eq!(tree.get("SaveLoad.CanImportCharacter").as_deref(), Some("0"));

    // Non-empty import list enables CanImportCharacter.
    paragon_data::save::catalog::heroes_for_import(
        &mut tree,
        vec![
            HeroEntry {
                name: "Aedan".into(),
                folder: "Aedan".into(),
                ..HeroEntry::default()
            },
            HeroEntry {
                name: "Lyna".into(),
                folder: "Lyna".into(),
                ..HeroEntry::default()
            },
        ],
    );
    assert_eq!(tree.get("SaveLoad.CanImportCharacter").as_deref(), Some("1"));

    // Highlighting hero 1 previews via HeroNewest without rescanning all save slots.
    let mut seen = None;
    let handled = import_message_with(
        "SaveLoad.HeroHighlighted",
        &["1"],
        &mut state,
        &mut tree,
        &mut world,
        |_, tree, target, appearance_only| {
            seen = Some((target, appearance_only));
            tree.saves.hero = tree.saves.heroes[1].folder.clone();
            tree.saves.files = vec![SaveEntry::default(), SaveEntry::default()];
            true
        },
    );
    assert!(handled);
    assert_eq!(seen, Some((ImportTarget::HeroNewest { hero: 1 }, true)));
    assert_eq!(tree.get("SaveLoad.CanImportCharacter").as_deref(), Some("1"));

    // Highlighting save 1 in Advanced mode previews (hero=1, save=1, refresh=false, appearance_only=true).
    seen = None;
    let handled = import_message_with(
        "SaveLoad.SaveHighlighted",
        &["1"],
        &mut state,
        &mut tree,
        &mut world,
        |_, _, target, appearance_only| {
            seen = Some((target, appearance_only));
            true
        },
    );
    assert!(handled);
    assert_eq!(
        seen,
        Some((
            ImportTarget::Slot {
                hero: 1,
                save: 1,
                refresh: false,
            },
            true
        ))
    );
    assert_eq!(tree.get("SaveLoad.CanImportCharacter").as_deref(), Some("1"));

    // Out-of-range highlight clears CanImportCharacter without panicking.
    let handled = import_message_with(
        "SaveLoad.HeroHighlighted",
        &["99"],
        &mut state,
        &mut tree,
        &mut world,
        |_, _, _, _| panic!("out-of-range hero must not invoke import"),
    );
    assert!(handled);
    assert_eq!(tree.get("SaveLoad.CanImportCharacter").as_deref(), Some("0"));

    // Outside CharGen, highlight messages are ignored.
    tree.front_end = 0;
    assert!(!import_message_with(
        "SaveLoad.HeroHighlighted",
        &["0"],
        &mut state,
        &mut tree,
        &mut world,
        |_, _, _, _| true,
    ));
}
