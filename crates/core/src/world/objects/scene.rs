//! `CCObject`'s place in the scene: visibility, the scene-controlled list and the fade.

use crate::ai::ai_level::update_ai_level;
use crate::game::Game;
use crate::game::combat::is_creature;
use crate::game::party::membership::members;
use crate::game::party::selection::controlled;
use crate::rendering::lod_band::set_band;
use crate::world::World;
use crate::world::state::activity::Activity;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;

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

    /// Brings [`Scene::listed`] to what the scene asks (shown, or hidden and not yet faded out); whether it changed.
    pub(crate) fn relist(&mut self) -> Option<bool> {
        let on = self.shown || (self.alpha > 0.0 && !self.settled);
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

/// How far from the camera a creature is shown, by the graphics detail (`SetGraphicsDetailLevel` 0x00458EB0 writes
/// `g_creatureShowDistance`, 0x00BFD440, each time it applies the level: 0 gives 30 m, 1 gives 35, 3 gives 60 and any
/// other 50; the level is VideoOptions.GraphicsDetailLevel, clamped to 0..3 at start-up). `g_lowEndHardwareMode`
/// (0x00C1EB51) makes the level 0 there; it is set once at renderer start-up from the graphics device's capability
/// (`StartRenderer` 0x00529D44 through `SetLowEndHardwareMode` 0x004591C0), which Paragon's device has, so it is false.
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
/// door's halved (`LodManager::BandDistance` 0x006170F0, at 0x00617240: the placeable's BaseType +0x638 is 1), so a
/// door is shown to 120 m.
const OBJECT_SHOW_DISTANCE: f32 = 60.0;

/// Whether `LodManager::PutInBand` (0x006184E0) has an object shown at this distance, the band's own (a creature's size
/// factor and a dead creature's 1.2 in it, a door's 0.5, 0x006170F0; the entry's +4). A creature: shown nearer than the
/// show distance of the graphics detail; else shown, if still under 60 m, while its attack target (the combat data's
/// +4, `GetAttackTarget`) is in the active party (`CCParty::IsInParty` 0x00631830), so a fight with the party is kept
/// animated. Any other object (the branch where object slot 0x10, the creature cast, is null): shown nearer than
/// [`OBJECT_SHOW_DISTANCE`] and no exception, a used, animated or scripted placeable no more than another.
pub fn shown_at(world: &World, o: u32, distance: f32) -> bool {
    if world.get(o).is_some_and(|c| c.kind != ObjectType::Creature) {
        return distance < OBJECT_SHOW_DISTANCE;
    }
    if distance < world.interface().creature_show_distance {
        return true;
    }
    distance < FIGHT_SHOW_DISTANCE
        && world
            .creature(o)
            .and_then(|c| c.combat.attack_target())
            .is_some_and(|target| members(world).contains(&target))
}

/// `SetVisible` (object slot 79, 0x0069A950's `CCObject::SetVisible`, or `CCCreature::SetVisible` 0x006AA890 over it;
/// the slot `LodManager::PutInBand` 0x006184E0 and `CCObject::SetActive` 0x00698CD0 both call, 0x13C). Nothing is done
/// for an object already as asked. In explore and combat a change fades over half a second (`UpdateFade` runs once at
/// the call, 0x0069AA5C, with the frame's `dt`, then each frame: [`tick_scene`]); in any other mode it is at once. `dt`
/// is the frame's real seconds, `game_dt` its game seconds (a caller outside the frame's systems, a script's
/// `SetActive`, has none to give: the frame's own tick makes the step).
///
/// The test of a dialogue's or a cutscene's objects is not here: it is the pass's own, before it calls
/// (`World::object_in_dialog_or_cutscene`). A show's effects are applied again inside the call, with the game's tables.
pub fn set_visible(game: &mut Game<'_>, o: u32, shown: bool, dt: f32, game_dt: f32) {
    use crate::gui::GameMode;
    let world = &mut *game.world;
    if world.object(o).is_none() {
        return;
    }
    let fades = matches!(
        world.game_mode_controller().mode(),
        GameMode::Explore | GameMode::Combat
    );
    let target = fade_target_of(world, o, shown);
    let Some(area) = world.place(o).map(|at| at.area) else {
        return;
    };
    let Some(m) = world.model_state_mut(o) else { return };
    if m.scene.shown == shown {
        return;
    }
    m.scene.shown = shown;
    m.scene.settled = false;
    let applies = shown && world.get(area).is_some() && !world.object_in_dialog_or_cutscene(o);
    if applies {
        // A shown object, whose area is found (`GetAreaById`, CALL at 0x0069A9BF, `JZ` at 0x0069A9C6 skipping all of
        // this when it is not; the area's +0x62C goes to slot 0x104) and which is not bound to the conversation or
        // cutscene running (`IsObjectInDialogOrCutscene` 0x005D5600, CALL at 0x0069A9EE, `JNZ` at 0x0069A9F5 skipping
        // the slot 0x14 call for one it holds), has its effects applied again with the events off: holder slot 0x14
        // with the argument 0 (`SEffectsHolder::ApplyAllEffects` 0x007A17D0, `CALL EDX` at 0x0069AA02). Before the
        // visibility is set (0x0069AA0F, 0x0069AA21).
        crate::game::effects::suspend::apply_all_effects(game, o, crate::game::effects::life::Notify::Quiet);
    }
    let world = &mut *game.world;
    // `SetVisibilityImmediate` (0x00695C20) and `UpdateFade` (0x00695A90) both end in `SetFade` (0x00695060) with the
    // visibility's alpha, the one writer of the stored fade (+0x190) that a corpse's end leaves at 0: a creature shown
    // again (a pooled one taken, `SetActive` 0x00698CD0 -> `SetVisible(1)`) is drawn whole. The visibility's own alpha
    // is `Scene::alpha`, drawn beside the stored fade, so the stored fade goes back to none.
    if shown && let Some(cd) = world.creature_mut(o) {
        cd.decay.fade = None;
    }
    let Some(m) = world.model_state_mut(o) else { return };
    let scene = &mut m.scene;
    if fades {
        step_fade(scene, dt, game_dt, target);
    } else {
        // `SetVisibilityImmediate` (0x00695C20): the alpha `GetFadeTargetAlpha`'s (CALL 0x00695C53).
        scene.alpha = target;
        scene.settled = !shown;
    }
    world.track_visible(o);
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
    world.model_state(o).is_some_and(|c| c.scene.controller_drawn)
}

/// `CCObject::SetVisibilityTarget` (0x00695C00): the fade's target alone (the byte +0x18D, [`Scene::shown`]), which the
/// next frames' fade steps move the alpha toward; the object's own visible byte and the mode's immediacy are
/// `SetVisible`'s ([`set_visible`]; the exe's calls it at 0x0069AA21). Where the exe's `visibilityLock` (+0x1C8) is 1
/// it changes nothing; that lock has two writers only, `CCObject::CCObject` (0 from EBX at 0x0069986A) and
/// `CCObject::CCObject_copy` (the source's, 0x007518D6), so it is never 1 and not modelled. An object shown again is
/// taken back into the scene as `set_visible` does. The exe's only write is the byte (0x00695C11): a target the same as
/// the one already held changes nothing, so neither a settled fade is stirred nor a stored fade cleared (no
/// `UpdateFade` step runs where the state already equals the target, 0x00695AA2).
pub fn set_visibility_target(world: &mut World, o: u32, shown: bool) {
    let Some(m) = world.model_state_mut(o) else { return };
    if m.scene.shown == shown {
        return;
    }
    m.scene.shown = shown;
    m.scene.settled = false;
    // The fade steps that follow end in `SetFade` (`UpdateFade` 0x00695A90): see [`set_visible`].
    if shown && let Some(cd) = world.creature_mut(o) {
        cd.decay.fade = None;
    }
    world.track_visible(o);
}

/// `CCObject::SetVisibilityImmediate` (0x00695C20): the state to the target at once, no fade, the alpha
/// `GetFadeTargetAlpha`'s (CALL 0x00695C53): whole or none, but whole for a creature hidden while nobody is controlled,
/// as [`set_visible`] has it in a mode that does not fade. The target is written with the state (+0x18D, 0x00695C42 and
/// 0x00695C4A: [`Scene::shown`]), so the fade steps that follow hold the alpha where it was put. The alpha is stored
/// through `SetFade` (0x00695060, CALL at 0x00695C6E), the stored fade (+0x190) a corpse's end leaves at 0: where it is
/// whole (a show, or the hide of a creature while nobody is controlled) a creature's stored fade goes back to none, as
/// in [`set_visible`].
///
/// Left:
/// - The visibility lock (+0x1C8, 0x00695C2C) that would stop all of it is never 1 ([`set_visibility_target`]).
/// - A hide's `SetFade(0)` also overwrites the stored fade the corpse's decay shares; here the corpse's fade is kept
///   apart from the visibility's alpha ([`scene_alpha`]) and a hide does not write it.
/// - The fade flag (+0x1A4, 0x00695C5C) is read and handed back to `SetFade` unchanged; no such flag is modelled.
/// - The exe's function neither unregisters the object nor takes its model out of the scene: `SetVisible` 0x0069A950
///   does both after its own immediate hide (0x0069AA2D-0x0069AA58), `CCPlaceable::SetIsBodyBag` 0x0074BD70 does
///   neither, so a body bag hidden stays on `ClientAIMaster`'s list, drawn at nothing. Here the list is derived from
///   the scene's state ([`Scene::relist`]), so the bag is off it.
pub fn set_visibility_immediate(world: &mut World, o: u32, shown: bool) {
    let alpha = fade_target_of(world, o, shown); // CALL 0x00695C53
    let Some(m) = world.model_state_mut(o) else { return };
    m.scene.shown = shown;
    m.scene.alpha = alpha;
    m.scene.settled = !shown;
    // `SetFade` with the whole alpha (0x00695C6E): the target is 1 or 0 (`FLD1`, `FLDZ` in 0x00695A60).
    if alpha > 0.0
        && let Some(cd) = world.creature_mut(o)
    {
        cd.decay.fade = None;
    }
    world.track_visible(o);
}

/// The band a deactivated scene-controlled object is handed: the `3` pushed to slot 0x144 at 0x00698DE9, the last band
/// the pass gives (the last: [`band_of`](crate::rendering::lod_band::band_of)'s fall-through).
pub(crate) const DEACTIVATED_BAND: i32 = 3;

/// The scene-controlled objects' list (0x00C33C6C) that `CCObject::SetSceneControlled` (0x00698E50) keeps, which the
/// LodManager's band pass walks. An object is on it, once, while it is scene-controlled (+0x23E, set at 0x00698E59) and
/// active (vtable slot +0x6C `IsActive`, 0x00698E6A; 0x00698E9A pushes it unless `VectorIndexOf` finds it, 0x00698E8E);
/// otherwise it is off the list (`VectorRemoveValue` at 0x00698EB9). A creature is scene-controlled once it has an
/// appearance (`CCCreature::SetAppearance`, the call at 0x006C149C), and a placeable once its model loads
/// (`CCPlaceable::LoadModel`, the call at 0x00752679, `model_loaded`); no other kind of object is, and a destroyed one
/// is off it (`~CCObject`, the call at 0x0069A488: it is out of the world).
///
/// Left: the exe stores the list, in the order the objects were pushed (0x00698E9A), under the id `Attribute::Get`
/// reads (0x00698E70). It is derived here, in the world's order of ids, with no id to fetch: the band pass sorts its
/// queues by distance (`RebuildBands` 0x00618DC0), so the list's order gives no object its band.
pub fn scene_controlled_list(world: &World, model_loaded: impl Fn(u32) -> bool) -> Vec<u32> {
    let ecs = world.ecs();
    let Some(mut query) = ecs.try_query::<(&ObjectId, &Object, &Activity)>() else {
        return Vec::new();
    };
    let mut candidates: Vec<_> = query
        .iter(ecs)
        .filter(|(_, object, activity)| {
            activity.active && matches!(object.kind, ObjectType::Creature | ObjectType::Placeable)
        })
        .map(|(id, object, _)| (id.0, object.kind))
        .collect();
    // Keep callback evaluation, as well as the returned list, in ascending id order.
    candidates.sort_unstable_by_key(|&(id, _)| id);
    candidates
        .into_iter()
        .filter_map(|(id, kind)| (kind == ObjectType::Creature || model_loaded(id)).then_some(id))
        .collect()
}

/// What `CCObject::SetActive` (0x00698CD0) does with the scene, after the flag and the journal's rebuilds: a
/// deactivation is `SetVisible(0)`, so the object fades out as the pass's hides do; an activation is `SetVisible(1)`
/// only for an object that is not scene-controlled, or is bound to the dialogue or cutscene running
/// (`IsObjectInDialogOrCutscene`): any other scene-controlled object is left to the band pass, which the activation
/// asks for at once (the timer `_g_lodManager_bandPassTimer`, 0x00C33B44, set to -1:
/// [`crate::game::performing::BandPassAsked`]) and which also puts the object back on its list (a deactivation takes it
/// off). A creature or a placeable is scene-controlled (as its model loads, `SetSceneControlled` 0x00698E50).
pub fn active_changed(game: &mut Game<'_>, o: u32, active: bool) {
    let controlled = game
        .world
        .get(o)
        .is_some_and(|c| matches!(c.kind, ObjectType::Creature | ObjectType::Placeable));
    if active {
        if !controlled || game.world.object_in_dialog_or_cutscene(o) {
            set_visible(game, o, true, 0.0, 0.0);
        }
        if controlled {
            game.world.tell(crate::game::performing::BandPassAsked);
        }
    } else {
        set_visible(game, o, false, 0.0, 0.0);
        if controlled {
            // The scene-controlled object's slot 0x144 with 3 (CALL at 0x00698DE9, `SetModelLodLevel` 0x0069F180 for a
            // creature, 0x00695E00 for a placeable): the model drops to the last band, as the pass hands it one
            // ([`set_band`]); a placeable keeps no band here (its level is not stored).
            set_band(game.world, o, Some(DEACTIVATED_BAND));
        }
    }
}

/// Whether an object's model is drawn: active (or hidden by a deactivation and still fading out) and in the scene.
pub fn drawn(world: &World, o: u32) -> bool {
    let active = world.activity(o).is_some_and(|a| a.active);
    world
        .model_state(o)
        .is_some_and(|c| (active || !c.scene.shown) && (c.scene.shown || c.scene.alpha > 0.0))
}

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
/// of the scene by that same step ([`Scene::relist`], [`in_scene`], [`drawn`]): one frame sooner, a frame in which the
/// exe's object is drawn at nothing. The fade's end itself ([`Scene::settled`]) comes with the next update, as in the
/// exe.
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

fn fade_target_of(world: &World, o: u32, shown: bool) -> f32 {
    let creature = world.get(o).is_some_and(|c| c.kind == ObjectType::Creature);
    if (creature && world.get(controlled(world.party_state())).is_none()) || shown {
        1.0
    } else {
        0.0
    }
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
    let mut query = ecs.query::<(&ObjectId, Option<&Object>, &mut ModelState)>();
    let mut changes: Vec<_> = query
        .iter_mut(ecs)
        .filter_map(|(id, object, mut model)| {
            if let Some(object) = object.filter(|o| o.kind.is_object()) {
                let target = if (object.kind == ObjectType::Creature && nobody_controlled) || model.scene.shown {
                    1.0
                } else {
                    0.0
                };
                step_fade(&mut model.scene, dt, game_dt, target);
            }
            model.scene.relist().map(|on| (id.0, on))
        })
        .collect();
    // Relisting appends to the client list, so apply changes in the world's id order.
    changes.sort_unstable_by_key(|&(id, _)| id);
    for (id, on) in changes {
        if on {
            world.visible_objects_mut().0.push(id);
        } else {
            world.visible_objects_mut().0.retain(|&listed| listed != id);
        }
    }
}

/// Whether an object's model is in the scene, so animated: shown, or hidden and not yet faded out. An object out of it
/// raises no animation event.
pub fn in_scene(world: &World, o: u32) -> bool {
    world
        .model_state(o)
        .is_none_or(|c| c.scene.shown || c.scene.alpha > 0.0)
}

/// Whether an object is on `ClientAIMaster`'s id list (app+0xC4): shown, or hidden and not yet faded out (`SetVisible`
/// 0x0069A950 -> `AddObject` 0x00649BE0; `UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30). Only these get the
/// client update (slot 0x160): the movement controller, tilt, look-at, cooldowns.
pub fn client_listed(world: &World, o: u32) -> bool {
    world.model_state(o).is_some_and(|c| c.scene.listed())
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
        m.scene.alpha = alpha;
    }
    world.track_visible(o);
}

/// What an object's model is drawn at: its fade alpha times the alpha scale its alpha effects make
/// (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94, which the exe's open-door alpha also writes through slot 0x5C;
/// the effects manager's apply and remove).
pub fn draw_alpha(world: &World, o: u32) -> f32 {
    world.model_state(o).map_or(1.0, |c| c.scene.alpha * c.fade_scale)
}

/// The seconds an object has spent out of the scene (see [`Scene::away`]); 0 for none.
pub fn away(world: &World, o: u32) -> f64 {
    world.model_state(o).map_or(0.0, |c| c.scene.away())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::ai_level::AI_CONTROLLED;
    use crate::ai::ai_level::ai_level;
    use crate::ai::ai_level::chosen_ai_level;
    use crate::ai::ai_level::for_script_set_ai_level;
    use crate::game::effects::{DURATION_PERMANENT, EffectData, TYPE_VISUAL_EFFECT, Visual};
    use crate::math::Vec3;

    #[test]
    fn scene_queries_keep_id_order_across_archetypes_and_saved_ids() {
        let mut w = World::default();
        let area = w.place(w.hero()).unwrap().area;
        let mut made = Vec::new();
        for (id, kind) in [
            (900, ObjectType::Placeable),
            (700, ObjectType::Creature),
            (800, ObjectType::Placeable),
        ] {
            made.push(w.add_as(Some(id), kind, "", "", area, Vec3::ZERO));
        }
        let calls = std::cell::RefCell::new(Vec::new());
        let list = scene_controlled_list(&w, |id| {
            calls.borrow_mut().push(id);
            true
        });
        assert_eq!(*calls.borrow(), [800, 900]);
        assert!(list.windows(2).all(|pair| pair[0] < pair[1]));
        for &id in &made {
            let scene = &mut w.model_state_mut(id).unwrap().scene;
            scene.shown = false;
            scene.alpha = 0.0;
            scene.settled = true;
            w.track_visible(id);
            w.model_state_mut(id).unwrap().scene.shown = true;
        }
        tick_scene(&mut w, 0.1, 0.1);
        let listed: Vec<_> = w
            .visible_order()
            .iter()
            .copied()
            .filter(|id| made.contains(id))
            .collect();
        assert_eq!(listed, [700, 800, 900]);
    }

    /// Fixture: the visual row of the item's visual effect.
    const ITEM_VISUAL: i32 = 77;

    /// `SetVisible` (slot 79) asked of `o` by a caller handed the game (no tables), with no frame's step.
    fn visible(w: &mut World, o: u32, shown: bool) {
        set_visible(&mut crate::scripting::delivery::functions(w).game, o, shown, 0.0, 0.0);
    }

    /// When a creature is hidden or shown, its equipped items' effects shall be taken off at once (their visuals
    /// stopped with no fade) or applied again (the visual made again), inside the call, after the creature's own apply;
    /// a show of a creature shown asks nothing. [`CCCreature::SetVisible` 0x006AA890: `SetEquippedItemsEffectsActive`
    /// 0x006A00D0, CALL at 0x006AA8D6; `CCObject::SetVisible` 0x0069A950: `ApplyAllEffects` at 0x0069AA02]
    #[test]
    fn hiding_and_showing_a_creature_takes_off_and_applies_its_equipped_items_effects_in_the_call() {
        let mut w = World::default();
        let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "", here, Vec3::ZERO);
        w.holdings_mut(c).unwrap().equipped.insert(3, item);
        let mut vfx = EffectData {
            id: 1,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: DURATION_PERMANENT,
            creator: item,
            visual: Visual::Made,
            ..EffectData::default()
        };
        vfx.script.set_ints(vec![ITEM_VISUAL]);
        w.effects_mut(item).unwrap().push(vfx);
        let made = |w: &World| w.effects(item).unwrap()[0].visual.is_made();
        visible(&mut w, c, false);
        assert_eq!(w.visuals().stops(), [(item, 1, true)], "the hide: stopped at once");
        assert!(!made(&w));
        w.creature_mut(c).unwrap().timers.effects_dirty = false;
        visible(&mut w, c, true);
        assert!(
            w.creature(c).unwrap().timers.effects_dirty,
            "the show: the creature's own applied again (slot 0x34)"
        );
        assert!(made(&w), "the show: the item's visual made again");
        assert_eq!(w.visuals().shown(), [(item, 1, ITEM_VISUAL)]);
        w.visuals_mut().forget_shown();
        w.visuals_mut().forget_stops();
        visible(&mut w, c, true);
        assert!(
            w.visuals().shown().is_empty() && w.visuals().stops().is_empty(),
            "no change"
        );
    }

    /// What the rules stored in `o`'s throttle since the last look, taken
    /// ([`crate::game::creature_throttle::ThrottleStore`]).
    fn stored(w: &mut World, o: u32) -> Option<crate::game::creature_throttle::ThrottleStore> {
        w.remove_part::<crate::game::creature_throttle::ThrottleStore>(o)
    }

    /// A creature of the hero's area, shown as it starts, in a mode whose changes fade.
    fn creature_in_explore() -> (World, u32) {
        let mut w = World::default();
        w.game_mode_controller_mut()
            .set_mode_for_test(crate::gui::GameMode::Explore);
        let here = w.place(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        (w, c)
    }

    /// `CCCreature::SetVisible` (0x006AA890): an argument equal to the visible byte returns at once (`CMP
    /// BL,[ESI+0x1AC]` / `JZ` at 0x006AA898): no throttle store, no equipped items' request, the byte +0xAA4 as it was,
    /// shown or hidden alike.
    #[test]
    fn set_visible_0x006aa890_changes_nothing_when_the_visible_byte_is_as_asked() {
        let (mut w, c) = creature_in_explore();
        let item = w.add(ObjectType::Item, "i", "", w.place(c).unwrap().area, Vec3::ZERO);
        w.holdings_mut(c).unwrap().equipped.insert(3, item);
        assert!(controller_drawn(&w, c), "fixture: a creature starts shown");
        w.effects_mut(item).unwrap().push(EffectData {
            id: 1,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: DURATION_PERMANENT,
            visual: Visual::Made,
            ..EffectData::default()
        });
        visible(&mut w, c, true);
        assert!(stored(&mut w, c).is_none() && w.visuals().stops().is_empty());
        assert!(controller_drawn(&w, c));
        visible(&mut w, c, false);
        stored(&mut w, c);
        w.visuals_mut().forget_stops();
        visible(&mut w, c, false);
        assert!(stored(&mut w, c).is_none() && w.visuals().stops().is_empty());
        assert!(!controller_drawn(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) runs the object's own `SetVisible` first (CALL 0x0069A950 at 0x006AA8A1):
    /// the visible byte follows the argument, and in explore a hide fades, the model drawn until its half second has
    /// run.
    #[test]
    fn set_visible_0x006aa890_runs_the_objects_own_set_visible() {
        let (mut w, c) = creature_in_explore();
        visible(&mut w, c, false);
        assert!(!w.model_state(c).unwrap().scene.shown());
        assert!(drawn(&w, c), "the hide's fade has begun, not ended");
        tick_scene(&mut w, 1.0, 1.0);
        tick_scene(&mut w, 1.0, 1.0);
        assert!(!drawn(&w, c));
        visible(&mut w, c, true);
        assert!(w.model_state(c).unwrap().scene.shown() && drawn(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) updates the AI level through slot 0x154 (`UpdateAILevel` 0x006A53E0, `CALL
    /// EDX` at 0x006AA8CA) on a change: a level left stale is the one `UpdateAILevel` chooses after a hide and after a
    /// show.
    #[test]
    fn set_visible_0x006aa890_updates_the_ai_level() {
        let (mut w, c) = creature_in_explore();
        for_script_set_ai_level(&mut w, c, AI_CONTROLLED);
        assert_ne!(
            chosen_ai_level(&w, c),
            AI_CONTROLLED,
            "fixture: not the controlled creature"
        );
        visible(&mut w, c, false);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
        for_script_set_ai_level(&mut w, c, AI_CONTROLLED);
        visible(&mut w, c, true);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) stores its argument in the byte +0xAA4 last (0x006AA8E2): a hide clears it
    /// at once, while the hide's fade still has the model drawn, so the creature's clip events are dropped from the
    /// hide on (`MovementController::OnAnimEvent` 0x00A631F2); a show sets it again.
    #[test]
    fn set_visible_0x006aa890_stores_the_drawn_byte_at_the_change() {
        let (mut w, c) = creature_in_explore();
        visible(&mut w, c, false);
        assert!(drawn(&w, c), "fixture: the fade still runs");
        assert!(!controller_drawn(&w, c));
        assert!(!crate::ai::movement::on_anim_event(&w, c));
        visible(&mut w, c, true);
        assert!(controller_drawn(&w, c));
        assert!(crate::ai::movement::on_anim_event(&w, c));
    }

    /// The byte +0xAA4 is `SetVisible`'s alone (0x006AA8E2): `SetVisibilityImmediate` (0x00695C20), which writes the
    /// fade's state without `SetVisible`, leaves it; and a creature gone from the world has none.
    #[test]
    fn set_visible_0x006aa890_drawn_byte_is_not_moved_by_set_visibility_immediate() {
        let (mut w, c) = creature_in_explore();
        visible(&mut w, c, false);
        set_visibility_immediate(&mut w, c, true);
        assert!(!controller_drawn(&w, c), "not drawn: SetVisible has not shown it");
        let (mut w, d) = creature_in_explore();
        set_visibility_immediate(&mut w, d, false);
        assert!(controller_drawn(&w, d), "drawn: SetVisible has not hidden it");
        w.destroy(d);
        assert!(!controller_drawn(&w, d));
    }
}
