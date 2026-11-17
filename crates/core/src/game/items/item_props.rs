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
use crate::scripting::commands::names::{ADD_ITEM_PROPERTY, GET_ITEM_PROPERTY_POWER, REMOVE_ITEM_PROPERTY};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::world::state::object::ObjectType;

/// `itemprps.IPType`: passive on the wearer, on hit.
pub(crate) const IP_PASSIVE: i32 = 1;
pub(crate) const IP_ON_HIT: i32 = 2;
/// script.ldf's `EVENT_TYPE_ITEM_ONHIT`.
pub(crate) const EVENT_ITEM_ONHIT: i32 = 65;

impl Functions<'_> {
    /// A property row's column; 0 where there is no table or row.
    pub(crate) fn property_int(&self, id: i32, column: &str) -> i32 {
        self.data
            .and_then(|d| d.m2da_int(ITEM_PROPERTIES, column, id, ""))
            .unwrap_or(0)
    }

    fn property_float(&self, id: i32, column: &str) -> f32 {
        self.data
            .and_then(|d| d.m2da_float(ITEM_PROPERTIES, column, id, ""))
            .unwrap_or(0.0)
    }

    /// An item's properties as (id, power), the lists taken as parallel as far as both go.
    pub(crate) fn item_properties(&self, item: u32) -> Vec<(i32, i32)> {
        self.item(item).map_or(Vec::new(), |i| {
            i.props
                .properties
                .iter()
                .copied()
                .zip(i.props.powers.iter().copied())
                .collect()
        })
    }

    /// The creature wearing an item (in a slot of its active set), if any.
    pub(crate) fn wearer(&self, item: u32) -> Option<u32> {
        let owner = self.item(item)?.owner;
        let o = self.world.get(owner)?;
        (o.kind == ObjectType::Creature && o.equipped.values().any(|i| *i == item)).then_some(owner)
    }

    /// `GetItemPropertyPower`: the sum of the powers of the entries with the id.
    /// `GetItemPropertyPower` (0x007556D0): the sum of the powers of the entries with the id, and with `sub_items` the
    /// runes' too, each rune's own runes included (the recursion always asks for them).
    pub(crate) fn item_property_power(&self, item: u32, id: i32, sub_items: bool) -> i32 {
        let own: i32 = self
            .item_properties(item)
            .iter()
            .filter(|p| p.0 == id)
            .map(|p| p.1)
            .sum();
        if !sub_items {
            return own;
        }
        self.runes_of(item).into_iter().fold(own, |sum, rune| {
            sum.saturating_add(self.item_property_power(rune, id, true))
        })
    }

    /// `GetItemProperties` (0x00674260, over `ForScript_GetItemProperties` 0x00756950): the ids without duplicates, with `sub_items` the runes' too.
    pub(crate) fn item_property_ids(&self, item: u32, sub_items: bool) -> Vec<i32> {
        let mut ids: Vec<i32> = Vec::new();
        for (id, _) in self.item_properties(item) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if sub_items {
            for rune in self.runes_of(item) {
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
        let kind = self.property_int(id, "Effect");
        if self.property_int(id, "IPType") != IP_PASSIVE || kind == 0 {
            return None;
        }
        let scaling = self
            .data
            .and_then(|d| d.m2da_string(ITEM_PROPERTIES, "ScalingVector", id, ""))
            .unwrap_or_default();
        let mut floats = [self.property_float(id, "Float0"), self.property_float(id, "Float1")];
        match scaling.to_ascii_lowercase().as_str() {
            "float0" => floats[0] *= power as f32,
            "float1" => floats[1] *= power as f32,
            _ => {}
        }
        let mut e = self.new_effect(kind, creator);
        e.duration_type = DURATION_EQUIPPED;
        e.ints = vec![self.property_int(id, "Int0"), self.property_int(id, "Int1")];
        e.floats = floats.to_vec();
        Some(e)
    }

    /// Applies one of a worn item's properties to its wearer, keeping the effect's id in the item's list (`ApplyProperty`
    /// 0x00759190): a passive one's effect and its visual, an on-hit one's visual (effects/property_vfx.rs). `outer` is the
    /// item that is worn, which a rune's visual belongs to and which creates the effect: `ApplyProperty` sets the effect's
    /// creator from its second argument's id (0x007592FA), the outer item that `ApplyProperties` passes on to the runes.
    fn apply_item_property(&mut self, wearer: u32, item: u32, outer: u32, at: usize) {
        let Some((id, power)) = self.item_properties(item).get(at).copied() else {
            return;
        };
        match self.property_int(id, "IPType") {
            IP_PASSIVE => {
                // The effect's id, or -1 where the row makes none (0x007594BC, 0x007594C7, reached from the Effect == 0 jump at 0x007592C7
                // too), goes to SetPropertyEffectId: a stale id from an earlier application is overwritten.
                let effect = self.property_effect(outer, id, power);
                let effect_id = effect.as_ref().map_or(-1, |e| e.id);
                if let Some(i) = self.item_mut(item) {
                    let n = i.props.properties.len();
                    if i.props.property_effects.len() < n {
                        i.props.property_effects.resize(n, -1);
                    }
                    i.props.property_effects[at] = effect_id;
                }
                if let Some(e) = effect {
                    self.apply_effect_on_object(wearer, e);
                }
                self.apply_passive_property_vfx(item, outer, at, id);
            }
            IP_ON_HIT => self.apply_property_vfx(item, outer, at, id, power),
            _ => {}
        }
    }

    /// An item put on: each of its properties applied to the wearer.
    pub(crate) fn apply_item_properties(&mut self, wearer: u32, item: u32) {
        self.apply_item_properties_in(wearer, item, item);
    }

    /// `CCItem::ApplyProperties` (0x00759A40): the item's list, then each rune's, `outer` the worn item throughout.
    fn apply_item_properties_in(&mut self, wearer: u32, item: u32, outer: u32) {
        for at in 0..self.item_properties(item).len() {
            self.apply_item_property(wearer, item, outer, at);
        }
        // 0x00759A40 does the runes' too (ITEMS.md), passing the outer item on: it creates the runes' effects too.
        for rune in self.runes_of(item) {
            self.apply_item_properties_in(wearer, rune, outer);
        }
    }

    /// The runes attached to an item (+0x4BC), the empty slots left out.
    pub(crate) fn runes_of(&self, item: u32) -> Vec<u32> {
        self.item(item).map_or(Vec::new(), |i| {
            i.runes
                .iter()
                .copied()
                .filter(|r| *r != crate::scripting::value::OBJECT_INVALID && *r != item)
                .collect()
        })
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
        self.remove_created_item_vfx(item, outer);
        if let Some(i) = self.item_mut(item) {
            i.props.property_effects.iter_mut().for_each(|e| *e = -1);
        }
        let ids: Vec<i32> = self.world.get(wearer).map_or(Vec::new(), |o| {
            o.effects
                .valid()
                .filter(|e| e.creator == outer && e.duration_type == DURATION_EQUIPPED)
                .map(|e| e.id)
                .collect()
        });
        for id in ids {
            self.remove_effect(wearer, id);
        }
        // Each rune in +0x4BC that resolves to an item (ITEMS.md).
        for rune in self.runes_of(item) {
            if self.item(rune).is_some() {
                self.unapply_item_properties_in(wearer, rune, outer);
            }
        }
    }

    /// `AddItemProperty` (`ScriptCommand::ADDITEMPROPERTY` 0x00665290): false where nothing was added. The command adds through
    /// `CCItem::AddProperty` (0x00756800; a duplicate id is dropped) and only when the item has a wearer (the creature at
    /// +0x4A8, [`Self::wearer`]) goes through `CCCreature::ForScript_AddItemProperty` (0x006AC9A0, whose one caller it is),
    /// which adds and then applies the new last property to that creature (`CCItem::ApplyProperty`, creator the item). An
    /// item with no wearer only has the property stored, to be applied when it is put on (0x00759A40).
    pub(crate) fn add_item_property(&mut self, item: u32, id: i32, power: i32) -> bool {
        if id <= 0 || power <= 0 || self.item(item).is_none() || self.item_properties(item).iter().any(|p| p.0 == id) {
            return false;
        }
        let Some(i) = self.item_mut(item) else {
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
        if let Some(wearer) = self.wearer(item) {
            self.apply_item_property(wearer, item, item, n);
        }
        true
    }

    /// `RemoveItemProperty`: the first entry with the id, its effect off a wearer.
    pub(crate) fn remove_item_property(&mut self, item: u32, id: i32) -> bool {
        let Some(at) = self.item_properties(item).iter().position(|p| p.0 == id) else {
            return false;
        };
        let wearer = self.wearer(item);
        // `ForScript_RemoveItemProperty` (0x006B3540): whether it was the property shown, then `RemovePropertyEffects`
        // (0x00757CF0: its effect off the wearer, its visual off the item), `RemoveProperty` (0x007562E0), and the last on-hit property shown in its
        // place where it was.
        // With no holder creature only `CCItem::RemoveProperty` runs (the branch at 0x006653E0 over `GetCreatureById` of the
        // item's +0x4A8, the wearer here): the visual's removal and the last on-hit visual's re-application need one.
        // `IsCurrentVfxProperty`'s call 0x006B35C1, `RemovePropertyEffects`' 0x006B35CE.
        let was_shown = wearer.is_some() && self.is_current_vfx_property(item, id); // 0x006B35C1
        if let Some(wearer) = wearer {
            self.remove_property_effects(item, wearer, at); // 0x006B35CE
        }
        let Some(i) = self.item_mut(item) else {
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
            self.apply_last_on_hit_property_vfx(item, item);
        }
        true
    }

    /// One landed blow of an item: EVENT_TYPE_ITEM_ONHIT (65, set at 0x007580B6) built by 0x00757FC0 for each of its
    /// IPType-2 properties and posted by `CCItem::QueueOnHitEvents` 0x00758180 (`AddEventDeltaTime(0, 0, item, item, 10,
    /// ev)`, 0x00758210): addressed to the ITEM, receiver and sender, queued now through AddEventNow and so held with
    /// the world. `creator` is the attacker's id for a weapon (0x006A61D4; the id
    /// held at ebp is [I]) and the STRUCK creature's own for an armour proc (0x006A620C, its slot-4 chest item); the
    /// target field is `[record+4]`, the struck creature; object 0 the creator, object 1 the item, int 0 the id, int 1
    /// the power (the two `SetInteger`s, 0x007580DA and 0x00758118: no int 2). The script that runs is engineevents.gda's row 65, `rules_core`
    /// (`CCObject::EventHandler` 0x00698A50 takes the event's engine script first; `events::event_script`).
    pub(crate) fn item_on_hit(&mut self, creator: u32, target: u32, item: u32) {
        for (id, power) in self.item_properties(item) {
            if self.property_int(id, "IPType") != IP_ON_HIT {
                continue;
            }
            let mut e = EventData::new(EVENT_ITEM_ONHIT);
            e.creator = creator;
            e.target = target;
            e.objects = vec![creator, item];
            e.ints = vec![id, power];
            // `AddEventDeltaTime(0, 0, item, item, 10, ev)` (0x00758210): due now, behind the events due with it, and
            // waiting while the world is held. A delay of 0 is always below a day, so the call never refuses.
            self.world.add_event_delta_time(item, 0, 0, e, None);
        }
        // The raise recurses over the runes (+0x4BC) after the item's own events are posted: the post loop at 0x007581D0 ends
        // (0x007581E3, the post `CALL` at 0x00758210) before the rune loop at 0x0075824B, so the item's events run first among those due together.
        for rune in self.runes_of(item) {
            self.item_on_hit(creator, target, rune);
        }
    }

    /// AddItemProperty, RemoveItemProperty, GetItemPropertyPower and GetItemProperties.
    pub(crate) fn item_property_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            ADD_ITEM_PROPERTY => self.add_item_property_command(m),
            REMOVE_ITEM_PROPERTY => self.remove_item_property_command(m),
            GET_ITEM_PROPERTY_POWER => self.get_item_property_power(m),
            _ => self.get_item_properties(m),
        }
    }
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
    swing: &crate::game::combat::attack::combat_data::Swing,
    ranged: bool,
) {
    for (hand, h) in swing.hands.iter().enumerate() {
        let missed = matches!(h.result, 0 | crate::game::combat::attack::RESULT_MISS) || (ranged && h.result == 5);
        if missed || (ranged && hand > 0) {
            continue;
        }
        let held = |f: &Functions<'_>, c: u32, slot: i32| {
            f.world
                .get(c)
                .and_then(|o| o.equipped.get(&slot).copied())
                .filter(|i| f.item(*i).is_some())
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
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::items::item_props_tests_support::tests::{
        MODIFY_PROPERTY, Tables, made_by, power_of, rune, shown, unworn, worn,
    };
    use crate::world::World;
    use crate::world::game::Data;

    /// Item taken off (`RemoveCreatedEffects` 0x00757B90, its `ClearPropertyEffectIds` 0x00753BE0 at 0x00757C53): every
    /// property's kept effect id (+0x6BC) is -1 (0x00753C1E).
    #[test]
    fn clear_property_effect_ids_forgets_every_effect_id() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1), (13, 2), (10, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.unapply_item_properties(hero, item);
        assert_eq!(f.item(item).unwrap().props.property_effects, [-1, -1, -1]);
    }

    /// The same: every property's visual id (+0x6CC) is -1 (0x00753C40), the passive's and the shown on-hit one's.
    #[test]
    fn clear_property_effect_ids_forgets_every_visual_id() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1), (13, 2), (10, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_passive_property_vfx(item, item, 0, 12);
        f.apply_property_vfx(item, item, 2, 10, 3);
        assert!(f.property_vfx_id(item, 0) > 0 && f.property_vfx_id(item, 2) > 0);
        f.unapply_item_properties(hero, item);
        assert_eq!(f.item(item).unwrap().property_vfx.effects, [-1, -1, -1]);
    }

    /// Only the two id lists are written: the properties and their powers (+0x680, +0x69C) stay.
    #[test]
    fn clear_property_effect_ids_keeps_the_properties_and_powers() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1), (13, 2), (10, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_passive_property_vfx(item, item, 0, 12);
        f.unapply_item_properties(hero, item);
        assert_eq!(f.item_properties(item), [(12, 1), (13, 2), (10, 3)]);
    }

    /// `CCItem::RemoveProperty` 0x007562E0: an id the property list (+0x680) lacks fails Contains (the JZ at 0x0075631F)
    /// and none of the four lists is touched.
    #[test]
    fn remove_property_0x007562e0_of_an_id_the_item_lacks_touches_no_list() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 1), (12, 2)]);
        w.get_mut(item).unwrap().item.as_mut().unwrap().property_vfx.effects = vec![200, 201];
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(!f.remove_item_property(item, 14));
        let i = f.item(item).unwrap();
        assert_eq!(i.props.properties, [13, 12]);
        assert_eq!(i.props.powers, [1, 2]);
        assert_eq!(i.props.property_effects, [100, 101]);
        assert_eq!(i.property_vfx.effects, [200, 201]);
    }

    /// `CCItem::RemoveProperty` 0x007562E0: IndexOf (0x0075633A) gives the first entry with the id; the later ones move up
    /// and a second entry of the id stays with its own power and effect id.
    #[test]
    fn remove_property_0x007562e0_removes_only_the_first_entry_with_the_id() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 1), (12, 2), (13, 3)]);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.remove_item_property(item, 13));
        assert_eq!(f.item_properties(item), [(12, 2), (13, 3)]);
        assert_eq!(f.item(item).unwrap().props.property_effects, [101, 102]);
    }

    /// `CCItem::RemoveProperty` 0x007562E0: the one index comes out of the ids (+0x680, 0x00756354), the powers (+0x69C,
    /// 0x00756373) and both effect-id lists (+0x6B8 at 0x00756388, +0x6C8 at 0x00756394), so they stay aligned.
    #[test]
    fn remove_property_0x007562e0_removes_the_index_from_all_four_lists() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 1), (12, 2), (14, 3)]);
        w.get_mut(item).unwrap().item.as_mut().unwrap().property_vfx.effects = vec![200, 201, 202];
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.remove_item_property(item, 12));
        let i = f.item(item).unwrap();
        assert_eq!(i.props.properties, [13, 14]);
        assert_eq!(i.props.powers, [1, 3]);
        assert_eq!(i.props.property_effects, [100, 102]);
        assert_eq!(i.property_vfx.effects, [200, 202]);
    }

    /// One queued event as (receiver, kind, creator, target, objects, ints).
    type OnHit = (u32, i32, u32, u32, Vec<u32>, Vec<i32>);

    /// The events one blow of an unworn item with the properties queues, the hero the creator and a new creature the one
    /// struck: (the hero, the item, the events in the order queued).
    fn on_hit_events(props: &[(i32, i32)]) -> (u32, u32, Vec<OnHit>) {
        let mut w = World::default();
        let (hero, item_id) = unworn(&mut w, props);
        let area = w.get(hero).unwrap().area;
        let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.world.take_due_for_test();
        f.item_on_hit(hero, target, item_id);
        let events = f
            .world
            .take_due_for_test()
            .into_iter()
            .map(|(to, e)| (to, e.kind, e.creator, e.target, e.objects, e.ints))
            .collect();
        (hero, item_id, events)
    }

    /// `CCItem::BuildOnHitEvents` 0x00757FC0: one EVENT_TYPE_ITEM_ONHIT for each entry whose IPType is 2 (the CMP at
    /// 0x00758089); a passive entry (12) and one whose row the table lacks (99, IPType read as 0) build none.
    #[test]
    fn build_on_hit_events_0x00757fc0_builds_one_event_for_each_on_hit_entry() {
        let (_, item, events) = on_hit_events(&[(12, 1), (10, 3), (99, 4), (13, 2)]);
        let built: Vec<(u32, i32, i32)> = events.iter().map(|e| (e.0, e.1, e.5[0])).collect();
        assert_eq!(built, [(item, EVENT_ITEM_ONHIT, 10), (item, EVENT_ITEM_ONHIT, 13)]);
    }

    /// The event's creator (+0x24, 0x007580CD) is the one passed in and its target (+0x28, 0x0075813E) the struck creature.
    #[test]
    fn build_on_hit_events_0x00757fc0_sets_the_creator_and_the_struck_target() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(10, 3)]);
        let area = w.get(hero).unwrap().area;
        let attacker = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.world.take_due_for_test();
        f.item_on_hit(attacker, target, item);
        let events = f.world.take_due_for_test();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1.creator, attacker);
        assert_eq!(events[0].1.target, target);
    }

    /// Object 0 is the creator (0x007580D0), object 1 the item's own id (0x0075812E).
    #[test]
    fn build_on_hit_events_0x00757fc0_objects_are_the_creator_then_the_item() {
        let (hero, item, events) = on_hit_events(&[(10, 3)]);
        assert_eq!(events[0].4, [hero, item]);
    }

    /// Int 0 is the id (0x007580DA), int 1 the power at its index (+0x69C, 0x00758118), and there is no int 2.
    #[test]
    fn build_on_hit_events_0x00757fc0_ints_are_the_id_and_its_power_only() {
        let (_, _, events) = on_hit_events(&[(12, 9), (11, 7)]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].5, [11, 7]);
    }

    /// An on-hit id listed twice builds an event for each entry, in list order, each with its own power (no dedup in the
    /// loop 0x00758046 to 0x0075815B).
    #[test]
    fn build_on_hit_events_0x00757fc0_an_id_listed_twice_builds_two_events() {
        let (_, _, events) = on_hit_events(&[(10, 3), (11, 1), (10, 5)]);
        let ints: Vec<Vec<i32>> = events.into_iter().map(|e| e.5).collect();
        assert_eq!(ints, [vec![10, 3], vec![11, 1], vec![10, 5]]);
    }

    /// A creature to be struck, in the hero's area.
    fn struck(w: &mut World) -> u32 {
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
        // What the setup queued is not the blow's.
        w.take_due_for_test();
        target
    }

    /// `CCItem::QueueOnHitEvents` 0x00758180: every event built is queued to the item itself (the receiver of
    /// `AddEventDeltaTime` at 0x00758210).
    #[test]
    fn queue_on_hit_events_0x00758180_queues_each_event_to_the_item() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(10, 1), (13, 2)]);
        let target = struck(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.item_on_hit(hero, target, item);
        let to: Vec<u32> = f.world.take_due_for_test().into_iter().map(|(to, _)| to).collect();
        assert_eq!(to, [item, item]);
    }

    /// Due now (days 0, milliseconds 0: AddEventNow), the events go behind the ones already due at the time, in the order
    /// built.
    #[test]
    fn queue_on_hit_events_0x00758180_goes_behind_the_events_already_due() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(10, 1), (13, 2)]);
        let target = struck(&mut w);
        let at = w.now;
        w.queue_to(
            hero,
            crate::scripting::events::Queued {
                at,
                event: EventData::new(1),
                script: None,
            },
        );
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.item_on_hit(hero, target, item);
        let order: Vec<(u32, i32)> = f
            .world
            .take_due_for_test()
            .into_iter()
            .map(|(to, e)| (to, e.ints.first().copied().unwrap_or(0)))
            .collect();
        assert_eq!(order, [(hero, 0), (item, 10), (item, 13)]);
    }

    /// Posted through `AddEventDeltaTime` (0x00758210), the events wait while the world is held and are delivered once it
    /// is not.
    #[test]
    fn queue_on_hit_events_0x00758180_waits_while_the_world_is_held() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(10, 1)]);
        let target = struck(&mut w);
        w.take_due_for_test();
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.world.set_held(true);
        f.item_on_hit(hero, target, item);
        assert!(f.world.next_due_to().is_none());
        assert_eq!(f.world.waiting(), 1);
        f.world.set_held(false);
        let (to, q) = f.world.next_due_to().unwrap();
        assert_eq!((to, q.event.kind), (item, EVENT_ITEM_ONHIT));
    }

    /// After the item's own events, each rune slot that is an item is queued the same way (0x00758288), with the same
    /// creator and target, a rune's own runes included, in slot order.
    #[test]
    fn queue_on_hit_events_0x00758180_recurses_over_the_runes_after_the_items_own() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(10, 1)]);
        let first = rune(&mut w, item, &[(11, 2)]);
        let nested = rune(&mut w, first, &[(13, 3)]);
        let second = rune(&mut w, item, &[(10, 4)]);
        let target = struck(&mut w);
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.item_on_hit(hero, target, item);
        let events: Vec<(u32, u32, u32, Vec<i32>)> = f
            .world
            .take_due_for_test()
            .into_iter()
            .map(|(to, e)| (to, e.creator, e.target, e.ints))
            .collect();
        assert_eq!(
            events,
            [
                (item, hero, target, vec![10, 1]),
                (first, hero, target, vec![11, 2]),
                (nested, hero, target, vec![13, 3]),
                (second, hero, target, vec![10, 4]),
            ]
        );
    }

    /// A rune slot whose id is no item (`GetItemById` null, the JZ at 0x0075827A) is passed over; the later slots are
    /// still queued.
    #[test]
    fn queue_on_hit_events_0x00758180_passes_over_a_rune_that_is_no_item() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(10, 1)]);
        let target = struck(&mut w);
        w.get_mut(item).unwrap().item.as_mut().unwrap().runes.push(target);
        let later = rune(&mut w, item, &[(11, 2)]);
        w.take_due_for_test();
        let data = Tables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.item_on_hit(hero, target, item);
        let to: Vec<u32> = f.world.take_due_for_test().into_iter().map(|(to, _)| to).collect();
        assert_eq!(to, [item, later]);
    }

    /// Fixture rows of itemprps for `CCItem::ApplyProperty` 0x00759190: 20 to 23 and 26 passive, 24 on hit, 25 a
    /// restriction (IPType 3). 20 has every column (`ScalingVector` "Float1"); 21 and 22 floats only, scaled by "FLOAT0"
    /// and by a name that is no float; 23 a visual and no `Effect`; 26 an `Effect` and nothing else.
    struct ApplyTables;

    impl Data for ApplyTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != ITEM_PROPERTIES {
                return None;
            }
            match (column, row) {
                ("IPType", 20..=23 | 26) => Some(IP_PASSIVE),
                ("IPType", 24) => Some(IP_ON_HIT),
                ("IPType", 25) => Some(3),
                ("Effect", 20..=22 | 24..=26) => Some(MODIFY_PROPERTY),
                ("Int0", 20) => Some(3),
                ("Int1", 20) => Some(4),
                ("VFX", 20) => Some(6000),
                ("VFX", 23) => Some(6001),
                ("VFX", 24) => Some(6002),
                ("VFX", 25) => Some(6003),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table == ITEM_PROPERTIES, column, row) {
                (true, "Float0", 20..=22) => Some(1.5),
                (true, "Float1", 20..=22) => Some(2.0),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            match (table == ITEM_PROPERTIES, column, row) {
                (true, "ScalingVector", 20) => Some("Float1".into()),
                (true, "ScalingVector", 21) => Some("FLOAT0".into()),
                (true, "ScalingVector", 22) => Some("power".into()),
                (true, "ScalingVector", 26) => Some("float0".into()),
                _ => None,
            }
        }
    }

    /// An item worn by the hero with the properties, its stale effect ids 100 and on kept, but nothing on the hero; a rune
    /// with `rune_props` in its first slot where given. The item's properties (its runes' too) are then applied, as an
    /// equip does (`ApplyProperties` 0x00759A40 calling `ApplyProperty` for each entry): (the world, the hero, the item,
    /// the rune).
    fn applied(props: &[(i32, i32)], rune_props: Option<&[(i32, i32)]>) -> (World, u32, u32, u32) {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, props);
        w.get_mut(hero).unwrap().effects.clear();
        let r = rune_props.map_or(crate::scripting::value::OBJECT_INVALID, |p| rune(&mut w, item, p));
        let data = ApplyTables;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.apply_item_properties(hero, item);
        (w, hero, item, r)
    }

    /// The effect on the hero whose id the item keeps at an index.
    fn kept_effect(w: &World, hero: u32, item: u32, at: usize) -> EffectData {
        let id = w.get(item).unwrap().item.as_ref().unwrap().props.property_effects[at];
        w.get(hero)
            .unwrap()
            .effects
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .unwrap()
    }

    /// `CCItem::ApplyProperty` 0x00759190: a passive property with an `Effect` (the JZ at 0x007592C7 not taken) puts an
    /// effect of that type on the wearer (0x0075949C), created by the outer item (0x00759314), duration type 4 (0x0075931B).
    #[test]
    fn apply_property_0x00759190_puts_a_passive_effect_on_the_wearer_by_the_item() {
        let (w, hero, item, _) = applied(&[(20, 2)], None);
        assert_eq!(made_by(&w, hero, item).len(), 1);
        let e = kept_effect(&w, hero, item, 0);
        assert_eq!(
            (e.kind, e.creator, e.duration_type),
            (MODIFY_PROPERTY, item, DURATION_EQUIPPED)
        );
    }

    /// Its ints are the row's `Int0` and `Int1` (0x0075945F, 0x0075946D) and its floats `Float0` and `Float1`, 0 where the
    /// row lacks one (the FLDZ at 0x00759319).
    #[test]
    fn apply_property_0x00759190_effect_ints_and_floats_are_the_rows() {
        let (w, hero, item, _) = applied(&[(20, 1)], None);
        let e = kept_effect(&w, hero, item, 0);
        assert_eq!(e.ints, [3, 4]);
        assert_eq!(e.floats, [1.5, 2.0]);
        let (w, hero, item, _) = applied(&[(26, 5)], None);
        let e = kept_effect(&w, hero, item, 0);
        assert_eq!(e.ints, [0, 0]);
        assert_eq!(e.floats, [0.0, 0.0]);
    }

    /// The lowercased `ScalingVector` (0x007593B3) names the float the power multiplies: "float0" float 0 (0x007593DA),
    /// "float1" float 1 (0x00759419), whatever their case; any other name leaves both as the row has them.
    #[test]
    fn apply_property_0x00759190_scaling_vector_names_the_float_the_power_multiplies() {
        let floats = |id| {
            let (w, hero, item, _) = applied(&[(id, 2)], None);
            kept_effect(&w, hero, item, 0).floats
        };
        assert_eq!(floats(20), [1.5, 4.0]);
        assert_eq!(floats(21), [3.0, 2.0]);
        assert_eq!(floats(22), [1.5, 2.0]);
    }

    /// The effect's id is kept at the index (`SetPropertyEffectId` at 0x007594C7); a passive row with no `Effect` keeps -1
    /// there (0x007592B5), over the stale id the item had.
    #[test]
    fn apply_property_0x00759190_keeps_the_effect_id_or_minus_one_at_the_index() {
        let (w, hero, item, _) = applied(&[(20, 2), (23, 1)], None);
        let ids = w
            .get(item)
            .unwrap()
            .item
            .as_ref()
            .unwrap()
            .props
            .property_effects
            .clone();
        assert_eq!(made_by(&w, hero, item), [ids[0]]);
        assert_ne!(ids[0], 100);
        assert_eq!(ids[1], -1);
    }

    /// A passive row with a `VFX` (0x007594F0) gets a visual effect (type 4, 0x0075950F), duration type 4, its int 0 the
    /// row (0x00759539), its ability the property (+0x44, 0x00759545), its creator the outer item (0x0075954F).
    #[test]
    fn apply_property_0x00759190_puts_a_passive_visual_on_the_item() {
        let (w, _, item, _) = applied(&[(20, 2)], None);
        let effects = &w.get(item).unwrap().effects;
        assert_eq!(effects.len(), 1);
        let e = &effects[0];
        assert_eq!(e.kind, crate::game::effects::TYPE_VISUAL_EFFECT);
        assert_eq!(e.duration_type, DURATION_EQUIPPED);
        assert_eq!(e.ints, [6000]);
        assert_eq!((e.ability, e.creator), (20, item));
    }

    /// The visual goes in the holder of the item whose list the property is in (0x0075955B, `this`): a rune's own, created
    /// by the outer item; its id, or -1 where the row has no `VFX`, is kept in that item's list (0x0075956E).
    #[test]
    fn apply_property_0x00759190_puts_a_runes_visual_on_the_rune_and_keeps_its_id() {
        let (w, hero, item, r) = applied(&[], Some(&[(20, 2), (26, 1)]));
        assert!(w.get(item).unwrap().effects.is_empty());
        let on_rune = &w.get(r).unwrap().effects;
        assert_eq!(on_rune.len(), 1);
        assert_eq!((on_rune[0].ability, on_rune[0].creator), (20, item));
        let kept = &w.get(r).unwrap().item.as_ref().unwrap().property_vfx.effects;
        assert_eq!(kept[..], [on_rune[0].id, -1]);
        assert_eq!(
            made_by(&w, hero, item).len(),
            2,
            "the rune's effects are the outer item's"
        );
    }

    /// An on-hit row (IPType 2, 0x00759252) only goes to `ApplyPropertyVfx` (0x00759299): no effect on the wearer, though
    /// it has an `Effect`, and the stale effect id stays; its visual is the one shown.
    #[test]
    fn apply_property_0x00759190_on_hit_only_applies_its_visual() {
        let (w, hero, item, _) = applied(&[(24, 3)], None);
        assert!(w.get(hero).unwrap().effects.is_empty());
        let i = w.get(item).unwrap().item.as_ref().unwrap();
        assert_eq!(i.props.property_effects, [100]);
        assert_eq!(i.property_vfx.current, 24);
        assert_eq!(shown(&w, item), [24]);
    }

    /// Any other IPType (3 here; the JNZ at 0x00759255) does nothing: no effect, no visual, no id written.
    #[test]
    fn apply_property_0x00759190_of_another_ip_type_does_nothing() {
        let (w, hero, item, _) = applied(&[(25, 1)], None);
        assert!(w.get(hero).unwrap().effects.is_empty());
        assert!(w.get(item).unwrap().effects.is_empty());
        let i = w.get(item).unwrap().item.as_ref().unwrap();
        assert_eq!(i.props.property_effects, [100]);
        assert!(i.property_vfx.effects.iter().all(|&id| id == -1));
    }

    /// GETITEMPROPERTYPOWER 0x00665570: an id the item and its runes have no entry for pushes 0 (the default stored at
    /// 0x006655D4, the sum adding nothing).
    #[test]
    fn getitempropertypower_0x00665570_an_id_not_held_pushes_zero() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 2)]);
        rune(&mut w, item, &[(12, 4)]);
        let mut f = Functions::new(&mut w);
        assert_eq!(power_of(&mut f, item, 7, 0), 0);
        assert_eq!(power_of(&mut f, item, 7, 1), 0);
    }
}
