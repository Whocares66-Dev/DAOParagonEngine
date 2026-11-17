//! An effect applied to its holder and removed: made, kept, its events raised, its properties modified, and an item's
//! visual effects.

use super::animation::{DEATH_PRIORITY, PARALYZE_FLAGS, PARALYZE_PRIORITY, TYPE_PARALYZE};
use super::death::{TYPE_SIMULATE_DEATH, get_death_animation};
use super::manager::{EffectFilter, Test, Walked};
use super::{
    DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT, DURATION_PERMANENT, DURATION_TEMPORARY, EffectData, LAST_NATIVE,
    TABLE_EFFECTS, TYPE_AOE, TYPE_DEATH, TYPE_UPKEEP, TYPE_VISUAL_EFFECT, VALUE_MODIFIER, put,
};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::effects_holder::HolderEffects;
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_APPLY_EFFECT` and `EVENT_TYPE_REMOVE_EFFECT`.
pub(super) const EVENT_APPLY: i32 = 33;
pub(super) const EVENT_REMOVE: i32 = 34;

/// How deep effect events may raise one another before the next is dropped.
const DEPTH: u32 = 32;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
pub(super) const ALL_ATTRIBUTES: i32 = -1000;

/// The native visual effect's start (0x007A00A0, effect_access.md): its row (int 0) also in engine int 2, its holder (an
/// area for one at a location) in object 0.
fn start_visual(e: &mut EffectData, holder: u32) {
    let row = e.ints.first().copied().unwrap_or(0);
    put(&mut e.engine.ints, 2, 0, row);
    put(&mut e.objects, 0, OBJECT_INVALID, holder);
}

/// Whether an effect's visual is made, the exe's visual handle (+0x74) not -1: the visual's start writes the row into the effect's
/// engine int 2 (`ApplyVisualEffect` 0x007A00A0, `CDataArrays::SetInteger(2, row)`), and its stop (`RemoveVisualEffect` 0x007A0150)
/// puts the handle back to -1, which [`EffectData::visual_stopped`] is here. The handle itself is the host's. Only the two makers
/// of the handle write it: `ApplyVisualEffect` (types 2 and 4, [`VISUAL_HANDLER_TYPES`]) and `StartEffectVisual` (0x0079FC10, the
/// types whose apply reaches it, [`EffectData::reaches_start_effect_visual`]); any other type's engine int 2 (a script's, as a
/// movement rate's SLOW_VFX) leaves +0x74 at -1.
fn visual_started(e: &EffectData) -> bool {
    !e.visual_stopped
        && (VISUAL_HANDLER_TYPES.contains(&e.kind) || e.reaches_start_effect_visual())
        && e.engine.ints.get(ENGINE_INT_VFX).copied().unwrap_or(0) > 0
}

/// `EffectsManager::RemoveVisualEffect` (0x007A0150): an effect whose visual is made (+0x74 not -1, 0x007A0162; [`visual_started`])
/// has it removed through the holder's slot 0x44 (`CCObject::RemoveVfx` 0x00695360, CALL at 0x007A0176) with the holder's keep byte
/// (+5, 0x007A0169) as `immediate`, and its handle put back to -1 (0x007A017E: [`EffectData::visual_stopped`]); one with no visual
/// made is left alone. The effect stays listed and valid. The answer is 1 either way, which the callers that keep the effect
/// (`RemoveVisualEffectKeep` 0x007A0210) replace by 3. `SelectTopEffectVisual` (0x0079F7A0, CALL at 0x007A0185) is
/// [`select_top_effect_visual`], which the host runs as it sees the visual taken off (render/vfx/remote.rs).
pub(crate) fn remove_visual_effect(world: &mut World, holder: u32, id: i32) {
    // The holder's effect of the id whose visual is made: an ended twin of the id still listed has none.
    let Some(e) = world
        .get_mut(holder)
        .and_then(|o| o.effects.list.iter_mut().find(|e| e.id == id && visual_started(e)))
    else {
        return;
    };
    e.visual_stopped = true;
    stop_picture(world, holder, id);
}

/// `EffectsManager::SelectTopEffectVisual` (0x0079F7A0): the effect of the holder's list whose visual's remote material is laid
/// on it (`VfxManager::ApplyRemoteMaterial` 0x0079ECA0 on its handle +0x74, the host's: render/vfx/remote.rs), or none.
///
/// Of the holder's valid effects with a visual row (`EffectMatcher::VfxIs` row 0 excluded, 0x0079F7E8; `InvalidWordIs` 0
/// required, 0x0079F80B), the one whose row's Priority (`CCVisualEffect::GetRowPriority` 0x007E9CA0 of engine int 2,
/// 0x0079F8A8) is highest and strictly above the baseline, the first of equals in list order (`JLE` at 0x0079F8BD). `applying`
/// is the call's flag: set (the visual's start, `StartEffectVisual` 0x0079FC10 and `ApplyVisualEffect` 0x007A00A0), the
/// baseline is `effect`'s own Priority (0x0079F86C), so it and its equals cannot win; clear (its visual's removal,
/// `RemoveVisualEffect` 0x007A0150 and `FitDurationToVisual` 0x0079FA70), the baseline is 0 and `effect` is passed over by its id
/// (`IdIs`, expected byte 1, 0x0079F82F). A top whose visual is not made (+0x74 -1, [`visual_started`]) is answered as none:
/// the manager finds no visual of that handle (0x0079ECB4) and nothing is laid. A holder with no list (slot +8, 0x0079F7D8)
/// answers none.
pub fn select_top_effect_visual(
    data: &dyn crate::world::game::Data,
    world: &World,
    holder: u32,
    effect: Option<&EffectData>,
    applying: bool,
) -> Option<i32> {
    let effects = &world.get(holder)?.effects.list;
    let row = |e: &EffectData| e.engine.ints.get(ENGINE_INT_VFX).copied().unwrap_or(0);
    let rowless = |e: &EffectData| row(e) == 0;
    let mut filter = EffectFilter::default()
        .exclude(Test::When(&rowless))
        .require(Test::Invalid(false));
    if let Some(e) = effect.filter(|_| !applying) {
        filter = filter.exclude(Test::Id(e.id));
    }
    let priority = |e: &EffectData| crate::rendering::emitter::get_row_priority(data, row(e) as u32);
    let mut best = effect.filter(|_| applying).map_or(0, priority);
    let mut top = None;
    for e in effects.iter().filter(|e| filter.matches_all(e)) {
        let p = priority(e);
        if p > best {
            best = p;
            top = Some(e);
        }
    }
    top.filter(|e| visual_started(e)).map(|e| e.id)
}

/// The holder's slot 0x44 that [`remove_visual_effect`] calls, for an effect already taken off the list (its removal's
/// `RemoveVisualEffect` 0x007A0150, run before the list's removal in the exe): the picture stopped, immediate where the holder's
/// keep byte (+5) is set.
pub(crate) fn stop_picture(world: &mut World, holder: u32, id: i32) {
    let immediate = world.effect_events.keeping.contains(&holder);
    world.pictures.stop(holder, id, immediate);
}

/// Runs `walk` with the holder's keep byte (+5) set to 1, then 0 (not what it was): `SEffectsHolder::RemoveAllEffects` (0x007A171F,
/// 0x007A1730) and the item visual removals (0x006748B1 and 0x006748BE, 0x00674953 and 0x00674978).
pub(super) fn keeping(f: &mut Functions<'_>, holder: u32, walk: impl FnOnce(&mut Functions<'_>)) {
    f.world.effect_events.keeping.push(holder);
    walk(f);
    f.world.effect_events.keeping.retain(|&h| h != holder);
}

/// `SEffectsHolder::StopAllEffectVisuals` (0x007A0750, the part of `CCObject::RemoveVisualEffects` 0x006978C0 that is the holder's, CALL
/// at 0x006978C6): with the effects manager there (`EffectsManager::Get` 0x0079F480, JZ at 0x007A0780), `ForEachMatchingEffect`
/// (0x0079F5D0, CALL at 0x007A07CD) over the holder's effects not marked invalid (the one matcher `InvalidWordIs` 0x006953E0 with
/// 0, pushed at 0x007A079E..0x007A07B3) with `RemoveVisualEffectKeep` (PUSH 0x7A0210 at 0x007A07B8: `RemoveVisualEffect` 0x007A0150,
/// then the answer 3, so the effect stays listed and valid), which kills the visual made of an effect of any type (+0x74 not -1,
/// [`visual_started`]). `ResumeEffects` (0x006978F0) makes them again with the object's activation: `ApplyVisualEffect` for types
/// 2 and 4, `StartEffectVisual` (0x0079FC10) for the rest.
pub(crate) fn stop_all_effect_visuals(world: &mut World, holder: u32) {
    let Some(o) = world.get(holder) else { return };
    let filter = EffectFilter::default().require(Test::Invalid(false));
    let ids: Vec<i32> = o
        .effects
        .list
        .iter()
        .filter(|e| filter.matches_all(e))
        .map(|e| e.id)
        .collect();
    for id in ids {
        remove_visual_effect(world, holder, id); // RemoveVisualEffect 0x007A0150, CALL 0x007A021A
    }
}

/// Whether an effect taken off its holder had a picture made (its visual handle +0x74 not -1, [`visual_started`], for a valid
/// or invalid one): `EffectsManager::RemoveEffect` (0x007A08E0) then stops it (0x007A0150 from the remove handler of types 2, 4, 5
/// and 8, [`VISUAL_REMOVE_HANDLER_TYPES`], and from `RaiseRemoveEffect` 0x007A0840 for the death and the types with no handler).
pub(crate) fn had_picture(e: &EffectData) -> bool {
    visual_started(e)
}

/// The types whose remove handler is `RemoveVisualEffect` (0x007A0150), in the manager's table (`InitHandlerTables` 0x007A1820): 2
/// and the visual effect, 4.
pub(super) const VISUAL_HANDLER_TYPES: [i32; 2] = [TYPE_2, TYPE_VISUAL_EFFECT];

/// The types whose remove handler in the manager's table (`InitHandlerTables` 0x007A1820) stops the effect's visual
/// (`RemoveVisualEffect` 0x007A0150): 2 (0x007A0200, a jump to it, stored at 0x007A187A), 4 (0x007A188D), the area of effect, 5
/// (`RemoveAreaOfEffect` 0x007A0520, CALL at 0x007A0598, stored at 0x007A18A0) and the paralysis, 8 (`RemoveParalyze` 0x007A05F0,
/// CALL at 0x007A05FA, stored at 0x007A18D9). Types 1 and 6 have `ReturnTrue` (0x007A1867, 0x007A18B3), 7 the death's
/// 0x007A1410, 9 and 11 `RemoveMovementRate` and 10 `RemoveAlpha`, none of which stops a visual.
pub(super) const VISUAL_REMOVE_HANDLER_TYPES: [i32; 4] = [TYPE_2, TYPE_VISUAL_EFFECT, TYPE_AOE, TYPE_PARALYZE];

/// The engine int that holds the row of an effect's visual (`CDataArrays::SetInteger(2, row)`, `ApplyVisualEffect` 0x007A00A0;
/// `EffectData::visual_row`).
const ENGINE_INT_VFX: usize = 2;

/// Part of `CCObject::ResumeEffects` (0x006978F0): the ask, which the host runs ([`World::effects_requests`], [`apply_requested_effects`]
/// to [`request_resume_effects`]). Its callers: `CCObject::SetActive`'s activation (0x00698E22, `World::set_active`) and
/// `GameModeDialog::AbortConversation` (0x0068F470, [`crate::conversation::abort_conversation`]).
pub(crate) fn request_resume_effects(world: &mut World, object: u32) {
    world.effects_requests.push((object, HolderEffects::Resume));
}

/// `CCObject::ResumeEffects` (0x006978F0): the holder's slot 0x14 with the argument 0 (`SEffectsHolder::ApplyAllEffects`
/// 0x007A17D0; `CALL EDX` at 0x006978FE), then `ReplayEffectAnimation(0)` (CALL at 0x00697904: the row it plays, if any, handed to the
/// host in [`World::effect_animation_replays`]), then, with a top effect (the object's +0x158, null or not, 0x00697911 to
/// 0x0069791A), `QueueExecuteEffect` of it (CALL at 0x0069791F).
fn resume_effects(f: &mut Functions<'_>, object: u32) {
    apply_all_effects(f, object, false);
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
            apply_all_effects(f, item, false);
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

/// The manager's type 2, the interactive shimmer ([`Functions::add_interactive_effect`]).
pub(super) const TYPE_2: i32 = 2;
/// The visual effects row of a type 2 effect: its apply (`ApplyEffectType2` 0x007A01A0) writes it in the effect's own int 0
/// (`PUSH 0x47b` at 0x007A01AC, `MOV ECX,ESI` at 0x007A01B3: the effect's arrays, not the engine's at +0x54), which
/// `ApplyVisualEffect` (0x007A00A0) reads as the row it makes (`GetInteger(0)` at 0x007A00EA).
pub(crate) const TYPE_2_ROW: i32 = 0x47B;

/// `ApplyVisualEffect` (0x007A00A0) on a type 2 effect, its visual handed to the host where it is made (the holder's slot 0x3C,
/// CALL EDX at 0x007A0102): from its apply (`ApplyEffectType2` 0x007A01A0, CALL at 0x007A01D7) and each age
/// ([`age_type_2_visuals`], CALL at 0x007A0BE6).
fn make_type_2_visual(world: &mut World, holder: u32, e: &mut EffectData) -> VisualApplied {
    let applied = apply_visual_effect(world, holder, e);
    if applied == VisualApplied::Answered(true) {
        world
            .applied_visuals
            .push((holder, e.id, e.ints.first().copied().unwrap_or(0)));
    }
    applied
}

/// The holder's effects the matchers of `GameModes::ClearType2EffectVisualsInArea` (0x007F2FF0) pass: `TypeIs` 2 (0x651810
/// with 2 and the expected byte 0, pushed at 0x007F30CE) and the `InvalidWordIs` 0 that `StopEffectVisualsMatching`
/// (0x007A07F0) adds (0x6953E0, pushed at 0x007A0820).
pub(crate) fn valid_type_2_effects(world: &World, holder: u32) -> Vec<i32> {
    let filter = EffectFilter::default()
        .require(Test::Type(TYPE_2))
        .require(Test::Invalid(false));
    world.get(holder).map_or_else(Vec::new, |o| {
        o.effects
            .list
            .iter()
            .filter(|e| filter.matches_all(e))
            .map(|e| e.id)
            .collect()
    })
}

/// `SEffectsHolder::StopEffectVisualsMatching` (0x007A07F0) with the one matcher its one caller builds, `TypeIs` 2
/// (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0, CALL at 0x007F30E3): `ForEachMatchingEffect` (0x0079F5D0, CALL at
/// 0x007A082E) over the holder's valid type 2 effects ([`valid_type_2_effects`]) with `RemoveVisualEffectKeep` (PUSH 0x7A0210
/// at 0x007A0825: `RemoveVisualEffect` 0x007A0150, then the answer 3), so a visual made is stopped, the host handed its
/// stop, and the effect stays listed and valid.
pub(crate) fn stop_type_2_visuals(world: &mut World, holder: u32) {
    for id in valid_type_2_effects(world, holder) {
        remove_visual_effect(world, holder, id);
    }
}

/// `EffectsManager::AgeEffect` (0x007A0B10), its step for a type 2 effect (`CMP [ESI+0x24],EBX`, EBX 2, at 0x007A0BB1), run on
/// a valid one at its turn in each age of its holder (an invalid one is answered 1 at 0x007A0B28 before it): with the LootShimmer
/// option off (`GetByte_0xC` of the client options +0x1D8, CALL at 0x007A0BCF) or in a cutscene or a conversation (`GetGameMode`
/// 0x005D5E70 answering 5 or 4, 0x007A0BD8 and 0x007A0BDD) its visual is stopped (`RemoveVisualEffect` 0x007A0150, CALL at
/// 0x007A0BF1), else made where it is not ([`make_type_2_visual`], whose answer the age drops: `JMP` at 0x007A0BEB to the `MOV EAX,1` at
/// 0x007A0BF6). A cutscene's holders are not aged by the world's pass, which mode 5 does not run (`World::update_held`). So the shimmer a
/// conversation's enter stopped (`ClearType2EffectVisualsInArea` 0x007F2FF0) comes back at the first age after it, and the
/// option takes effect at the next.
pub(super) fn age_type_2_visual(world: &mut World, holder: u32, id: i32) {
    let hidden = !world.interface.loot_shimmer
        || matches!(
            world.game_mode_controller.mode(),
            crate::gui::GameMode::Cutscene | crate::gui::GameMode::Dialog
        );
    let valid = |e: &EffectData| e.id == id && e.kind == TYPE_2 && !e.invalid;
    let Some(mut e) = world
        .get(holder)
        .and_then(|o| o.effects.list.iter().find(|e| valid(e)))
        .cloned()
    else {
        return;
    };
    if hidden {
        remove_visual_effect(world, holder, id);
        return;
    }
    make_type_2_visual(world, holder, &mut e);
    if let Some(listed) = world
        .get_mut(holder)
        .and_then(|o| o.effects.list.iter_mut().find(|x| valid(x)))
    {
        *listed = e;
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

/// [`has_top_death_effect`] or a simulated death held: the apply of a SimulateDeath calls the holder's death hook only without
/// them (0x007A0E30: `!HasTopDeathEffect(holder, false) && !HasSimulateDeath(0)`).
fn holds_death_state(o: &crate::world::state::object::Object) -> bool {
    has_top_death_effect(o, false)
        || o.effects
            .list
            .iter()
            .any(|x| x.kind == TYPE_SIMULATE_DEATH && !x.invalid)
}

/// Whether the effects manager has handlers for a type (`InitHandlerTables` 0x007A1820: apply and remove entries for 1, 2 and
/// 4 to 11; 0 and 3 have none, and a type above 11 is a script's). A type with a handler is applied by it (RaiseApplyEffect
/// is that handler's own business) and removed by it alone; one without raises APPLY_EFFECT and REMOVE_EFFECT.
pub(super) fn has_handler(kind: i32) -> bool {
    matches!(kind, 1 | 2 | 4..=11)
}

/// What `EffectsManager::RemoveEffect` (0x007A08E0) does around the handler for any effect removed, kept or ended: the
/// follow list and the revive.
pub(super) fn remove_effect_tail(world: &mut World, holder: u32, e: &EffectData) {
    // `EffectsManager::RemoveEffect` (0x007A08E0): an effect with its flag 3 set (a death's, once DEATH was raised) takes its
    // holder off the explore camera's follow list (0x007A0928, `SetObjectFollowed(id, false)`).
    if e.marks.get(super::death::DEATH_RAISED_MARK) == Some(&1) {
        world.interface.camera_followed.retain(|&c| c != holder);
    }
    // A SIMULATE_DEATH effect removed with no top death effect and no other simulated death left calls the holder's slot 0x7C
    // (0x007A09B0, the holder's OnRevive 0x006B3690): the look-at enabled and the AI level chosen again, as the revive of a
    // health change has it (combat.rs `creature_revived`).
    if e.kind == TYPE_SIMULATE_DEATH && world.get(holder).is_some_and(|o| !holds_death_state(o)) {
        super::death::on_revive(world, holder);
    }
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
pub(crate) fn apply_all_effects(f: &mut Functions<'_>, holder: u32, events: bool) {
    f.for_each_matching_effect(
        holder,
        &EffectFilter::default(),
        super::manager::Callback::Apply,
        events,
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
            HolderEffects::Apply => apply_all_effects(f, holder, false),
            HolderEffects::Remove => f.remove_all_effects_keep(holder),
            HolderEffects::Resume => resume_effects(f, holder),
            HolderEffects::RemoveSync => f.remove_sync_effects(holder),
            // `ClearType2EffectVisualsInArea` (0x007F2FF0) on a placeable: its slot 0x94 (`CALL EAX` at 0x007F309D), then the stop.
            HolderEffects::StopType2Visuals => {
                if f.should_show_interactive_effect(holder) {
                    stop_type_2_visuals(f.world, holder);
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
/// What the apply does once, for the effect added to the list, and so not here: the end time of a timed effect (duration type 2),
/// the visual already made ([`start_unmade_visual`]), and the death handler's dying (sub-action 51's DEATH queue), while the
/// stop of the crust, a death effect's slot 0x1C and a timed effect's added clip are done at each apply as the exe's apply does
/// them. An area of effect made already is only attached ([`Functions::apply_area_of_effect`]).
pub(super) fn apply_listed_effect(f: &mut Functions<'_>, holder: u32, id: i32, at: usize, events: bool) {
    let Some(mut e) = super::manager::place_of(f.world, holder, id, at)
        .and_then(|p| f.world.get(holder).map(|o| o.effects.list[p].clone()))
    else {
        return;
    };
    if e.invalid {
        return;
    }
    f.apply_effect(holder, &mut e, events, true);
    if let Some(p) = super::manager::place_of(f.world, holder, id, at)
        && let Some(o) = f.world.get_mut(holder)
    {
        o.effects.list[p] = e;
    }
}

/// What `EffectsManager::ApplyVisualEffect` (0x007A00A0, the table's entry 4) answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VisualApplied {
    /// 0, the visual made (`start_visual`), or an innate visual effect left alone under a death (0x007A00D6: nothing made).
    Answered(bool),
    /// 1: [`super::should_start_effect_visual`] refused (0x007A00E4); the manager marks such an effect invalid.
    Refused,
    /// 3: a visual made already (+0x74 not -1, 0x007A00B4).
    Kept,
}

/// `EffectsManager::ApplyVisualEffect` (0x007A00A0): with the visual's handle not -1 ([`visual_started`]) it does nothing (the answer
/// 3, 0x007A00B4); without, it makes none for an innate visual effect (duration type 5, type 4) while the holder's top effect is a
/// death (`HasTopDeathEffect` 0x0079F4A0, called at 0x007A00CF; the answer 0), nor where `ShouldStartEffectVisual` refuses (CALL at
/// 0x007A00DA; the answer 1), else it makes one (the row into engine int 2 and the holder into object 0, [`start_visual`], the
/// length unfitted (`visual_fitted` false, +0x50 cleared); the host starts the picture from the entry in `applied_visuals` the caller makes). `Answered(true)` is
/// the visual made.
pub(super) fn apply_visual_effect(world: &World, target: u32, e: &mut EffectData) -> VisualApplied {
    if visual_started(e) {
        // 0x007A00B4: the handle is not -1, the answer 3.
        return VisualApplied::Kept;
    }
    if e.kind == TYPE_VISUAL_EFFECT // 0x007A00C9: the death test is for type 4 only (+0x24), so a type 2 goes on
        && e.duration_type == DURATION_INNATE
        && world.get(target).is_some_and(|o| has_top_death_effect(o, false))
    {
        // 0x007A00BC: duration type 5 and type 4; 0x007A00D6: HasTopDeathEffect (CALL at 0x007A00CF) answered true, the answer 0 and
        // nothing made.
        return VisualApplied::Answered(false);
    }
    // The target's model level, as its slot 0x64 answers it (`GetModelLodLevel` 0x00695DE0, CALL EAX at 0x007C4A73).
    let level = world.get_model_lod_level(target);
    if !super::should_start_effect_visual(e.duration_type, level) {
        // 0x007A00E4: ShouldStartEffectVisual answered 0, the answer 1 and nothing made.
        return VisualApplied::Refused;
    }
    e.visual_stopped = false;
    e.visual_fitted = false;
    start_visual(e, target);
    VisualApplied::Answered(true)
}

/// The manager's handler for type 4, the table's entry 4 (`InitHandlerTables` 0x007A1820 stores 0x007A00A0 there), which `ApplyEffect`
/// calls through the table (CALL EDX at 0x007A0F18) and so has no direct CALL of its own.
const VISUAL_EFFECT_HANDLER: fn(&World, u32, &mut EffectData) -> VisualApplied = apply_visual_effect;

/// [`apply_visual_effect`] for an effect applied again (listed), with the host's start of the picture: whether one was made.
pub(super) fn start_unmade_visual(f: &mut Functions<'_>, target: u32, e: &mut EffectData) -> bool {
    let made = VISUAL_EFFECT_HANDLER(f.world, target, e) == VisualApplied::Answered(true);
    if made {
        f.world
            .applied_visuals
            .push((target, e.id, e.ints.first().copied().unwrap_or(0)));
    }
    made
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

    /// The object's slot 0x94, whether it shows the interactive sparkle: `CCPlaceable::ShouldShowInteractiveEffect`
    /// (0x0074E940), `CCCreature::ShouldShowInteractiveEffect` (0x006BA840), `CCObject`'s own `ReturnFalse` (0x005C5E80).
    fn should_show_interactive_effect(&self, object: u32) -> bool {
        match self.world.get(object).map(|o| o.kind) {
            Some(ObjectType::Placeable) => crate::world::objects::placeables::placeable_should_show_interactive_effect(
                self.world, self.data, object,
            ),
            Some(ObjectType::Creature) => {
                crate::world::creature::effect_queries::creature_should_show_interactive_effect(self.world, object)
            }
            _ => false,
        }
    }

    /// `CCObject::SetObjectInteractive` (0x0069BA70): the interactive byte (+0x42C, the state "interactive") written
    /// (0x0069BA79), then, by what the object's slot 0x94 now answers (`CALL EAX` at 0x0069BA85), the interactive sparkle
    /// added ([`Self::add_interactive_effect`], 0x0069B900 at 0x0069BA8D) or its innate type 2 effects removed
    /// (`RemoveInnateType2Effects` 0x0069B830 at 0x0069BA96).
    pub(crate) fn set_object_interactive(&mut self, object: u32, on: bool) {
        let Some(o) = self.world.get_mut(object) else { return };
        o.state.insert("interactive", i32::from(on)); // MOV byte [ESI + 0x42C], AL at 0x0069BA79
        if self.should_show_interactive_effect(object) {
            self.add_interactive_effect(object); // CALL 0x0069B900 at 0x0069BA8D
        } else {
            crate::game::combat::remove_innate_type_2_effects(self, object); // CALL 0x0069B830 at 0x0069BA96
        }
    }

    /// `CCObject::AddInteractiveEffect` (0x0069B900): for an object whose slot 0x94 answers that it shows the interactive
    /// sparkle (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940, `CCCreature::ShouldShowInteractiveEffect` 0x006BA840;
    /// `CCObject`'s own is `ReturnFalse` 0x005C5E80, the `JZ` at 0x0069B936) and that holds no valid innate effect of type 2
    /// yet (the matchers `TypeIs` 2, `DurationTypeIs` 5, `InvalidWordIs` 0; the empty test at 0x0069B9E9), a new effect of
    /// type 2 (`CGameEffect(2)`, CALL 0x0069BA0D), innate (+0x28 = 5, 0x0069BA24), the object its own creator
    /// (`SetCreatorFromObjectId` 0x0079F410), added to its holder (`SEffectsHolder::AddEffect` 0x007A1A20), whose apply
    /// (`ApplyEffectType2` 0x007A01A0) starts the shimmer's visual. `RemoveInnateType2Effects` (0x0069B830) takes it off.
    pub(crate) fn add_interactive_effect(&mut self, object: u32) {
        let shows = self.should_show_interactive_effect(object);
        let Some(o) = self.world.get(object) else { return };
        let held = o
            .effects
            .list
            .iter()
            .any(|e| e.kind == TYPE_2 && e.duration_type == DURATION_INNATE && !e.invalid);
        if !shows || held {
            return;
        }
        let mut e = self.new_effect(TYPE_2, object);
        e.duration_type = DURATION_INNATE;
        self.hold_effect(object, e);
    }

    /// The tail of the script command ApplyEffectOnObject (handler 0x0065CA20, 0x0065CAFB..0x0065CB07): the object's type
    /// gate, then the effect given to its holder ([`Self::hold_effect`], `EffectsManager::AddEffect` 0x007A1920). Not the
    /// exe's `EffectsManager::ApplyEffect` (0x007A0E30, [`Self::apply_effect`]), which hold_effect calls: that one runs the
    /// effect's handler, this one chooses whether the holder takes it. Callers that apply an effect without the command (an
    /// item's property, a party member) use it too. Puts an effect on an object: on a creature, placeable, item or area of effect
    /// alone, the rest dropped. Given its id; a
    /// scripted type's APPLY_EFFECT run on the target's script, and dropped if that marked it
    /// invalid; a native type handled here. An instant effect is then gone, the rest kept.
    pub(crate) fn apply_effect_on_object(&mut self, target: u32, e: EffectData) {
        let Some(o) = self.world.get(target) else { return };
        if !matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Item | ObjectType::AreaOfEffect
        ) {
            return;
        }
        self.hold_effect(target, e);
    }

    /// Puts an effect on whatever holds it (an object, or an area for one applied at a location), as
    /// `EffectsManager::AddEffect` (0x007A1920) does: its result `r` starts as the effect's invalid word (+0x48); a second
    /// valid effect of duration type 6 makes it 1 (`EffectList::CollectMatchingEffects` 0x00A64950 over duration type 6, the
    /// invalid ones left out: includeInvalid 0); with `r` still 0 the effect is applied ([`Self::apply_effect`],
    /// `EffectsManager::ApplyEffect` 0x007A0E30); a 1 marks it invalid (`SetInvalidWord(1)`); and then, whatever the result,
    /// it is put in the holder's list (`EffectList::AddEffect` 0x00A64900). So a refused or instant effect is listed too,
    /// invalid or not, until the holder's next age drops it ([`crate::game::effects::expire_effects`], `AgeEffect` 0x007A0B10).
    /// The type-6 test comes before the death's rewrite of the duration type below: it is the duration the caller gave.
    pub(super) fn hold_effect(&mut self, target: u32, mut e: EffectData) {
        if self.world.get(target).is_none() {
            return;
        }
        let death_held = e.duration_type == DURATION_DEATH
            && self.world.get(target).is_some_and(|o| {
                o.effects
                    .list
                    .iter()
                    .any(|x| x.duration_type == DURATION_DEATH && !x.invalid)
            });
        let kept = if e.invalid || death_held {
            e.invalid = true;
            false
        } else {
            self.apply_effect(target, &mut e, true, false)
        };
        let id = e.id;
        let Some(o) = self.world.get_mut(target) else { return };
        e.top_skipped = e.invalid; // `EffectList::AddEffect` (0x00A64900): no top for an invalid effect (0x00A6492B)
        o.effects.list.push(e);
        crate::game::creature_update::mark_effects_dirty(self.world, target); // the holder's slot 0x34 (0x0069EB30)
        // What follows the add for an effect the apply kept: the host's visual and pose (the upkeep sum is the apply's own).
        if kept {
            self.world.effect_poses.push((target, id, true));
        }
    }

    /// `EffectsManager::ApplyEffect` (0x007A0E30) on an effect about to be listed: whether it was applied and stands (its
    /// answer 0 on a valid effect that is not INSTANT; an instant one is played and listed, then dropped by its first age).
    /// Its first test (0x007A0E58..0x007A0E85): an effect already invalid, or of type 0, is marked invalid and answers 3,
    /// applied in no part. Then a type whose row has effects.gda's `CameraFollow` (the column hash 0xB996F185, read with
    /// `CRules::GetBool(0x88, …)` at 0x007A0EA4) has its holder put on the explore camera's follow list (`SetObjectFollowed`,
    /// 0x007A0ED7) and the effect's flag 3 set (`CDataArrays::SetFlag(3, 1)`, 0x007A0EE3).
    ///
    /// `events` is the holder's events byte (+4): off, the APPLY_EFFECT is not raised (`RaiseApplyEffect` 0x0079FE90 tests it at
    /// 0x0079FEB2). `listed` is an effect already on the holder's list, applied again ([`apply_listed_effect`]): the manager
    /// does not set its end time again (the apply never does: the age counts its time), its visual starts only if it has none
    /// ([`start_unmade_visual`]), and its death's natives are the crust stopped alone (the dying is the first apply's).
    fn apply_effect(&mut self, target: u32, e: &mut EffectData, events: bool, listed: bool) -> bool {
        let now = self.world.now;
        // 0x007A0E6B: the invalid word first, then the type (0x007A0E74), which marks it (0x007A0E80); both answer 3.
        if e.invalid || e.kind == 0 {
            e.invalid = true;
            return false;
        }
        let follows = self
            .data
            .and_then(|d| d.m2da_int(TABLE_EFFECTS, "CameraFollow", e.kind, ""))
            .is_some_and(|f| f != 0);
        if follows {
            // The holder's id (slot 0x20) onto the explore camera's follow list (`SetObjectFollowed(id, true)`, CALL 0x007EED00 at
            // 0x007A0ED7), then the flag that has the effect's removal take it off again (0x007A0EE3; `remove_effect_tail`).
            self.world.interface.camera_followed.push(target);
            put(&mut e.marks, super::death::DEATH_RAISED_MARK, 0, 1);
        }
        // A type with a handler in the manager's table is given to it only where the holder's slot 27 (+0x6C) answers that
        // the holder is active; where it does not, nothing more is done and the apply answers 0: the effect is listed, valid,
        // and its handler runs when the holder's effects are applied again (`ApplyAllEffects` 0x007A17D0).
        if has_handler(e.kind) && !self.holder_is_active(target) {
            // Its time runs all the same: the age counts a temporary effect's time whatever its apply did (`AgeEffect`
            // 0x007A0B10), which here is the end time set as it is first listed.
            if e.duration_type == DURATION_TEMPORARY && !listed {
                e.ends = Some(now + f64::from(e.duration));
            }
            return false;
        }
        if e.kind == TYPE_PARALYZE {
            // The paralysis handler (`EffectsManager::ApplyParalyze` 0x007A05B0) sets the effect's flags and priority itself, the
            // constructor having read no row for a native type.
            e.flags = PARALYZE_FLAGS; // 0x007A05C9
            e.priority = PARALYZE_PRIORITY; // 0x007A05D0
        }
        if e.kind == TYPE_DEATH {
            e.priority = DEATH_PRIORITY; // `EffectsManager::ApplyDeathEffectHandler` 0x007A1326
            // The exe's native death handler (0x007A12E0) makes it a death effect first, then
            // raises its APPLY_EFFECT itself, so the scripts' Effects_HandleApplyEffectDeath runs.
            e.duration_type = DURATION_DEATH;
            // Its step 2 (DAOLib dev/COMBAT.md, "The type-7 apply handler"): the death's animation (+0x34) from
            // 0x005CA740(int 0, int 1 == 0); an unsync death (int 1 is 0) has its engine int 3 (the +0x54 array) set to
            // 1, which sub-action 51 (0x007AAC10) reads to tell it from a deathblow's sync death.
            let row = e.ints.first().copied().unwrap_or(0);
            let unsync = e.ints.get(1).copied().unwrap_or(0) == 0;
            e.animation = get_death_animation(self.data, row, unsync, false); // CALL 0x005CA740 at 0x007A134E
            if unsync {
                put(&mut e.engine.ints, super::death::ENGINE_INT_UNSYNC, 0, 1);
            }
        }
        let mut visual_made = true;
        if e.kind == TYPE_VISUAL_EFFECT {
            if listed {
                // `ApplyVisualEffect` (0x007A00A0, the table's entry 4) answers 3 for a visual already made (+0x74 not -1) and
                // makes nothing else: the handler's answer is the apply's, so it ends here.
                start_unmade_visual(self, target, e);
                return false;
            }
            match VISUAL_EFFECT_HANDLER(self.world, target, e) {
                VisualApplied::Refused => {
                    e.invalid = true;
                    return false;
                }
                VisualApplied::Answered(made) => visual_made = made,
                VisualApplied::Kept => {}
            }
        }
        // A temporary effect's age is the manager's update step added to its elapsed time (`EffectsManager::Update` 0x007A1500 runs
        // `AgeEffect` 0x007A0B10 over every effect, which here is the end time on the world's clock, so no pass is made; `CGameEffect::AddElapsed`
        // 0x0079F2A0 clamping it to the duration), and it ends when the two are equal: the same as an end time on the world's clock.
        if e.duration_type == DURATION_TEMPORARY && !listed {
            e.ends = Some(now + f64::from(e.duration));
        }
        let scripted = !has_handler(e.kind) || e.kind == TYPE_DEATH;
        // A refused sync effect is marked invalid (0x007A0F21..0x007A10FA) and raises no APPLY_EFFECT (the raise is gated on
        // +0x48 at 0x007A1104); a script that marks it invalid in its APPLY_EFFECT leaves it so. Either way the apply goes on
        // to the lengthening below (the refused sync effect past the upkeep sum, JNZ 0x007A11DC at 0x007A1103) and answers 3 at
        // the invalid test (0x007A1260). The death's handler runs no sync rule (`crate::game::sync::refusal` passes the native types).
        if scripted && self.sync_refused(target, e) {
            e.invalid = true;
        } else if scripted {
            if events && !self.raise_effect_event(EVENT_APPLY, target, e) {
                e.invalid = true;
            }
            // `EffectsHolder::RaiseApplyEffect` (0x0079FE90, called at 0x007A110F) ends in `StartEffectVisual` (CALL at 0x007A0078)
            // for every effect it is handed, straight after the event and whether or not the script left it invalid: an
            // invalid one has its engine int 2 written 0 there (0x0079FC55). A sync refusal never reaches it (the call is gated
            // on +0x48 at 0x007A1104).
            self.start_effect_visual(target, e);
            // An upkeep effect (0x3F8, `CMP EBX, 0x3f8` at 0x007A1114) then has the float 0 of every upkeep effect the holder lists
            // under another id summed with its own and handed to the holder's slot 0x80 (0x007A1120..0x007A11C9), with the events
            // on or off and whether or not the script left it invalid: the word is not tested again after the raise.
            self.upkeep_sum(target, e.kind, Some(e));
        } else if e.kind == TYPE_PARALYZE {
            // The handlers that call it themselves, run through the table at 0x007A0F18 before anything below: a paralysis's
            // (`ApplyParalyze` 0x007A05B0, CALL at 0x007A05D7), whatever the effect's duration type. An area of effect's
            // (`ApplyAreaOfEffect` 0x007A0230) only where it finds an area: [`Functions::apply_area_of_effect`].
            self.start_effect_visual(target, e);
        }
        // A type with a handler in the manager's table has the apply answer that handler's result at once (CALL EDX at
        // 0x007A0F18, then JMP 0x007A12C0): the clip's lengthening, the simulated death's hook, the holder's slot 0x1C and the
        // sync animation's start below (0x007A11DC..0x007A12BC) are only for a type without one. The paralysis's and the
        // death's handlers call slot 0x1C themselves (0x007A05E4, 0x007A13EC).
        let handled = has_handler(e.kind);
        if e.invalid {
            if !handled {
                self.animate_effect(target, e, listed);
            }
            return false;
        }
        if e.kind == TYPE_DEATH {
            if listed {
                // The handler (0x007A12E0) stops the crust again; the creature's dying (the sub-action 51's DEATH) is not its.
                super::death::stop_innate_visuals(self.world, target);
            } else {
                self.apply_death_natively(target, e.creator);
            }
        }
        // The handler's result for a type with a handler in the manager's table (0x007A0E30 returns it, and
        // `EffectsManager::AddEffect` 0x007A1920 marks the effect invalid on a 1 and lists it all the same): a screen shake
        // answers 1 unless it is temporary (`ApplyCameraShake` 0x0079F300); the other handlers answer 0. The handlers that
        // change a holder's numbers (movement rate, alpha: 0x007A0610, 0x007A06F0) or hand the host a shake (manager.rs) run
        // here, before the effect is listed; type 2's (0x007A01A0) sets its int 0 and starts its visual as type 4's does.
        if e.kind == TYPE_2 {
            put(&mut e.ints, 0, 0, TYPE_2_ROW); // CDataArrays::SetInteger(0, 0x47B) on the effect, CALL at 0x007A01B5
            // The LootShimmer option's byte, zero at 0x007A01CD: the handler answers 0 and starts no visual.
            // Else it answers `ApplyVisualEffect`'s (0x007A01A0 returns its result): a refusal, 1, marks the effect invalid.
            // CALL 0x007A00A0 at 0x007A01D7 in `ApplyEffectType2`.
            if self.world.interface.loot_shimmer && make_type_2_visual(self.world, target, e) == VisualApplied::Refused
            {
                e.invalid = true;
                return false;
            }
        }
        if self.world.apply_native_numbers(target, e) == 1 {
            e.invalid = true;
            return false;
        }
        // An instant effect with an animation whose type the holder already holds is marked invalid (0x007A11F0..0x007A1203).
        if !handled && !self.animate_effect(target, e, listed) {
            e.invalid = true;
            return false;
        }
        // EFFECT_TYPE_SIMULATE_DEATH (0x415), with no top death effect and no simulated death held: the holder's slot 0x78,
        // `SEffectsHolder_OnDeath` 0x006B3620 (the look-at neutral, the movement stopped, the corpse no obstacle: the host's, from
        // `World::death_notices`), before the effect is queued (0x007A1226).
        if e.kind == TYPE_SIMULATE_DEATH && self.world.get(target).is_some_and(|o| !holds_death_state(o)) {
            super::death::on_death(self.world, target);
        }
        // The apply's last step for an effect still valid (0x007A0E30: +0x48 tested at 0x007A1260, the call at 0x007A129E), and
        // the death handler's (0x007A12E0, at 0x007A13EC): the holder's slot 0x1C, which may queue ExecuteEffect. It comes
        // before the effect is listed: the manager's apply 0x007A0E30 has no list add; the add is the caller's
        // (`EffectsManager::AddEffect` 0x007A1920, after the apply returns), so the top effect it compares with is another.
        if !handled || matches!(e.kind, TYPE_PARALYZE | TYPE_DEATH) {
            self.execute_effect(target, e);
        }
        // Then `TryStartEffectAnimation` (CALL 0x0079F180 at 0x007A12A2) and, where it passes with the holder's events byte set
        // (`CMP byte ptr [EDI + 0x4], 0x0` at 0x007A12AE), the holder's slot 0x70 (0x007A12BC). The handlers (the death's 0x007A12E0
        // and the paralysis's 0x007A05B0 end at their own slot 0x1C call) ask neither.
        if events
            && !handled
            && let Some(data) = self.data
            && super::animation::try_start_effect_animation(self.world, data, target, e)
        {
            super::animation::s_effects_holder_on_sync_effect_applied(self.world, data, target, e);
        }
        // EFFECT_TYPE_AOE's native handler (0x007A0230): its area of effect made, its id in the effect's object 0 (aoe.rs).
        // Its answer is the apply's (JMP 0x007A12C0): 1, where it found no area, marks the effect invalid (`AddEffect`
        // 0x007A1920).
        if e.kind == TYPE_AOE && self.apply_area_of_effect(target, e, events) == 1 {
            e.invalid = true;
            return false;
        }
        // An instant effect is listed like any other and dropped silently by the holder's first age after it (`AgeEffect`
        // 0x007A0B10 answers 1 for an INSTANT effect started); its visual is the host's to play once, never held.
        if e.duration_type == DURATION_INSTANT {
            if e.kind == TYPE_VISUAL_EFFECT && visual_made {
                self.world.instant_visuals.push((target, e.clone()));
            }
            return false;
        }
        // A visual effect's own row (its int 0), else the row any held effect carries in its engine int 2
        // (EffectsHolder::RaiseApplyEffect 0x0079FE90, `EffectData::visual_row`).
        let row = if e.kind == TYPE_VISUAL_EFFECT {
            e.ints.first().copied().filter(|_| visual_made)
        } else {
            // 0x0079FC10 cleared engine int 2 where it made no visual (0x0079FCD5), above: right after a scripted type's event
            // (RaiseApplyEffect's CALL at 0x007A0078) or in the handler of an area of effect or a paralysis.
            e.visual_row()
        };
        if let Some(row) = row {
            self.world.applied_visuals.push((target, e.id, row));
        }
        true
    }

    /// The effects holder's slot 27 (+0x6C), which `EffectsManager::ApplyEffect` (0x007A0E30) asks before a type's handler:
    /// `CCObject::IsActive` (0x00699FA0) in the vtable of every object class's holder (`CCObject` 0x00B0ED8C, and the same
    /// function for a creature, placeable, item and area of effect: the active byte +0x2C5 set and no deactivation pending,
    /// +0x421), `Stub::ReturnTrue` (0x004137C0) in an area's (`CCArea` 0x00B0DE7C).
    fn holder_is_active(&self, holder: u32) -> bool {
        self.world
            .get(holder)
            .is_some_and(|o| o.kind == ObjectType::Area || o.is_active())
    }

    /// `EffectsManager::StartEffectVisual` (0x0079FC10) on `holder`'s effect: `ShouldStartEffectVisual` (CALL 0x0079FC5D) is asked
    /// of the holder's model level (`GetModelLodLevel` 0x00695DE0, the holder's slot 0x64), and its refusal (an INSTANT effect
    /// above level 2) writes engine int 2 as 0 like a row of 0 or less or an invalid effect ([`EffectData::start_effect_visual`]).
    /// The row answered is the one the host makes the picture of.
    pub(crate) fn start_effect_visual(&mut self, holder: u32, e: &mut EffectData) -> Option<i32> {
        let level = self.world.get_model_lod_level(holder);
        e.start_effect_visual(!super::should_start_effect_visual(e.duration_type, level))
    }

    /// The upkeep sum as the removal of effect `id` computes it (0x007A09B2: that one's id left out), the effect still listed.
    pub(super) fn upkeep_sum_without(&mut self, holder: u32, id: i32) {
        let Some(o) = self.world.get_mut(holder) else { return };
        o.creature.ability_upkeep_cost = o
            .effects
            .list
            .iter()
            .filter(|e| e.kind == TYPE_UPKEEP && e.id != id)
            .map(|e| e.floats.first().copied().unwrap_or(0.0))
            .sum();
    }

    /// After an apply or removal of an upkeep effect (type 0x3F8) the engine sums float 0 of the holder's upkeep effects and
    /// hands the sum to holder slot 0x80, `AbilityUpkeepCost` (0x007A1114-0x007A11C9 on apply, 0x007A09B2-0x007A0A63 on
    /// removal; DAOLib CB readings, 2026-11-02). `applied` is the effect being applied (0x007A1120: its own float 0 first),
    /// listed or not and valid or not; a listed effect with its id is passed over (0x007A119C).
    fn upkeep_sum(&mut self, holder: u32, kind: i32, applied: Option<&EffectData>) {
        if kind != TYPE_UPKEEP {
            return;
        }
        let Some(o) = self.world.get_mut(holder) else { return };
        let float0 = |e: &EffectData| e.floats.first().copied().unwrap_or(0.0);
        let sum = applied.map_or(0.0, float0)
            + o.effects
                .list
                .iter()
                .filter(|e| e.kind == TYPE_UPKEEP && applied.is_none_or(|r| r.id != e.id))
                .map(float0)
                .sum::<f32>();
        o.creature.ability_upkeep_cost = sum;
    }

    /// Ends a holder's valid effect of an id as a removal by filter ends one (`EffectsManager::EndEffect` 0x007A0A90 from the
    /// walk of `RemoveMatchingEffects` 0x007A0C90), its REMOVE_EFFECT run on the holder's script: the effect is invalid from
    /// then on and stays listed until its holder's next update, or is dropped at once on a holder whose immediate byte (+5) is
    /// set. One not there, already invalid, or whose REMOVE_EFFECT is already running, is left alone.
    pub(crate) fn remove_effect(&mut self, holder: u32, id: i32) {
        if self.end_effect(holder, id, true) == Walked::Drop {
            self.drop_ended_effect(holder, id);
        }
    }

    /// The list's removal of an ended effect its `EndEffect` answered 1 for (`EffectList::RemoveEffect` 0x00A64840, the walk's
    /// CALL at 0x0079F67C), then the holder's slot 0x34 (0x0079F694).
    pub(crate) fn drop_ended_effect(&mut self, holder: u32, id: i32) {
        let Some(o) = self.world.get_mut(holder) else { return };
        let Some(at) = o.effects.list.iter().position(|x| x.id == id && x.invalid) else {
            return;
        };
        super::animation::remove_effect(o, at);
        crate::game::creature_update::mark_effects_dirty(self.world, holder);
    }

    /// `EffectsManager::EndEffect` (0x007A0A90) on the holder's valid effect of the id (the first listed: an invalid one is left
    /// alone, the test of +0x48 at 0x007A0A9E), with the holder's events byte given: `events` off (a holder being destroyed,
    /// 0x007A16F0) raises no REMOVE_EFFECT, the native handler still running. The effect is marked invalid (0x007A0AA6) and
    /// its remove run (`RemoveEffect` 0x007A08E0), then the holder's slot 0x34 (0x007A0ABE). It stays listed: the answer is
    /// [`Walked::Drop`] (1) only on a holder whose immediate byte (+5) is set (0x007A0AC1), and the caller's walk drops it
    /// then; else [`Walked::Keep`] (3), and the holder's next update drops it (`AgeEffect` 0x007A0B10, +0x48 == 1).
    ///
    /// Not ported: the undo (a remove answering other than 1 puts the invalid word back to 0, 0x007A0AD8), since every remove
    /// handler of the table (0x007A1820) and the path of a type without one answer 1.
    pub(super) fn end_effect(&mut self, holder: u32, id: i32, events: bool) -> Walked {
        if self.world.effect_events.removing.contains(&(holder, id)) {
            return Walked::Keep;
        }
        let Some(at) = self
            .world
            .get(holder)
            .and_then(|o| o.effects.list.iter().position(|e| e.id == id && !e.invalid))
        else {
            return Walked::Keep;
        };
        // Its invalid word set as its removal begins (0x007A0AA6, effect_access.md): in its
        // REMOVE_EFFECT it reads invalid, and GetHasEffects passes over it.
        let Some(o) = self.world.get_mut(holder) else {
            return Walked::Keep;
        };
        o.effects.list[at].invalid = true;
        let mut e = o.effects.list[at].clone();
        let place_of = super::manager::place_of;
        // RemoveEffect (0x007A08E0, at 0x007A0950-0x007A096C): a type with a handler in the manager's table (1, 2, 4 to 11) is
        // removed by that handler alone and raises nothing (the stubs of 1 and 6 answer 1; 2, 4, 5 and 8 stop the visual,
        // 0x007A0150; 5 also asks its area of effect to end, below; 9 to 11 recompute the movement rate or the alpha without
        // the effect, 0x007A0690, 0x0079FA30, whose holder slots are the host's here). The death effect's handler
        // (0x007A1410) raises REMOVE_EFFECT itself, first. Any other type, type 3 included, has the event raised
        // (RaiseRemoveEffect 0x007A0840, at 0x007A0975).
        self.raise_remove_effect(holder, &e, events);
        // The holder's slot 0x74 after the event (0x007A0983), for a type with no handler whatever the events byte:
        // `SEffectsHolder_OnSyncEffectRemoved` (0x006B9330) on a creature.
        if !has_handler(e.kind) {
            super::animation::s_effects_holder_on_sync_effect_removed(self.world, self.data, holder, &mut e);
            // The flags the slot cleared are the listed effect's (the engine set's +0xC).
            if let Some(p) = place_of(self.world, holder, id, at)
                && let Some(o) = self.world.get_mut(holder)
            {
                o.effects.list[p].marks.clone_from(&e.marks);
            }
        }
        self.world.remove_native_numbers(holder, &e);
        // The remove handlers of types 2, 4, 5 and 8 stop the visual made (`RemoveVisualEffect` 0x007A0150, [`VISUAL_REMOVE_HANDLER_TYPES`]);
        // `RaiseRemoveEffect` stopped that of a type without a handler and of the death (0x007A08C0), above.
        if VISUAL_REMOVE_HANDLER_TYPES.contains(&e.kind) {
            remove_visual_effect(self.world, holder, id);
        }
        crate::game::creature_update::mark_effects_dirty(self.world, holder); // the holder's slot 0x34 (0x0069EB30), CALL 0x007A0ABE
        self.world.effect_poses.push((holder, id, false));
        // The upkeep sum over the list without the ended effect, which is still listed (0x007A09B2: its id left out).
        if e.kind == TYPE_UPKEEP {
            self.upkeep_sum_without(holder, id);
        }
        remove_effect_tail(self.world, holder, &e);
        // The death effect's remove handler (0x007A1410, table entry 7) walks the three matchers (duration type 5, type 4,
        // not invalid) with the apply 0x007A0E30 as callback: each innate visual effect applied again, its start
        // (0x007A00A0, since +0x74 is -1) making a new visual. The removal 0x007A0A90 marked the death effect invalid
        // first (above), so the "dead" refusal 0x0079F4A0 does not hold. The handler raises REMOVE_EFFECT first, then
        // restarts the visuals. The apply 0x007A0E30 of each starts it (0x007A00A0 makes the visual, its handle at +0x74): here that is `start_visual` and a new `applied_visuals` entry for the host.
        if e.kind == TYPE_DEATH {
            self.restart_innate_visuals(holder, events);
        }
        // EFFECT_TYPE_AOE's remove handler (0x007A0520, from the manager's table at 0x007A1840; DAOLib
        // dev/script_commands/aoe.md) asks the area of effect its apply made, the effect's object 0, to be destroyed.
        if e.kind == TYPE_AOE {
            self.remove_area_of_effect(&mut e);
            // Its object 0 put back to -1 on the listed effect (0x007A0588).
            if let Some(p) = place_of(self.world, holder, id, at)
                && let Some(o) = self.world.get_mut(holder)
            {
                o.effects.list[p].objects.clone_from(&e.objects);
            }
        }
        // 0x007A0AC1: the holder's immediate byte (+5) set, the answer is 1 and the caller's walk drops the effect.
        if self.world.effect_events.keeping.contains(&holder) {
            Walked::Drop
        } else {
            Walked::Keep
        }
    }

    /// `EffectsManager::RaiseRemoveEffect` (0x007A0840): the event raised for a type the manager has no handler for (the death
    /// effect's own handler, 0x007A1410, raises it as well): REMOVE_EFFECT run unless the holder's events byte is off (+4,
    /// 0x007A0874), then, events or not, the effect's visual stopped (`RemoveVisualEffect` 0x007A0150, CALL at 0x007A08C0).
    pub(super) fn raise_remove_effect(&mut self, holder: u32, e: &EffectData, events: bool) {
        // RemoveEffect's dispatch (0x007A0950): a type with a handler other than the death effect's does not come here.
        if has_handler(e.kind) && e.kind != TYPE_DEATH {
            return;
        }
        if events {
            self.world.effect_events.removing.push((holder, e.id));
            self.raise_effect_event(EVENT_REMOVE, holder, e);
            self.world.effect_events.removing.retain(|&r| r != (holder, e.id));
        }
        remove_visual_effect(self.world, holder, e.id); // CALL 0x007A0150
    }

    /// The death effect's removal putting a creature's crust back (`EffectsManager::RemoveDeathEffectHandler` 0x007A1410, after
    /// its REMOVE_EFFECT, [`Self::raise_remove_effect`]): each valid innate visual effect applied again, by its walk over the
    /// effects of duration type 5 and type 4 that are not invalid (the matchers pushed at 0x007A1460..0x007A14BC), with the
    /// apply 0x007A0E30 as the callback (PUSH at 0x007A14C1; [`apply_listed_effect`]: a visual stopped by the death's apply is
    /// made again, 0x007A00A0). The apply reads the holder's events byte (`events`, +4) as any apply does: a quiet removal's
    /// (0x007A16F0) leaves it off for the walk too.
    pub(super) fn restart_innate_visuals(&mut self, holder: u32, events: bool) {
        let filter = EffectFilter::default()
            .require(Test::DurationType(DURATION_INNATE))
            .require(Test::Type(TYPE_VISUAL_EFFECT))
            .require(Test::Invalid(false));
        self.for_each_matching_effect(holder, &filter, super::manager::Callback::Apply, events);
    }

    /// The apply's sync rules (`crate::game::sync::refusal`, 0x007A0E30 at 0x007A0F21..0x007A10FA), before the APPLY_EFFECT:
    /// a refused sync effect is made invalid, not kept and raises nothing, and its creator's effects of its ability by it
    /// are removed (0x007A0C90; a victim's GRABBED refused ends the grabber's GRABBING, and with it the grab).
    fn sync_refused(&mut self, holder: u32, e: &EffectData) -> bool {
        let Some(data) = self.data else { return false };
        let Some((why, outranked)) = crate::game::sync::refusal(self.world, data, holder, e) else {
            return false;
        };
        self.log.push(format!(
            "effect {} of ability {} on {holder} refused: {why}",
            e.kind, e.ability
        ));
        // The two refusals end the same pair of effects from different ends (0x007A0E30): an effect outranked by the
        // holder's top has its creator's effects of its ability and creator removed (0x007A0FD1: the object of +0x40); one
        // whose partner stands too far has the partner's (0x007A1096: the object of `SyncPartner`).
        let (creator, ability) = (e.creator, e.ability);
        let ends = if outranked {
            creator
        } else {
            crate::game::sync::partner(holder, e)
        };
        self.remove_effects_where(ends, |x| x.ability == ability && x.creator == creator);
        true
    }

    /// Takes off an object's effects a test picks, each with its REMOVE_EFFECT: never one the
    /// removals by filter leave be (`remove_matching_effects`: not one ended already, nor an equipped, innate or death effect).
    pub(super) fn remove_effects_where(&mut self, holder: u32, pick: impl Fn(&EffectData) -> bool) {
        let pick = |e: &EffectData| pick(e);
        let filter = EffectFilter::default()
            .require(Test::Invalid(false))
            .require(Test::When(&pick));
        self.remove_matching_effects(holder, filter, false);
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
        apply_all_effects(self, item, false);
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

    /// Runs an APPLY_EFFECT or REMOVE_EFFECT event at once on an object's own script, the effect
    /// as its effect 0, and says whether the effect still holds after (TRUE unless the script
    /// called `SetIsCurrentEffectValid(FALSE)`). A failing script is logged, not passed on: the
    /// script that applied or removed the effect goes on. Too deep, the event is dropped and the
    /// effect does not hold.
    pub(super) fn raise_effect_event(&mut self, kind: i32, object: u32, effect: &EffectData) -> bool {
        if self.world.effect_events.depth >= DEPTH {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind} raised {DEPTH} deep, not run",
                effect.id, effect.kind
            ));
            return false;
        }
        let mut event = EventData::new(kind);
        // The exe's APPLY_EFFECT and REMOVE_EFFECT (0x0079FE90, 0x007A0840) are made by the CScriptEvent
        // constructor (0x0069BAC0), whose creator and target are OBJECT_INVALID: the effect's creator is
        // not copied (a script reads it with GetEffectCreator). The runner, slot 0x28 of the holder (the object's
        // +0x70: 0x0069A130, a thunk to CCObject::RunEventScript 0x00698960), ends in 0x006985F0, which sets an
        // OBJECT_INVALID target to the object before the script runs (events.md), as `deliver` does.
        event.creator = OBJECT_INVALID;
        event.target = OBJECT_INVALID;
        event.effects = vec![effect.clone()];
        let previous = self.world.effect_events.valid.replace(true);
        self.world.effect_events.depth += 1;
        let result = self.run_on_object(object, event);
        self.world.effect_events.depth -= 1;
        let valid = std::mem::replace(&mut self.world.effect_events.valid, previous).unwrap_or(true);
        if let Err(error) = result {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind}: {error}",
                effect.id, effect.kind
            ));
        }
        valid
    }

    /// The running object's current effect, as `ScriptCommand::GETCURRENTEFFECT` (0x006604D0) and
    /// `SETISCURRENTEFFECTVALID` (0x00660580) find it: the caller's own current event (`GetGameObjectById` 0x005D5840 on
    /// the command's +8; a `CCObject`'s +0x2A8, an area's +0x3C4, the module's +0x390; none for the party, a world map or a
    /// pin, `ObjectType::has_script_state`), where it is an APPLY_EFFECT (0x21) or REMOVE_EFFECT (0x22) one (0x00660545), its
    /// effect 0 (`CScriptEvent::GetIntegerAt(0)` 0x0069BDB0 on the event's effect list +0x4C, null for an empty one).
    pub(super) fn current_effect(&self, caller: u32) -> Option<&EffectData> {
        self.world
            .get(caller)
            .filter(|o| o.kind.has_script_state())
            .and_then(|o| o.current_event.as_ref())
            .filter(|e| e.kind == EVENT_APPLY || e.kind == EVENT_REMOVE)
            .and_then(|e| e.effects.first())
    }

    /// A modify property effect's changes made to (or, `sign` -1, taken from) a creature's
    /// property modifiers, as the exe's ApplyEffectModifyProperty does: the first pair always,
    /// the second and third while their property is not 0; -1000 for all six attributes. The
    /// totals follow, worked out on each read (properties.rs). Each add is `CCCreatureStats::AddModifier` (0x0071B2D0)
    /// with its flag 1 (`PUSH 0x1` at 0x0066B4F0 and before every other call in `ApplyOrRemoveEffectModifyProperty`
    /// 0x0066B3C0), so a health modifier that takes the creature to 0 applies its death effect as a script's write does.
    pub(super) fn modify_properties(&mut self, object: u32, e: &EffectData, sign: f32) {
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
    pub(super) fn effects_on(&self, object: u32, kind: i32, ability: i32, creator: u32) -> Vec<EffectData> {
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

/// `SEffectsHolder::RemoveEffectById` (0x007A1740): `RemoveMatchingEffects` with `IdIs(id)` and includeProtected false (the
/// `PUSH 0x0` at 0x007A179C before the CALL at 0x007A17AD), so the matchers that spare the protected durations are added
/// (`EffectsHolder::RemoveMatchingEffects` 0x007A0C90): an effect of that id that is equipped, innate or the death's
/// (durations 4, 5 and 6) stays, and so does the holder; any other is ended by the walk's `EndEffect` (0x007A0A90), which passes
/// over one already invalid (its REMOVE_EFFECT and native handler not run a second time).
pub(crate) fn remove_effect_by_id(f: &mut Functions<'_>, holder: u32, id: i32) {
    f.remove_matching_effects(holder, EffectFilter::default().require(Test::Id(id)), false);
}

#[cfg(test)]
mod tests {
    use crate::game::effects::{DURATION_DEATH, DURATION_PERMANENT, TYPE_DEATH};
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::test_support::{creature, world};
    use crate::world::World;

    /// Fixture: a scripted effect type (above the native 0 to 11), with no handler and no row.
    const SCRIPTED: i32 = 10000;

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

    /// `ReadEffectRow` (0x00A650C0): the row's Priority (hash 0x76E5BBCB, CALL at 0x00A650F5) into +0x38, for a type of 12 and up.
    #[test]
    fn read_effect_row_0x00a650c0_reads_the_priority() {
        assert_eq!(read_row(1200).0, 1201);
    }

    /// The row's Animation (hash 0x43C8D895, CALL at 0x00A6510B) into +0x34.
    #[test]
    fn read_effect_row_0x00a650c0_reads_the_animation() {
        assert_eq!(read_row(1200).1, 1202);
    }

    /// The row's Flags (hash 0xD97C90C5, CALL at 0x00A65121) into +0x3C.
    #[test]
    fn read_effect_row_0x00a650c0_reads_the_flags() {
        assert_eq!(read_row(1200).2, 1203);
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

    /// The row is the effect's own type (+0x24, pushed at 0x00A650F2, 0x00A65108, 0x00A6511E): two types, two rows.
    #[test]
    fn read_effect_row_0x00a650c0_reads_the_effects_own_row() {
        assert_eq!(read_row(1200), (1201, 1202, 1203));
        assert_eq!(read_row(1500), (1501, 1502, 1503));
    }

    /// A world with two living creatures in its area.
    fn two() -> (World, u32, u32) {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        w.set_dead_for_test(a, false);
        w.set_dead_for_test(b, false);
        (w, a, b)
    }

    /// An effect of `kind` and `duration_type` made and added to `holder` (`SEffectsHolder::AddEffect` 0x007A1A20 to
    /// `EffectsManager::AddEffect` 0x007A1920); its id.
    fn add(w: &mut World, holder: u32, kind: i32, duration_type: i32) -> i32 {
        let mut f = Functions::new(w);
        let mut e = f.new_effect(kind, holder);
        e.duration_type = duration_type;
        let id = e.id;
        f.hold_effect(holder, e);
        id
    }

    /// `SEffectsHolder::AddEffect` (0x007A1A20) hands the holder (PUSH ECX at 0x007A1A2E) and its effect to the manager's
    /// AddEffect (0x007A1920): a valid effect is listed on that holder, held, and on no other.
    #[test]
    fn add_effect_lists_a_valid_effect_on_its_own_holder() {
        let (mut w, a, b) = two();
        let id = add(&mut w, a, SCRIPTED, DURATION_PERMANENT);
        let listed: Vec<(i32, bool)> = w.get(a).unwrap().effects.iter().map(|e| (e.id, e.invalid)).collect();
        assert_eq!(listed, [(id, false)]);
        assert!(w.get(b).unwrap().effects.is_empty());
    }

    /// The manager applies before it lists (0x007A1920 calls ApplyEffect 0x007A0E30, then adds): an effect the apply refuses
    /// (type 0, 0x007A0E58) is listed all the same, marked invalid.
    #[test]
    fn add_effect_lists_a_refused_effect_invalid() {
        let (mut w, a, _) = two();
        add(&mut w, a, 0, DURATION_PERMANENT);
        let listed: Vec<(i32, bool)> = w.get(a).unwrap().effects.iter().map(|e| (e.kind, e.invalid)).collect();
        assert_eq!(listed, [(0, true)]);
    }

    /// A death-duration effect (6) added while a valid one is held is listed invalid, not applied (0x007A1920); the first
    /// stays valid.
    #[test]
    fn add_effect_lists_a_second_death_duration_effect_invalid() {
        let (mut w, a, _) = two();
        add(&mut w, a, SCRIPTED, DURATION_DEATH);
        add(&mut w, a, SCRIPTED, DURATION_DEATH);
        let invalid: Vec<bool> = w.get(a).unwrap().effects.iter().map(|e| e.invalid).collect();
        assert_eq!(invalid, [false, true]);
    }

    /// Its caller `ApplyDeathEffect` (0x007A1A40) reaches the manager's whole apply through it: the death effect (type 7,
    /// duration type 6) is held valid and the creature is dying.
    #[test]
    fn add_effect_from_apply_death_effect_makes_the_creature_dying() {
        let (mut w, a, _) = two();
        Functions::new(&mut w).apply_death_effect(a);
        let o = w.get(a).unwrap();
        assert!(
            o.effects
                .iter()
                .any(|e| e.kind == TYPE_DEATH && e.duration_type == DURATION_DEATH && !e.invalid)
        );
        assert!(w.dying.iter().any(|d| d.creature == a));
    }

    /// `RemoveEffectById` (0x007A1740) of `id` on `holder`: the log of the removal.
    fn remove_by_id(w: &mut World, holder: u32, id: i32) -> Vec<String> {
        let mut f = Functions::new(w);
        super::remove_effect_by_id(&mut f, holder, id);
        f.log
    }

    /// The listed effects: (id, invalid).
    fn listed(w: &World, holder: u32) -> Vec<(i32, bool)> {
        w.get(holder)
            .unwrap()
            .effects
            .iter()
            .map(|e| (e.id, e.invalid))
            .collect()
    }

    /// `EffectsManager::ApplyEffect` (0x007A0E30) asks the holder's slot 27 (+0x6C: `CCObject::IsActive` 0x00699FA0 for an
    /// object, the active byte +0x2C5 set and no deactivation pending +0x421) before a type's handler and, where it answers
    /// no, runs nothing and answers 0: an engine-type effect applied to an inactive holder is listed, valid, and does nothing
    /// until the holder's effects are applied again (`ApplyAllEffects` 0x007A17D0, as its activation's `ResumeEffects` does).
    #[test]
    fn apply_effect_0x007a0e30_an_engine_type_on_an_inactive_holder_does_nothing_until_its_effects_are_applied_again() {
        const ALPHA: i32 = 10;
        const HALF: f32 = 0.5;
        let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
        let (mut w, a, _) = two();
        let fade = w.get(a).unwrap().fade_scale;
        w.get_mut(a).unwrap().active = false;
        let mut f = Functions::new(&mut w);
        let mut e = f.new_effect(ALPHA, a);
        e.duration_type = DURATION_PERMANENT;
        e.engine.floats = vec![0.0, HALF];
        let id = e.id;
        f.hold_effect(a, e);
        assert_eq!(listed(&w, a), [(id, false)], "listed and valid");
        assert!(near(w.get(a).unwrap().fade_scale, fade), "its handler did not run");
        // Made active again, its effects applied again: the handler runs.
        w.get_mut(a).unwrap().active = true;
        super::apply_all_effects(&mut Functions::new(&mut w), a, false);
        assert!(near(w.get(a).unwrap().fade_scale, fade * HALF));
        assert_eq!(listed(&w, a), [(id, false)]);
    }

    /// `IdIs` (0x006517B0) with `EndEffect` (0x007A0A90): a timed effect of the id is ended, listed invalid until the holder's
    /// update.
    #[test]
    fn remove_effect_by_id_0x007a1740_ends_an_effect_of_the_id() {
        let (mut w, a, _) = two();
        let id = add(&mut w, a, SCRIPTED, crate::game::effects::DURATION_TEMPORARY);
        remove_by_id(&mut w, a, id);
        assert_eq!(listed(&w, a), [(id, true)]);
    }

    /// One matcher, the id: the holder's other effects stay listed and valid.
    #[test]
    fn remove_effect_by_id_0x007a1740_leaves_the_other_effects() {
        let (mut w, a, _) = two();
        let gone = add(&mut w, a, SCRIPTED, DURATION_PERMANENT);
        let kept = add(&mut w, a, SCRIPTED, DURATION_PERMANENT);
        remove_by_id(&mut w, a, gone);
        assert_eq!(listed(&w, a), [(gone, true), (kept, false)]);
    }

    /// The walk's `EndEffect` with the holder's events on raises REMOVE_EFFECT (34): seen here by its refusal at the raise's
    /// depth limit, which logs the event it did not run.
    #[test]
    fn remove_effect_by_id_0x007a1740_raises_remove_effect() {
        let (mut w, a, _) = two();
        let id = add(&mut w, a, SCRIPTED, DURATION_PERMANENT);
        w.effect_events.depth = super::DEPTH;
        let log = remove_by_id(&mut w, a, id);
        let raised = format!("event {} raised", super::EVENT_REMOVE);
        assert!(log.iter().any(|l| l.contains(&raised)), "{log:?}");
    }

    /// `EndEffect` passes over an effect already invalid (0x007A0A90): no REMOVE_EFFECT again, and it stays listed.
    #[test]
    fn remove_effect_by_id_0x007a1740_passes_over_an_invalid_effect() {
        let (mut w, a, _) = two();
        let id = add(&mut w, a, SCRIPTED, DURATION_PERMANENT);
        w.get_mut(a).unwrap().effects[0].invalid = true;
        w.effect_events.depth = super::DEPTH;
        let log = remove_by_id(&mut w, a, id);
        assert!(log.is_empty(), "{log:?}");
        assert_eq!(listed(&w, a), [(id, true)]);
    }

    /// An id the holder holds no effect of: nothing matched, nothing changed.
    #[test]
    fn remove_effect_by_id_0x007a1740_changes_nothing_for_an_id_not_held() {
        let (mut w, a, b) = two();
        let id = add(&mut w, a, SCRIPTED, DURATION_PERMANENT);
        let other = add(&mut w, b, SCRIPTED, DURATION_PERMANENT);
        assert!(remove_by_id(&mut w, a, other).is_empty());
        assert_eq!(listed(&w, a), [(id, false)]);
        assert_eq!(listed(&w, b), [(other, false)]);
    }
}
