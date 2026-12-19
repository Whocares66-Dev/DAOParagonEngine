//! `ClientAIMaster`: the list of shown objects and what its walk gives each.

use crate::game_modes::game_mode_controller::GameModeController;
use crate::world::World;
use crate::world::state::timer::WorldClock;

/// The projectile manager gets the positive frame step when the mode runs the world and the world clocks are not
/// stopped (the app's byte +0x100, [`WorldClock::world_clocks_stopped`], the one state the client master's paused
/// branch tests).
pub fn projectile_update_secs(mode: &GameModeController, clock: &WorldClock, frame_secs: f32) -> Option<f32> {
    (mode.runs_world() && !clock.world_clocks_stopped() && frame_secs > 0.0).then_some(frame_secs)
}

impl World {
    /// Whether the per-frame client update (vtable +0x160, `CCCreature::RefreshIsInParty` 0x006BD4D0: the movement
    /// controller's tick, the body tilt, the look-at) is held: the world clocks are stopped (by the game's pause or a
    /// cut's hold, [`Self::world_runs`]), or the mode does not run the world. A conversation's `Frozen` participant is
    /// NOT held here: the AIMaster's `CCCreature::Update` skips it, the client update (`ClientAIMaster::Update`
    /// 0x0064A2D0's loop over the listed objects) does not.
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

#[cfg(test)]
mod tests {
    use super::projectile_update_secs;
    use crate::game_modes::game_mode_controller::NoHost;
    use crate::gui::GameMode;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Fixture: a frame's step, any above 0.
    const STEP: f32 = 0.05;

    /// A world in explore with an area and a creature in it, the clocks running.
    fn exploring() -> (World, u32) {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
        let creature = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        w.ask_and_take(GameMode::Explore, true);
        (w, creature)
    }

    /// A script's cut loaded and its mode entered by the controller's update.
    fn enter_cut(w: &mut World) {
        w.load_cutscene("cut".into(), Vec::new());
        w.update_game_mode(&mut NoHost);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Cutscene);
    }

    /// Every gate of the world's update on `w` answers `runs`: the world's own, the client pass's, an object's update
    /// and the projectile manager's step, by the world and by its parts.
    #[track_caller]
    fn assert_gates(w: &World, creature: u32, runs: bool, case: &str) {
        assert_eq!(w.world_runs(), runs, "{case}: the world's update");
        assert_eq!(!w.client_update_held(), runs, "{case}: the client pass");
        assert_eq!(!w.update_held(creature), runs, "{case}: an object's update");
        let step = runs.then_some(STEP);
        assert_eq!(w.projectile_update_secs(STEP), step, "{case}: the projectiles");
        assert_eq!(
            projectile_update_secs(w.game_mode_controller(), w.clock(), STEP),
            step,
            "{case}: the projectiles, by the parts"
        );
    }

    /// While the world clocks are stopped (the app's byte +0x100), `ClientAIMaster::Update` (0x0064A2D0, the test at
    /// 0x0064A2FC) and `AIMaster::UpdateObjects` (0x0064B010, 0x0064B01C) shall run no world update, and with the byte
    /// clear in a mode that runs the world they shall run it, whatever the pause flag says:
    /// `GameModeCutscene::Leave` (0x00692450) lets the clocks go (`SetWorldClocksStopped(0)` at 0x006925F5) under a
    /// pause taken before the cut, which `CClientExoApp::SetPaused` (0x005D6740) alone clears.
    #[test]
    fn a_cut_left_under_a_pause_runs_the_world_with_the_pause_flag_still_set() {
        let (mut w, creature) = exploring();
        assert_gates(&w, creature, true, "explore");

        assert!(w.set_paused(true, false));
        assert!(w.world_clocks_stopped());
        assert_gates(&w, creature, false, "paused");

        enter_cut(&mut w);
        assert!(w.paused() && w.world_held() && w.world_clocks_stopped());
        assert_gates(&w, creature, false, "the cut entered under the pause");

        w.leave_cutscene();
        assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
        assert!(w.paused(), "the leave lets the clocks go, not the pause flag");
        assert!(!w.world_held() && !w.world_clocks_stopped());
        assert_gates(&w, creature, true, "the cut left under the pause");

        // The flag is lifted with the clocks already running (0x005D5548: nothing changes), then set again.
        assert!(w.set_paused(false, false));
        assert_gates(&w, creature, true, "the pause flag lifted");
        assert!(w.set_paused(true, false));
        assert_gates(&w, creature, false, "paused again");
    }

    /// A pause taken and lifted inside a cut starts the clocks under the cut's hold (`SetPaused` 0x005D6740 hands
    /// `SetWorldClocksStopped` 0x005D5540 its own argument, the hold not asked): the cutscene mode, which does not run
    /// the world (its slot +0x48), is then all that holds the update, and the leave into explore runs it.
    #[test]
    fn a_pause_lifted_inside_a_cut_leaves_the_mode_alone_holding_the_world() {
        let (mut w, creature) = exploring();
        enter_cut(&mut w);
        assert!(w.set_paused(true, false));
        assert!(w.set_paused(false, false));
        assert!(w.world_held() && !w.world_clocks_stopped());
        assert_gates(&w, creature, false, "a cut whose clocks a lifted pause started");

        w.leave_cutscene();
        assert!(!w.world_held() && !w.world_clocks_stopped());
        assert_gates(&w, creature, true, "explore after the cut");
    }
}
