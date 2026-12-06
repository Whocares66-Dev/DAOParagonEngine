//! A creature's senses: whom it perceives, and the two events that tell its script, PERCEPTION_APPEAR and
//! PERCEPTION_DISAPPEAR.
//!
//! What it holds: each creature's [`Perception`], the set of creatures it perceives, the creatures whose hostility toward
//! it changed and are to be announced again, and the countdown of its stealth check. No other code writes them.
//!
//! What happens, at each creature's turn in the world's update ([`perceive_one`], explore and combat modes alone, a living
//! creature in a room):
//! 1. its stealth countdown is lowered by its update's time ([`Perception::count_down`]);
//! 2. each creature a change of group or group hostility put on its pending list is announced again: APPEAR with int 2 = 1
//!    ([`announce_hostility_changes`]);
//! 3. each perceived creature that is gone, in another area or an unseen room, dead, inactive, 60 m or more away on the
//!    ground, or hostile and in stealth is lost: DISAPPEAR, then off its melee rings and out of the set ([`let_go_of_lost`]);
//!    range and sight are no tests for staying;
//! 4. the newcomers, in the area's creature tree's walk order about it ([`find_newcomers`]): a non-hostile within range
//!    is added, a hostile only in sight, a hostile in stealth never (it only re-arms the countdown and is announced when the
//!    countdown is due); the party's leader also takes the creatures the party's Survival tracks, into the party's tracked
//!    set and with no event;
//! 5. with no stealthed hostile met in 3 or 4, the countdown is zeroed, so the next sighting of one is at once.
//!
//! An add puts the id in the set before APPEAR is queued, so the event's handler finds it there. A death forgets
//! everything with no event ([`clear_perception_list`](crate::game::combat::perception::clear_perception_list)); so does the scripts' ClearPerceptionList. Neither
//! event is raised where either creature is a non-combatant (combatant type 1) and the other is no active party member.
//!
//! The newcomers come out of the area's creature tree ([`crate::world::area::creature_tree`], rebuilt once a frame before
//! the creatures' updates); the party's tracking they consult is kept in this file too (its last section), refreshed where
//! the party changes.
//!
//! In the exe: `CCCreature::UpdatePerception` 0x006B89B0 (1 to 5), `IsStillPerceived` 0x006A8D60 (3),
//! `FindPerceptionNewcomers` 0x006B8540 (4), `AddPerceived` 0x006B3240, `SendPerceptionAppear` 0x006AFCF0,
//! `ResetStealthCheckCountdown` 0x006A3690, `ForScript_ClearPerceptionList` 0x006B8D20, `TriggerPerception` 0x006B32A0,
//! `OnGroupChanged` 0x006B8250 and `QueuePerceivedOfGroup` 0x006B8470 (the pending list); DAOLib dev/COMBAT.md,
//! "Perception".

use std::collections::BTreeSet;

use crate::game::combat;
use crate::game::combat::hostile_to;
use crate::game::combat::melee_ring;
use crate::game::party::membership;
use crate::game::party::selection;
use crate::math::Vec3;
use crate::scripting::events;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::area::creature_tree::{RoomsSeen, creatures_near, rebuild_creature_trees};
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_PERCEPTION_APPEAR` and `_DISAPPEAR`.
pub const APPEAR: i32 = crate::scripting::event_types::perception::APPEAR;
pub const DISAPPEAR: i32 = crate::scripting::event_types::perception::DISAPPEAR;

/// A creature's perception range where the host gives it none: ranges.gda's (m2da 134) PrimaryRange for class 9, which
/// 2,266 of 2,486 templates have. The engine's range is that column at the row of the template's PerceptionClass, set when
/// the creature loads (`CCCreatureStats::LoadFromTemplate` 0x0071F60D) and changed by no script; the host sets it
/// ([`Perception::set_range`]).
pub const DEFAULT_RANGE: f32 = 30.0;

/// The hero's where the host gives it none: class 12, the player's.
pub const HERO_RANGE: f32 = 35.0;

/// How far one already perceived stays perceived, whatever the perception range, with no line of sight asked
/// (`IsStillPerceived` 0x006A8D60 with its second argument 1: the float 60.0 against the ground distance).
pub const KEEP_RANGE: f32 = 60.0;

/// The eyes' height above a creature's position, for the line of sight (`FindPerceptionNewcomers` 0x006B8540, z + 1.8;
/// `IsStillPerceived` 0x006A8D60 the same).
pub const EYE_HEIGHT: f32 = 1.8;

/// `Math::Vector4f::Distance2D` (0x0067A000): the distance on the ground alone, x and y, that perception measures (its z
/// term is `FLDZ` squared, 0x0067A02D, so the 60 m is horizontal). The difference is taken in single precision (`SUBPS`,
/// 0x0067A015), the two squares summed on the x87 stack, where they are exact, and the sum stored as a float (0x0067A033)
/// before its square root (`_CIsqrt` 0x008E6240), itself stored as a float (0x0067A040).
pub fn distance_2d(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = (f64::from(a.x - b.x), f64::from(a.y - b.y));
    let sum = (dx * dx + dy * dy) as f32;
    f64::from(sum).sqrt() as f32
}

/// What a creature perceives, and what its perception keeps between its updates (`CCCreature` +0xC18, +0xC28, +0xC38 and
/// the stats' +0x68). The due byte of the stealth check (+0xC3C) lives only through one update ([`Perception::count_down`]'s
/// answer). Not saved: a load starts each creature perceiving no one (`CCCreature::SaveToStruct` 0x006B2470 writes none of it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perception {
    /// The creatures it perceives (+0xC18, a `std::set<uint>`): ascending ids, each once, the order the scripts' lists, the
    /// AI and the lost walk see.
    perceived: BTreeSet<u32>,
    /// Perceived creatures whose hostility toward it a change of group or group hostility may have changed, announced again
    /// at its next update (+0xC28, a `std::vector` pushed with no test: an id put on twice is announced twice).
    pending: Vec<u32>,
    /// The stealth check's countdown, in milliseconds (+0xC38): armed when it meets a stealthed hostile, lowered by each of
    /// its updates; at 0 or below the check is due.
    stealth_countdown_ms: f32,
    /// How far it perceives newcomers, in metres (the stats' +0x68); 0 until the host gives it, then [`DEFAULT_RANGE`] or
    /// [`HERO_RANGE`] stand for it.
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

    /// Its perception range as the host gave it, 0 for none.
    pub fn range(&self) -> f32 {
        self.range
    }

    /// Its perception range, ranges.gda's PrimaryRange at its template's PerceptionClass (`LoadFromTemplate` 0x0071F60D).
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

    /// The pending list taken whole, in its order (0x006B8A65; emptied by 0x005198D0).
    fn take_pending(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pending)
    }

    /// The countdown lowered by an update's milliseconds, where it runs (above 0); whether the check is now due, 0 or below
    /// (0x006B8A36, the due byte +0xC3C at 0x006B8A57).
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
    combat::creature_data(world, o).is_some_and(|c| c.perception.perceived().any(|p| hostile_to(world, o, p)))
}

/// What perception takes once a frame, before the creatures' updates (`World_Update` 0x0064B010): the candidates, every
/// creature active and alive as the frame begins (the leaves of the trees just rebuilt), the milliseconds since the last
/// frame perceived (the countdowns count in explore and combat only; a gap is one frame at most), and the party's tracking.
#[derive(Clone, Debug)]
pub struct PerceptionFrame {
    candidates: Vec<u32>,
    frame_ms: f32,
    tracking: Survival,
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
    let tracking = survival(world);
    let mut candidates: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
                && world.activity(id).is_some_and(|a| a.active)
                && !world.creature_dead(id)
        })
        .collect();
    candidates.sort_unstable();
    Some(PerceptionFrame {
        candidates,
        frame_ms,
        tracking,
    })
}

/// What a perceiver's update is asked of the host: `view` whether the second creature stands in a room the first's room
/// sees (the room's visibility list and its own room; a creature in no room sees no one), `rooms` the rooms a creature's
/// room sees (its newcomers' query is made with them, its room +0x278, 0x006B8674), and `sight`, asked of a hostile
/// newcomer only, the rest: in another room the rooms connected through open doors (0x00687EC0), and always the
/// eye-to-eye segment (0x0067C530, z + 1.8, closed doors and collision placeables blocking, creatures not).
#[derive(Clone, Copy)]
pub struct Senses<'a> {
    pub view: &'a dyn Fn(&World, u32, u32) -> bool,
    pub rooms: RoomsSeen<'a>,
    pub sight: &'a dyn Fn(&World, u32, u32) -> bool,
}

/// One creature's perception at its turn in the world's update (`UpdatePerception` 0x006B89B0, from `CCCreature::Update`'s
/// combatant block, 0x006BE786): the steps of the module's head, what it queues queued in the exe's order for the next
/// frame's drain. `data` gives the global table the stealth countdown is armed from ([`arm_stealth_check`]).
pub fn perceive_one(world: &mut World, frame: &PerceptionFrame, id: u32, data: &dyn Data, senses: Senses<'_>) {
    if frame.candidates.binary_search(&id).is_err() {
        return;
    }
    update_perception(world, id, frame, data, senses);
}

/// `CCCreature::UpdatePerception` (0x006B89B0) for one perceiver. Nothing for a dead creature (slot 0x1D0, 0x006B89F4), one
/// in no area (0x00695180 null) or one in no room (+0x41C null, 0x006B8A11): all three jump to the end (0x006B8D08), so its
/// set stays as it is.
fn update_perception(world: &mut World, perceiver: u32, frame: &PerceptionFrame, data: &dyn Data, senses: Senses<'_>) {
    if world.creature_dead(perceiver) || world.area(perceiver).is_none() || !(senses.view)(world, perceiver, perceiver)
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
    let lost_to_stealth = let_go_of_lost(world, perceiver, data, senses.view);
    let met_stealth = find_newcomers(world, perceiver, frame, data, senses, due);
    if !(lost_to_stealth || met_stealth)
        && let Some(p) = world.creature_mut(perceiver)
    {
        p.perception.disarm();
    }
}

/// Step 2: each id on the pending list that is still a creature (`GetCreatureById` at 0x006B8AAF) is announced again in the
/// list's order, `SendPerceptionAppear(other, 1, 0)` (0x006B8AB8): APPEAR with int 2 = 1, its hostility as it is now. One
/// lost in this same update gets its APPEAR and then its DISAPPEAR. A reaction override (SetReactionOverride, ResetReaction)
/// puts nothing on the list, so it is announced by no event.
fn announce_hostility_changes(world: &mut World, perceiver: u32) {
    let pending = world
        .creature_mut(perceiver)
        .map(|p| p.perception.take_pending())
        .unwrap_or_default();
    for o in pending {
        if world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
            send_perception_appear(world, perceiver, o, true, false);
        }
    }
}

/// Step 3: the perceived set walked in ascending id (+0xC18, 0x006B8AE1), so the DISAPPEARs queue in that order; each one
/// [`still_perceived`] (kept to 60 m) loses gets DISAPPEAR, unless the perceiver switched type 26 off (0x006B8B81) or the
/// lost one, existing and no active party member, or the perceiver is a non-combatant (+0xBD4 = 1, 0x006B8B4F); its int 0
/// is the hostility, 0 for one gone (`IsCreatureHostile` 0x0064B900 with a null). Then: one lost to its stealth alone
/// re-arms the countdown at once (`ResetStealthCheckCountdown(id, true)` 0x006B8C00); the controlled creature's loss takes
/// the lost one's seen-by-party mark (0x006B8C2D); its body leaves the perceiver's melee rings (`MeleeRings::ClearBody`
/// 0x007CBC50); and it leaves the set. There is no tracking exception: a creature the party tracks beyond 60 m is dropped
/// here, and step 4 may hold it again in the party's tracked set. Whether any was lost to stealth.
fn let_go_of_lost(world: &mut World, perceiver: u32, data: &dyn Data, view: &dyn Fn(&World, u32, u32) -> bool) -> bool {
    let Some(me) = world.creature(perceiver) else {
        return false;
    };
    let lost: Vec<(u32, Lost)> = me
        .perception
        .perceived()
        .filter_map(|o| {
            still_perceived(world, perceiver, o, Keep::WithinKeepRange, view, &|_, _, _| true)
                .err()
                .map(|why| (o, why))
        })
        .collect();
    let mut stealth = false;
    for (o, why) in lost {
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
/// (`CCArea::SpatialQuerySphere` 0x00686F70, the tree's walk order, no sort between) at its own range, or at the party's
/// Survival range for the party's leader (party +0x42C above 0; its pass starts the party's tracked set afresh,
/// 0x006B8619). For each creature met that is not the perceiver and not perceived:
/// - "in range": the leader's alone is tested again against its own range (3D squared, 0x006B874B); any other's is the
///   query's own;
/// - "tracked": the leader's alone ([`tracked`], 0x006B87A2-0x006B8820); neither: skipped;
/// - a hostile in range must be seen ([`Senses::sight`], 0x006B88C8): failing that it is skipped unless tracked, then it
///   counts as out of range;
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
    let met = creatures_near(world, area, (senses.rooms)(world, perceiver), at, query_range);
    let mut stealth = false;
    for o in met.into_iter().filter(|o| frame.candidates.binary_search(o).is_ok()) {
        if o == perceiver || world.creature(perceiver).is_some_and(|p| p.perception.perceives(o)) {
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

/// How `IsStillPerceived` (0x006A8D60) measures, its second argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keep {
    /// 1, the perceiver's own update: kept to [`KEEP_RANGE`], no line of sight asked.
    WithinKeepRange,
    /// 0, the party's catch-up (`CCParty::CatchUpMembers` 0x006326C0): within the perceiver's own range, and in sight.
    WithinOwnRangeInSight,
}

/// Why a perceived creature is no longer perceived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lost {
    /// Gone, elsewhere, unseen, dead, inactive, too far or out of sight.
    Out,
    /// Hostile and in stealth (the out byte, 0x006A8E79): the stealth check is armed again.
    Stealth,
}

/// `CCCreature::IsStillPerceived` (0x006A8D60): whether `perceiver` still perceives `other`, in the exe's order: the
/// perceiver in an area and a room (`view` of itself), `other` a creature in its area (+0x254), in a room the perceiver's
/// room sees (`CRoom::SeesRoom` 0x00A285D0, `view`), the perceiver alive, `other` active and alive, the ground distance
/// under the measure ([`Keep`]), `other` not a stealthed hostile (`IsStealthedHostileTo` 0x006A44D0), and, measured by the
/// own range, the segment eye to eye clear (`CCArea::LineOfSight` 0x0067C3F0, z + 1.8: `ray`).
fn still_perceived(
    world: &World,
    perceiver: u32,
    other: u32,
    keep: Keep,
    view: &dyn Fn(&World, u32, u32) -> bool,
    ray: &dyn Fn(&World, u32, u32) -> bool,
) -> Result<(), Lost> {
    let (Some(p), Some(x)) = (world.place(perceiver), world.get(other)) else {
        return Err(Lost::Out);
    };
    let Some(x_place) = world.place(other) else {
        return Err(Lost::Out);
    };
    if world.get(p.area).is_none()
        || !view(world, perceiver, perceiver)
        || x.kind != ObjectType::Creature
        || p.area != x_place.area
        || !view(world, perceiver, other)
        || world.creature_dead(perceiver)
        || !world.activity(other).is_some_and(|a| a.active)
        || world.creature_dead(other)
    {
        return Err(Lost::Out);
    }
    let measure = match keep {
        Keep::WithinKeepRange => KEEP_RANGE,
        Keep::WithinOwnRangeInSight => own_range(world, perceiver),
    };
    if distance_2d(p.position, x_place.position) >= measure {
        return Err(Lost::Out);
    }
    if stealthed(world, other) && hostile_to(world, perceiver, other) {
        return Err(Lost::Stealth);
    }
    if keep == Keep::WithinOwnRangeInSight && !ray(world, perceiver, other) {
        return Err(Lost::Out);
    }
    Ok(())
}

/// `IsStillPerceived` (0x006A8D60) measured by the perceiver's own range and in sight, as `CCParty::CatchUpMembers`
/// (0x006326C0, its call at 0x0063279B) asks it of a member and the controlled creature: `view` as the update's, `ray` the
/// eye-to-eye line of sight.
pub fn still_perceived_in_own_range(
    world: &World,
    perceiver: u32,
    other: u32,
    view: &dyn Fn(&World, u32, u32) -> bool,
    ray: &dyn Fn(&World, u32, u32) -> bool,
) -> bool {
    still_perceived(world, perceiver, other, Keep::WithinOwnRangeInSight, view, ray).is_ok()
}

/// A creature's own perception range: the stats' +0x68 where the host gave it, else the hero's or the default.
fn own_range(world: &World, id: u32) -> f32 {
    match world.creature(id).map_or(0.0, |o| o.perception.range()) {
        r if r > 0.0 => r,
        _ if id == world.hero() => HERO_RANGE,
        _ => DEFAULT_RANGE,
    }
}

/// A creature's stealth mode (+0x7F0) set.
fn stealthed(world: &World, id: u32) -> bool {
    world.creature(id).is_some_and(|o| o.concealment.stealth_mode != 0)
}

/// Whether the events about `other` are kept from `perceiver` (`SendPerceptionAppear` 0x006AFD1F, the lost walk
/// 0x006B8B4F): `other` is no active party member and either is a non-combatant (the template's `Combatant`, +0xBD4, 1).
fn non_combatant_outside_party(world: &World, perceiver: u32, other: u32) -> bool {
    let combatant = |id: u32| world.creature(id).map(|x| x.profile.combatant).unwrap_or(0);
    !membership::is_active_party_member(world, other) && (combatant(perceiver) == 1 || combatant(other) == 1)
}

/// globals.gda's row `STEALTH_CHECK_INTERVAL_MS` (`PUSH 0xB` at 0x006A36E3), which `0x006A3690` arms the countdown with.
const STEALTH_CHECK_INTERVAL_ROW: i32 = 11;
/// globals.gda's `Value` column, by the hash `CRules::GetGlobalFloat` is given (`PUSH 0x3FC13DE1` at 0x006A36DE).
const GLOBAL_VALUE_COLUMN: i32 = 0x3FC1_3DE1;

/// `CCCreature::ResetStealthCheckCountdown` (0x006A3690): the perceiver's countdown armed, unless not `force`d and it runs
/// (0x006A369A), when `other` is on the other side of the party from the perceiver (its in-party byte +0x4F8 against
/// `IsInParty(other)`, 0x006A36C1; nothing where both are in it or both out). It is armed to globals.gda's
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
    world.add_event_delta_time_by(perceiver, perceiver, 0, 0, event, None);
}

/// `CCCreature::SendPerceptionAppear` (0x006AFCF0): APPEAR raised unless the perceiver switched type 25 off or the two are
/// kept apart ([`non_combatant_outside_party`]). Its ints: the perceiver's `IsHostileTo(other)` (0x006AFDAE) and the other's
/// stealth mode (+0x7F0), read as it is sent, then the caller's two: whether its hostility changed, and the party's
/// Survival-4 announcement.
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

/// `other` taken into `perceiver`'s set and APPEAR raised (`CCCreature::AddPerceived` 0x006B3240): the set changes before
/// the event is queued, so its handler finds it there. Nothing for one already perceived.
pub(crate) fn appear(world: &mut World, perceiver: u32, other: u32) {
    if world.creature(perceiver).is_none_or(|o| o.perception.perceives(other)) {
        return;
    }
    add_perceived(world, perceiver, other, false);
}

/// `CCCreature::AddPerceived` (0x006B3240) with its skip flag: `other` taken into the set unless `skip_insert`
/// (0x006B324D), APPEAR raised either way (`SendPerceptionAppear(other, 0, 0)`), then, for a perceiver in the active party
/// (0x006B328B), `other` marked seen by the party (+0xB80 = 1, 0x006B3291) whether or not it was taken in.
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

/// `TriggerPerception`'s add (`0x006B32A0` to `AddPerceived` 0x006B3240): APPEAR always raised, but `other` taken into the
/// set only where it is no stealthed hostile (`IsStealthedHostileTo` 0x006A44D0). Nothing for one already perceived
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

/// An object's group (`GetGroupId`): -1 where none is given (`CCObject` constructor 0x00699670, +0x3C0).
pub(crate) fn group(world: &World, id: u32) -> i32 {
    world.standing(id).map_or(-1, |o| o.allegiance.group)
}

/// `other` put on `perceiver`'s pending list ([`Perception::announce_again`]).
fn put_pending(world: &mut World, perceiver: u32, other: u32) {
    if let Some(p) = world.creature_mut(perceiver) {
        p.perception.announce_again(other);
    }
}

/// Two groups' hostility changed (SetGroupHostility 0x0064C060, then `AIMaster::RefreshPerceptionForGroupChange`
/// 0x0064B750): each creature in the controlled creature's area of one group queues those it perceives of the other
/// ([`queue_perceived_of_group`]). Creatures in other areas are not told, and none is where the controlled creature's
/// area id names no area (`GetAreaById` 0x005D5960, the JZ at 0x0064B782). The area's creature list (+0x680) is walked as
/// the world's creatures of that area: a visit writes only the visited creature's own pending list and cached IsHostile,
/// which no other visit reads.
pub(crate) fn group_hostility_changed(world: &mut World, a: i32, b: i32) {
    let area = world
        .place(selection::controlled(world.party_state()))
        .map(|o| o.area)
        .filter(|&area| world.get(area).is_some_and(|o| o.kind == ObjectType::Area));
    let Some(area) = area else { return };
    for id in world.ids() {
        if !world
            .get(id)
            .zip(world.place(id))
            .is_some_and(|(o, place)| o.kind == ObjectType::Creature && place.area == area)
        {
            continue;
        }
        let other = match group(world, id) {
            g if g == a => b,
            g if g == b => a,
            _ => continue,
        };
        queue_perceived_of_group(world, id, other);
    }
}

/// `CCCreature::QueuePerceivedOfGroup` (0x006B8470): `creature` puts on its pending list each creature it perceives
/// (still a creature, 0x006B84AE) of group `of`, in ascending id; then, where `of` is the party's group (0x006B84F0), its
/// cached IsHostile (+0x4E8, 0x006B8531) becomes its hostility to that group, its override counted
/// (`IsCreatureHostileToGroup` 0x0064B9E0).
pub(crate) fn queue_perceived_of_group(world: &mut World, creature: u32, of: i32) {
    let Some(me) = world.creature(creature) else { return };
    let queued: Vec<u32> = me
        .perception
        .perceived()
        .filter(|&p| world.get(p).is_some_and(|o| o.kind == ObjectType::Creature) && group(world, p) == of)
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

/// The creature's cached IsHostile (+0x4E8, the attribute named u"IsHostile", 0x00B10298), as `CCCreature::OnGroupChanged`
/// (0x006B8250) writes it: the party's group's hostility to the creature's own group, by the matrix as it is at that moment.
/// The other writer is the refresh of a group hostility change ([`queue_perceived_of_group`]). `OnGroupChanged`'s callers
/// are `SetGroupId` (0x006B8450), `CCParty::Add` and the creature's load (`ReadFields` 0x006C0833, `RestoreState`
/// 0x006A8B06): a host that gives a creature its group by a load calls this.
pub fn cache_hostility(world: &mut World, creature: u32) {
    let hostile = world.hostile(crate::game::party::membership::PARTY_GROUP, group(world, creature));
    if let Some(o) = world.creature_mut(creature) {
        o.hostility.is_hostile = hostile;
    }
}

/// A creature's group changed from `old` (`CCCreature::OnGroupChanged` 0x006B8250, by the groups' matrix alone, overrides
/// not consulted): it puts on its pending list each creature it perceives (still a creature, 0x006B82E1; ascending id)
/// whose group's hostility to `old` and to the new group differ, and each creature of its area (none for one in no area,
/// 0x006B8352) that perceives it and whose group's hostility differs puts it on its own.
pub(crate) fn group_changed(world: &mut World, creature: u32, old: i32) {
    cache_hostility(world, creature);
    let (Some(_), Some(me_place)) = (world.get(creature), world.place(creature)) else {
        return;
    };
    let (area, new) = (me_place.area, group(world, creature));
    let Some(me) = world.creature(creature) else { return };
    let differs = |g: i32| world.hostile(g, old) != world.hostile(g, new);
    let mine: Vec<u32> = me
        .perception
        .perceived()
        .filter(|&p| world.get(p).is_some_and(|o| o.kind == ObjectType::Creature) && differs(group(world, p)))
        .collect();
    let in_area = world.area(creature).is_some();
    let theirs: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            in_area
                && world.creature(id).zip(world.place(id)).is_some_and(|(c, place)| {
                    place.area == area && c.perception.perceives(creature) && differs(group(world, id))
                })
        })
        .collect();
    for p in mine {
        put_pending(world, creature, p);
    }
    for id in theirs {
        put_pending(world, id, creature);
    }
}

/// Whether a door (a placeable) blocks sight now (0x0074BCC0, lib-agent-2's reading): active, and its state controller's
/// row for its current state has BlockVis. None of the data tables, or a placeable with no controller, blocks nothing.
pub fn blocks_sight(world: &World, data: &dyn Data, door: u32) -> bool {
    let Some(_) = world.get(door) else { return false };
    let state = world.placeable(door).map_or(0, |p| p.state());
    world.activity(door).is_some_and(|a| a.active)
        && world
            .model_state(door)
            .is_some_and(|m| data.placeable_state(m.appearance, state).is_some_and(|r| r[6] != 0))
}

/// Whether the party's tracking holds `o` (the newcomers' loop of `0x006B8540`, 0x006B87A2-0x006B8820): a Trackable
/// creature (+0xB94, default 1) whose level as the interface last showed it (`Attributes[15]`, the Total at +0x78 of the
/// creature's element 15, truncated: 0x006B87DD) is at most the party's threshold (+0x428, 0x006B87EE), or, still
/// Trackable, a darkspawn (race 7, 0x006B8805) with Sense Darkspawn (flag 0x20, 0x006B880F). The level is that of every
/// creature, not a party member's alone: `AIUpdate` (0x006BD4D0) refreshes the interface's copy of every combatant
/// creature it updates ([`crate::game::creature_update::client_update`]), and one it never updated shows 0.
fn tracked(world: &World, s: &Survival, o: u32) -> bool {
    let Some(x) = world.creature(o) else { return false };
    let trackable = x.concealment.trackable != 0;
    let level = x.shown_level as i32;
    trackable && (level <= s.detect || (s.darkspawn && x.identity.race == RACE_DARKSPAWN))
}

// The party's tracking: the numbers the party's Survival skill gives, which the leader's newcomer search consults.
/// survival.gda (table 112, DetectLevel and Range by the party's best Survival rank, the row) and ranges.gda (table 134)
/// row 16, SurvivalMaxRng's PrimaryRange (0x45BD822C): the tables `0x00631F30` reads.
const TABLE_SURVIVAL: i32 = 112;
const TABLE_RANGES: i32 = 134;
const SURVIVAL_MAX_RANGE_ROW: i32 = 16;
/// Abilities 100051 to 100054, the Survival ranks 1 to 4, and Sense Darkspawn (`ABILITY_SKILL_SENSE_DARKSPAWN`).
pub(crate) const SURVIVAL_ABILITY: i32 = 100_050;
const SENSE_DARKSPAWN: i32 = 4050;
/// `RACE_DARKSPAWN`.
const RACE_DARKSPAWN: i32 = 7;

/// The party's tracking (party +0x414..0x430, as `0x00631F30` stores it: DAOLib dev/COMBAT.md, "Who is tracked", "The
/// Survival table" and "When 0x00631F30 runs", 00b2d6e). It is stored, not derived: it is worked out again only
/// where the exe works it out, by [`refresh_survival`] at the party's add and remove (0x006377AD, 0x00637990), at the
/// death and revive of a creature that `IsInParty` (the health handler, 0x006BC533 and 0x006BC5C5), and at
/// `AddAbility` and `RemoveAbility` (0x0071EB7F, 0x0071F002). No other call exists in .text: not a level-up's, so the
/// level it holds (+0x428) is the one of that moment, and not an area change's nor the load's party placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Survival {
    /// The best Survival rank (party +0x414), 0 to 4.
    pub rank: i32,
    /// The Level a Trackable creature tracked has at most (+0x428: the best level plus survival.gda's `DetectLevel`);
    /// -1 with no Survival.
    pub detect: i32,
    /// The leader's perception range in metres (+0x42C: `Range` * PrimaryRange / 100 in double, stored as a float); 0
    /// for none.
    pub range: f32,
    /// Sense Darkspawn (flag 0x20, kept by the packing's `and 0xE0`), and Survival 4's flag 0x10 (APPEAR every update):
    /// survival.gda's `Stealth` column. 0x00631F30 packs the five u8 columns into +0x430 (0x006321F4-0x00632226):
    /// Stealth 0x10, Level 0x08, SubType 0x04, Race 0x02, Hostility 0x01 (the hashes 0x7D392386, 0xA891EF11, 0x59CC31ED,
    /// 0x79E65274, 0x0E855E11).
    pub darkspawn: bool,
    pub appear_every_update: bool,
}

impl Default for Survival {
    /// A new party (the constructor's zeros): no rank, nothing tracked.
    fn default() -> Self {
        Self {
            rank: 0,
            detect: -1,
            range: 0.0,
            darkspawn: false,
            appear_every_update: false,
        }
    }
}

/// The party's tracking as it was stored.
pub fn survival(world: &World) -> Survival {
    world.tracking().survival
}

/// `0x00631F30`: the party's tracking worked out again from its active members and stored ([`Tracking::survival`]). The
/// best rank is the highest of abilities 100051 to 100054 among the living members it keeps, the best level a
/// maximum of their property 15 (`Attributes[15]`, truncated: 0x00632008-0x0063203E); the row of survival.gda is that
/// rank, and row 1 with no rank where a member has Sense Darkspawn (0x00632128-0x00632141). Thresholds and range
/// are the tables' (`bestLevel + DetectLevel`, 0x006321E2; `Range * PrimaryRange / 100`, 0x0063222C); where neither this call's
/// tables nor an earlier call's gave the rows, nothing is tracked.
pub fn refresh_survival(world: &mut World, data: &dyn Data) {
    let (mut rank, mut max_level, mut darkspawn) = (0, 0, false);
    for m in membership::members(world) {
        if world.creature_dead(m) {
            continue;
        }
        let Some(o) = world.abilities(m) else { continue };
        if let Some(r) = (1..=4).rev().find(|r| o.holds(SURVIVAL_ABILITY + r)) {
            rank = rank.max(r);
        }
        max_level = max_level.max(world.property(m, 15, crate::world::properties::TOTAL) as i32);
        darkspawn |= o.holds(SENSE_DARKSPAWN);
    }
    // The tables are static: the rows are read where the tables give them and kept for a later call whose tables
    // give none (the party's own joins from the host, a screen's, made with no tables installed).
    let row = |r: i32| {
        Some((
            data.m2da_int(TABLE_SURVIVAL, "Range", r, "")?,
            data.m2da_int(TABLE_SURVIVAL, "DetectLevel", r, "")?,
            data.m2da_int(TABLE_SURVIVAL, "Stealth", r, "").unwrap_or(0) != 0,
        ))
    };
    let primary = data.m2da_float(TABLE_RANGES, "PrimaryRange", SURVIVAL_MAX_RANGE_ROW, "");
    if let (Some(primary), Some(a), Some(b), Some(c), Some(e)) = (primary, row(1), row(2), row(3), row(4)) {
        world.tracking_mut().tables = Some(SurvivalTables {
            rows: [a, b, c, e],
            primary,
        });
    }
    // Without a rank the tracked set is emptied (0x00632097 on: `std::set::clear` of party +0x418).
    if rank < 1 {
        world.tracking_mut().tracked.clear();
    }
    let row = rank.max(i32::from(darkspawn));
    let at = world
        .tracking()
        .tables
        .filter(|_| row > 0)
        .map(|t| (t.rows[row as usize - 1], t.primary));
    world.tracking_mut().survival = Survival {
        rank,
        detect: match at {
            Some(((_, detect, _), _)) if rank > 0 => detect.saturating_add(max_level),
            _ => -1,
        },
        // In double, rounded to a float once at the store: `range = (double)skillRange * scale`, then
        // `(float)(range / 100.0)` (0x0063222C).
        range: at.map_or(0.0, |((percent, ..), primary)| {
            (f64::from(percent) * f64::from(primary) / 100.0) as f32
        }),
        darkspawn,
        appear_every_update: rank > 0 && at.is_some_and(|((.., stealth), _)| stealth),
    };
}

/// survival.gda's rows 1 to 4 (`Range`, `DetectLevel`, `Stealth`) and ranges.gda's row 16 `PrimaryRange`, as
/// [`refresh_survival`] read them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurvivalTables {
    rows: [(i32, i32, bool); 4],
    primary: f32,
}

/// The party's tracking as the world keeps it (`CCParty` +0x414..+0x430): what [`refresh_survival`] last stored, the
/// tables it read, and the creatures tracked that the leader does not perceive. One resource of the Bevy world under
/// [`World`], the tracking's concern of what `WorldState` held (#532, the objects' plan, section 3). The rules reach it
/// through [`World::tracking`] and [`World::tracking_mut`], a host through `Res<Tracking>`; a new party starts its
/// tracking and its tracked creatures afresh (`CreateParty` 0x0069D200), a world moved in or a module unloaded brings
/// its own.
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::resource::Resource)]
pub struct Tracking {
    /// The party's tracking as `0x00631F30` last stored it (party +0x414..0x430).
    pub survival: Survival,
    /// survival.gda's rows, kept by the first refresh that had the tables.
    pub tables: Option<SurvivalTables>,
    /// The creatures the party's tracking holds that its leader does not perceive (the set at party +0x418, which
    /// `0x006B8540` clears and fills, and `0x00631F30` clears without Survival).
    pub tracked: Vec<u32>,
}

impl World {
    /// The party's tracking ([`Tracking`]).
    pub fn tracking(&self) -> &Tracking {
        self.ecs().resource::<Tracking>()
    }

    /// [`World::tracking`], to change it.
    pub fn tracking_mut(&mut self) -> &mut Tracking {
        self.ecs_mut().resource_mut::<Tracking>().into_inner()
    }
}

#[cfg(test)]
// Contracts of the explore mode's marking of the aimed area, through core's public API (the exe's address in each name).
mod mark_aimed_area_tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::area::creature_tree::creatures_near;
    use crate::world::area::creature_tree::rebuild_creature_trees;
    use crate::world::rooms::RoomMask;
    use crate::world::state::object::ObjectType;

    /// GameModeExplore::MarkAimedArea 0x00710B90 (0x00710E09): the creatures of the second pass come only from the area's room query
    /// about the aim's centre, a sphere of radius + 5 in three dimensions, inclusive: a creature beyond it, or one in no room, is
    /// not met, and with no tree built nothing is.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_meets_only_the_creatures_the_room_query_returns() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let near = w.add(ObjectType::Creature, "near", "near", area, Vec3::new(3.0, 0.0, 0.0));
        // The aiming creature is the controlled one: its area's tree is the one World_Update rebuilds (0x00686C31).
        w.party_state_mut().selection.put(&[near]);
        let high = w.add(ObjectType::Creature, "high", "high", area, Vec3::new(0.0, 0.0, 9.0));
        let homeless = w.add(
            ObjectType::Creature,
            "homeless",
            "homeless",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert!(
            creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 6.0).is_empty(),
            "no tree built"
        );
        rebuild_creature_trees(&mut w, &|_, _, id| id != homeless, &|_, _| RoomMask::ALL);
        let met = creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 6.0);
        assert!(met.contains(&near));
        assert!(!met.contains(&high), "the distance is the sphere's, not the ground's");
        assert!(!met.contains(&homeless), "a creature in no room is not in the tree");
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
