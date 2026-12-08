//! Perception announcements and their event gates.

use super::visibility::stealthed;
use super::{APPEAR, DISAPPEAR};
use crate::game::combat::{self, hostile_to};
use crate::game::party::membership;
use crate::scripting::event_types::perception;
use crate::scripting::events::{self, EventData};
use crate::world::World;

/// Step 2: each id on the pending list that is still a creature (`GetCreatureById` at 0x006B8AAF) is announced again in
/// the list's order, `SendPerceptionAppear(other, 1, 0)` (0x006B8AB8): APPEAR with int 2 = 1, its hostility as it is
/// now. One lost in this same update gets its APPEAR and then its DISAPPEAR. A reaction override (SetReactionOverride,
/// ResetReaction) puts nothing on the list, so it is announced by no event.
pub(super) fn announce_hostility_changes(world: &mut World, perceiver: u32) {
    let Some(perception) = world.creature_mut(perceiver).map(|p| &mut p.perception) else {
        return;
    };
    if perception.pending.is_empty() {
        return;
    }
    // Take the list whole, in its order (0x006B8A65; emptied by 0x005198D0).
    let mut pending = std::mem::take(&mut perception.pending);
    for o in pending.drain(..) {
        if combat::is_creature(world, o) {
            send_perception_appear(world, perceiver, o, true, false);
        }
    }
    // These events are queued for a later drain, so the pending list is still empty.
    if let Some(p) = world.creature_mut(perceiver) {
        p.perception.pending = pending;
    }
}

/// Whether the events about `other` are kept from `perceiver` (`SendPerceptionAppear` 0x006AFD1F, the lost walk
/// 0x006B8B4F): `other` is no active party member and either is a non-combatant (the template's `Combatant`, +0xBD4,
/// 1).
fn non_combatant_outside_party(world: &World, perceiver: u32, other: u32) -> bool {
    let combatant = |id: u32| world.creature(id).map_or(0, |x| x.profile.combatant);
    !membership::is_active_party_member(world, other) && (combatant(perceiver) == 1 || combatant(other) == 1)
}

/// Queues a perception event to `perceiver`, at once (`AIMaster::AddEventDeltaTime` 0x0064ACE0 with no delay, the
/// perceiver the entry's caller and its addressee: 0x006B8BEA for DISAPPEAR, 0x006AFE21 for APPEAR). A queued event,
/// which waits for the next drain (`AIMaster::Update` 0x0064AF00) as any other.
fn send(world: &mut World, perceiver: u32, event: EventData) {
    world.add_event_now_by(perceiver, perceiver, event);
}

/// `CCCreature::SendPerceptionAppear` (0x006AFCF0): APPEAR raised unless the perceiver switched type 25 off or the two
/// are kept apart ([`non_combatant_outside_party`]). Its ints: the perceiver's `IsHostileTo(other)` (0x006AFDAE) and
/// the other's stealth mode (+0x7F0), read as it is sent, then the caller's two: whether its hostility changed, and the
/// party's Survival-4 announcement.
pub(super) fn send_perception_appear(
    world: &mut World,
    perceiver: u32,
    other: u32,
    hostility_changed: bool,
    every_update: bool,
) {
    if non_combatant_outside_party(world, perceiver, other) || events::gated(world, perceiver, APPEAR) {
        return;
    }
    let seen = perception::Seen {
        hostile: hostile_to(world, perceiver, other),
        stealthed: stealthed(world, other),
        hostility_changed,
        every_update,
    };
    send(world, perceiver, perception::appear(other, seen));
}

/// `other` taken into `perceiver`'s set and APPEAR raised (`CCCreature::AddPerceived` 0x006B3240): the set changes
/// before the event is queued, so its handler finds it there. Nothing for one already perceived.
pub(crate) fn appear(world: &mut World, perceiver: u32, other: u32) {
    if world
        .creature(perceiver)
        .is_some_and(|o| !o.perception.perceives(other))
    {
        add_newcomer(world, perceiver, other);
    }
}

/// The newcomer scan has already checked that this id is absent.
pub(super) fn add_newcomer(world: &mut World, perceiver: u32, other: u32) {
    if let Some(o) = world.creature_mut(perceiver) {
        o.perception.insert(other);
    }
    announce_seen(world, perceiver, other);
}

/// After the insert or skip decision in `CCCreature::AddPerceived` (0x006B324D), APPEAR is raised
/// (`SendPerceptionAppear(other, 0, 0)`). For a perceiver in the active party (0x006B328B),
/// `other` is then marked seen by the party (+0xB80 = 1, 0x006B3291).
fn announce_seen(world: &mut World, perceiver: u32, other: u32) {
    send_perception_appear(world, perceiver, other, false, false);
    if membership::is_active_party_member(world, perceiver)
        && let Some(o) = world.creature_mut(other)
    {
        o.seen_by_party = true;
    }
}

/// `TriggerPerception`'s add (`0x006B32A0` to `AddPerceived` 0x006B3240): APPEAR always raised, but `other` taken into
/// the set only where it is no stealthed hostile (`IsStealthedHostileTo` 0x006A44D0). Nothing for one already perceived
/// (`0x006B32A0` answers 0 then).
pub(crate) fn trigger_perception(world: &mut World, perceiver: u32, other: u32) {
    if !(stealthed(world, other) && hostile_to(world, perceiver, other)) {
        return super::appear(world, perceiver, other);
    }
    if world.creature(perceiver).is_none_or(|o| o.perception.perceives(other)) {
        return;
    }
    announce_seen(world, perceiver, other);
}

/// Queues DISAPPEAR, subject to the event gate and the lost creature's party and combatant status.
pub(super) fn send_perception_disappear(world: &mut World, perceiver: u32, other: u32) {
    let exists = world.get(other).is_some();
    let suppressed = exists && non_combatant_outside_party(world, perceiver, other);
    if !suppressed && !events::gated(world, perceiver, DISAPPEAR) {
        let hostile = exists && hostile_to(world, perceiver, other);
        send(world, perceiver, perception::disappear(other, hostile));
    }
}
