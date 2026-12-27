//! A saved game loaded into the running game: the load asked for, then its routine in the loading mode (the game
//! started over from the save, its area built); the game started over for the start menu; the areas a list swap leaves.

use crate::conversation::dialogue::talks::Talks;
use crate::save::savegame::{LoadedGame, SaveTree};
use crate::scripting::rules;
use crate::world::area::Area;
use crate::world::level::{GameDir, ShownArea};
use crate::world::transition::PreparedAreaLoad;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::game_modes::game_mode_loading::LoadingRequest;
use paragon_core::gui::mode_effects::LoadFailure;
use paragon_core::gui::{GameMode, Interface, ModeData};
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// Terminal or in-flight state of a queued save load request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// Request validated and queued for `GameMode::Loading`; the old world may still be active.
    Queued,
    /// `TransitionPlugin` has taken the request and is preparing or swapping the world.
    InProgress,
    /// The save's level, area, walk grid (when playable), hero, and mod cosave finished loading.
    Loaded,
    /// Loading failed before completion; the engine recorded `code` and queued the front-end failure popup.
    Failed { error: String, code: i32 },
    /// The queued or active load was superseded or interrupted before finishing.
    Interrupted,
}

/// Snapshot of a specific save load request identified by its monotonic `request_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadRecord {
    pub request_id: u64,
    pub save: String,
    pub area: String,
    pub outcome: LoadOutcome,
}

/// Tracks queued, in-progress, and terminal save load requests so remote callers and diagnostics can
/// correlate a `paragon/load` request ID with its real completion or failure.
#[derive(Resource, Default, Debug)]
pub struct LoadTracker {
    next_id: u64,
    pending_id: Option<u64>,
    current: Option<LoadRecord>,
    last: Option<LoadRecord>,
}

impl LoadTracker {
    pub(crate) fn queue(&mut self, save: String, area: String) -> u64 {
        if let Some(mut prev) = self.current.take()
            && matches!(prev.outcome, LoadOutcome::Queued | LoadOutcome::InProgress)
        {
            prev.outcome = LoadOutcome::Interrupted;
            self.last = Some(prev);
        }
        self.next_id += 1;
        let request_id = self.next_id;
        self.pending_id = Some(request_id);
        self.current = Some(LoadRecord {
            request_id,
            save,
            area,
            outcome: LoadOutcome::Queued,
        });
        request_id
    }

    pub(crate) fn take_pending(&mut self) -> Option<u64> {
        let id = self.pending_id.take();
        if let Some(id) = id
            && let Some(cur) = self.current.as_mut()
            && cur.request_id == id
        {
            cur.outcome = LoadOutcome::InProgress;
        }
        id
    }

    pub(crate) fn finish(&mut self, request_id: Option<u64>, outcome: LoadOutcome) {
        let Some(id) = request_id else {
            return;
        };
        if self.pending_id == Some(id) {
            self.pending_id = None;
        }
        if let Some(mut cur) = self.current.take() {
            if cur.request_id == id {
                cur.outcome = outcome;
                self.last = Some(cur);
            } else {
                // Another request already superseded this one; restore the newer current record.
                self.current = Some(cur);
            }
        }
    }

    pub(crate) fn finish_in(world: &mut World, request_id: Option<u64>, outcome: LoadOutcome) {
        if let Some(mut tracker) = world.get_resource_mut::<Self>() {
            tracker.finish(request_id, outcome);
        }
    }

    #[cfg(any(feature = "remote", test))]
    pub fn is_pending(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|r| matches!(r.outcome, LoadOutcome::Queued | LoadOutcome::InProgress))
    }

    #[cfg(any(feature = "remote", test))]
    pub fn latest(&self) -> Option<&LoadRecord> {
        self.current.as_ref().or(self.last.as_ref())
    }
}

/// A saved game loaded into the running game (the remote control's `paragon/load`): the save opened and its load asked
/// for ([`load_opened_tracked`]); the loading mode's routine carries out preparation, teardown, and spawning on
/// subsequent frames. Returns `(request_id, entry_area)`.
#[cfg(feature = "remote")]
pub fn load_game_tracked(world: &mut World, name: &str) -> Result<(u64, String), String> {
    let loaded = super::open_in(world, name)?;
    load_opened_tracked(world, loaded)
}

/// The module's teardown (`CClientExoApp::UnloadModule` 0x005D6A50, in the load's UnloadModule phase) is core's
/// `World::unload_module`, given the script world made again from the save: the AI events, the group hostility and the
/// GUI's highlights are the old world's and go with it, the random streams and the achievements go on. The app's
/// `SaveGame` (+0x14C), which the unload keeps while a saved game is loading (the loading data's byte +0x68,
/// 0x005D6AE0), is the [`LoadedGame`] below; the start-over, which unloads with no save loading, removes it.
/// Load with the save already opened (`SaveGame::LoadFromSlot` first, then the module's load, whose
/// failure `LoadGameFromSlot` 0x005DA500 tells from the save's own): `CClientExoApp::LoadModule` (0x005D95C0), which
/// tests the save's module and asks for the loading mode with a saved game's request (`SetGameMode(9, 1, data)` at
/// 0x005D9A5F). The save is kept for the routine, as the exe's `SaveGame` (+0x14C) holds the tree it read. Answers the
/// area the load arrives in.
pub fn load_opened(world: &mut World, loaded: LoadedGame) -> Result<String, String> {
    load_opened_tracked(world, loaded).map(|(_, area)| area)
}

/// Like [`load_opened`], also returning the monotonic [`LoadTracker`] request ID for this load.
pub fn load_opened_tracked(world: &mut World, loaded: LoadedGame) -> Result<(u64, String), String> {
    world.init_resource::<LoadTracker>();
    world
        .run_system_cached_with(request_load, loaded)
        .map_err(|e| format!("save load request: {e}"))?
}

#[derive(bevy::ecs::system::SystemParam)]
struct LoadValidationResources<'w> {
    game: Option<Res<'w, GameDir>>,
    install: Option<Res<'w, crate::world::level::Install>>,
    #[cfg(feature = "gui")]
    tree: Option<Res<'w, crate::ui::gui::SharedTree>>,
    talks: Option<Res<'w, Talks>>,
}

/// Returns the installed add-in records for save classification, preferring the live `ContentManager` list when
/// populated and falling back to the install's `AddIns.xml` records.
fn installed_add_ins_for_load(
    install: Option<&paragon_assets::Index>,
    #[cfg(feature = "gui")] tree: Option<&crate::ui::gui::SharedTree>,
) -> Vec<paragon_formats::addins::AddInRecord> {
    #[cfg(feature = "gui")]
    if let Some(tree) = tree {
        let t = tree.lock();
        if !t.content.installed.is_empty() {
            return t
                .content
                .installed
                .iter()
                .map(|entry| paragon_formats::addins::AddInRecord {
                    uid: entry.uid.clone(),
                    enabled: entry.status,
                    requires_authorization: entry.requires_authorization,
                    authorized: entry.authorized,
                    ..Default::default()
                })
                .collect();
        }
    }
    install
        .and_then(|install| {
            let (game, profile, _) = install.add_in_context();
            paragon_data::add_ins::records_with_profile(profile, install, game, |_| None)
        })
        .unwrap_or_default()
}

/// Validates a save's campaign module file and add-ins (`CClientExoApp::LoadModule` 0x005D95C0,
/// `AddInsManager::ClassifyAddInFiles` 0x005F5B10):
/// 1. Ensures `save.campaign.resource` opens on disk, queueing the missing-module box (TLK 0x590B9) on failure.
/// 2. Unless `interface.add_in_load.warning_accepted` is set (`CClientExoApp.cpp:1919`), classifies `save.add_ins`
///    against installed add-in records and queues the unauthorized (0x4C4C80), missing (0x590BB), or disabled
///    (0x590BA) prompt on failure, keeping retry context for missing/disabled warnings.
/// 3. Clears `interface.add_in_load` on success (`CClientExoApp.cpp:2016, 2080-2083`).
fn validate_save_header(
    name: &str,
    module: &str,
    saved_add_ins: &[paragon_formats::save::SavedAddIn],
    clear_on_ok: bool,
    ctx: &LoadValidationResources,
    interface: &mut Interface,
) -> Result<(), String> {
    use paragon_core::gui::load_slot::{add_in_warning_popup, classify_add_in_files, load_add_in_names};

    let load_names = || {
        load_add_in_names(
            saved_add_ins.iter().map(|a| (a.uid.as_str(), a.names.as_slice())),
            &paragon_assets::language(),
        )
    };
    if let Some(game) = ctx.game.as_deref()
        && !module.is_empty()
        && !crate::scripting::module_file_opens(&game.0, module)
    {
        interface.add_in_load.clear();
        let add_ins = load_names();
        if let Some(talks) = ctx.talks.as_deref() {
            interface.module_missing(module, Some(&add_ins), |id| talks.string(id));
        }
        return Err(format!("save {name}: its module {module} cannot be opened"));
    }

    if !interface.add_in_load.warning_accepted && !saved_add_ins.is_empty() {
        let save_names = load_names();
        let records = installed_add_ins_for_load(
            ctx.install.as_deref().map(|i| &*i.0),
            #[cfg(feature = "gui")]
            ctx.tree.as_deref(),
        );
        let classification = classify_add_in_files(&save_names, &records);
        if let Some(popup) = add_in_warning_popup(&classification) {
            if classification.unauthorized_names.is_empty() {
                interface.add_in_load.pending_save = Some(name.to_owned());
                interface.add_in_load.disabled_uids = classification.disabled_uids.clone();
                interface.add_in_load.warning_accepted = false;
            } else {
                interface.add_in_load.clear();
            }
            if let Some(talks) = ctx.talks.as_deref() {
                let first_label = popup.notice.as_ref().map_or(0, |n| n.label);
                interface.show_popup(popup, first_label, |id| talks.string(id));
            }
            let reason = if !classification.unauthorized_names.is_empty() {
                format!("unauthorized add-ins: {}", classification.unauthorized_names.join(", "))
            } else if !classification.missing_names.is_empty() {
                format!("missing add-ins: {}", classification.missing_names.join(", "))
            } else {
                format!("disabled add-ins: {}", classification.disabled_names.join(", "))
            };
            return Err(format!("save {name}: {reason}"));
        }
    }

    if clear_on_ok {
        interface.add_in_load.clear();
    }
    Ok(())
}

fn validate_save_for_load(
    loaded: &LoadedGame,
    ctx: &LoadValidationResources,
    interface: &mut Interface,
) -> Result<(), String> {
    let saved_add_ins = loaded.save.add_ins.as_deref().unwrap_or(&[]);
    validate_save_header(
        &loaded.name,
        &loaded.save.campaign.resource,
        saved_add_ins,
        true,
        ctx,
        interface,
    )
}

fn request_load(
    In(loaded): In<LoadedGame>,
    ctx: LoadValidationResources,
    mut interface: ResMut<Interface>,
    controller: ResMut<GameModeController>,
    mut tracker: ResMut<LoadTracker>,
    mut commands: Commands,
) -> Result<(u64, String), String> {
    validate_save_for_load(&loaded, &ctx, &mut interface)?;
    let area = loaded.save.campaign.entry_area.clone();
    let request_id = tracker.queue(loaded.name.clone(), area.clone());
    commands.insert_resource(PendingLoad::Opened(loaded));
    ask_loading(controller.into(), LoadingRequest::Game { from_save: true });
    Ok((request_id, area))
}

/// File a forced loading request for the mode controller to take.
pub(crate) fn ask_loading(mut controller: Mut<GameModeController>, request: LoadingRequest) {
    controller.set_game_mode(GameMode::Loading, true, Some(ModeData::Loading(request)));
}

/// A save load queued for `GameMode::Loading`: either already opened (`Opened`) or waiting for
/// background `.das` opening (`ByName`) once the loading screen is visible.
#[derive(Resource)]
pub enum PendingLoad {
    Opened(LoadedGame),
    ByName(String),
}

impl PendingLoad {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Opened(loaded) => &loaded.name,
            Self::ByName(name) => name,
        }
    }
}

/// Clears stale add-in retry state and queues the unreadable-save popup (`LoadGameFromSlot` 0x005DA500, TLK 0x5B697).
pub(crate) fn report_unreadable_save(world: &mut World) {
    if let Some(mut interface) = world.get_resource_mut::<Interface>() {
        interface.add_in_load.clear();
    }
    if let Some(talks) = world.get_resource::<Talks>().cloned() {
        world
            .resource_mut::<Interface>()
            .load_game_from_slot_unreadable(|id| talks.string(id));
    }
}

/// Dispatches a GUI save load request consistently across async (`LoadScreen` present and `!load_sync`)
/// and synchronous paths, clearing `Interface::add_in_load` unless `retry` is true (and on unreadable-save errors).
///
/// Matches vanilla `LoadGameFromSlot` (0x005DA500) + `LoadModule` (0x005D95C0): validates readability,
/// campaign module availability, and required add-ins *before* closing `SaveLoad` or entering
/// `GameMode::Loading`, so any unreadable-save or missing/disabled/unauthorized DLC popup appears over the
/// still-open Load screen without throwing the player back to the main menu.
#[cfg(feature = "gui")]
pub(crate) fn dispatch_load(world: &mut World, name: String, retry: bool) {
    if !retry && let Some(mut interface) = world.get_resource_mut::<Interface>() {
        interface.add_in_load.clear();
    }
    let sync = crate::settings::Settings::in_world(world).load_sync;
    let has_load_screen = world.contains_resource::<crate::ui::loadscreen::LoadScreen>();
    if !sync && has_load_screen {
        let saves_dir = crate::settings::Settings::in_world(world).saves_dir.clone();
        let header = match paragon_data::save::savegame::open_header_in(&name, saves_dir.as_deref()) {
            Ok(header) => header,
            Err(e) => {
                report_unreadable_save(world);
                error!("save screen: loading {name}: {e}");
                return;
            }
        };
        if let Err(e) = validate_header_in_world(
            world,
            &name,
            &header.campaign_resource,
            header.add_ins.as_deref().unwrap_or(&[]),
            false,
        ) {
            error!("save screen: loading {name}: {e}");
            return;
        }
        crate::ui::saves::close_screens(world);
        // Defer full `.das` parsing into `ActiveLoad` (`LoadStep::OpenSave`) on `ComputeTaskPool` so the
        // loading screen opens immediately without stalling the main thread.
        queue_load_by_name(world, name.clone());
        info!(
            "save screen: {} async load for {name}",
            if retry { "retrying" } else { "queued" }
        );
    } else {
        // `LoadGameFromSlot` (0x005DA500): a save that cannot be read shows the box (strref 0x5B697) over the
        // still-open Load screen and nothing is loaded; a module that fails to load asks for its own box
        // (`LoadModule` 0x005D95C0, `load_opened`). Only a validated load closes the screens via `into_game`.
        let loaded = match super::open_in(world, &name) {
            Ok(loaded) => load_opened(world, loaded),
            Err(e) => {
                report_unreadable_save(world);
                Err(e)
            }
        };
        match loaded {
            Ok(area) => {
                crate::ui::saves::into_game(world);
                // No SetMode(0) here: the handler's call at 0x006D1FDB is behind `TEST AL, AL` / `JZ` (0x006D1FD3) on
                // `LoadGameFromSlot`'s answer, and that function answers 0 on every path (`XOR AL, AL` at 0x005DA784,
                // its one exit): the proxy's mode and save list are left to the screen's close (`GUISaveLoad::Close`).
                info!("loaded {name} at {area}");
            }
            Err(e) => error!("save screen: loading {name}: {e}"),
        }
    }
}

#[cfg(feature = "gui")]
fn queue_load_by_name(world: &mut World, name: String) -> u64 {
    world.init_resource::<LoadTracker>();
    let request_id = world.resource_mut::<LoadTracker>().queue(name.clone(), String::new());
    world.insert_resource(PendingLoad::ByName(name));
    ask_loading(
        world.resource_mut::<GameModeController>(),
        LoadingRequest::Game { from_save: true },
    );
    request_id
}

fn validate_header_system(
    In((name, module, saved_add_ins, clear_on_ok)): In<(String, String, Vec<paragon_formats::save::SavedAddIn>, bool)>,
    ctx: LoadValidationResources,
    mut interface: ResMut<Interface>,
) -> Result<(), String> {
    validate_save_header(&name, &module, &saved_add_ins, clear_on_ok, &ctx, &mut interface)
}

fn validate_header_in_world(
    world: &mut World,
    name: &str,
    module: &str,
    saved_add_ins: &[paragon_formats::save::SavedAddIn],
    clear_on_ok: bool,
) -> Result<(), String> {
    world
        .run_system_cached_with(
            validate_header_system,
            (name.to_owned(), module.to_owned(), saved_add_ins.to_vec(), clear_on_ok),
        )
        .map_err(|e| format!("save load validation: {e}"))?
}

/// Validates that the opened save's campaign module exists on disk and its add-ins pass classification,
/// surfacing the missing-module or add-in warning dialog if not.
pub(crate) fn validate_opened_save_module(world: &mut World, loaded: &LoadedGame) -> Result<(), String> {
    validate_header_in_world(
        world,
        &loaded.name,
        &loaded.save.campaign.resource,
        loaded.save.add_ins.as_deref().unwrap_or(&[]),
        true,
    )
}

/// A load failed with `code` (`GameModeLoading::FailLoad` 0x006C5A60, core's
/// [`paragon_core::world::World::fail_load`]): the front end filed with the failure's box.
pub(crate) fn fail_game_load(world: &mut World, code: i32) -> LoadFailure {
    RulesWorld::from_ecs_mut(world).fail_load(code)
}

/// The campaign currently mounted in [`crate::world::level::Install`] (normalized for `paragon_assets`, e.g.
/// `"Single Player"`, `"DAO_PRC_EP_1"`, `"DAO_PRC_LEL"`).
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActiveCampaign(pub(crate) String);

impl Default for ActiveCampaign {
    fn default() -> Self {
        Self("Single Player".to_owned())
    }
}

/// Switches the active campaign and rebuilds `Install` + every `Install`-derived cache whenever `target_module`
/// differs (case-insensitively) from [`ActiveCampaign`] OR when add-ins were toggled via `prccontentmanager`.
///
/// When `rebuild_world` is `true` (New Game), also rebuilds the campaign [`RulesWorld`] via
/// [`crate::scripting::world_of_module_with_profile`] and installs it via [`rules::unload_module`] whenever the
/// index was rebuilt or the active module name differs from `target_module`.
///
/// Returns `Ok(true)` if `Install` was rebuilt, `Ok(false)` if the existing `Install` was reused.
pub(crate) fn switch_campaign_if_needed(
    world: &mut World,
    target_module: &str,
    rebuild_world: bool,
) -> Result<bool, String> {
    let index_campaign = crate::scripting::normalize_index_campaign(target_module);
    let module_name = crate::scripting::normalize_module_name(target_module);
    let active = world
        .get_resource::<ActiveCampaign>()
        .map_or_else(paragon_assets::campaign, |c| c.0.clone());
    #[cfg(feature = "gui")]
    let add_ins_dirty = world
        .get_resource::<crate::ui::gui::SharedTree>()
        .is_some_and(|tree| std::mem::take(&mut tree.lock().add_ins_dirty));
    #[cfg(not(feature = "gui"))]
    let add_ins_dirty = false;

    let needs_index_rebuild = !active.eq_ignore_ascii_case(&index_campaign) || add_ins_dirty;
    if needs_index_rebuild {
        let Some(game) = world.get_resource::<GameDir>().map(|g| g.0.clone()) else {
            world.insert_resource(ActiveCampaign(index_campaign));
            return Ok(false);
        };
        paragon_assets::set_campaign(&index_campaign);
        let cache = std::env::temp_dir().join("paragon-index");
        let documents = paragon_assets::profile_folder().filter(|d| d.is_dir());
        let copies = crate::settings::Settings::in_world(world)
            .startup
            .addins
            .clone()
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(|d| std::path::PathBuf::from(d).join("Paragon").join("addins"))
                    .filter(|d| d.is_dir())
            });
        let new_index = paragon_assets::Index::build_for_campaign_with_copies(
            &game,
            documents.as_deref(),
            Some(&cache),
            copies.as_deref(),
            &index_campaign,
        )
        .map_err(|e| format!("campaign {index_campaign}: failed to build install index: {e}"))?;
        if let Some(old_install) = world.get_resource::<crate::world::level::Install>() {
            new_index.copy_mod_overlays_from(&old_install.0);
        }
        let packages = new_index.packages().to_vec();
        let new_install = std::sync::Arc::new(new_index);
        world.insert_resource(crate::world::level::Install(new_install.clone()));

        if let Some(talks) = world.get_resource_mut::<Talks>() {
            talks.reload(new_install.clone());
        } else {
            world.insert_resource(Talks::new(new_install.clone()));
        }
        crate::world::level::clear_install_caches(world);
        crate::scripting::refresh_script_host_now(world);
        #[cfg(feature = "gui")]
        {
            if let Some(cache) = world.get_resource::<crate::ui::gui::MovieCache>().cloned() {
                cache.reset();
                if let Some(names) = world.get_resource::<crate::ui::gui::MovieNames>() {
                    crate::ui::gui::preconvert_movies(cache, new_install.clone(), names.0.clone());
                }
            }
            if let Some(mut chargen) = world.get_resource_mut::<crate::ui::gui::chargen_messages::CharGenState>() {
                *chargen = crate::ui::gui::chargen_messages::CharGenState::default();
            }
        }
        if let Some(mut mixer) = world.get_resource_mut::<crate::audio::mixer::Mixer>() {
            mixer.set_bank(std::sync::Arc::new(crate::audio::soundbank::SoundBank::from_install(
                new_install.clone(),
            )));
            mixer.settings = crate::audio::mixer::read_sound_settings(&new_install);
        }
        if world.contains_resource::<crate::audio::Voices>() {
            let voice = crate::settings::Settings::in_world(world).voice;
            world.insert_resource(crate::audio::Voices::from_install(voice, new_install));
        }
        world.insert_resource(ActiveCampaign(index_campaign.clone()));
        info!(module=%index_campaign, ?packages, "campaign mounted");
    }

    if rebuild_world {
        let current_module = world
            .get_resource::<paragon_core::world::area_list::ModuleLists>()
            .map_or_default(|lists| lists.module_name.as_str());
        let needs_world_rebuild = needs_index_rebuild || !current_module.eq_ignore_ascii_case(&module_name);
        if needs_world_rebuild
            && let (Some(game), Some(install)) = (
                world.get_resource::<GameDir>().map(|g| g.0.clone()),
                world
                    .get_resource::<crate::world::level::Install>()
                    .map(|i| i.0.clone()),
            )
        {
            // The held menu scene and its object IDs belong to the outgoing campaign.
            let stage = world
                .get_resource::<crate::world::level::ModuleLoaded>()
                .filter(|module| module.held)
                .map(|_| Area::read(&install, paragon_core::world::area::DEFAULT_CHAR_STAGE_NAME))
                .transpose()?;
            let profile = crate::save::profile::profile_file_in(world);
            let fresh = crate::scripting::world_of_module_with_profile(&game, &install, &profile, &module_name);
            if stage.is_some() {
                teardown_session(world);
            }
            rules::unload_module(world, fresh);
            clear_area_list(world);
            if let Some(area) = stage {
                spawn_held_stage(world, area)?;
            }
        }
    }

    Ok(needs_index_rebuild)
}

/// Steps 1..0xC of a new game's module load (`UpdateGameLoad` 0x006C76F0 for kind 8): reset play time (step 1),
/// queue the module's load events (step 8), load the player (step 0xB), and apply `LoadPhase::NewSave` (step 0xC,
/// 0x006C7F70) so a plain new game becomes interruptible before the next frame's `AreaList` phase.
/// Returns `false` if the load failed (already recorded via `fail_load`).
pub(crate) fn new_game_module_and_player(world: &mut World) -> bool {
    use crate::world::level::module_events::{ModuleLoaded, send_module_events};
    use paragon_core::gui::mode_effects::{FAIL_CHARACTER, FAIL_LOAD_AREA, LoadPhase};

    #[cfg(feature = "gui")]
    let requested_module = world
        .get_resource::<crate::ui::gui::SharedTree>()
        .and_then(|tree| tree.lock().requested_module.take())
        .unwrap_or_else(|| crate::scripting::SINGLE_PLAYER_MODULE.to_owned());
    #[cfg(not(feature = "gui"))]
    let requested_module = crate::scripting::SINGLE_PLAYER_MODULE.to_owned();

    if let Err(e) = switch_campaign_if_needed(world, &requested_module, true) {
        let failure = fail_game_load(world, FAIL_LOAD_AREA);
        warn!(
            "new game: campaign switch to {requested_module} failed ({e}; {:?})",
            failure.reason
        );
        return false;
    }

    if let Some(mut module) = world.get_resource_mut::<ModuleLoaded>() {
        module.held = false;
        module.sent = true;
    }
    let step = |w: &mut RulesWorld| -> bool {
        if !paragon_core::game::party::player::load_from_savegame(w) {
            // step 0xB, CALL 0x0069DBB0 at 0x006C7F2B
            let failure = w.fail_load(FAIL_CHARACTER);
            warn!(
                "new game: the party's hero is not made ({})",
                failure.reason.unwrap_or_default()
            );
            return false;
        }
        // Step 0xC (`LoadPhase::NewSave`, 0x006C7F70): set interruptible when no start cutscene or start area was
        // requested (+0x149 clear) and not a saved game (+0x68 clear).
        let cutscene_queued = w
            .game_mode_controller()
            .requests()
            .iter()
            .any(|r| matches!(r.data, Some(paragon_core::gui::ModeData::Cutscene { .. })));
        let start_arrival = cutscene_queued || w.area_transition_asked().is_some();
        w.update_game_load_phase(LoadPhase::NewSave, start_arrival);
        true
    };
    let ran = rules::with_scripts(world, |w, install, cache, talks| {
        w.reset_play_time(); // step 1, CALL at 0x006C7892
        send_module_events(w, false, install, cache, talks); // step 8, CALL 0x00605430 at 0x006C7B83
        step(w)
    });
    if let Some(ok) = ran {
        ok
    } else {
        let w = rules::rules_mut(world);
        w.reset_play_time();
        step(w)
    }
}

/// Steps 0xD..0x17 of a new game's module load (`UpdateGameLoad` 0x006C76F0 for kind 8): clear the interruptible
/// byte at `LoadPhase::AreaList` (0x006C7F9F), place the party in the shown area (step 0x15), and begin the area's
/// load steps (step 0x17).
pub(crate) fn new_game_area_list_and_finish(world: &mut World) {
    use paragon_core::gui::mode_effects::{FAIL_LOAD_AREA, LoadPhase};

    rules::rules_mut(world).update_game_load_phase(LoadPhase::AreaList, false);
    let Some(area) = live_shown_area(world) else {
        let failure = fail_game_load(world, FAIL_LOAD_AREA);
        warn!("new game: no live area to arrive in ({:?})", failure.reason);
        return;
    };
    crate::world::level::area_contents::finish_arrival(world, area);
    crate::mods::cosave::load_cosave(world, None);
    info!("new game: the module loaded");
}

/// Phase 2 (`BackgroundPrep`) for a saved game load: read the area, apply the save overlay / graphics detail
/// creature selection, read the area colour grade, and parse the walk grid on the compute task pool.
pub(crate) fn spawn_save_background_prep(
    world: &World,
    loaded: &LoadedGame,
) -> bevy::tasks::Task<Result<PreparedAreaLoad, String>> {
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let definitions = world
        .get_resource::<crate::world::level::MaterialDefinitions>()
        .map(|d| d.0.clone());
    let save = loaded.save.clone();
    let raw = loaded.raw.clone();
    let detail = world.resource::<Interface>().graphics_detail_level;
    let collision_enabled = !crate::settings::Settings::in_world(world).no_ground;
    bevy::tasks::ComputeTaskPool::get_or_init(Default::default).spawn(async move {
        paragon_assets::profile::on_pool(move || {
            let mut area = Area::read(&install, &save.campaign.entry_area)?;
            // The creatures the graphics detail chooses (CCArea::ReadCreatureList 0x00683820, ClientOptions +0x4F0; #438).
            area.apply_saved_or_select(save.area(&area.tag), raw, detail);
            let mut prepared =
                PreparedAreaLoad::prepare_level(&install, definitions.as_deref(), area, collision_enabled)?;
            prepared.area_assets = definitions.as_deref().map(|defs| {
                crate::world::level::area_contents::prepare_area_assets_off_thread(&install, defs, &prepared.area)
            });
            Ok(prepared)
        })
    })
}

/// Shared teardown run before replacing the active module world (save load or exit to start menu):
/// drops queued conversation requests and stale dialogue input, releases any active or finished
/// cutscene (including script cutscenes and their crust `Acting` entities), resets session-scoped
/// bark and cutscene state so stale IDs/scripts cannot leak into the next world, and despawns level entities.
fn teardown_session(world: &mut World) {
    crate::conversation::dialogue::open_conversation::let_go_requests(world);
    if let Some(mut input) = world.get_resource_mut::<crate::conversation::dialogue::DialogueInput>()
        && input.0.is_some()
    {
        input.0 = None;
    }
    crate::conversation::cutscene::loading::let_go_session(world);
    if let Some(mut barks) = world.get_resource_mut::<crate::conversation::dialogue::barks::Barks>() {
        *barks = Default::default();
    }
    crate::conversation::cutscene::end_session(world);
    crate::world::transition::despawn_level(world);
}

/// Install the saved state kept by the host before either startup or an in-game load builds the level.
/// Keep the party's animation rows until each creature is drawn, including companions left in camp.
///
/// No start is asked for the hero: its place is the one its record gave it in the rules' world (position, all three
/// axes, and orientation), which the party's placement keeps and the area's load steps may change before the hero is
/// drawn there (`crate::world::level::spawn_character`).
pub(crate) fn install_saved_game(world: &mut World, loaded: LoadedGame) {
    use crate::world::level::{ModuleLoaded, StartAt};

    let save = &loaded.save;
    world.insert_resource(ModuleLoaded::RESTORED);
    world.insert_resource(StartAt::default());
    let tree = match loaded.raw.clone() {
        Some(raw) => SaveTree::of_file(save.clone(), raw),
        None => SaveTree::of(save.clone()),
    };
    world.insert_resource(tree);
    world.insert_resource(crate::scripting::performer::play_rows::LoopingRows::of_party(save));
    world.insert_resource(crate::save::savewrite::HeroFolder::default()); // the save's own folder is the game's (0x006460E0)
    world.insert_resource(loaded);
}

/// Teardown and level spawn step of a saved game load's atomic swap, following `DAOrigins.exe`'s
/// `GameModeLoading::UpdateGameLoad` (`0x006C76F0`) order: tear down the previous session and run
/// `CClientExoApp::UnloadModule` (`0x006C78CB`) first, then restore the save (`0x5`..`0x10`) directly
/// on the live world (already in `GameMode::Loading` with live `g_ClientOptions`, `Randoms`, and
/// `Achievements`), populate area resources, and spawn the level.
///
/// On failure returns `(code, message, already_failed)`: when step `0xB` failed inside `restore_world`,
/// `World::fail_load(FAIL_CHARACTER)` has already run on the live world and `already_failed` carries its
/// [`LoadFailure`] so callers do not call `fail_load` a second time.
pub(crate) fn teardown_and_level_from_save(
    world: &mut World,
    loaded: LoadedGame,
    area: Area,
    grade: Option<crate::render::grade::AreaGrade>,
    level_assets: Option<crate::world::level::layout::PreparsedLevel>,
) -> Result<(), (i32, String, Option<LoadFailure>)> {
    use crate::world::level::{AreaToShow, Install, LevelBounds, LevelName};

    let install = world.resource::<Install>().0.clone();
    // The conversations asked and waiting go with the world (#245: Jowan's wake-up, asked in the mage origin's tower
    // behind its opening cutscene, was taken in Flemeth's hut once the save was loaded, its owner's id another object's
    // there); the conversation and the cut that were playing were left by their modes' leaves before the loading mode
    // was entered (`GameModeController::SwitchMode` 0x00641D30), so a line's cut is all that can remain.
    let now = world.resource::<Time>().elapsed_secs_f64();
    let frame_clock = world.resource::<Time<crate::frame::Frame>>().elapsed_secs_f64();
    let game = world.resource::<GameDir>().0.clone();
    let talks = world.resource::<crate::conversation::dialogue::talks::Talks>().clone();
    let profile = crate::save::profile::profile_file_in(world);
    let cache = world
        .get_resource::<crate::scripting::ScriptCache>()
        .cloned()
        .unwrap_or_default();
    let module_name = crate::scripting::normalize_module_name(&loaded.save.campaign.resource);
    let mut incoming = crate::scripting::world_of_module_with_profile(&game, &install, &profile, &module_name);
    incoming
        .ecs_mut()
        .get_resource_or_init::<crate::creature::character::HeroMorphs>()
        .embed_morph(loaded.save.hero.as_ref().map_or_default(|h| h.morph.clone()));
    // Step 1 (`GameLoadUnloadModule`, 0x006C78CB -> `CClientExoApp::UnloadModule` 0x005D6A50):
    // unload the old module into the incoming campaign's blank module first, preserving process-wide
    // state (`GameMode::Loading`, `g_ClientOptions`, `Randoms`, `Achievements`, `FrameClock`, `SaveMarks`).
    teardown_session(world);
    rules::unload_module(world, incoming);
    // Steps 5..0x10 (`UpdateGameLoad`, 0x006C76F0): restore world timer, module state, hero (`0xB` EQUIP),
    // and party (`0x10`) directly on the live world so every load-time script observes `GameMode::Loading` (9)
    // and live process-wide state.
    if let Some(failure) = crate::save::savegame::world_restore::restore_world_in_place(
        rules::rules_mut(world),
        &install,
        &talks,
        &loaded.save,
        (now, Some(frame_clock)),
        &cache,
    ) {
        // Match `GameModeLoading::FailLoad` (0x006C5A60): unload the partial module (`UnloadModule` preserves
        // `loading_error`, `loading_kind`, and the `GameMode::Pregame` request queued by `fail_load`).
        rules::unload_module(world, RulesWorld::default());
        return Err((
            paragon_core::gui::mode_effects::FAIL_CHARACTER,
            format!("failed to restore the hero of {}", loaded.name),
            Some(failure),
        ));
    }
    // Step 0xD (`LoadPhase::AreaList`, 0x006C7F9F): ensure interruptible is clear as area loading begins.
    rules::rules_mut(world).update_game_load_phase(paragon_core::gui::mode_effects::LoadPhase::AreaList, false);
    // The process keeps g_selectedTarget across module loads. Core and the HUD resolve the id
    // against the newly loaded objects (GetObjectById, 0x00711B50).
    clear_area_list(world);
    install_saved_game(world, loaded);
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    // The game loaded is played through its explore camera, behind the hero (#180): a load into the level viewer's
    // free camera left it where the viewer had it, over the level's middle.
    world.resource_mut::<crate::camera::GameCamera>().set_on(true);
    world.insert_resource(AreaToShow(Some(area)));
    spawn_prepared_level(world, level_assets).map_err(|e| {
        (
            paragon_core::gui::mode_effects::FAIL_LOAD_AREA,
            format!("load: {e}"),
            None,
        )
    })
}

/// Runs `spawn_level` with optional off-thread [`PreparsedLevel`] assets. Shared by save loads and area transitions.
pub(crate) fn spawn_prepared_level(
    world: &mut World,
    level_assets: Option<crate::world::level::layout::PreparsedLevel>,
) -> Result<(), String> {
    world
        .run_system_cached_with(crate::world::level::spawn_level, level_assets)
        .map_err(|e| format!("level: {e}"))
}

/// Spawns the playable hero drawing unless `Settings::no_character` is set.
/// Shared by save loads, area transitions, and the start-menu stage.
pub(crate) fn spawn_hero_character(world: &mut World) -> Result<(), String> {
    if !crate::settings::Settings::in_world(world).no_character {
        world
            .run_system_cached(crate::world::level::spawn_character)
            .map_err(|e| format!("character: {e}"))?;
    }
    Ok(())
}

/// Final step of a saved game load's atomic swap: spawn the hero character and load any mod cosave.
pub(crate) fn finish_save_load(
    world: &mut World,
    name: &str,
    cosave_path: Option<&std::path::Path>,
) -> Result<(), String> {
    spawn_hero_character(world).map_err(|e| format!("load: {e}"))?;
    crate::mods::cosave::load_cosave(world, cosave_path);
    let loaded = world.get_resource::<LoadedGame>();
    let area = loaded.map(|l| l.save.campaign.entry_area.as_str());
    let bytes = loaded.and_then(|l| l.raw.as_ref()).map(|r| r.bytes.len());
    info!(slot = name, area, bytes, "save loaded");
    Ok(())
}

/// Back to the start menu (the Escape menu's Quit, `ExitToStartMenuMessage`; creation's own exit): the game let go as a
/// load lets it go, the script world made again as a new game's (the campaign's, the hero default_player's), and the
/// stage the menu and creation are over built again, its module's events held until New Game (the engine unloads the
/// module and goes to the pregame mode, which shows the start menu; DAOLib dev/GUI.md).
#[cfg(feature = "gui")]
pub fn start_over(world: &mut World) -> Result<(), String> {
    use crate::conversation::dialogue::open_conversation::Dialogue;
    use crate::world::level::Install;
    if world.resource::<Dialogue>().mode.holds_conversation() {
        // Stopping can release participants and run the ended conversation's action against the old world.
        let mut dialogue = std::mem::take(&mut *world.resource_mut::<Dialogue>());
        dialogue.stop(world);
        *world.resource_mut::<Dialogue>() = dialogue;
    }
    teardown_session(world);
    // `GameModePregame::Enter` (0x0064CB50) -> `CClientExoApp::UnloadModule` (0x005D6A50) unloads the outgoing
    // module and its talk table so DLC campaign resources never bleed into the start menu.
    switch_campaign_if_needed(world, crate::scripting::SINGLE_PLAYER_MODULE, false)?;
    let install = world.resource::<Install>().0.clone();
    let area = Area::read(&install, paragon_core::world::area::DEFAULT_CHAR_STAGE_NAME)?;
    let game = &world.resource::<GameDir>().0;
    let profile = crate::save::profile::profile_file_in(world);
    let fresh = crate::scripting::world_of_module_with_profile(
        game,
        &install,
        &profile,
        crate::scripting::SINGLE_PLAYER_MODULE,
    );
    // A new game goes on with the process's random streams and the profile's achievements: the unload carries them
    // over. CALL 0x005D6A50 at 0x0064CB9F (the pregame mode's enter) and 0x006C5B2D (a failed load).
    rules::unload_module(world, fresh);
    clear_area_list(world);
    let result = spawn_held_stage(world, area);
    crate::world::transition::purge_allocator();
    result
}

fn clear_area_list(world: &mut World) {
    world.insert_resource(ShownArea::default());
    world.insert_resource(crate::world::area::KeptAreas::default());
    world.insert_resource(crate::world::area::Fixtures::default());
}

fn live_shown_area(world: &World) -> Option<u32> {
    let id = world.get_resource::<ShownArea>()?.0?;
    rules::rules(world)
        .get(id)
        .filter(|o| o.kind == ObjectType::Area)
        .map(|_| id)
}

/// Build the shared menu stage without starting the module or sending arrival events.
fn spawn_held_stage(world: &mut World, area: Area) -> Result<(), String> {
    use crate::world::level::{AreaToShow, Install, LevelBounds, LevelName, ModuleLoaded, StartAt};
    let install = world.resource::<Install>().0.clone();
    world.insert_resource(ModuleLoaded {
        held: true,
        ..Default::default()
    });
    world.remove_resource::<LoadedGame>();
    world.insert_resource(crate::save::savewrite::HeroFolder::default()); // a new game has no hero folder (0x006460E0)
    world.insert_resource(SaveTree::default());
    world.insert_resource(crate::scripting::performer::play_rows::LoopingRows::default());
    let grade = area
        .area_id
        .and_then(|id| crate::render::grade::of_area(&install, id).ok());
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(StartAt::default());
    world.insert_resource(AreaToShow(Some(area)));
    spawn_scene(world, "start menu")?;
    live_shown_area(world).ok_or("character stage was not built")?;
    Ok(())
}

fn spawn_scene(world: &mut World, operation: &str) -> Result<(), String> {
    world
        .run_system_cached_with(crate::world::level::spawn_level, None)
        .map_err(|e| format!("{operation}: level: {e}"))?;
    world
        .run_system_cached_with(crate::movement::walk::grid_overlay::read_grid, None)
        .map_err(|e| format!("{operation}: walk grid: {e}"))?;
    world
        .run_system_cached(crate::world::level::spawn_area)
        .map_err(|e| format!("{operation}: area: {e}"))?;
    spawn_hero_character(world).map_err(|e| format!("{operation}: {e}"))?;
    Ok(())
}

/// Areas written into the save tree and let go, as a swap to another list does to every area of the list it leaves
/// (`UpdateAreaListSwap` 0x006C8800: step 3 `CSAreaList::PrepareSaveStructs`, step 4 `WriteNextAreaToSave` one area a
/// frame, each `CCArea::WriteToSave` 0x00683C80; then step 5 `CCModule::DropAreaList`, whose `CSAreaList::~CSAreaList`
/// 0x006FBEE0 destroys each area with its contents: core's `drop_area_list`). The area shown gives its audio from the
/// audio host, another area of the list its load's audio; the rooms seen are each area's own. Answers the tags written.
pub fn leave_areas(world: &mut World, areas: &[u32]) -> Vec<String> {
    use crate::world::area::{Fixtures, KeptAreas};

    // The shown area's audio is taken while the areas kept still name its sound objects.
    let shown = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
    let shown_audio = crate::save::capture::audio_state::of(world);
    // Each creature's looping animation, its body's next row, as `CCArea::WriteToSave` writes it with the creature
    // (`CCObject::SaveToStruct` 0x00697EE0, 0x00697FB2): a creature seated in an area left sits when it comes back
    // (#571).
    let looping = crate::save::capture::looping::snapshot(world);
    world.init_resource::<Fixtures>();
    world.init_resource::<KeptAreas>();
    world.init_resource::<SaveTree>();
    let mut left = Vec::new();
    for &area in areas {
        if !world
            .resource::<Objects>()
            .entity(area)
            .and_then(|entity| world.get::<Object>(entity))
            .is_some_and(|a| a.kind == ObjectType::Area)
        {
            continue;
        }
        let rules = RulesWorld::from_ecs(world);
        let Some(mut saved) = crate::save::capture::area_record::area_of_with_commands(
            rules,
            area,
            world.resource::<Fixtures>(),
            &|_, _| None,
            rules.save_marks().writing(),
        ) else {
            continue;
        };
        if !saved.whole
            && let Some(before) = world.resource::<SaveTree>().area(&saved.tag)
        {
            crate::save::capture::audio_state::keep_audio(&mut saved, &before);
        }
        if Some(area) == shown {
            if let Some(audio) = &shown_audio {
                audio.apply(&mut saved);
            }
        } else if let Some(kept) = world.resource::<KeptAreas>().0.get(&area) {
            crate::save::capture::audio_state::of_kept(world, kept).apply(&mut saved);
        }
        looping.apply_area(&mut saved);
        let (created, placeables) = (saved.creatures.len(), saved.placeables.len());
        let tag = saved.tag.clone();
        world.resource_mut::<SaveTree>().write(saved);
        info!("area {tag} left: {created} creatures and {placeables} placeables written to the save tree");
        left.push(tag);
    }
    // Then the list dropped, every area of it destroyed with its objects (core's `drop_area_list`, step 5); its
    // triggers' shapes and what was kept of it go with them.
    // Core tears down commands, effects and area membership, including script-side exit events.
    let gone = paragon_core::world::transition::drop_area_list(RulesWorld::from_ecs_mut(world), areas);
    info!("area list left: {} objects let go", gone.len());
    let mut fixtures = world.resource_mut::<Fixtures>();
    for id in &gone {
        fixtures.triggers.remove(id);
    }
    for area in areas {
        fixtures.areas.remove(area);
    }
    let mut kept = world.resource_mut::<KeptAreas>();
    for area in areas {
        kept.0.remove(area);
    }
    // Nor is a row kept for a creature let go: its struct in the tree holds it.
    if let Some(mut rows) = world.get_resource_mut::<crate::scripting::performer::play_rows::LoopingRows>() {
        for id in &gone {
            rows.0.forget(*id);
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;
    use paragon_core::world::ActiveHero;
    use paragon_formats::save::Save;
    use std::sync::Arc;

    /// A new game's first transition leaves no area (the hero is in none): the save tree must still be there for the
    /// area entered to read.
    #[test]
    fn leaving_no_area_keeps_the_save_tree() {
        let mut world = bevy::ecs::world::World::new();
        rules::rules_into(&mut world, paragon_core::world::World::default());
        world.init_resource::<SaveTree>();
        assert!(leave_areas(&mut world, &[]).is_empty());
        assert!(world.get_resource::<SaveTree>().is_some());
    }

    /// An area's store is let go when the area is left: it is saved once and made again from that one on each return,
    /// not kept beside it (stores doubled with each visit).
    #[test]
    fn a_store_does_not_double_when_an_area_is_left_again() {
        let mut bevy_world = bevy::ecs::world::World::new();
        let mut script = paragon_core::world::World::default();
        let area_id = {
            let w = &mut script;
            let area = w.add(
                ObjectType::Area,
                "tst_area",
                "tst_area",
                0,
                paragon_core::math::Vec3::ZERO,
            );
            let hero = w.hero();
            w.put_in_area(hero, area);
            w.add(
                ObjectType::Store,
                "store_tst",
                "store_tst",
                area,
                Vec3::new(4.0, 5.0, 0.0).core(),
            );
            area
        };
        rules::rules_into(&mut bevy_world, script);
        bevy_world.init_resource::<SaveTree>();
        assert_eq!(leave_areas(&mut bevy_world, &[area_id]), ["tst_area"]);
        let tree = bevy_world.resource::<SaveTree>();
        assert_eq!(tree.area("tst_area").expect("written").stores.len(), 1);
        assert!(
            bevy_world.resource::<Objects>().iter().all(|(_, entity)| bevy_world
                .get::<Object>(entity)
                .is_none_or(|o| o.kind != ObjectType::Store)),
            "the store is let go with its area {area_id}"
        );
    }

    /// Fixture: the entry area of a save that no install has.
    const NO_SUCH_AREA: &str = "paragon_no_such_area";

    /// Enters `GameMode::Loading` for a pending save load and drives `run_world_load` synchronously.
    fn run_pending_save_load(world: &mut World) {
        world.insert_resource(crate::settings::Settings {
            load_sync: true,
            ..Default::default()
        });
        let w = rules::rules_mut(world);
        w.ask_game_load();
        w.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        crate::world::transition::run_world_load(world);
    }

    /// When a saved game's load is refused because its entry area cannot be read (`GameModeLoading::UpdateGameLoad`
    /// 0x006C76F0 failing, `FailLoad` 0x006C5A60), the world shall be the one the load found: the same objects under
    /// the same ids, the same hero, the level shown still standing; only the failure is recorded.
    #[test]
    fn a_refused_load_leaves_the_world_it_found() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = bevy::ecs::world::World::new();
        world.insert_resource(crate::world::level::Install(install));
        world.insert_resource(crate::world::level::GameDir(std::env::temp_dir()));
        rules::rules_into(&mut world, paragon_core::world::World::default());
        let objects: Vec<_> = world.resource::<Objects>().iter().collect();
        let hero = world.resource::<ActiveHero>().0;
        let level = world.spawn(crate::world::level::LevelRoot).id();
        let save = Save::from_parts(
            paragon_formats::save::SavedCampaign {
                entry_area: NO_SUCH_AREA.into(),
                ..Default::default()
            },
            Default::default(),
            Default::default(),
            Vec::new(),
            0,
            0,
        );
        world.insert_resource(PendingLoad::Opened(LoadedGame {
            name: "refused".into(),
            save: Arc::new(save),
            raw: None,
        }));
        run_pending_save_load(&mut world);
        assert_eq!(world.resource::<Objects>().iter().collect::<Vec<_>>(), objects);
        assert_eq!(world.resource::<ActiveHero>().0, hero);
        assert!(world.get_entity(level).is_ok(), "the level shown stands");
        assert_eq!(
            world.resource::<Interface>().loading_error,
            paragon_core::gui::mode_effects::FAIL_LOAD_AREA
        );
    }

    #[test]
    fn load_tracker_tracks_queued_in_progress_loaded_failed_and_interrupted() {
        let mut tracker = LoadTracker::default();
        assert!(!tracker.is_pending());
        assert!(tracker.latest().is_none());

        let id1 = tracker.queue("Hero/Slot_1".into(), "lot100ar_lothering".into());
        assert_eq!(id1, 1);
        assert!(tracker.is_pending());
        assert_eq!(tracker.latest().unwrap().outcome, LoadOutcome::Queued);

        assert_eq!(tracker.take_pending(), Some(id1));
        assert!(tracker.is_pending());
        assert_eq!(tracker.latest().unwrap().outcome, LoadOutcome::InProgress);

        // Queueing a second load supersedes the in-progress one.
        let id2 = tracker.queue("Hero/Slot_2".into(), "den500ar_market".into());
        assert_eq!(id2, 2);
        assert!(tracker.is_pending());
        assert_eq!(tracker.latest().unwrap().request_id, id2);
        assert_eq!(tracker.latest().unwrap().outcome, LoadOutcome::Queued);

        // Finishing the older id1 must not overwrite the newer id2.
        tracker.finish(Some(id1), LoadOutcome::Loaded);
        assert_eq!(tracker.latest().unwrap().request_id, id2);
        assert_eq!(tracker.latest().unwrap().outcome, LoadOutcome::Queued);

        assert_eq!(tracker.take_pending(), Some(id2));
        tracker.finish(
            Some(id2),
            LoadOutcome::Failed {
                error: "missing area".into(),
                code: paragon_core::gui::mode_effects::FAIL_LOAD_AREA,
            },
        );
        assert!(!tracker.is_pending());
        assert_eq!(
            tracker.latest().unwrap().outcome,
            LoadOutcome::Failed {
                error: "missing area".into(),
                code: paragon_core::gui::mode_effects::FAIL_LOAD_AREA,
            }
        );
    }

    #[test]
    fn walk_grid_optional_distinguishes_gridless_cinematic_from_corrupt_arl() {
        // Corrupt non-GFF4 bytes must fail so a playable save cannot silently report success without a grid.
        assert!(crate::movement::walkgrid::read_optional(b"NOT_A_GFF4").is_err());

        // A valid GFF4 file without PATHFIND_EXPORT/GRID_AREA (such as a gridless cinematic layout) is `Ok(None)`.
        let valid_gff_without_grid = paragon_formats::save::blank();
        assert!(
            crate::movement::walkgrid::read_optional(&valid_gff_without_grid)
                .expect("valid GFF4 without walk grid should be Ok(None)")
                .is_none()
        );

        // If the local install is present, verify the shipped City Gates cutscene layout (`den510c.arl`) is preserved
        // as a legitimate gridless cinematic layout, and that overriding a playable area's `.arl` with corrupt bytes
        // fails the save load before tearing down the live world.
        let Some(install) = crate::test_support::install() else {
            return;
        };
        if let Ok(den510c) = install.read("den510c.arl") {
            assert!(
                crate::movement::walkgrid::read_optional(&den510c)
                    .expect("den510c is a legitimate gridless cinematic layout")
                    .is_none()
            );
        }
        // Build an isolated scratch index containing a real playable area `.are` paired with a corrupt `.arl`
        // so we exercise the full save-load failure path without modifying the shared test install.
        let Ok(area) = Area::read(&install, "lot100ar_lothering") else {
            return;
        };
        let Ok(are_bytes) = install.read("lot100ar_lothering.are") else {
            return;
        };
        let scratch_game = std::env::temp_dir().join(format!("paragon-corrupt-arl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch_game);
        let override_dir = scratch_game.join("packages").join("core").join("override");
        std::fs::create_dir_all(&override_dir).unwrap();
        std::fs::write(override_dir.join("lot100ar_lothering.are"), &are_bytes).unwrap();
        let corrupt_arl = format!("{}.arl", area.layout.to_ascii_lowercase());
        std::fs::write(override_dir.join(&corrupt_arl), b"CORRUPT_ARL_BYTES").unwrap();
        let isolated_install = Arc::new(paragon_assets::Index::build(&scratch_game, None, None).unwrap());

        let mut world = bevy::ecs::world::World::new();
        world.insert_resource(crate::world::level::Install(isolated_install));
        world.insert_resource(crate::world::level::GameDir(std::env::temp_dir()));
        world.init_resource::<LoadTracker>();
        rules::rules_into(&mut world, paragon_core::world::World::default());
        let level = world.spawn(crate::world::level::LevelRoot).id();
        let save = Save::from_parts(
            paragon_formats::save::SavedCampaign {
                entry_area: "lot100ar_lothering".into(),
                ..Default::default()
            },
            Default::default(),
            Default::default(),
            Vec::new(),
            0,
            0,
        );
        let req_id = world
            .resource_mut::<LoadTracker>()
            .queue("corrupt_grid".into(), "lot100ar_lothering".into());
        world.insert_resource(PendingLoad::Opened(LoadedGame {
            name: "corrupt_grid".into(),
            save: Arc::new(save),
            raw: None,
        }));
        run_pending_save_load(&mut world);

        assert!(
            world.get_entity(level).is_ok(),
            "previous level must remain intact on grid parse failure"
        );
        assert_eq!(
            world.resource::<Interface>().loading_error,
            paragon_core::gui::mode_effects::FAIL_LOAD_AREA
        );
        let record = world.resource::<LoadTracker>().latest().expect("recorded");
        assert_eq!(record.request_id, req_id);
        assert!(
            matches!(record.outcome, LoadOutcome::Failed { code, .. } if code == paragon_core::gui::mode_effects::FAIL_LOAD_AREA),
            "expected Failed outcome for corrupt walk grid, got {:?}",
            record.outcome
        );
        let _ = std::fs::remove_dir_all(&scratch_game);
    }

    /// Real-install verification (gated on `PARAGON_GAME` / GOG install, zero keys printed):
    /// - `startmenu2.gfx`, `newgame.gfx`, `prccontentmanager.gfx` are readable from the install.
    /// - Switching to `DAO_PRC_EP_1` mounts `core_ep1`, preserves runtime mod overlays, reloads Awakening `.tlk`
    ///   strings, clears `ScriptCache`, and builds the Awakening campaign world cleanly.
    /// - A subsequent same-campaign call is a no-op (`Ok(false)`), and switching back to `Single Player` unmounts
    ///   `core_ep1` cleanly.
    #[test]
    fn real_install_campaign_switch_to_awakening_and_back() {
        use crate::render::vfx::asset::EffectLibrary;

        let game = paragon_assets::game_install();
        if !game.join("bin_ship").join("DAOrigins.exe").is_file() {
            return;
        }
        let cache = std::env::temp_dir().join("paragon-index");
        let base_index =
            paragon_assets::Index::build_for_campaign(&game, None, Some(&cache), "Single Player").expect("base index");
        for movie in ["startmenu2.gfx", "newgame.gfx", "prccontentmanager.gfx"] {
            let bytes = base_index.read(movie).unwrap_or_else(|e| panic!("read {movie}: {e}"));
            assert!(!bytes.is_empty(), "{movie} should be non-empty");
        }
        assert!(base_index.whole("DAO_PRC_EP_1"), "Awakening should be wholly readable");
        assert!(
            base_index.whole("DAO_PRC_CP_2"),
            "Stone Prisoner should be wholly readable"
        );
        assert!(
            base_index.packages().is_empty(),
            "base campaign has no expansion packages"
        );

        // Attach a synthetic runtime mod overlay and verify campaign switching preserves it.
        base_index.add_virtual_file("test_mod", "paragon_stage2_probe.txt", b"overlay-ok".to_vec());
        assert_eq!(base_index.read("paragon_stage2_probe.txt").unwrap(), b"overlay-ok");

        let base_install = Arc::new(base_index);
        let talks = Talks::new(base_install.clone());
        let script_cache = crate::scripting::ScriptCache::default();
        let mut world = bevy::ecs::world::World::new();
        world.insert_resource(crate::world::level::GameDir(game.clone()));
        world.insert_resource(crate::world::level::Install(base_install));
        world.insert_resource(ActiveCampaign("Single Player".into()));
        world.insert_resource(talks.clone());
        world.insert_resource(script_cache);
        world.init_resource::<crate::world::level::pictures::PictureStats>();
        world.insert_resource(crate::settings::Settings::default());
        let base_rules =
            crate::scripting::world_of_campaign(&game, &world.resource::<crate::world::level::Install>().0);
        rules::rules_into(&mut world, base_rules);

        // Cache a miss under a name that may be supplied by a different campaign.
        world.init_resource::<EffectLibrary>();
        world
            .resource_mut::<EffectLibrary>()
            .images
            .insert("old.dds".into(), None);

        // Switch to Awakening (`DAO_PRC_EP_1`).
        let rebuilt = switch_campaign_if_needed(&mut world, "DAO_PRC_EP_1", true).expect("switch to Awakening");
        assert!(rebuilt, "switching Single Player -> DAO_PRC_EP_1 must rebuild Install");
        assert_eq!(world.resource::<ActiveCampaign>().0, "DAO_PRC_EP_1");
        assert!(world.resource::<EffectLibrary>().images.is_empty());
        {
            let ep1_install = &world.resource::<crate::world::level::Install>().0;
            assert!(
                ep1_install
                    .packages()
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("core_ep1")),
                "Awakening must mount core_ep1, got {:?}",
                ep1_install.packages()
            );
            assert_eq!(
                ep1_install.read("paragon_stage2_probe.txt").unwrap(),
                b"overlay-ok",
                "runtime ModOverlays must survive campaign switch"
            );
            assert!(
                ep1_install.has("core_ep1_en-us.tlk"),
                "core_ep1 talk table must be present"
            );
        }
        // Talks clone updated in place with Awakening's Index & talk tables.
        assert!(
            talks.string(0x63788).is_some(),
            "Origins title strref should still resolve"
        );
        assert_eq!(
            world
                .resource::<paragon_core::world::area_list::ModuleLists>()
                .module_name,
            "DAO_PRC_EP_1"
        );
        let module_id = world.resource::<paragon_core::world::ActiveModule>().0;
        let module_script = rules::rules(&world)
            .script_state(module_id)
            .map_or_default(|s| s.script.clone());
        assert!(!module_script.is_empty(), "Awakening module script must be loaded");

        // Same-campaign check is a fast no-op.
        let rebuilt_again = switch_campaign_if_needed(&mut world, "dao_prc_ep_1", false).expect("same campaign");
        assert!(!rebuilt_again, "same-campaign switch must be a no-op");

        // Switch back to Single Player.
        let rebuilt_back = switch_campaign_if_needed(&mut world, "Single Player", true).expect("switch back");
        assert!(
            rebuilt_back,
            "switching DAO_PRC_EP_1 -> Single Player must rebuild Install"
        );
        assert_eq!(world.resource::<ActiveCampaign>().0, "Single Player");
        assert!(
            world.resource::<crate::world::level::Install>().0.packages().is_empty(),
            "Single Player must unmount core_ep1"
        );
        assert_eq!(
            world
                .resource::<paragon_core::world::area_list::ModuleLists>()
                .module_name,
            "single player"
        );
    }

    fn talks_with(entries: &[(u32, &str)]) -> Talks {
        use paragon_formats::{talk_tables, tlk};
        let encoded: Vec<(u32, Option<&str>)> = entries.iter().map(|&(id, text)| (id, Some(text))).collect();
        let mut tables = talk_tables::TalkTables::new();
        tables.push(talk_tables::Entry {
            name: "test".into(),
            file: "test".into(),
            female: false,
            table: Arc::new(tlk::Table::parse(tlk::encode(&encoded)).unwrap()),
        });
        Talks::from_tables(tables)
    }

    fn add_in_save(name: &str, uids: &[(&str, &str)]) -> LoadedGame {
        let mut save = Save::from_parts(
            paragon_formats::save::SavedCampaign {
                entry_area: "test_area".into(),
                ..Default::default()
            },
            Default::default(),
            Default::default(),
            Vec::new(),
            0,
            0,
        );
        save.add_ins = Some(
            uids.iter()
                .map(|&(uid, title)| paragon_formats::save::SavedAddIn {
                    uid: uid.to_owned(),
                    names: vec![title.to_owned(); paragon_formats::save::meta::ADD_IN_LANGUAGES],
                })
                .collect(),
        );
        LoadedGame {
            name: name.to_owned(),
            save: Arc::new(save),
            raw: None,
        }
    }

    /// `CClientExoApp::LoadModule` (`0x005D95C0`) + `AddInsManager::ClassifyAddInFiles` (`0x005F5B10`): both
    /// `request_load` (`load_opened`) and `validate_opened_save_module` classify `save.add_ins` into unauthorized,
    /// missing, and disabled prompts, preserve retry context for missing/disabled, and honor + reset
    /// `warning_accepted`.
    #[cfg(feature = "gui")]
    #[test]
    fn save_load_classifies_add_ins_and_honors_warning_accepted_bypass() {
        use paragon_core::gui::load_slot::{
            ADD_IN_DISABLED_TEXT, ADD_IN_ENABLE_AND_LOAD_BUTTON, ADD_IN_FORCE_LOAD_BUTTON, ADD_IN_MISSING_TEXT,
            ADD_IN_UNAUTHORIZED_TEXT, MODULE_MISSING_BUTTON,
        };
        use paragon_core::gui::mode_effects::FAIL_POPUP_BUTTON;
        use paragon_formats::addins::AddInRecord;

        let talks = talks_with(&[
            (ADD_IN_UNAUTHORIZED_TEXT as u32, "Unauthorized:"),
            (ADD_IN_MISSING_TEXT as u32, "Missing:"),
            (ADD_IN_DISABLED_TEXT as u32, "Disabled:"),
            (ADD_IN_FORCE_LOAD_BUTTON as u32, "Force Load"),
            (ADD_IN_ENABLE_AND_LOAD_BUTTON as u32, "Enable and Load"),
            (FAIL_POPUP_BUTTON, "OK"),
            (MODULE_MISSING_BUTTON as u32, "Cancel"),
        ]);

        let tree = crate::ui::gui::SharedTree::default();
        tree.lock().content.refresh_offline(
            &[
                AddInRecord {
                    uid: "DAO_PRC_OK".into(),
                    enabled: true,
                    requires_authorization: true,
                    authorized: true,
                    ..Default::default()
                },
                AddInRecord {
                    uid: "DAO_PRC_DIS".into(),
                    enabled: false,
                    requires_authorization: true,
                    authorized: true,
                    ..Default::default()
                },
                AddInRecord {
                    uid: "DAO_PRC_UNAUTH".into(),
                    enabled: true,
                    requires_authorization: true,
                    authorized: false,
                    ..Default::default()
                },
            ],
            &[],
        );

        let mut world = bevy::ecs::world::World::new();
        rules::rules_into(&mut world, paragon_core::world::World::default());
        world.insert_resource(GameDir(std::env::temp_dir()));
        world.insert_resource(talks);
        world.insert_resource(tree);

        // Unauthorized add-in blocks load with 0x4C4C80 and stores no retry save.
        let unauth = add_in_save("own:Hero/Slot_1", &[("DAO_PRC_UNAUTH", "Unauthorized Pack")]);
        assert!(load_opened(&mut world, unauth).is_err());
        {
            let ui = world.resource::<Interface>();
            assert_eq!(
                ui.popup_pending.as_ref().map(|p| p.message),
                Some(ADD_IN_UNAUTHORIZED_TEXT)
            );
            assert_eq!(ui.add_in_load.pending_save, None);
        }
        world.resource_mut::<Interface>().popup_pending = None;

        // Missing add-in blocks load with 0x590BB and records `pending_save`.
        let missing = add_in_save("own:Hero/Slot_2", &[("DAO_PRC_GONE", "Missing Pack")]);
        assert!(load_opened(&mut world, missing.clone()).is_err());
        {
            let ui = world.resource::<Interface>();
            assert_eq!(ui.popup_pending.as_ref().map(|p| p.message), Some(ADD_IN_MISSING_TEXT));
            assert_eq!(ui.add_in_load.pending_save.as_deref(), Some("own:Hero/Slot_2"));
            assert!(ui.add_in_load.disabled_uids.is_empty());
        }
        world.resource_mut::<Interface>().popup_pending = None;

        // Disabled add-in blocks `validate_opened_save_module` with 0x590BA and records `disabled_uids`.
        let disabled = add_in_save("own:Hero/Slot_3", &[("dao_prc_dis", "Disabled Pack")]);
        assert!(validate_opened_save_module(&mut world, &disabled).is_err());
        {
            let ui = world.resource::<Interface>();
            assert_eq!(ui.popup_pending.as_ref().map(|p| p.message), Some(ADD_IN_DISABLED_TEXT));
            assert_eq!(ui.add_in_load.pending_save.as_deref(), Some("own:Hero/Slot_3"));
            assert_eq!(ui.add_in_load.disabled_uids, ["dao_prc_dis"]);
        }
        world.resource_mut::<Interface>().popup_pending = None;

        // Setting `warning_accepted` bypasses classification once and clears `add_in_load` on success.
        world.resource_mut::<Interface>().add_in_load.warning_accepted = true;
        assert!(validate_opened_save_module(&mut world, &disabled).is_ok());
        assert_eq!(world.resource::<Interface>().add_in_load, Default::default());
        assert!(
            validate_opened_save_module(&mut world, &disabled).is_err(),
            "flag reset after passing"
        );
        world.resource_mut::<Interface>().popup_pending = None;

        // Write minimal valid `.das` files under a temp saves dir so async `dispatch_load` header validation
        // exercises real `.das` reads (matching vanilla `LoadGameFromSlot` + `LoadModule` before closing SaveLoad).
        let saves_root = std::env::temp_dir().join(format!("paragon-dispatch-addins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&saves_root);
        let write_slot = |slot: &str, add_ins: &[(&str, &str)]| {
            let dir = saves_root.join("Characters").join("Hero").join("Saves").join(slot);
            std::fs::create_dir_all(&dir).unwrap();
            let mut save = paragon_formats::save::Save::default();
            save.version.build = 13263;
            save.version.save_version = 0;
            save.campaign.resource = "single player".into();
            save.add_ins = Some(
                add_ins
                    .iter()
                    .map(|(uid, name)| paragon_formats::save::SavedAddIn {
                        uid: (*uid).to_owned(),
                        names: vec![(*name).to_owned(); 10],
                    })
                    .collect(),
            );
            let bytes = paragon_formats::save::write::write_save(&save);
            std::fs::write(dir.join("savegame.das"), bytes).unwrap();
        };
        let game_root = saves_root.join("game");
        std::fs::create_dir_all(game_root.join("modules").join("single player")).unwrap();
        std::fs::write(
            game_root.join("modules").join("single player").join("singleplayer.cif"),
            b"cif",
        )
        .unwrap();
        write_slot("Slot_2", &[("DAO_PRC_GONE", "Missing Pack")]);
        write_slot("Slot_4", &[("DAO_PRC_OK", "Installed Pack")]);
        world.insert_resource(GameDir(game_root));
        world.insert_resource(crate::settings::Settings {
            saves_dir: Some(saves_root.clone()),
            ..Default::default()
        });
        world.insert_resource(crate::ui::loadscreen::LoadScreen::default());

        // Async load of a save with missing add-ins keeps `SaveLoad` open behind the popup and does NOT enter loading.
        world
            .resource::<crate::ui::gui::SharedTree>()
            .lock()
            .full_screens
            .show_and_push(paragon_core::gui::full_screen::Screen::SaveLoad);
        dispatch_load(&mut world, "own:Hero/Slot_2".into(), false);
        assert!(
            world
                .resource::<crate::ui::gui::SharedTree>()
                .lock()
                .up(paragon_core::gui::full_screen::Screen::SaveLoad),
            "rejected missing-DLC save must keep the Load screen open behind the popup"
        );
        assert!(world.get_resource::<PendingLoad>().is_none());
        assert_eq!(
            world.resource::<Interface>().popup_pending.as_ref().map(|p| p.message),
            Some(ADD_IN_MISSING_TEXT)
        );
        world.resource_mut::<Interface>().popup_pending = None;

        // `dispatch_load(..., true)` keeps `warning_accepted`, closes `SaveLoad`, and queues the async load,
        // while fresh `dispatch_load(..., false)` clears `warning_accepted` on a valid save.
        world.resource_mut::<Interface>().add_in_load.warning_accepted = true;
        dispatch_load(&mut world, "own:Hero/Slot_2".into(), true);
        assert!(world.resource::<Interface>().add_in_load.warning_accepted);
        assert!(
            !world
                .resource::<crate::ui::gui::SharedTree>()
                .lock()
                .up(paragon_core::gui::full_screen::Screen::SaveLoad),
            "accepted load closes the Load screen before entering loading"
        );
        assert!(matches!(
            world.get_resource::<PendingLoad>(),
            Some(PendingLoad::ByName(name)) if name == "own:Hero/Slot_2"
        ));
        dispatch_load(&mut world, "own:Hero/Slot_4".into(), false);
        assert!(!world.resource::<Interface>().add_in_load.warning_accepted);
        assert!(matches!(
            world.get_resource::<PendingLoad>(),
            Some(PendingLoad::ByName(name)) if name == "own:Hero/Slot_4"
        ));

        // Async unreadable-save failure also leaves `SaveLoad` open and clears stale `add_in_load` cleanly.
        world.remove_resource::<PendingLoad>();
        world
            .resource::<crate::ui::gui::SharedTree>()
            .lock()
            .full_screens
            .show_and_push(paragon_core::gui::full_screen::Screen::SaveLoad);
        world.resource_mut::<Interface>().add_in_load.warning_accepted = true;
        dispatch_load(&mut world, "own:NoSuchHero/NoSuchSlot".into(), true);
        assert!(!world.resource::<Interface>().add_in_load.warning_accepted);
        assert!(world.get_resource::<PendingLoad>().is_none());
        assert!(
            world
                .resource::<crate::ui::gui::SharedTree>()
                .lock()
                .up(paragon_core::gui::full_screen::Screen::SaveLoad)
        );
        world.resource_mut::<Interface>().popup_pending = None;

        // Sync unreadable-save failure also clears stale `add_in_load` state cleanly.
        world.remove_resource::<crate::ui::loadscreen::LoadScreen>();
        world.resource_mut::<Interface>().add_in_load.warning_accepted = true;
        dispatch_load(&mut world, "own:NoSuchHero/NoSuchSlot".into(), true);
        assert!(!world.resource::<Interface>().add_in_load.warning_accepted);
        world.resource_mut::<Interface>().popup_pending = None;

        // Accepting the warning also lets `load_opened` (`request_load`) proceed and resets the flag.
        world.resource_mut::<Interface>().add_in_load.warning_accepted = true;
        assert_eq!(load_opened(&mut world, missing).unwrap(), "test_area");
        assert!(!world.resource::<Interface>().add_in_load.warning_accepted);
        let _ = std::fs::remove_dir_all(&saves_root);
    }

    /// Session teardown during an active script cutscene must release the cutscene and despawn all
    /// cutscene crust `Acting` entities (including those whose `CutsceneEffect` was already consumed)
    /// and clear stale `DialogueInput` so nothing leaks across save loads or exits to the start menu.
    #[test]
    fn teardown_session_releases_script_cutscene_crust_acting_entities_and_clears_dialogue_input() {
        use crate::conversation::cutscene::{Acting, Cutscenes};
        use crate::conversation::dialogue::open_conversation::OpenAt;
        use crate::conversation::dialogue::{DialogueInput, StartConversation};

        let mut world = bevy::ecs::world::World::new();
        rules::rules_into(&mut world, paragon_core::world::World::default());
        world.init_resource::<Messages<StartConversation>>();
        world.init_resource::<OpenAt>();
        world.init_resource::<DialogueInput>();
        world.init_resource::<Cutscenes>();
        world.init_resource::<crate::conversation::dialogue::barks::Barks>();
        world.resource_mut::<DialogueInput>().0 = Some(1);

        // Crust entity owned by an active script cutscene (after VFX start removed `CutsceneEffect`).
        let crust = world
            .spawn((
                Name::new("cutscene crust fx"),
                Transform::IDENTITY,
                Visibility::default(),
                Acting,
                crate::render::vfx::CutsceneVfxDrive::default(),
            ))
            .id();
        // Stray crust `Acting` entity not referenced by `Cutscenes` (cleaned by `despawn_level`).
        let stray_crust = world
            .spawn((
                Name::new("stray crust"),
                Transform::IDENTITY,
                Visibility::default(),
                Acting,
            ))
            .id();

        crate::conversation::cutscene::loading::insert_test_script_cutscene_with_figure(&mut world, crust);

        teardown_session(&mut world);

        assert!(world.resource::<Cutscenes>().playing.is_none());
        assert_eq!(world.resource::<DialogueInput>().0, None);
        assert!(
            world.get_entity(crust).is_err(),
            "script cutscene crust entity must be despawned"
        );
        assert!(
            world.get_entity(stray_crust).is_err(),
            "stray crust Acting entity must be despawned"
        );
        assert_eq!(
            world.query_filtered::<Entity, With<Acting>>().iter(&world).count(),
            0,
            "zero Acting entities may survive session teardown"
        );
    }

    /// `GameModeLoading::UpdateGameLoad` (`0x006C76F0`) runs `CClientExoApp::UnloadModule` (`0x006C78CB`)
    /// BEFORE restoring the save, so synchronous step `0xB` (`EQUIP`) scripts execute directly on the live
    /// world and observe `GameMode::Loading` (9), live `g_ClientOptions` (`DifficultyLevel`, `ShowTutorials=0`),
    /// and live process-wide achievements — and a step `0xB` hero failure (`FAIL_CHARACTER`) unloads the
    /// partial module and queues exactly one `GameMode::Pregame` failure request.
    #[test]
    fn in_game_save_load_unloads_before_restore_and_handles_step_0xb_failure_once() {
        use paragon_core::gui::mode_effects::FAIL_CHARACTER;
        use paragon_core::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_GAME_DIFFICULTY, GET_GAME_MODE, SET_LOCAL_INT,
        };
        use paragon_core::scripting::machine::{Op, Pair, Script};
        use paragon_core::scripting::value::Value;
        use paragon_formats::save::{SavedCampaign, SavedCreature, SavedItem, SavedParty};

        const SCRIPT: &str = "test_in_game_load_order";
        const EVENT_TYPE_EQUIP: i32 = 11;
        const SEEN_DIFFICULTY: &str = "CREATURE_COUNTER_1";
        const SEEN_MODE: &str = "CREATURE_COUNTER_2";
        const HERO: u32 = 0x0100_0001;
        const PARTY: u32 = 0x0100_0002;
        const MODULE: u32 = 0x0100_0003;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let game = paragon_assets::game_install();

        let body = vec![
            Op::Action {
                command: GET_GAME_DIFFICULTY,
                args: 0,
            },
            Op::Const(Value::Int(1)),
            Op::Add(Pair::IntInt),
            Op::Const(Value::String(SEEN_DIFFICULTY.into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Action {
                command: GET_GAME_MODE,
                args: 0,
            },
            Op::Const(Value::Int(1)),
            Op::Add(Pair::IntInt),
            Op::Const(Value::String(SEEN_MODE.into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ];
        let skipped: u32 = body.iter().map(Op::encoded_size).sum();
        let mut ops = vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Const(Value::Int(EVENT_TYPE_EQUIP)),
            Op::Equal(Pair::IntInt),
            Op::Jz((Op::Jz(0).encoded_size() + skipped) as i32),
        ];
        ops.extend(body);
        ops.push(Op::Retn);

        let setup_world = || {
            let mut world = bevy::ecs::world::World::new();
            let mut base = RulesWorld::default();
            base.interface_mut().game_difficulty = 3;
            base.interface_mut().tutorials.show = false;
            base.interface_mut().unlock_achievement(7, "kept_ach".into());
            base.ask_game_load();
            base.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
            rules::rules_into(&mut world, base);
            world.insert_resource(crate::world::level::Install(install.clone()));
            world.insert_resource(GameDir(game.clone()));
            world.insert_resource(Talks::new(install.clone()));
            world.insert_resource(crate::scripting::ScriptCache::holding(Script::assemble(
                SCRIPT,
                ops.clone(),
            )));
            world.insert_resource(Time::<()>::default());
            world.insert_resource(Time::<crate::frame::Frame>::default());
            world.init_resource::<Messages<crate::conversation::dialogue::StartConversation>>();
            world.init_resource::<crate::conversation::dialogue::open_conversation::OpenAt>();
            world.init_resource::<crate::conversation::cutscene::Cutscenes>();
            world.init_resource::<crate::camera::GameCamera>();
            world.init_resource::<crate::settings::Settings>();
            world
        };

        // 1. Success path: EQUIP runs directly on the live world after `UnloadModule`.
        {
            let mut world = setup_world();
            let chest = SavedItem {
                template: Some("gen_im_arm_cht_lgt_rlr".into()),
                position: Some([4.0, 0.0, 0.0]),
                stack: Some(1),
                ..Default::default()
            };
            let save = Save::from_parts(
                SavedCampaign {
                    id: MODULE,
                    ..Default::default()
                },
                SavedCreature {
                    id: Some(HERO),
                    template: Some("default_player".into()),
                    event_script: Some(SCRIPT.into()),
                    equipment: Some(vec![chest]),
                    ..Default::default()
                },
                SavedParty {
                    id: PARTY,
                    ..Default::default()
                },
                Vec::new(),
                0,
                0,
            );
            let loaded = LoadedGame {
                name: "live_order".into(),
                save: Arc::new(save),
                raw: None,
            };
            let area = Area {
                tag: "test_area".into(),
                layout: String::new(),
                ..Default::default()
            };
            let _ = teardown_and_level_from_save(&mut world, loaded, area, None, None);
            let r = rules::rules(&world);
            assert_eq!(
                r.script_state(HERO)
                    .and_then(|h| h.locals.ints.get(SEEN_DIFFICULTY))
                    .copied(),
                Some(4),
                "step 0xB EQUIP must observe live world's g_ClientOptions difficulty (3 + 1)"
            );
            assert_eq!(
                r.script_state(HERO).and_then(|h| h.locals.ints.get(SEEN_MODE)).copied(),
                Some(GameMode::Loading as i32 + 1),
                "step 0xB EQUIP must observe live world's GameMode::Loading (9 + 1)"
            );
            assert!(!r.interface().tutorials.show);
            assert_eq!(r.interface().achievements_sorted().1, [7]);
        }

        // 2. Failure path (step 0xB missing hero template): unloads partial module, records FAIL_CHARACTER once,
        // and queues exactly one GameMode::Pregame request with the popup.
        {
            let mut world = setup_world();
            let save = Save::from_parts(
                SavedCampaign {
                    id: MODULE,
                    ..Default::default()
                },
                SavedCreature {
                    id: Some(HERO),
                    template: Some("paragon_missing_hero_template".into()),
                    ..Default::default()
                },
                SavedParty {
                    id: PARTY,
                    ..Default::default()
                },
                Vec::new(),
                0,
                0,
            );
            let loaded = LoadedGame {
                name: "bad_hero".into(),
                save: Arc::new(save),
                raw: None,
            };
            let area = Area {
                tag: "test_area".into(),
                layout: String::new(),
                ..Default::default()
            };
            let err = teardown_and_level_from_save(&mut world, loaded, area, None, None)
                .expect_err("missing hero template must fail step 0xB");
            assert_eq!(err.0, FAIL_CHARACTER);
            assert!(
                err.2.is_some(),
                "restore_world already invoked fail_load and must return its LoadFailure"
            );
            let r = rules::rules(&world);
            assert_eq!(r.interface().loading_error, FAIL_CHARACTER);
            assert!(r.get(HERO).is_none(), "partial hero/module must be unloaded on failure");
            let pregame_requests: Vec<_> = r
                .game_mode_controller()
                .requests()
                .iter()
                .filter(|req| req.mode == GameMode::Pregame)
                .collect();
            assert_eq!(
                pregame_requests.len(),
                1,
                "exactly one GameMode::Pregame request must be queued"
            );
            assert!(
                matches!(
                    pregame_requests[0].data,
                    Some(ModeData::Pregame(ref data)) if data.popup.is_some()
                ),
                "queued Pregame request must carry the GameLoad + FAIL_CHARACTER popup"
            );
        }
    }
}
