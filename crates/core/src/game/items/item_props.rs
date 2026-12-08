//! An item's own properties (the `.uti`'s PropertiesList; AddItemProperty), as the engine keeps and applies them:
//! DAOLib dev/ITEMS.md "An item's own properties" (lib-agent-2, 2026-10-21, read in the GOG exe; C = read there).
//!
//! An item holds parallel lists: the property ids (rows of `itemprps`, table 107), their powers, and the ids of the
//! effects each put on the wearer (item +0x680, +0x69C, and the saved PropertyEffects).
//! - Equip (the item-equipped handler 0x006C16E0 calls 0x00759A40 at 0x006C17ED, after the base stats): each IPType-1
//!   property becomes an effect on the wearer (0x00759190): type `itemprps.Effect` (1012, modify property, for
//!   attributes, resistances, armour), ints `Int0` and `Int1`, floats `Float0` and `Float1` with the one that
//!   `ScalingVector` names times the entry's power; the creator is the item and the duration type 4. The scripts'
//!   APPLY_EFFECT (`ApplyEffectModifyProperty`) adds it to the creature property's modifier. No material or level
//!   scales it. IPType 3 (restrictions) and 4 (flags) make no effect. C.
//! - Unequip (0x006C19F0 calls 0x00757B90 at 0x006C1A3E): the effects the item created, duration type 4, come off the
//!   wearer. The filter, 0x00757B90 (read 2026-10-22): an effect query for creator (effect+0x40) = the item and
//!   duration type (effect+0x28) = 4, recursing for each rune in +0x4BC (the runes: runes.rs). C.
//! - `AddItemProperty` (303, 0x00665290) does nothing for an id or power not above 0; an id the item has keeps its old
//!   power; on a worn item the new property is applied at once (0x006AC9A0, 0x00759190). `RemoveItemProperty` (304,
//!   0x00665370) takes a worn item's effect off by its stored id (0x00757CF0). `GetItemPropertyPower` (784) sums the
//!   powers of the entries with the id; `GetItemProperties` (316, 0x00674260) lists the ids, without duplicates, no
//!   powers. With their bIncludeSubItems the runes' are added (0x007556D0 and 0x00674260 recurse), and the on-hit
//!   events recurse over the runes (0x00758180). C.
//! - On hit: the engine only raises EVENT_TYPE_ITEM_ONHIT (65) per landed blow and per IPType-2 property (0x00757FC0,
//!   queued by 0x00758180 from the impact 0x006A6080 and, for a shot, the projectile's 0x007E87C0): addressed to the
//!   item (receiver and sender), int 0 the id, int 1 the power, object 0 the creator, object 1 the item.
//!   rules_core.nss:241-283 (GM_COMBAT only) rolls `ProcChance` and `ItemProp_DoEffect` (sys_itemprops_h) does the
//!   rest: [`landed_blow`] is that. C. See [`item_on_hit`](crate::game::items::item_props::item_on_hit).
//! - A template's list goes through the appender of `AddItemProperty`, 0x00756800 (callers 0x00665357, 0x006AC9B8,
//!   0x007577A8 and 0x007577D3 inside the template load 0x007572D0, 0x007585D2 in the save load): a duplicate id is
//!   dropped (`ItemData::of`). C.
//!
//! The visual effect an IPType-1 or -2 row's `VFX` adds to the item is effects/property_vfx.rs's.
//!
//! Not done: how a loaded save restores worn items' effects (a save keeps the effects and their creators; the engine's
//! restore is still to be read in the exe).

use super::SLOT_CHEST;
use crate::game::Game;
use crate::game::combat::is_creature;
use crate::game::data_arrays::{Float, Int};
use crate::game::effects::life;
use crate::game::effects::property_vfx;
use crate::game::effects::record;
use crate::game::effects::{DURATION_EQUIPPED, EffectData};
use crate::game::items::inventory;
use crate::scripting::event_types::item_onhit;
use crate::tables::itemprps;
use crate::world::World;
use crate::world::game::Data;

/// `itemprps.IPType`: passive on the wearer, on hit.
pub(crate) const IP_PASSIVE: i32 = 1;
pub(crate) const IP_ON_HIT: i32 = 2;

/// `GetItemPropertyPower`: the sum of the powers of the entries with the id.
/// `GetItemPropertyPower` (0x007556D0): the sum of the powers of the entries with the id, and with `sub_items` the
/// runes' too, each rune's own runes included (the recursion always asks for them).
pub(crate) fn item_property_power(world: &World, item: u32, id: i32, sub_items: bool) -> i32 {
    let own: i32 = properties_iter(world, item)
        .filter(|&(p, _)| p == id)
        .map(|(_, power)| power)
        .sum();
    if !sub_items {
        return own;
    }
    runes_iter(world, item).fold(own, |sum, rune| {
        sum.saturating_add(item_property_power(world, rune, id, true))
    })
}

/// `GetItemProperties` (0x00674260, over `ForScript_GetItemProperties` 0x00756950): the ids without duplicates, with
/// `sub_items` the runes' too.
pub(crate) fn item_property_ids(world: &World, item: u32, sub_items: bool) -> Vec<i32> {
    fn collect(world: &World, item: u32, sub_items: bool, ids: &mut Vec<i32>) {
        for (id, _) in properties_iter(world, item) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if sub_items {
            for rune in runes_iter(world, item) {
                collect(world, rune, true, ids);
            }
        }
    }
    let mut ids = Vec::new();
    collect(world, item, sub_items, &mut ids);
    ids
}

/// The effect a passive property puts on its wearer (0x00759190): none for a row with no `Effect` (zero: any other
/// value, a negative one too, builds it, 0x007592C7) or one that is not IPType 1. Its creator is the outer item (the
/// one worn), its duration type 4; `ScalingVector` ("Float0" or "Float1") names the float the power multiplies, any
/// other leaves them as the table has them.
fn property_effect(world: &mut World, tables: &dyn Data, creator: u32, id: i32, power: i32) -> Option<EffectData> {
    let kind = itemprps::effect(tables, id);
    if itemprps::ip_type(tables, id) != IP_PASSIVE || kind == 0 {
        return None;
    }
    let scaling = itemprps::scaling_vector(tables, id);
    let mut floats = [itemprps::float0(tables, id), itemprps::float1(tables, id)];
    if scaling.eq_ignore_ascii_case("float0") {
        floats[0] *= power as f32;
    } else if scaling.eq_ignore_ascii_case("float1") {
        floats[1] *= power as f32;
    }
    let mut e = record::new_effect(world, Some(tables), kind, creator);
    e.duration_type = DURATION_EQUIPPED;
    let [float0, float1] = floats;
    e.script.set(PROPERTY_INT0, itemprps::int0(tables, id));
    e.script.set(PROPERTY_INT1, itemprps::int1(tables, id));
    e.script.set(PROPERTY_FLOAT0, float0);
    e.script.set(PROPERTY_FLOAT1, float1);
    Some(e)
}

/// A passive property's effect's script arguments, the itemprps row's (0x00759190's setters at 0x0075945F..0x0075948F):
/// its `Int0` and `Int1` as ints 0 and 1, its `Float0` and `Float1`, the one `ScalingVector` names multiplied by the
/// power, as floats 0 and 1. What each means is the effect type's (the row's `Effect`).
const PROPERTY_INT0: Int = Int::at(0);
const PROPERTY_INT1: Int = Int::at(1);
const PROPERTY_FLOAT0: Float = Float::at(0);
const PROPERTY_FLOAT1: Float = Float::at(1);

/// Applies one of a worn item's properties to its wearer, keeping the effect's id in the item's list (`ApplyProperty`
/// 0x00759190): a passive one's effect and its visual, an on-hit one's visual (effects/property_vfx.rs). `outer` is the
/// item that is worn, which a rune's visual belongs to and which creates the effect: `ApplyProperty` sets the effect's
/// creator from its second argument's id (0x007592FA), the outer item that `ApplyProperties` passes on to the runes.
fn apply_item_property(game: &mut Game<'_>, wearer: u32, item: u32, outer: u32, at: usize) {
    let Some((id, power)) = game
        .world
        .item(item)
        .and_then(|i| Some((*i.props.properties.get(at)?, *i.props.powers.get(at)?)))
    else {
        return;
    };
    match itemprps::ip_type(game.tables(), id) {
        IP_PASSIVE => {
            // The effect's id, or -1 where the row makes none (0x007594BC, 0x007594C7, reached from the Effect == 0
            // jump at 0x007592C7 too), goes to SetPropertyEffectId: a stale id from an earlier application is
            // overwritten.
            let effect = property_effect(game.world, game.tables(), outer, id, power);
            let effect_id = effect.as_ref().map_or(-1, |e| e.id);
            if let Some(i) = game.world.item_mut(item) {
                let n = i.props.properties.len();
                if i.props.property_effects.len() < n {
                    i.props.property_effects.resize(n, -1);
                }
                i.props.property_effects[at] = effect_id;
            }
            if let Some(e) = effect {
                life::apply_effect_on_object(game, wearer, e);
            }
            property_vfx::apply_passive_property_vfx(game, item, outer, at, id);
        }
        IP_ON_HIT => property_vfx::apply_property_vfx(game, item, outer, at, id, power),
        _ => {}
    }
}

/// An item put on: each of its properties applied to the wearer.
pub(crate) fn apply_item_properties(game: &mut Game<'_>, wearer: u32, item: u32) {
    apply_item_properties_in(game, wearer, item, item);
}

/// `CCItem::ApplyProperties` (0x00759A40): the item's list, then each rune's, `outer` the worn item throughout.
fn apply_item_properties_in(game: &mut Game<'_>, wearer: u32, item: u32, outer: u32) {
    let count = game
        .world
        .item(item)
        .map_or(0, |i| i.props.properties.len().min(i.props.powers.len()));
    for at in 0..count {
        apply_item_property(game, wearer, item, outer, at);
    }
    // 0x00759A40 does the runes' too (ITEMS.md), passing the outer item on: it creates the runes' effects too.
    let (runes, overflow) = collect_runes(game.world, item);
    for rune in runes.into_iter().chain(overflow) {
        apply_item_properties_in(game, wearer, rune, outer);
    }
}

/// An item taken off: the effects it created on the wearer (duration type 4), taken off again
/// (`CCItem::RemoveCreatedEffects(wearer, creator)` 0x00757B90, creator defaulting to the item's own id).
pub(crate) fn unapply_item_properties(game: &mut Game<'_>, wearer: u32, item: u32) {
    unapply_item_properties_in(game, wearer, item, item);
}

/// The same, a rune's: the recursion (0x00757CA8 to 0x00757CB4) passes the outer item's creator on, so the effects
/// matched are the outer item's, whichever item of the tree stored their ids; each item's stored ids are cleared
/// (`ClearPropertyEffectIds`, 0x00757C53). The effects come off once, by the creator.
fn unapply_item_properties_in(game: &mut Game<'_>, wearer: u32, item: u32, outer: u32) {
    // The item's own holder: what its creator made there, the property visuals, the stealth and ghost ones
    // (0x00757B90).
    property_vfx::remove_created_item_vfx(game, item, outer);
    if let Some(i) = game.world.item_mut(item) {
        i.props.property_effects.iter_mut().for_each(|e| *e = -1);
    }
    let mut stack_ids = [0i32; 4];
    let mut stack_len = 0usize;
    let mut overflow_ids = Vec::new();
    if let Some(o) = game.world.effects(wearer) {
        for e in o
            .valid()
            .filter(|e| e.creator == outer && e.duration_type == DURATION_EQUIPPED)
        {
            if stack_len < stack_ids.len() {
                stack_ids[stack_len] = e.id;
                stack_len += 1;
            } else {
                overflow_ids.push(e.id);
            }
        }
    }
    for id in stack_ids[..stack_len].iter().copied().chain(overflow_ids) {
        life::remove_effect(game, wearer, id);
    }
    // Each rune in +0x4BC that resolves to an item (ITEMS.md).
    let (runes, overflow) = collect_runes(game.world, item);
    for rune in runes.into_iter().chain(overflow) {
        if game.world.item(rune).is_some() {
            unapply_item_properties_in(game, wearer, rune, outer);
        }
    }
}

/// `AddItemProperty` (`ScriptCommand::ADDITEMPROPERTY` 0x00665290): false where nothing was added. The command adds
/// through `CCItem::AddProperty` (0x00756800; a duplicate id is dropped) and only when the item has a wearer (the
/// creature at +0x4A8, [`wearer`]) goes through `CCCreature::ForScript_AddItemProperty` (0x006AC9A0, whose one caller
/// it is), which adds and then applies the new last property to that creature (`CCItem::ApplyProperty`, creator the
/// item). An item with no wearer only has the property stored, to be applied when it is put on (0x00759A40).
pub(crate) fn add_item_property(game: &mut Game<'_>, item: u32, id: i32, power: i32) -> bool {
    if id <= 0 || power <= 0 {
        return false;
    }
    let Some(i) = game.world.item_mut(item) else {
        return false;
    };
    let n = i.props.properties.len();
    let pair_count = n.min(i.props.powers.len());
    if i.props.properties[..pair_count].contains(&id) {
        return false;
    }
    i.props.property_effects.resize(n, -1);
    i.props.properties.push(id);
    i.props.powers.push(power);
    i.props.property_effects.push(-1);
    // AddProperty tells the holder (+0x4E8) through its slot 0x28 (CALL at 0x00756918): a backpack's or repository's
    // ReAddItem takes the item out and adds it again.
    inventory::notify_holder(game, item);
    if let Some(wearer) = wearer(game.world, item) {
        apply_item_property(game, wearer, item, item, n);
    }
    true
}

/// `RemoveItemProperty`: the first entry with the id, its effect off a wearer.
pub(crate) fn remove_item_property(game: &mut Game<'_>, item: u32, id: i32) -> bool {
    let Some(at) = properties_iter(game.world, item).position(|(p, _)| p == id) else {
        return false;
    };
    let wearer = wearer(game.world, item);
    // `ForScript_RemoveItemProperty` (0x006B3540): whether it was the property shown, then `RemovePropertyEffects`
    // (0x00757CF0: its effect off the wearer, its visual off the item), `RemoveProperty` (0x007562E0), and the last
    // on-hit property shown in its place where it was. With no holder creature only `CCItem::RemoveProperty` runs (the
    // branch at 0x006653E0 over `GetCreatureById` of the item's +0x4A8, the wearer here): the visual's removal and the
    // last on-hit visual's re-application need one. `IsCurrentVfxProperty`'s call 0x006B35C1, `RemovePropertyEffects`'
    // 0x006B35CE.
    let was_shown = wearer.is_some() && property_vfx::is_current_vfx_property(game.world, item, id); // 0x006B35C1
    if let Some(wearer) = wearer {
        property_vfx::remove_property_effects(game, item, wearer, at); // 0x006B35CE
    }
    let Some(i) = game.world.item_mut(item) else {
        return false;
    };
    let n = i.props.properties.len();
    i.props.property_effects.resize(n, -1);
    i.property_vfx.effects.resize(n, -1);
    i.props.property_effects.remove(at);
    i.property_vfx.effects.remove(at);
    i.props.properties.remove(at);
    i.props.powers.remove(at);
    // `CCItem::RemoveProperty` (0x007562E0) then tells the holder (+0x4E8) through its slot 0x28 (CALL at 0x007563AE),
    // as AddProperty does: a backpack's or repository's ReAddItem places the item again. Its own slot 0x64 after
    // (0x007563B7) is `Stub::NoOp` (0x005BDCF0, the vftable 0x00B1C61C).
    inventory::notify_holder(game, item); // the holder's slot 0x28, CALL at 0x007563AE
    if was_shown {
        property_vfx::apply_last_on_hit_property_vfx(game, item, item);
    }
    true
}

/// One landed blow of an item: EVENT_TYPE_ITEM_ONHIT (65, set at 0x007580B6) built by 0x00757FC0 for each of its
/// IPType-2 properties and posted by `CCItem::QueueOnHitEvents` 0x00758180 (`AddEventDeltaTime(0, 0, item, item, 10,
/// ev)`, 0x00758210): addressed to the ITEM, receiver and sender, queued now through AddEventNow and so held with the
/// world. `creator` is the attacker's id for a weapon (0x006A61D4; the id held at ebp is \[I\]) and the STRUCK
/// creature's own for an armour proc (0x006A620C, its slot-4 chest item); the target field is `[record+4]`, the struck
/// creature; object 0 the creator, object 1 the item, int 0 the id, int 1 the power (the two `SetInteger`s, 0x007580DA
/// and 0x00758118: no int 2). The script that runs is engineevents.gda's row 65, `rules_core` (`CCObject::EventHandler`
/// 0x00698A50 takes the event's engine script first; `events::event_script`).
pub(crate) fn item_on_hit(world: &mut World, tables: &dyn Data, creator: u32, target: u32, item: u32) {
    for e in build_on_hit_events(world, tables, item, creator, target) {
        // `AddEventDeltaTime(0, 0, item, item, 10, ev)` (0x00758210): the item the entry's caller and its addressee,
        // due now, behind the events due with it, and waiting while the world is held. A delay of 0 is always below a
        // day, so the call never refuses.
        world.add_event_now_by(item, item, e);
    }
    // The raise recurses over the runes (+0x4BC) after the item's own events are posted: the post loop at 0x007581D0
    // ends (0x007581E3, the post `CALL` at 0x00758210) before the rune loop at 0x0075824B, so the item's events run
    // first among those due together.
    let (runes, overflow) = collect_runes(world, item);
    for rune in runes.into_iter().chain(overflow) {
        item_on_hit(world, tables, creator, target, rune);
    }
}

/// `CCItem::BuildOnHitEvents` (0x00757FC0): an EVENT_TYPE_ITEM_ONHIT for each of `item`'s own properties of IPType 2,
/// in their order ([`item_onhit::build_on_hit`]: `creator` the creator and object 0, the property and its power, the
/// item, `target` the event's target, the attack record's +4). The runes are not asked: only `QueueOnHitEvents`
/// (0x00758180) recurses over them. A projectile's load keeps these for its impact
/// ([`crate::game::effects::projectiles::Projectile::on_hit`]).
pub(crate) fn build_on_hit_events(
    world: &World,
    tables: &dyn Data,
    item: u32,
    creator: u32,
    target: u32,
) -> Vec<crate::scripting::events::EventData> {
    properties_iter(world, item)
        .filter(|&(id, _)| itemprps::ip_type(tables, id) == IP_ON_HIT)
        .map(|(id, power)| item_onhit::build_on_hit(creator, item, id, power, target))
        .collect()
}

fn properties_iter(world: &World, item: u32) -> impl Iterator<Item = (i32, i32)> + '_ {
    world
        .item(item)
        .into_iter()
        .flat_map(|i| i.props.properties.iter().copied().zip(i.props.powers.iter().copied()))
}

/// An item's properties as (id, power), the lists taken as parallel as far as both go.
pub(crate) fn item_properties(world: &World, item: u32) -> Vec<(i32, i32)> {
    properties_iter(world, item).collect()
}

/// The creature wearing an item (in a slot of its active set), if any.
pub(crate) fn wearer(world: &World, item: u32) -> Option<u32> {
    let owner = world.item(item)?.owner;
    let worn = world.holdings(owner)?.equipped.values().any(|&i| i == item);
    (is_creature(world, owner) && worn).then_some(owner)
}

fn runes_iter(world: &World, item: u32) -> impl Iterator<Item = u32> + '_ {
    world.item(item).into_iter().flat_map(move |i| {
        i.runes
            .iter()
            .copied()
            .filter(move |&r| r != crate::scripting::value::OBJECT_INVALID && r != item)
    })
}

/// Stack-backed snapshot of an item's attached runes (at most 5 in standard play, overflowing to a `Vec` only beyond
/// that), so callers that need `&mut World`/`&mut Game` avoid heap allocations on every equip, unequip, or hit.
struct InlineRunes {
    buf: [u32; 5],
    len: usize,
}

impl IntoIterator for InlineRunes {
    type Item = u32;
    type IntoIter = std::iter::Take<std::array::IntoIter<u32, 5>>;

    fn into_iter(self) -> Self::IntoIter {
        self.buf.into_iter().take(self.len)
    }
}

fn collect_runes(world: &World, item: u32) -> (InlineRunes, Vec<u32>) {
    let mut buf = [0u32; 5];
    let mut len = 0usize;
    let mut overflow = Vec::new();
    for rune in runes_iter(world, item) {
        if len < buf.len() {
            buf[len] = rune;
            len += 1;
        } else {
            overflow.push(rune);
        }
    }
    (InlineRunes { buf, len }, overflow)
}

/// The runes attached to an item (+0x4BC), the empty slots left out.
pub(crate) fn runes_of(world: &World, item: u32) -> Vec<u32> {
    runes_iter(world, item).collect()
}

/// The on-hit events of a swing's landed blows (`CCCreature::RaiseAttackImpact` 0x006A6080): for each hand whose result
/// is not 0 or 3 (a miss), the attacker's weapon (the bite slot's item, else the main hand's, the off hand's for the
/// swing's: the off hand's where its animation name contains "|Left", `0x0069E690` testing the name at swing+0x1C, not
/// a hand index) and the struck creature's chest item (itself as the creator). A shot's are its projectile's, gathered
/// at its load ([`crate::game::effects::projectiles::Projectile::on_hit`]).
pub fn landed_blow(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    target: u32,
    swing: &crate::game::combat::attack::attack_record::Swing,
) {
    for h in &swing.hands {
        if matches!(h.result, 0 | crate::game::combat::attack::RESULT_MISS) {
            continue;
        }
        let held = |world: &World, c: u32, slot: i32| {
            world
                .holdings(c)
                .and_then(|o| o.equipped.get(&slot).copied())
                .filter(|i| world.item(*i).is_some())
        };
        let weapon = held(world, attacker, crate::game::items::SLOT_BITE).or_else(|| {
            let slot = if swing.left {
                crate::game::items::SLOT_OFFHAND
            } else {
                crate::game::items::SLOT_MAIN
            };
            held(world, attacker, slot)
        });
        if let Some(weapon) = weapon {
            item_on_hit(world, tables, attacker, target, weapon);
        }
        if let Some(chest) = held(world, target, SLOT_CHEST) {
            item_on_hit(world, tables, target, target, chest);
        }
    }
}
