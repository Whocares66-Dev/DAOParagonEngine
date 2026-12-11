use super::Scene;
use crate::game::party::selection::controlled;
use crate::world::World;
use crate::world::resources::VisibleOrder;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::prelude::Mut;

/// The half-second of a fade (`CCObject::UpdateFade` 0x00695A90: the frame's milliseconds over 500 each update).
const FADE_SECONDS: f32 = 0.5;

/// The double 500.0 at 0x00B03AA8, which `CCObject::UpdateFade` (0x00695A90, `FDIV` at 0x00695B0F and 0x00695B9F)
/// divides the frame's milliseconds by: a fade's length in milliseconds.
const FADE_MILLISECONDS: f64 = 500.0;

/// The double 1000.0 at 0x00AEBC00, by which `EC::ITimer::GetDeltaMilliseconds` (0x004CB240, at 0x004CB243) makes the
/// timer's seconds milliseconds.
pub const MS_PER_SECOND: f64 = 1000.0;

/// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240): the timer's frame delta (`ITimer` +0x10, a float of seconds) in
/// whole milliseconds. The float is loaded onto the x87 stack and multiplied by the double 1000.0 there
/// (0x004CB240-0x004CB243), so the product is exact (24 bits by 10), and `_ftol2_sse` (0x008E34F0) truncates it toward
/// zero.
fn get_delta_milliseconds(delta: f32) -> i32 {
    (f64::from(delta) * MS_PER_SECOND) as i32
}

pub(super) struct FadeFrame {
    step: f64,
    dt: f32,
    game_dt: f32,
}

impl FadeFrame {
    pub(super) fn new(dt: f32, game_dt: f32) -> Self {
        let ms = get_delta_milliseconds(dt) as u32;
        Self {
            step: f64::from(ms) / FADE_MILLISECONDS,
            dt: ms as f32 / MS_PER_SECOND as f32,
            game_dt,
        }
    }
}

/// One `UpdateFade` (0x00695A90) of a scene: the alpha moves by the frame's whole milliseconds over 500 (the render
/// timer's `GetDeltaMilliseconds` 0x004CB240: `EclipseGame` +0xB8, a plain `ITimer` on the wall clock, updated once a
/// frame by `UpdateRenderTimer` 0x00402690), toward 1 shown and toward 0 hidden. The part of the frame past the fade's
/// end is spent out of the scene, and `game_dt` of it is counted for [`Scene::away`]. A frame of no whole millisecond
/// still steps: past the state test the exe runs the branches whatever the delta (0x00695B45), so a fade whose target
/// is reached settles on it, the alpha moving by nothing.
///
/// The step is the exe's x87 arithmetic: the milliseconds, read unsigned (`FILD` with 2^32 added to a negative,
/// 0x00695B03-0x00695B09), over the double 500 ([`FADE_MILLISECONDS`]), added to or taken from the alpha in double
/// precision and rounded to a float once (`FSTP float` at 0x00695BAE). Whatever the branch, the alpha handed to
/// `SetFade` is then held to 0..1, 0 for one at or below 0 (0x00695BB2-0x00695BD7).
///
/// Left: in the exe the step that brings a hidden object's alpha to 0 leaves it registered and in the scene, and the
/// next update's end branch unregisters it (0x00695B52-0x00695B85). Here an object at alpha 0 is off the list and out
/// of the scene by that same step ([`Scene::relist`], [`in_scene`](super::in_scene), [`drawn`](super::drawn)): one frame
/// sooner, a frame in which the exe's object is drawn at nothing. The fade's end itself ([`Scene::settled`]) comes
/// with the next update, as in the exe.
pub(super) fn step_fade(scene: &mut Scene, frame: &FadeFrame, target: f32) {
    let FadeFrame { step, dt, game_dt } = *frame;
    if scene.settled {
        // Out of the scene: the object's clock does not run there (Paragon's own count, [`Scene::away`]).
        if scene.alpha <= 0.0 {
            scene.away += f64::from(game_dt);
        }
        return;
    }
    let alpha = if scene.shown {
        // Toward the target while it is above the alpha (`JP` at 0x00695AE8), else the alpha is the target
        // (UpdateFade's shown branch, 0x00695AEC).
        if target > scene.alpha {
            (f64::from(scene.alpha) + step) as f32
        } else {
            target
        }
    } else if target < scene.alpha {
        // Below the alpha (`TEST AH, 0x1` at 0x00695B42): the alpha falls by the step (0x00695BAC).
        let fading = (scene.alpha - target) * FADE_SECONDS;
        if dt > 0.0 {
            // The part of the frame past the fade's end, in the frame's game time (none in a frame of no millisecond).
            scene.away += f64::from(game_dt * (dt - fading).max(0.0) / dt);
        }
        (f64::from(scene.alpha) - step) as f32
    } else {
        // The hidden branch's end: the alpha is the target, and the object is unregistered and out of the scene
        // (0x00695B47-0x00695B85, `UnregisterObject` and slot 67). Only a target above the alpha reaches it before the
        // alpha is 0.
        scene.settled = true;
        if target <= 0.0 {
            scene.away += f64::from(game_dt);
        }
        target
    };
    scene.alpha = if alpha > 0.0 { alpha.min(1.0) } else { 0.0 };
}

/// `CCObject::GetFadeTargetAlpha` (0x00695A60): the alpha a fade goes toward. A creature, with nobody controlled
/// (`CClientExoApp::GetControlledCreature` null: before the hero joins, between games), is wholly there whatever was
/// asked, 1; else 1 for the object asked shown (the byte +0x18D, [`Scene::shown`]) and 0 for one asked hidden.
/// `UpdateFade` 0x00695A90 reads it for each step. (The exe asks the object's creature cast, slot 0x10, which only a
/// creature answers.)
pub fn get_fade_target_alpha(world: &World, o: u32) -> f32 {
    world
        .model_state(o)
        .map_or(1.0, |c| fade_target_of(world, o, c.scene.shown))
}

pub(super) fn fade_target_of(world: &World, o: u32, shown: bool) -> f32 {
    if shown {
        return 1.0;
    }
    let creature = world.get(o).is_some_and(|c| c.kind == ObjectType::Creature);
    if creature && world.get(controlled(world.party_state())).is_none() {
        1.0
    } else {
        0.0
    }
}

/// Step one frame of fades across `models`, collecting `(id, listed)` transitions into `changes`.
pub fn step_scene_fades<'a>(
    models: impl IntoIterator<Item = (&'a ObjectId, Option<&'a Object>, Mut<'a, ModelState>)>,
    nobody_controlled: bool,
    dt: f32,
    game_dt: f32,
    changes: &mut Vec<(u32, bool)>,
) {
    let frame = FadeFrame::new(dt, game_dt);
    changes.clear();
    changes.extend(models.into_iter().filter_map(|(id, object, mut model)| {
        let mut scene = model.scene;
        if let Some(object) = object.filter(|o| o.kind.is_object()) {
            let target = if (object.kind == ObjectType::Creature && nobody_controlled) || scene.shown {
                1.0
            } else {
                0.0
            };
            step_fade(&mut scene, &frame, target);
        }
        let relist = scene.relist();
        if scene != model.scene {
            let only_away = scene.alpha == model.scene.alpha
                && scene.shown == model.scene.shown
                && scene.settled == model.scene.settled
                && scene.listed == model.scene.listed;
            if only_away {
                model.bypass_change_detection().scene.away = scene.away;
            } else {
                model.scene = scene;
            }
        }
        relist.map(|on| (id.0, on))
    }));
}

/// Apply `(id, listed)` transitions to `visible`, keeping existing entries in place and appending newly listed objects
/// in ascending id order.
pub fn apply_visible_changes(visible: &mut VisibleOrder, changes: &mut Vec<(u32, bool)>) {
    if changes.is_empty() {
        return;
    }
    // Keep existing entries in place and append newly listed objects in id order.
    changes.sort_unstable_by_key(|&(id, _)| id);
    if changes.iter().any(|&(_, on)| !on) {
        visible.0.retain(|id| {
            changes
                .binary_search_by_key(id, |&(changed, _)| changed)
                .map_or(true, |index| changes[index].1)
        });
    }
    visible
        .0
        .extend(changes.drain(..).filter_map(|(id, on)| on.then_some(id)));
}

/// A frame of the fades: an object hidden fades out and, at nothing, its model leaves the scene (the object's slot 67,
/// 0x006958D0's neighbour 0x00696F50, after unregistering it from the client AI master); one shown again is in the
/// scene at once and fades in. The clock is the render timer's, `dt` real seconds: `ClientAIMaster::Update`
/// (0x0064A2D0) runs each object's `UpdateFade` every frame, and its paused branch (`UpdateObjectsPaused` 0x0064A100,
/// taken when the exo app's paused byte +0x100 is set) runs it just the same, so neither a pause nor the game's speed
/// holds or hastens a fade. `game_dt` is the frame's game seconds, which the time away is counted in (a pause spends
/// none out of the scene).
pub fn tick_scene(world: &mut World, dt: f32, game_dt: f32) {
    let nobody_controlled = world.get(controlled(world.party_state())).is_none();
    let ecs = world.ecs_mut();
    let mut models = ecs.query::<(&ObjectId, Option<&Object>, &mut ModelState)>();
    let mut changes = Vec::new();
    step_scene_fades(models.iter_mut(ecs), nobody_controlled, dt, game_dt, &mut changes);
    if !changes.is_empty() {
        apply_visible_changes(&mut ecs.resource_mut::<VisibleOrder>(), &mut changes);
    }
}

/// `CCObject::GetAppliedFade` (0x00695140): the fade last handed to the object's model, +0x194 (`FLD [ECX + 0x194]`;
/// the decompile's +0x190, the stored fade, is wrong). Its readers are `CCObject::UpdateFade` 0x00695A90, which steps
/// from it (CALL 0x00695AA9, [`step_fade`]), and `CameraRig::GetObjectFade` 0x006C2550. Here it is the visibility
/// fade's alpha: 1 in the scene and shown, 0 out of it, 1 for an object the world has not got (`GetObjectFade`'s `FLD1`
/// at 0x006C2555).
///
/// Left, as `CCObject::ApplyFade`'s (0x00695080, the one writer of +0x194: it copies the stored fade +0x190 there at
/// 0x00695114-0x00695120 once the model has been given it, and only for an object with a model, +0x154) and its
/// callers', not this read's:
/// - Paragon keeps no applied fade apart from the stored one: [`Scene`]'s alpha is both, as if `ApplyFade` ran after
///   every `SetFade` (0x00695060). In the exe a creature's runs at the end of slot 0x160
///   (`CCCreature::RefreshIsInParty` 0x006BD4D0, CALL 0x006BD6EC), which `ThrottleUpdate` cuts short
///   (0x006BD4D8-0x006BD4EB) on the frames it holds back, while `ClientAIMaster::Update` 0x0064A2D0 runs `UpdateFade`
///   every frame before it (0x0064A44C, then slot 0x160 at 0x0064A463): a throttled creature's fade moves only on the
///   frames of its full update, by that frame's milliseconds (in a pause `UpdateObjectsPaused` 0x0064A100 applies every
///   frame, 0x0064A19C). Here it moves every frame.
/// - The stored fade has other writers through `SetFade`: the camera's near fade (`CameraRig::SetObjectFade`
///   0x006C2520), which writes this alpha too ([`set_fade`]), and the corpse's decay (`UpdateCorpseDecay` 0x006BC670)
///   and the dialogue mode (0x0068D810, 0x0068DDD0), so in the exe a visibility fade starts from whatever they last
///   applied. Here the corpse's decay keeps its own alpha (`CorpseDecay::fade`) and this answers the visibility's and
///   the near fade's.
pub fn scene_alpha(world: &World, o: u32) -> f32 {
    world.model_state(o).map_or(1.0, |c| c.scene.alpha)
}

/// `CCObject::SetFade` (0x00695060): the alpha stored as the object's fade (+0x190, `FSTP [ECX + 0x190]`), which
/// [`scene_alpha`] then answers ([`Scene`]'s alpha is the stored and the applied fade both) and the next step of a
/// hide's or a show's fade goes on from (`UpdateFade` 0x00695A90). The camera's near fade writes through it
/// (`CameraRig::SetObjectFade` 0x006C2520, [`crate::camera::near_fade::set_object_fade`]). The flag stored with it
/// (+0x1A4) is not modelled. The fade's state and target are not touched (the function writes those two fields alone).
pub fn set_fade(world: &mut World, o: u32, alpha: f32) {
    if let Some(listed) = world.model_state_mut(o).and_then(|m| m.scene.set_alpha(alpha)) {
        world.visible_objects_mut().set_listed(o, listed);
    }
}

/// What an object's model is drawn at: its fade alpha times the alpha scale its alpha effects make
/// (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94, which the exe's open-door alpha also writes through slot 0x5C;
/// the effects manager's apply and remove).
pub fn draw_alpha(world: &World, o: u32) -> f32 {
    world.model_state(o).map_or(1.0, |c| c.scene.alpha * c.fade_scale)
}
