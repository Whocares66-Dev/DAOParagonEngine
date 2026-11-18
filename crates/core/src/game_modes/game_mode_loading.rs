//! `GameModeLoading`, the game mode a load runs in: a saved game's load, a save, an area transition. A load is asked like
//! any other mode, and made in steps by the mode's own update, a frame at a time.
//!
//! In order:
//! 1. **Asked** ([`World::ask_game_load`], [`World::ask_new_game`], [`World::ask_save`], [`World::ask_area_transition`]): a request for the
//!    loading mode filed with what the load needs ([`LoadingRequest`], `GameModeLoadingData`), forced, on the
//!    controller's queue (`SetGameMode(9, 1, data)` 0x006414A0). Nothing changes in the call: a load asked during a
//!    conversation or a cutscene waits for its end, as any queued request does. A transition asked while another waits
//!    replaces it (0x00641534).
//! 2. **Taken** by the controller's next update ([`World::accept_loading`], `GameModeLoading::AcceptData` 0x006C6D90): a
//!    save is refused over a base mode that does not allow saving or while other requests wait; anything else is taken,
//!    its kind set (which begins the loading state and clears its marks), the from-a-save mark copied, the save or the
//!    arrival point kept for the routine. Entered, the mode throws away what else was queued, a save's excepted.
//! 3. **Run** by the mode's update (`GameModeLoading::Update` 0x006C9680, a routine by the kind): the host carries out
//!    the routine the kind names ([`World::loading_routine`]): the saved game's load (`UpdateGameLoad` 0x006C76F0), the
//!    save's worker (`Worker` 0x006C6520, [`crate::save::worker`]), the transition (`UpdateAreaTransition` 0x006C7380,
//!    then the light loading or the list swap); each ends in the area's load steps (kind 6, `AreaLoadSteps`
//!    0x006C8EF0), whose first step asks for explore, forced, and whose last finishes the load once the area's
//!    post-load event has been delivered ([`World::update_loading_mode`]).
//! 4. **Left** by the controller's next update: what was queued during the load first, else explore.
//!
//! A load that fails ([`World::fail_load`]) finishes the mode and asks for the front end with its box.

use crate::gui::GameMode;
use crate::gui::mode_effects::LoadKind;
use crate::save::ask::SaveAsked;
use crate::save::worker::SaveWorker;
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
        ArrivalPoint {
            area: String::new(),
            waypoint: String::new(),
            caller: OBJECT_INVALID,
        }
    }
}

/// What a request for the loading mode carries (`GameModeLoadingData`, 0x110 bytes, vtable 0x00B1082C), by the family of
/// its constructor; its kind is the loading mode's state once it is taken ([`LoadKind`]).
#[derive(Clone, Debug, PartialEq)]
pub enum LoadingRequest {
    /// A game's load (`GameModeLoadingData_load` 0x006C5510, made by `CClientExoApp::LoadModule` 0x005D95C0): kind 2 from a
    /// save, the from-a-save flag set; kind 8 a new game's module.
    Game { from_save: bool },
    /// A save (0x006C56F0, made by `CClientExoApp::BeginSave` 0x005D7FC0): kind 3, the proxy's slot, kind and name.
    Save(SaveAsked),
    /// An area transition (`GameModeLoadingData_transition`, made by `CCModule::ForScript_DoAreaTransition` 0x00600A40):
    /// kind 7 and where it arrives.
    AreaTransition(ArrivalPoint),
}

impl LoadingRequest {
    /// The request's kind (`GameModeLoadingData` +4).
    pub fn kind(&self) -> LoadKind {
        match self {
            LoadingRequest::Game { from_save: true } => LoadKind::GameLoad,
            LoadingRequest::Game { from_save: false } => LoadKind::NewGame,
            LoadingRequest::Save(_) => LoadKind::Save,
            LoadingRequest::AreaTransition(_) => LoadKind::AreaTransition,
        }
    }

    /// The request as `AcceptData`'s test reads it ([`crate::gui::mode_effects::accepts_load_request`]).
    fn accepted_as(&self) -> crate::gui::mode_effects::LoadRequest {
        use crate::gui::mode_effects::LoadRequest;
        match self {
            LoadingRequest::Game { .. } => LoadRequest::Game,
            LoadingRequest::Save(asked) => LoadRequest::Save {
                save_kind: asked.kind.number(),
            },
            LoadingRequest::AreaTransition(_) => LoadRequest::Area,
        }
    }

    /// Whether the request is one of the transition kinds a newer one replaces on the queue (4, 5 and 7: the test at
    /// 0x0064150B).
    pub(crate) fn is_transition(&self) -> bool {
        matches!(self, LoadingRequest::AreaTransition(_))
    }
}

/// What the loading mode keeps of the request it took, for its routine: the arrival point (`GameModeLoading`'s
/// `ArrivalPoint`) and the save the worker writes (the state's slot +8, kind +0xC and name, here the worker itself).
#[derive(Clone, Debug, Default)]
pub struct GameModeLoading {
    arrival: Option<ArrivalPoint>,
    save: Option<SaveWorker>,
}

/// The routine the loading mode's update runs this frame (`GameModeLoading::Update` 0x006C9680, its switch on the kind),
/// for the host to carry out what needs the install and the picture.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadRoutine {
    /// Kinds 2 and 8, `UpdateGameLoad` (0x006C76F0): the game unloaded, the save read, its areas built, the party placed.
    GameLoad,
    /// Kind 3, `Worker` (0x006C6520): the save's wait and its writing ([`World::save_worker_mut`]).
    Save,
    /// Kind 7, `UpdateAreaTransition` (0x006C7380) into the light loading (`UpdateLightLoading` 0x006C8420) or the list
    /// swap (`UpdateAreaListSwap` 0x006C8800): the area left, the area arrived in shown, the party placed.
    AreaTransition(ArrivalPoint),
    /// Kind 6, `AreaLoadSteps` (0x006C8EF0): the area's load events, then the load's end ([`World::update_loading_mode`]).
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
    /// `GuiFSCommand::LoadModule` 0x0051B8D0 passing the from-a-save flag clear: `SetGameMode(9, 1, data)` with a kind 8
    /// request). Its routine is the game load's with the save's steps passed by (`UpdateGameLoad` 0x006C76F0).
    pub fn ask_new_game(&mut self) {
        self.ask_loading(LoadingRequest::Game { from_save: false });
    }

    /// A save asked for (`CClientExoApp::BeginSave` 0x005D7FC0, after its PRESAVE: `SetGameMode(9, 1, data)` with a kind 3
    /// request).
    pub fn ask_save(&mut self, asked: SaveAsked) {
        self.ask_loading(LoadingRequest::Save(asked));
    }

    /// An area transition asked for (`CCModule::ForScript_DoAreaTransition` 0x00600A40: `SetGameMode(9, 1, data)` at
    /// 0x00600B9F with a kind 7 request): to `area`, at its waypoint `waypoint`, asked by `caller`.
    pub fn ask_area_transition(&mut self, area: &str, waypoint: &str, caller: u32) {
        self.ask_loading(LoadingRequest::AreaTransition(ArrivalPoint {
            area: area.to_owned(),
            waypoint: waypoint.to_owned(),
            caller,
        }));
    }

    /// The request filed, forced (`SetGameMode(9, 1, data)` 0x006414A0).
    fn ask_loading(&mut self, request: LoadingRequest) {
        self.game_mode_controller
            .set_game_mode(GameMode::Loading, true, Some(crate::gui::ModeData::Loading(request)));
    }

    /// The arrival of the area transition waiting on the controller's queue, the newest first: none where no transition
    /// is asked for.
    pub fn area_transition_asked(&self) -> Option<&ArrivalPoint> {
        self.game_mode_controller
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
        self.game_mode_controller
            .requests()
            .iter()
            .any(|r| matches!(&r.data, Some(crate::gui::ModeData::Loading(LoadingRequest::Save(_)))))
    }

    /// `GameModeLoading::AcceptData` (0x006C6D90), asked by the controller's take before the old mode is left: a save is
    /// refused while other requests wait on the queue (but the post-campaign save) or where the base request's mode does
    /// not allow saving ([`crate::gui::mode_effects::accepts_load_request`]); taken, the kind is set through slot +0x38
    /// (`SetLoadKind` 0x006C63F0, which begins the loading state and zeroes its marks), then the request's part kept: a
    /// game's from-a-save flag into the state's +0x68, a save's slot and kind (the worker, at its wait, with the
    /// being-written mark of its step), a transition's arrival point. Answers whether it was taken.
    pub(crate) fn accept_loading(&mut self, request: LoadingRequest) -> bool {
        if !crate::gui::mode_effects::accepts_load_request(request.accepted_as(), &self.game_mode_controller) {
            return false;
        }
        self.set_load_kind(request.kind() as i32);
        match request {
            LoadingRequest::Game { from_save } => {
                if from_save {
                    self.save_marks.saved_game_accepted();
                }
            }
            LoadingRequest::Save(asked) => {
                self.save_marks.save_accepted();
                self.loading_mode.save = Some(SaveWorker::new(asked));
            }
            LoadingRequest::AreaTransition(arrival) => self.loading_mode.arrival = Some(arrival),
        }
        true
    }

    /// The routine the loading mode's update runs this frame (`GameModeLoading::Update` 0x006C9680), by the kind: none
    /// outside the loading mode, once the load is over, and for the kinds the host's transition carries out within its
    /// own routine (4 and 5).
    pub fn loading_routine(&self) -> Option<LoadRoutine> {
        if self.game_mode_controller.mode() != GameMode::Loading || self.interface.loading.is_finished() {
            return None;
        }
        match LoadKind::from_i32(self.interface.loading_kind)? {
            LoadKind::GameLoad | LoadKind::NewGame => Some(LoadRoutine::GameLoad),
            LoadKind::Save => Some(LoadRoutine::Save),
            LoadKind::AreaTransition => Some(LoadRoutine::AreaTransition(
                self.loading_mode.arrival.clone().unwrap_or_default(),
            )),
            LoadKind::AreaLoadSteps => Some(LoadRoutine::AreaLoadSteps),
            LoadKind::AreaListSwap | LoadKind::LightLoading => None,
        }
    }

    /// The save the loading mode writes, while it is at it.
    pub fn save_worker_mut(&mut self) -> Option<&mut SaveWorker> {
        self.loading_mode.save.as_mut()
    }

    /// The save written ([`SaveWorker::finish`]): the worker let go and the game handed back.
    pub fn finish_save(&mut self) {
        if let Some(worker) = self.loading_mode.save.take() {
            worker.finish(self);
        }
    }

    /// The area load steps' end, the part of `AreaLoadSteps` (0x006C8EF0) the loading mode's update makes once the host's
    /// drains have delivered the events the steps queued ([`crate::world::area::area_load_steps`]): with no area-load event
    /// left on the queue (38 to 43: the area's PRELOADEXIT and POSTLOADEXIT of a load or a saved game's), the LOD gate
    /// set (step 6, 0x006C9199) and the kind set to 1 through slot +0x38 (step 8, 0x006C9357), which finishes the load:
    /// the controller's next update takes what was queued meanwhile, else the explore the steps' first step asked for.
    /// Nothing in another kind or mode.
    pub fn update_loading_mode(&mut self) {
        if self.loading_routine() != Some(LoadRoutine::AreaLoadSteps) {
            return;
        }
        let area_load_events = crate::world::area::AREALOAD_PRELOADEXIT
            ..=crate::world::area::AREALOAD_POSTLOADEXIT + crate::world::area::SAVED_LOAD_STEP;
        if area_load_events.into_iter().any(|kind| self.has_queued(kind)) {
            return;
        }
        self.set_loading_lod(); // step 6, 0x006C9199
        self.set_load_kind(crate::gui::mode_effects::LOAD_KIND_NO_ARRIVAL); // step 8, slot +0x38 at 0x006C9357
    }

    /// The load is over: the loading state's active byte cleared, so the mode's `IsFinished` (0x006C51E0) answers true
    /// and the controller's next update takes the queue first (a conversation or a cut asked during the load), else
    /// the base request. Nothing in any other mode.
    pub fn mark_loading_finished(&mut self) {
        if self.game_mode_controller.mode() == GameMode::Loading {
            self.interface.loading.active = false;
        }
    }

    /// `GameModeLoading::SetLoadKind` (0x006C63F0): the kind kept (`GameModeLoadingData` +0, the store at 0x006C63F8), and of its
    /// case what the rules hold: whether it called `UseWorldMapAsScreen` (0x006C6060; the kinds 4, 5 and 7, CALLs 0x006C647A,
    /// 0x006C64AC and 0x006C64CF) or set a screen of its own (2, 3 and 8), kept as [`crate::gui::Interface::loading_world_map_asked`]
    /// for the host's load screen; the area load steps' kind (6) and the kinds no case takes leave it. Every case but 0, 1 and
    /// 6 begins the loading state (`GameModeLoadingState::Begin` 0x006C50B0, [`Self::game_mode_loading_state_begin`]); the
    /// screens (`SetScreen` 0x006C5FE0) are the host's, and so is each routine's first phase, which the kinds 2, 3, 4, 5
    /// and 8 set to 1 in the state (+0x64 `SetDword_0x64` 0x00537F80, +0x70 0x0089AFA0, +0x6C 0x0089AF90): the host runs
    /// the routines' phases.
    ///
    /// Answers whether the case ran `GameModeLoading::BeginFade` (0x006C60F0, the CALL at 0x006C64C4, [`crate::gui::mode_effects::LoadKind::begins_fade`]),
    /// whose camera work is [`crate::camera::settle`], which the host calls: the explore controller
    /// (`CClientExoApp`+0x114, its +0x60) given the controlled creature (`CameraControllerBase::SetTarget` 0x007EE840 with
    /// `GetControlledCreatureId` 0x005D5CA0; nothing where it has that one already), its reset byte +0x25 set and its slot
    /// +0x14 called (`SyncZoomToScene` 0x0076FD70), then its slot +0x1C (`CameraControllerExplore::Update` 0x007714B0) and
    /// `CameraRig::Update` (0x006C4C60) each given one step of 65505 s (the float at 0x00B07ECC), so the camera lands
    /// behind the creature at once. The fade's rest is not here: the creature's room
    /// (`CCObject::UpdateRoom` 0x00695D70) is the host's every frame (movement/ground.rs), and so is the area's focus object
    /// (`CCArea::SetFocusObject` 0x0067F5C0 with the creature's room +0x41C, the CALL at 0x006C616D): the host takes the
    /// controlled creature's room as the scene's focus each frame (light.rs). The tail jump at 0x006C6188 through the GUI
    /// system's (`CClientExoApp`+0x158, `DragonAgeGUISystem`, vtable 0x00B03504) slot +0x130 lands on `Stub::NoOp`
    /// (0x005BDCF0): it does nothing.
    ///
    /// Left: `SetFocusObject`'s `SelectFrameBufferEffects` (0x0067E350), which eases to the room's own frame-effect list
    /// (`CRoom` +0x260) where it has entries: no room's own list is read yet (0x0067F5C0 has no port).
    pub fn set_load_kind(&mut self, kind: i32) -> bool {
        use crate::gui::mode_effects::LoadKind;
        self.interface.loading_kind = kind;
        let Some(load_kind) = LoadKind::from_i32(kind) else {
            // The kinds 0 and 1 end the load: the state's active byte cleared (0x006C64EB), so `IsFinished` answers true.
            if LoadKind::ends_load(kind) {
                self.interface.loading.active = false;
            }
            return false;
        };
        if load_kind.begins_fade() {
            return true;
        }
        self.interface.loading_world_map_asked = LoadKind::uses_world_map_as_screen(kind);
        self.game_mode_loading_state_begin();
        false
    }

    /// `GameModeLoadingState::Begin` (0x006C50B0): the state's active byte (+4) set, which `IsFinished` (0x006C51E0) answers
    /// by, and its fields cleared, of which the error code (+0) is a rule's here. It returns at once, changing nothing, where
    /// the active byte is already set (0x006C50B9), so a begin during a load keeps its fields. The interruptible and LOD bytes
    /// are the mode's (`GameModeLoading` +0xC4, +0xC7), not the state's: the mode's enter clears them.
    fn game_mode_loading_state_begin(&mut self) {
        if !self.interface.loading.active {
            self.interface.loading.active = true; // MOV byte ptr [ESI + 0x4], 0x1 at 0x006C50EC
            self.interface.loading_error = 0; // MOV dword ptr [ESI], EBX at 0x006C50C3
            self.save_marks.begin_load(); // +0x68 and +0x70 zeroed
        }
    }

    /// `GameModeLoading::FailLoad` (0x006C5A60): a load failed with `code` (the game load's, the area list swap's and the
    /// area transition's routines call it). The box's string is chosen from the kind the mode runs (its slot +0x34,
    /// `GetLoadKind`, read at 0x006C5AA1 before the kind is cleared) and the code
    /// ([`crate::interface::mode_effects::fail_load`]); the code is stored as the state's error (0x006C5B3D); the kind is set
    /// to 0 through slot +0x38 (`SetLoadKind` at 0x006C5B49), which ends the load, so the controller's next update takes
    /// what waits ([`crate::gui::World::takes_request_now`]); and GM_PREGAME (8) is filed unforced (`SetGameMode(8, 0, data)`
    /// at 0x006C5BD5) with a `GameModePregameData` of scene -1 (0x006C5BC0) and the box, or none where no string applies
    /// (0x006C5BC3), which the pregame mode shows as it is entered ([`crate::gui::Interface::pregame_popup`]). Nothing switches in
    /// the call. Answers the failure, whose reason the exe only assigns to a local string it then destroys (0x006C5B22,
    /// 0x006C5BE2): the host may log it.
    ///
    /// The host's: `CClientExoApp::UnloadModule` (0x005D6A50 at 0x006C5B2D) and `DeleteSaveGame` (0x005D4810 at
    /// 0x006C5B38) are made by its start-over when it sees the pregame mode entered from the game (the world made again,
    /// its loaded save let go). That start-over makes a new world, and the start menu's host shows no script-side box, so
    /// the failure's box is asked for here and not yet seen there.
    pub fn fail_load(&mut self, code: i32) -> crate::gui::mode_effects::LoadFailure {
        let failure = crate::gui::mode_effects::fail_load(self.interface.loading_kind, code);
        self.interface.loading_error = code; // MOV dword ptr [EBP], EBX at 0x006C5B3D
        self.set_load_kind(0); // slot +0x38 with 0, the CALL at 0x006C5B49
        self.interface.pregame_scene = -1; // the data's +4, 0x006C5BC0
        self.interface.pregame_popup = failure.popup(); // the data's +8, 0x006C5BC3
        self.set_game_mode(GameMode::Pregame, false); // CALL 0x005D5E90 at 0x006C5BD5
        failure
    }

    /// `GameModeLoading::UpdateAreaTransition` (0x006C7380), the routine of the area transition's kind (7): nothing where the
    /// load has failed already (the state's error, +0, nonzero: `JNZ` at 0x006C738C); a load failed with
    /// [`FAIL_LOAD_AREA`](crate::interface::mode_effects::FAIL_LOAD_AREA) where the request names no area (its tag's length,
    /// +0xE8, zero: `JZ` at 0x006C7395, `FailLoad` at 0x006C73B8); else `read_arrival_point` runs (`ReadArrivalPoint`
    /// 0x006C7080, CALL at 0x006C73A0), which sets the next kind itself where it finds the arrival and answers whether it did,
    /// and where it set none the kind becomes [`LOAD_KIND_NO_ARRIVAL`](crate::interface::mode_effects::LOAD_KIND_NO_ARRIVAL)
    /// through slot +0x38 (`SetLoadKind`, 0x006C73B2), which ends the load. Answers the failure where the load failed here.
    ///
    /// The host's `read_arrival_point` answers false for the area the party is in (0x006C7246,
    /// [`crate::world::transition::is_current_area`]): the mode is entered and left about such a request with no load, as
    /// the exe's is.
    pub fn update_area_transition(
        &mut self,
        area: &str,
        read_arrival_point: impl FnOnce(&mut Self) -> bool,
    ) -> Option<crate::gui::mode_effects::LoadFailure> {
        use crate::gui::mode_effects::{FAIL_LOAD_AREA, LOAD_KIND_NO_ARRIVAL};
        if self.interface.loading_error != 0 {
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

    /// `GameModeLoading::UpdateAreaListSwap` (0x006C8800), the routine of the area list swap's kind (4), step 1: the world's
    /// part once the party has left its area (`RemovePartyFromArea` 0x006C8720 and `AIMaster::Update` 0x0064AF00 at
    /// 0x006C8AF0..0x006C8B06, [`crate::vm::events::controlled_exits_area`]): the game paused (`SetPaused(1, 0)`, the CALL at
    /// 0x006C8B15) for the swap's steps. The host makes the routine's steps at once: the list left written and let go (steps 3
    /// to 5), the new list read and its areas loaded (6 to 9), the arrival area switched to and its objects restored (0xA,
    /// 0xB), the party placed (0xD), then [`Self::update_area_list_swap_end`]. Step 1 also logs, sends the online telemetry
    /// (0x006C88FF..0x006C8ACB) and tells the GUI the load began (`NotifyGuiLoadStarted` 0x006C5EC0); step 2 resets the
    /// graphics device (slot +0xF0, 0x006C8B3F), step 7 and 8 set and update the resource tree (0x006C8C87..0x006C8D3C):
    /// none of them a rule of the world's.
    pub fn update_area_list_swap_begin(&mut self) {
        self.set_paused(true); // CALL 0x005D6740 at 0x006C8B15
    }

    /// `GameModeLoading::UpdateAreaListSwap` (0x006C8800), steps 0xD and 0xE, once `PlaceParty` (0x006C73C0, the CALL at
    /// 0x006C8E18) has placed the party: step 0xD goes straight on to 0xE (0x006C8E1D), so unlike the light loading
    /// (0x006C8650) the swap leaves the loading mode's LOD gate as the mode's enter cleared it, until the area's load steps
    /// set it (0x006C9199); step 0xE unpauses the game (`SetPaused(0, 0)`, the CALL at 0x006C8E30), which a training mode
    /// refuses as it refuses every unpause ([`Self::set_paused`]). Answers whether the game is paused after it, for the host's
    /// clock. The kind then becomes the area's load steps (`SetLoadKind(6)` through slot +0x38 at 0x006C8E57), which the host
    /// sets as it queues those steps ([`Self::begin_area_load_steps`]); the resource tree's name cleared (0x006C8E40) is the
    /// host's.
    pub fn update_area_list_swap_end(&mut self) -> bool {
        self.set_paused(false); // CALL 0x005D6740 at 0x006C8E30
        self.paused()
    }

    /// A load's routine has ended and the area's load steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0) follow: the routine
    /// sets the kind 6 through the mode's slot +0x38 (`SetLoadKind`) as its last work, a game load's last phase at 0x006C8328
    /// ([`LoadPhase::Finish`](crate::interface::mode_effects::LoadPhase)), the light loading's at 0x006C868D and the area list
    /// swap's at 0x006C8E57. The host makes the routines' work at once and then queues the steps' events, so it calls this
    /// before them. Only the loading mode sets a kind: an area shown with no load (a level from the command line) has none.
    /// Answers whether `BeginFade`'s camera work is due ([`Self::set_load_kind`]).
    ///
    /// The steps' first step asks for explore, forced (`SetGameMode(0, 1, 0)` at 0x006C8F91): the base request the
    /// controller takes once the steps have finished the load, where nothing was queued meanwhile.
    pub fn begin_area_load_steps(&mut self) -> bool {
        if self.game_mode_controller.mode() != GameMode::Loading {
            return false;
        }
        let fade = self.set_load_kind(LoadKind::AreaLoadSteps as i32);
        self.set_game_mode(GameMode::Explore, true); // step 1, CALL 0x006414A0 at 0x006C8F91
        fade
    }

    /// The loading mode's LOD gate set (`GameModeLoading` +0x14B := 1): by the load's worker (0x006C65C6), by the light loading
    /// once the party is placed (0x006C8650) and by the area load's steps while its chunks are pending (0x006C9199). Only the
    /// loading mode's enter clears it, so a set made in another mode stays until the next load.
    pub fn set_loading_lod(&mut self) {
        self.interface.loading_lod = true;
    }

    /// Whether the current mode's frame tail runs `LodManager::Update` ([`GameMode::should_update_lod`]), the loading mode's
    /// gate being [`Interface::loading_lod`].
    pub fn should_update_lod(&self, movie_playing: bool) -> bool {
        self.game_mode_controller
            .mode()
            .should_update_lod(movie_playing, self.interface.loading_lod)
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
mod tests {
    use super::*;
    use crate::gui::mode_effects::FAIL_BAD_SAVE;
    use crate::gui::mode_effects::FAIL_CHARACTER;
    use crate::gui::mode_effects::FAIL_LOAD_AREA;
    use crate::gui::mode_effects::FAIL_NO_IFO;
    use crate::gui::mode_effects::FAIL_POPUP_BUTTON;
    use crate::gui::mode_effects::FAIL_POPUP_EVENT;
    use crate::gui::mode_effects::FAIL_VERSION;

    /// A world in the loading mode, its load of `kind` begun by the request that carries it (the kinds 4, 5 and 6 set by a
    /// transition's routine after its own kind began the state).
    fn loading(kind: i32) -> World {
        let mut w = World::default();
        w.begin_loading(kind);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
        assert!(w.interface.loading.active, "the request's kind began the state");
        w
    }

    /// `GameModeLoading::FailLoad` (0x006C5A60), the jump table at 0x006C5AB5 on the kind read through slot +0x34: the
    /// kinds 2 and 8 give the string 0x609F6, the kinds 4, 5 and 7 give 0x609F8, the kinds 3 and 6 give none. The codes
    /// 0x11 and 0x12 keep the kind's string.
    #[test]
    fn fail_load_0x006c5a60_takes_the_string_of_the_load_kind() {
        for (kind, string) in [
            (2, 0x609F6),
            (8, 0x609F6),
            (4, 0x609F8),
            (5, 0x609F8),
            (7, 0x609F8),
            (3, 0),
            (6, 0),
        ] {
            for code in [FAIL_NO_IFO, FAIL_LOAD_AREA] {
                let mut w = loading(kind);
                assert_eq!(w.fail_load(code).string, string, "kind {kind} code {code:#x}");
            }
        }
        // A kind outside 2 to 8 (the `JA` at 0x006C5AAC): none.
        let mut w = World::default();
        assert_eq!(w.interface.loading_kind, 0);
        assert_eq!(w.fail_load(FAIL_LOAD_AREA).string, 0);
    }

    /// `UpdateAreaTransition` (0x006C7380), `JNZ` at 0x006C738C: a load whose state has an error already is left alone: the
    /// `ReadArrivalPoint` is not called, the load not failed, the kind kept.
    #[test]
    fn update_area_transition_0x006c7380_does_nothing_once_the_load_has_failed() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
        w.interface.loading_error = FAIL_NO_IFO;
        let mut read = false;
        let failed = w.update_area_transition("a", |_| {
            read = true;
            false
        });
        assert!(failed.is_none());
        assert!(!read, "ReadArrivalPoint is not called");
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaTransition as i32
        );
        assert_eq!(w.interface.loading_error, FAIL_NO_IFO);
        assert!(w.interface.loading.active);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
        // An empty area changes nothing either: the error is tested first.
        assert!(w.update_area_transition("", |_| true).is_none());
        assert_eq!(w.interface.loading_error, FAIL_NO_IFO);
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaTransition as i32
        );
    }

    /// `UpdateAreaTransition` (0x006C7380), `JZ` at 0x006C7395: a request naming no area fails the load with 0x12
    /// (`FailLoad` at 0x006C73B8), the kind 7's box (0x609F8), and `ReadArrivalPoint` is not called.
    #[test]
    fn update_area_transition_0x006c7380_fails_a_request_naming_no_area() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
        let mut read = false;
        let failure = w
            .update_area_transition("", |_| {
                read = true;
                true
            })
            .expect("the load fails");
        assert!(!read, "ReadArrivalPoint is not called");
        assert_eq!(failure.reason, Some("LOAD AREA FAILED"));
        assert_eq!(failure.string, 0x609F8);
        assert_eq!(w.interface.loading_error, FAIL_LOAD_AREA);
        assert_eq!(w.interface.loading_kind, 0);
        assert!(w.interface.loading.is_finished());
        assert!(w.interface.pregame_popup.is_some());
    }

    /// `UpdateAreaTransition` (0x006C7380), `JNZ` at 0x006C73A7: where `ReadArrivalPoint` answers true the kind it set
    /// stands and the load goes on.
    #[test]
    fn update_area_transition_0x006c7380_keeps_the_kind_the_arrival_set() {
        for kind in [
            crate::gui::mode_effects::LoadKind::AreaListSwap,
            crate::gui::mode_effects::LoadKind::LightLoading,
        ] {
            let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
            let failed = w.update_area_transition("a", |w| {
                w.set_load_kind(kind as i32);
                true
            });
            assert!(failed.is_none());
            assert_eq!(w.interface.loading_kind, kind as i32, "{kind:?}");
            assert!(w.interface.loading.active, "{kind:?}");
            assert_eq!(w.interface.loading_error, 0);
        }
    }

    /// `UpdateAreaTransition` (0x006C7380), 0x006C73A9 to 0x006C73B2: where `ReadArrivalPoint` answers false the kind
    /// becomes 1 through `SetLoadKind`, which ends the load; no error is set.
    #[test]
    fn update_area_transition_0x006c7380_ends_the_load_where_no_arrival_is_found() {
        use crate::gui::mode_effects::LOAD_KIND_NO_ARRIVAL;
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
        let mut read = false;
        let failed = w.update_area_transition("a", |_| {
            read = true;
            false
        });
        assert!(failed.is_none());
        assert!(read);
        assert_eq!(LOAD_KIND_NO_ARRIVAL, 1);
        assert_eq!(w.interface.loading_kind, LOAD_KIND_NO_ARRIVAL);
        assert!(w.interface.loading.is_finished());
        assert_eq!(w.interface.loading_error, 0);
        assert!(w.interface.pregame_popup.is_none(), "not a failure");
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 1: once the party has left, the game is paused (`SetPaused(1, 0)` at
    /// 0x006C8B15), whatever it was.
    #[test]
    fn update_area_list_swap_0x006c8800_step_1_pauses_the_game() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        assert!(!w.paused());
        w.update_area_list_swap_begin();
        assert!(w.paused());
        // Already paused: stays so.
        w.update_area_list_swap_begin();
        assert!(w.paused());
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xE: the game unpaused (`SetPaused(0, 0)` at 0x006C8E30), a game the player had
    /// paused before the swap too, since step 1 paused it anyway.
    #[test]
    fn update_area_list_swap_0x006c8800_step_0xe_unpauses_the_game() {
        for paused_before in [false, true] {
            let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
            w.set_paused(paused_before);
            w.update_area_list_swap_begin();
            assert!(!w.update_area_list_swap_end(), "paused before: {paused_before}");
            assert!(!w.paused(), "paused before: {paused_before}");
        }
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xE's unpause passes byPlayer 0, so a training mode refuses it
    /// (`CClientExoApp::SetPaused` 0x005D6780..0x005D67AF): the game stays as step 1 paused it, and the answer says so.
    #[test]
    fn update_area_list_swap_0x006c8800_a_training_mode_keeps_the_game_paused() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        w.interface.training_mode = 1;
        w.update_area_list_swap_begin();
        assert!(w.update_area_list_swap_end());
        assert!(w.paused());
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xD goes from `PlaceParty` straight on to 0xE (0x006C8E18..0x006C8E21): unlike the
    /// light loading (0x006C8650) it sets no LOD gate (+0x14B), so the loading mode updates no LOD until the area's load steps.
    #[test]
    fn update_area_list_swap_0x006c8800_sets_no_lod_gate_after_the_party_is_placed() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        w.update_area_list_swap_begin();
        w.update_area_list_swap_end();
        assert!(!w.interface.loading_lod);
        assert!(!w.should_update_lod(false));
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xE ends by setting the kind 6 through slot +0x38 (`SetLoadKind` at 0x006C8E57): the
    /// swap's pause and unpause leave the kind 4 as it is, and the area's load steps make it 6, whose case begins the fade.
    #[test]
    fn update_area_list_swap_0x006c8800_the_kind_becomes_the_area_load_steps() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        w.update_area_list_swap_begin();
        w.update_area_list_swap_end();
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaListSwap as i32
        );
        assert!(w.begin_area_load_steps(), "kind 6, BeginFade");
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32
        );
        assert!(!w.paused(), "the kind's case leaves the unpause");
    }

    /// `FailLoad` (0x006C5A60), the switch at 0x006C5AEC: the code 0x21 gives the string 0x5B697 (0x006C5B01), the codes
    /// 0x22 and 0x23 give 0x609F7 (0x006C5B19), whatever the kind gave; a code with no case keeps the kind's.
    #[test]
    fn fail_load_0x006c5a60_code_overrides_the_kinds_string() {
        for kind in [2, 3, 7] {
            let mut w = loading(kind);
            assert_eq!(
                w.fail_load(FAIL_BAD_SAVE).string,
                crate::gui::load_slot::LOAD_FAILED_TEXT as u32
            );
            assert_eq!(crate::gui::load_slot::LOAD_FAILED_TEXT, 0x5B697);
            for code in [FAIL_VERSION, FAIL_CHARACTER] {
                let mut w = loading(kind);
                assert_eq!(w.fail_load(code).string, 0x609F7, "kind {kind} code {code:#x}");
            }
        }
        let mut w = loading(7);
        assert_eq!(
            w.fail_load(0x13).string,
            0x609F8,
            "0x13 has no case: the kind's string stands"
        );
        let mut w = loading(2);
        assert_eq!(
            w.fail_load(0x24).string,
            0x609F6,
            "past the table (the `JA` at 0x006C5AE3)"
        );
    }

    /// `FailLoad` (0x006C5A60): the code is stored as the loading state's error (`MOV [EBP], EBX` at 0x006C5B3D), a code
    /// with no case too.
    #[test]
    fn fail_load_0x006c5a60_stores_the_code_as_the_states_error() {
        for code in [FAIL_NO_IFO, FAIL_BAD_SAVE, FAIL_CHARACTER, 0x13, 99] {
            let mut w = loading(2);
            assert_eq!(w.interface.loading_error, 0);
            w.fail_load(code);
            assert_eq!(w.interface.loading_error, code);
        }
    }

    /// `FailLoad` (0x006C5A60) sets the kind 0 through slot +0x38 (0x006C5B49): `SetLoadKind` (0x006C63F0) stores it
    /// (0x006C63F8) and its case for 0 clears the state's active byte (0x006C64EB), so `IsFinished` (0x006C51E0) answers
    /// true.
    #[test]
    fn fail_load_0x006c5a60_clears_the_kind_and_finishes_the_load() {
        let mut w = loading(7);
        assert!(!w.interface.loading.is_finished());
        w.fail_load(FAIL_LOAD_AREA);
        assert_eq!(w.interface.loading_kind, 0);
        assert!(w.interface.loading.is_finished());
    }

    /// `FailLoad` (0x006C5A60): `SetGameMode(8, 0, data)` (0x006C5BD5) files GM_PREGAME on the controller's stack, unforced;
    /// nothing switches inside the call.
    #[test]
    fn fail_load_0x006c5a60_files_pregame_unforced_and_switches_nothing() {
        let mut w = loading(2);
        w.fail_load(FAIL_BAD_SAVE);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Loading, "filed, not switched");
        assert_eq!(w.game_mode_controller.requests().len(), 1);
        assert_eq!(w.game_mode_controller.requests()[0].mode, GameMode::Pregame);
        assert!(!w.game_mode_controller.requests()[0].force);
        assert!(w.interface.popups.is_empty(), "the box is the pregame mode's to show");
    }

    /// `FailLoad` (0x006C5A60): the pregame data's scene is -1 (`MOV [EAX + 4], EDI` at 0x006C5BC0, EDI -1), so the
    /// pregame mode pushes none.
    #[test]
    fn fail_load_0x006c5a60_gives_the_pregame_data_no_scene() {
        let mut w = loading(2);
        w.interface.pregame_scene = 62;
        w.fail_load(FAIL_VERSION);
        assert_eq!(w.interface.pregame_scene, -1);
    }

    /// `FailLoad` (0x006C5A60), 0x006C5B51 to 0x006C5BA4: with a string the data carries a box whose text is the string,
    /// with no input field (+0x138 cleared at 0x006C5B8D), one button labelled 0x4F76B (0x006C5B85) that sends
    /// "GUI.DialogBoxClosed" (0x006C5B99). With no string (the `JZ` at 0x006C5B4F) the data's box is null.
    #[test]
    fn fail_load_0x006c5a60_builds_the_box_only_for_a_string() {
        let mut w = loading(2);
        w.fail_load(FAIL_CHARACTER);
        let popup = w.interface.pregame_popup.as_ref().expect("a string: a box");
        assert_eq!(popup.message, 0x609F7);
        assert!(!popup.input);
        assert_eq!(popup.argument, None);
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!((button.label, FAIL_POPUP_BUTTON), (0x4F76B, 0x4F76B));
        assert_eq!(
            (button.callback.as_str(), FAIL_POPUP_EVENT),
            ("GUI.DialogBoxClosed", "GUI.DialogBoxClosed")
        );

        // A save's kind (3) with a code that names no string: no box.
        let mut w = loading(3);
        w.fail_load(FAIL_LOAD_AREA);
        assert_eq!(w.interface.pregame_popup, None);
    }

    /// The controller's update after a `FailLoad` (0x006C5A60): the loading mode is finished (`IsFinished` 0x006C51E0), so
    /// `TakeRequest` (0x00640C60) takes the pregame request, and `GameModePregame::Enter` (0x0064CB50) shows the data's box
    /// (`ShowPopup` at 0x0064CCC4), once; a failure with no string shows none.
    #[test]
    fn fail_load_0x006c5a60_pregame_is_taken_at_the_next_update_and_shows_the_box() {
        let mut w = loading(2);
        w.fail_load(FAIL_BAD_SAVE);
        w.tick(w.now);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
        assert_eq!(w.game_mode_controller.previous_mode(), GameMode::Loading);
        let [popup] = w.interface.popups.as_slice() else {
            panic!("one box shown");
        };
        assert_eq!(popup.message, crate::gui::load_slot::LOAD_FAILED_TEXT);
        assert_eq!(w.interface.pregame_popup, None, "handed to the GUI system");
        w.tick(w.now);
        assert_eq!(w.interface.popups.len(), 1, "shown once");

        let mut w = loading(3);
        w.fail_load(FAIL_NO_IFO);
        w.tick(w.now);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
        assert!(w.interface.popups.is_empty());
    }

    /// `FailLoad` (0x006C5A60) reads the kind (0x006C5AA1) before it clears it (0x006C5B49): the box has the kind's string
    /// although the kind is 0 when the call returns.
    #[test]
    fn fail_load_0x006c5a60_reads_the_kind_before_clearing_it() {
        let mut w = loading(4);
        let failure = w.fail_load(FAIL_LOAD_AREA);
        assert_eq!(w.interface.loading_kind, 0);
        assert_eq!(failure.string, 0x609F8);
        assert_eq!(w.interface.pregame_popup.as_ref().map(|p| p.message), Some(0x609F8));
    }

    /// `GameModeLoadingState::Begin` (0x006C50B0) after a `FailLoad` (0x006C5A60): the state's active byte is clear, so the
    /// begin clears its fields, the error code (+0) `FailLoad` stored among them.
    #[test]
    fn fail_load_0x006c5a60_error_is_cleared_by_the_next_loads_begin() {
        let mut w = loading(2);
        w.fail_load(FAIL_CHARACTER);
        assert_eq!(w.interface.loading_error, FAIL_CHARACTER);
        w.tick(w.now);
        w.begin_loading(2);
        assert_eq!(w.interface.loading_error, 0);
        assert!(w.interface.loading.active);
        assert_eq!(w.interface.loading_kind, 2);
    }

    /// `SetLoadKind` (0x006C63F0) as `FailLoad` (0x006C5A60) relies on it: only the kinds 0 and 1 take the case at
    /// 0x006C64E5 that clears the active byte; a kind above 8 takes none (the `JA` at 0x006C6405) and 6 only begins the
    /// fade (0x006C64C4), each leaving a load under way.
    #[test]
    fn set_load_kind_0x006c63f0_only_the_kinds_0_and_1_end_the_load() {
        for (kind, ends) in [(0, true), (1, true), (6, false), (9, false), (100, false)] {
            let mut w = loading(2);
            w.interface.loading_error = FAIL_CHARACTER;
            w.set_load_kind(kind);
            assert_eq!(w.interface.loading_kind, kind);
            assert_eq!(w.interface.loading.is_finished(), ends, "kind {kind}");
            // The case writes the active byte alone: the state's error code (+0) stays.
            assert_eq!(w.interface.loading_error, FAIL_CHARACTER, "kind {kind}");
        }
    }

    /// The kinds whose case begins the loading state (`GameModeLoadingState::Begin` 0x006C50B0, the CALLs at 0x006C6418,
    /// 0x006C643F, 0x006C6466, 0x006C6498 and 0x006C64DA): 2, 3, 4, 5, 7 and 8.
    const BEGINNING_KINDS: [crate::gui::mode_effects::LoadKind; 6] = [
        crate::gui::mode_effects::LoadKind::GameLoad,
        crate::gui::mode_effects::LoadKind::Save,
        crate::gui::mode_effects::LoadKind::AreaListSwap,
        crate::gui::mode_effects::LoadKind::LightLoading,
        crate::gui::mode_effects::LoadKind::AreaTransition,
        crate::gui::mode_effects::LoadKind::NewGame,
    ];

    /// `SetLoadKind` (0x006C63F0) stores the kind (0x006C63F8) before its switch, whatever case takes it or none.
    #[test]
    fn set_load_kind_0x006c63f0_stores_every_kind() {
        for kind in 0..=12 {
            let mut w = World::default();
            w.set_load_kind(kind);
            assert_eq!(w.interface.loading_kind, kind);
        }
    }

    /// `SetLoadKind` (0x006C63F0) alone answers the fade for the kind 6 (`BeginFade`, the CALL at 0x006C64C4): no other
    /// kind's case calls it, and a kind above 8 takes none.
    #[test]
    fn set_load_kind_0x006c63f0_runs_the_fade_for_the_kind_6_alone() {
        for kind in 0..=12 {
            let mut w = World::default();
            assert_eq!(
                w.set_load_kind(kind),
                kind == crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32,
                "kind {kind}"
            );
        }
    }

    /// `SetLoadKind` (0x006C63F0): the kinds 2, 3, 4, 5, 7 and 8 begin the loading state themselves (0x006C50B0): from a
    /// finished load, its active byte set (0x006C50EC) and its error code cleared (0x006C50C3).
    #[test]
    fn set_load_kind_0x006c63f0_begins_the_state_for_the_kinds_2_to_5_7_and_8() {
        for kind in BEGINNING_KINDS {
            let mut w = World::default();
            w.interface.loading_error = FAIL_CHARACTER;
            assert!(w.interface.loading.is_finished());
            w.set_load_kind(kind as i32);
            assert!(!w.interface.loading.is_finished(), "{kind:?}");
            assert_eq!(w.interface.loading_error, 0, "{kind:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0) during a load: `Begin` (0x006C50B0) returns at once where the active byte is set
    /// (0x006C50B9), so the state's error code is kept.
    #[test]
    fn set_load_kind_0x006c63f0_a_begin_during_a_load_keeps_its_fields() {
        for kind in BEGINNING_KINDS {
            let mut w = loading(2);
            w.interface.loading_error = FAIL_CHARACTER;
            w.set_load_kind(kind as i32);
            assert!(w.interface.loading.active, "{kind:?}");
            assert_eq!(w.interface.loading_error, FAIL_CHARACTER, "{kind:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0): the kind 6's case is `BeginFade` (0x006C64C4) alone: no begin, so a finished load stays
    /// finished, and no `UseWorldMapAsScreen`, so the screen choice the kind before made stays.
    #[test]
    fn set_load_kind_0x006c63f0_the_kind_6_only_begins_the_fade() {
        let area_load_steps = crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32;
        let mut w = World::default();
        w.interface.loading_error = FAIL_CHARACTER;
        assert!(w.set_load_kind(area_load_steps));
        assert!(w.interface.loading.is_finished());
        assert_eq!(w.interface.loading_error, FAIL_CHARACTER);
        for (before, asked) in [
            (crate::gui::mode_effects::LoadKind::LightLoading, true),
            (crate::gui::mode_effects::LoadKind::GameLoad, false),
        ] {
            let mut w = World::default();
            w.set_load_kind(before as i32);
            assert!(w.set_load_kind(area_load_steps));
            assert_eq!(w.interface.loading_world_map_asked, asked, "{before:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0) asks `UseWorldMapAsScreen` (0x006C6060) for the kinds 4, 5 and 7 (0x006C647A,
    /// 0x006C64AC, 0x006C64CF); the kinds 2, 3 and 8 set a screen of their own instead.
    #[test]
    fn set_load_kind_0x006c63f0_asks_the_world_map_for_the_kinds_4_5_and_7() {
        for kind in BEGINNING_KINDS {
            let mut w = World::default();
            w.interface.loading_world_map_asked = !matches!(
                kind,
                crate::gui::mode_effects::LoadKind::AreaListSwap
                    | crate::gui::mode_effects::LoadKind::LightLoading
                    | crate::gui::mode_effects::LoadKind::AreaTransition
            );
            w.set_load_kind(kind as i32);
            let asked = matches!(
                kind,
                crate::gui::mode_effects::LoadKind::AreaListSwap
                    | crate::gui::mode_effects::LoadKind::LightLoading
                    | crate::gui::mode_effects::LoadKind::AreaTransition
            );
            assert_eq!(w.interface.loading_world_map_asked, asked, "{kind:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0): a kind above 8 takes no case (the `JA` at 0x006C6405): no begin, no fade, and the
    /// screen choice is left.
    #[test]
    fn set_load_kind_0x006c63f0_a_kind_above_8_changes_nothing_but_the_kind() {
        for (kind, asked) in [(9, true), (100, false)] {
            let mut w = World::default();
            w.interface.loading_world_map_asked = asked;
            assert!(!w.set_load_kind(kind));
            assert!(w.interface.loading.is_finished(), "kind {kind}");
            assert_eq!(w.interface.loading_world_map_asked, asked, "kind {kind}");
        }
    }

    /// `GameModeController::TakeRequest` (0x00640C60) under a load that has not failed: `IsFinished` (0x006C51E0) answers
    /// false, so a request filed during the load waits through the controller's updates; `FailLoad` (0x006C5A60) is what
    /// lets its own request, and one filed before it, be taken, first in first out.
    #[test]
    fn fail_load_0x006c5a60_requests_wait_until_the_load_fails() {
        let mut w = loading(2);
        w.set_game_mode(GameMode::Movie, false);
        w.tick(w.now);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Loading,
            "the load under way takes none"
        );
        w.fail_load(FAIL_NO_IFO);
        w.tick(w.now);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Movie,
            "the older request first"
        );
    }

    /// GameModeLoading::ShouldUpdateLod 0x006C58E0 (+0x14B): `Enter` clears it (0x006C5953); `Worker` (0x006C65C6),
    /// `UpdateLightLoading` after `PlaceParty` (0x006C8650) and `AreaLoadSteps` (0x006C9199) set it. Only another enter clears it.
    #[test]
    fn game_mode_loading_should_update_lod_is_the_gate_a_load_step_sets() {
        use crate::gui::GameMode;
        use crate::world::World;
        let mut w = World::default();
        w.begin_loading(7);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
        assert!(
            !w.should_update_lod(false),
            "the enter clears the gate: no LOD pass early in a load"
        );
        w.set_loading_lod();
        assert!(w.should_update_lod(false), "a load step has set it");
        w.switch_mode_at_once(GameMode::Explore, true);
        assert!(w.should_update_lod(false), "every other mode's slot is true");
        w.begin_loading(2);
        assert!(!w.should_update_lod(false), "the next enter clears it again");
    }
}
