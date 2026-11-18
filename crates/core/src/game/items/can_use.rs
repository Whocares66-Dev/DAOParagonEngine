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
use crate::world::World;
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
    if let Some(o) = f.game.world.get_mut(creature) {
        o.state.insert(CAN_USE_ITEM, 0);
    }
    let script = f
        .game
        .tables
        .and_then(|d| d.m2da_string(ITEM_PROPERTIES, "ConditionScript", property, ""))
        .unwrap_or_default();
    let mut e = EventData::new(EVENT_RESTRICTION);
    e.creator = creature;
    e.data.set_objects(vec![item, creature]);
    e.data.set_ints(vec![property]);
    if f.game.scripts.is_some() {
        if let Err(error) = f.deliver(creature, e, &script) {
            f.game.print(format!("an item's restriction: {error}"));
        }
    } else if !script.is_empty() {
        // No script machine in this call's hands: the world's own runs the row's script, inside this call.
        f.game.world.deliver_now(creature, e, Some(script));
    }
    f.game
        .world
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
pub fn quickbar_locked_out(world: &World, creature: u32) -> bool {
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
        if self
            .game
            .world
            .get(creature)
            .is_none_or(|o| o.kind != ObjectType::Creature)
        {
            return false;
        }
        let Some(i) = crate::game::items::inventory::item(self.game.world, item) else {
            return false;
        };
        let (damaged, ability, base, material) = (i.damaged, i.ability, i.base_item, i.material);
        let properties = i.props.properties.clone();
        // Only the one value is no ability here (`CMP EAX, 0x30D40` at 0x006AE916): any other, a negative one too, is held by the lock.
        if damaged || (ability != NO_ITEM_ABILITY && quickbar_locked_out(self.game.world, creature)) {
            return false;
        }
        let Some(d) = self.game.tables else {
            return true;
        };
        if !ignores_requirements(Some(d), &properties) {
            let in_pool = crate::game::party::membership::in_pool(self.game.world, creature);
            for index in 0..requirement_count(d, base) {
                let has_magic = self
                    .game
                    .world
                    .get(creature)
                    .is_some_and(|o| o.abilities.holds(COMBAT_MAGIC));
                let strength =
                    crate::world::creature::life::property(self.game.world, self.game.tables(), creature, 1, TOTAL)
                        .unwrap_or(0.0);
                let magic =
                    crate::world::creature::life::property(self.game.world, self.game.tables(), creature, 4, TOTAL)
                        .unwrap_or(0.0);
                let has = |a: i32| a == COMBAT_MAGIC && has_magic;
                let total = |p: i32| if p == 1 { strength } else { magic };
                let (property, value) = item_requirement(d, base, material, index, Some((&has, &total)));
                let total = crate::world::creature::life::property(
                    self.game.world,
                    self.game.tables(),
                    creature,
                    property,
                    TOTAL,
                )
                .unwrap_or(0.0);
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
        let tag = self.game.world.get(creature).map_or("", |o| o.tag.as_str());
        let item_slots = self.base_column(item, "EquippableSlots").unwrap_or(0);
        slot_fits(item_slots, available_slots(d, tag))
            && crate::game::items::inventory::item(self.game.world, item)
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
        let is = |id: u32, kind: ObjectType| self.game.world.get(id).is_some_and(|o| o.kind == kind);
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
                    let has = |a: i32| c.member.abilities.holds(a);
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
pub(crate) fn reserve_for_use(world: &mut World, creature: u32, item: u32) -> bool {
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
pub(crate) fn release_for_use(world: &mut World, creature: u32, item: u32) {
    if item != OBJECT_INVALID
        && let Some(i) = world.get_mut(item).and_then(|o| o.item.as_mut())
    {
        i.reservations.retain(|c| *c != creature);
    }
}

#[cfg(test)]
mod tests {}
