//! An item's property visuals (#353): the visual effect an `itemprps` row's `VFX` puts on the item that has the property (the
//! glow of a weapon or armour), as `CCItem` keeps and drives them. Read in the GOG exe (CCItem::ApplyProperty 0x00759190,
//! `ApplyPropertyVfx` 0x00758FD0, `ApplyLastOnHitPropertyVfx` 0x00759880, `RemovePropertyVfx` 0x007579F0, `RemovePropertyEffects`
//! 0x00757CF0, `RemoveCreatedEffects` 0x00757B90, `SetPropertyVfxId` 0x007536C0, `IsCurrentVfxProperty` 0x00752D60,
//! `ForScript_RemoveItemProperty` 0x006B3540); the table's columns in DAOLib dev/gda_schema.csv (itemprps `IPType`, `VFX`;
//! bitm_base `SuppressPropertyVFX`).
//!
//! - **A passive property (IPType 1)** puts its `VFX` row, when it has one, on the item as a visual effect (type 4, duration type
//!   4, ability the property's id, creator the outer item) in the holder of the item whose list it is (a rune's own, for a rune
//!   of the outer item), and the effect's id is kept in that item's list at the property's index (0x00759190, at 0x007594EB).
//! - **An on-hit property (IPType 2)** has one shown at a time, by `ApplyPropertyVfx`: none where the outer item's wearer is
//!   missing, or a party member in stealth (the stealth visual takes the place: `ApplyHandItemStealth` takes this one off, and
//!   `ClearHandItemStealth` puts it back by `ApplyLastOnHitPropertyVfx`); none where the property is the one already shown;
//!   and where the base item suppresses them (`SuppressPropertyVFX`) or the power is below the shown one's, the property is
//!   given no visual (id -1). Otherwise, for a row with a `VFX`, the shown one is taken off and this one put on the outer item.
//!   `ApplyLastOnHitPropertyVfx` shows the LAST on-hit property of the list, then, if none, the first rune's that has one.
//! - The exe sets the holder's keep byte (+0x75) while it removes an item's own effects here, which leaves an ended effect on the
//!   list; Paragon's one model of an ended effect takes it off at once (effects/manager.rs). What the byte still decides is the
//!   picture's stop, at once with no cessation played (`RemoveVisualEffect` 0x007A0150): `RemovePropertyEffects` sets it.
//!
//! The item's virtual slot +0x64 that `ApplyProperty`, `ApplyProperties` and the removals end with is a bare `RET` for a `CCItem`
//! (its vftable 0x00B1C61C holds `Stub::NoOp`, 0x005BDCF0, at +0x64): nothing is left to do here.

use super::manager::{EffectFilter, Test};
use super::{DURATION_EQUIPPED, DURATION_PERMANENT, TYPE_VISUAL_EFFECT};

/// The `itemprps` id an item holds as its shown property visual when it has none (`CCItem::InitDefaults` 0x00752E90).
pub(crate) const NO_PROPERTY_VFX: i32 = 200_000;

/// itemprps: the type of a property (1 passive, 2 on hit) and its visual's row.
const IP_ON_HIT: i32 = 2;
const COLUMN_VFX: &str = "VFX";
/// bitm_base's `SuppressPropertyVFX` (0x6E6F65B3), the base item's.
const COLUMN_SUPPRESS: &str = "SuppressPropertyVFX";

/// `CCItem::SetPropertyVfxId` (0x007536C0): the id of a property's visual effect at its index; an index past the list
/// writes the exe's shared default and changes nothing.
pub(crate) fn set_property_vfx_id(world: &mut crate::world::World, item: u32, index: usize, id: i32) {
    let Some(i) = crate::game::items::inventory::item_mut(world, item) else {
        return;
    };
    let n = i.props.properties.len();
    if i.property_vfx.effects.len() < n {
        i.property_vfx.effects.resize(n, -1);
    }
    if let Some(slot) = i.property_vfx.effects.get_mut(index) {
        *slot = id;
    }
}

/// The id of the visual effect kept for the property at an index (-1 for none).
pub(crate) fn property_vfx_id(world: &crate::world::World, item: u32, index: usize) -> i32 {
    crate::game::items::inventory::item(world, item)
        .and_then(|i| i.property_vfx.effects.get(index).copied())
        .unwrap_or(-1)
}

/// `CCItem::IsCurrentVfxProperty` (0x00752D60).
pub(crate) fn is_current_vfx_property(world: &crate::world::World, item: u32, property: i32) -> bool {
    crate::game::items::inventory::item(world, item).is_some_and(|i| i.property_vfx.current == property)
}

/// A visual effect (type 4, duration type 4) of a row, by a property, put in a holder: `CGameEffect(4)`, its integer 0 the
/// row, its ability the property, its creator the outer item (0x00759135 `SetCreatorFromObjectId`), `AddEffect`. The
/// effect's id.
fn add_property_vfx_effect(game: &mut crate::game::Game<'_>, holder: u32, outer: u32, row: i32, property: i32) -> i32 {
    // 0x007594F0 `SetCreatorFromObjectId` (0x0079F410; the call at 0x0075954F): an area of effect stands for its own creator (never an item).
    let mut e = crate::game::effects::record::new_effect(
        game.world,
        game.tables,
        TYPE_VISUAL_EFFECT,
        crate::game::effects::creator_of(game.world, outer),
    );
    e.duration_type = DURATION_EQUIPPED;
    e.script.ints = vec![row];
    e.ability = property;
    let id = e.id;
    crate::game::effects::life::hold_effect(game, holder, e);
    id
}

/// The passive property's visual (`ApplyProperty` 0x00759190 at 0x007594EB): its row's `VFX`, when it has one, put on the
/// item whose list it is, and its id kept at the index (-1 where there is none: the exe stores it either way).
pub(crate) fn apply_passive_property_vfx(
    game: &mut crate::game::Game<'_>,
    item: u32,
    outer: u32,
    index: usize,
    property: i32,
) {
    let row = crate::game::items::item_props::property_int(game.tables, property, COLUMN_VFX);
    let id = if row != 0 {
        add_property_vfx_effect(game, item, outer, row, property)
    } else {
        -1
    };
    set_property_vfx_id(game.world, item, index, id);
}

/// `CCItem::ApplyPropertyVfx` (0x00758FD0): `item` is the item whose list the property is in, `outer` the item that
/// is worn (the same, but for a rune), whose wearer decides and whose holder gets the effect.
pub(crate) fn apply_property_vfx(
    game: &mut crate::game::Game<'_>,
    item: u32,
    outer: u32,
    index: usize,
    property: i32,
    power: i32,
) {
    // The wearer, found by the outer item's +0x4A8; a party member in stealth shows the stealth visual instead (the
    // stealth flag +0x7F0 and `InPartyByte` 0x0069F140).
    let Some(wearer) = crate::game::items::item_props::wearer(game.world, outer) else {
        return;
    };
    let stealthed = game
        .world
        .get(wearer)
        .is_some_and(|o| o.state.get("stealth").copied().unwrap_or(0) != 0);
    if stealthed && crate::game::creature_update::party_byte(game.world, wearer) {
        return;
    }
    let Some(o) = crate::game::items::inventory::item(game.world, outer) else {
        return;
    };
    if property == o.property_vfx.current {
        return;
    }
    let (base, shown_power) = (o.base_item, o.property_vfx.power);
    let suppressed = game
        .tables
        .and_then(|d| d.m2da_int(crate::game::items::BITM_BASE, COLUMN_SUPPRESS, base, ""))
        .unwrap_or(0)
        != 0;
    if power < shown_power || suppressed {
        set_property_vfx_id(game.world, item, index, -1);
        return;
    }
    let row = crate::game::items::item_props::property_int(game.tables, property, COLUMN_VFX);
    if row == 0 {
        return;
    }
    remove_property_vfx(game, item, outer);
    let id = add_property_vfx_effect(game, outer, outer, row, property);
    if let Some(o) = crate::game::items::inventory::item_mut(game.world, outer) {
        o.property_vfx.current = property;
        o.property_vfx.power = power;
    }
    set_property_vfx_id(game.world, item, index, id);
}

/// `CCItem::ApplyLastOnHitPropertyVfx` (0x00759880): shows the last IPType-2 property of the item's list, and failing
/// that the first of its runes' lists that has one. Whether one was shown.
pub(crate) fn apply_last_on_hit_property_vfx(game: &mut crate::game::Game<'_>, item: u32, outer: u32) -> bool {
    let list = crate::game::items::item_props::item_properties(game.world, item);
    for (index, (property, power)) in list.iter().enumerate().rev() {
        if crate::game::items::item_props::property_int(game.tables, *property, "IPType") == IP_ON_HIT {
            apply_property_vfx(game, item, outer, index, *property, *power);
            return true;
        }
    }
    for rune in crate::game::items::item_props::runes_of(game.world, item) {
        if crate::game::items::inventory::item(game.world, rune).is_some()
            && apply_last_on_hit_property_vfx(game, rune, outer)
        {
            return true;
        }
    }
    false
}

/// `CCItem::RemovePropertyVfx` (0x007579F0): the shown property's effect off the outer item (the effects of its creator, of
/// duration type 4 and the property's ability, the protected ones too), its id forgotten where `item`'s list has the
/// property, and nothing shown.
pub(crate) fn remove_property_vfx(game: &mut crate::game::Game<'_>, item: u32, outer: u32) {
    let Some(shown) = crate::game::items::inventory::item(game.world, outer).map(|i| i.property_vfx.current) else {
        return;
    };
    if shown == NO_PROPERTY_VFX {
        return;
    }
    let mine = move |e: &super::EffectData| e.creator == outer && e.ability == shown;
    let filter = EffectFilter::default()
        .require(Test::DurationType(DURATION_EQUIPPED))
        .require(Test::When(&mine));
    crate::game::effects::life::remove_matching_effects(game, outer, filter, true);
    // The index is looked up with `item`'s own shown property (this+0x6D8), as the exe does: a rune's is its own.
    let own = crate::game::items::inventory::item(game.world, item).map_or(NO_PROPERTY_VFX, |i| i.property_vfx.current);
    if let Some(at) = crate::game::items::item_props::item_properties(game.world, item)
        .iter()
        .position(|p| p.0 == own)
    {
        set_property_vfx_id(game.world, item, at, -1);
    }
    if let Some(o) = crate::game::items::inventory::item_mut(game.world, outer) {
        o.property_vfx.current = NO_PROPERTY_VFX;
        o.property_vfx.power = 0;
    }
}

/// `CCItem::RemovePropertyEffects` (0x00757CF0): the effect kept for the property at an index (+0x6BC) off the creature
/// (`RemoveMatchingEffects` by `IdIs`, the protected ones too, 0x00757D81) and its id forgotten (-1, 0x00757DAE); then
/// the property's visual (+0x6CC) off the item's own holder with its keep byte (+0x75) on, so the visual goes at once
/// (0x00757E04..0x00757E0D), its id forgotten (0x00757E3B); and the shown property (+0x6D8) let go where it is this one
/// (0x00757E6E). The item's slot +0x64 after (0x00757E8D) is `Stub::NoOp` for a `CCItem`.
pub(crate) fn remove_property_effects(game: &mut crate::game::Game<'_>, item: u32, creature: u32, index: usize) {
    let effect = crate::game::items::inventory::item(game.world, item)
        .and_then(|i| i.props.property_effects.get(index).copied())
        .unwrap_or(-1);
    let filter = EffectFilter::default().require(Test::Id(effect));
    crate::game::effects::life::remove_matching_effects(game, creature, filter, true);
    if let Some(slot) =
        crate::game::items::inventory::item_mut(game.world, item).and_then(|i| i.props.property_effects.get_mut(index))
    {
        *slot = -1;
    }
    let id = property_vfx_id(game.world, item, index);
    crate::game::effects::suspend::keeping(game, item, |f| {
        let filter = EffectFilter::default().require(Test::Id(id));
        crate::game::effects::life::remove_matching_effects(&mut f.game, item, filter, true);
    });
    set_property_vfx_id(game.world, item, index, -1);
    let property = crate::game::items::item_props::item_properties(game.world, item)
        .get(index)
        .map(|p| p.0);
    if let (Some(property), Some(i)) = (property, crate::game::items::inventory::item_mut(game.world, item))
        && property == i.property_vfx.current
    {
        i.property_vfx.current = NO_PROPERTY_VFX;
        i.property_vfx.power = 0;
    }
}

/// `CCItem::RemoveCreatedEffects` (0x00757B90)'s part for the item's own holder, run when it is taken off: the effects its
/// creator made there (duration type 4: its own visuals, the stealth and ghost ones too) come off, the shown property is
/// let go, and the ids of its properties' visuals are forgotten (`ClearPropertyEffectIds` 0x00753BE0).
pub(crate) fn remove_created_item_vfx(game: &mut crate::game::Game<'_>, item: u32, creator: u32) {
    let made = move |e: &super::EffectData| e.creator == creator;
    let filter = EffectFilter::default()
        .require(Test::DurationType(DURATION_EQUIPPED))
        .require(Test::When(&made));
    crate::game::effects::life::remove_matching_effects(game, item, filter, true);
    remove_property_vfx(game, item, item);
    if let Some(i) = crate::game::items::inventory::item_mut(game.world, item) {
        i.property_vfx.effects.iter_mut().for_each(|e| *e = -1);
    }
}

/// The item visual effects a script adds and removes by its own commands.
/// AddItemVisualEffect (0x0065D4A0, DAOLib dev/script_commands/effect_access.md, read 2026-10-29 by lib-agent-2): a
/// permanent visual effect of the row, the item its own creator; on an equipped item applied at once through its
/// holder (0x007A1A20; the exe's test is the item's owner +0x4A8, set when equipped), else only stored in the item's
/// effect record (+0x158, 0x00A64900 at 0x0065D59B), not run: the record is the object's ordinary one (`effects`),
/// which the on-equip resumes ([`Self::replay_item_effects`]). Not an item: nothing. The row is not checked.
pub(crate) fn add_item_visual_effect(game: &mut crate::game::Game<'_>, item: u32, vfx: i32) {
    let Some(owner) = game.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner) else {
        return;
    };
    let mut e = crate::game::effects::record::new_effect(game.world, game.tables, TYPE_VISUAL_EFFECT, item);
    e.duration_type = DURATION_PERMANENT;
    e.script.ints = vec![vfx];
    // ADDITEMVFX (0x0065D4A0) makes a type-4 effect of duration type 3 and tests the item's +0x4A8, its owner
    // (the CCItem virtual 0x00753E70 answers it): its only stores are the on-equip's creature id (0x006C17B0) and -1
    // from the on-unequip (0x006C1A28) and the item's set-up (0x00752F5C, 0x00758B7F). The on-equip and on-unequip
    // run for the active set alone, so an item stored in another weapon set has -1 and its effect is pending.
    let equipped = game
        .world
        .get(owner)
        .is_some_and(|o| o.equipped.values().any(|&x| x == item));
    if equipped {
        crate::game::effects::life::hold_effect(game, item, e);
    } else if let Some(o) = game.world.get_mut(item) {
        o.effects.list.push(e);
    }
}

/// RemoveItemVisualEffect (0x006747F0) by an effect's id (not a row: the ids
/// GetItemVisualEffectsIDs gives), or RemoveAllItemVisualEffects (0x006748E0) with none: the
/// item's visual effects of duration 1 to 3, each with its REMOVE_EFFECT; both call `EffectsHolder::RemoveMatchingEffects` on the item's holder
/// (+0x70, 0x0067490D and 0x00674949) with `TypeIs` 4 (and `IdIs` for one id), the keep byte +0x75 set round it, over the
/// item's one list (+0x158, made in `CCObject::CCObject`), so an effect stored while unequipped goes too. Not an item: nothing.
pub(crate) fn remove_item_visual_effects(game: &mut crate::game::Game<'_>, item: u32, id: Option<i32>) {
    if game.world.get(item).is_some_and(|o| o.item.is_some()) {
        crate::game::effects::suspend::keeping(game, item, |f| {
            crate::game::effects::life::remove_effects_where(&mut f.game, item, |e| {
                e.kind == TYPE_VISUAL_EFFECT && id.is_none_or(|id| e.id == id)
            });
        });
    }
}
