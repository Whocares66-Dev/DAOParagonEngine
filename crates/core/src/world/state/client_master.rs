//! `ClientAIMaster`: the list of shown objects and what its walk gives each.

use crate::world::World;

impl World {
    /// Keeps `ClientAIMaster`'s id list (app+0xC4) as the scene's state asks: an object shown, or hidden and not yet faded out,
    /// is on it, appended when it first is (`SetVisible` 0x0069A950 -> `AddObject` 0x00649BE0, once: the registered byte),
    /// and taken off when its fade ends at nothing (`UpdateFade` 0x00695A90 -> `UnregisterObject`).
    pub(crate) fn track_visible(&mut self, id: u32) {
        let Some(c) = self.objects.get_mut(&id) else { return };
        let Some(on) = c.scene.relist() else { return };
        if on {
            self.visible_order.push(id);
        } else {
            self.visible_order.retain(|&v| v != id);
        }
    }

    /// The objects on `ClientAIMaster`'s id list, in the order they were put on it.
    pub fn visible_order(&self) -> &[u32] {
        &self.visible_order
    }

    /// The seconds the creature's client update (slot 0x160, `CCCreature::UpdateClient` 0x006BD4D0) runs with this frame:
    /// none for an object off `ClientAIMaster`'s list (out of the scene once its fade-out ended, `UpdateFade` 0x00695A90) or
    /// throttled (`ThrottleUpdate` 0x006A5200). Its movement, blocked timers, cooldowns, tilt, look-at and the shown corpse's
    /// decay run only then.
    /// `ClientAIMaster::Update` runs only where `GameModeController::Update` (0x00641F90) runs the world (the mode's slot +0x48),
    /// and while paused only its paused branch (`UpdateObjectsPaused` 0x0064A100, no slot 0x160).
    pub fn client_secs(&self, id: u32, frame_secs: f32) -> Option<f32> {
        if !self.game_mode_controller.runs_world() || self.held || self.paused {
            return None;
        }
        let listed = self.objects.get(&id).is_some_and(|o| o.scene.listed());
        self.slice.client_secs(id, listed, frame_secs)
    }

    /// Whether the per-frame client update (vtable +0x160, `CCCreature::RefreshIsInParty` 0x006BD4D0: the movement controller's
    /// tick, the body tilt, the look-at) is held: the world is held, the game paused, or the mode does not run the world. A
    /// conversation's `frozen` participant is NOT held here: the AIMaster's `CCCreature::Update` skips it, the client update
    /// (`ClientAIMaster::Update` 0x0064A2D0's loop over the listed objects) does not.
    pub fn client_update_held(&self) -> bool {
        !self.game_mode_controller.runs_world() || self.held || self.paused
    }

    /// The seconds `ClientAIMaster::Update` (0x0064A2D0) updates the projectile manager with this frame (app +0x104, slot
    /// +0xC, `CProjectileManager::Update` 0x00679D20, last in the update, after the objects, the effects and the animation
    /// events): the world timer's frame delta (app +0xD4, slot 8), `frame_secs` here, and none unless it is above 0 (`FCOM`
    /// against 0 and `TEST AH, 0x41` at 0x0064A4D2-0x0064A4DB, which a NaN fails too). None either where the update does not
    /// come that far: its paused branch returns before it (0x0064A307-0x0064A314), and a mode that does not run the world
    /// runs none of it ([`World::client_update_held`]). A frame with none flies no projectile, lands none and takes none
    /// away, one marked for removal included: the host runs [`crate::game::effects::projectiles::fly_projectiles`] and its own
    /// projectiles' flight only with this.
    ///
    /// Left of the update, with the reason: the drain of the client master's own delayed events (0x0064A31C-0x0064A413,
    /// `IsFrontEventDue` 0x006499D0, `PopFrontEvent` 0x00649A20) has nothing to take in play, since only the client
    /// implementer's WaitFor and WaitUntil queue to it (`AddEventDeltaTime` 0x0064A230) and Paragon's host fails both
    /// (scripting/machine.rs, `wait_for`).
    pub fn projectile_update_secs(&self, frame_secs: f32) -> Option<f32> {
        (!self.client_update_held() && frame_secs > 0.0).then_some(frame_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ClientAIMaster::Update` (0x0064A2D0) updates the projectile manager with the world timer's frame delta only when it
    /// is above 0 (`FCOM` against 0, `TEST AH, 0x41` / `JNZ` at 0x0064A4D2-0x0064A4DB): the delta itself is handed on, and a
    /// delta of 0, a negative one or a NaN gives no update.
    #[test]
    fn client_update_0x0064a2d0_updates_the_projectile_manager_only_with_game_time_above_0() {
        let world = World::default();
        assert!(world.game_mode_controller.runs_world());
        assert_eq!(world.projectile_update_secs(0.05), Some(0.05));
        assert_eq!(world.projectile_update_secs(f32::MIN_POSITIVE), Some(f32::MIN_POSITIVE));
        assert_eq!(world.projectile_update_secs(0.0), None);
        assert_eq!(world.projectile_update_secs(-0.05), None);
        assert_eq!(world.projectile_update_secs(f32::NAN), None);
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) does not come to the projectile manager in a pause (the paused branch returns at
    /// 0x0064A314, before 0x0064A4AD), and `GameModeController::Update` (0x00641F90) runs none of it in a mode that does not
    /// run the world or while the world is held: no update then, whatever the frame's time, and one again after.
    #[test]
    fn client_update_0x0064a2d0_updates_no_projectile_manager_paused_held_or_in_a_mode_without_the_world() {
        let mut world = World::default();
        assert!(world.set_paused(true));
        assert_eq!(world.projectile_update_secs(0.05), None, "paused");
        assert!(world.set_paused(false));
        assert_eq!(world.projectile_update_secs(0.05), Some(0.05));
        world.set_held(true);
        assert_eq!(world.projectile_update_secs(0.05), None, "held");
        world.set_held(false);
        assert_eq!(world.projectile_update_secs(0.05), Some(0.05));
        world
            .game_mode_controller
            .set_mode_for_test(crate::gui::GameMode::Cutscene);
        assert!(!world.game_mode_controller.runs_world());
        assert_eq!(
            world.projectile_update_secs(0.05),
            None,
            "a mode that does not run the world"
        );
    }
}
