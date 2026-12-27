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
//! A save writes the elapsed time as it is and a load reads it back (`CGameEffect::WriteToSave` 0x00A65490 and
//! `ReadFromSave` 0x00A656F0, the field "Time"); a copy of an effect keeps it (`CGameEffect_copy` 0x00A65130), and no
//! apply sets it back to 0.
//!
//! In the exe: `ObjectTimer::Update` 0x006FA1D0 then `SEffectsHolder::UpdateEffects` 0x007A1800 and
//! `EffectsManager::Update` 0x007A1500, called by each class's own update (`CCCreature::Update` 0x006BE4B0,
//! `CCPlaceable::Update` 0x0074DA40, `CCItem::Update` 0x00752B40, `CCAreaOfEffectObject::Update` 0x007E4AF0,
//! `CCArea::UpdateTimerAndEffects` 0x0067A050), with `EffectsManager::AgeEffect` 0x007A0B10 as the callback of its walk
//! and `CGameEffect::AddElapsed` 0x0079F2A0 as its step of time.

use super::manager::{Callback, Walked, effect_at};
use super::shimmer::{self, TYPE_INTERACTIVE_MARKER};
use super::{DURATION_INSTANT, DURATION_TEMPORARY, EffectData};
use crate::game::Game;
use crate::game::effects::life::Notify;
use crate::world::World;
use crate::world::state::effects_holder::Effects;
#[cfg(test)]
use crate::world::state::object::ObjectType;
use bevy_ecs::change_detection::{DetectChangesMut, Mut};

/// One object's update of its effects, at its turn in the world's pass.
///
/// Nothing happens for an object whose update does not run this frame (sliced out, inactive, frozen by a conversation):
/// its effects keep their place, invalid and instant ones too, and its timer stands as it was, so its next update is
/// given the whole of the time since its last.
///
/// Stands for `SEffectsHolder::UpdateEffects` 0x007A1800 as `CCCreature::Update` 0x006BE4B0, `CCPlaceable::Update`
/// 0x0074DA40, `CCItem::Update` 0x00752B40 and `CCAreaOfEffectObject::Update` 0x007E4AF0 call it, and
/// `EffectsManager::Update` 0x007A1500 under it, by the step of the object's `ObjectTimer::Update` 0x006FA1D0 read at
/// its update's head ([`crate::ai::ai_slice::next_creature`]; 0x006BE58D for a creature).
pub(crate) fn age_effects(game: &mut Game<'_>, holder: u32) {
    if !crate::game::creature_update::object_updates(game.world, holder) {
        return;
    }
    age_listed(game, holder);
}

/// An area's update of the effects applied at locations in it (`CCArea::UpdateTimerAndEffects` 0x0067A050: the area's
/// own timer, then the same walk an object's holder makes). An area has no update gate of its own; the frame updates
/// one area of its list at a time, so an area's step is the time since its own last turn.
pub(crate) fn age_area_effects(game: &mut Game<'_>, area: u32) {
    game.world.update_object_timer(area);
    age_listed(game, area);
}

fn is_conjure_visual(e: &EffectData) -> bool {
    e.kind == super::TYPE_VISUAL_EFFECT && e.engine.get(super::visuals::HELD_MARK) != 0
}

/// Every effect the holder lists, aged at its turn in list order ([`age_one`]); the walk takes each one off the list at
/// once when its age says so (`EffectsManager::Update` 0x007A1500: `ForEachMatchingEffect` 0x0079F5D0 with no matcher).
fn age_listed(game: &mut Game<'_>, holder: u32) {
    let steps = game.world.activity(holder).map(|o| o.timer.step_ms()).map(|natural| {
        let clock = game.world.effect_clock_mut();
        let step = clock.begin_holder_effect_step(holder, natural);
        let conjure_step = clock.conjure_visual_step_ms(holder, natural);
        (step, conjure_step)
    });
    let data = game.tables;
    let Some(mut effects) = holder_effects_mut(game.world, holder) else {
        game.world.effect_clock_mut().end_holder_effect_step(holder);
        return;
    };
    // Advance the prefix that can stay in place. Once a callback or a drop is needed, finish in list order
    // through the manager. The expiring effect's elapsed time is written at its turn in that walk.
    let mut changed = false;
    let next = effects.bypass_change_detection().list.iter_mut().position(|e| {
        if e.invalid || e.kind == TYPE_INTERACTIVE_MARKER || e.duration_type == DURATION_INSTANT {
            return true;
        }
        if !e.started {
            changed = true;
            if !super::visuals::start(data, e).started {
                return false;
            }
        }
        let Some((step, conjure_step)) = steps.filter(|_| e.duration_type == DURATION_TEMPORARY) else {
            return false;
        };
        let effect_step = if is_conjure_visual(e) { conjure_step } else { step };
        let elapsed = e.elapsed_after(effect_step);
        if elapsed >= e.duration_ms {
            return true;
        }
        e.elapsed_ms = elapsed;
        changed = true;
        false
    });
    if changed {
        effects.set_changed();
    }
    if let Some(at) = next {
        super::manager::walk_from(game, holder, at, &|_| true, Callback::Age, Notify::Told);
    }
    game.world.effect_clock_mut().end_holder_effect_step(holder);
}

fn holder_effects_mut(world: &mut World, holder: u32) -> Option<Mut<'_, Effects>> {
    let entity = world.entity_of(holder)?;
    world.ecs_mut().get_mut(entity)
}

/// One effect's turn in its holder's update: the five steps of the module's head, in that order. The answer tells the
/// walk whether the effect leaves the list now.
///
/// Stands for `EffectsManager::AgeEffect` 0x007A0B10: an invalid effect answered 1 at 0x007A0B28; the start from
/// 0x007A0B2E ([`super::visuals::start`]); a started temporary one given the step of the holder's timer (the holder's
/// slot 0x2C at
/// 0x007A0B87, the timer's +8 to `AddElapsed` at 0x007A0B9A) and, its time used up, ended by `EndEffect` 0x007A0A90
/// (the test at 0x007A0BA5, the call at 0x007A0BAC); the marker's step from 0x007A0BB1; the answer 1 for an effect
/// invalid by now (0x007A0BF6) and for a started instant one (0x007A0C02), else 3.
///
/// Not ported: the marker's step is not run for a marker this update has just ended (the exe tests no validity at
/// 0x007A0BB1, so a temporary marker would have its visual made again as it ends); the markers the engine makes are
/// innate (`AddInteractiveEffect` 0x0069B900) and never end here.
fn holder_effect_step(world: &World, holder: u32, effect: &EffectData) -> Option<u32> {
    world.activity(holder).map(|o| {
        let natural = o.timer.step_ms();
        if is_conjure_visual(effect) {
            world.effect_clock().conjure_visual_step_ms(holder, natural)
        } else {
            world.effect_clock().current_holder_effect_step(holder, natural)
        }
    })
}

pub(super) fn age_one(game: &mut Game<'_>, holder: u32, id: i32, at: usize) -> Walked {
    let step = game
        .world
        .effects(holder)
        .and_then(|e| e.list.get(at))
        .and_then(|e| holder_effect_step(game.world, holder, e));
    let Some(mut effects) = holder_effects_mut(game.world, holder) else {
        return Walked::Keep;
    };
    let effect = &mut effects.bypass_change_detection().list[at];
    if effect.invalid {
        return Walked::Drop;
    }
    let marker = effect.kind == TYPE_INTERACTIVE_MARKER;
    let mut changed = !effect.started;
    let outcome = super::visuals::start(game.tables, effect);
    let started = outcome.started;
    let stop_visual = outcome.stop_visual;
    // Starting can fit the visual's duration and make the effect temporary.
    let mut expired = false;
    if let Some(step) = step.filter(|_| started && effect.duration_type == DURATION_TEMPORARY) {
        effect.elapsed_ms = effect.elapsed_after(step);
        expired = effect.elapsed_ms >= effect.duration_ms;
        changed = true;
    }
    let drop = started && effect.duration_type == DURATION_INSTANT;
    if changed {
        effects.set_changed();
    }
    if stop_visual {
        super::visuals::stop_picture(game.world, holder, id);
    }
    if expired {
        super::life::end_listed_effect(game, holder, id, at, Notify::Told);
    }
    if marker {
        shimmer::show_or_hide(game.world, holder, id);
    }
    // A removal handler can change the list, and making a marker's visual resets its started byte.
    let drop = if expired || marker {
        effect_at(game.world, holder, id, at)
            .is_some_and(|e| e.invalid || (e.started && e.duration_type == DURATION_INSTANT))
    } else {
        drop
    };
    if drop { Walked::Drop } else { Walked::Keep }
}

/// Used for scripted and death effects, whose duration type is preserved when starting.
pub(super) fn may_expire(world: &World, holder: u32, effect: &EffectData) -> bool {
    effect.duration_type == DURATION_TEMPORARY
        && holder_effect_step(world, holder, effect)
            .is_some_and(|step| effect.elapsed_after(step) >= effect.duration_ms)
}

/// An effect's time.
impl EffectData {
    /// `CGameEffect::AddElapsed` (0x0079F2A0): time after adding a step, capped at the duration.
    fn elapsed_after(&self, step_ms: u32) -> i32 {
        let sum = i64::from(self.elapsed_ms) + i64::from(step_ms);
        sum.min(i64::from(self.duration_ms)) as i32
    }

    /// The milliseconds a temporary effect has left, never below 0; none for an effect of any other duration type,
    /// which time does not end.
    pub fn remaining_ms(&self) -> Option<i32> {
        (self.duration_type == DURATION_TEMPORARY).then(|| (self.duration_ms - self.elapsed_ms).max(0))
    }
}

/// Every active object's effect update through the production world-pass driver (`frame::update_creatures`),
/// advancing started death commands at each creature's command step.
/// Passes `loading: true` so every active object updates once without clock-budget slicing, including when a
/// dying creature moves off its AI level list mid-pass.
#[cfg(test)]
pub(crate) fn expire_effects_in(game: &mut crate::game::Game<'_>) {
    crate::frame::update_creatures(game, 0.0, true, &crate::frame::OpenHost, &mut |game, id| {
        if super::death::started_death_step(game.world, id) {
            let ms = game.world.update_ms(id, 0.0);
            crate::game::carry_out::step_object_commands(game, id, ms);
        }
    });
}

#[cfg(test)]
#[test]
fn aging_copies_keeps_their_order_when_a_removal_can_reenter_the_walk() {
    let mut world = World::default();
    let holder = world.add(ObjectType::Placeable, "", "", world.module(), crate::math::Vec3::ZERO);
    let effect = |kind, duration_ms, invalid| EffectData {
        id: 1,
        kind,
        duration_type: DURATION_TEMPORARY,
        duration_ms,
        invalid,
        started: true,
        ..EffectData::default()
    };
    let before = [
        effect(super::TYPE_DAMAGE, 0, true),
        effect(super::TYPE_DAMAGE, 1000, false),
        effect(super::TYPE_DAMAGE, 0, false),
        effect(super::TYPE_DAMAGE, 2000, false),
    ];
    world.effects_mut(holder).unwrap().list.extend(before);
    age_listed(&mut crate::scripting::delivery::functions(&mut world).game, holder);
    let remaining = world.effects(holder).unwrap().with_invalid();
    assert_eq!(
        remaining,
        [
            effect(super::TYPE_DAMAGE, 1000, false),
            effect(super::TYPE_DAMAGE, 2000, false)
        ]
    );
}
