//! Request-taking and mode-switching (`GameModeController::Update`, `TakeRequest`, `SwitchMode`).

use super::{FrameHost, GAMEMODE_CHANGE, Switch, module_event};
use crate::gui::GameMode;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// What taking from the controller's queue gave (`TakeRequest` 0x00640C60).
enum QueueTake {
    /// A request from the queue whose data was accepted: its mode and force flag.
    Accepted(GameMode, bool),
    /// The take ended with nothing taken at a data mode's request with no data.
    Ended,
    /// Every queued request was dropped or the queue was empty.
    Empty,
}

impl World {
    /// The controller's one switch of an update (`GameModeController::Update` 0x00641F90: the CALL to `SwitchMode`
    /// 0x00641D30 at 0x00641F9A, before the world's gate is asked), `host` holding the modes' parts the leave and the
    /// enter call on: where the current mode gives way to a request (no mode, a base mode, a finished mode, or an
    /// interruptible one with the queue not empty: the three slot calls at the take's loop head), the take
    /// (`TakeRequest` 0x00640C60) is made and what it yields entered. It is the one place a mode changes. Answers the
    /// switch made, if any: a forced re-entry of the current mode is one, which comparing the mode before and after
    /// would miss.
    pub fn update_game_mode(&mut self, host: &mut dyn FrameHost) -> Option<Switch> {
        let controller = self.game_mode_controller();
        let queue_waiting = !controller.requests.is_empty();
        // Fast path for steady-state frames: empty queue and unforced base request for the current mode cannot switch,
        // avoiding redundant gate resource lookups and spurious mutable change-detection ticks on GameModeController.
        if !queue_waiting && controller.base_mode == controller.current && !controller.base_force {
            return None;
        }
        if self.take_gate(queue_waiting) {
            self.take_and_switch(host)
        } else {
            None
        }
    }

    /// The queue side of `GameModeController::TakeRequest` (0x00640C60): pops requests until one is accepted or
    /// missing data ends the take, dropping unforced requests for `against` and refused data.
    fn take_queued_request(&mut self, against: GameMode, host: &mut dyn FrameHost) -> QueueTake {
        if self.game_mode_controller().requests.is_empty() {
            return QueueTake::Empty;
        }
        while let Some(request) = self.game_mode_controller_mut().requests.pop_front() {
            if !request.force && request.mode == against {
                continue;
            }
            if request.mode.slots().takes_data && request.data.is_none() {
                return QueueTake::Ended;
            }
            if !self.accept_data(request.data, host) {
                continue;
            }
            return QueueTake::Accepted(request.mode, request.force);
        }
        QueueTake::Empty
    }

    /// The base-request side of `GameModeController::TakeRequest` (0x00640C60): answers the base mode when the gate
    /// allows taking from the base request and it is forced or differs from `against`.
    fn take_base_request(&self, against: GameMode) -> Option<GameMode> {
        if !self.take_gate(false) {
            return None;
        }
        let c = self.game_mode_controller();
        (c.base_mode != against || c.base_force).then_some(c.base_mode)
    }

    /// `GameModeController::TakeRequest` (0x00640C60) and the switch to what it took: the oldest request on the queue
    /// (the back popped at 0x00640D0F), else the base request (+0x8C), which is not cleared. A request for the current
    /// mode, not forced, is dropped: from the queue the take goes on to the next (0x00640C80), from the base request it
    /// ends with no switch (0x00640D86). A data mode's request with no data ends the take with no switch (0x00640DB4).
    /// A data mode is asked to accept the data before anything is left (`AcceptData`, slot +0x14, the CALL at
    /// 0x00640DC6): a refusal drops the request and the next is tried.
    ///
    /// The gate is asked again before the base request: where only the queue opened it (an interruptible mode, not
    /// finished) a take whose requests were all dropped ends with nothing taken (0x00640CC1 to 0x00640D86, false at
    /// 0x00640E2B) and the base request waits. Answers the switch made, if any.
    fn take_and_switch(&mut self, host: &mut dyn FrameHost) -> Option<Switch> {
        let current = self.game_mode_controller().current;
        match self.take_queued_request(current, host) {
            QueueTake::Accepted(mode, force) => self.switch_taken(mode, force, host, false),
            QueueTake::Ended => None,
            QueueTake::Empty => {
                // A forced request for the current mode is taken all the same (0x00640D3E); an unforced one is dropped
                // (0x00640D45). The request keeps its mode; its force word is zeroed by the switch (0x00641EB7).
                let base = self.take_base_request(current)?;
                self.switch_taken(base, true, host, true)
            }
        }
    }

    /// The mode's `AcceptData` (slot +0x14) for a request's data, before the old mode is left: a conversation's is the
    /// dialogue mode's (0x0068FDA0, the host's [`FrameHost::accept_conversation`]); a cutscene's is its player, which
    /// the cutscene mode keeps for its enter (`GameModeCutsceneData::Create` 0x00692150 built it, so a cut that failed
    /// to load asks for no mode: [`Self::ask_cutscene`]); a load's is the loading mode's ([`Self::accept_loading`]);
    /// the start menu's is copied into the mode (`GameModePregame::AcceptData` 0x0064CA30, whose null test a datum here
    /// always passes). Answers whether the data was accepted.
    fn accept_data(&mut self, data: Option<crate::gui::ModeData>, host: &mut dyn FrameHost) -> bool {
        match data {
            Some(crate::gui::ModeData::Loading(request)) => self.accept_loading(request),
            Some(crate::gui::ModeData::Conversation(conversation)) => host.accept_conversation(self, conversation),
            Some(crate::gui::ModeData::Cutscene { name, replacements }) => {
                self.conversation_state_mut().cutscene_mode.accept(
                    crate::conversation::cutscene::cutscene_mode::CutsceneRequest {
                        name,
                        pairs: replacements,
                    },
                );
                true
            }
            Some(crate::gui::ModeData::Pregame(data)) => {
                self.interface_mut().pregame = data; // 0x0064CA30: +0x88 the box, +0x84 the scene
                true
            }
            None => true,
        }
    }

    /// The switch's body (`GameModeController::SwitchMode` 0x00641D30 from 0x00641DA4 on), for a request the take made,
    /// `from_base` where it came from the base request rather than the queue:
    /// 1. the mode left recorded (+0x88, 0x00641DA4) and the old mode's leave ([`Self::leave_game_mode`], 0x00641DB0);
    /// 2. for a base request, a request the leave queued replaces it (second `TakeRequest`, 0x00641DE9), else the base
    ///    request as the leave left it, and the base force word zeroed (0x00641EB7);
    /// 3. the mode stored (+0x78, 0x00641E2C), the rig's behaviours cleared (`ClearBehaviours` 0x006C4410 at
    ///    0x00641E7E: the host's rig, cleared as the switch is published, [`super::publish_switch`]) and the new mode's
    ///    enter ([`Self::enter_game_mode`], 0x00641E8B); no mode (-1) has neither ([`GameMode::has_enter`]);
    /// 4. the queue cleared for the front end and a load not a save (`ClearRequests` 0x00641EAB), the cuts asked and
    ///    not yet read with it;
    /// 5. the interface told (`OnGameModeChanged` 0x0060BC60 at 0x00641ED4);
    /// 6. the module's script run at once with event 60 (`AIMaster::DeliverNow` 0x0064AD80 at 0x00641F72).
    ///
    /// Answers the switch made (none for an unforced request for the current mode).
    fn switch_taken(
        &mut self,
        mode: GameMode,
        force: bool,
        host: &mut dyn FrameHost,
        from_base: bool,
    ) -> Option<Switch> {
        let old = self.game_mode_controller().current;
        if old == mode && !force {
            return None;
        }
        self.game_mode_controller_mut().previous = old;
        self.leave_game_mode(old, host);
        let mut mode = mode;
        // A request from the base request with the queue not empty once the old mode has left is replaced by a second
        // take (0x00641DB7, 0x00641DC6, 0x00641DF0). The base force word (+0x94) is zeroed only where the request that
        // stands came from the base request: the second take rewrites the from-the-queue byte the switch tests
        // (0x00641EB0), so a request from the queue that replaces the first leaves the word as it was.
        if from_base {
            let queue_waiting = !self.game_mode_controller().requests.is_empty(); // 0x00641DC6
            let taken = if queue_waiting {
                self.take_queued_request(old, host)
            } else {
                QueueTake::Empty
            };
            match taken {
                QueueTake::Accepted(second_mode, _) => mode = second_mode,
                QueueTake::Ended => {}
                QueueTake::Empty => {
                    // A second take whose queued requests were all dropped ends at the base request as the leave left
                    // it (`TakeRequest` 0x00640C60: 0x00640D17), and that request replaces the first (0x00641DF2).
                    if queue_waiting && let Some(base) = self.take_base_request(old) {
                        mode = base;
                    }
                    self.game_mode_controller_mut().base_force = false; // 0x00641EB7
                }
            }
        }
        self.game_mode_controller_mut().current = mode;
        self.enter_game_mode(mode, old, host);
        let save = crate::gui::mode_effects::LoadKind::Save as i32;
        if mode == GameMode::Pregame || (mode == GameMode::Loading && self.interface().loading_kind != save) {
            self.game_mode_controller_mut().requests.clear();
            self.cutscenes_asked_mut().clear();
        }
        self.interface_mut().on_game_mode_changed(mode);
        let switch = Switch {
            entered: mode,
            left: old,
        };
        let module = self.module();
        if module == OBJECT_INVALID {
            return Some(switch);
        }
        let event = module_event(module, GAMEMODE_CHANGE, vec![module], vec![mode as i32, old as i32]);
        self.deliver_now(module, event, None); // AIMaster::DeliverNow, CALL at 0x00641F72
        Some(switch)
    }
}
