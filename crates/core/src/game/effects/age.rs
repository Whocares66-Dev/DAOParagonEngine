//! A holder's update of its effects: each effect aged in list order, the ended and the instant ones dropped.

use super::death::finish_death;
use super::{DURATION_INSTANT, DURATION_TEMPORARY, EffectData, manager};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;

impl EffectData {
    /// How far into its duration a save says the effect is (its TimeIndex): the duration less the time it has left on
    /// the world's clock, never below 0; 0 for one with no end.
    pub fn saved_time_index(&self, now: f64) -> f32 {
        self.ends
            .map_or(0.0, |end| (f64::from(self.duration) - (end - now)).max(0.0) as f32)
    }

    /// When an effect a save holds ends on the world's clock: a temporary one what is left of its duration from `now`
    /// (the duration less its TimeIndex, never below 0); any other never.
    pub fn loaded_ends(duration_type: i32, duration: f32, time_index: f32, now: f64) -> Option<f64> {
        (duration_type == DURATION_TEMPORARY).then(|| now + f64::from((duration - time_index).max(0.0)))
    }
}

/// One holder's update of its effects at its turn in the world pass (`SEffectsHolder::UpdateEffects` 0x007A1800 running
/// `EffectsManager::Update` 0x007A1500, from `CCCreature::Update` 0x006BE4B0 or `CCPlaceable::Update` 0x0074DA40, through
/// the holder +0x70's slot +0x10). `Update` walks the list with `AgeEffect` (0x007A0B10) through `ForEachMatchingEffect`
/// (0x0079F5D0) and takes off, silently (`EffectList::RemoveEffect`, no REMOVE_EFFECT), each effect it answers 1 for: one
/// listed invalid (`+0x48 == 1`: refused by its apply or by its script), and an INSTANT one once started (`+0x28 == 1` with
/// +0x50 set), which its first age starts. One of duration type 2 whose time is up ends with its REMOVE_EFFECT (`EndEffect`
/// 0x007A0A90), by the world's clock (`World::now`). Then, for a creature dying, its death ([`advance_death`]).
///
/// A holder's effects age in its own update alone (`AgeEffect` adding the update's `ObjectTimer` milliseconds): one the
/// update does not reach this frame (sliced out, at level -1, inactive, a conversation's participant) keeps its effects,
/// listed invalid and instant ones too, and its next update ends every one whose time has passed meanwhile, as the elapsed
/// time it is given is all the time since its last. A creature's death's step and DEATH are its ExecuteEffect's (sub-action
/// 51, 0x007AAC10, run by that same update), so a creature not updated (frozen by a conversation, `World::is_frozen`) gets
/// its DEATH at its first update after.
///
/// An effect's first age starts it (+0x50 = 1, 0x007A0B71) unless its visual is not yet started (`IsVisualUnstarted`
/// 0x0079F330: the handle +0x74 found in the VfxManager and the visual's +0x444 still 0); an INSTANT effect waits so for
/// its visual before it is dropped. The host starts a visual on the frame it is asked (`World::instant_visuals`), so its
/// first age finds it started.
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
        advance_death(functions, holder);
    }
}

/// An area's effects holder updated (`CCArea::UpdateTimerAndEffects`: `ObjectTimer::Update`, then slot 0x10 of the
/// holder at area+0xCC, the same walk an object's holder makes). The area is no creature and has no update gate of its own:
/// the call is unconditional.
pub(crate) fn update_timer_and_effects(functions: &mut Functions<'_>, area: u32) {
    age_listed(functions, area);
}

/// `EffectsManager::Update` (0x007A1500): the manager's walk over the holder's list with no matcher (`ForEachMatchingEffect`
/// 0x0079F5D0, the list as it stood when the walk began) and `AgeEffect` (0x007A0B10, [`age_effect`]) as its callback: each
/// effect's whole update at its turn, in list order, the walk taking off at once each one answered 1.
fn age_listed(functions: &mut Functions<'_>, holder: u32) {
    functions.for_each_matching_effect(holder, &manager::EffectFilter::default(), manager::Callback::Age, true);
}

/// `EffectsManager::AgeEffect` (0x007A0B10) on the holder's effect at `at`, in the exe's order:
/// - an effect listed invalid (+0x48 == 1, 0x007A0B28) is answered 1 with nothing done: the walk drops it, silently;
/// - a temporary effect whose time is up (0x007A0BA6) is ended (`EndEffect` 0x007A0A90, CALL at 0x007A0BAC), its
///   REMOVE_EFFECT run now, with the list as the walk has left it so far;
/// - a type 2 effect's visual is shown or hidden (0x007A0BB1, [`super::shimmer::age_type_2_visual`]);
/// - the answer is 1 for an effect invalid by now (0x007A0BF6: the one just ended leaves in this same update) and for a
///   started instant one (0x007A0C02), else 3.
///
/// The start (+0x50, 0x007A0B36..0x007A0B71) is the host's: it starts a visual on the frame it is asked and fits the duration
/// to it (`EffectData::visual_fitted`), so an instant effect's first age finds it started. The time is the world clock's
/// end time ([`EffectData::ends`]) where the exe adds the holder's timer step to the elapsed time (0x007A0B8E).
///
/// Not ported: the type 2 step is not asked of an effect this age has just ended (the exe tests no validity at 0x007A0BB1, so
/// a temporary type 2 effect would have its visual made again as it ends); the engine's type 2 effects are innate
/// (`AddInteractiveEffect` 0x0069B900), which never end here.
pub(crate) fn age_effect(functions: &mut Functions<'_>, holder: u32, id: i32, at: usize) -> manager::Walked {
    use manager::Walked;
    // What the age reads of the listed effect: its invalid word, type, duration type and end time.
    let read = |world: &World| {
        let p = manager::place_of(world, holder, id, at)?;
        let e = &world.get(holder)?.effects.list[p];
        Some((e.invalid, e.kind, e.duration_type, e.ends))
    };
    let Some((invalid, kind, _, ends)) = read(functions.world) else {
        return Walked::Keep;
    };
    if invalid {
        return Walked::Drop; // 0x007A0B28
    }
    if ends.is_some_and(|t| t <= functions.world.now) {
        functions.end_effect(holder, id, true); // CALL 0x007A0BAC
    }
    if kind == super::shimmer::TYPE_2 {
        super::shimmer::age_type_2_visual(functions.world, holder, id); // 0x007A0BB1
    }
    match read(functions.world) {
        // 0x007A0BF6 (invalid by now), 0x007A0C02 (a started instant one).
        Some((invalid, _, duration_type, _)) if invalid || duration_type == DURATION_INSTANT => Walked::Drop,
        _ => Walked::Keep,
    }
}

/// A dying creature's death after its effects' ageing: brought down to health 0 ([`Functions::drop_dying_health`]) where
/// time runs for it, and finished ([`finish_death`]) once its step is out and its own update runs.
fn advance_death(functions: &mut Functions<'_>, creature: u32) {
    let Some(due) = functions
        .world
        .dying
        .iter()
        .find(|d| d.creature == creature)
        .map(|d| d.due)
    else {
        return;
    };
    if !functions.world.update_held(creature) {
        functions.drop_dying_health(creature);
    }
    let runs = crate::game::creature_update::object_updates(functions.world, creature); // the tick 0x007AB313
    if due.is_some_and(|t| functions.world.now >= t) && runs {
        finish_death(functions, creature);
    }
}

/// Every holder's ageing in the pass's order so far, then the rest by id, then every death: what a test of the effects runs
/// in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn expire_effects(functions: &mut Functions<'_>) {
    for holder in functions.world.update_order() {
        if crate::game::creature_update::object_updates(functions.world, holder) {
            age_listed(functions, holder);
        }
    }
    let dying: Vec<u32> = functions.world.dying.iter().map(|d| d.creature).collect();
    for creature in dying {
        advance_death(functions, creature);
    }
}

/// An inactive creature's effects held for the frame's `seconds`: its update does not run (+0x2C5 clear) and
/// `CCObject::SetActive` (0x00698CD0) runs `ObjectTimer::Update` on each change of the byte, so the timer counts from the
/// reactivation and the time it spends inactive is never added to its effects' elapsed time (`AgeEffect` 0x007A0B10). The
/// ends are kept on the world clock, so they move on with it. Not in a held world, whose clock stands.
pub fn hold_inactive_effects(world: &mut World, seconds: f32) {
    if world.world_held() || seconds <= 0.0 {
        return;
    }
    for id in world.ids() {
        if let Some(o) = world
            .get_mut(id)
            .filter(|o| o.kind == ObjectType::Creature && !o.active)
        {
            for ends in o.effects.list.iter_mut().filter_map(|e| e.ends.as_mut()) {
                *ends += f64::from(seconds);
            }
        }
    }
}
