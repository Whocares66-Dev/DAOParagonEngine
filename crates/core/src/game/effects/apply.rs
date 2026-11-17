//! What sits beside an effect's life and has not yet a module of its own: the visual an effect shows (made, stopped,
//! chosen for the holder's remote material), a holder's effects applied again or removed as a whole (a holder made
//! active, shown, placed or suspended), the making of a new effect, an item's visual effects and a modify-property
//! effect's changes. An effect's apply, end and removal are [`super::life`].

use super::manager::{EffectFilter, Test};
use super::shimmer::{self, TYPE_INTERACTIVE_MARKER};
use super::{
    DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, EffectData, LAST_NATIVE, TABLE_EFFECTS, TYPE_VISUAL_EFFECT,
    VALUE_MODIFIER, put,
};
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::effects_holder::HolderEffects;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
pub(crate) const ALL_ATTRIBUTES: i32 = -1000;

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
/// and 8, and from `RaiseRemoveEffect` 0x007A0840 for the death and the types with no handler).
pub(crate) fn had_picture(e: &EffectData) -> bool {
    visual_started(e)
}

/// The types whose remove handler is `RemoveVisualEffect` (0x007A0150), in the manager's table (`InitHandlerTables` 0x007A1820): 2
/// and the visual effect, 4.
pub(super) const VISUAL_HANDLER_TYPES: [i32; 2] = [TYPE_INTERACTIVE_MARKER, TYPE_VISUAL_EFFECT];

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

    /// `EffectsManager::StartEffectVisual` (0x0079FC10) on `holder`'s effect: `ShouldStartEffectVisual` (CALL 0x0079FC5D) is asked
    /// of the holder's model level (`GetModelLodLevel` 0x00695DE0, the holder's slot 0x64), and its refusal (an INSTANT effect
    /// above level 2) writes engine int 2 as 0 like a row of 0 or less or an invalid effect ([`EffectData::start_effect_visual`]).
    /// The row answered is the one the host makes the picture of.
    pub(crate) fn start_effect_visual(&mut self, holder: u32, e: &mut EffectData) -> Option<i32> {
        let level = self.world.get_model_lod_level(holder);
        e.start_effect_visual(!super::should_start_effect_visual(e.duration_type, level))
    }

    /// The death effect's removal putting a creature's crust back (`EffectsManager::RemoveDeathEffectHandler` 0x007A1410, after
    /// its REMOVE_EFFECT, `Functions::raise_remove_effect`): each valid innate visual effect applied again, by its walk over the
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
    use crate::game::effects::DURATION_PERMANENT;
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

    /// The manager applies before it lists (0x007A1920 calls ApplyEffect 0x007A0E30, then adds): an effect the apply refuses
    /// (type 0, 0x007A0E58) is listed all the same, marked invalid.
    #[test]
    fn add_effect_lists_a_refused_effect_invalid() {
        let (mut w, a, _) = two();
        add(&mut w, a, 0, DURATION_PERMANENT);
        let listed: Vec<(i32, bool)> = w.get(a).unwrap().effects.iter().map(|e| (e.kind, e.invalid)).collect();
        assert_eq!(listed, [(0, true)]);
    }

    /// `RemoveEffectById` (0x007A1740) of `id` on `holder`: the log of the removal.
    fn remove_by_id(w: &mut World, holder: u32, id: i32) -> Vec<String> {
        let mut f = Functions::new(w);
        crate::game::effects::life::remove_effect_by_id(&mut f, holder, id);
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
        w.effect_events.depth = crate::game::effects::life::DEPTH;
        let log = remove_by_id(&mut w, a, id);
        let raised = format!("event {} raised", crate::game::effects::life::EVENT_REMOVE);
        assert!(log.iter().any(|l| l.contains(&raised)), "{log:?}");
    }

    /// `EndEffect` passes over an effect already invalid (0x007A0A90): no REMOVE_EFFECT again, and it stays listed.
    #[test]
    fn remove_effect_by_id_0x007a1740_passes_over_an_invalid_effect() {
        let (mut w, a, _) = two();
        let id = add(&mut w, a, SCRIPTED, DURATION_PERMANENT);
        w.get_mut(a).unwrap().effects[0].invalid = true;
        w.effect_events.depth = crate::game::effects::life::DEPTH;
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
