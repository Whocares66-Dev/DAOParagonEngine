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
//! 1. **Handed over** ([`Functions::hold_effect`]). A second death on a holder that has one is refused unapplied.
//!    Anything else is applied (2), and then listed whatever the apply said: a refused effect is listed too, invalid.
//! 2. **Applied** ([`Functions::apply_effect`]): an effect of no type is refused; a type the table says the camera
//!    follows puts its holder on the camera's list; then
//!    - an engine type ([`EngineType`]) has its own step run, and that step's answer is the apply's; on an inactive
//!      holder nothing is run, and the effect waits, valid, for the holder's effects to be applied again;
//!    - any other type is the scripts' ([`Functions::apply_scripted_type`]): a sync effect that cannot play is
//!      refused ([`sync_pair::refused`]); the holder's script runs APPLY_EFFECT, and may refuse it; its visual is
//!      started; its clip's length becomes or lengthens its duration; it is queued as the holder's animation; and
//!      a sync effect's part of its pair's animation is started ([`sync_pair::start`]).
//! 3. **Ended** ([`Functions::end_effect`], by a removal a script asks for or by its time running out): the effect is
//!    marked invalid first, then removed (4). It stays listed, to be dropped by its holder's next update; only on a
//!    holder that is being emptied at once is it dropped now.
//! 4. **Removed** ([`Functions::remove`], the undoing of an apply, which an end runs once and a suspended holder runs
//!    for every effect it keeps): the camera lets go of the holder; an engine type's own removal runs; any other type
//!    has the holder's script run REMOVE_EFFECT, its visual stopped, what a sync effect took of the holder given back
//!    ([`sync_pair::release`]), and a simulated death's holder revived.
//!
//! The removals a script or a rule asks for ([`Functions::remove_effect`], [`Functions::remove_effects_where`],
//! [`Functions::remove_matching_effects`], [`remove_effect_by_id`]) are all step 3 on the effects they pick, and none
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
use super::death::has_top_death_effect;
use super::death::{TYPE_SIMULATE_DEATH, get_death_animation};
use super::manager::{Callback, EffectFilter, Test, Walked, place_of};
use super::shimmer::{self, MarkerApplied};
use super::sync_pair;
use super::totals::{self, Change};
use super::visuals::{self, VisualApplied};
use super::{
    DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_TEMPORARY, EffectData, TABLE_EFFECTS, TYPE_UPKEEP, put,
};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::{Object, ObjectType};

/// script.ldf's `EVENT_TYPE_APPLY_EFFECT` and `EVENT_TYPE_REMOVE_EFFECT`.
pub(crate) const EVENT_APPLY: i32 = 33;
pub(crate) const EVENT_REMOVE: i32 = 34;

/// How deep effect events may raise one another before the next is dropped.
pub(super) const DEPTH: u32 = 32;

/// script.ldf's `EFFECT_TYPE_CAMERA_SHAKE`.
pub(super) const TYPE_CAMERA_SHAKE: i32 = 6;

/// The engine flag an effect carries while its holder is on the explore camera's follow list for it (flag 3, set at
/// 0x007A0EE3 and read by the removal at 0x007A090F). The death's end sets the same flag as it raises DEATH.
const CAMERA_FOLLOWS_MARK: usize = super::death::DEATH_RAISED_MARK;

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

/// Which apply of an effect this is ([`Functions::apply_effect`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applying {
    /// The effect is handed to its holder and not yet on its list (`EffectsManager::AddEffect` 0x007A1920).
    HandedOver,
    /// The effect is on the list and applied again with the holder's other effects: a resume, an object shown or
    /// made active, a placement after a load (`ApplyAllEffects` 0x007A17D0's walk). What was made once is not made
    /// twice: a visual refused for the holder's level of detail leaves the effect standing, and a death does not
    /// make its holder die again.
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

impl Functions<'_> {
    /// Puts an effect on an object as the script command ApplyEffectOnObject does (its tail, 0x0065CAFB to 0x0065CB07):
    /// only a creature, a placeable, an item or an area of effect takes one; for any other object the effect is dropped.
    /// The engine's own adds to those classes come this way too.
    pub(crate) fn apply_effect_on_object(&mut self, target: u32, e: EffectData) {
        let takes_effects = self.world.get(target).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Creature | ObjectType::Placeable | ObjectType::Item | ObjectType::AreaOfEffect
            )
        });
        if takes_effects {
            self.hold_effect(target, e);
        }
    }

    /// Hands an effect to its holder (an object, or an area for an effect at a location): applied unless it is invalid
    /// already or a second death, then listed whatever became of it (`EffectsManager::AddEffect` 0x007A1920; the list's
    /// add `EffectList::AddEffect` 0x00A64900, then the holder's slot 0x34).
    pub(crate) fn hold_effect(&mut self, holder: u32, mut e: EffectData) {
        let Some(o) = self.world.get(holder) else { return };
        // Whatever the apply answers, the effect is listed: a refused one invalid, as the apply leaves it.
        if e.invalid || is_second_death(o, &e) {
            e.invalid = true;
        } else {
            self.apply_effect(holder, &mut e, Notify::Told, Applying::HandedOver);
        }
        let Some(o) = self.world.get_mut(holder) else { return };
        e.top_skipped = e.invalid; // an effect listed invalid does not become the list's top (0x00A6492B)
        o.effects.list.push(e);
        crate::game::creature_update::mark_effects_dirty(self.world, holder);
    }

    /// Applies an effect to its holder: step 2 of the module's head (`EffectsManager::ApplyEffect` 0x007A0E30). The
    /// effect is not on the holder's list yet when it is handed over ([`Applying`]: or it is, applied again with the
    /// holder's other effects); [`Notify`] says whether the holder's script hears of the apply.
    pub(super) fn apply_effect(
        &mut self,
        holder: u32,
        e: &mut EffectData,
        notify: Notify,
        applying: Applying,
    ) -> Applied {
        if e.invalid || e.kind == 0 {
            e.invalid = true; // 0x007A0E80
            return Applied::Refused;
        }
        self.follow_with_camera(holder, e);
        let engine_type = EngineType::of(e.kind);
        let applied = match engine_type {
            Some(_) if !self.holder_is_active(holder) => return Applied::Waits,
            Some(engine_type) => self.apply_engine_type(engine_type, holder, e, notify, applying),
            None => self.apply_scripted_type(holder, e, notify),
        };
        if applied == Applied::Refused {
            e.invalid = true;
        }
        applied
    }

    /// A type whose effects.gda row sets `CameraFollow` puts its holder on the explore camera's follow list, and the
    /// effect is marked so that its removal takes the holder off again (0x007A0EA4 to 0x007A0EE3, before the type's own
    /// step and whether or not the holder is active).
    fn follow_with_camera(&mut self, holder: u32, e: &mut EffectData) {
        let follows = self
            .data
            .and_then(|d| d.m2da_int(TABLE_EFFECTS, "CameraFollow", e.kind, ""))
            .is_some_and(|f| f != 0);
        if follows {
            self.world.interface.camera_followed.push(holder);
            put(&mut e.engine.flags, CAMERA_FOLLOWS_MARK, 0, 1);
        }
    }

    /// Whether the holder is active, which an engine type's step waits for (the holder's slot 0x6C: `CCObject::IsActive`
    /// 0x00699FA0 for every object class, the active byte set and no deactivation pending; always true for an area,
    /// `Stub::ReturnTrue` 0x004137C0).
    fn holder_is_active(&self, holder: u32) -> bool {
        self.world
            .get(holder)
            .is_some_and(|o| o.kind == ObjectType::Area || o.is_active())
    }

    /// The engine's own step for an effect of one of its types, whose answer is the apply's (the call through the
    /// table at 0x007A0F18).
    fn apply_engine_type(
        &mut self,
        engine_type: EngineType,
        holder: u32,
        e: &mut EffectData,
        notify: Notify,
        applying: Applying,
    ) -> Applied {
        match engine_type {
            EngineType::Nothing => Applied::Stands,
            EngineType::Marker => match shimmer::apply_marker(self.world, holder, e) {
                MarkerApplied::Stands => Applied::Stands,
                MarkerApplied::Refused => Applied::Refused,
            },
            EngineType::Visual => self.apply_visual(holder, e, applying),
            EngineType::AreaOfEffect if self.apply_area_of_effect(holder, e, notify).refuses() => Applied::Refused,
            EngineType::AreaOfEffect => Applied::Stands,
            EngineType::CameraShake => apply_camera_shake(self.world, holder, e),
            EngineType::Death => self.apply_death(holder, e, notify, applying),
            EngineType::Paralysis => self.apply_paralysis(holder, e),
            EngineType::Total => {
                totals::recompute(self.world, holder, e, Change::Applied);
                Applied::Stands
            }
        }
    }

    /// A visual effect's step: its visual made ([`visuals::make`], `EffectsManager::ApplyVisualEffect` 0x007A00A0). An
    /// effect whose visual is refused for the holder's level of detail is refused with it, when it is handed over;
    /// applied again with the holder's other effects it stands whatever the answer.
    fn apply_visual(&mut self, holder: u32, e: &mut EffectData, applying: Applying) -> Applied {
        match visuals::make(self.world, holder, e) {
            VisualApplied::Refused if applying == Applying::HandedOver => Applied::Refused,
            // An effect handed over with its visual made already (a copy of one that is on a holder) is shown on this
            // holder too; the exe leaves it with the first holder's visual.
            VisualApplied::Kept if applying == Applying::HandedOver => {
                visuals::show_kept(self.world, holder, e);
                Applied::Stands
            }
            _ => Applied::Stands,
        }
    }

    /// The death's step (`EffectsManager::ApplyDeathEffectHandler` 0x007A12E0): the effect is made a death (its duration
    /// type, the priority that outranks every animation, the death's animation; an unsynchronised death marked for the
    /// execute-effect command, engine int 3), the holder's script is told and may refuse it; if it stands the holder's
    /// innate visuals are stopped and the death is queued as its animation. The creature's dying itself
    /// ([`Functions::apply_death_natively`]) is begun once, not when the holder's effects are applied again.
    fn apply_death(&mut self, holder: u32, e: &mut EffectData, notify: Notify, applying: Applying) -> Applied {
        e.duration_type = DURATION_DEATH;
        e.priority = DEATH_PRIORITY;
        let row = e.script.ints.first().copied().unwrap_or(0);
        let unsync = e.script.ints.get(1).copied().unwrap_or(0) == 0;
        e.animation = get_death_animation(self.data, row, unsync, false);
        if unsync {
            put(&mut e.engine.ints, super::death::ENGINE_INT_UNSYNC, 0, 1);
        }
        self.raise_apply_effect(holder, e, notify);
        if e.invalid {
            return Applied::Refused; // the test at 0x007A137B
        }
        if applying == Applying::Again {
            super::death::stop_innate_visuals(self.world, holder);
        } else {
            self.apply_death_natively(holder, e.creator);
        }
        self.execute_effect(holder, e);
        Applied::Stands
    }

    /// A paralysis's step (`EffectsManager::ApplyParalyze` 0x007A05B0): the effect is given the flags that disable its
    /// holder and the priority just under a death's (the engine reads no table row for its own types), its visual is
    /// started, and it is queued as the holder's animation.
    fn apply_paralysis(&mut self, holder: u32, e: &mut EffectData) -> Applied {
        e.flags = PARALYZE_FLAGS;
        e.priority = PARALYZE_PRIORITY;
        visuals::make_named(self.world, holder, e);
        self.execute_effect(holder, e);
        Applied::Stands
    }

    /// The apply of a type that is the scripts' (the second branch of `ApplyEffect` 0x007A0E30, from 0x007A0F21): the
    /// sync refusal; the script's event with the visual's start and, for an upkeep effect, the holder's upkeep cost;
    /// the clip's length; and, for an effect still valid, the holder's animation and a sync effect's start.
    fn apply_scripted_type(&mut self, holder: u32, e: &mut EffectData, notify: Notify) -> Applied {
        if sync_pair::refused(self, holder, e) {
            e.invalid = true;
        } else {
            self.raise_apply_effect(holder, e, notify);
            // The upkeep cost counts an effect its script has just refused too: the exe tests the invalid mark no more
            // after the event (0x007A1114).
            if e.kind == TYPE_UPKEEP {
                totals::recompute(self.world, holder, e, Change::Applied);
            }
        }
        // The clip's length is taken for an effect refused above as well (0x007A11DC comes before the test at
        // 0x007A1260); an instant effect whose type the holder already lists is refused here.
        let animated = self.animate_effect(holder, e);
        if e.invalid || !animated {
            return Applied::Refused;
        }
        if e.kind == TYPE_SIMULATE_DEATH && self.world.get(holder).is_some_and(|o| !holds_death_state(o)) {
            super::death::on_death(self.world, holder); // the holder's slot 0x78, 0x007A1226
        }
        self.execute_effect(holder, e); // the holder's slot 0x1C, 0x007A129E
        sync_pair::start(self, holder, e, notify);
        Applied::Stands
    }

    /// Tells the holder's script of an effect being applied, which may mark it invalid, then starts the effect's visual
    /// (`EffectsHolder::RaiseApplyEffect` 0x0079FE90: EVENT_TYPE_APPLY_EFFECT unless the holder's notify byte is off,
    /// 0x0079FEB2, then `StartEffectVisual` at 0x007A0078 whatever the script said: an invalid effect has its visual's
    /// row cleared there).
    fn raise_apply_effect(&mut self, holder: u32, e: &mut EffectData, notify: Notify) {
        if notify == Notify::Told && !self.raise_effect_event(EVENT_APPLY, holder, e) {
            e.invalid = true;
        }
        visuals::make_named(self.world, holder, e);
    }

    /// Ends a holder's valid effect of an id, as a script's RemoveEffect does. One not there, or already ended, is left
    /// alone.
    pub(crate) fn remove_effect(&mut self, holder: u32, id: i32) {
        if self.end_effect(holder, id, Notify::Told) == Walked::Drop {
            self.drop_ended_effect(holder, id);
        }
    }

    /// Ends the effects of a holder that a test picks: never one already ended, nor an equipped, innate or death
    /// effect.
    pub(crate) fn remove_effects_where(&mut self, holder: u32, pick: impl Fn(&EffectData) -> bool) {
        let pick = |e: &EffectData| pick(e);
        let filter = EffectFilter::default()
            .require(Test::Invalid(false))
            .require(Test::When(&pick));
        self.remove_matching_effects(holder, filter, false);
    }

    /// Ends the effects of a holder that a filter matches (`EffectsHolder::RemoveMatchingEffects` 0x007A0C90, the
    /// manager's `EndMatchingEffects` 0x007A0AF0 under it). The effects that are part of what the holder is or wears are
    /// spared unless `include_protected`: the equipped (4), the innate (5) and the death (6).
    pub(crate) fn remove_matching_effects(&mut self, holder: u32, filter: EffectFilter<'_>, include_protected: bool) {
        let filter = if include_protected {
            filter
        } else {
            filter
                .exclude(Test::DurationType(DURATION_DEATH))
                .exclude(Test::DurationType(DURATION_INNATE))
                .exclude(Test::DurationType(DURATION_EQUIPPED))
        };
        self.for_each_matching_effect(holder, &filter, Callback::End, Notify::Told);
    }

    /// Ends the holder's valid effect of an id: step 3 of the module's head (`EffectsManager::EndEffect` 0x007A0A90).
    /// The effect is invalid from before its removal runs, so its REMOVE_EFFECT script and every query see it so. The
    /// answer says whether the caller's walk takes it off the list now ([`Walked::Drop`]: only on a holder whose
    /// immediate byte is set, 0x007A0AC1) or leaves it for the holder's next update.
    ///
    /// Not ported: the undo (a removal answering other than 1 puts the invalid mark back, 0x007A0AD8); every removal
    /// the exe installs, and the scripted path, answers 1.
    pub(super) fn end_effect(&mut self, holder: u32, id: i32, notify: Notify) -> Walked {
        if self.world.effect_events.removing.contains(&(holder, id)) {
            return Walked::Keep;
        }
        let Some(o) = self.world.get_mut(holder) else {
            return Walked::Keep;
        };
        let Some(at) = o.effects.list.iter().position(|e| e.id == id && !e.invalid) else {
            return Walked::Keep;
        };
        o.effects.list[at].invalid = true;
        self.remove(holder, id, at, notify);
        crate::game::creature_update::mark_effects_dirty(self.world, holder); // the holder's slot 0x34, 0x007A0ABE
        if self.world.effect_events.keeping.contains(&holder) {
            Walked::Drop
        } else {
            Walked::Keep
        }
    }

    /// Undoes the apply of the effect the holder lists at `at` under `id`: step 4 of the module's head
    /// (`EffectsManager::RemoveEffect` 0x007A08E0). The effect itself is left as it is, on the list: an end has marked
    /// it invalid before, and a holder being suspended keeps it valid, to apply it again.
    pub(super) fn remove(&mut self, holder: u32, id: i32, at: usize, notify: Notify) {
        let Some(e) = listed(self.world, holder, id, at).cloned() else {
            return;
        };
        if e.engine.flags.get(CAMERA_FOLLOWS_MARK) == Some(&1) {
            self.world.interface.camera_followed.retain(|&c| c != holder); // 0x007A0928
        }
        match EngineType::of(e.kind) {
            Some(engine_type) => self.remove_engine_type(engine_type, holder, id, at, &e, notify),
            None => self.remove_scripted_type(holder, id, at, e, notify),
        }
    }

    /// The engine's own removal for an effect of one of its types (the call through the table at 0x007A096A).
    fn remove_engine_type(
        &mut self,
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
                visuals::stop(self.world, holder, id);
            }
            // `RemoveAreaOfEffect` 0x007A0520: the visual stopped, the object the apply made asked to end, and the
            // effect's link to it cleared (0x007A0588).
            EngineType::AreaOfEffect => {
                visuals::stop(self.world, holder, id);
                let mut unlinked = e.clone();
                self.remove_area_of_effect(&mut unlinked);
                if let Some(listed) = listed_mut(self.world, holder, id, at) {
                    listed.script.objects = unlinked.script.objects;
                }
            }
            // `RemoveDeathEffectHandler` 0x007A1410: the script told, then the holder's innate visuals shown again.
            EngineType::Death => {
                self.raise_remove_effect(holder, e, notify);
                self.restart_innate_visuals(holder, notify);
            }
            EngineType::Total => totals::recompute(self.world, holder, e, Change::Removed),
        }
    }

    /// The removal of a type that is the scripts' (`RemoveEffect` from 0x007A0975): the script told and the visual
    /// stopped; what a sync effect took of the holder given back (the holder's slot 0x74, which clears the marks on
    /// the effect, written back to the listed one); a
    /// simulated death's holder revived unless a death or another simulated death still holds it down (the holder's
    /// slot 0x7C, 0x007A09B0); an upkeep effect's cost taken out of the holder's total.
    fn remove_scripted_type(&mut self, holder: u32, id: i32, at: usize, mut e: EffectData, notify: Notify) {
        self.raise_remove_effect(holder, &e, notify);
        sync_pair::release(self.world, self.data, holder, &mut e);
        if let Some(listed) = listed_mut(self.world, holder, id, at) {
            listed.engine.flags.clone_from(&e.engine.flags);
        }
        if e.kind == TYPE_SIMULATE_DEATH && self.world.get(holder).is_some_and(|o| !holds_death_state(o)) {
            super::death::on_revive(self.world, holder);
        }
        if e.kind == TYPE_UPKEEP {
            totals::recompute(self.world, holder, &e, Change::Removed);
        }
    }

    /// Tells the holder's script of an effect being removed, then stops the effect's visual
    /// (`EffectsManager::RaiseRemoveEffect` 0x007A0840: EVENT_TYPE_REMOVE_EFFECT unless the holder's notify byte is
    /// off, 0x007A0874, then `RemoveVisualEffect` at 0x007A08C0 either way).
    pub(super) fn raise_remove_effect(&mut self, holder: u32, e: &EffectData, notify: Notify) {
        if notify == Notify::Told {
            self.world.effect_events.removing.push((holder, e.id));
            self.raise_effect_event(EVENT_REMOVE, holder, e);
            self.world.effect_events.removing.retain(|&r| r != (holder, e.id));
        }
        visuals::stop(self.world, holder, e.id);
    }

    /// Takes an ended effect off its holder's list (`EffectList::RemoveEffect` 0x00A64840, then the holder's slot
    /// 0x34): what the holder's update does for every invalid effect, and a removal does at once on a holder that is
    /// being emptied.
    pub(crate) fn drop_ended_effect(&mut self, holder: u32, id: i32) {
        let Some(o) = self.world.get_mut(holder) else { return };
        let Some(at) = o.effects.list.iter().position(|x| x.id == id && x.invalid) else {
            return;
        };
        super::animation::remove_effect(o, at);
        crate::game::creature_update::mark_effects_dirty(self.world, holder);
    }

    /// Runs an APPLY_EFFECT or REMOVE_EFFECT event at once on the holder's own script, the effect as the event's
    /// effect, and says whether the effect still holds after: true unless the script called
    /// `SetIsCurrentEffectValid(FALSE)`. The event carries no creator and no target (the plain `CScriptEvent`
    /// constructor 0x0069BAC0; the runner, the holder's slot 0x28, makes the object its own target). A failing script
    /// is logged, not passed on: the script that applied or removed the effect goes on. Past [`DEPTH`] events inside
    /// one another the event is not run and the effect does not hold.
    pub(super) fn raise_effect_event(&mut self, kind: i32, object: u32, effect: &EffectData) -> bool {
        if self.world.effect_events.depth >= DEPTH {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind} raised {DEPTH} deep, not run",
                effect.id, effect.kind
            ));
            return false;
        }
        let mut event = EventData::new(kind);
        event.creator = OBJECT_INVALID;
        event.target = OBJECT_INVALID;
        event.effects = vec![effect.clone()];
        let previous = self.world.effect_events.valid.replace(true);
        self.world.effect_events.depth += 1;
        let result = self.run_on_object(object, event);
        self.world.effect_events.depth -= 1;
        let valid = std::mem::replace(&mut self.world.effect_events.valid, previous).unwrap_or(true);
        if let Err(error) = result {
            self.log.push(format!(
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
    pub(crate) fn current_effect(&self, caller: u32) -> Option<&EffectData> {
        self.world
            .get(caller)
            .filter(|o| o.kind.has_script_state())
            .and_then(|o| o.current_event.as_ref())
            .filter(|e| e.kind == EVENT_APPLY || e.kind == EVENT_REMOVE)
            .and_then(|e| e.effects.first())
    }
}

/// Whether an effect handed to a holder is a second death: a death-duration effect for a holder that lists a valid
/// one (`AddEffect` 0x007A1920, the collection at 0x007A1960). The duration type asked is the one the effect comes
/// with, before the death's own step makes every death effect one.
fn is_second_death(holder: &Object, e: &EffectData) -> bool {
    e.duration_type == DURATION_DEATH && holder.effects.valid().any(|x| x.duration_type == DURATION_DEATH)
}

/// A screen shake's step (`EffectsManager::ApplyCameraShake` 0x0079F300): only a temporary shake is carried out, handed
/// to the camera with the effect (the holder's slot 0x48; the host plays `World::camera_shakes`). A shake of any other
/// duration type is refused. A shake has no removal: it runs for its own time.
fn apply_camera_shake(world: &mut World, holder: u32, e: &EffectData) -> Applied {
    if e.duration_type != DURATION_TEMPORARY {
        return Applied::Refused;
    }
    world.camera_shakes.push((holder, e.clone()));
    Applied::Stands
}

/// Whether a death holds the creature down already: a valid death effect owns its animation, or it lists a valid
/// simulated death (`SEffectsHolder::HasTopDeathEffect` 0x0079F4A0 and `EffectsHolder::HasSimulateDeath`, asked at
/// 0x007A1210 by the apply and at 0x007A0992 by the removal). A simulated death calls the holder's death hook, and
/// its removal the revival, only without one.
fn holds_death_state(o: &Object) -> bool {
    has_top_death_effect(o, false) || o.effects.valid().any(|x| x.kind == TYPE_SIMULATE_DEATH)
}

/// Ends a holder's effect of an id unless it is equipped, innate or the death's (`SEffectsHolder::RemoveEffectById`
/// 0x007A1740: `RemoveMatchingEffects` with the id and the protected durations spared, 0x007A179C).
pub(crate) fn remove_effect_by_id(f: &mut Functions<'_>, holder: u32, id: i32) {
    f.remove_matching_effects(holder, EffectFilter::default().require(Test::Id(id)), false);
}

/// The effect a walk or an end is at, as the holder lists it now ([`place_of`]).
fn listed(world: &World, holder: u32, id: i32, at: usize) -> Option<&EffectData> {
    let place = place_of(world, holder, id, at)?;
    world.get(holder)?.effects.list.get(place)
}

/// [`listed`], to write what a removal changes of the effect.
fn listed_mut(world: &mut World, holder: u32, id: i32, at: usize) -> Option<&mut EffectData> {
    let place = place_of(world, holder, id, at)?;
    world.get_mut(holder)?.effects.list.get_mut(place)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::EXECUTE_EFFECT;
    use crate::game::effects::tests::table;
    use crate::game::effects::{DURATION_PERMANENT, TYPE_DAMAGE, TYPE_VISUAL_EFFECT};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};

    /// A scripted effect type with no row in any table.
    const SCRIPTED: i32 = 1015;

    /// A world with one creature whose event script prints each effect event it is told ("keeper") or prints it and
    /// then marks the effect invalid ("rejecter"); "" has no script.
    fn holder(script: &str) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().script = script.into();
        (w, c)
    }

    fn effect(id: i32, effect_type: i32, duration_type: i32) -> EffectData {
        EffectData {
            id,
            kind: effect_type,
            duration_type,
            duration_ms: 1000,
            ..EffectData::default()
        }
    }

    /// What `step` of the life prints from the holders' scripts: the event types they were told, in order.
    fn events_told(w: &mut World, step: impl FnOnce(&mut Functions<'_>)) -> Vec<String> {
        let mut scripts = table();
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        step(&mut f);
        let told = [EVENT_APPLY.to_string(), EVENT_REMOVE.to_string()];
        f.log.iter().filter(|line| told.contains(line)).cloned().collect()
    }

    /// The holder's list: each effect's id and whether it is invalid.
    fn listed_ids(w: &World, holder: u32) -> Vec<(i32, bool)> {
        w.get(holder)
            .unwrap()
            .effects
            .with_invalid()
            .iter()
            .map(|e| (e.id, e.invalid))
            .collect()
    }

    fn animation_queued(w: &World, holder: u32) -> bool {
        let o = w.get(holder).unwrap();
        o.current
            .iter()
            .chain(o.commands.iter())
            .any(|c| c.kind == EXECUTE_EFFECT)
    }

    /// How the holder is when the effect is handed to it.
    #[derive(Clone, Copy, PartialEq)]
    enum Holder {
        Active,
        Inactive,
        /// Already holding a valid death-duration effect.
        Dead,
    }

    /// Each case: an effect handed to a creature; then whether it is listed valid, whether the creature's script was
    /// told of the apply, and how many shakes the camera was handed. Every effect is listed, whatever became of it,
    /// and none that is refused is queued as the holder's animation.
    #[test]
    fn what_becomes_of_an_effect_handed_to_its_holder() {
        let invalid_already = EffectData {
            invalid: true,
            ..effect(1, SCRIPTED, DURATION_DEATH)
        };
        // (the case, the holder's script, the holder, the effect, it is listed valid, its script is told, shakes)
        let mut cases = vec![
            (
                "an effect of no type is refused, and no script hears of it".to_string(),
                "keeper",
                Holder::Active,
                effect(1, 0, DURATION_DEATH),
                false,
                false,
                0,
            ),
            (
                "an effect that comes invalid is applied in no part".to_string(),
                "keeper",
                Holder::Active,
                invalid_already,
                false,
                false,
                0,
            ),
            (
                "a type that is the scripts' tells the holder's script and stands".to_string(),
                "keeper",
                Holder::Active,
                effect(1, SCRIPTED, DURATION_PERMANENT),
                true,
                true,
                0,
            ),
            (
                "type 3 has no engine step either: it is the scripts'".to_string(),
                "keeper",
                Holder::Active,
                effect(1, 3, DURATION_PERMANENT),
                true,
                true,
                0,
            ),
            (
                "an effect its script refuses is told and listed invalid".to_string(),
                "rejecter",
                Holder::Active,
                effect(1, SCRIPTED, DURATION_PERMANENT),
                false,
                true,
                0,
            ),
            (
                "a second death on a holder that has one is refused unapplied: no script hears of it".to_string(),
                "keeper",
                Holder::Dead,
                effect(1, SCRIPTED, DURATION_DEATH),
                false,
                false,
                0,
            ),
            (
                "a shake that is not temporary is refused".to_string(),
                "keeper",
                Holder::Active,
                effect(1, TYPE_CAMERA_SHAKE, DURATION_PERMANENT),
                false,
                false,
                0,
            ),
            (
                "a temporary shake stands and is handed to the camera".to_string(),
                "keeper",
                Holder::Active,
                effect(1, TYPE_CAMERA_SHAKE, DURATION_TEMPORARY),
                true,
                false,
                1,
            ),
            (
                "an engine type on an inactive holder waits: listed valid, its step not run".to_string(),
                "keeper",
                Holder::Inactive,
                effect(1, TYPE_CAMERA_SHAKE, DURATION_TEMPORARY),
                true,
                false,
                0,
            ),
            (
                "an engine type is applied by its own step alone, whatever duration type it comes with".to_string(),
                "keeper",
                Holder::Active,
                effect(1, totals::TYPE_ALPHA, DURATION_DEATH),
                true,
                false,
                0,
            ),
        ];
        for engine_type in [1, 2, 4, 8, 9, 10, 11] {
            cases.push((
                format!("the engine's type {engine_type} tells no script"),
                "keeper",
                Holder::Active,
                effect(1, engine_type, DURATION_TEMPORARY),
                true,
                false,
                0,
            ));
        }
        for (name, script, state, handed, stands, told, shakes) in cases {
            let (mut w, c) = holder(script);
            match state {
                Holder::Active => {}
                Holder::Inactive => w.get_mut(c).unwrap().active = false,
                Holder::Dead => {
                    let death = effect(9, SCRIPTED, DURATION_DEATH);
                    w.get_mut(c).unwrap().effects = vec![death].into();
                }
            }
            let queued_before = animation_queued(&w, c);
            let events = events_told(&mut w, |f| f.hold_effect(c, handed));
            let listed = listed_ids(&w, c);
            assert_eq!(listed.last(), Some(&(1, !stands)), "{name}: listed, valid or not");
            let expected: &[String] = if told { &[EVENT_APPLY.to_string()] } else { &[] };
            assert_eq!(events, expected, "{name}: the script");
            assert_eq!(w.camera_shakes.len(), shakes, "{name}: shakes");
            if !stands {
                assert_eq!(animation_queued(&w, c), queued_before, "{name}: no animation queued");
            }
        }
    }

    /// A shake handed to the camera is the effect itself, with its holder: the camera reads the shake's time and
    /// strengths from it (`ApplyCameraShake` 0x0079F300, the holder's slot 0x48).
    #[test]
    fn the_camera_is_handed_the_shake_with_its_holder() {
        let (mut w, c) = holder("");
        let mut shake = effect(2, TYPE_CAMERA_SHAKE, DURATION_TEMPORARY);
        shake.duration_ms = 1500;
        shake.script.floats = vec![1.0, 2.0, 0.5, 0.25];
        Functions::new(&mut w).hold_effect(c, shake);
        let (shaken, handed) = &w.camera_shakes[0];
        assert_eq!((*shaken, handed.id, handed.duration_ms), (c, 2, 1500));
        assert_eq!(handed.script.floats, [1.0, 2.0, 0.5, 0.25]);
    }

    /// The holder is told its effects changed for an effect that is refused too: the list takes every effect handed
    /// over (`AddEffect` 0x007A1920, the holder's slot 0x34 after the list's add).
    #[test]
    fn a_refused_effect_changes_the_holders_effects_too() {
        for (script, state, duration_type) in [
            ("rejecter", Holder::Active, DURATION_PERMANENT),
            ("keeper", Holder::Dead, DURATION_DEATH),
        ] {
            let (mut w, c) = holder(script);
            if state == Holder::Dead {
                w.get_mut(c).unwrap().effects = vec![effect(9, SCRIPTED, DURATION_DEATH)].into();
            }
            w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
            events_told(&mut w, |f| f.hold_effect(c, effect(1, SCRIPTED, duration_type)));
            assert_eq!(listed_ids(&w, c).last(), Some(&(1, true)));
            assert!(w.get(c).unwrap().creature.timers.effects_dirty, "{script}");
        }
    }

    /// Each case: a creature holding some effects, and a removal asked by the id of one; then the list after, and
    /// whether the creature's script was told of a removal. An ended effect stays listed, invalid, for the holder's
    /// update to drop.
    #[test]
    fn what_a_removal_by_id_leaves() {
        const ASKED: i32 = 1;
        const OTHER: i32 = 2;
        let ended_already = EffectData {
            invalid: true,
            ..effect(ASKED, SCRIPTED, DURATION_PERMANENT)
        };
        // (the case, the effects held, the list after, the script is told)
        let mut cases = vec![
            (
                "a scripted effect of the id is ended, its script told, and the holder's others are left".to_string(),
                vec![
                    effect(ASKED, SCRIPTED, DURATION_TEMPORARY),
                    effect(OTHER, SCRIPTED, DURATION_PERMANENT),
                ],
                vec![(ASKED, true), (OTHER, false)],
                true,
            ),
            (
                "type 3 is the scripts' at its removal too".to_string(),
                vec![effect(ASKED, 3, DURATION_PERMANENT)],
                vec![(ASKED, true)],
                true,
            ),
            (
                "an effect ended already is not ended again: no second REMOVE_EFFECT".to_string(),
                vec![ended_already],
                vec![(ASKED, true)],
                false,
            ),
            (
                "an id the holder holds no effect of changes nothing".to_string(),
                vec![effect(OTHER, SCRIPTED, DURATION_PERMANENT)],
                vec![(OTHER, false)],
                false,
            ),
        ];
        for engine_type in [1, 2, 4, 6, 8, 9, 10, 11] {
            cases.push((
                format!("the engine's type {engine_type} is ended and tells no script"),
                vec![effect(ASKED, engine_type, DURATION_TEMPORARY)],
                vec![(ASKED, true)],
                false,
            ));
        }
        for (duration_type, what) in [
            (DURATION_EQUIPPED, "an equipped"),
            (DURATION_INNATE, "an innate"),
            (DURATION_DEATH, "a death"),
        ] {
            cases.push((
                format!("{what} effect is spared by a removal that does not ask for it"),
                vec![effect(ASKED, TYPE_VISUAL_EFFECT, duration_type)],
                vec![(ASKED, false)],
                false,
            ));
        }
        for (name, held, after, told) in cases {
            let (mut w, c) = holder("keeper");
            w.get_mut(c).unwrap().effects = held.into();
            let events = events_told(&mut w, |f| remove_effect_by_id(f, c, ASKED));
            assert_eq!(listed_ids(&w, c), after, "{name}");
            let expected: &[String] = if told { &[EVENT_REMOVE.to_string()] } else { &[] };
            assert_eq!(events, expected, "{name}: the script");
        }
    }

    /// A removal that asks for the protected effects ends them as any other (`RemoveMatchingEffects` 0x007A0C90 with
    /// its last argument set, which adds no matcher for the duration types 4, 5 and 6).
    #[test]
    fn a_removal_that_includes_the_protected_ends_them_too() {
        let (mut w, c) = holder("");
        w.get_mut(c).unwrap().effects = vec![
            effect(1, TYPE_DAMAGE, DURATION_EQUIPPED),
            effect(2, TYPE_DAMAGE, DURATION_INNATE),
            effect(3, TYPE_DAMAGE, DURATION_DEATH),
        ]
        .into();
        Functions::new(&mut w).remove_matching_effects(c, EffectFilter::default(), true);
        assert_eq!(listed_ids(&w, c), [(1, true), (2, true), (3, true)]);
    }
}
