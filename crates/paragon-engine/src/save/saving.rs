//! A save as the engine makes it (#222): asked of the proxy, then written by the loading mode under the Saving scene.
//! The order is core's (`paragon_core::save::ask`, `paragon_core::save::worker`); this file holds what needs the app:
//! the module's PRESAVE run through the install's scripts, the game's clock paused and unpaused, the frame's picture,
//! the files written, and the saving screen's movie.
//!
//! In order, each frame of [`advance_save`]:
//! 1. a save asked for ([`ask`]: the proxy's answer, then `BeginSave`'s PRESAVE run at once, then core's
//!    loading request) waits until the controller's update takes it (a script's cutscene holds it
//!    back);
//! 2. the loading mode takes it or drops it (its `AcceptData`, in the controller's take); taken, the clock is paused
//!    and the frame's picture asked for, the world without the interface (`crate::ui::picture`: the engine's deferred
//!    screenshot with the hide-the-interface flag, `RequestScreenshot` 0x00527F90 at 0x006C6BC0): the world is paused
//!    from then, so the frame is the one the engine's step 10 takes;
//! 3. the Saving scene shown from the next frame, and the wait counted against core's `KEY_FRAME_WAIT`;
//! 4. [`start_write`] captures the save for publication and [`finish_write`] writes the profile on success;
//! 5. unpaused, the mode finished (`World::finish_save_with`), and the scene's hide plays its Outro.
//!
//! The Saving scene (`savescreen.gfx`, the loading mode's screen 0x24, shown by the mode's enter 0x006C5950 and hidden
//! by its leave 0x006C5A00): a half-alpha black and the "Saving" text fade in over frames 2 to 10, frame 12 sends
//! `SaveLoad.SaveKeyFrame` and stops, the Outro is frames 13 to 31, after which the movie closes itself. The HUD stays
//! up under it. The quicksave key is allowed in GameModeExplore alone and barred in TrainingTutorialMode
//! (`input/modes.rs`).

use crate::scripting::rules;
use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task, block_on};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::game_modes::game_mode_loading::GameModeLoading;
use paragon_core::gui::Interface;
use paragon_core::save::ask::{SaveAsked, SaveKind, ask_for_save};
use paragon_core::save::marks::SaveMarks;
use paragon_core::save::worker::SaveOutcome;
#[cfg(any(feature = "gui", feature = "remote"))]
use paragon_core::world::{ActiveHero, state::object::Object, state::object_table::Objects};
#[cfg(feature = "gui")]
use std::sync::{Arc, Mutex};

/// A save asked for: what the proxy began and the file it goes to among Paragon's saves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAsk {
    pub asked: SaveAsked,
    pub file: String,
    /// Only an explicit slot (or a rotating save kind) can replace its existing contents.
    pub replace: bool,
}

/// The save under way and its scene.
#[derive(Resource, Default)]
pub struct Saving {
    /// A save asked for and not yet taken by the loading mode (the request on the controller's stack).
    asked: Option<SaveAsk>,
    run: Option<Run>,
    /// The explicit outcome of the most recent completed save, if any.
    last_outcome: Option<SaveOutcome>,
    /// The Saving scene's movie, the interface's half of the save.
    pub screen: SavingScreen,
}

/// The Saving scene as the host shows it.
#[derive(Default)]
pub struct SavingScreen {
    /// The scene's movie is played (gui.rs); without it the scene goes with the mode.
    pub movie: bool,
    /// The movie sent `SaveLoad.SaveKeyFrame` this frame.
    pub key_frame: bool,
    /// The scene is up (from the mode's enter until the movie closes it).
    pub up: bool,
    /// The mode has been left: the scene plays its Outro.
    pub outro: bool,
}

impl Saving {
    /// Whether a save is asked for or under way: the controller's gate refuses another then (0x006CB740: the loading
    /// mode's kind 3, or a switch to it waiting), but for a post-campaign save.
    pub fn busy(&self) -> bool {
        self.asked.is_some() || self.run.is_some()
    }

    /// The explicit result of the most recently completed save attempt, if any.
    pub fn last_outcome(&self) -> Option<&SaveOutcome> {
        self.last_outcome.as_ref()
    }

    /// Show the screen on the frame after the screenshot request.
    fn show_screen(saving: &mut ResMut<Self>) -> bool {
        if saving.run.as_ref().is_some_and(|run| run.first)
            && let Some(run) = &mut saving.run
        {
            run.first = false;
            saving.screen.key_frame = false;
            saving.screen.up = true;
            return true;
        }
        false
    }
}

/// Maximum extra wall-clock time (in capped per-frame steps) to wait for a pending GPU screenshot
/// readback (`screen.dds`) after `KEY_FRAME_WAIT` elapses once the scene is ready, guaranteeing
/// saves never hang if no 3D camera is rendering (e.g. headless tests).
#[cfg(feature = "gui")]
const MAX_PICTURE_WAIT: f32 = 1.5;

/// Extended wait budget while an area load / shader compile is still settling (`!Picture::is_ready`),
/// so post-load autosaves wait for the loaded area instead of capturing a half-loaded frame or
/// dropping `screen.dds`.
#[cfg(feature = "gui")]
const MAX_LOAD_PICTURE_WAIT: f32 = 10.0;

/// A save the loading mode has taken.
struct Run {
    request: SaveAsk,
    /// The world's picture, taken as the save begins.
    #[cfg(feature = "gui")]
    picture: Option<crate::ui::picture::Destination>,
    /// Extra time spent waiting for a pending GPU screenshot readback after `KEY_FRAME_WAIT`.
    #[cfg(feature = "gui")]
    picture_waited: f32,
    /// The first frame, the picture's: the scene is shown from the next.
    first: bool,
    /// Background I/O task serializing `.das` and publishing the slot atomically while `savescreen.gfx` animates.
    writing: Option<Task<Result<crate::save::savewrite::Made, String>>>,
    /// True once the main-thread prepare command has been queued for this run.
    write_queued: bool,
}

pub(crate) fn register(app: &mut App) {
    app.init_resource::<Saving>().add_systems(
        Last,
        (
            advance_save
                .in_set(crate::frame::LastPhase::Jobs)
                .before(crate::save::profile::write_at_exit),
            crate::save::profile::write_at_exit,
        ),
    );
}

/// A `SaveGameMessage` of `kind` and `slot` sent to the proxy (core's `save::ask::ask_for_save`, 0x006D1C60),
/// `proxy_slot` the proxy's next slot of the kind and `description` what the save screen wrote; `file` names the save's
/// file for the slot given. A refusal is silent, as the game's. Begun, the handler's tail (`Tree::save_game_begun`):
/// the description emptied and the proxy's mode 0. Whether it was asked for.
pub fn ask(
    world: &mut World,
    kind: i32,
    slot: i32,
    proxy_slot: i32,
    file: impl FnOnce(i32) -> String,
    description: String,
) -> bool {
    ask_with_file(world, kind, slot, proxy_slot, |_, slot| file(slot), description)
}

/// Let callers read the filename's inputs only after the proxy accepts the request.
pub(super) fn ask_with_file(
    world: &mut World,
    kind: i32,
    slot: i32,
    proxy_slot: i32,
    file: impl FnOnce(&mut World, i32) -> String,
    description: String,
) -> bool {
    // The host can still own a pending write outside the controller's loading mode.
    if world.resource::<Saving>().busy() {
        return false;
    }
    let asked = ask_for_save(rules::rules_mut(world), kind, slot, proxy_slot, description);
    let Some(asked) = asked else {
        info!("save: refused (kind {kind}, slot {slot}): the game does not allow it now");
        return false;
    };
    let file = file(world, asked.slot);
    // The proxy resolved New Save (-1) to a number for the UI. It did not authorize replacing
    // that directory. The worker must allocate a free slot under the same lock as publication.
    let replace = asked.kind != SaveKind::Manual || slot >= 0;
    if !ask_ignoring_gate(world, SaveAsk { asked, file, replace }) {
        return false;
    }
    #[cfg(feature = "gui")]
    if let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>() {
        tree.0.lock().unwrap().save_game_begun(); // 0x006D1E1D, SetMode(0) at 0x006D1E23
    }
    true
}

/// [`ask`] past the proxy's answer, for the remote control's tests (`paragon/save` with `ignore_save_gate`): a save in
/// a state the game never offers. It is `CClientExoApp::BeginSave` (0x005D7FC0): the module told (`RaiseModulePresave`,
/// the CALL at 0x005D8004), then the loading mode asked for with the save's request, which [`advance_save`] takes as the
/// controller would. The clock `BeginSave` puts in the save record's first eight bytes is read back by nothing
/// (`SaveGame::Write` 0x00646280 and `WriteMetadata` 0x00648110 read the record from +0x10 on), so it is not kept.
pub fn ask_ignoring_gate(world: &mut World, what: SaveAsk) -> bool {
    let mut saving = world.resource_mut::<Saving>();
    if saving.busy() {
        warn!("save: {} refused, a save is under way", what.file);
        return false;
    }
    info!("save: {} asked ({:?})", what.file, what.asked.kind);
    let asked = what.asked.clone();
    saving.asked = Some(what);
    raise_module_presave(world);
    rules::rules_mut(world).ask_save(asked); // SetGameMode(9, 1, data), 0x005D7FC0
    true
}

/// `BeginSave`'s PRESAVE (core's `save::ask::raise_module_presave`), run on the module's script through the install,
/// with no talk tables; nothing without an install.
fn raise_module_presave(world: &mut World) {
    rules::with_scripts(world, |w, install, cache, _| {
        crate::scripting::with_world_functions(w, install, cache, None, |f| {
            paragon_core::save::ask::raise_module_presave(&mut f.game)
        });
    });
}

#[derive(bevy::ecs::system::SystemParam)]
struct SaveTakeParams<'w> {
    cosave: Option<ResMut<'w, paragon_plugin::options::ModCoSave>>,
    lifecycle: Option<ResMut<'w, paragon_plugin::hooks::ModSaveLifecycle>>,
    #[cfg(feature = "gui")]
    picture: Option<Res<'w, crate::ui::picture::Picture>>,
}

/// Advance the save worker in Last.
/// The full-world write is deferred to the command flush.
fn advance_save(
    mut saving: ResMut<Saving>,
    controller: Res<GameModeController>,
    marks: Res<SaveMarks>,
    mut loading: ResMut<GameModeLoading>,
    time: Res<Time<Real>>,
    mut take_params: SaveTakeParams,
    exits: Option<MessageReader<AppExit>>,
    mut commands: Commands,
) {
    let exiting = exits.is_some_and(|mut r| r.read().next().is_some());
    if saving.run.is_none() {
        take(&mut saving, &controller, &marks, &mut take_params);
        if !exiting || saving.run.is_none() {
            return;
        }
    }
    // Always poll/finalize an already-spawned background save task before checking `marks.writing()`,
    // and drain synchronously on `AppExit` so an in-flight save is never silently cancelled on quit or
    // deadlocked if `marks.writing()` clears mid-save.
    if let Some(run) = saving.run.as_mut()
        && let Some(task) = run.writing.as_ref()
    {
        if !exiting && !task.is_finished() {
            return;
        }
        let mut run = saving.run.take().expect("save run is active");
        let task = run.writing.take().expect("checked Some above");
        let result = block_on(task);
        if marks.writing() || exiting {
            commands.queue(move |world: &mut World| finish_write(world, &run.request, result));
        } else {
            saving.screen.up = false;
            saving.screen.outro = false;
        }
        return;
    }
    if !marks.writing() {
        // Mode left / module unloaded while waiting for key-frame or queued write: clear run so `busy()` never deadlocks.
        saving.run = None;
        saving.screen.up = false;
        saving.screen.outro = false;
        return;
    }
    if exiting {
        // No next frame for the movie, GPU readback or I/O poll. Publish the accepted save now.
        saving.screen.movie = false;
        commands.queue(start_write);
        return;
    }
    if Saving::show_screen(&mut saving) {
        return;
    }
    let key_frame = saving.screen.key_frame;
    if key_frame {
        saving.screen.key_frame = false;
    }
    if saving.run.as_ref().is_some_and(|run| run.write_queued) {
        return;
    }
    let worker = loading
        .save_worker_mut()
        .expect("AcceptData installs the worker when it marks a save");
    worker.update(time.delta_secs(), key_frame);
    if worker.ready_to_write() {
        #[cfg(feature = "gui")]
        {
            let run = saving.run.as_mut().expect("save run is active");
            let picture_missing = run.picture.as_ref().is_some_and(|dest| dest.lock().unwrap().is_none());
            let picture_pending = take_params
                .picture
                .as_deref()
                .is_some_and(crate::ui::picture::Picture::is_pending);
            let wait_limit = if take_params
                .picture
                .as_deref()
                .is_some_and(|picture| !picture.is_ready())
            {
                MAX_LOAD_PICTURE_WAIT
            } else {
                MAX_PICTURE_WAIT
            };
            if picture_missing && picture_pending && run.picture_waited < wait_limit {
                run.picture_waited += time.delta_secs().min(0.1);
                return;
            }
        }
        saving.run.as_mut().expect("save run is active").write_queued = true;
        commands.queue(start_write);
    }
}

/// The save asked for, once the controller's update has taken its request (`TakeRequest` 0x00640C60 asking the loading
/// mode's `AcceptData` 0x006C6D90): taken, the loading mode marks the save and the clock is paused and the picture
/// asked for; dropped, no request and no mark remain.
fn take(saving: &mut ResMut<Saving>, controller: &GameModeController, marks: &SaveMarks, params: &mut SaveTakeParams) {
    if saving.asked.is_none() {
        return;
    }
    if !marks.writing() {
        if !controller.has_save_request()
            && let Some(what) = saving.asked.take()
        {
            warn!("save: {} refused by the loading mode", what.file);
        }
        return;
    }
    let what = saving.asked.take().expect("save request is pending");
    if let Some(cosave) = params.cosave.as_deref_mut() {
        cosave.clear();
    }
    if let Some(life) = params.lifecycle.as_deref_mut() {
        life.capturing = true;
    }
    #[cfg(feature = "gui")]
    let picture = what.asked.kind.takes_picture().then(|| {
        let picture = Arc::new(Mutex::new(None));
        if let Some(res) = params.picture.as_deref() {
            res.ask(picture.clone());
        }
        picture
    });
    saving.screen.key_frame = false;
    saving.screen.outro = false;
    saving.run = Some(Run {
        request: what,
        #[cfg(feature = "gui")]
        picture,
        #[cfg(feature = "gui")]
        picture_waited: 0.0,
        first: true,
        writing: None,
        write_queued: false,
    });
}

/// Captures world state on the main thread and either dispatches `.das` serialization + disk publication
/// onto [`IoTaskPool`] (so `savescreen.gfx` keeps animating smoothly) or completes synchronously when
/// `load_sync` is set or no saving movie is active (headless/tests).
fn start_write(world: &mut World) {
    crate::mods::cosave::ensure_captured(world);
    let sync = crate::settings::Settings::in_world(world).load_sync;
    let async_allowed = !sync && world.resource::<Saving>().screen.movie;
    let Some(mut run) = world.resource_mut::<Saving>().run.take() else {
        return;
    };
    let prepared = prepare_das(world, &run);
    match prepared {
        Ok(prepared) if async_allowed => {
            let task = IoTaskPool::get_or_init(Default::default)
                .spawn(async move { crate::save::savewrite::finish_prepared_own_save(prepared) });
            run.writing = Some(task);
            world.resource_mut::<Saving>().run = Some(run);
        }
        Ok(prepared) => {
            let result = crate::save::savewrite::finish_prepared_own_save(prepared);
            finish_write(world, &run.request, result);
        }
        Err(err) => {
            finish_write(world, &run.request, Err(err));
        }
    }
}

/// The worker's steps 2 to 10 completion: writes step 0xB's profile (`OnlineFeatures::LoadOrCreateProfile`
/// 0x0048A030) on success alone. On disk failure, profile write is skipped, the failure is propagated to the
/// core save worker and surfaced to the player, and the Saving screen is dismissed without playing the outro.
fn finish_write(world: &mut World, request: &SaveAsk, result: Result<crate::save::savewrite::Made, String>) {
    let (file, asked) = (request.file.as_str(), &request.asked);
    match result {
        Ok(made) => {
            info!("save: {file} ({asked:?}) to {}", made.das.display());
            crate::save::profile::write_current(world);
            // The private loading worker belongs to core. Finish it at the same boundary as the write.
            let rules = paragon_core::world::World::from_ecs_mut(world);
            if request.replace
                && let Some(requested) = paragon_core::gui::panels::saves::slot_folder_of(file)
                && !requested.eq_ignore_ascii_case(&made.slot)
            {
                rules
                    .interface_mut()
                    .floaties
                    .push(paragon_core::gui::FloatyRequest::Status {
                        text: format!("Saved to {}. Kept {requested} unchanged.", made.slot),
                        colour: 0x00FF_FFFF,
                    });
            }
            rules.finish_save();
            let mut saving = world.resource_mut::<Saving>();
            saving.last_outcome = Some(SaveOutcome::Saved);
            saving.screen.outro = saving.screen.movie;
            saving.screen.up &= saving.screen.movie;
        }
        Err(err) => {
            let slot = paragon_core::gui::panels::saves::slot_folder_of(file).unwrap_or_else(|| file.to_owned());
            error!("save: {file} ({slot}): {err}");
            let outcome = SaveOutcome::Failed {
                slot: slot.clone(),
                error: err.clone(),
            };
            // Surface a modal dialog when talk tables are available, in addition to the HUD status alert emitted by
            // `finish_save_with`.
            if let Some(talks) = world
                .get_resource::<crate::conversation::dialogue::talks::Talks>()
                .cloned()
            {
                world
                    .resource_mut::<Interface>()
                    .save_failed(&slot, &err, |id| talks.string(id));
            }
            paragon_core::world::World::from_ecs_mut(world).finish_save_with(outcome.clone());
            let mut saving = world.resource_mut::<Saving>();
            saving.last_outcome = Some(outcome);
            saving.screen.outro = false;
            saving.screen.up = false;
        }
    }
}

/// Captures a save of the original's format in Paragon's own folder, with its optional `screen.dds` thumbnail
/// and mod co-save ready for off-thread serialization and atomic publication.
fn prepare_das(world: &mut World, run: &Run) -> Result<crate::save::savewrite::PreparedOwnSave, String> {
    let asked = &run.request.asked;
    #[cfg(feature = "gui")]
    let picture = run.picture.as_ref().and_then(|picture| picture.lock().unwrap().take());
    #[cfg(not(feature = "gui"))]
    let picture: Option<Vec<u8>> = None;
    crate::save::savewrite::prepare_own_with_screenshot(
        world,
        run.request.replace.then_some(run.request.file.as_str()),
        asked.description.trim(),
        asked.kind.number(),
        picture.as_deref(),
    )
}

/// The quicksave key (keymap.gda's QuickSave, F5): `SaveGameMessage` slot -1, kind 2, no name (DAOLib dev/SAVES.md "A
/// quicksave"), into the quicksave's one slot (the proxy's +0x8C as its listing leaves it). Whether it was asked for.
#[cfg(any(feature = "gui", feature = "remote"))]
pub fn quicksave(world: &mut World) -> bool {
    let one = paragon_core::save::ask::SINGLE_SAVE_SLOT;
    ask_with_file(
        world,
        SaveKind::Quick.number(),
        -1,
        one,
        |world, _| {
            world
                .run_system_cached(quicksave_file)
                .expect("the quicksave has a rules world")
        },
        String::new(),
    )
}

/// [`quicksave`] past the proxy's answer ([`ask_ignoring_gate`]).
#[cfg(feature = "remote")]
pub fn quicksave_ignoring_gate(world: &mut World) -> bool {
    let file = world
        .run_system_cached(quicksave_file)
        .expect("the quicksave has a rules world");
    let asked = SaveAsked {
        kind: SaveKind::Quick,
        slot: paragon_core::save::ask::SINGLE_SAVE_SLOT,
        description: String::new(),
    };
    ask_ignoring_gate(
        world,
        SaveAsk {
            asked,
            file,
            replace: true,
        },
    )
}

/// The quicksave's file, named for the hero.
#[cfg(any(feature = "gui", feature = "remote"))]
fn quicksave_file(hero: Res<ActiveHero>, table: Res<Objects>, objects: Query<&Object>) -> String {
    let character = table
        .entity(hero.0)
        .and_then(|entity| objects.get(entity).ok())
        .map_or("", |h| h.name.text.as_deref().unwrap_or(&h.tag));
    paragon_core::gui::panels::saves::quicksave_name(character)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::GameMode;
    use paragon_core::save::worker::KEY_FRAME_WAIT;
    use paragon_core::world::state::timer::WorldClock;

    /// An app in explore with a save's resources and no install (the module's presave runs no script without one).
    fn app_world() -> World {
        let mut world = World::new();
        let mut script = paragon_core::world::World::default();
        script
            .ecs_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        rules::rules_into(&mut world, script);
        world.insert_resource(crate::scripting::ScriptCache::default());
        world.insert_resource(Saving::default());
        world.insert_resource(Time::<Real>::default());
        world.insert_resource(Time::<Virtual>::default());
        world
    }

    fn what(kind: SaveKind) -> SaveAsk {
        SaveAsk {
            asked: SaveAsked {
                kind,
                slot: 1,
                description: "a name".into(),
            },
            file: "slot".into(),
            replace: true,
        }
    }

    /// The proxy's answer reaches the request: a manual save of no slot at the proxy's next, with its description; an
    /// autosave at the proxy's autosave slot with none; a refused save asks nothing of the loading mode.
    #[test]
    fn a_save_asked_files_the_proxys_answer() {
        let file = paragon_core::gui::panels::saves::stem;
        let mut world = app_world();
        assert!(ask(&mut world, 0, -1, 3, file, "a name".into()));
        let asked = world.resource::<Saving>().asked.clone().expect("filed");
        assert_eq!((asked.file.as_str(), asked.asked.slot), ("slot_3", 3));
        assert_eq!(asked.asked.description, "a name");
        assert!(!asked.replace);
        let mut world = app_world();
        assert!(ask(
            &mut world,
            1,
            -1,
            2,
            |slot| format!("auto_{slot}"),
            "a name".into()
        ));
        let asked = world.resource::<Saving>().asked.clone().expect("filed");
        assert_eq!((asked.file.as_str(), asked.asked.description.as_str()), ("auto_2", ""));
        assert!(asked.replace);
        let mut world = app_world();
        assert!(!ask(&mut world, 0, -1, -1, file, "a name".into()));
        assert!(!world.resource::<Saving>().busy());
    }

    #[test]
    fn a_pending_save_cannot_be_replaced_by_another_request() {
        let mut world = app_world();
        let pending = what(SaveKind::Manual);
        world.resource_mut::<Saving>().asked = Some(pending.clone());
        assert!(!ask(
            &mut world,
            0,
            -1,
            2,
            |_| panic!("busy proxy accepted a save"),
            String::new()
        ));
        assert_eq!(world.resource::<Saving>().asked.as_ref(), Some(&pending));
    }

    /// `BeginSave` only files the request (0x005D8004 before 0x005D8056): no loading mode and no pause inside the call;
    /// the controller's take enters the loading mode with the save's kind and pauses, for every kind of save alike.
    #[test]
    fn the_take_enters_the_loading_mode_with_a_save_request() {
        for kind in [
            SaveKind::Manual,
            SaveKind::Auto,
            SaveKind::Quick,
            SaveKind::PostCampaign,
        ] {
            let mut world = app_world();
            assert!(ask_ignoring_gate(&mut world, what(kind)));
            assert_eq!(world.resource::<GameModeController>().mode(), GameMode::Explore);
            assert!(!world.resource::<WorldClock>().paused());
            paragon_core::world::World::from_ecs_mut(&mut world)
                .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
            let mut last = Schedule::new(Last);
            last.add_systems(advance_save);
            last.run(&mut world);
            assert_eq!(
                world.resource::<GameModeController>().mode(),
                GameMode::Loading,
                "{kind:?}"
            );
            assert!(
                world.resource::<SaveMarks>().writing(),
                "{kind:?}: a save is being written"
            );
            let saving = world.resource::<Saving>();
            assert_eq!(saving.run.as_ref().map(|r| &r.request), Some(&what(kind)));
            assert!(
                !saving.screen.up,
                "{kind:?}: the screenshot frame keeps the screen hidden"
            );
            assert!(
                world.resource::<WorldClock>().paused(),
                "{kind:?}: the take pauses the game"
            );
            last.run(&mut world);
            assert!(
                world.resource::<Saving>().screen.up,
                "{kind:?}: the screen appears on the next frame"
            );
            world
                .resource_mut::<Time<Real>>()
                .advance_by(std::time::Duration::from_secs_f32(KEY_FRAME_WAIT));
            last.run(&mut world);
            assert!(world.resource::<Saving>().busy(), "{kind:?}: the wait is strict");
            world.resource_mut::<Saving>().screen.key_frame = true;
            last.run(&mut world);
            let saving = world.resource::<Saving>();
            assert!(!saving.screen.key_frame);
            assert!(saving.busy(), "{kind:?}: the key frame restarted the wait");
        }
    }

    #[test]
    fn new_save_allocates_at_publication_but_an_explicit_slot_can_be_replaced() {
        use crate::save::savewrite::{HeroFolder, finish_prepared_own_save};
        let dir = std::env::temp_dir().join(format!("paragon-new-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let slot = dir.join("Characters/TestHero/Saves/Slot_1");
        let prepare = |requested| {
            let mut world = app_world();
            world.insert_resource(crate::settings::Settings {
                saves_dir: Some(dir.clone()),
                ..Default::default()
            });
            world.insert_resource(HeroFolder(Some("TestHero".into())));
            assert!(ask(
                &mut world,
                0,
                requested,
                1,
                paragon_core::gui::panels::saves::stem,
                "Test".into()
            ));
            paragon_core::world::World::from_ecs_mut(&mut world)
                .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
            let mut last = Schedule::new(Last);
            last.add_systems(advance_save);
            last.run(&mut world);
            let run = world.resource_mut::<Saving>().run.take().unwrap();
            prepare_das(&mut world, &run).unwrap()
        };

        // Slot_1 looked free when the menu opened. A partially written folder now hides a second save.
        let new = prepare(-1);
        std::fs::create_dir_all(&slot).unwrap();
        std::fs::write(slot.join("a.das"), []).unwrap();
        std::fs::write(slot.join("b.das"), b"keep me").unwrap();
        let made = finish_prepared_own_save(new).unwrap();
        assert_eq!(made.slot, "Slot_2");
        assert_eq!(std::fs::read(slot.join("b.das")).unwrap(), b"keep me");
        let redirected = finish_prepared_own_save(prepare(1)).unwrap();
        assert_eq!(redirected.slot, "Slot_3");
        assert!(redirected.das.is_file());
        assert_eq!(std::fs::read(slot.join("b.das")).unwrap(), b"keep me");
        assert_eq!(
            std::fs::read_to_string(dir.join("last_played")).unwrap().trim(),
            "own:TestHero/Slot_3"
        );
        let replaced = finish_prepared_own_save(prepare(2)).unwrap();
        assert_eq!(replaced.slot, "Slot_2");
        assert!(replaced.das.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exiting_during_the_saving_movie_publishes_the_accepted_save() {
        let dir = std::env::temp_dir().join(format!("paragon-exit-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut world = app_world();
        world.insert_resource(crate::settings::Settings {
            saves_dir: Some(dir.clone()),
            ..Default::default()
        });
        world.insert_resource(crate::save::savewrite::HeroFolder(Some("TestHero".into())));
        world.init_resource::<Messages<AppExit>>();
        world.resource_mut::<Saving>().screen.movie = true;
        assert!(ask(
            &mut world,
            0,
            1,
            1,
            paragon_core::gui::panels::saves::stem,
            "Test".into()
        ));
        rules::rules_mut(&mut world).update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        let mut last = Schedule::new(Last);
        last.add_systems(advance_save);
        last.run(&mut world);
        last.run(&mut world);
        assert!(world.resource::<Saving>().screen.up);
        world.write_message(AppExit::Success);
        last.run(&mut world);
        assert_eq!(world.resource::<Saving>().last_outcome(), Some(&SaveOutcome::Saved));
        assert_eq!(
            std::fs::read_to_string(dir.join("last_played")).unwrap().trim(),
            "own:TestHero/Slot_1"
        );
        assert!(!world.resource::<SaveMarks>().writing());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Forces an ordinary manual save to fail on disk (blocked `Characters` path) and verifies that:
    /// - `Profile.json` is not written;
    /// - `Saving::screen.outro` / `up` are cleared (no normal success outro);
    /// - both `Saving::last_outcome()` and `GameModeLoading::last_save()` record `SaveOutcome::Failed` naming `Slot_1`;
    /// - a visible HUD failure status message naming `Slot_1` is queued on `Interface::floaties`;
    /// - the game unpauses and finishes `GameMode::Loading` cleanly without hanging.
    #[test]
    fn a_failed_manual_save_skips_profile_suppresses_outro_and_surfaces_failure() {
        let dir = std::env::temp_dir().join(format!("paragon-save-fail-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Block `Characters` with a regular file so `write_slot` fails deterministically without touching real saves.
        std::fs::write(dir.join("Characters"), b"not-a-directory").unwrap();

        let mut world = app_world();
        world.insert_resource(crate::settings::Settings {
            saves_dir: Some(dir.clone()),
            ..Default::default()
        });
        world.resource_mut::<Saving>().screen.movie = true;

        assert!(ask(
            &mut world,
            0,
            1,
            1,
            paragon_core::gui::panels::saves::stem,
            "Test".into()
        ));
        paragon_core::world::World::from_ecs_mut(&mut world)
            .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);

        let mut last = Schedule::new(Last);
        last.add_systems(advance_save);
        // Frame 1: take() pauses and begins the save run.
        last.run(&mut world);
        // Frame 2: show_screen() raises `screen.up = true`.
        last.run(&mut world);
        assert!(world.resource::<Saving>().screen.up);

        // Frame 3+: exceed KEY_FRAME_WAIT so the background save task starts, fails on disk, and finishes.
        world
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_secs_f32(KEY_FRAME_WAIT + 0.1));
        for _ in 0..200 {
            last.run(&mut world);
            if !world.resource::<Saving>().busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        assert!(
            !dir.join("Profile.json").exists(),
            "profile must not be written after a failed save"
        );
        let saving = world.resource::<Saving>();
        assert!(!saving.screen.outro, "failed save must not play normal outro");
        assert!(!saving.screen.up, "failed save must dismiss Saving screen");
        match saving.last_outcome() {
            Some(SaveOutcome::Failed { slot, error }) => {
                assert_eq!(slot, "Slot_1");
                assert!(!error.is_empty());
            }
            other => panic!("expected SaveOutcome::Failed for Slot_1, got {other:?}"),
        }
        assert_eq!(
            world
                .resource::<paragon_core::game_modes::game_mode_loading::GameModeLoading>()
                .last_save(),
            saving.last_outcome()
        );
        assert!(!world.resource::<WorldClock>().paused(), "game unpaused after failure");
        assert!(!world.resource::<SaveMarks>().writing(), "writing mark cleared");
        assert!(
            world.resource::<Interface>().loading.is_finished(),
            "loading mode finished"
        );
        assert!(
            world.resource::<Interface>().floaties.iter().any(|req| matches!(
                req,
                paragon_core::gui::FloatyRequest::Status { text, .. } if text.contains("Slot_1")
            )),
            "player-visible HUD status alert must name the failed slot"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An autosave right after an area load can hit a single frame delta exceeding `KEY_FRAME_WAIT` before the GPU
    /// finishes reading back `screen.dds`. `advance_save` must wait for a pending `Picture` readback (up to
    /// `MAX_PICTURE_WAIT`) before queuing `start_write`, and then proceed immediately once the picture arrives.
    #[cfg(feature = "gui")]
    #[test]
    fn advance_save_waits_for_pending_picture_before_writing() {
        let mut world = app_world();
        world.insert_resource(crate::ui::picture::Picture::default());
        assert!(ask_ignoring_gate(&mut world, what(SaveKind::Auto)));
        paragon_core::world::World::from_ecs_mut(&mut world)
            .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);

        let mut last = Schedule::new(Last);
        last.add_systems(advance_save);
        // Frame 1: take() requests the screenshot from Picture.
        last.run(&mut world);
        assert!(world.resource::<crate::ui::picture::Picture>().is_pending());
        // Frame 2: show_screen() displays the saving screen.
        last.run(&mut world);

        // Frame 3: simulate a 1.0s area-load hitch (> KEY_FRAME_WAIT) while Picture is still pending.
        world
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_secs_f32(1.0));
        last.run(&mut world);
        let run = world.resource::<Saving>().run.as_ref().expect("save run still active");
        assert!(
            !run.write_queued,
            "must not queue write while Picture readback is still pending"
        );
        assert!(
            (run.picture_waited - 0.1).abs() < 1e-4,
            "single large hitch must only consume a capped slice of MAX_PICTURE_WAIT, got {}",
            run.picture_waited
        );

        // The timer passed its threshold before readback. A late movie key frame must not restart it.
        world.resource_mut::<Saving>().screen.key_frame = true;
        // Once the GPU readback completes, the next frame queues the write immediately with the picture intact.
        world
            .resource::<crate::ui::picture::Picture>()
            .complete_pending_for_test(vec![0x44, 0x44, 0x53, 0x20]);
        world
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_millis(16));
        last.run(&mut world);
        // start_write runs during schedule command flush, finishing or spawning the write with `picture` taken.
        let saving = world.resource::<Saving>();
        assert!(
            saving
                .run
                .as_ref()
                .is_none_or(|r| r.write_queued || r.writing.is_some()),
            "write should be queued or completed once Picture finishes"
        );
    }

    #[cfg(feature = "gui")]
    #[test]
    fn advance_save_waits_past_short_timeout_while_scene_is_loading() {
        let mut world = app_world();
        let picture = crate::ui::picture::Picture::default();
        picture.set_ready(false);
        world.insert_resource(picture);
        assert!(ask_ignoring_gate(&mut world, what(SaveKind::Auto)));
        paragon_core::world::World::from_ecs_mut(&mut world)
            .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);

        let mut last = Schedule::new(Last);
        last.add_systems(advance_save);
        last.run(&mut world); // take()
        last.run(&mut world); // show_screen()

        // Advance well past MAX_PICTURE_WAIT (1.5s) while the area load is still settling (!is_ready).
        for _ in 0..25 {
            world
                .resource_mut::<Time<Real>>()
                .advance_by(std::time::Duration::from_millis(100));
            last.run(&mut world);
        }
        let run = world.resource::<Saving>().run.as_ref().expect("save run still active");
        assert!(
            !run.write_queued && run.picture_waited > MAX_PICTURE_WAIT,
            "must keep waiting while area load is in progress (waited={})",
            run.picture_waited
        );

        // Once the area finishes loading and Picture captures the frame, write proceeds immediately.
        let pic = world.resource::<crate::ui::picture::Picture>();
        pic.set_ready(true);
        pic.complete_pending_for_test(vec![0x44, 0x44, 0x53, 0x20]);
        world
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_millis(16));
        last.run(&mut world);
        let saving = world.resource::<Saving>();
        assert!(
            saving
                .run
                .as_ref()
                .is_none_or(|r| r.write_queued || r.writing.is_some()),
            "write should proceed once area load and Picture capture finish"
        );
    }
}
