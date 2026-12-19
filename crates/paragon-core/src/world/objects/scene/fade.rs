use super::Scene;
use crate::game::party::selection::controlled;
use crate::world::World;
use crate::world::resources::VisibleOrder;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use bevy_ecs::prelude::Mut;

/// The double 500.0 at 0x00B03AA8, which `CCObject::UpdateFade` (0x00695A90, `FDIV` at 0x00695B0F and 0x00695B9F)
/// divides the frame's milliseconds by: a fade's length in milliseconds.
const FADE_MILLISECONDS: f32 = 500.0;

/// EC::ITimer::GetDeltaMilliseconds (0x004CB240) truncates after the x87's 24-bit multiply (0x00865D67).
fn get_delta_milliseconds(delta: f32) -> i32 {
    paragon_math::time::ms_of(delta) as i32
}

pub(super) fn fade_delta(dt: f32) -> f32 {
    let ms = get_delta_milliseconds(dt) as u32;
    ms as f32 / FADE_MILLISECONDS
}

/// One `UpdateFade` (0x00695A90) of a scene: the alpha moves by the frame's whole milliseconds over 500 (the render
/// timer's `GetDeltaMilliseconds` 0x004CB240: `EclipseGame` +0xB8, a plain `ITimer` on the wall clock, updated once a
/// frame by `UpdateRenderTimer` 0x00402690), toward 1 shown and toward 0 hidden. A frame of no whole millisecond
/// still settles a fade whose alpha already reached its target (0x00695B45).
///
/// The step is the exe's x87 arithmetic: the milliseconds, read unsigned (`FILD` with 2^32 added to a negative,
/// 0x00695B03-0x00695B09), over the double 500 ([`FADE_MILLISECONDS`]). The game thread rounds both the division
/// and the addition or subtraction to 24 bits (0x00865D67). Whatever the branch, the alpha handed to
/// `SetFade` is then held to 0..1, 0 for one at or below 0 (0x00695BB2-0x00695BD7).
///
/// The step that brings a hidden object's alpha to 0 leaves it registered and in the scene, drawn at nothing, and the
/// next update's end branch unregisters it (0x00695B52-0x00695B85, [`Scene::settled`]) and returns `true` so the caller
/// runs [`reset_visual_state`]. An object off the client master's list is not stepped: `ClientAIMaster::Update`
/// (0x0064A2D0) walks the list alone.
pub(super) fn step_fade(scene: &mut Scene, step: f32, target: f32) -> bool {
    if !scene.listed || scene.settled == Some(scene.target) {
        return false;
    }
    scene.settled = None;
    let mut unregistered = false;
    let alpha = if scene.target {
        // Toward the target while it is above the alpha (`JP` at 0x00695AE8), else the alpha is the target
        // (UpdateFade's shown branch, 0x00695AEC).
        if target > scene.alpha {
            scene.alpha + step
        } else {
            scene.settled = Some(true);
            target
        }
    } else if target < scene.alpha {
        // Below the alpha (`TEST AH, 0x1` at 0x00695B42): the alpha falls by the step (0x00695BAC).
        scene.alpha - step
    } else {
        // The hidden branch's end: the alpha is the target, and the object is unregistered and out of the scene
        // (0x00695B47-0x00695B85, `UnregisterObject` and slot 67). Only a target above the alpha reaches it before the
        // alpha is 0.
        scene.settled = Some(false);
        scene.listed = false;
        unregistered = true;
        target
    };
    scene.alpha = if alpha > 0.0 { alpha.min(1.0) } else { 0.0 };
    unregistered
}

/// `CCObject::ResetVisualState` (0x00696F50): stops the object's effect visuals and asks the host to remove all visual
/// effects held against the object immediately (`CCObject::RemoveVisualEffects` 0x006978C0 -> `StopAllEffectVisuals`
/// 0x007A0750 and `VfxManager::RemoveEffectsOfObject(id, false)` 0x0079EC20). Its callers are a hide that takes the
/// object out of the scene ([`set_visible`](super::set_visible), a fade's end in [`tick_scene`]) and the object's
/// leaving of its area (`CCObject::RemoveFromArea` 0x00697060, [`World::remove_object`]).
///
/// Not ported:
/// - the lock that skips all of it (`visualStateLocked`, the `if` at the function's head): the object's constructor
///   writes it 0 and nothing else writes it, so it never holds;
/// - `AnimBase::RemoveFromScene` on the object's animation (where it has one), after the visual effects: the model's
///   leaving of the scene is the host's, which draws an object by its [`Scene`] and its area;
/// - `CCObject::UpdateRoom` last (the room at the object's position, none with no area, handed to `SetRoom`): the room
///   an object is in is the host's, found from its position.
pub fn reset_visual_state(world: &mut World, o: u32) {
    crate::game::effects::stop_all_effect_visuals(world, o);
    world.tell(crate::game::effects::visuals::VisualOrder::Removal(
        crate::world::state::effect_pictures::VfxRemoval {
            object: o,
            gracefully: false,
        },
    ));
}

/// `CCObject::GetFadeTargetAlpha` (0x00695A60): the alpha a fade goes toward. A creature, with nobody controlled
/// (`CClientExoApp::GetControlledCreature` null: before the hero joins, between games), is wholly there whatever was
/// asked, 1; else 1 for the object asked shown (the byte +0x18D, [`Scene::target`]) and 0 for one asked hidden.
/// `UpdateFade` 0x00695A90 reads it for each step. (The exe asks the object's creature cast, slot 0x10, which only a
/// creature answers.)
pub fn get_fade_target_alpha(world: &World, o: u32) -> f32 {
    world
        .model_state(o)
        .map_or(1.0, |c| fade_target_of(world, o, c.scene.target))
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

/// Step one frame of fades across `models`, collecting into `unlisted` the objects whose fade's end took them off the
/// client master's list (`UnregisterObject`, 0x00695A90's end branch), sorted for lookup during the client pass.
pub fn step_scene_fades<'a>(
    models: impl IntoIterator<Item = (&'a ObjectId, Option<&'a Object>, Mut<'a, ModelState>)>,
    nobody_controlled: bool,
    dt: f32,
    unlisted: &mut Vec<u32>,
) {
    let step = fade_delta(dt);
    unlisted.clear();
    unlisted.extend(models.into_iter().filter_map(|(id, object, mut model)| {
        let mut scene = model.scene;
        if let Some(object) = object.filter(|o| o.kind.is_object()) {
            let target = if (object.kind == ObjectType::Creature && nobody_controlled) || scene.target {
                1.0
            } else {
                0.0
            };
            step_fade(&mut scene, step, target);
        }
        let unregistered = model.scene.listed && !scene.listed;
        if scene != model.scene {
            model.scene = scene;
        }
        unregistered.then_some(id.0)
    }));
    unlisted.sort_unstable();
}

/// Remove the sorted IDs from [`step_scene_fades`] from `visible`, keeping the others in their order
/// (`ClientAIMaster::FlushDeferredRemovals` 0x00649C80 after the walk).
pub fn apply_visible_changes(visible: &mut VisibleOrder, unlisted: &mut Vec<u32>) {
    visible.0.retain(|id| unlisted.binary_search(id).is_err());
    unlisted.clear();
}

/// A frame of the fades: an object hidden fades out and, at nothing, its model leaves the scene (the object's slot 67,
/// 0x006958D0's neighbour 0x00696F50, after unregistering it from the client AI master); one shown again is in the
/// scene at once and fades in. The clock is the render timer's, `dt` real seconds: `ClientAIMaster::Update`
/// (0x0064A2D0) runs each object's `UpdateFade` every frame, and its paused branch (`UpdateObjectsPaused` 0x0064A100,
/// taken when the exo app's paused byte +0x100 is set) runs it just the same, so neither a pause nor the game's speed
/// holds or hastens a fade.
pub fn tick_scene(world: &mut World, dt: f32) {
    let nobody_controlled = world.get(controlled(world.party_state())).is_none();
    let mut unlisted = Vec::new();
    {
        let ecs = world.ecs_mut();
        let mut models = ecs.query::<(&ObjectId, Option<&Object>, &mut ModelState)>();
        step_scene_fades(models.iter_mut(ecs), nobody_controlled, dt, &mut unlisted);
    }
    if !unlisted.is_empty() {
        for &id in &unlisted {
            reset_visual_state(world, id);
        }
        let ecs = world.ecs_mut();
        apply_visible_changes(&mut ecs.resource_mut::<VisibleOrder>(), &mut unlisted);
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
    if let Some(m) = world.model_state_mut(o) {
        m.scene.set_alpha(alpha);
    }
}

/// What an object's model is drawn at: its fade alpha times the alpha scale its alpha effects make
/// (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94, which the exe's open-door alpha also writes through slot 0x5C;
/// the effects manager's apply and remove).
pub fn draw_alpha(world: &World, o: u32) -> f32 {
    world.model_state(o).map_or(1.0, ModelState::draw_alpha)
}
