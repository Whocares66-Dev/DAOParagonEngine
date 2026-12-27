use super::{AoeData, ENTER, EXIT};
use crate::game::combat::CreatureData;
use crate::gui::GameMode;
use crate::gui::sound::SoundRequest;
use crate::math::Vec2;
use crate::scripting::events::{self, EventData};
use crate::world::World;
use crate::world::objects::trigger::{RetainedTriggerOutline, TriggerClass, TriggerOutline};
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use bevy_ecs::query::{QueryState, With};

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

/// Improvement over the exe (0x006AE100, 0x007E5950): vanilla lists a dialogue participant in
/// `+0xBA8` (`c.regions`) while withholding an AOE's ENTER (both in `ScanCreatures` and whenever a
/// simultaneous trigger crossing flips `raised = true` in `UpdateTriggerSet`), permanently dropping
/// the aura/AOE effect after dialogue ends (e.g., Rally across the city gates farewell). Track those
/// withheld AOEs only for the duration of the dialogue binding and queue their ENTER on release if
/// the creature is still inside.
#[derive(bevy_ecs::component::Component)]
struct WithheldEnters(Vec<u32>);

pub(super) fn withhold(world: &mut World, creature: u32, region: u32) {
    if let Some(held) = world.part_mut::<WithheldEnters>(creature) {
        if !held.0.contains(&region) {
            held.0.push(region);
        }
    } else {
        world.insert_part(creature, WithheldEnters(vec![region]));
    }
}

pub(crate) fn resume_enters(world: &mut World, creature: u32) {
    if enter_withheld(world, creature) {
        return;
    }
    if let Some(held) = world.remove_part::<WithheldEnters>(creature) {
        for region in held.0 {
            if listed(world, creature, region) && world.aoe(region).is_some() {
                queue_region_event(world, region, true, creature);
            }
        }
    }
}

pub(super) fn list_in(world: &mut World, creature: u32, region: u32, listed: bool) {
    if !listed && let Some(held) = world.part_mut::<WithheldEnters>(creature) {
        held.0.retain(|&id| id != region);
    }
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

/// The event queued through `AIMaster::AddEventDeltaTime(0, 0, creature, region, 10, event)`
/// (`CCObject::RaiseEnterOrExitEvent` 0x00698850, `CCObject.cpp:2282`; bNow 0, the scan's and the creature side's).
pub(super) fn queue_region_event(world: &mut World, region: u32, enter: bool, creature: u32) {
    if let Some(event) = region_event(world, region, enter, creature) {
        world.add_event_now_by(creature, region, event);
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
    fill_regions_at(world, creature, &mut regions);
    regions
}

/// Fills `set` with the areas of effect and walked triggers in `creature`'s area containing `creature`,
/// in the area's entry order (`Area::regions`, matching `CCArea +0x1C0`).
fn fill_regions_at(world: &World, creature: u32, set: &mut Vec<u32>) {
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
    for &id in world.region_objects(c_place.area) {
        let Some(entity) = world.entity_of(id).and_then(|e| ecs.get_entity(e).ok()) else {
            continue;
        };
        let (Some(object), Some(place)) = (entity.get::<Object>(), entity.get::<Place>()) else {
            continue;
        };
        if place.area != c_place.area {
            continue;
        }
        let contains = match entity.get::<AoeData>() {
            Some(a) => a.contains(place.position, at),
            None => {
                object.kind == ObjectType::Trigger
                    && entity
                        .get::<TriggerOutline>()
                        .or_else(|| entity.get::<RetainedTriggerOutline>().map(|stored| &stored.0))
                        .is_some_and(|outline| outline.contains_point(Vec2::new(at.x, at.y)))
            }
        };
        if contains {
            set.push(id);
        }
    }
}

/// `CCTrigger::RaiseEnterOrExitEvent` (0x00799850) for a creature crossing a region of its set (0x006AE100): the
/// object's event (`CCObject::RaiseEnterOrExitEvent` 0x00698850, [`queue_region_event`]), then, for a trigger, its
/// class's enter or exit slot with whether the creature is the controlled one (`IsControlled`,
/// [`trigger_entered_or_exited`]), whether or not the event was sent. An area of effect's is the object's alone.
fn raise_enter_or_exit_event(world: &mut World, region: u32, enter: bool, creature: u32) {
    queue_region_event(world, region, enter, creature);
    let controlled = crate::game::party::selection::controlled(world.party_state()) == creature;
    trigger_entered_or_exited(world, region, enter, controlled);
}

/// A trigger's enter or exit slot (`CCTrigger` +0x1E4 and +0x1E8, a stub but for the music-volume trigger's
/// `OnEnter` 0x00799380 and `OnExit` 0x00799A80): a music-volume trigger's enter or exit
/// ([`crate::audio::music_volume_trigger::MusicVolumeTrigger::enter`], `leave` with the game mode), whose order the
/// music is asked for (`SoundManager::SetMusicIntensity`, [`SoundRequest::MusicIntensity`]). Run by a creature's crossing
/// ([`raise_enter_or_exit_event`]) and by a change of the selection (`CCParty::SetSelection` 0x006368F0, `controlled`
/// 1). A trigger destroyed is no longer crossed: its area's list lost it (`CCTrigger::RemoveFromArea` 0x0079ACF0) and
/// a creature's set drops it in silence.
pub(crate) fn trigger_entered_or_exited(world: &mut World, trigger: u32, enter: bool, controlled: bool) {
    let mode = world.game_mode_controller().mode();
    let Some(TriggerClass::MusicVolume(music)) = world.trigger_mut(trigger).map(|t| &mut t.class) else {
        return;
    };
    let order = if enter {
        music.enter(controlled)
    } else {
        music.leave(controlled, mode)
    };
    if let Some(order) = order {
        world.tell(SoundRequest::MusicIntensity(order));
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
    let mut withheld = Vec::new();
    // Queuing events leaves the creature's regions available for the rest of the diff.
    for i in 0..count {
        let region = world.creature(creature).unwrap().regions[i];
        if !set.contains(&region) && world.get(region).is_some() {
            raise_enter_or_exit_event(world, region, false, creature);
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
        if aoe && enter_withheld(world, creature) {
            withheld.push(region);
        } else {
            raise_enter_or_exit_event(world, region, true, creature);
            raised = true;
        }
    }
    // A withheld ENTER alone does not commit the region; the next refresh retries it normally.
    // Improvement over the exe (0x006AE100): remember AOE crossings committed alongside another
    // raised event so they are delivered on participant release.
    if !raised {
        return;
    }
    if let Some(held) = world.part_mut::<WithheldEnters>(creature) {
        held.0.retain(|id| set.contains(id));
    }
    for region in withheld {
        withhold(world, creature, region);
    }
    if let Some(c) = world.creature_mut(creature) {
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
    with_region_scratch(world, |world, scratch| {
        fill_regions_at(world, creature, &mut scratch.membership);
        update_regions(world, creature, &mut scratch.membership);
    });
}

/// The areas of effect a creature holds (its lists +0xB98 and +0x10C, which `ReattachAreasOfEffect` 0x006B3070 and
/// `MoveLinkedObjects` 0x006969F0 walk): those whose owner it is, in the order they were attached
/// ([`AoeData::attached`]: `AddAttachedObject` 0x00698C70 appends, a re-attach goes to the end), id order among any
/// never attached by `AttachToObject`.
pub(crate) fn owned_areas_of_effect(world: &mut World, creature: u32) -> Vec<u32> {
    // The caller may run scripts while walking the list. Give it its own snapshot.
    with_region_scratch(world, |world, scratch| {
        scratch.collect_attached(world, Some(creature));
        scratch.attached.iter().map(|&(_, _, id)| id).collect()
    })
}

/// `CCObject::MoveLinkedObjects` (0x006969F0), which `CCObject::OnPositionChanged` (0x00697AE0) calls first of all
/// (CALL at 0x00697AE3) for every position change of an object (a creature's walking included, 0x006B5EF0 calls it
/// through the base): each area of effect attached to `owner` (the exe's id vector at +0x10C, in attach order) is set
/// to the owner's position (`SetPosition(linked, owner + 0x120, false)`, CALL 0x00696A4C), in attach order
/// (CCObject.cpp:1295-1309, [`owned_areas_of_effect`]), which orders their scans' crossings. The host
/// reports a position by its frame's diff, as [`creatures_moved`] does for the regions: an owner that has not moved
/// moves none of its area of effect, since `SetPosition` does nothing for a place it holds already. Only a creature's
/// list holds any: its one filler, `AddAttachedObject` (0x00698C70), is reached from `AttachToObject` (0x007E64D0)
/// through the owner's creature cast and from slot 87 (0x007E6410) for a creature owner, so a placeable or an area
/// moves none.
pub(crate) fn move_linked_objects(world: &mut World, owner: u32) {
    with_region_scratch(world, |world, scratch| {
        scratch.collect_attached(world, Some(owner));
        scratch.move_attached(world, owner);
    });
}

#[derive(bevy_ecs::world::FromWorld, bevy_ecs::resource::Resource)]
struct RegionScratch {
    creatures: Vec<u32>,
    membership: Vec<u32>,
    effects: QueryState<(&'static ObjectId, &'static AoeData)>,
    attached: Vec<(u32, u64, u32)>,
}

impl RegionScratch {
    // Reuse the ECS query, but read live owners and attachment order for each pass.
    fn collect_attached(&mut self, world: &World, owner: Option<u32>) {
        self.attached.clear();
        self.attached.extend(
            self.effects
                .iter(world.ecs())
                .filter(|(_, a)| owner.is_none_or(|id| id == a.owner))
                .map(|(id, a)| (a.owner, a.attached, id.0)),
        );
        self.attached.sort_unstable();
    }

    fn move_attached(&self, world: &mut World, creature: u32) {
        let first = self.attached.partition_point(|&(owner, _, _)| owner < creature);
        let links = &self.attached[first..];
        if links.first().is_none_or(|&(owner, _, _)| owner != creature) {
            return;
        }
        let Some(at) = world
            .get(creature)
            .filter(|o| o.kind == ObjectType::Creature)
            .and(world.place(creature))
            .map(|o| o.position)
        else {
            return;
        };
        // The scans only queue events, so links stay valid throughout the pass.
        for &(_, _, aoe) in links.iter().take_while(|&&(owner, _, _)| owner == creature) {
            crate::world::placement::set_position(world, &crate::game::NO_TABLES, aoe, at, false); // CALL 0x00696A4C
        }
    }
}

fn with_region_scratch<R>(world: &mut World, run: impl FnOnce(&mut World, &mut RegionScratch) -> R) -> R {
    let ecs = world.ecs_mut();
    ecs.init_resource::<RegionScratch>();
    ecs.resource_scope(|ecs, mut scratch: bevy_ecs::change_detection::Mut<RegionScratch>| {
        run(World::from_ecs_mut(ecs), &mut scratch)
    })
}

/// The creatures' own crossings, each frame: [`enter_regions`] with [`regions_at`] for every creature. The engine diffs
/// a creature's regions where its position changes (`SetPosition` 0x006B5EF0, every frame it moved), where it goes
/// active or inactive (0x006B5D90), revives or dies (0x006BC4B0, slot 0x78 0x006B3620), joins or leaves an area or
/// jumps (0x006B3070), and as it is destroyed (an empty set: `World::destroy`) (DAOLib dev/script_commands/aoe.md, "A
/// creature walking in"); between those its position and state stand, and an area of effect that moves or joins scans
/// for itself, so the diff of every creature each frame finds what those calls find. The triggers are those the host
/// gave the world (`World::trigger_outline`), with their outlines.
pub fn creatures_moved(world: &mut World) {
    with_region_scratch(world, |world, scratch| {
        let ecs = world.ecs();
        if let Some(mut query) = ecs.try_query_filtered::<(&ObjectId, &Object), With<CreatureData>>() {
            scratch.creatures.extend(
                query
                    .iter(ecs)
                    .filter(|(_, object)| object.kind == ObjectType::Creature)
                    .map(|(id, _)| id.0),
            );
        }
        refresh_regions(world, scratch);
        scratch.creatures.clear();
    });
}

/// Like [`creatures_moved`], but only refreshes the given subset of creature IDs (used when no
/// trigger or area-of-effect changed this frame).
pub fn creatures_moved_subset(world: &mut World, creatures: &[u32]) {
    if creatures.is_empty() {
        return;
    }
    with_region_scratch(world, |world, scratch| {
        scratch.creatures.extend_from_slice(creatures);
        refresh_regions(world, scratch);
        scratch.creatures.clear();
    });
}

/// [`creatures_moved`] for `creatures` alone, in id order: each one's regions diffed against those it stands in. A
/// save's load runs it while the areas' built-from-the-tree words are set, so the creatures it placed are listed in the
/// regions they stand in with no ENTER ([`crate::save::game_load`]).
pub fn regions_found_again(world: &mut World, mut creatures: Vec<u32>) {
    with_region_scratch(world, |world, scratch| {
        std::mem::swap(&mut scratch.creatures, &mut creatures);
        refresh_regions(world, scratch);
        scratch.creatures = creatures;
    });
}

fn refresh_regions(world: &mut World, scratch: &mut RegionScratch) {
    scratch.creatures.sort_unstable();
    scratch.collect_attached(world, None);
    for &creature in &scratch.creatures {
        // OnPositionChanged moves the owner's effects before checking its own crossings.
        scratch.move_attached(world, creature);
        fill_regions_at(world, creature, &mut scratch.membership);
        let same = world.creature(creature).is_some_and(|c| {
            c.regions.len() == scratch.membership.len() && scratch.membership.iter().all(|r| c.regions.contains(r))
        });
        if !same {
            update_regions(world, creature, &mut scratch.membership);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AoeData, ENTER, EXIT, queue_region_event};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::state::object::ObjectType;

    /// `CCObject::RaiseEnterOrExitEvent` (0x00698850, `CCObject.cpp:2282`) queues `EVENT_TYPE_ENTER` and
    /// `EVENT_TYPE_EXIT` with `AddEventDeltaTime(0, 0, targetId, obj, 10, ev)`, so the queue entry's caller is the
    /// entering/exiting creature and its target is the region even when an AOE's `ev->creator` is another creature.
    #[test]
    fn queue_region_event_0x00698850_sets_creature_as_queue_caller() {
        let (mut w, area) = world();
        let caster = creature(&mut w, area, 0, Vec3::ZERO);
        let entrant = creature(&mut w, area, 0, Vec3::X);
        let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
        w.insert_part(
            aoe,
            AoeData {
                creator: caster,
                ability: 42,
                ..Default::default()
            },
        );

        queue_region_event(&mut w, aoe, true, entrant);
        queue_region_event(&mut w, aoe, false, entrant);

        let written = w.write_event_queue();
        assert_eq!(written.len(), 2);
        for (entry, expected_kind) in written.iter().zip([ENTER, EXIT]) {
            assert_eq!((entry.caller, entry.target), (entrant, aoe));
            let event = &entry.data.expect("script event payload").event;
            assert_eq!(
                (event.kind, event.creator, event.target),
                (expected_kind, caster, entrant)
            );
        }
    }
}
