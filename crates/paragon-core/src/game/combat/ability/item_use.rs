//! Ability availability, item sources and quickbar orders.

use super::{AbilityRow, target_valid};
use crate::game::abilities::gate;
use crate::game::combat::attack::FAILED;
use crate::game::commands::{Location, USE_ABILITY};
use crate::game::party::item_abilities;
use crate::game::{Game, combat};
use crate::gui::quickbar;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::abi_base;
use crate::world::World;
use crate::world::game::Data;
use std::borrow::Cow;

/// abi_base's `AbilityType` of an item ability (`ABILITY_TYPE_ITEM`).
pub const ITEM_TYPE: i32 = 4;

/// Whether an ability is an item's: its abi_base `AbilityType` is [`ITEM_TYPE`] (`Abilities::SetItemObjectForAbility`
/// 0x006A0DA0's test; 0x00719990).
pub(super) fn is_item_ability(data: &dyn Data, ability: i32) -> bool {
    abi_base::ability_type(data, ability) == Some(ITEM_TYPE)
}

/// The item an item ability is used from (the UseAbility step, `0x00743F50`: "object 1, or found by the string 0's tag
/// through `0x006A6400`", which looks in the user's inventory by ability and tag; DAOLib dev/ABILITIES.md and
/// script_commands/inventory.md). `given` is the command's object 1: the exe fetches it with `GetItemById` alone
/// (0x0074413A, 0x005D5870), so any item that exists, whoever holds it; else [`find_ability_item`] over the caster's
/// backpack, called with its flag clear (`PUSH 0` at 0x007440A9, before the `CALL` at 0x007440B4).
pub fn item_for_use(world: &World, caster: u32, ability: i32, tag: &str, given: u32) -> Option<u32> {
    if given != OBJECT_INVALID {
        return world.item(given).map(|_| given);
    }
    find_ability_item(world, caster, ability, tag, false)
}

/// `CCCreature::FindAbilityItem` (0x006A6400): in the creature's backpack alone (its inventory's +8 `ItemLocation`,
/// excluding plot items, copper and equipment), the first item carrying `ability` and, for a nonempty `tag`, that tag
/// (case-blind, `EqualsNoCase`). Failing a tag match, the first item of the ability whose tag differs is the answer
/// unless `exact_only` (the exe's flag byte, set by `RemoveItemAbilityFromMembers`, clear for `UseAbilityStart` and
/// `SetQuickslot`).
pub fn find_ability_item(world: &World, holder: u32, ability: i32, tag: &str, exact_only: bool) -> Option<u32> {
    let mut fallback = None;
    for item in world.inventory_list(holder, crate::game::items::inventory::InventoryList::Backpack) {
        let Some(o) = world
            .get(item)
            .filter(|_| world.item(item).is_some_and(|i| i.ability == ability))
        else {
            continue;
        };
        if tag.is_empty() || o.tag.eq_ignore_ascii_case(tag) {
            return Some(item);
        }
        fallback = fallback.or(Some(item));
    }
    fallback.filter(|_| !exact_only)
}

/// `CanUseAbility(ability, 0, 0)` as the aim's check asks it (`GameModeExplore::CheckTargeting` 0x00711E80): no reason
/// kept and no tag ([`gate::can_use_ability`]). Err is the −1 of a refusal.
pub fn usable(game: &mut Game<'_>, caster: u32, ability: i32) -> Result<(), i32> {
    gate::can_use_ability(game, caster, ability, "")
        .map(|_| ())
        .map_err(|r| r.status)
}

/// The checks of one use as the command's builder makes them (`Commands::UseAbilityStart` 0x00743F50), with the item it
/// carries (`tag`, the command's string 0, and `given`, its object 1), before anything is queued:
/// - the caster there, alive (`ForScript_IsDead` 0x00695300, 0x00743FBC) and a creature (its slot 0x10 answering one,
///   0x00743FCD: a placeable told to use an ability queues nothing);
/// - the row's `AbilityType`, `TargetType` and `Range` read (0x0074401F, 0x0074403F, 0x0074405F), none refusing;
/// - for an item ability (0x0074406E), the item: object 1, else found by the tag ([`item_for_use`], 0x00744085,
///   0x007440BB), which must exist (0x0074413A);
/// - [`gate::can_use_ability`] with that item's tag (`item + 0xB8` pushed at 0x00744151), or none for another type
///   (0x0074415F), and no reason (0x00744161).
///
/// Ok is the row and the item (`OBJECT_INVALID` where the ability is not an item's); Err the command's status and the
/// refusal in words, for a caller that answers a person (the remote control).
pub fn check_use_why(
    game: &mut Game<'_>,
    caster: u32,
    ability: i32,
    tag: &str,
    given: u32,
) -> Result<(AbilityRow, u32), (i32, String)> {
    if game.world.get(caster).is_none() || game.world.creature_dead(caster) {
        return Err((FAILED, "the caster is gone or dead".into()));
    }
    if !combat::is_creature(game.world, caster) {
        return Err((FAILED, "the caster is not a creature".into()));
    }
    let row = AbilityRow::read(game.tables, ability)
        .ok_or_else(|| (FAILED, "the ability has no readable row in abi_base".to_owned()))?;
    let (item, item_tag) = if row.ability_type == ITEM_TYPE {
        let item = item_for_use(game.world, caster, ability, tag, given).ok_or_else(|| {
            (
                FAILED,
                "no item of that ability (and tag) in the caster's inventory".to_owned(),
            )
        })?;
        let item_tag = game.world.get(item).map_or("", |o| o.tag.as_str());
        // The gate can run restriction scripts. Keep the selected item's tag across that mutable call,
        // borrowing the command's own tag when it already matches exactly.
        let item_tag = if item_tag == tag {
            Cow::Borrowed(tag)
        } else {
            Cow::Owned(item_tag.to_owned())
        };
        (item, item_tag)
    } else {
        (OBJECT_INVALID, Cow::Borrowed(""))
    };
    gate::can_use_ability(game, caster, ability, &item_tag).map_err(|r| (r.status, r.why))?;
    Ok((row, item))
}

/// One use of an item, ordered as the quickbar's click or the remote control does: the item's ability (`ability`, or
/// where `None` the item's own, `GetItemAbilityId`) on `target` (the caster itself where `None`), or at `point` with no
/// target (the ground the player aimed at, #340: `Orders::UseAbility` 0x007F6690 puts the point in the command's vector
/// 0 and target -1 in its object 0), as a `CommandUseAbility` carrying the item (object 1 and its tag), put in place of
/// what the caster was doing. Err is the reason in words when the use is refused at once (the item not the caster's,
/// with no ability, no stack, a cooldown, a disabling effect, a target the ability does not take); the scripts' own
/// refusals (COMMAND_PENDING) come later, as the command's status. Ok is the ability used.
pub fn use_item(
    game: &mut Game<'_>,
    caster: u32,
    item: u32,
    target: Option<u32>,
    ability: Option<i32>,
    point: Option<Vec3>,
) -> Result<i32, String> {
    let (object, source) = game
        .world
        .get(item)
        .zip(game.world.item(item))
        .ok_or("that object is not an item")?;
    let ability = ability.unwrap_or(source.ability);
    if ability <= 0 {
        return Err("the item has no ability".into());
    }
    // The command keeps the tag the item had before the gate could run restriction scripts.
    let tag = object.tag.clone();
    let (row, _) = check_use_why(game, caster, ability, &tag, item).map_err(|(_, why)| why)?;
    let tables = game.tables;
    let world = &mut *game.world;
    let target = match (target, point) {
        (Some(t), _) => t,
        (None, Some(_)) => OBJECT_INVALID,
        (None, None) => caster,
    };
    if !target_valid(world, caster, target, row.target_type) {
        return Err(format!(
            "the target is not valid for the ability (its TargetType is {})",
            row.target_type
        ));
    }
    world.clear_all_commands(tables, caster);
    world.add_command(
        caster,
        crate::game::commands::CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            floats: vec![-1.0],
            objects: vec![target, item],
            strings: vec![tag],
            location: point.map(|position| Location {
                area: world.place(caster).map_or(OBJECT_INVALID, |o| o.area),
                position,
                ..Location::default()
            }),
            ..crate::game::commands::CommandData::default()
        },
    );
    Ok(ability)
}

/// `CreatureAbilities::FindInstance(ability, no tag)` (0x0062AF90): none for an ability with no `AbilityType`
/// (0x0062AF9C); else the instance list of its type (`GetInstanceList`, 0x00629F90: types 2, 3 and 4 have their own,
/// any other the default list), walked by the ability alone (`AbilityInstance::FindInList`). Type 4, an item's ability,
/// is the creature's item-ability instances (the party's `item_abilities`); the others are the abilities the creature
/// has. Whether one was found.
pub fn find_instance(world: &World, data: &dyn Data, who: u32, ability: i32) -> bool {
    find_instance_for(world, data, who, ability, "").is_some()
}

/// `CreatureAbilities::FindInstance(ability, tag)` (0x0062AF90) with an item's tag: as [`find_instance`], the list
/// walked by `AbilityInstance::FindInList` for the ability and the tag (equal without case; an empty tag takes the
/// ability's first). The creature's own abilities have instances with no tag, so a tag finds none of them. The instance
/// found is given by its `SourceItem` (+0xB8): an item instance's item, `OBJECT_INVALID` for one of the creature's own
/// abilities.
pub(crate) fn find_instance_for(world: &World, data: &dyn Data, who: u32, ability: i32, tag: &str) -> Option<u32> {
    let kind = abi_base::ability_type(data, ability).unwrap_or(0);
    if kind == 0 {
        return None;
    }
    if kind == ITEM_TYPE {
        return item_abilities::instance_of(world, who, ability, tag).map(|i| i.item);
    }
    (tag.is_empty() && world.abilities(who).is_some_and(|o| o.holds(ability))).then_some(OBJECT_INVALID)
}

/// `CCCreatureStats::GetAbilityGuiInfo` (0x00719A70): the instance `FindInstance` finds for the ability and tag (as
/// [`find_instance`], with the tag), by its `SourceItem`; none for stats without their `CreatureAbilities` (the party
/// data, +0x1B4 null, 0x00719A78).
pub fn get_ability_gui_info(world: &World, data: &dyn Data, who: u32, ability: i32, tag: &str) -> Option<u32> {
    if !quickbar::has_party_data(world, who) {
        return None;
    }
    find_instance_for(world, data, who, ability, tag)
}
