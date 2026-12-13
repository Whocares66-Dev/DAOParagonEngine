//! The walk over a holder's effects: one way to do something to each effect a filter picks.
//!
//! Ending the effects a script names, emptying a holder, applying or removing every effect of a holder made active or
//! suspended, and a holder's update are all the same walk with a different thing done at each effect. This module holds
//! the walk ([`for_each_matching_effect`]), what can be done at each effect ([`Callback`]), what that answers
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

use super::{EffectData, EffectList};
use crate::game::Game;
use crate::game::effects::life::Notify;
use crate::world::World;
use std::collections::HashMap;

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

/// A list of matchers ANDed (`EffectMatcherVector`: its constructor 0x00670B20, `PushBack` 0x00670A80, `Insert`
/// 0x006709D0 and `PushBackMatcher` 0x00672E70 are `default`, `require` and `exclude`, and
/// `ScriptBackend::MakeEffectFilter` 0x006741E0 a filter of one; `CGameEffect::MatchesAll` 0x00A64770): each entry is a
/// test and the answer that rejects the effect (its expected byte), and an effect matches when no entry's test answers
/// what rejects it. The empty filter matches every effect, which is how the walk removes all of them.
#[derive(Clone, Default)]
pub(crate) struct EffectFilter<'a> {
    // A predicate, a validity check, and the three protected durations fit inline.
    tests: [Option<(Test<'a>, bool)>; 5],
    extra: Vec<(Test<'a>, bool)>,
}

impl<'a> EffectFilter<'a> {
    /// The effect must pass the test (expected byte 0: it is rejected when the test fails).
    pub(crate) fn require(mut self, test: Test<'a>) -> Self {
        self.push(test, false);
        self
    }

    /// The effect must fail the test (expected byte 1: rejected when it passes).
    pub(crate) fn exclude(mut self, test: Test<'a>) -> Self {
        self.push(test, true);
        self
    }

    fn push(&mut self, test: Test<'a>, rejects: bool) {
        if let Some(slot) = self.tests.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some((test, rejects));
        } else {
            self.extra.push((test, rejects));
        }
    }

    /// `CGameEffect::MatchesAll` (0x00A64770): false at the first entry whose answer is the one that rejects.
    pub(crate) fn matches_all(&self, e: &EffectData) -> bool {
        !self
            .tests
            .iter()
            .flatten()
            .chain(&self.extra)
            .any(|(test, rejects)| test.holds(e) == *rejects)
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
    /// `EndEffect` (0x007A0A90): an effect not yet invalid ends, its REMOVE_EFFECT run unless the holder's events are
    /// off.
    End,
    /// `RemoveEffectAndDrop` (0x007A0C20): it ends, and goes from the list whether it had already ended or not: the
    /// emptying of a destroyed holder (`Functions::remove_all_effects_and_drop_quiet`), which `World::destroy` does
    /// itself.
    #[cfg(test)]
    RemoveAndDrop,
    /// `RemoveEffectKeep` (0x007A0C50): its remove handler runs and the effect stays listed and valid.
    RemoveKeep,
    /// `ApplyEffect` (0x007A0E30) on an effect the list holds: applied again, and kept (its answers are 0 and 3 for a
    /// listed effect; 1, a drop, is for a null one). [`super::suspend::apply_all_effects`].
    Apply,
    /// `AgeEffect` (0x007A0B10): the effect's update at its holder's update ([`super::age::age_one`]).
    Age,
}

/// `EffectsManager::ForEachMatchingEffect` (0x0079F5D0): the callback for each effect of the holder that matches, over
/// the list as it stood when the walk began (the copy at 0x0079F623; an effect an earlier callback took away is not
/// given). Each effect is tested when the walk reaches it (`MatchesAll`, CALL 0x0079F659), so it is judged as earlier
/// callbacks left it. A callback answering [`Walked::Drop`] has the effect taken off the list; then the holder's slot
/// 0x34 runs once, after the walk, if any was (0x0079F688..0x0079F694, `CCCreature::MarkEffectsDirty` 0x0069EB30: the
/// host's, which reads the list afresh).
///
/// Not ported, having nothing here to stand for: a holder with no `EffectList` (JZ 0x0079F60F; every object's effects
/// are its `Vec`, and a missing object walks nothing) and a null pointer in the list (JZ 0x0079F652; the list holds
/// only effects that were added).
///
/// [`Notify`] is the holder's events byte (+4): quiet, no REMOVE_EFFECT is raised (`RaiseRemoveEffect` 0x007A0840
/// tests it).
pub(crate) fn for_each_matching_effect(
    game: &mut crate::game::Game<'_>,
    holder: u32,
    filter: &EffectFilter<'_>,
    callback: Callback,
    notify: Notify,
) {
    walk_from(game, holder, 0, filter, callback, notify);
}

/// Walk storage for callbacks that can run scripts or otherwise change the holder's list. A nested walk can
/// borrow its own storage while the outer walk is suspended.
#[derive(Debug, Default)]
pub(super) struct WalkScratch {
    ids: Vec<i32>,
    seen: HashMap<i32, usize>,
}

/// Walk from the first effect that still needs a turn. Until a callback can change the list, each entry's index
/// is known, and dropping an entry just leaves the next one at the same index.
pub(super) fn walk_from(
    game: &mut Game<'_>,
    holder: u32,
    mut next: usize,
    filter: &EffectFilter<'_>,
    callback: Callback,
    notify: Notify,
) {
    let mut dropped = false;
    while let Some(listed) = game.world.effects(holder) {
        let Some((at, e)) = listed
            .list
            .iter()
            .enumerate()
            .skip(next)
            .find(|(_, e)| filter.matches_all(e))
        else {
            break;
        };
        let (id, invalid) = (e.id, e.invalid);
        if may_change_list(game.world, holder, e, callback) {
            dropped |= walk_with_snapshot(game, holder, at, filter, callback, notify);
            break;
        }
        if run_callback(game, holder, id, at, invalid, callback, notify) == Walked::Drop {
            drop_at(game.world, holder, at, callback);
            dropped = true;
            next = at;
        } else {
            next = at + 1;
        }
    }
    if dropped {
        // the holder's slot 0x34 (0x0069EB30), CALL 0x0079F694
        crate::game::creature_update::mark_effects_dirty(game.world, holder);
    }
}

fn may_change_list(world: &World, holder: u32, e: &EffectData, callback: Callback) -> bool {
    use super::life::EngineType;
    // A scripted removal can reenter the manager. A death can also walk and reapply innate visuals.
    let engine = EngineType::of(e.kind);
    let removal_can_change_list = matches!(engine, None | Some(EngineType::Death));
    match callback {
        Callback::End => !e.invalid && removal_can_change_list,
        #[cfg(test)]
        Callback::RemoveAndDrop => !e.invalid && removal_can_change_list,
        Callback::RemoveKeep => removal_can_change_list,
        Callback::Apply => {
            !e.invalid
                && matches!(
                    engine,
                    None | Some(EngineType::AreaOfEffect | EngineType::Death | EngineType::Paralysis)
                )
        }
        Callback::Age => !e.invalid && removal_can_change_list && super::age::may_expire(world, holder, e),
    }
}

fn walk_with_snapshot(
    game: &mut Game<'_>,
    holder: u32,
    first: usize,
    filter: &EffectFilter<'_>,
    callback: Callback,
    notify: Notify,
) -> bool {
    let mut scratch = std::mem::take(&mut game.world.effect_events_mut().walk);
    if let Some(listed) = game.world.effects(holder) {
        scratch.ids.extend(listed.list.iter().map(|e| e.id));
    }
    let dropped = walk_snapshot(game, holder, first, filter, callback, notify, &mut scratch);
    scratch.ids.clear();
    scratch.seen.clear();
    let cached = &mut game.world.effect_events_mut().walk;
    if scratch.ids.capacity() > cached.ids.capacity() {
        cached.ids = scratch.ids;
    }
    if scratch.seen.capacity() > cached.seen.capacity() {
        cached.seen = scratch.seen;
    }
    dropped
}

fn walk_snapshot(
    game: &mut Game<'_>,
    holder: u32,
    first: usize,
    filter: &EffectFilter<'_>,
    callback: Callback,
    notify: Notify,
    scratch: &mut WalkScratch,
) -> bool {
    let mut dropped = false;
    // Copies share an id. Count earlier occurrences, excluding the entries this walk dropped, to recover the
    // intended copy whenever a callback can have changed the positions on the holder's list.
    for &id in &scratch.ids[..first] {
        *scratch.seen.entry(id).or_default() += 1;
    }
    for (n, &id) in scratch.ids.iter().enumerate().skip(first) {
        let seen = scratch.seen.entry(id).or_default();
        let nth = *seen;
        *seen += 1;
        // One still listed is tested as it stands now (0x0079F659). The first match was already tested.
        let Some((at, e)) = game.world.effects(holder).and_then(|listed| nth_of(listed, id, nth)) else {
            continue;
        };
        if n != first && !filter.matches_all(e) {
            continue;
        }
        let may_change_list = may_change_list(game.world, holder, e, callback);
        if run_callback(game, holder, id, at, e.invalid, callback, notify) == Walked::Drop {
            // The answer alone sets the mark (MOV BL, 0x1 at 0x0079F681).
            dropped = true;
            *seen -= 1;
            let place = if may_change_list {
                game.world
                    .effects(holder)
                    .and_then(|listed| nth_of(listed, id, nth))
                    .map(|(at, _)| at)
            } else {
                Some(at)
            };
            if let Some(at) = place {
                drop_at(game.world, holder, at, callback);
            }
        }
    }
    dropped
}

fn nth_of(listed: &EffectList, id: i32, nth: usize) -> Option<(usize, &EffectData)> {
    listed.list.iter().enumerate().filter(|(_, e)| e.id == id).nth(nth)
}

fn drop_at(world: &mut World, holder: u32, at: usize, callback: Callback) {
    let Some(listed) = world.effects_mut(holder) else {
        return;
    };
    let e = &listed.list[at];
    let id = e.id;
    // A started instant effect's picture is the host's to play once.
    let pictured = e.visual.is_made() && (callback != Callback::Age || e.invalid);
    super::animation::remove_effect(listed, at);
    if pictured {
        super::visuals::stop_picture(world, holder, id);
    }
}

/// The walk's callback on the entry at `at`, the holder's effect `id`.
fn run_callback(
    game: &mut Game<'_>,
    holder: u32,
    id: i32,
    at: usize,
    invalid: bool,
    callback: Callback,
    notify: Notify,
) -> Walked {
    match callback {
        // EndEffect already leaves an invalid effect alone. A valid one drops on an immediate removal.
        Callback::End if invalid => Walked::Keep,
        Callback::End => super::life::end_listed_effect(game, holder, id, at, notify),
        #[cfg(test)]
        Callback::RemoveAndDrop => {
            if !invalid {
                super::life::end_listed_effect(game, holder, id, at, notify);
            }
            Walked::Drop
        }
        Callback::Age => super::age::age_one(game, holder, id, at),
        Callback::Apply => super::suspend::apply_listed_effect(game, holder, id, at, notify),
        Callback::RemoveKeep => {
            // 0x007A0C50: the removal alone, with the holder told its effects changed before the walk continues.
            super::life::remove(game, holder, id, at, notify);
            crate::game::creature_update::mark_effects_dirty(game.world, holder);
            Walked::Keep
        }
    }
}

/// Where the holder lists the effect `id` a walk or an end is at: `at` while that entry still has the id (nothing
/// before it left the list meanwhile), else the first entry of the id. An id can be listed twice: an effect ended and
/// waiting for the holder's update, and a copy of it applied since.
pub(super) fn place_of(world: &World, holder: u32, id: i32, at: usize) -> Option<usize> {
    listed_place(world.effects(holder)?, id, at)
}

fn listed_place(listed: &EffectList, id: i32, at: usize) -> Option<usize> {
    if listed.list.get(at).is_some_and(|e| e.id == id) {
        return Some(at);
    }
    listed.list.iter().position(|e| e.id == id)
}

pub(super) fn effect_at(world: &World, holder: u32, id: i32, at: usize) -> Option<&EffectData> {
    let listed = world.effects(holder)?;
    Some(&listed.list[listed_place(listed, id, at)?])
}

pub(super) fn effect_at_mut(world: &mut World, holder: u32, id: i32, at: usize) -> Option<&mut EffectData> {
    let listed = world.effects_mut(holder)?;
    let at = listed_place(listed, id, at)?;
    Some(&mut listed.list[at])
}

#[test]
fn expiring_one_upkeep_copy_preserves_the_other_valid_copys_cost() {
    use super::{DURATION_TEMPORARY, TYPE_UPKEEP, age::age_effects, life::apply_effect_on_object};
    let (mut world, area) = crate::test_support::world();
    let holder = crate::test_support::creature(&mut world, area, 0, crate::math::Vec3::ZERO);
    let game = &mut crate::scripting::delivery::functions(&mut world).game;
    game.world.clock_mut().now = 10.0;
    age_effects(game, holder);
    let mut effect = EffectData {
        id: 7,
        kind: TYPE_UPKEEP,
        duration_type: DURATION_TEMPORARY,
        duration_ms: 1000,
        creator: holder,
        script: crate::game::data_arrays::Lists {
            floats: vec![-20.0],
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    apply_effect_on_object(game, holder, effect.clone());
    effect.duration_ms = 10_000;
    apply_effect_on_object(game, holder, effect);
    assert_eq!(game.world.effects(holder).unwrap().valid().count(), 2);
    game.world.clock_mut().now = 11.0;
    age_effects(game, holder);
    assert_eq!(game.world.effects(holder).unwrap().valid().count(), 1);
    assert_eq!(game.world.creature(holder).unwrap().ability_upkeep_cost, -20.0);
}
