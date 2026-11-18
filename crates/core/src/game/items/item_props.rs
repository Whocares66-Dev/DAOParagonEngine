//! An item's own properties (the `.uti`'s PropertiesList; AddItemProperty), as the engine keeps and applies them:
//! DAOLib dev/ITEMS.md "An item's own properties" (lib-agent-2, 2026-10-21, read in the GOG exe; C = read there).
//!
//! An item holds parallel lists: the property ids (rows of `itemprps`, table 107), their powers, and the ids of the
//! effects each put on the wearer (item +0x680, +0x69C, and the saved PropertyEffects).
//! - Equip (the item-equipped handler 0x006C16E0 calls 0x00759A40 at 0x006C17ED, after the base stats): each IPType-1
//!   property becomes an effect on the wearer (0x00759190): type `itemprps.Effect` (1012, modify property, for
//!   attributes, resistances, armour), ints `Int0` and `Int1`, floats `Float0` and `Float1` with the one that
//!   `ScalingVector` names times the entry's power; the creator is the item and the duration type 4. The scripts'
//!   APPLY_EFFECT (`ApplyEffectModifyProperty`) adds it to the creature property's modifier. No material or level scales
//!   it. IPType 3 (restrictions) and 4 (flags) make no effect. C.
//! - Unequip (0x006C19F0 calls 0x00757B90 at 0x006C1A3E): the effects the item created, duration type 4, come off
//!   the wearer. The filter, 0x00757B90 (read 2026-10-22): an effect query for creator (effect+0x40) = the item and
//!   duration type (effect+0x28) = 4, recursing for each rune in +0x4BC (the runes: runes.rs). C.
//! - `AddItemProperty` (303, 0x00665290) does nothing for an id or power not above 0; an id the item has keeps its old
//!   power; on a worn item the new property is applied at once (0x006AC9A0, 0x00759190). `RemoveItemProperty` (304,
//!   0x00665370) takes a worn item's effect off by its stored id (0x00757CF0). `GetItemPropertyPower` (784) sums the
//!   powers of the entries with the id; `GetItemProperties` (316, 0x00674260) lists the ids, without duplicates, no
//!   powers. With their bIncludeSubItems the runes' are added (0x007556D0 and 0x00674260 recurse), and the on-hit events
//!   recurse over the runes (0x00758180). C.
//! - On hit: the engine only raises EVENT_TYPE_ITEM_ONHIT (65) per landed blow and per IPType-2 property (0x00757FC0,
//!   queued by 0x00758180 from the impact 0x006A6080 and, for a shot, the projectile's 0x007E87C0): addressed to the item
//!   (receiver and sender), int 0 the id, int 1 the power, object 0 the creator, object 1 the item. rules_core.nss:241-283
//!   (GM_COMBAT only) rolls `ProcChance` and `ItemProp_DoEffect` (sys_itemprops_h) does the rest: [`landed_blow`] is
//!   that. C. See [`Functions::item_on_hit`].
//! - A template's list goes through the appender of `AddItemProperty`, 0x00756800 (callers 0x00665357, 0x006AC9B8,
//!   0x007577A8 and 0x007577D3 inside the template load 0x007572D0, 0x007585D2 in the save load): a duplicate id is
//!   dropped (`ItemData::of`). C.
//!
//! The visual effect an IPType-1 or -2 row's `VFX` adds to the item is effects/property_vfx.rs's.
//!
//! Not done: how a loaded save restores worn items' effects (a save keeps
//! the effects and their creators; the engine's is not read).

use super::{ITEM_PROPERTIES, SLOT_CHEST};
use crate::game::effects::{DURATION_EQUIPPED, EffectData};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// `itemprps.IPType`: passive on the wearer, on hit.
pub(crate) const IP_PASSIVE: i32 = 1;
pub(crate) const IP_ON_HIT: i32 = 2;
/// script.ldf's `EVENT_TYPE_ITEM_ONHIT`.
pub(crate) const EVENT_ITEM_ONHIT: i32 = 65;

impl Functions<'_> {
    fn property_float(&self, id: i32, column: &str) -> f32 {
        self.game
            .tables
            .and_then(|d| d.m2da_float(ITEM_PROPERTIES, column, id, ""))
            .unwrap_or(0.0)
    }

    /// `GetItemPropertyPower`: the sum of the powers of the entries with the id.
    /// `GetItemPropertyPower` (0x007556D0): the sum of the powers of the entries with the id, and with `sub_items` the
    /// runes' too, each rune's own runes included (the recursion always asks for them).
    pub(crate) fn item_property_power(&self, item: u32, id: i32, sub_items: bool) -> i32 {
        let own: i32 = crate::game::items::item_props::item_properties(self.game.world, item)
            .iter()
            .filter(|p| p.0 == id)
            .map(|p| p.1)
            .sum();
        if !sub_items {
            return own;
        }
        crate::game::items::item_props::runes_of(self.game.world, item)
            .into_iter()
            .fold(own, |sum, rune| {
                sum.saturating_add(self.item_property_power(rune, id, true))
            })
    }

    /// `GetItemProperties` (0x00674260, over `ForScript_GetItemProperties` 0x00756950): the ids without duplicates, with `sub_items` the runes' too.
    pub(crate) fn item_property_ids(&self, item: u32, sub_items: bool) -> Vec<i32> {
        let mut ids: Vec<i32> = Vec::new();
        for (id, _) in crate::game::items::item_props::item_properties(self.game.world, item) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if sub_items {
            for rune in crate::game::items::item_props::runes_of(self.game.world, item) {
                for id in self.item_property_ids(rune, true) {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
        }
        ids
    }

    /// The effect a passive property puts on its wearer (0x00759190): none for a row with no `Effect` (zero: any other value,
    /// a negative one too, builds it, 0x007592C7) or one that is not IPType 1. Its creator is the outer item (the one worn), its duration type 4; `ScalingVector` ("Float0" or "Float1") names the
    /// float the power multiplies, any other leaves them as the table has them.
    fn property_effect(&mut self, creator: u32, id: i32, power: i32) -> Option<EffectData> {
        let kind = crate::game::items::item_props::property_int(self.game.tables, id, "Effect");
        if crate::game::items::item_props::property_int(self.game.tables, id, "IPType") != IP_PASSIVE || kind == 0 {
            return None;
        }
        let scaling = self
            .game
            .tables
            .and_then(|d| d.m2da_string(ITEM_PROPERTIES, "ScalingVector", id, ""))
            .unwrap_or_default();
        let mut floats = [self.property_float(id, "Float0"), self.property_float(id, "Float1")];
        match scaling.to_ascii_lowercase().as_str() {
            "float0" => floats[0] *= power as f32,
            "float1" => floats[1] *= power as f32,
            _ => {}
        }
        let mut e = crate::game::effects::record::new_effect(self.game.world, self.game.tables, kind, creator);
        e.duration_type = DURATION_EQUIPPED;
        e.script.set_ints(vec![
            crate::game::items::item_props::property_int(self.game.tables, id, "Int0"),
            crate::game::items::item_props::property_int(self.game.tables, id, "Int1"),
        ]);
        e.script.set_floats(floats.to_vec());
        Some(e)
    }

    /// Applies one of a worn item's properties to its wearer, keeping the effect's id in the item's list (`ApplyProperty`
    /// 0x00759190): a passive one's effect and its visual, an on-hit one's visual (effects/property_vfx.rs). `outer` is the
    /// item that is worn, which a rune's visual belongs to and which creates the effect: `ApplyProperty` sets the effect's
    /// creator from its second argument's id (0x007592FA), the outer item that `ApplyProperties` passes on to the runes.
    fn apply_item_property(&mut self, wearer: u32, item: u32, outer: u32, at: usize) {
        let Some((id, power)) = crate::game::items::item_props::item_properties(self.game.world, item)
            .get(at)
            .copied()
        else {
            return;
        };
        match crate::game::items::item_props::property_int(self.game.tables, id, "IPType") {
            IP_PASSIVE => {
                // The effect's id, or -1 where the row makes none (0x007594BC, 0x007594C7, reached from the Effect == 0 jump at 0x007592C7
                // too), goes to SetPropertyEffectId: a stale id from an earlier application is overwritten.
                let effect = self.property_effect(outer, id, power);
                let effect_id = effect.as_ref().map_or(-1, |e| e.id);
                if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
                    let n = i.props.properties.len();
                    if i.props.property_effects.len() < n {
                        i.props.property_effects.resize(n, -1);
                    }
                    i.props.property_effects[at] = effect_id;
                }
                if let Some(e) = effect {
                    crate::game::effects::life::apply_effect_on_object(&mut self.game, wearer, e);
                }
                crate::game::effects::property_vfx::apply_passive_property_vfx(&mut self.game, item, outer, at, id);
            }
            IP_ON_HIT => {
                crate::game::effects::property_vfx::apply_property_vfx(&mut self.game, item, outer, at, id, power)
            }
            _ => {}
        }
    }

    /// An item put on: each of its properties applied to the wearer.
    pub(crate) fn apply_item_properties(&mut self, wearer: u32, item: u32) {
        self.apply_item_properties_in(wearer, item, item);
    }

    /// `CCItem::ApplyProperties` (0x00759A40): the item's list, then each rune's, `outer` the worn item throughout.
    fn apply_item_properties_in(&mut self, wearer: u32, item: u32, outer: u32) {
        for at in 0..item_properties(self.game.world, item).len() {
            self.apply_item_property(wearer, item, outer, at);
        }
        // 0x00759A40 does the runes' too (ITEMS.md), passing the outer item on: it creates the runes' effects too.
        for rune in crate::game::items::item_props::runes_of(self.game.world, item) {
            self.apply_item_properties_in(wearer, rune, outer);
        }
    }

    /// An item taken off: the effects it created on the wearer (duration type 4), taken off again
    /// (`CCItem::RemoveCreatedEffects(wearer, creator)` 0x00757B90, creator defaulting to the item's own id).
    pub(crate) fn unapply_item_properties(&mut self, wearer: u32, item: u32) {
        self.unapply_item_properties_in(wearer, item, item);
    }

    /// The same, a rune's: the recursion (0x00757CA8 to 0x00757CB4) passes the outer item's creator on, so the effects
    /// matched are the outer item's, whichever item of the tree stored their ids; each item's stored ids are cleared
    /// (`ClearPropertyEffectIds`, 0x00757C53). The effects come off once, by the creator.
    fn unapply_item_properties_in(&mut self, wearer: u32, item: u32, outer: u32) {
        // The item's own holder: what its creator made there, the property visuals, the stealth and ghost ones (0x00757B90).
        crate::game::effects::property_vfx::remove_created_item_vfx(&mut self.game, item, outer);
        if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.props.property_effects.iter_mut().for_each(|e| *e = -1);
        }
        let ids: Vec<i32> = self.game.world.get(wearer).map_or(Vec::new(), |o| {
            o.effects
                .valid()
                .filter(|e| e.creator == outer && e.duration_type == DURATION_EQUIPPED)
                .map(|e| e.id)
                .collect()
        });
        for id in ids {
            crate::game::effects::life::remove_effect(&mut self.game, wearer, id);
        }
        // Each rune in +0x4BC that resolves to an item (ITEMS.md).
        for rune in crate::game::items::item_props::runes_of(self.game.world, item) {
            if crate::game::items::inventory::item(self.game.world, rune).is_some() {
                self.unapply_item_properties_in(wearer, rune, outer);
            }
        }
    }

    /// `AddItemProperty` (`ScriptCommand::ADDITEMPROPERTY` 0x00665290): false where nothing was added. The command adds through
    /// `CCItem::AddProperty` (0x00756800; a duplicate id is dropped) and only when the item has a wearer (the creature at
    /// +0x4A8, [`Self::wearer`](crate::game::items::item_props::wearer)) goes through `CCCreature::ForScript_AddItemProperty` (0x006AC9A0, whose one caller it is),
    /// which adds and then applies the new last property to that creature (`CCItem::ApplyProperty`, creator the item). An
    /// item with no wearer only has the property stored, to be applied when it is put on (0x00759A40).
    pub(crate) fn add_item_property(&mut self, item: u32, id: i32, power: i32) -> bool {
        if id <= 0
            || power <= 0
            || crate::game::items::inventory::item(self.game.world, item).is_none()
            || crate::game::items::item_props::item_properties(self.game.world, item)
                .iter()
                .any(|p| p.0 == id)
        {
            return false;
        }
        let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) else {
            return false;
        };
        let n = i.props.properties.len();
        i.props.property_effects.resize(n, -1);
        i.props.properties.push(id);
        i.props.powers.push(power);
        i.props.property_effects.push(-1);
        // AddProperty tells the holder (+0x4E8) through its slot 0x28 (CALL at 0x00756918): a backpack's or repository's
        // ReAddItem takes the item out and adds it again.
        self.notify_holder(item);
        if let Some(wearer) = crate::game::items::item_props::wearer(self.game.world, item) {
            self.apply_item_property(wearer, item, item, n);
        }
        true
    }

    /// `RemoveItemProperty`: the first entry with the id, its effect off a wearer.
    pub(crate) fn remove_item_property(&mut self, item: u32, id: i32) -> bool {
        let Some(at) = crate::game::items::item_props::item_properties(self.game.world, item)
            .iter()
            .position(|p| p.0 == id)
        else {
            return false;
        };
        let wearer = crate::game::items::item_props::wearer(self.game.world, item);
        // `ForScript_RemoveItemProperty` (0x006B3540): whether it was the property shown, then `RemovePropertyEffects`
        // (0x00757CF0: its effect off the wearer, its visual off the item), `RemoveProperty` (0x007562E0), and the last on-hit property shown in its
        // place where it was.
        // With no holder creature only `CCItem::RemoveProperty` runs (the branch at 0x006653E0 over `GetCreatureById` of the
        // item's +0x4A8, the wearer here): the visual's removal and the last on-hit visual's re-application need one.
        // `IsCurrentVfxProperty`'s call 0x006B35C1, `RemovePropertyEffects`' 0x006B35CE.
        let was_shown =
            wearer.is_some() && crate::game::effects::property_vfx::is_current_vfx_property(self.game.world, item, id); // 0x006B35C1
        if let Some(wearer) = wearer {
            crate::game::effects::property_vfx::remove_property_effects(&mut self.game, item, wearer, at); // 0x006B35CE
        }
        let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) else {
            return false;
        };
        let n = i.props.properties.len();
        i.props.property_effects.resize(n, -1);
        i.property_vfx.effects.resize(n, -1);
        i.props.property_effects.remove(at);
        i.property_vfx.effects.remove(at);
        i.props.properties.remove(at);
        i.props.powers.remove(at);
        // `CCItem::RemoveProperty` (0x007562E0) then tells the holder (+0x4E8) through its slot 0x28 (CALL at 0x007563AE), as
        // AddProperty does: a backpack's or repository's ReAddItem places the item again. Its own slot 0x64 after (0x007563B7)
        // is `Stub::NoOp` (0x005BDCF0, the vftable 0x00B1C61C).
        self.notify_holder(item); // the holder's slot 0x28, CALL at 0x007563AE
        if was_shown {
            crate::game::effects::property_vfx::apply_last_on_hit_property_vfx(&mut self.game, item, item);
        }
        true
    }

    /// One landed blow of an item: EVENT_TYPE_ITEM_ONHIT (65, set at 0x007580B6) built by 0x00757FC0 for each of its
    /// IPType-2 properties and posted by `CCItem::QueueOnHitEvents` 0x00758180 (`AddEventDeltaTime(0, 0, item, item, 10,
    /// ev)`, 0x00758210): addressed to the ITEM, receiver and sender, queued now through AddEventNow and so held with
    /// the world. `creator` is the attacker's id for a weapon (0x006A61D4; the id
    /// held at ebp is \[I\]) and the STRUCK creature's own for an armour proc (0x006A620C, its slot-4 chest item); the
    /// target field is `[record+4]`, the struck creature; object 0 the creator, object 1 the item, int 0 the id, int 1
    /// the power (the two `SetInteger`s, 0x007580DA and 0x00758118: no int 2). The script that runs is engineevents.gda's row 65, `rules_core`
    /// (`CCObject::EventHandler` 0x00698A50 takes the event's engine script first; `events::event_script`).
    pub(crate) fn item_on_hit(&mut self, creator: u32, target: u32, item: u32) {
        for (id, power) in crate::game::items::item_props::item_properties(self.game.world, item) {
            if crate::game::items::item_props::property_int(self.game.tables, id, "IPType") != IP_ON_HIT {
                continue;
            }
            let mut e = EventData::new(EVENT_ITEM_ONHIT);
            e.creator = creator;
            e.target = target;
            e.data.set_objects(vec![creator, item]);
            e.data.set_ints(vec![id, power]);
            // `AddEventDeltaTime(0, 0, item, item, 10, ev)` (0x00758210): due now, behind the events due with it, and
            // waiting while the world is held. A delay of 0 is always below a day, so the call never refuses.
            self.game.world.add_event_delta_time(item, 0, 0, e, None);
        }
        // The raise recurses over the runes (+0x4BC) after the item's own events are posted: the post loop at 0x007581D0 ends
        // (0x007581E3, the post `CALL` at 0x00758210) before the rune loop at 0x0075824B, so the item's events run first among those due together.
        for rune in crate::game::items::item_props::runes_of(self.game.world, item) {
            self.item_on_hit(creator, target, rune);
        }
    }
}

/// A property row's column; 0 where there is no table or row.
pub(crate) fn property_int(tables: Option<&dyn Data>, id: i32, column: &str) -> i32 {
    tables
        .and_then(|d| d.m2da_int(ITEM_PROPERTIES, column, id, ""))
        .unwrap_or(0)
}

/// An item's properties as (id, power), the lists taken as parallel as far as both go.
pub(crate) fn item_properties(world: &World, item: u32) -> Vec<(i32, i32)> {
    crate::game::items::inventory::item(world, item).map_or(Vec::new(), |i| {
        i.props
            .properties
            .iter()
            .copied()
            .zip(i.props.powers.iter().copied())
            .collect()
    })
}

/// The creature wearing an item (in a slot of its active set), if any.
pub(crate) fn wearer(world: &World, item: u32) -> Option<u32> {
    let owner = crate::game::items::inventory::item(world, item)?.owner;
    let o = world.get(owner)?;
    (o.kind == ObjectType::Creature && o.equipped.values().any(|i| *i == item)).then_some(owner)
}

/// The runes attached to an item (+0x4BC), the empty slots left out.
pub(crate) fn runes_of(world: &World, item: u32) -> Vec<u32> {
    crate::game::items::inventory::item(world, item).map_or(Vec::new(), |i| {
        i.runes
            .iter()
            .copied()
            .filter(|r| *r != crate::scripting::value::OBJECT_INVALID && *r != item)
            .collect()
    })
}

/// The on-hit events of a swing's or shot's landed blows (0x006A6080, 0x006B6F60 and 0x007E87C0): for each hand whose
/// result is not 0 or 3 (a miss), the attacker's weapon (the bite slot's item, else the main hand's, the off hand's for
/// the swing's: the off hand's where its animation name contains "|Left", `0x0069E690` testing the name at swing+0x1C,
/// not a hand index) and the struck creature's chest item (itself as the creator); for a shot, the ammunition in the
/// ranged slot, and not for results 0, 3 and 5. C. A shot's are the events `OnAnimEventProjectileLoad` gathered from the
/// ranged slot's item into the projectile's list (+0x4F8, 0x006B7280), which `CProjectile::RaiseAttackImpact` queues one by one
/// after the impact unless the result is 0, 3 or 5 (0x007E8942, the walk from 0x007E8950, each queued at 0x007E895B on) and then
/// clears: Paragon raises them here at the impact and keeps no list.
pub fn landed_blow(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    swing: &crate::game::combat::attack::attack_record::Swing,
    ranged: bool,
) {
    for (hand, h) in swing.hands.iter().enumerate() {
        let missed = matches!(h.result, 0 | crate::game::combat::attack::RESULT_MISS) || (ranged && h.result == 5);
        if missed || (ranged && hand > 0) {
            continue;
        }
        let held = |f: &Functions<'_>, c: u32, slot: i32| {
            f.game
                .world
                .get(c)
                .and_then(|o| o.equipped.get(&slot).copied())
                .filter(|i| crate::game::items::inventory::item(f.game.world, *i).is_some())
        };
        let weapon = if ranged {
            held(f, attacker, crate::game::items::SLOT_RANGEDAMMO)
        } else {
            held(f, attacker, crate::game::items::SLOT_BITE).or_else(|| {
                let slot = if swing.left {
                    crate::game::items::SLOT_OFFHAND
                } else {
                    crate::game::items::SLOT_MAIN
                };
                held(f, attacker, slot)
            })
        };
        if let Some(weapon) = weapon {
            f.item_on_hit(attacker, target, weapon);
        }
        if !ranged && let Some(chest) = held(f, target, SLOT_CHEST) {
            f.item_on_hit(target, target, chest);
        }
    }
}

#[cfg(test)]
mod tests {}
