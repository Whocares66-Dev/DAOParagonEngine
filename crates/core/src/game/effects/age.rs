//! An effect's time: a holder's update of its effects.
//!
//! Effects do not end by themselves. Everything that holds effects (a creature, a placeable, an item, an area) updates
//! them at its own turn in the frame, and that update is the only place where time passes for an effect, where a
//! temporary effect runs out, and where an effect that is over leaves its holder's list. Until its holder's update an
//! effect that was refused, or was ended by a script's removal, stays listed, marked invalid; every query passes over
//! it, and the update is what drops it.
//!
//! What this holds: nothing but the effect's own time. A temporary effect keeps the moment it ends on the world's clock
//! ([`EffectData::ends`]); the exe keeps instead the milliseconds elapsed, to which each update of the holder adds the
//! holder's own timer step (`CGameEffect::AddElapsed` 0x0079F2A0). The two say the same while the holder's timer runs with
//! the world's clock, and [`stop_time_for_inactive_creatures`] keeps them the same for a creature whose timer stands.
//!
//! One holder's update, in order ([`age_effects`], [`age_area_effects`]): each effect on its list is taken at its turn,
//! in the order the effects were added, and treated whole before the next ([`age_one`]):
//! 1. an invalid effect is dropped from the list, silently: no script hears of it;
//! 2. a temporary effect whose time is up is ended, with all that an end does (its REMOVE_EFFECT event runs now, and
//!    sees the list as the update has left it so far);
//! 3. an interactive marker's shimmer is shown or hidden ([`super::shimmer::show_or_hide`]);
//! 4. an effect that is invalid by now (the one step 2 has just ended) is dropped in this same update, and so is an
//!    instant effect, which lives only from its apply to its holder's next update.
//!
//! Then, for a creature, its death is taken a step on ([`super::death::advance_death`]).
//!
//! A save writes how far into its duration each effect is, and a load turns that back into an end time
//! ([`EffectData::saved_time_index`], [`EffectData::loaded_ends`]).
//!
//! In the exe: `SEffectsHolder::UpdateEffects` 0x007A1800 and `EffectsManager::Update` 0x007A1500, called by each class's
//! own update (`CCCreature::Update` 0x006BE4B0, `CCPlaceable::Update` 0x0074DA40, `CCArea::UpdateTimerAndEffects`), with
//! `EffectsManager::AgeEffect` 0x007A0B10 as the callback of its walk.

use super::manager::{Callback, EffectFilter, Walked, place_of};
use super::shimmer::{self, TYPE_INTERACTIVE_MARKER};
use super::{DURATION_INSTANT, DURATION_TEMPORARY, EffectData};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// One object's update of its effects, at its turn in the world's pass, and for a creature its death's next step.
///
/// Nothing happens for an object whose update does not run this frame (sliced out, inactive, frozen by a conversation):
/// its effects keep their place, invalid and instant ones too, and its next update ends every one whose time has passed
/// meanwhile. A creature's death is advanced by this same update, so a creature that is not updated gets its DEATH at
/// its first update after.
///
/// Stands for `SEffectsHolder::UpdateEffects` 0x007A1800 as `CCCreature::Update` 0x006BE4B0 and `CCPlaceable::Update`
/// 0x0074DA40 call it (the holder's slot +0x10), and `EffectsManager::Update` 0x007A1500 under it.
///
/// Not ported: an effect's start (its started byte +0x50, set by its first update at 0x007A0B71 unless its visual has not
/// begun, `IsVisualUnstarted` 0x0079F330). The host starts a visual on the frame it is asked, so here every effect is
/// started by its first update, and an instant effect never waits for its visual before it is dropped.
pub fn age_effects(functions: &mut Functions<'_>, holder: u32) {
    if !crate::game::creature_update::object_updates(functions.world, holder) {
        return;
    }
    age_listed(functions, holder);
    if functions
        .world
        .get(holder)
        .is_some_and(|o| o.kind == ObjectType::Creature)
    {
        super::death::advance_death(functions, holder);
    }
}

/// An area's update of the effects applied at locations in it (`CCArea::UpdateTimerAndEffects`: the same walk an
/// object's holder makes). An area has no update gate of its own: it is updated every frame the world's pass runs.
pub(crate) fn age_area_effects(functions: &mut Functions<'_>, area: u32) {
    age_listed(functions, area);
}

/// Every effect the holder lists, aged at its turn in list order ([`age_one`]); the walk takes each one off the list at
/// once when its age says so (`EffectsManager::Update` 0x007A1500: `ForEachMatchingEffect` 0x0079F5D0 with no matcher).
fn age_listed(functions: &mut Functions<'_>, holder: u32) {
    functions.for_each_matching_effect(holder, &EffectFilter::default(), Callback::Age, true);
}

/// What an update reads of a listed effect.
#[derive(Clone, Copy)]
struct Aged {
    invalid: bool,
    is_marker: bool,
    is_instant: bool,
    ends: Option<f64>,
}

impl Aged {
    /// The holder's effect `id`, which the walk found at `at`, as it is listed now; none once it is gone.
    fn read(world: &World, holder: u32, id: i32, at: usize) -> Option<Aged> {
        let place = place_of(world, holder, id, at)?;
        let e = &world.get(holder)?.effects.with_invalid()[place];
        Some(Aged {
            invalid: e.invalid,
            is_marker: e.kind == TYPE_INTERACTIVE_MARKER,
            is_instant: e.duration_type == DURATION_INSTANT,
            ends: e.ends,
        })
    }
}

/// One effect's turn in its holder's update: the four steps of the module's head, in that order. The answer tells the
/// walk whether the effect leaves the list now.
///
/// Stands for `EffectsManager::AgeEffect` 0x007A0B10: an invalid effect answered 1 at 0x007A0B28; the due one ended by
/// `EndEffect` 0x007A0A90 (called at 0x007A0BAC); the marker's step from 0x007A0BB1; the answer 1 for an effect invalid by
/// now (0x007A0BF6) and for a started instant one (0x007A0C02), else 3.
///
/// Not ported: the marker's step is not run for a marker this update has just ended (the exe tests no validity at
/// 0x007A0BB1, so a temporary marker would have its visual made again as it ends); the markers the engine makes are
/// innate (`AddInteractiveEffect` 0x0069B900) and never end here.
pub(super) fn age_one(functions: &mut Functions<'_>, holder: u32, id: i32, at: usize) -> Walked {
    let Some(effect) = Aged::read(functions.world, holder, id, at) else {
        return Walked::Keep;
    };
    if effect.invalid {
        return Walked::Drop;
    }
    if effect.ends.is_some_and(|end| end <= functions.world.now) {
        functions.end_effect(holder, id, true);
    }
    if effect.is_marker {
        shimmer::show_or_hide(functions.world, holder, id);
    }
    match Aged::read(functions.world, holder, id, at) {
        Some(now) if now.invalid || now.is_instant => Walked::Drop,
        _ => Walked::Keep,
    }
}

/// Time stands for the effects of an inactive creature: called by the host each frame with the frame's `seconds`, it
/// moves their end times on by as much, so that none of the time the creature spends inactive counts against them.
///
/// The exe needs no such step: an inactive creature's update does not run (+0x2C5 clear), and its timer is updated at
/// each change of that byte (`CCObject::SetActive` 0x00698CD0 runs `ObjectTimer::Update`), so the timer step that
/// `AgeEffect` 0x007A0B10 adds after a reactivation counts from the reactivation. Here the end times are on the world's
/// clock, which runs on, so they are moved with it. Not in a held world, whose clock stands.
pub fn stop_time_for_inactive_creatures(world: &mut World, seconds: f32) {
    if world.world_held() || seconds <= 0.0 {
        return;
    }
    for id in world.ids() {
        if let Some(o) = world
            .get_mut(id)
            .filter(|o| o.kind == ObjectType::Creature && !o.active)
        {
            for ends in o.effects.with_invalid_mut().iter_mut().filter_map(|e| e.ends.as_mut()) {
                *ends += f64::from(seconds);
            }
        }
    }
}

/// An effect's time in a save.
impl EffectData {
    /// How far into its duration a save says the effect is (its TimeIndex, in seconds): the duration less the time it
    /// has left on the world's clock, never below 0; 0 for an effect with no end.
    pub fn saved_time_index(&self, now: f64) -> f32 {
        self.ends
            .map_or(0.0, |end| (f64::from(self.duration) - (end - now)).max(0.0) as f32)
    }

    /// When an effect read from a save ends on the world's clock: a temporary one after what is left of its duration
    /// from `now` (the duration less its TimeIndex, never below 0); any other never.
    pub fn loaded_ends(duration_type: i32, duration: f32, time_index: f32, now: f64) -> Option<f64> {
        (duration_type == DURATION_TEMPORARY).then(|| now + f64::from((duration - time_index).max(0.0)))
    }
}

/// Every holder's update in the pass's order, then every death's step: what a test of the effects runs in place of the
/// whole frame ([`crate::frame`]).
#[cfg(test)]
pub(crate) fn expire_effects(functions: &mut Functions<'_>) {
    for holder in functions.world.update_order() {
        if crate::game::creature_update::object_updates(functions.world, holder) {
            age_listed(functions, holder);
        }
    }
    let dying: Vec<u32> = functions.world.dying.iter().map(|d| d.creature).collect();
    for creature in dying {
        super::death::advance_death(functions, creature);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::effects::{DURATION_INNATE, DURATION_PERMANENT, TYPE_DAMAGE};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};

    /// Each case: a creature holding one valid effect, of a duration type and, for a temporary one, with its end so many
    /// seconds ahead of the world's clock (behind it, when negative); then whether the creature's update leaves the
    /// effect listed, valid as it was.
    #[test]
    fn what_a_holders_update_leaves_of_an_effect() {
        const NOW: f64 = 100.0;
        // (the case, the duration type, the seconds to its end, it stays)
        let cases = [
            ("a permanent effect stays", DURATION_PERMANENT, None, true),
            ("an innate effect stays", DURATION_INNATE, None, true),
            (
                "a temporary effect whose time is not up stays",
                DURATION_TEMPORARY,
                Some(10.0),
                true,
            ),
            (
                "a temporary effect just short of its end stays",
                DURATION_TEMPORARY,
                Some(0.5),
                true,
            ),
            (
                "a temporary effect that has reached its end is ended and gone in the same update",
                DURATION_TEMPORARY,
                Some(0.0),
                false,
            ),
            (
                "an update that comes after its end ends it all the same",
                DURATION_TEMPORARY,
                Some(-5.0),
                false,
            ),
        ];
        for (name, duration_type, to_end, stays) in cases {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.now = NOW;
            let effect = EffectData {
                id: 1,
                kind: TYPE_DAMAGE,
                duration_type,
                creator: c,
                ends: to_end.map(|seconds: f64| NOW + seconds),
                ..EffectData::default()
            };
            w.get_mut(c).unwrap().effects = vec![effect].into();
            age_effects(&mut Functions::new(&mut w), c);
            let listed: Vec<(i32, bool)> = w
                .get(c)
                .unwrap()
                .effects
                .with_invalid()
                .iter()
                .map(|e| (e.id, e.invalid))
                .collect();
            let expected: &[(i32, bool)] = if stays { &[(1, false)] } else { &[] };
            assert_eq!(listed, expected, "{name}");
        }
    }
}
