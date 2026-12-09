//! An effect's life on its holder: handed over, applied or refused, listed, ended, dropped.
//!
//! An effect is a record that says "this is on you now": a burning, a paralysis, a death, a glow. A script (or the
//! engine) makes one and hands it to a holder, a creature, a placeable, an item, or an area for an effect at a place.
//! From then on this module decides what becomes of it. The engine itself knows what to do for only a dozen types (a
//! visual, a camera shake, the death, a paralysis, a change of movement rate or fade...); what every other type means
//! is the scripts', which are told when it is applied and when it is removed and may refuse it.
//!
//! What this holds: nothing of its own. The effects are the holder's list ([`super::EffectList`]); an effect's state
//! in its life is its `invalid` mark: clear while it is on the holder, set from the moment it is refused or its removal
//! begins. An invalid effect stays listed until its holder's next update drops it ([`super::age`]), and every query
//! passes over it meanwhile.
//!
//! What happens, in order:
//! 1. **Handed over** ([`hold_effect`]). A second death on a holder that has one is refused unapplied.
//!    Anything else is applied (2), and then listed whatever the apply said: a refused effect is listed too, invalid.
//! 2. **Applied** ([`apply_effect`]): an effect of no type is refused; a type the table says the camera
//!    follows puts its holder on the camera's list; then
//!    - an engine type ([`EngineType`]) has its own step run, and that step's answer is the apply's; on an inactive
//!      holder nothing is run, and the effect waits, valid, for the holder's effects to be applied again;
//!    - any other type is the scripts': a sync effect that cannot play is
//!      refused ([`super::sync_pair::refused`]); the holder's script runs APPLY_EFFECT, and may refuse it; its visual is
//!      started; its clip's length becomes or lengthens its duration; it is queued as the holder's animation; and
//!      a sync effect's part of its pair's animation is started ([`super::sync_pair::start`]).
//! 3. **Ended** ([`end_effect`], by a removal a script asks for or by its time running out): the effect is
//!    marked invalid first, then removed (4). It stays listed, to be dropped by its holder's next update; only on a
//!    holder that is being emptied at once is it dropped now.
//! 4. **Removed** ([`remove`], the undoing of an apply, which an end runs once and a suspended holder runs
//!    for every effect it keeps): the camera lets go of the holder; an engine type's own removal runs; any other type
//!    has the holder's script run REMOVE_EFFECT, its visual stopped, what a sync effect took of the holder given back
//!    ([`super::sync_pair::release`]), and a simulated death's holder revived.
//!
//! The removals a script or a rule asks for ([`remove_effect`], [`remove_effects_where`],
//! [`remove_matching_effects`], [`remove_effect_by_id`]) are all step 3 on the effects they pick, and none
//! of them takes an equipped, innate or death effect unless told to.
//!
//! In the exe: `SEffectsHolder::AddEffect` 0x007A1A20 and `EffectsManager::AddEffect` 0x007A1920 (1);
//! `EffectsManager::ApplyEffect` 0x007A0E30 with its table of apply handlers (`InitHandlerTables` 0x007A1820),
//! `ApplyDeathEffectHandler` 0x007A12E0, `ApplyParalyze` 0x007A05B0, `ApplyCameraShake` 0x0079F300 and
//! `RaiseApplyEffect` 0x0079FE90 (2); `EndEffect` 0x007A0A90 (3); `RemoveEffect` 0x007A08E0 with the table of remove
//! handlers and `RaiseRemoveEffect` 0x007A0840 (4); `EffectsHolder::RemoveMatchingEffects` 0x007A0C90 and
//! `SEffectsHolder::RemoveEffectById` 0x007A1740 (the removals). The exe's answers 0, 1 and 3 are [`Applied`] for an
//! apply and [`super::manager::Walked`] for an end.

mod application;
mod removal;

pub use application::CameraShakeApplied;
pub(in crate::game::effects) use application::apply_effect;
pub(crate) use application::{apply_effect_on_object, hold_effect};
pub use removal::remove_effects_where;
pub(crate) use removal::{drop_ended_effect, remove_effect, remove_effect_by_id, remove_matching_effects};
pub(super) use removal::{end_effect, end_listed_effect, remove};

use super::death::{TYPE_SIMULATE_DEATH, has_simulate_death, has_top_death_effect};
use super::{EffectData, shimmer, totals};
use crate::game::Game;
use crate::scripting::events::EventData;
use crate::world::World;

/// script.ldf's `EVENT_TYPE_APPLY_EFFECT` and `EVENT_TYPE_REMOVE_EFFECT`.
pub(crate) const EVENT_APPLY: i32 = crate::scripting::event_types::apply_effect::KIND;
pub(crate) const EVENT_REMOVE: i32 = crate::scripting::event_types::remove_effect::KIND;

/// How deep effect events may raise one another before the next is dropped.
pub(super) const DEPTH: u32 = 32;

/// script.ldf's `EFFECT_TYPE_CAMERA_SHAKE`.
pub(super) const TYPE_CAMERA_SHAKE: i32 = 6;

/// The engine flag an effect carries while its holder is on the explore camera's follow list for it (flag 3, set at
/// 0x007A0EE3 and read by the removal at 0x007A090F). The death's end sets the same flag as it raises DEATH.
const CAMERA_FOLLOWS_MARK: crate::game::data_arrays::Flag = super::death::DEATH_RAISED_MARK;

/// What the engine itself does for an effect of one of its own types: the rows of the manager's two handler tables
/// (`InitHandlerTables` 0x007A1820; types 1, 2 and 4 to 11 of script.ldf's `EFFECT_TYPE_*`). A type with no row (0, 3,
/// and every type above 11) is the scripts'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EngineType {
    /// Type 1: nothing at its apply and nothing at its removal (`Stub::ReturnTrue` at both, 0x007A1867).
    Nothing,
    /// Type 2, the interactive marker: its shimmer ([`super::shimmer`]).
    Marker,
    /// Type 4, a visual effect: its visual made and stopped.
    Visual,
    /// Type 5: an area-of-effect object made at the holder and destroyed again ([`crate::game::combat::aoe`]).
    AreaOfEffect,
    /// Type 6: the camera shaken for the effect's time; nothing at its removal.
    CameraShake,
    /// Type 7, the death ([`super::death`]): the one engine type that tells the holder's script.
    Death,
    /// Type 8: the holder's animation paused under an effect that outranks all but a death.
    Paralysis,
    /// Types 9, 10 and 11: a share in the holder's movement rate or fade ([`super::totals`]).
    Total,
}

impl EngineType {
    /// The engine's own handling of an effect type, none for a type that is the scripts'.
    pub(super) fn of(effect_type: i32) -> Option<Self> {
        match effect_type {
            1 => Some(Self::Nothing),
            shimmer::TYPE_INTERACTIVE_MARKER => Some(Self::Marker),
            super::TYPE_VISUAL_EFFECT => Some(Self::Visual),
            super::TYPE_AOE => Some(Self::AreaOfEffect),
            TYPE_CAMERA_SHAKE => Some(Self::CameraShake),
            super::TYPE_DEATH => Some(Self::Death),
            super::animation::TYPE_PARALYZE => Some(Self::Paralysis),
            totals::TYPE_MOVEMENT_RATE | totals::TYPE_ALPHA | totals::TYPE_MOVEMENT_RATE_DEBUFF => Some(Self::Total),
            _ => None,
        }
    }
}

/// Whether a holder's scripts hear of what is done to its effects: the holder's events byte (+4). Its constructor sets
/// it (0x0079F460), so an effect handed over, ended or aged is told of; the holder's passes over all its effects at
/// once clear it for their walk (`RemoveAllEffectsAndDropQuiet` 0x007A16F0, `RemoveAllEffects` 0x007A1710 and
/// `ApplyAllEffects` 0x007A17D0, which sets it to its argument, 0 from every caller), so an effect applied again with
/// the others or removed with them is not. Neither a script nor a save sees the byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notify {
    /// The holder's script runs APPLY_EFFECT and REMOVE_EFFECT, a new area of effect sends ENTER to those inside, a
    /// sync effect's part of its pair's animation is started (the byte 1).
    Told,
    /// None of that (the byte 0).
    Quiet,
}

/// Which apply of an effect this is ([`apply_effect`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applying {
    /// The effect is handed to its holder and not yet on its list (`EffectsManager::AddEffect` 0x007A1920).
    HandedOver,
    /// The effect is on the list and applied again with the holder's other effects: a resume, an object shown or
    /// made active, a placement after a load (`ApplyAllEffects` 0x007A17D0's walk). What was made once is not made
    /// twice: a death does not make its holder die again. A visual refused for the holder's level of detail is
    /// refused here too, and the walk drops it ([`super::suspend::apply_listed_effect`]).
    Again,
}

/// What an apply made of an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Applied {
    /// It is on the holder (the exe's answer 0).
    Stands,
    /// An engine type on an inactive holder: nothing was run, the effect is listed valid, and its step runs when the
    /// holder's effects are applied again (the answer 0 without the handler's call, 0x007A0F0A).
    Waits,
    /// It does not hold and is marked invalid (the answers 1 and 3).
    Refused,
}

/// The effect events being run at once, kept on the world because each runs in its own nested
/// `Functions` (and through `HandleEvent`, which hands a copy of the event on to rules_core), so
/// nothing on the script's own `Functions` or event reaches back to the code that raised it.
///
/// `valid` is the validity of the effect whose APPLY_EFFECT (or REMOVE_EFFECT) event is running:
/// set TRUE before the event, written by `SetIsCurrentEffectValid` (the exe writes the effect's
/// own invalid word, `ScriptCommand::SETISCURRENTEFFECTVALID` 0x00660580), read after it. Each raise
/// saves the one before and restores it, so an effect applied from inside another's handler has its
/// own. None while no effect event runs: then `SetIsCurrentEffectValid` marks only the effect of the
/// caller's own current event, which no raise reads.
#[derive(Debug, Default, bevy_ecs::resource::Resource)]
pub struct Running {
    pub(crate) valid: Option<bool>,
    /// The effects whose REMOVE_EFFECT is running (holder, id): a handler removing its own effect
    /// again raises nothing more.
    pub(super) removing: Vec<(u32, i32)>,
    /// The holders whose keep byte (+5) is set: `SEffectsHolder::RemoveAllEffects` (0x007A1710) sets it round its walk
    /// (0x007A171F, cleared at 0x007A1730), and RemoveItemVisualEffect and RemoveAllItemVisualEffects (0x006748B1,
    /// 0x00674953: the item's +0x75) round theirs. `RemoveVisualEffect` (0x007A0150) hands it to the visual's removal
    /// as `immediate`.
    pub(super) keeping: Vec<u32>,
    pub(super) depth: u32,
    pub(super) walk: super::manager::WalkScratch,
    pub(super) release_flags: Vec<i32>,
    /// The last effect id given ([`EffectData::id`], [`super::record::effect_counter`]).
    pub(crate) last_id: i32,
}

/// Runs an APPLY_EFFECT or REMOVE_EFFECT event (`event`, made for `effect`) at once on the holder's own script, and
/// says whether the effect still holds after: true unless the script called `SetIsCurrentEffectValid(FALSE)`. The
/// runner, the holder's slot 0x28, makes the object the event's target. A failing script is logged, not passed on:
/// the script that applied or removed the effect goes on. Past [`DEPTH`] events inside one another the event is not
/// run and the effect does not hold.
fn raise_effect_event(game: &mut Game<'_>, object: u32, event: EventData) -> bool {
    let kind = event.kind;
    let effect = &event.effects[0];
    let (id, effect_type) = (effect.id, effect.kind);
    if game.world.effect_events().depth >= DEPTH {
        game.note(format!(
            "effect {id} ({effect_type}) on {object}: event {kind} raised {DEPTH} deep, not run"
        ));
        return false;
    }
    let previous = game.world.effect_events_mut().valid.replace(true);
    game.world.effect_events_mut().depth += 1;
    let result = crate::scripting::delivery::run_on_object(game, object, event);
    game.world.effect_events_mut().depth -= 1;
    let valid = std::mem::replace(&mut game.world.effect_events_mut().valid, previous).unwrap_or(true);
    if let Err(error) = result {
        game.note(format!(
            "effect {id} ({effect_type}) on {object}: event {kind}: {error}"
        ));
    }
    valid
}

/// The effect of the event the calling object's script is handling, for GetCurrentEffect and
/// SetIsCurrentEffectValid (`ScriptCommand::GETCURRENTEFFECT` 0x006604D0, `SETISCURRENTEFFECTVALID` 0x00660580):
/// the effect of the caller's own current event where that is an APPLY_EFFECT or a REMOVE_EFFECT (0x00660545);
/// none for a caller that keeps no current event (the party, a world map, a pin).
pub(crate) fn current_effect(world: &World, caller: u32) -> Option<&EffectData> {
    world
        .kept_script_state(caller)?
        .current_event
        .as_ref()
        .filter(|e| e.kind == EVENT_APPLY || e.kind == EVENT_REMOVE)
        .and_then(|e| e.effects.first())
}

/// Whether `e` is a simulated death and no death holds its holder down already: no valid death effect owns its
/// animation and it lists no valid simulated death (`SEffectsHolder::HasTopDeathEffect` 0x0079F4A0 and
/// `EffectsHolder::HasSimulateDeath`, asked at 0x007A1210 by the apply and at 0x007A0992 by the removal). A simulated
/// death calls the holder's death hook, and its removal the revival, only then.
fn is_lone_simulated_death(world: &World, holder: u32, e: &EffectData) -> bool {
    e.kind == TYPE_SIMULATE_DEATH
        && world
            .effects(holder)
            .is_some_and(|o| !has_top_death_effect(o, false) && !has_simulate_death(o))
}
