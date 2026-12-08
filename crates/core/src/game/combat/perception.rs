//! A creature's senses: whom it perceives, and the two events that tell its script, PERCEPTION_APPEAR and
//! PERCEPTION_DISAPPEAR.
//!
//! What it holds: each creature's [`Perception`], the set of creatures it perceives, the creatures whose hostility
//! toward it changed and are to be announced again, and the countdown of its stealth check. No other code writes them.
//!
//! What happens, at each creature's turn in the world's update ([`perceive_one`], explore and combat modes alone, a
//! living creature in a room):
//! 1. its stealth countdown is lowered by its update's time ([`Perception::count_down`]);
//! 2. each creature a change of group or group hostility put on its pending list is announced again: APPEAR with int 2
//!    = 1 ([`announce_hostility_changes`]);
//! 3. each perceived creature that is gone, in another area or an unseen room, dead, inactive, 60 m or more away on the
//!    ground, or hostile and in stealth is lost: DISAPPEAR, then off its melee rings and out of the set
//!    ([`let_go_of_lost`]); range and sight are no tests for staying;
//! 4. the newcomers, in the area's creature tree's walk order about it ([`find_newcomers`]): a non-hostile within range
//!    is added, a hostile only in sight, a hostile in stealth never (it only re-arms the countdown and is announced
//!    when the countdown is due); the party's leader also takes the creatures the party's Survival tracks, into the
//!    party's tracked set and with no event;
//! 5. with no stealthed hostile met in 3 or 4, the countdown is zeroed, so the next sighting of one is at once.
//!
//! An add puts the id in the set before APPEAR is queued, so the event's handler finds it there. A death forgets
//! everything with no event ([`clear_perception_list`](crate::game::combat::perception::clear_perception_list)); so
//! does the scripts' ClearPerceptionList. Neither event is raised where either creature is a non-combatant (combatant
//! type 1) and the other is no active party member.
//!
//! The newcomers come out of the area's creature tree ([`crate::world::area::creature_tree`], rebuilt once a frame
//! before the creatures' updates); the party's tracking they consult is kept in this file too (its last section),
//! refreshed where the party changes.
//!
//! In the exe: `CCCreature::UpdatePerception` 0x006B89B0 (1 to 5), `IsStillPerceived` 0x006A8D60 (3),
//! `FindPerceptionNewcomers` 0x006B8540 (4), `AddPerceived` 0x006B3240, `SendPerceptionAppear` 0x006AFCF0,
//! `ResetStealthCheckCountdown` 0x006A3690, `ForScript_ClearPerceptionList` 0x006B8D20, `TriggerPerception` 0x006B32A0,
//! `OnGroupChanged` 0x006B8250 and `QueuePerceivedOfGroup` 0x006B8470 (the pending list); DAOLib dev/COMBAT.md,
//! "Perception".

use crate::world::properties::health_from_properties;
use crate::world::properties::set::CreatureProperties;
use crate::world::state::activity::Activity;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use bevy_ecs::query::QueryState;
use std::collections::BTreeSet;
use std::sync::Arc;

use crate::game::combat;
use crate::game::combat::hostile_to;
use crate::game::combat::melee_ring;
use crate::game::party::membership;
use crate::game::party::selection;
use crate::math::Vec3;
use crate::scripting::events;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::area::creature_tree::{RoomsSeen, creatures_near_into, rebuild_creature_trees};
use crate::world::game::Data;

mod hostility;
mod tracking;

pub use hostility::cache_hostility;
pub(crate) use hostility::{group, group_changed, group_hostility_changed};
use tracking::tracked;
pub use tracking::{Survival, Tracking, refresh_survival};

/// script.ldf's `EVENT_TYPE_PERCEPTION_APPEAR` and `_DISAPPEAR`.
pub const APPEAR: i32 = crate::scripting::event_types::perception::APPEAR;
pub const DISAPPEAR: i32 = crate::scripting::event_types::perception::DISAPPEAR;

/// The perception class the stats are made with (`perceptionClass(9)`, `CCCreatureStats::CCCreatureStats` 0x0071E940,
/// the store at 0x0071E9AB): the ranges.gda (m2da 134) row `CCCreatureStats::LoadFromTemplate` (0x0071F520) reads the
/// range at where the template has no PerceptionClass (its `ReadFieldBYTE` 0x0071F5D3 answers the class it was given,
/// the row pushed at 0x0071F5F5).
pub const PERCEPTION_CLASS_CONSTRUCTED: i32 = 9;

/// Base ability id for the four Survival ranks, 100051 to 100054.
pub(crate) const SURVIVAL_ABILITY: i32 = 100_050;

/// How far one already perceived stays perceived, whatever the perception range, with no line of sight asked
/// (`IsStillPerceived` 0x006A8D60 with its second argument 1: the float 60.0 against the ground distance).
const KEEP_RANGE: f32 = 60.0;

/// The eyes' height above a creature's position, for the line of sight (`FindPerceptionNewcomers` 0x006B8540, z + 1.8;
/// `IsStillPerceived` 0x006A8D60 the same).
pub const EYE_HEIGHT: f32 = 1.8;

/// `Math::Vector4f::Distance2D` (0x0067A000): the distance on the ground alone, x and y, that perception measures (its
/// z term is `FLDZ` squared, 0x0067A02D, so the 60 m is horizontal). The difference is taken in single precision
/// (`SUBPS`, 0x0067A015), the two squares summed on the x87 stack, where they are exact, and the sum stored as a float
/// (0x0067A033) before its square root (`_CIsqrt` 0x008E6240), itself stored as a float (0x0067A040).
pub fn distance_2d(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = (f64::from(a.x - b.x), f64::from(a.y - b.y));
    let sum = (dx * dx + dy * dy) as f32;
    f64::from(sum).sqrt() as f32
}

/// What a creature perceives, and what its perception keeps between its updates (`CCCreature` +0xC18, +0xC28, +0xC38
/// and the stats' +0x68). The due byte of the stealth check (+0xC3C) lives only through one update
/// ([`Perception::count_down`]'s answer). Not saved: a load starts each creature perceiving no one
/// (`CCCreature::SaveToStruct` 0x006B2470 writes none of it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perception {
    /// The creatures it perceives (+0xC18, a `std::set<uint>`): ascending ids, each once, the order the scripts' lists,
    /// the AI and the lost walk see.
    perceived: BTreeSet<u32>,
    /// Perceived creatures whose hostility toward it a change of group or group hostility may have changed, announced
    /// again at its next update (+0xC28, a `std::vector` pushed with no test: an id put on twice is announced twice).
    pending: Vec<u32>,
    /// The stealth check's countdown, in milliseconds (+0xC38): armed when it meets a stealthed hostile, lowered by
    /// each of its updates; at 0 or below the check is due.
    stealth_countdown_ms: f32,
    /// How far it perceives newcomers, in metres (the stats' +0x68): 0.0 as made (0x0071E970), then what its template's
    /// load read ([`Perception::set_range`]); a creature no template loaded perceives no newcomer.
    range: f32,
}

impl Perception {
    /// Whether it perceives `id`.
    pub fn perceives(&self, id: u32) -> bool {
        self.perceived.contains(&id)
    }

    /// Whom it perceives, in ascending id.
    pub fn perceived(&self) -> impl Iterator<Item = u32> + '_ {
        self.perceived.iter().copied()
    }

    /// Whether it perceives no one.
    pub fn is_empty(&self) -> bool {
        self.perceived.is_empty()
    }

    /// Its perception range (the stats' +0x68), 0 for none.
    pub fn range(&self) -> f32 {
        self.range
    }

    /// Its perception range, ranges.gda's PrimaryRange at its template's PerceptionClass,
    /// [`PERCEPTION_CLASS_CONSTRUCTED`] where it has none (`LoadFromTemplate` 0x0071F60D, stored only where the row has
    /// the cell).
    pub fn set_range(&mut self, metres: f32) {
        self.range = metres;
    }

    /// `AddPerceived`'s insert (0x006B3240, at 0x006B324D): `id` taken into the set; false where it was there already.
    pub(crate) fn insert(&mut self, id: u32) -> bool {
        self.perceived.insert(id)
    }

    /// `id` let go (the lost walk's erase, 0x006B8C40).
    pub(crate) fn remove(&mut self, id: u32) {
        self.perceived.remove(&id);
    }

    /// `ForScript_ClearPerceptionList` (0x006B8D20): the set and the pending list emptied, no event.
    pub(crate) fn forget_all(&mut self) {
        self.perceived.clear();
        self.pending.clear();
    }

    /// `id` put on the pending list, to be announced again (`push_back`, 0x006B8326, 0x006B841A, 0x006B84CF).
    fn announce_again(&mut self, id: u32) {
        self.pending.push(id);
    }

    /// The countdown lowered by an update's milliseconds, where it runs (above 0); whether the check is now due, 0 or
    /// below (0x006B8A36, the due byte +0xC3C at 0x006B8A57).
    fn count_down(&mut self, ms: f32) -> bool {
        if self.stealth_countdown_ms > 0.0 {
            self.stealth_countdown_ms -= ms;
        }
        self.stealth_countdown_ms <= 0.0
    }

    /// Whether the countdown runs (above 0, `ResetStealthCheckCountdown` 0x006A369A).
    fn counting(&self) -> bool {
        self.stealth_countdown_ms > 0.0
    }

    /// The countdown armed to `ms`.
    fn arm(&mut self, ms: f32) {
        self.stealth_countdown_ms = ms;
    }

    /// The countdown zeroed: no stealthed hostile met this update (0x006B8CF6).
    fn disarm(&mut self) {
        self.stealth_countdown_ms = 0.0;
    }

    /// For tests of other areas: the set made `ids`, as if each had been perceived, with no event.
    #[cfg(test)]
    pub(crate) fn replace(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.perceived = ids.into_iter().collect();
    }

    /// For tests of other areas: `ids` taken into the set as well, with no event.
    #[cfg(test)]
    pub(crate) fn extend(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.perceived.extend(ids);
    }

    /// For tests of other areas: the pending list as it stands.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> &[u32] {
        &self.pending
    }
}

/// `ForScript_ClearPerceptionList` (0x006B8D20): a creature's perception forgotten, with no event; by a death
/// (`OnHealthChanged` 0x006BC516) and by the scripts' ClearPerceptionList.
pub(crate) fn clear_perception_list(world: &mut World, o: u32) {
    if let Some(x) = world.creature_mut(o) {
        x.perception.forget_all();
    }
}

/// Whether a creature perceives a hostile (`IsPerceivingHostiles` 0x006AC230): each one it perceives asked
/// `IsObjectHostile`, with no test of death or activity, so one that died counts until its perception drops it.
pub(crate) fn perceives_hostiles(world: &World, o: u32) -> bool {
    world
        .creature(o)
        .is_some_and(|c| c.perception.perceived().any(|p| hostile_to(world, o, p)))
}

/// What perception takes once a frame, before the creatures' updates (`World_Update` 0x0064B010): the candidates, every
/// creature active and alive as the frame begins (the leaves of the trees just rebuilt), the milliseconds since the
/// last frame perceived (the countdowns count in explore and combat only; a gap is one frame at most), and the party's
/// tracking.
#[derive(Clone, Debug)]
pub struct PerceptionFrame {
    candidates: Arc<Vec<u32>>,
    frame_ms: f32,
    tracking: Survival,
}

#[derive(bevy_ecs::resource::Resource)]
struct CandidateCache {
    query: QueryState<(
        &'static ObjectId,
        &'static Object,
        &'static Activity,
        &'static CreatureProperties,
    )>,
    ids: Arc<Vec<u32>>,
}

impl bevy_ecs::world::FromWorld for CandidateCache {
    fn from_world(ecs: &mut bevy_ecs::world::World) -> Self {
        Self {
            query: ecs.query(),
            ids: Arc::default(),
        }
    }
}

/// The head of a frame's perception: the creature trees rebuilt before the creatures' updates and in every mode
/// (World_Update's, [`rebuild_creature_trees`]), then, where the mode perceives (explore and combat alone,
/// `GameMode::perceives`, 0x006B89B0), what each creature's [`perceive_one`] takes. `view` answers whether the second
/// creature stands in a room the first's room sees; `rooms` is as [`rebuild_creature_trees`]'.
pub fn begin_perception(
    world: &mut World,
    view: &dyn Fn(&World, u32, u32) -> bool,
    rooms: RoomsSeen<'_>,
) -> Option<PerceptionFrame> {
    let clock = world.clock_mut();
    let frame_ms = ((clock.now - clock.perceive_clock).clamp(0.0, 1.0) * 1000.0) as f32;
    clock.perceive_clock = clock.now;
    rebuild_creature_trees(world, view, rooms);
    if !world.game_mode_controller().mode().perceives() {
        return None;
    }
    let tracking = world.tracking().survival;
    let ecs = world.ecs_mut();
    ecs.get_resource_or_init::<CandidateCache>();
    let candidates = ecs.resource_scope(|ecs, cache: bevy_ecs::change_detection::Mut<CandidateCache>| {
        let CandidateCache { query, ids } = cache.into_inner();
        // Reuse the buffer once the previous frame is dropped. A retained frame keeps its own snapshot.
        if Arc::get_mut(ids).is_none() {
            *ids = Arc::default();
        }
        let candidates = Arc::make_mut(ids);
        candidates.clear();
        candidates.extend(
            query
                .iter(ecs)
                .filter(|(_, object, activity, properties)| {
                    object.kind == ObjectType::Creature
                        && activity.active
                        && properties.current(combat::HEALTH) as i32 > 0
                })
                .map(|(id, ..)| id.0),
        );
        candidates.sort_unstable();
        Arc::clone(ids)
    });
    Some(PerceptionFrame {
        candidates,
        frame_ms,
        tracking,
    })
}

/// What a perceiver's update is asked of the host: `view` whether the second creature stands in a room the first's room
/// sees (the room's visibility list and its own room; a creature in no room sees no one), `rooms` the rooms a
/// creature's room sees (its newcomers' query is made with them, its room +0x278, 0x006B8674), and `sight`, asked of a
/// hostile newcomer only, the rest: in another room the rooms connected through open doors (0x00687EC0), and always the
/// eye-to-eye segment (0x0067C530, z + 1.8, closed doors and collision placeables blocking, creatures not).
#[derive(Clone, Copy)]
pub struct Senses<'a> {
    pub view: &'a dyn Fn(&World, u32, u32) -> bool,
    pub rooms: RoomsSeen<'a>,
    pub sight: &'a dyn Fn(&World, u32, u32) -> bool,
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct PerceptionScratch {
    lost: Vec<(u32, Lost)>,
    met: Vec<u32>,
}

/// One creature's perception at its turn in the world's update (`CCCreature::UpdatePerception` 0x006B89B0, from
/// `CCCreature::Update`'s combatant block, 0x006BE786): the steps of the module's head, what it queues queued in the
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

/// Step 2: each id on the pending list that is still a creature (`GetCreatureById` at 0x006B8AAF) is announced again in
/// the list's order, `SendPerceptionAppear(other, 1, 0)` (0x006B8AB8): APPEAR with int 2 = 1, its hostility as it is
/// now. One lost in this same update gets its APPEAR and then its DISAPPEAR. A reaction override (SetReactionOverride,
/// ResetReaction) puts nothing on the list, so it is announced by no event.
fn announce_hostility_changes(world: &mut World, perceiver: u32) {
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
        let exists = world.get(o).is_some();
        let suppressed = exists && non_combatant_outside_party(world, perceiver, o);
        if !suppressed && !events::gated(world, perceiver, DISAPPEAR) {
            let hostile = exists && hostile_to(world, perceiver, o);
            send(
                world,
                perceiver,
                crate::scripting::event_types::perception::disappear(o, hostile),
            );
        }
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
/// - otherwise in range: [`add_perceived`] (APPEAR); tracked only: into the party's tracked set (0x006B8971), no event.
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
    if leader {
        world.tracking_mut().tracked.clear();
    }
    creatures_near_into(world, area, (senses.rooms)(world, perceiver), at, query_range, met);
    let mut stealth = false;
    for o in met.drain(..) {
        if o == perceiver
            || world.creature(perceiver).is_some_and(|p| p.perception.perceives(o))
            || frame.candidates.binary_search(&o).is_err()
        {
            continue;
        }
        let Some(x) = world.place(o) else { continue };
        let d2 = at.distance_squared(x.position);
        if x.area != area || d2 > query_range * query_range || !(senses.view)(world, perceiver, o) {
            continue;
        }
        let in_range = d2 <= range * range;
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
            appear(world, perceiver, o);
        } else if !world.tracking().tracked.contains(&o) {
            world.tracking_mut().tracked.push(o);
        }
    }
    stealth
}

/// Why a perceived creature is no longer perceived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lost {
    /// Gone, elsewhere, unseen, dead, inactive, too far or out of sight.
    Out,
    /// Hostile and in stealth (the out byte, 0x006A8E79): the stealth check is armed again.
    Stealth,
}

/// The part of the IsStillPerceived gate shared by every target in this update.
fn perception_origin<'a>(
    world: &'a World,
    perceiver: u32,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Option<&'a Place> {
    let place = world.place(perceiver)?;
    (world.get(place.area).is_some() && view(world, perceiver, perceiver) && !world.creature_dead(perceiver))
        .then_some(place)
}

/// `CCCreature::IsStillPerceived` (0x006A8D60): the other creature must be active and alive in a visible
/// room of the same area, within the ground distance, and cannot be a stealthed hostile.
fn still_perceived(
    world: &World,
    perceiver: u32,
    origin: &Place,
    other: u32,
    measure: f32,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Result<(), Lost> {
    let entity = world.entity_of(other).ok_or(Lost::Out)?;
    let ecs = world.ecs();
    let place = ecs.get::<Place>(entity).ok_or(Lost::Out)?;
    if !ecs
        .get::<Object>(entity)
        .is_some_and(|o| o.kind == ObjectType::Creature)
        || origin.area != place.area
        || !view(world, perceiver, other)
        || !ecs.get::<Activity>(entity).is_some_and(|a| a.active)
        || health_from_properties(ecs.get::<CreatureProperties>(entity)) <= 0
        || distance_2d(origin.position, place.position) >= measure
    {
        return Err(Lost::Out);
    }
    if ecs
        .get::<combat::CreatureData>(entity)
        .is_some_and(|o| o.concealment.stealth_mode != 0)
        && hostile_to(world, perceiver, other)
    {
        return Err(Lost::Stealth);
    }
    Ok(())
}

/// `IsStillPerceived` (0x006A8D60) measured by the perceiver's own range and in sight, as `CCParty::CatchUpMembers`
/// (0x006326C0, its call at 0x0063279B) asks it of a member and the controlled creature: `view` as the update's, `ray`
/// the eye-to-eye line of sight.
pub fn still_perceived_in_own_range(
    world: &World,
    perceiver: u32,
    other: u32,
    view: &dyn Fn(&World, u32, u32) -> bool,
    ray: &dyn Fn(&World, u32, u32) -> bool,
) -> bool {
    perception_origin(world, perceiver, view).is_some_and(|origin| {
        still_perceived(world, perceiver, origin, other, own_range(world, perceiver), view).is_ok()
            && ray(world, perceiver, other)
    })
}

/// A creature's own perception range: the stats' +0x68.
fn own_range(world: &World, id: u32) -> f32 {
    world.creature(id).map_or(0.0, |o| o.perception.range())
}

/// A creature's stealth mode (+0x7F0) set.
fn stealthed(world: &World, id: u32) -> bool {
    world.creature(id).is_some_and(|o| o.concealment.stealth_mode != 0)
}

/// Whether the events about `other` are kept from `perceiver` (`SendPerceptionAppear` 0x006AFD1F, the lost walk
/// 0x006B8B4F): `other` is no active party member and either is a non-combatant (the template's `Combatant`, +0xBD4,
/// 1).
fn non_combatant_outside_party(world: &World, perceiver: u32, other: u32) -> bool {
    let combatant = |id: u32| world.creature(id).map_or(0, |x| x.profile.combatant);
    !membership::is_active_party_member(world, other) && (combatant(perceiver) == 1 || combatant(other) == 1)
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
fn send_perception_appear(world: &mut World, perceiver: u32, other: u32, hostility_changed: bool, every_update: bool) {
    if non_combatant_outside_party(world, perceiver, other) || events::gated(world, perceiver, APPEAR) {
        return;
    }
    let seen = crate::scripting::event_types::perception::Seen {
        hostile: hostile_to(world, perceiver, other),
        stealthed: stealthed(world, other),
        hostility_changed,
        every_update,
    };
    send(
        world,
        perceiver,
        crate::scripting::event_types::perception::appear(other, seen),
    );
}

/// `other` taken into `perceiver`'s set and APPEAR raised (`CCCreature::AddPerceived` 0x006B3240): the set changes
/// before the event is queued, so its handler finds it there. Nothing for one already perceived.
pub(crate) fn appear(world: &mut World, perceiver: u32, other: u32) {
    if world.creature(perceiver).is_none_or(|o| o.perception.perceives(other)) {
        return;
    }
    add_perceived(world, perceiver, other, false);
}

/// `CCCreature::AddPerceived` (0x006B3240) with its skip flag: `other` taken into the set unless `skip_insert`
/// (0x006B324D), APPEAR raised either way (`SendPerceptionAppear(other, 0, 0)`), then, for a perceiver in the active
/// party (0x006B328B), `other` marked seen by the party (+0xB80 = 1, 0x006B3291) whether or not it was taken in.
fn add_perceived(world: &mut World, perceiver: u32, other: u32, skip_insert: bool) {
    if !skip_insert && let Some(o) = world.creature_mut(perceiver) {
        o.perception.insert(other);
    }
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
        return appear(world, perceiver, other);
    }
    if world.creature(perceiver).is_none_or(|o| o.perception.perceives(other)) {
        return;
    }
    add_perceived(world, perceiver, other, true);
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use crate::test_support;
    use crate::world::rooms::RoomMask;

    #[test]
    fn a_retained_frame_keeps_its_candidates_when_the_next_frame_starts() {
        let (mut world, area) = test_support::world();
        let id = test_support::creature(&mut world, area, 1, Vec3::ZERO);
        test_support::set_health(&mut world, id, 10.0);
        world.activity_mut(id).unwrap().active = true;
        let view = |_: &World, _, _| true;
        let rooms = |_: &World, _| RoomMask::ALL;

        let first = begin_perception(&mut world, &view, &rooms).unwrap();
        assert_eq!(first.candidates.as_slice(), [id]);
        let next = test_support::creature(&mut world, area, 1, Vec3::ZERO);
        test_support::set_health(&mut world, next, 10.0);
        world.activity_mut(next).unwrap().active = true;
        world.activity_mut(id).unwrap().active = false;
        let second = begin_perception(&mut world, &view, &rooms).unwrap();
        assert_eq!(first.candidates.as_slice(), [id]);
        assert_eq!(second.candidates.as_slice(), [next]);
        drop(second);

        let third = begin_perception(&mut world, &view, &rooms).unwrap();
        assert_eq!(third.candidates.as_slice(), [next]);
    }
}

#[cfg(test)]
mod tracking_tests {
    use crate::world::World;

    /// Fixture: the creature each world's party tracks.
    const MADE: u32 = 31;
    const NEXT: u32 = 42;

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), the party's tracking it kept
    /// shall be the rules' world's; when a module is unloaded for the next, the next module's shall stand in its place.
    #[test]
    fn the_tracking_comes_with_the_world_moved_in_and_the_next_module() {
        let mut made = World::default();
        made.tracking_mut().tracked.push(MADE);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.tracking().tracked, [MADE]);
        let mut next = World::default();
        next.tracking_mut().tracked.push(NEXT);
        world.unload_module(next);
        assert_eq!(world.tracking().tracked, [NEXT]);
    }
}
