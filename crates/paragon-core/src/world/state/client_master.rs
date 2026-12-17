//! `ClientAIMaster`: the list of shown objects and what its walk gives each.

use crate::game_modes::game_mode_controller::GameModeController;
use crate::world::World;
use crate::world::state::timer::WorldClock;

/// The projectile manager gets the positive frame step when the mode and world clocks run.
pub fn projectile_update_secs(mode: &GameModeController, clock: &WorldClock, frame_secs: f32) -> Option<f32> {
    (mode.runs_world() && !clock.world_held() && !clock.paused() && frame_secs > 0.0).then_some(frame_secs)
}

impl World {
    /// Whether the per-frame client update (vtable +0x160, `CCCreature::RefreshIsInParty` 0x006BD4D0: the movement
    /// controller's tick, the body tilt, the look-at) is held: the world is held, the game paused, or the mode does not
    /// run the world. A conversation's `Frozen` participant is NOT held here: the AIMaster's `CCCreature::Update` skips
    /// it, the client update (`ClientAIMaster::Update` 0x0064A2D0's loop over the listed objects) does not.
    pub fn client_update_held(&self) -> bool {
        !self.world_runs()
    }

    /// The seconds `ClientAIMaster::Update` (0x0064A2D0) updates the projectile manager with this frame (app +0x104,
    /// slot +0xC, `CProjectileManager::Update` 0x00679D20, last in the update, after the objects, the effects and the
    /// animation events): the world timer's frame delta (app +0xD4, slot 8), `frame_secs` here, and none unless it is
    /// above 0 (`FCOM` against 0 and `TEST AH, 0x41` at 0x0064A4D2-0x0064A4DB, which a NaN fails too). None either
    /// where the update does not come that far: its paused branch returns before it (0x0064A307-0x0064A314), and a mode
    /// that does not run the world runs none of it ([`Self::client_update_held`]). A frame with none flies no
    /// projectile, lands none and takes none away, one marked for removal included: the host runs
    /// `crate::game::effects::projectiles::fly_projectiles` and its own projectiles' flight only with this.
    ///
    /// Left of the update, with the reason: the drain of the client master's own delayed events (0x0064A31C-0x0064A413,
    /// `IsFrontEventDue` 0x006499D0, `PopFrontEvent` 0x00649A20) has nothing to take in play, since only the client
    /// implementer's WaitFor and WaitUntil queue to it (`AddEventDeltaTime` 0x0064A230) and Paragon's host fails both
    /// (scripting/machine.rs, `wait_for`).
    pub fn projectile_update_secs(&self, frame_secs: f32) -> Option<f32> {
        projectile_update_secs(self.game_mode_controller(), self.clock(), frame_secs)
    }
}

impl World {
    /// Keeps `ClientAIMaster`'s id list (app+0xC4) as the object's registered byte now is ([`Scene::listed`]): appended
    /// when it is first registered (`SetVisible` 0x0069A950 -> `AddObject` 0x00649BE0, once), taken off when it is
    /// unregistered (`UpdateFade` 0x00695A90 or `SetVisible`'s immediate hide -> `UnregisterObject` 0x00649C30).
    ///
    /// [`Scene::listed`]: crate::world::objects::scene::Scene::listed
    pub(crate) fn track_visible(&mut self, id: u32) {
        let Some(on) = self.model_state(id).map(|c| c.scene.listed()) else {
            return;
        };
        if self.visible_objects().0.contains(&id) != on {
            self.visible_objects_mut().set_listed(id, on);
        }
    }

    /// The objects on `ClientAIMaster`'s id list, in the order they were put on it.
    pub fn visible_order(&self) -> &[u32] {
        &self.visible_objects().0
    }

    /// The seconds the creature's client update (slot 0x160, `CCCreature::UpdateClient` 0x006BD4D0) runs with this
    /// frame: none for an object off `ClientAIMaster`'s list (out of the scene once its fade-out ended, `UpdateFade`
    /// 0x00695A90) or throttled (`ThrottleUpdate` 0x006A5200). Its movement, blocked timers, cooldowns, tilt, look-at
    /// and the shown corpse's decay run only then. `ClientAIMaster::Update` runs only where
    /// `GameModeController::Update` (0x00641F90) runs the world (the mode's slot +0x48), and while paused only its
    /// paused branch (`UpdateObjectsPaused` 0x0064A100, no slot 0x160).
    pub fn client_secs(&self, id: u32, frame_secs: f32) -> Option<f32> {
        if !self.world_runs() {
            return None;
        }
        let listed = self.model_state(id).is_some_and(|o| o.scene.listed());
        self.slice().client_secs(id, listed, frame_secs)
    }
}
