//! Whether a creature can use an item: `CCCreature::ForScript_CanUseItem` (0x006AE8B0, DAOLib dev/script_commands/item_prop.md,
//! "CanUseItem"), what command 812 and the interface's `CreatureCanUseItem` (0x00715180) ask, and what it is made of, which
//! the tooltip's lines ask too (`ui/requirements.rs`).
//!
//! Its tail (0x006AEB7C..0x006AEC0C) asks two more things: that the item's `EquippableSlots` (0 for none, as `CItem::GetEquippableSlots`
//! 0x00A66440 answers where the column is missing) share a bit with the creature's available slots (`HasEquippableSlotMatch`
//! 0x0069F110; +0xCB0, which `CCCreature::LoadEquipmentLayout` 0x006A3EB0 reads from `equipmentlayout` at the end of the creature's
//! load, 0x006AC064), and that the item's stack is not used in full by others: fewer creatures holding a place for it (+0x6EC) than its
//! stack, or this one among them. The places are made at an item ability's pending step and let go at its end (below).

use super::{BITM_BASE, ITEM_PROPERTIES, MATERIAL_RULES, MATERIAL_TYPES};
use crate::game::combat::{TOTAL, read_unsigned};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// `itemprps.IPType` of a restriction ("Required: ...").
pub const RESTRICTION: i32 = 3;
/// The event a restriction's script is run on.
const EVENT_RESTRICTION: i32 = 70;
/// The state `SetCanUseItem` writes (creature +0xC70).
const CAN_USE_ITEM: &str = "can_use_item";
/// `ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS`'s row of `globals` (`PUSH 0x12` at 0x00755E60; 10000 in the shipped table).
pub(crate) const IGNORE_REQUIREMENTS_ROW: i32 = 18;
/// globals.gda's `Value` column, by the hash `CRules::GetGlobalFloat` is given (`PUSH 0x3FC13DE1` at 0x00755E5B).
pub(crate) const GLOBAL_VALUE_COLUMN: i32 = 0x3FC1_3DE1;

/// `CCItem::IgnoresRequirements` (0x00755E50): whether the item's properties (+0x680) hold the global
/// `ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS` (`CRules::GetGlobalFloat(0x12, Value, 0.0)` truncated by `_ftol2_sse`, 0x00755E6C).
pub fn ignores_requirements(d: Option<&dyn Data>, properties: &[i32]) -> bool {
    let property = crate::global_float(d, IGNORE_REQUIREMENTS_ROW, GLOBAL_VALUE_COLUMN, 0.0) as i32;
    properties.contains(&property)
}
/// `equipmentlayout`, GDA table 161 (`CCCreature::LoadEquipmentLayout` 0x006A3EB0).
const EQUIPMENT_LAYOUT: i32 = 161;
/// `INVALID_ITEM_ABILITY`, an item's ability when it has none (the immediate 0x30D40 of `CCItem::InitDefaults` 0x00752ECC
/// and of `CCItem::ReadFields` 0x007575EF).
pub const NO_ITEM_ABILITY: i32 = 200_000;
/// Combat Magic (0x427F).
const COMBAT_MAGIC: i32 = 17_023;

/// `CCItem::GetRequirementCount` (0x007531C0): none without a first `ReqProp`, two with a second.
pub fn requirement_count(d: &dyn Data, base_item: i32) -> usize {
    let property = |c: &str| d.m2da_int(BITM_BASE, c, base_item, "").unwrap_or(0);
    match (property("ReqProp1"), property("ReqProp2")) {
        (0, _) => 0,
        (_, 0) => 1,
        _ => 2,
    }
}

/// `CCItem::GetRequirement` (0x00755270): the base item's `ReqProp<n>` and its value, raised by the material's `materialrules`
/// `ReqProp1Mod`, for the second requirement too (0x00755333); and strength read as magic (property 4) where the creature has
/// Combat Magic and its strength is below its magic (0x00755411). `creature` says what it has and its properties' totals, none
/// for the item alone.
pub fn item_requirement(
    d: &dyn Data,
    base_item: i32,
    material: i32,
    index: usize,
    creature: Option<(&dyn Fn(i32) -> bool, &dyn Fn(i32) -> f32)>,
) -> (i32, f32) {
    let (property, value) = [("ReqProp1", "ReqProp1Val"), ("ReqProp2", "ReqProp2Val")][index];
    let mut property = d.m2da_int(BITM_BASE, property, base_item, "").unwrap_or(0);
    let mut value = d.m2da_float(BITM_BASE, value, base_item, "").unwrap_or(0.0);
    let rule = d.m2da_int(MATERIAL_TYPES, "Material", material, "").unwrap_or(0);
    if rule != 0 {
        value += d.m2da_float(MATERIAL_RULES, "ReqProp1Mod", rule, "").unwrap_or(0.0);
    }
    if let Some((has, total)) = creature
        && property == 1
        && has(COMBAT_MAGIC)
        && total(1) < total(4)
    {
        property = 4;
    }
    (property, value)
}

/// `CCCreature::MeetsItemRequirement` (0x006ACEB0): enforced only on a creature of its party's pool, which passes with a value
/// below 1e-6 or at least the requirement.
pub fn meets_item_requirement(total: f32, value: f32, in_pool: bool) -> bool {
    !in_pool || total < 1e-6 || value <= total
}

/// What `CCCreature::LoadEquipmentLayout` (0x006A3EB0, from the end of `CCCreature::Load` 0x006AC064) gives a creature from the
/// `equipmentlayout` table: its available equipment slots (+0xCB0), its layout (+0x634) and whether weapon sets may be
/// switched (+0x644).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentLayout {
    /// `AvailableEquipmentSlots`, a mask; all of them (-1) as the constructor leaves it (0x006BA6EE).
    pub available_slots: i32,
    /// `Layout` (0x35A753C0), 0 as the constructor leaves it (0x006BA20D, EBX).
    pub layout: u32,
    /// `EnableWeaponSets != 0` (0xAF79BA5C, the SETNZ at 0x006A3F9F), true as the constructor leaves it (0x006BA221).
    pub can_switch_weapon_sets: bool,
}

impl Default for EquipmentLayout {
    fn default() -> Self {
        Self {
            available_slots: -1,
            layout: 0,
            can_switch_weapon_sets: true,
        }
    }
}

/// A creature's layout: the table's rows in order, the first row and every row whose `Tag` is the creature's own (as strings,
/// case and all) giving `Layout`, `EnableWeaponSets` and `AvailableEquipmentSlots` (0x006A3F8F, 0x006A3FA9): the last of them
/// stands, each column that is missing leaving the value before. No table leaves it as the constructor made it.
pub fn equipment_layout(d: &dyn Data, tag: &str) -> EquipmentLayout {
    let mut layout = EquipmentLayout::default();
    for index in 0..d.m2da_rows(EQUIPMENT_LAYOUT, "").unwrap_or(0) {
        let Some(row) = d.m2da_row_id(EQUIPMENT_LAYOUT, index, "") else {
            continue;
        };
        if index == 0
            || d.m2da_string(EQUIPMENT_LAYOUT, "Tag", row, "")
                .is_some_and(|t| t == tag)
        {
            if let Some(v) = d.m2da_int(EQUIPMENT_LAYOUT, "Layout", row, "") {
                layout.layout = v as u32;
            }
            if let Some(v) = d.m2da_int(EQUIPMENT_LAYOUT, "EnableWeaponSets", row, "") {
                layout.can_switch_weapon_sets = v != 0;
            }
            if let Some(v) = d.m2da_int(EQUIPMENT_LAYOUT, "AvailableEquipmentSlots", row, "") {
                layout.available_slots = v;
            }
        }
    }
    layout
}

/// A creature's available equipment slots, a mask (+0xCB0): [`equipment_layout`]'s.
pub fn available_slots(d: &dyn Data, tag: &str) -> i32 {
    equipment_layout(d, tag).available_slots // 0x006A3EB0, called at the end of Load (0x006AC064)
}

/// The tail's slot test (0x006AEB82..0x006AEB97): an item with no equippable slot is not asked; else one of them must be among the
/// creature's available ones (`HasEquippableSlotMatch`, 0x0069F110).
pub fn slot_fits(item_slots: i32, available: i32) -> bool {
    item_slots == 0 || item_slots & available != 0
}

/// The tail's stack test (0x006AEBDD..0x006AEC0A): a stack with fewer places held than items is free to any; a full one only to the
/// creatures holding a place (`CCItem::HasReservation` 0x006AE360: the creature is in the item's +0x6EC list).
pub fn stack_free_to(stack: i32, reservations: &[u32], creature: u32) -> bool {
    (reservations.len() as i64) < i64::from(stack) || reservations.contains(&creature)
}

/// An item's restriction asked of a creature (0x006AEA10..0x006AEB4C, as `MeetsItemPropertyCondition` 0x006ACF60): the creature's
/// +0xC70 cleared, the row's `ConditionScript` run on it at once with event 70 (object 0 the item, object 1 the creature, int 0
/// the property), and what the script set with SetCanUseItem answered. A script that does not load leaves it 0.
///
/// The event goes through `CCObject::DeliverEventScript` (0x006985F0, the call at 0x006AD0D3; [`Functions::deliver`]): a
/// creature that has switched event 70 off, or a row with no script name, runs nothing and the answer stays 0; the event's
/// target, left none, becomes the creature; and the creature's listeners for event 70 are told after the script.
///
/// Not ported: the exe answers false with no `itemprps` table (0x006ACFAF, the install always has it) and for an index
/// past the item's property list (0x006ACFDB; `GetItemRequirements` 0x00715440 walks the item's own list, and Paragon
/// passes the property's id from that list, not an index).
pub fn item_restriction_answer(f: &mut Functions<'_>, creature: u32, item: u32, property: i32) -> i32 {
    if let Some(o) = f.world.get_mut(creature) {
        o.state.insert(CAN_USE_ITEM, 0);
    }
    let script = f
        .data
        .and_then(|d| d.m2da_string(ITEM_PROPERTIES, "ConditionScript", property, ""))
        .unwrap_or_default();
    // With no script runner nothing can run (the core's tests ask with none); `deliver` would report it.
    if f.scripts.is_some() {
        let mut e = EventData::new(EVENT_RESTRICTION);
        e.creator = creature;
        e.objects = vec![item, creature];
        e.ints = vec![property];
        if let Err(error) = f.deliver(creature, e, &script) {
            f.log.push(format!("an item's restriction: {error}"));
        }
    }
    f.world
        .get(creature)
        .and_then(|o| o.state.get(CAN_USE_ITEM).copied())
        .unwrap_or(0)
}

/// `CCCreature::MeetsItemPropertyCondition` (0x006ACF60), the interface's question for one of an item's restrictions
/// (`GuiFSCommand::GetItemRequirements` 0x00715440): [`item_restriction_answer`], passing only where the script set exactly 1
/// (the `CMP [EBP+0xC70], 1` / SETZ at 0x006AD0E6); a 0, another value or a script that does not load fails.
pub fn meets_item_property_condition(f: &mut Functions<'_>, creature: u32, item: u32, property: i32) -> bool {
    item_restriction_answer(f, creature, item, property) == 1
}

/// Whether the quickbar's lock keeps a creature from an item with an ability (0x006AE93B): the bar locked (`LockQuickslotBar`, its
/// party data's byte, which `CCCreatureStats::IsQuickbarLocked` 0x0071A1D0 answers, 0 for a creature with no party data), unless it may change its equipment (creature +0x5F4, `SetCanChangeEquipment`).
pub fn quickbar_locked_out(world: &crate::world::World, creature: u32) -> bool {
    let can_change = world
        .get(creature)
        .and_then(|o| o.state.get("can_change_equipment").copied())
        .unwrap_or(1)
        != 0;
    !can_change && world.interface.quickbars.get(&creature).is_some_and(|b| b.locked)
}

/// Whether an item has an ability for the party's item abilities (`party/item_abilities.rs`). Not the lock's test, which
/// holds every value but [`NO_ITEM_ABILITY`] (0x006AE916).
pub fn has_item_ability(ability: i32) -> bool {
    ability >= 0 && ability != NO_ITEM_ABILITY
}

impl Functions<'_> {
    /// `CCCreature::ForScript_CanUseItem` (0x006AE8B0), its steps in order: no creature or no item, or a damaged item, fails; an
    /// item with an ability under a locked quickbar; the base item's requirements unless the item ignores them; each
    /// restriction's script, which fails on a 0 (0x006AEB4C); then the tail, [`slot_fits`] and [`stack_free_to`].
    ///
    /// Not ported: the restrictions skipped with no `itemprps` table (0x006AE99B, the install always has it); the
    /// default element read for an index past the property list (0x006AE9F8, only if a restriction's script shortened
    /// the list mid-loop: the count is fixed at 0x006AE9C3, and the list is copied here before the loop); the null
    /// check of the event's allocation (0x006AEA8F, C++ storage).
    pub(crate) fn can_use_item(&mut self, creature: u32, item: u32) -> bool {
        if self.world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
            return false;
        }
        let Some(i) = self.item(item) else {
            return false;
        };
        let (damaged, ability, base, material) = (i.damaged, i.ability, i.base_item, i.material);
        let properties = i.props.properties.clone();
        // Only the one value is no ability here (`CMP EAX, 0x30D40` at 0x006AE916): any other, a negative one too, is held by the lock.
        if damaged || (ability != NO_ITEM_ABILITY && quickbar_locked_out(self.world, creature)) {
            return false;
        }
        let Some(d) = self.data else {
            return true;
        };
        if !ignores_requirements(Some(d), &properties) {
            let in_pool = crate::game::party::membership::in_pool(self.world, creature);
            for index in 0..requirement_count(d, base) {
                let has_magic = self
                    .world
                    .get(creature)
                    .is_some_and(|o| o.abilities.contains(&COMBAT_MAGIC));
                let strength = self.property(creature, 1, TOTAL).unwrap_or(0.0);
                let magic = self.property(creature, 4, TOTAL).unwrap_or(0.0);
                let has = |a: i32| a == COMBAT_MAGIC && has_magic;
                let total = |p: i32| if p == 1 { strength } else { magic };
                let (property, value) = item_requirement(d, base, material, index, Some((&has, &total)));
                let total = self.property(creature, property, TOTAL).unwrap_or(0.0);
                if !meets_item_requirement(total, value, in_pool) {
                    return false;
                }
            }
        }
        for property in properties {
            if d.m2da_int(ITEM_PROPERTIES, "IPType", property, "") == Some(RESTRICTION)
                && item_restriction_answer(self, creature, item, property) == 0
            {
                return false;
            }
        }
        // The tail: a slot the creature can equip it in, then a stack not used in full by others (0x006AEB7C).
        let tag = self.world.get(creature).map_or("", |o| o.tag.as_str());
        let item_slots = self.base_column(item, "EquippableSlots").unwrap_or(0);
        slot_fits(item_slots, available_slots(d, tag))
            && self
                .item(item)
                .is_some_and(|i| stack_free_to(i.stack, &i.reservations, creature))
    }

    /// `GuiFSCommand::CreatureCanUseItem` 0x00715180, the interface's "<creature> <item>": [`Self::can_use_item`], the number
    /// 1 or 0 the movie gets back (type 3, the byte widened, 0x0071527D..0x00715297). Both ids come in turn from one wide
    /// stringstream's `operator>>` ([`read_unsigned`], 0x00715230 and 0x00715246), each preset 0xFFFFFFFF (0x00715228 and
    /// 0x0071523E), which `operator>>` leaves as it is when it finds no number: 0xFFFFFFFF is no object, so no answer. The
    /// creature is any object of the world of type creature (`CClientExoApp::GetCreatureById` 0x005D58C0), the item any of
    /// type item (`GetItemById` 0x005D5870, which asks the type byte alone, 0x005D589F); either missing, no answer
    /// (0x0071526F, 0x00715273).
    pub fn creature_can_use_item(&mut self, args: &str) -> Option<bool> {
        let mut rest = args;
        let creature = read_unsigned(&mut rest)?;
        let item = read_unsigned(&mut rest)?;
        let is = |id: u32, kind: ObjectType| self.world.get(id).is_some_and(|o| o.kind == kind);
        (is(creature, ObjectType::Creature) && is(item, ObjectType::Item)).then(|| self.can_use_item(creature, item))
    }
}

/// `properties` (GDA table 0x62, the immediate at 0x0071569C), whose rows name a requirement's property.
pub const PROPERTIES: i32 = 98;
/// "Requires", the head of a requirement's line (the string id at 0x00715543).
pub const REQUIRES: i32 = 0x5213A;
/// `properties.NameStrID`'s hash (0x007156BB).
pub const PROPERTY_NAME: u32 = 0xAFEA_8EFB;
/// `properties.Label`'s hash, for a property with no name (0x007156EE).
pub const PROPERTY_LABEL: u32 = 0x1F87_2A59;
/// `itemprps.IPType`'s hash (0x00715937).
pub const ITEM_PROPERTY_TYPE: u32 = 0x4FE5_E973;
/// `itemprps`' name column's hash, a restriction's text (0x00715995).
pub const ITEM_PROPERTY_NAME: u32 = 0xB133_F6F9;
/// `itemprps`' label column's hash, for a restriction with no name (0x007159EF).
pub const ITEM_PROPERTY_LABEL: u32 = 0xB49C_A166;
/// The line `GetItemRequirements` ends with for a creature that has no slot the item goes in (the wide string at
/// 0x00B16B08, appended at 0x00715BD6).
pub const CANNOT_EQUIP_ON_CREATURE: &str = "0;CANNOT_EQUIP_ON_CREATURE;";

/// The creature `GuiFSCommand::GetItemRequirements` (0x00715440) is asked for: the party member, whether it is of its
/// party's pool (as `MeetsItemRequirement` 0x006ACEB0 asks), and the answer of a restriction's script by the property
/// (`MeetsItemPropertyCondition` 0x006ACF60).
pub struct RequirementsCreature<'a> {
    pub member: &'a crate::gui::views::Member,
    pub in_pool: bool,
    pub condition: &'a dyn Fn(i32) -> bool,
}

/// `GuiFSCommand::GetItemRequirements` 0x00715440's ids: the item, then the creature, each read in turn from one wide
/// stream by `operator>>(unsigned int&)` ([`read_unsigned`], 0x00715518 and 0x0071552D) and preset 0xFFFFFFFF
/// (0x00715501), no object, where it reads nothing; after a failed read the stream reads nothing more.
pub fn get_item_requirements_ids(args: &str) -> (u32, u32) {
    let mut rest = args;
    let item = read_unsigned(&mut rest);
    let creature = item.and_then(|_| read_unsigned(&mut rest));
    (item.unwrap_or(u32::MAX), creature.unwrap_or(u32::MAX))
}

/// `GuiFSCommand::GetItemRequirements` (0x00715440): the answer for an item, `<ok>;<text>;` for each line.
///
/// Unless the item ignores requirements (0x00755E50), each of its base item's requirements with a property (0x0071562E),
/// as [`item_requirement`] gives it for the creature: "Requires" (0x5213A), ": ", the value truncated (0x00715652), then
/// where there is a `properties` table (0x007156A7) " " and the property's name, or " ?(" its label ")" with none; its ok
/// 1 with no creature, else [`meets_item_requirement`]. Then each property of `IPType` [`RESTRICTION`] (0x00715949): its
/// name, or "?(" its label ")"; its ok 1 with no creature (0x00715AB5), else the script's. Last, for a creature, an item
/// with equippable slots none of which it has ([`slot_fits`], 0x00715BB7..0x00715BE2) adds [`CANNOT_EQUIP_ON_CREATURE`].
/// No item (`GetItemById` 0x005D5870 none, 0x007155D8) is the empty answer.
pub fn get_item_requirements(
    d: &dyn Data,
    item: Option<&crate::gui::views::ItemView>,
    creature: Option<RequirementsCreature<'_>>,
) -> String {
    let Some(item) = item else {
        return String::new();
    };
    let total = |p: i32| {
        creature
            .as_ref()
            .and_then(|c| c.member.attributes.get(&p))
            .map_or(0.0, |a| a.1)
    };
    let mut out = String::new();
    if !ignores_requirements(Some(d), &item.properties) {
        let names = d.m2da_rows(PROPERTIES, "").is_some(); // GdaStore::FindTable(0x62), 0x0071569E
        let requires = d.string(REQUIRES).unwrap_or_default();
        for index in 0..requirement_count(d, item.base_item) {
            let (property, value) = match &creature {
                Some(c) => {
                    let has = |a: i32| c.member.abilities.contains(&a);
                    item_requirement(d, item.base_item, item.material, index, Some((&has, &total)))
                }
                None => item_requirement(d, item.base_item, item.material, index, None),
            };
            if property == 0 {
                continue;
            }
            let ok = creature
                .as_ref()
                .is_none_or(|c| meets_item_requirement(total(property), value, c.in_pool));
            let mut text = format!("{requires}: {}", value as i32);
            if names {
                match d
                    .m2da_int_hashed(PROPERTIES, PROPERTY_NAME as i32, property)
                    .unwrap_or(0)
                {
                    0 => {
                        let label = d
                            .m2da_string_hashed(PROPERTIES, PROPERTY_LABEL as i32, property)
                            .unwrap_or_default();
                        text += &format!(" ?({label})");
                    }
                    name => text += &format!(" {}", d.string(name).unwrap_or_default()),
                }
            }
            out += &format!("{};{text};", u8::from(ok));
        }
    }
    if d.m2da_rows(ITEM_PROPERTIES, "").is_some() {
        for &property in &item.properties {
            if d.m2da_int_hashed(ITEM_PROPERTIES, ITEM_PROPERTY_TYPE as i32, property) != Some(RESTRICTION) {
                continue;
            }
            let text = match d
                .m2da_int_hashed(ITEM_PROPERTIES, ITEM_PROPERTY_NAME as i32, property)
                .unwrap_or(0)
            {
                0 => {
                    let label = d
                        .m2da_string_hashed(ITEM_PROPERTIES, ITEM_PROPERTY_LABEL as i32, property)
                        .unwrap_or_default();
                    format!("?({label})")
                }
                name => d.string(name).unwrap_or_default(),
            };
            let ok = creature.as_ref().is_none_or(|c| (c.condition)(property));
            out += &format!("{};{text};", u8::from(ok));
        }
    }
    if let Some(c) = &creature
        && !slot_fits(item.slots, available_slots(d, &c.member.tag))
    {
        out += CANNOT_EQUIP_ON_CREATURE;
    }
    out
}

/// A creature's place held for an item's use, at the pending step of an item ability (`CSSubActionHandler::UseAbilityPending`
/// 0x007A8600, 0x007A8715..0x007A8790): the item must be the creature's own, or the party's where the creature is active in the
/// party; and the stack not used in full by others, or the creature already among them; then the place is made if it is not
/// there (`CCItem::AddReservationIfAbsent` 0x007A83C0). False fails the use (-1).
pub(crate) fn reserve_for_use(world: &mut crate::world::World, creature: u32, item: u32) -> bool {
    let Some(i) = world.get(item).and_then(|o| o.item.as_ref()) else {
        return true;
    };
    let owned =
        i.owner == creature || (i.owner == world.party() && crate::game::party::membership::in_party(world, creature));
    if !owned || !stack_free_to(i.stack, &i.reservations, creature) {
        return false;
    }
    if let Some(i) = world.get_mut(item).and_then(|o| o.item.as_mut())
        && !i.reservations.contains(&creature)
    {
        i.reservations.push(creature);
    }
    true
}

/// A creature's place let go (`Core::VectorRemoveValue` on +0x6EC, which the exe's `CCItem::AddReservation` 0x006AEC10 is, named for
/// the opposite): at the end of an item ability's use (`Commands::UseAbilityEnd` 0x00746BA0, 0x00746CDE), and where its impact
/// is raised (`CCCreature::RaiseAbilityImpact` 0x006AF600; the direct use's, 0x007A77F1).
pub(crate) fn release_for_use(world: &mut crate::world::World, creature: u32, item: u32) {
    if item != OBJECT_INVALID
        && let Some(i) = world.get_mut(item).and_then(|o| o.item.as_mut())
    {
        i.reservations.retain(|c| *c != creature);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// A sword asking 20 strength and 10 dexterity, of a material whose rule adds 2; base item 1 asks nothing.
    struct Rows;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (BITM_BASE, "ReqProp1", 2) => Some(1),
                (BITM_BASE, "ReqProp2", 2) => Some(2),
                (MATERIAL_TYPES, "Material", 7) => Some(3),
                _ => None,
            }
        }

        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (BITM_BASE, "ReqProp1Val", 2) => Some(20.0),
                (BITM_BASE, "ReqProp2Val", 2) => Some(10.0),
                (MATERIAL_RULES, "ReqProp1Mod", 3) => Some(2.0),
                (MATERIAL_RULES, "ReqProp2Mod", 3) => Some(100.0),
                _ => None,
            }
        }

        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn the_count_goes_by_the_first_then_the_second() {
        assert_eq!(requirement_count(&Rows, 1), 0);
        assert_eq!(requirement_count(&Rows, 2), 2);
    }

    /// 0x007552C0, 0x007552B4: requirement 0 is ReqProp1/ReqProp1Val, requirement 1 ReqProp2/ReqProp2Val.
    #[test]
    fn get_requirement_0x00755270_reads_the_indexed_columns() {
        assert_eq!(item_requirement(&Rows, 2, 0, 0, None), (1, 20.0));
        assert_eq!(item_requirement(&Rows, 2, 0, 1, None), (2, 10.0));
    }

    /// 0x0075527C, 0x00755282: missing cells answer no property and a value of 0.
    #[test]
    fn get_requirement_0x00755270_missing_cells_read_zero() {
        assert_eq!(item_requirement(&Rows, 1, 0, 0, None), (0, 0.0));
        assert_eq!(item_requirement(&Rows, 1, 0, 1, None), (0, 0.0));
    }

    /// [`has_item_ability`], what the party's item abilities ask (`party/item_abilities.rs`): neither 200000 nor a negative
    /// value is an ability.
    #[test]
    fn neither_no_ability_nor_a_negative_one_is_an_item_ability() {
        assert!(!has_item_ability(NO_ITEM_ABILITY));
        assert!(!has_item_ability(-1));
        assert!(has_item_ability(11_106));
    }

    /// 0x00755333: the material rule's ReqProp1Mod is added to either requirement (never ReqProp2Mod); no rule adds nothing.
    #[test]
    fn get_requirement_0x00755270_the_materials_first_mod_raises_either_value() {
        assert_eq!(item_requirement(&Rows, 2, 7, 0, None).1, 22.0);
        assert_eq!(item_requirement(&Rows, 2, 7, 1, None).1, 12.0);
        assert_eq!(item_requirement(&Rows, 2, 5, 0, None).1, 20.0);
    }

    /// 0x0075533F: without a creature, strength stays strength.
    #[test]
    fn get_requirement_0x00755270_without_a_creature_keeps_the_property() {
        assert_eq!(item_requirement(&Rows, 2, 0, 0, None).0, 1);
    }

    /// 0x00755368, 0x00755411: with Combat Magic, strength strictly below magic reads as magic; equal or above stays strength.
    #[test]
    fn get_requirement_0x00755270_strength_below_magic_reads_as_magic() {
        let has = |a: i32| a == COMBAT_MAGIC;
        let below = |p: i32| if p == 4 { 30.0 } else { 15.0 };
        let equal = |_: i32| 20.0;
        let above = |p: i32| if p == 4 { 10.0 } else { 15.0 };
        assert_eq!(item_requirement(&Rows, 2, 0, 0, Some((&has, &below))).0, 4);
        assert_eq!(item_requirement(&Rows, 2, 0, 0, Some((&has, &equal))).0, 1);
        assert_eq!(item_requirement(&Rows, 2, 0, 0, Some((&has, &above))).0, 1);
    }

    /// 0x00755349: only strength is switched; dexterity stays, and without Combat Magic strength stays.
    #[test]
    fn get_requirement_0x00755270_only_strength_with_combat_magic_switches() {
        let has = |a: i32| a == COMBAT_MAGIC;
        let has_not = |_: i32| false;
        let below = |p: i32| if p == 4 { 30.0 } else { 15.0 };
        assert_eq!(item_requirement(&Rows, 2, 0, 1, Some((&has, &below))).0, 2);
        assert_eq!(item_requirement(&Rows, 2, 0, 0, Some((&has_not, &below))).0, 1);
    }

    /// The switch to magic keeps the value, the material's change with it.
    #[test]
    fn get_requirement_0x00755270_the_switch_keeps_the_value() {
        let has = |a: i32| a == COMBAT_MAGIC;
        let below = |p: i32| if p == 4 { 30.0 } else { 15.0 };
        assert_eq!(item_requirement(&Rows, 2, 7, 0, Some((&has, &below))), (4, 22.0));
    }

    #[test]
    fn a_requirement_binds_only_the_pool() {
        assert!(meets_item_requirement(5.0, 12.0, false));
        assert!(meets_item_requirement(0.0, 12.0, true));
        assert!(!meets_item_requirement(11.9, 12.0, true));
        assert!(meets_item_requirement(12.0, 12.0, true));
    }

    /// `equipmentlayout`: the default row, a row for a tagged creature (a hound's slots, no armour).
    struct Layouts(bool);

    impl Data for Layouts {
        fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (column == "AvailableEquipmentSlots").then_some([0x3FF7, 0xC_2000][row as usize])
        }

        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }

        fn m2da_string(&self, _: i32, _: &str, row: i32, _: &str) -> Option<String> {
            Some(["DEFAULT", "gen00fl_dog"][row as usize].into())
        }

        fn m2da_rows(&self, _: i32, _: &str) -> Option<i32> {
            self.0.then_some(2)
        }

        fn m2da_row_id(&self, _: i32, index: i32, _: &str) -> Option<i32> {
            Some(index)
        }
    }

    /// An item that fits none of the slots a creature can equip in is refused it (0x006AEB82), whoever it is; one with no
    /// slot at all is not asked.
    #[test]
    fn an_item_with_no_slot_the_creature_can_equip_in_is_refused() {
        let armour = 1 << 4;
        let (people, hound) = (
            available_slots(&Layouts(true), "gen00fl_alistair"),
            available_slots(&Layouts(true), "gen00fl_dog"),
        );
        assert!(slot_fits(armour, people));
        assert!(!slot_fits(armour, hound));
        assert!(slot_fits(0, hound));
        // No table: every slot, as the constructor leaves it.
        assert!(slot_fits(armour, available_slots(&Layouts(false), "gen00fl_dog")));
    }

    /// An `equipmentlayout` table of rows: `(Tag, Layout, EnableWeaponSets, AvailableEquipmentSlots)`, `None` a missing cell;
    /// row ids are the index plus 10, so a lookup by index instead of id finds nothing.
    struct Table(Option<Vec<(&'static str, Option<i32>, Option<i32>, Option<i32>)>>);

    impl Data for Table {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            let r = self.0.as_ref()?.get(usize::try_from(row - 10).ok()?)?;
            match (table, column) {
                (EQUIPMENT_LAYOUT, "Layout") => r.1,
                (EQUIPMENT_LAYOUT, "EnableWeaponSets") => r.2,
                (EQUIPMENT_LAYOUT, "AvailableEquipmentSlots") => r.3,
                _ => None,
            }
        }

        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            let r = self.0.as_ref()?.get(usize::try_from(row - 10).ok()?)?;
            (table == EQUIPMENT_LAYOUT && column == "Tag").then(|| r.0.to_string())
        }

        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            self.0
                .as_ref()
                .filter(|_| table == EQUIPMENT_LAYOUT)
                .map(|r| r.len() as i32)
        }

        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == EQUIPMENT_LAYOUT && index < self.m2da_rows(table, "")?).then_some(index + 10)
        }
    }

    fn layout_of(t: &Table, tag: &str) -> (u32, bool, i32) {
        let l = equipment_layout(t, tag);
        (l.layout, l.can_switch_weapon_sets, l.available_slots)
    }

    /// No table (0x006A3EF9): the constructor's layout 0, switchable sets, every slot.
    #[test]
    fn load_equipment_layout_no_table_leaves_the_constructor_values() {
        assert_eq!(layout_of(&Table(None), "gen00fl_dog"), (0, true, -1));
        assert_eq!(
            equipment_layout(&Table(None), "gen00fl_dog"),
            EquipmentLayout::default()
        );
    }

    /// Row 0 applies whatever its tag (0x006A3F4F): a creature that no row names gets it.
    #[test]
    fn load_equipment_layout_row_zero_applies_to_any_creature() {
        let t = Table(Some(vec![
            ("DEFAULT", Some(1), Some(1), Some(0x3FF7)),
            ("gen00fl_dog", Some(2), Some(0), Some(8)),
        ]));
        assert_eq!(layout_of(&t, "gen00fl_alistair"), (1, true, 0x3FF7));
        assert_eq!(layout_of(&t, ""), (1, true, 0x3FF7));
    }

    /// A later row applies only on an exact, case-sensitive tag match (0x006A3F46).
    #[test]
    fn load_equipment_layout_later_row_needs_the_exact_tag() {
        let t = Table(Some(vec![
            ("DEFAULT", Some(1), Some(1), Some(7)),
            ("gen00fl_dog", Some(2), Some(0), Some(8)),
        ]));
        assert_eq!(layout_of(&t, "gen00fl_dog"), (2, false, 8));
        assert_eq!(layout_of(&t, "GEN00FL_DOG"), (1, true, 7));
        assert_eq!(layout_of(&t, "gen00fl_do"), (1, true, 7));
    }

    /// Rows apply in order, each over the last: the last match stands.
    #[test]
    fn load_equipment_layout_last_matching_row_stands() {
        let t = Table(Some(vec![
            ("DEFAULT", Some(1), Some(1), Some(7)),
            ("dog", Some(2), Some(0), Some(8)),
            ("other", Some(9), Some(1), Some(9)),
            ("dog", Some(3), Some(1), Some(4)),
        ]));
        assert_eq!(layout_of(&t, "dog"), (3, true, 4));
        assert_eq!(layout_of(&t, "other"), (9, true, 9));
    }

    /// The layout is the row's `Layout` int (0x35A753C0).
    #[test]
    fn load_equipment_layout_layout_is_the_layout_column() {
        let t = Table(Some(vec![("DEFAULT", Some(6), None, None)]));
        assert_eq!(layout_of(&t, "x").0, 6);
    }

    /// Weapon sets switch exactly when `EnableWeaponSets` is nonzero (SETNZ 0x006A3F9F).
    #[test]
    fn load_equipment_layout_weapon_sets_follow_enable_weapon_sets_nonzero() {
        for (v, expect) in [(0, false), (1, true), (2, true), (-1, true)] {
            let t = Table(Some(vec![("DEFAULT", None, Some(v), None)]));
            assert_eq!(layout_of(&t, "x").1, expect, "EnableWeaponSets {v}");
        }
    }

    /// The slots mask is the row's `AvailableEquipmentSlots` as stored, -1 included (0x006A3FBF).
    #[test]
    fn load_equipment_layout_slots_are_the_column_as_stored() {
        for v in [0, 0x10, 0xC_2000, -1] {
            let t = Table(Some(vec![("DEFAULT", None, None, Some(v))]));
            assert_eq!(layout_of(&t, "x").2, v);
            assert_eq!(available_slots(&t, "x"), v);
        }
    }

    /// A stack is not used by more creatures than it has items: a full one is free only to those holding a place
    /// (`UseAbilityPending` 0x007A8600, `CanUseItem` 0x006AE8B0), and a use's end lets the place go.
    #[test]
    fn a_stack_used_in_full_is_free_only_to_those_holding_a_place() {
        use crate::world::World;
        let mut world = World::default();
        let (hero, other) = (
            world.hero(),
            world.add(ObjectType::Creature, "other", "", OBJECT_INVALID, Vec3::ZERO),
        );
        world
            .get_mut(other)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::ACTIVE);
        let item = world.add(ObjectType::Item, "poultice", "", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.owner = world.party();
        world.get_mut(item).unwrap().item = Some(data);
        let free_to = |world: &World, c: u32| {
            let i = world.get(item).unwrap().item.as_ref().unwrap();
            stack_free_to(i.stack, &i.reservations, c)
        };
        assert!(reserve_for_use(&mut world, hero, item));
        assert!(free_to(&world, hero) && !free_to(&world, other));
        assert!(!reserve_for_use(&mut world, other, item));
        release_for_use(&mut world, hero, item);
        assert!(reserve_for_use(&mut world, other, item));
    }

    /// `CCItem::GetReservationCount` (0x006A9600): an item no creature has reserved counts 0 places held (a null list at
    /// 0x006A9606 answers 0), so a stack of one is free to any creature.
    #[test]
    fn get_reservation_count_0x006a9600_no_reservation_counts_none() {
        assert!(stack_free_to(1, &[], 7));
    }

    /// `CCItem::GetReservationCount` (0x006A9600): the count is the number of creatures in the list ((end - start) >> 2), so
    /// two places held fill a stack of two and leave a stack of three free to a creature holding none.
    #[test]
    fn get_reservation_count_0x006a9600_counts_each_creature_in_the_list() {
        assert!(!stack_free_to(2, &[1, 2], 3));
        assert!(stack_free_to(3, &[1, 2], 3));
    }

    /// `UseAbilityPending` (0x007A8612..0x007A861B, JL): fewer places than the stack holds leave it free to any creature; as
    /// many or more only to one already holding a place (`HasReservation`).
    #[test]
    fn get_reservation_count_0x006a9600_is_compared_with_the_stack_size() {
        assert!(stack_free_to(2, &[1], 9));
        assert!(!stack_free_to(1, &[1], 9));
        assert!(stack_free_to(1, &[1], 1));
        assert!(!stack_free_to(1, &[1, 2], 9));
        assert!(stack_free_to(1, &[1, 2], 2));
    }

    /// `CCItem::GetReservationCount` (0x006A9600) with `AddReservationIfAbsent` (0x007A83C0): a creature reserving twice
    /// holds one place, so a stack of two stays free to another creature.
    #[test]
    fn get_reservation_count_0x006a9600_counts_a_creature_reserving_twice_once() {
        use crate::world::World;
        let mut world = World::default();
        let hero = world.hero();
        let item = world.add(ObjectType::Item, "poultice", "", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.owner = hero;
        data.stack = 2;
        world.get_mut(item).unwrap().item = Some(data);
        assert!(reserve_for_use(&mut world, hero, item));
        assert!(reserve_for_use(&mut world, hero, item));
        let i = world.get(item).unwrap().item.as_ref().unwrap();
        assert!(stack_free_to(i.stack, &i.reservations, hero + 1));
    }

    /// The hero's item, a stack of 10 with no place held; and three ids that are not the hero's.
    fn heros_item() -> (crate::world::World, u32, u32, [u32; 3]) {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let item = world.add(ObjectType::Item, "poultice", "", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.owner = hero;
        data.stack = 10;
        world.get_mut(item).unwrap().item = Some(data);
        let others = [
            hero.wrapping_add(1001),
            hero.wrapping_add(1002),
            hero.wrapping_add(1003),
        ];
        (world, hero, item, others)
    }

    fn set_places(world: &mut crate::world::World, item: u32, places: &[u32]) {
        world.get_mut(item).unwrap().item.as_mut().unwrap().reservations = places.to_vec();
    }

    fn places(world: &crate::world::World, item: u32) -> Vec<u32> {
        world.get(item).unwrap().item.as_ref().unwrap().reservations.clone()
    }

    /// `AddReservationIfAbsent` (0x007A83C0, 0x007A83DF): a creature not in the list is pushed onto its end.
    #[test]
    fn add_reservation_if_absent_0x007a83c0_adds_an_absent_creature_last() {
        let (mut world, hero, item, [a, b, _]) = heros_item();
        assert!(reserve_for_use(&mut world, hero, item));
        assert_eq!(places(&world, item), [hero]);
        set_places(&mut world, item, &[a, b]);
        assert!(reserve_for_use(&mut world, hero, item));
        assert_eq!(places(&world, item), [a, b, hero]);
    }

    /// `AddReservationIfAbsent` (0x007A83D6, JNZ past the push): a creature already in the list, first or in the middle, adds
    /// nothing and moves nothing.
    #[test]
    fn add_reservation_if_absent_0x007a83c0_a_present_creature_changes_nothing() {
        let (mut world, hero, item, [a, b, _]) = heros_item();
        set_places(&mut world, item, &[hero, a]);
        assert!(reserve_for_use(&mut world, hero, item));
        assert_eq!(places(&world, item), [hero, a]);
        set_places(&mut world, item, &[a, hero, b]);
        assert!(reserve_for_use(&mut world, hero, item));
        assert_eq!(places(&world, item), [a, hero, b]);
    }

    /// `AddReservationIfAbsent` (0x007A83C0): the other creatures' places are kept, in their order.
    #[test]
    fn add_reservation_if_absent_0x007a83c0_keeps_the_others_places() {
        let (mut world, hero, item, [a, b, c]) = heros_item();
        set_places(&mut world, item, &[c, a, b]);
        assert!(reserve_for_use(&mut world, hero, item));
        assert_eq!(places(&world, item), [c, a, b, hero]);
    }

    /// `UseAbilityPending` (0x007A8612..0x007A861B) with `AddReservationIfAbsent`: a creature already holding a place in a full
    /// stack is let through and holds one place still; another creature is refused and added to nothing.
    #[test]
    fn add_reservation_if_absent_0x007a83c0_a_full_stack_adds_no_place() {
        let (mut world, hero, item, [a, b, _]) = heros_item();
        world.get_mut(item).unwrap().item.as_mut().unwrap().stack = 2;
        set_places(&mut world, item, &[a, hero]);
        assert!(reserve_for_use(&mut world, hero, item));
        assert_eq!(places(&world, item), [a, hero]);
        set_places(&mut world, item, &[a, b]);
        assert!(!reserve_for_use(&mut world, hero, item));
        assert_eq!(places(&world, item), [a, b]);
    }

    /// An item whose +0x6EC list holds `places`, for `CCItem::ReleaseReservation` (0x006AEC10).
    fn reserved(places: &[u32]) -> (crate::world::World, u32) {
        let mut world = crate::world::World::default();
        let item = world.add(ObjectType::Item, "poultice", "", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.reservations = places.to_vec();
        world.get_mut(item).unwrap().item = Some(data);
        (world, item)
    }

    /// `CCItem::ReleaseReservation` (0x006AEC10): the creature's id is taken out of the item's +0x6EC list
    /// (`VectorRemoveValue` 0x006AEC1B).
    #[test]
    fn release_reservation_0x006aec10_removes_the_creatures_place() {
        let (mut world, item) = reserved(&[7]);
        release_for_use(&mut world, 7, item);
        assert!(places(&world, item).is_empty());
    }

    /// 0x004E9640 is `std::remove` then `erase`: the other creatures' places stay, in their order.
    #[test]
    fn release_reservation_0x006aec10_keeps_the_others_in_order() {
        let (mut world, item) = reserved(&[3, 7, 5, 9]);
        release_for_use(&mut world, 7, item);
        assert_eq!(places(&world, item), [3, 5, 9]);
    }

    /// `std::remove` (0x0086B2A0) drops every value equal to the creature's id, not only the first.
    #[test]
    fn release_reservation_0x006aec10_removes_every_copy() {
        let (mut world, item) = reserved(&[7, 3, 7, 7]);
        release_for_use(&mut world, 7, item);
        assert_eq!(places(&world, item), [3]);
    }

    /// A creature holding no place leaves the list as it is.
    #[test]
    fn release_reservation_0x006aec10_of_a_creature_holding_none_changes_nothing() {
        let (mut world, item) = reserved(&[3, 5]);
        release_for_use(&mut world, 7, item);
        assert_eq!(places(&world, item), [3, 5]);
    }

    /// A world with a creature outside the party and an item of no owner, ready to use (no tables: nothing asked of them).
    fn creature_and_item() -> (crate::world::World, u32, u32) {
        let mut world = crate::world::World::default();
        let creature = world.add(ObjectType::Creature, "stranger", "", OBJECT_INVALID, Vec3::ZERO);
        let item = world.add(ObjectType::Item, "sword", "", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(&Default::default()));
        (world, creature, item)
    }

    /// `CreatureCanUseItem` 0x00715180 asked of the world.
    fn ask(world: &mut crate::world::World, args: &str) -> Option<bool> {
        Functions::new(world).creature_can_use_item(args)
    }

    /// 0x00715230, 0x00715246: the creature is read first, the item second; swapped, the item is taken for the creature and
    /// nothing is found.
    #[test]
    fn creature_can_use_item_0x00715180_reads_the_creature_then_the_item() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(true));
        assert_eq!(ask(&mut world, &format!("{item} {creature}")), None);
    }

    /// 0x00715278..0x0071529B: with both there, the answer is `ForScript_CanUseItem`'s, false as well as true (a damaged item
    /// is refused, 0x006AE8B0).
    #[test]
    fn creature_can_use_item_0x00715180_answers_can_use_item() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(true));
        world.get_mut(item).unwrap().item.as_mut().unwrap().damaged = true;
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(false));
    }

    /// 0x0071526F: an id that is no creature (none, or an object of another type, 0x005D58C0) answers nothing.
    #[test]
    fn creature_can_use_item_0x00715180_without_a_creature_answers_nothing() {
        let (mut world, _, item) = creature_and_item();
        let placeable = world.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(ask(&mut world, &format!("999999 {item}")), None);
        assert_eq!(ask(&mut world, &format!("{placeable} {item}")), None);
    }

    /// 0x00715273: an id that is no item (none, or an object of another type, 0x005D589F) answers nothing, even where the
    /// creature is there.
    #[test]
    fn creature_can_use_item_0x00715180_without_an_item_answers_nothing() {
        let (mut world, creature, _) = creature_and_item();
        let placeable = world.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(ask(&mut world, &format!("{creature} 999999")), None);
        assert_eq!(ask(&mut world, &format!("{creature} {placeable}")), None);
        assert_eq!(ask(&mut world, &format!("{creature} {creature}")), None);
    }

    /// 0x00715228, 0x0071523E: each id is preset 0xFFFFFFFF, which `operator>>` (0x00454190) keeps where it finds no number;
    /// that is no object. A failed read sets the stream's fail bit, so a later number is taken for neither id.
    #[test]
    fn creature_can_use_item_0x00715180_an_unread_id_answers_nothing() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, ""), None);
        assert_eq!(ask(&mut world, &format!("{creature}")), None);
        assert_eq!(ask(&mut world, &format!("{creature} abc {item}")), None);
        assert_eq!(ask(&mut world, &format!("abc {creature} {item}")), None);
        assert_eq!(ask(&mut world, &format!("{OBJECT_INVALID} {item}")), None);
    }

    /// 0x00454190: blanks are skipped, a number ends at its first non-digit, and a minus wraps modulo 2^32 ("-1" is
    /// 0xFFFFFFFF, no object).
    #[test]
    fn creature_can_use_item_0x00715180_reads_as_the_unsigned_stream_does() {
        let (mut world, creature, item) = creature_and_item();
        assert_eq!(ask(&mut world, &format!(" \t{creature}  \t{item} ")), Some(true));
        assert_eq!(ask(&mut world, &format!("{creature} {item}xyz")), Some(true));
        let negative = format!("-{} -{}", creature.wrapping_neg(), item.wrapping_neg());
        assert_eq!(ask(&mut world, &negative), Some(true));
        assert_eq!(ask(&mut world, &format!("-1 {item}")), None);
    }

    /// Tables for `GetItemRequirements` (0x00715440): cells by name and by hashed column, the tables there, the talk table.
    #[derive(Default)]
    struct Sheets {
        ints: std::collections::HashMap<(i32, &'static str, i32), i32>,
        floats: std::collections::HashMap<(i32, &'static str, i32), f32>,
        strings: std::collections::HashMap<(i32, &'static str, i32), String>,
        hashed_ints: std::collections::HashMap<(i32, u32, i32), i32>,
        hashed_strings: std::collections::HashMap<(i32, u32, i32), String>,
        hashed_floats: std::collections::HashMap<(i32, u32, i32), f32>,
        rows: std::collections::HashMap<i32, Vec<i32>>,
        talk: std::collections::HashMap<i32, String>,
    }

    impl Data for Sheets {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            self.ints
                .iter()
                .find(|((t, c, r), _)| (*t, *c, *r) == (table, column, row))
                .map(|(_, v)| *v)
        }

        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            self.floats
                .iter()
                .find(|((t, c, r), _)| (*t, *c, *r) == (table, column, row))
                .map(|(_, v)| *v)
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            self.strings
                .iter()
                .find(|((t, c, r), _)| (*t, *c, *r) == (table, column, row))
                .map(|(_, v)| v.clone())
        }

        fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
            self.hashed_ints.get(&(table, column_hash as u32, row)).copied()
        }

        fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
            self.hashed_strings.get(&(table, column_hash as u32, row)).cloned()
        }

        fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
            self.hashed_floats.get(&(table, column_hash as u32, row)).copied()
        }

        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            self.rows.get(&table).map(|r| r.len() as i32)
        }

        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            self.rows.get(&table)?.get(index as usize).copied()
        }

        fn string(&self, id: i32) -> Option<String> {
            self.talk.get(&id).cloned()
        }
    }

    /// The property [`sheets`] makes the one that ignores requirements.
    const IGNORES: i32 = 10_000;

    /// globals.gda's `Value` cell of row 18, which `CCItem::IgnoresRequirements` (0x00755E50) reads.
    fn set_ignore_global(s: &mut Sheets, value: f32) {
        s.hashed_floats.insert(
            (crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN as u32, IGNORE_REQUIREMENTS_ROW),
            value,
        );
    }

    /// Only globals.gda's ignore-requirements cell, holding the value given.
    fn global(value: f32) -> Sheets {
        let mut s = Sheets::default();
        set_ignore_global(&mut s, value);
        s
    }

    /// 0x00755E95: an item whose properties hold the global's id ignores requirements, wherever it stands among them.
    #[test]
    fn ignores_requirements_0x00755e50_an_item_holding_the_global_property_ignores_them() {
        let d = global(10_000.0);
        assert!(ignores_requirements(Some(&d), &[10_000]));
        assert!(ignores_requirements(Some(&d), &[6000, 10_000]));
        assert!(ignores_requirements(Some(&d), &[10_000, 6000]));
    }

    /// 0x00755E95: an item without that id among its properties, or with none, does not ignore requirements.
    #[test]
    fn ignores_requirements_0x00755e50_an_item_without_the_property_does_not() {
        let d = global(10_000.0);
        assert!(!ignores_requirements(Some(&d), &[6000]));
        assert!(!ignores_requirements(Some(&d), &[]));
        assert!(!ignores_requirements(Some(&d), &[9999, 10_001]));
    }

    /// 0x00755E60, 0x00755E5B: the id is read from globals.gda's row 18 of the `Value` column, not fixed; another value
    /// there makes another property the one, and 10000 counts for nothing then.
    #[test]
    fn ignores_requirements_0x00755e50_reads_the_id_from_the_global_table() {
        let d = global(7.0);
        assert!(ignores_requirements(Some(&d), &[7]));
        assert!(!ignores_requirements(Some(&d), &[10_000]));
    }

    /// 0x00755E60: only row 18 of the `Value` column of the global table is read; the cell at another row, another
    /// column or another table is not.
    #[test]
    fn ignores_requirements_0x00755e50_reads_row_18_of_the_value_column_alone() {
        for key in [
            (
                crate::TABLE_GLOBAL,
                GLOBAL_VALUE_COLUMN as u32,
                IGNORE_REQUIREMENTS_ROW + 1,
            ),
            (
                crate::TABLE_GLOBAL,
                GLOBAL_VALUE_COLUMN as u32 + 1,
                IGNORE_REQUIREMENTS_ROW,
            ),
            (
                crate::TABLE_GLOBAL + 1,
                GLOBAL_VALUE_COLUMN as u32,
                IGNORE_REQUIREMENTS_ROW,
            ),
        ] {
            let mut d = Sheets::default();
            d.hashed_floats.insert(key, 10_000.0);
            assert!(!ignores_requirements(Some(&d), &[10_000]), "{key:?}");
            assert!(ignores_requirements(Some(&d), &[0]), "{key:?}");
        }
    }

    /// 0x00755E6C (`_ftol2_sse`): the float cell is truncated toward zero before the comparison.
    #[test]
    fn ignores_requirements_0x00755e50_truncates_the_cell() {
        let d = global(10_000.7);
        assert!(ignores_requirements(Some(&d), &[10_000]));
        assert!(!ignores_requirements(Some(&d), &[10_001]));
        let d = global(-2.7);
        assert!(ignores_requirements(Some(&d), &[-2]));
        assert!(!ignores_requirements(Some(&d), &[-3]));
    }

    /// 0x00755E53: with no such cell, or no tables at all, the id is the default 0.0, truncated to 0.
    #[test]
    fn ignores_requirements_0x00755e50_without_the_cell_the_id_is_zero() {
        let d = Sheets::default();
        assert!(ignores_requirements(Some(&d), &[0]));
        assert!(!ignores_requirements(Some(&d), &[10_000]));
        assert!(ignores_requirements(None, &[5, 0]));
        assert!(!ignores_requirements(None, &[10_000]));
    }

    /// Base item 2 asks 12.9 strength (property 1) and 10 dexterity (property 2); `properties` names strength (string
    /// 100) and magic (101), dexterity only by its label; restriction 500 is named (string 200), 501 only labelled, 502 is
    /// of another type; `equipmentlayout` gives every creature slots 0xFF and the tag "dog" 0x100 alone; globals.gda's
    /// ignore-requirements cell holds [`IGNORES`].
    fn sheets() -> Sheets {
        let mut s = Sheets::default();
        set_ignore_global(&mut s, IGNORES as f32);
        s.ints.insert((BITM_BASE, "ReqProp1", 2), 1);
        s.ints.insert((BITM_BASE, "ReqProp2", 2), 2);
        s.floats.insert((BITM_BASE, "ReqProp1Val", 2), 12.9);
        s.floats.insert((BITM_BASE, "ReqProp2Val", 2), 10.0);
        s.rows.insert(PROPERTIES, vec![1, 2, 4]);
        s.hashed_ints.insert((PROPERTIES, PROPERTY_NAME, 1), 100);
        s.hashed_ints.insert((PROPERTIES, PROPERTY_NAME, 4), 101);
        s.hashed_strings.insert((PROPERTIES, PROPERTY_LABEL, 2), "Dex".into());
        s.rows.insert(ITEM_PROPERTIES, vec![500, 501, 502]);
        s.hashed_ints
            .insert((ITEM_PROPERTIES, ITEM_PROPERTY_TYPE, 500), RESTRICTION);
        s.hashed_ints
            .insert((ITEM_PROPERTIES, ITEM_PROPERTY_TYPE, 501), RESTRICTION);
        s.hashed_ints.insert((ITEM_PROPERTIES, ITEM_PROPERTY_TYPE, 502), 1);
        s.hashed_ints.insert((ITEM_PROPERTIES, ITEM_PROPERTY_NAME, 500), 200);
        s.hashed_strings
            .insert((ITEM_PROPERTIES, ITEM_PROPERTY_LABEL, 501), "Lbl".into());
        s.rows.insert(EQUIPMENT_LAYOUT, vec![0, 1]);
        s.strings.insert((EQUIPMENT_LAYOUT, "Tag", 0), "DEFAULT".into());
        s.strings.insert((EQUIPMENT_LAYOUT, "Tag", 1), "dog".into());
        s.ints.insert((EQUIPMENT_LAYOUT, "AvailableEquipmentSlots", 0), 0xFF);
        s.ints.insert((EQUIPMENT_LAYOUT, "AvailableEquipmentSlots", 1), 0x100);
        s.talk.insert(REQUIRES, "Requires".into());
        s.talk.insert(100, "Strength".into());
        s.talk.insert(101, "Magic".into());
        s.talk.insert(200, "Mages only".into());
        s
    }

    fn item(base_item: i32, properties: Vec<i32>, slots: i32) -> crate::gui::views::ItemView {
        crate::gui::views::ItemView {
            base_item,
            properties,
            slots,
            ..Default::default()
        }
    }

    /// A member with the tag and its properties' totals.
    fn member(tag: &str, totals: &[(i32, f32)]) -> crate::gui::views::Member {
        crate::gui::views::Member {
            tag: tag.into(),
            attributes: totals.iter().map(|&(p, t)| (p, (-1.0, t))).collect(),
            ..Default::default()
        }
    }

    fn answer(
        d: &Sheets,
        item: &crate::gui::views::ItemView,
        creature: Option<(&crate::gui::views::Member, bool)>,
    ) -> String {
        let condition = |p: i32| p == 500;
        let creature = creature.map(|(member, in_pool)| RequirementsCreature {
            member,
            in_pool,
            condition: &condition,
        });
        get_item_requirements(d, Some(item), creature)
    }

    /// 0x00715518, 0x0071552D: the item is read first, then the creature, as unsigned numbers; each preset 0xFFFFFFFF
    /// (0x00715501, 0x00715514 and 0x00715529) and kept where `operator>>` finds no number. A failed item read leaves the
    /// stream failed, so the second `operator>>` keeps the creature's 0xFFFFFFFF too.
    #[test]
    fn get_item_requirements_0x00715440_reads_the_item_then_the_creature() {
        assert_eq!(get_item_requirements_ids("5 7"), (5, 7));
        assert_eq!(get_item_requirements_ids("  5\t7x"), (5, 7));
        assert_eq!(get_item_requirements_ids("5"), (5, u32::MAX));
        assert_eq!(get_item_requirements_ids("5 abc"), (5, u32::MAX));
        assert_eq!(get_item_requirements_ids("abc 7"), (u32::MAX, u32::MAX));
        assert_eq!(get_item_requirements_ids(""), (u32::MAX, u32::MAX));
        assert_eq!(get_item_requirements_ids("-1 7"), (u32::MAX, 7));
    }

    /// 0x007155D8: no item answers the empty string, with a creature or without.
    #[test]
    fn get_item_requirements_0x00715440_without_an_item_answers_nothing() {
        let d = sheets();
        let m = member("hero", &[]);
        let condition = |_: i32| false;
        let creature = RequirementsCreature {
            member: &m,
            in_pool: true,
            condition: &condition,
        };
        assert_eq!(get_item_requirements(&d, None, Some(creature)), "");
        assert_eq!(get_item_requirements(&d, None, None), "");
    }

    /// 0x0071562E..0x0071584F: each requirement, in order, is "<ok>;Requires: <value truncated> <name>;", a property with no
    /// name its label in " ?(...)"; with no creature every one is met.
    #[test]
    fn get_item_requirements_0x00715440_lists_each_requirement_named_or_labelled() {
        let d = sheets();
        assert_eq!(
            answer(&d, &item(2, vec![], 0), None),
            "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);"
        );
        // A base item with no requirement adds nothing.
        assert_eq!(answer(&d, &item(3, vec![], 0), None), "");
    }

    /// 0x007156A7: with no `properties` table a requirement's line ends at its value.
    #[test]
    fn get_item_requirements_0x00715440_without_the_properties_table_names_nothing() {
        let mut d = sheets();
        d.rows.remove(&PROPERTIES);
        assert_eq!(answer(&d, &item(2, vec![], 0), None), "1;Requires: 12;1;Requires: 10;");
    }

    /// 0x007158E2: with no `itemprps` table no restriction is listed; the jump lands on the slot test (0x00715BB7), which
    /// is still answered.
    #[test]
    fn get_item_requirements_0x00715440_without_the_itemprps_table_lists_no_restriction() {
        let mut d = sheets();
        d.rows.remove(&ITEM_PROPERTIES);
        let staff = item(3, vec![500, 501], 0x10);
        assert_eq!(answer(&d, &staff, None), "");
        let dog = member("dog", &[]);
        assert_eq!(answer(&d, &staff, Some((&dog, true))), CANNOT_EQUIP_ON_CREATURE);
    }

    /// 0x00715640 (`MeetsItemRequirement` 0x006ACEB0): a creature of the pool meets a requirement with a total of at least
    /// the value, or below 1e-6; one outside the pool always.
    #[test]
    fn get_item_requirements_0x00715440_a_requirement_is_met_as_meets_item_requirement_says() {
        let d = sheets();
        let sword = item(2, vec![], 0);
        let short = member("hero", &[(1, 12.0), (2, 9.0)]);
        assert_eq!(
            answer(&d, &sword, Some((&short, true))),
            "0;Requires: 12 Strength;0;Requires: 10 ?(Dex);"
        );
        let enough = member("hero", &[(1, 12.9), (2, 10.0)]);
        assert_eq!(
            answer(&d, &sword, Some((&enough, true))),
            "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);"
        );
        let none = member("hero", &[]);
        assert_eq!(
            answer(&d, &sword, Some((&none, true))),
            "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);"
        );
        assert_eq!(
            answer(&d, &sword, Some((&short, false))),
            "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);"
        );
    }

    /// 0x00715625 (`GetRequirement` 0x00755270 given the creature): with Combat Magic and more magic than strength the
    /// strength requirement is read, named and met as magic.
    #[test]
    fn get_item_requirements_0x00715440_reads_strength_as_magic_for_combat_magic() {
        let d = sheets();
        let sword = item(2, vec![], 0);
        let mut mage = member("hero", &[(1, 5.0), (2, 10.0), (4, 20.0)]);
        mage.abilities.add_ability(COMBAT_MAGIC);
        assert_eq!(
            answer(&d, &sword, Some((&mage, true))),
            "1;Requires: 12 Magic;1;Requires: 10 ?(Dex);"
        );
        let plain = member("hero", &[(1, 5.0), (2, 10.0), (4, 20.0)]);
        assert_eq!(
            answer(&d, &sword, Some((&plain, true))),
            "0;Requires: 12 Strength;1;Requires: 10 ?(Dex);"
        );
    }

    /// 0x00715949..0x00715B33: each property of IPType 3, in the item's order, is "<ok>;<name>;" or "<ok>;?(<label>);"; its
    /// ok 1 with no creature, else the restriction's script's; other properties add nothing.
    #[test]
    fn get_item_requirements_0x00715440_lists_each_restriction_with_its_script_answer() {
        let d = sheets();
        let staff = item(3, vec![502, 501, 500], 0);
        assert_eq!(answer(&d, &staff, None), "1;?(Lbl);1;Mages only;");
        let m = member("hero", &[]);
        assert_eq!(answer(&d, &staff, Some((&m, true))), "0;?(Lbl);1;Mages only;");
    }

    /// 0x007155E7: an item that ignores requirements lists none of them, but still its restrictions and the slot test.
    #[test]
    fn get_item_requirements_0x00715440_ignoring_requirements_keeps_restrictions_and_the_slot_test() {
        let d = sheets();
        let sword = item(2, vec![IGNORES, 500], 0x10);
        assert_eq!(answer(&d, &sword, None), "1;Mages only;");
        let dog = member("dog", &[]);
        assert_eq!(
            answer(&d, &sword, Some((&dog, true))),
            format!("1;Mages only;{CANNOT_EQUIP_ON_CREATURE}")
        );
    }

    /// 0x007155E7 (`IgnoresRequirements` 0x00755E50): the property that skips the requirements is the one globals.gda
    /// names; with another id there, the item's 10000 lists them all.
    #[test]
    fn get_item_requirements_0x00715440_the_ignoring_property_is_the_globals() {
        let mut d = sheets();
        set_ignore_global(&mut d, 7.0);
        assert_eq!(
            answer(&d, &item(2, vec![IGNORES], 0), None),
            "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);"
        );
        assert_eq!(answer(&d, &item(2, vec![7], 0), None), "");
    }

    /// 0x00715BB7..0x00715BE2: a creature with none of the item's equippable slots gets "0;CANNOT_EQUIP_ON_CREATURE;" last;
    /// an item with no slot, a creature with one of them, or no creature, nothing.
    #[test]
    fn get_item_requirements_0x00715440_ends_with_cannot_equip_where_no_slot_fits() {
        let d = sheets();
        let armour = item(2, vec![], 0x10);
        let dog = member("dog", &[(1, 20.0), (2, 20.0)]);
        let hero = member("hero", &[(1, 20.0), (2, 20.0)]);
        assert_eq!(
            answer(&d, &armour, Some((&dog, true))),
            "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);0;CANNOT_EQUIP_ON_CREATURE;"
        );
        assert_eq!(
            answer(&d, &armour, Some((&hero, true))),
            "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);"
        );
        assert_eq!(answer(&d, &item(3, vec![], 0), Some((&dog, true))), "");
        assert_eq!(answer(&d, &item(3, vec![], 0x10), None), "");
    }

    /// 0x005D58C0: any creature of the world is asked, in the party or not.
    #[test]
    fn creature_can_use_item_0x00715180_answers_a_creature_outside_the_party() {
        let (mut world, creature, item) = creature_and_item();
        assert!(!crate::game::party::membership::in_party(&world, creature));
        assert_eq!(ask(&mut world, &format!("{creature} {item}")), Some(true));
        let hero = world.hero();
        assert_eq!(ask(&mut world, &format!("{hero} {item}")), Some(true));
    }

    /// A world for `ForScript_CanUseItem` (0x006AE8B0): the stranger and the item of [`creature_and_item`], the item of base
    /// item 9 (no requirements, no slots), a stack of 1, no ability.
    fn usable_world() -> (crate::world::World, u32, u32) {
        let (mut world, creature, item) = creature_and_item();
        let i = world.get_mut(item).unwrap().item.as_mut().unwrap();
        i.base_item = 9;
        i.stack = 1;
        i.ability = NO_ITEM_ABILITY;
        i.damaged = false;
        (world, creature, item)
    }

    fn item_data(world: &mut crate::world::World, item: u32) -> &mut crate::game::items::ItemData {
        world.get_mut(item).unwrap().item.as_mut().unwrap()
    }

    /// `CanUseItem` asked through the interface's `CreatureCanUseItem` (0x00715180) with these tables and scripts.
    fn can_use(world: &mut crate::world::World, d: &Sheets, scripts: &mut Compiled, creature: u32, item: u32) -> bool {
        let mut f = Functions::new(world);
        f.data = Some(d);
        f.scripts = Some(scripts);
        f.creature_can_use_item(&format!("{creature} {item}")).unwrap()
    }

    /// The script command CanUseItem (0x00665710) run with `cells` pushed in order (the last on top) and its two arguments:
    /// how the run ended and the stack it left.
    fn can_use_command(
        world: &mut crate::world::World,
        d: &Sheets,
        scripts: &mut Compiled,
        cells: &[crate::scripting::value::Value],
    ) -> (bool, Vec<crate::scripting::value::Value>) {
        use crate::scripting::machine::Op;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: crate::scripting::commands::names::CAN_USE_ITEM,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = Functions::new(world);
        f.data = Some(d);
        f.scripts = Some(scripts);
        let done = machine.run(&script, &mut f).is_ok();
        (done, machine.stack().to_vec())
    }

    /// Item property 500 a restriction whose script notes "ran" on the item and lets the creature use it.
    fn noting_restriction(d: &mut Sheets, creature: u32, item: u32) -> Compiled {
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::{Int, Object, String as Text};
        d.ints.insert((ITEM_PROPERTIES, "IPType", 500), RESTRICTION);
        d.strings
            .insert((ITEM_PROPERTIES, "ConditionScript", 500), "cond_500".into());
        let mut ops = vec![
            Op::Const(Int(1)),
            Op::Const(Text(std::sync::Arc::from("ran"))),
            Op::Const(Object(item)),
            Op::Action {
                command: crate::scripting::commands::names::SET_LOCAL_INT,
                args: 3,
            },
        ];
        ops.extend(set_can_use(creature, 1));
        Compiled::default().with("cond_500", ops)
    }

    /// CanUseItem 0x00665710: the creature is popped first (StackPopObject at 0x00665726), the item second (0x0066574A), and
    /// one int is pushed (StackPushInteger at 0x00665796), a cell under the two left as it was; the two swapped, the first
    /// is no creature and the answer 0.
    #[test]
    fn can_use_item_command_0x00665710_pops_the_creature_then_the_item() {
        use crate::scripting::value::Value::{Int, Object};
        let (mut world, creature, item) = usable_world();
        let d = sheets();
        let mut scripts = Compiled::default();
        assert_eq!(
            can_use_command(&mut world, &d, &mut scripts, &[Int(42), Object(item), Object(creature)]),
            (true, vec![Int(42), Int(1)])
        );
        assert_eq!(
            can_use_command(&mut world, &d, &mut scripts, &[Object(creature), Object(item)]),
            (true, vec![Int(0)])
        );
    }

    /// CanUseItem 0x00665710: with a creature and an item, `ForScript_CanUseItem` (CALL 0x006AE8B0 at 0x00665782) decides: 1
    /// when it passes, 0 when it refuses (a damaged item, a restriction whose script leaves 0); its restriction script runs.
    #[test]
    fn can_use_item_command_0x00665710_answers_for_script_can_use_item() {
        use crate::scripting::value::Value::{Int, Object};
        let mut d = sheets();
        let (mut world, creature, item) = usable_world();
        let args = [Object(item), Object(creature)];
        assert_eq!(
            can_use_command(&mut world, &d, &mut Compiled::default(), &args),
            (true, vec![Int(1)])
        );
        item_data(&mut world, item).damaged = true;
        assert_eq!(
            can_use_command(&mut world, &d, &mut Compiled::default(), &args),
            (true, vec![Int(0)])
        );
        item_data(&mut world, item).damaged = false;
        let mut notes = noting_restriction(&mut d, creature, item);
        item_data(&mut world, item).props.properties = vec![500];
        assert_eq!(can_use_command(&mut world, &d, &mut notes, &args), (true, vec![Int(1)]));
        assert_eq!(world.get(item).unwrap().locals.ints.get("ran").copied(), Some(1));
        let mut refuses = Compiled::default().with("cond_500", set_can_use(creature, 0));
        assert_eq!(
            can_use_command(&mut world, &d, &mut refuses, &args),
            (true, vec![Int(0)])
        );
    }

    /// CanUseItem 0x00665710: a first object that is no creature (GetCreatureById 0x005D58C0 null: none, a placeable, the
    /// item) or a second that is no item (GetItemById 0x005D5870 null: none, the creature) pushes 0 (ECX zeroed at
    /// 0x00665775, JZ at 0x00665779 and 0x0066577D), the item's restriction script never run.
    #[test]
    fn can_use_item_command_0x00665710_answers_zero_without_a_creature_and_an_item() {
        use crate::scripting::value::Value::{Int, Object};
        let mut d = sheets();
        let (mut world, creature, item) = usable_world();
        let placeable = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
        let mut notes = noting_restriction(&mut d, creature, item);
        item_data(&mut world, item).props.properties = vec![500];
        for (who, what) in [
            (OBJECT_INVALID, item),
            (placeable, item),
            (item, item),
            (creature, OBJECT_INVALID),
            (creature, creature),
        ] {
            assert_eq!(
                can_use_command(&mut world, &d, &mut notes, &[Object(what), Object(who)]),
                (true, vec![Int(0)]),
                "{who:#x} {what:#x}"
            );
        }
        assert_eq!(world.get(item).unwrap().locals.ints.get("ran"), None);
    }

    /// CanUseItem 0x00665710: with no item to pop (the second StackPopObject failing, JZ at 0x00665751) the command fails
    /// (-0x27F at 0x0066572F) and pushes no answer.
    #[test]
    fn can_use_item_command_0x00665710_fails_without_an_item_and_pushes_nothing() {
        use crate::scripting::value::Value::Object;
        let (mut world, creature, _) = usable_world();
        let d = sheets();
        let (done, stack) = can_use_command(&mut world, &d, &mut Compiled::default(), &[Object(creature)]);
        assert!(!done);
        assert!(
            !stack
                .iter()
                .any(|v| matches!(v, crate::scripting::value::Value::Int(_))),
            "{stack:?}"
        );
    }

    /// The creature's quickbar, locked or not (its party data's lock, `IsQuickbarLocked` 0x0071A1D0).
    fn give_bar(world: &mut crate::world::World, creature: u32, locked: bool) {
        let bar = crate::gui::quickbar::Quickbar {
            locked,
            ..Default::default()
        };
        world.interface.quickbars.insert(creature, bar);
    }

    /// 0x006AE905: a damaged item fails; the same item undamaged passes.
    #[test]
    fn can_use_item_0x006ae8b0_a_damaged_item_fails() {
        let (mut world, creature, item) = usable_world();
        let d = sheets();
        let mut scripts = Compiled::default();
        assert!(can_use(&mut world, &d, &mut scripts, creature, item));
        item_data(&mut world, item).damaged = true;
        assert!(!can_use(&mut world, &d, &mut scripts, creature, item));
    }

    /// 0x006AE916..0x006AE94D: an item with any ability but NO_ITEM_ABILITY, a negative one too, fails for a creature that may
    /// not change its equipment and whose bar is locked.
    #[test]
    fn can_use_item_0x006ae8b0_an_item_with_an_ability_fails_under_a_locked_bar() {
        let d = sheets();
        let mut scripts = Compiled::default();
        for ability in [11_106, 0, -1] {
            let (mut world, creature, item) = usable_world();
            world.get_mut(creature).unwrap().state.insert("can_change_equipment", 0);
            give_bar(&mut world, creature, true);
            item_data(&mut world, item).ability = ability;
            assert!(
                !can_use(&mut world, &d, &mut scripts, creature, item),
                "ability {ability}"
            );
        }
    }

    /// 0x006AE91B, 0x006AE92A, 0x006AE93B, 0x006AE94D: no ability, a creature allowed to change its equipment, one with no
    /// party data, or an unlocked bar, and the lock stops nothing.
    #[test]
    fn can_use_item_0x006ae8b0_the_lock_needs_an_ability_a_locked_bar_and_no_equipment_change() {
        let d = sheets();
        let locked_out = |ability: i32, can_change: i32, bar: Option<bool>| {
            let (mut world, creature, item) = usable_world();
            world
                .get_mut(creature)
                .unwrap()
                .state
                .insert("can_change_equipment", can_change);
            if let Some(locked) = bar {
                give_bar(&mut world, creature, locked);
            }
            item_data(&mut world, item).ability = ability;
            !can_use(&mut world, &d, &mut Compiled::default(), creature, item)
        };
        assert!(locked_out(5, 0, Some(true)));
        assert!(!locked_out(NO_ITEM_ABILITY, 0, Some(true)));
        assert!(!locked_out(5, 1, Some(true)));
        assert!(!locked_out(5, 0, None));
        assert!(!locked_out(5, 0, Some(false)));
    }

    /// Base item 3 asks 14 of property 1 (strength), of a pool member (the hero).
    fn strength_sheets() -> Sheets {
        let mut d = sheets();
        d.ints.insert((BITM_BASE, "ReqProp1", 3), 1);
        d.floats.insert((BITM_BASE, "ReqProp1Val", 3), 14.0);
        d
    }

    fn hero_with_strength(strength: f32) -> (crate::world::World, u32, u32) {
        let (mut world, _, item) = usable_world();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .properties
            .insert((1, crate::world::properties::BASE), strength);
        item_data(&mut world, item).base_item = 3;
        (world, hero, item)
    }

    /// 0x006AE974..0x006AE97B: a requirement the pool member does not meet fails; met, it passes.
    #[test]
    fn can_use_item_0x006ae8b0_an_unmet_requirement_fails() {
        let d = strength_sheets();
        let (mut world, hero, item) = hero_with_strength(11.0);
        assert!(!can_use(&mut world, &d, &mut Compiled::default(), hero, item));
        let (mut world, hero, item) = hero_with_strength(14.0);
        assert!(can_use(&mut world, &d, &mut Compiled::default(), hero, item));
    }

    /// 0x006AE95C: an item ignoring requirements skips them, but its restrictions and its slot test are still asked.
    #[test]
    fn can_use_item_0x006ae8b0_ignoring_requirements_skips_only_the_requirements() {
        let mut d = strength_sheets();
        let (mut world, hero, item) = hero_with_strength(11.0);
        item_data(&mut world, item).props.properties = vec![IGNORES];
        assert!(can_use(&mut world, &d, &mut Compiled::default(), hero, item));
        // A restriction that refuses still refuses.
        d.ints.insert((ITEM_PROPERTIES, "IPType", 500), RESTRICTION);
        d.strings
            .insert((ITEM_PROPERTIES, "ConditionScript", 500), "cond_500".into());
        item_data(&mut world, item).props.properties = vec![IGNORES, 500];
        let mut refuses = Compiled::default().with("cond_500", set_can_use(hero, 0));
        assert!(!can_use(&mut world, &d, &mut refuses, hero, item));
        // A slot the creature lacks still refuses.
        d.ints.insert((BITM_BASE, "EquippableSlots", 3), 0x200);
        item_data(&mut world, item).props.properties = vec![IGNORES];
        assert!(!can_use(&mut world, &d, &mut Compiled::default(), hero, item));
    }

    /// 0x006AE95C (`IgnoresRequirements` 0x00755E50): the property that skips the requirements is the one globals.gda
    /// names; with another id there, the item's 10000 skips nothing and the unmet requirement fails.
    #[test]
    fn can_use_item_0x006ae8b0_the_ignoring_property_is_the_globals() {
        let mut d = strength_sheets();
        set_ignore_global(&mut d, 7.0);
        let (mut world, hero, item) = hero_with_strength(11.0);
        item_data(&mut world, item).props.properties = vec![IGNORES];
        assert!(!can_use(&mut world, &d, &mut Compiled::default(), hero, item));
        item_data(&mut world, item).props.properties = vec![7];
        assert!(can_use(&mut world, &d, &mut Compiled::default(), hero, item));
    }

    /// 0x006AEA16, 0x006AEB4C: a restriction fails only on a 0 its script leaves; 1 and 2 pass.
    #[test]
    fn can_use_item_0x006ae8b0_a_restriction_fails_only_on_zero() {
        let mut d = sheets();
        d.ints.insert((ITEM_PROPERTIES, "IPType", 500), RESTRICTION);
        d.strings
            .insert((ITEM_PROPERTIES, "ConditionScript", 500), "cond_500".into());
        for (value, expect) in [(0, false), (1, true), (2, true)] {
            let (mut world, creature, item) = usable_world();
            item_data(&mut world, item).props.properties = vec![500];
            let mut scripts = Compiled::default().with("cond_500", set_can_use(creature, value));
            assert_eq!(
                can_use(&mut world, &d, &mut scripts, creature, item),
                expect,
                "SetCanUseItem {value}"
            );
        }
        // A restriction whose script sets nothing fails: the flag was cleared (0x006AEA27).
        let (mut world, creature, item) = usable_world();
        item_data(&mut world, item).props.properties = vec![500];
        world.get_mut(creature).unwrap().state.insert(CAN_USE_ITEM, 1);
        let mut scripts = Compiled::default().with("cond_500", vec![]);
        assert!(!can_use(&mut world, &d, &mut scripts, creature, item));
    }

    /// 0x006AEA1B: a property whose IPType is not 3 runs no script and leaves the creature's flag as it was.
    #[test]
    fn can_use_item_0x006ae8b0_a_property_of_another_type_runs_nothing() {
        let mut d = sheets();
        d.ints.insert((ITEM_PROPERTIES, "IPType", 502), 1);
        d.strings
            .insert((ITEM_PROPERTIES, "ConditionScript", 502), "cond_502".into());
        let (mut world, creature, item) = usable_world();
        item_data(&mut world, item).props.properties = vec![502];
        world.get_mut(creature).unwrap().state.insert(CAN_USE_ITEM, 5);
        let mut scripts = Compiled::default().with("cond_502", set_can_use(creature, 0));
        assert!(can_use(&mut world, &d, &mut scripts, creature, item));
        assert_eq!(world.get(creature).unwrap().state.get(CAN_USE_ITEM), Some(&5));
    }

    /// 0x006AEAA5..0x006AEB39: the restriction's script runs on the creature with event 70, its creator the creature,
    /// object 0 the item, object 1 the creature, int 0 the property.
    #[test]
    fn can_use_item_0x006ae8b0_a_restriction_runs_event_70_with_item_creature_and_property() {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TYPE, SET_LOCAL_INT,
            SET_LOCAL_OBJECT,
        };
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::{Int, Object, String as Text};
        let mut d = sheets();
        d.ints.insert((ITEM_PROPERTIES, "IPType", 500), RESTRICTION);
        d.strings
            .insert((ITEM_PROPERTIES, "ConditionScript", 500), "cond_500".into());
        let (mut world, creature, item) = usable_world();
        item_data(&mut world, item).props.properties = vec![500];
        let event = || Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        };
        let keep = |command: u16, name: &str| {
            vec![
                Op::Const(Text(std::sync::Arc::from(name))),
                Op::Const(Object(creature)),
                Op::Action { command, args: 3 },
            ]
        };
        let mut ops = vec![
            event(),
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
        ];
        ops.extend(keep(SET_LOCAL_INT, "kind"));
        ops.extend([
            event(),
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
        ]);
        ops.extend(keep(SET_LOCAL_OBJECT, "creator"));
        for (index, name) in [(0, "object0"), (1, "object1")] {
            ops.extend([
                Op::Const(Int(index)),
                event(),
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
            ]);
            ops.extend(keep(SET_LOCAL_OBJECT, name));
        }
        ops.extend([
            Op::Const(Int(0)),
            event(),
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
        ]);
        ops.extend(keep(SET_LOCAL_INT, "int0"));
        ops.extend(set_can_use(creature, 1));
        let mut scripts = Compiled::default().with("cond_500", ops);
        assert!(can_use(&mut world, &d, &mut scripts, creature, item));
        let locals = &world.get(creature).unwrap().locals;
        assert_eq!(locals.ints.get("kind").copied(), Some(EVENT_RESTRICTION));
        assert_eq!(locals.ints.get("int0").copied(), Some(500));
        assert_eq!(locals.objects.get("creator").copied(), Some(creature));
        assert_eq!(locals.objects.get("object0").copied(), Some(item));
        assert_eq!(locals.objects.get("object1").copied(), Some(creature));
    }

    /// 0x006AEB82..0x006AEB97: with slots, one must be among the creature's available ones (0xFF by the layout); none skips it.
    #[test]
    fn can_use_item_0x006ae8b0_an_item_needs_a_slot_the_creature_has() {
        let mut d = sheets();
        for (slots, expect) in [(0x200, false), (0x2, true), (0x202, true), (0, true)] {
            d.ints.insert((BITM_BASE, "EquippableSlots", 9), slots);
            let (mut world, creature, item) = usable_world();
            assert_eq!(
                can_use(&mut world, &d, &mut Compiled::default(), creature, item),
                expect,
                "slots {slots:#x}"
            );
        }
    }

    /// 0x006AEBEA..0x006AEC0A: fewer places held than the stack passes; a full stack only for a creature holding a place.
    #[test]
    fn can_use_item_0x006ae8b0_a_full_stack_is_only_for_a_creature_holding_a_place() {
        let d = sheets();
        let (mut world, creature, item) = usable_world();
        item_data(&mut world, item).reservations = vec![creature + 100];
        assert!(!can_use(&mut world, &d, &mut Compiled::default(), creature, item));
        item_data(&mut world, item).reservations = vec![creature + 100, creature];
        item_data(&mut world, item).stack = 2;
        assert!(can_use(&mut world, &d, &mut Compiled::default(), creature, item));
        item_data(&mut world, item).reservations = vec![creature + 100];
        assert!(can_use(&mut world, &d, &mut Compiled::default(), creature, item));
    }

    /// 0x006AEC0C: every step passed, the answer is true: an ability not locked out, requirements met, a restriction
    /// passed, a slot it has and a stack free.
    #[test]
    fn can_use_item_0x006ae8b0_passes_when_every_step_does() {
        let mut d = strength_sheets();
        d.ints.insert((ITEM_PROPERTIES, "IPType", 500), RESTRICTION);
        d.strings
            .insert((ITEM_PROPERTIES, "ConditionScript", 500), "cond_500".into());
        d.ints.insert((BITM_BASE, "EquippableSlots", 3), 0x10);
        let (mut world, hero, item) = hero_with_strength(20.0);
        let i = item_data(&mut world, item);
        i.ability = 11_106;
        i.props.properties = vec![500];
        let mut scripts = Compiled::default().with("cond_500", set_can_use(hero, 1));
        assert!(can_use(&mut world, &d, &mut scripts, hero, item));
    }

    /// `CCItem::HasReservation` (0x006AE360) seen through a full stack's test, where it alone answers: as many places as the
    /// stack holds.
    fn has_reservation(reservations: &[u32], creature: u32) -> bool {
        stack_free_to(reservations.len() as i32, reservations, creature)
    }

    /// 0x006AE36B: true exactly when the creature is in the +0x6EC list; an empty list holds nobody.
    #[test]
    fn has_reservation_0x006ae360_answers_whether_the_creature_is_listed() {
        assert!(!has_reservation(&[], 5));
        assert!(has_reservation(&[5], 5));
        assert!(!has_reservation(&[6], 5));
    }

    /// Another creature's place does not count for this one.
    #[test]
    fn has_reservation_0x006ae360_counts_only_the_creatures_own_place() {
        assert!(!has_reservation(&[1, 2, 3], 4));
        assert!(has_reservation(&[1, 2, 3], 2));
    }

    /// Wherever the creature is in the list, first, middle or last, it is found.
    #[test]
    fn has_reservation_0x006ae360_finds_the_creature_anywhere_in_the_list() {
        for list in [[7, 1, 2], [1, 7, 2], [1, 2, 7]] {
            assert!(has_reservation(&list, 7), "{list:?}");
        }
    }

    /// The question leaves the list as it was: asked twice, a creature not listed is still not listed.
    #[test]
    fn has_reservation_0x006ae360_asking_reserves_nothing() {
        let list = vec![1, 2];
        assert!(!has_reservation(&list, 3));
        assert!(!has_reservation(&list, 3));
        assert_eq!(list, vec![1, 2]);
    }

    /// `itemprps.ConditionScript` by row: each property's own script, `cond_<row>`; none for the properties listed.
    struct Conditions(&'static [i32]);

    impl Data for Conditions {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }

        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == ITEM_PROPERTIES && column == "ConditionScript" && !self.0.contains(&row))
                .then(|| format!("cond_{row}"))
        }
    }

    /// Compiled scripts by name.
    #[derive(Default)]
    struct Compiled(std::collections::HashMap<String, std::sync::Arc<crate::scripting::machine::Script>>);

    impl Compiled {
        fn with(mut self, name: &str, mut ops: Vec<crate::scripting::machine::Op>) -> Self {
            ops.push(crate::scripting::machine::Op::Retn);
            self.0.insert(
                name.into(),
                std::sync::Arc::new(crate::scripting::machine::Script::assemble(name, ops)),
            );
            self
        }
    }

    impl crate::scripting::events::Scripts for Compiled {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            self.0.get(name).cloned()
        }
    }

    /// `SetCanUseItem(creature, value)` (813).
    fn set_can_use(creature: u32, value: i32) -> Vec<crate::scripting::machine::Op> {
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::{Int, Object};
        vec![
            Op::Const(Int(value)),
            Op::Const(Object(creature)),
            Op::Action {
                command: crate::scripting::commands::names::SET_CAN_USE_ITEM,
                args: 2,
            },
        ]
    }

    /// `MeetsItemPropertyCondition` asked with these tables and scripts.
    fn meets(
        world: &mut crate::world::World,
        d: &Conditions,
        scripts: &mut Compiled,
        creature: u32,
        item: u32,
        property: i32,
    ) -> bool {
        let mut f = Functions::new(world);
        f.data = Some(d);
        f.scripts = Some(scripts);
        meets_item_property_condition(&mut f, creature, item, property)
    }

    /// 0x006ACFE5: the flag is cleared before the script runs, so a 1 left from before does not pass; neither a script that
    /// sets nothing nor a property with no script.
    #[test]
    fn meets_item_property_condition_0x006acf60_clears_the_flag_first() {
        let (mut world, creature, item) = creature_and_item();
        let mut scripts = Compiled::default().with("cond_7", vec![]);
        world.get_mut(creature).unwrap().state.insert(CAN_USE_ITEM, 1);
        assert!(!meets(&mut world, &Conditions(&[]), &mut scripts, creature, item, 7));
        world.get_mut(creature).unwrap().state.insert(CAN_USE_ITEM, 1);
        assert!(!meets(&mut world, &Conditions(&[8]), &mut scripts, creature, item, 8));
        assert_eq!(world.get(creature).unwrap().state.get(CAN_USE_ITEM), Some(&0));
    }

    /// 0x006AD025: the script run is the property's own row's `ConditionScript`.
    #[test]
    fn meets_item_property_condition_0x006acf60_runs_the_rows_condition_script() {
        let (mut world, creature, item) = creature_and_item();
        let mut scripts = Compiled::default()
            .with("cond_7", set_can_use(creature, 1))
            .with("cond_9", set_can_use(creature, 0));
        let d = Conditions(&[]);
        assert!(meets(&mut world, &d, &mut scripts, creature, item, 7));
        assert!(!meets(&mut world, &d, &mut scripts, creature, item, 9));
    }

    /// 0x006AD05B..0x006AD0A4: event 70, its creator the creature, object 0 the item, object 1 the creature, int 0 the property,
    /// run on the creature at once.
    #[test]
    fn meets_item_property_condition_0x006acf60_runs_event_70_with_item_creature_and_property() {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TYPE, SET_LOCAL_INT,
            SET_LOCAL_OBJECT,
        };
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::{Int, Object, String as Text};
        let (mut world, creature, item) = creature_and_item();
        let event = || Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        };
        let keep = |command: u16, name: &str| {
            vec![
                Op::Const(Text(std::sync::Arc::from(name))),
                Op::Const(Object(creature)),
                Op::Action { command, args: 3 },
            ]
        };
        let mut ops = vec![
            event(),
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
        ];
        ops.extend(keep(SET_LOCAL_INT, "kind"));
        ops.extend([
            event(),
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
        ]);
        ops.extend(keep(SET_LOCAL_OBJECT, "creator"));
        for (index, name) in [(0, "object0"), (1, "object1")] {
            ops.extend([
                Op::Const(Int(index)),
                event(),
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
            ]);
            ops.extend(keep(SET_LOCAL_OBJECT, name));
        }
        ops.extend([
            Op::Const(Int(0)),
            event(),
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
        ]);
        ops.extend(keep(SET_LOCAL_INT, "int0"));
        ops.extend(set_can_use(creature, 1));
        let mut scripts = Compiled::default().with("cond_7", ops);
        assert!(meets(&mut world, &Conditions(&[]), &mut scripts, creature, item, 7));
        let locals = &world.get(creature).unwrap().locals;
        assert_eq!(locals.ints.get("kind").copied(), Some(EVENT_RESTRICTION));
        assert_eq!(locals.ints.get("int0").copied(), Some(7));
        assert_eq!(locals.objects.get("creator").copied(), Some(creature));
        assert_eq!(locals.objects.get("object0").copied(), Some(item));
        assert_eq!(locals.objects.get("object1").copied(), Some(creature));
    }

    /// 0x006AD0E6 (CMP 1, SETZ): only exactly 1 passes; 0, 2 and -1 fail.
    #[test]
    fn meets_item_property_condition_0x006acf60_passes_only_on_exactly_one() {
        for (value, expect) in [(1, true), (0, false), (2, false), (-1, false)] {
            let (mut world, creature, item) = creature_and_item();
            let mut scripts = Compiled::default().with("cond_7", set_can_use(creature, value));
            assert_eq!(
                meets(&mut world, &Conditions(&[]), &mut scripts, creature, item, 7),
                expect,
                "SetCanUseItem {value}"
            );
        }
    }

    /// 0x006ACFE5 at each call: a pass does not carry over to the next question, whose script sets nothing.
    #[test]
    fn meets_item_property_condition_0x006acf60_asks_each_question_afresh() {
        let (mut world, creature, item) = creature_and_item();
        let mut scripts = Compiled::default()
            .with("cond_7", set_can_use(creature, 1))
            .with("cond_9", vec![]);
        let d = Conditions(&[]);
        assert!(meets(&mut world, &d, &mut scripts, creature, item, 7));
        assert!(!meets(&mut world, &d, &mut scripts, creature, item, 9));
        assert!(meets(&mut world, &d, &mut scripts, creature, item, 7));
    }

    /// `DeliverEventScript` 0x0069865D (the name's length 0) from 0x006AD0D3: a row with no condition script, or one that
    /// names a script not there, runs nothing, not the creature's own script either, and fails.
    #[test]
    fn meets_item_property_condition_0x006acf60_fails_with_no_script_to_run() {
        let (mut world, creature, item) = creature_and_item();
        world.get_mut(creature).unwrap().script = "own".into();
        let mut scripts = Compiled::default().with("own", set_can_use(creature, 1));
        assert!(!meets(&mut world, &Conditions(&[8]), &mut scripts, creature, item, 8));
        assert!(!meets(&mut world, &Conditions(&[]), &mut scripts, creature, item, 9));
    }

    /// `DeliverEventScript` 0x00698633 (`IsEventEnabled`) from 0x006AD0D3: a creature with event 70 switched off has no
    /// script run, so the flag stays 0 and the answer is false; switched on again, the script passes.
    #[test]
    fn meets_item_property_condition_0x006acf60_fails_where_the_event_is_switched_off() {
        let (mut world, creature, item) = creature_and_item();
        let mut scripts = Compiled::default().with("cond_7", set_can_use(creature, 1));
        let d = Conditions(&[]);
        world
            .get_mut(creature)
            .unwrap()
            .disabled_events
            .insert(EVENT_RESTRICTION);
        assert!(!meets(&mut world, &d, &mut scripts, creature, item, 7));
        world
            .get_mut(creature)
            .unwrap()
            .disabled_events
            .remove(&EVENT_RESTRICTION);
        assert!(meets(&mut world, &d, &mut scripts, creature, item, 7));
    }

    /// `DeliverEventScript` 0x00698675..0x00698685 from 0x006AD0D3: the event's target, which the function leaves none, is
    /// the creature for the script.
    #[test]
    fn meets_item_property_condition_0x006acf60_event_target_is_the_creature() {
        use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TARGET, SET_LOCAL_OBJECT};
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::{Object, String as Text};
        let (mut world, creature, item) = creature_and_item();
        let mut ops = vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TARGET,
                args: 1,
            },
            Op::Const(Text(std::sync::Arc::from("target"))),
            Op::Const(Object(creature)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
        ];
        ops.extend(set_can_use(creature, 1));
        let mut scripts = Compiled::default().with("cond_7", ops);
        assert!(meets(&mut world, &Conditions(&[]), &mut scripts, creature, item, 7));
        let locals = &world.get(creature).unwrap().locals;
        assert_eq!(locals.objects.get("target").copied(), Some(creature));
    }

    /// `DeliverEventScript` 0x006986B8..0x0069880E from 0x006AD0D3: after the script, a listener of the creature's event 70
    /// is sent `EVENT_TYPE_LISTENER` (21), its creator the creature; the answer is the script's all the same.
    #[test]
    fn meets_item_property_condition_0x006acf60_tells_the_creatures_listeners() {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, SET_LOCAL_INT, SET_LOCAL_OBJECT,
        };
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::{Object, String as Text};
        let (mut world, creature, item) = creature_and_item();
        let listener = world.add(ObjectType::Creature, "listener", "", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "hears".into();
        world.listen(creature, listener, EVENT_RESTRICTION);
        let read = |command: u16, set: u16, name: &str| {
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action { command, args: 1 },
                Op::Const(Text(std::sync::Arc::from(name))),
                Op::Const(Object(listener)),
                Op::Action { command: set, args: 3 },
            ]
        };
        let mut hears = read(GET_EVENT_TYPE, SET_LOCAL_INT, "kind");
        hears.extend(read(GET_EVENT_CREATOR, SET_LOCAL_OBJECT, "creator"));
        let mut scripts = Compiled::default()
            .with("cond_7", set_can_use(creature, 1))
            .with("hears", hears);
        assert!(meets(&mut world, &Conditions(&[]), &mut scripts, creature, item, 7));
        let locals = &world.get(listener).unwrap().locals;
        assert_eq!(
            locals.ints.get("kind").copied(),
            Some(crate::scripting::events::LISTENER)
        );
        assert_eq!(locals.objects.get("creator").copied(), Some(creature));
    }
}
