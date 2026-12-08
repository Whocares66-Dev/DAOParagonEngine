//! The lost and newcomer scans in each creature's perception update.

use super::events::{add_newcomer, announce_hostility_changes, send_perception_appear, send_perception_disappear};
use super::tracking::tracked;
use super::visibility::{Lost, own_range, perception_origin, stealthed, still_perceived};
use super::{PerceptionFrame, Senses};
use crate::game::combat::{hostile_to, melee_ring};
use crate::game::party::{membership, selection};
use crate::world::World;
use crate::world::area::creature_tree::creatures_near_into;
use crate::world::game::Data;

/// How far one already perceived stays perceived, whatever the perception range, with no line of sight asked
/// (`IsStillPerceived` 0x006A8D60 with its second argument 1: the float 60.0 against the ground distance).
const KEEP_RANGE: f32 = 60.0;

#[derive(Default, bevy_ecs::resource::Resource)]
struct PerceptionScratch {
    lost: Vec<(u32, Lost)>,
    met: Vec<u32>,
}

/// One creature's perception at its turn in the world's update (`CCCreature::UpdatePerception` 0x006B89B0, from
/// `CCCreature::Update`'s combatant block, 0x006BE786): the steps of the module's head, with events queued in the
/// exe's order for the next frame's drain. `data` gives the global table the stealth countdown is armed from
/// ([`arm_stealth_check`]). Nothing for one not a frame's candidate, a dead creature (slot 0x1D0, 0x006B89F4), one in
/// no area (0x00695180 null) or one in no room (+0x41C null, 0x006B8A11): the last three jump to the end (0x006B8D08),
/// so its set stays as it is.
pub fn perceive_one(world: &mut World, frame: &PerceptionFrame, perceiver: u32, data: &dyn Data, senses: Senses<'_>) {
    if frame.candidates.binary_search(&perceiver).is_err()
        || world.creature_dead(perceiver)
        || world.area(perceiver).is_none()
        || !(senses.view)(world, perceiver, perceiver)
    {
        return;
    }
    // The countdown is lowered by the update's `ObjectTimer` milliseconds (`[+0x2B8]+8`), all the time since the
    // perceiver's last update.
    let ms = world.update_ms(perceiver, frame.frame_ms);
    let Some(due) = world.creature_mut(perceiver).map(|p| p.perception.count_down(ms)) else {
        return;
    };
    announce_hostility_changes(world, perceiver);
    let mut scratch = std::mem::take(world.ecs_mut().get_resource_or_init::<PerceptionScratch>().into_inner());
    let lost_to_stealth = let_go_of_lost(world, perceiver, data, senses.view, &mut scratch.lost);
    let met_stealth = find_newcomers(world, perceiver, frame, data, senses, due, &mut scratch.met);
    *world.ecs_mut().resource_mut::<PerceptionScratch>() = scratch;
    if !(lost_to_stealth || met_stealth)
        && let Some(p) = world.creature_mut(perceiver)
    {
        p.perception.disarm();
    }
}

/// Step 3: the perceived set walked in ascending id (+0xC18, 0x006B8AE1), so the DISAPPEARs queue in that order; each
/// one [`still_perceived`] (kept to 60 m) loses gets DISAPPEAR, unless the perceiver switched type 26 off (0x006B8B81)
/// or the lost one, existing and no active party member, or the perceiver is a non-combatant (+0xBD4 = 1, 0x006B8B4F);
/// its int 0 is the hostility, 0 for one gone (`IsCreatureHostile` 0x0064B900 with a null). Then: one lost to its
/// stealth alone re-arms the countdown at once (`ResetStealthCheckCountdown(id, true)` 0x006B8C00); the controlled
/// creature's loss takes the lost one's seen-by-party mark (0x006B8C2D); its body leaves the perceiver's melee rings
/// (`MeleeRings::ClearBody` 0x007CBC50); and it leaves the set. There is no tracking exception: a creature the party
/// tracks beyond 60 m is dropped here, and step 4 may hold it again in the party's tracked set. Whether any was lost to
/// stealth.
fn let_go_of_lost(
    world: &mut World,
    perceiver: u32,
    data: &dyn Data,
    view: &dyn Fn(&World, u32, u32) -> bool,
    lost: &mut Vec<(u32, Lost)>,
) -> bool {
    let Some(me) = world.creature(perceiver) else {
        return false;
    };
    let origin = perception_origin(world, perceiver, view);
    lost.extend(me.perception.perceived().filter_map(|o| {
        let result = origin.map_or(Err(Lost::Out), |place| {
            still_perceived(world, perceiver, place, o, KEEP_RANGE, view)
        });
        result.err().map(|why| (o, why))
    }));
    let mut stealth = false;
    for (o, why) in lost.drain(..) {
        send_perception_disappear(world, perceiver, o);
        if why == Lost::Stealth {
            stealth = true;
            arm_stealth_check(world, data, perceiver, o, true);
        }
        if selection::controlled(world.party_state()) == perceiver
            && let Some(x) = world.creature_mut(o)
        {
            x.seen_by_party = false;
        }
        melee_ring::clear_body(world, perceiver, o);
        if let Some(p) = world.creature_mut(perceiver) {
            p.perception.remove(o);
        }
    }
    stealth
}

/// Step 4, `CCCreature::FindPerceptionNewcomers` (0x006B8540): the area's sphere query about the perceiver
/// (`CCArea::SpatialQuerySphere` 0x00686F70, the tree's walk order, no sort between) at its own range, or at the
/// party's Survival range for the party's leader (party +0x42C above 0; its pass starts the party's tracked set afresh,
/// 0x006B8619). For each creature met that is not the perceiver and not perceived:
/// - "in range": the leader's alone is tested again against its own range (3D squared, 0x006B874B); any other's is the
///   query's own;
/// - "tracked": the leader's alone ([`tracked`], 0x006B87A2-0x006B8820); neither: skipped;
/// - a hostile in range must be seen ([`Senses::sight`], 0x006B88C8): failing that it is skipped unless tracked, then
///   it counts as out of range;
/// - a hostile with stealth set is never added: in range it re-arms the countdown where it has run out and is announced
///   (`SendPerceptionAppear(other, 0, flag)` 0x006B8952) when the check is `due` or the party's Survival 4 flag is the
///   leader's;
/// - otherwise in range: [`add_newcomer`] (APPEAR); tracked only: into the party's tracked set (0x006B8971), no event.
///
/// Non-hostiles get no sight test and no stealth test. Whether any stealthed hostile was met.
fn find_newcomers(
    world: &mut World,
    perceiver: u32,
    frame: &PerceptionFrame,
    data: &dyn Data,
    senses: Senses<'_>,
    due: bool,
    met: &mut Vec<u32>,
) -> bool {
    let Some(me) = world.place(perceiver) else { return false };
    let (area, at) = (me.area, me.position);
    let range = own_range(world, perceiver);
    let party = &frame.tracking;
    let leader = perceiver == membership::leader(world.party_state()) && party.range > 0.0;
    let query_range = if leader { party.range } else { range };
    let range_sq = range * range;
    let query_range_sq = query_range * query_range;
    if leader {
        world.tracking_mut().tracked.clear();
    }
    creatures_near_into(world, area, (senses.rooms)(world, perceiver), at, query_range, met);
    let mut stealth = false;
    for o in met.drain(..) {
        if o == perceiver
            || frame.candidates.binary_search(&o).is_err()
            || world.creature(perceiver).is_some_and(|p| p.perception.perceives(o))
        {
            continue;
        }
        let Some(x) = world.place(o) else { continue };
        let d2 = at.distance_squared(x.position);
        if x.area != area || d2 > query_range_sq || !(senses.view)(world, perceiver, o) {
            continue;
        }
        let in_range = d2 <= range_sq;
        let detected = leader && tracked(world, party, o);
        if !in_range && !detected {
            continue;
        }
        let mut seen = in_range;
        let hostile = hostile_to(world, perceiver, o);
        if hostile && in_range && !(senses.sight)(world, perceiver, o) {
            if !detected {
                continue;
            }
            seen = false;
        }
        if hostile && stealthed(world, o) {
            stealth = true;
            if !seen {
                continue;
            }
            let every = leader && party.appear_every_update;
            arm_stealth_check(world, data, perceiver, o, false);
            if due || every {
                send_perception_appear(world, perceiver, o, false, every);
            }
            continue;
        }
        if seen {
            add_newcomer(world, perceiver, o);
        } else if !world.tracking().tracked.contains(&o) {
            world.tracking_mut().tracked.push(o);
        }
    }
    stealth
}

/// globals.gda's row `STEALTH_CHECK_INTERVAL_MS` (`PUSH 0xB` at 0x006A36E3), which `0x006A3690` arms the countdown
/// with.
const STEALTH_CHECK_INTERVAL_ROW: i32 = 11;
/// globals.gda's `Value` column, by the hash `CRules::GetGlobalFloat` is given (`PUSH 0x3FC13DE1` at 0x006A36DE).
const GLOBAL_VALUE_COLUMN: i32 = 0x3FC1_3DE1;

/// `CCCreature::ResetStealthCheckCountdown` (0x006A3690): the perceiver's countdown armed, unless not `force`d and it
/// runs (0x006A369A), when `other` is on the other side of the party from the perceiver (its in-party byte +0x4F8
/// against `IsInParty(other)`, 0x006A36C1; nothing where both are in it or both out). It is armed to globals.gda's
/// STEALTH_CHECK_INTERVAL_MS (`GetGlobalFloat(11, Value, 0.0)` 0x006A36E5) truncated to whole milliseconds
/// (`_ftol2_sse` 0x006A36ED): 0 where the tables have no such cell.
fn arm_stealth_check(world: &mut World, data: &dyn Data, perceiver: u32, other: u32, force: bool) {
    let counting = world.creature(perceiver).is_some_and(|o| o.perception.counting());
    if !force && counting {
        return;
    }
    if membership::in_party(world, perceiver) != membership::in_party(world, other)
        && let Some(o) = world.creature_mut(perceiver)
    {
        let ms = crate::global_float(Some(data), STEALTH_CHECK_INTERVAL_ROW, GLOBAL_VALUE_COLUMN, 0.0) as i32;
        o.perception.arm(ms as f32);
    }
}
