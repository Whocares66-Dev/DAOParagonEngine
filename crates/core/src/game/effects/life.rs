//! An effect's life on its holder: handed over, applied or refused, listed, ended, dropped.
//!
//! An effect is a record that says "this is on you now": a burning, a paralysis, a death, a glow. A script (or the
//! engine) makes one and hands it to a holder, a creature, a placeable, an item, or an area for an effect at a place.
//! From then on this module decides what becomes of it. The engine itself knows what to do for only a dozen types (a
//! visual, a camera shake, the death, a paralysis, a change of movement rate or fade...); what every other type means is
//! the scripts', which are told when it is applied and when it is removed and may refuse it.
//!
//! What this holds: nothing of its own. The effects are the holder's list ([`super::EffectList`]); an effect's state
//! in its life is its `invalid` mark: clear while it is on the holder, set from the moment it is refused or its removal
//! begins. An invalid effect stays listed until its holder's next update drops it ([`super::age`]), and every query
//! passes over it meanwhile.
//!
//! What happens, in order:
//! 1. **Handed over** ([`hold_effect`](crate::game::effects::life::hold_effect)). A second death on a holder that has one is refused unapplied.
//!    Anything else is applied (2), and then listed whatever the apply said: a refused effect is listed too, invalid.
//! 2. **Applied** ([`apply_effect`](crate::game::effects::life::apply_effect)): an effect of no type is refused; a type the table says the camera
//!    follows puts its holder on the camera's list; then
//!    - an engine type ([`EngineType`]) has its own step run, and that step's answer is the apply's; on an inactive
//!      holder nothing is run, and the effect waits, valid, for the holder's effects to be applied again;
//!    - any other type is the scripts' ([`apply_scripted_type`](crate::game::effects::life::apply_scripted_type)): a sync effect that cannot play is
//!      refused ([`sync_pair::refused`]); the holder's script runs APPLY_EFFECT, and may refuse it; its visual is
//!      started; its clip's length becomes or lengthens its duration; it is queued as the holder's animation; and
//!      a sync effect's part of its pair's animation is started ([`sync_pair::start`]).
//! 3. **Ended** ([`end_effect`](crate::game::effects::life::end_effect), by a removal a script asks for or by its time running out): the effect is
//!    marked invalid first, then removed (4). It stays listed, to be dropped by its holder's next update; only on a
//!    holder that is being emptied at once is it dropped now.
//! 4. **Removed** ([`remove`](crate::game::effects::life::remove), the undoing of an apply, which an end runs once and a suspended holder runs
//!    for every effect it keeps): the camera lets go of the holder; an engine type's own removal runs; any other type
//!    has the holder's script run REMOVE_EFFECT, its visual stopped, what a sync effect took of the holder given back
//!    ([`sync_pair::release`]), and a simulated death's holder revived.
//!
//! The removals a script or a rule asks for ([`remove_effect`](crate::game::effects::life::remove_effect), [`remove_effects_where`](crate::game::effects::life::remove_effects_where),
//! [`remove_matching_effects`](crate::game::effects::life::remove_matching_effects), [`remove_effect_by_id`]) are all step 3 on the effects they pick, and none
//! of them takes an equipped, innate or death effect unless told to.
//!
//! In the exe: `SEffectsHolder::AddEffect` 0x007A1A20 and `EffectsManager::AddEffect` 0x007A1920 (1);
//! `EffectsManager::ApplyEffect` 0x007A0E30 with its table of apply handlers (`InitHandlerTables` 0x007A1820),
//! `ApplyDeathEffectHandler` 0x007A12E0, `ApplyParalyze` 0x007A05B0, `ApplyCameraShake` 0x0079F300 and
//! `RaiseApplyEffect` 0x0079FE90 (2); `EndEffect` 0x007A0A90 (3); `RemoveEffect` 0x007A08E0 with the table of remove
//! handlers and `RaiseRemoveEffect` 0x007A0840 (4); `EffectsHolder::RemoveMatchingEffects` 0x007A0C90 and
//! `SEffectsHolder::RemoveEffectById` 0x007A1740 (the removals). The exe's answers 0, 1 and 3 are [`Applied`] for an
//! apply and [`Walked`] for an end.

use super::animation::{DEATH_PRIORITY, PARALYZE_FLAGS, PARALYZE_PRIORITY};
use super::death::{TYPE_SIMULATE_DEATH, get_death_animation};
use super::death::{has_simulate_death, has_top_death_effect};
use super::manager::{Callback, EffectFilter, Test, Walked, place_of};
use super::shimmer::{self, MarkerApplied};
use super::sync_pair;
use super::totals::{self, Change};
use super::visuals::{self, VisualApplied};
use super::{
    DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_TEMPORARY, EffectData, EffectList, TABLE_EFFECTS,
    TYPE_UPKEEP,
};
use crate::game::Game;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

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
    pub(super) fn of(effect_type: i32) -> Option<EngineType> {
        match effect_type {
            1 => Some(EngineType::Nothing),
            shimmer::TYPE_INTERACTIVE_MARKER => Some(EngineType::Marker),
            super::TYPE_VISUAL_EFFECT => Some(EngineType::Visual),
            super::TYPE_AOE => Some(EngineType::AreaOfEffect),
            TYPE_CAMERA_SHAKE => Some(EngineType::CameraShake),
            super::TYPE_DEATH => Some(EngineType::Death),
            super::animation::TYPE_PARALYZE => Some(EngineType::Paralysis),
            totals::TYPE_MOVEMENT_RATE | totals::TYPE_ALPHA | totals::TYPE_MOVEMENT_RATE_DEBUFF => {
                Some(EngineType::Total)
            }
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

/// Which apply of an effect this is ([`apply_effect`](crate::game::effects::life::apply_effect)).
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
#[derive(Debug, Default)]
pub(crate) struct Running {
    pub(crate) valid: Option<bool>,
    /// The effects whose REMOVE_EFFECT is running (holder, id): a handler removing its own effect
    /// again raises nothing more.
    pub(super) removing: Vec<(u32, i32)>,
    /// The holders whose keep byte (+5) is set: `SEffectsHolder::RemoveAllEffects` (0x007A1710) sets it round its walk
    /// (0x007A171F, cleared at 0x007A1730), and RemoveItemVisualEffect and RemoveAllItemVisualEffects (0x006748B1, 0x00674953:
    /// the item's +0x75) round theirs. `RemoveVisualEffect` (0x007A0150) hands it to the visual's removal as `immediate`.
    pub(super) keeping: Vec<u32>,
    pub(super) depth: u32,
    /// The last effect id given ([`EffectData::id`], [`super::record::effect_counter`]).
    pub(crate) last_id: i32,
}

/// Puts an effect on an object as the script command ApplyEffectOnObject does (its tail, 0x0065CAFB to 0x0065CB07):
/// only a creature, a placeable, an item or an area of effect takes one; for any other object the effect is dropped.
/// The engine's own adds to those classes come this way too.
pub(crate) fn apply_effect_on_object(game: &mut Game<'_>, target: u32, e: EffectData) {
    let takes_effects = game.world.get(target).is_some_and(|o| {
        matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Item | ObjectType::AreaOfEffect
        )
    });
    if takes_effects {
        hold_effect(game, target, e);
    }
}

/// Hands an effect to its holder (an object, or an area for an effect at a location): applied unless it is invalid
/// already or a second death, then listed whatever became of it (`EffectsManager::AddEffect` 0x007A1920; the list's
/// add `EffectList::AddEffect` 0x00A64900, then the holder's slot 0x34).
pub(crate) fn hold_effect(game: &mut Game<'_>, holder: u32, mut e: EffectData) {
    let Some(listed) = game.world.effects(holder) else {
        return;
    };
    // Whatever the apply answers, the effect is listed: a refused one invalid, as the apply leaves it.
    if e.invalid || is_second_death(listed, &e) {
        e.invalid = true;
    } else {
        apply_effect(game, holder, &mut e, Notify::Told, Applying::HandedOver);
    }
    let Some(listed) = game.world.effects_mut(holder) else {
        return;
    };
    e.top_skipped = e.invalid; // an effect listed invalid does not become the list's top (0x00A6492B)
    listed.list.push(e);
    crate::game::creature_update::mark_effects_dirty(game.world, holder);
}

/// Applies an effect to its holder: step 2 of the module's head (`EffectsManager::ApplyEffect` 0x007A0E30). The
/// effect is not on the holder's list yet when it is handed over ([`Applying`]: or it is, applied again with the
/// holder's other effects); [`Notify`] says whether the holder's script hears of the apply.
pub(super) fn apply_effect(
    game: &mut Game<'_>,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
    applying: Applying,
) -> Applied {
    if e.invalid || e.kind == 0 {
        e.invalid = true; // 0x007A0E80
        return Applied::Refused;
    }
    follow_with_camera(game.world, game.tables, holder, e);
    let engine_type = EngineType::of(e.kind);
    let applied = match engine_type {
        Some(_) if !runs_engine_effects(game.world, holder) => return Applied::Waits,
        Some(engine_type) => apply_engine_type(game, engine_type, holder, e, notify, applying),
        None => apply_scripted_type(game, holder, e, notify),
    };
    if applied == Applied::Refused {
        e.invalid = true;
    }
    applied
}

/// A type whose effects.gda row sets `CameraFollow` puts its holder on the explore camera's follow list, and the
/// effect is marked so that its removal takes the holder off again (0x007A0EA4 to 0x007A0EE3, before the type's own
/// step and whether or not the holder is active).
fn follow_with_camera(world: &mut World, tables: Option<&dyn Data>, holder: u32, e: &mut EffectData) {
    let follows = tables
        .and_then(|d| d.m2da_int(TABLE_EFFECTS, "CameraFollow", e.kind, ""))
        .is_some_and(|f| f != 0);
    if follows {
        world.interface_mut().camera_followed.push(holder);
        e.engine.set(CAMERA_FOLLOWS_MARK, 1);
    }
}

/// Whether the holder of id `holder` is active, which an engine type's step waits for (the holder's slot 0x6C:
/// `CCObject::IsActive` 0x00699FA0 for every object class, the active byte set and no deactivation pending; always true
/// for an area, `Stub::ReturnTrue` 0x004137C0). False for an id naming no object.
fn runs_engine_effects(world: &crate::world::World, holder: u32) -> bool {
    world.get(holder).is_some_and(|o| o.kind == ObjectType::Area)
        || world.activity(holder).is_some_and(|a| a.is_active())
}

/// The engine's own step for an effect of one of its types, whose answer is the apply's (the call through the
/// table at 0x007A0F18).
fn apply_engine_type(
    game: &mut Game<'_>,
    engine_type: EngineType,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
    applying: Applying,
) -> Applied {
    match engine_type {
        EngineType::Nothing => Applied::Stands,
        EngineType::Marker => match shimmer::apply_marker(game.world, holder, e) {
            MarkerApplied::Stands => Applied::Stands,
            MarkerApplied::Refused => Applied::Refused,
        },
        EngineType::Visual => apply_visual(game.world, holder, e, applying),
        EngineType::AreaOfEffect
            if crate::game::combat::aoe::apply_area_of_effect(game.world, game.tables(), holder, e, notify)
                .refuses() =>
        {
            Applied::Refused
        }
        EngineType::AreaOfEffect => Applied::Stands,
        EngineType::CameraShake => apply_camera_shake(game.world, holder, e),
        EngineType::Death => apply_death(game, holder, e, notify, applying),
        EngineType::Paralysis => apply_paralysis(game, holder, e),
        EngineType::Total => {
            totals::recompute(game.world, holder, e, Change::Applied);
            Applied::Stands
        }
    }
}

/// A visual effect's step: its visual made ([`visuals::make`], `EffectsManager::ApplyVisualEffect` 0x007A00A0). An
/// effect whose visual is refused for the holder's level of detail is refused with it (the answer 1 at 0x007A00E4),
/// handed over or applied again with the holder's other effects: the first lists it invalid (`AddEffect` 0x007A1920),
/// the second takes it off the list (the walk's drop, [`super::suspend::apply_listed_effect`]). One that has its
/// visual, or is left under a death, stands.
fn apply_visual(world: &mut World, holder: u32, e: &mut EffectData, applying: Applying) -> Applied {
    match visuals::make(world, holder, e) {
        VisualApplied::Refused => Applied::Refused,
        // An effect handed over with its visual made already (a copy of one that is on a holder) is shown on this
        // holder too; the exe leaves it with the first holder's visual.
        VisualApplied::Kept if applying == Applying::HandedOver => {
            visuals::show(world, holder, e);
            Applied::Stands
        }
        _ => Applied::Stands,
    }
}

/// The death's step (`EffectsManager::ApplyDeathEffectHandler` 0x007A12E0): the effect is made a death (its duration
/// type, the priority that outranks every animation, the death's animation; an unsynchronised death marked for the
/// execute-effect command, engine int 3), the holder's script is told and may refuse it; if it stands the holder's
/// innate visuals are stopped and the death is queued as its animation. The creature's dying itself
/// ([`apply_death_natively`](crate::game::effects::death::apply_death_natively)) is begun once, not when the holder's effects are applied again.
fn apply_death(game: &mut Game<'_>, holder: u32, e: &mut EffectData, notify: Notify, applying: Applying) -> Applied {
    e.duration_type = DURATION_DEATH;
    e.priority = DEATH_PRIORITY;
    let row = e.script.get(super::death::DEATH_ROW);
    let unsync = e.script.get(super::death::DEATH_SYNC) == 0;
    e.animation = get_death_animation(game.tables, row, unsync, false);
    if unsync {
        e.engine.set(super::death::ENGINE_INT_UNSYNC, 1);
    }
    raise_apply_effect(game, holder, e, notify);
    if e.invalid {
        return Applied::Refused; // the test at 0x007A137B
    }
    if applying == Applying::Again {
        super::death::stop_innate_visuals(game.world, holder);
    } else {
        super::death::apply_death_natively(game.world, holder, e.creator);
    }
    super::animation::execute_effect(game, holder, e);
    Applied::Stands
}

/// A paralysis's step (`EffectsManager::ApplyParalyze` 0x007A05B0): the effect is given the flags that disable its
/// holder and the priority just under a death's (the engine reads no table row for its own types), its visual is
/// started, and it is queued as the holder's animation.
fn apply_paralysis(game: &mut Game<'_>, holder: u32, e: &mut EffectData) -> Applied {
    e.flags = PARALYZE_FLAGS;
    e.priority = PARALYZE_PRIORITY;
    visuals::make_named(game.world, holder, e);
    super::animation::execute_effect(game, holder, e);
    Applied::Stands
}

/// The apply of a type that is the scripts' (the second branch of `ApplyEffect` 0x007A0E30, from 0x007A0F21): the
/// sync refusal; the script's event with the visual's start and, for an upkeep effect, the holder's upkeep cost;
/// the clip's length; and, for an effect still valid, the holder's animation and a sync effect's start.
fn apply_scripted_type(game: &mut Game<'_>, holder: u32, e: &mut EffectData, notify: Notify) -> Applied {
    if super::sync_pair::refused(game, holder, e) {
        e.invalid = true;
    } else {
        raise_apply_effect(game, holder, e, notify);
        // The upkeep cost counts an effect its script has just refused too: the exe tests the invalid mark no more
        // after the event (0x007A1114).
        if e.kind == TYPE_UPKEEP {
            totals::recompute(game.world, holder, e, Change::Applied);
        }
    }
    // The clip's length is taken for an effect refused above as well (0x007A11DC comes before the test at
    // 0x007A1260); an instant effect whose type the holder already lists is refused here.
    let animated = super::animation::animate_effect(game.world, game.tables, holder, e);
    if e.invalid || !animated {
        return Applied::Refused;
    }
    if is_lone_simulated_death(game.world, holder, e) {
        super::death::on_death(game.world, holder); // the holder's slot 0x78, 0x007A1226
    }
    super::animation::execute_effect(game, holder, e); // the holder's slot 0x1C, 0x007A129E
    super::sync_pair::start(game.world, game.tables, holder, e, notify);
    Applied::Stands
}

/// Tells the holder's script of an effect being applied, which may mark it invalid, then starts the effect's visual
/// (`EffectsHolder::RaiseApplyEffect` 0x0079FE90: EVENT_TYPE_APPLY_EFFECT unless the holder's notify byte is off,
/// 0x0079FEB2, then `StartEffectVisual` at 0x007A0078 whatever the script said: an invalid effect has its visual's
/// row cleared there).
fn raise_apply_effect(game: &mut Game<'_>, holder: u32, e: &mut EffectData, notify: Notify) {
    if notify == Notify::Told
        && !raise_effect_event(
            game,
            holder,
            e,
            crate::scripting::event_types::apply_effect::applying(e.clone()),
        )
    {
        e.invalid = true;
    }
    visuals::make_named(game.world, holder, e);
}

/// Ends a holder's valid effect of an id, as a script's RemoveEffect does. One not there, or already ended, is left
/// alone.
pub(crate) fn remove_effect(game: &mut Game<'_>, holder: u32, id: i32) {
    if end_effect(game, holder, id, Notify::Told) == Walked::Drop {
        drop_ended_effect(game.world, holder, id);
    }
}

/// Ends the effects of a holder that a test picks: never one already ended, nor an equipped, innate or death
/// effect.
pub(crate) fn remove_effects_where(game: &mut Game<'_>, holder: u32, pick: impl Fn(&EffectData) -> bool) {
    let pick = |e: &EffectData| pick(e);
    let filter = EffectFilter::default()
        .require(Test::Invalid(false))
        .require(Test::When(&pick));
    remove_matching_effects(game, holder, filter, false);
}

/// Ends the effects of a holder that a filter matches (`EffectsHolder::RemoveMatchingEffects` 0x007A0C90, the
/// manager's `EndMatchingEffects` 0x007A0AF0 under it). The effects that are part of what the holder is or wears are
/// spared unless `include_protected`: the equipped (4), the innate (5) and the death (6).
pub(crate) fn remove_matching_effects(
    game: &mut Game<'_>,
    holder: u32,
    filter: EffectFilter<'_>,
    include_protected: bool,
) {
    let filter = if include_protected {
        filter
    } else {
        filter
            .exclude(Test::DurationType(DURATION_DEATH))
            .exclude(Test::DurationType(DURATION_INNATE))
            .exclude(Test::DurationType(DURATION_EQUIPPED))
    };
    super::manager::for_each_matching_effect(game, holder, &filter, Callback::End, Notify::Told);
}

/// Ends the holder's first valid effect of an id ([`end_listed_effect`] on it), for a caller that names the effect by
/// its id alone.
pub(super) fn end_effect(game: &mut Game<'_>, holder: u32, id: i32, notify: Notify) -> Walked {
    let Some(at) = game
        .world
        .effects(holder)
        .and_then(|listed| listed.list.iter().position(|e| e.id == id && !e.invalid))
    else {
        return Walked::Keep;
    };
    end_listed_effect(game, holder, id, at, notify)
}

/// Ends the effect the holder lists at `at` under `id`, if it is still valid: step 3 of the module's head
/// (`EffectsManager::EndEffect` 0x007A0A90, which is given the effect itself, so a walk ends the copy it reached and
/// never another listed under the same id: a copy keeps its id). The effect is invalid from before its removal runs,
/// so its REMOVE_EFFECT script and every query see it so. The answer says whether the caller's walk takes it off the
/// list now ([`Walked::Drop`]: only on a holder whose immediate byte is set, 0x007A0AC1) or leaves it for the
/// holder's next update.
///
/// Not ported: the undo (a removal answering other than 1 puts the invalid mark back, 0x007A0AD8); every removal
/// the exe installs, and the scripted path, answers 1.
pub(super) fn end_listed_effect(game: &mut Game<'_>, holder: u32, id: i32, at: usize, notify: Notify) -> Walked {
    if game.world.effect_events.removing.contains(&(holder, id)) {
        return Walked::Keep;
    }
    let Some(at) = place_of(game.world, holder, id, at) else {
        return Walked::Keep;
    };
    let Some(e) = game
        .world
        .effects_mut(holder)
        .and_then(|listed| listed.list.get_mut(at))
    else {
        return Walked::Keep;
    };
    // Nothing is done to an effect already invalid (0x007A0A9E).
    if e.invalid {
        return Walked::Keep;
    }
    e.invalid = true;
    remove(game, holder, id, at, notify);
    crate::game::creature_update::mark_effects_dirty(game.world, holder); // the holder's slot 0x34, 0x007A0ABE
    if game.world.effect_events.keeping.contains(&holder) {
        Walked::Drop
    } else {
        Walked::Keep
    }
}

/// Undoes the apply of the effect the holder lists at `at` under `id`: step 4 of the module's head
/// (`EffectsManager::RemoveEffect` 0x007A08E0). The effect itself is left as it is, on the list: an end has marked
/// it invalid before, and a holder being suspended keeps it valid, to apply it again.
pub(super) fn remove(game: &mut Game<'_>, holder: u32, id: i32, at: usize, notify: Notify) {
    let Some(e) = listed(game.world, holder, id, at).cloned() else {
        return;
    };
    if e.engine.get(CAMERA_FOLLOWS_MARK) == 1 {
        game.world.interface_mut().camera_followed.retain(|&c| c != holder); // 0x007A0928
    }
    match EngineType::of(e.kind) {
        Some(engine_type) => remove_engine_type(game, engine_type, holder, id, at, &e, notify),
        None => remove_scripted_type(game, holder, id, at, e, notify),
    }
}

/// The engine's own removal for an effect of one of its types (the call through the table at 0x007A096A).
fn remove_engine_type(
    game: &mut Game<'_>,
    engine_type: EngineType,
    holder: u32,
    id: i32,
    at: usize,
    e: &EffectData,
    notify: Notify,
) {
    match engine_type {
        EngineType::Nothing | EngineType::CameraShake => {}
        // `RemoveVisualEffect` 0x007A0150, for a paralysis through `RemoveParalyze` 0x007A05F0.
        EngineType::Marker | EngineType::Visual | EngineType::Paralysis => {
            visuals::stop_listed(game.world, holder, id, at);
        }
        // `RemoveAreaOfEffect` 0x007A0520: the visual stopped, the object the apply made asked to end, and the
        // effect's link to it cleared (0x007A0588).
        EngineType::AreaOfEffect => {
            visuals::stop_listed(game.world, holder, id, at);
            let mut unlinked = e.clone();
            crate::game::combat::aoe::remove_area_of_effect(game.world, &mut unlinked);
            if let Some(listed) = listed_mut(game.world, holder, id, at) {
                listed.script.set_objects(unlinked.script.objects().to_vec());
            }
        }
        // `RemoveDeathEffectHandler` 0x007A1410: the script told, then the holder's innate visuals shown again.
        EngineType::Death => {
            raise_remove_effect(game, holder, e, at, notify);
            super::death::restart_innate_visuals(game, holder, notify);
        }
        EngineType::Total => totals::recompute(game.world, holder, e, Change::Removed),
    }
}

/// The removal of a type that is the scripts' (`RemoveEffect` from 0x007A0975): the script told and the visual
/// stopped; what a sync effect took of the holder given back (the holder's slot 0x74, which clears the marks on
/// the effect, written back to the listed one); a
/// simulated death's holder revived unless a death or another simulated death still holds it down (the holder's
/// slot 0x7C, 0x007A09B0); an upkeep effect's cost taken out of the holder's total.
fn remove_scripted_type(game: &mut Game<'_>, holder: u32, id: i32, at: usize, mut e: EffectData, notify: Notify) {
    raise_remove_effect(game, holder, &e, at, notify);
    sync_pair::release(game.world, game.tables, holder, &mut e);
    if let Some(listed) = listed_mut(game.world, holder, id, at) {
        listed.engine.set_flags(e.engine.flags().to_vec());
    }
    if is_lone_simulated_death(game.world, holder, e) {
        super::death::on_revive(game.world, holder);
    }
    if e.kind == TYPE_UPKEEP {
        totals::recompute(game.world, holder, &e, Change::Removed);
    }
}

/// Tells the holder's script of the effect `e`, listed at `at`, being removed, then stops that effect's visual
/// (`EffectsManager::RaiseRemoveEffect` 0x007A0840: EVENT_TYPE_REMOVE_EFFECT unless the holder's notify byte is
/// off, 0x007A0874, then `RemoveVisualEffect` at 0x007A08C0 either way).
pub(super) fn raise_remove_effect(game: &mut Game<'_>, holder: u32, e: &EffectData, at: usize, notify: Notify) {
    if notify == Notify::Told {
        game.world.effect_events.removing.push((holder, e.id));
        raise_effect_event(
            game,
            holder,
            e,
            crate::scripting::event_types::remove_effect::removing(e.clone()),
        );
        game.world.effect_events.removing.retain(|&r| r != (holder, e.id));
    }
    visuals::stop_listed(game.world, holder, e.id, at);
}

/// Takes an ended effect off its holder's list (`EffectList::RemoveEffect` 0x00A64840, then the holder's slot
/// 0x34): what the holder's update does for every invalid effect, and a removal does at once on a holder that is
/// being emptied.
pub(crate) fn drop_ended_effect(world: &mut World, holder: u32, id: i32) {
    let Some(listed) = world.effects_mut(holder) else {
        return;
    };
    let Some(at) = listed.list.iter().position(|x| x.id == id && x.invalid) else {
        return;
    };
    super::animation::remove_effect(listed, at);
    crate::game::creature_update::mark_effects_dirty(world, holder);
}

/// Runs an APPLY_EFFECT or REMOVE_EFFECT event (`event`, made for `effect`) at once on the holder's own script, and
/// says whether the effect still holds after: true unless the script called `SetIsCurrentEffectValid(FALSE)`. The
/// runner, the holder's slot 0x28, makes the object the event's target. A failing script is logged, not passed on:
/// the script that applied or removed the effect goes on. Past [`DEPTH`] events inside one another the event is not
/// run and the effect does not hold.
pub(super) fn raise_effect_event(game: &mut Game<'_>, object: u32, effect: &EffectData, event: EventData) -> bool {
    let kind = event.kind;
    if game.world.effect_events.depth >= DEPTH {
        game.note(format!(
            "effect {} ({}) on {object}: event {kind} raised {DEPTH} deep, not run",
            effect.id, effect.kind
        ));
        return false;
    }
    let previous = game.world.effect_events.valid.replace(true);
    game.world.effect_events.depth += 1;
    let result = crate::scripting::delivery::run_on_object(game, object, event);
    game.world.effect_events.depth -= 1;
    let valid = std::mem::replace(&mut game.world.effect_events.valid, previous).unwrap_or(true);
    if let Err(error) = result {
        game.note(format!(
            "effect {} ({}) on {object}: event {kind}: {error}",
            effect.id, effect.kind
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

/// Whether an effect handed to a holder is a second death: a death-duration effect for a holder that lists a valid
/// one (`AddEffect` 0x007A1920, the collection at 0x007A1960). The duration type asked is the one the effect comes
/// with, before the death's own step makes every death effect one.
fn is_second_death(holder: &EffectList, e: &EffectData) -> bool {
    e.duration_type == DURATION_DEATH && holder.valid().any(|x| x.duration_type == DURATION_DEATH)
}

/// A temporary camera shake applied (`EffectsManager::ApplyCameraShake` 0x0079F300 through `CCObject::ApplyCameraShake`
/// 0x00695FE0): told to the host ([`crate::world::World::tell`]), which starts the shake
/// ([`crate::camera::camera_rig::CameraShake::apply_camera_shake`]). The host reads it as a message.
#[derive(Clone, Debug, bevy_ecs::message::Message)]
pub struct CameraShakeApplied {
    /// The effect's holder.
    pub holder: u32,
    /// The effect: its duration in its +0x2C, the shake's four floats in its script arguments.
    pub effect: EffectData,
}

/// A screen shake's step (`EffectsManager::ApplyCameraShake` 0x0079F300): only a temporary shake is carried out, handed
/// to the camera with the effect (the holder's slot 0x48; the host plays the [`CameraShakeApplied`] told). A shake of any other
/// duration type is refused. A shake has no removal: it runs for its own time.
fn apply_camera_shake(world: &mut World, holder: u32, e: &EffectData) -> Applied {
    if e.duration_type != DURATION_TEMPORARY {
        return Applied::Refused;
    }
    world.tell(CameraShakeApplied {
        holder,
        effect: e.clone(),
    });
    Applied::Stands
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

/// Ends a holder's effect of an id unless it is equipped, innate or the death's (`SEffectsHolder::RemoveEffectById`
/// 0x007A1740: `RemoveMatchingEffects` with the id and the protected durations spared, 0x007A179C).
pub(crate) fn remove_effect_by_id(game: &mut Game<'_>, holder: u32, id: i32) {
    remove_matching_effects(game, holder, EffectFilter::default().require(Test::Id(id)), false);
}

/// The effect a walk or an end is at, as the holder lists it now ([`place_of`]).
fn listed(world: &World, holder: u32, id: i32, at: usize) -> Option<&EffectData> {
    let place = place_of(world, holder, id, at)?;
    world.effects(holder)?.list.get(place)
}

/// [`listed`], to write what a removal changes of the effect.
fn listed_mut(world: &mut World, holder: u32, id: i32, at: usize) -> Option<&mut EffectData> {
    let place = place_of(world, holder, id, at)?;
    world.effects_mut(holder)?.list.get_mut(place)
}
