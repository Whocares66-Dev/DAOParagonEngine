use super::DEACTIVATED_BAND;
use super::fade::{fade_delta, fade_target_of, get_fade_target_alpha, reset_visual_state, step_fade};
use crate::ai::ai_level::update_ai_level;
use crate::game::Game;
use crate::game::combat::is_creature;
use crate::rendering::lod_band::set_band;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `SetVisible` (object slot 79, 0x0069A950's `CCObject::SetVisible`, or `CCCreature::SetVisible` 0x006AA890 over it;
/// the slot `LodManager::PutInBand` 0x006184E0 and `CCObject::SetActive` 0x00698CD0 both call, 0x13C). Nothing is done
/// for an object already as asked. In explore and combat a change fades over half a second (`UpdateFade` runs once at
/// the call, 0x0069AA5C, with the frame's `dt`, then each frame: [`tick_scene`](super::tick_scene)); in any other mode it is at once. `dt`
/// is the frame's real seconds (a caller outside the frame's systems, a script's
/// `SetActive`, has none to give: the frame's own tick makes the step).
///
/// The test of a dialogue's or a cutscene's objects is not here: it is the pass's own, before it calls
/// (`World::object_in_dialog_or_cutscene`). A show's effects are applied again inside the call, with the game's tables.
pub fn set_visible(game: &mut Game<'_>, o: u32, shown: bool, dt: f32) {
    use crate::gui::GameMode;
    let world = &mut *game.world;
    if world.object(o).is_none() {
        return;
    }
    let fades = matches!(
        world.game_mode_controller().mode(),
        GameMode::Explore | GameMode::Combat
    );
    let Some(area) = world.place(o).map(|at| at.area) else {
        return;
    };
    let Some(m) = world.model_state_mut(o) else { return };
    if m.scene.shown == shown {
        return;
    }
    m.scene.shown = shown;
    if shown {
        m.scene.listed = true; // AddObject (0x0069A9A6) precedes the area lookup.
        world.track_visible(o);
    }
    let has_area = world.get(area).is_some_and(|a| a.kind == ObjectType::Area);
    if shown && has_area && !world.object_in_dialog_or_cutscene(o) {
        // A shown object, whose area is found (`GetAreaById`, CALL at 0x0069A9BF, `JZ` at 0x0069A9C6 skipping all of
        // this when it is not; the area's +0x62C goes to slot 0x104) and which is not bound to the conversation or
        // cutscene running (`IsObjectInDialogOrCutscene` 0x005D5600, CALL at 0x0069A9EE, `JNZ` at 0x0069A9F5 skipping
        // the slot 0x14 call for one it holds), has its effects applied again with the events off: holder slot 0x14
        // with the argument 0 (`SEffectsHolder::ApplyAllEffects` 0x007A17D0, `CALL EDX` at 0x0069AA02). Before the
        // visibility is set (0x0069AA0F, 0x0069AA21).
        crate::game::effects::suspend::apply_all_effects(game, o, crate::game::effects::life::Notify::Quiet);
    }
    let world = &mut *game.world;
    if !shown || has_area {
        if fades {
            set_visibility_target(world, o, shown);
        } else {
            set_visibility_immediate(world, o, shown);
            if !shown {
                if let Some(m) = world.model_state_mut(o) {
                    m.scene.listed = false;
                }
                reset_visual_state(world, o);
            }
        }
    }
    let target = get_fade_target_alpha(world, o);
    let unregistered = world
        .model_state_mut(o)
        .is_some_and(|m| step_fade(&mut m.scene, fade_delta(dt), target));
    if unregistered {
        reset_visual_state(world, o);
    }
    if !shown {
        world.track_visible(o);
    }
    if is_creature(world, o) {
        creature_visible_changed(game, o, shown);
    }
}

/// What `CCCreature::SetVisible` (0x006AA890) does after the object's own `SetVisible` (0x0069A950), for a change of
/// the visible byte (the early return for an argument equal to it is [`set_visible`]'s): the update throttle's
/// accumulator (+0xD00) stored, the wake-up value -1.0 on a show (`FLD` 0x006AA8B4) and 0.0 on a hide (`FLDZ`
/// 0x006AA8AA), stored at 0x006AA8BC, the host's to apply as it holds the throttle
/// ([`crate::game::creature_throttle::ThrottleStore`]; the byte +0xCFC a hide clears, 0x006AA8AC, is made again by the
/// host's pass each frame before the throttle reads it, as `UpdateByte0xCFC` does), then slot 0x154, `UpdateAILevel`
/// (the call at 0x006AA8CA, the level that depends on being shown, [`update_ai_level`]). `UpdateCoarseSelectionActor`
/// (0x006A6FF0, called at 0x006AA8CE) is the host's: the capsule is posed from the creature's state each frame
/// (input/controls.rs). `SetEquippedItemsEffectsActive` (0x006A00D0, called at 0x006AA8D6) asks the equipped items'
/// effects applied again on a show and taken off on a hide
/// ([`crate::game::effects::suspend::set_equipped_items_effects_active`], inside the call), then
/// `RefreshControllerInteraction` (0x0069EBD0, called at 0x006AA8DD) applies the physics controller's flag with the new
/// visible byte. Last, the argument is stored in the byte +0xAA4 (0x006AA8E2, the movement controller's +0x74:
/// [`controller_drawn`]).
fn creature_visible_changed(game: &mut Game<'_>, o: u32, shown: bool) {
    crate::game::creature_throttle::store(game.world, o, shown); // the store at 0x006AA8BC
    update_ai_level(game.world, o);
    crate::game::effects::suspend::set_equipped_items_effects_active(game, o, shown); // CALL at 0x006AA8D6
    let world = &mut *game.world;
    crate::ai::movement::refresh_controller_interaction(world, o); // RefreshControllerInteraction 0x0069EBD0, CALL at 0x006AA8DD
    if let Some(m) = world.model_state_mut(o) {
        m.scene.controller_drawn = shown; // MOV byte ptr [ESI + 0xaa4], BL at 0x006AA8E2
    }
}

/// A creature's byte +0xAA4 (its movement controller's +0x74, "drawn"), as `CCCreature::SetVisible` (0x006AA890) last
/// stored it (0x006AA8E2): what `MovementController::OnAnimEvent` (0x00A631F2), `SetDesiredFacing` (0x00A638B0),
/// `IsMoving` (0x00A630E0) and `CSSubActionHandler::TurnToward` (0x007A534A) and `MoveUpdate` (0x007A94EC) test. False
/// for an object gone from the world.
pub fn controller_drawn(world: &World, o: u32) -> bool {
    world.model_state(o).is_some_and(|c| c.scene.controller_drawn())
}

/// `CCObject::SetVisibilityTarget` (0x00695C00): the fade's target alone (the byte +0x18D, [`Scene::fade_target`](super::Scene::fade_target)), which the
/// next frames' fade steps move the alpha toward; the object's own visible byte and the mode's immediacy are
/// `SetVisible`'s ([`set_visible`]; the exe's calls it at 0x0069AA21). Where the exe's `visibilityLock` (+0x1C8) is 1
/// it changes nothing; that lock has two writers only, `CCObject::CCObject` (0 from EBX at 0x0069986A) and
/// `CCObject::CCObject_copy` (the source's, 0x007518D6), so it is never 1 and not modelled. An object shown again is
/// taken back into the scene as `set_visible` does. The exe's only write is the byte (0x00695C11): a target the same as
/// the one already held changes nothing, so neither a settled fade is stirred nor a stored fade cleared (no
/// `UpdateFade` step runs where the state already equals the target, 0x00695AA2). The client master's list is left as
/// it is: an object off it is not stepped toward the new target, nor put back on it ([`Scene::listed`](super::Scene)).
pub fn set_visibility_target(world: &mut World, o: u32, shown: bool) {
    let Some(m) = world.model_state_mut(o) else { return };
    if !m.scene.set_target(shown) {
        return;
    }
    // The fade steps that follow end in `SetFade` (`UpdateFade` 0x00695A90): see [`set_visible`].
    if shown && let Some(cd) = world.creature_mut(o) {
        cd.decay.fade = None;
    }
}

/// `CCObject::SetVisibilityImmediate` (0x00695C20): the state to the target at once, no fade, the alpha
/// `GetFadeTargetAlpha`'s (CALL 0x00695C53): whole or none, but whole for a creature hidden while nobody is controlled,
/// as [`set_visible`] has it in a mode that does not fade. The target is written with the state (+0x18D, 0x00695C42 and
/// 0x00695C4A: [`Scene::fade_target`](super::Scene::fade_target)), so the fade steps that follow hold the alpha where it was put. The alpha is stored
/// through `SetFade` (0x00695060, CALL at 0x00695C6E), the stored fade (+0x190) a corpse's end leaves at 0: where it is
/// whole (a show, or the hide of a creature while nobody is controlled) a creature's stored fade goes back to none, as
/// in [`set_visible`].
///
/// Left:
/// - The visibility lock (+0x1C8, 0x00695C2C) that would stop all of it is never 1 ([`set_visibility_target`]).
/// - A hide's `SetFade(0)` also overwrites the stored fade the corpse's decay shares; here the corpse's fade is kept
///   apart from the visibility's alpha ([`scene_alpha`](super::scene_alpha)) and a hide does not write it.
/// - The fade flag (+0x1A4, 0x00695C5C) is read and handed back to `SetFade` unchanged; no such flag is modelled.
///
/// The function neither unregisters the object nor takes its model out of the scene: `SetVisible` 0x0069A950 does both
/// after its own immediate hide (0x0069AA2D-0x0069AA58), `CCPlaceable::SetIsBodyBag` 0x0074BD70 does neither, so a
/// body bag hidden stays on `ClientAIMaster`'s list, drawn at nothing.
pub fn set_visibility_immediate(world: &mut World, o: u32, shown: bool) {
    let alpha = fade_target_of(world, o, shown); // CALL 0x00695C53
    let Some(m) = world.model_state_mut(o) else { return };
    m.scene.target = shown;
    m.scene.alpha = alpha;
    m.scene.settled = Some(shown);
    // `SetFade` with the whole alpha (0x00695C6E): the target is 1 or 0 (`FLD1`, `FLDZ` in 0x00695A60).
    if alpha > 0.0
        && let Some(cd) = world.creature_mut(o)
    {
        cd.decay.fade = None;
    }
}

/// `CCObject::ResetFade` (0x006951D0): resets an object's fade state to opaque (`visibilityState = 1`,
/// `visibilityTarget = 1`, `SetFade(1.0, false)`, `ApplyFade(false)`). Called by
/// `CutscenePlayer::BindObjectToActor` (0x007E30B0 at 0x007E30E1) so an object bound to a cutscene while
/// mid-fade-in, mid-fade-out, or camera near-faded renders at full opacity even while `GameMode::Cutscene`
/// skips `ClientAIMaster::Update` (`UpdateFade`).
pub fn reset_fade(world: &mut World, o: u32) {
    let Some(m) = world.model_state_mut(o) else { return };
    m.scene.target = true;
    m.scene.alpha = 1.0;
    m.scene.settled = Some(true);
    if let Some(cd) = world.creature_mut(o) {
        cd.decay.fade = None;
    }
}

/// What `CCObject::SetActive` (0x00698CD0) does with the scene, after the flag and the journal's rebuilds: a
/// deactivation is `SetVisible(0)`, so the object fades out as the pass's hides do; an activation is `SetVisible(1)`
/// only for an object that is not scene-controlled, or is bound to the dialogue or cutscene running
/// (`IsObjectInDialogOrCutscene`): any other scene-controlled object is left to the band pass, which the activation
/// asks for at once (the timer `_g_lodManager_bandPassTimer`, 0x00C33B44, set to -1:
/// [`crate::game::performing::BandPassAsked`]) and which also puts the object back on its list (a deactivation takes it
/// off). Which objects are scene-controlled is [`World::scene_controlled`]'s.
pub fn active_changed(game: &mut Game<'_>, o: u32, active: bool) {
    let controlled = game.world.scene_controlled(o);
    if active {
        if !controlled || game.world.object_in_dialog_or_cutscene(o) {
            set_visible(game, o, true, 0.0);
        }
        if controlled {
            game.world.tell(crate::game::performing::BandPassAsked);
        }
    } else {
        set_visible(game, o, false, 0.0);
        if controlled {
            // The scene-controlled object's slot 0x144 with 3 (CALL at 0x00698DE9, `SetModelLodLevel` 0x0069F180 for a
            // creature, 0x00695E00 for a placeable): the model drops to the last band, as the pass hands it one
            // ([`set_band`]); a placeable keeps no band here (its level is not stored).
            set_band(game.world, o, Some(DEACTIVATED_BAND));
        }
    }
}
