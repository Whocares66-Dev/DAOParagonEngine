//! The walk over a holder's effects: one way to do something to each effect a filter picks.
//!
//! Ending the effects a script names, emptying a holder, applying or removing every effect of a holder made active or
//! suspended, and a holder's update are all the same walk with a different thing done at each effect. This module holds
//! the walk ([`Functions::for_each_matching_effect`]), what can be done at each effect ([`Callback`]), what that answers
//! ([`Walked`]: the effect leaves the list now, or stays), and the filter that picks the effects ([`EffectFilter`], a
//! list of [`Test`]s that must all pass).
//!
//! What happens, in order: the walk takes the holder's list as it stands when it begins; each effect still listed when
//! its turn comes is tested as earlier steps have left it; the callback runs on one that passes; an effect the callback
//! answers [`Walked::Drop`] for is taken off the list at once, with its visual stopped; and if any was dropped the
//! holder is told its effects changed, once, after the walk.
//!
//! In the exe: `EffectsManager::ForEachMatchingEffect` 0x0079F5D0 with `CGameEffect::MatchesAll` 0x00A64770 and
//! `EffectList::RemoveEffect` 0x00A64840; the matchers `EffectMatcher::*` (0x00651810 and its kin) in an
//! `EffectMatcherVector`; the callbacks `EndEffect` 0x007A0A90, `RemoveEffectAndDrop` 0x007A0C20, `RemoveEffectKeep`
//! 0x007A0C50, `ApplyEffect` 0x007A0E30 and `AgeEffect` 0x007A0B10; `SEffectsHolder::RemoveAllEffects` 0x007A1710 and
//! `RemoveAllEffectsAndDropQuiet` 0x007A16F0, which are the walk over every effect.

use super::EffectData;
use crate::game::effects::life::Notify;
use crate::scripting::commands::Functions;
use crate::world::World;

/// One test of an effect, the exe's `EffectMatcher::*` (the function `0x00651810` and its kin).
#[derive(Clone, Copy)]
pub(crate) enum Test<'a> {
    /// `EffectMatcher::TypeIs` (0x00651810), the type word +0x24.
    Type(i32),
    /// `EffectMatcher::DurationTypeIs` (0x00695400), +0x28.
    DurationType(i32),
    /// `EffectMatcher::IdIs` (0x006517B0), +0x20.
    Id(i32),
    /// `EffectMatcher::InvalidWordIs` (0x006953E0), +0x48: true for an invalid effect.
    Invalid(bool),
    /// Anything else a caller asks (the script's creator and ability matchers, 0x006517D0 and 0x006517F0).
    When(&'a dyn Fn(&EffectData) -> bool),
}

impl Test<'_> {
    fn holds(&self, e: &EffectData) -> bool {
        match *self {
            Test::Type(t) => e.kind == t,
            Test::DurationType(t) => e.duration_type == t,
            Test::Id(id) => e.id == id,
            Test::Invalid(invalid) => e.invalid == invalid,
            Test::When(f) => f(e),
        }
    }
}

/// A list of matchers ANDed (`EffectMatcherVector`: its constructor 0x00670B20, `PushBack` 0x00670A80, `Insert` 0x006709D0 and `PushBackMatcher` 0x00672E70 are `default`, `require` and `exclude`, and `ScriptBackend::MakeEffectFilter` 0x006741E0 a filter of one; `CGameEffect::MatchesAll` 0x00A64770): each entry is a test and the answer
/// that rejects the effect (its expected byte), and an effect matches when no entry's test answers what rejects it. The empty
/// filter matches every effect, which is how the walk removes all of them.
#[derive(Clone, Default)]
pub(crate) struct EffectFilter<'a>(Vec<(Test<'a>, bool)>);

impl<'a> EffectFilter<'a> {
    /// The effect must pass the test (expected byte 0: it is rejected when the test fails).
    pub(crate) fn require(mut self, test: Test<'a>) -> Self {
        self.0.push((test, false));
        self
    }

    /// The effect must fail the test (expected byte 1: rejected when it passes).
    pub(crate) fn exclude(mut self, test: Test<'a>) -> Self {
        self.0.push((test, true));
        self
    }

    /// `CGameEffect::MatchesAll` (0x00A64770): false at the first entry whose answer is the one that rejects.
    pub(crate) fn matches_all(&self, e: &EffectData) -> bool {
        !self.0.iter().any(|(test, rejects)| test.holds(e) == *rejects)
    }
}

/// What a walk's callback tells it of the effect it was given (the exe's return: 1 and 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Walked {
    /// 1: the walk takes the effect off the holder's list.
    Drop,
    /// 3: the effect stays.
    Keep,
}

/// The callbacks the manager hands its walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Callback {
    /// `EndEffect` (0x007A0A90): an effect not yet invalid ends, its REMOVE_EFFECT run unless the holder's events are off.
    End,
    /// `RemoveEffectAndDrop` (0x007A0C20): it ends, and goes from the list whether it had already ended or not: the
    /// emptying of a destroyed holder (`Functions::remove_all_effects_and_drop_quiet`), which `World::destroy` does
    /// itself.
    #[cfg(test)]
    RemoveAndDrop,
    /// `RemoveEffectKeep` (0x007A0C50): its remove handler runs and the effect stays listed and valid.
    RemoveKeep,
    /// `ApplyEffect` (0x007A0E30) on an effect the list holds: applied again, and kept (its answers are 0 and 3 for a listed
    /// effect; 1, a drop, is for a null one). [`super::suspend::apply_all_effects`].
    Apply,
    /// `AgeEffect` (0x007A0B10): the effect's update at its holder's update ([`super::age::age_one`]).
    Age,
}

impl Functions<'_> {
    /// `EffectsManager::ForEachMatchingEffect` (0x0079F5D0): the callback for each effect of the holder that matches, over the
    /// list as it stood when the walk began (the copy at 0x0079F623; an effect an earlier callback took away is not given).
    /// Each effect is tested when the walk reaches it (`MatchesAll`, CALL 0x0079F659), so it is judged as earlier callbacks
    /// left it. A callback answering [`Walked::Drop`] has the effect taken off the list; then the holder's slot 0x34 runs
    /// once, after the walk, if any was (0x0079F688..0x0079F694, `CCCreature::MarkEffectsDirty` 0x0069EB30: the host's,
    /// which reads the list afresh).
    ///
    /// Not ported, having nothing here to stand for: a holder with no `EffectList` (JZ 0x0079F60F; every object's effects
    /// are its `Vec`, and a missing object walks nothing) and a null pointer in the list (JZ 0x0079F652; the list holds only
    /// effects that were added).
    ///
    /// [`Notify`] is the holder's events byte (+4): quiet, no REMOVE_EFFECT is raised (`RaiseRemoveEffect` 0x007A0840
    /// tests it).
    pub(crate) fn for_each_matching_effect(
        &mut self,
        holder: u32,
        filter: &EffectFilter<'_>,
        callback: Callback,
        notify: Notify,
    ) {
        let ids: Vec<i32> = self
            .game
            .world
            .get(holder)
            .map_or_else(Vec::new, |o| o.effects.list.iter().map(|e| e.id).collect());
        let mut dropped = false;
        // The ids this walk took off the list: an id can be listed twice (an effect ended and waiting for the holder's
        // update, and a copy of it applied since: a copy keeps the id), and the exe's copy of the list holds each entry
        // once, so an entry is found by its place among those of its id.
        let mut dropped_ids: Vec<i32> = Vec::new();
        for (n, &id) in ids.iter().enumerate() {
            let before = ids[..n].iter().filter(|&&x| x == id).count();
            let nth = before.saturating_sub(dropped_ids.iter().filter(|&&x| x == id).count());
            let place = |world: &World| {
                world.get(holder).and_then(|o| {
                    o.effects
                        .list
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.id == id)
                        .nth(nth)
                        .map(|(at, _)| at)
                })
            };
            // An effect gone from the list is the exe's dangling pointer, which its walk is not safe against: not given.
            // One still listed is tested as it stands now (0x0079F659).
            let Some(at) = place(self.game.world) else { continue };
            if !self
                .game
                .world
                .get(holder)
                .is_some_and(|o| filter.matches_all(&o.effects.list[at]))
            {
                continue;
            }
            if self.run_callback(holder, id, at, callback, notify) != Walked::Drop {
                continue; // JNZ 0x0079F673
            }
            // The answer alone sets the mark (MOV BL, 0x1 at 0x0079F681).
            dropped = true;
            dropped_ids.push(id);
            if let Some(p) = place(self.game.world)
                && let Some(o) = self.game.world.get_mut(holder)
            {
                // An effect dropped with a picture still made has it stopped; a started instant one its age drops has none
                // held (its picture is the host's to play once).
                let aged_instant = callback == Callback::Age && !o.effects.list[p].invalid;
                let pictured = o.effects.list[p].visual.is_made() && !aged_instant;
                super::animation::remove_effect(o, p); // CALL 0x0079F67C (`EffectList::RemoveEffect`)
                if pictured {
                    super::visuals::stop_picture(self.game.world, holder, id); // the walk's removal stops its picture (RemoveEffect, CALL 0x007A0C5F)
                }
            }
        }
        if dropped {
            crate::game::creature_update::mark_effects_dirty(self.game.world, holder); // the holder's slot 0x34 (0x0069EB30), CALL 0x0079F694
        }
    }

    /// The walk's callback on the entry at `at`, the holder's effect `id`.
    fn run_callback(&mut self, holder: u32, id: i32, at: usize, callback: Callback, notify: Notify) -> Walked {
        let Some(invalid) = self
            .game
            .world
            .get(holder)
            .and_then(|o| o.effects.list.get(at))
            .filter(|e| e.id == id)
            .map(|e| e.invalid)
        else {
            return Walked::Keep;
        };
        match callback {
            // `EndEffect` (0x007A0A90) does nothing to an effect already invalid and answers 3 (0x007A0A9E); for a valid
            // one its answer is 1 (drop) only on a holder whose immediate byte (+5) is set (0x007A0AC1; the item visual
            // removals and `RemoveAllEffects` set it), else the effect stays listed, invalid, until the holder's update.
            Callback::End if invalid => Walked::Keep,
            Callback::End => self.end_effect(holder, id, notify),
            #[cfg(test)]
            Callback::RemoveAndDrop => {
                // `RemoveEffectAndDrop` (0x007A0C20): `EndEffect`, then the answer 1 whatever it answered.
                if !invalid {
                    self.end_effect(holder, id, notify);
                }
                Walked::Drop
            }
            Callback::Age => super::age::age_one(self, holder, id, at), // PUSH 0x7A0B10 in `Update` 0x007A1500
            Callback::Apply => {
                // The callback `ApplyAllEffects` pushes for the walk.
                super::suspend::apply_listed_effect(self, holder, id, at, notify); // PUSH 0x7A0E30 at 0x007A1699
                Walked::Keep
            }
            Callback::RemoveKeep => {
                // 0x007A0C50: the removal alone, not the invalid mark; a scripted type's REMOVE_EFFECT is raised still.
                self.remove(holder, id, at, notify);
                // `RemoveEffect` answers 1 on every path a listed effect takes (its native path at 0x007A0A6E; each handler
                // of the table, 0x007A0150, 0x007A05F0, 0x007A0520, 0x007A0690, 0x0079FA30, 0x007A1410, answers 1), so
                // the holder's slot 0x34 runs (CMP at 0x007A0C64, CALL EDX at 0x007A0C70) before the answer 3.
                crate::game::creature_update::mark_effects_dirty(self.game.world, holder);
                Walked::Keep
            }
        }
    }
}

/// Where the holder lists the effect `id` a walk or an end is at: `at` while that entry still has the id (nothing before it
/// left the list meanwhile), else the first entry of the id. An id can be listed twice: an effect ended and waiting for the
/// holder's update, and a copy of it applied since.
pub(super) fn place_of(world: &World, holder: u32, id: i32, at: usize) -> Option<usize> {
    let o = world.get(holder)?;
    if o.effects.list.get(at).is_some_and(|e| e.id == id) {
        return Some(at);
    }
    o.effects.list.iter().position(|e| e.id == id)
}
