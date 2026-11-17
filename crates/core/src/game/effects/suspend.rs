//! A holder's effects taken off and put back as a whole, its scripts not told.
//!
//! A holder that leaves the game for a while (made inactive, hidden in a cutscene, taken out of its area, an item taken
//! off or its weapon model rebuilt) keeps its effects but has what they do undone; when it comes back (made active,
//! shown, placed, its model built again, a load's placement), what they do is done again. Neither is an effect's end or
//! its add: no effect is marked invalid or listed, no APPLY_EFFECT or REMOVE_EFFECT runs, and a temporary effect's time
//! goes on from where it was.
//!
//! What this holds: nothing of its own. A suspension sets the holder's immediate byte for its walk
//! ([`Running::keeping`](super::life::Running), so a visual it stops is cut at once rather than played out); the
//! requests a caller with no `Functions` files wait in [`World::effects_requests`] for the host's drain.
//!
//! What happens, in order:
//! 1. **Suspended** ([`Functions::remove_all_effects_keep`]): the immediate byte set; every effect listed, valid or not,
//!    has its type's removal run ([`Functions::remove`](super::life)) with the holder's events off, and stays listed and
//!    valid; the holder told its effects changed after each; the byte cleared.
//! 2. **Resumed** ([`apply_all_effects`]): every effect listed and valid is applied again with the events off
//!    ([`super::life::Applying::Again`]): what was made once (a visual, a creature's dying) is not made twice; then the
//!    holder told its effects changed, once. An object's resume ([`resume_effects`]) then plays its top effect's
//!    animation again and queues the execute-effect command for it.
//! 3. **Emptied** ([`Functions::remove_all_effects_and_drop_quiet`], an object's destruction): every effect ended
//!    quietly and dropped, the protected ones too.
//!
//! In the exe: `SEffectsHolder::RemoveAllEffects` 0x007A1710 (`RemoveAllEffectsKeep` 0x007A15E0, the callback
//! `RemoveEffectKeep` 0x007A0C50), `ApplyAllEffects` 0x007A17D0 (`EffectsManager::ApplyAllEffects` 0x007A1650),
//! `RemoveAllEffectsAndDropQuiet` 0x007A16F0, `CCObject::ResumeEffects` 0x006978F0, `CCCreature::SetEffectsActive`
//! 0x006A0F10 and `SetEquippedItemsEffectsActive` 0x006A00D0.
//!
//! Where Paragon departs: the exe makes each of these in the call that causes it; a caller here that holds the world
//! alone (an object's activation, its show, a cutscene actor's, a conversation's abort) files a request
//! ([`HolderEffects`]) that the host drains ([`apply_requested_effects`]) with the install's tables, which an apply reads.

use super::life::{Applying, Notify};
use super::manager::{Callback, EffectFilter};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::effects_holder::HolderEffects;

/// Runs `walk` with the holder's immediate byte (+5) set to 1, then 0 (not what it was): `SEffectsHolder::RemoveAllEffects`
/// (0x007A171F, 0x007A1730) and the item visual removals (0x006748B1 and 0x006748BE, 0x00674953 and 0x00674978).
pub(super) fn keeping(f: &mut Functions<'_>, holder: u32, walk: impl FnOnce(&mut Functions<'_>)) {
    f.world.effect_events.keeping.push(holder);
    walk(f);
    f.world.effect_events.keeping.retain(|&h| h != holder);
}

impl Functions<'_> {
    /// Suspends a holder's effects: step 1 of the module's head (`SEffectsHolder::RemoveAllEffects` 0x007A1710, through
    /// `RemoveAllEffectsKeep` 0x007A15E0). With the immediate byte set, a visual it stops goes at once, its cessation not
    /// played (`RemoveVisualEffect` 0x007A0150). Its callers: a creature's or item's effects hidden ([`set_effects_active`],
    /// [`set_equipped_items_effects_active`]) and a hand item's before its weapon model is rebuilt (`CallVisualSlot6`,
    /// `reapply_hand_item_effects`).
    pub(crate) fn remove_all_effects_keep(&mut self, holder: u32) {
        keeping(self, holder, |f| {
            f.for_each_matching_effect(holder, &EffectFilter::default(), Callback::RemoveKeep, Notify::Quiet);
        });
    }

    /// Empties a holder: step 3 of the module's head (`SEffectsHolder::RemoveAllEffectsAndDropQuiet` 0x007A16F0, from
    /// `CCObject`'s destructor; `RemoveEffectAndDrop` 0x007A0C20 by `RemoveAllEffectsAndDrop` 0x007A1570 with the empty
    /// filter): each effect not yet ended ends with its engine type's removal and no REMOVE_EFFECT, and the list is left
    /// empty. `World::destroy`, which holds no `Functions`, ends the one effect whose removal reaches outside its holder
    /// (an area of effect's object) itself.
    #[cfg(test)]
    pub(crate) fn remove_all_effects_and_drop_quiet(&mut self, holder: u32) {
        self.for_each_matching_effect(holder, &EffectFilter::default(), Callback::RemoveAndDrop, Notify::Quiet);
    }

    /// The item holder's resume, which the on-equip (0x006C16E0, at 0x006C1859-0x006C1864) calls for a slot other than the
    /// weapons' 0, 1 and 2, after the owner, the appearance and the wield and before the stats' recompute and EQUIP: every
    /// effect of the item applied again, the item its holder, so a visual effect's visual is made again. The on-unequip's
    /// suspension (0x007A1710) is the host's: it draws an item's effects only while it is drawn on its wearer.
    pub(crate) fn replay_item_effects(&mut self, item: u32) {
        apply_all_effects(self, item, Notify::Quiet);
    }
}

/// Resumes a holder's effects: step 2 of the module's head (`SEffectsHolder::ApplyAllEffects` 0x007A17D0, holder slot
/// 0x14), with the holder's events byte set to `notify` for the walk (0x007A17DA) and on after (0x007A17E9):
/// `EffectsManager::ApplyAllEffects` (0x007A1650) walks every effect listed with the apply as its callback
/// ([`apply_listed_effect`]), then runs holder slot 0x34 once, whatever the walk did (CALL EAX at 0x007A16C5:
/// `CCCreature::MarkEffectsDirty` 0x0069EB30). Every caller in the exe passes 0, so no APPLY_EFFECT is raised again
/// (`RaiseApplyEffect` 0x0079FE90 tests the byte at 0x0079FEB2) and no sync effect's part of its pair is started again
/// (0x007A129E).
///
/// Its callers: an object shown (`set_visible`, CALL at 0x0069AA02) and activated ([`resume_effects`], 0x006978FE),
/// through [`apply_requested_effects`]; an item equipped outside the weapon slots ([`Functions::replay_item_effects`],
/// 0x006C1864); a model built for a changed appearance (`build_model_effects`, CALLs at 0x006BE0AF and 0x006BE0F0) and a
/// hand item's weapon model rebuilt (`reapply_hand_item_effects`, CALL at 0x006B1BA2); an object whose location is set in
/// another area (`set_location`, CALL at 0x00697057), whose equipped items follow
/// ([`set_equipped_items_effects_active`]); a cutscene actor shown ([`set_effects_active`]); a loaded object's placement.
pub(crate) fn apply_all_effects(f: &mut Functions<'_>, holder: u32, notify: Notify) {
    f.for_each_matching_effect(holder, &EffectFilter::default(), Callback::Apply, notify);
    crate::game::creature_update::mark_effects_dirty(f.world, holder); // the holder's slot 0x34 (CALL EAX at 0x007A16C5)
}

/// The resume's callback (`EffectsManager::ApplyEffect` 0x007A0E30 on an effect the list holds): an effect already
/// invalid (+0x48, 0x007A0E58) is left as it is; any other is applied as it was ([`Applying::Again`]), and what the apply
/// made of it written back where it is listed. The answer is never a drop (1 is a null effect's).
pub(super) fn apply_listed_effect(f: &mut Functions<'_>, holder: u32, id: i32, at: usize, notify: Notify) {
    let Some(mut e) = super::manager::place_of(f.world, holder, id, at)
        .and_then(|p| f.world.get(holder).map(|o| o.effects.list[p].clone()))
    else {
        return;
    };
    if e.invalid {
        return;
    }
    f.apply_effect(holder, &mut e, notify, Applying::Again);
    if let Some(p) = super::manager::place_of(f.world, holder, id, at)
        && let Some(o) = f.world.get_mut(holder)
    {
        o.effects.list[p] = e;
    }
}

/// An object's resume (`CCObject::ResumeEffects` 0x006978F0): its effects applied again with the events off
/// ([`apply_all_effects`], `CALL EDX` at 0x006978FE), then its top effect's animation played again
/// (`ReplayEffectAnimation(0)`, CALL at 0x00697904: the row handed to the host in [`World::effect_animation_replays`]), then
/// its top effect, valid or not, queued as the execute-effect command (0x00697909 to 0x0069791F).
fn resume_effects(f: &mut Functions<'_>, object: u32) {
    apply_all_effects(f, object, Notify::Quiet);
    if let Some(row) = f.replay_effect_animation(object, false) {
        f.world.effect_animation_replays.push((object, row));
    }
    super::animation::queue_top_execute_effect(f.world, object);
}

/// Asks an object's resume of the host ([`resume_effects`]). Its callers: `CCObject::SetActive`'s activation (0x00698E22,
/// `World::set_active`) and `GameModeDialog::AbortConversation` (0x0068F470,
/// [`crate::conversation::walk::abort_conversation`]).
pub(crate) fn request_resume_effects(world: &mut World, object: u32) {
    world.effects_requests.push((object, HolderEffects::Resume));
}

/// The slots `CCCreature::SetEffectsActive` (0x006A0F10) walks, 0 to 0x13 (its loop's bound, `CMP 0x14` at the loop's end).
const EFFECTS_ACTIVE_SLOTS: i32 = 0x14;

/// A cutscene actor's effects suspended or resumed with the items in its equipment slots 0 to 0x13
/// (`CCCreature::SetEffectsActive` 0x006A0F10; its one caller is `EC::Cutscene::Actor::SetVisible` 0x007D4220, CALLs at
/// 0x007D43BA and 0x007D43D6: the actor's model put into the scene or taken out of it), asked of the host.
pub fn set_effects_active(world: &mut World, creature: u32, run: bool) {
    let what = if run {
        HolderEffects::Apply
    } else {
        HolderEffects::Remove
    };
    world.effects_requests.push((creature, what));
    let items: Vec<u32> = world.get(creature).map_or_else(Vec::new, |o| {
        (0..EFFECTS_ACTIVE_SLOTS)
            .filter_map(|slot| o.equipped.get(&slot).copied())
            .collect()
    });
    for item in items {
        world.effects_requests.push((item, what));
    }
}

/// The items `CCCreature::SetEquippedItemsEffectsActive` (0x006A00D0) walks: each item of the creature's equipment location
/// (`ItemLocation::GetItemCount`, the item at each index, slot 0x24), which is the active set's slots, in slot order.
fn equipped_items(world: &World, creature: u32) -> Vec<u32> {
    world
        .get(creature)
        .map_or_else(Vec::new, |o| o.equipped.values().copied().collect())
}

/// A creature's equipped items' effects resumed when `active`, else suspended, asked of the host
/// (`CCCreature::SetEquippedItemsEffectsActive` 0x006A00D0). Its caller here is `CCCreature::SetVisible` (CALL at
/// 0x006AA8D6, the party's `creature_visible_changed`).
pub(crate) fn request_equipped_items_effects_active(world: &mut World, creature: u32, active: bool) {
    let what = if active {
        HolderEffects::Apply
    } else {
        HolderEffects::Remove
    };
    for item in equipped_items(world, creature) {
        world.effects_requests.push((item, what));
    }
}

/// [`request_equipped_items_effects_active`] done at once, for a caller that holds the functions (the script's
/// SetLocation, `CCCreature::SetLocation` 0x006B6BC0 at 0x006B6DEC, and its `RemoveFromArea` 0x006B6E60 at 0x006B6F44).
pub(crate) fn set_equipped_items_effects_active(f: &mut Functions<'_>, creature: u32, active: bool) {
    for item in equipped_items(f.world, creature) {
        if active {
            apply_all_effects(f, item, Notify::Quiet);
        } else {
            f.remove_all_effects_keep(item);
        }
    }
}

/// The requests filed since the host last drained them ([`World::effects_requests`]), in the order asked: a holder
/// resumed ([`apply_all_effects`]), suspended ([`Functions::remove_all_effects_keep`]), an object resumed
/// ([`resume_effects`]), a deactivated holder's sync effects ended, or a placeable's marker hidden where its class says
/// it glitters (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0: its slot 0x94, `CALL EAX` at 0x007F309D, then
/// the stop).
pub fn apply_requested_effects(f: &mut Functions<'_>) {
    for (holder, what) in std::mem::take(&mut f.world.effects_requests) {
        match what {
            HolderEffects::Apply => apply_all_effects(f, holder, Notify::Quiet),
            HolderEffects::Remove => f.remove_all_effects_keep(holder),
            HolderEffects::Resume => resume_effects(f, holder),
            HolderEffects::RemoveSync => f.remove_sync_effects(holder),
            HolderEffects::HideMarker => {
                if f.shows_marker(holder) {
                    super::shimmer::hide(f.world, holder);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::game::effects::{DURATION_TEMPORARY, EffectData, TYPE_VISUAL_EFFECT, Visual};
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::world::World;
    use crate::world::objects::scene::set_visible;
    use crate::world::state::effects_holder::HolderEffects;
    use crate::world::state::object::ObjectType;

    /// The hide and show of an object (`CCObject::SetVisible` 0x0069A950 with the effects holder's slot 0x14 with 0 on a
    /// show, 0x0069AA02): a visual stopped by the hide is made once on the show, through the requests the host drains.
    #[test]
    fn an_object_shown_again_has_its_visual_made_once() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let mut vfx = EffectData {
            id: 1,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: DURATION_TEMPORARY,
            visual: Visual::None,
            ..EffectData::default()
        };
        vfx.script.ints = vec![77];
        w.get_mut(c).unwrap().effects.push(vfx);
        set_visible(&mut w, c, false, 0.0, 0.0);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(w.effects_requests, [(c, HolderEffects::Apply)]);
        super::apply_requested_effects(&mut Functions::new(&mut w));
        assert!(w.effects_requests.is_empty());
        assert!(w.get(c).unwrap().effects[0].visual.is_made());
        assert_eq!(w.visuals.shown(), [(c, 1, 77)]);
        // Shown as it is: no second apply, no second visual.
        w.visuals.forget_shown();
        set_visible(&mut w, c, true, 0.0, 0.0);
        super::apply_requested_effects(&mut Functions::new(&mut w));
        assert!(w.visuals.shown().is_empty());
    }
}
