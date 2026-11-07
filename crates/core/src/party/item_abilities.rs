//! The item abilities a party member holds: the `AbilityInstance`s of `PartyData` (stats +0x168, `GetInstanceList(4)`),
//! one list a creature, which `CCCreatureStats::CanUseAbility` (0x0071CE90) asks for an item ability before anything else
//! (`HasAbilitySource` 0x0071C0A0, then `PartyData::CanUseItem` 0x0062AA80). The backpack is shared by the pool, the
//! instances are not: a pool member without one cannot use the item, whatever the pack holds.
//!
//! Made when an item with an ability enters the party's pack (`CCParty::OnItemAdded` 0x006313A0 ->
//! `AddItemAbilityToMembers` 0x0062FA70): unless the hero already has a source for the ability and the item's tag, one
//! `AddAbility` (0x0071EAC0 -> `PartyData::AddOrUpdateInstance` 0x0062D760) on every creature of the pool (+0x240). Taken
//! away when the item leaves it (`OnItemRemoved` 0x00631470 -> `RemoveItemAbilityFromMembers` 0x0062FB40): when the
//! first active member's instance holds that very item, another item of the pack with the ability and the same tag takes
//! its place on every member (`CCCreature::FindAbilityItem`'s exact-tag search), else the instance goes from every member.
//! A creature joining the pool is given the hero's (`AddToPool` 0x0063A020 -> `GuiAbilitiesAddIfNotOwner` 0x00719B30 ->
//! `AddInstancesToStats` 0x0062A8A0).
//!
//! Inferred (DAOLib dev/ITEMS.md "Not read"): a load. `rebuild_after_load` gives every member of the pool the pack's
//! instances, as the exe would if the pool stood when the party's pack arrived. The vanilla save of #375 shows it did not
//! for every member: a follower made active by script (Zevran) uses an item, two others (Leliana, Shale) never do. Which
//! members the exe leaves without is not read: the party state (which joins the pool, copying the hero's instances) comes
//! before a creature's stats (0x0071EDC0) and its abilities, and the party's pack after the party list's creatures, but
//! when the pool's other members are restored against the pack is not. Worn items' own instances (the creature's
//! possessor, 0x006A2EE0) do not exist: equipping makes no instance, so a worn item's ability is refused as the exe does.

use super::{members, pool};
use crate::items::can_use::has_item_ability;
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

/// `AddOrUpdateInstance`: one instance for the ability and tag, its item the latest.
fn upsert(list: &mut Vec<ItemInstance>, ability: i32, tag: &str, item: u32) {
    match list
        .iter_mut()
        .find(|i| i.ability == ability && i.tag.eq_ignore_ascii_case(tag))
    {
        Some(i) => i.item = item,
        None => list.push(ItemInstance {
            ability,
            tag: tag.to_ascii_lowercase(),
            item,
        }),
    }
}

/// The instance a creature holds for an ability and an item tag (`HasItemAbilitySource` 0x0062AA20 without an item id).
pub fn instance_of<'a>(world: &'a World, who: u32, ability: i32, tag: &str) -> Option<&'a ItemInstance> {
    find(world.party_state.item_abilities.get(&who)?, ability, tag)
}

/// `CCCreatureStats::HasAbilitySource` (0x0071C0A0): for a creature with the party's data (stats +0x1B4, tested at
/// 0x0071C0A8; the jump to it at 0x0071C0AA) `CreatureAbilities::HasItemAbilitySource` (0x0062AA20): an instance of the ability and `tag` whose item
/// (`SourceItem` +0xB8) is set, not −1, and is `item` where one is given; for one without, the ability in its own ability
/// list (`HasAbility(ability, 0)` 0x0071BEC0, called at 0x0071C0B8), the tag and the item not asked.
pub fn has_ability_source(world: &World, who: u32, ability: i32, tag: &str, item: Option<u32>) -> bool {
    if crate::interface::quickbar::has_party_data(world, who) {
        instance_of(world, who, ability, tag)
            .is_some_and(|i| i.item != crate::vm::value::OBJECT_INVALID && item.is_none_or(|id| id == i.item))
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
    add_to(world, item, &to, true);
}

/// `EVENT_TYPE_ABILITY_ACQUIRED` (script.ldf).
const ABILITY_ACQUIRED: i32 = 73;

/// `CCCreatureStats::QueueAbilityAcquiredEvent` (0x0071A450), called by `AddAbility` (0x0071EAC0, at 0x0071EC8C) for an
/// ability the creature did not hold, outside a load (creature +0xC58 is 0): for an item ability (type 4) only, the event
/// is queued with no delay (`AIMaster::AddEventDeltaTime`), the creature its creator and target, objects 0 the creature
/// and 1 the item (`Abilities::SetItemObjectForAbility` 0x006A0DA0, which sets object 1 for a type-4 ability), ints 0 the 1 `AddAbility`
/// gives and 1 the ability.
fn announce(world: &mut World, creature: u32, ability: i32, item: u32) {
    let mut event = crate::vm::events::EventData::new(ABILITY_ACQUIRED);
    event.creator = creature;
    event.target = creature;
    event.objects = vec![creature, item];
    event.ints = vec![1, ability];
    let at = world.now;
    world.queue_delayed(crate::vm::events::Queued {
        at,
        event,
        script: None,
    });
}

fn add_to(world: &mut World, item: u32, to: &[u32], announced: bool) {
    let Some((ability, tag)) = ability_of(world, item) else {
        return;
    };
    if world.get(world.hero()).is_none() || has_ability_source(world, world.hero(), ability, &tag, None) {
        return;
    }
    for &m in to {
        if world.get(m).is_some() {
            // An ability the creature does not hold yet (its type-4 vector has each once, whatever the item's tag).
            let new = !world
                .party_state
                .item_abilities
                .get(&m)
                .is_some_and(|l| l.iter().any(|i| i.ability == ability));
            if new && announced {
                announce(world, m, ability, item);
            }
            upsert(
                world.party_state.item_abilities.entry(m).or_default(),
                ability,
                &tag,
                item,
            );
        }
    }
}

/// `CCParty::RemoveItemAbilityFromMembers` (0x0062FB40) for an item that has left the party's pack (the pack no longer
/// holds it). `ability` and `tag` are the item's own.
pub(crate) fn on_item_removed(world: &mut World, item: u32, ability: i32, tag: &str) {
    if !has_item_ability(ability) {
        return;
    }
    let Some(&first) = members(world).first() else {
        return;
    };
    if !has_ability_source(world, first, ability, tag, Some(item)) {
        return;
    }
    let same = world.backpack(first).iter().copied().find(|&i| {
        i != item
            && world.get(i).is_some_and(|o| {
                o.item.as_ref().is_some_and(|d| d.ability == ability) && o.tag.eq_ignore_ascii_case(tag)
            })
    });
    for m in pool(world) {
        let Some(list) = world.party_state.item_abilities.get_mut(&m) else {
            continue;
        };
        match same {
            Some(src) => upsert(list, ability, tag, src),
            None => list.retain(|i| !(i.ability == ability && i.tag.eq_ignore_ascii_case(tag))),
        }
    }
}

/// A creature joining the pool is given the hero's instances (`GuiAbilitiesAddIfNotOwner` 0x00719B30).
pub(crate) fn on_join_pool(world: &mut World, who: u32) {
    let hero = world.hero();
    if who == hero {
        return;
    }
    let Some(from) = world.party_state.item_abilities.get(&hero).cloned() else {
        return;
    };
    let list = world.party_state.item_abilities.entry(who).or_default();
    for i in from {
        upsert(list, i.ability, &i.tag, i.item);
    }
}

/// A creature out of the pool keeps no instances (inferred: its `PartyData` goes with the follower map's entry).
pub(crate) fn on_leave_pool(world: &mut World, who: u32) {
    world.party_state.item_abilities.remove(&who);
}

/// The lists after a load (see the head): the pack's items added in order to the pool.
pub fn rebuild_after_load(world: &mut World) {
    world.party_state.item_abilities.clear();
    let to = pool(world);
    let pack: Vec<u32> = world.backpack(world.hero()).to_vec();
    for item in pack {
        add_to(world, item, &to, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemData;
    use crate::world::ObjectType;

    const POULTICE: i32 = 200_011;

    fn item(world: &mut World, tag: &str, ability: i32) -> u32 {
        let id = world.add(ObjectType::Item, tag, tag, crate::vm::value::OBJECT_INVALID, [0.0; 3]);
        let mut data = ItemData::of(&crate::items::ItemTemplate::default());
        data.ability = ability;
        data.stack = 1;
        world.get_mut(id).unwrap().item = Some(data);
        id
    }

    /// A world with the hero, an active follower and an available one.
    fn party() -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 2, [0.0; 3]);
        let hero = world.hero();
        let active = world.add(ObjectType::Creature, "active", "active", area, [0.0; 3]);
        let idle = world.add(ObjectType::Creature, "idle", "idle", area, [0.0; 3]);
        crate::party::restore_follower_state(&mut world, active, 1);
        crate::party::restore_follower_state(&mut world, idle, 2);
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
    /// by `AddAbility` for a new ability only), and a load's rebuild tells nobody.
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
        let before = world.pending_events().len();
        rebuild_after_load(&mut world);
        assert_eq!(world.pending_events().len(), before);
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

    #[test]
    fn a_removed_item_passes_its_place_or_ends_the_instance() {
        let (mut world, hero, _, idle) = party();
        let (a, b) = (item(&mut world, "pot", POULTICE), item(&mut world, "pot", POULTICE));
        on_item_added(&mut world, a);
        world.get_mut(world.party()).unwrap().inventory.push(b);
        // The first leaves while another of its tag is held: the other takes over, on every member.
        on_item_removed(&mut world, a, POULTICE, "pot");
        assert_eq!(instance_of(&world, idle, POULTICE, "pot").map(|i| i.item), Some(b));
        // An item that is not the instance's source changes nothing.
        on_item_removed(&mut world, a, POULTICE, "pot");
        assert_eq!(instance_of(&world, hero, POULTICE, "pot").map(|i| i.item), Some(b));
        // The last one leaving ends it.
        world.get_mut(world.party()).unwrap().inventory.clear();
        on_item_removed(&mut world, b, POULTICE, "pot");
        assert!(instance_of(&world, hero, POULTICE, "pot").is_none());
        assert!(instance_of(&world, idle, POULTICE, "pot").is_none());
    }

    #[test]
    fn joining_the_pool_copies_the_heros() {
        let (mut world, ..) = party();
        let it = item(&mut world, "pot", POULTICE);
        on_item_added(&mut world, it);
        let area = world.add(ObjectType::Area, "b", "b", 2, [0.0; 3]);
        let late = world.add(ObjectType::Creature, "late", "late", area, [0.0; 3]);
        assert!(instance_of(&world, late, POULTICE, "pot").is_none());
        on_join_pool(&mut world, late);
        assert_eq!(instance_of(&world, late, POULTICE, "pot").map(|i| i.item), Some(it));
        on_leave_pool(&mut world, late);
        assert!(instance_of(&world, late, POULTICE, "pot").is_none());
    }

    #[test]
    fn a_load_gives_the_pool_the_packs_instances() {
        let (mut world, hero, active, idle) = party();
        let it = item(&mut world, "pot", POULTICE);
        world.get_mut(world.party()).unwrap().inventory.push(it);
        rebuild_after_load(&mut world);
        for who in [hero, active, idle] {
            assert!(instance_of(&world, who, POULTICE, "pot").is_some());
        }
    }
}
