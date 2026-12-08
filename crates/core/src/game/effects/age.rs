//! An effect's time: a holder's update of its effects.
//!
//! Effects do not end by themselves. Everything that holds effects (a creature, a placeable, an item, an area) updates
//! them at its own turn in the frame, and that update is the only place where time passes for an effect, where a
//! temporary effect runs out, and where an effect that is over leaves its holder's list. Until its holder's update an
//! effect that was refused, or was ended by a script's removal, stays listed, marked invalid; every query passes over
//! it, and the update is what drops it.
//!
//! What this holds: nothing but the effect's own time, the milliseconds of its duration that have elapsed
//! ([`EffectData::elapsed_ms`]). The time an effect counts is its holder's, not the world's: every holder has its own
//! timer, whose step is the world time since the holder's last update, and that step is what each update adds. So a
//! holder that is not updated for a while (a creature the frame's budget passed over) is given all of that time at its
//! next update, while the time a holder spends inactive, or held in a conversation, is never counted: its timer is set
//! again when it is made active and when it is released.
//!
//! One holder's update, in order ([`age_effects`], [`age_area_effects`]): the holder's timer takes its step; then each
//! effect on its list is taken at its turn, in the order the effects were added, and treated whole before the next
//! ([`age_one`]):
//! 1. an invalid effect is dropped from the list, silently: no script hears of it;
//! 2. an effect not yet started is started ([`EffectData::started`]), unless its visual is made and has not begun: a
//!    spell's conjure visual is made when the cast is ordered and begins only when the caster starts conjuring, and
//!    until then the effect waits, counting no time;
//! 3. a started temporary effect has the timer's step added to its elapsed time, never past its duration, and is ended
//!    when the two are equal, with all that an end does (its REMOVE_EFFECT event runs now, and sees the list as the
//!    update has left it so far);
//! 4. an interactive marker's shimmer is shown or hidden ([`super::shimmer::show_or_hide`]);
//! 5. an effect that is invalid by now (the one step 3 has just ended) is dropped in this same update, and so is a
//!    started instant effect, which lives only from its apply to its holder's next update.
//!
//! Then, for a creature, its death is taken a step on ([`super::death::advance_death`]).
//!
//! A save writes the elapsed time as it is and a load reads it back (`CGameEffect::WriteToSave` 0x00A65490 and
//! `ReadFromSave` 0x00A656F0, the field "Time"); a copy of an effect keeps it (`CGameEffect_copy` 0x00A65130), and no
//! apply sets it back to 0.
//!
//! In the exe: `ObjectTimer::Update` 0x006FA1D0 then `SEffectsHolder::UpdateEffects` 0x007A1800 and
//! `EffectsManager::Update` 0x007A1500, called by each class's own update (`CCCreature::Update` 0x006BE4B0,
//! `CCPlaceable::Update` 0x0074DA40, `CCItem::Update` 0x00752B40, `CCAreaOfEffectObject::Update` 0x007E4AF0,
//! `CCArea::UpdateTimerAndEffects` 0x0067A050), with `EffectsManager::AgeEffect` 0x007A0B10 as the callback of its walk
//! and `CGameEffect::AddElapsed` 0x0079F2A0 as its step of time.

use super::manager::{Callback, EffectFilter, Walked, place_of};
use super::shimmer::{self, TYPE_INTERACTIVE_MARKER};
use super::{DURATION_INSTANT, DURATION_TEMPORARY, EffectData};
use crate::game::Game;
use crate::game::effects::life::Notify;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// One object's update of its effects, at its turn in the world's pass, and for a creature its death's next step.
///
/// Nothing happens for an object whose update does not run this frame (sliced out, inactive, frozen by a conversation):
/// its effects keep their place, invalid and instant ones too, and its timer stands as it was, so its next update is
/// given the whole of the time since its last. A creature's death is advanced by this same update, so a creature that
/// is not updated gets its DEATH at its first update after.
///
/// Stands for the object's `ObjectTimer::Update` 0x006FA1D0 and `SEffectsHolder::UpdateEffects` 0x007A1800 as
/// `CCCreature::Update` 0x006BE4B0 (the timer at 0x006BE58D), `CCPlaceable::Update` 0x0074DA40, `CCItem::Update`
/// 0x00752B40 and `CCAreaOfEffectObject::Update` 0x007E4AF0 call them, the timer first, and `EffectsManager::Update`
/// 0x007A1500 under it.
pub(crate) fn age_effects(game: &mut Game<'_>, holder: u32) {
    if !crate::game::creature_update::object_updates(game.world, holder) {
        return;
    }
    game.world.update_object_timer(holder);
    age_listed(game, holder);
    if game.world.get(holder).is_some_and(|o| o.kind == ObjectType::Creature) {
        super::death::advance_death(game, holder);
    }
}

/// An area's update of the effects applied at locations in it (`CCArea::UpdateTimerAndEffects` 0x0067A050: the area's
/// own timer, then the same walk an object's holder makes). An area has no update gate of its own; the frame updates
/// one area of its list at a time, so an area's step is the time since its own last turn.
pub(crate) fn age_area_effects(game: &mut Game<'_>, area: u32) {
    game.world.update_object_timer(area);
    age_listed(game, area);
}

/// Every effect the holder lists, aged at its turn in list order ([`age_one`]); the walk takes each one off the list at
/// once when its age says so (`EffectsManager::Update` 0x007A1500: `ForEachMatchingEffect` 0x0079F5D0 with no matcher).
fn age_listed(game: &mut Game<'_>, holder: u32) {
    let Some(listed) = game.world.effects(holder) else {
        return;
    };
    // If no effect can run a handler, the list stays in place and its timers can be written directly.
    // Effects that can start, end, or change a marker still use the snapshot walk.
    if listed
        .with_invalid()
        .iter()
        .all(|e| e.started && !e.invalid && e.duration_type != DURATION_INSTANT && e.kind != TYPE_INTERACTIVE_MARKER)
    {
        if !listed
            .with_invalid()
            .iter()
            .any(|e| e.duration_type == DURATION_TEMPORARY)
        {
            return;
        }
        let Some(step) = game.world.activity(holder).map(|o| o.timer.step_ms()) else {
            return;
        };
        if listed.with_invalid().iter().all(|e| {
            e.duration_type != DURATION_TEMPORARY
                || i64::from(e.elapsed_ms) + i64::from(step) < i64::from(e.duration_ms)
        }) {
            if let Some(effects) = game.world.effects_mut(holder) {
                for e in effects
                    .with_invalid_mut()
                    .iter_mut()
                    .filter(|e| e.duration_type == DURATION_TEMPORARY)
                {
                    e.add_elapsed(step);
                }
            }
            return;
        }
    }
    super::manager::for_each_matching_effect(game, holder, &EffectFilter::default(), Callback::Age, Notify::Told);
}

/// What an update reads of a listed effect.
#[derive(Clone, Copy)]
struct Aged {
    invalid: bool,
    started: bool,
    is_marker: bool,
    is_instant: bool,
    is_temporary: bool,
}

impl Aged {
    /// The holder's effect `id`, which the walk found at `at`, as it is listed now; none once it is gone.
    fn read(world: &World, holder: u32, id: i32, at: usize) -> Option<Self> {
        let place = place_of(world, holder, id, at)?;
        let e = &world.effects(holder)?.with_invalid()[place];
        Some(Self {
            invalid: e.invalid,
            started: e.started,
            is_marker: e.kind == TYPE_INTERACTIVE_MARKER,
            is_instant: e.duration_type == DURATION_INSTANT,
            is_temporary: e.duration_type == DURATION_TEMPORARY,
        })
    }
}

/// One effect's turn in its holder's update: the five steps of the module's head, in that order. The answer tells the
/// walk whether the effect leaves the list now.
///
/// Stands for `EffectsManager::AgeEffect` 0x007A0B10: an invalid effect answered 1 at 0x007A0B28; the start from
/// 0x007A0B2E ([`start`]); a started temporary one given the step of the holder's timer (the holder's slot 0x2C at
/// 0x007A0B87, the timer's +8 to `AddElapsed` at 0x007A0B9A) and, its time used up, ended by `EndEffect` 0x007A0A90
/// (the test at 0x007A0BA5, the call at 0x007A0BAC); the marker's step from 0x007A0BB1; the answer 1 for an effect
/// invalid by now (0x007A0BF6) and for a started instant one (0x007A0C02), else 3.
///
/// Not ported: the marker's step is not run for a marker this update has just ended (the exe tests no validity at
/// 0x007A0BB1, so a temporary marker would have its visual made again as it ends); the markers the engine makes are
/// innate (`AddInteractiveEffect` 0x0069B900) and never end here.
pub(super) fn age_one(game: &mut Game<'_>, holder: u32, id: i32, at: usize) -> Walked {
    let Some(effect) = Aged::read(game.world, holder, id, at) else {
        return Walked::Keep;
    };
    if effect.invalid {
        return Walked::Drop;
    }
    let started = effect.started || start(game.tables, game.world, holder, id, at);
    // The start may have made the effect temporary (the fit to its visual): its duration type is read after it, as the
    // exe reads it (0x007A0B75).
    let is_temporary = Aged::read(game.world, holder, id, at).is_some_and(|now| now.is_temporary);
    if is_temporary && started && add_holders_step(game.world, holder, id, at) == Time::UsedUp {
        super::life::end_listed_effect(game, holder, id, at, Notify::Told);
    }
    if effect.is_marker {
        shimmer::show_or_hide(game.world, holder, id);
    }
    match Aged::read(game.world, holder, id, at) {
        Some(now) if now.invalid || (now.is_instant && now.started) => Walked::Drop,
        _ => Walked::Keep,
    }
}

/// Starts the holder's effect `id`, which the walk found at `at`, if this is the first update to find it not started,
/// and says whether it is started now ([`super::visuals::start`]: an effect whose visual has not begun waits, and a
/// visual effect's duration is fitted to its visual).
fn start(data: Option<&dyn Data>, world: &mut World, holder: u32, id: i32, at: usize) -> bool {
    let Some(place) = place_of(world, holder, id, at) else {
        return false;
    };
    world
        .effects_mut(holder)
        .is_some_and(|o| super::visuals::start(data, &mut o.with_invalid_mut()[place]))
}

/// Whether a temporary effect has time left after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Time {
    Left,
    UsedUp,
}

/// Adds the step of the holder's timer to the elapsed time of its temporary effect `id`, and says whether its duration
/// is used up (`AgeEffect` 0x007A0B10 from 0x007A0B87: the holder's timer through its slot 0x2C, a holder with none
/// adding nothing; then the test at 0x007A0BA5, which a duration of 0 meets at once).
fn add_holders_step(world: &mut World, holder: u32, id: i32, at: usize) -> Time {
    let Some(place) = place_of(world, holder, id, at) else {
        return Time::Left;
    };
    let Some(step_ms) = world.activity(holder).map(|o| o.timer.step_ms()) else {
        return Time::Left;
    };
    let Some(effects) = world.effects_mut(holder) else {
        return Time::Left;
    };
    let effect = &mut effects.with_invalid_mut()[place];
    effect.add_elapsed(step_ms);
    if effect.elapsed_ms >= effect.duration_ms {
        Time::UsedUp
    } else {
        Time::Left
    }
}

/// An effect's time.
impl EffectData {
    /// `CGameEffect::AddElapsed` (0x0079F2A0): a step of time added to the elapsed time, which never passes the
    /// duration.
    fn add_elapsed(&mut self, step_ms: u32) {
        let sum = i64::from(self.elapsed_ms) + i64::from(step_ms);
        self.elapsed_ms = sum.min(i64::from(self.duration_ms)) as i32;
    }

    /// The milliseconds a temporary effect has left, never below 0; none for an effect of any other duration type,
    /// which time does not end.
    pub fn remaining_ms(&self) -> Option<i32> {
        (self.duration_type == DURATION_TEMPORARY).then(|| (self.duration_ms - self.elapsed_ms).max(0))
    }
}

/// Every holder's update in the pass's order, then every death's step: what a test of the effects runs in place of the
/// whole frame ([`crate::frame`]).
#[cfg(test)]
pub(crate) fn expire_effects_in(game: &mut crate::game::Game<'_>) {
    for holder in game.world.update_order() {
        if crate::game::creature_update::object_updates(game.world, holder) {
            game.world.update_object_timer(holder);
            crate::game::effects::age::age_listed(game, holder);
        }
    }
    let dying: Vec<u32> = game.world.deaths().dying.iter().map(|d| d.creature).collect();
    for creature in dying {
        crate::game::effects::death::advance_death(game, creature);
    }
}

/// Thin delegation for test callers outside `effects` that still pass `&mut Functions<'_>`.
#[cfg(test)]
pub(crate) fn expire_effects(functions: &mut crate::scripting::commands::Functions<'_>) {
    expire_effects_in(&mut functions.game);
}
