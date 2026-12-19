use super::regions::{creatures_in, enter_regions, enter_withheld, list_in, region_event, regions_at};
use super::{
    AoeData, AreaOfEffectApplied, ENTER, EXIT, HEARTBEAT, attach_to_object, owned_areas_of_effect, scan_area_of_effect,
};
use crate::game::Game;
use crate::game::combat::run_object_event;
use crate::game::effects::life::{self, Notify};
use crate::game::effects::{EffectData, visuals};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::persistent;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;
use crate::world::state::object_table::ObjectId;
use crate::world::{World, destroy};
use bevy_ecs::query::With;

/// The areas-of-effect steps of `CCCreature::RemoveFromArea` (slot 0xFC, 0x006B6E60): `ReattachAreasOfEffect`
/// (0x006B3070) with a zero vector and the area id -1 (CALL 0x006B6ED2), which finds no area (`GetAreaById` none), so
/// carries nothing and only diffs the creature's regions against an empty set when it held any (0x006B31AB;
/// [`enter_regions`]: EXIT to each), then slot 0xFC of each area of effect it holds (+0xB9C; the loop at 0x006B6EE0,
/// CALL EAX at 0x006B6F32, slot 0xFC of `CCAreaOfEffectObject`'s vftable 0x00B23854 being [`remove_from_area`],
/// 0x007E5670: EXIT now to those listed and inside), in attach order as
/// [`carry_attached`](crate::game::combat::aoe::carry_attached) takes them.
pub(crate) fn leave_areas_of_effect(game: &mut Game<'_>, creature: u32) {
    if game.world.creature(creature).is_some_and(|c| !c.regions.is_empty()) {
        enter_regions(game.world, creature, Vec::new());
    }
    for aoe in owned_areas_of_effect(game.world, creature) {
        remove_from_area(game, aoe, false);
    }
}

/// `CCAreaOfEffectObject::ReadFields` (0x007E5060) as an area's load from a save reaches it:
/// `CCArea::ReadAreaEffectList` (0x0067E0D0) hands it the save's struct alone (no GFF3 struct, 0x0067E1E8), so `id` is
/// an area of effect already made and given its object's saved fields (`CCObject::LoadFromStruct` 0x00698ED0), and
/// `saved` holds its own fields as saved (16603-16611, 16750-16752). Its shape is set again (0x007E53B2..0x007E53F0,
/// [`AoeData::set_shape`]: a rectangle's radius from its width and length, a sphere's radius as saved, any other byte
/// left as it is); its first heartbeat is not to run (+0x4D8 = 0, 0x007E53F5); and its tag is its row's Label again
/// (0x007E5442 through the setter 0x00696590, then listed in the module's tag index, 0x00602650), over the tag its
/// object's fields gave it, so a tag a script set is not kept across a load; a row with no Label gives the empty tag.
///
/// Not ported: the older format's branch (0x007E50BB..0x007E5248), taken only for an area with no saved struct whose
/// `.are` has an `AreaEffectList` (0x0067E22A..0x0067E2DA). It reads `AreaEffectId`, `Shape`, `SpellLeve`, `Radius`,
/// `Length`, `Width`, `LinkedToObject`, `CreatorId`, `LastEntered`, `LastLeft`, `Duration` and `DurationType`, and
/// skips the tag block (0x007E540B). Paragon's `.are` reader keeps no such list, and no shipped `.are` is known to have
/// one.
pub fn read_fields(world: &mut World, tables: &dyn Data, id: u32, mut saved: AoeData) {
    saved.set_shape();
    saved.heartbeat_pending = false;
    let label = persistent::label(tables, saved.row);
    if world.get(id).is_none() {
        return;
    }
    world.insert_part(id, saved);
    world.retag(id, &label);
}

impl AreaOfEffectApplied {
    /// Whether the apply refuses the effect (the exe's answer 1).
    pub(crate) fn refuses(self) -> bool {
        matches!(self, Self::NoArea(Notify::Told) | Self::NoHolder)
    }
}

/// EFFECT_TYPE_AOE's apply handler (0x007A0230, from the manager's table at 0x007A1840; DAOLib dev/COMBAT.md), the
/// effect not yet kept on `holder`. An area holder means a location: the place the effect's vector 0 and the facing its
/// vector 1; any other holder its own place and facing. The area of effect is made only once per effect (its +0x78
/// still -1): its creator the effect's (0x007E4720), set to none where that is not a
/// `CCObject` only after the placement's scan; its shape and tag from the effect's int 0 (0x007E4DA0); stationary at a location; the ability; the
/// effect's string 0, where there is one, its script (0x00651A90); attached to the holder (0x007E64D0); added to the
/// area at the place (slot 62, 0x007E60D0), whose scan lists those already inside and sends them ENTER only when the
/// holder's events byte (+4, [`Notify::Told`]) is set: the area of effect's ENTER is switched to that byte for the join
/// and put back after (0x007A0435..0x007A047D). The byte is its constructor's 1 (0x0079F460) but for the holder's bulk
/// passes over its effects (0x007A16F0, slot 7's 0x007A1710 and slot 6's 0x007A17D0, which sets it to its argument, 0
/// from every caller): an effect kept through a removal of them all (`remove_all_effects_keep`, its object 0 put back
/// to none) and applied again with them makes a new area of effect that sends no ENTER. Then the effect's id kept
/// (+0x49C) and its object 0 the area of effect. One made already is only attached, at once, to the holder where it
/// has no owner (only a load leaves one so, 0x007A0360). "Made already" is the
/// effect still holding an id in its own word (+0x78, `aoeObjectId`, saved as the effect's second resource), whether
/// or not an object of that id is still there; object 0 is written beside it here and cleared beside it in the remove
/// handler, but never read for it (EffectsManager.cpp:724, :762-765, :780-790), so a script's object 0 neither stops
/// the making nor names the area of effect a removal destroys.
///
/// The area is the holder itself where it is an area (slot 8), else the area of a holder that is a `CCObject` (slot
/// 0x18, then its slot 0xA0); none for any other holder (the module) or an object in no area. `StartEffectVisual`
/// (0x0079FC10, CALLs at 0x007A0348 and 0x007A0396) runs only where there is an area, both for one made already and
/// before one is made.
///
/// The answer ([`AreaOfEffectApplied`]) is the handler's, which the apply answers (0x007A0E30) and on which `AddEffect`
/// (0x007A1920) marks the effect invalid where it refuses.
pub(crate) fn apply_area_of_effect(
    world: &mut World,
    tables: &dyn Data,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
) -> AreaOfEffectApplied {
    let (Some(h), Some(h_place)) = (world.get(holder), world.place(holder)) else {
        return AreaOfEffectApplied::NoHolder;
    };
    let at_location = h.kind == ObjectType::Area;
    let in_area = |area: u32| world.get(area).is_some_and(|a| a.kind == ObjectType::Area);
    let (area, centre, orientation) = if at_location {
        let v = |i: usize| e.script.vectors().get(i).copied().unwrap_or(Vec3::ZERO);
        (Some(holder), v(0), v(1))
    } else if h.kind.is_object() && in_area(h_place.area) {
        (Some(h_place.area), h_place.position, h_place.orientation)
    } else {
        (None, Vec3::ZERO, Vec3::Y)
    };
    // The test is the effect's own word alone (+0x78 not -1, `CMP EAX, -1` on `effect->aoeObjectId`): an effect whose
    // area of effect is gone (destroyed by a script, or left with its area) still holds its id, since only the remove
    // handler puts it back to -1, and makes no second one.
    if let Some(made) = e.aoe_object_id {
        if area.is_some() {
            visuals::make_named(world, holder, e); // CALL 0x0079FC10 at 0x007A0348
            // One still without an owner (+0x118 -1, as a load leaves it) is attached to the holder there and then
            // (EffectsManager.cpp:730-735, CALL 0x007E64D0 at 0x007A0370), its owner listed in it in the loading mode.
            if world.aoe(made).is_some_and(|a| a.owner == OBJECT_INVALID) {
                attach_to_object(world, made, holder);
            }
        }
        return AreaOfEffectApplied::MadeAlready;
    }
    let Some(area) = area else {
        return AreaOfEffectApplied::NoArea(notify);
    };
    visuals::make_named(world, holder, e); // CALL 0x0079FC10 at 0x007A0396
    let row = e.script.ints().first().copied().unwrap_or(0);
    let (mut a, tag) = AoeData::shaped(tables, row);
    a.creator = e.creator;
    a.stationary = at_location;
    a.ability = e.ability;
    a.effect = e.id;
    let id = world.add(ObjectType::AreaOfEffect, &tag, "", area, centre);
    a.place_corners(centre, orientation.to_angle());
    if let Some(o) = world.place_mut(id) {
        o.orientation = orientation;
    }
    world.insert_part(id, a);
    // The effect's string 0 its event script where it is not empty (0x00651A90: +0x26C, and +0x288 so the save
    // writes it); else none, the constructor's.
    if let Some(s) = e.script.strings().first().filter(|s| !s.is_empty())
        && let Some(state) = world.script_state_mut(id)
    {
        state.script = s.clone();
    }
    e.script.set_object(0, id);
    e.aoe_object_id = Some(id);
    attach_to_object(world, id, holder); // CALL 0x007E64D0 at 0x007A0430
    count_on_walk_grid(world, id); // slot 62, 0x007E6286
    // The join's ENTERs pass only with the holder's events byte set: the type is switched to it for the join and put
    // back after (0x007A0435..0x007A047D), a new area of effect having it on.
    let enter_enabled = world
        .script_state(id)
        .is_some_and(|o| !o.disabled_events.contains(&ENTER)); // 0x007A043D
    world.set_event_enabled(id, ENTER, notify == Notify::Told);
    scan_area_of_effect(world, id, None, None);
    world.set_event_enabled(id, ENTER, enter_enabled);
    // The effect's creator stays when no object has that id (a destroyed caster); only one found that is not a CCObject
    // (an area, slot 0x18 answering 0) is reset to -1, after the placement's scan queued its ENTERs with it
    // (`ApplyAreaOfEffect` 0x007A04BA, EffectsManager.cpp:765-769).
    if world.get(e.creator).is_some_and(|o| !o.kind.is_object())
        && let Some(a) = world.aoe_mut(id)
    {
        a.creator = OBJECT_INVALID;
    }
    AreaOfEffectApplied::Made
}

/// `EffectsManager::RemoveAreaOfEffect` (0x007A0520), EFFECT_TYPE_AOE's remove handler (DAOLib
/// dev/script_commands/aoe.md): the area of effect the effect's own word names (+0x78, not its object 0; one that is not an area of
/// effect, slot 0xC null, is left alone, 0x007A0568) has its +0x49C set to -1 and its destroy asked (slot +0x198,
/// 0x00696A60: `DestroyObject(0)`, nothing where one is pending), whose event then ends it (`update_areas_of_effect`);
/// then the effect's word and its object 0 are -1 (`SetObject(0, -1)` at 0x007A058F, with +0x78 at
/// 0x007A0588), so an effect kept and applied again makes a new area of effect; an effect with no object yet (its +0x78
/// -1: it never made one) gets its object 0 all the same, `SetObject` (0x00A5B950) growing the array to hold it
/// (0x00A5B9CF). Its visual's stop (`RemoveVisualEffect` 0x007A0150, CALL at 0x007A0598) is its callers'
/// (`VISUAL_REMOVE_HANDLER_TYPES`).
///
/// Left: the exits for a holder not there (0x007A053F) and a null effect (0x007A0548), which neither caller
/// (`end_effect`, `run_remove_handlers`: an effect read off a holder found) can take. Its answer is 1 on every path
/// (0x007A059F), which `RemoveEffect` (0x007A08E0) answers in turn (the JMP at 0x007A096C to its return): what follows
/// from a 1 is its callers', `EndEffect` (the CMP at 0x007A0AB9: the holder's slot 0x34 and the effect kept invalid,
/// `end_effect`) and `RemoveEffectKeep` (the CMP at 0x007A0C64: the holder's slot 0x34), so nothing is answered here.
pub(crate) fn remove_area_of_effect(world: &mut World, e: &mut EffectData) {
    if let Some(o) = e.aoe_object_id {
        area_of_effect_effect_ended(world, o);
    }
    e.aoe_object_id = None;
    e.script.set_object(0, OBJECT_INVALID);
}

/// Native crossings that are due but have not reached this aura's script.
fn pending_crossings(world: &World, aoe: u32) -> impl DoubleEndedIterator<Item = (u32, i32)> + '_ {
    use crate::scripting::event_types::region::REGION;
    let now = world.world_ms();
    world.event_queue().0.iter().filter_map(move |(to, q, ..)| {
        (*to == aoe
            && q.at <= now
            && q.script.is_none()
            && q.event.plain.is_none()
            && matches!(q.event.kind, ENTER | EXIT)
            && q.event.data.get(REGION) == aoe)
            .then_some((q.event.target, q.event.kind))
    })
}

/// Improvement over the exe (0x007E5670, 0x00698B41). Destruction drops subsequent events. A walk can
/// already be outside before its crossing scan, and a jump can already have queued EXIT. Undo undelivered
/// crossings on the local list to get the membership the script saw. Never run a late ENTER on a dead aura.
fn end_attached(game: &mut Game<'_>, aoe: u32) {
    let mut members = creatures_in(game.world, aoe);
    for (id, kind) in pending_crossings(game.world, aoe).rev() {
        if kind == ENTER {
            members.retain(|&c| c != id);
        } else if !members.contains(&id) {
            members.push(id);
        }
    }
    for creature in members {
        exit_now(game, aoe, creature);
    }
}

fn exit_now(game: &mut Game<'_>, aoe: u32, creature: u32) {
    list_in(game.world, creature, aoe, false);
    if let Some(e) = region_event(game.world, aoe, false, creature) {
        run_object_event(game, aoe, e, format_args!("area of effect {aoe}: event {EXIT}"));
    }
}

/// 0x007E5560 (bNow 1): EXIT at once to each creature of the area listed in the area of effect and still inside its
/// shape, taken off; one listed but outside gets none; in the order of [`creatures_in`].
fn exit_listed_inside(game: &mut Game<'_>, aoe: u32, reattaching: bool) {
    let Some((a, centre)) = game
        .world
        .aoe(aoe)
        .zip(game.world.place(aoe))
        .map(|(a, place)| (a.clone(), place.position))
    else {
        return;
    };
    // 0x007E5594: the walk of the area's own list by index, in the order the creatures joined it (not by id).
    for creature in creatures_in(game.world, aoe) {
        let inside = game
            .world
            .place(creature)
            .is_some_and(|c| a.contains(centre, c.position));
        if !inside {
            continue;
        }
        // Improvement over the exe (0x007E5D80, 0x007E5670). An immediate EXIT
        // would overtake a queued ENTER. On reattachment keep the new membership.
        // On departure queue its EXIT in order, as for a creature walking out.
        let pending = !a.stationary
            && pending_crossings(game.world, aoe)
                .rfind(|&(id, _)| id == creature)
                .is_some_and(|(_, kind)| kind == ENTER);
        if !pending {
            exit_now(game, aoe, creature);
        } else if !reattaching {
            list_in(game.world, creature, aoe, false);
            super::regions::queue_region_event(game.world, aoe, false, creature);
        }
    }
}

/// Its destroy event (AI event 11). With its effect still on (+0x49C not -1), the handler 0x007E4A50 removes that
/// effect from its owner (0x007A1740, the removal by id 0x007A0C90; an area or an object) and goes no further: the
/// effect's remove asks for the destroy again
/// ([`remove_area_of_effect`](crate::game::combat::aoe::remove_area_of_effect)), whose event ends it; where the owner
/// holds no such effect it stays. Else `CCObject`'s handler: destroyed where destroyable
/// ([`remove_from_area`]), its destroy otherwise pending for
/// ever, as `world::destroy::deliver` keeps it. Delivered by the drain at the event's place in the queue
/// (`AIMaster::ProcessEvent` 0x0064A8C0, `World::next_due_event`).
pub(crate) fn area_of_effect_destroy_event(game: &mut Game<'_>, aoe: u32) {
    let destroyable = game.world.destroyable(aoe);
    let Some((owner, effect)) = game.world.aoe(aoe).map(|a| (a.owner, a.effect)) else {
        return;
    };
    if effect >= 0 {
        // The pending flag (+0x2BD) is cleared before the owner is looked up (0x007E4A5C..0x007E4AA3).
        if let Some(o) = game.world.activity_mut(aoe) {
            o.destroy_pending = false;
        }
        if game.world.get(owner).is_some() {
            life::remove_effect_by_id(game, owner, effect); // CALL 0x007E4A91
            return;
        }
        // Neither an area nor an object (JZ at 0x007E4AAA): on to CCObject::EventHandler (0x007E4AD8).
    }
    if destroyable {
        remove_from_area(game, aoe, true);
        game.world.destroy(aoe);
    } else if let Some(o) = game.world.activity_mut(aoe) {
        o.destroy_pending = true;
    }
}

/// `CCAreaOfEffectObject::RemoveFromArea` (slot 64, 0x007E5670): where `CCObject::Area` (0x00695180) finds an area,
/// `ExitListedCreatures(1)` (0x007E5689) and the area of effect taken off the area's lists (`CCArea::RemoveObject`
/// 0x0068B050 at 0x007E569B, which queues EXIT only for the controlled creature, and the area's list of areas of
/// effect, +0x1C0, at 0x007E56B6); with none (`JZ` at 0x007E567E) no EXIT is raised. Either way its area id (+0x254) is
/// set to -1 (0x007E5742, 0x007E5751, 0x007E575F; [`World::remove_area_of_effect_object`]): it is in no area after, so
/// an add to the same area joins it again (slot 62, 0x007E60D0, finds it among the area's objects no longer:
/// [`join_area`](join_area)), and one whose owner is not put back stays in none.
///
/// The walk grid's cells it counted are given back then (0x007E56BB..0x007E573D, [`give_back_on_walk_grid`]).
///
/// `destroying` is the leaving of one being destroyed (its destroy event, and its destructor through
/// [`World::remove_destroyed_area_of_effect`]), which takes the two improvements over the exe ([`end_attached`],
/// [`exit_listed_inside`]).
pub(crate) fn remove_from_area(game: &mut Game<'_>, aoe: u32, destroying: bool) {
    if destroying && game.world.aoe(aoe).is_some_and(|a| !a.stationary) {
        end_attached(game, aoe);
    } else if game.world.area(aoe).is_some() {
        exit_listed_inside(game, aoe, false);
    }
    give_back_on_walk_grid(game.world, aoe);
    game.world.remove_area_of_effect_object(aoe);
}

impl World {
    /// An area of effect taken out of its area as it is destroyed with no destroy event before (its destructor's
    /// call of its slot 64): [`remove_from_area`] as its destroy event runs it, with the installed tables, so a
    /// destroy made directly ends an attached one as the event does.
    pub(crate) fn remove_destroyed_area_of_effect(&mut self, aoe: u32) {
        self.with_installed_tables(|game| remove_from_area(game, aoe, true));
    }
}

/// The area of effect's part of [`remove_area_of_effect`](crate::game::combat::aoe::remove_area_of_effect) on the world
/// alone: the removal of EFFECT_TYPE_AOE's native handler (0x007A0520) raises no script event, so a holder destroyed
/// (`World::destroy`: its effects ended with the script events off, 0x007A16F0) ends it the same way. Only an area of
/// effect (slot 0xC, 0x007A0564; none for any other object or an id no object has) is touched.
pub(crate) fn area_of_effect_effect_ended(world: &mut World, aoe: u32) {
    let Some(a) = world.aoe_mut(aoe) else {
        return;
    };
    a.effect = -1; // 0x007A056C
    destroy::queue(world, aoe, 0); // slot 0x198 at 0x007A0580
}

/// The walk grid's part of a stationary area of effect's placement (`CCAreaOfEffectObject::SetLocation`, slot 62,
/// 0x007E60D0, 0x007E6286-0x007E63B5): the cells round its centre that it holds (its own containment,
/// [`AoeData::contains`] at its position, slot 0x180 at 0x007E6365) counted into their placeable counters on its area's
/// grid ([`paragon_pathfinding::grid::WalkGrid::mark_area_of_effect`]; `AreaGridMap::Find` 0x00A486A0 for the area's
/// id), the counter the pathfinder's cost and the counted free test read. Nothing for an area of effect on an object
/// (stationary +0x4A4 clear), an area whose grid is not loaded (0x007E62C3), or one counted already (the placement is
/// refused while the area lists it, 0x007E6100).
fn count_on_walk_grid(world: &mut World, aoe: u32) {
    let Some((area, at, a)) = world
        .aoe(aoe)
        .zip(world.place(aoe))
        .filter(|(a, _)| a.stationary)
        .map(|(a, place)| (place.area, place.position, a.clone()))
    else {
        return;
    };
    let Some(grid) = world.walk_grid_mut(area) else { return };
    if grid.area_of_effect_marked(aoe) {
        return;
    }
    grid.mark_area_of_effect(aoe, at, a.radius, |p| a.contains(at, p));
    world.area_grids_mut().changed();
}

/// The walk grid's part of its removal from its area (slot 64, `RemoveFromArea` 0x007E5670, 0x007E56BB..0x007E573D):
/// the cells it counted given back ([`paragon_pathfinding::grid::WalkGrid::unmark_area_of_effect`]).
fn give_back_on_walk_grid(world: &mut World, aoe: u32) {
    let Some(area) = world.place(aoe).map(|o| o.area) else {
        return;
    };
    let Some(grid) = world.walk_grid_mut(area) else { return };
    if !grid.area_of_effect_marked(aoe) {
        return;
    }
    grid.unmark_area_of_effect(aoe);
    world.area_grids_mut().changed();
}

/// A grid read again for `area` ([`World::set_walk_grid`]): every stationary area of effect already in it counted as
/// its placement counted it into the grid the exe had from the area's load on (the load places them, 0x0067E0D0 to slot
/// 62).
pub(crate) fn count_areas_of_effect_on_walk_grid(world: &mut World, area: u32) {
    let ecs = world.ecs_mut();
    let mut query = ecs.query_filtered::<(&ObjectId, &Place), With<AoeData>>();
    let mut placed: Vec<u32> = query
        .iter(ecs)
        .filter(|(_, place)| place.area == area)
        .map(|(id, _)| id.0)
        .collect();
    placed.sort_unstable();
    for id in placed {
        count_on_walk_grid(world, id);
    }
}

/// One area of effect's update at its turn in the world pass (`CCAreaOfEffectObject::Update` 0x007E4AF0, slot 0x15C,
/// run by `World_Update` 0x0064B010 in AI level 0, where its constructor puts it: `AIMaster::SetAILevel(this, 0)` at
/// 0x007E6085), not held (`World::update_held`):
/// - one whose placing at its owner is pending (+0x4C4, `AoeData::linked`) and whose owner is there (0x007E4AF0): put
///   in the owner's area at its position (slot 62, 0x007E60D0, which does nothing for an area it is in already), the
///   flag cleared. Walking moves attached effects in `MoveLinkedObjects` (0x006969F0). A location change or
///   jump also places or refreshes them in [`carry_attached`].
/// - `CCAreaOfEffectObject::Update` (vfunction88, 0x007E4AF0): its first update runs AOE_HEARTBEAT (74) at once on its
///   script (creator +0x4AC, object 0 itself, int 0 its ability; later heartbeats are its scripts' `DelayEvent`); a one
///   of duration type 2 (+0x4BC == 2, `EFFECT_DURATION_TYPE_TEMPORARY`) counts its milliseconds (+0x4B8) down by its
///   `ObjectTimer` +8, the milliseconds since its own last update (`ObjectTimer::Update` 0x006FA1D0, read after the
///   heartbeat), and, when those are as many or more, destroys itself (slot 103, `DestroyObject(0)`) and returns there
///   (0x007E4C18-0x007E4C3A), before its effects holder (+0x70 slot +0x10, 0x007E4C43) and its `StepCommands`
///   (0x007E4C52), which run only when it goes on.
///
/// Whether the update goes on to the effects and the step: not where it destroyed itself, nor where it did not run.
pub fn update_area_of_effect(game: &mut Game<'_>, aoe: u32, frame_ms: f32) -> bool {
    if game.world.update_held(aoe) || game.world.aoe(aoe).is_none() {
        return false;
    }
    // The update's `ObjectTimer` +8 (whole milliseconds: `ObjectTimer::Update` 0x006FA1D0).
    let elapsed_ms = game.world.update_ms(aoe, frame_ms) as u32;

    place_at_owner(game, aoe);
    let Some(a) = game.world.aoe_mut(aoe) else { return false };
    if std::mem::take(&mut a.heartbeat_pending) {
        let e = crate::scripting::event_types::heartbeat::first_update(a.creator, aoe, a.ability);
        run_object_event(game, aoe, e, format_args!("area of effect {aoe}: event {HEARTBEAT}"));
    }
    let Some(a) = game.world.aoe_mut(aoe) else { return false };
    // 0x007E4BFE `CMP byte [ESI+0x4BC], 0x2`; 0x007E4C16 `CMP EAX, ECX; JA` (time left above the update's: counted
    // down); else slot 0x198 (`DestroyObject(0)`) and `RET`.
    if a.duration_type == crate::game::effects::DURATION_TEMPORARY {
        if a.duration_ms <= elapsed_ms {
            destroy::queue(game.world, aoe, 0);
            return false;
        }
        a.duration_ms -= elapsed_ms;
    }
    true
}

/// Every area of effect's update through the production world-pass driver (`frame::update_creatures` ->
/// `frame::object_update` -> `update_area_of_effect`), so tests follow the same AI-slice stage order as production.
/// Holds the slice clock at 0 so debug wall-clock time never slices objects out of level 0's 128 us budget.
#[cfg(test)]
pub(crate) fn update_areas_of_effect(game: &mut Game<'_>, elapsed_ms: u32) {
    game.world.slice_mut().set_clock(|| 0);
    crate::frame::update_creatures(game, elapsed_ms as f32, false, &crate::frame::OpenHost, &mut |_, _| {});
}

/// The update's placing at the owner (0x007E4AF0): where +0x4C4 is set and the owner (+0x118) is an object there, the
/// area of effect is added to the owner's area at its position (slot 62, 0x007E60D0: nothing where it is in that area
/// already, else its leaving the old one, [`exit_listed_inside`](exit_listed_inside), and its
/// join, scan and all); the flag is cleared.
fn place_at_owner(game: &mut Game<'_>, aoe: u32) {
    let Some(owner) = game.world.aoe(aoe).filter(|a| a.linked).map(|a| a.owner) else {
        return;
    };
    let Some((area, at)) = game
        .world
        .object(owner)
        .and(game.world.place(owner))
        .map(|o| (o.area, o.position))
    else {
        return;
    };
    join_area(game, aoe, area, at);
    if let Some(a) = game.world.aoe_mut(aoe) {
        a.linked = false;
    }
}

/// Slot 62, 0x007E60D0: the area of effect added to `area` at `at`. With no area given (`!area`) or for one in that
/// area already (its id is among the area's objects, 0x007E6100) it does nothing. Else it leaves its old area
/// (`CCObject::SetLocation`'s slot 64, 0x007E5670: EXIT now to those listed and inside) and takes the place
/// (`SetPosition` 0x00695540 at 0x00696FD4, in no area then, so its scan does nothing) and the area, joining its lists
/// as the latest (`CCArea::AddObject` 0x0068BF90 at 0x00697001, [`World::add_object`]); its rectangle's corners are
/// laid again, the cells one at a location holds are counted on the area's walk grid (0x007E6286-0x007E63B5,
/// [`count_on_walk_grid`]), and the join's scan runs (ENTER to those inside).
pub(crate) fn join_area(game: &mut Game<'_>, aoe: u32, area: u32, at: Vec3) {
    if !game.world.get(area).is_some_and(|a| a.kind == ObjectType::Area) {
        return;
    }
    if game.world.place(aoe).is_none_or(|o| o.area == area) {
        return;
    }
    remove_from_area(game, aoe, false);
    crate::world::placement::set_position(game.world, game.tables, aoe, at, true);
    game.world
        .add_object(aoe, area, crate::world::area_objects::Entry::Arrival);
    let facing = game.world.place(aoe).map_or(0.0, Place::facing);
    if let Some(a) = game.world.aoe_mut(aoe) {
        a.place_corners(at, facing);
    }
    count_on_walk_grid(game.world, aoe);
    scan_area_of_effect(game.world, aoe, None, None);
}

/// What a creature's location set does to the areas of effect attached to it (read): the loop at the end of the
/// creature's add to its area (`CCCreature` slot 62, 0x006B6BC0 at 0x006B6C9C: slot 62 of each area of effect it holds,
/// [`join_area`](join_area)) and `0x006B3070`, run after it and by the jump commands, which
/// re-attaches each (0x007E5D80): the creature's own listing of it taken off, EXIT now to those inside (0x007E5560),
/// the area of effect set at the creature's position (`CCObject::SetPosition` 0x00695540, force 0: its own scan with
/// the centre it left, slot 31, when it is not there already; its rectangle's corners stay where they were), the
/// creature listed in it again and one more scan. Walking does not come here (it is [`super::move_linked_objects`]'s,
/// 0x006969F0: the position only): an area change (a script's SetLocation to another area, command 458) and a jump (the
/// host's, `paragon::scripting`) do. A creature that holds none does nothing. The attached are taken in the creature's
/// +0xB98 order, that of attaching.
pub fn carry_attached(game: &mut Game<'_>, creature: u32) {
    let Some((area, at)) = game
        .world
        .get(creature)
        .filter(|c| c.kind == ObjectType::Creature)
        .and(game.world.place(creature))
        .map(|c| (c.area, c.position))
    else {
        return;
    };
    // `CCCreature::SetLocation` (0x006B6BC0 at 0x006B6CA3) unconditionally calls each owned area of effect's
    // `SetLocation(area, position, 0)` (0x007E60D0), even while inactive, dead or in a conversation. Track those that
    // newly joined `area` so the reattach loop below skips a redundant `ReattachToOwner` (which would run EXIT before
    // the join's queued ENTER and queue a second ENTER, doubling Rally's Defense bonus).
    let owned = owned_areas_of_effect(game.world, creature);
    let mut joined = Vec::new();
    for &aoe in &owned {
        if game.world.place(aoe).is_some_and(|o| o.area != area) {
            join_area(game, aoe, area, at);
            if game.world.place(aoe).is_some_and(|o| o.area == area) {
                joined.push(aoe);
            }
        }
    }
    // `CCCreature::ReattachAreasOfEffect` (0x006B3070): the regions the place is in are gathered, and the attached
    // areas of effect carried, only for an area that is there (0x006B30F6), a creature that is active (slot 0x6C,
    // 0x006B3114) and not dead (slot 0x1D0, 0x006B3131); the carrying also not for one in a conversation
    // (`IsInConversation` 0x006A2960, 0x006B3150). `regions_at` is empty for one not active or dead.
    let carries = game.world.get(area).is_some_and(|a| a.kind == ObjectType::Area)
        && !game.world.creature_dead(creature)
        && game.world.activity(creature).is_some_and(|c| c.active);
    let had = game.world.creature(creature).is_some_and(|c| !c.regions.is_empty());
    // The regions the place is in, gathered first (`CCArea::GetAreasOfEffectAffecting` at the head of 0x006B3070), the
    // attached areas of effect where they stood.
    let mut set = if carries {
        regions_at(game.world, creature)
    } else {
        Vec::new()
    };
    let gathered = !set.is_empty();
    if carries && !enter_withheld(game.world, creature) {
        for aoe in owned {
            // ReattachToOwner (0x007E5DB0) refreshes an effect already in this area; newly joined AOEs already ran
            // `join_area`'s scan.
            if !joined.contains(&aoe) && game.world.place(aoe).is_some_and(|o| o.area == area) {
                // The id is taken off the creature's list under a test (listed, or the creature not active, or dead:
                // 0x007E5DDA); an id not listed is taken off a list that does not hold it, so the test changes no list
                // and the removal is made whole.
                list_in(game.world, creature, aoe, false);
                exit_listed_inside(game, aoe, true);
                crate::world::placement::set_position(game.world, game.tables, aoe, at, false);
                list_in(game.world, creature, aoe, true);
                scan_area_of_effect(game.world, aoe, None, None);
            }
            // Each attached one found is in the set, carried or not (`local.FindOrAppend` after `ReattachToOwner`): the
            // creature leaves none of its own, and one whose shape does not hold it is entered again.
            if !set.contains(&aoe) {
                set.push(aoe);
            }
        }
    }
    // Then, when the old set was not empty or the gather found any (0x006B31AB, the gather's answer, before the
    // appends), the set diffed with the old (`UpdateTriggerSet`, [`enter_regions`]: ENTER and EXIT now, the set stored
    // where one was raised, 0x006B31C2).
    if had || gathered {
        enter_regions(game.world, creature, set);
    }
    // ReattachAreasOfEffect (0x006B31E3) also updates a standing creature's obstacle after
    // the area change. The IsActive call here includes pending deactivation.
    if game.world.walk_grid_of(creature).is_some()
        && game.tables.controller_motion(game.world, creature).unwrap_or_default() == crate::ai::movement::Motion::Idle
    {
        use crate::ai::movement::{Motion, creature_stamps};
        if game
            .world
            .activity(creature)
            .is_some_and(crate::world::state::activity::Activity::is_active)
        {
            creature_stamps::place_current_obstacle(game.world, game.tables, creature, Some(Motion::Idle));
        } else {
            creature_stamps::lift_obstacle(game.world, creature);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::script_commands::{SET_LOCATION_MODE_MOVE, class_set_location};
    use crate::game::effects::TYPE_AOE;
    use crate::test_support::Tables;

    const RECT_ROW: i32 = 2;
    const SPHERE_ROW: i32 = 3;
    const SHAPES: Tables = Tables {
        floats: &[
            (crate::tables::persistent::ID, "Width", RECT_ROW, 2.0),
            (crate::tables::persistent::ID, "Length", RECT_ROW, 4.0),
            (crate::tables::persistent::ID, "Radius", SPHERE_ROW, 3.0),
        ],
        strings: &[
            (crate::tables::persistent::ID, "Shape", RECT_ROW, "R"),
            (crate::tables::persistent::ID, "Shape", SPHERE_ROW, "C"),
        ],
        ..Tables::NONE
    };

    #[test]
    fn area_located_aoe_reads_3d_orientation_vector_from_vector_1() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let dir = Vec3::from_angle(45.0);
        let mut e = EffectData {
            id: 1,
            kind: TYPE_AOE,
            ..EffectData::default()
        };
        e.script.set_int(0, RECT_ROW);
        e.script.set_vectors(vec![Vec3::new(2.0, 3.0, 0.0), dir]);

        assert_eq!(
            apply_area_of_effect(&mut w, &SHAPES, area, &mut e, Notify::Told),
            AreaOfEffectApplied::Made
        );
        let id = e.aoe_object_id.unwrap();
        let place = w.place(id).unwrap();
        assert_eq!(place.orientation, dir);
        assert!((place.facing() - 45.0).abs() < 1e-3, "{}", place.facing());

        // The corners are laid from the orientation vector the effect holds (slot 62, 0x007E60D0: `Quaternion::FromTo`
        // 0x004EDF80 of +y and that vector), so by the vector's own bearing, which is the 45 degrees it was made from
        // only to a float's rounding.
        let mut expected = w.aoe(id).unwrap().clone();
        expected.place_corners(Vec3::new(2.0, 3.0, 0.0), dir.to_angle());
        assert_eq!(w.aoe(id).unwrap().corners, expected.corners);
    }

    #[test]
    fn carry_attached_joins_new_area_unconditionally_and_ignores_non_area() {
        let mut w = World::default();
        let area_a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let area_b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let owner = w.add(ObjectType::Creature, "c", "c", area_a, Vec3::ZERO);
        w.set_dead_for_test(owner, false);

        let mut e = EffectData {
            id: 1,
            kind: TYPE_AOE,
            ..EffectData::default()
        };
        e.script.set_int(0, SPHERE_ROW);
        assert_eq!(
            apply_area_of_effect(&mut w, &SHAPES, owner, &mut e, Notify::Told),
            AreaOfEffectApplied::Made
        );
        let aoe = e.aoe_object_id.unwrap();

        // Moving to a non-area (`module`) must not place the AOE into the module.
        let module = w.module();
        join_area(&mut Game::new(&mut w, &SHAPES, None), aoe, module, Vec3::X);
        assert_eq!(w.place(aoe).unwrap().area, area_a);

        // Even while the owner is inactive, dead, or in a conversation, area transitions move its owned AOE.
        w.activity_mut(owner).unwrap().active = false;
        w.set_dead_for_test(owner, true);
        w.put_in_area(owner, area_b);
        w.place_mut(owner).unwrap().position = Vec3::new(5.0, 6.0, 0.0);
        carry_attached(&mut Game::new(&mut w, &SHAPES, None), owner);
        assert_eq!(w.place(aoe).unwrap().area, area_b);
        assert_eq!(w.place(aoe).unwrap().position, Vec3::new(5.0, 6.0, 0.0));
    }

    #[test]
    fn class_set_location_dispatches_aoe_through_join_area() {
        let mut w = World::default();
        let area_a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let area_b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let mut e = EffectData {
            id: 1,
            kind: TYPE_AOE,
            ..EffectData::default()
        };
        e.script.set_int(0, RECT_ROW);
        e.script.set_vectors(vec![Vec3::ZERO, Vec3::Y]);
        assert_eq!(
            apply_area_of_effect(&mut w, &SHAPES, area_a, &mut e, Notify::Told),
            AreaOfEffectApplied::Made
        );
        let aoe = e.aoe_object_id.unwrap();
        let dest = Vec3::new(10.0, 20.0, 0.0);
        class_set_location(
            &mut Game::new(&mut w, &SHAPES, None),
            aoe,
            area_b,
            dest,
            SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(w.place(aoe).unwrap().area, area_b);
        assert_eq!(w.place(aoe).unwrap().position, dest);
        let mut expected = w.aoe(aoe).unwrap().clone();
        expected.place_corners(dest, 0.0);
        assert_eq!(w.aoe(aoe).unwrap().corners, expected.corners);

        // Non-area destination is ignored (CCAreaOfEffectObject::SetLocation 0x007E60D0: if (!area) return).
        let module = w.module();
        class_set_location(
            &mut Game::new(&mut w, &SHAPES, None),
            aoe,
            module,
            Vec3::ZERO,
            SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(w.place(aoe).unwrap().area, area_b);
    }
}
