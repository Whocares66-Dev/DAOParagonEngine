//! `CCObject`'s place in the scene: visibility, the scene-controlled list and the fade.

use crate::ai::ai_level::update_ai_level;
use crate::game::party::membership::is_creature;
use crate::game::party::membership::members;
use crate::game::party::selection::controlled;
use crate::rendering::lod_band::set_band;
use crate::world::World;
use crate::world::state::effects_holder::HolderEffects;
use crate::world::state::object::ObjectType;

/// Where an object stands in the scene (CCObject +0x1A8 / +0x188 / +0x189, +0x18C..0x194, the fade's alpha; a creature's and a
/// placeable's alike): one in it has its model animated, and so raises its animation events; one out of it raises none
/// (DAOLib dev/COMBAT.md, "The impact comes from the animation": `CCObject::DispatchAnimationEvents` 0x0069A600 reads the
/// events the animation manager was given by the animations of the scene's objects; a placeable's are its sound's,
/// `CCPlaceable::OnAnimationEvent` 0x0074C360 and the base's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// What the pass last asked: shown, or hidden (`CCObject::SetVisible` 0x0069A950's +0x1A8 and the fade's target).
    shown: bool,
    /// The fade's alpha, 1 shown and 0 gone (`CCObject::UpdateFade` 0x00695A90).
    alpha: f32,
    /// The seconds spent out of the scene in all: an animation's clock does not run there, so what a command waits on the
    /// animation for is put back by this much (see [`Scene::away`]).
    away: f64,
    /// Whether the object is on `ClientAIMaster`'s list (app+0xC4, +0x431 "registered", 0x0069A991): `SetVisible(true)` puts it there
    /// (`AddObject` 0x00649BE0, the one caller 0x0069A9A6), and the fade's end at nothing takes it off
    /// (`CCObject::UpdateFade` 0x00695A90 -> `UnregisterObject`, also `SetVisible`'s immediate hide). Kept by
    /// [`World::track_visible`], which keeps the list's order.
    listed: bool,
    /// A hidden object whose fade has ended (`UpdateFade`'s else branch: the target alpha is not below the alpha, so the
    /// alpha is set to the target, the object unregistered and taken out of the scene) and is not shown again. Usually at
    /// alpha 0; at 1 for a creature hidden while nobody is controlled ([`fade_target`]), which then stays drawn but unlisted.
    settled: bool,
    /// A creature's byte +0xAA4, its movement controller's +0x74 ("drawn"): `CCCreature::SetVisible` (0x006AA890) stores its
    /// argument there at 0x006AA8E2 on a change of the visible byte, and nothing else writes it but the controller's
    /// constructor (0 at 0x00A6331F) and `MovementController::ReleaseAnimController` (0 at 0x00A630D9, from `~CCCreature`
    /// alone: the object is gone, [`controller_drawn`]'s false). Unlike [`drawn`] it does not wait out a hide's fade, and a `SetVisibilityTarget` or
    /// `SetVisibilityImmediate`, which do not go through `SetVisible`, leave it. Set as [`Scene::shown`] is at the start: an
    /// object here starts shown, as the exe's is once its first `SetVisible(1)` has run, and one loaded inactive hidden.
    controller_drawn: bool,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            shown: true,
            alpha: 1.0,
            away: 0.0,
            listed: true,
            settled: false,
            controller_drawn: true,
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
        }
    }

    /// Brings [`Scene::listed`] to what the scene asks (shown, or hidden and not yet faded out); whether it changed.
    pub(crate) fn relist(&mut self) -> Option<bool> {
        let on = self.shown || (self.alpha > 0.0 && !self.settled);
        (std::mem::replace(&mut self.listed, on) != on).then_some(on)
    }

    /// Whether its model is in the scene's object list now: registered by a show, taken out at the end of a hide's fade.
    pub fn listed(&self) -> bool {
        self.listed
    }

    /// The visible byte (+0x1AC) `SetVisible` 0x0069A950 writes: shown, as the pass last asked.
    pub fn shown(&self) -> bool {
        self.shown
    }

    pub(crate) fn set_listed(&mut self, listed: bool) {
        self.listed = listed;
    }

    /// The seconds this creature has spent out of the scene. An animation does not advance while its model is out of it
    /// (its task is not in the scene manager's group), so the events of a clip begun before the creature left come that much
    /// later, when it is back: the arrow of a shot half played is let go late, not lost (DAOLib dev/COMBAT.md; the clip that
    /// follows a command's end replaces the old one, so a command that ends out of the scene never sees them).
    pub fn away(&self) -> f64 {
        self.away
    }
}

/// How far from the camera a creature is shown, by the graphics detail (`SetGraphicsDetailLevel` 0x00458EB0 writes
/// `g_creatureShowDistance`, 0x00BFD440, each time it applies the level: 0 gives 30 m, 1 gives 35, 3 gives 60 and any other
/// 50; the level is VideoOptions.GraphicsDetailLevel, clamped to 0..3 at start-up). `g_lowEndHardwareMode` (0x00C1EB51) makes
/// the level 0 there; it is set once at renderer start-up from the graphics device's capability (`StartRenderer` 0x00529D44
/// through `SetLowEndHardwareMode` 0x004591C0), which Paragon's device has, so it is false.
pub fn creature_show_distance(detail: i32) -> f32 {
    match detail {
        0 => 30.0,
        1 => 35.0,
        3 => 60.0,
        _ => 50.0,
    }
}

/// The distance under which a creature past its show distance is still shown when it is fighting a party member
/// (the double at 0x00B03BF8, 60.0, read in `LodManager::PutInBand` 0x006184E0 at 0x0061862D).
const FIGHT_SHOW_DISTANCE: f32 = 60.0;

/// How far from the camera any object but a creature is shown: `g_objectShowDistance` (0x00BFD444), 60 m, read by
/// `LodManager::PutInBand` (0x006184E0, at 0x00618697) and by nothing else; nothing writes it. The band's distance is a
/// door's halved (`LodManager::BandDistance` 0x006170F0, at 0x00617240: the placeable's BaseType +0x638 is 1), so a door is
/// shown to 120 m.
const OBJECT_SHOW_DISTANCE: f32 = 60.0;

/// Whether `LodManager::PutInBand` (0x006184E0) has an object shown at this distance, the band's own (a creature's size
/// factor and a dead creature's 1.2 in it, a door's 0.5, 0x006170F0; the entry's +4). A creature: shown nearer than the
/// show distance of the graphics detail; else shown, if still under 60 m, while its attack target (the combat data's +4,
/// `GetAttackTarget`) is in the active party (`CCParty::IsInParty` 0x00631830), so a fight with the party is kept
/// animated. Any other object (the branch where object slot 0x10, the creature cast, is null): shown nearer than
/// [`OBJECT_SHOW_DISTANCE`] and no exception, a used, animated or scripted placeable no more than another.
pub fn shown_at(world: &World, o: u32, distance: f32) -> bool {
    if world.get(o).is_some_and(|c| c.kind != ObjectType::Creature) {
        return distance < OBJECT_SHOW_DISTANCE;
    }
    if distance < world.interface.creature_show_distance {
        return true;
    }
    distance < FIGHT_SHOW_DISTANCE
        && world
            .get(o)
            .and_then(|c| c.creature.combat.attack_target())
            .is_some_and(|target| members(world).contains(&target))
}

/// `SetVisible` (object slot 79, 0x0069A950's `CCObject::SetVisible`, or `CCCreature::SetVisible` 0x006AA890 over it; the
/// slot `LodManager::PutInBand` 0x006184E0 and `CCObject::SetActive` 0x00698CD0 both call, 0x13C). Nothing is done for an
/// object already as asked. In explore and combat a change fades over half a second (`UpdateFade` runs once at the call,
/// 0x0069AA5C, with the frame's `dt`, then each frame: [`tick_scene`]); in any other mode it is at once. `dt` is the
/// frame's real seconds, `game_dt` its game seconds (a caller outside the frame's systems, a script's `SetActive`, has none
/// to give: the frame's own tick makes the step).
///
/// The test of a dialogue's or a cutscene's objects is not here: it is the pass's own, before it calls
/// (`World::object_in_dialog_or_cutscene`).
pub fn set_visible(world: &mut World, o: u32, shown: bool, dt: f32, game_dt: f32) {
    use crate::gui::GameMode;
    if world.object(o).is_none() {
        return;
    }
    let fades = matches!(world.game_mode_controller.mode(), GameMode::Explore | GameMode::Combat);
    let target = fade_target_of(world, o, shown);
    let Some(c) = world.get_mut(o) else { return };
    if c.scene.shown == shown {
        return;
    }
    c.scene.shown = shown;
    c.scene.settled = false;
    let area = c.area;
    if shown && world.get(area).is_some() && !world.object_in_dialog_or_cutscene(o) {
        // A shown object, whose area is found (`GetAreaById`, CALL at 0x0069A9BF, `JZ` at 0x0069A9C6 skipping all of this when it is
        // not; the area's +0x62C goes to slot 0x104)
        // and which is not bound to the conversation or cutscene running (`IsObjectInDialogOrCutscene` 0x005D5600, CALL at
        // 0x0069A9EE, `JNZ` at 0x0069A9F5 skipping the slot 0x14 call for one it holds), has its effects applied again with the events off: holder slot 0x14 with the argument 0
        // (`SEffectsHolder::ApplyAllEffects` 0x007A17D0, `CALL EDX` at 0x0069AA02). Before the visibility is set (0x0069AA0F, 0x0069AA21).
        world.effects_requests.push((o, HolderEffects::Apply));
    }
    let Some(c) = world.get_mut(o) else { return };
    if shown {
        // `SetVisibilityImmediate` (0x00695C20) and `UpdateFade` (0x00695A90) both end in `SetFade` (0x00695060) with the
        // visibility's alpha, the one writer of the stored fade (+0x190) that a corpse's end leaves at 0: a creature shown
        // again (a pooled one taken, `SetActive` 0x00698CD0 -> `SetVisible(1)`) is drawn whole. The visibility's own alpha is
        // `Scene::alpha`, drawn beside the stored fade, so the stored fade goes back to none.
        c.creature.decay.fade = None;
    }
    let scene = &mut c.scene;
    if fades {
        step_fade(scene, dt, game_dt, target);
    } else {
        // `SetVisibilityImmediate` (0x00695C20): the alpha `GetFadeTargetAlpha`'s (CALL 0x00695C53).
        scene.alpha = target;
        scene.settled = !shown;
    }
    world.track_visible(o);
    if is_creature(world, o) {
        creature_visible_changed(world, o, shown);
    }
}

/// What `CCCreature::SetVisible` (0x006AA890) does after the object's own `SetVisible` (0x0069A950), for a change of the visible
/// byte (the early return for an argument equal to it is [`set_visible`]'s): the update throttle's accumulator (+0xD00) stored,
/// the wake-up value -1.0 on a show (`FLD` 0x006AA8B4) and 0.0 on a hide (`FLDZ` 0x006AA8AA), stored at 0x006AA8BC, the host's to apply as it holds the
/// throttle ([`World::visible_changed`]; the byte +0xCFC a hide clears, 0x006AA8AC, is made again by the host's pass each
/// frame before the throttle reads it, as `UpdateByte0xCFC` does), then slot 0x154, `UpdateAILevel` (the call at 0x006AA8CA, the level
/// that depends on being shown, [`update_ai_level`]). `UpdateCoarseSelectionActor` (0x006A6FF0, called at 0x006AA8CE) is the
/// host's: the capsule is posed from the creature's state each frame (input/controls.rs). `SetEquippedItemsEffectsActive`
/// (0x006A00D0, called at 0x006AA8D6) asks the equipped items' effects applied again on a show and taken off on a hide
/// ([`crate::game::effects::suspend::set_equipped_items_effects_active`]), then `RefreshControllerInteraction` (0x0069EBD0, called at
/// 0x006AA8DD) applies the physics controller's flag with the new visible byte. Last, the argument is stored in the byte
/// +0xAA4 (0x006AA8E2, the movement controller's +0x74: [`controller_drawn`]).
fn creature_visible_changed(world: &mut World, o: u32, shown: bool) {
    world.visible_changed.push((o, shown));
    update_ai_level(world, o);
    crate::game::effects::suspend::request_equipped_items_effects_active(world, o, shown); // CALL at 0x006AA8D6
    crate::ai::movement::refresh_controller_interaction(world, o); // RefreshControllerInteraction 0x0069EBD0, CALL at 0x006AA8DD
    if let Some(c) = world.get_mut(o) {
        c.scene.controller_drawn = shown; // MOV byte ptr [ESI + 0xaa4], BL at 0x006AA8E2
    }
}

/// A creature's byte +0xAA4 (its movement controller's +0x74, "drawn"), as `CCCreature::SetVisible` (0x006AA890) last stored it
/// (0x006AA8E2): what `MovementController::OnAnimEvent` (0x00A631F2), `SetDesiredFacing` (0x00A638B0), `IsMoving`
/// (0x00A630E0) and `CSSubActionHandler::TurnToward` (0x007A534A) and `MoveUpdate` (0x007A94EC) test. False for an object
/// gone from the world.
pub fn controller_drawn(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|c| c.scene.controller_drawn)
}

/// `CCObject::SetVisibilityTarget` (0x00695C00): the fade's target alone (the byte +0x18D, [`Scene::shown`]), which the next
/// frames' fade steps move the alpha toward; the object's own visible byte and the mode's immediacy are `SetVisible`'s
/// ([`set_visible`]; the exe's calls it at 0x0069AA21). Where the exe's `visibilityLock` (+0x1C8) is 1 it changes nothing; that
/// lock has two writers only, `CCObject::CCObject` (0 from EBX at 0x0069986A) and `CCObject::CCObject_copy` (the source's, 0x007518D6), so it is never 1
/// and not modelled. An object shown
/// again is taken back into the scene as `set_visible` does. The exe's only write is the byte (0x00695C11): a target the
/// same as the one already held changes nothing, so neither a settled fade is stirred nor a stored fade cleared (no
/// `UpdateFade` step runs where the state already equals the target, 0x00695AA2).
pub fn set_visibility_target(world: &mut World, o: u32, shown: bool) {
    let Some(c) = world.get_mut(o) else { return };
    if c.scene.shown == shown {
        return;
    }
    c.scene.shown = shown;
    c.scene.settled = false;
    if shown {
        // The fade steps that follow end in `SetFade` (`UpdateFade` 0x00695A90): see [`set_visible`].
        c.creature.decay.fade = None;
    }
    world.track_visible(o);
}

/// `CCObject::SetVisibilityImmediate` (0x00695C20): the state to the target at once, no fade, the alpha
/// `GetFadeTargetAlpha`'s (CALL 0x00695C53): whole or none, but whole for a creature hidden while nobody is controlled, as
/// [`set_visible`] has it in a mode that does not fade. The target is written with the state (+0x18D, 0x00695C42 and
/// 0x00695C4A: [`Scene::shown`]), so the fade steps that follow hold the alpha where it was put. The alpha is stored
/// through `SetFade` (0x00695060, CALL at 0x00695C6E), the stored fade (+0x190) a corpse's end leaves at 0: where it is
/// whole (a show, or the hide of a creature while nobody is controlled) a creature's stored fade goes back to none, as in
/// [`set_visible`].
///
/// Left:
/// - The visibility lock (+0x1C8, 0x00695C2C) that would stop all of it is never 1 ([`set_visibility_target`]).
/// - A hide's `SetFade(0)` also overwrites the stored fade the corpse's decay shares; here the corpse's fade is kept apart
///   from the visibility's alpha ([`scene_alpha`]) and a hide does not write it.
/// - The fade flag (+0x1A4, 0x00695C5C) is read and handed back to `SetFade` unchanged; no such flag is modelled.
/// - The exe's function neither unregisters the object nor takes its model out of the scene: `SetVisible` 0x0069A950 does
///   both after its own immediate hide (0x0069AA2D-0x0069AA58), `CCPlaceable::SetIsBodyBag` 0x0074BD70 does neither, so a
///   body bag hidden stays on `ClientAIMaster`'s list, drawn at nothing. Here the list is derived from the scene's state
///   ([`Scene::relist`]), so the bag is off it.
pub fn set_visibility_immediate(world: &mut World, o: u32, shown: bool) {
    let alpha = fade_target_of(world, o, shown); // CALL 0x00695C53
    let Some(c) = world.get_mut(o) else { return };
    c.scene.shown = shown;
    if alpha > 0.0 {
        // `SetFade` with the whole alpha (0x00695C6E): the target is 1 or 0 (`FLD1`, `FLDZ` in 0x00695A60).
        c.creature.decay.fade = None;
    }
    c.scene.alpha = alpha;
    c.scene.settled = !shown;
    world.track_visible(o);
}

/// The band a deactivated scene-controlled object is handed: the `3` pushed to slot 0x144 at 0x00698DE9, the last band the
/// pass gives (the last: [`band_of`]'s fall-through).
pub(crate) const DEACTIVATED_BAND: i32 = 3;

/// The scene-controlled objects' list (0x00C33C6C) that `CCObject::SetSceneControlled` (0x00698E50) keeps, which the LodManager's
/// band pass walks. An object is on it, once, while it is scene-controlled (+0x23E, set at 0x00698E59) and active (vtable slot
/// +0x6C `IsActive`, 0x00698E6A; 0x00698E9A pushes it unless `VectorIndexOf` finds it, 0x00698E8E); otherwise
/// it is off the list (`VectorRemoveValue` at 0x00698EB9). A creature is scene-controlled once it has an appearance
/// (`CCCreature::SetAppearance`, the call at 0x006C149C), and a placeable once its model loads (`CCPlaceable::LoadModel`, the call
/// at 0x00752679, `model_loaded`); no other kind of object is, and a destroyed one is off it (`~CCObject`, the call at
/// 0x0069A488: it is out of the world).
///
/// Left: the exe stores the list, in the order the objects were pushed (0x00698E9A), under the id `Attribute::Get` reads
/// (0x00698E70). It is derived here, in the world's order of ids, with no id to fetch: the band pass sorts its queues by
/// distance (`RebuildBands` 0x00618DC0), so the list's order gives no object its band.
pub fn scene_controlled_list(world: &World, model_loaded: impl Fn(u32) -> bool) -> Vec<u32> {
    world
        .ids()
        .into_iter()
        .filter(|&id| {
            world.get(id).is_some_and(|o| {
                o.active
                    && match o.kind {
                        ObjectType::Creature => true,
                        ObjectType::Placeable => model_loaded(id),
                        _ => false,
                    }
            })
        })
        .collect()
}

/// What `CCObject::SetActive` (0x00698CD0) does with the scene, after the flag and the journal's rebuilds: a deactivation is
/// `SetVisible(0)`, so the object fades out as the pass's hides do; an activation is `SetVisible(1)` only for an object
/// that is not scene-controlled, or is bound to the dialogue or cutscene running (`IsObjectInDialogOrCutscene`): any other
/// scene-controlled object is left to the band pass, which the activation asks for at once (the timer
/// `_g_lodManager_bandPassTimer`, 0x00C33B44, set to -1: [`World::band_pass_due`]) and which also puts the object back on
/// its list (a deactivation takes it off). A creature or a placeable is scene-controlled (as its model loads,
/// `SetSceneControlled` 0x00698E50).
pub fn active_changed(world: &mut World, o: u32, active: bool) {
    let controlled = world
        .get(o)
        .is_some_and(|c| matches!(c.kind, ObjectType::Creature | ObjectType::Placeable));
    if !active {
        set_visible(world, o, false, 0.0, 0.0);
        if controlled {
            // The scene-controlled object's slot 0x144 with 3 (CALL at 0x00698DE9, `SetModelLodLevel` 0x0069F180 for a creature,
            // 0x00695E00 for a placeable): the model drops to the last band, as the pass hands it one ([`set_band`]); a placeable
            // keeps no band here (its level is not stored).
            set_band(world, o, Some(DEACTIVATED_BAND));
        }
    } else {
        if !controlled || world.object_in_dialog_or_cutscene(o) {
            set_visible(world, o, true, 0.0, 0.0);
        }
        if controlled {
            world.band_pass_due = true;
        }
    }
}

/// Whether an object's model is drawn: active (or hidden by a deactivation and still fading out) and in the scene.
pub fn drawn(world: &World, o: u32) -> bool {
    world
        .get(o)
        .is_some_and(|c| (c.active || !c.scene.shown) && (c.scene.shown || c.scene.alpha > 0.0))
}

/// The half-second of a fade (`CCObject::UpdateFade` 0x00695A90: the frame's milliseconds over 500 each update).
const FADE_SECONDS: f32 = 0.5;

/// The double 500.0 at 0x00B03AA8, which `CCObject::UpdateFade` (0x00695A90, `FDIV` at 0x00695B0F and 0x00695B9F) divides
/// the frame's milliseconds by: a fade's length in milliseconds.
const FADE_MILLISECONDS: f64 = 500.0;

/// The double 1000.0 at 0x00AEBC00, by which `EC::ITimer::GetDeltaMilliseconds` (0x004CB240, at 0x004CB243) makes the
/// timer's seconds milliseconds.
pub const MS_PER_SECOND: f64 = 1000.0;

/// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240): the timer's frame delta (`ITimer` +0x10, a float of seconds) in whole
/// milliseconds. The float is loaded onto the x87 stack and multiplied by the double 1000.0 there (0x004CB240-0x004CB243),
/// so the product is exact (24 bits by 10), and `_ftol2_sse` (0x008E34F0) truncates it toward zero.
pub fn get_delta_milliseconds(delta: f32) -> i32 {
    (f64::from(delta) * MS_PER_SECOND) as i32
}

/// One `UpdateFade` (0x00695A90) of a scene: the alpha moves by the frame's whole milliseconds over 500 (the render timer's
/// `GetDeltaMilliseconds` 0x004CB240: `EclipseGame` +0xB8, a plain `ITimer` on the wall clock, updated once a frame by
/// `UpdateRenderTimer` 0x00402690), toward 1 shown and toward 0 hidden. The part of the frame past the fade's end is
/// spent out of the scene, and `game_dt` of it is counted for [`Scene::away`]. A frame of no whole millisecond still steps:
/// past the state test the exe runs the branches whatever the delta (0x00695B45), so a fade whose target is reached settles
/// on it, the alpha moving by nothing.
///
/// The step is the exe's x87 arithmetic: the milliseconds, read unsigned (`FILD` with 2^32 added to a negative, 0x00695B03-0x00695B09),
/// over the double 500 ([`FADE_MILLISECONDS`]), added to or taken from the alpha in double precision and rounded to a float
/// once (`FSTP float` at 0x00695BAE). Whatever the branch, the alpha handed to `SetFade` is then held to 0..1, 0 for one
/// at or below 0 (0x00695BB2-0x00695BD7).
///
/// Left: in the exe the step that brings a hidden object's alpha to 0 leaves it registered and in the scene, and the next
/// update's end branch unregisters it (0x00695B52-0x00695B85). Here an object at alpha 0 is off the list and out of the
/// scene by that same step ([`Scene::relist`], [`in_scene`], [`drawn`]): one frame sooner, a frame in which the exe's
/// object is drawn at nothing. The fade's end itself ([`Scene::settled`]) comes with the next update, as in the exe.
fn step_fade(scene: &mut Scene, dt: f32, game_dt: f32, target: f32) {
    let ms = get_delta_milliseconds(dt) as u32;
    let step = f64::from(ms) / FADE_MILLISECONDS;
    let dt = ms as f32 / MS_PER_SECOND as f32;
    if scene.settled {
        // Out of the scene: the object's clock does not run there (Paragon's own count, [`Scene::away`]).
        if scene.alpha <= 0.0 {
            scene.away += f64::from(game_dt);
        }
        return;
    }
    let alpha = if scene.shown {
        // Toward the target while it is above the alpha (`JP` at 0x00695AE8), else the alpha is the target (UpdateFade's
        // shown branch, 0x00695AEC).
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
        // (0x00695B47-0x00695B85, `UnregisterObject` and slot 67). Only a target above the alpha reaches it before the alpha is 0.
        scene.settled = true;
        if target <= 0.0 {
            scene.away += f64::from(game_dt);
        }
        target
    };
    scene.alpha = if alpha > 0.0 { alpha.min(1.0) } else { 0.0 };
}

/// `CCObject::GetFadeTargetAlpha` (0x00695A60): the alpha a fade goes toward. A creature, with nobody controlled
/// (`CClientExoApp::GetControlledCreature` null: before the hero joins, between games), is wholly there whatever was asked, 1;
/// else 1 for the object asked shown (the byte +0x18D, [`Scene::shown`]) and 0 for one asked hidden. `UpdateFade` 0x00695A90
/// reads it for each step. (The exe asks the object's creature cast, slot 0x10, which only a creature answers.)
pub fn get_fade_target_alpha(world: &World, o: u32) -> f32 {
    world.get(o).map_or(1.0, |c| fade_target_of(world, o, c.scene.shown))
}

fn fade_target_of(world: &World, o: u32, shown: bool) -> f32 {
    let creature = world.get(o).is_some_and(|c| c.kind == ObjectType::Creature);
    if (creature && world.get(controlled(world)).is_none()) || shown {
        1.0
    } else {
        0.0
    }
}

/// A frame of the fades: an object hidden fades out and, at nothing, its model leaves the scene (the object's slot 67,
/// 0x006958D0's neighbour 0x00696F50, after unregistering it from the client AI master); one shown again is in the scene at
/// once and fades in. The clock is the render timer's, `dt` real seconds: `ClientAIMaster::Update` (0x0064A2D0) runs each
/// object's `UpdateFade` every frame, and its paused branch (`UpdateObjectsPaused` 0x0064A100, taken when the exo app's
/// paused byte +0x100 is set) runs it just the same, so neither a pause nor the game's speed holds or hastens a fade.
/// `game_dt` is the frame's game seconds, which the time away is counted in (a pause spends none out of the scene).
pub fn tick_scene(world: &mut World, dt: f32, game_dt: f32) {
    for id in world.ids() {
        let target = get_fade_target_alpha(world, id);
        if let Some(c) = world.object_mut(id) {
            step_fade(&mut c.scene, dt, game_dt, target);
        }
        world.track_visible(id);
    }
}

/// Whether an object's model is in the scene, so animated: shown, or hidden and not yet faded out. An object out of it
/// raises no animation event.
pub fn in_scene(world: &World, o: u32) -> bool {
    world.get(o).is_none_or(|c| c.scene.shown || c.scene.alpha > 0.0)
}

/// Whether an object is on `ClientAIMaster`'s id list (app+0xC4): shown, or hidden and not yet faded out (`SetVisible`
/// 0x0069A950 -> `AddObject` 0x00649BE0; `UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30). Only these get the
/// client update (slot 0x160): the movement controller, tilt, look-at, cooldowns.
pub fn client_listed(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|c| c.scene.listed())
}

/// `CCObject::GetAppliedFade` (0x00695140): the fade last handed to the object's model, +0x194 (`FLD [ECX + 0x194]`; the
/// decompile's +0x190, the stored fade, is wrong). Its readers are `CCObject::UpdateFade` 0x00695A90, which steps from it
/// (CALL 0x00695AA9, [`step_fade`]), and `CameraRig::GetObjectFade` 0x006C2550. Here it is the visibility fade's alpha: 1
/// in the scene and shown, 0 out of it, 1 for an object the world has not got (`GetObjectFade`'s `FLD1` at 0x006C2555).
///
/// Left, as `CCObject::ApplyFade`'s (0x00695080, the one writer of +0x194: it copies the stored fade +0x190 there at
/// 0x00695114-0x00695120 once the model has been given it, and only for an object with a model, +0x154) and its callers',
/// not this read's:
/// - Paragon keeps no applied fade apart from the stored one: [`Scene`]'s alpha is both, as if `ApplyFade` ran after every
///   `SetFade` (0x00695060). In the exe a creature's runs at the end of slot 0x160 (`CCCreature::RefreshIsInParty`
///   0x006BD4D0, CALL 0x006BD6EC), which `ThrottleUpdate` cuts short (0x006BD4D8-0x006BD4EB) on the frames it holds back,
///   while `ClientAIMaster::Update` 0x0064A2D0 runs `UpdateFade` every frame before it (0x0064A44C, then slot 0x160 at
///   0x0064A463): a throttled creature's fade moves only on the frames of its full update, by that frame's milliseconds
///   (in a pause `UpdateObjectsPaused` 0x0064A100 applies every frame, 0x0064A19C). Here it moves every frame.
/// - The stored fade has other writers through `SetFade`: the camera's near fade (`CameraRig::SetObjectFade` 0x006C2520),
///   which writes this alpha too ([`set_fade`]), and the corpse's decay (`UpdateCorpseDecay` 0x006BC670) and the dialogue
///   mode (0x0068D810, 0x0068DDD0), so in the exe a visibility fade starts from whatever they last applied. Here the
///   corpse's decay keeps its own alpha (`CorpseDecay::fade`) and this answers the visibility's and the near fade's.
pub fn scene_alpha(world: &World, o: u32) -> f32 {
    world.get(o).map_or(1.0, |c| c.scene.alpha)
}

/// `CCObject::SetFade` (0x00695060): the alpha stored as the object's fade (+0x190, `FSTP [ECX + 0x190]`), which
/// [`scene_alpha`] then answers ([`Scene`]'s alpha is the stored and the applied fade both) and the next step of a
/// hide's or a show's fade goes on from (`UpdateFade` 0x00695A90). The camera's near fade writes through it
/// (`CameraRig::SetObjectFade` 0x006C2520, [`crate::camera::near_fade::set_object_fade`]). The flag stored with it
/// (+0x1A4) is not modelled. The fade's state and target are not touched (the function writes those two fields alone).
pub fn set_fade(world: &mut World, o: u32, alpha: f32) {
    if let Some(c) = world.get_mut(o) {
        c.scene.alpha = alpha;
    }
    world.track_visible(o);
}

/// What an object's model is drawn at: its fade alpha times the alpha scale its alpha effects make (`SEffectsHolder::SetFadeScale`
/// 0x00699F60, +0x94, which the exe's open-door alpha also writes through slot 0x5C; the effects manager's apply and remove).
pub fn draw_alpha(world: &World, o: u32) -> f32 {
    world.get(o).map_or(1.0, |c| c.scene.alpha * c.fade_scale)
}

/// The seconds an object has spent out of the scene (see [`Scene::away`]); 0 for none.
pub fn away(world: &World, o: u32) -> f64 {
    world.get(o).map_or(0.0, |c| c.scene.away())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::ai_level::AI_CONTROLLED;
    use crate::ai::ai_level::ai_level;
    use crate::ai::ai_level::chosen_ai_level;
    use crate::ai::ai_level::for_script_set_ai_level;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;

    /// `SetSceneControlled` (0x00698E59): the flag is a creature's from its appearance (0x006C149C) and a placeable's from its
    /// model's load (0x00752679); no other kind of object is scene-controlled, and a placeable whose model is not loaded is not.
    #[test]
    fn set_scene_controlled_0x00698e50_the_flag_is_a_creature_or_a_loaded_placeable() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let loaded = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let unloaded = w.add(ObjectType::Placeable, "q", "q", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        for o in [c, loaded, unloaded, item, trigger] {
            w.get_mut(o).unwrap().active = true;
        }
        let list = scene_controlled_list(&w, |id| id == loaded);
        assert!(list.contains(&c));
        assert!(list.contains(&loaded));
        assert!(!list.contains(&unloaded));
        assert!(!list.contains(&item));
        assert!(!list.contains(&trigger));
    }

    /// 0x00698E6A and 0x00698E9A: a scene-controlled object that is active is put on the list.
    #[test]
    fn set_scene_controlled_0x00698e50_an_active_object_is_on_the_list() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().active = true;
        assert_eq!(scene_controlled_list(&w, |_| true), [c]);
    }

    /// 0x00698E86 and 0x00698E8E: an object already on the list is not added a second time: each active creature and loaded
    /// placeable is on it once.
    #[test]
    fn set_scene_controlled_0x00698e50_an_object_is_on_the_list_once() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            w.get_mut(o).unwrap().active = true;
        }
        let list = scene_controlled_list(&w, |_| true);
        assert_eq!(list.iter().filter(|&&o| o == c).count(), 1);
        assert_eq!(list.iter().filter(|&&o| o == p).count(), 1);
        assert_eq!(list.len(), 2, "the inactive hero is not on it");
    }

    /// 0x00698EB9: an inactive scene-controlled object is taken off the list, and back on it when it is active again
    /// (`SetActive` 0x00698CD0: the deactivation's removal, the activation's band pass).
    #[test]
    fn set_scene_controlled_0x00698e50_an_inactive_object_is_off_the_list() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(c).unwrap().active = false;
        w.get_mut(p).unwrap().active = false;
        assert!(scene_controlled_list(&w, |_| true).is_empty());
        w.get_mut(c).unwrap().active = true;
        assert_eq!(scene_controlled_list(&w, |_| true), [c]);
        w.get_mut(c).unwrap().active = false;
        assert!(scene_controlled_list(&w, |_| true).is_empty());
    }

    /// 0x00698E5F to 0x00698EB9, from `~CCObject` (the call at 0x0069A488 with 0): a destroyed object is taken off the list,
    /// the others staying on it.
    #[test]
    fn set_scene_controlled_0x00698e50_a_destroyed_object_is_off_the_list() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            w.get_mut(o).unwrap().active = true;
        }
        assert_eq!(scene_controlled_list(&w, |_| true), [c, p]);
        w.destroy(c);
        assert_eq!(scene_controlled_list(&w, |_| true), [p]);
        w.destroy(p);
        assert!(scene_controlled_list(&w, |_| true).is_empty());
    }

    /// The visible byte (+0x1AC) `CCObject::SetVisible` writes (0x0069A985): an object in the scene has it, one loaded out of it
    /// (`Scene::gone`) has not. The floaties' "in the world" test (`CCObject::UpdatePlotMarker` 0x006979A0) reads it.
    #[test]
    fn the_visible_byte_is_the_scenes_shown() {
        assert!(Scene::default().shown());
        assert!(!Scene::gone().shown());
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60): a creature (slot 0x10 non-null) with nobody controlled
    /// (`GetControlledCreature` 0x005D5CC0 null) is wholly there, 1, though asked hidden.
    #[test]
    fn get_fade_target_alpha_0x00695a60_a_creature_with_nobody_controlled_is_1() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.party_state.selection.put(&[]);
        set_visibility_target(&mut w, c, false);
        assert_eq!(get_fade_target_alpha(&w, c), 1.0);
        set_visibility_target(&mut w, c, true);
        assert_eq!(get_fade_target_alpha(&w, c), 1.0);
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60) with someone controlled: an object asked shown (+0x18D 1, `JZ` at
    /// 0x00695A88) goes toward 1, a creature as a placeable.
    #[test]
    fn get_fade_target_alpha_0x00695a60_shown_is_1() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        for o in [c, p] {
            set_visibility_target(&mut w, o, true);
            assert_eq!(get_fade_target_alpha(&w, o), 1.0);
        }
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60) with someone controlled: an object asked hidden (+0x18D not 1) goes
    /// toward 0 (`FLDZ` at 0x00695A8A), a creature as a placeable.
    #[test]
    fn get_fade_target_alpha_0x00695a60_hidden_with_someone_controlled_is_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        for o in [c, p] {
            set_visibility_target(&mut w, o, false);
            assert_eq!(get_fade_target_alpha(&w, o), 0.0);
        }
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60): an object that is not a creature (slot 0x10 null, `JZ` at 0x00695A6C)
    /// never asks who is controlled: with nobody controlled its target is still 1 shown and 0 hidden.
    #[test]
    fn get_fade_target_alpha_0x00695a60_a_placeable_ignores_who_is_controlled() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        w.party_state.selection.put(&[]);
        set_visibility_target(&mut w, p, false);
        assert_eq!(get_fade_target_alpha(&w, p), 0.0);
        set_visibility_target(&mut w, p, true);
        assert_eq!(get_fade_target_alpha(&w, p), 1.0);
    }

    /// `CCObject::SetVisibilityImmediate` (0x00695C20) takes its alpha from `GetFadeTargetAlpha` (0x00695A60, CALL at
    /// 0x00695C53): a creature hidden at once with nobody controlled is left at 1, a placeable at 0.
    #[test]
    fn set_visibility_immediate_0x00695c20_takes_the_fade_target() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        w.party_state.selection.put(&[]);
        for o in [c, p] {
            set_visibility_target(&mut w, o, false);
            set_visibility_immediate(&mut w, o, false);
        }
        assert_eq!(scene_alpha(&w, c), 1.0);
        assert_eq!(scene_alpha(&w, p), 0.0);
    }

    /// `CCCreature::SetVisible` (0x006AA890): the equipped items' effects are taken off on a hide (`SetEquippedItemsEffectsActive(false)`,
    /// CALL at 0x006AA8D6) and applied again on a show, after the creature's own apply; no change, no request.
    #[test]
    fn hiding_and_showing_a_creature_asks_for_its_equipped_items_effects_to_be_taken_off_and_applied() {
        let mut w = World::default();
        let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().equipped.insert(3, item);
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert_eq!(w.effects_requests, [(item, HolderEffects::Remove)]);
        w.effects_requests.clear();
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(
            w.effects_requests,
            [(c, HolderEffects::Apply), (item, HolderEffects::Apply)]
        );
        w.effects_requests.clear();
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.effects_requests.is_empty());
    }

    /// A creature of the hero's area, shown as it starts, in a mode whose changes fade.
    fn creature_in_explore() -> (World, u32) {
        let mut w = World::default();
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Explore);
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        (w, c)
    }

    /// `CCCreature::SetVisible` (0x006AA890): an argument equal to the visible byte returns at once (`CMP BL,[ESI+0x1AC]` / `JZ`
    /// at 0x006AA898): no throttle store, no equipped items' request, the byte +0xAA4 as it was, shown or hidden alike.
    #[test]
    fn set_visible_0x006aa890_changes_nothing_when_the_visible_byte_is_as_asked() {
        let (mut w, c) = creature_in_explore();
        let item = w.add(ObjectType::Item, "i", "", w.get(c).unwrap().area, Vec3::ZERO);
        w.get_mut(c).unwrap().equipped.insert(3, item);
        assert!(controller_drawn(&w, c), "fixture: a creature starts shown");
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.visible_changed.is_empty() && w.effects_requests.is_empty());
        assert!(controller_drawn(&w, c));
        set_visible(&mut w, c, false, 0.0, 0.0);
        w.visible_changed.clear();
        w.effects_requests.clear();
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(w.visible_changed.is_empty() && w.effects_requests.is_empty());
        assert!(!controller_drawn(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) runs the object's own `SetVisible` first (CALL 0x0069A950 at 0x006AA8A1): the
    /// visible byte follows the argument, and in explore a hide fades, the model drawn until its half second has run.
    #[test]
    fn set_visible_0x006aa890_runs_the_objects_own_set_visible() {
        let (mut w, c) = creature_in_explore();
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(!w.get(c).unwrap().scene.shown());
        assert!(drawn(&w, c), "the hide's fade has begun, not ended");
        tick_scene(&mut w, 1.0, 1.0);
        tick_scene(&mut w, 1.0, 1.0);
        assert!(!drawn(&w, c));
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.get(c).unwrap().scene.shown() && drawn(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) updates the AI level through slot 0x154 (`UpdateAILevel` 0x006A53E0, `CALL EDX` at
    /// 0x006AA8CA) on a change: a level left stale is the one `UpdateAILevel` chooses after a hide and after a show.
    #[test]
    fn set_visible_0x006aa890_updates_the_ai_level() {
        let (mut w, c) = creature_in_explore();
        for_script_set_ai_level(&mut w, c, AI_CONTROLLED);
        assert_ne!(
            chosen_ai_level(&w, c),
            AI_CONTROLLED,
            "fixture: not the controlled creature"
        );
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
        for_script_set_ai_level(&mut w, c, AI_CONTROLLED);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) stores its argument in the byte +0xAA4 last (0x006AA8E2): a hide clears it at
    /// once, while the hide's fade still has the model drawn, so the creature's clip events are dropped from the hide on
    /// (`MovementController::OnAnimEvent` 0x00A631F2); a show sets it again.
    #[test]
    fn set_visible_0x006aa890_stores_the_drawn_byte_at_the_change() {
        let (mut w, c) = creature_in_explore();
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(drawn(&w, c), "fixture: the fade still runs");
        assert!(!controller_drawn(&w, c));
        assert!(!crate::ai::movement::on_anim_event(&w, c));
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(controller_drawn(&w, c));
        assert!(crate::ai::movement::on_anim_event(&w, c));
    }

    /// The byte +0xAA4 is `SetVisible`'s alone (0x006AA8E2): `SetVisibilityImmediate` (0x00695C20), which writes the fade's
    /// state without `SetVisible`, leaves it; and a creature gone from the world has none.
    #[test]
    fn set_visible_0x006aa890_drawn_byte_is_not_moved_by_set_visibility_immediate() {
        let (mut w, c) = creature_in_explore();
        set_visible(&mut w, c, false, 0.0, 0.0);
        set_visibility_immediate(&mut w, c, true);
        assert!(!controller_drawn(&w, c), "not drawn: SetVisible has not shown it");
        let (mut w, d) = creature_in_explore();
        set_visibility_immediate(&mut w, d, false);
        assert!(controller_drawn(&w, d), "drawn: SetVisible has not hidden it");
        w.destroy(d);
        assert!(!controller_drawn(&w, d));
    }

    /// `CCObject::SetVisible` (0x0069A950): an object shown whose area is found and which no conversation or cutscene holds has
    /// its effects applied again (CALL at 0x0069AA02); a hide, a show of an object as it is, and one the dialogue holds ask nothing.
    #[test]
    fn showing_an_object_asks_for_its_effects_to_be_applied_again_unless_the_dialogue_holds_it() {
        let mut w = World::default();
        let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(w.effects_requests.is_empty(), "a hide applies nothing");
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(w.effects_requests, [(c, HolderEffects::Apply)]);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(
            w.effects_requests,
            [(c, HolderEffects::Apply)],
            "already shown: the early return at 0x0069A95F"
        );
        w.effects_requests.clear();
        set_visible(&mut w, c, false, 0.0, 0.0);
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Cutscene);
        w.scene_bound.insert(c);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(
            w.effects_requests.is_empty(),
            "IsObjectInDialogOrCutscene (0x005D5600) skips the apply"
        );
    }

    /// A creature far from the camera is out of the scene (so it plays no animation and raises no event) once its half-second
    /// fade is over, nearer or fighting a party member under 60 m it stays in, and the show distance follows the graphics detail
    /// (`LodManager::PutInBand` 0x006184E0, `SetGraphicsDetailLevel` 0x00458EB0).
    #[test]
    fn a_creature_far_from_the_camera_fades_out_of_the_scene_unless_fighting_the_party() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert!(in_scene(&w, c));
        // The detail picks the distance: 40 m is shown at the top level and not at the lowest.
        w.interface.creature_show_distance = creature_show_distance(3);
        assert!(shown_at(&w, c, 40.0));
        w.interface.creature_show_distance = creature_show_distance(0);
        assert!(!shown_at(&w, c, 40.0));
        // Hidden, it is still in the scene while it fades, and out after the half second; the time out is counted.
        set_visible(&mut w, c, false, 0.0, 0.0);
        tick_scene(&mut w, 0.3, 0.3);
        assert!(in_scene(&w, c));
        tick_scene(&mut w, 0.3, 0.3);
        assert!(!in_scene(&w, c));
        tick_scene(&mut w, 1.0, 1.0);
        assert!((away(&w, c) - 1.1).abs() < 1e-4, "{}", away(&w, c));
        // Shown again it is back in the scene at once.
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(in_scene(&w, c));
        // Under 60 m and fighting a party member, it is shown at any detail; with no target, not.
        w.get_mut(c).unwrap().creature.combat.set_attack_target(Some(hero));
        assert!(shown_at(&w, c, 59.0) && !shown_at(&w, c, 61.0));
        w.get_mut(c).unwrap().creature.combat.set_attack_target(None);
        assert!(!shown_at(&w, c, 59.0));
        // One bound to the conversation running is the pass's to leave as it was; not while its conversation is being
        // deleted (`Conversation::HasParticipant` answers false then).
        w.scene_bound.insert(c);
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Dialog);
        assert!(w.object_in_dialog_or_cutscene(c));
        w.conversation_ending = true;
        assert!(!w.object_in_dialog_or_cutscene(c));
    }

    /// SetGraphicsDetailLevel 0x00458EB0: `g_creatureShowDistance` (0x00BFD440) is 30 m at level 0, 35 at 1, 60 at 3 and
    /// 50 at the rest, and `LodManager::PutInBand` (0x006184E0) shows a creature nearer than it, whatever level it holds now.
    #[test]
    fn set_graphics_detail_level_0x00458eb0_sets_the_creature_show_distance_by_the_level() {
        // 0x00458FC0, 0x00458F81, 0x00458F54 and 0x00458F20: the distance stored at 0x00459042.
        assert_eq!(creature_show_distance(0), 30.0);
        assert_eq!(creature_show_distance(1), 35.0);
        assert_eq!(creature_show_distance(2), 50.0);
        assert_eq!(creature_show_distance(3), 60.0);
        // A level changed in play: a creature at 40 m is shown at 3 and not once the distance is level 1's.
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert_eq!(w.interface.creature_show_distance, creature_show_distance(3));
        assert!(shown_at(&w, c, 40.0));
        w.interface.creature_show_distance = creature_show_distance(1);
        assert!(!shown_at(&w, c, 40.0) && shown_at(&w, c, 34.0));
    }

    /// A far fight between two creatures of no party is not kept animated: the show distance's exception is for a
    /// creature whose attack target is in the active party (`LodManager::PutInBand` 0x006184E0 at 0x0061862D: `IsInParty`
    /// of the combat data's target, 0x00631830), so out of the camera's show distance such a pair is out of the scene, and
    /// with it every swing's impact event (`CCCreature::OnAnimationEvent` 0x006C0BF0 is the only way a blow is raised,
    /// `OnAnimEventAttackImpact` -> 0x006A6230 -> 0x006A6080).
    #[test]
    fn a_far_fight_between_creatures_of_no_party_is_out_of_the_scene() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", here, Vec3::ZERO);
        w.interface.creature_show_distance = creature_show_distance(0);
        w.get_mut(a).unwrap().creature.combat.set_attack_target(Some(b));
        w.get_mut(b).unwrap().creature.combat.set_attack_target(Some(a));
        assert!(!shown_at(&w, a, 40.0) && !shown_at(&w, b, 40.0));
        // The same distance against the party keeps it in.
        w.get_mut(a).unwrap().creature.combat.set_attack_target(Some(hero));
        assert!(shown_at(&w, a, 40.0));
        // Hidden, it is out of the scene once the fade is over and counts the time away.
        let shown = shown_at(&w, b, 40.0);
        set_visible(&mut w, b, shown, 0.0, 0.0);
        tick_scene(&mut w, 0.6, 0.6);
        assert!(!in_scene(&w, b) && away(&w, b) > 0.0);
    }

    /// `UpdateFade` (0x00695A90) runs its branches past the state test whatever the frame's whole milliseconds
    /// (0x00695B45): a hidden object whose alpha has reached its target settles (the state set, slot 0x108 called) on a
    /// frame of no millisecond, the alpha moving by nothing.
    #[test]
    fn update_fade_0x00695a90_settles_on_a_frame_of_no_millisecond() {
        let mut w = World::default();
        w.enter_mode(crate::gui::GameMode::Explore);
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        set_visibility_immediate(&mut w, p, true);
        set_visible(&mut w, p, true, 0.0, 0.0);
        set_visible(&mut w, p, false, 0.0, 0.0);
        /// Fixture: a frame longer than the fade's half second.
        const PAST_THE_FADE: f32 = 0.6;
        // A frame past the fade: the alpha is at its target, the settle (UnregisterObject) still to come.
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        let scene = |w: &World| w.get(p).unwrap().scene;
        assert!(scene(&w).alpha == 0.0 && !scene(&w).settled);
        tick_scene(&mut w, 0.0, 0.0);
        assert!(scene(&w).settled, "a zero-ms frame settles it");
    }

    /// A world in a fading mode with `n` placeables, each shown and on `ClientAIMaster`'s list, for the flush's tests.
    fn listed_placeables(n: usize) -> (World, Vec<u32>) {
        let mut w = World::default();
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Explore);
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let ids: Vec<u32> = (0..n)
            .map(|i| {
                let p = w.add(ObjectType::Placeable, &format!("p{i}"), "", here, Vec3::ZERO);
                set_visibility_immediate(&mut w, p, true);
                set_visible(&mut w, p, true, 0.0, 0.0);
                p
            })
            .collect();
        for &p in &ids {
            assert!(w.visible_order().contains(&p), "fixture: listed");
        }
        (w, ids)
    }

    /// A frame longer than the fade's half second (`UpdateFade` 0x00695A90, 500 ms): a hidden placeable ends its fade in it.
    const PAST_THE_FADE: f32 = 0.6;

    /// `ClientAIMaster::AddObject` (0x00649BE0) appends the shown object's id at the list's end (push_back at 0x00649C10),
    /// after those already on it.
    #[test]
    fn add_object_0x00649be0_appends_at_the_end() {
        let (mut w, ids) = listed_placeables(2);
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        set_visibility_immediate(&mut w, p, true);
        set_visible(&mut w, p, true, 0.0, 0.0);
        let order = w.visible_order();
        assert_eq!(order.last(), Some(&p));
        let at = |o: u32| order.iter().position(|&v| v == o);
        assert!(at(ids[0]) < at(ids[1]) && at(ids[1]) < at(p));
    }

    /// `SetVisible` (0x0069A950) calls `AddObject` only while the registered byte (+0x431) is clear (0x0069A991): an object
    /// shown again while listed is not appended a second time, and keeps its place.
    #[test]
    fn add_object_0x00649be0_lists_an_object_once() {
        let (mut w, ids) = listed_placeables(2);
        let before = w.visible_order().to_vec();
        for _ in 0..3 {
            set_visible(&mut w, ids[0], true, 0.0, 0.0);
        }
        assert_eq!(w.visible_order(), before.as_slice());
        assert_eq!(w.visible_order().iter().filter(|&&v| v == ids[0]).count(), 1);
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80): an object whose fade-out ends in the client pass
    /// (`UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30, held while +0x5C is set) is off the id list once the pass
    /// is over (the flush's `ListRemoveValue` 0x00745230, CALL at 0x00649CBB).
    #[test]
    fn flush_deferred_removals_0x00649c80_takes_the_faded_object_off_the_list() {
        let (mut w, ids) = listed_placeables(1);
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        assert!(w.visible_order().contains(&ids[0]), "still fading: still listed");
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        assert!(!w.visible_order().contains(&ids[0]));
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) removes the held ids by value (`ListRemoveValue` 0x00745230):
    /// the objects still listed keep their places in registration order.
    #[test]
    fn flush_deferred_removals_0x00649c80_keeps_the_rest_of_the_list_in_order() {
        let (mut w, ids) = listed_placeables(3);
        let before = w.visible_order().to_vec();
        set_visible(&mut w, ids[1], false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        let expected: Vec<u32> = before.into_iter().filter(|&v| v != ids[1]).collect();
        assert_eq!(w.visible_order(), expected.as_slice());
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) runs over every held id (EDI from 0 to the vector's count,
    /// 0x00649C9C-0x00649CA1, stepping at 0x00649CC0): several objects faded out in one pass all leave the list.
    #[test]
    fn flush_deferred_removals_0x00649c80_removes_every_object_held_in_a_pass() {
        let (mut w, ids) = listed_placeables(4);
        for &p in &ids[..3] {
            set_visible(&mut w, p, false, 0.0, 0.0);
        }
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        for &p in &ids[..3] {
            assert!(!w.visible_order().contains(&p), "{p} off");
        }
        assert!(w.visible_order().contains(&ids[3]), "the one not hidden stays");
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) empties the held removals after it (FUN_005198d0(0),
    /// CALL at 0x00649CDB): an object faded out and then shown again is put back on the list once, at its end, and later
    /// passes do not take it off again.
    #[test]
    fn flush_deferred_removals_0x00649c80_holds_nothing_for_a_later_pass() {
        let (mut w, ids) = listed_placeables(2);
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        assert!(!w.visible_order().contains(&ids[0]));
        set_visible(&mut w, ids[0], true, 0.0, 0.0);
        for _ in 0..3 {
            tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        }
        let order = w.visible_order();
        assert_eq!(order.iter().filter(|&&v| v == ids[0]).count(), 1, "listed once");
        assert_eq!(
            order.last(),
            Some(&ids[0]),
            "appended at the end (AddObject 0x00649BE0)"
        );
        assert!(order.contains(&ids[1]));
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) with nothing held (+0x20 null, `JZ` at 0x00649C95, or no element)
    /// changes nothing on the list: a pass with no fade ending keeps it as it was.
    #[test]
    fn flush_deferred_removals_0x00649c80_with_nothing_held_changes_nothing() {
        let (mut w, _) = listed_placeables(3);
        let before = w.visible_order().to_vec();
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert_eq!(w.visible_order(), before.as_slice());
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) outside the client pass (+0x5C clear, `JZ` at 0x00649C47) takes the
    /// id off the list at once (`ListRemoveValue` 0x00745230, CALL at 0x00649C66): `SetVisible(0)` in a mode that does not
    /// fade unregisters the object in the call (0x0069AA42), with no frame passing.
    #[test]
    fn unregister_object_0x00649c30_outside_the_pass_removes_at_once() {
        let (mut w, ids) = listed_placeables(2);
        w.enter_mode(crate::gui::GameMode::Gui);
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        assert!(!w.visible_order().contains(&ids[0]));
        assert!(!client_listed(&w, ids[0]));
        assert!(w.visible_order().contains(&ids[1]));
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) removes by value (`ListRemoveValue` 0x00745230 -> 0x00744D50): the
    /// ids before and after the one taken off keep their order.
    #[test]
    fn unregister_object_0x00649c30_keeps_the_rest_in_order() {
        let (mut w, ids) = listed_placeables(3);
        w.enter_mode(crate::gui::GameMode::Gui);
        let before = w.visible_order().to_vec();
        set_visible(&mut w, ids[1], false, 0.0, 0.0);
        let expected: Vec<u32> = before.into_iter().filter(|&v| v != ids[1]).collect();
        assert_eq!(w.visible_order(), expected.as_slice());
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) of an id not on the list (`ListRemoveValue` 0x00745230 finds
    /// nothing to remove) leaves the list as it was: an object already unregistered by a hide, then destroyed
    /// (`~CCObject` 0x0069A140 unregisters it again), changes nothing for the others.
    #[test]
    fn unregister_object_0x00649c30_of_an_unlisted_id_changes_nothing() {
        let (mut w, ids) = listed_placeables(3);
        w.enter_mode(crate::gui::GameMode::Gui);
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        let before = w.visible_order().to_vec();
        w.destroy(ids[0]);
        assert_eq!(w.visible_order(), before.as_slice());
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) of a listed object that is destroyed (`~CCObject` 0x0069A140)
    /// takes it off the list, the rest kept in order.
    #[test]
    fn unregister_object_0x00649c30_from_the_destructor_removes_the_object() {
        let (mut w, ids) = listed_placeables(3);
        w.destroy(ids[1]);
        let order: Vec<u32> = w.visible_order().iter().copied().filter(|v| ids.contains(v)).collect();
        assert_eq!(order, [ids[0], ids[2]]);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240): the delta's seconds times the double 1000.0 (0x00AEBC00), truncated
    /// to whole milliseconds (`_ftol2_sse` 0x008E34F0).
    #[test]
    fn get_delta_milliseconds_0x004cb240_truncates_to_whole_milliseconds() {
        assert_eq!(get_delta_milliseconds(0.0169), 16);
        assert_eq!(get_delta_milliseconds(0.25), 250);
        assert_eq!(get_delta_milliseconds(1.9999), 1999);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240) multiplies the float by the double 1000.0 on the x87 stack (`FLD float`,
    /// `FMUL double`, 0x004CB240-0x004CB243), the product not rounded to a float: the largest float below each whole
    /// millisecond's seconds is the millisecond before, even where its product rounded to a float would be the millisecond.
    #[test]
    fn get_delta_milliseconds_0x004cb240_takes_the_product_unrounded() {
        let mut rounds_up_as_a_float = 0;
        for ms in 1..200 {
            // The largest float whose exact product is below `ms`.
            let mut x = (f64::from(ms) / MS_PER_SECOND) as f32;
            while f64::from(x) * MS_PER_SECOND >= f64::from(ms) {
                x = f32::from_bits(x.to_bits() - 1);
            }
            assert_eq!(get_delta_milliseconds(x), ms - 1, "{x:e}");
            if x * MS_PER_SECOND as f32 >= ms as f32 {
                rounds_up_as_a_float += 1;
            }
        }
        // The fixture holds deltas a float product would round up to the next millisecond.
        assert!(rounds_up_as_a_float > 0);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240) truncates toward zero (`_ftol2_sse` 0x008E34F0): a negative delta's
    /// milliseconds are rounded up, not down.
    #[test]
    fn get_delta_milliseconds_0x004cb240_truncates_toward_zero() {
        assert_eq!(get_delta_milliseconds(-0.0015), -1);
        assert_eq!(get_delta_milliseconds(-0.0009), 0);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240) of no delta is no millisecond.
    #[test]
    fn get_delta_milliseconds_0x004cb240_of_no_delta_is_zero() {
        assert_eq!(get_delta_milliseconds(0.0), 0);
    }

    /// `UpdateFade` (0x00695A90) moves the alpha by the render timer's whole milliseconds (`GetDeltaMilliseconds`
    /// 0x004CB240, CALL at 0x00695AC2) over 500 (0x00695B8B-0x00695BAC): a frame of 16.9 ms fades a hidden object by 16/500.
    #[test]
    fn update_fade_0x00695a90_moves_by_the_frames_whole_milliseconds() {
        let mut w = World::default();
        w.enter_mode(crate::gui::GameMode::Explore);
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        set_visibility_immediate(&mut w, p, true);
        set_visible(&mut w, p, true, 0.0, 0.0);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.0169, 0.0169);
        let alpha = w.get(p).unwrap().scene.alpha;
        assert!((alpha - (1.0 - 16.0 / 500.0)).abs() < 1e-6, "{alpha}");
    }

    /// A world in explore (where a hide fades, `SetVisible` 0x0069A950) with one placeable shown and whole.
    fn fading_world() -> (World, u32) {
        let mut w = World::default();
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Explore);
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        (w, p)
    }

    /// `GetAppliedFade` (0x00695140) answers the fade as it stands (`FLD [ECX + 0x194]`, `RET`): 1 shown and whole, the
    /// value partway mid-fade with no rounding, 0 faded out; the alpha effects' scale (+0x198) is not in it.
    #[test]
    fn get_applied_fade_0x00695140_answers_the_fade_as_it_stands() {
        let (mut w, p) = fading_world();
        assert_eq!(scene_alpha(&w, p), 1.0);
        w.get_mut(p).unwrap().fade_scale = 0.5;
        assert_eq!(scene_alpha(&w, p), 1.0, "the scale is not in the fade");
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.1, 0.1);
        let partway = scene_alpha(&w, p);
        assert!((partway - (1.0 - 100.0 / 500.0)).abs() < 1e-6, "{partway}");
        tick_scene(&mut w, 1.0, 1.0);
        assert_eq!(scene_alpha(&w, p), 0.0);
    }

    /// `GetAppliedFade` (0x00695140) is a read alone (one `FLD` and a `RET`): asked twice it answers the same, and the
    /// fade's state, target and listing stand as they were.
    #[test]
    fn get_applied_fade_0x00695140_changes_nothing() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.1, 0.1);
        let before = w.get(p).unwrap().scene;
        let (target, listed) = (get_fade_target_alpha(&w, p), client_listed(&w, p));
        let first = scene_alpha(&w, p);
        assert_eq!(scene_alpha(&w, p), first);
        assert_eq!(w.get(p).unwrap().scene, before);
        assert_eq!(get_fade_target_alpha(&w, p), target);
        assert_eq!(client_listed(&w, p), listed);
    }

    /// `UpdateFade` (0x00695A90) steps from what `GetAppliedFade` answers (CALL 0x00695AA9): a hide's next step takes its
    /// milliseconds over 500 off that value (0x00695B8B-0x00695BAC), and a show partway through adds them to it
    /// (0x00695AFD-0x00695B1C), not to 0 or 1.
    #[test]
    fn update_fade_0x00695a90_steps_from_the_applied_fade() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.1, 0.1);
        let from = scene_alpha(&w, p);
        tick_scene(&mut w, 0.1, 0.1);
        let down = scene_alpha(&w, p);
        assert!((down - (from - 100.0 / 500.0)).abs() < 1e-6, "{from} then {down}");
        set_visible(&mut w, p, true, 0.05, 0.05);
        let up = scene_alpha(&w, p);
        assert!((up - (down + 50.0 / 500.0)).abs() < 1e-6, "{down} then {up}");
    }

    /// A delta of seconds that `GetDeltaMilliseconds` (0x004CB240) reads as `ms` whole milliseconds: half a millisecond
    /// over, so the float's rounding cannot take it below.
    fn frame_of(ms: u32) -> f32 {
        ((f64::from(ms) + 0.5) / MS_PER_SECOND) as f32
    }

    /// `UpdateFade` (0x00695A90) does nothing to an object whose fade has settled (the state +0x18C equal to the target
    /// +0x18D, `JZ` at 0x00695AA2): one faded out stays at 0 and unlisted, one shown and whole stays at 1.
    #[test]
    fn update_fade_0x00695a90_leaves_a_settled_fade_alone() {
        let (mut w, p) = fading_world();
        let here = w.get(w.hero()).unwrap().area;
        let q = w.add(ObjectType::Placeable, "q", "", here, Vec3::ZERO);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert!(!client_listed(&w, p), "fixture: the hide's fade has ended");
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), 0.0);
        assert!(!client_listed(&w, p) && !in_scene(&w, p));
        assert_eq!(scene_alpha(&w, q), 1.0, "shown and whole: unchanged");
        assert!(client_listed(&w, q));
    }

    /// `UpdateFade` (0x00695A90) on an object asked shown whose alpha is below the target adds the frame's whole
    /// milliseconds over 500 ([`FADE_MILLISECONDS`], 0x00695AFD-0x00695B1C), in double precision and rounded to a float once
    /// (`FSTP float` at 0x00695BAE): 0.6 goes to 0.8 in a 100 ms frame.
    #[test]
    fn update_fade_0x00695a90_shown_below_the_target_steps_up() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(200), frame_of(200));
        let from = scene_alpha(&w, p);
        set_visible(&mut w, p, true, 0.0, 0.0);
        assert_eq!(scene_alpha(&w, p), from, "a frame of no millisecond moves nothing");
        tick_scene(&mut w, frame_of(100), frame_of(100));
        let expected = (f64::from(from) + 100.0 / FADE_MILLISECONDS) as f32;
        assert_eq!(scene_alpha(&w, p), expected);
    }

    /// `UpdateFade` (0x00695A90) on an object asked shown whose alpha is at or above the target sets the alpha to the target
    /// (0x00695AEA-0x00695AF1): a shown object at 1 stays at 1 frame after frame, never stepping past it.
    #[test]
    fn update_fade_0x00695a90_shown_at_the_target_takes_the_target() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        set_visible(&mut w, p, true, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), 1.0);
        for _ in 0..3 {
            tick_scene(&mut w, frame_of(100), frame_of(100));
            assert_eq!(scene_alpha(&w, p), get_fade_target_alpha(&w, p));
            assert_eq!(scene_alpha(&w, p), 1.0);
        }
        assert!(client_listed(&w, p) && in_scene(&w, p));
    }

    /// `UpdateFade` (0x00695A90) on an object asked hidden whose alpha is above the target takes the frame's whole
    /// milliseconds over 500 off it (0x00695B89-0x00695BAC): 1 goes to 0.8 in a 100 ms frame, and the object is still on the
    /// client list and in the scene.
    #[test]
    fn update_fade_0x00695a90_hidden_above_the_target_steps_down_and_stays_listed() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), (1.0 - 100.0 / FADE_MILLISECONDS) as f32);
        assert!(client_listed(&w, p) && in_scene(&w, p));
        assert!(w.visible_order().contains(&p));
    }

    /// `UpdateFade` (0x00695A90) rounds each step to a float once, from the double sum (0x00695B8B-0x00695BAE): every
    /// millisecond count from 0.8 gives the double difference rounded, not a sum of floats.
    #[test]
    fn update_fade_0x00695a90_rounds_the_double_step_once() {
        for ms in 1..=300 {
            let (mut w, p) = fading_world();
            set_visible(&mut w, p, false, 0.0, 0.0);
            tick_scene(&mut w, frame_of(100), frame_of(100));
            let from = scene_alpha(&w, p);
            tick_scene(&mut w, frame_of(ms), frame_of(ms));
            let expected = (f64::from(from) - f64::from(ms) / FADE_MILLISECONDS) as f32;
            assert_eq!(scene_alpha(&w, p), expected.max(0.0), "{ms} ms");
        }
    }

    /// `UpdateFade` (0x00695A90) on an object asked hidden whose alpha is not above the target sets it to the target, and
    /// the object is taken off the client list (`UnregisterObject` 0x00649C30, 0x00695B52-0x00695B74) and out of the scene
    /// (slot 0x108, 0x00695B85), by the update after the step that brought the alpha to 0.
    #[test]
    fn update_fade_0x00695a90_hidden_at_the_target_ends_the_fade() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        assert_eq!(scene_alpha(&w, p), 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), get_fade_target_alpha(&w, p));
        assert!(!client_listed(&w, p) && !in_scene(&w, p));
        assert!(!w.visible_order().contains(&p));
    }

    /// `UpdateFade` (0x00695A90) holds the alpha to 0..1 whatever the branch (0x00695BB2-0x00695BD7): a show step past 1
    /// gives 1, a hide step past 0 gives 0.
    #[test]
    fn update_fade_0x00695a90_holds_the_alpha_to_zero_and_one() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        set_visible(&mut w, p, true, 0.0, 0.0);
        tick_scene(&mut w, frame_of(300), frame_of(300));
        assert_eq!(scene_alpha(&w, p), 1.0, "0.8 + 0.6 held to 1");
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(450), frame_of(450));
        assert!(scene_alpha(&w, p) > 0.0);
        tick_scene(&mut w, frame_of(200), frame_of(200));
        assert_eq!(scene_alpha(&w, p), 0.0, "0.1 - 0.4 held to 0");
    }

    /// `SetVisibilityTarget` (0x00695C00) of hidden on a shown object writes the target (+0x18D, 0x00695C11): the next fade
    /// step (`UpdateFade` 0x00695A90) takes the frame's milliseconds over 500 off its alpha, not all of it at once.
    #[test]
    fn set_visibility_target_0x00695c00_hidden_fades_a_shown_object_out() {
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), (1.0 - 100.0 / FADE_MILLISECONDS) as f32);
        assert!(in_scene(&w, p) && client_listed(&w, p), "still fading");
    }

    /// `SetVisibilityTarget` (0x00695C00) of shown on a hidden object, faded out or fading, turns the fade: the following
    /// steps raise the alpha toward 1 from where it stood (`UpdateFade` 0x00695AFD-0x00695B1C).
    #[test]
    fn set_visibility_target_0x00695c00_shown_fades_a_hidden_object_in() {
        // Faded out and settled.
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert!(w.get(p).unwrap().scene.settled, "fixture: faded out");
        set_visibility_target(&mut w, p, true);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), (100.0 / FADE_MILLISECONDS) as f32);
        // Partway through a fade out.
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        let from = scene_alpha(&w, p);
        set_visibility_target(&mut w, p, true);
        tick_scene(&mut w, frame_of(50), frame_of(50));
        assert_eq!(scene_alpha(&w, p), (f64::from(from) + 50.0 / FADE_MILLISECONDS) as f32);
    }

    /// `SetVisibilityTarget` (0x00695C00) writes only the target byte (0x00695C11): the alpha is not moved in the call,
    /// either way.
    #[test]
    fn set_visibility_target_0x00695c00_moves_no_alpha_in_the_call() {
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        assert_eq!(scene_alpha(&w, p), 1.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        let partway = scene_alpha(&w, p);
        set_visibility_target(&mut w, p, true);
        assert_eq!(scene_alpha(&w, p), partway);
        set_visibility_target(&mut w, p, false);
        assert_eq!(scene_alpha(&w, p), partway);
    }

    /// `SetVisibilityTarget` (0x00695C00) of the target already held writes the same byte: nothing changes. A settled fade
    /// stays as it was (`UpdateFade` 0x00695A90 returns at 0x00695AA2 with state and target equal), and a shown creature's
    /// stored fade is not reset (no `SetFade` 0x00695060 runs).
    #[test]
    fn set_visibility_target_0x00695c00_the_same_target_changes_nothing() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        let before = w.get(p).unwrap().scene;
        assert!(before.settled, "fixture: faded out");
        set_visibility_target(&mut w, p, false);
        assert_eq!(w.get(p).unwrap().scene, before);
        assert!(!client_listed(&w, p));
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.decay.fade = Some(0.5);
        set_visibility_target(&mut w, c, true);
        assert_eq!(crate::game::combat::decay::corpse_fade(&w, c), Some(0.5));
        assert_eq!(scene_alpha(&w, c), 1.0);
    }

    /// `SetVisibilityImmediate` (0x00695C20) of shown puts a faded-out object at alpha 1 in the call (`GetFadeTargetAlpha`
    /// then `SetFade`, 0x00695C51-0x00695C6E), with no fade.
    #[test]
    fn set_visibility_immediate_0x00695c20_shows_at_once() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert_eq!(scene_alpha(&w, p), 0.0, "fixture: faded out");
        set_visibility_immediate(&mut w, p, true);
        assert_eq!(scene_alpha(&w, p), 1.0);
        assert!(in_scene(&w, p));
    }

    /// `SetVisibilityImmediate` (0x00695C20) of hidden puts a placeable, and a creature while someone is controlled, at
    /// alpha 0 in the call, the fade settled (state and target both 0).
    #[test]
    fn set_visibility_immediate_0x00695c20_hides_at_once() {
        let (mut w, p) = fading_world();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert!(w.get(controlled(&w)).is_some(), "fixture: someone controlled");
        for o in [p, c] {
            set_visibility_immediate(&mut w, o, false);
            assert_eq!(scene_alpha(&w, o), 0.0);
            assert!(w.get(o).unwrap().scene.settled);
            assert!(!in_scene(&w, o));
        }
    }

    /// `SetVisibilityImmediate` (0x00695C20) writes the target with the state (0x00695C3A-0x00695C4A): the fade steps after
    /// it hold the alpha where it was put, whatever target was held before, a hidden object at 0 and a shown one at 1.
    #[test]
    fn set_visibility_immediate_0x00695c20_writes_the_target_too() {
        // Shown, its target shown: hidden at once, it stays at 0.
        let (mut w, p) = fading_world();
        set_visibility_immediate(&mut w, p, false);
        assert_eq!(get_fade_target_alpha(&w, p), 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), 0.0);
        // Its target hidden, partway through the fade: shown at once, it stays at 1.
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        set_visibility_immediate(&mut w, p, true);
        assert_eq!(get_fade_target_alpha(&w, p), 1.0);
        for _ in 0..3 {
            tick_scene(&mut w, frame_of(100), frame_of(100));
            assert_eq!(scene_alpha(&w, p), 1.0);
        }
        assert!(in_scene(&w, p) && client_listed(&w, p));
    }

    /// `SetVisibilityImmediate` (0x00695C20) of shown stores the whole alpha as the object's fade (`SetFade` 0x00695060, CALL
    /// at 0x00695C6E): a creature whose corpse fade ended at 0 is drawn whole again.
    #[test]
    fn set_visibility_immediate_0x00695c20_a_show_stores_the_whole_alpha() {
        let (mut w, _) = fading_world();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.decay.fade = Some(0.0);
        set_visibility_immediate(&mut w, c, true);
        assert_eq!(crate::game::combat::decay::corpse_fade(&w, c), None, "drawn whole");
        assert_eq!(scene_alpha(&w, c), 1.0);
    }

    /// `CameraRig::GetObjectFade` (0x006C2550) answers 1 for an id with no object (`FLD1` at 0x006C2555, the `JZ` at
    /// 0x006C2568 passing over the `GetAppliedFade` call).
    #[test]
    fn get_object_fade_0x006c2550_is_one_for_no_object() {
        let (w, _) = fading_world();
        assert_eq!(scene_alpha(&w, OBJECT_INVALID), 1.0);
    }

    /// `SetVisibilityImmediate` (0x00695C20) hands `SetFade` (0x00695060, CALL 0x00695C6E) the alpha `GetFadeTargetAlpha`
    /// answered (CALL 0x00695C53), not its argument: a creature hidden while nobody is controlled is handed 1 (`FLD1` at
    /// 0x00695A7D), so its corpse fade that ended at 0 is whole again; hidden while someone is controlled it is handed 0, and
    /// the corpse's own fade is left as it was.
    #[test]
    fn set_visibility_immediate_0x00695c20_the_stored_fade_follows_the_alpha() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.decay.fade = Some(0.0);
        assert!(w.get(controlled(&w)).is_some(), "fixture: someone controlled");
        set_visibility_immediate(&mut w, c, false);
        assert_eq!(scene_alpha(&w, c), 0.0);
        assert_eq!(
            crate::game::combat::decay::corpse_fade(&w, c),
            Some(0.0),
            "a hide at 0 writes no fade of the corpse's"
        );
        w.party_state.selection.put(&[]);
        set_visibility_immediate(&mut w, c, false);
        assert_eq!(scene_alpha(&w, c), 1.0, "a creature, nobody controlled");
        assert_eq!(
            crate::game::combat::decay::corpse_fade(&w, c),
            None,
            "SetFade(1.0): drawn whole"
        );
    }

    /// An object hidden fades down to nothing, except a creature hidden while nobody is controlled, which `UpdateFade`'s target
    /// (`GetFadeTargetAlpha` 0x00695A60) keeps wholly there: its fade ends at once at 1, unlisted from the AI master, still
    /// drawn. Any other object's target is 0 whoever is controlled.
    #[test]
    fn a_creature_hidden_with_nobody_controlled_is_not_faded_out() {
        let mut w = World::default();
        w.enter_mode(crate::gui::GameMode::Explore);
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        assert_eq!(get_fade_target_alpha(&w, a), 1.0);
        set_visible(&mut w, a, false, 0.0, 0.0);
        assert_eq!(
            get_fade_target_alpha(&w, a),
            0.0,
            "controlled: a hidden creature goes to nothing"
        );
        tick_scene(&mut w, 0.6, 0.6);
        assert!(!in_scene(&w, a));
        w.party_state.selection.put(&[]);
        assert_eq!(get_fade_target_alpha(&w, a), 1.0);
        let b = w.add(ObjectType::Creature, "b", "", here, Vec3::ZERO);
        set_visible(&mut w, b, false, 0.0, 0.0);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.6, 0.6);
        assert_eq!(scene_alpha(&w, b), 1.0, "nobody controlled: the creature stays there");
        assert!(!w.visible_order().contains(&b), "but is off the AI master's list");
        assert!(!in_scene(&w, p), "a placeable's target is 0 whoever is controlled");
    }

    /// A deactivated object leaves the scene through the same fade as the pass's hides, and is drawn until it has; one
    /// loaded inactive was never drawn; an activation hands the object back to the band pass, which it asks for at once
    /// (`CCObject::SetActive` 0x00698CD0: `SetVisible(0)`, and for a scene-controlled object not bound to a conversation no
    /// `SetVisible(1)` but the pass's timer set to -1).
    #[test]
    fn a_deactivated_object_fades_out_and_an_activation_asks_the_band_pass() {
        let mut w = World::default();
        let hero = w.hero();
        // The hero's join asked the pass (`CCParty::Add` 0x00637786); the first frame takes that.
        w.band_pass_due = false;
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        assert!(drawn(&w, p));
        w.set_active(p, false);
        tick_scene(&mut w, 0.3, 0.3);
        assert!(drawn(&w, p), "still fading out");
        tick_scene(&mut w, 0.3, 0.3);
        assert!(!drawn(&w, p));
        assert!(!w.band_pass_due);
        w.set_active(p, true);
        assert!(w.band_pass_due, "the pass is asked for");
        assert!(!drawn(&w, p), "an activation does not show it: the pass does");
        // Loaded inactive, it is never drawn, and activated it waits for the pass the same way.
        let q = w.add(ObjectType::Placeable, "q", "", here, Vec3::ZERO);
        w.get_mut(q).unwrap().set_loaded_active(false);
        assert!(!drawn(&w, q));
    }

    /// A placeable is shown by one distance whatever the graphics detail, 60 m, with no exception for what the party is
    /// fighting, and one beyond it fades out of the scene as a creature does (`LodManager::PutInBand` 0x006184E0 with
    /// `g_objectShowDistance` 0x00BFD444, then the same `CCObject::SetVisible` 0x0069A950).
    #[test]
    fn a_placeable_beyond_sixty_metres_fades_out_of_the_scene() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        assert!(in_scene(&w, p));
        for detail in 0..=3 {
            w.interface.creature_show_distance = creature_show_distance(detail);
            assert!(shown_at(&w, p, 59.0) && !shown_at(&w, p, 61.0), "detail {detail}");
        }
        let shown = shown_at(&w, p, 61.0);
        set_visible(&mut w, p, shown, 0.016, 0.016);
        assert!(in_scene(&w, p) && scene_alpha(&w, p) < 1.0, "it fades, not vanishes");
        tick_scene(&mut w, 0.6, 0.6);
        assert!(!in_scene(&w, p));
        // Back inside 60 m it is in the scene again at once.
        let shown = shown_at(&w, p, 10.0);
        set_visible(&mut w, p, shown, 0.016, 0.016);
        assert!(in_scene(&w, p));
    }

    /// A fade runs on the render clock and is not held by a pause (`ClientAIMaster::Update` 0x0064A2D0 and its paused branch
    /// 0x0064A100 both run `UpdateFade`, whose dt is the wall-clock timer's), while the time spent out of the scene, which the
    /// events' postponement is counted in, is game time and a pause spends none.
    #[test]
    fn a_fade_goes_on_in_a_pause_and_a_pause_spends_no_game_time_away() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.set_paused(true);
        set_visible(&mut w, c, false, 0.0, 0.0);
        tick_scene(&mut w, 0.3, 0.0);
        tick_scene(&mut w, 0.3, 0.0);
        assert!(!in_scene(&w, c), "the fade ended in a pause");
        tick_scene(&mut w, 1.0, 0.0);
        assert_eq!(away(&w, c), 0.0);
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) takes its paused branch while the exo app's byte +0x100 is set (0x0064A2FC, to
    /// `UpdateObjectsPaused` 0x0064A100, which runs no slot 0x160): no listed object's client update runs in a pause, and every
    /// one runs again once the game goes on.
    #[test]
    fn client_update_0x0064a2d0_runs_no_client_update_while_paused() {
        let mut w = World::default();
        w.enter_mode(crate::gui::GameMode::Explore);
        assert!(!w.client_update_held());
        w.set_paused(true);
        assert!(w.client_update_held(), "paused: the paused branch, no slot 0x160");
        w.set_paused(false);
        assert!(!w.client_update_held());
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) walks its whole id list (+0x10), unfiltered by kind (0x0064A440-0x0064A475): a
    /// creature and a placeable alike, in the order they were put on it. One whose fade-out has ended is off the list and gets
    /// no client update; one still fading out stays on it.
    #[test]
    fn client_update_0x0064a2d0_lists_every_shown_object_whatever_its_kind_until_it_has_faded_out() {
        let mut w = World::default();
        w.enter_mode(crate::gui::GameMode::Explore);
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let d = w.add(ObjectType::Creature, "d", "", here, Vec3::ZERO);
        assert!(client_listed(&w, c) && client_listed(&w, p) && client_listed(&w, d));
        let order = |w: &World| {
            w.visible_order()
                .iter()
                .copied()
                .filter(|x| [c, p, d].contains(x))
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&w), [c, p, d]);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.2, 0.2);
        assert!(client_listed(&w, p), "still fading out: still listed");
        tick_scene(&mut w, 0.4, 0.4);
        assert!(!client_listed(&w, p), "faded out: off the list");
        assert_eq!(order(&w), [c, d]);
    }

    /// The objects whose fade-out ends in the loop are unregistered after it (+0x5C set at 0x0064A41F, so `UnregisterObject`
    /// 0x00649C30 defers them; `FlushDeferredRemovals` 0x00649C80 at 0x0064A47D): the walk is not disturbed, so the first and
    /// the last of the list both end their fade in the same frame and the one between them keeps its place.
    #[test]
    fn client_update_0x0064a2d0_visits_every_listed_object_though_one_leaves_the_list_in_the_loop() {
        let mut w = World::default();
        w.enter_mode(crate::gui::GameMode::Explore);
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Placeable, "a", "", here, Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, "b", "", here, Vec3::ZERO);
        let c = w.add(ObjectType::Placeable, "c", "", here, Vec3::ZERO);
        set_visible(&mut w, a, false, 0.0, 0.0);
        set_visible(&mut w, c, false, 0.0, 0.0);
        tick_scene(&mut w, 0.6, 0.6);
        assert!(
            !client_listed(&w, a) && !client_listed(&w, c),
            "both ended in the one frame"
        );
        assert!(!in_scene(&w, a) && !in_scene(&w, c));
        assert!(client_listed(&w, b));
        let order: Vec<u32> = w
            .visible_order()
            .iter()
            .copied()
            .filter(|x| [a, b, c].contains(x))
            .collect();
        assert_eq!(order, [b]);
    }
}

#[cfg(test)]
// `MovementController::ReleaseAnimController` (0x00A630C0), reached only from `~CCCreature` through
// `CCCreature::ReleaseAnimationState` (0x006A06B0, its JMP at 0x006A0706): the anim controller held (+0x70) is deleted and
// no longer held, and the byte +0x74 ("drawn", what `CCCreature::SetVisible` stores) is cleared whether one was held or not.
// In Paragon the anim controller's state is the creature's `Walker`, gone with it, and "drawn" is [`super::controller_drawn`].
mod release_anim_controller_tests {
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::objects::scene::controller_drawn;
    use crate::world::objects::scene::set_visible;
    use crate::world::state::object::ObjectType;

    /// A creature shown and released holds nothing any more (+0x70 set to 0 at 0x00A630D2): it is gone from the world.
    #[test]
    fn release_anim_controller_0x00a630c0_leaves_nothing_held() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.destroy(c).is_some());
        assert!(w.get(c).is_none());
    }

    /// Releasing with nothing held (the JZ at 0x00A630C8) is no failure: a second release finds nothing and does nothing.
    #[test]
    fn release_anim_controller_0x00a630c0_with_nothing_held_does_nothing() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "d", "", area, Vec3::ZERO);
        assert!(w.destroy(c).is_some());
        assert!(w.destroy(c).is_none());
        assert!(!controller_drawn(&w, c));
        assert!(w.get(other).is_some(), "another creature is untouched");
    }

    /// The byte +0x74 is cleared either way (0x00A630D9): a creature drawn before its release is not drawn after it, so its
    /// clip events no longer reach its walker (`MovementController::OnAnimEvent` 0x00A631F0 reads the same byte).
    #[test]
    fn release_anim_controller_0x00a630c0_leaves_the_creature_not_drawn() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(controller_drawn(&w, c), "drawn before the release");
        assert!(crate::ai::movement::on_anim_event(&w, c));
        w.destroy(c);
        assert!(!controller_drawn(&w, c));
        assert!(
            !crate::ai::movement::on_anim_event(&w, c),
            "its clip events are dropped"
        );
    }
}
