//! What sits beside an effect's life and has not yet a module of its own: a holder's effects applied again or removed
//! as a whole (a holder made active, shown, placed or suspended), the making of a new effect, an item's visual effects
//! and a modify-property effect's changes. An effect's apply, end and removal are [`super::life`]; the visual it shows
//! is [`super::visuals`].

use super::manager::{EffectFilter, Test};
use super::shimmer;
use super::{
    DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, EffectData, LAST_NATIVE, TABLE_EFFECTS, TYPE_VISUAL_EFFECT,
    VALUE_MODIFIER,
};
use crate::game::effects::life::{Applying, Notify};
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::effects_holder::HolderEffects;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
pub(crate) const ALL_ATTRIBUTES: i32 = -1000;

/// Runs `walk` with the holder's keep byte (+5) set to 1, then 0 (not what it was): `SEffectsHolder::RemoveAllEffects` (0x007A171F,
/// 0x007A1730) and the item visual removals (0x006748B1 and 0x006748BE, 0x00674953 and 0x00674978).
pub(super) fn keeping(f: &mut Functions<'_>, holder: u32, walk: impl FnOnce(&mut Functions<'_>)) {
    f.world.effect_events.keeping.push(holder);
    walk(f);
    f.world.effect_events.keeping.retain(|&h| h != holder);
}

/// Part of `CCObject::ResumeEffects` (0x006978F0): the ask, which the host runs ([`World::effects_requests`], [`apply_requested_effects`]
/// to [`request_resume_effects`]). Its callers: `CCObject::SetActive`'s activation (0x00698E22, `World::set_active`) and
/// `GameModeDialog::AbortConversation` (0x0068F470, [`crate::conversation::walk::abort_conversation`]).
pub(crate) fn request_resume_effects(world: &mut World, object: u32) {
    world.effects_requests.push((object, HolderEffects::Resume));
}

/// `CCObject::ResumeEffects` (0x006978F0): the holder's slot 0x14 with the argument 0 (`SEffectsHolder::ApplyAllEffects`
/// 0x007A17D0; `CALL EDX` at 0x006978FE), then `ReplayEffectAnimation(0)` (CALL at 0x00697904: the row it plays, if any, handed to the
/// host in [`World::effect_animation_replays`]), then, with a top effect (the object's +0x158, null or not, 0x00697911 to
/// 0x0069791A), `QueueExecuteEffect` of it (CALL at 0x0069791F).
fn resume_effects(f: &mut Functions<'_>, object: u32) {
    apply_all_effects(f, object, Notify::Quiet);
    if let Some(row) = f.replay_effect_animation(object, false) {
        f.world.effect_animation_replays.push((object, row));
    }
    super::animation::queue_top_execute_effect(f.world, object);
}

/// The slots `CCCreature::SetEffectsActive` (0x006A0F10) walks, 0 to 0x13 (its loop's bound, `CMP 0x14` at the loop's end).
const EFFECTS_ACTIVE_SLOTS: i32 = 0x14;

/// The items `CCCreature::SetEquippedItemsEffectsActive` (0x006A00D0) walks: each item of the creature's equipment location
/// (`ItemLocation::GetItemCount`, the item at each index, slot 0x24), which is the active set's slots, `equipped`, in slot order.
fn equipped_items(world: &World, creature: u32) -> Vec<u32> {
    world
        .get(creature)
        .map_or_else(Vec::new, |o| o.equipped.values().copied().collect())
}

/// Part of `CCCreature::SetEquippedItemsEffectsActive` (0x006A00D0): the ask of the host: each equipped item's effects holder gets slot
/// 0x14 with 0 (`ApplyAllEffects`) when `active`, else slot 0x18 (`RemoveAllEffects`). Its callers: `CCCreature::SetVisible`
/// (CALL at 0x006AA8D6, [`crate::game::party`]'s `creature_visible_changed`), `CCCreature::SetLocation` (0x006B6DEC) and
/// `CCCreature::RemoveFromArea` (0x006B6F44).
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

/// [`request_equipped_items_effects_active`] done at once, for a caller that holds the functions (the script's SetLocation,
/// `CCCreature::SetLocation` 0x006B6BC0 and its `RemoveFromArea` 0x006B6E60): `CCCreature::SetEquippedItemsEffectsActive` (0x006A00D0).
pub(crate) fn set_equipped_items_effects_active(f: &mut Functions<'_>, creature: u32, active: bool) {
    for item in equipped_items(f.world, creature) {
        if active {
            apply_all_effects(f, item, Notify::Quiet);
        } else {
            f.remove_all_effects_keep(item);
        }
    }
}

/// `CCCreature::SetEffectsActive` (0x006A0F10) asked of the host: the creature's own effects holder, then those of the items in
/// its equipment slots 0 to 0x13 (`SlotItemLocation::ItemIn`), get slot 0x14 with 0 (`ApplyAllEffects`) when `run`, else slot 0x18
/// (`RemoveAllEffects`). Its one caller is `EC::Cutscene::Actor::SetVisible` (0x007D4220, CALLs at 0x007D43BA and 0x007D43D6): a cutscene
/// actor's model put into the scene or taken out of it.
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

/// `SEffectsHolder::HasTopDeathEffect(requireFlag3)` (0x0079F4A0): the holder's top effect (its slot 17's list, +0x158),
/// chosen over every effect listed, invalid ones too, is there (0x0079F4B4), of the death duration (0x0079F4BA, +0x28 == 6)
/// and valid (0x0079F4C0, +0x48 == 0); with `require_flag3` (0x0079F4C9) its flag 3 must also be 1 (0x0079F4CB
/// `CDataArrays::GetFlag(+0x54, 3)`), which the death's end sets as DEATH is raised ([`super::death::DEATH_RAISED_MARK`]).
pub fn has_top_death_effect(o: &crate::world::state::object::Object, require_flag3: bool) -> bool {
    super::animation::top_animation_effect(o).is_some_and(|t| {
        t.duration_type == DURATION_DEATH
            && !t.invalid
            && (!require_flag3 || t.marks.get(super::death::DEATH_RAISED_MARK) == Some(&1))
    })
}

/// `SEffectsHolder::ApplyAllEffects` (0x007A17D0, holder slot 0x14) on a holder, with the events byte (+4) set to the argument
/// for the call (0x007A17DA) and 1 after (0x007A17E9): `EffectsManager::ApplyAllEffects` (0x007A1650) walks every effect
/// the list holds (`ForEachMatchingEffect` with no matcher) with `EffectsManager::ApplyEffect` (0x007A0E30) as the callback
/// ([`apply_listed_effect`]), then runs holder slot 0x34 once, whatever the walk did (CALL EAX at 0x007A16C5:
/// `CCCreature::MarkEffectsDirty` 0x0069EB30, the creature's effects-dirty byte). Every caller in the exe passes 0, the events off: no APPLY_EFFECT is raised again (`RaiseApplyEffect`
/// 0x0079FE90 tests the byte at 0x0079FEB2) and the sync animation's slot 0x70 is not called (0x007A129E).
/// The callers' calls, as ported: an object shown (party.rs `set_visible`, CALL at 0x0069AA02) and activated ([`resume_effects`],
/// 0x006978FE), through [`apply_requested_effects`]; an item equipped outside the weapon slots
/// ([`Functions::replay_item_effects`], 0x006C1864); a model built for a changed appearance (`build_model_effects`, CALLs at 0x006BE0AF
/// and 0x006BE0F0) and a hand item's weapon model rebuilt (`reapply_hand_item_effects`, `CallVisualSlot5Null`, CALL at 0x006B1BA2), the
/// first from the script's change of the appearance type or the gender and the second from those and from the equip and unequip
/// handlers (items/equipment.rs `build_model`); an object whose location is set in another area (commands/functions.rs `set_location`, CALL
/// at 0x00697057), whose equipped items follow ([`Functions::set_equipped_items_effects_active`]); a cutscene actor shown
/// ([`set_effects_active`]).
pub(crate) fn apply_all_effects(f: &mut Functions<'_>, holder: u32, notify: Notify) {
    f.for_each_matching_effect(
        holder,
        &EffectFilter::default(),
        super::manager::Callback::Apply,
        notify,
    );
    crate::game::creature_update::mark_effects_dirty(f.world, holder); // the holder's slot 0x34 (CALL EAX at 0x007A16C5)
}

/// The effects asked of a holder as a whole since the host last drained them ([`World::effects_requests`]), in the order asked:
/// applied again with the events off ([`apply_all_effects`]; the exe's calls in `SetVisible`, CALL at 0x0069AA02, and `ResumeEffects`,
/// CALL at 0x006978FE, as the object is shown or activated) or removed with the effects kept (`remove_all_effects_keep`, holder slot
/// 0x18; [`set_effects_active`], [`request_equipped_items_effects_active`]) or resumed ([`request_resume_effects`]), or a
/// placeable's type 2 visuals stopped where its slot 0x94 answers for it (`World::clear_type2_effect_visuals_in_area`, 0x007F2FF0).
pub fn apply_requested_effects(f: &mut Functions<'_>) {
    for (holder, what) in std::mem::take(&mut f.world.effects_requests) {
        match what {
            HolderEffects::Apply => apply_all_effects(f, holder, Notify::Quiet),
            HolderEffects::Remove => f.remove_all_effects_keep(holder),
            HolderEffects::Resume => resume_effects(f, holder),
            HolderEffects::RemoveSync => f.remove_sync_effects(holder),
            // `ClearType2EffectVisualsInArea` (0x007F2FF0) on a placeable: its slot 0x94 (`CALL EAX` at 0x007F309D), then the stop.
            HolderEffects::HideMarker => {
                if f.shows_marker(holder) {
                    shimmer::hide(f.world, holder);
                }
            }
        }
    }
}

/// The callback of [`apply_all_effects`]: `EffectsManager::ApplyEffect` (0x007A0E30) on an effect the holder's list already
/// holds. An effect already invalid (+0x48, 0x007A0E58) is left as it is (the answer 3); any other is applied as it was
/// (`Functions::apply_effect`: its handler for a native type, the sync rules, the APPLY_EFFECT while the events are on, the
/// upkeep sum, the clip's length, the holder's slot 0x1C), what the apply has made of it written back where it is listed. The
/// answer is never a drop (1 is a null effect's).
///
/// What the apply does once, for the effect added to the list, and so not here:
/// the visual already made ([`super::visuals::make`]), and the death handler's dying (sub-action 51's DEATH queue), while the
/// stop of the crust, a death effect's slot 0x1C and a timed effect's added clip are done at each apply as the exe's apply does
/// them. An area of effect made already is only attached ([`Functions::apply_area_of_effect`]).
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

impl Functions<'_> {
    /// A new effect of a type, its id the next of the game's (0 for type 0): `CGameEffect::CGameEffect` (0x00A652A0), which
    /// takes `s_nextEffectId`, 1 where it was -1, and reads the row of effects.gda.
    pub(crate) fn new_effect(&mut self, kind: i32, creator: u32) -> EffectData {
        let id = if kind == 0 {
            0
        } else {
            let running = &mut self.world.effect_events;
            running.last_id = match running.last_id.wrapping_add(1) {
                -1 | 0 => 1,
                n => n,
            };
            running.last_id
        };
        // The effect's constructor reads its row of effects.gda (`CGameEffect::ReadEffectRow` 0x00A650C0, the CALL at 0x00A6533E in the constructor 0x00A652A0) only for a type of 12 and
        // up (`JL` at 0x00A650E2 skips the native types, 0 to 11): `Priority` into +0x38 (0x00A650F5), `Animation` into +0x34 and `Flags` into
        // +0x3C. A native type keeps the constructor's 0 and its handler sets what it sets (the paralysis's 0xFF and 998, the
        // death's animation and 999), so `GetEffectsFlags` and the engine's own refusals see the row's of a scripted effect
        // only, the scripts' EffectStun as the native paralysis.
        let row = |column: &str| {
            self.data
                .and_then(|d| d.m2da_int(TABLE_EFFECTS, column, kind, ""))
                .unwrap_or(0)
        };
        let (flags, animation, priority) = if kind <= LAST_NATIVE {
            (0, 0, 0)
        } else {
            (row("Flags"), row("Animation"), row("Priority"))
        };
        EffectData {
            id,
            kind,
            creator,
            flags,
            animation,
            priority,
            ..EffectData::default()
        }
    }

    /// The death effect's removal putting a creature's crust back (`EffectsManager::RemoveDeathEffectHandler` 0x007A1410, after
    /// its REMOVE_EFFECT, `Functions::raise_remove_effect`): each valid innate visual effect applied again, by its walk over the
    /// effects of duration type 5 and type 4 that are not invalid (the matchers pushed at 0x007A1460..0x007A14BC), with the
    /// apply 0x007A0E30 as the callback (PUSH at 0x007A14C1; [`apply_listed_effect`]: a visual stopped by the death's apply is
    /// made again, 0x007A00A0). The apply reads the holder's events byte (+4, [`Notify`]) as any apply does: a quiet removal's
    /// (0x007A16F0) leaves it off for the walk too.
    pub(super) fn restart_innate_visuals(&mut self, holder: u32, notify: Notify) {
        let filter = EffectFilter::default()
            .require(Test::DurationType(DURATION_INNATE))
            .require(Test::Type(TYPE_VISUAL_EFFECT))
            .require(Test::Invalid(false));
        self.for_each_matching_effect(holder, &filter, super::manager::Callback::Apply, notify);
    }

    /// AddItemVisualEffect (0x0065D4A0, DAOLib dev/script_commands/effect_access.md, read 2026-10-29 by lib-agent-2): a
    /// permanent visual effect of the row, the item its own creator; on an equipped item applied at once through its
    /// holder (0x007A1A20; the exe's test is the item's owner +0x4A8, set when equipped), else only stored in the item's
    /// effect record (+0x158, 0x00A64900 at 0x0065D59B), not run: the record is the object's ordinary one (`effects`),
    /// which the on-equip replays ([`Self::replay_item_effects`]). Not an item: nothing. The row is not checked.
    pub(crate) fn add_item_visual_effect(&mut self, item: u32, vfx: i32) {
        let Some(owner) = self.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner) else {
            return;
        };
        let mut e = self.new_effect(TYPE_VISUAL_EFFECT, item);
        e.duration_type = DURATION_PERMANENT;
        e.ints = vec![vfx];
        // ADDITEMVFX (0x0065D4A0) makes a type-4 effect of duration type 3 and tests the item's +0x4A8, its owner
        // (the CCItem virtual 0x00753E70 answers it): its only stores are the on-equip's creature id (0x006C17B0) and -1
        // from the on-unequip (0x006C1A28) and the item's set-up (0x00752F5C, 0x00758B7F). The on-equip and on-unequip
        // run for the active set alone, so an item stored in another weapon set has -1 and its effect is pending.
        let equipped = self
            .world
            .get(owner)
            .is_some_and(|o| o.equipped.values().any(|&x| x == item));
        if equipped {
            self.hold_effect(item, e);
        } else if let Some(o) = self.world.get_mut(item) {
            o.effects.list.push(e);
        }
    }

    /// The item holder's slot 5 (0x007A17D0), which the on-equip (0x006C16E0, at 0x006C1859-0x006C1864) calls for a slot
    /// other than the weapons' 0, 1 and 2, after the owner, the appearance and the wield and before the stats' recompute
    /// and EQUIP (effect_access.md, AddItemVisualEffect's State): every effect of the item's record replayed through
    /// 0x007A1650 and the apply 0x007A0E30, so a visual effect's start (the type-4 handler 0x007A00A0) runs again, the item
    /// its holder. The record is not added to. The on-unequip's slot 6 (0x007A1710) stops the visual effects and keeps
    /// them, which here is the host's: it draws an item's effects only while it is drawn on its wearer.
    pub(crate) fn replay_item_effects(&mut self, item: u32) {
        apply_all_effects(self, item, Notify::Quiet);
    }

    /// RemoveItemVisualEffect (0x006747F0) by an effect's id (not a row: the ids
    /// GetItemVisualEffectsIDs gives), or RemoveAllItemVisualEffects (0x006748E0) with none: the
    /// item's visual effects of duration 1 to 3, each with its REMOVE_EFFECT; both call `EffectsHolder::RemoveMatchingEffects` on the item's holder
    /// (+0x70, 0x0067490D and 0x00674949) with `TypeIs` 4 (and `IdIs` for one id), the keep byte +0x75 set round it, over the
    /// item's one list (+0x158, made in `CCObject::CCObject`), so an effect stored while unequipped goes too. Not an item: nothing.
    pub(crate) fn remove_item_visual_effects(&mut self, item: u32, id: Option<i32>) {
        if self.world.get(item).is_some_and(|o| o.item.is_some()) {
            keeping(self, item, |f| {
                f.remove_effects_where(item, |e| e.kind == TYPE_VISUAL_EFFECT && id.is_none_or(|id| e.id == id));
            });
        }
    }

    /// A modify property effect's changes made to (or, `sign` -1, taken from) a creature's
    /// property modifiers, as the exe's ApplyEffectModifyProperty does: the first pair always,
    /// the second and third while their property is not 0; -1000 for all six attributes. The
    /// totals follow, worked out on each read (properties.rs). Each add is `CCCreatureStats::AddModifier` (0x0071B2D0)
    /// with its flag 1 (`PUSH 0x1` at 0x0066B4F0 and before every other call in `ApplyOrRemoveEffectModifyProperty`
    /// 0x0066B3C0), so a health modifier that takes the creature to 0 applies its death effect as a script's write does.
    pub(crate) fn modify_properties(&mut self, object: u32, e: &EffectData, sign: f32) {
        for slot in 0..3 {
            let property = e.ints.get(slot).copied().unwrap_or(0);
            if slot > 0 && property == 0 {
                break;
            }
            let change = sign * e.floats.get(slot).copied().unwrap_or(0.0);
            let properties: Vec<i32> = if property == ALL_ATTRIBUTES {
                (1..=6).collect()
            } else {
                vec![property]
            };
            for p in properties {
                self.update_property_flagged(object, p, VALUE_MODIFIER, change, true);
            }
        }
    }

    /// The effects on an object a filter takes (0 or invalid for any).
    pub(crate) fn effects_on(&self, object: u32, kind: i32, ability: i32, creator: u32) -> Vec<EffectData> {
        self.world.get(object).map_or(Vec::new(), |o| {
            o.effects
                .list
                .iter()
                .filter(|e| kind == 0 || e.kind == kind)
                .filter(|e| ability <= 0 || e.ability == ability)
                .filter(|e| creator == OBJECT_INVALID || e.creator == creator)
                .cloned()
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::Functions;
    use crate::world::World;

    /// effects.gda (m2da 0x88) as `ReadEffectRow` (0x00A650C0) reads it: each row's Priority, Animation and Flags are its
    /// number plus 1, 2 and 3; row [`NO_ANIMATION_ROW`] has no Animation cell. Every number has a row, the natives' too.
    struct EffectRows;

    /// Fixture: the row of effects.gda with no Animation.
    const NO_ANIMATION_ROW: i32 = 1300;

    impl crate::world::game::Data for EffectRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::game::effects::TABLE_EFFECTS {
                return None;
            }
            match column {
                "Priority" => Some(row + 1),
                "Animation" if row != NO_ANIMATION_ROW => Some(row + 2),
                "Flags" => Some(row + 3),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A new effect of `kind` as the constructor makes it (`CGameEffect::CGameEffect` 0x00A652A0, `ReadEffectRow` at 0x00A6533E),
    /// over [`EffectRows`]: its priority, animation and flags.
    fn read_row(kind: i32) -> (i32, i32, i32) {
        let mut w = World::default();
        let mut f = Functions::new(&mut w);
        f.data = Some(&EffectRows);
        let e = f.new_effect(kind, 0);
        (e.priority, e.animation, e.flags)
    }

    /// `CMP EAX, 0xC; JL` at 0x00A650DF: a type of 11 and below (signed: a negative one too) reads no row, though the table has
    /// one, and keeps the constructor's 0s; 12, the first above the natives, reads its own.
    #[test]
    fn read_effect_row_0x00a650c0_reads_no_row_for_a_native_type() {
        let last_native = crate::game::effects::LAST_NATIVE;
        for kind in [-1, 1, last_native] {
            assert_eq!(read_row(kind), (0, 0, 0), "type {kind}");
        }
        let first = last_native + 1;
        assert_eq!(read_row(first), (first + 1, first + 2, first + 3));
    }

    /// A cell the row lacks leaves its field at the constructor's 0 (slot 0x28 writes only what it finds); the other two are still
    /// read (each call is made, 0x00A650F5 to 0x00A65121).
    #[test]
    fn read_effect_row_0x00a650c0_leaves_a_missing_cell_at_0() {
        assert_eq!(
            read_row(NO_ANIMATION_ROW),
            (NO_ANIMATION_ROW + 1, 0, NO_ANIMATION_ROW + 3)
        );
    }
}
