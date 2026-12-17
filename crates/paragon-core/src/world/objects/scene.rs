//! `CCObject`'s place in the scene: visibility, the scene-controlled list and the fade.

use crate::world::World;

mod fade;
mod lod;
#[cfg(test)]
mod tests;
mod visibility;

pub use fade::{
    MS_PER_SECOND, apply_visible_changes, draw_alpha, get_fade_target_alpha, scene_alpha, set_fade, step_scene_fades,
    tick_scene,
};
pub use lod::{creature_show_distance, scene_controlled_list, shown_at};
pub use visibility::{active_changed, controller_drawn, set_visibility_immediate, set_visibility_target, set_visible};

/// The band a deactivated scene-controlled object is handed: the `3` pushed to slot 0x144 at 0x00698DE9, the last band
/// the pass gives (the last: [`band_of`](crate::rendering::lod_band::band_of)'s fall-through).
pub(crate) const DEACTIVATED_BAND: i32 = 3;

/// Where an object stands in the scene (CCObject +0x1A8 / +0x188 / +0x189, +0x18C..0x194, the fade's alpha; a
/// creature's and a placeable's alike): one in it has its model animated, and so raises its animation events; one out
/// of it raises none (DAOLib dev/COMBAT.md, "The impact comes from the animation": `CCObject::DispatchAnimationEvents`
/// 0x0069A600 reads the events the animation manager was given by the animations of the scene's objects; a placeable's
/// are its sound's, `CCPlaceable::OnAnimationEvent` 0x0074C360 and the base's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// What the pass last asked: shown, or hidden (`CCObject::SetVisible` 0x0069A950's +0x1A8 and the fade's target).
    shown: bool,
    /// The fade's alpha, 1 shown and 0 gone (`CCObject::UpdateFade` 0x00695A90).
    alpha: f32,
    /// The seconds spent out of the scene in all: an animation's clock does not run there, so what a command waits on
    /// the animation for is put back by this much (see [`Scene::away`]).
    away: f64,
    /// Whether the object is on `ClientAIMaster`'s list (app+0xC4, +0x431 "registered", 0x0069A991): `SetVisible(true)`
    /// puts it there (`AddObject` 0x00649BE0, the one caller 0x0069A9A6), and the fade's end at nothing takes it off
    /// (`CCObject::UpdateFade` 0x00695A90 -> `UnregisterObject`, also `SetVisible`'s immediate hide). Kept by
    /// [`World::track_visible`], which keeps the list's order.
    listed: bool,
    /// A hidden object whose fade has ended (`UpdateFade`'s else branch: the target alpha is not below the alpha, so
    /// the alpha is set to the target, the object unregistered and taken out of the scene) and is not shown again.
    /// Usually at alpha 0; at 1 for a creature hidden while nobody is controlled (`fade_target`), which then stays
    /// drawn but unlisted.
    settled: bool,
    /// A creature's byte +0xAA4, its movement controller's +0x74 ("drawn"): `CCCreature::SetVisible` (0x006AA890)
    /// stores its argument there at 0x006AA8E2 on a change of the visible byte, and nothing else writes it but the
    /// controller's constructor (0 at 0x00A6331F) and `MovementController::ReleaseAnimController` (0 at 0x00A630D9,
    /// from `~CCCreature` alone: the object is gone, [`controller_drawn`]'s false). Unlike [`drawn`] it does not wait
    /// out a hide's fade, and a `SetVisibilityTarget` or `SetVisibilityImmediate`, which do not go through
    /// `SetVisible`, leave it. Set as [`Scene::shown`] is at the start: an object here starts shown, as the exe's is
    /// once its first `SetVisible(1)` has run, and one loaded inactive hidden.
    controller_drawn: bool,
    /// Shown whatever culls it (+0x2C6, SetObjectAlwaysVisible `ScriptCommand::SETFORCEVISIBLE` 0x00661C00): off as
    /// made (`CCObject::CCObject` 0x00699670 at 0x00699BAB). Nothing in the exe reads the byte, and it is not saved.
    pub always_visible: bool,
}

crate::record! { Scene {
    always_visible: Flag;
} }

impl Default for Scene {
    fn default() -> Self {
        Self {
            shown: true,
            alpha: 1.0,
            away: 0.0,
            listed: true,
            settled: false,
            controller_drawn: true,
            always_visible: false,
        }
    }
}

impl Scene {
    /// An object out of the scene from the start: one loaded inactive (`SetActive(0)` at load is `SetVisible(0)` in the
    /// loading mode, which is at once).
    pub fn gone() -> Self {
        Self {
            shown: false,
            alpha: 0.0,
            away: 0.0,
            listed: false,
            settled: true,
            controller_drawn: false,
            always_visible: false,
        }
    }

    /// Brings [`Scene::listed`] to what the scene asks (shown, or hidden and its fade not yet ended: `UpdateFade`
    /// 0x00695A90 unregisters only in its end branch, the update after the alpha reached 0); whether it changed.
    pub(crate) fn relist(&mut self) -> Option<bool> {
        let on = self.shown || !self.settled;
        (std::mem::replace(&mut self.listed, on) != on).then_some(on)
    }

    /// Whether its model is in the scene's object list now: registered by a show, taken out at the end of a hide's
    /// fade.
    pub fn listed(&self) -> bool {
        self.listed
    }

    /// The visible byte (+0x1AC) `SetVisible` 0x0069A950 writes: shown, as the pass last asked.
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// The stored fade alpha (+0x190).
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Stores the fade alpha and reports any change to the object's visibility-list membership.
    pub fn set_alpha(&mut self, alpha: f32) -> Option<bool> {
        self.alpha = alpha;
        self.relist()
    }

    /// Whether its model is in the scene: shown, or hidden and not yet faded out.
    pub fn in_scene(&self) -> bool {
        self.shown || self.alpha > 0.0
    }

    /// The creature's movement controller drawn byte (+0xAA4 / +0x74), as `SetVisible` last stored it.
    pub fn controller_drawn(&self) -> bool {
        self.controller_drawn
    }

    fn set_target(&mut self, shown: bool) -> bool {
        if self.shown == shown {
            return false;
        }
        self.shown = shown;
        self.settled = false;
        true
    }

    pub(crate) fn set_listed(&mut self, listed: bool) {
        self.listed = listed;
    }

    /// The seconds this creature has spent out of the scene. An animation does not advance while its model is out of it
    /// (its task is not in the scene manager's group), so the events of a clip begun before the creature left come that
    /// much later, when it is back: the arrow of a shot half played is let go late, not lost (DAOLib dev/COMBAT.md; the
    /// clip that follows a command's end replaces the old one, so a command that ends out of the scene never sees
    /// them).
    pub fn away(&self) -> f64 {
        self.away
    }
}

/// Whether an object's model is drawn: active (or hidden by a deactivation and still fading out) and in the scene.
pub fn drawn(world: &World, o: u32) -> bool {
    let active = world.activity(o).is_some_and(|a| a.active);
    world
        .model_state(o)
        .is_some_and(|c| (active || !c.scene.shown) && c.scene.in_scene())
}

/// Whether an object's model is in the scene, so animated: shown, or hidden and not yet faded out. An object out of it
/// raises no animation event.
pub fn in_scene(world: &World, o: u32) -> bool {
    world.model_state(o).is_none_or(|c| c.scene.in_scene())
}

/// Whether an object is on `ClientAIMaster`'s id list (app+0xC4): shown, or hidden and not yet faded out (`SetVisible`
/// 0x0069A950 -> `AddObject` 0x00649BE0; `UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30). Only these get the
/// client update (slot 0x160): the movement controller, tilt, look-at, cooldowns.
pub fn client_listed(world: &World, o: u32) -> bool {
    world.model_state(o).is_some_and(|c| c.scene.listed())
}

/// The seconds an object has spent out of the scene (see [`Scene::away`]); 0 for none.
pub fn away(world: &World, o: u32) -> f64 {
    world.model_state(o).map_or(0.0, |c| c.scene.away())
}
