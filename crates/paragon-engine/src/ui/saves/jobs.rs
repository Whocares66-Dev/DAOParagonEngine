//! Save screen messages and execution of deferred save, load, and delete jobs.

use super::catalog::{
    Choose, choose_hero_and_refresh_saves, handle_message_refresh_heroes_for_import_message,
    handle_message_refresh_heroes_message, hero_class_id, last_played, list_saves, loadable, playing_hero, refresh,
    refresh_saves,
};
use super::screens::close_screens;
use super::{into_game, picture_path};
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::gui::panels::saves::stem;
use paragon_data::save::catalog::meta_path;

/// What a save or a load is asked to do; the exclusive system takes it, for both need the whole world.
#[derive(Resource, Default)]
pub struct SaveJob {
    load: Option<String>,
    /// The `SaveGameMessage`'s slot, the proxy's open slot (+0x6C) and the description, for a manual save.
    save: Option<(i32, i32, String)>,
    /// An own save's stem.
    delete: Option<String>,
    /// An own save of the original's format, by its load name (`own:<hero>/<slot>`).
    delete_das: Option<String>,
    /// The "Click" a `LoadGameMessage` plays (0x006D1E60), once the gate let it through.
    click: bool,
}

impl SaveJob {
    fn is_pending(&self) -> bool {
        self.click || self.load.is_some() || self.save.is_some() || self.delete.is_some() || self.delete_das.is_some()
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
            let t = &mut *t;
            let (class_id, hero) = (hero_class_id(t), playing_hero(t, world));
            return t.saves.handle_message_set_save_load_mode_message(mode, hero, |saves| {
                list_saves(
                    saves,
                    class_id,
                    world.play_time(),
                    install,
                    talks,
                    &crate::save::profile::profile_file_in(world.ecs()),
                ); // RefreshSaves 0x006D1160
            });
        }
        "SaveLoad.RefreshHeroes" => {
            handle_message_refresh_heroes_message(tree, world, install, talks);
        }
        "SaveLoad.RefreshHeroesForImport" => {
            handle_message_refresh_heroes_for_import_message(tree, world, install, talks);
        }
        // The Saving scene's frame 12 (savescreen.gfx): the proxy's wait starts again (0x006CB370; saving.rs).
        "SaveLoad.SaveKeyFrame" => tree.lock().saving_key_frame = true,
        // 0x006D1790: the hero chosen, then its saves listed again (the hero list is not made again).
        "SaveLoad.SelectHero" => {
            tree.lock()
                .handle_message_select_hero_message(message, |t| refresh_saves(t, world, install, talks));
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
                choose_hero_and_refresh_saves(tree, world, install, talks);
            }
            match ask.ask {
                paragon_core::save::ask::LoadGameAsk::Nothing => return true,
                paragon_core::save::ask::LoadGameAsk::Resume => {
                    return self::message("SaveLoad.ResumeGame", tree, world, install, talks, job);
                }
                paragon_core::save::ask::LoadGameAsk::Slot { .. } => {}
            }
            let load = tree
                .lock()
                .saves
                .files
                .iter()
                .find(|e| e.slot == slot && e.kind == kind)
                .map(|e| e.load.clone());
            if let Some(l) = load {
                job.load = Some(l);
            } else {
                warn!("save screen: no save at slot {slot} kind {kind}");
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
            let own = tree
                .lock()
                .saves
                .files
                .iter()
                .find(|e| e.own && e.slot == slot && e.kind == kind && slot > 0)
                .map(|e| e.load.clone());
            if let Some(load) = own {
                match load.strip_prefix("paragon:") {
                    Some(stem) => job.delete = Some(stem.to_owned()),
                    None => job.delete_das = Some(load),
                }
            } else {
                warn!("save screen: the original game's saves are not deleted (slot {slot} kind {kind})");
            }
        }
        "SaveLoad.DeleteHero" => warn!("save screen: the profile's characters are not deleted"),
        // The start menu's Resume and the death screen's Load last save (ResumeGame, 0x006D15E0; DAOLib SAVES.md:247):
        // the rule is `paragon_core::save::ask::resume_game`, given here the party's hero, the install's listing of the
        // chosen hero's saves (`RefreshSaves` 0x006D1160), the last game played and the file test.
        "SaveLoad.ResumeGame" => {
            let mut t = tree.lock();
            let t = &mut *t;
            let (class_id, hero) = (hero_class_id(t), playing_hero(t, world));
            let load = paragon_core::save::ask::resume_game(
                world,
                &mut t.saves,
                hero,
                |saves| {
                    list_saves(
                        saves,
                        class_id,
                        world.play_time(),
                        install,
                        talks,
                        &crate::save::profile::profile_file_in(world.ecs()),
                    );
                }, // RefreshSaves 0x006D1160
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
        || pending.delete_das.is_some()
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
        close_screens(world);
        match crate::save::savegame::loading::start_over(world) {
            Ok(()) => {
                let mut t = world.resource::<crate::ui::gui::SharedTree>().lock();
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
    if let Some(s) = job.delete {
        for path in [crate::save::capture::save_file(&s), meta_path(&s), picture_path(&s)] {
            let _ = std::fs::remove_file(path);
        }
        refresh_world(world);
    }
    if let Some(load) = job.delete_das {
        delete_own_slot(&load);
        refresh_world(world);
    }
    if let Some((slot, open, text)) = job.save {
        // A save with no name of its own lists as its area (`list_name`).
        close_screens(world);
        let manual = paragon_core::save::ask::SaveKind::Manual.number();
        crate::save::saving::ask(world, manual, slot, open, stem, text);
    }
    if let Some(name) = job.load {
        close_screens(world);
        // `LoadGameFromSlot` (0x005DA500): a save that cannot be read shows the box (strref 0x5B697) and nothing is
        // loaded; a module that fails to load asks for its own box, if any (`LoadModule` 0x005D95C0, `load_opened`).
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

/// An own save of the original's format deleted: its slot's folder, with its `.das.met` and picture, and only ever one
/// inside Paragon's own characters folder.
fn delete_own_slot(load: &str) {
    let Some(folder) =
        paragon_assets::save::find_save(load).and_then(|das| das.parent().map(std::path::Path::to_path_buf))
    else {
        return;
    };
    if folder.starts_with(paragon_assets::save::own_characters_dir())
        && let Err(e) = std::fs::remove_dir_all(&folder)
    {
        warn!("save screen: {}: {e}", folder.display());
    }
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
}
