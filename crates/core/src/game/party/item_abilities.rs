//! The item abilities a party member holds: the `AbilityInstance`s of `CreatureAbilities` (stats +0x168, `GetInstanceList(4)`),
//! one list a creature, which `CCCreatureStats::CanUseAbility` (0x0071CE90) asks for an item ability before anything else
//! (`HasAbilitySource` 0x0071C0A0, then `CreatureAbilities::CanUseItem` 0x0062AA80). The backpack is shared by the pool, the
//! instances are not: a pool member without one cannot use the item, whatever the pack holds.
//!
//! Made when an item with an ability enters the party's pack (`CCParty::OnItemAdded` 0x006313A0 ->
//! `AddItemAbilityToMembers` 0x0062FA70): unless the hero already has a source for the ability and the item's tag, one
//! `AddAbility` (0x0071EAC0 -> `CreatureAbilities::AddOrUpdateInstance` 0x0062D760) on every creature of the pool (+0x240). Taken
//! away when the item leaves it (`OnItemRemoved` 0x00631470 -> `RemoveItemAbilityFromMembers` 0x0062FB40): when the
//! first active member's instance holds that very item, another item of the pack with the ability and the same tag takes
//! its place on every member (`CCCreature::FindAbilityItem`'s exact-tag search), else the instance goes from every member.
//! A creature joining the pool is given the hero's (`AddToPool` 0x0063A020 -> `GuiAbilitiesAddIfNotOwner` 0x00719B30 ->
//! `AddInstancesToStats` 0x0062A8A0).
//!
//! A load is the same path: the party's pack is read by `Inventory::Load` (0x00740790) after every pool member
//! (`CCParty::Load` 0x00637D50: the members first, then the inventory), through `ListItemLocation::LoadItemList`
//! (0x007CA990) and `ItemLocation::LoadItemList` (0x007626C0), which adds each saved item, in the list's order, by the
//! location's `Add` (0x00762240, whose success tail calls the owner's `OnItemAdded`). So each item with an ability goes
//! through `AddItemAbilityToMembers` with the pool as it stands, as an item arriving does, and each creature is told of
//! an ability new to it: creature +0xC58, which keeps `AddAbility` quiet, is set only inside `CCCreature::Load`
//! (0x006ABDC0), not while the party's pack is read. Nothing is rebuilt apart from that; the type-4 ability list is not
//! saved (`LoadFromStruct` 0x0071EDC0 reads the lists of types 1 to 3 only, the enable bytes at 0x00B174A0). Worn items'
//! own instances (the creature's possessor, 0x006A2EE0) do not exist: equipping makes no instance, so a worn item's
//! ability is refused as the exe does.

use crate::game::abilities::giving::Removal;
use crate::game::items::can_use::has_item_ability;
use crate::game::party::membership::members;
use crate::game::party::membership::pool;
use crate::world::World;

/// One item ability a creature holds: the ability, the tag of the item that gives it (lower case: tags compare without
/// case) and that item's id (`AbilityInstance` +0xB8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemInstance {
    pub ability: i32,
    pub tag: String,
    pub item: u32,
}

/// An instance of `ability` for `tag` in a creature's list (`AbilityInstance::FindInList`: the ability, and
/// the tag equal without case where one is asked; an empty tag asks for the first of the ability).
fn find<'a>(list: &'a [ItemInstance], ability: i32, tag: &str) -> Option<&'a ItemInstance> {
    list.iter()
        .find(|i| i.ability == ability && (tag.is_empty() || i.tag.eq_ignore_ascii_case(tag)))
}

/// `AddOrUpdateInstance` (0x0062D760): one instance for the ability and tag. The search tag is the item's tag, empty where the
/// item id resolves to no item (0x0062D7F1). A new instance has the constructor's SourceItem -1 and empty tag
/// (`AbilityInstance::AbilityInstance` 0x0075A230). Where the item exists, the found or new instance takes its id and its tag
/// as the item has it (SourceItem +0xB8, SourceItemTag +0xC8, 0x0062D896 not taken); with no item, a found instance keeps
/// both.
fn add_or_update(list: &mut Vec<ItemInstance>, ability: i32, item: Option<(u32, &str)>) {
    let tag = item.map_or("", |(_, t)| t);
    // The search is `FindInList` (0x0062D81D): an empty tag takes the ability's first instance, whatever its tag.
    let at = match list
        .iter()
        .position(|i| i.ability == ability && (tag.is_empty() || i.tag.eq_ignore_ascii_case(tag)))
    {
        Some(at) => at,
        None => {
            list.push(ItemInstance {
                ability,
                tag: String::new(),
                item: crate::scripting::value::OBJECT_INVALID,
            });
            list.len() - 1
        }
    };
    if let Some((id, tag)) = item {
        list[at].item = id;
        list[at].tag = tag.to_owned();
    }
}

/// The instance a creature holds for an ability and an item tag (`HasItemAbilitySource` 0x0062AA20 without an item id).
pub fn instance_of<'a>(world: &'a World, who: u32, ability: i32, tag: &str) -> Option<&'a ItemInstance> {
    find(world.party_state.item_abilities.get(&who)?, ability, tag)
}

/// `AbilityChains::CreateAbilityInstance(ability, 0, tag, resref)` (0x0062D960, its one caller the quickbar's rebuild
/// 0x0062E763) for an item ability: a new instance, the constructor's SourceItem -1 (0x0075A230), its SourceItemTag (+0xC8) the
/// tag as given (0x0062DA02), appended to the creature's item-ability list (`GetInstanceList` 0x00629F90 of the type,
/// `push_back` 0x0062DA54). Its resref (+0x118) and the display it reads from it (`ReadItemDisplay` 0x0062A1B0) are the
/// slot's template, which the interface reads from the slot.
pub(crate) fn create_ability_instance(world: &mut World, who: u32, ability: i32, tag: &str) {
    world
        .party_state
        .item_abilities
        .entry(who)
        .or_default()
        .push(ItemInstance {
            ability,
            tag: tag.to_owned(),
            item: crate::scripting::value::OBJECT_INVALID,
        });
}

/// `CCCreatureStats::HasAbilitySource` (0x0071C0A0): for a creature with the party's data (stats +0x1B4, tested at
/// 0x0071C0A8; the jump to it at 0x0071C0AA) `CreatureAbilities::HasItemAbilitySource` (0x0062AA20): an instance of the ability and `tag` whose item
/// (`SourceItem` +0xB8) is set, not −1, and is `item` where one is given; for one without, the ability in its own ability
/// list (`HasAbility(ability, 0)` 0x0071BEC0, called at 0x0071C0B8), the tag and the item not asked.
pub fn has_ability_source(world: &World, who: u32, ability: i32, tag: &str, item: Option<u32>) -> bool {
    if crate::gui::quickbar::has_party_data(world, who) {
        instance_of(world, who, ability, tag)
            .is_some_and(|i| i.item != crate::scripting::value::OBJECT_INVALID && item.is_none_or(|id| id == i.item))
    } else {
        world.get(who).is_some_and(|o| o.abilities.holds(ability))
    }
}

/// An item's ability and tag, none for an item with no ability (`INVALID_ITEM_ABILITY`, 200000: the test of 0x0063144A).
fn ability_of(world: &World, item: u32) -> Option<(i32, String)> {
    let o = world.get(item)?;
    let ability = o.item.as_ref()?.ability;
    has_item_ability(ability).then(|| (ability, o.tag.clone()))
}

/// `CCParty::AddItemAbilityToMembers` (0x0062FA70) for an item that has entered the party's pack, to the creatures of
/// the pool.
pub(crate) fn on_item_added(world: &mut World, item: u32) {
    let to = pool(world);
    add_item_ability_to_members(world, item, &to);
}

/// `CCCreature::AddAbility(ability, item)` (0x006A8A70): the item's ability given to a creature with the item
/// ([`crate::game::abilities::giving`]), with the installed script machine's tables where one is installed.
fn add_ability(world: &mut World, creature: u32, ability: i32, item: u32) {
    world.with_script_host(|f| {
        crate::game::abilities::giving::add_ability(
            &mut f.game,
            creature,
            ability,
            Some(item),
            crate::game::abilities::giving::Acquisition::Live,
        )
    });
}

/// `CCCreature::RemoveAbility(ability, tag, flag)` (0x006A8A40): the item ability taken in the mode `how`
/// ([`crate::game::abilities::giving`]).
fn remove_ability(world: &mut World, creature: u32, ability: i32, tag: &str, how: Removal) {
    let kind = crate::game::abilities::held::AbilityType::Item;
    world.with_script_host(|f| {
        crate::game::abilities::giving::remove_ability(&mut f.game, creature, ability, kind, tag, how)
    });
}

/// The interface's instance of an item ability made or given its item (`CreatureAbilities::AddOrUpdateInstance`
/// 0x0062D760, from `AddAbility`), for a creature with the party's data. Every shipped item's AbilityID has an abi_base
/// row, so the record test (`GuiAbilityRecords::Find`, 0x0062D7AD) passes for each; it is a `left` row in
/// dev/ledger_notes.csv.
pub(crate) fn add_or_update_instance(world: &mut World, creature: u32, ability: i32, item: Option<(u32, &str)>) {
    add_or_update(
        world.party_state.item_abilities.entry(creature).or_default(),
        ability,
        item,
    );
}

/// The interface's instance of an item ability and `tag` let go (`CreatureAbilities::RemoveAbility` 0x0062CF60,
/// `AbilityInstance::FindInList`: an empty tag the first of the ability), for a creature with the party's data: kept
/// with no source item (`ResetAttributes`) while the current bar has a slot for the ability and tag
/// (`HasQuickslotFor`), else the bar's slots for it emptied (`RemoveQuickslotsFor`) and the instance destroyed.
pub(crate) fn remove_instance(world: &mut World, creature: u32, ability: i32, tag: &str) {
    if !crate::gui::quickbar::has_party_data(world, creature) {
        return;
    }
    let found = world.party_state.item_abilities.get(&creature).and_then(|l| {
        l.iter()
            .position(|i| i.ability == ability && (tag.is_empty() || i.tag.eq_ignore_ascii_case(tag)))
    });
    let Some(at) = found else { return };
    let slotted = world
        .interface
        .quickbars
        .get(&creature)
        .is_some_and(|b| b.has_quickslot_for(ability, tag));
    if !slotted {
        crate::gui::quickbar::remove_quickslots_for(world, creature, ability, Some(tag));
    }
    if let Some(l) = world.party_state.item_abilities.get_mut(&creature) {
        if slotted {
            l[at].item = crate::scripting::value::OBJECT_INVALID;
        } else {
            l.remove(at);
        }
    }
}

/// `CCParty::AddItemAbilityToMembers` (0x0062FA70)'s gates and loop: nothing for an item without an ability (0x0062FA8C),
/// with no hero (0x0062FAA7), or where the hero already has a source of the ability for the item's tag (`HasAbilitySource`
/// with no item id, 0x0062FACB); else `AddAbility` on each creature of `to` (`CCCreature::AddAbility`, the call at
/// 0x0062FB25).
fn add_item_ability_to_members(world: &mut World, item: u32, to: &[u32]) {
    let Some((ability, tag)) = ability_of(world, item) else {
        return;
    };
    if world.get(world.hero()).is_none() || has_ability_source(world, world.hero(), ability, &tag, None) {
        return;
    }
    for &m in to {
        add_ability(world, m, ability, item);
    }
}

/// `CCParty::RemoveItemAbilityFromMembers` (0x0062FB40) for an item that has left the party's pack (the pack no longer
/// holds it). `ability` and `tag` are the item's own. Only where the first of the active party (+0x234) had this very
/// item as the source of the ability and tag (`HasAbilitySource` with the item's id): another item of the pack with the
/// ability and the tag (`CCCreature::FindAbilityItem` 0x006A6400 exact) becomes the source on every active member
/// (`AddAbility`); with none, the ability is taken from every active member (`RemoveAbility`), the vector kept
/// ([`Removal::KeepAbility`]) where an item of the ability with another tag is still held
/// (`FindAbilityItem`'s fallback), else as a whole. The pool's members outside the active party keep theirs.
pub(crate) fn remove_item_ability_from_members(world: &mut World, item: u32, ability: i32, tag: &str) {
    if !has_item_ability(ability) {
        return;
    }
    let active = members(world);
    let Some(&first) = active.first() else {
        return;
    };
    if !has_ability_source(world, first, ability, tag, Some(item)) {
        return;
    }
    let of_ability = |i: u32| {
        i != item
            && world
                .get(i)
                .is_some_and(|o| o.item.as_ref().is_some_and(|d| d.ability == ability))
    };
    let pack = world.backpack(first);
    let same = pack
        .iter()
        .copied()
        .find(|&i| of_ability(i) && (tag.is_empty() || world.get(i).is_some_and(|o| o.tag.eq_ignore_ascii_case(tag))));
    let other = pack.iter().copied().any(of_ability);
    for m in active {
        match same {
            Some(src) => add_ability(world, m, ability, src),
            None if other => remove_ability(world, m, ability, tag, Removal::KeepAbility),
            None => remove_ability(world, m, ability, tag, Removal::Whole),
        }
    }
}

/// A creature joining the pool is given the hero's instances (`GuiAbilitiesAddIfNotOwner` 0x00719B30 ->
/// `AddInstancesToStats` 0x0062A8A0): `AddAbility` for each instance with a source item, so the joiner's vector gains
/// each and the new ones are announced.
pub(crate) fn on_join_pool(world: &mut World, who: u32) {
    let hero = world.hero();
    if who == hero {
        return;
    }
    let Some(from) = world.party_state.item_abilities.get(&hero).cloned() else {
        return;
    };
    for i in from {
        if i.item != crate::scripting::value::OBJECT_INVALID {
            // The instance's `AddAbility` (0x0062A958).
            add_ability(world, who, i.ability, i.item);
        }
    }
}

/// A creature out of the pool has no party data (`CCParty::RemoveFromPartyPool` 0x0063B8B0 calls
/// `CCCreatureStats::UnregisterAttributes` 0x00719B70 at 0x0063B962, which deletes the stats' `CreatureAbilities` and sets +0x1B4 to
/// 0): the instances go, and with them what the party data holds here, the quick bars and the auto level-up. What the
/// creature's own ability vector has stays: nothing takes a type-4 ability out of a creature leaving the pool (the one
/// that might, `CCParty::Remove` 0x006377E0's `GuiAbilitiesRemoveIfOwner` call at 0x006378EB, acts only for a creature
/// that is still the first of the active list, which `Remove` has just taken the creature out of at 0x00637828). A
/// creature that joins again is given a new party data (`AddToPool` 0x0063A020, which makes it when the creature has none).
/// With the party data, `UnregisterAttributes` empties the creature's heroic stat list (`DeleteHeroicStatList` 0x00796FF0,
/// the CALL at 0x00719E83). The exe does all this only for a creature with party data (0x00719BA0), which every pool member
/// has (`EnsurePartyData` 0x0071CCD0 as it joins). Its twelve `RemoveMember` calls (0x00719BA6 to 0x00719E54: QuickSlots,
/// QuickbarExpandValue, QuickbarLocked, AutoLevelUp, PromptAutoLevelUp, Spells, Talents, Skills, ItemAbilities and the
/// three chains) take the party data's members out of the stats' attribute map; there is no such map here, the interface
/// tree reading each from the state this removes.
pub(crate) fn on_leave_pool(world: &mut World, who: u32) {
    world.party_state.item_abilities.remove(&who);
    world.interface.quickbars.remove(&who);
    world.interface.auto_level_up.remove(&who);
    if let Some(o) = world.get_mut(who) {
        o.properties.delete_heroic(); // CALL 0x00796FF0 at 0x00719E83
    }
}
