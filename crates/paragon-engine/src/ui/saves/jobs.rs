//! Save screen messages and execution of deferred save, load, and delete jobs.

use super::catalog::{Choose, handle_message_refresh_heroes_for_import_message, last_played, party_listing, refresh};
use super::into_game;
use super::screens::close_screens;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::gui::panels::saves::stem;
use paragon_data::save::catalog::{heroes, loadable, save_listing};

/// What a save or a load is asked to do; the exclusive system takes it, for both need the whole world.
#[derive(Resource, Default)]
pub struct SaveJob {
    load: Option<String>,
    /// The `SaveGameMessage`'s slot, the proxy's open slot (+0x6C) and the description, for a manual save.
    save: Option<(i32, i32, String)>,
    /// An own save, by its load name (`own:<hero>/<slot>`).
    delete: Option<String>,
    /// An own character's folder name to delete under `own_characters_dir()`.
    delete_hero: Option<String>,
    /// The "Click" a `LoadGameMessage` plays (0x006D1E60), once the gate let it through.
    click: bool,
}

impl SaveJob {
    fn is_pending(&self) -> bool {
        self.click || self.load.is_some() || self.save.is_some() || self.delete.is_some() || self.delete_hero.is_some()
    }
}

/// The save screens' messages. True where it was one.
/// `SaveLoad.SetSaveLoadMode` is the handler 0x006D1C40, which calls SetMode.
pub fn message(
    message: &str,
    tree: &crate::ui::gui::SharedTree,
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    job: &mut SaveJob,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let mut numbers = args.split_whitespace().filter_map(|a| a.parse::<i32>().ok());
    let n = [numbers.next(), numbers.next()];
    match name {
        // 1 saves, 2 loads (the load screen keeps a character chosen; a save is of the one played).
        // `SaveLoadProxy::HandleMessage_SetSaveLoadModeMessage` 0x006D1C40 sets the mode (SetMode).
        "SaveLoad.SetSaveLoadMode" => {
            let mode = n[0].unwrap_or(0);
            // SetMode (0x006D1A50, `SaveView::set_mode`): modes 1 and 2 choose the hero and list again, mode 0 empties
            // the list, another does nothing.
            let mut t = tree.lock();
            let (hero, list) = party_listing(&t, world, install, talks);
            return t.saves.handle_message_set_save_load_mode_message(mode, hero, list);
        }
        "SaveLoad.RefreshHeroes" => {
            let heroes = heroes(install, talks, None);
            return tree.lock().handle_message_refresh_heroes_message(heroes);
        }
        "SaveLoad.RefreshHeroesForImport" => {
            handle_message_refresh_heroes_for_import_message(tree, world, install, talks);
        }
        // The Saving scene's frame 12 (savescreen.gfx): the proxy's wait starts again (0x006CB370; saving.rs).
        "SaveLoad.SaveKeyFrame" => tree.lock().saving_key_frame = true,
        // 0x006D1790: the hero chosen, then its saves listed again (the hero list is not made again).
        "SaveLoad.SelectHero" => {
            let mut t = tree.lock();
            let list = save_listing(&t, world, install, talks);
            return t.handle_message_select_hero_message(message, |t| list(&mut t.saves));
        }
        // `<slot> <kind>`: the save the entry stands for, as `HandleMessage_LoadGameMessage` (0x006D1E60) takes it:
        // nothing while the controller's gate is shut or outside the kind's slots, the click otherwise, the hero chosen
        // again unless the mode is the load screen's, and kind 2 with slot -1 the proxy's Resume. The quickload key
        // (keymap.rs's QuickLoad, F9) sends `LoadGameMessage -1 2` to the same handler (0x006D1E60): behind the gate
        // and with the click like any load, and kind 2 with slot -1 is the proxy's Resume (0x006D1EF6 not taken, the
        // call to `HandleMessage_ResumeGameMessage` 0x006D15E0), the latest save, not the quicksave slot.
        "SaveLoad.LoadGame" | "LoadGameMessage" => {
            let (slot, kind) = (n[0].unwrap_or(-1), n[1].unwrap_or(0));
            let mode = tree.lock().saves.mode;
            let ask = paragon_core::save::ask::load_game_message(world, mode, slot, kind);
            job.click |= ask.click;
            if ask.choose_hero {
                let mut t = tree.lock();
                let (hero, list) = party_listing(&t, world, install, talks);
                t.saves.choose_hero_and_refresh_saves(hero, list);
            }
            match ask.ask {
                paragon_core::save::ask::LoadGameAsk::Nothing => return true,
                paragon_core::save::ask::LoadGameAsk::Resume => {
                    return self::message("SaveLoad.ResumeGame", tree, world, install, talks, job);
                }
                paragon_core::save::ask::LoadGameAsk::Slot { .. } => {}
            }
            let matches: Vec<String> = tree
                .lock()
                .saves
                .files
                .iter()
                .filter(|e| e.slot == slot && e.kind == kind)
                .map(|e| e.load.clone())
                .collect();
            match matches.as_slice() {
                [single] => job.load = Some(single.clone()),
                [] => warn!("save screen: no save at slot {slot} kind {kind}"),
                many => warn!(
                    "save screen: refusing ambiguous load at slot {slot} kind {kind} ({} candidates: {many:?})",
                    many.len()
                ),
            }
        }
        // `<slot>`: -1 a new one, which takes the open slot; the name is what the movie wrote to `SaveLoad.SaveName`.
        // The handler's rules (0x006D1C60) are `saving::ask`'s.
        "SaveLoad.SaveGame" => {
            let slot = n[0].unwrap_or(-1);
            let t = tree.lock();
            let text = t
                .written
                .get(paragon_core::gui::tree::Tree::SAVE_NAME)
                .cloned()
                .unwrap_or_default();
            job.save = Some((slot, t.saves.open_slot, text));
        }
        "SaveLoad.DeleteSaveGame" => {
            let (slot, kind) = (n[0].unwrap_or(-1), n[1].unwrap_or(0));
            let matches: Vec<String> = tree
                .lock()
                .saves
                .files
                .iter()
                .filter(|e| e.own && e.slot == slot && e.kind == kind && slot > 0)
                .map(|e| e.load.clone())
                .collect();
            match matches.as_slice() {
                [single] => job.delete = Some(single.clone()),
                [] => warn!("save screen: the original game's saves are not deleted (slot {slot} kind {kind})"),
                many => warn!(
                    "save screen: refusing ambiguous delete at slot {slot} kind {kind} ({} candidates: {many:?})",
                    many.len()
                ),
            }
        }
        "SaveLoad.DeleteHero" => {
            let folder = n[0]
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| tree.lock().saves.heroes.get(i).map(|h| h.folder.clone()));
            if let Some(folder) = folder {
                job.delete_hero = Some(folder);
            } else {
                warn!("save screen: no hero at index {:?}", n[0]);
            }
        }
        // The start menu's Resume and the death screen's Load last save (ResumeGame, 0x006D15E0; DAOLib SAVES.md:247):
        // the rule is `paragon_core::save::ask::resume_game`, given here the party's hero, the install's listing of the
        // chosen hero's saves (`RefreshSaves` 0x006D1160), the last game played and the file test.
        "SaveLoad.ResumeGame" => {
            let mut t = tree.lock();
            let (hero, list) = party_listing(&t, world, install, talks);
            let load = paragon_core::save::ask::resume_game(
                world,
                &mut t.saves,
                hero,
                list,
                last_played,
                loadable, // CanOpenForRead 0x006CB910
            );
            if let Some(load) = load {
                info!("resume: {load}");
                job.load = Some(load); // LoadGameFromFile, CALL 0x005DA7B0 at 0x006D1679
            } else {
                warn!("resume: nothing to load");
            }
        }
        _ => return false,
    }
    true
}

/// A save or load asked for, done. A load lets the screens go and loads (`savegame::load_game`); a save lets the
/// screens go and is asked of the loading mode (saving.rs), which writes Paragon's own (capture.rs) with its sidecar
/// and the picture taken when the menu opened. The load is `LoadGameFromSlot` (0x005DA500), which the LoadGameMessage's
/// handler (`SaveLoadProxy::HandleMessage_LoadGameMessage` 0x006D1E60) calls at 0x006D1FCE with the hero's save folder,
/// the slot and the kind the message gave (the save `job.load` names); the load's own unload of the module
/// (`GameModeLoading::UpdateGameLoad` 0x006C76F0 calls `UnloadModule` at 0x006C78CB) is the world made again in
/// `load_opened`.
pub fn run_jobs(
    tree: Res<crate::ui::gui::SharedTree>,
    mut job: ResMut<SaveJob>,
    sounds: Option<Res<crate::audio::gamesound::InterfaceSounds>>,
    mut commands: Commands,
) {
    let back = std::mem::take(&mut tree.lock().to_start_menu);
    let pending = if job.is_pending() {
        std::mem::take(&mut *job)
    } else {
        SaveJob::default()
    };
    if !back && !pending.is_pending() {
        return;
    }
    if pending.click
        && let Some(sounds) = sounds
    {
        // PlayGUISound(0x45, "Click"), 0x006D1E60.
        sounds.push(paragon_core::save::ask::LOAD_CLICK, "Click");
    }
    if back
        || pending.delete.is_some()
        || pending.delete_hero.is_some()
        || pending.save.is_some()
        || pending.load.is_some()
    {
        commands.queue(move |world: &mut World| {
            run_world_jobs(world, back, pending);
        });
    }
}

/// Full-world transitions and catalog refreshes requested by [`run_jobs`].
fn run_world_jobs(world: &mut World, back: bool, job: SaveJob) {
    if back {
        // `ExitToStartMenuMessage`'s handlers call `ReturnToStartMenu` (0x005DD310) and nothing else: the pregame mode
        // it files unloads the game through FrameHost::pregame_unload after the old mode has left.
        rules::rules_mut(world).return_to_start_menu(false);
    }
    if let Some(load) = job.delete {
        delete_own_slot(&load);
        refresh_world(world);
    }
    if let Some(folder) = job.delete_hero {
        delete_own_hero(&folder);
        refresh_world(world);
    }
    if let Some((slot, open, text)) = job.save {
        // A save with no name of its own lists as its area (`list_name`).
        // `SaveLoadProxy::HandleMessage(SaveGameMessage)` (0x006D1C60) leaves the save screen open when refused.
        let manual = paragon_core::save::ask::SaveKind::Manual.number();
        if crate::save::saving::ask(world, manual, slot, open, stem, text) {
            close_screens(world);
        }
    }
    if let Some(name) = job.load {
        let sync = crate::settings::Settings::in_world(world).load_sync;
        let has_load_screen = world.contains_resource::<crate::ui::loadscreen::LoadScreen>();
        if !sync && has_load_screen {
            close_screens(world);
            // Defer `.das` parsing into `ActiveLoad` (`LoadStep::OpenSave`) on `ComputeTaskPool` so the
            // loading screen opens immediately without stalling the main thread.
            crate::save::savegame::loading::request_load_by_name(world, name.clone());
            info!("save screen: queued async load for {name}");
        } else {
            // `LoadGameFromSlot` (0x005DA500): a save that cannot be read shows the box (strref 0x5B697) over the
            // still-open Load screen and nothing is loaded; a module that fails to load asks for its own box
            // (`LoadModule` 0x005D95C0, `load_opened`). Only a validated load closes the screens via `into_game`.
            let loaded = match crate::save::savegame::open(&name) {
                Ok(loaded) => crate::save::savegame::loading::load_opened(world, loaded),
                Err(e) => {
                    let talks = world.resource::<Talks>().clone();
                    world
                        .resource_mut::<paragon_core::gui::Interface>()
                        .load_game_from_slot_unreadable(|id| talks.string(id));
                    Err(e)
                }
            };
            match loaded {
                Ok(area) => {
                    into_game(world);
                    // No SetMode(0) here: the handler's call at 0x006D1FDB is behind `TEST AL, AL` / `JZ` (0x006D1FD3) on
                    // `LoadGameFromSlot`'s answer, and that function answers 0 on every path (`XOR AL, AL` at 0x005DA784,
                    // its one exit): the proxy's mode and save list are left to the screen's close (`GUISaveLoad::Close`).
                    info!("loaded {name} at {area}");
                }
                Err(e) => error!("save screen: loading {name}: {e}"),
            }
        }
    }
}

/// An own save of the original's format deleted: its slot's folder, with its `.das.met` and picture, and only ever one
/// inside Paragon's own characters folder. Also removes a stale `last_played` entry pointing at the deleted slot.
fn delete_own_slot(load: &str) {
    let own_chars = paragon_assets::save::own_characters_dir();
    let last_played = crate::save::capture::save_slots::last_played_file();
    delete_own_slot_in(&own_chars, &last_played, load);
}

fn delete_own_slot_in(own_chars: &std::path::Path, last_played: &std::path::Path, load: &str) -> bool {
    let Some(rest) = load.strip_prefix("own:") else {
        warn!("save screen: refusing to delete non-own save slot {load:?}");
        return false;
    };
    let Some((character, slot)) = rest.split_once(['/', '\\']) else {
        warn!("save screen: refusing to delete invalid save slot {load:?}");
        return false;
    };
    if !paragon_assets::save::is_single_normal_component(character)
        || !paragon_assets::save::is_single_normal_component(slot)
    {
        warn!("save screen: refusing to delete invalid save slot {load:?}");
        return false;
    }
    let folder = paragon_assets::save::slot_folder(own_chars, character, slot);
    if paragon_assets::save::slot_file(&folder).is_none() {
        return false;
    }
    if let Err(e) = std::fs::remove_dir_all(&folder) {
        warn!("save screen: {}: {e}", folder.display());
        return false;
    }
    if let Ok(recorded) = std::fs::read_to_string(last_played) {
        let expected = format!("own:{character}/{slot}");
        let normalized = recorded.trim().replace('\\', "/");
        if normalized.eq_ignore_ascii_case(&expected) {
            let _ = std::fs::remove_file(last_played);
        }
    }
    true
}

/// An own character's folder deleted under Paragon's own characters directory; vanilla profile characters
/// are left untouched. Also removes a stale `last_played` entry pointing at the deleted character.
fn delete_own_hero(folder: &str) {
    let own_chars = paragon_assets::save::own_characters_dir();
    let last_played = crate::save::capture::save_slots::last_played_file();
    delete_own_hero_in(&own_chars, &last_played, folder);
}

fn delete_own_hero_in(own_chars: &std::path::Path, last_played: &std::path::Path, folder: &str) -> bool {
    if !paragon_assets::save::is_single_normal_component(folder) {
        warn!("save screen: refusing to delete invalid character folder {folder:?}");
        return false;
    }
    let target = own_chars.join(folder);
    if !target.is_dir() {
        warn!("save screen: the profile's characters are not deleted ({folder})");
        return false;
    }
    if let Err(e) = std::fs::remove_dir_all(&target) {
        warn!("save screen: {}: {e}", target.display());
        return false;
    }
    if let Ok(recorded) = std::fs::read_to_string(last_played) {
        let prefix = format!("own:{folder}/");
        let recorded = recorded.trim();
        if recorded
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(&prefix))
        {
            let _ = std::fs::remove_file(last_played);
        }
    }
    true
}

fn refresh_world(world: &World) {
    let tree = world.resource::<crate::ui::gui::SharedTree>();
    let install = world.resource::<crate::world::level::Install>();
    let talks = world.resource::<Talks>();
    refresh(tree, rules::rules(world), &install.0, talks, Choose::Keep); // DeleteSaveGame's CALL 0x006D174B
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::gamesound::InterfaceSounds;
    use crate::ui::gui::SharedTree;

    fn unique_test_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("paragon_delete_hero_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn idle_run_jobs_leaves_save_job_clean_and_handles_click_directly() {
        let mut app = App::new();
        app.init_resource::<SharedTree>()
            .init_resource::<SaveJob>()
            .init_resource::<InterfaceSounds>()
            .add_systems(Last, run_jobs);

        app.world_mut().clear_trackers();
        app.world_mut().run_schedule(Last);
        assert!(
            !app.world().resource_ref::<SaveJob>().is_changed(),
            "idle run_jobs should not mark SaveJob changed"
        );

        app.world_mut().resource_mut::<SaveJob>().click = true;
        app.world_mut().run_schedule(Last);
        assert!(!app.world().resource::<SaveJob>().is_pending());
    }

    #[test]
    fn delete_own_hero_removes_folder_and_clears_matching_last_played() {
        let root = unique_test_dir("matching");
        let own_chars = root.join("Characters");
        let hero_dir = own_chars.join("TempHero").join("Saves").join("Slot_1");
        std::fs::create_dir_all(&hero_dir).unwrap();
        std::fs::write(hero_dir.join("savegame.das"), b"DAS").unwrap();
        let last_played = root.join("last_played");
        std::fs::write(&last_played, "own:TempHero/Slot_1\n").unwrap();

        assert!(delete_own_hero_in(&own_chars, &last_played, "TempHero"));
        assert!(!own_chars.join("TempHero").exists());
        assert!(!last_played.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_own_hero_keeps_unrelated_last_played_and_rejects_traversal() {
        let root = unique_test_dir("safety");
        let own_chars = root.join("Characters");
        let victim = root.join("Outside");
        std::fs::create_dir_all(&own_chars).unwrap();
        std::fs::create_dir_all(&victim).unwrap();
        let last_played = root.join("last_played");
        std::fs::write(&last_played, "own:OtherHero/Slot_1").unwrap();

        for bad in ["", ".", "..", "../Outside", "a/b", "MissingVanillaHero"] {
            assert!(
                !delete_own_hero_in(&own_chars, &last_played, bad),
                "should reject {bad:?}"
            );
        }
        assert!(victim.is_dir());
        assert!(last_played.is_file());

        let hero_dir = own_chars.join("DeleteMe");
        std::fs::create_dir_all(&hero_dir).unwrap();
        assert!(delete_own_hero_in(&own_chars, &last_played, "DeleteMe"));
        assert!(!hero_dir.exists());
        assert_eq!(std::fs::read_to_string(&last_played).unwrap(), "own:OtherHero/Slot_1");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_own_slot_rejects_traversal_and_clears_matching_last_played() {
        let root = unique_test_dir("slot_safety");
        let own_chars = root.join("Characters");
        let outside = root.join("Outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("savegame.das"), b"OUTSIDE").unwrap();

        let slot1 = own_chars.join("Hero").join("Saves").join("Slot_1");
        let slot2 = own_chars.join("Hero").join("Saves").join("Slot_2");
        std::fs::create_dir_all(&slot1).unwrap();
        std::fs::create_dir_all(&slot2).unwrap();
        std::fs::write(slot1.join("savegame.das"), b"DAS1").unwrap();
        std::fs::write(slot2.join("savegame.das"), b"DAS2").unwrap();

        let last_played = root.join("last_played");
        std::fs::write(&last_played, "own:Hero/Slot_1\n").unwrap();

        for bad in [
            "Hero/Slot_1",
            "own:Hero/../../../Outside",
            "own:../Slot_1",
            "own:Hero/..",
            "own:Hero/Slot_1/extra",
            "own:Hero/",
        ] {
            assert!(
                !delete_own_slot_in(&own_chars, &last_played, bad),
                "should reject {bad:?}"
            );
        }
        assert!(outside.is_dir(), "outside directory must stay untouched");

        // Deleting an unrelated slot preserves last_played.
        assert!(delete_own_slot_in(&own_chars, &last_played, "own:Hero/Slot_2"));
        assert!(!slot2.exists());
        assert_eq!(std::fs::read_to_string(&last_played).unwrap(), "own:Hero/Slot_1\n");

        // Deleting the slot recorded in last_played removes the stale file.
        assert!(delete_own_slot_in(&own_chars, &last_played, "own:Hero/Slot_1"));
        assert!(!slot1.exists());
        assert!(!last_played.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_own_hero_handles_non_ascii_last_played_without_panicking() {
        let root = unique_test_dir("non_ascii_last_played");
        let own_chars = root.join("Characters");
        let ascii_hero = own_chars.join("A");
        let utf8_hero = own_chars.join("Éléonore");
        std::fs::create_dir_all(&ascii_hero).unwrap();
        std::fs::create_dir_all(&utf8_hero).unwrap();

        let last_played = root.join("last_played");
        // "own:Éléonore/Slot_1": byte 4..6 is 'É', so `prefix = "own:A/"` has byte len 6 and
        // `prefix = "own:AB/"` has byte len 7 (mid-codepoint if `'é'` sits at 6..8).
        std::fs::write(&last_played, "own:Éé/Slot_1\n").unwrap();

        let mid_hero = own_chars.join("AB");
        std::fs::create_dir_all(&mid_hero).unwrap();
        assert!(delete_own_hero_in(&own_chars, &last_played, "AB"));
        assert!(!mid_hero.exists());
        assert_eq!(std::fs::read_to_string(&last_played).unwrap(), "own:Éé/Slot_1\n");

        std::fs::write(&last_played, "own:Éléonore/Slot_1\n").unwrap();
        assert!(delete_own_hero_in(&own_chars, &last_played, "A"));
        assert!(!ascii_hero.exists());
        assert_eq!(std::fs::read_to_string(&last_played).unwrap(), "own:Éléonore/Slot_1\n");

        assert!(delete_own_hero_in(&own_chars, &last_played, "Éléonore"));
        assert!(!utf8_hero.exists());
        assert!(!last_played.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_game_message_selects_original_profile_saves_and_rejects_ambiguous_entries() {
        let dir = unique_test_dir("load_original");
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        let talks = Talks::default();
        let mut world = paragon_core::world::World::default();
        world
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.saves.mode = paragon_core::gui::panels::saves::MODE_LOAD;
            t.saves.files = vec![
                paragon_core::gui::tree::SaveEntry {
                    slot: 1,
                    kind: 0,
                    load: "own:Hero/Slot_1".into(),
                    own: true,
                    ..Default::default()
                },
                paragon_core::gui::tree::SaveEntry {
                    slot: 1,
                    kind: 10,
                    load: "Hero/Slot_1".into(),
                    own: false,
                    ..Default::default()
                },
                paragon_core::gui::tree::SaveEntry {
                    slot: 3,
                    kind: 0,
                    load: "own:Hero/Slot_3".into(),
                    own: true,
                    ..Default::default()
                },
                paragon_core::gui::tree::SaveEntry {
                    slot: 3,
                    kind: 0,
                    load: "own:Hero/Slot_3 - Copy".into(),
                    own: true,
                    ..Default::default()
                },
            ];
        }

        // Selecting original-profile save (slot 1, kind 10) selects the original save, not own slot 1 (kind 0).
        let mut job = SaveJob::default();
        assert!(message(
            "SaveLoad.LoadGame 1 10",
            &tree,
            &world,
            &install,
            &talks,
            &mut job
        ));
        assert_eq!(job.load.as_deref(), Some("Hero/Slot_1"));

        // Selecting own save (slot 1, kind 0) selects the own save.
        let mut job = SaveJob::default();
        assert!(message(
            "SaveLoad.LoadGame 1 0",
            &tree,
            &world,
            &install,
            &talks,
            &mut job
        ));
        assert_eq!(job.load.as_deref(), Some("own:Hero/Slot_1"));

        // Ambiguous duplicate (slot 3, kind 0) is refused for both Load and Delete instead of picking the wrong entry.
        let mut job = SaveJob::default();
        assert!(message(
            "SaveLoad.LoadGame 3 0",
            &tree,
            &world,
            &install,
            &talks,
            &mut job
        ));
        assert_eq!(job.load, None);

        let mut job = SaveJob::default();
        assert!(message(
            "SaveLoad.DeleteSaveGame 3 0",
            &tree,
            &world,
            &install,
            &talks,
            &mut job
        ));
        assert_eq!(job.delete, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refused_save_and_failed_sync_load_keep_save_load_screen_open() {
        use paragon_core::gui::{Interface, full_screen::Screen};
        use paragon_core::world::World as Rules;
        use paragon_formats::{talk_tables, tlk};

        let mut world = World::new();
        let mut rules = Rules::default();
        rules.interface_mut().saving_flag = false;
        rules.move_into(&mut world);
        world.init_resource::<crate::save::saving::Saving>();
        // `ShowPopup` (0x00606BD0) takes a box only where its button's label is in the talk tables.
        let label = paragon_core::gui::mode_effects::FAIL_POPUP_BUTTON;
        let mut tables = talk_tables::TalkTables::new();
        tables.push(talk_tables::Entry {
            name: "test".into(),
            file: "test".into(),
            female: false,
            table: std::sync::Arc::new(tlk::Table::parse(tlk::encode(&[(label, Some("OK"))])).unwrap()),
        });
        world.insert_resource(Talks::from_tables(tables));
        world.insert_resource(crate::settings::Settings {
            load_sync: true,
            ..Default::default()
        });

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.full_screens.show_and_push(Screen::SaveLoad);
            t.saves.mode = paragon_core::gui::panels::saves::MODE_SAVE;
        }
        world.insert_resource(tree.clone());

        // Refused manual save must leave SaveLoad open and mode intact.
        run_world_jobs(
            &mut world,
            false,
            SaveJob {
                save: Some((1, 1, "Attempt".into())),
                ..Default::default()
            },
        );
        {
            let t = tree.lock();
            assert!(t.up(Screen::SaveLoad));
            assert_eq!(t.saves.mode, paragon_core::gui::panels::saves::MODE_SAVE);
        }

        // Failed synchronous load must leave SaveLoad open and queue the unreadable-save popup.
        tree.lock().saves.mode = paragon_core::gui::panels::saves::MODE_LOAD;
        run_world_jobs(
            &mut world,
            false,
            SaveJob {
                load: Some("own:NoSuchHero/NoSuchSlot".into()),
                ..Default::default()
            },
        );
        {
            let t = tree.lock();
            assert!(t.up(Screen::SaveLoad));
            assert_eq!(t.saves.mode, paragon_core::gui::panels::saves::MODE_LOAD);
        }
        assert!(world.resource::<Interface>().popup_pending.is_some());
    }
}
