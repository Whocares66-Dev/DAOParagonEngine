use super::{AoeData, ENTER, EXIT, scan_area_of_effect};
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::scripting::events::{self, EventData};
use crate::world::objects::trigger::TriggerOutline;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use crate::world::{World, interact};
use bevy_ecs::entity::Entity;
use bevy_ecs::world::EntityRef;

/// Whether the creature is listed in the area of effect or trigger (IsInAOE, 0x006AE2B0 on its +0xBA8).
pub(crate) fn listed(world: &World, creature: u32, region: u32) -> bool {
    world.creature(creature).is_some_and(|c| c.regions.contains(&region))
}

/// GetCreaturesInAOE (337, `GetObjectsInAreaOrAOE` 0x00672CC0 → 0x007E5E60): the area's creatures (its +0x680 list)
/// listed in the area of effect; none for an id that is not one. In the list's own order, the order the creatures
/// joined the area (`AddToObjectLists` 0x00682450 adds a creature, type 6, 7 or 9, to it by 0x00682420, a push where
/// absent: the call at 0x0068243f; the type switch of 0x00682450 reaches it at 0x00682480; the walk by index at
/// 0x007E5E90, `GetCreaturesInside` 0x007E5E60, called at 0x00672DF9): [`World::mobile_objects`].
pub(crate) fn creatures_in(world: &World, aoe: u32) -> Vec<u32> {
    let Some(area) = world.aoe(aoe).and(world.place(aoe)).map(|o| o.area) else {
        return Vec::new();
    };
    world
        .mobile_objects(area)
        .iter()
        .copied()
        .filter(|&c| listed(world, c, aoe))
        .collect()
}

pub(super) fn list_in(world: &mut World, creature: u32, region: u32, listed: bool) {
    if let Some(c) = world.creature_mut(creature) {
        c.regions.retain(|&x| x != region);
        if listed {
            c.regions.push(region);
        }
    }
}

/// Whether an area of effect's ENTER is withheld from the creature (0x006A2960): in a conversation (the game mode's
/// +0x5C is 4) for a creature `GameModeDialog::IsParticipant` (0x0068CC30, [`World::is_participant`]) names, the
/// running conversation's ones (DAOLib dev/PARTY.md: the creature update skips the same ones). It is listed all the
/// same.
pub(super) fn enter_withheld(world: &World, creature: u32) -> bool {
    world.game_mode_controller().mode() == GameMode::Dialog && world.is_participant(creature)
}

/// ENTER or EXIT to an area of effect's or a trigger's own script (`CCObject` slot 96, 0x00698850; their +0x17C, the
/// AOE's stub 0x007E4A30 and the trigger's 0x00799850): its target the creature, object 0 the area of effect or
/// trigger; for an area of effect its creator the area's creator (+0x4AC) and int 0 its ability (+0x4D4), for a
/// trigger its creator the creature and int 0 0 (DAOLib dev/AUDIO.md: then its slot +0x1E4 or +0x1E8, which only the
/// audio triggers act on). None where the object has switched the type off (0x00698490, +0x28C), or is not there, or
/// while its area is being built from the save tree (the area's +0x234, tested first at 0x00698850:
/// [`crate::save::marks::SaveMarks::built_from_tree`]): the creature is listed in it all the same, in silence.
pub(super) fn region_event(world: &World, region: u32, enter: bool, creature: u32) -> Option<EventData> {
    world.get(region)?;
    let place = world.place(region)?;
    if world.save_marks().built_from_tree(place.area) {
        return None;
    }
    let kind = if enter { ENTER } else { EXIT };
    if events::gated(world, region, kind) {
        return None;
    }
    let (creator, ability) = match world.aoe(region) {
        Some(a) => (a.creator, a.ability),
        None => (creature, 0),
    };
    Some(crate::scripting::event_types::region::region(
        kind, creator, creature, ability, region,
    ))
}

/// The event queued through `AIMaster::AddEventDeltaTime(0, 0, creature, region, 10, event)` (bNow 0, the scan's and
/// the creature side's).
pub(super) fn queue_region_event(world: &mut World, region: u32, enter: bool, creature: u32) {
    if let Some(event) = region_event(world, region, enter, creature) {
        world.add_event_now(region, event);
    }
}

/// The areas of effect and triggers a creature stands in (0x0073EFE0 over the area's +0x1C0 vector): every area of
/// effect of its area and every trigger of `World::trigger_outline` (the area's script triggers the host walks;
/// `CCTrigger::SetLocation` 0x0079B6B0 leaves the reverb and volume ones off +0x1C0, DAOLib dev/AUDIO.md) whose
/// containment (+0x180) holds for its position as a point: an area of effect's in 3D ([`AoeData::contains`]), a
/// trigger's in x and y by its outline (0x00799130, an even-odd crossing count:
/// [`crate::world::interact::contains_point`]). No active test on either. In the order of the area's vector
/// (`GetAreasOfEffectAffecting` 0x0073EFE0 walks +0x1C0 from its first, 0x0073F000), which is the order its members
/// were pushed: an area of effect as it joins its area (0x007E63C6, unless already in it) and a trigger as it is placed
/// in it (`CCTrigger::SetLocation` 0x0079B6B0 at 0x0079B716), each with its entry into the area's objects, so the
/// area's static objects in the order they entered ([`crate::world::area_objects::Area::statics`]) give it: one that
/// left the area and came back is the latest, whatever its id. Empty for a creature with no area, not active (slot
/// 0x6C, 0x00699FA0) or dead (slot 0x1D0).
pub fn regions_at(world: &World, creature: u32) -> Vec<u32> {
    let mut regions = Vec::new();
    let mut candidates = Vec::new();
    fill_region_candidates(world, &mut candidates);
    regions_among(world, creature, &candidates, &mut regions);
    regions
}

/// The regions that could hold a creature: every area of effect and every trigger walked, whatever their area.
#[cfg(test)]
pub(super) fn region_candidates(world: &World) -> Vec<(u32, Entity)> {
    let mut candidates = Vec::new();
    fill_region_candidates(world, &mut candidates);
    candidates.sort_unstable_by_key(|&(id, _)| id);
    candidates
}

fn fill_region_candidates(world: &World, candidates: &mut Vec<(u32, Entity)>) {
    let ecs = world.ecs();
    candidates.clear();
    // Query each component separately: either type may not have been registered in this world yet.
    if let Some(mut query) = ecs.try_query::<(Entity, &ObjectId, &Object, &AoeData)>() {
        candidates.extend(query.iter(ecs).map(|(entity, id, ..)| (id.0, entity)));
    }
    if let Some(mut query) = ecs.try_query::<(EntityRef, &ObjectId, &Object, &TriggerOutline)>() {
        candidates.extend(
            query
                .iter(ecs)
                .filter(|(entity, _, object, _)| object.kind == ObjectType::Trigger && !entity.contains::<AoeData>())
                .map(|(entity, id, ..)| (id.0, entity.id())),
        );
    }
}

/// [`regions_at`] among `candidates` only: those of the world that may be regions.
fn regions_among(world: &World, creature: u32, candidates: &[(u32, Entity)], set: &mut Vec<u32>) {
    set.clear();
    let (Some(_), Some(c_place)) = (world.get(creature), world.place(creature)) else {
        return;
    };
    if world.get(c_place.area).is_none()
        || !world
            .activity(creature)
            .is_some_and(crate::world::state::activity::Activity::is_active)
        || world.creature_dead(creature)
    {
        return;
    }
    let at = c_place.position;
    let ecs = world.ecs();
    let Some(mut query) = ecs.try_query::<(EntityRef, &Object, &Place)>() else {
        return;
    };
    set.extend(candidates.iter().filter_map(|&(id, entity)| {
        let (entity, object, place) = query.get(ecs, entity).ok()?;
        (place.area == c_place.area
            && match entity.get::<AoeData>() {
                Some(a) => a.contains(place.position, at),
                None => {
                    object.kind == ObjectType::Trigger
                        && entity
                            .get::<TriggerOutline>()
                            .is_some_and(|outline| interact::contains_point(Vec2::new(at.x, at.y), &outline.0))
                }
            })
        .then_some(id)
    }));
    if set.len() > 1 {
        // The area's own order; one the area does not list (none is made so) after those it does, by id.
        let listed = world.area_lists(c_place.area).map_or(&[][..], |a| a.statics());
        set.sort_unstable_by_key(|id| {
            listed
                .iter()
                .position(|s| s == id)
                .map_or((1, *id as usize), |at| (0, at))
        });
    }
}

/// A creature's regions set to `set` (0x006AE100, from 0x006B2F70 and 0x006B3070): each id of its +0xBA8 not in the set
/// sent EXIT, then each of the set not in it sent ENTER (an area of effect's withheld in a conversation:
/// [`enter_withheld`]), both queued. One no longer there is dropped silently (GetObjectById answers none). +0xBA8
/// becomes the set only where one of them was raised (`UpdateTriggerSet` answers whether it called a region's slot
/// +0x17C, and `RefreshTriggerMembership` 0x006B2F70 stores the set only on that answer, `cmp al, 1` at 0x006B302D): an
/// ENTER withheld, or a region gone, with nothing else changed leaves the set as it was, so the ENTER is tried again at
/// the next refresh.
pub fn enter_regions(world: &mut World, creature: u32, mut set: Vec<u32>) {
    update_regions(world, creature, &mut set);
}

fn update_regions(world: &mut World, creature: u32, set: &mut Vec<u32>) {
    let Some(count) = world.creature(creature).map(|c| c.regions.len()) else {
        return;
    };
    let mut raised = false;
    // Queuing events leaves the creature's regions available for the rest of the diff.
    for i in 0..count {
        let region = world.creature(creature).unwrap().regions[i];
        if !set.contains(&region) && world.get(region).is_some() {
            queue_region_event(world, region, false, creature);
            raised = true;
        }
    }
    for &region in set.iter() {
        if listed(world, creature, region) {
            continue;
        }
        let Some(aoe) = world.get(region).map(|_| world.aoe(region).is_some()) else {
            continue;
        };
        if !(aoe && enter_withheld(world, creature)) {
            queue_region_event(world, region, true, creature);
            raised = true;
        }
    }
    if raised && let Some(c) = world.creature_mut(creature) {
        std::mem::swap(&mut c.regions, set);
    }
}

/// `CCCreature::RefreshTriggerMembership` (0x006B2F70) at the creature's position: nothing for a creature with no area;
/// else the regions it stands in ([`regions_at`] over the area's script triggers the host gave,
/// `World::trigger_outline`; none where it is not active or is dead) diffed with its +0xBA8 ([`enter_regions`]), where
/// either is not empty.
pub fn refresh_trigger_membership(world: &mut World, creature: u32) {
    let (Some(_), Some(c_place)) = (world.get(creature), world.place(creature)) else {
        return;
    };
    if world.get(c_place.area).is_none() {
        return;
    }
    let mut scratch = take_region_scratch(world);
    fill_region_candidates(world, &mut scratch.candidates);
    regions_among(world, creature, &scratch.candidates, &mut scratch.membership);
    update_regions(world, creature, &mut scratch.membership);
    world.ecs_mut().insert_resource(scratch);
}

/// A creature's position set (`OnPositionChanged`, called by `SetPosition(p, 0)`): where the second argument is 0 the
/// creature's regions are refreshed inside the call, so a script that reads `IsInTrigger` straight after `SetPosition`
/// sees the new set and the EXIT and ENTER are queued by then. Before that, for any kind of object,
/// `CCObject::OnPositionChanged` (0x00697AE0, which each kind's own runs: CCCreature 0x006B5EF0, CCPlaceable
/// 0x0074BB70, CCSoundObject 0x007C2010, CCAreaOfEffectObject 0x007E64A0) takes the areas of effect attached to it to
/// its new place inside the call ([`move_linked_objects`], CALL at 0x00697AE3); a placeable's does not follow it, as no
/// list but a creature's holds any (`AttachToObject` 0x007E64D0). The rest of it is kept elsewhere: the area's list by
/// x (`ResortObjectByX` 0x0067F660, the CALL at 0x00697B0C, only where `CCObject::Area` finds one) is
/// [`crate::world::World::objects_by_x`], built from the current positions; the model's place (`AnimBase::SetPosition`
/// 0x00A5CD50) is the host's; the x and y attributes (+0x88, +0x98) are `Place::position` itself.
///
/// `left` is the place the object was at before the move (`SetPosition` pushes it to slot 31, 0x00695540). For an area
/// of effect, `CCAreaOfEffectObject::OnPositionChanged` (0x007E64A0) runs the base and then, where the object's area id
/// (+0x254) is not -1 (the `JZ` at 0x007E64BA), its enter and exit scan (`ScanCreatures` 0x007E5950, CALL at
/// 0x007E64C6) from its current centre (+0x120, pushed at 0x007E64C3) with the centre it left as the override:
/// [`scan_area_of_effect`]. The scan's own test for no area (`GetArea` null, 0x007E5977) covers the gate.
pub(crate) fn position_set(world: &mut World, object: u32, left: Vec3) {
    move_linked_objects(world, object); // CALL 0x006969F0 at 0x00697AE3
    match world
        .get(object)
        .zip(world.place(object))
        .map(|(o, place)| (o.kind, place.position))
    {
        Some((ObjectType::Creature, _)) => {
            refresh_trigger_membership(world, object); // CALL 0x006B2F70 at 0x006B610A, the end of OnPositionChanged
        }
        Some((ObjectType::AreaOfEffect, at)) => {
            scan_area_of_effect(world, object, Some(at), Some(left)); // CALL 0x007E5950 at 0x007E64C6
        }
        _ => {}
    }
}

/// `CCObject::SetPosition(aoe, at, false)` (0x00695540) of an area of effect: nothing where it stands at `at`
/// already, else its position set and its own scan run with the centre it is at and the one it left (slot 31).
pub(super) fn set_position(world: &mut World, aoe: u32, at: Vec3) {
    if let Some(left) = world.place(aoe).map(|o| o.position).filter(|&p| p != at) {
        if let Some(o) = world.place_mut(aoe) {
            o.position = at;
        }
        scan_area_of_effect(world, aoe, Some(at), Some(left)); // the current centre and the one it left
    }
}

/// The areas of effect a creature holds (its list +0xB9C, which `ReattachAreasOfEffect` 0x006B3070 carries with it):
/// those whose owner it is, in id order (the attach order is not kept, and shows only in which of two scans of one
/// centre runs first).
pub(crate) fn owned_areas_of_effect(world: &World, creature: u32) -> Vec<u32> {
    let mut owned = Vec::new();
    fill_owned_areas_of_effect(world, creature, &mut owned);
    owned
}

fn fill_owned_areas_of_effect(world: &World, creature: u32, owned: &mut Vec<u32>) {
    owned.clear();
    let ecs = world.ecs();
    if let Some(mut query) = ecs.try_query::<(&ObjectId, &AoeData)>() {
        owned.extend(
            query
                .iter(ecs)
                .filter(|(_, aoe)| aoe.owner == creature)
                .map(|(id, _)| id.0),
        );
        owned.sort_unstable();
    }
}

/// `CCObject::MoveLinkedObjects` (0x006969F0), which `CCObject::OnPositionChanged` (0x00697AE0) calls first of all
/// (CALL at 0x00697AE3) for every position change of an object (a creature's walking included, 0x006B5EF0 calls it
/// through the base): each area of effect attached to `owner` (the exe's id vector at +0x10C, in attach order) is set
/// to the owner's position (`SetPosition(linked, owner + 0x120, false)`, CALL 0x00696A4C). The attachment is the area
/// of effect's `owner` link (the exe's list is derived from it, `RemoveAttachedObject` 0x006983D0), taken in id order:
/// the attach order is not kept, and the order shows only in which of two scans of one centre runs first. The host
/// reports a position by its frame's diff, as [`creatures_moved`] does for the regions: an owner that has not moved
/// moves none of its area of effect, since `SetPosition` does nothing for a place it holds already. Only a creature's
/// list holds any: its one filler, `AddAttachedObject` (0x00698C70), is reached from `AttachToObject` (0x007E64D0)
/// through the owner's creature cast and from slot 87 (0x007E6410) for a creature owner, so a placeable or an area
/// moves none.
pub(crate) fn move_linked_objects(world: &mut World, owner: u32) {
    let Some(at) = creature_position(world, owner) else {
        return;
    };
    let mut scratch = take_region_scratch(world);
    fill_owned_areas_of_effect(world, owner, &mut scratch.owned);
    // The scans only queue events, so the buffer can stay out for the full pass.
    for &aoe in &scratch.owned {
        set_position(world, aoe, at); // CALL 0x00696A4C
    }
    world.ecs_mut().insert_resource(scratch);
}

fn creature_position(world: &World, creature: u32) -> Option<Vec3> {
    world
        .get(creature)
        .filter(|o| o.kind == ObjectType::Creature)
        .and(world.place(creature))
        .map(|o| o.position)
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct RegionScratch {
    creatures: Vec<u32>,
    candidates: Vec<(u32, Entity)>,
    membership: Vec<u32>,
    attached: Vec<(u32, u32)>,
    owned: Vec<u32>,
}

fn take_region_scratch(world: &mut World) -> RegionScratch {
    std::mem::take(world.ecs_mut().get_resource_or_init::<RegionScratch>().into_inner())
}

/// The creatures' own crossings, each frame: [`enter_regions`] with [`regions_at`] for every creature. The engine diffs
/// a creature's regions where its position changes (`SetPosition` 0x006B5EF0, every frame it moved), where it goes
/// active or inactive (0x006B5D90), revives or dies (0x006BC4B0, slot 0x78 0x006B3620), joins or leaves an area or
/// jumps (0x006B3070), and as it is destroyed (an empty set: `World::destroy`) (DAOLib dev/script_commands/aoe.md, "A
/// creature walking in"); between those its position and state stand, and an area of effect that moves or joins scans
/// for itself, so the diff of every creature each frame finds what those calls find. The triggers are those the host
/// gave the world (`World::trigger_outline`), with their outlines.
pub fn creatures_moved(world: &mut World) {
    let ecs = world.ecs_mut();
    ecs.init_resource::<RegionScratch>();
    ecs.resource_scope(|ecs, mut scratch: bevy_ecs::change_detection::Mut<RegionScratch>| {
        if let Some(mut query) = ecs.try_query::<(&ObjectId, &Object)>() {
            scratch.creatures.extend(
                query
                    .iter(ecs)
                    .filter(|(_, object)| object.kind == ObjectType::Creature)
                    .map(|(id, _)| id.0),
            );
        }
        refresh_regions(World::from_ecs_mut(ecs), &mut scratch);
        scratch.creatures.clear();
    });
}

/// [`creatures_moved`] for `creatures` alone, in id order: each one's regions diffed against those it stands in. A
/// save's load runs it while the areas' built-from-the-tree words are set, so the creatures it placed are listed in the
/// regions they stand in with no ENTER ([`crate::save::game_load`]).
pub fn regions_found_again(world: &mut World, mut creatures: Vec<u32>) {
    let mut scratch = take_region_scratch(world);
    std::mem::swap(&mut scratch.creatures, &mut creatures);
    refresh_regions(world, &mut scratch);
    scratch.creatures = creatures;
    world.ecs_mut().insert_resource(scratch);
}

fn refresh_regions(world: &mut World, scratch: &mut RegionScratch) {
    scratch.creatures.sort_unstable();
    // These scans only queue events, so their region candidates and owner links stay valid for the whole pass.
    fill_region_candidates(world, &mut scratch.candidates);
    scratch.attached.clear();
    let ecs = world.ecs();
    if let Some(mut query) = ecs.try_query::<(&ObjectId, &AoeData)>() {
        scratch
            .attached
            .extend(query.iter(ecs).map(|(id, aoe)| (aoe.owner, id.0)));
    }
    scratch.attached.sort_unstable();
    for &creature in &scratch.creatures {
        // OnPositionChanged moves the owner's effects before checking its own crossings.
        let first = scratch.attached.partition_point(|&(owner, _)| owner < creature);
        if scratch.attached.get(first).is_some_and(|&(owner, _)| owner == creature)
            && let Some(at) = creature_position(world, creature)
        {
            for &(_, aoe) in scratch.attached[first..]
                .iter()
                .take_while(|&&(owner, _)| owner == creature)
            {
                set_position(world, aoe, at);
            }
        }
        regions_among(world, creature, &scratch.candidates, &mut scratch.membership);
        let same = world.creature(creature).is_some_and(|c| {
            c.regions.len() == scratch.membership.len() && scratch.membership.iter().all(|r| c.regions.contains(r))
        });
        if !same {
            update_regions(world, creature, &mut scratch.membership);
        }
    }
}
