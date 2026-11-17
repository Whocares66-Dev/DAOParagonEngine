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
fn add_or_update_instance(list: &mut Vec<ItemInstance>, ability: i32, item: Option<(u32, &str)>) {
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
        world.get(who).is_some_and(|o| o.abilities.contains(&ability))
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

/// `EVENT_TYPE_ABILITY_ACQUIRED` (script.ldf).
const ABILITY_ACQUIRED: i32 = 73;

/// `QueueAbilityAcquiredEvent`'s first int for an ability given (`AddAbility` 0x0071EAC0 passes 1) and one taken
/// (`RemoveAbility` 0x0071EF00 passes -1, and -1 for the item).
const ACQUIRED: i32 = 1;
const LOST: i32 = -1;

/// `CCCreatureStats::QueueAbilityAcquiredEvent` (0x0071A450): for an item ability (type 4) only, the event is queued with
/// no delay (`AIMaster::AddEventDeltaTime`), the creature its creator and target, objects 0 the creature and 1 the item
/// (`Abilities::SetItemObjectForAbility` 0x006A0DA0, which sets object 1 for a type-4 ability), ints 0 `given` and 1 the
/// ability.
fn queue_ability_acquired_event(world: &mut World, creature: u32, ability: i32, item: u32, given: i32) {
    let mut event = crate::scripting::events::EventData::new(ABILITY_ACQUIRED);
    event.creator = creature;
    event.target = creature;
    event.objects = vec![creature, item];
    event.ints = vec![given, ability];
    let at = world.now;
    world.queue_delayed(crate::scripting::events::Queued {
        at,
        event,
        script: None,
    });
}

/// `CCCreatureStats::AddAbility(ability, 4, item)` (0x0071EAC0, through `CCCreature::AddAbility`) for an item's ability:
/// the creature's type-4 vector (stats +0x180, kept in [`crate::world::state::object::Object::abilities`] with the other types) gains
/// the ability once, whatever the item's tag; one already there with an item given goes on to the instance only. A
/// creature with party data then has the instance of the ability and the item's tag made or given this item
/// (`CreatureAbilities::AddOrUpdateInstance` 0x0062D760). Only an ability new to the vector is announced (the test of 0x0071EC77 on
/// creature +0xC58, which only `CCCreature::Load` 0x006ABDC0 sets, around a `LoadFromStruct` 0x0071EDC0 that gives no type-4
/// ability: it is never set where this is called, a load of the party's pack included). The vector and the instances are two things in the exe: the vector is
/// what `HasAbility` (0x0071BEC0), `GetAbilityCount` and `RemoveAbility`'s gate read, the instances what
/// `HasAbilitySource` (0x0071C0A0) and the quick bar read. The add's passive and animation tree are taken by the
/// creature's next `sync_passives` (no type-4 row of abi_base has a `Passive_ID`).
fn add_ability(world: &mut World, creature: u32, ability: i32, item: u32) {
    // An item id that resolves to no item still makes or finds the instance, with an empty tag (0x0062D7F1).
    let tag = world
        .get(item)
        .filter(|i| i.kind == crate::world::state::object::ObjectType::Item)
        .map(|i| i.tag.clone());
    let Some(o) = world.get_mut(creature) else {
        return;
    };
    let new = o.abilities.add_ability(ability);
    if new && crate::game::party::membership::in_party(world, creature) {
        crate::game::combat::perception::refresh_survival(world, None);
    }
    if crate::gui::quickbar::has_party_data(world, creature) {
        // CALL 0x0071EC68 (AddAbility into AddOrUpdateInstance). Every shipped item's AbilityID has an abi_base row, so the
        // record test (`GuiAbilityRecords::Find`, 0x0062D7AD) passes for each; it is a `left` row in dev/ledger_notes.csv.
        add_or_update_instance(
            world.party_state.item_abilities.entry(creature).or_default(),
            ability,
            tag.as_deref().map(|t| (item, t)),
        );
    }
    if new {
        queue_ability_acquired_event(world, creature, ability, item, ACQUIRED);
    }
}

/// How `RemoveAbility` takes an item's ability (its `kind` argument): [`Removal::Instance`] (2) leaves the creature's
/// type-4 vector as it is and only lets go of the instance; [`Removal::Whole`] (3) takes the ability out of the vector
/// too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    Instance,
    Whole,
}

/// `CCCreatureStats::RemoveAbility(ability, 4, tag, kind)` (0x0071EF00) for an item ability. Nothing at all for an
/// ability not in the creature's type-4 vector (`HasAbility`, the jump at its head). [`Removal::Whole`] tells the
/// creature (ABILITY_ACQUIRED, -1 for the given and the item) and takes the ability out of the vector, the party's
/// tracking worked out again for a member (`CCParty::UpdateSurvival`). Then, for a creature with party data, the
/// instance of the ability and `tag` (`CreatureAbilities::RemoveAbility` 0x0062CF60, `AbilityInstance::FindInList`: an empty tag
/// the first of the ability): kept with no source item (`ResetAttributes`) while the current bar has a slot for the
/// ability and tag (`HasQuickslotFor`), else the bar's slots for it emptied (`RemoveQuickslotsFor`) and the instance
/// destroyed. Last the creature's queued uses of the ability go (`RemoveQueuedAbilityCommands` 0x0071E0D0).
pub(crate) fn remove_ability(world: &mut World, creature: u32, ability: i32, tag: &str, how: Removal) {
    if !world.get(creature).is_some_and(|o| o.abilities.contains(&ability)) {
        return;
    }
    if how == Removal::Whole {
        // `QueueAbilityAcquiredEvent(ability, -1, -1)` (CALL at 0x0071EF73), for a mode other than 2 (0x0071EF66).
        queue_ability_acquired_event(world, creature, ability, crate::scripting::value::OBJECT_INVALID, LOST);
        if let Some(o) = world.get_mut(creature) {
            o.abilities.remove(&ability);
        }
        // `CCParty::UpdateSurvival` for a creature in the party (`IsInParty`, tested at 0x0071EFF6).
        if crate::game::party::membership::in_party(world, creature) {
            crate::game::combat::perception::refresh_survival(world, None);
        }
    }
    if crate::gui::quickbar::has_party_data(world, creature) {
        let found = world.party_state.item_abilities.get(&creature).and_then(|l| {
            l.iter()
                .position(|i| i.ability == ability && (tag.is_empty() || i.tag.eq_ignore_ascii_case(tag)))
        });
        if let Some(at) = found {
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
    }
    world.remove_queued_ability_commands(creature, ability);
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
/// ([`Removal::Instance`]) where an item of the ability with another tag is still held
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
            None if other => remove_ability(world, m, ability, tag, Removal::Instance),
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
    crate::world::properties::delete_heroic_stat_list(world, who); // CALL 0x00796FF0 at 0x00719E83
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::ItemData;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    const POULTICE: i32 = 200_011;
    /// Fixture: an item's object id.
    const ITEM_A: u32 = 2;
    /// Fixture: another item's object id.
    const ITEM_B: u32 = 3;

    /// `AddOrUpdateInstance` 0x0062D760 searches with `FindInList` (0x0062D81D): an empty tag takes the ability's first
    /// instance, whatever its tag, so no second instance is made for the ability.
    #[test]
    fn add_or_update_instance_0x0062d760_refreshes_the_first_instance_for_an_empty_tag() {
        let mut list = vec![ItemInstance {
            ability: POULTICE,
            tag: "tag_a".into(),
            item: 1,
        }];
        // An item with an empty tag: the first instance is found, and the item's id and its (empty) tag are written to it.
        add_or_update_instance(&mut list, POULTICE, Some((ITEM_A, "")));
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].item, list[0].tag.as_str()), (ITEM_A, ""));
        add_or_update_instance(&mut list, POULTICE, Some((ITEM_B, "TAG_B")));
        assert_eq!(list.len(), 2, "a tag that is asked for must match");
        assert_eq!(
            list[1].tag, "TAG_B",
            "the item's tag is kept as the item has it (0x0062D896)"
        );
    }

    /// `AddOrUpdateInstance` 0x0062D760 with an item id that resolves to no item (0x0062D7F1 taken): the search tag stays
    /// empty, so the ability's first instance is found and keeps its item and tag (the item writes skipped, 0x0062D896); with
    /// none, a new instance is made with the constructor's SourceItem -1 and empty tag.
    #[test]
    fn add_or_update_instance_0x0062d760_makes_or_keeps_an_instance_for_a_missing_item() {
        let mut list = Vec::new();
        add_or_update_instance(&mut list, POULTICE, None);
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].item, list[0].tag.as_str()),
            (crate::scripting::value::OBJECT_INVALID, "")
        );
        let mut list = Vec::new();
        add_or_update_instance(&mut list, POULTICE, Some((ITEM_A, "tag_a")));
        add_or_update_instance(&mut list, POULTICE, None);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].item, list[0].tag.as_str()), (ITEM_A, "tag_a"));
    }

    /// `AddOrUpdateInstance` 0x0062D760: with no instance of the ability for the item's tag (0x0062D81D taken), a new one
    /// is appended at the list's end (0x0062D85D), holding the item's id (+0xB8) and its tag (+0xC8).
    #[test]
    fn add_or_update_instance_0x0062d760_appends_a_new_instance_with_the_item() {
        let mut list = vec![ItemInstance {
            ability: OTHER,
            tag: "other".into(),
            item: ITEM_B,
        }];
        add_or_update_instance(&mut list, POULTICE, Some((ITEM_A, "pot")));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].ability, OTHER, "the old instance stays first");
        assert_eq!(
            list[1],
            ItemInstance {
                ability: POULTICE,
                tag: "pot".into(),
                item: ITEM_A,
            }
        );
    }

    /// `AddOrUpdateInstance` 0x0062D760: an instance of the ability whose tag equals the item's without case is found and
    /// updated in place (0x0062D898..0x0062D8C4): the new item's id, and the tag as the item has it; no second one.
    #[test]
    fn add_or_update_instance_0x0062d760_updates_the_instance_of_the_tag_in_place() {
        let mut list = vec![
            ItemInstance {
                ability: OTHER,
                tag: "pot".into(),
                item: ITEM_A,
            },
            ItemInstance {
                ability: POULTICE,
                tag: "pot".into(),
                item: ITEM_A,
            },
        ];
        add_or_update_instance(&mut list, POULTICE, Some((ITEM_B, "Pot")));
        assert_eq!(list.len(), 2);
        assert_eq!((list[1].item, list[1].tag.as_str()), (ITEM_B, "Pot"));
        assert_eq!(
            (list[0].item, list[0].tag.as_str()),
            (ITEM_A, "pot"),
            "another ability's instance is untouched"
        );
    }

    /// `AddOrUpdateInstance` 0x0062D760 searches with the item's tag (0x0062D7F3): an instance of the ability with
    /// another tag is left as it is and a second instance is made for the new tag.
    #[test]
    fn add_or_update_instance_0x0062d760_another_tag_is_a_second_instance() {
        let mut list = vec![ItemInstance {
            ability: POULTICE,
            tag: "tag_a".into(),
            item: ITEM_A,
        }];
        add_or_update_instance(&mut list, POULTICE, Some((ITEM_B, "tag_b")));
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].item, list[0].tag.as_str()), (ITEM_A, "tag_a"));
        assert_eq!((list[1].item, list[1].tag.as_str()), (ITEM_B, "tag_b"));
    }

    /// `AddAbility` 0x0071EAC0 for an ability the creature already holds, with an item of the same tag, goes on to
    /// `AddOrUpdateInstance` (0x0071EC68): the instance's source moves to the new item, the list keeps its length.
    #[test]
    fn add_or_update_instance_0x0062d760_add_ability_moves_a_held_instance_to_the_new_item() {
        let (mut world, _, active, _) = party();
        let a = item(&mut world, "pot", POULTICE);
        let b = item(&mut world, "POT", POULTICE);
        add_ability(&mut world, active, POULTICE, a);
        assert_eq!(instance_of(&world, active, POULTICE, "pot").map(|i| i.item), Some(a));
        add_ability(&mut world, active, POULTICE, b);
        let list = &world.party_state.item_abilities[&active];
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].item, list[0].tag.as_str()), (b, "POT"));
    }

    fn item(world: &mut World, tag: &str, ability: i32) -> u32 {
        let id = world.add(
            ObjectType::Item,
            tag,
            tag,
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let mut data = ItemData::of(&crate::game::items::ItemTemplate::default());
        data.ability = ability;
        data.stack = 1;
        world.get_mut(id).unwrap().item = Some(data);
        id
    }

    /// A world with the hero, an active follower and an available one.
    fn party() -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 2, Vec3::ZERO);
        let hero = world.hero();
        let active = world.add(ObjectType::Creature, "active", "active", area, Vec3::ZERO);
        let idle = world.add(ObjectType::Creature, "idle", "idle", area, Vec3::ZERO);
        crate::game::party::membership::restore_follower_state(&mut world, active, 1);
        crate::game::party::membership::restore_follower_state(&mut world, idle, 2);
        (world, hero, active, idle)
    }

    #[test]
    fn an_item_arriving_is_given_to_the_pool() {
        let (mut world, hero, active, idle) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        for who in [hero, active, idle] {
            assert_eq!(instance_of(&world, who, POULTICE, "POT").map(|i| i.item), Some(it));
        }
        assert!(instance_of(&world, hero, POULTICE + 1, "").is_none());
    }

    /// A creature given an item ability it did not hold is told once, ABILITY_ACQUIRED with the item and the ability;
    /// a second item of another tag with the same ability gives it nothing new (`QueueAbilityAcquiredEvent` 0x0071A450,
    /// by `AddAbility` for a new ability only).
    #[test]
    fn a_new_item_ability_is_announced_once_to_each_member() {
        let (mut world, hero, active, idle) = party();
        let told = |w: &World, who| {
            w.pending_events()
                .into_iter()
                .filter(|(to, q)| *to == who && q.event.kind == ABILITY_ACQUIRED)
                .map(|(_, q)| (q.event.objects.clone(), q.event.ints.clone()))
                .collect::<Vec<_>>()
        };
        let first = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, first);
        let other = item(&mut world, "pot2", POULTICE);
        on_item_added(&mut world, other);
        for who in [hero, active, idle] {
            assert_eq!(told(&world, who), [(vec![who, first], vec![1, POULTICE])]);
        }
    }

    /// `RemoveAbility` 0x0071EF73: a held item ability taken as a whole tells the creature, ABILITY_ACQUIRED with ints
    /// (-1, ability) (`QueueAbilityAcquiredEvent(ability, -1, -1)` 0x0071A450); mode 2 (0x0071EF66) skips the event and the
    /// erase, so the creature still holds the ability.
    #[test]
    fn remove_ability_0x0071ef00_tells_of_an_item_ability_taken_as_a_whole() {
        let (mut world, hero, ..) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        let lost = |w: &World| {
            w.pending_events()
                .into_iter()
                .filter(|(to, q)| {
                    *to == hero && q.event.kind == ABILITY_ACQUIRED && q.event.ints.first() == Some(&LOST)
                })
                .map(|(_, q)| q.event.ints.clone())
                .collect::<Vec<_>>()
        };
        remove_ability(&mut world, hero, POULTICE, "pot", Removal::Instance);
        assert!(lost(&world).is_empty(), "mode 2: no event");
        assert!(
            world.get(hero).unwrap().abilities.contains(&POULTICE),
            "mode 2: still held"
        );
        remove_ability(&mut world, hero, POULTICE, "pot", Removal::Whole);
        assert_eq!(lost(&world), [vec![-1, POULTICE]]);
        assert!(!world.get(hero).unwrap().abilities.contains(&POULTICE));
    }

    /// `AddAbility` 0x0071EB34: an item ability already held, given with an item, jumps to the instance update
    /// (`AddOrUpdateInstance` 0x0062D760 at 0x0071EC68) without a second entry in the vector: an item of another tag
    /// makes its own instance and the creature still holds the ability once.
    #[test]
    fn add_ability_0x0071eac0_a_held_item_ability_given_with_an_item_only_updates_the_instance() {
        let (mut world, hero, ..) = party();
        let first = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, first);
        let other = item(&mut world, "pot2", POULTICE);
        on_item_added(&mut world, other);
        let held = world
            .get(hero)
            .unwrap()
            .abilities
            .iter()
            .filter(|a| **a == POULTICE)
            .count();
        assert_eq!(held, 1);
        assert_eq!(instance_of(&world, hero, POULTICE, "pot").map(|i| i.item), Some(first));
        assert_eq!(instance_of(&world, hero, POULTICE, "pot2").map(|i| i.item), Some(other));
    }

    #[test]
    fn an_item_without_an_ability_makes_none() {
        let (mut world, hero, ..) = party();
        let it = item(&mut world, "sword", 200_000);
        on_item_added(&mut world, it);
        assert!(!world.party_state.item_abilities.contains_key(&hero));
    }

    #[test]
    fn a_second_item_of_the_tag_is_not_a_second_source() {
        let (mut world, hero, ..) = party();
        let (a, b) = (item(&mut world, "pot", POULTICE), item(&mut world, "pot", POULTICE));
        on_item_added(&mut world, a);
        on_item_added(&mut world, b);
        assert_eq!(instance_of(&world, hero, POULTICE, "pot").map(|i| i.item), Some(a));
        assert_eq!(world.party_state.item_abilities[&hero].len(), 1);
    }

    /// `RemoveItemAbilityFromMembers` (0x0062FB40) acts on the active party only: an available member keeps its instance.
    #[test]
    fn a_removed_item_passes_its_place_or_ends_the_instance() {
        let (mut world, hero, active, idle) = party();
        let (a, b) = (item(&mut world, "pot", POULTICE), item(&mut world, "pot", POULTICE));
        on_item_added(&mut world, a);
        world.get_mut(world.party()).unwrap().inventory.push(b);
        // The first leaves while another of its tag is held: the other takes over, on every active member.
        remove_item_ability_from_members(&mut world, a, POULTICE, "pot");
        assert_eq!(instance_of(&world, active, POULTICE, "pot").map(|i| i.item), Some(b));
        assert_eq!(instance_of(&world, idle, POULTICE, "pot").map(|i| i.item), Some(a));
        // An item that is not the instance's source changes nothing.
        remove_item_ability_from_members(&mut world, a, POULTICE, "pot");
        assert_eq!(instance_of(&world, hero, POULTICE, "pot").map(|i| i.item), Some(b));
        // The last one leaving ends it.
        world.get_mut(world.party()).unwrap().inventory.clear();
        remove_item_ability_from_members(&mut world, b, POULTICE, "pot");
        assert!(instance_of(&world, hero, POULTICE, "pot").is_none());
        assert!(instance_of(&world, active, POULTICE, "pot").is_none());
        assert!(instance_of(&world, idle, POULTICE, "pot").is_some());
    }

    /// Queues a use of `ability` on `who` (`USE_ABILITY`, the ability its int 0).
    fn queue_use(world: &mut World, who: u32, ability: i32) {
        let queued = world.add_command(
            who,
            crate::game::commands::CommandData {
                kind: crate::game::commands::USE_ABILITY,
                ints: vec![ability],
                ..crate::game::commands::CommandData::default()
            },
        );
        assert!(queued);
    }

    /// The ABILITY_ACQUIRED events queued for `who` with `LOST` as int 0: (objects, ints).
    fn lost(world: &World, who: u32) -> Vec<(Vec<u32>, Vec<i32>)> {
        world
            .pending_events()
            .into_iter()
            .filter(|(to, q)| *to == who && q.event.kind == ABILITY_ACQUIRED && q.event.ints.first() == Some(&LOST))
            .map(|(_, q)| (q.event.objects.clone(), q.event.ints.clone()))
            .collect()
    }

    fn uses_queued(world: &World, who: u32, ability: i32) -> usize {
        world
            .get(who)
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == crate::game::commands::USE_ABILITY && c.ints.first() == Some(&ability))
            .count()
    }

    /// `CCCreature::RemoveAbility` 0x006A8A40 with its flag set passes kind 2 (`3 - (flag != 0)`, 0x006A8A48): the
    /// ability stays in the creature's type-4 vector and no loss is announced (0x0071EF66), but the instance goes and
    /// the queued uses of the ability with it.
    #[test]
    fn remove_ability_0x006a8a40_with_the_flag_set_keeps_the_ability_and_drops_the_instance() {
        let (mut world, _, active, _) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        queue_use(&mut world, active, POULTICE);
        remove_ability(&mut world, active, POULTICE, "pot", Removal::Instance);
        assert!(world.get(active).unwrap().abilities.contains(&POULTICE));
        assert!(lost(&world, active).is_empty());
        assert!(instance_of(&world, active, POULTICE, "pot").is_none());
        assert_eq!(uses_queued(&world, active, POULTICE), 0);
    }

    /// `CCCreature::RemoveAbility` 0x006A8A40 with its flag clear passes kind 3: the ability leaves the type-4 vector
    /// and ABILITY_ACQUIRED is queued with -1 for the given and for the item, besides the instance going.
    #[test]
    fn remove_ability_0x006a8a40_with_the_flag_clear_takes_the_whole_ability() {
        let (mut world, _, active, _) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        queue_use(&mut world, active, POULTICE);
        remove_ability(&mut world, active, POULTICE, "pot", Removal::Whole);
        assert!(!world.get(active).unwrap().abilities.contains(&POULTICE));
        assert_eq!(
            lost(&world, active),
            [(
                vec![active, crate::scripting::value::OBJECT_INVALID],
                vec![LOST, POULTICE]
            )]
        );
        assert!(instance_of(&world, active, POULTICE, "pot").is_none());
        assert_eq!(uses_queued(&world, active, POULTICE), 0);
    }

    /// The removal is of type 4 (PUSH 0x4 at 0x006A8A55), and `CCCreatureStats::RemoveAbility` does nothing for an
    /// ability not in that vector (`HasAbility` at its head): its instance and its queued uses stay, whatever the kind.
    #[test]
    fn remove_ability_0x006a8a40_leaves_a_creature_without_the_ability_unchanged() {
        for how in [Removal::Instance, Removal::Whole] {
            let (mut world, _, active, _) = party();
            world.party_state.item_abilities.insert(
                active,
                vec![ItemInstance {
                    ability: POULTICE,
                    tag: "pot".into(),
                    item: ITEM_A,
                }],
            );
            queue_use(&mut world, active, POULTICE);
            remove_ability(&mut world, active, POULTICE, "pot", how);
            assert_eq!(
                instance_of(&world, active, POULTICE, "pot").map(|i| i.item),
                Some(ITEM_A)
            );
            assert_eq!(uses_queued(&world, active, POULTICE), 1);
            assert!(lost(&world, active).is_empty());
        }
    }

    /// The ability id and the source tag reach the stats unchanged (0x006A8A50..0x006A8A57): only the instance of that
    /// ability and tag goes; another tag's instance of the ability and another ability's stay. An empty tag takes the
    /// first instance of the ability.
    #[test]
    fn remove_ability_0x006a8a40_takes_only_the_instance_of_the_ability_and_tag() {
        let (mut world, _, active, _) = party();
        let (pot, elixir, other) = (
            item(&mut world, "pot", POULTICE),
            item(&mut world, "elixir", POULTICE),
            item(&mut world, "pot", OTHER),
        );
        for it in [pot, elixir, other] {
            on_item_added(&mut world, it);
        }
        remove_ability(&mut world, active, POULTICE, "ELIXIR", Removal::Instance);
        assert!(instance_of(&world, active, POULTICE, "elixir").is_none());
        assert_eq!(instance_of(&world, active, POULTICE, "pot").map(|i| i.item), Some(pot));
        assert_eq!(instance_of(&world, active, OTHER, "pot").map(|i| i.item), Some(other));
        remove_ability(&mut world, active, POULTICE, "", Removal::Instance);
        assert!(instance_of(&world, active, POULTICE, "pot").is_none());
        assert_eq!(instance_of(&world, active, OTHER, "pot").map(|i| i.item), Some(other));
    }

    /// `RemoveItemAbilityFromMembers` 0x0062FB40 sets the flag (SETNZ at 0x0062FC66) where an item of the ability with
    /// another tag is still held, so the members keep the ability; with none left it is cleared and the ability goes.
    #[test]
    fn remove_ability_0x006a8a40_flag_follows_another_tag_still_held() {
        let (mut world, hero, active, _) = party();
        let (pot, elixir) = (item(&mut world, "pot", POULTICE), item(&mut world, "elixir", POULTICE));
        on_item_added(&mut world, pot);
        on_item_added(&mut world, elixir);
        world.get_mut(world.party()).unwrap().inventory.push(elixir);
        remove_item_ability_from_members(&mut world, pot, POULTICE, "pot");
        for who in [hero, active] {
            assert!(world.get(who).unwrap().abilities.contains(&POULTICE));
            assert!(instance_of(&world, who, POULTICE, "pot").is_none());
            assert!(lost(&world, who).is_empty());
        }
        world.get_mut(world.party()).unwrap().inventory.clear();
        remove_item_ability_from_members(&mut world, elixir, POULTICE, "elixir");
        for who in [hero, active] {
            assert!(!world.get(who).unwrap().abilities.contains(&POULTICE));
            assert_eq!(lost(&world, who).len(), 1);
        }
    }

    /// The ABILITY_ACQUIRED events queued for `who` with `ACQUIRED` as int 0: (objects, ints).
    fn acquired(world: &World, who: u32) -> Vec<(Vec<u32>, Vec<i32>)> {
        world
            .pending_events()
            .into_iter()
            .filter(|(to, q)| *to == who && q.event.kind == ABILITY_ACQUIRED && q.event.ints.first() == Some(&ACQUIRED))
            .map(|(_, q)| (q.event.objects.clone(), q.event.ints.clone()))
            .collect()
    }

    /// `CCCreature::AddAbility` 0x006A8A70 passes the ability id unchanged and type 4 (the PUSH 0x4 at 0x006A8A84): the
    /// creature afterwards holds that ability, appended to what it held, and no other.
    #[test]
    fn add_ability_0x006a8a70_gives_the_ability_id_as_passed() {
        let (mut world, _, active, _) = party();
        let it = item(&mut world, "pot", POULTICE);
        assert!(!world.get(active).unwrap().abilities.contains(&POULTICE));
        add_ability(&mut world, active, POULTICE, it);
        let before: Vec<i32> = world.get(active).unwrap().abilities.iter().copied().collect();
        add_ability(&mut world, active, OTHER, it);
        let held: Vec<i32> = world.get(active).unwrap().abilities.iter().copied().collect();
        assert_eq!(held[..before.len()], before[..]);
        assert_eq!(held[before.len()..], [OTHER]);
        assert!(held.contains(&POULTICE));
    }

    /// `CCCreature::AddAbility` 0x006A8A70 passes the source object's id (+4, 0x006A8A77) as the item: the instance of
    /// the ability holds that item, under the item's own tag.
    #[test]
    fn add_ability_0x006a8a70_makes_the_source_object_the_instances_item() {
        let (mut world, hero, active, _) = party();
        let it = item(&mut world, "Pot_Tag", POULTICE);
        add_ability(&mut world, active, POULTICE, it);
        let list = &world.party_state.item_abilities[&active];
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].ability, list[0].item, list[0].tag.as_str()),
            (POULTICE, it, "Pot_Tag")
        );
        assert!(
            !world.party_state.item_abilities.contains_key(&hero),
            "only the creature called on is given it"
        );
    }

    /// `CCCreature::AddAbility` 0x006A8A70 gates nothing itself; the stats' `AddAbility` (0x0071EAC0) adds the ability
    /// once and announces it only when new (ABILITY_ACQUIRED: the creature and the item, 1 and the ability). A second
    /// item of the ability adds no second copy and no second event; it only makes its tag's instance.
    #[test]
    fn add_ability_0x006a8a70_adds_and_announces_a_new_ability_once() {
        let (mut world, _, active, _) = party();
        let (a, b) = (item(&mut world, "pot", POULTICE), item(&mut world, "pot2", POULTICE));
        add_ability(&mut world, active, POULTICE, a);
        assert_eq!(acquired(&world, active), [(vec![active, a], vec![ACQUIRED, POULTICE])]);
        add_ability(&mut world, active, POULTICE, b);
        assert_eq!(acquired(&world, active), [(vec![active, a], vec![ACQUIRED, POULTICE])]);
        assert_eq!(
            world
                .get(active)
                .unwrap()
                .abilities
                .iter()
                .filter(|&&x| x == POULTICE)
                .count(),
            1
        );
        assert_eq!(instance_of(&world, active, POULTICE, "pot").map(|i| i.item), Some(a));
        assert_eq!(instance_of(&world, active, POULTICE, "pot2").map(|i| i.item), Some(b));
    }

    /// Fixture: the creature holding the instances.
    const WHO: u32 = 7;
    /// Fixture: another ability.
    const OTHER: i32 = 200_012;

    /// A world where `WHO` holds `list`, in that order.
    fn holding(list: &[(i32, &str, u32)]) -> World {
        let mut world = World::default();
        world.party_state.item_abilities.insert(
            WHO,
            list.iter()
                .map(|&(ability, tag, item)| ItemInstance {
                    ability,
                    tag: tag.into(),
                    item,
                })
                .collect(),
        );
        world
    }

    fn found(world: &World, ability: i32, tag: &str) -> Option<u32> {
        instance_of(world, WHO, ability, tag).map(|i| i.item)
    }

    /// `AbilityInstance::FindInList` (0x0062A300): with an empty tag (its length tested at 0x0062A367) the first instance of
    /// the ability in list order is returned (0x0062A39B), whatever its tag.
    #[test]
    fn find_in_list_0x0062a300_takes_the_first_instance_of_the_ability_for_no_tag() {
        let world = holding(&[(OTHER, "pot", 1), (POULTICE, "tag_a", ITEM_A), (POULTICE, "", ITEM_B)]);
        assert_eq!(found(&world, POULTICE, ""), Some(ITEM_A));
    }

    /// `AbilityInstance::FindInList` (0x0062A300): with a tag, an instance of the ability is returned only where its tag
    /// (+0xC8) equals the asked one without case (`EqualsNoCase`, 0x0062A37B); one of another tag is passed over.
    #[test]
    fn find_in_list_0x0062a300_matches_the_tag_without_case() {
        let world = holding(&[(POULTICE, "tag_a", ITEM_A), (POULTICE, "Tag_B", ITEM_B)]);
        assert_eq!(found(&world, POULTICE, "TAG_B"), Some(ITEM_B));
        assert_eq!(found(&world, POULTICE, "tag_A"), Some(ITEM_A));
        assert_eq!(found(&world, POULTICE, "tag_c"), None);
    }

    /// `AbilityInstance::FindInList` (0x0062A300): an instance of another ability is never returned (0x0062A35D), even with
    /// the tag asked; with no match the answer is null (0x0062A395).
    #[test]
    fn find_in_list_0x0062a300_passes_over_other_abilities() {
        let world = holding(&[(OTHER, "pot", ITEM_A)]);
        assert_eq!(found(&world, POULTICE, "pot"), None);
        assert_eq!(found(&world, POULTICE, ""), None);
        assert_eq!(found(&world, OTHER, "pot"), Some(ITEM_A));
    }

    /// `AbilityInstance::FindInList` (0x0062A300): an empty list is not walked (`size` 0, 0x0062A313) and finds none.
    #[test]
    fn find_in_list_0x0062a300_finds_none_in_an_empty_list() {
        assert_eq!(found(&holding(&[]), POULTICE, ""), None);
        assert_eq!(found(&World::default(), POULTICE, ""), None);
    }

    #[test]
    fn joining_the_pool_copies_the_heros() {
        let (mut world, ..) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        let area = world.add(ObjectType::Area, "b", "b", 2, Vec3::ZERO);
        let late = world.add(ObjectType::Creature, "late", "late", area, Vec3::ZERO);
        assert!(instance_of(&world, late, POULTICE, "pot").is_none());
        crate::game::party::membership::restore_follower_state(
            &mut world,
            late,
            crate::game::party::membership::AVAILABLE,
        );
        on_join_pool(&mut world, late);
        assert_eq!(instance_of(&world, late, POULTICE, "pot").map(|i| i.item), Some(it));
        on_leave_pool(&mut world, late);
        assert!(instance_of(&world, late, POULTICE, "pot").is_none());
    }

    /// A creature that is not yet in the pool, in a world of its own area.
    fn newcomer(world: &mut World) -> u32 {
        let area = world.add(ObjectType::Area, "b", "b", 2, Vec3::ZERO);
        let late = world.add(ObjectType::Creature, "late", "late", area, Vec3::ZERO);
        crate::game::party::membership::restore_follower_state(world, late, crate::game::party::membership::AVAILABLE);
        late
    }

    /// `GuiAbilitiesAddIfNotOwner` (0x00719B30) on the hero's stats with the hero itself: the stats' creature (+0x5C)
    /// is the one passed (0x00719B34), so nothing is added: an instance the hero holds whose ability is not in its
    /// vector stays out of it, and no ABILITY_ACQUIRED is queued.
    #[test]
    fn gui_abilities_add_if_not_owner_0x00719b30_gives_the_owner_nothing() {
        let (mut world, hero, ..) = party();
        let it = item(&mut world, "pot", POULTICE);
        world.party_state.item_abilities.insert(
            hero,
            vec![ItemInstance {
                ability: POULTICE,
                tag: "pot".into(),
                item: it,
            }],
        );
        assert!(!world.get(hero).unwrap().abilities.contains(&POULTICE));
        on_join_pool(&mut world, hero);
        assert!(!world.get(hero).unwrap().abilities.contains(&POULTICE));
        assert!(acquired(&world, hero).is_empty());
        assert_eq!(world.party_state.item_abilities[&hero].len(), 1);
    }

    /// `GuiAbilitiesAddIfNotOwner` (0x00719B30): with no party data on the hero's stats (+0x1B4 null, 0x00719B3F) there
    /// are no instances to give, so the joiner gains no ability and is told of none.
    #[test]
    fn gui_abilities_add_if_not_owner_0x00719b30_gives_nothing_without_the_heros_party_data() {
        let (mut world, hero, ..) = party();
        assert!(!world.party_state.item_abilities.contains_key(&hero));
        let late = newcomer(&mut world);
        let before: Vec<i32> = world.get(late).unwrap().abilities.iter().copied().collect();
        on_join_pool(&mut world, late);
        let after: Vec<i32> = world.get(late).unwrap().abilities.iter().copied().collect();
        assert_eq!(after, before);
        assert!(acquired(&world, late).is_empty());
        assert!(world.party_state.item_abilities.get(&late).is_none_or(|l| l.is_empty()));
    }

    /// `GuiAbilitiesAddIfNotOwner` (0x00719B30) for another creature jumps to `AddInstancesToStats` (0x0062A8A0) with
    /// type 4: each of the hero's instances with a source item (+0xB8 not -1) is given by `AddAbility`, so the joiner
    /// holds the ability, its instance has the hero's item, and it is told once (ABILITY_ACQUIRED: the joiner and the
    /// item, 1 and the ability). An instance with no source item is not given.
    #[test]
    fn gui_abilities_add_if_not_owner_0x00719b30_gives_the_joiner_the_heros_sourced_instances() {
        let (mut world, hero, ..) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        world
            .party_state
            .item_abilities
            .get_mut(&hero)
            .unwrap()
            .push(ItemInstance {
                ability: OTHER,
                tag: String::new(),
                item: crate::scripting::value::OBJECT_INVALID,
            });
        let late = newcomer(&mut world);
        on_join_pool(&mut world, late);
        let o = world.get(late).unwrap();
        assert!(o.abilities.contains(&POULTICE));
        assert!(
            !o.abilities.contains(&OTHER),
            "an instance with no source item is not given"
        );
        assert_eq!(instance_of(&world, late, POULTICE, "pot").map(|i| i.item), Some(it));
        assert!(instance_of(&world, late, OTHER, "").is_none());
        assert_eq!(acquired(&world, late), [(vec![late, it], vec![ACQUIRED, POULTICE])]);
    }

    /// `UnregisterAttributes` (0x00719B70) deletes the leaver's party data (the `CreatureAbilities` destructor and delete at
    /// 0x00719E65 to 0x00719E6B, +0x1B4 set to 0 at 0x00719E79): its item-ability instances, its quick bars and its auto
    /// level-up go with it. Another pool member's stay.
    #[test]
    fn unregister_attributes_0x00719b70_deletes_the_leavers_party_data() {
        let (mut world, _, active, idle) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        for who in [active, idle] {
            world.interface.quickbars.entry(who).or_default();
            world.interface.auto_level_up.insert(who, 1);
        }
        assert!(instance_of(&world, active, POULTICE, "pot").is_some());
        crate::game::party::membership::set_follower_state(&mut world, active, 0);
        assert!(!world.party_state.item_abilities.contains_key(&active));
        assert!(!world.interface.quickbars.contains_key(&active));
        assert!(!world.interface.auto_level_up.contains_key(&active));
        assert!(!crate::gui::quickbar::has_party_data(&world, active));
        assert_eq!(instance_of(&world, idle, POULTICE, "pot").map(|i| i.item), Some(it));
        assert!(world.interface.quickbars.contains_key(&idle));
        assert!(world.interface.auto_level_up.contains_key(&idle));
    }

    /// `UnregisterAttributes` (0x00719B70) writes nothing of the stats' own ability vectors (+0x150 on): an ability the
    /// creature had, an item's among them, it still has after leaving the pool.
    #[test]
    fn unregister_attributes_0x00719b70_leaves_the_creatures_own_abilities() {
        let (mut world, _, active, _) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        assert!(world.get(active).unwrap().abilities.contains(&POULTICE));
        crate::game::party::membership::set_follower_state(&mut world, active, 0);
        assert!(world.get(active).unwrap().abilities.contains(&POULTICE));
    }

    /// `UnregisterAttributes` (0x00719B70) empties the leaver's heroic stat list (`DeleteHeroicStatList` 0x00796FF0, the CALL
    /// at 0x00719E83, on the creature's vector at properties +0x10): no heroic property (ids 1000 up) is the creature's
    /// after it. Its own properties (below 1000, the first vector) are not touched, nor another member's heroic ones.
    #[test]
    fn unregister_attributes_0x00719b70_empties_the_leavers_heroic_stats() {
        use crate::world::properties::{
            heroic_properties_saved, restore_heroic_property, restore_property, saved_own_properties,
        };
        let (mut world, _, active, idle) = party();
        restore_heroic_property(&mut world, active, 1, 7.0, 2.0, None);
        restore_heroic_property(&mut world, idle, 1, 4.0, 0.0, None);
        restore_property(&mut world, active, 1, 12.0, 0.0, None);
        assert_eq!(
            heroic_properties_saved(&world, world.get(active).unwrap()),
            [(1, 7.0, 2.0)]
        );
        crate::game::party::membership::set_follower_state(&mut world, active, 0);
        assert!(heroic_properties_saved(&world, world.get(active).unwrap()).is_empty());
        assert!(saved_own_properties(&world, world.get(active).unwrap()).contains(&1));
        assert_eq!(
            heroic_properties_saved(&world, world.get(idle).unwrap()),
            [(1, 4.0, 0.0)]
        );
    }

    /// `DeleteHeroicStatList` (0x00796FF0) empties only the creature's own heroic vector (properties +0x10): the party-wide
    /// set (ids 2000 up, the static `s_partyProperties` 0x00C3896C) is the party's and keeps its values when a member
    /// leaves the pool.
    #[test]
    fn unregister_attributes_0x00719b70_keeps_the_party_wide_heroic_stats() {
        use crate::world::properties::{party_properties_saved, restore_party_property};
        let (mut world, _, active, _) = party();
        restore_party_property(&mut world, 3, 5.0);
        crate::game::party::membership::set_follower_state(&mut world, active, 0);
        assert_eq!(party_properties_saved(&world), [(3, 5.0)]);
    }
}
