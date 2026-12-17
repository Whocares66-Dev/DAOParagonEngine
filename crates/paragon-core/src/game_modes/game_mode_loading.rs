//! `GameModeLoading`, the game mode a load runs in: a saved game's load, a save, an area transition. A load is asked
//! like any other mode, and made in steps by the mode's own update, a frame at a time.
//!
//! In order:
//! 1. **Asked** ([`World::ask_game_load`], [`World::ask_new_game`], [`World::ask_save`],
//!    [`World::ask_area_transition`]): a request for the loading mode filed with what the load needs
//!    ([`LoadingRequest`], `GameModeLoadingData`), forced, on the controller's queue (`SetGameMode(9, 1, data)`
//!    0x006414A0). Nothing changes in the call: a load asked during a conversation or a cutscene waits for its end, as
//!    any queued request does. A transition asked while another waits replaces it (0x00641534).
//! 2. **Taken** by the controller's next update ([`World::accept_loading`], `GameModeLoading::AcceptData` 0x006C6D90):
//!    a save is refused over a base mode that does not allow saving or while other requests wait; anything else is
//!    taken, its kind set (which begins the loading state and clears its marks), the from-a-save mark copied, the save
//!    or the arrival point kept for the routine. Entered, the mode throws away what else was queued, a save's excepted.
//! 3. **Run** by the mode's update (`GameModeLoading::Update` 0x006C9680, a routine by the kind): the host carries out
//!    the routine the kind names ([`World::loading_routine`]): the saved game's load (`UpdateGameLoad` 0x006C76F0), the
//!    save's worker (`Worker` 0x006C6520, [`crate::save::worker`]), the transition (`UpdateAreaTransition` 0x006C7380,
//!    then the light loading or the list swap); each ends in the area's load steps (kind 6, `AreaLoadSteps`
//!    0x006C8EF0), whose first step asks for explore, forced, and whose last finishes the load once the area's
//!    post-load event has been delivered ([`crate::world::area::area_load_steps`]).
//! 4. **Left** by the controller's next update: what was queued during the load first, else explore.
//!
//! A load that fails ([`World::fail_load`]) finishes the mode and asks for the front end with its box.

use crate::gui::GameMode;
use crate::gui::mode_effects::LoadKind;
use crate::save::ask::SaveAsked;
use crate::save::worker::{SaveOutcome, SaveWorker};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// Where an area transition arrives (`ArrivalPoint`, copied into the loading mode by `AcceptData` 0x006C6D90 from the
/// request's +0x30): the area's tag, the waypoint's tag and the object that asked for it (+0x7C, the script command's
/// caller, 0x0065F6A7; none for a transition the world map or the engine asked for).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrivalPoint {
    pub area: String,
    pub waypoint: String,
    pub caller: u32,
}

impl Default for ArrivalPoint {
    fn default() -> Self {
        Self {
            area: String::new(),
            waypoint: String::new(),
            caller: OBJECT_INVALID,
        }
    }
}

/// What a request for the loading mode carries (`GameModeLoadingData`, 0x110 bytes, vtable 0x00B1082C), by the family
/// of its constructor; its kind is the loading mode's state once it is taken ([`LoadKind`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadingRequest {
    /// A game's load (`GameModeLoadingData_load` 0x006C5510, made by `CClientExoApp::LoadModule` 0x005D95C0): kind 2
    /// from a save, the from-a-save flag set; kind 8 a new game's module.
    Game { from_save: bool },
    /// A save (0x006C56F0, made by `CClientExoApp::BeginSave` 0x005D7FC0): kind 3, the proxy's slot, kind and name.
    Save(SaveAsked),
    /// An area transition (`GameModeLoadingData_transition`, made by `CCModule::ForScript_DoAreaTransition`
    /// 0x00600A40): kind 7 and where it arrives.
    AreaTransition(ArrivalPoint),
}

impl LoadingRequest {
    /// The request's kind (`GameModeLoadingData` +4).
    pub fn kind(&self) -> LoadKind {
        match self {
            Self::Game { from_save: true } => LoadKind::GameLoad,
            Self::Game { from_save: false } => LoadKind::NewGame,
            Self::Save(_) => LoadKind::Save,
            Self::AreaTransition(_) => LoadKind::AreaTransition,
        }
    }

    /// The request as `AcceptData`'s test reads it ([`crate::gui::mode_effects::accepts_load_request`]).
    fn accepted_as(&self) -> crate::gui::mode_effects::LoadRequest {
        use crate::gui::mode_effects::LoadRequest;
        match self {
            Self::Game { .. } => LoadRequest::Game,
            Self::Save(asked) => LoadRequest::Save {
                save_kind: asked.kind.number(),
            },
            Self::AreaTransition(_) => LoadRequest::Area,
        }
    }

    /// Whether the request is one of the transition kinds a newer one replaces on the queue (4, 5 and 7: the test at
    /// 0x0064150B).
    pub(crate) fn is_transition(&self) -> bool {
        matches!(self, Self::AreaTransition(_))
    }
}

/// What the loading mode keeps of the request it took, for its routine: the arrival point (`GameModeLoading`'s
/// `ArrivalPoint`) and the save the worker writes (the state's slot +8, kind +0xC and name, here the worker itself).
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct GameModeLoading {
    arrival: Option<ArrivalPoint>,
    save: Option<SaveWorker>,
    last_save: Option<SaveOutcome>,
    /// Where the area's load steps are (the state's +0x74, [`crate::world::area::area_load_steps`]).
    area_steps: crate::world::area::AreaLoadSteps,
}

impl GameModeLoading {
    /// The accepted area transition arrival point, if any.
    pub fn arrival(&self) -> Option<&ArrivalPoint> {
        self.arrival.as_ref()
    }

    /// The explicit outcome of the most recent completed save worker, if any.
    pub fn last_save(&self) -> Option<&SaveOutcome> {
        self.last_save.as_ref()
    }
}

/// The routine the loading mode's update runs this frame (`GameModeLoading::Update` 0x006C9680, its switch on the
/// kind), for the host to carry out what needs the install and the picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadRoutine {
    /// Kinds 2 and 8, `UpdateGameLoad` (0x006C76F0): the game unloaded, the save read, its areas built, the party
    /// placed.
    GameLoad,
    /// Kind 3, `Worker` (0x006C6520): the save's wait and its writing ([`World::save_worker_mut`]).
    Save,
    /// Kind 7, `UpdateAreaTransition` (0x006C7380) into the light loading (`UpdateLightLoading` 0x006C8420) or the list
    /// swap (`UpdateAreaListSwap` 0x006C8800): the area left, the area arrived in shown, the party placed.
    AreaTransition(ArrivalPoint),
    /// Kind 6, `AreaLoadSteps` (0x006C8EF0): the area's load events, then the load's end
    /// ([`crate::world::area::area_load_steps`]).
    AreaLoadSteps,
}

impl World {
    /// A saved game's load asked for (`CClientExoApp::LoadModule` 0x005D95C0 from `LoadGameFromSlot` 0x005DA500:
    /// `SetGameMode(9, 1, data)` at 0x005D9A5F with a kind 2 request, the from-a-save flag set). The host has read the
    /// save and keeps it for the routine.
    pub fn ask_game_load(&mut self) {
        self.ask_loading(LoadingRequest::Game { from_save: true });
    }

    /// A new game's module asked for (`CClientExoApp::LoadModule` 0x005D95C0 from the start menu's New Game,
    /// `GuiFSCommand::LoadModule` 0x0051B8D0 passing the from-a-save flag clear: `SetGameMode(9, 1, data)` with a kind
    /// 8 request). Its routine is the game load's with the save's steps passed by (`UpdateGameLoad` 0x006C76F0).
    pub fn ask_new_game(&mut self) {
        self.ask_loading(LoadingRequest::Game { from_save: false });
    }

    /// A save asked for (`CClientExoApp::BeginSave` 0x005D7FC0, after its PRESAVE: `SetGameMode(9, 1, data)` with a
    /// kind 3 request).
    pub fn ask_save(&mut self, asked: SaveAsked) {
        self.ask_loading(LoadingRequest::Save(asked));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40), its callers having found the module: false, nothing filed,
    /// for a tag none of the module's areas has (0x00600B66, [`World::module_has_area`]); else the transition asked for.
    pub fn for_script_do_area_transition(&mut self, area: &str, waypoint: &str, caller: u32) -> bool {
        let found = self.module_has_area(area);
        if found {
            self.ask_area_transition(area, waypoint, caller);
        }
        found
    }

    /// Part of `CCModule::ForScript_DoAreaTransition` (0x00600A40): `SetGameMode(9, 1, data)` at 0x00600B9F with a kind
    /// 7 request to `area`, at its waypoint `waypoint`, asked by `caller`.
    pub fn ask_area_transition(&mut self, area: &str, waypoint: &str, caller: u32) {
        self.ask_loading(LoadingRequest::AreaTransition(ArrivalPoint {
            area: area.to_owned(),
            waypoint: waypoint.to_owned(),
            caller,
        }));
    }

    /// The request filed, forced (`SetGameMode(9, 1, data)` 0x006414A0).
    fn ask_loading(&mut self, request: LoadingRequest) {
        self.game_mode_controller_mut().set_game_mode(
            GameMode::Loading,
            true,
            Some(crate::gui::ModeData::Loading(request)),
        );
    }

    /// The arrival of the area transition waiting on the controller's queue, the newest first: none where no transition
    /// is asked for.
    pub fn area_transition_asked(&self) -> Option<&ArrivalPoint> {
        self.game_mode_controller()
            .requests()
            .iter()
            .rev()
            .find_map(|r| match &r.data {
                Some(crate::gui::ModeData::Loading(LoadingRequest::AreaTransition(arrival))) => Some(arrival),
                _ => None,
            })
    }

    /// Whether a save waits on the controller's queue for the loading mode to take it.
    pub fn save_asked(&self) -> bool {
        self.game_mode_controller()
            .requests()
            .iter()
            .any(|r| matches!(&r.data, Some(crate::gui::ModeData::Loading(LoadingRequest::Save(_)))))
    }

    /// `GameModeLoading::AcceptData` (0x006C6D90), asked by the controller's take before the old mode is left: a save
    /// is refused while other requests wait on the queue (but the post-campaign save) or where the base request's mode
    /// does not allow saving ([`crate::gui::mode_effects::accepts_load_request`]); taken, the kind is set through slot
    /// +0x38 (`SetLoadKind` 0x006C63F0, which begins the loading state and zeroes its marks), then the request's part
    /// kept: a game's from-a-save flag into the state's +0x68, a save's slot and kind (the worker, at its wait, with
    /// the being-written mark of its step), a transition's arrival point. Answers whether it was taken.
    pub(crate) fn accept_loading(&mut self, request: LoadingRequest) -> bool {
        if !crate::gui::mode_effects::accepts_load_request(request.accepted_as(), self.game_mode_controller()) {
            return false;
        }
        self.set_load_kind(request.kind() as i32);
        match request {
            LoadingRequest::Game { from_save } => {
                if from_save {
                    self.save_marks_mut().saved_game_accepted();
                }
            }
            LoadingRequest::Save(asked) => {
                self.save_marks_mut().save_accepted();
                self.loading_mode_mut().save = Some(SaveWorker::new(asked));
                // The worker's step 1 pauses the game (`SetPaused(1, 0)` at the head of `GameModeLoading::Worker`
                // 0x006C6520, made each frame of its wait: the first makes the change), in the frame it is accepted.
                self.set_paused(true, false);
            }
            LoadingRequest::AreaTransition(arrival) => self.loading_mode_mut().arrival = Some(arrival),
        }
        true
    }

    /// The routine the loading mode's update runs this frame (`GameModeLoading::Update` 0x006C9680), by the kind: none
    /// outside the loading mode, once the load is over, and for the kinds the host's transition carries out within its
    /// own routine (4 and 5).
    pub fn loading_routine(&self) -> Option<LoadRoutine> {
        if self.game_mode_controller().mode() != GameMode::Loading || self.interface().loading.is_finished() {
            return None;
        }
        match LoadKind::from_i32(self.interface().loading_kind)? {
            LoadKind::GameLoad | LoadKind::NewGame => Some(LoadRoutine::GameLoad),
            LoadKind::Save => Some(LoadRoutine::Save),
            LoadKind::AreaTransition => Some(LoadRoutine::AreaTransition(
                self.loading_mode().arrival.clone().unwrap_or_default(),
            )),
            LoadKind::AreaLoadSteps => Some(LoadRoutine::AreaLoadSteps),
            LoadKind::AreaListSwap | LoadKind::LightLoading => None,
        }
    }

    /// The save the loading mode writes, while it is at it.
    pub fn save_worker_mut(&mut self) -> Option<&mut SaveWorker> {
        self.loading_mode_mut().save.as_mut()
    }

    /// The save written ([`SaveWorker::finish`]): the game unpaused, whatever the pause was before (step 11's
    /// `SetPaused(0, 0)` of `GameModeLoading::Worker` 0x006C6520, before its `SetLoadKind(1)`), the worker let go and
    /// the game handed back.
    pub fn finish_save(&mut self) {
        self.finish_save_with(SaveOutcome::Saved);
    }

    /// Finishes the active save worker with an explicit [`SaveOutcome`].
    ///
    /// On failure, the loading mode still unpauses and finishes cleanly so the player is never soft-locked,
    /// records the failure on [`GameModeLoading::last_save`], and emits a visible HUD status alert naming the
    /// affected slot.
    pub fn finish_save_with(&mut self, outcome: SaveOutcome) {
        if let SaveOutcome::Failed { slot, error } = &outcome {
            self.interface_mut().floaties.push(crate::gui::FloatyRequest::Status {
                text: format!("Failed to save ({slot}): {error}"),
                colour: 0x00FF_4444,
            });
        }
        self.loading_mode_mut().last_save = Some(outcome);
        if let Some(worker) = self.loading_mode_mut().save.take() {
            self.set_paused(false, false);
            worker.finish(self);
        }
    }

    /// Where the area's load steps are ([`crate::world::area::AreaLoadSteps`]).
    pub fn area_load_steps(&self) -> &crate::world::area::AreaLoadSteps {
        &self.loading_mode().area_steps
    }

    /// [`Self::area_load_steps`], to change it.
    pub(crate) fn area_load_steps_mut(&mut self) -> &mut crate::world::area::AreaLoadSteps {
        &mut self.loading_mode_mut().area_steps
    }

    /// The load is over: the loading state's active byte cleared, so the mode's `IsFinished` (0x006C51E0) answers true
    /// and the controller's next update takes the queue first (a conversation or a cut asked during the load), else
    /// the base request. Nothing in any other mode.
    pub fn mark_loading_finished(&mut self) {
        if self.game_mode_controller().mode() == GameMode::Loading {
            self.interface_mut().loading.active = false;
        }
    }

    /// `GameModeLoading::SetLoadKind` (0x006C63F0): the kind kept (`GameModeLoadingData` +0, the store at 0x006C63F8),
    /// and of its case what the rules hold: whether it called `UseWorldMapAsScreen` (0x006C6060; the kinds 4, 5 and 7,
    /// CALLs 0x006C647A, 0x006C64AC and 0x006C64CF) or set a screen of its own (2, 3 and 8), kept as
    /// [`crate::gui::Interface::loading_world_map_asked`] for the host's load screen; the area load steps' kind (6) and
    /// the kinds no case takes leave it. Every case but 0, 1 and 6 begins the loading state
    /// (`GameModeLoadingState::Begin` 0x006C50B0, [`Self::game_mode_loading_state_begin`]); the screens (`SetScreen`
    /// 0x006C5FE0) are the host's, and so is each routine's first phase, which the kinds 2, 3, 4, 5 and 8 set to 1 in
    /// the state (+0x64 `SetDword_0x64` 0x00537F80, +0x70 0x0089AFA0, +0x6C 0x0089AF90): the host runs the routines'
    /// phases.
    ///
    /// Answers whether the case ran `GameModeLoading::BeginFade` (0x006C60F0, the CALL at 0x006C64C4,
    /// [`crate::gui::mode_effects::LoadKind::begins_fade`]), whose camera work is [`crate::camera::settle`], which the
    /// host calls: the explore controller (`CClientExoApp`+0x114, its +0x60) given the controlled creature
    /// (`CameraControllerBase::SetTarget` 0x007EE840 with `GetControlledCreatureId` 0x005D5CA0; nothing where it has
    /// that one already), its reset byte +0x25 set and its slot +0x14 called (`SyncZoomToScene` 0x0076FD70), then its
    /// slot +0x1C (`CameraControllerExplore::Update` 0x007714B0) and `CameraRig::Update` (0x006C4C60) each given one
    /// step of 65505 s (the float at 0x00B07ECC), so the camera lands behind the creature at once. The fade's rest is
    /// not here: the creature's room (`CCObject::UpdateRoom` 0x00695D70) is the host's every frame
    /// (movement/ground.rs), and so is the area's focus object (`CCArea::SetFocusObject` 0x0067F5C0 with the creature's
    /// room +0x41C, the CALL at 0x006C616D): the host takes the controlled creature's room as the scene's focus each
    /// frame (light.rs). The tail jump at 0x006C6188 through the GUI system's (`CClientExoApp`+0x158,
    /// `DragonAgeGUISystem`, vtable 0x00B03504) slot +0x130 lands on `Stub::NoOp` (0x005BDCF0): it does nothing.
    ///
    /// Left: `SetFocusObject`'s `SelectFrameBufferEffects` (0x0067E350), which eases to the room's own frame-effect
    /// list (`CRoom` +0x260) where it has entries: no room's own list is read yet (0x0067F5C0 has no port).
    pub fn set_load_kind(&mut self, kind: i32) -> bool {
        use crate::gui::mode_effects::LoadKind;
        self.interface_mut().loading_kind = kind;
        let Some(load_kind) = LoadKind::from_i32(kind) else {
            // The kinds 0 and 1 end the load: the state's active byte cleared (0x006C64EB), so `IsFinished` answers
            // true.
            if LoadKind::ends_load(kind) {
                self.interface_mut().loading.active = false;
            }
            return false;
        };
        if load_kind.begins_fade() {
            return true;
        }
        // `UseWorldMapAsScreen` (0x006C6060), answered once here: with the world map's scene shown and a journey under
        // way the map is the load's screen and the GUI mode's leave pops nothing (+0x95 cleared, 0x006C60A8); a journey
        // begun later does not change the screen chosen.
        let map_shown = self
            .interface()
            .gui_shown
            .contains(&crate::gui::full_screen::Screen::WorldMap.id());
        let travel_state = self.world_map().travel_state().number();
        let shows_map =
            crate::gui::system::keeps_world_map_up(LoadKind::uses_world_map_as_screen(kind), map_shown, travel_state);
        self.interface_mut().loading_world_map_asked = shows_map;
        if shows_map {
            self.mode_states_mut().gui.pop_full_screens_on_leave = false;
        }
        self.game_mode_loading_state_begin();
        false
    }

    /// `GameModeLoadingState::Begin` (0x006C50B0): the state's active byte (+4) set, which `IsFinished` (0x006C51E0)
    /// answers by, and its fields cleared, of which the error code (+0) is a rule's here. It returns at once, changing
    /// nothing, where the active byte is already set (0x006C50B9), so a begin during a load keeps its fields. The
    /// interruptible and LOD bytes are the mode's (`GameModeLoading` +0xC4, +0xC7), not the state's: the mode's enter
    /// clears them.
    fn game_mode_loading_state_begin(&mut self) {
        if !self.interface().loading.active {
            self.interface_mut().loading.active = true; // MOV byte ptr [ESI + 0x4], 0x1 at 0x006C50EC
            self.interface_mut().loading_error = 0; // MOV dword ptr [ESI], EBX at 0x006C50C3
            self.save_marks_mut().begin_load(); // +0x68 and +0x70 zeroed
        }
    }

    /// `GameModeLoading::FailLoad` (0x006C5A60): a load failed with `code` (the game load's, the area list swap's and
    /// the area transition's routines call it). The box's string is chosen from the kind the mode runs (its slot +0x34,
    /// `GetLoadKind`, read at 0x006C5AA1 before the kind is cleared) and the code
    /// ([`crate::interface::mode_effects::fail_load`](crate::gui::mode_effects::fail_load)); the code is stored as the
    /// state's error (0x006C5B3D); the kind is set to 0 through slot +0x38 (`SetLoadKind` at 0x006C5B49), which ends
    /// the load, so the controller's next update takes what waits
    /// ([`crate::gui::World::takes_request_now`](crate::world::World::takes_request_now)); and GM_PREGAME (8) is filed
    /// unforced (`SetGameMode(8, 0, data)` at 0x006C5BD5) with a `GameModePregameData` of scene -1 (0x006C5BC0) and the
    /// box, or none where no string applies (0x006C5BC3), which the pregame mode shows as it is entered
    /// ([`crate::gui::PregameData`]). Nothing switches in the call. Answers the failure, whose reason the exe only
    /// assigns to a local string it then destroys (0x006C5B22, 0x006C5BE2): the host may log it.
    ///
    /// `CClientExoApp::UnloadModule` (0x005D6A50 at 0x006C5B2D) and `DeleteSaveGame` (0x005D4810 at 0x006C5B38) are
    /// made by the pregame mode's enter this files, which unloads first whatever asked for it (its host's
    /// [`crate::game_modes::game_mode_controller::FrameHost::pregame_unload`]: the world made again, its loaded save
    /// let go) and then shows the box over the start menu. Every failed load (a save's, an area transition's, an
    /// area's contents, a new game's) is this one function.
    pub fn fail_load(&mut self, code: i32) -> crate::gui::mode_effects::LoadFailure {
        let failure = crate::gui::mode_effects::fail_load(self.interface().loading_kind, code);
        self.interface_mut().loading_error = code; // MOV dword ptr [EBP], EBX at 0x006C5B3D
        self.set_load_kind(0); // slot +0x38 with 0, the CALL at 0x006C5B49
        let data = crate::gui::PregameData {
            scene: crate::gui::screens::NO_PREGAME_SCENE, // the data's +4, 0x006C5BC0
            popup: failure.popup(),                       // the data's +8, 0x006C5BC3
            credits_module: None,
        };
        // CALL 0x005D5E90 at 0x006C5BD5
        self.game_mode_controller_mut().set_game_mode(
            GameMode::Pregame,
            false,
            Some(crate::gui::ModeData::Pregame(data)),
        );
        failure
    }

    /// `GameModeLoading::UpdateAreaTransition` (0x006C7380), the routine of the area transition's kind (7): nothing
    /// where the load has failed already (the state's error, +0, nonzero: `JNZ` at 0x006C738C); a load failed with
    /// [`FAIL_LOAD_AREA`](crate::gui::mode_effects::FAIL_LOAD_AREA) where the request names no area (its tag's length,
    /// +0xE8, zero: `JZ` at 0x006C7395, `FailLoad` at 0x006C73B8); else `read_arrival_point` runs (`ReadArrivalPoint`
    /// 0x006C7080, CALL at 0x006C73A0), which sets the next kind itself where it finds the arrival and answers whether
    /// it did, and where it set none the kind becomes
    /// [`LOAD_KIND_NO_ARRIVAL`](crate::gui::mode_effects::LOAD_KIND_NO_ARRIVAL) through slot +0x38 (`SetLoadKind`,
    /// 0x006C73B2), which ends the load. Answers the failure where the load failed here.
    ///
    /// The host's `read_arrival_point` answers false for the area the party is in (0x006C7246,
    /// [`crate::world::transition::is_current_area`]): the mode is entered and left about such a request with no load,
    /// as the exe's is.
    pub fn update_area_transition(
        &mut self,
        area: &str,
        read_arrival_point: impl FnOnce(&mut Self) -> bool,
    ) -> Option<crate::gui::mode_effects::LoadFailure> {
        use crate::gui::mode_effects::{FAIL_LOAD_AREA, LOAD_KIND_NO_ARRIVAL};
        if self.interface().loading_error != 0 {
            return None;
        }
        if area.is_empty() {
            return Some(self.fail_load(FAIL_LOAD_AREA));
        }
        if !read_arrival_point(self) {
            self.set_load_kind(LOAD_KIND_NO_ARRIVAL);
        }
        None
    }

    /// `GameModeLoading::UpdateAreaListSwap` (0x006C8800), the routine of the area list swap's kind (4), step 1: the
    /// world's part once the party has left its area (`RemovePartyFromArea` 0x006C8720 and `AIMaster::Update`
    /// 0x0064AF00 at 0x006C8AF0..0x006C8B06,
    /// [`crate::vm::events::controlled_exits_area`](crate::scripting::events::controlled_exits_area)): the game paused
    /// (`SetPaused(1, 0)`, the CALL at 0x006C8B15) for the swap's steps. The host makes the routine's steps at once:
    /// the list left written and let go (steps 3 to 5), the new list read and its areas loaded (6 to 9), the arrival
    /// area switched to and its objects restored (0xA, 0xB), the party placed (0xD), then
    /// [`Self::update_area_list_swap_end`]. Step 1 also logs, sends the online telemetry (0x006C88FF..0x006C8ACB) and
    /// tells the GUI the load began (`NotifyGuiLoadStarted` 0x006C5EC0); step 2 resets the graphics device (slot +0xF0,
    /// 0x006C8B3F), step 7 and 8 set and update the resource tree (0x006C8C87..0x006C8D3C): none of them a rule of the
    /// world's.
    pub fn update_area_list_swap_begin(&mut self) {
        self.set_paused(true, false); // CALL 0x005D6740 at 0x006C8B15
    }

    /// Part of `GameModeLoading::UpdateAreaListSwap` (0x006C8800), the end of [`Self::update_area_list_swap_begin`]'s
    /// routine: steps 0xD and 0xE, once `PlaceParty` (0x006C73C0, the CALL at 0x006C8E18) has placed the party: step 0xD goes straight on to 0xE (0x006C8E1D), so unlike the light loading
    /// (0x006C8650) the swap leaves the loading mode's LOD gate as the mode's enter cleared it, until the area's load
    /// steps set it (0x006C9199); step 0xE unpauses the game (`SetPaused(0, 0)`, the CALL at 0x006C8E30), which a
    /// training mode refuses as it refuses every unpause ([`Self::set_paused`]). Answers whether the game is paused
    /// after it. The kind then becomes the area's load steps (`SetLoadKind(6)` through slot +0x38 at 0x006C8E57), which
    /// the host sets as it queues those steps ([`Self::begin_area_load_steps`]); the resource tree's name cleared
    /// (0x006C8E40) is the host's.
    pub fn update_area_list_swap_end(&mut self) -> bool {
        self.set_paused(false, false); // CALL 0x005D6740 at 0x006C8E30
        self.paused()
    }

    /// A load's routine has ended and the area's load steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0) follow: the
    /// routine sets the kind 6 through the mode's slot +0x38 (`SetLoadKind`) as its last work, a game load's last phase
    /// at 0x006C8328 (`LoadPhase::Finish`), the light loading's at 0x006C868D and the area list swap's at 0x006C8E57.
    /// The host makes the routines' work at once and then queues the steps' events, so it calls this before them. Only
    /// the loading mode sets a kind: an area shown with no load (a level from the command line) has none. Answers
    /// whether `BeginFade`'s camera work is due ([`Self::set_load_kind`]).
    ///
    /// The steps' first step asks for explore, forced (`SetGameMode(0, 1, 0)` at 0x006C8F91): the base request the
    /// controller takes once the steps have finished the load, where nothing was queued meanwhile.
    pub fn begin_area_load_steps(&mut self) -> bool {
        if self.game_mode_controller().mode() != GameMode::Loading {
            return false;
        }
        let fade = self.set_load_kind(LoadKind::AreaLoadSteps as i32);
        self.set_game_mode(GameMode::Explore, true); // step 1, CALL 0x006414A0 at 0x006C8F91
        fade
    }

    /// Applies the interruptible byte transition for a `GameModeLoading::UpdateGameLoad` (0x006C76F0) phase:
    /// `LoadPhase::NewSave` sets `Interface::loading.interruptible` at 0x006C7F70 when the load is not from a save
    /// (`SaveMarks::loaded_from_save` clear, +0x68) and has no start cutscene or start area (`!start_arrival`, +0x149),
    /// and `LoadPhase::AreaList` clears it at 0x006C7F9F.
    pub fn update_game_load_phase(&mut self, phase: crate::gui::mode_effects::LoadPhase, start_arrival: bool) {
        let saved_game = self.save_marks().loaded_from_save();
        self.interface_mut()
            .loading
            .update_game_load(phase, saved_game, start_arrival);
    }

    /// The loading mode's LOD gate set (`GameModeLoading` +0x14B := 1): by the load's worker (0x006C65C6), by the light
    /// loading once the party is placed (0x006C8650) and by the area load's steps while its chunks are pending
    /// (0x006C9199). Only the loading mode's enter clears it, so a set made in another mode stays until the next load.
    pub fn set_loading_lod(&mut self) {
        self.interface_mut().loading_lod = true;
    }

    /// Whether the current mode's frame tail runs `LodManager::Update` ([`GameMode::should_update_lod`]), the loading
    /// mode's gate being `Interface::loading_lod`.
    pub fn should_update_lod(&self, movie_playing: bool) -> bool {
        self.game_mode_controller()
            .mode()
            .should_update_lod(movie_playing, self.interface().loading_lod)
    }
}

/// `GameModeLoading::ResetWorldForLoad` (0x006C5E40), which the light loading runs as it begins (`UpdateLightLoading`
/// 0x006C8420's first step, after its pause): a transition to another area of the list in memory, the one load that
/// keeps the area left with its objects. The list swap does not call it; there the list let go takes its objects with
/// it. Of the area the party is in (`CurrentArea` 0x005FE470), still the area left:
/// - its sound objects made inactive and the music's intensity 0 (`SetSoundsAndMusicActive(0)` 0x0067C160, CALL
///   0x006C5E61): the audio host's, as it lets the area's sounds go;
/// - the area's own effects removed, the remove handlers run and the effects kept listed (its holder's slot 6,
///   `SEffectsHolder::RemoveAllEffects` 0x007A1710, CALL 0x006C5E75);
/// - every visual effect destroyed (`VfxManager::DestroyAllEffects` 0x0079E0B0): the host's, whose drawings go with the
///   area's root;
/// - every projectile cleared with no impact (`ClearProjectiles` 0x00442940, after the effects,
///   [`crate::game::combat::projectile_manager::clear_projectiles`]): one in flight lands nothing in the area arrived
///   at;
/// - every running bark ended, each with its conversation's end action (`CAmbientDialogManager::Clear(-1, 1, 1)`, the
///   pushes at 0x006C5E94 to 0x006C5E98): asked of the bark manager through [`crate::world::resources::BarkClears`];
/// - the GUI told (its slot +0x12C): no rule of the world's.
///
/// In the exe this comes before the party leaves the area (the arrival's step, 0x006C73C0), so a bark's end action runs
/// before the area's EXIT script; the host, which makes the transition at once, asks it as the transition begins.
pub fn reset_world_for_load(game: &mut crate::game::Game<'_>) {
    if let Some(area) = crate::game::party::selection::current_area(game.world) {
        crate::game::effects::suspend::remove_all_effects_keep(game, area);
    }
    crate::game::combat::projectile_manager::clear_projectiles(game.world);
    let every_bark = crate::conversation::ambient::BarkClear {
        of: None,
        cancel_fade: true,
    };
    if !game.world.bark_clears().0.contains(&every_bark) {
        game.world.bark_clears_mut().0.push(every_bark);
    }
}

#[cfg(test)]
impl World {
    /// The area and waypoint of the transition waiting on the queue, as plain strings.
    pub(crate) fn transition_asked(&self) -> Option<(String, String)> {
        self.area_transition_asked()
            .map(|a| (a.area.clone(), a.waypoint.clone()))
    }

    /// The object that asked for the transition waiting on the queue, none where none waits.
    pub(crate) fn transition_caller(&self) -> u32 {
        self.area_transition_asked().map_or(OBJECT_INVALID, |a| a.caller)
    }
}

#[cfg(test)]
mod reset_world_for_load_tests {
    use crate::conversation::ambient::BarkClear;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world with an area holding the selected hero: the world and the area.
    fn world_with_party() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "here", "here", w.module(), Vec3::ZERO);
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        crate::game::party::selection::select(&mut crate::scripting::delivery::functions(&mut w).game, hero, false);
        (w, area)
    }

    /// When the party goes to another area of the list in memory, the load shall end every running bark, whoever speaks
    /// it, cutting its speaker's face fade, before the area left is put aside with its objects.
    /// [GameModeLoading::ResetWorldForLoad 0x006C5E40: Clear(-1, 1, 1) at 0x006C5E94-0x006C5EA1; its one caller
    /// UpdateLightLoading 0x006C8420]
    #[test]
    fn a_transition_within_the_list_ends_every_running_bark() {
        let (mut w, _) = world_with_party();
        w.bark_clears_mut().0.clear();
        super::reset_world_for_load(&mut crate::scripting::delivery::functions(&mut w).game);
        let every_bark = BarkClear {
            of: None,
            cancel_fade: true,
        };
        assert_eq!(w.bark_clears().0, [every_bark]);
        assert!(
            every_bark.takes(12345, &[]),
            "a bark between two others than the party is ended too"
        );
    }

    /// When the party goes to another area of the list in memory, the load shall remove every projectile with no
    /// impact, so none in flight lands in the area arrived at. [GameModeLoading::ResetWorldForLoad 0x006C5E40:
    /// `ClearProjectiles` 0x00442940 after `VfxManager::DestroyAllEffects`]
    #[test]
    fn a_transition_within_the_list_clears_the_projectiles() {
        let (mut w, area) = world_with_party();
        let arrow = w.add(ObjectType::Projectile, "", "", area, Vec3::ZERO);
        w.insert_part(arrow, crate::game::effects::projectiles::Projectile::default());
        super::reset_world_for_load(&mut crate::scripting::delivery::functions(&mut w).game);
        assert!(w.get(arrow).is_none());
    }
}
