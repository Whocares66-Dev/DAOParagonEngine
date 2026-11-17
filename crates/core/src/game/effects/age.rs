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
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::game::effects::life::Notify;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// One object's update of its effects, at its turn in the world's pass, and for a creature its death's next step.
///
/// Nothing happens for an object whose update does not run this frame (sliced out, inactive, frozen by a conversation):
/// its effects keep their place, invalid and instant ones too, and its timer stands as it was, so its next update is given
/// the whole of the time since its last. A creature's death is advanced by this same update, so a creature that is not
/// updated gets its DEATH at its first update after.
///
/// Stands for the object's `ObjectTimer::Update` 0x006FA1D0 and `SEffectsHolder::UpdateEffects` 0x007A1800 as
/// `CCCreature::Update` 0x006BE4B0 (the timer at 0x006BE58D), `CCPlaceable::Update` 0x0074DA40, `CCItem::Update`
/// 0x00752B40 and `CCAreaOfEffectObject::Update` 0x007E4AF0 call them, the timer first, and `EffectsManager::Update`
/// 0x007A1500 under it.
pub fn age_effects(functions: &mut Functions<'_>, holder: u32) {
    if !crate::game::creature_update::object_updates(functions.world, holder) {
        return;
    }
    functions.world.update_object_timer(holder);
    age_listed(functions, holder);
    if functions
        .world
        .get(holder)
        .is_some_and(|o| o.kind == ObjectType::Creature)
    {
        super::death::advance_death(functions, holder);
    }
}

/// An area's update of the effects applied at locations in it (`CCArea::UpdateTimerAndEffects` 0x0067A050: the area's
/// own timer, then the same walk an object's holder makes). An area has no update gate of its own; the frame updates
/// one area of its list at a time, so an area's step is the time since its own last turn.
pub(crate) fn age_area_effects(functions: &mut Functions<'_>, area: u32) {
    functions.world.update_object_timer(area);
    age_listed(functions, area);
}

/// Every effect the holder lists, aged at its turn in list order ([`age_one`]); the walk takes each one off the list at
/// once when its age says so (`EffectsManager::Update` 0x007A1500: `ForEachMatchingEffect` 0x0079F5D0 with no matcher).
fn age_listed(functions: &mut Functions<'_>, holder: u32) {
    functions.for_each_matching_effect(holder, &EffectFilter::default(), Callback::Age, Notify::Told);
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
    fn read(world: &World, holder: u32, id: i32, at: usize) -> Option<Aged> {
        let place = place_of(world, holder, id, at)?;
        let e = &world.get(holder)?.effects.with_invalid()[place];
        Some(Aged {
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
/// 0x007A0B2E ([`start`]); a started temporary one given the step of the holder's timer (the holder's slot 0x2C at 0x007A0B87, the timer's +8 to `AddElapsed` at 0x007A0B9A)
/// and, its time used up, ended by `EndEffect` 0x007A0A90 (the test at 0x007A0BA5, the call at 0x007A0BAC); the marker's
/// step from 0x007A0BB1; the answer 1 for an effect invalid by now (0x007A0BF6) and for a started instant one
/// (0x007A0C02), else 3.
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
    let started = effect.started || start(functions.data, functions.world, holder, id, at);
    // The start may have made the effect temporary (the fit to its visual): its duration type is read after it, as the
    // exe reads it (0x007A0B75).
    let is_temporary = Aged::read(functions.world, holder, id, at).is_some_and(|now| now.is_temporary);
    if is_temporary && started && add_holders_step(functions.world, holder, id, at) == Time::UsedUp {
        functions.end_effect(holder, id, Notify::Told);
    }
    if effect.is_marker {
        shimmer::show_or_hide(functions.world, holder, id);
    }
    match Aged::read(functions.world, holder, id, at) {
        Some(now) if now.invalid || (now.is_instant && now.started) => Walked::Drop,
        _ => Walked::Keep,
    }
}

/// Starts the holder's effect `id`, which the walk found at `at`, if this is the first update to find it not started,
/// and says whether it is started now ([`super::visuals::start`]: an effect whose visual has not begun waits, and a
/// visual effect's duration is fitted to its visual).
fn start(data: Option<&dyn crate::world::game::Data>, world: &mut World, holder: u32, id: i32, at: usize) -> bool {
    let Some(place) = place_of(world, holder, id, at) else {
        return false;
    };
    world
        .get_mut(holder)
        .is_some_and(|o| super::visuals::start(data, &mut o.effects.with_invalid_mut()[place]))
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
    let Some(o) = world.get_mut(holder) else {
        return Time::Left;
    };
    let step_ms = o.timer.step_ms();
    let effect = &mut o.effects.with_invalid_mut()[place];
    effect.add_elapsed(step_ms);
    if effect.elapsed_ms >= effect.duration_ms() {
        Time::UsedUp
    } else {
        Time::Left
    }
}

/// An effect's time.
impl EffectData {
    /// Its duration in the unit its elapsed time is counted in, whole milliseconds (the exe's +0x2C; the record keeps
    /// seconds, which every maker of an effect gives as whole milliseconds).
    pub fn duration_ms(&self) -> i32 {
        (self.duration * MS_PER_SECOND).round() as i32
    }

    /// `CGameEffect::AddElapsed` (0x0079F2A0): a step of time added to the elapsed time, which never passes the duration.
    fn add_elapsed(&mut self, step_ms: u32) {
        let sum = i64::from(self.elapsed_ms) + i64::from(step_ms);
        self.elapsed_ms = sum.min(i64::from(self.duration_ms())) as i32;
    }

    /// The milliseconds a temporary effect has left, never below 0; none for an effect of any other duration type, which
    /// time does not end.
    pub fn remaining_ms(&self) -> Option<i32> {
        (self.duration_type == DURATION_TEMPORARY).then(|| (self.duration_ms() - self.elapsed_ms).max(0))
    }
}

/// Every holder's update in the pass's order, then every death's step: what a test of the effects runs in place of the
/// whole frame ([`crate::frame`]).
#[cfg(test)]
pub(crate) fn expire_effects(functions: &mut Functions<'_>) {
    for holder in functions.world.update_order() {
        if crate::game::creature_update::object_updates(functions.world, holder) {
            functions.world.update_object_timer(holder);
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

    /// Each case: a creature that has had its first update, holding one valid effect of a duration type, a duration and
    /// a time already elapsed; then, after its timer's next step, whether the effect is still listed and what time it
    /// has elapsed.
    #[test]
    fn what_a_holders_update_leaves_of_an_effect() {
        const SECOND: i32 = 1000;
        // (the case, the duration type, the duration, the time elapsed before, the timer's step, the time elapsed
        // after for an effect that stays, none for one that is ended and gone)
        let cases = [
            (
                "a permanent effect stays, and counts no time",
                DURATION_PERMANENT,
                0,
                0,
                5 * SECOND,
                Some(0),
            ),
            (
                "an innate effect stays, and counts no time",
                DURATION_INNATE,
                0,
                0,
                5 * SECOND,
                Some(0),
            ),
            (
                "a temporary effect is given the step",
                DURATION_TEMPORARY,
                10 * SECOND,
                0,
                4 * SECOND,
                Some(4 * SECOND),
            ),
            (
                "a step is added to the time elapsed before it",
                DURATION_TEMPORARY,
                10 * SECOND,
                5 * SECOND,
                4 * SECOND,
                Some(9 * SECOND),
            ),
            (
                "one millisecond short of its duration it stays",
                DURATION_TEMPORARY,
                10 * SECOND,
                5 * SECOND,
                5 * SECOND - 1,
                Some(10 * SECOND - 1),
            ),
            (
                "the step that reaches its duration ends it, and it is gone in the same update",
                DURATION_TEMPORARY,
                10 * SECOND,
                5 * SECOND,
                5 * SECOND,
                None,
            ),
            (
                "a step past its duration ends it all the same",
                DURATION_TEMPORARY,
                10 * SECOND,
                5 * SECOND,
                60 * SECOND,
                None,
            ),
            (
                "a temporary effect of no duration ends at its first update, whatever the step",
                DURATION_TEMPORARY,
                0,
                0,
                0,
                None,
            ),
            (
                "one a save gave more elapsed time than duration ends at its first update",
                DURATION_TEMPORARY,
                10 * SECOND,
                25 * SECOND,
                0,
                None,
            ),
        ];
        for (name, duration_type, duration_ms, elapsed_ms, step_ms, elapsed_after) in cases {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            age_effects(&mut Functions::new(&mut w), c);
            let effect = EffectData {
                id: 1,
                kind: TYPE_DAMAGE,
                duration_type,
                duration: duration_ms as f32 / MS_PER_SECOND,
                elapsed_ms,
                creator: c,
                ..EffectData::default()
            };
            w.get_mut(c).unwrap().effects = vec![effect].into();
            w.now += f64::from(step_ms) / f64::from(MS_PER_SECOND);
            age_effects(&mut Functions::new(&mut w), c);
            let listed: Vec<i32> = w
                .get(c)
                .unwrap()
                .effects
                .with_invalid()
                .iter()
                .map(|e| e.elapsed_ms)
                .collect();
            assert_eq!(listed, elapsed_after.into_iter().collect::<Vec<i32>>(), "{name}");
        }
    }

    /// `CGameEffect::AddElapsed` (0x0079F2A0): a step that would pass the duration leaves the elapsed time at the
    /// duration (the compare at 0x0079F2AB, the duration stored at 0x0079F2B0), so the time left reads 0, never below.
    #[test]
    fn a_step_past_the_duration_leaves_the_elapsed_time_at_the_duration() {
        let mut e = EffectData {
            duration_type: DURATION_TEMPORARY,
            duration: 4.0,
            ..EffectData::default()
        };
        e.add_elapsed(1000);
        assert_eq!((e.elapsed_ms, e.remaining_ms()), (1000, Some(3000)));
        e.add_elapsed(10_000);
        assert_eq!((e.elapsed_ms, e.remaining_ms()), (4000, Some(0)));
    }

    /// The first update of a holder only sets its timer (`ObjectTimer::Update` 0x006FA1D0, the branch at 0x006FA211), so
    /// an effect on a holder that has never been updated is given no time by that update, however long the world's
    /// clock has run.
    #[test]
    fn a_holders_first_update_gives_its_effects_no_time() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let effect = EffectData {
            id: 1,
            kind: TYPE_DAMAGE,
            duration_type: DURATION_TEMPORARY,
            duration: 5.0,
            creator: c,
            ..EffectData::default()
        };
        w.get_mut(c).unwrap().effects = vec![effect].into();
        w.now = 60.0;
        age_effects(&mut Functions::new(&mut w), c);
        assert_eq!(w.get(c).unwrap().effects.with_invalid()[0].elapsed_ms, 0);
    }

    /// A creature that has had its first update.
    fn updated_creature() -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        age_effects(&mut Functions::new(&mut w), c);
        (w, c)
    }

    /// Whether the holder's effect `id` is started and the time it has elapsed; none once it is off the list.
    fn started_and_elapsed(w: &World, holder: u32, id: i32) -> Option<(bool, i32)> {
        let listed = w.get(holder).unwrap().effects.with_invalid();
        listed.iter().find(|e| e.id == id).map(|e| (e.started, e.elapsed_ms))
    }

    /// A spell's conjure visual is made when the cast is ordered and held until the caster begins to conjure. Until then
    /// its effect is not started (`AgeEffect` 0x007A0B10: the start is put off at 0x007A0B55 while `IsVisualUnstarted`
    /// 0x0079F330 answers true, and the time is added only to a started effect, 0x007A0B7A), so however long the
    /// caster walks to its target the effect counts none of its time; from the conjure's start it counts as any other.
    #[test]
    fn an_effect_whose_visual_has_not_begun_counts_no_time() {
        let (mut w, c) = updated_creature();
        let id = crate::game::effects::add_conjure_effect(&mut Functions::new(&mut w), c, 12, 7, 2000);
        w.now += 5.0;
        age_effects(&mut Functions::new(&mut w), c);
        assert_eq!(
            started_and_elapsed(&w, c, id),
            Some((false, 0)),
            "held: not started, whatever time passes"
        );
        crate::game::effects::start_held_visual_effect(&mut w, c, id);
        w.now += 0.5;
        age_effects(&mut Functions::new(&mut w), c);
        assert_eq!(
            started_and_elapsed(&w, c, id),
            Some((true, 500)),
            "started by the first update after its visual began, and given that update's step"
        );
        w.now += 1.5;
        age_effects(&mut Functions::new(&mut w), c);
        assert_eq!(
            started_and_elapsed(&w, c, id),
            None,
            "ended at its duration, counted from its start"
        );
    }

    /// The host is handed a held visual when it is started, not when its effect is applied: the visual is made unbegun
    /// (`GetVisualParams` 0x0079F540 hands engine int 5 to its creation) and `StartHeldVisualCallback` 0x0079F3B0 begins
    /// it. So a conjure's visual shows from the conjure's start, not through the caster's walk to its target.
    #[test]
    fn a_held_visual_is_handed_to_the_host_at_its_start() {
        let (mut w, c) = updated_creature();
        let id = crate::game::effects::add_conjure_effect(&mut Functions::new(&mut w), c, 12, 7, 2000);
        assert!(w.visuals.shown().is_empty(), "made unbegun: nothing to draw yet");
        crate::game::effects::start_held_visual_effect(&mut w, c, id);
        assert_eq!(w.visuals.shown(), [(c, id, 12)]);
        crate::game::effects::start_held_visual_effect(&mut w, c, id);
        assert_eq!(w.visuals.shown().len(), 1, "a visual begun is not begun again");
    }

    /// An instant effect leaves at its holder's next update only once it is started (the answer 1 at 0x007A0C0B asks the
    /// started byte): one whose visual is made and has not begun stays listed, valid, until the update after its
    /// visual's start.
    #[test]
    fn an_instant_effect_whose_visual_has_not_begun_is_not_dropped() {
        let (mut w, c) = updated_creature();
        let mut held = vec![0; crate::game::effects::HELD + 1];
        held[crate::game::effects::HELD] = 1;
        let effect = EffectData {
            id: 1,
            kind: crate::game::effects::TYPE_VISUAL_EFFECT,
            duration_type: DURATION_INSTANT,
            ints: vec![12],
            creator: c,
            engine: crate::game::effects::EngineArguments {
                ints: held,
                ..Default::default()
            },
            ..EffectData::default()
        };
        Functions::new(&mut w).hold_effect(c, effect);
        age_effects(&mut Functions::new(&mut w), c);
        assert_eq!(
            started_and_elapsed(&w, c, 1),
            Some((false, 0)),
            "its visual has not begun"
        );
        assert!(w.visuals.played_once().is_empty());
        crate::game::effects::start_held_visual_effect(&mut w, c, 1);
        assert_eq!(w.visuals.played_once().len(), 1, "played once from its start");
        age_effects(&mut Functions::new(&mut w), c);
        assert_eq!(started_and_elapsed(&w, c, 1), None, "started, so over at this update");
    }
    /// The game's files, answering every visual's clips: an impact of 1 s and a duration clip of 4 s.
    struct Files;

    impl crate::world::game::Data for Files {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn visual_clip_seconds(&self, _: i32) -> Option<crate::game::effects::visuals::Clips> {
            Some(crate::game::effects::visuals::Clips::new([0.0, 1.0, 4.0, 0.0]))
        }
    }

    /// An instant visual effect whose visual lasts is not over at its holder's next update. That update fits it to its
    /// visual (`FitDurationToVisual` 0x0079FA70, called by `AgeEffect` at 0x007A0B6C): it is temporary from then on, for
    /// the visual's impact and duration clips, and `AgeEffect` reads its duration type after the fit (0x007A0B75 for
    /// the time, 0x007A0BFC for the answer). So it stays on its holder, where a script finds it, for those 5 s, counted
    /// from that update, and ends as any temporary effect does.
    #[test]
    fn an_instant_visual_effect_whose_visual_lasts_stays_for_the_visuals_clips() {
        let (mut w, c) = updated_creature();
        let effect = EffectData {
            id: 1,
            kind: crate::game::effects::TYPE_VISUAL_EFFECT,
            duration_type: DURATION_INSTANT,
            ints: vec![12],
            creator: c,
            ..EffectData::default()
        };
        Functions::new(&mut w).hold_effect(c, effect);
        let update = |w: &mut World, seconds: f64| {
            w.now += seconds;
            let mut f = Functions::new(w);
            f.data = Some(&Files);
            age_effects(&mut f, c);
        };
        update(&mut w, 0.5);
        assert_eq!(
            started_and_elapsed(&w, c, 1),
            Some((true, 500)),
            "fitted and started at its first update, and given that update's step"
        );
        let listed = &w.get(c).unwrap().effects.with_invalid()[0];
        assert_eq!((listed.duration_type, listed.duration), (DURATION_TEMPORARY, 5.0));
        update(&mut w, 4.0);
        assert_eq!(started_and_elapsed(&w, c, 1), Some((true, 4500)), "still held at 4.5 s");
        update(&mut w, 1.0);
        assert_eq!(
            started_and_elapsed(&w, c, 1),
            None,
            "ended once its visual's clips are over"
        );
    }
}
