//! The effects manager's own parts (`EffectsManager`, 0x007A.... and 0x0079F...): its one walk over a holder's effects with
//! matchers (`ForEachMatchingEffect` 0x0079F5D0, `CGameEffect::MatchesAll` 0x00A64770; `EffectList::CollectEffectsMatchingPattern` 0x00A64A80 keeps those it accepts, `EffectList::RemoveEffect` 0x00A64840 takes one out of the list and refreshes the top animation effect, which is found on demand here, `effects/animation.rs`), the three callbacks it is given to
//! remove effects with, and the native handlers of the types it has no script for that change a holder's numbers: movement
//! rate (9 and 11), alpha (10) and camera shake (6).
//!
//! An ended effect is the exe's: `EndEffect` (0x007A0A90, [`Functions::end_effect`]) marks the effect invalid and runs its
//! remove handler, and the effect then stays listed, invalid, until its holder's next update drops it (`AgeEffect` 0x007A0B10
//! answers 1 for an invalid one), or goes at once where the holder's immediate byte (+5) is set or the walk's callback drops
//! it. Every query passes over an invalid effect; the list's top animation effect does not, until the list drops it.

use super::{DURATION_TEMPORARY, EffectData};
use crate::scripting::functions::Functions;
use crate::world::World;

/// The type of a movement rate effect (the manager's table entry 9, `ApplyMovementRate` 0x007A0610).
pub(super) const TYPE_MOVEMENT_RATE: i32 = 9;
/// The type of an alpha effect (10, `ApplyAlpha` 0x007A06F0).
pub(super) const TYPE_ALPHA: i32 = 10;
/// The type of a movement rate debuff (11: the same handler, the product over 9 and 11).
pub(super) const TYPE_MOVEMENT_RATE_DEBUFF: i32 = 11;
/// The type of a camera shake (6, `ApplyCameraShake` 0x0079F300).
pub(super) const TYPE_CAMERA_SHAKE: i32 = 6;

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
    /// `RemoveEffectAndDrop` (0x007A0C20): it ends, and goes from the list whether it had already ended or not.
    RemoveAndDrop,
    /// `RemoveEffectKeep` (0x007A0C50): its remove handler runs and the effect stays listed and valid.
    RemoveKeep,
    /// `ApplyEffect` (0x007A0E30) on an effect the list holds: applied again, and kept (its answers are 0 and 3 for a listed
    /// effect; 1, a drop, is for a null one). [`super::apply::apply_all_effects`].
    Apply,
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
    /// `events` is the holder's events byte (+4, set by its constructor, cleared by the quiet removals 0x007A16F0): off, no
    /// REMOVE_EFFECT is raised (`RaiseRemoveEffect` 0x007A0840 tests it).
    pub(crate) fn for_each_matching_effect(
        &mut self,
        holder: u32,
        filter: &EffectFilter<'_>,
        callback: Callback,
        events: bool,
    ) {
        let ids: Vec<i32> = self
            .world
            .get(holder)
            .map_or_else(Vec::new, |o| o.effects.iter().map(|e| e.id).collect());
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
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.id == id)
                        .nth(nth)
                        .map(|(at, _)| at)
                })
            };
            // An effect gone from the list is the exe's dangling pointer, which its walk is not safe against: not given.
            // One still listed is tested as it stands now (0x0079F659).
            let Some(at) = place(self.world) else { continue };
            if !self
                .world
                .get(holder)
                .is_some_and(|o| filter.matches_all(&o.effects[at]))
            {
                continue;
            }
            if self.run_callback(holder, id, at, callback, events) != Walked::Drop {
                continue; // JNZ 0x0079F673
            }
            // The answer alone sets the mark (MOV BL, 0x1 at 0x0079F681).
            dropped = true;
            dropped_ids.push(id);
            if let Some(p) = place(self.world)
                && let Some(o) = self.world.get_mut(holder)
            {
                let pictured = super::apply::had_picture(&o.effects[p]);
                super::animation::remove_effect(o, p); // CALL 0x0079F67C (`EffectList::RemoveEffect`)
                if pictured {
                    super::apply::stop_picture(self.world, holder, id); // the walk's removal stops its picture (RemoveEffect, CALL 0x007A0C5F)
                }
            }
        }
        if dropped {
            crate::game::creature_update::mark_effects_dirty(self.world, holder); // the holder's slot 0x34 (0x0069EB30), CALL 0x0079F694
        }
    }

    /// The walk's callback on the entry at `at`, the holder's effect `id`.
    fn run_callback(&mut self, holder: u32, id: i32, at: usize, callback: Callback, events: bool) -> Walked {
        let Some(invalid) = self
            .world
            .get(holder)
            .and_then(|o| o.effects.get(at))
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
            Callback::End => self.end_effect(holder, id, events),
            Callback::RemoveAndDrop => {
                // `RemoveEffectAndDrop` (0x007A0C20): `EndEffect`, then the answer 1 whatever it answered.
                if !invalid {
                    self.end_effect(holder, id, events);
                }
                Walked::Drop
            }
            Callback::Apply => {
                // The callback `ApplyAllEffects` pushes for the walk.
                super::apply::apply_listed_effect(self, holder, id, at, events); // PUSH 0x7A0E30 at 0x007A1699
                Walked::Keep
            }
            Callback::RemoveKeep => {
                // 0x007A0C50: the handler alone, not the invalid mark; a scripted type's REMOVE_EFFECT is raised still.
                self.run_remove_handlers(holder, id, at, events);
                // `RemoveEffect` answers 1 on every path a listed effect takes (its native path at 0x007A0A6E; each handler
                // of the table, 0x007A0150, 0x007A05F0, 0x007A0520, 0x007A0690, 0x0079FA30, 0x007A1410, answers 1), so
                // the holder's slot 0x34 runs (CMP at 0x007A0C64, CALL EDX at 0x007A0C70) before the answer 3.
                crate::game::creature_update::mark_effects_dirty(self.world, holder);
                Walked::Keep
            }
        }
    }

    /// `RemoveEffectKeep`'s `EffectsManager::RemoveEffect` (0x007A08E0) for an effect that stays: the REMOVE_EFFECT of a
    /// scripted type, the native handler (movement rate, alpha without the effect, an area of effect asked to end, the death
    /// effect's innate visuals started again), and the upkeep sum without it; the effect is not marked invalid and not
    /// taken from the list.
    fn run_remove_handlers(&mut self, holder: u32, id: i32, at: usize, events: bool) {
        let Some(e) =
            place_of(self.world, holder, id, at).and_then(|p| self.world.get(holder).map(|o| o.effects[p].clone()))
        else {
            return;
        };
        self.raise_remove_effect(holder, &e, events);
        // The holder's slot 0x74 (0x007A0983) for a type with no handler, `SEffectsHolder_OnSyncEffectRemoved` (0x006B9330) on a
        // creature: the flags it clears are the kept effect's.
        let mut e = e;
        if !super::apply::has_handler(e.kind) {
            super::animation::s_effects_holder_on_sync_effect_removed(self.world, self.data, holder, &mut e);
            if let Some(p) = place_of(self.world, holder, id, at)
                && let Some(o) = self.world.get_mut(holder)
            {
                o.effects[p].marks.clone_from(&e.marks);
            }
        }
        self.world.remove_native_numbers(holder, &e);
        // The remove handlers of types 2, 4, 5 and 8 (`RemoveVisualEffect` 0x007A0150, directly or from `RemoveAreaOfEffect` 0x007A0520
        // and `RemoveParalyze` 0x007A05F0; the table at 0x007A1820): the visual made is stopped and its handle (+0x74) put back to
        // -1, while the effect stays listed and valid.
        if super::apply::VISUAL_REMOVE_HANDLER_TYPES.contains(&e.kind) {
            super::apply::remove_visual_effect(self.world, holder, id); // RemoveVisualEffect 0x007A0150 (CALL 0x007A021A)
        }
        if e.kind == super::TYPE_UPKEEP {
            self.upkeep_sum_without(holder, id);
        }
        // The follow list and the revive (0x007A0928, 0x007A09B0), as an ended effect has them. The kept effect is still held,
        // so a simulated death of this very effect counts in `HasSimulateDeath` as the exe's list still has it (0x007A09B0).
        super::apply::remove_effect_tail(self.world, holder, &e);
        if e.kind == super::TYPE_DEATH {
            self.restart_innate_visuals(holder, events);
        }
        // `RemoveAreaOfEffect` (0x007A0520): its area of effect ended and the kept effect's object 0 put back to -1.
        if e.kind == super::TYPE_AOE {
            self.remove_area_of_effect(&mut e);
            if let Some(p) = place_of(self.world, holder, id, at)
                && let Some(o) = self.world.get_mut(holder)
            {
                o.effects[p].objects.clone_from(&e.objects);
            }
        }
    }

    /// `EffectsHolder::RemoveMatchingEffects` (0x007A0C90): the manager's `EndMatchingEffects` (0x007A0AF0) over the matching
    /// effects, with the equipped (4), innate (5) and death (6) effects excluded unless `include_protected`.
    pub(crate) fn remove_matching_effects(&mut self, holder: u32, filter: EffectFilter<'_>, include_protected: bool) {
        let filter = if include_protected {
            filter
        } else {
            filter
                .exclude(Test::DurationType(6))
                .exclude(Test::DurationType(5))
                .exclude(Test::DurationType(4))
        };
        self.for_each_matching_effect(holder, &filter, Callback::End, true);
    }

    /// `SEffectsHolder::RemoveAllEffectsAndDropQuiet` (0x007A16F0, from `CCObject`'s destructor): the holder's events off, every
    /// effect through `RemoveEffectAndDrop` (0x007A0C20, by `RemoveAllEffectsAndDrop` 0x007A1570 with the empty filter): each
    /// not yet ended ends with its native handler and no REMOVE_EFFECT, and the list is left empty, protected effects too.
    #[allow(dead_code)] // The tests' and the host's: `World::destroy` has no `Functions`, and does the AOE end itself.
    pub(crate) fn remove_all_effects_and_drop_quiet(&mut self, holder: u32) {
        self.for_each_matching_effect(holder, &EffectFilter::default(), Callback::RemoveAndDrop, false);
    }

    /// `SEffectsHolder::RemoveAllEffects` (0x007A1710, through `RemoveAllEffectsKeep` 0x007A15E0): the holder's events off and
    /// its keep byte (+5) on, every effect's remove handler run and none taken off the list (the holder is being reset, as
    /// an area of effect's owner is: combat/aoe.rs). Not an end: no effect is marked invalid.
    /// Its callers' calls: a creature's or item's effects hidden (`CCCreature::SetEffectsActive` 0x006A0F10, a cutscene actor's hide;
    /// `SetEquippedItemsEffectsActive` 0x006A00D0) through [`super::apply_requested_effects`], and a hand item's before its weapon model is rebuilt (`CallVisualSlot6`, `reapply_hand_item_effects`).
    /// With the keep byte set, a visual it stops goes at once, its cessation not played (`RemoveVisualEffect` 0x007A0150).
    pub(crate) fn remove_all_effects_keep(&mut self, holder: u32) {
        super::apply::keeping(self, holder, |f| {
            f.for_each_matching_effect(holder, &EffectFilter::default(), Callback::RemoveKeep, false);
        });
    }
}

/// Where the holder lists the effect `id` a walk or an end is at: `at` while that entry still has the id (nothing before it
/// left the list meanwhile), else the first entry of the id. An id can be listed twice: an effect ended and waiting for the
/// holder's update, and a copy of it applied since.
pub(super) fn place_of(world: &World, holder: u32, id: i32, at: usize) -> Option<usize> {
    let o = world.get(holder)?;
    if o.effects.get(at).is_some_and(|e| e.id == id) {
        return Some(at);
    }
    o.effects.iter().position(|e| e.id == id)
}

/// The product of float 1 of the engine arguments of a holder's valid effects of a type, times `initial`, the effect whose id
/// is `excluded` left out (`EffectsManager::GetEffectFloatProduct` 0x0079F910; an `excluded` of -1 leaves none out).
pub(crate) fn effect_float_product(world: &World, holder: u32, kind: i32, initial: f32, excluded: i32) -> f32 {
    let mut filter = EffectFilter::default()
        .require(Test::Type(kind))
        .require(Test::Invalid(false));
    if excluded != -1 {
        filter = filter.exclude(Test::Id(excluded));
    }
    world.get(holder).map_or(initial, |o| {
        o.effects
            .iter()
            .filter(|e| filter.matches_all(e))
            .fold(initial, |product, e| product * engine_float_1(e))
    })
}

/// `CDataArrays::GetFloat(1)` of the effect's engine arguments (+0x54: 0x00A5A250 at 0x0079F9F3), the multiplier a movement rate
/// or alpha effect carries. A list too short answers 0.0 (`CDataArrays::GetFloat` returns `FLDZ` for an index past the end or no list, 0x00A5A279).
fn engine_float_1(e: &EffectData) -> f32 {
    e.engine.floats.get(1).copied().unwrap_or(0.0)
}

impl World {
    /// The multipliers a holder's movement rate effects make, handed to holder slot 0x58 (`CCCreature::SetAnimationSpeed`
    /// 0x006A3700, +0xA94: the creature's animation speed, which no function reads); a holder of another kind has the
    /// base's empty slot (0x00455850).
    fn set_movement_rate(&mut self, holder: u32, rate: f32) {
        if let Some(o) = self.get_mut(holder)
            && o.kind == crate::world::ObjectType::Creature
        {
            o.creature.animation_speed = Some(rate);
        }
    }

    /// Slot 0x5C (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94 of any object): the alpha scale its draw is multiplied by.
    fn set_fade_scale(&mut self, holder: u32, alpha: f32) {
        if let Some(o) = self.get_mut(holder) {
            o.fade_scale = alpha;
        }
    }

    /// The movement rate recomputed: the product over types 9 and 11, `initial` and `excluded` as the apply or remove gives them
    /// (`ApplyMovementRate` 0x007A0610, `RemoveMovementRate` 0x007A0690).
    fn recompute_movement_rate(&mut self, holder: u32, initial: f32, excluded: i32) {
        let rate = effect_float_product(self, holder, TYPE_MOVEMENT_RATE, initial, excluded);
        let rate = effect_float_product(self, holder, TYPE_MOVEMENT_RATE_DEBUFF, rate, excluded);
        self.set_movement_rate(holder, rate);
    }

    /// The apply handlers of the native types that act on the holder's numbers, run by the apply (0x007A0E30) before the
    /// effect is listed. The answer is the handler's: 0 for the effect to go on, 1 for it to be marked invalid and listed
    /// (`ApplyCameraShake`: only a temporary shake is carried out, the host's `camera_shakes`).
    pub(super) fn apply_native_numbers(&mut self, holder: u32, e: &EffectData) -> i32 {
        match e.kind {
            TYPE_MOVEMENT_RATE | TYPE_MOVEMENT_RATE_DEBUFF => {
                // Both types share one handler (0x007A0610) that starts from this effect's own float.
                self.recompute_movement_rate(holder, engine_float_1(e), e.id);
                0
            }
            TYPE_ALPHA => {
                let alpha = effect_float_product(self, holder, TYPE_ALPHA, engine_float_1(e), e.id);
                self.set_fade_scale(holder, alpha);
                0
            }
            TYPE_CAMERA_SHAKE if e.duration_type == DURATION_TEMPORARY => {
                self.camera_shakes.push((holder, e.clone()));
                0
            }
            TYPE_CAMERA_SHAKE => 1,
            _ => 0,
        }
    }

    /// The remove handlers of the same types (`RemoveMovementRate` 0x007A0690, `RemoveAlpha` 0x0079FA30): the product without
    /// the effect, from 1.0.
    pub(super) fn remove_native_numbers(&mut self, holder: u32, e: &EffectData) {
        match e.kind {
            TYPE_MOVEMENT_RATE | TYPE_MOVEMENT_RATE_DEBUFF => self.recompute_movement_rate(holder, 1.0, e.id),
            TYPE_ALPHA => {
                let alpha = effect_float_product(self, holder, TYPE_ALPHA, 1.0, e.id);
                self.set_fade_scale(holder, alpha);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::ObjectType;

    /// Fixture: an effect of type `kind` with id `id`, invalid or not, carrying `float` as its engine float 1.
    fn effect(id: i32, kind: i32, invalid: bool, float: f32) -> EffectData {
        let mut e = EffectData {
            id,
            kind,
            invalid,
            ..Default::default()
        };
        e.engine.floats = vec![0.0, float];
        e
    }

    /// `EffectMatcher::InvalidWordIs` (0x006953E0) asked with 0: `CMP EDX, [ESP + 0x8]` / `SETZ AL` (0x006953E9..0x006953ED)
    /// accepts an effect whose +0x48 is clear.
    #[test]
    fn invalid_word_is_0_accepts_a_valid_effect() {
        let filter = EffectFilter::default().require(Test::Invalid(false));
        assert!(filter.matches_all(&effect(1, TYPE_ALPHA, false, 1.0)));
    }

    /// Asked with 0, it refuses an effect whose word is set (made invalid by SetIsCurrentEffectValid(FALSE) or its removal),
    /// so a filter that requires it passes over that effect.
    #[test]
    fn invalid_word_is_0_refuses_an_invalid_effect() {
        let filter = EffectFilter::default().require(Test::Invalid(false));
        assert!(!filter.matches_all(&effect(1, TYPE_ALPHA, true, 1.0)));
    }

    /// `EffectMatcher::IdIs` (0x006517B0): `CMP EDX, [ESP + 0x8]` / `SETZ AL` (0x006517B9..0x006517BD) accepts an
    /// effect whose id (+0x20) is the value asked.
    #[test]
    fn id_is_0x006517b0_accepts_an_effect_of_the_id() {
        let filter = EffectFilter::default().require(Test::Id(7));
        assert!(filter.matches_all(&effect(7, TYPE_ALPHA, false, 1.0)));
    }

    /// It compares the id alone: an id one off is refused, and a matching type does not stand in for it.
    #[test]
    fn id_is_0x006517b0_refuses_any_other_id() {
        let filter = EffectFilter::default().require(Test::Id(7));
        assert!(!filter.matches_all(&effect(8, TYPE_ALPHA, false, 1.0)));
        assert!(!filter.matches_all(&effect(6, 7, false, 1.0)));
    }

    /// Asked with the set word, the same compare answers the other way: only an invalid effect passes.
    #[test]
    fn invalid_word_is_set_accepts_only_an_invalid_effect() {
        let filter = EffectFilter::default().require(Test::Invalid(true));
        assert!(filter.matches_all(&effect(1, TYPE_ALPHA, true, 1.0)));
        assert!(!filter.matches_all(&effect(1, TYPE_ALPHA, false, 1.0)));
    }

    /// `EffectMatcher::TypeIs` (0x00651810): `CMP EDX, [ESP + 0x8]` / `SETZ AL` on +0x24 (0x00651819..0x0065181D) accepts an
    /// effect of the type asked.
    #[test]
    fn type_is_accepts_the_type_asked() {
        let filter = EffectFilter::default().require(Test::Type(TYPE_MOVEMENT_RATE));
        assert!(filter.matches_all(&effect(1, TYPE_MOVEMENT_RATE, false, 1.0)));
    }

    /// The compare is of the whole word: any other type, its neighbours included, is refused.
    #[test]
    fn type_is_refuses_every_other_type() {
        let filter = EffectFilter::default().require(Test::Type(TYPE_MOVEMENT_RATE));
        for other in [
            TYPE_MOVEMENT_RATE - 1,
            TYPE_ALPHA,
            TYPE_MOVEMENT_RATE_DEBUFF,
            TYPE_CAMERA_SHAKE,
            0,
            -1,
            1004,
        ] {
            assert!(!filter.matches_all(&effect(1, other, false, 1.0)), "type {other}");
        }
    }

    /// `EffectMatcher::CreatorIs` (0x006517D0): `CMP EDX, [ESP + 0x8]` / `SETZ AL` on +0x40 (0x006517D4..0x006517DD) accepts
    /// exactly an effect whose creator is the one asked and refuses any other, its neighbours and OBJECT_INVALID included.
    #[test]
    fn creator_is_accepts_only_the_creator_asked() {
        let creator_is = |creator: u32| move |e: &EffectData| e.creator == creator;
        let made = creator_is(7);
        let filter = EffectFilter::default().require(Test::When(&made));
        let by = |creator: u32| EffectData {
            creator,
            ..effect(1, TYPE_ALPHA, false, 1.0)
        };
        assert!(filter.matches_all(&by(7)));
        for other in [6, 8, 0, crate::scripting::value::OBJECT_INVALID] {
            assert!(!filter.matches_all(&by(other)), "creator {other:x}");
        }
    }

    /// Excluded (expected byte 1), the matcher lets through every type but the one asked.
    #[test]
    fn type_is_excluded_rejects_only_the_type_asked() {
        let filter = EffectFilter::default().exclude(Test::Type(TYPE_ALPHA));
        assert!(!filter.matches_all(&effect(1, TYPE_ALPHA, false, 1.0)));
        assert!(filter.matches_all(&effect(1, TYPE_MOVEMENT_RATE, false, 1.0)));
    }

    /// `CCCreature::SetAnimationSpeed` (0x006A3700): the creature's +0xA94 takes the rate exactly (`FSTP` at 0x006A3704), each
    /// call replacing the last: an apply's 0.5 is held, and the removal's product from 1.0 replaces it.
    #[test]
    fn set_animation_speed_stores_the_rate_given_replacing_the_last() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let slow = effect(1, TYPE_MOVEMENT_RATE, false, 0.5);
        w.apply_native_numbers(c, &slow);
        assert_eq!(w.get(c).unwrap().creature.animation_speed, Some(0.5));
        w.remove_native_numbers(c, &slow);
        assert_eq!(w.get(c).unwrap().creature.animation_speed, Some(1.0));
    }

    /// The setter is one store (0x006A3700..0x006A370A): nothing of the creature but its animation speed changes.
    #[test]
    fn set_animation_speed_writes_nothing_else() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let before = w.get(c).unwrap().clone();
        w.apply_native_numbers(c, &effect(1, TYPE_MOVEMENT_RATE_DEBUFF, false, 0.25));
        let mut after = w.get(c).unwrap().clone();
        assert_eq!(after.creature.animation_speed, Some(0.25));
        after.creature.animation_speed = before.creature.animation_speed;
        assert_eq!(format!("{after:?}"), format!("{before:?}"));
    }

    /// Fixture: an effect of duration type `duration`.
    fn lasting(duration: i32) -> EffectData {
        EffectData {
            id: 1,
            duration_type: duration,
            ..Default::default()
        }
    }

    /// `EffectMatcher::DurationTypeIs` (0x00695400): `CMP EDX, [ESP + 0x8]` / `SETZ AL` on +0x28 (0x00695409..0x0069540D)
    /// accepts an effect of the duration type asked.
    #[test]
    fn duration_type_is_accepts_the_type_asked() {
        let filter = EffectFilter::default().require(Test::DurationType(super::super::DURATION_INNATE));
        assert!(filter.matches_all(&lasting(super::super::DURATION_INNATE)));
    }

    /// Any other duration type is refused.
    #[test]
    fn duration_type_is_refuses_every_other_type() {
        use super::super::{DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT};
        let filter = EffectFilter::default().require(Test::DurationType(DURATION_INNATE));
        for other in [DURATION_INSTANT, DURATION_TEMPORARY, 3, DURATION_DEATH, 0, -1] {
            assert!(!filter.matches_all(&lasting(other)), "duration type {other}");
        }
    }

    /// Excluded (expected byte 1), the matcher rejects the types asked and lets the rest through, as the shapechange
    /// search leaves out 1, 5 and 6.
    #[test]
    fn duration_type_is_excluded_lets_the_others_through() {
        use super::super::{DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT};
        let filter = EffectFilter::default()
            .exclude(Test::DurationType(DURATION_INSTANT))
            .exclude(Test::DurationType(DURATION_INNATE))
            .exclude(Test::DurationType(DURATION_DEATH));
        for left_out in [DURATION_INSTANT, DURATION_INNATE, DURATION_DEATH] {
            assert!(!filter.matches_all(&lasting(left_out)), "duration type {left_out}");
        }
        for kept in [DURATION_TEMPORARY, 3] {
            assert!(filter.matches_all(&lasting(kept)), "duration type {kept}");
        }
    }

    /// Fixture: a creature holding an alpha effect (multiplier 0.5) of each duration type given, ids from 1, its fade scale
    /// set as the alpha handler left it.
    fn holder_with(durations: &[i32]) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.effects = durations
            .iter()
            .zip(1..)
            .map(|(&duration_type, id)| EffectData {
                duration_type,
                ..effect(id, TYPE_ALPHA, false, 0.5)
            })
            .collect();
        o.fade_scale = 0.5;
        (w, c)
    }

    /// The ids of the holder's effects still listed, and whether each is still valid.
    fn listed(w: &World, c: u32) -> Vec<(i32, bool)> {
        w.get(c).unwrap().effects.iter().map(|e| (e.id, !e.invalid)).collect()
    }

    /// With includeProtected 0, `DurationTypeIs(4)` is pushed excluded (0x007A0CF7..0x007A0D0C): an equipped effect is
    /// not ended. It stays listed and valid, and its remove handler (`RemoveAlpha` 0x0079FA30) does not run, so the fade
    /// scale stays as it was.
    #[test]
    fn remove_matching_effects_spares_an_equipped_effect() {
        let (mut w, c) = holder_with(&[super::super::DURATION_EQUIPPED]);
        Functions::new(&mut w).remove_matching_effects(c, EffectFilter::default(), false);
        assert_eq!(listed(&w, c), [(1, true)]);
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5);
    }

    /// `DurationTypeIs(5)` excluded (0x007A0CD6..0x007A0CEB): an innate effect stays listed and valid.
    #[test]
    fn remove_matching_effects_spares_an_innate_effect() {
        let (mut w, c) = holder_with(&[super::super::DURATION_INNATE]);
        Functions::new(&mut w).remove_matching_effects(c, EffectFilter::default(), false);
        assert_eq!(listed(&w, c), [(1, true)]);
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5);
    }

    /// `DurationTypeIs(6)` excluded (0x007A0CB5..0x007A0CCA): a death effect stays listed and valid.
    #[test]
    fn remove_matching_effects_spares_a_death_effect() {
        let (mut w, c) = holder_with(&[super::super::DURATION_DEATH]);
        Functions::new(&mut w).remove_matching_effects(c, EffectFilter::default(), false);
        assert_eq!(listed(&w, c), [(1, true)]);
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5);
    }

    /// With includeProtected 0, every matching effect of another duration type goes through `EndMatchingEffects`
    /// (CALL 0x007A0AF0 at 0x007A0D15): instant, temporary and permanent effects are ended, listed invalid until the holder's
    /// update (`EndEffect` 0x007A0A90 answers 3). Their remove handler runs, so the alpha is the product without them, 1.0.
    /// The protected effects beside them stay valid.
    #[test]
    fn remove_matching_effects_ends_every_unprotected_effect() {
        use super::super::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_INSTANT, DURATION_PERMANENT};
        let (mut w, c) = holder_with(&[
            DURATION_INSTANT,
            DURATION_TEMPORARY,
            DURATION_PERMANENT,
            DURATION_EQUIPPED,
            DURATION_INNATE,
            DURATION_DEATH,
        ]);
        Functions::new(&mut w).remove_matching_effects(c, EffectFilter::default(), false);
        assert_eq!(
            listed(&w, c),
            [(1, false), (2, false), (3, false), (4, true), (5, true), (6, true)]
        );
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5 * 0.5 * 0.5);
    }

    /// The unprotected effect ends alone: the alpha handler recomputes without it, from 1.0 (`RemoveAlpha` 0x0079FA30).
    #[test]
    fn remove_matching_effects_runs_the_remove_handler_of_an_ended_effect() {
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY]);
        Functions::new(&mut w).remove_matching_effects(c, EffectFilter::default(), false);
        assert_eq!(listed(&w, c), [(1, false)]);
        assert_eq!(w.get(c).unwrap().fade_scale, 1.0);
    }

    /// With includeProtected 1, the JNZ at 0x007A0CAC skips the pushes: equipped, innate and death effects end like any
    /// other.
    #[test]
    fn remove_matching_effects_including_protected_ends_them_too() {
        use super::super::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE};
        let (mut w, c) = holder_with(&[DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH, DURATION_TEMPORARY]);
        Functions::new(&mut w).remove_matching_effects(c, EffectFilter::default(), true);
        assert!(listed(&w, c).iter().all(|&(_, valid)| !valid));
        assert_eq!(w.get(c).unwrap().fade_scale, 1.0);
    }

    /// The caller's matchers and the added ones are ANDed in the one walk (0x007A0AF0 → `ForEachMatchingEffect`
    /// 0x0079F5D0): an effect the caller's filter refuses stays, whatever its duration type, and with includeProtected
    /// 1 too.
    #[test]
    fn remove_matching_effects_leaves_what_the_callers_filter_refuses() {
        use super::super::DURATION_EQUIPPED;
        for include_protected in [false, true] {
            let (mut w, c) = holder_with(&[DURATION_TEMPORARY, DURATION_TEMPORARY, DURATION_EQUIPPED]);
            let filter = EffectFilter::default().require(Test::Id(2));
            Functions::new(&mut w).remove_matching_effects(c, filter, include_protected);
            assert_eq!(
                listed(&w, c),
                [(1, true), (2, false), (3, true)],
                "includeProtected {include_protected}"
            );
        }
    }

    /// `RemoveEffectAndDrop` (0x007A0C20) hands a valid effect to `EndEffect` (CALL 0x007A0A90 at 0x007A0C2F): it ends, its
    /// remove handler (`RemoveAlpha` 0x0079FA30) recomputing the alpha without it, and it is no longer listed.
    #[test]
    fn remove_effect_and_drop_ends_a_valid_effect_and_drops_it() {
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY]);
        Functions::new(&mut w).for_each_matching_effect(c, &EffectFilter::default(), Callback::RemoveAndDrop, true);
        assert!(listed(&w, c).is_empty());
        assert_eq!(w.get(c).unwrap().fade_scale, 1.0);
    }

    /// An effect already ended is skipped by `EndEffect` (`CMP [ESI + 0x48], 0` / JNZ at 0x007A0A9D), so its handler does
    /// not run again and the fade scale stays; the answer 1 (0x007A0C3D) still has the walk take it off the list.
    #[test]
    fn remove_effect_and_drop_drops_an_ended_effect_without_ending_it_again() {
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY, DURATION_TEMPORARY]);
        w.get_mut(c).unwrap().effects[0].invalid = true;
        Functions::new(&mut w).for_each_matching_effect(c, &EffectFilter::default(), Callback::RemoveAndDrop, true);
        assert!(listed(&w, c).is_empty());
        // Only the valid effect's handler ran: from 0.5, the product without it over no valid alpha effect is 1.0.
        assert_eq!(w.get(c).unwrap().fade_scale, 1.0);

        let (mut w, c) = holder_with(&[DURATION_TEMPORARY]);
        w.get_mut(c).unwrap().effects[0].invalid = true;
        Functions::new(&mut w).for_each_matching_effect(c, &EffectFilter::default(), Callback::RemoveAndDrop, true);
        assert!(listed(&w, c).is_empty());
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5);
    }

    /// The quiet removal (0x007A16F0, events off) drops every effect through it, the equipped, innate and death ones too,
    /// each valid one's native handler still running.
    #[test]
    fn remove_effect_and_drop_quietly_empties_the_holder_protected_effects_too() {
        use super::super::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE};
        let (mut w, c) = holder_with(&[DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH, DURATION_TEMPORARY]);
        Functions::new(&mut w).remove_all_effects_and_drop_quiet(c);
        assert!(listed(&w, c).is_empty());
        assert_eq!(w.get(c).unwrap().fade_scale, 1.0);
    }

    /// `RemoveAllEffectsAndDrop` (0x007A1570) walks with `RemoveEffectAndDrop` (PUSH 0x7A0C20): an effect already ended is
    /// dropped beside the valid ones without its handler running again, so with only ended effects the fade scale stays.
    #[test]
    fn remove_all_effects_and_drop_drops_ended_effects_without_their_handler() {
        use super::super::DURATION_EQUIPPED;
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY, DURATION_EQUIPPED]);
        for e in &mut w.get_mut(c).unwrap().effects {
            e.invalid = true;
        }
        Functions::new(&mut w).remove_all_effects_and_drop_quiet(c);
        assert!(listed(&w, c).is_empty());
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5);
    }

    /// `RemoveAllEffectsKeep` (0x007A15E0) walks every effect with `RemoveEffectKeep` (PUSH 0x7A0C50): the alpha effect's
    /// remove handler (`RemoveAlpha` 0x0079FA30) runs, its product taken without it, 1.0, while it stays listed.
    #[test]
    fn remove_all_effects_keep_runs_each_effects_remove_handler() {
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY]);
        Functions::new(&mut w).remove_all_effects_keep(c);
        assert_eq!(listed(&w, c), [(1, true)]);
        assert_eq!(w.get(c).unwrap().fade_scale, 1.0);
    }

    /// No effect is dropped or marked invalid, whatever its duration type: the equipped, innate and death ones stay too.
    #[test]
    fn remove_all_effects_keep_leaves_every_effect_listed_and_valid() {
        use super::super::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT};
        let (mut w, c) = holder_with(&[
            DURATION_TEMPORARY,
            DURATION_PERMANENT,
            DURATION_EQUIPPED,
            DURATION_INNATE,
            DURATION_DEATH,
        ]);
        Functions::new(&mut w).remove_all_effects_keep(c);
        assert_eq!(listed(&w, c), [(1, true), (2, true), (3, true), (4, true), (5, true)]);
    }

    /// `RemoveAllEffects` (0x007A1710): `RemoveEffectKeep` answers 3 for every effect, so the walk drops none, but its own
    /// call of the holder's slot 0x34 after `RemoveEffect`'s answer 1 (CMP at 0x007A0C64, CALL EDX at 0x007A0C70,
    /// `MarkEffectsDirty` 0x0069EB30) marks the creature's effects dirty.
    #[test]
    fn remove_effect_keep_0x007a0c50_marks_the_holders_effects_dirty() {
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY, DURATION_TEMPORARY]);
        w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
        Functions::new(&mut w).remove_all_effects_keep(c);
        assert!(w.get(c).unwrap().creature.timers.effects_dirty);
        assert_eq!(listed(&w, c), [(1, true), (2, true)]);
    }

    /// With no effect to give the callback, `RemoveEffectKeep` never runs, and nothing marks the holder dirty.
    #[test]
    fn remove_all_effects_keep_with_no_effect_leaves_the_holder_clean() {
        let (mut w, c) = holder_with(&[]);
        w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
        Functions::new(&mut w).remove_all_effects_keep(c);
        assert!(!w.get(c).unwrap().creature.timers.effects_dirty);
    }

    /// The holder's slot 0x34 (CALL EDX at 0x007A0C3B, `MarkEffectsDirty` 0x0069EB30) runs, for an ended effect and for one
    /// already ended alike: the creature's effects are dirty.
    #[test]
    fn remove_effect_and_drop_marks_the_holders_effects_dirty() {
        for invalid in [false, true] {
            let (mut w, c) = holder_with(&[DURATION_TEMPORARY]);
            let o = w.get_mut(c).unwrap();
            o.effects[0].invalid = invalid;
            o.creature.timers.effects_dirty = false;
            Functions::new(&mut w).for_each_matching_effect(c, &EffectFilter::default(), Callback::RemoveAndDrop, true);
            assert!(w.get(c).unwrap().creature.timers.effects_dirty, "invalid {invalid}");
        }
    }

    /// `ForEachMatchingEffect` (0x0079F5D0): the loop (0x0079F630..0x0079F686) gives the callback each effect that
    /// `MatchesAll` accepts, in list order. An effect it refuses (JZ 0x0079F683) gets no callback and stays listed.
    #[test]
    fn for_each_matching_effect_gives_only_matching_effects_in_list_order() {
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY, DURATION_TEMPORARY, DURATION_TEMPORARY]);
        let filter = EffectFilter::default().exclude(Test::Id(2));
        Functions::new(&mut w).for_each_matching_effect(c, &filter, Callback::RemoveAndDrop, true);
        // Each callback's end hands its pose (`effect_poses`) in the order the walk reached it.
        assert_eq!(w.effect_poses, [(c, 1, false), (c, 3, false)]);
        assert_eq!(listed(&w, c), [(2, true)]);
    }

    /// `MatchesAll` (CALL 0x0079F659) runs inside the loop, so an effect is judged as earlier callbacks left it. Ending the
    /// death effect first restarts the stopped innate visual (`RemoveDeathEffectHandler` 0x007A1410). Then the visual no
    /// longer passes a filter that asks for a stopped visual: it is not given, and it stays listed.
    #[test]
    fn for_each_matching_effect_tests_each_effect_when_the_walk_reaches_it() {
        use super::super::{DURATION_DEATH, DURATION_INNATE, TYPE_DEATH, TYPE_VISUAL_EFFECT};
        let mut w = World::default();
        // The hero in the same area, as for any creature whose visuals are made (`ShouldStartEffectVisual`'s level).
        let (hero, module) = (w.hero(), w.module());
        w.get_mut(hero).unwrap().area = module;
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let death = EffectData {
            id: 4,
            kind: TYPE_DEATH,
            duration_type: DURATION_DEATH,
            creator: c,
            ..Default::default()
        };
        let crust = EffectData {
            id: 1,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: DURATION_INNATE,
            creator: c,
            ints: vec![77],
            visual_stopped: true,
            ..Default::default()
        };
        w.get_mut(c).unwrap().effects = vec![death, crust];
        let stopped = |e: &EffectData| e.kind == TYPE_DEATH || e.visual_stopped;
        let filter = EffectFilter::default().require(Test::When(&stopped));
        Functions::new(&mut w).for_each_matching_effect(c, &filter, Callback::RemoveAndDrop, false);
        assert_eq!(w.applied_visuals, [(c, 1, 77)]);
        assert_eq!(listed(&w, c), [(1, true)]);
    }

    /// A callback answering 1 has its effect taken off the list (CALL 0x0079F67C). Any other answer (JNZ 0x0079F673) leaves
    /// it listed: `RemoveEffectKeep`'s 3 keeps it, and so does `ApplyEffect`'s answer for a listed effect.
    #[test]
    fn for_each_matching_effect_drops_only_an_effect_answered_1() {
        for (callback, kept) in [
            (Callback::RemoveAndDrop, false),
            (Callback::RemoveKeep, true),
            (Callback::Apply, true),
        ] {
            let (mut w, c) = holder_with(&[DURATION_TEMPORARY]);
            Functions::new(&mut w).for_each_matching_effect(c, &EffectFilter::default(), callback, false);
            assert_eq!(listed(&w, c).len(), usize::from(kept), "{callback:?}");
        }
    }

    /// The holder's slot 0x34 (CALL 0x0079F694, `MarkEffectsDirty` 0x0069EB30) runs after the walk when a callback answered
    /// 1 (BL set at 0x0079F681, tested at 0x0079F688), for an effect already ended before the walk as for a valid one: the
    /// answer sets the mark, not the end of the effect.
    #[test]
    fn for_each_matching_effect_marks_the_holder_dirty_after_a_drop() {
        for ended in [false, true] {
            let (mut w, c) = holder_with(&[DURATION_TEMPORARY, DURATION_TEMPORARY]);
            let o = w.get_mut(c).unwrap();
            o.effects.iter_mut().for_each(|e| e.invalid = ended);
            o.creature.timers.effects_dirty = false;
            Functions::new(&mut w).for_each_matching_effect(
                c,
                &EffectFilter::default(),
                Callback::RemoveAndDrop,
                false,
            );
            assert!(w.get(c).unwrap().creature.timers.effects_dirty, "ended {ended}");
            assert!(listed(&w, c).is_empty(), "ended {ended}");
        }
    }

    /// With no callback answering 1, BL stays clear and the walk does not call slot 0x34 (JZ 0x0079F68A): a walk whose filter
    /// refuses every effect leaves the holder clean. (A keep walk answers 3 too, but `RemoveEffectKeep` calls slot 0x34
    /// itself, CALL EDX at 0x007A0C70: `remove_effect_keep_0x007a0c50_marks_the_holders_effects_dirty`.)
    #[test]
    fn for_each_matching_effect_leaves_the_holder_clean_without_a_drop() {
        let (mut w, c) = holder_with(&[DURATION_TEMPORARY, DURATION_TEMPORARY]);
        w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
        let filter = EffectFilter::default().require(Test::Id(9));
        Functions::new(&mut w).for_each_matching_effect(c, &filter, Callback::RemoveAndDrop, false);
        assert!(!w.get(c).unwrap().creature.timers.effects_dirty);
        assert_eq!(listed(&w, c), [(1, true), (2, true)]);
    }

    /// A holder with no effects gives an empty copy. The loop ends at once (0x0079F636/0x0079F643), so no callback runs, no
    /// effect is dropped, and the holder is not marked dirty.
    #[test]
    fn for_each_matching_effect_over_no_effects_does_nothing() {
        let (mut w, c) = holder_with(&[]);
        w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
        Functions::new(&mut w).for_each_matching_effect(c, &EffectFilter::default(), Callback::RemoveAndDrop, true);
        assert!(w.effect_poses.is_empty());
        assert!(!w.get(c).unwrap().creature.timers.effects_dirty);
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5);
    }

    /// Fixture: a creature holding the effects given, with a fade scale of 0.1 that only a handler's store changes.
    fn holding(effects: Vec<EffectData>) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.effects = effects;
        o.fade_scale = 0.1;
        (w, c)
    }

    /// `ApplyAlpha` (0x007A06F0): the fade scale starts from the applied effect's engine float 1 (GetFloat(1) at 0x007A0709),
    /// is multiplied by float 1 of each other valid alpha effect the holder lists (`GetEffectFloatProduct(holder, 10, …)`,
    /// CALL 0x0079F910 at 0x007A0727), and is stored through slot 0x5C (CALL EDX at 0x007A073F).
    #[test]
    fn apply_alpha_multiplies_its_own_float_by_the_other_alpha_effects() {
        let (mut w, c) = holding(vec![
            effect(1, TYPE_ALPHA, false, 0.5),
            effect(2, TYPE_ALPHA, false, 0.75),
        ]);
        w.apply_native_numbers(c, &effect(3, TYPE_ALPHA, false, 0.8));
        assert_eq!(w.get(c).unwrap().fade_scale, 0.8 * 0.5 * 0.75);
    }

    /// The applied effect's id (+0x20, pushed at 0x007A0719) is left out of the product, so a listed copy of it adds no second
    /// factor; an invalid alpha effect and an effect of another type add none either.
    #[test]
    fn apply_alpha_leaves_out_its_own_id_invalid_effects_and_other_types() {
        let applied = effect(1, TYPE_ALPHA, false, 0.5);
        let (mut w, c) = holding(vec![
            applied.clone(),
            effect(2, TYPE_ALPHA, true, 0.25),
            effect(3, TYPE_MOVEMENT_RATE, false, 0.25),
            effect(4, TYPE_MOVEMENT_RATE_DEBUFF, false, 0.25),
        ]);
        w.apply_native_numbers(c, &applied);
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5);
    }

    /// `CDataArrays::GetFloat(1)` (0x00A5A250) reads 0.0 for a list ending before index 1, so an alpha effect with no engine
    /// float 1 stores a fade scale of 0, whatever the others carry.
    #[test]
    fn apply_alpha_with_no_engine_float_1_stores_0() {
        for floats in [vec![], vec![0.5]] {
            let (mut w, c) = holding(vec![effect(1, TYPE_ALPHA, false, 0.5)]);
            let mut applied = effect(2, TYPE_ALPHA, false, 0.0);
            applied.engine.floats = floats.clone();
            w.apply_native_numbers(c, &applied);
            assert_eq!(w.get(c).unwrap().fade_scale, 0.0, "floats {floats:?}");
        }
    }

    /// The handler answers 0 (XOR EAX, EAX at 0x007A0742) for any factor, so the apply does not mark the effect invalid; it
    /// writes the fade scale alone, not the movement rate.
    #[test]
    fn apply_alpha_answers_0() {
        for alpha in [0.0, 0.5, 2.0] {
            let (mut w, c) = holding(vec![]);
            assert_eq!(
                w.apply_native_numbers(c, &effect(1, TYPE_ALPHA, false, alpha)),
                0,
                "alpha {alpha}"
            );
            let o = w.get(c).unwrap();
            assert_eq!(o.fade_scale, alpha);
            assert_eq!(o.creature.animation_speed, None);
        }
    }

    /// Slot 0x5C is `SEffectsHolder::SetFadeScale` (0x00699F60, +0x94 of any object), so a placeable's fade scale is stored too.
    #[test]
    fn apply_alpha_on_a_placeable_stores_its_fade_scale() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        w.apply_native_numbers(p, &effect(1, TYPE_ALPHA, false, 0.5));
        assert_eq!(w.get(p).unwrap().fade_scale, 0.5);
    }

    /// `RemoveAlpha` (0x0079FA30): `GetEffectFloatProduct(holder, 10, 1.0, effect +0x20)` (0x0079FA3B..0x0079FA4D) stored
    /// through slot 0x5C (CALL 0x0079FA65). The fade scale is the product of the other alpha effects' float 1, from 1.0,
    /// and the removed one, still listed, is left out by its id.
    #[test]
    fn remove_alpha_stores_the_product_of_the_other_alpha_effects() {
        let removed = effect(2, TYPE_ALPHA, false, 0.25);
        let (mut w, c) = holding(vec![
            effect(1, TYPE_ALPHA, false, 0.5),
            removed.clone(),
            effect(3, TYPE_ALPHA, false, 0.75),
        ]);
        w.remove_native_numbers(c, &removed);
        assert_eq!(w.get(c).unwrap().fade_scale, 0.5 * 0.75);
    }

    /// The product starts from 1.0 (FLD1 at 0x0079FA3E): with no other valid alpha effect left, the fade scale goes back to
    /// 1.0. An invalid alpha effect and an effect of another type add no factor.
    #[test]
    fn remove_alpha_of_the_last_valid_alpha_effect_stores_1() {
        let removed = effect(1, TYPE_ALPHA, false, 0.5);
        let (mut w, c) = holding(vec![
            removed.clone(),
            effect(2, TYPE_ALPHA, true, 0.25),
            effect(3, TYPE_MOVEMENT_RATE, false, 0.75),
        ]);
        w.remove_native_numbers(c, &removed);
        assert_eq!(w.get(c).unwrap().fade_scale, 1.0);
    }

    /// Only slot 0x5C is called (0x0079FA65): the listed effects are left as they were, the removed one still valid, and
    /// the movement rate (slot 0x58) is not written.
    #[test]
    fn remove_alpha_stores_the_fade_scale_and_nothing_else() {
        let removed = effect(1, TYPE_ALPHA, false, 0.5);
        let (mut w, c) = holding(vec![removed.clone(), effect(2, TYPE_MOVEMENT_RATE, false, 0.75)]);
        w.remove_native_numbers(c, &removed);
        let o = w.get(c).unwrap();
        assert_eq!(o.effects.len(), 2);
        assert!(o.effects.iter().all(|e| !e.invalid));
        assert_eq!(o.creature.animation_speed, None);
    }

    /// `ApplyMovementRate` (0x007A0610): the rate starts from the applied effect's float 1 (GetFloat(1) at 0x007A062A). It is
    /// then multiplied by float 1 of each type 9 effect (0x007A0648) and then each type 11 effect (0x007A0662) the holder
    /// lists, and stored through slot 0x58. Other types add no factor.
    #[test]
    fn apply_movement_rate_multiplies_its_own_float_by_both_types_products() {
        let (mut w, c) = holding(vec![
            effect(1, TYPE_MOVEMENT_RATE, false, 0.5),
            effect(2, TYPE_MOVEMENT_RATE_DEBUFF, false, 0.75),
            effect(3, TYPE_ALPHA, false, 0.25),
        ]);
        for kind in [TYPE_MOVEMENT_RATE, TYPE_MOVEMENT_RATE_DEBUFF] {
            w.apply_native_numbers(c, &effect(4, kind, false, 0.8));
            assert_eq!(
                w.get(c).unwrap().creature.animation_speed,
                Some(0.8 * 0.5 * 0.75),
                "type {kind}"
            );
        }
    }

    /// The applied effect's id (+0x20, pushed at 0x007A063E and 0x007A0658) is left out of both products, so a listed copy of
    /// it adds no second factor. An invalid movement-rate effect adds none either (`GetEffectFloatProduct`'s InvalidWordIs(0)).
    #[test]
    fn apply_movement_rate_leaves_out_its_own_id_and_invalid_effects() {
        let applied = effect(1, TYPE_MOVEMENT_RATE, false, 0.5);
        let (mut w, c) = holding(vec![
            applied.clone(),
            effect(2, TYPE_MOVEMENT_RATE, true, 0.25),
            effect(3, TYPE_MOVEMENT_RATE_DEBUFF, true, 0.25),
        ]);
        w.apply_native_numbers(c, &applied);
        assert_eq!(w.get(c).unwrap().creature.animation_speed, Some(0.5));
    }

    /// Slot 0x58 (CALL EDX at 0x007A067A) is `CCCreature::SetAnimationSpeed` on a creature. Any other holder has the base's
    /// empty slot (0x00455850), so a placeable stores nothing and its object is unchanged.
    #[test]
    fn apply_movement_rate_on_a_placeable_stores_nothing() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let before = format!("{:?}", w.get(p).unwrap());
        w.apply_native_numbers(p, &effect(1, TYPE_MOVEMENT_RATE, false, 0.5));
        assert_eq!(format!("{:?}", w.get(p).unwrap()), before);
    }

    /// The handler answers 0 (XOR EAX, EAX at 0x007A067E), for either type and any rate, so the apply does not mark the
    /// effect invalid.
    #[test]
    fn apply_movement_rate_answers_0() {
        let (mut w, c) = holding(vec![]);
        for kind in [TYPE_MOVEMENT_RATE, TYPE_MOVEMENT_RATE_DEBUFF] {
            for rate in [0.0, 0.5, 2.0] {
                assert_eq!(
                    w.apply_native_numbers(c, &effect(1, kind, false, rate)),
                    0,
                    "type {kind} rate {rate}"
                );
            }
        }
    }

    /// `RemoveMovementRate` (0x007A0690): the product from 1.0 over type 9 (0x007A06B1) and then type 11 (0x007A06C8), the
    /// removed effect left out by its id (0x007A06A0), stored through slot 0x58. The rate is the other effects' factors
    /// alone, of either type, whichever of the two types the removed effect has.
    #[test]
    fn remove_movement_rate_stores_the_product_of_the_others_from_1() {
        for kind in [TYPE_MOVEMENT_RATE, TYPE_MOVEMENT_RATE_DEBUFF] {
            let removed = effect(1, kind, false, 0.25);
            let (mut w, c) = holding(vec![
                removed.clone(),
                effect(2, TYPE_MOVEMENT_RATE, false, 0.5),
                effect(3, TYPE_MOVEMENT_RATE_DEBUFF, false, 0.75),
            ]);
            w.remove_native_numbers(c, &removed);
            assert_eq!(
                w.get(c).unwrap().creature.animation_speed,
                Some(0.5 * 0.75),
                "type {kind}"
            );
        }
    }

    /// With no other valid movement-rate effect left, the rate is the product's start, 1.0 (FLD1 at 0x007A06A3): an invalid
    /// movement-rate effect and an alpha effect add no factor.
    #[test]
    fn remove_movement_rate_of_the_last_valid_one_stores_1() {
        let removed = effect(1, TYPE_MOVEMENT_RATE, false, 0.25);
        let (mut w, c) = holding(vec![
            removed.clone(),
            effect(2, TYPE_MOVEMENT_RATE_DEBUFF, true, 0.5),
            effect(3, TYPE_ALPHA, false, 0.75),
        ]);
        w.remove_native_numbers(c, &removed);
        assert_eq!(w.get(c).unwrap().creature.animation_speed, Some(1.0));
    }

    /// Slot 0x58 (CALL EDX at 0x007A06E0) is the creature's `SetAnimationSpeed`. A placeable has the base's empty slot
    /// (0x00455850), so the removal leaves its object as it was.
    #[test]
    fn remove_movement_rate_on_a_placeable_stores_nothing() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let removed = effect(1, TYPE_MOVEMENT_RATE, false, 0.5);
        w.get_mut(p).unwrap().effects = vec![removed.clone(), effect(2, TYPE_MOVEMENT_RATE, false, 0.25)];
        let before = format!("{:?}", w.get(p).unwrap());
        w.remove_native_numbers(p, &removed);
        assert_eq!(format!("{:?}", w.get(p).unwrap()), before);
    }

    /// `GetEffectFloatProduct` (0x0079F910) filters with InvalidWordIs(0): an invalid effect of the type adds no factor, a
    /// valid one does.
    #[test]
    fn effect_float_product_passes_over_an_invalid_effect() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        w.get_mut(c).unwrap().effects = vec![effect(1, TYPE_ALPHA, false, 0.5), effect(2, TYPE_ALPHA, true, 0.25)];
        assert_eq!(effect_float_product(&w, c, TYPE_ALPHA, 1.0, -1), 0.5);
    }
}
