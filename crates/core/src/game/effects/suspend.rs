//! A holder's effects taken off and put back as a whole, its scripts not told.
//!
//! A holder that leaves the game for a while (made inactive, hidden in a cutscene, taken out of its area, an item taken
//! off or its weapon model rebuilt) keeps its effects but has what they do undone; when it comes back (made active,
//! shown, placed, its model built again, a load's placement), what they do is done again. Neither is an effect's end or
//! its add: no effect is marked invalid or listed, no APPLY_EFFECT or REMOVE_EFFECT runs, and a temporary effect's time
//! goes on from where it was.
//!
//! What this holds: nothing of its own. A suspension sets the holder's immediate byte for its walk
//! ([`Running::keeping`](super::life::Running), so a visual it stops is cut at once rather than played out).
//!
//! What happens, in order:
//! 1. **Suspended** ([`remove_all_effects_keep`](crate::game::effects::suspend::remove_all_effects_keep)): the immediate byte set; every effect listed, valid or not,
//!    has its type's removal run ([`Functions::remove`](super::life)) with the holder's events off, and stays listed and
//!    valid; the holder told its effects changed after each; the byte cleared.
//! 2. **Resumed** ([`apply_all_effects`]): every effect listed and valid is applied again with the events off
//!    ([`super::life::Applying::Again`]): what was made once (a visual, a creature's dying) is not made twice; then the
//!    holder told its effects changed, once. An object's resume ([`resume_effects`]) then plays its top effect's
//!    animation again and queues the execute-effect command for it.
//! 3. **Emptied** (`remove_all_effects_and_drop_quiet`, an object's destruction): every effect ended
//!    quietly and dropped, the protected ones too.
//!
//! In the exe: `SEffectsHolder::RemoveAllEffects` 0x007A1710 (`RemoveAllEffectsKeep` 0x007A15E0, the callback
//! `RemoveEffectKeep` 0x007A0C50), `ApplyAllEffects` 0x007A17D0 (`EffectsManager::ApplyAllEffects` 0x007A1650),
//! `RemoveAllEffectsAndDropQuiet` 0x007A16F0, `CCObject::ResumeEffects` 0x006978F0, `CCCreature::SetEffectsActive`
//! 0x006A0F10 and `SetEquippedItemsEffectsActive` 0x006A00D0.
//!
//! Each is made inside the call that causes it, as the exe makes it: an object's activation and show, a cutscene actor's
//! hide and show and a conversation's abort are handed the [`Game`], whose tables an apply reads.

use super::life::{Applying, Notify};
use super::manager::{Callback, EffectFilter};
use crate::game::Game;
use crate::scripting::commands::Functions;
use crate::scripting::delivery::through_functions;
use crate::world::World;

/// Runs `walk` with the holder's immediate byte (+5) set to 1, then 0 (not what it was): `SEffectsHolder::RemoveAllEffects`
/// (0x007A171F, 0x007A1730) and the item visual removals (0x006748B1 and 0x006748BE, 0x00674953 and 0x00674978).
pub(super) fn keeping(game: &mut Game<'_>, holder: u32, walk: impl FnOnce(&mut Functions<'_>)) {
    game.world.effect_events.keeping.push(holder);
    through_functions(game, walk);
    game.world.effect_events.keeping.retain(|&h| h != holder);
}

/// Suspends a holder's effects: step 1 of the module's head (`SEffectsHolder::RemoveAllEffects` 0x007A1710, through
/// `RemoveAllEffectsKeep` 0x007A15E0). With the immediate byte set, a visual it stops goes at once, its cessation not
/// played (`RemoveVisualEffect` 0x007A0150). Its callers: a creature's or item's effects hidden ([`set_effects_active`],
/// [`set_equipped_items_effects_active`]) and a hand item's before its weapon model is rebuilt (`CallVisualSlot6`,
/// `reapply_hand_item_effects`).
pub(crate) fn remove_all_effects_keep(game: &mut Game<'_>, holder: u32) {
    keeping(game, holder, |f| {
        super::manager::for_each_matching_effect(
            &mut f.game,
            holder,
            &EffectFilter::default(),
            Callback::RemoveKeep,
            Notify::Quiet,
        );
    });
}

/// Empties a holder: step 3 of the module's head (`SEffectsHolder::RemoveAllEffectsAndDropQuiet` 0x007A16F0, from
/// `CCObject`'s destructor; `RemoveEffectAndDrop` 0x007A0C20 by `RemoveAllEffectsAndDrop` 0x007A1570 with the empty
/// filter): each effect not yet ended ends with its engine type's removal and no REMOVE_EFFECT, and the list is left
/// empty. `World::destroy`, which holds no `Functions`, ends the one effect whose removal reaches outside its holder
/// (an area of effect's object) itself.
#[cfg(test)]
pub(crate) fn remove_all_effects_and_drop_quiet(game: &mut crate::game::Game<'_>, holder: u32) {
    crate::game::effects::manager::for_each_matching_effect(
        game,
        holder,
        &EffectFilter::default(),
        Callback::RemoveAndDrop,
        Notify::Quiet,
    );
}

/// The item holder's resume, which the on-equip (0x006C16E0, at 0x006C1859-0x006C1864) calls for a slot other than the
/// weapons' 0, 1 and 2, after the owner, the appearance and the wield and before the stats' recompute and EQUIP: every
/// effect of the item applied again, the item its holder, so a visual effect's visual is made again. The on-unequip's
/// suspension (0x007A1710) is the host's: it draws an item's effects only while it is drawn on its wearer.
pub(crate) fn replay_item_effects(game: &mut Game<'_>, item: u32) {
    apply_all_effects(game, item, Notify::Quiet);
}

/// Resumes a holder's effects: step 2 of the module's head (`SEffectsHolder::ApplyAllEffects` 0x007A17D0, holder slot
/// 0x14), with the holder's events byte set to `notify` for the walk (0x007A17DA) and on after (0x007A17E9):
/// `EffectsManager::ApplyAllEffects` (0x007A1650) walks every effect listed with the apply as its callback
/// ([`apply_listed_effect`]), then runs holder slot 0x34 once, whatever the walk did (CALL EAX at 0x007A16C5:
/// `CCCreature::MarkEffectsDirty` 0x0069EB30). Every caller in the exe passes 0, so no APPLY_EFFECT is raised again
/// (`RaiseApplyEffect` 0x0079FE90 tests the byte at 0x0079FEB2) and no sync effect's part of its pair is started again
/// (0x007A129E).
///
/// Its callers: an object shown (`set_visible`, CALL at 0x0069AA02) and activated ([`resume_effects`], 0x006978FE); an
/// item equipped outside the weapon slots ([`replay_item_effects`](crate::game::effects::suspend::replay_item_effects),
/// 0x006C1864); a model built for a changed appearance (`build_model_effects`, CALLs at 0x006BE0AF and 0x006BE0F0) and a
/// hand item's weapon model rebuilt (`reapply_hand_item_effects`, CALL at 0x006B1BA2); an object whose location is set in
/// another area (`set_location`, CALL at 0x00697057), whose equipped items follow
/// ([`set_equipped_items_effects_active`]); a cutscene actor shown ([`set_effects_active`]); a loaded object's placement.
pub(crate) fn apply_all_effects(game: &mut Game<'_>, holder: u32, notify: Notify) {
    super::manager::for_each_matching_effect(game, holder, &EffectFilter::default(), Callback::Apply, notify);
    crate::game::creature_update::mark_effects_dirty(game.world, holder); // the holder's slot 0x34 (CALL EAX at 0x007A16C5)
}

/// The resume's callback (`EffectsManager::ApplyEffect` 0x007A0E30 on an effect the list holds): an effect already
/// invalid (+0x48, 0x007A0E58) is left as it is; any other is applied as it was ([`Applying::Again`]), and what the apply
/// made of it written back where it is listed.
///
/// The answer is the apply's own, which the walk (`ForEachMatchingEffect` 0x0079F5D0) drops the effect on where it is 1.
/// The one handler that answers 1 for a listed effect on a holder that is there is the visual effect's
/// (`ApplyVisualEffect` 0x007A00A0, the `return 1` at 0x007A00E4, which the marker's `ApplyInteractiveMarker` 0x007A01A0
/// answers in turn): an instant effect whose visual is not made, on a holder now drawn past the last level that shows
/// one (`ShouldStartEffectVisual` 0x007C4A60). Every other refusal of an
/// effect applied again is a 3 (an invalid effect at 0x007A0E58, a type 0) or cannot come with the events off, as every
/// caller has them (the death's and the scripted types' refusals are their APPLY_EFFECT's, an area of effect's in no
/// area answers 3 quiet), so only that one drops.
pub(super) fn apply_listed_effect(
    game: &mut Game<'_>,
    holder: u32,
    id: i32,
    at: usize,
    notify: Notify,
) -> super::manager::Walked {
    use super::manager::Walked;
    let Some(mut e) = super::manager::place_of(game.world, holder, id, at)
        .and_then(|p| game.world.effects(holder).map(|o| o.list[p].clone()))
    else {
        return Walked::Keep;
    };
    if e.invalid {
        return Walked::Keep;
    }
    let applied = super::life::apply_effect(game, holder, &mut e, notify, Applying::Again);
    let visual_refused = applied == super::life::Applied::Refused
        && matches!(
            super::life::EngineType::of(e.kind),
            Some(super::life::EngineType::Visual | super::life::EngineType::Marker)
        );
    if let Some(p) = super::manager::place_of(game.world, holder, id, at)
        && let Some(listed) = game.world.effects_mut(holder)
    {
        listed.list[p] = e;
    }
    if visual_refused { Walked::Drop } else { Walked::Keep }
}

/// The row `CCObject::ReplayEffectAnimation` (0x006964D0) plays on an object at once, its top effect's animation (or its
/// transition to a looping one), told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct EffectAnimationReplay {
    /// The object whose effects were resumed.
    pub object: u32,
    /// The animation table's row.
    pub row: i32,
}

/// An object's resume (`CCObject::ResumeEffects` 0x006978F0): its effects applied again with the events off
/// ([`apply_all_effects`], `CALL EDX` at 0x006978FE), then its top effect's animation played again
/// (`ReplayEffectAnimation(0)`, CALL at 0x00697904: the row told to the host as an [`EffectAnimationReplay`]), then
/// its top effect, valid or not, queued as the execute-effect command (0x00697909 to 0x0069791F). Its callers:
/// `CCObject::SetActive`'s activation (0x00698E22, [`crate::world::objects::script_commands::set_active`]) and
/// `GameModeDialog::AbortConversation` (0x0068F470, [`crate::conversation::walk::abort_conversation`]).
pub(crate) fn resume_effects(game: &mut Game<'_>, object: u32) {
    apply_all_effects(game, object, Notify::Quiet);
    if let Some(row) = super::animation::replay_effect_animation(game.world, game.tables, object, false) {
        game.world.tell(EffectAnimationReplay { object, row });
    }
    super::animation::queue_top_execute_effect(game.world, object);
}

/// The slots `CCCreature::SetEffectsActive` (0x006A0F10) walks, 0 to 0x13 (its loop's bound, `CMP 0x14` at the loop's end).
const EFFECTS_ACTIVE_SLOTS: i32 = 0x14;

/// A cutscene actor's effects resumed when `run` ([`apply_all_effects`]), else suspended
/// ([`remove_all_effects_keep`]), the creature's own first, then those of the items in its equipment slots 0 to 0x13 in
/// slot order (`CCCreature::SetEffectsActive` 0x006A0F10; its one caller is `EC::Cutscene::Actor::SetVisible` 0x007D4220,
/// CALLs at 0x007D43BA and 0x007D43D6: the actor's model put into the scene or taken out of it), inside the call.
pub fn set_effects_active(game: &mut Game<'_>, creature: u32, run: bool) {
    let items: Vec<u32> = game.world.holdings(creature).map_or_else(Vec::new, |o| {
        (0..EFFECTS_ACTIVE_SLOTS)
            .filter_map(|slot| o.equipped.get(&slot).copied())
            .collect()
    });
    for holder in std::iter::once(creature).chain(items) {
        if run {
            apply_all_effects(game, holder, Notify::Quiet);
        } else {
            remove_all_effects_keep(game, holder);
        }
    }
}

/// The items `CCCreature::SetEquippedItemsEffectsActive` (0x006A00D0) walks: each item of the creature's equipment location
/// (`ItemLocation::GetItemCount`, the item at each index, slot 0x24), which is the active set's slots, in slot order.
fn equipped_items(world: &World, creature: u32) -> Vec<u32> {
    world
        .holdings(creature)
        .map_or_else(Vec::new, |o| o.equipped.values().copied().collect())
}

/// A creature's equipped items' effects resumed when `active` ([`apply_all_effects`]), else suspended
/// ([`remove_all_effects_keep`]), in slot order, inside the call (`CCCreature::SetEquippedItemsEffectsActive` 0x006A00D0).
/// Its callers: `CCCreature::SetVisible` (CALL at 0x006AA8D6, `crate::world::objects::scene::set_visible`), the
/// script's SetLocation (`CCCreature::SetLocation` 0x006B6BC0 at 0x006B6DEC) and `CCCreature::RemoveFromArea` (0x006B6E60
/// at 0x006B6F44).
pub(crate) fn set_equipped_items_effects_active(game: &mut Game<'_>, creature: u32, active: bool) {
    for item in equipped_items(game.world, creature) {
        if active {
            apply_all_effects(game, item, Notify::Quiet);
        } else {
            remove_all_effects_keep(game, item);
        }
    }
}
