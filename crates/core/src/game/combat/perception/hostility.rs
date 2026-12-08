//! Group hostility changes and the perception announcements they queue.

use crate::game::combat;
use crate::game::party::selection;
use crate::world::World;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;

/// An object's group (`GetGroupId`): -1 where none is given (`CCObject` constructor 0x00699670, +0x3C0).
pub(crate) fn group(world: &World, id: u32) -> i32 {
    world.standing(id).map_or(-1, |o| o.allegiance.group)
}

/// `other` put on `perceiver`'s pending list ([`super::Perception::announce_again`]).
fn put_pending(world: &mut World, perceiver: u32, other: u32) {
    if let Some(p) = world.creature_mut(perceiver) {
        p.perception.announce_again(other);
    }
}

/// Two groups' hostility changed (SetGroupHostility 0x0064C060, then `AIMaster::RefreshPerceptionForGroupChange`
/// 0x0064B750): each creature in the controlled creature's area of one group queues those it perceives of the other
/// ([`queue_perceived_of_group`]). Creatures in other areas are not told, and none is where the controlled creature's
/// area id names no area (`GetAreaById` 0x005D5960, the JZ at 0x0064B782). The area's creature list (+0x680) is walked
/// as the world's creatures of that area: a visit writes only the visited creature's own pending list and cached
/// IsHostile, which no other visit reads.
pub(crate) fn group_hostility_changed(world: &mut World, a: i32, b: i32) {
    let area = world
        .place(selection::controlled(world.party_state()))
        .map(|o| o.area)
        .filter(|&area| world.get(area).is_some_and(|o| o.kind == ObjectType::Area));
    let Some(area) = area else { return };
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &Object, &Place)>();
    let mut creatures: Vec<_> = query
        .iter(ecs)
        .filter(|(_, object, place)| object.kind == ObjectType::Creature && place.area == area)
        .map(|(id, _, _)| id.0)
        .collect();
    creatures.sort_unstable();
    for id in creatures {
        let other = match group(world, id) {
            g if g == a => b,
            g if g == b => a,
            _ => continue,
        };
        queue_perceived_of_group(world, id, other);
    }
}

/// `CCCreature::QueuePerceivedOfGroup` (0x006B8470): `creature` puts on its pending list each creature it perceives
/// (still a creature, 0x006B84AE) of group `of`, in ascending id; then, where `of` is the party's group (0x006B84F0),
/// its cached IsHostile (+0x4E8, 0x006B8531) becomes its hostility to that group, its override counted
/// (`IsCreatureHostileToGroup` 0x0064B9E0).
fn queue_perceived_of_group(world: &mut World, creature: u32, of: i32) {
    let Some(me) = world.creature(creature) else { return };
    let queued: Vec<u32> = me
        .perception
        .perceived()
        .filter(|&p| combat::is_creature(world, p) && group(world, p) == of)
        .collect();
    for p in queued {
        put_pending(world, creature, p);
    }
    if of == crate::game::party::membership::PARTY_GROUP {
        let hostile = combat::hostile_to_group(world, of, creature);
        if let Some(o) = world.creature_mut(creature) {
            o.hostility.is_hostile = hostile;
        }
    }
}

/// The creature's cached IsHostile (+0x4E8, the attribute named u"IsHostile", 0x00B10298), as
/// `CCCreature::OnGroupChanged` (0x006B8250) writes it: the party's group's hostility to the creature's own group, by
/// the matrix as it is at that moment. The other writer is the refresh of a group hostility change
/// ([`queue_perceived_of_group`]). `OnGroupChanged`'s callers are `SetGroupId` (0x006B8450), `CCParty::Add` and the
/// creature's load (`ReadFields` 0x006C0833, `RestoreState` 0x006A8B06): a host that gives a creature its group by a
/// load calls this.
pub fn cache_hostility(world: &mut World, creature: u32) {
    let hostile = world.hostile(crate::game::party::membership::PARTY_GROUP, group(world, creature));
    if let Some(o) = world.creature_mut(creature) {
        o.hostility.is_hostile = hostile;
    }
}

/// A creature's group changed from `old` (`CCCreature::OnGroupChanged` 0x006B8250, by the groups' matrix alone,
/// overrides not consulted): it puts on its pending list each creature it perceives (still a creature, 0x006B82E1;
/// ascending id) whose group's hostility to `old` and to the new group differ, wherever it stands; then, only where it
/// is in an area (`GetArea`, 0x006B8352), each creature of the area's creature list (+0x680, in the list's order) that
/// perceives it and whose group's hostility differs puts it on its own.
pub(crate) fn group_changed(world: &mut World, creature: u32, old: i32) {
    cache_hostility(world, creature);
    let Some(me) = world.creature(creature) else { return };
    let new = group(world, creature);
    let differs = |g: i32| world.hostile(g, old) != world.hostile(g, new);
    let mine: Vec<u32> = me
        .perception
        .perceived()
        .filter(|&p| combat::is_creature(world, p) && differs(group(world, p)))
        .collect();
    let theirs: Vec<u32> = world.area(creature).map_or_else(Vec::new, |area| {
        world
            .mobile_objects(area)
            .iter()
            .copied()
            .filter(|&id| {
                world.creature(id).is_some_and(|c| c.perception.perceives(creature)) && differs(group(world, id))
            })
            .collect()
    });
    if let Some(p) = world.creature_mut(creature) {
        for id in mine {
            p.perception.announce_again(id);
        }
    }
    for id in theirs {
        put_pending(world, id, creature);
    }
}
