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
//! everything with no event ([`Functions::clear_perception_list`]); so does the scripts' ClearPerceptionList. Neither
//! event is raised where either creature is a non-combatant (combatant type 1) and the other is no active party member.
//!
//! The area's creature tree the newcomers come out of, and the party's tracking they consult, are kept in this file too
//! (the sections at its end): the tree is rebuilt once a frame before the creatures' updates, the tracking where the party
//! changes.
//!
//! In the exe: `CCCreature::UpdatePerception` 0x006B89B0 (1 to 5), `IsStillPerceived` 0x006A8D60 (3),
//! `FindPerceptionNewcomers` 0x006B8540 (4), `AddPerceived` 0x006B3240, `SendPerceptionAppear` 0x006AFCF0,
//! `ResetStealthCheckCountdown` 0x006A3690, `ForScript_ClearPerceptionList` 0x006B8D20, `TriggerPerception` 0x006B32A0,
//! `OnGroupChanged` 0x006B8250 and `QueuePerceivedOfGroup` 0x006B8470 (the pending list); DAOLib dev/COMBAT.md,
//! "Perception".

use std::collections::BTreeSet;

use crate::game::combat::hostile_to;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};
use crate::world::World;
use crate::world::rooms::RoomMask;
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_PERCEPTION_APPEAR` and `_DISAPPEAR`.
pub const APPEAR: i32 = 25;
pub const DISAPPEAR: i32 = 26;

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

impl Functions<'_> {
    /// `ForScript_ClearPerceptionList` (0x006B8D20): a creature's perception forgotten, with no event; by a death
    /// (`OnHealthChanged` 0x006BC516) and by the scripts' ClearPerceptionList.
    pub(crate) fn clear_perception_list(&mut self, o: u32) {
        if let Some(x) = self.world.get_mut(o) {
            x.creature.perception.forget_all();
        }
    }

    /// Whether a creature perceives a hostile (`IsPerceivingHostiles` 0x006AC230): each one it perceives asked
    /// `IsObjectHostile`, with no test of death or activity, so one that died counts until its perception drops it.
    pub(crate) fn perceives_hostiles(&self, o: u32) -> bool {
        self.creature_data(o)
            .is_some_and(|c| c.perception.perceived().any(|p| hostile_to(self.world, o, p)))
    }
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
    let frame_ms = ((world.now - world.perceive_clock).clamp(0.0, 1.0) * 1000.0) as f32;
    world.perceive_clock = world.now;
    rebuild_creature_trees(world, view, rooms);
    if !world.game_mode_controller.mode().perceives() {
        return None;
    }
    let tracking = survival(world);
    let mut candidates: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .is_some_and(|o| o.kind == ObjectType::Creature && o.active && !world.creature_dead(id))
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
pub fn perceive_one(
    world: &mut World,
    frame: &PerceptionFrame,
    id: u32,
    data: Option<&dyn crate::world::game::Data>,
    senses: Senses<'_>,
) {
    if frame.candidates.binary_search(&id).is_err() {
        return;
    }
    let trees = std::mem::take(&mut world.creature_trees);
    update_perception(world, id, frame, &trees, data, senses);
    world.creature_trees = trees;
}

/// `CCCreature::UpdatePerception` (0x006B89B0) for one perceiver. Nothing for a dead creature (slot 0x1D0, 0x006B89F4), one
/// in no area (0x00695180 null) or one in no room (+0x41C null, 0x006B8A11): all three jump to the end (0x006B8D08), so its
/// set stays as it is.
fn update_perception(
    world: &mut World,
    perceiver: u32,
    frame: &PerceptionFrame,
    trees: &CreatureTrees,
    data: Option<&dyn crate::world::game::Data>,
    senses: Senses<'_>,
) {
    if world.creature_dead(perceiver) || world.area(perceiver).is_none() || !(senses.view)(world, perceiver, perceiver)
    {
        return;
    }
    // The countdown is lowered by the update's `ObjectTimer` milliseconds (`[+0x2B8]+8`), all the time since the
    // perceiver's last update.
    let ms = world.update_ms(perceiver, frame.frame_ms);
    let Some(due) = world.get_mut(perceiver).map(|p| p.creature.perception.count_down(ms)) else {
        return;
    };
    announce_hostility_changes(world, perceiver);
    let lost_to_stealth = let_go_of_lost(world, perceiver, data, senses.view);
    let met_stealth = find_newcomers(world, perceiver, frame, trees, data, senses, due);
    if !(lost_to_stealth || met_stealth)
        && let Some(p) = world.get_mut(perceiver)
    {
        p.creature.perception.disarm();
    }
}

/// Step 2: each id on the pending list that is still a creature (`GetCreatureById` at 0x006B8AAF) is announced again in the
/// list's order, `SendPerceptionAppear(other, 1, 0)` (0x006B8AB8): APPEAR with int 2 = 1, its hostility as it is now. One
/// lost in this same update gets its APPEAR and then its DISAPPEAR. A reaction override (SetReactionOverride, ResetReaction)
/// puts nothing on the list, so it is announced by no event.
fn announce_hostility_changes(world: &mut World, perceiver: u32) {
    let pending = world
        .get_mut(perceiver)
        .map(|p| p.creature.perception.take_pending())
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
fn let_go_of_lost(
    world: &mut World,
    perceiver: u32,
    data: Option<&dyn crate::world::game::Data>,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> bool {
    let Some(me) = world.get(perceiver) else { return false };
    let lost: Vec<(u32, Lost)> = me
        .creature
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
        if !suppressed && !crate::scripting::events::gated(world, perceiver, DISAPPEAR) {
            let hostile = exists && hostile_to(world, perceiver, o);
            send(world, DISAPPEAR, perceiver, o, vec![hostile.into()]);
        }
        if why == Lost::Stealth {
            stealth = true;
            arm_stealth_check(world, data, perceiver, o, true);
        }
        if crate::game::party::selection::controlled(world) == perceiver
            && let Some(x) = world.get_mut(o)
        {
            x.creature.seen_by_party = false;
        }
        crate::game::combat::melee_ring::clear_body(world, perceiver, o);
        if let Some(p) = world.get_mut(perceiver) {
            p.creature.perception.remove(o);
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
    trees: &CreatureTrees,
    data: Option<&dyn crate::world::game::Data>,
    senses: Senses<'_>,
    due: bool,
) -> bool {
    let Some(me) = world.get(perceiver) else { return false };
    let (area, at) = (me.area, me.position);
    let range = own_range(world, perceiver);
    let party = &frame.tracking;
    let leader = perceiver == crate::game::party::membership::leader(world) && party.range > 0.0;
    let query_range = if leader { party.range } else { range };
    if leader {
        world.tracked.clear();
    }
    let met = trees.query(area, (senses.rooms)(world, perceiver), at, query_range);
    let mut stealth = false;
    for o in met.into_iter().filter(|o| frame.candidates.binary_search(o).is_ok()) {
        if o == perceiver || world.get(perceiver).is_some_and(|p| p.creature.perception.perceives(o)) {
            continue;
        }
        let Some(x) = world.get(o) else { continue };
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
        } else if !world.tracked.contains(&o) {
            world.tracked.push(o);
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
    let (Some(p), Some(x)) = (world.get(perceiver), world.get(other)) else {
        return Err(Lost::Out);
    };
    if world.get(p.area).is_none()
        || !view(world, perceiver, perceiver)
        || x.kind != ObjectType::Creature
        || p.area != x.area
        || !view(world, perceiver, other)
        || world.creature_dead(perceiver)
        || !x.active
        || world.creature_dead(other)
    {
        return Err(Lost::Out);
    }
    let measure = match keep {
        Keep::WithinKeepRange => KEEP_RANGE,
        Keep::WithinOwnRangeInSight => own_range(world, perceiver),
    };
    if distance_2d(p.position, x.position) >= measure {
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
    match world.get(id).map_or(0.0, |o| o.creature.perception.range()) {
        r if r > 0.0 => r,
        _ if id == world.hero() => HERO_RANGE,
        _ => DEFAULT_RANGE,
    }
}

/// A creature's stealth mode (+0x7F0) set.
fn stealthed(world: &World, id: u32) -> bool {
    world
        .get(id)
        .is_some_and(|o| o.state.get("stealth").copied().unwrap_or(0) != 0)
}

/// Whether the events about `other` are kept from `perceiver` (`SendPerceptionAppear` 0x006AFD1F, the lost walk
/// 0x006B8B4F): `other` is no active party member and either is a non-combatant (the template's `Combatant`, +0xBD4, 1).
fn non_combatant_outside_party(world: &World, perceiver: u32, other: u32) -> bool {
    let combatant = |id: u32| {
        world
            .get(id)
            .and_then(|x| x.state.get("combatant").copied())
            .unwrap_or(0)
    };
    !crate::game::party::membership::is_active_party_member(world, other)
        && (combatant(perceiver) == 1 || combatant(other) == 1)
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
fn arm_stealth_check(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    perceiver: u32,
    other: u32,
    force: bool,
) {
    let counting = world.get(perceiver).is_some_and(|o| o.creature.perception.counting());
    if !force && counting {
        return;
    }
    if crate::game::party::membership::in_party(world, perceiver)
        != crate::game::party::membership::in_party(world, other)
        && let Some(o) = world.get_mut(perceiver)
    {
        let ms = crate::global_float(data, STEALTH_CHECK_INTERVAL_ROW, GLOBAL_VALUE_COLUMN, 0.0) as i32;
        o.creature.perception.arm(ms as f32);
    }
}

/// Queues a perception event to `perceiver` about `other`, at once (`AIMaster::AddEventDeltaTime` 0x0064ACE0 with no delay,
/// the perceiver its creator and its addressee: 0x006B8BEA for DISAPPEAR, 0x006AFE21 for APPEAR). Its target field and
/// object 0 are `other`. A queued event, which waits for the next drain (`AIMaster::Update` 0x0064AF00) as any other.
fn send(world: &mut World, kind: i32, perceiver: u32, other: u32, ints: Vec<i32>) {
    let mut event = EventData::new(kind);
    event.creator = perceiver;
    event.target = other;
    event.objects = vec![other];
    event.ints = ints;
    let at = world.now;
    world.queue_delayed_to(
        perceiver,
        Queued {
            at,
            event,
            script: None,
        },
    );
}

/// `CCCreature::SendPerceptionAppear` (0x006AFCF0): APPEAR raised unless the perceiver switched type 25 off or the two are
/// kept apart ([`non_combatant_outside_party`]). Its ints: the perceiver's `IsHostileTo(other)` (0x006AFDAE) and the other's
/// stealth mode (+0x7F0), read as it is sent, then the caller's two: whether its hostility changed, and the party's
/// Survival-4 announcement.
fn send_perception_appear(world: &mut World, perceiver: u32, other: u32, hostility_changed: bool, every_update: bool) {
    if non_combatant_outside_party(world, perceiver, other) || crate::scripting::events::gated(world, perceiver, APPEAR)
    {
        return;
    }
    let ints = vec![
        hostile_to(world, perceiver, other).into(),
        stealthed(world, other).into(),
        hostility_changed.into(),
        every_update.into(),
    ];
    send(world, APPEAR, perceiver, other, ints);
}

/// `other` taken into `perceiver`'s set and APPEAR raised (`CCCreature::AddPerceived` 0x006B3240): the set changes before
/// the event is queued, so its handler finds it there. Nothing for one already perceived.
pub(crate) fn appear(world: &mut World, perceiver: u32, other: u32) {
    if world
        .get(perceiver)
        .is_none_or(|o| o.creature.perception.perceives(other))
    {
        return;
    }
    add_perceived(world, perceiver, other, false);
}

/// `CCCreature::AddPerceived` (0x006B3240) with its skip flag: `other` taken into the set unless `skip_insert`
/// (0x006B324D), APPEAR raised either way (`SendPerceptionAppear(other, 0, 0)`), then, for a perceiver in the active party
/// (0x006B328B), `other` marked seen by the party (+0xB80 = 1, 0x006B3291) whether or not it was taken in.
fn add_perceived(world: &mut World, perceiver: u32, other: u32, skip_insert: bool) {
    if !skip_insert && let Some(o) = world.get_mut(perceiver) {
        o.creature.perception.insert(other);
    }
    send_perception_appear(world, perceiver, other, false, false);
    if crate::game::party::membership::is_active_party_member(world, perceiver)
        && let Some(o) = world.get_mut(other)
    {
        o.creature.seen_by_party = true;
    }
}

/// `TriggerPerception`'s add (`0x006B32A0` to `AddPerceived` 0x006B3240): APPEAR always raised, but `other` taken into the
/// set only where it is no stealthed hostile (`IsStealthedHostileTo` 0x006A44D0). Nothing for one already perceived
/// (`0x006B32A0` answers 0 then).
pub(crate) fn trigger_perception(world: &mut World, perceiver: u32, other: u32) {
    if !(stealthed(world, other) && hostile_to(world, perceiver, other)) {
        return appear(world, perceiver, other);
    }
    if world
        .get(perceiver)
        .is_none_or(|o| o.creature.perception.perceives(other))
    {
        return;
    }
    add_perceived(world, perceiver, other, true);
}

/// An object's group (`GetGroupId`): -1 where none is given (`CCObject` constructor 0x00699670, +0x3C0).
pub(crate) fn group(world: &World, id: u32) -> i32 {
    world.get(id).and_then(|o| o.state.get("group")).copied().unwrap_or(-1)
}

/// `other` put on `perceiver`'s pending list ([`Perception::announce_again`]).
fn put_pending(world: &mut World, perceiver: u32, other: u32) {
    if let Some(p) = world.get_mut(perceiver) {
        p.creature.perception.announce_again(other);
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
        .get(crate::game::party::selection::controlled(world))
        .map(|o| o.area)
        .filter(|&area| world.get(area).is_some_and(|o| o.kind == ObjectType::Area));
    let Some(area) = area else { return };
    for id in world.ids() {
        if !world
            .get(id)
            .is_some_and(|o| o.kind == ObjectType::Creature && o.area == area)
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
    let Some(me) = world.get(creature) else { return };
    let queued: Vec<u32> = me
        .creature
        .perception
        .perceived()
        .filter(|&p| world.get(p).is_some_and(|o| o.kind == ObjectType::Creature) && group(world, p) == of)
        .collect();
    for p in queued {
        put_pending(world, creature, p);
    }
    if of == crate::game::party::membership::PARTY_GROUP {
        let hostile = crate::game::combat::hostile_to_group(world, of, creature);
        if let Some(o) = world.get_mut(creature) {
            o.state.insert(IS_HOSTILE, i32::from(hostile));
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
    if let Some(o) = world.get_mut(creature) {
        o.state.insert(IS_HOSTILE, i32::from(hostile));
    }
}

/// The state key of the creature's cached IsHostile.
pub(crate) const IS_HOSTILE: &str = "is_hostile";

/// A creature's group changed from `old` (`CCCreature::OnGroupChanged` 0x006B8250, by the groups' matrix alone, overrides
/// not consulted): it puts on its pending list each creature it perceives (still a creature, 0x006B82E1; ascending id)
/// whose group's hostility to `old` and to the new group differ, and each creature of its area (none for one in no area,
/// 0x006B8352) that perceives it and whose group's hostility differs puts it on its own.
pub(crate) fn group_changed(world: &mut World, creature: u32, old: i32) {
    cache_hostility(world, creature);
    let Some(me) = world.get(creature) else { return };
    let (area, new) = (me.area, group(world, creature));
    let differs = |g: i32| world.hostile(g, old) != world.hostile(g, new);
    let mine: Vec<u32> = me
        .creature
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
                && world.get(id).is_some_and(|o| {
                    o.kind == ObjectType::Creature
                        && o.area == area
                        && o.creature.perception.perceives(creature)
                        && differs(group(world, id))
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
pub fn blocks_sight(world: &World, data: &dyn crate::world::game::Data, door: u32) -> bool {
    let Some(o) = world.get(door) else { return false };
    let state = o.placeable.as_ref().map_or(0, |p| p.state());
    o.active && data.placeable_state(o.appearance, state).is_some_and(|r| r[6] != 0)
}

/// Whether the party's tracking holds `o` (the newcomers' loop of `0x006B8540`, 0x006B87A2-0x006B8820): a Trackable
/// creature (+0xB94, default 1) whose level as the interface last showed it (`Attributes[15]`, the Total at +0x78 of the
/// creature's element 15, truncated: 0x006B87DD) is at most the party's threshold (+0x428, 0x006B87EE), or, still
/// Trackable, a darkspawn (race 7, 0x006B8805) with Sense Darkspawn (flag 0x20, 0x006B880F). The level is that of every
/// creature, not a party member's alone: `AIUpdate` (0x006BD4D0) refreshes the interface's copy of every combatant
/// creature it updates ([`crate::game::creature_update::client_update`]), and one it never updated shows 0.
fn tracked(world: &World, s: &Survival, o: u32) -> bool {
    let Some(x) = world.get(o) else { return false };
    let trackable = x.state.get("can_be_tracked").copied().unwrap_or(1) != 0;
    let level = x.creature.shown_level as i32;
    trackable && (level <= s.detect || (s.darkspawn && x.state.get("race").copied().unwrap_or(0) == RACE_DARKSPAWN))
}

/// [`perceive_with`] with every newcomer taken as in view of the perceiver's room: `sight` answers whether the first
/// creature sees the second, asked only of hostile newcomers.
#[cfg(test)]
pub(crate) fn perceive(world: &mut World, sight: &dyn Fn(&World, u32, u32) -> bool) {
    perceive_with(world, &|_, _, _| true, sight);
}

/// Every creature's perception in turn (the pass's order so far, then the rest by id), every room seeing every room for
/// the creature trees: what a test of perception runs in place of the whole world update.
#[cfg(test)]
pub(crate) fn perceive_with(
    world: &mut World,
    view: &dyn Fn(&World, u32, u32) -> bool,
    sight: &dyn Fn(&World, u32, u32) -> bool,
) {
    let rooms = |_: &World, _: u32| RoomMask::ALL;
    let Some(frame) = begin_perception(world, view, &rooms) else {
        return;
    };
    let senses = Senses {
        view,
        rooms: &rooms,
        sight,
    };
    for id in world.update_order() {
        if crate::frame::turn_of(world, id).is_some_and(|t| t.combatant_block) {
            perceive_one(world, &frame, id, Some(&test_globals()), senses);
        }
    }
}

/// Fixture: the stealth countdown's interval a test of the loop arms with, in milliseconds.
#[cfg(test)]
pub(crate) const TEST_STEALTH_INTERVAL_MS: f32 = 6000.0;

/// Fixture: a global table holding only STEALTH_CHECK_INTERVAL_MS's Value, [`TEST_STEALTH_INTERVAL_MS`].
#[cfg(test)]
pub(crate) fn test_globals() -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().float_hashed(
        crate::TABLE_GLOBAL,
        GLOBAL_VALUE_COLUMN,
        STEALTH_CHECK_INTERVAL_ROW,
        TEST_STEALTH_INTERVAL_MS,
    )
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
    /// The leader's perception range in metres (+0x42C: `Range` * PrimaryRange / 100); 0 for none.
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
    world.survival
}

/// `0x00631F30`: the party's tracking worked out again from its active members and stored (`World::survival`). The
/// best rank is the highest of abilities 100051 to 100054 among the living members it keeps, the best level a
/// maximum of their property 15 (`Attributes[15]`, truncated: 0x00632008-0x0063203E); the row of survival.gda is that
/// rank, and row 1 with no rank where a member has Sense Darkspawn (0x00632128-0x00632141). Thresholds and range
/// are the tables' (`bestLevel + DetectLevel`, 0x006321E2; `Range * PrimaryRange / 100`, 0x0063222C); with no tables
/// at hand nothing is tracked.
pub fn refresh_survival(world: &mut World, data: Option<&dyn crate::world::game::Data>) {
    let (mut rank, mut max_level, mut darkspawn) = (0, 0, false);
    for m in crate::game::party::membership::members(world) {
        if world.creature_dead(m) {
            continue;
        }
        let Some(o) = world.get(m) else { continue };
        if let Some(r) = (1..=4).rev().find(|r| o.abilities.holds(SURVIVAL_ABILITY + r)) {
            rank = rank.max(r);
        }
        max_level =
            max_level.max(crate::world::properties::property(world, m, 15, crate::world::properties::TOTAL) as i32);
        darkspawn |= o.abilities.holds(SENSE_DARKSPAWN);
    }
    // The tables are static: the rows are read where the host has them and kept for the callers that have none
    // (the party's own joins from the host, a screen's).
    if let Some(d) = data {
        let row = |r: i32| {
            Some((
                d.m2da_int(TABLE_SURVIVAL, "Range", r, "")?,
                d.m2da_int(TABLE_SURVIVAL, "DetectLevel", r, "")?,
                d.m2da_int(TABLE_SURVIVAL, "Stealth", r, "").unwrap_or(0) != 0,
            ))
        };
        let primary = d.m2da_float(TABLE_RANGES, "PrimaryRange", SURVIVAL_MAX_RANGE_ROW, "");
        if let (Some(primary), Some(a), Some(b), Some(c), Some(e)) = (primary, row(1), row(2), row(3), row(4)) {
            world.survival_tables = Some(SurvivalTables {
                rows: [a, b, c, e],
                primary,
            });
        }
    }
    // Without a rank the tracked set is emptied (0x00632097 on: `std::set::clear` of party +0x418).
    if rank < 1 {
        world.tracked.clear();
    }
    let row = rank.max(i32::from(darkspawn));
    let at = world
        .survival_tables
        .filter(|_| row > 0)
        .map(|t| (t.rows[row as usize - 1], t.primary));
    world.survival = Survival {
        rank,
        detect: match at {
            Some(((_, detect, _), _)) if rank > 0 => detect.saturating_add(max_level),
            _ => -1,
        },
        range: at.map_or(0.0, |((percent, ..), primary)| percent as f32 * primary / 100.0),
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

impl crate::scripting::commands::Functions<'_> {
    /// [`refresh_survival`] with the functions' tables.
    pub fn refresh_survival(&mut self) {
        let data = self.data;
        refresh_survival(self.world, data);
    }
}

// The area's creature tree: the creatures of the controlled creature's area as a k-d tree, rebuilt once a frame, which
// the newcomers come out of.

/// A creature in the tree's build: its id, its place and whether the walk may take it.
type Member = (u32, Vec3, bool);

/// `KDCreatureList::PartitionAt` 0x0067B580: a list split at `split` on `axis`, walked in its own order while fewer than `limit`
/// have gone left: a member above the split goes right, any other left; what is left unwalked goes right as it stands.
fn partition_at(list: &[Member], axis: usize, split: f32, limit: usize) -> (Vec<Member>, Vec<Member>) {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at < list.len() && left.len() < limit {
        // `fVar1 < param_3 == (fVar1 == param_3)`: true only above the split (0x0067B5C8).
        if list[at].1.to_array()[axis] > split {
            right.push(list[at]);
        } else {
            left.push(list[at]);
        }
        at += 1;
    }
    right.extend_from_slice(&list[at..]);
    (left, right)
}

/// The area's creature tree (KDCreatureBranch / KDCreatureNode), which the newcomers come out of in its walk's order, not
/// by distance nor by id: whoever the walk meets first is announced first, and a creature's first combat round is run on
/// its first hostile APPEAR (#304: vanilla's hurlocks go for Shale, met first, though the hero is nearer and more hated).
/// The exe's nodes are linked lists in the two sort orders (`KDCreatureNode::LinkSorted` 0x0067A270 links each node to the
/// next on x or on y); the sorted vectors of [`KdTree::build`] hold the same orders. A branch keeps the rooms seen from
/// the rooms its creatures stood in when it was built ([`KdTree::get_node_masks`]), and a walk passes it by where the
/// asker's room sees none of them.
#[derive(Debug)]
enum KdTree {
    /// A creature's id, its place and whether the walk may take it: the flags the rebuild kept (dead, bit 0, and active,
    /// bit 2; the leaf is taken with bit 0 clear and bit 2 set, 0x00685B50), as they were then, not as they are now.
    Leaf(u32, Vec3, bool),
    Branch {
        axis: usize,
        split: f32,
        /// The branch's room mask (+0x18), of which `KDCreatureBranch::Set` (0x0067F960) fills the second half alone
        /// (+0x28..+0x34): the rooms either child's mask holds ([`KdTree::get_node_masks`]), as of the build.
        rooms: RoomMask,
        left: Box<KdTree>,
        right: Box<KdTree>,
    },
}

impl KdTree {
    /// The build, `CCArea::RebuildCreatureTree` 0x00686C10 → `BuildCreatureTreeNode` 0x00685D20 (area, ylist, xlist,
    /// axis), from World_Update (0x0064B010) once a call: the area's creatures in a room (+0x41C), sorted on x for the
    /// root; a branch of more than one splits its list at the middle of its extent, (last - first) * 0.5 + first
    /// (0x0067B6F0), those below the middle going left (the first always), and takes as its split the last of the left's
    /// coordinate (0x00685D20); its children split on the other axis (x, then y). The other list's partition ([`partition_at`], 0x0067B580)
    /// gives the same two sets except where members tie on the split coordinate. The sorts (0x00680C00, 0x00680CF0) are MSVC 8's
    /// `std::sort` with a strict `<` on the coordinate alone ([`crate::msvc_sort::sort`]): up to 32 members an insertion sort,
    /// so ties keep the order of the area's member vector (+0x680, appended by `CCArea::AddToMobileObjectList` 0x00682420 as an
    /// object joins), which `items` comes in ([`Object::area_joined`](crate::world::state::object::Object::area_joined)); over 32 the introsort's
    /// own order of ties (0x00686D3D).
    /// DAOLib dev/script_commands/effect_access.md, "The area's creature tree" (fa36c8d).
    /// `room` is a creature's room's mask as the build finds it ([`RoomsSeen`]), which the branches keep.
    fn build(items: Vec<Member>, axis: usize, room: &dyn Fn(u32) -> RoomMask) -> Option<KdTree> {
        // The two lists the exe keeps, each in its own sort order (0x00686C10), sorted from the member vector's order.
        let sorted = |axis: usize| {
            let mut list = items.clone();
            crate::msvc_sort::sort(&mut list, |a: &Member, b: &Member| {
                a.1.to_array()[axis] < b.1.to_array()[axis]
            }); // CALL 0x00680C00, 0x00680CF0
            list
        };
        KdTree::build_creature_tree_node(sorted(1), sorted(0), axis, room)
    }

    /// `CCArea::BuildCreatureTreeNode` 0x00685D20 (area, ylist, xlist, axis): the working list is the axis's own; one member is
    /// a leaf (0x00685D40), none no node (0x00685D4B). Otherwise it splits at the middle (`SplitAtMiddle` 0x0067B6F0: the first
    /// always goes left, then those below `(last - first) * 0.5 + first`), takes the left tail's coordinate as its split, and
    /// partitions the other axis's list at that split with the left count as its limit ([`partition_at`], 0x00685D95): that
    /// list's left set is the first nodes at or below the split in its own order, which is the working list's left set
    /// except where members tie on the split coordinate. The branch is then set (`KDCreatureBranch::Set` 0x0067F960, with
    /// its two children made): its mask takes the rooms of both children's ([`KdTree::get_node_masks`], ORed in at
    /// 0x0067F99D-0x0067F9D2).
    fn build_creature_tree_node(
        ylist: Vec<Member>,
        xlist: Vec<Member>,
        axis: usize,
        room: &dyn Fn(u32) -> RoomMask,
    ) -> Option<KdTree> {
        let work = if axis == 0 { &xlist } else { &ylist };
        match work.len() {
            0 => None,
            1 => Some(KdTree::Leaf(work[0].0, work[0].1, work[0].2)),
            _ => {
                let (first, last) = (work[0].1.to_array()[axis], work[work.len() - 1].1.to_array()[axis]);
                let middle = (last - first) * 0.5 + first;
                let n = 1 + work[1..].iter().take_while(|i| i.1.to_array()[axis] < middle).count();
                let split = work[n - 1].1.to_array()[axis];
                let (left_work, right_work) = (work[..n].to_vec(), work[n..].to_vec());
                let other = if axis == 0 { &ylist } else { &xlist };
                let (left_other, right_other) = partition_at(other, axis, split, n);
                let (left, right) = if axis == 0 {
                    ((left_other, left_work), (right_other, right_work))
                } else {
                    ((left_work, left_other), (right_work, right_other))
                };
                let left = KdTree::build_creature_tree_node(left.0, left.1, 1 - axis, room)?;
                let right = KdTree::build_creature_tree_node(right.0, right.1, 1 - axis, room)?;
                Some(KdTree::Branch {
                    axis,
                    split,
                    rooms: RoomMask(left.get_node_masks(room).0 | right.get_node_masks(room).0),
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
        }
    }

    /// `KDCreatureBranch::GetNodeMasks` (0x0067E420): the room mask of a node, as `KDCreatureBranch::Set` (0x0067F960)
    /// asks it of each child. A branch's is its own (+0x18, copied at 0x0067E445). A leaf's is its creature's room's
    /// (the room +0x41C names, its mask at +0x278, copied at 0x0067E4AA), read when it is asked, which is the build; no
    /// room at all for a creature in none (0x0067E499). `room` answers that for a creature ([`RoomsSeen`]).
    ///
    /// Of the mask's two halves the exe copies both, and Set keeps the second alone (the rooms the room sees, +0x10): the
    /// first (the room's own bit) is read by no one after the copy, so it is not carried here.
    fn get_node_masks(&self, room: &dyn Fn(u32) -> RoomMask) -> RoomMask {
        match self {
            KdTree::Branch { rooms, .. } => *rooms,
            KdTree::Leaf(id, ..) => room(*id),
        }
    }

    /// The sphere query's walk, `CCArea::SpatialQueryNode` 0x00685B50: a branch goes first to the centre's side (right
    /// when the centre is past the split, else left), then to the other only when the split is within the radius; a leaf
    /// is taken within the radius (3D, inclusive). A branch whose mask shares no room with `query`, the rooms the asker's
    /// room sees (the second halves of both, `RoomMask::IntersectsRoomMask` 0x0067A400 at 0x00685C10), is passed by with
    /// all under it (0x00685C17), before its split is looked at. A leaf's own room test (0x0067A3C0, on the creature's
    /// room as it is now) is the callers' `view`.
    fn walk(&self, query: RoomMask, centre: Vec3, radius: f32, out: &mut Vec<u32>) {
        match self {
            KdTree::Leaf(id, at, live) => {
                if *live && at.distance_squared(centre) <= radius * radius {
                    out.push(*id);
                }
            }
            KdTree::Branch {
                axis,
                split,
                rooms,
                left,
                right,
            } => {
                if rooms.0 & query.0 == 0 {
                    return;
                }
                let gap = split - centre.to_array()[*axis];
                let (near, far) = if gap < 0.0 { (right, left) } else { (left, right) };
                near.walk(query, centre, radius, out);
                if gap * gap <= radius * radius {
                    far.walk(query, centre, radius, out);
                }
            }
        }
    }
}

/// The areas' creature trees as the frame's rebuild left them (`CCArea::RebuildCreatureTree` 0x00686C10, area +0x584),
/// which the area's sphere query (0x00686F70) walks: a snapshot, so a creature that moved, died or woke since is met as it
/// was, and one made since is not met until the next rebuild.
#[derive(Debug, Default)]
pub struct CreatureTrees(std::collections::HashMap<u32, KdTree>);

/// Each area's creatures as the frame's rebuild found them, in id order: the creatures of the area's physics scene, whose
/// controllers `Controller::move` (0x10005FC0, nxcharacter.dll) walks for a mover's sweep ([`crate::ai::movement::obstacles`]), so a
/// mover's obstacles are its area's and no scan of the world. Whether each has a controller and blocks is asked live there.
#[derive(Debug, Default)]
pub struct SceneCreatures(std::collections::HashMap<u32, Vec<u32>>);

impl SceneCreatures {
    /// The area's creatures as the last rebuild found them (none before one).
    pub fn of(&self, area: u32) -> &[u32] {
        self.0.get(&area).map_or(&[], Vec::as_slice)
    }

    /// A creature made in the area since the rebuild, put in its id order.
    pub(crate) fn join(&mut self, area: u32, id: u32) {
        let list = self.0.entry(area).or_default();
        if let Err(at) = list.binary_search(&id) {
            list.insert(at, id);
        }
    }
}

/// What the host answers for a creature's room, for the creature trees: the rooms that room sees, the second half of its
/// mask (room +0x288: the room's own bit and those of its visibility list, `IRoomLayout::BuildVisibilityMasks`
/// 0x00A28FC0; every bit for a terrain chunk, 0x00A29097), as the creature stands now. No bit for a creature in no room
/// (+0x41C null). [`RoomMask::ALL`] where the host has no rooms.
pub type RoomsSeen<'a> = &'a dyn Fn(&World, u32) -> RoomMask;

/// The rebuild, from scratch, once a frame: `World_Update` (0x0064B010, at 0x0064B05F) before the creatures' updates, not
/// while paused, in whatever game mode, of the controlled creature's area alone (`GetControlledCreatureArea` gates it,
/// 0x00686C31; World_Update's own caller is 0x005D6B30): every other area keeps the tree it was last built with. The members are the creatures in a room (`view` of
/// itself, +0x41C): items and projectiles in the area's member vector are no creature (`GetCreatureById`), and the dead and
/// inactive are built in, as they shape its splits; each leaf keeps whether it is alive and active as of now. They are taken
/// in the member vector's order, the order they joined the area ([`crate::world::state::object::Object::area_joined`]), which the sorts' ties keep.
/// [`perceive_with`] does it at its head, and the host does it itself where it does not perceive (a conversation).
/// `rooms` gives each member's room's mask as it stands now, which the branches keep until the next rebuild.
pub fn rebuild_creature_trees(world: &mut World, view: &dyn Fn(&World, u32, u32) -> bool, rooms: RoomsSeen<'_>) {
    // Every creature of every area, room or none, in id order: the area's scene's creatures, whose controllers a walker's
    // move meets (crate::ai::movement::obstacles); the same pass as the tree's, once a frame.
    let mut scenes: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for id in world.ids() {
        if let Some(o) = world.get(id).filter(|o| o.kind == ObjectType::Creature) {
            scenes.entry(o.area).or_default().push(id);
        }
    }
    world.scene_creatures = SceneCreatures(scenes);
    let Some(area) = world
        .get(crate::game::party::selection::controlled(world))
        .map(|o| o.area)
    else {
        return; // no controlled creature's area: no rebuild (0x00686C31)
    };
    let mut joined: Vec<(u64, u32)> = world
        .scene_creatures
        .of(area)
        .iter()
        .filter_map(|&id| view(world, id, id).then_some((world.get(id)?.area_joined, id)))
        .collect();
    joined.sort_unstable(); // the member vector's order (+0x680)
    let items: Vec<Member> = joined
        .into_iter()
        .filter_map(|(_, id)| {
            let o = world.get(id)?;
            Some((id, o.position, o.active && !world.creature_dead(id)))
        })
        .collect();
    let tree = KdTree::build(items, 0, &|id| rooms(world, id));
    match tree {
        Some(tree) => {
            world.creature_trees.0.insert(area, tree);
        }
        None => {
            world.creature_trees.0.remove(&area);
        }
    }
}

/// The creatures of an area's tree a sphere query about `centre` meets, in the walk's order (`CCArea::SpatialQuerySphere`
/// 0x00686F70: the leaves alive and active when the tree was rebuilt), for the commands that ask the area directly
/// (`GetClusterCenter` 0x00671980). None where the area has no tree (0x00686F70 walks only a set root). `query` is the
/// mask of the room the query is made from (its first argument, a room's +0x278: [`RoomsSeen`]'s answer for it).
pub fn creatures_near(world: &World, area: u32, query: RoomMask, centre: Vec3, radius: f32) -> Vec<u32> {
    world.creature_trees.query(area, query, centre, radius)
}

impl CreatureTrees {
    /// `CCArea::SpatialQuerySphere` (0x00686F70) on an area's tree: the creatures met, in the walk's order; none where the
    /// area has no tree.
    fn query(&self, area: u32, query: RoomMask, centre: Vec3, radius: f32) -> Vec<u32> {
        let mut met = Vec::new();
        if let Some(tree) = self.0.get(&area) {
            tree.walk(query, centre, radius, &mut met);
        }
        met
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::perception::{APPEAR, DISAPPEAR, Survival};
    use crate::gui::GameMode;
    use crate::scripting::commands::names::{
        ADD_ABILITY, GET_CURRENT_EVENT, GET_EVENT_OBJECT, GET_EVENT_TYPE, GET_GROUP_HOSTILITY, INT_TO_STRING,
        IS_PARTY_PERCEIVING_HOSTILES, IS_PERCEIVING, PRINT_STRING, SET_GROUP_HOSTILITY, SET_GROUP_ID,
        SET_REACTION_OVERRIDE, TRIGGER_PERCEPTION,
    };
    use std::sync::Arc;

    use super::*;
    use crate::game::combat::tests::call;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value::{Int as I, Object as O};

    const SEE: &dyn Fn(&World, u32, u32) -> bool = &|_, _, _| true;
    const BLIND: &dyn Fn(&World, u32, u32) -> bool = &|_, _, _| false;

    /// An area, a perceiver at its origin (group 0) and a creature `at` of `group`.
    fn setup(group: i32, at: Vec3) -> (World, u32, u32, u32) {
        let mut w = World::default();
        // The hero is in the area, or nothing in it is in an AI level list (level -1: not updated).
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        // (Inactive, so that it perceives and is perceived by none: the cases are the two creatures'.)
        w.get_mut(hero).unwrap().area = area;
        w.get_mut(hero).unwrap().active = false;
        let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        w.get_mut(me).unwrap().state.insert("group", 0);
        let other = w.add(ObjectType::Creature, "o", "o", area, at);
        w.get_mut(other).unwrap().state.insert("group", group);
        (w, area, me, other)
    }

    /// A perception event is `AIMaster::AddEventDeltaTime(0, 0, perceiver, perceiver, 10, event)` (APPEAR's 0x006AFCF0 at
    /// 0x006AFE21, DISAPPEAR's call at 0x006B8BEA): a queued event, which only `AIMaster::Update` (0x0064AF00) delivers, so
    /// one raised while a cutscene holds the world waits for the hold's end.
    #[test]
    fn add_event_delta_time_0x0064ace0_queues_a_perception_event_that_waits_while_the_world_is_held() {
        let (mut w, _, me, other) = setup(1, Vec3::ZERO);
        while w.next_given().is_some() {}
        w.set_held(true);
        send(&mut w, 25, me, other, vec![1]);
        assert!(w.next_given_to().is_none(), "held: the event waits");
        w.set_held(false);
        assert_eq!(events(&mut w), [(me, 25, other, vec![1])]);
    }

    /// The events due, each as (to, kind, object 0, ints); each one's target field the other.
    fn events(w: &mut World) -> Vec<(u32, i32, u32, Vec<i32>)> {
        std::iter::from_fn(|| w.next_given_to())
            .inspect(|(_, q)| assert_eq!(q.event.target, q.event.objects[0]))
            .map(|(to, q)| (to, q.event.kind, q.event.objects[0], q.event.ints))
            .collect()
    }

    fn perceives(w: &World, a: u32, b: u32) -> bool {
        w.get(a).unwrap().creature.perception.perceives(b)
    }

    /// Whether the party's tracking holds `b` (the set at party +0x418), which is not perceiving it.
    fn tracked_by_party(w: &World, b: u32) -> bool {
        w.tracked.contains(&b)
    }

    #[test]
    fn appear_in_range_hostile_or_not_once() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        // Each sees the other: the foe is hostile both ways.
        assert_eq!(
            events(&mut w),
            [(me, APPEAR, foe, vec![1, 0, 0, 0]), (foe, APPEAR, me, vec![1, 0, 0, 0])]
        );
        assert!(perceives(&w, me, foe));
        // No event twice.
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());

        // A friend needs no line of sight; a hostile does.
        let (mut w, _, me, friend) = setup(0, Vec3::new(5.0, 0.0, 5.0));
        perceive(&mut w, BLIND);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, friend, vec![0, 0, 0, 0]),
                (friend, APPEAR, me, vec![0, 0, 0, 0])
            ]
        );
        let (mut w, _, me, foe) = setup(1, Vec3::new(5.0, 0.0, 0.0));
        perceive(&mut w, BLIND);
        assert!(events(&mut w).is_empty());
        assert!(!perceives(&w, me, foe));
    }

    #[test]
    fn range_default_and_own() {
        // 35 m: out of the default 30 m (3D), in a range of 40.
        let (mut w, _, me, foe) = setup(1, Vec3::new(0.0, 28.0, 21.0));
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        w.get_mut(me).unwrap().creature.perception.set_range(40.0);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(me, APPEAR, foe, vec![1, 0, 0, 0])]);
        // A range of 10 m loses no one already perceived (kept to 60 m).
        w.get_mut(me).unwrap().creature.perception.set_range(10.0);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
    }

    #[test]
    fn the_hero_sees_35_m_and_only_exploring_or_fighting() {
        let (mut w, area, me, foe) = setup(1, Vec3::new(0.0, 0.0, 0.0));
        let hero = w.hero();
        w.get_mut(me).unwrap().active = false;
        w.get_mut(foe).unwrap().position = Vec3::new(33.0, 0.0, 0.0);
        w.get_mut(hero).unwrap().area = area;
        w.get_mut(hero).unwrap().active = true;
        // In a conversation: nothing.
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        w.game_mode_controller.set_mode_for_test(GameMode::Combat);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(hero, APPEAR, foe, vec![1, 0, 0, 0])]);
    }

    #[test]
    fn nothing_is_perceived_while_loading_or_in_a_cutscene_and_all_of_it_after() {
        // An area's load (mode 9) and a cutscene (5) perceive nothing (DAOLib dev/COMBAT.md: the
        // update runs only for GameModeExplore and GameModeCombat), so what the party and a hostile
        // already stand in sight of at the end of an opening cutscene (the Tower of Ishal's ogre,
        // #82) is announced when the game goes back to exploring, as the first sighting.
        let (mut w, _, me, foe) = setup(1, Vec3::new(5.0, 0.0, 0.0));
        for mode in [GameMode::Loading, GameMode::Cutscene] {
            w.game_mode_controller.set_mode_for_test(mode);
            perceive(&mut w, SEE);
            assert!(events(&mut w).is_empty());
            assert!(!perceives(&w, me, foe));
        }
        w.game_mode_controller.set_mode_for_test(GameMode::Explore);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w).len(), 2);
        assert!(perceives(&w, me, foe) && perceives(&w, foe, me));
    }

    #[test]
    fn stealthed_hostile_not_added_friend_is() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        perceive(&mut w, SEE);
        // The engine rolls nothing: the first sighting raises APPEAR with bStealthed = 1 (int 0 its hostility, 0x006B8952), the foe
        // not entering the set.
        assert_eq!(
            events(&mut w),
            [(me, APPEAR, foe, vec![1, 1, 0, 0]), (foe, APPEAR, me, vec![1, 0, 0, 0])]
        );
        assert!(!perceives(&w, me, foe));
        let (mut w, _, me, friend) = setup(0, Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(friend).unwrap().state.insert("stealth", 1);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, friend, vec![0, 1, 0, 0]),
                (friend, APPEAR, me, vec![0, 0, 0, 0])
            ]
        );
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
    }

    #[test]
    fn disappear_past_60_m_on_death_leaving_and_destroyed() {
        let (mut w, area, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        events(&mut w);
        // Out of the perception range but within 60 m on the ground: still perceived, however
        // far above (the distance is x and y alone).
        w.get_mut(foe).unwrap().position = Vec3::new(59.0, 0.0, 30.0);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        w.get_mut(foe).unwrap().position = Vec3::new(60.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [(me, DISAPPEAR, foe, vec![1]), (foe, DISAPPEAR, me, vec![1])]
        );
        assert!(!perceives(&w, me, foe));

        // Dead: lost to the living; the dead perceives nothing more.
        w.get_mut(foe).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        events(&mut w);
        w.set_dead_for_test(foe, true);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(me, DISAPPEAR, foe, vec![1])]);
        assert!(perceives(&w, foe, me));

        // Another area.
        w.set_dead_for_test(foe, false);
        w.get_mut(foe).unwrap().creature.perception.forget_all();
        perceive(&mut w, SEE);
        events(&mut w);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.get_mut(foe).unwrap().area = elsewhere;
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [(me, DISAPPEAR, foe, vec![1]), (foe, DISAPPEAR, me, vec![1])]
        );

        // Destroyed: DISAPPEAR with its id, hostile 0 (IsHostileTo of a creature gone, 0x006B8BCA).
        w.get_mut(foe).unwrap().area = area;
        perceive(&mut w, SEE);
        events(&mut w);
        w.destroy(foe);
        perceive(&mut w, SEE);
        assert_eq!(events(&mut w), [(me, DISAPPEAR, foe, vec![0])]);
        assert!(w.get(me).unwrap().creature.perception.is_empty());
    }

    /// A teleport is a move like any other to perception (#267). SetPosition (CCCreature vfunction32, 0x006B5EF0, ID
    /// 14864) moves the capsule, the room, the grid cell and the triggers (0x006B2F70), and touches neither the
    /// perceived set (+0xC18), the pending list (+0xC28) nor the countdown (+0xC38): nothing is raised by the put, and
    /// the next update's staying-perceived test (0x006A8D60, 60 m on the ground) decides. A put of 31 m keeps the
    /// hostile perceived, so the scripts' end of combat (combat_h.nss:1301, a DISAPPEAR with no hostile left in the
    /// party's sets) does not start; a put past 60 m loses it with DISAPPEAR to each side.
    #[test]
    fn a_teleport_keeps_perception_to_60_m_and_loses_it_past() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        events(&mut w);
        crate::scripting::commands::Functions::new(&mut w).put_with_snap(me, Vec3::new(-21.0, 0.0, 0.0));
        assert!(events(&mut w).is_empty() && perceives(&w, me, foe) && perceives(&w, foe, me));
        perceive(&mut w, BLIND);
        assert!(events(&mut w).is_empty() && perceives(&w, me, foe));
        crate::scripting::commands::Functions::new(&mut w).put_with_snap(me, Vec3::new(-51.0, 5.0, 0.0));
        assert!(events(&mut w).is_empty() && perceives(&w, me, foe));
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [(me, DISAPPEAR, foe, vec![1]), (foe, DISAPPEAR, me, vec![1])]
        );
        assert!(!perceives(&w, me, foe) && !perceives(&w, foe, me));
    }

    /// What the scripts' end of combat reads (combat_h.nss `Combat_HandleCreatureDisappear`, module_core.nss
    /// DELAYED_GM_CHANGE): `IsPartyPerceivingHostiles` (0x0062F9F0), the party members' lists. A hostile met at 10 m
    /// holds the party in combat while it stands at 48 m (a list is only re-tested against the fixed 60 m, 0x006A8D60).
    /// Dead, or 60 m away, it leaves the list and DISAPPEAR reaches the member (the script's trigger); after that the
    /// party perceives no hostile.
    #[test]
    fn the_party_leaves_combat_when_its_last_hostile_is_dead_or_past_60_m_and_not_before() {
        for dies in [true, false] {
            let (mut w, area, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
            let hero = w.hero();
            w.get_mut(me).unwrap().active = false;
            w.get_mut(hero).unwrap().area = area;
            w.get_mut(hero).unwrap().active = true;
            w.enter_mode(GameMode::Combat);
            let held = |w: &mut World| call(w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]) == [I(1)];
            perceive(&mut w, SEE);
            assert!(held(&mut w));
            w.get_mut(foe).unwrap().position = Vec3::new(48.0, 0.0, 0.0);
            events(&mut w);
            perceive(&mut w, SEE);
            assert!(held(&mut w) && events(&mut w).iter().all(|e| e.1 != DISAPPEAR));
            if dies {
                w.set_dead_for_test(foe, true);
            } else {
                w.get_mut(foe).unwrap().position = Vec3::new(60.5, 0.0, 0.0);
            }
            perceive(&mut w, SEE);
            assert!(
                events(&mut w)
                    .iter()
                    .any(|e| e.0 == hero && e.1 == DISAPPEAR && e.2 == foe)
            );
            assert!(!held(&mut w), "dies {dies}: the party still perceives a hostile");
        }
    }

    /// A's COMMAND_COMPLETE, run at once at its step's head in its turn (StepCommands 0x0073D320), changes A's group so that B
    /// is hostile to it (`SetGroupId` 0x0065BB00 queues A on B's pending list, +0xC28); B's perception at B's turn later in the
    /// same frame (World_Update 0x0064B010, each creature whole in turn) announces A again (APPEAR, int 2 = 1). A's own
    /// perception ran before its step's head, so A's announce of B comes a frame on.
    #[test]
    fn a_handler_run_in_an_earlier_turn_is_seen_by_a_later_perception_in_the_same_frame() {
        struct Handler(Arc<Script>);
        impl crate::scripting::events::Scripts for Handler {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == "a_handler").then(|| self.0.clone())
            }
        }
        let (mut w, _, b, a) = setup(0, Vec3::new(5.0, 0.0, 0.0));
        crate::ai::ai_level::store_ai_level(&mut w, a, 4);
        crate::ai::ai_level::store_ai_level(&mut w, b, 3);
        w.get_mut(a).unwrap().script = "a_handler".into();
        fn frame<'a>(w: &'a mut World, scripts: Option<&'a mut (dyn crate::scripting::events::Scripts + 'a)>) {
            let mut f = crate::scripting::commands::Functions::new(w);
            f.scripts = scripts;
            crate::frame::update_creatures(&mut f, 16.0, false, &crate::frame::OpenHost, &mut |_, _| {});
        }
        frame(&mut w, None);
        assert!(perceives(&w, b, a) && perceives(&w, a, b));
        // SetGroupHostility(0, 2, TRUE): nobody is in group 2 yet.
        call(&mut w, b, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
        events(&mut w);
        // A's WAIT finished at an earlier step; its handler: SetGroupId(A, 2) (470).
        w.get_mut(a)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ..Default::default()
            });
        w.start_next(a, None);
        w.complete(a, crate::game::commands::SUCCESSFUL);
        w.step += 1;
        let ops = vec![
            Op::Const(I(2)),
            Op::Const(O(a)),
            Op::Action {
                command: SET_GROUP_ID,
                args: 2,
            },
            Op::Retn,
        ];
        let handler = Handler(Arc::new(Script::assemble("a_handler", ops)));
        let installed = crate::test_support::install_scripts(&mut w, handler, None);
        frame(&mut w, Some(&mut installed.scripts()));
        assert_eq!(group(&w, a), 2, "the handler ran");
        let seen = events(&mut w);
        assert!(seen.contains(&(b, APPEAR, a, vec![1, 0, 1, 0])), "{seen:?}");
        assert!(!seen.iter().any(|e| e.0 == a && e.1 == APPEAR), "{seen:?}");
    }

    #[test]
    fn hostility_change_reannounced() {
        let (mut w, _, me, other) = setup(0, Vec3::new(5.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        events(&mut w);
        // SetGroupHostility(0, 2, TRUE) and other to group 2.
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
        call(&mut w, me, SET_GROUP_ID, &[O(other), I(2)]);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, other, vec![1, 0, 1, 0]),
                (other, APPEAR, me, vec![1, 0, 1, 0])
            ]
        );
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        // A reaction override tells no one (reaction.md: no notification, no APPEAR).
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        // Setting a hostility it already has, or a group's with itself, changes nothing.
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(2), I(2), I(1)]);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        assert_eq!(call(&mut w, me, GET_GROUP_HOSTILITY, &[I(2), I(2)]), [I(0)]);
    }

    /// A creature's hostility to a group (`IsCreatureHostileToGroup` 0x0064B9E0): never its own group's; the matrix, and a
    /// reaction override, where it has one, replaces the matrix with its value. A hostility set with a value no hostility
    /// equals (2) still refreshes the controlled area's cached IsHostile and perception (0x0064C060 tests the raw int).
    #[test]
    fn a_creature_is_hostile_to_a_group_by_its_override_or_the_matrix() {
        let (mut w, _, me, other) = setup(2, Vec3::new(5.0, 0.0, 0.0));
        assert!(
            !crate::game::combat::hostile_to_group(&w, 2, other),
            "never its own group"
        );
        assert!(!crate::game::combat::hostile_to_group(&w, 0, other));
        w.set_hostile(0, 2, true);
        assert!(crate::game::combat::hostile_to_group(&w, 0, other));
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        assert!(
            !crate::game::combat::hostile_to_group(&w, 0, other),
            "an override of 0 beats the matrix"
        );
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        w.set_hostile(0, 2, false);
        assert!(
            crate::game::combat::hostile_to_group(&w, 0, other),
            "an override of 1 beats the matrix"
        );
        // The refresh of a change rewrites the cache, the override counted.
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
        assert_eq!(w.get(other).unwrap().state.get(IS_HOSTILE), Some(&1));
    }

    /// `setup`'s two creatures (`me` of group 0, `other` of `group`) each perceiving the other, and a third of group 5 in
    /// the same area perceiving both and perceived by both.
    fn perceiving(group: i32) -> (World, u32, u32, u32, u32) {
        let (mut w, area, me, other) = setup(group, Vec3::new(5.0, 0.0, 0.0));
        let third = w.add(ObjectType::Creature, "t", "t", area, Vec3::new(0.0, 5.0, 0.0));
        w.get_mut(third).unwrap().state.insert("group", 5);
        w.get_mut(me).unwrap().creature.perception.replace([other, third]);
        w.get_mut(other).unwrap().creature.perception.replace([me, third]);
        w.get_mut(third).unwrap().creature.perception.replace([me, other]);
        (w, area, me, other, third)
    }

    fn pending(w: &World, id: u32) -> Vec<u32> {
        w.get(id).unwrap().creature.perception.pending.clone()
    }

    /// `SetGroupId` (0x006B8450) of `id` to `group`, which calls `OnGroupChanged` (0x006B8466) with the old and new groups.
    fn set_group(w: &mut World, id: u32, group: i32) {
        call(w, id, SET_GROUP_ID, &[O(id), I(group)]);
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450): a group equal to the one at +0x3C0 is no change (0x006B845C JZ):
    /// the group stands, OnGroupChanged is not called, so the cached IsHostile is not rewritten and no one is queued.
    #[test]
    fn set_group_id_0x006b8450_to_the_same_group_does_nothing() {
        let (mut w, _, me, other, third) = perceiving(1);
        w.get_mut(other).unwrap().state.insert(IS_HOSTILE, 7);
        set_group(&mut w, other, 1);
        assert_eq!(group(&w, other), 1);
        assert_eq!(w.get(other).unwrap().state.get(IS_HOSTILE), Some(&7));
        for id in [me, other, third] {
            assert!(pending(&w, id).is_empty(), "{id}");
        }
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450): a different group is stored at +0x3C0 (0x006B8460).
    #[test]
    fn set_group_id_0x006b8450_stores_a_different_group() {
        let (mut w, _, _, other, _) = perceiving(0);
        set_group(&mut w, other, 5);
        assert_eq!(group(&w, other), 5);
        set_group(&mut w, other, 1);
        assert_eq!(group(&w, other), 1);
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450) calls OnGroupChanged with the old group and the new one already stored
    /// (0x006B845E-0x006B8466): from 0 to 1, IsHostile is the party's hostility to 1, and `me` (group 0, whose hostility to
    /// 0 and to 1 differ) is queued on its list and it on `me`'s; the third (group 5, hostile to neither) on no one's.
    #[test]
    fn set_group_id_0x006b8450_calls_on_group_changed_with_the_old_group() {
        let (mut w, _, me, other, third) = perceiving(0);
        set_group(&mut w, other, 1);
        assert_eq!(w.get(other).unwrap().state.get(IS_HOSTILE), Some(&1));
        assert_eq!(pending(&w, other), [me]);
        assert_eq!(pending(&w, me), [other]);
        assert!(pending(&w, third).is_empty());
    }

    /// `CCCreature::OnGroupChanged` (0x006B8250) caches IsHostile (+0x4E8) as the party's group's hostility to the new
    /// group (0x006B827E-0x006B82A1): group 1 is hostile to the party's by the default matrix, group 0 is the party's own.
    #[test]
    fn on_group_changed_0x006b8250_caches_the_partys_hostility_to_the_new_group() {
        let (mut w, _, _, other, _) = perceiving(0);
        set_group(&mut w, other, 1);
        assert_eq!(w.get(other).unwrap().state.get(IS_HOSTILE), Some(&1));
        set_group(&mut w, other, crate::game::party::membership::PARTY_GROUP);
        assert_eq!(w.get(other).unwrap().state.get(IS_HOSTILE), Some(&0));
    }

    /// From group 0 to 1 (0x006B82F1-0x006B830D): of those it perceives, one of group 0 (not hostile to 0, hostile to 1)
    /// is queued on its own list; one of group 5 (hostile to neither) is not.
    #[test]
    fn on_group_changed_0x006b8250_queues_those_it_perceives_whose_hostility_changes() {
        let (mut w, _, me, other, _) = perceiving(0);
        set_group(&mut w, other, 1);
        assert_eq!(pending(&w, other), [me]);
    }

    /// Its own set is a `std::set` walked in ascending id (0x006B82B7, 0x006B8336): two queued go in id order, whatever the
    /// order they were perceived in.
    #[test]
    fn on_group_changed_0x006b8250_queues_its_own_in_ascending_id() {
        let (mut w, _, me, other, third) = perceiving(0);
        // Group 2, like group 0, is hostile to 1 and not to 0: both change.
        w.get_mut(third).unwrap().state.insert("group", 2);
        w.get_mut(other).unwrap().creature.perception.replace([third, me]);
        assert!(me < third, "fixture: me's id is the lower");
        set_group(&mut w, other, 1);
        assert_eq!(pending(&w, other), [me, third]);
    }

    /// An id in its set that is no creature (`GetCreatureById` null, 0x006B82E1) is not queued, though its group's
    /// hostility would change.
    #[test]
    fn on_group_changed_0x006b8250_queues_no_object_that_is_no_creature() {
        let (mut w, area, me, other, _) = perceiving(0);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(chest).unwrap().state.insert("group", 0);
        w.get_mut(other).unwrap().creature.perception.replace([me, chest]);
        set_group(&mut w, other, 1);
        assert_eq!(pending(&w, other), [me]);
    }

    /// The area's creatures that perceive it (0x006B83D5) and to whose group the change matters (0x006B83E5-0x006B8401)
    /// queue it on their own lists (0x006B841A): group 0 does; group 5 does not, though it perceives it; a creature of
    /// group 0 that does not perceive it does not.
    #[test]
    fn on_group_changed_0x006b8250_queues_it_on_those_of_its_area_that_perceive_it() {
        let (mut w, area, me, other, third) = perceiving(0);
        let blind = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(1.0, 1.0, 0.0));
        w.get_mut(blind).unwrap().state.insert("group", 0);
        set_group(&mut w, other, 1);
        assert_eq!(pending(&w, me), [other]);
        assert!(pending(&w, third).is_empty());
        assert!(pending(&w, blind).is_empty());
    }

    /// Only its own area's creatures are visited (`GetArea` slot 0xA0, 0x006B834E): one elsewhere that perceives it queues
    /// nothing; and a creature in no area (0x006B8352) is queued by no one, though it still queues its own.
    #[test]
    fn on_group_changed_0x006b8250_visits_its_own_area_alone() {
        let (mut w, _, _, other, _) = perceiving(0);
        let elsewhere = w.add(ObjectType::Area, "e", "e", w.module(), Vec3::ZERO);
        let far = w.add(ObjectType::Creature, "f", "f", elsewhere, Vec3::ZERO);
        w.get_mut(far).unwrap().state.insert("group", 0);
        w.get_mut(far).unwrap().creature.perception.replace([other]);
        set_group(&mut w, other, 1);
        assert!(pending(&w, far).is_empty());
        // Both in no area, sharing the id: the area pass is not made.
        let (mut w, _, me2, other2, _) = perceiving(0);
        for c in [me2, other2] {
            w.get_mut(c).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        }
        set_group(&mut w, other2, 1);
        assert!(pending(&w, me2).is_empty());
        assert_eq!(pending(&w, other2), [me2]);
    }

    /// The pending list is a `std::vector` filled by `push_back` with no contains check (0x006B8326, 0x006B841A): two
    /// changes before an update queue the same id twice on each side.
    #[test]
    fn on_group_changed_0x006b8250_queues_again_what_is_already_pending() {
        let (mut w, _, me, other, _) = perceiving(0);
        set_group(&mut w, other, 1);
        set_group(&mut w, other, 0);
        assert_eq!(pending(&w, other), [me, me]);
        assert_eq!(pending(&w, me), [other, other]);
    }

    /// Who is queued is the groups' matrix alone (`GetGroupHostility` 0x0064B9A0): from group 0 to 5, neither hostile to
    /// 0, nothing is queued, though a reaction override of 1 makes the two hostile.
    #[test]
    fn on_group_changed_0x006b8250_asks_the_matrix_not_the_overrides() {
        let (mut w, _, me, other, _) = perceiving(0);
        w.get_mut(me).unwrap().state.insert("reaction_override", 1);
        set_group(&mut w, other, 5);
        assert!(
            crate::game::combat::hostile_to(&w, me, other),
            "fixture: the override makes them hostile"
        );
        assert!(pending(&w, other).is_empty());
        assert!(pending(&w, me).is_empty());
    }

    /// `RefreshPerceptionForGroupChange` (0x0064B750) does nothing when no creature is controlled (JZ at 0x0064B75D).
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_nothing_without_a_controlled_creature() {
        let (mut w, _, me, other, third) = perceiving(2);
        w.party_state.selection.put(&[]);
        group_hostility_changed(&mut w, 0, 2);
        for id in [me, other, third] {
            assert!(pending(&w, id).is_empty());
        }
    }

    /// A creature of group A queues those it perceives of group B (0x0064B7DC: PUSH groupB), and no others.
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_group_a_queues_group_b() {
        let (mut w, _, me, other, _) = perceiving(2);
        group_hostility_changed(&mut w, 0, 2);
        assert_eq!(pending(&w, me), [other]);
    }

    /// A creature of group B queues those it perceives of group A (0x0064B7E3: PUSH groupA), and no others.
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_group_b_queues_group_a() {
        let (mut w, _, me, other, _) = perceiving(2);
        group_hostility_changed(&mut w, 0, 2);
        assert_eq!(pending(&w, other), [me]);
    }

    /// With groupA equal to groupB, a creature of that group queues those it perceives of its own group (the groupA test
    /// comes first, pushing groupB, 0x0064B7E0).
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_one_group_queues_its_own() {
        let (mut w, _, me, other, _) = perceiving(0);
        group_hostility_changed(&mut w, 0, 0);
        assert_eq!(pending(&w, me), [other]);
        assert_eq!(pending(&w, other), [me]);
    }

    /// A creature of neither group is not visited (JNZ at 0x0064B7E5), though it perceives both groups.
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_neither_group_queues_nothing() {
        let (mut w, _, _, _, third) = perceiving(2);
        group_hostility_changed(&mut w, 0, 2);
        assert!(pending(&w, third).is_empty());
    }

    /// Only the controlled creature's area's creatures (its list at +0x680) are visited: one of group A elsewhere, though it
    /// perceives one of group B, queues nothing.
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_other_areas_are_not_visited() {
        let (mut w, _, _, other, _) = perceiving(2);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let far = w.add(ObjectType::Creature, "f", "f", elsewhere, Vec3::ZERO);
        w.get_mut(far).unwrap().state.insert("group", 0);
        w.get_mut(far).unwrap().creature.perception.replace([other]);
        group_hostility_changed(&mut w, 0, 2);
        assert!(pending(&w, far).is_empty());
    }

    /// Each refresh queues again (`QueuePerceivedOfGroup` 0x006B8470 pushes with no contains check, 0x006B84CF): two
    /// refreshes leave the perceived one on the list twice.
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_queues_again_each_time() {
        let (mut w, _, me, other, _) = perceiving(2);
        group_hostility_changed(&mut w, 0, 2);
        group_hostility_changed(&mut w, 0, 2);
        assert_eq!(pending(&w, me), [other, other]);
    }

    /// Where the controlled creature's area id names no area (`GetAreaById` 0x005D5960 answers 0, the JZ at 0x0064B782),
    /// no creature is visited, though they share that id with it.
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_nothing_where_the_area_is_no_area() {
        let (mut w, _, me, other, third) = perceiving(2);
        let hero = w.hero();
        for id in [hero, me, other, third] {
            w.get_mut(id).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        }
        group_hostility_changed(&mut w, 0, 2);
        group_hostility_changed(&mut w, crate::game::party::membership::PARTY_GROUP, 2);
        for id in [me, other, third] {
            assert!(pending(&w, id).is_empty());
            assert_eq!(w.get(id).unwrap().state.get(IS_HOSTILE), None);
        }
    }

    /// An object of the area that is no creature is passed over (`GetCreatureById` 0x005D58C0 answers 0, the JZ at
    /// 0x0064B7D4), and the walk goes on to the creatures.
    #[test]
    fn refresh_perception_for_group_change_0x0064b750_passes_over_what_is_no_creature() {
        let (mut w, area, me, other, _) = perceiving(2);
        let thing = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(thing).unwrap().state.insert("group", 0);
        w.get_mut(thing).unwrap().creature.perception.replace([other]);
        group_hostility_changed(&mut w, 0, 2);
        assert!(pending(&w, thing).is_empty());
        assert_eq!(pending(&w, me), [other]);
    }

    /// `CCCreature::QueuePerceivedOfGroup` (0x006B8470) queues each it perceives of the group (+0x3C0, 0x006B84B0) and no
    /// other: of `me`'s two, the one of group 2 is queued, the one of group 5 is not.
    #[test]
    fn queue_perceived_of_group_0x006b8470_queues_those_of_the_group() {
        let (mut w, _, me, other, _) = perceiving(2);
        queue_perceived_of_group(&mut w, me, 2);
        assert_eq!(pending(&w, me), [other]);
    }

    /// `CCCreature::QueuePerceivedOfGroup` (0x006B8470) passes over a perceived id that is no creature (`GetCreatureById`
    /// answers 0, the JZ at 0x006B84AE), though it holds the group.
    #[test]
    fn queue_perceived_of_group_0x006b8470_passes_over_what_is_no_creature() {
        let (mut w, area, me, other, third) = perceiving(2);
        let thing = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(thing).unwrap().state.insert("group", 2);
        w.get_mut(me)
            .unwrap()
            .creature
            .perception
            .replace([thing, other, third]);
        queue_perceived_of_group(&mut w, me, 2);
        assert_eq!(pending(&w, me), [other]);
    }

    /// `CCCreature::QueuePerceivedOfGroup` (0x006B8470) walks its perceived `std::set` in ascending id (0x006B848E,
    /// 0x006B84DB): two of the group are queued in id order, whatever the order they were perceived in.
    #[test]
    fn queue_perceived_of_group_0x006b8470_queues_in_ascending_id() {
        let (mut w, area, me, other, third) = perceiving(2);
        let fourth = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(0.0, 0.0, 5.0));
        w.get_mut(fourth).unwrap().state.insert("group", 2);
        assert!(other < fourth, "fixture: other's id is the lower");
        w.get_mut(me)
            .unwrap()
            .creature
            .perception
            .replace([fourth, third, other]);
        queue_perceived_of_group(&mut w, me, 2);
        assert_eq!(pending(&w, me), [other, fourth]);
    }

    /// `CCCreature::QueuePerceivedOfGroup` (0x006B8470) pushes with `push_back` and no contains check (0x006B84CF): an id
    /// already pending is queued again.
    #[test]
    fn queue_perceived_of_group_0x006b8470_queues_one_already_pending_again() {
        let (mut w, _, me, other, _) = perceiving(2);
        w.get_mut(me).unwrap().creature.perception.pending = vec![other];
        queue_perceived_of_group(&mut w, me, 2);
        assert_eq!(pending(&w, me), [other, other]);
    }

    /// `CCCreature::QueuePerceivedOfGroup` (0x006B8470), for the party's group (party+0x1E4, 0x006B84F0), writes the cached
    /// IsHostile as `IsCreatureHostileToGroup` (0x0064B9E0) answers it, the override counted; for another group it leaves
    /// the cache as it is (JNZ 0x006B8533).
    #[test]
    fn queue_perceived_of_group_0x006b8470_caches_hostility_for_the_partys_group() {
        let (mut w, _, me, other, _) = perceiving(2);
        w.get_mut(other).unwrap().state.insert(IS_HOSTILE, 7);
        queue_perceived_of_group(&mut w, other, 5);
        assert_eq!(
            w.get(other).unwrap().state.get(IS_HOSTILE),
            Some(&7),
            "not the party's group"
        );
        w.set_hostile(crate::game::party::membership::PARTY_GROUP, 2, true);
        queue_perceived_of_group(&mut w, other, crate::game::party::membership::PARTY_GROUP);
        assert_eq!(w.get(other).unwrap().state.get(IS_HOSTILE), Some(&1), "the matrix");
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        queue_perceived_of_group(&mut w, other, crate::game::party::membership::PARTY_GROUP);
        assert_eq!(
            w.get(other).unwrap().state.get(IS_HOSTILE),
            Some(&0),
            "the override beats the matrix"
        );
    }

    #[test]
    fn group_hostility_tells_the_controlled_creatures_area_alone() {
        let (mut w, area, me, other) = setup(2, Vec3::new(5.0, 0.0, 0.0));
        // The hero, whom the player controls, stands in another area (inactive: it perceives
        // no one and no one it).
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = elsewhere;
        w.get_mut(hero).unwrap().active = false;
        perceive(&mut w, SEE);
        events(&mut w);
        // bHostile 2 is not 1: not hostile, and no change from not hostile.
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(2)]);
        assert_eq!(call(&mut w, me, GET_GROUP_HOSTILITY, &[I(0), I(2)]), [I(0)]);
        // Hostile now, but no one in the controlled creature's area is told.
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
        // In the controlled creature's area, both are told. While the hero stood elsewhere their area's tree was not rebuilt
        // (0x00686C31), so they had not met: each is a newcomer to the other (APPEAR, int 2 = 0), not a re-announce.
        w.get_mut(hero).unwrap().area = area;
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(0)]);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [
                (me, APPEAR, other, vec![0, 0, 0, 0]),
                (other, APPEAR, me, vec![0, 0, 0, 0])
            ]
        );
    }

    #[test]
    fn overrides_either_side_between_groups_alone() {
        let (mut w, _, me, other) = setup(1, Vec3::new(5.0, 0.0, 0.0));
        let hostile = |w: &World| (hostile_to(w, me, other), hostile_to(w, other, me));
        assert_eq!(hostile(&w), (true, true));
        // Either side's override, of 0, beats the matrix; both ways.
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(me), I(0)]);
        assert_eq!(hostile(&w), (false, false));
        // An override of 1 on either side makes them hostile, of 2 does not.
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert_eq!(hostile(&w), (true, true));
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(2)]);
        assert_eq!(hostile(&w), (false, false));
        // Within one group the matrix (never hostile) whatever the overrides.
        call(&mut w, me, SET_GROUP_ID, &[O(other), I(0)]);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert_eq!(hostile(&w), (false, false));
        // A placeable is hostile to no one.
        let door = w.add(ObjectType::Placeable, "d", "d", w.module(), Vec3::ZERO);
        w.get_mut(door).unwrap().state.insert("group", 1);
        assert!(!hostile_to(&w, me, door));
    }

    #[test]
    fn trigger_perception_announces() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(40.0, 0.0, 0.0));
        // Out of the 20 m range, within TriggerPerception's 60.
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
        assert_eq!(events(&mut w), [(me, APPEAR, foe, vec![1, 0, 0, 0])]);
        // Already in the set: 0x006B32A0 answers 0 (0x008704D0), with no event.
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        assert!(events(&mut w).is_empty());
        // Kept to 60 m by the update.
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty());
    }

    /// #240: a dead perceiver perceives nothing through TriggerPerception (`CCCreature::CanPerceive` 0x006A2BB0 asks
    /// the perceiver's slot 0x1D0, 0x006A2C14-0x006A2C23): a corpse struck (rules_core's ATTACKED handler triggers
    /// both ways) takes no attacker into its list and gets no APPEAR; nor is the corpse taken into the attacker's,
    /// the other having to be alive too.
    #[test]
    fn trigger_perception_refuses_a_dead_perceiver() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.set_dead_for_test(me, true);
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        assert_eq!(call(&mut w, foe, TRIGGER_PERCEPTION, &[O(foe), O(me)]), [I(0)]);
        assert!(events(&mut w).is_empty());
        assert!(!perceives(&w, me, foe) && !perceives(&w, foe, me));
        // Alive again: perceived.
        w.set_dead_for_test(me, false);
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
        assert!(perceives(&w, me, foe));
    }

    /// `CCCreature::CanPerceive` (0x006A2BB0) answers 0 at once for a perceiver in no area (0x006A2BB9): two creatures
    /// both outside any area, though their area ids agree, do not perceive each other.
    #[test]
    fn trigger_perception_refuses_a_perceiver_in_no_area() {
        let (mut w, area, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        for o in [me, foe] {
            w.get_mut(o).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        }
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        assert!(!perceives(&w, me, foe));
        assert!(events(&mut w).is_empty());
        // An area id that names an object which is no area is no area either (`CCObject::Area` 0x00695180, the
        // handler's call at 0x0065A80C: such an object's slot 8 answers 0).
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [me, foe] {
            w.get_mut(o).unwrap().area = chest;
        }
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        assert!(!perceives(&w, me, foe));
        assert!(events(&mut w).is_empty());
        for o in [me, foe] {
            w.get_mut(o).unwrap().area = area;
        }
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
    }

    /// The other must be a creature (`GetCreatureById` 0x006A2BDD) in the perceiver's own area (+0x254, 0x006A2BF2): one
    /// in another area at the same spot, or a placeable beside it, is not perceived.
    #[test]
    fn trigger_perception_takes_only_a_creature_of_the_perceiver_s_area() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.get_mut(foe).unwrap().area = elsewhere;
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        assert!(!perceives(&w, me, foe));
        let area = w.get(me).unwrap().area;
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(chest)]), [I(0)]);
        assert!(!perceives(&w, me, chest));
        w.get_mut(foe).unwrap().area = area;
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
    }

    /// The other must be active (+0x70 slot 0x6C, 0x006A2C32) and not dead (slot 0x1D0, 0x006A2C42).
    #[test]
    fn trigger_perception_refuses_an_inactive_or_dead_other() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().active = false;
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        w.get_mut(foe).unwrap().active = true;
        w.set_dead_for_test(foe, true);
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        assert!(!perceives(&w, me, foe));
        assert!(events(&mut w).is_empty());
        w.set_dead_for_test(foe, false);
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
        assert!(perceives(&w, me, foe));
    }

    /// TriggerPerception's add (0x006B3240): APPEAR is raised for a stealthed hostile, which is not put in the set.
    #[test]
    fn trigger_perception_raises_appear_but_keeps_a_stealthed_hostile_out_of_the_set() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(40.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
        assert_eq!(events(&mut w), [(me, APPEAR, foe, vec![1, 1, 0, 0])]);
        assert!(!perceives(&w, me, foe));
        // Again: not in the set, so raised again.
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
        assert_eq!(events(&mut w).len(), 1);
        // A stealthed friend is put in the set.
        let (mut w, _, me, friend) = setup(0, Vec3::new(40.0, 0.0, 0.0));
        w.get_mut(friend).unwrap().state.insert("stealth", 1);
        call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(friend)]);
        assert!(perceives(&w, me, friend));
    }

    /// `CCCreature::TriggerPerception` (0x006B32A0) answers 0 for the perceiver itself (its own id, 0x006B32B5), with no
    /// event and nothing put in its set.
    #[test]
    fn trigger_perception_0x006b32a0_refuses_the_perceiver_itself() {
        let (mut w, _, me, _) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(me)]), [I(0)]);
        assert!(events(&mut w).is_empty());
        assert!(!perceives(&w, me, me));
    }

    /// Runs TriggerPerception over `args` (the first on top) with `data` as the host's: the stack it leaves, or None
    /// where the script aborted.
    fn trigger_with<'a>(
        w: &'a mut World,
        data: Option<&'a dyn crate::world::game::Data>,
        args: &[crate::scripting::value::Value],
    ) -> Option<Vec<crate::scripting::value::Value>> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: TRIGGER_PERCEPTION,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::commands::Functions::new(w);
        f.data = data;
        machine.run(&script, &mut f).ok()?;
        Some(machine.stack().to_vec())
    }

    /// Rooms whose views answer `0`: whether the perceiver's room is found and sees the other's.
    struct Rooms(bool);

    impl crate::world::game::Data for Rooms {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn room_views(&self, _: &World, _: u32, _: u32) -> Option<bool> {
            Some(self.0)
        }
    }

    /// `ScriptCommand::TRIGGERPERCEPTION` (0x0065A7B0) pops the perceiver (0x0065A7BD), then the other (0x0065A7DC), and
    /// pushes one int: the foe given first perceives me, not I the foe.
    #[test]
    fn trigger_perception_pops_the_perceiver_then_the_other() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(foe), O(me)]), [I(1)]);
        assert!(perceives(&w, foe, me));
        assert!(!perceives(&w, me, foe));
        assert_eq!(events(&mut w), [(foe, APPEAR, me, vec![1, 0, 0, 0])]);
    }

    /// 0x0065A7B0: a failed pop of either object returns -0x27F (0x0065A7C6): the script aborts, nothing perceived.
    #[test]
    fn trigger_perception_with_no_object_to_pop_aborts() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        assert!(trigger_with(&mut w, None, &[I(5), O(foe)]).is_none());
        assert!(trigger_with(&mut w, None, &[O(me), I(5)]).is_none());
        assert!(!perceives(&w, me, foe));
        assert!(events(&mut w).is_empty());
    }

    /// 0x0065A7B0: a perceiver GetCreatureById (0x005D58C0) finds no creature for answers 0 (0x0065A7FC), no event: a
    /// placeable, no object.
    #[test]
    fn trigger_perception_of_a_perceiver_that_is_no_creature_is_0() {
        let (mut w, area, _, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(call(&mut w, foe, TRIGGER_PERCEPTION, &[O(chest), O(foe)]), [I(0)]);
        assert_eq!(
            call(
                &mut w,
                foe,
                TRIGGER_PERCEPTION,
                &[O(crate::scripting::value::OBJECT_INVALID), O(foe)]
            ),
            [I(0)]
        );
        assert!(events(&mut w).is_empty());
    }

    /// 0x0065A7B0: a perceiver whose room its area does not find (GetRoomById 0x0067B430 null, 0x0065A827), or whose
    /// room does not see the other's, answers 0 with no event; with rooms that see, 1.
    #[test]
    fn trigger_perception_needs_the_perceiver_s_room() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(
            trigger_with(&mut w, Some(&Rooms(false)), &[O(me), O(foe)]),
            Some(vec![I(0)])
        );
        assert!(!perceives(&w, me, foe));
        assert!(events(&mut w).is_empty());
        assert_eq!(
            trigger_with(&mut w, Some(&Rooms(true)), &[O(me), O(foe)]),
            Some(vec![I(1)])
        );
        assert!(perceives(&w, me, foe));
    }

    /// 0x0065A7B0 pushes the IsActivePartyMember byte (0x0065A83A) as 0x006B32A0's second argument, [ESP+0x14] there,
    /// which none of its instructions reads: CanPerceive is given [ESP+0x18], [ESP+0x1C] and [ESP+0x20] (the area, the
    /// room, the position, 0x006B32CB-0x006B32D3) and the other (ESI). An active party member perceives as any creature
    /// does, with its APPEAR and 1.
    #[test]
    fn trigger_perception_of_a_party_member_is_any_creature_s() {
        let (mut w, _, _, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        w.get_mut(hero).unwrap().position = Vec3::ZERO;
        w.get_mut(hero).unwrap().state.insert("group", 0);
        assert_eq!(call(&mut w, hero, TRIGGER_PERCEPTION, &[O(hero), O(foe)]), [I(1)]);
        assert!(perceives(&w, hero, foe));
        assert_eq!(events(&mut w), [(hero, APPEAR, foe, vec![1, 0, 0, 0])]);
    }

    /// `TriggerPerception` (0x006B32A0) asks no line of sight (`CanPerceive` 0x006A2BB0 has none): a hostile the update
    /// does not take with every ray blocked is taken by it, with its APPEAR and an answer of 1.
    #[test]
    fn trigger_perception_0x006b32a0_asks_no_sight() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, BLIND);
        assert!(
            !perceives(&w, me, foe),
            "the update's newcomer scan asks the ray of a hostile"
        );
        events(&mut w);
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
        assert!(perceives(&w, me, foe));
        assert_eq!(events(&mut w), [(me, APPEAR, foe, vec![1, 0, 0, 0])]);
    }

    /// Scripts by name, from a table.
    struct Table(std::collections::HashMap<String, Arc<Script>>);

    impl crate::scripting::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    #[test]
    fn the_list_is_updated_when_the_event_is_handled() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(me).unwrap().script = "seen".into();
        // seen: prints the event's type and IsPerceiving(OBJECT_SELF, GetEventObject(ev, 0)).
        let seen = Script::assemble(
            "seen",
            vec![
                Op::Const(I(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(I(0)),
                Op::Const(I(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
                Op::SelfObject,
                Op::Action {
                    command: IS_PERCEIVING,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("seen".to_owned(), Arc::new(seen))].into_iter().collect());
        perceive(&mut w, SEE);
        let done = crate::scripting::events::dispatch(&mut w, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(done.log, ["25", "1"]);
        w.get_mut(foe).unwrap().position = Vec3::new(70.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        let done = crate::scripting::events::dispatch(&mut w, &mut scripts, None);
        assert_eq!(done.log, ["26", "0"]);
    }

    #[test]
    fn a_newcomer_out_of_the_rooms_view_is_not_perceived_friend_or_foe() {
        // A friend (group 0) in range but in a room the perceiver's room does not see.
        let (mut w, _, me, friend) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        perceive_with(&mut w, &|_, _, _| false, SEE);
        assert!(events(&mut w).is_empty());
        assert!(!perceives(&w, me, friend));
        perceive_with(&mut w, &|_, _, _| true, BLIND);
        assert!(perceives(&w, me, friend));
    }

    /// The area tree's walk meets the creatures neither by id nor by distance: x splits at the middle of 0..10, the
    /// centre past the split goes right first, then the left's y split (ties in the member vector's order) left first.
    #[test]
    fn newcomers_are_met_in_the_area_trees_walk_order() {
        let tree = KdTree::build(
            vec![
                (1, Vec3::new(0.0, 0.0, 0.0), true),
                (2, Vec3::new(10.0, 0.0, 0.0), true),
                (3, Vec3::new(4.0, 0.0, 0.0), true),
            ],
            0,
            &|_| RoomMask::ALL,
        )
        .unwrap();
        let mut met = Vec::new();
        tree.walk(RoomMask::ALL, Vec3::new(6.0, 0.0, 0.0), 20.0, &mut met);
        assert_eq!(met, [2, 1, 3]);
        // The far side is left when its split is beyond the radius, and a leaf beyond it is not taken.
        met.clear();
        tree.walk(RoomMask::ALL, Vec3::new(9.0, 0.0, 0.0), 4.5, &mut met);
        assert_eq!(met, [2]);
    }

    /// A perceiver in no room (+0x41C null) leaves its update at once (0x006B8A11 to 0x006B8D08): those it perceives
    /// stay perceived however far they go, until it stands in a room again.
    /// `KDCreatureBranch` build, `PartitionAt` 0x0067B580 at 0x00685D95: members tied on the split axis give the other axis's
    /// list its own first nodes as the left set, so the leaf under a branch can be a different creature than the working
    /// list's own head: x all equal, so the x list is in id order (1, 2, 3) but the y list is (3, 1, 2).
    #[test]
    fn partition_at_gives_the_other_list_its_own_first_nodes_on_a_tie() {
        let items: Vec<Member> = vec![
            (1, Vec3::new(5.0, 3.0, 0.0), true),
            (2, Vec3::new(5.0, 9.0, 0.0), true),
            (3, Vec3::new(5.0, 1.0, 0.0), true),
        ];
        let tree = KdTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        // x ties: the first of the x list (1) goes left, the others right. The y list's first (3) goes left in its own list, so
        // the left child (one member) is 3 and the right child's members are 1 and 2.
        let KdTree::Branch { left, .. } = &tree else { panic!() };
        assert!(matches!(**left, KdTree::Leaf(3, _, _)));
    }

    /// The ids of a subtree's leaves, in the tree's left-to-right order, sorted for a set comparison.
    fn leaf_ids(tree: &KdTree) -> Vec<u32> {
        fn walk(tree: &KdTree, out: &mut Vec<u32>) {
            match tree {
                KdTree::Leaf(id, _, _) => out.push(*id),
                KdTree::Branch { left, right, .. } => {
                    walk(left, out);
                    walk(right, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(tree, &mut out);
        out.sort_unstable();
        out
    }

    /// A root branch's axis, split and its two children's leaf ids, for a build of members at the given x
    /// (y distinct and in id order, so the other list's partition agrees).
    fn root_split(xs: &[f32]) -> (usize, f32, Vec<u32>, Vec<u32>) {
        let items: Vec<Member> = xs
            .iter()
            .enumerate()
            .map(|(i, &x)| (i as u32 + 1, Vec3::new(x, i as f32, 0.0), true))
            .collect();
        let tree = KdTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        let KdTree::Branch {
            axis,
            split,
            left,
            right,
            ..
        } = &tree
        else {
            panic!()
        };
        (*axis, *split, leaf_ids(left), leaf_ids(right))
    }

    /// `SplitAtMiddle` 0x0067B6F0: the list's first member goes left before any comparison (0x0067B73D to 0x0067B751),
    /// so of two members the first is the left child, and the split is its coordinate.
    #[test]
    fn split_at_middle_sends_the_first_member_left() {
        let (_, split, left, right) = root_split(&[0.0, 10.0]);
        assert_eq!((left, right), (vec![1], vec![2]));
        assert_eq!(split, 0.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: after the first, members go left while strictly below (last - first) * 0.5 + first
    /// (0x0067B72D to 0x0067B747): 4, 5, 7, 12 have the middle 8, so 4, 5 and 7 go left and 7 is the split.
    #[test]
    fn split_at_middle_takes_those_below_the_middle_of_the_extent() {
        let (_, split, left, right) = root_split(&[4.0, 5.0, 7.0, 12.0]);
        assert_eq!((left, right), (vec![1, 2, 3], vec![4]));
        assert_eq!(split, 7.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: a member exactly at the middle is not below it (JP at 0x0067B76C): 0, 5, 10 have the
    /// middle 5, so the member at 5 goes right with the last.
    #[test]
    fn split_at_middle_sends_a_member_at_the_middle_right() {
        let (_, split, left, right) = root_split(&[0.0, 5.0, 10.0]);
        assert_eq!((left, right), (vec![1], vec![2, 3]));
        assert_eq!(split, 0.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: the right list is the rest of the input from where the walk stopped, its count the
    /// total less the left's (0x0067B77D to 0x0067B78B).
    #[test]
    fn split_at_middle_sends_the_rest_right() {
        let (_, _, left, right) = root_split(&[0.0, 1.0, 9.0, 10.0, 10.0]);
        assert_eq!(left, [1, 2]);
        assert_eq!(right, [3, 4, 5]);
    }

    /// `SplitAtMiddle` 0x0067B6F0: on a list that ties on its axis the middle is the first's coordinate, which no other
    /// member is below: only the first goes left.
    #[test]
    fn split_at_middle_sends_only_the_first_left_on_a_whole_tie() {
        let (_, split, left, right) = root_split(&[5.0, 5.0, 5.0, 5.0]);
        assert_eq!((left, right), (vec![1], vec![2, 3, 4]));
        assert_eq!(split, 5.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: axis 0 measures x (+0x120), any other y (+0x124) (JNZ at 0x0067B72B): a build on y
    /// splits at the middle of the y extent, whatever the x.
    #[test]
    fn split_at_middle_measures_the_given_axis() {
        let items: Vec<Member> = vec![
            (1, Vec3::new(9.0, 0.0, 0.0), true),
            (2, Vec3::new(0.0, 1.0, 0.0), true),
            (3, Vec3::new(5.0, 10.0, 0.0), true),
        ];
        let tree = KdTree::build(items, 1, &|_| RoomMask::ALL).unwrap();
        let KdTree::Branch {
            axis,
            split,
            left,
            right,
            ..
        } = &tree
        else {
            panic!()
        };
        assert_eq!(*axis, 1);
        assert_eq!(*split, 1.0);
        assert_eq!((leaf_ids(left), leaf_ids(right)), (vec![1, 2], vec![3]));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: a working list of one is its member's leaf, its place and kept flags with it
    /// (0x00685D42).
    #[test]
    fn build_creature_tree_node_makes_one_member_a_leaf() {
        let tree = KdTree::build(vec![(7, Vec3::new(1.0, 2.0, 3.0), false)], 0, &|_| RoomMask::ALL).unwrap();
        let KdTree::Leaf(id, at, live) = tree else { panic!() };
        assert_eq!((id, at, live), (7, Vec3::new(1.0, 2.0, 3.0), false));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: an empty working list is no node (JBE 0x00685E3A).
    #[test]
    fn build_creature_tree_node_makes_no_node_of_none() {
        assert!(KdTree::build(Vec::new(), 0, &|_| RoomMask::ALL).is_none());
    }

    /// `BuildCreatureTreeNode` 0x00685D20 (area, ylist, xlist, axis): the working list is the x list on axis 0, the y list
    /// otherwise (0x00685D34 to 0x00685D38).
    #[test]
    fn build_creature_tree_node_works_the_axiss_own_list() {
        let (on_y, on_x) = ((1, Vec3::new(0.0, 0.0, 0.0), true), (2, Vec3::new(1.0, 1.0, 0.0), true));
        let all = |_: u32| RoomMask::ALL;
        let x = KdTree::build_creature_tree_node(vec![on_y], vec![on_x], 0, &all).unwrap();
        assert!(matches!(x, KdTree::Leaf(2, _, _)));
        let y = KdTree::build_creature_tree_node(vec![on_y], vec![on_x], 1, &all).unwrap();
        assert!(matches!(y, KdTree::Leaf(1, _, _)));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: the split is the left tail's coordinate (0x00685D63 to 0x00685D80), not the
    /// middle: 0, 2, 10 split at 2, though the middle is 5.
    #[test]
    fn build_creature_tree_node_splits_at_the_left_tails_coordinate() {
        let (_, split, _, _) = root_split(&[0.0, 2.0, 10.0]);
        assert_eq!(split, 2.0);
    }

    /// `BuildCreatureTreeNode` 0x00685D20: the branch keeps its axis, the left set as its left child and the right set as
    /// its right (`KDCreatureBranch::Set` 0x0067F960 at 0x00685E2B).
    #[test]
    fn build_creature_tree_node_sets_the_left_set_left_and_its_axis() {
        let (axis, _, left, right) = root_split(&[0.0, 2.0, 10.0]);
        assert_eq!(axis, 0);
        assert_eq!((left, right), (vec![1, 2], vec![3]));
        let items: Vec<Member> = vec![
            (1, Vec3::new(0.0, 0.0, 0.0), true),
            (2, Vec3::new(0.0, 10.0, 0.0), true),
        ];
        let tree = KdTree::build(items, 1, &|_| RoomMask::ALL).unwrap();
        let KdTree::Branch { axis, left, right, .. } = &tree else {
            panic!()
        };
        assert_eq!(*axis, 1);
        assert_eq!((leaf_ids(left), leaf_ids(right)), (vec![1], vec![2]));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: the children of an x branch split on y, theirs on x again (PUSH 1 at
    /// 0x00685DE8 and 0x00685DFA, PUSH 0 at 0x00685D9E and 0x00685DB0).
    #[test]
    fn build_creature_tree_node_splits_the_children_on_the_other_axis() {
        let items: Vec<Member> = (0..8u32)
            .map(|i| (i + 1, Vec3::new(i as f32, (i * 5 % 8) as f32, 0.0), true))
            .collect();
        let tree = KdTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        fn axes(tree: &KdTree, want: usize) {
            if let KdTree::Branch { axis, left, right, .. } = tree {
                assert_eq!(*axis, want);
                axes(left, 1 - want);
                axes(right, 1 - want);
            }
        }
        axes(&tree, 0);
        let KdTree::Branch { left, right, .. } = &tree else {
            panic!()
        };
        assert!(matches!(**left, KdTree::Branch { axis: 1, .. }));
        assert!(matches!(**right, KdTree::Branch { axis: 1, .. }));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: a branch's mask is its children's ORed (`KDCreatureBranch::Set` 0x0067F960,
    /// 0x0067F99D to 0x0067F9D2), a leaf's its creature's room's as the build finds it.
    #[test]
    fn build_creature_tree_node_masks_a_branch_with_its_childrens_rooms() {
        let items: Vec<Member> = vec![
            (1, Vec3::new(0.0, 0.0, 0.0), true),
            (2, Vec3::new(1.0, 1.0, 0.0), true),
            (3, Vec3::new(10.0, 2.0, 0.0), true),
        ];
        let tree = KdTree::build(items, 0, &|id| RoomMask(1 << id)).unwrap();
        let KdTree::Branch { rooms, left, .. } = &tree else {
            panic!()
        };
        assert_eq!(rooms.0, 0b1110);
        let KdTree::Branch { rooms, .. } = &**left else {
            panic!()
        };
        assert_eq!(rooms.0, 0b0110);
    }

    /// `BuildCreatureTreeNode` 0x00685D20: with no two members tied on an axis, every member ends in one leaf, past the
    /// insertion sort's 32 too. (Ties can make the two lists of a child differ: see
    /// `partition_at_gives_the_other_list_its_own_first_nodes_on_a_tie`.)
    #[test]
    fn build_creature_tree_node_leaves_every_member_once() {
        let items: Vec<Member> = (0..40u32)
            .map(|i| (i, Vec3::new(((i * 13) % 40) as f32, ((i * 17) % 40) as f32, 0.0), true))
            .collect();
        let tree = KdTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        assert_eq!(leaf_ids(&tree), (0..40).collect::<Vec<u32>>());
    }

    fn leaf(id: u32, x: f32, y: f32) -> KdTree {
        KdTree::Leaf(id, Vec3::new(x, y, 0.0), true)
    }

    fn branch(axis: usize, split: f32, rooms: RoomMask, left: KdTree, right: KdTree) -> KdTree {
        KdTree::Branch {
            axis,
            split,
            rooms,
            left: Box::new(left),
            right: Box::new(right),
        }
    }

    fn walked(tree: &KdTree, query: RoomMask, centre: Vec3, radius: f32) -> Vec<u32> {
        let mut out = Vec::new();
        tree.walk(query, centre, radius, &mut out);
        out
    }

    /// `SpatialQueryNode` 0x00685B50: a leaf is dropped only when radius² < d² (FCOMPP, TEST AH,1 at 0x00685BD2), so one
    /// on the sphere is taken; the distance is in 3D (0x0045B080), z counting.
    #[test]
    fn spatial_query_node_takes_a_leaf_on_the_sphere() {
        let east = leaf(1, 3.0, 0.0);
        assert_eq!(walked(&east, RoomMask::ALL, Vec3::ZERO, 3.0), [1]);
        assert!(walked(&east, RoomMask::ALL, Vec3::ZERO, 2.9).is_empty());
        let above = KdTree::Leaf(2, Vec3::new(0.0, 0.0, 3.0), true);
        assert_eq!(walked(&above, RoomMask::ALL, Vec3::ZERO, 3.0), [2]);
        assert!(walked(&above, RoomMask::ALL, Vec3::ZERO, 2.9).is_empty());
    }

    /// `SpatialQueryNode` 0x00685B50: a leaf whose kept flags are not alive and active (bit 0 set or bit 2 clear,
    /// 0x00685B84 to 0x00685B92) is not taken, however near.
    #[test]
    fn spatial_query_node_passes_a_leaf_not_alive_and_active() {
        let dead = KdTree::Leaf(1, Vec3::ZERO, false);
        assert!(walked(&dead, RoomMask::ALL, Vec3::ZERO, 5.0).is_empty());
    }

    /// `SpatialQueryNode` 0x00685B50: a branch whose mask shares no room with the query's (0x0067A400 at 0x00685C10) is
    /// passed by with all under it (0x00685D0B), the centre standing on its members.
    #[test]
    fn spatial_query_node_passes_a_branch_sharing_no_room() {
        let tree = branch(0, 0.0, RoomMask(0b10), leaf(1, 0.0, 0.0), leaf(2, 0.0, 0.0));
        assert!(walked(&tree, RoomMask(0b01), Vec3::ZERO, 5.0).is_empty());
        assert_eq!(walked(&tree, RoomMask(0b11), Vec3::ZERO, 5.0), [1, 2]);
    }

    /// `SpatialQueryNode` 0x00685B50: with the centre past the split (split - centre < 0) the right child (+8) is walked
    /// first, on or before it the left (+4) (FLDZ, FCOMPP, TEST AH,0x41 / JP at 0x00685C71).
    #[test]
    fn spatial_query_node_walks_the_centres_side_first() {
        let tree = branch(0, 0.0, RoomMask::ALL, leaf(1, -1.0, 0.0), leaf(2, 1.0, 0.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(0.5, 0.0, 0.0), 5.0), [2, 1]);
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(0.0, 0.0, 0.0), 5.0), [1, 2]);
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(-0.5, 0.0, 0.0), 5.0), [1, 2]);
    }

    /// `SpatialQueryNode` 0x00685B50: the far child is walked only when gap² is at or below radius² (FCOM, TEST AH,1 at
    /// 0x00685C99): a member wrongly placed on the far side, 0.5 from the centre, is not met past that.
    #[test]
    fn spatial_query_node_walks_the_far_side_only_within_the_radius() {
        let tree = branch(0, 0.0, RoomMask::ALL, leaf(1, 3.5, 0.0), leaf(2, 4.0, 0.0));
        let centre = Vec3::new(3.0, 0.0, 0.0);
        assert_eq!(walked(&tree, RoomMask::ALL, centre, 2.5), [2]);
        assert_eq!(walked(&tree, RoomMask::ALL, centre, 3.0), [2, 1]);
    }

    /// `SpatialQueryNode` 0x00685B50: the gap is on the branch's own axis (`GetSplit` 0x0067A2D0, the axis tested at
    /// 0x00685C41): on y the centre is past the split though on x it is before it.
    #[test]
    fn spatial_query_node_measures_the_gap_on_the_branchs_axis() {
        let tree = branch(1, 0.0, RoomMask::ALL, leaf(1, -5.0, -1.0), leaf(2, -5.0, 1.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(-5.0, 0.5, 0.0), 10.0), [2, 1]);
        let on_x = branch(0, 0.0, RoomMask::ALL, leaf(1, -5.0, -1.0), leaf(2, -5.0, 1.0));
        assert_eq!(walked(&on_x, RoomMask::ALL, Vec3::new(-5.0, 0.5, 0.0), 10.0), [1, 2]);
    }

    /// `SpatialQueryNode` 0x00685B50: members come out as the walk meets them (push_back at 0x00685BE4), the whole near
    /// subtree's before the far one's, each subtree its own centre's side first.
    #[test]
    fn spatial_query_node_gives_the_near_subtree_before_the_far() {
        let inner = branch(1, 0.0, RoomMask::ALL, leaf(1, -1.0, -1.0), leaf(2, -1.0, 1.0));
        let tree = branch(0, 0.0, RoomMask::ALL, inner, leaf(3, 1.0, 0.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(-0.5, 0.5, 0.0), 10.0), [2, 1, 3]);
    }

    /// `SpatialQuerySphere` 0x00686F70 squares the radius once (0x00686FBA) and `SpatialQueryNode` 0x00685B50 compares
    /// squares with it: a leaf 1.5 away is within a radius of 2 (2.25 <= 4), as is a split 1.5 away.
    #[test]
    fn spatial_query_node_compares_squares_with_the_squared_radius() {
        assert_eq!(walked(&leaf(1, 1.5, 0.0), RoomMask::ALL, Vec3::ZERO, 2.0), [1]);
        let tree = branch(0, -1.5, RoomMask::ALL, leaf(1, -1.5, 0.0), leaf(2, 0.0, 0.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::ZERO, 2.0), [2, 1]);
    }

    fn ids(list: &[Member]) -> Vec<u32> {
        list.iter().map(|m| m.0).collect()
    }

    /// `PartitionAt` 0x0067B580: walked in its own order, a member above the split goes right, one below it left
    /// (FCOMP, TEST AH,0x41, JP at 0x0067B5CB).
    #[test]
    fn partition_at_sends_above_the_split_right_and_below_left() {
        let list: Vec<Member> = vec![
            (1, Vec3::new(1.0, 0.0, 0.0), true),
            (2, Vec3::new(7.0, 0.0, 0.0), true),
            (3, Vec3::new(2.0, 0.0, 0.0), true),
            (4, Vec3::new(9.0, 0.0, 0.0), true),
        ];
        let (left, right) = partition_at(&list, 0, 5.0, 4);
        assert_eq!(ids(&left), [1, 3]);
        assert_eq!(ids(&right), [2, 4]);
    }

    /// `PartitionAt` 0x0067B580: a member equal to the split goes left (C3 set, PF clear, no jump at 0x0067B5D2).
    #[test]
    fn partition_at_sends_a_member_on_the_split_left() {
        let list: Vec<Member> = vec![(1, Vec3::new(5.0, 0.0, 0.0), true), (2, Vec3::new(6.0, 0.0, 0.0), true)];
        let (left, right) = partition_at(&list, 0, 5.0, 2);
        assert_eq!(ids(&left), [1]);
        assert_eq!(ids(&right), [2]);
    }

    /// `PartitionAt` 0x0067B580: once `limit` have gone left the walk stops (0x0067B5BD), and every member not yet walked
    /// goes right as it stands, even one below the split (0x0067B61C to 0x0067B63A).
    #[test]
    fn partition_at_stops_at_the_limit_and_sends_the_rest_right() {
        let list: Vec<Member> = vec![
            (1, Vec3::new(1.0, 0.0, 0.0), true),
            (2, Vec3::new(8.0, 0.0, 0.0), true),
            (3, Vec3::new(2.0, 0.0, 0.0), true),
            (4, Vec3::new(3.0, 0.0, 0.0), true),
            (5, Vec3::new(9.0, 0.0, 0.0), true),
        ];
        let (left, right) = partition_at(&list, 0, 5.0, 2);
        assert_eq!(ids(&left), [1, 3]);
        assert_eq!(ids(&right), [2, 4, 5]);
    }

    /// `PartitionAt` 0x0067B580: each list is appended at its tail (0x0067B5DB, 0x0067B5F7), so the members keep their
    /// input order within each, whatever their coordinates.
    #[test]
    fn partition_at_keeps_the_input_order_in_each_list() {
        let list: Vec<Member> = vec![
            (1, Vec3::new(4.0, 0.0, 0.0), true),
            (2, Vec3::new(9.0, 0.0, 0.0), true),
            (3, Vec3::new(0.0, 0.0, 0.0), true),
            (4, Vec3::new(6.0, 0.0, 0.0), true),
            (5, Vec3::new(2.0, 0.0, 0.0), true),
        ];
        let (left, right) = partition_at(&list, 0, 5.0, 5);
        assert_eq!(ids(&left), [1, 3, 5]);
        assert_eq!(ids(&right), [2, 4]);
    }

    /// `PartitionAt` 0x0067B580: axis 0 compares x (+0x120) and axis 1 compares y (+0x124) (JNZ at 0x0067B5A8).
    #[test]
    fn partition_at_compares_the_given_axis() {
        let list: Vec<Member> = vec![(1, Vec3::new(1.0, 9.0, 0.0), true), (2, Vec3::new(9.0, 1.0, 0.0), true)];
        let (left, right) = partition_at(&list, 0, 5.0, 2);
        assert_eq!((ids(&left), ids(&right)), (vec![1], vec![2]));
        let (left, right) = partition_at(&list, 1, 5.0, 2);
        assert_eq!((ids(&left), ids(&right)), (vec![2], vec![1]));
    }

    /// `PartitionAt` 0x0067B580: the two lists hold every member exactly once, the right's count being the total less the
    /// left's (0x0067B634 to 0x0067B63A), the limit stopping the walk or not.
    #[test]
    fn partition_at_keeps_every_member_once() {
        let list: Vec<Member> = (0..6)
            .map(|i| (i, Vec3::new((i * 3 % 7) as f32, 0.0, 0.0), true))
            .collect();
        for limit in 1..=6 {
            let (left, right) = partition_at(&list, 0, 3.0, limit);
            assert_eq!(left.len() + right.len(), list.len());
            let mut all = [ids(&left), ids(&right)].concat();
            all.sort_unstable();
            assert_eq!(all, [0, 1, 2, 3, 4, 5]);
        }
    }

    /// `World_Update` (0x0064B010) rebuilds the controlled creature's area alone (`CCArea::RebuildCreatureTree` 0x00686C10, gated
    /// at 0x00686C31): a creature in another area gets no tree, and that area keeps the tree it was last built with.
    #[test]
    fn rebuild_creature_tree_0x00686c10_builds_the_controlled_creatures_area_alone() {
        /// Fixture: an area id other than the hero's.
        const OTHER_AREA: u32 = 1000;
        /// Fixture: where the two creatures stand, each in its own area.
        const SPOT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        /// Fixture: a query radius that takes in the spot alone.
        const REACH: f32 = 5.0;
        /// Fixture: a place far from the spot, beyond the reach.
        const AWAY: Vec3 = Vec3::new(40.0, 0.0, 0.0);
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let near = w.add(ObjectType::Creature, "n", "n", here, SPOT);
        let far = w.add(ObjectType::Creature, "f", "f", OTHER_AREA, SPOT);
        for c in [near, far] {
            w.get_mut(c).unwrap().active = true;
        }
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        assert!(creatures_near(&w, here, RoomMask::ALL, SPOT, REACH).contains(&near));
        assert!(creatures_near(&w, OTHER_AREA, RoomMask::ALL, SPOT, REACH).is_empty());
        // The hero goes to the other area: its tree is built, and the first area's is kept as it was.
        crate::world::area_objects::add_to_object_lists(&mut w, hero, OTHER_AREA);
        w.get_mut(near).unwrap().position = AWAY;
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        assert!(creatures_near(&w, OTHER_AREA, RoomMask::ALL, SPOT, REACH).contains(&far));
        assert!(
            creatures_near(&w, here, RoomMask::ALL, SPOT, REACH).contains(&near),
            "the old area's tree is stale"
        );
    }

    /// `CCArea::RebuildCreatureTree` (0x00686C10): members are taken in the order they joined the area, and the sorts keep that
    /// order for a tie (0x00686D3D): two creatures at one place go in their join order, not their ids'.
    #[test]
    fn rebuild_creature_tree_0x00686c10_keeps_the_join_order_for_ties() {
        /// Fixture: an area id other than the hero's, where the first creature waits before it joins.
        const ELSEWHERE: u32 = 1000;
        /// Fixture: the one place both creatures stand at, a tie on every axis.
        const SPOT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        /// Fixture: a query radius that takes in the spot alone.
        const REACH: f32 = 5.0;
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let first_id = w.add(ObjectType::Creature, "a", "a", ELSEWHERE, SPOT);
        let second_id = w.add(ObjectType::Creature, "b", "b", here, SPOT);
        crate::world::area_objects::add_to_object_lists(&mut w, first_id, here);
        /// Fixture: the hero's place, far from the two so the tree's split puts them alone on one side.
        const HERO_AWAY: Vec3 = Vec3::new(100.0, 0.0, 0.0);
        w.get_mut(hero).unwrap().position = HERO_AWAY;
        for c in [first_id, second_id] {
            w.get_mut(c).unwrap().active = true;
        }
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        let by_join = KdTree::build(vec![(second_id, SPOT, true), (first_id, SPOT, true)], 0, &|_| {
            RoomMask::ALL
        })
        .unwrap();
        let mut expected = Vec::new();
        by_join.walk(RoomMask::ALL, SPOT, REACH, &mut expected);
        let met: Vec<u32> = creatures_near(&w, here, RoomMask::ALL, SPOT, REACH)
            .into_iter()
            .filter(|c| [first_id, second_id].contains(c))
            .collect();
        assert_eq!(met, expected);
    }

    /// `CCArea::RebuildCreatureTree` (0x00686C10) clears the root first (0x00686C23) and builds anew: a creature that moved
    /// since the last rebuild is met where it stands now, not where the old tree had it.
    #[test]
    fn rebuild_creature_tree_0x00686c10_builds_from_scratch() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert!(met(&w, here, c));
        w.get_mut(c).unwrap().position = Vec3::new(40.0, 0.0, 0.0);
        rebuild(&mut w);
        assert!(!met(&w, here, c), "the old place is not kept");
        assert!(creatures_near(&w, here, RoomMask::ALL, Vec3::new(40.0, 0.0, 0.0), 5.0).contains(&c));
    }

    /// The members are the area's creatures alone: `GetCreatureById` (0x005D58C0) is null for any other object, which the
    /// rebuild passes by (0x00686CDA): an item standing at the spot is never met.
    #[test]
    fn rebuild_creature_tree_0x00686c10_takes_creatures_alone() {
        let (mut w, here, c) = one_node();
        let item = w.add(ObjectType::Item, "i", "i", here, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(item).unwrap().active = true;
        rebuild(&mut w);
        let met = creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0);
        assert!(met.contains(&c));
        assert!(!met.contains(&item));
    }

    /// A creature in no room (+0x41C null, 0x00686CDE) is left out of the tree, though alive, active and within the radius.
    #[test]
    fn rebuild_creature_tree_0x00686c10_leaves_out_a_creature_in_no_room() {
        let (mut w, here, c) = one_node();
        rebuild_creature_trees(&mut w, &|_: &World, a: u32, _: u32| a != c, &|_, _| RoomMask::ALL);
        assert!(!met(&w, here, c));
    }

    /// With no creature to build the root stays null (0x00686C23, the build skipped at 0x00686DA4): the area's query meets
    /// no one, the tree of the rebuild before notwithstanding.
    #[test]
    fn rebuild_creature_tree_0x00686c10_leaves_no_tree_with_no_creature() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert!(met(&w, here, c));
        rebuild_creature_trees(&mut w, &|_, _, _| false, &|_, _| RoomMask::ALL);
        assert!(creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).is_empty());
    }

    /// A dead or inactive creature in a room is built in (0x00686CFC: every creature with a room gets a node; only the
    /// query passes its leaf by), so it shapes the splits and with them the walk's order of the others: with a third
    /// creature at x 10 the root's split is at x 2 and the two live ones come in their y order, without it the split is at
    /// x 0 and the one past it comes first.
    #[test]
    fn rebuild_creature_tree_0x00686c10_builds_in_the_dead_and_inactive() {
        /// The walk's order of the two live creatures, the third made dead, inactive or roomless by `set`.
        fn order(set: &dyn Fn(&mut World, u32), roomless: bool) -> Vec<u32> {
            let mut w = World::default();
            let hero = w.hero();
            let here = w.get(hero).unwrap().area;
            let first = w.add(ObjectType::Creature, "a", "a", here, Vec3::new(0.0, 0.0, 0.0));
            let second = w.add(ObjectType::Creature, "b", "b", here, Vec3::new(2.0, 0.0, 0.0));
            let third = w.add(ObjectType::Creature, "d", "d", here, Vec3::new(10.0, 0.0, 0.0));
            for c in [first, second, third] {
                w.get_mut(c).unwrap().active = true;
                w.set_dead_for_test(c, false);
            }
            set(&mut w, third);
            // The hero has no room here, so the tree is the three's alone.
            rebuild_creature_trees(
                &mut w,
                &|_: &World, a: u32, _: u32| a != hero && !(roomless && a == third),
                &|_, _| RoomMask::ALL,
            );
            let met = creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.5, 0.0, 0.0), 5.0);
            assert!(!met.contains(&third));
            assert_eq!(met.len(), 2);
            if met[0] == first { vec![0, 1] } else { vec![1, 0] }
        }
        assert_eq!(
            order(&|w, d| w.set_dead_for_test(d, true), false),
            [0, 1],
            "dead: built in"
        );
        assert_eq!(
            order(&|w, d| w.get_mut(d).unwrap().active = false, false),
            [0, 1],
            "inactive: built in"
        );
        assert_eq!(order(&|_, _| {}, true), [1, 0], "in no room: left out");
    }

    /// The root is built on axis 0, x (`BuildCreatureTreeNode` 0x00685D20 called with ylist +0x588, xlist +0x598 and 0, at
    /// 0x00686F3E-0x00686F4F): of a creature at (0, 2) and one at (2, 0), the root splits at x 0 and a query at (1.5, 1.8)
    /// meets the one past it, at x 2, first; a root on y would meet the other first.
    #[test]
    fn rebuild_creature_tree_0x00686c10_builds_the_root_on_x() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let up = w.add(ObjectType::Creature, "a", "a", here, Vec3::new(0.0, 2.0, 0.0));
        let east = w.add(ObjectType::Creature, "b", "b", here, Vec3::new(2.0, 0.0, 0.0));
        for c in [up, east] {
            w.get_mut(c).unwrap().active = true;
            w.set_dead_for_test(c, false);
        }
        rebuild_creature_trees(&mut w, &|_: &World, a: u32, _: u32| a != hero, &|_, _| RoomMask::ALL);
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.5, 1.8, 0.0), 5.0),
            vec![east, up]
        );
    }

    /// `CCArea::SpatialQuerySphere` (0x00686F70) empties its result (+0x5A8, `_Tidy` 0x00682690) before each walk: a second
    /// query far from the first hands back none of what the first met.
    #[test]
    fn spatial_query_sphere_0x00686f70_returns_each_querys_own() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert!(met(&w, here, c));
        assert!(!creatures_near(&w, here, RoomMask::ALL, Vec3::new(50.0, 0.0, 0.0), 5.0).contains(&c));
    }

    /// An area with no tree (root +0x584 null, 0x00686F8D) meets no one, though a creature stands at the centre.
    #[test]
    fn spatial_query_sphere_0x00686f70_meets_no_one_with_no_tree() {
        let (w, here, _) = one_node();
        assert!(creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).is_empty());
    }

    /// The result is `SpatialQueryNode` 0x00685B50's walk from the root (0x00686FD1), in its order, the nearer side of the
    /// split first: of creatures at x 0 and x 4 (split at x 0), a centre at x -1 meets the first first, one at x 3.5 the
    /// second first.
    #[test]
    fn spatial_query_sphere_0x00686f70_hands_back_the_walks_order() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "a", here, Vec3::new(0.0, 0.0, 0.0));
        let b = w.add(ObjectType::Creature, "b", "b", here, Vec3::new(4.0, 0.0, 0.0));
        for c in [a, b] {
            w.get_mut(c).unwrap().active = true;
            w.set_dead_for_test(c, false);
        }
        rebuild_creature_trees(&mut w, &|_: &World, x: u32, _: u32| x != hero, &|_, _| RoomMask::ALL);
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(-1.0, 0.0, 0.0), 10.0),
            [a, b]
        );
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(3.5, 0.0, 0.0), 10.0),
            [b, a]
        );
    }

    /// The query's room mask is passed to the walk (0x00686FC8-0x00686FD1): a mask sharing no room with the tree's meets
    /// no one, one sharing a room meets as before.
    #[test]
    fn spatial_query_sphere_0x00686f70_passes_the_query_mask() {
        let (mut w, here, c) = one_node();
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask(1));
        let at = Vec3::new(1.0, 0.0, 0.0);
        assert!(creatures_near(&w, here, RoomMask(2), at, 5.0).is_empty());
        assert!(creatures_near(&w, here, RoomMask(1), at, 5.0).contains(&c));
    }

    /// The radius is squared once (0x00686FBA) and the walk compares squares with it inclusively: a creature exactly 2
    /// from the centre is met with a radius of 2, not with one just under.
    #[test]
    fn spatial_query_sphere_0x00686f70_takes_one_at_the_radius() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        let centre = Vec3::new(3.0, 0.0, 0.0);
        assert!(creatures_near(&w, here, RoomMask::ALL, centre, 2.0).contains(&c));
        assert!(!creatures_near(&w, here, RoomMask::ALL, centre, 1.9).contains(&c));
    }

    /// One creature in the hero's area, alive and active, standing well away from the hero. Returns the world, the area
    /// and the creature.
    fn one_node() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        w.get_mut(hero).unwrap().position = Vec3::new(100.0, 0.0, 0.0);
        let c = w.add(ObjectType::Creature, "c", "c", here, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(c).unwrap().active = true;
        w.set_dead_for_test(c, false);
        (w, here, c)
    }

    /// Whether the area's sphere query, 5 m about (1, 0, 0), meets `c`.
    fn met(w: &World, here: u32, c: u32) -> bool {
        creatures_near(w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).contains(&c)
    }

    fn rebuild(w: &mut World) {
        rebuild_creature_trees(w, &|_, _, _| true, &|_, _| RoomMask::ALL);
    }

    /// `KDCreatureNode::SetCreature` (0x0067A2F0) keeps its creature (+0x4, 0x0067A303): the query hands back that one.
    #[test]
    fn kd_creature_node_set_creature_0x0067a2f0_keeps_the_creature() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0),
            vec![c]
        );
    }

    /// A creature `IsDead` answers 1 for at the rebuild has bit 0 (0x0067A317), which the query leaves out (0x00685B84),
    /// within the radius, until the next rebuild, a revive before it notwithstanding.
    #[test]
    fn kd_creature_node_set_creature_0x0067a2f0_a_dead_creature_is_left_out() {
        let (mut w, here, c) = one_node();
        w.set_dead_for_test(c, true);
        rebuild(&mut w);
        assert!(!met(&w, here, c));
        w.set_dead_for_test(c, false);
        assert!(!met(&w, here, c), "revived since the rebuild: still left out");
    }

    /// Bit 2 is set only for a creature active (slot 0x6C on +0x70) at the rebuild (0x0067A329); the query takes a leaf
    /// with it alone (0x00685B8F), so an inactive creature, alive and within the radius, is left out.
    #[test]
    fn kd_creature_node_set_creature_0x0067a2f0_an_inactive_creature_is_left_out() {
        let (mut w, here, c) = one_node();
        w.get_mut(c).unwrap().active = false;
        rebuild(&mut w);
        assert!(!met(&w, here, c));
    }

    /// The flags start from nothing at each set (+0x8 cleared, 0x0067A2FA): one dead and inactive at a rebuild, alive and
    /// active at the next, is taken again.
    #[test]
    fn kd_creature_node_set_creature_0x0067a2f0_flags_start_afresh_each_rebuild() {
        let (mut w, here, c) = one_node();
        w.set_dead_for_test(c, true);
        w.get_mut(c).unwrap().active = false;
        rebuild(&mut w);
        assert!(!met(&w, here, c));
        w.set_dead_for_test(c, false);
        w.get_mut(c).unwrap().active = true;
        rebuild(&mut w);
        assert!(met(&w, here, c));
    }

    /// The flags are read at the set, the rebuild, not at the query: a creature killed or deactivated after it is still
    /// met until the next rebuild, which leaves it out.
    #[test]
    fn kd_creature_node_set_creature_0x0067a2f0_flags_are_the_rebuilds_not_the_querys() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        w.set_dead_for_test(c, true);
        assert!(met(&w, here, c), "died since the rebuild: still met");
        rebuild(&mut w);
        assert!(!met(&w, here, c));
        w.set_dead_for_test(c, false);
        rebuild(&mut w);
        w.get_mut(c).unwrap().active = false;
        assert!(met(&w, here, c), "deactivated since the rebuild: still met");
        rebuild(&mut w);
        assert!(!met(&w, here, c));
    }

    /// Four creatures in the hero's area, two near the origin and two ten metres up x, the hero left out of the tree (in
    /// no room): the root's split on x (the middle of 0 and 11) puts each pair alone under its own branch. Returns the
    /// world, the area, the near pair and the far pair.
    fn two_pairs() -> (World, u32, [u32; 2], [u32; 2]) {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let mut at = |place: Vec3| {
            let c = w.add(ObjectType::Creature, "c", "c", here, place);
            w.get_mut(c).unwrap().active = true;
            c
        };
        let near = [at(Vec3::new(0.0, 0.0, 0.0)), at(Vec3::new(1.0, 1.0, 0.0))];
        let far = [at(Vec3::new(10.0, 0.0, 0.0)), at(Vec3::new(11.0, 1.0, 0.0))];
        (w, here, near, far)
    }

    /// Fixture: the middle of the four of [`two_pairs`], and a reach over them all.
    const AMID: Vec3 = Vec3::new(5.0, 0.0, 0.0);
    const OVER_ALL: f32 = 100.0;

    /// The tree of [`two_pairs`] rebuilt with each creature's room's mask from `rooms`, every creature but the hero in a room.
    fn rebuilt(w: &mut World, rooms: &dyn Fn(u32) -> RoomMask) {
        let hero = w.hero();
        rebuild_creature_trees(w, &move |_, id, _| id != hero, &|_, id| rooms(id));
    }

    /// The creatures a query made with `query` meets, sorted.
    fn met_with(w: &World, here: u32, query: RoomMask) -> Vec<u32> {
        let mut met = creatures_near(w, here, query, AMID, OVER_ALL);
        met.sort_unstable();
        met
    }

    /// `KDCreatureBranch::GetNodeMasks` (0x0067E420): a branch's mask is its own (0x0067E445), which holds the rooms of
    /// all under it, so the root lets through a query that shares a room with one creature two levels down alone, and the
    /// walk reaches that creature's branch.
    #[test]
    fn get_node_masks_0x0067e420_a_branch_hands_up_the_rooms_of_every_creature_under_it() {
        let (mut w, here, near, far) = two_pairs();
        // Each creature in a room of its own that sees itself alone.
        let all = [near[0], near[1], far[0], far[1]];
        let own = move |id: u32| RoomMask::from_index(all.iter().position(|&c| c == id).map_or(-1, |i| i as i32));
        rebuilt(&mut w, &own);
        let met = met_with(&w, here, own(far[1]));
        assert!(
            met.contains(&far[1]),
            "the root holds the room of a leaf under its right branch"
        );
        assert!(!met.contains(&near[0]) && !met.contains(&near[1]));
    }

    /// GetNodeMasks: a leaf's mask is its creature's room's (+0x41C, the room's +0x278, 0x0067E4AA), so a branch holds
    /// the rooms seen from its creatures' rooms: a query sharing none of them passes the branch and both its leaves by,
    /// and one sharing a room with either leaf goes into it.
    #[test]
    fn get_node_masks_0x0067e420_a_leaf_gives_its_creatures_rooms_mask() {
        let (mut w, here, near, far) = two_pairs();
        let (hall, cellar, attic) = (
            RoomMask::from_index(0),
            RoomMask::from_index(1),
            RoomMask::from_index(2),
        );
        rebuilt(&mut w, &move |id| if near.contains(&id) { hall } else { cellar });
        assert_eq!(met_with(&w, here, hall), near);
        assert_eq!(met_with(&w, here, cellar), far);
        assert!(met_with(&w, here, attic).is_empty());
        assert_eq!(met_with(&w, here, RoomMask(hall.0 | cellar.0)).len(), 4);
    }

    /// GetNodeMasks: a creature in no room (+0x41C null, 0x0067E499) gives an all-zero mask, so a branch over such leaves
    /// alone holds no room and is passed by whatever the query's mask.
    #[test]
    fn get_node_masks_0x0067e420_a_creature_in_no_room_gives_no_room() {
        let (mut w, here, near, _) = two_pairs();
        rebuilt(&mut w, &move |id| {
            if near.contains(&id) {
                RoomMask::ALL
            } else {
                RoomMask::default()
            }
        });
        assert_eq!(met_with(&w, here, RoomMask::ALL), near);
    }

    /// GetNodeMasks reads the creature's room when it is asked, at the build (`KDCreatureBranch::Set` 0x0067F960), and the
    /// branch keeps it: a pair whose room changes after the rebuild is still passed by, or met, by the room it had, until
    /// the next rebuild.
    #[test]
    fn get_node_masks_0x0067e420_reads_the_rooms_as_they_are_at_the_build() {
        let (mut w, here, near, far) = two_pairs();
        let (hall, cellar) = (RoomMask::from_index(0), RoomMask::from_index(1));
        rebuilt(&mut w, &move |id| if near.contains(&id) { hall } else { cellar });
        // The far pair walks into the hall: no rebuild yet, so the tree still has it in the cellar.
        assert_eq!(met_with(&w, here, hall), near);
        assert_eq!(met_with(&w, here, cellar), far);
        rebuilt(&mut w, &move |_| hall);
        assert_eq!(met_with(&w, here, hall).len(), 4);
        assert!(met_with(&w, here, cellar).is_empty());
    }

    /// `KDCreatureBranch::Set` (0x0067F960) keeps the children, axis and split it is given (+0x4, +0x8, +0x10, +0xC): a walk
    /// over all reaches the four creatures, and one about the near pair with a short reach is kept to its side by the split.
    #[test]
    fn kd_creature_branch_set_0x0067f960_keeps_its_children_axis_and_split() {
        let (mut w, here, near, far) = two_pairs();
        rebuilt(&mut w, &|_| RoomMask::ALL);
        let mut all = [near[0], near[1], far[0], far[1]];
        all.sort_unstable();
        assert_eq!(met_with(&w, here, RoomMask::ALL), all);
        let mut met = creatures_near(&w, here, RoomMask::ALL, Vec3::ZERO, 2.0);
        met.sort_unstable();
        let mut expected = near;
        expected.sort_unstable();
        assert_eq!(met, expected);
    }

    /// Set ORs both children's rooms-seen masks into the branch's (0x0067F99D-0x0067F9D2): with the near pair's two leaves in
    /// two rooms, a query seeing either room alone enters their branch (and meets both, a leaf having no room test of the
    /// walk's), while a query seeing neither passes it by.
    #[test]
    fn kd_creature_branch_set_0x0067f960_takes_the_union_of_both_childrens_rooms() {
        let (mut w, here, near, far) = two_pairs();
        let (hall, cellar, attic) = (
            RoomMask::from_index(0),
            RoomMask::from_index(1),
            RoomMask::from_index(2),
        );
        rebuilt(&mut w, &move |id| {
            if id == near[0] {
                hall
            } else if id == near[1] {
                cellar
            } else {
                attic
            }
        });
        let mut expected = near;
        expected.sort_unstable();
        assert_eq!(met_with(&w, here, hall), expected);
        assert_eq!(met_with(&w, here, cellar), expected);
        let mut expected = far;
        expected.sort_unstable();
        assert_eq!(met_with(&w, here, attic), expected);
    }

    /// A child branch hands up its own mask (GetNodeMasks 0x0067E445) for Set to OR in, so the root holds the room of a leaf
    /// two levels down: a query seeing only that room goes through the root to that leaf's branch and passes the other by;
    /// a query seeing no creature's room is passed by at the root.
    #[test]
    fn kd_creature_branch_set_0x0067f960_holds_the_rooms_of_every_creature_under_it() {
        let (mut w, here, near, far) = two_pairs();
        let all = [near[0], near[1], far[0], far[1]];
        let own = move |id: u32| RoomMask::from_index(all.iter().position(|&c| c == id).map_or(-1, |i| i as i32));
        rebuilt(&mut w, &own);
        let mut expected = far;
        expected.sort_unstable();
        assert_eq!(met_with(&w, here, own(far[1])), expected);
        assert!(met_with(&w, here, RoomMask::from_index(4)).is_empty());
    }

    /// The masks GetNodeMasks gives the branches against a perceiver's query (`FindPerceptionNewcomers` 0x006B8540, made
    /// with the perceiver's room's mask at its turn, 0x006B8674): a pair under a branch whose rooms the perceiver's room
    /// sees none of is not met, though each leaf's own room test would pass; with a mask that shares a room, it is.
    #[test]
    fn get_node_masks_0x0067e420_a_perceivers_query_passes_by_a_branch_of_unseen_rooms() {
        // The hero and me at x 0, the two friends at x 10 and 11: the root's split puts the friends alone on its right.
        let (mut w, area, me, friend) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        let second = w.add(ObjectType::Creature, "s", "s", area, Vec3::new(11.0, 1.0, 0.0));
        w.get_mut(second).unwrap().state.insert("group", 0);
        let (hall, cellar) = (RoomMask::from_index(0), RoomMask::from_index(1));
        let apart = move |_: &World, id: u32| if id == friend || id == second { cellar } else { hall };
        let frame = begin_perception(&mut w, SEE, &apart).unwrap();
        perceive_one(
            &mut w,
            &frame,
            me,
            Some(&test_globals()),
            Senses {
                view: SEE,
                rooms: &apart,
                sight: SEE,
            },
        );
        assert!(!perceives(&w, me, friend) && !perceives(&w, me, second));
        // At its next turn the perceiver's room sees the cellar too; the tree is the same.
        let sees_both = move |_: &World, _: u32| RoomMask(hall.0 | cellar.0);
        perceive_one(
            &mut w,
            &frame,
            me,
            Some(&test_globals()),
            Senses {
                view: SEE,
                rooms: &sees_both,
                sight: SEE,
            },
        );
        assert!(perceives(&w, me, friend) && perceives(&w, me, second));
    }

    /// Creatures at `places`, joining the hero's area in that order, the tree rebuilt without the hero (in no room), and the
    /// walk from far below on x and y with a reach over all: every branch takes its left side first, so the walk meets the
    /// leaves left to right. Returns the creatures in `places`' order and the walk's.
    fn walked_from_below(places: &[Vec3]) -> (Vec<u32>, Vec<u32>) {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let ids: Vec<u32> = places
            .iter()
            .map(|&at| {
                let c = w.add(ObjectType::Creature, "c", "c", here, at);
                w.get_mut(c).unwrap().active = true;
                c
            })
            .collect();
        rebuild_creature_trees(&mut w, &move |_, id, _| id != hero, &|_, _| RoomMask::ALL);
        let met = creatures_near(&w, here, RoomMask::ALL, Vec3::new(-100.0, -100.0, 0.0), 1000.0);
        (ids, met)
    }

    /// `KDCreatureNode::LinkSorted` (0x0067A270) with axis 0 links the nodes in x order (+0x10, 0x0067A290): the root splits on
    /// that order, the lowest x left, whatever the join order and the y order (here the reverse of both).
    #[test]
    fn link_sorted_0x0067a270_axis_0_links_in_x_order() {
        let (ids, met) = walked_from_below(&[Vec3::new(5.0, 0.0, 0.0), Vec3::new(1.0, 9.0, 0.0)]);
        assert_eq!(met, [ids[1], ids[0]]);
    }

    /// `LinkSorted` (0x0067A270) with a nonzero axis links the nodes in y order (+0xC, 0x0067A2B0): under an x split, the
    /// branch on y puts the lowest y left. A (0, 10) and B (1, 0) go left of C (100, 5) on x; on y, B before A.
    #[test]
    fn link_sorted_0x0067a270_axis_1_links_in_y_order() {
        let (ids, met) = walked_from_below(&[
            Vec3::new(100.0, 5.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ]);
        let (c, a, b) = (ids[0], ids[1], ids[2]);
        assert_eq!(met, [b, a, c]);
    }

    /// The chain ends at the array's last node (`LinkSorted` 0x0067A270 runs to count - 1, 0x0067A277): every node is in
    /// the order once and the last in x is met last.
    #[test]
    fn link_sorted_0x0067a270_the_chain_ends_at_the_last_node() {
        let (ids, met) = walked_from_below(&[
            Vec3::new(3.0, 3.0, 0.0),
            Vec3::new(2.0, 2.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
        ]);
        assert_eq!(met, [ids[2], ids[1], ids[0]]);
    }

    /// One node gets no link (`LinkSorted` 0x0067A270, JBE at 0x0067A283): the tree is that one creature.
    #[test]
    fn link_sorted_0x0067a270_one_node_is_the_tree() {
        let (ids, met) = walked_from_below(&[Vec3::new(1.0, 2.0, 0.0)]);
        assert_eq!(met, ids);
    }

    /// Linking one axis leaves the other's link alone (`LinkSorted` 0x0067A270: axis 0 writes +0x10 alone, any other +0xC):
    /// after an x split then a y split, the next x split still takes the x order. P (2, 0), Q (0, 1), R (1, 100) left of
    /// S (100, 50) on x; on y P and Q below R; on x again Q before P, though P comes first on y.
    #[test]
    fn link_sorted_0x0067a270_each_axis_keeps_its_own_order() {
        let (ids, met) = walked_from_below(&[
            Vec3::new(100.0, 50.0, 0.0),
            Vec3::new(1.0, 100.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ]);
        let (s, r, p, q) = (ids[0], ids[1], ids[2], ids[3]);
        assert_eq!(met, [q, p, r, s]);
    }

    #[test]
    fn a_perceiver_in_no_room_keeps_its_list() {
        let (mut w, _, me, friend) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        perceive_with(&mut w, &|_, _, _| true, BLIND);
        assert!(perceives(&w, me, friend));
        events(&mut w);
        w.get_mut(friend).unwrap().position = Vec3::new(500.0, 0.0, 0.0);
        let roomless = move |_: &World, a: u32, _: u32| a != me;
        perceive_with(&mut w, &roomless, BLIND);
        assert!(perceives(&w, me, friend));
        perceive_with(&mut w, &|_, _, _| true, BLIND);
        assert!(!perceives(&w, me, friend));
    }

    /// A door's rows as statecnt_door has them: closed (0) blocks, open (2) does not.
    fn door_rows() -> crate::test_support::Placeables {
        crate::test_support::Placeables::default()
            .state(crate::test_support::ANY, 0, [0, 0, 0, 0, 0, 0, 1])
            .state(
                crate::test_support::ANY,
                crate::test_support::ANY,
                [0, 0, 0, 0, 0, 0, 0],
            )
    }

    #[test]
    fn a_door_blocks_sight_while_closed_and_active() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        assert!(blocks_sight(&w, &door_rows(), door));
        w.get_mut(door).unwrap().placeable.as_mut().unwrap().load(2);
        assert!(!blocks_sight(&w, &door_rows(), door));
        w.get_mut(door).unwrap().placeable.as_mut().unwrap().load(0);
        w.get_mut(door).unwrap().active = false;
        assert!(!blocks_sight(&w, &door_rows(), door));
    }

    /// Runs one perception update `ms` later.
    fn tick(w: &mut World, ms: f64) {
        w.now += ms / 1000.0;
        perceive(w, SEE);
    }

    fn stealth_appears_to(w: &mut World, to: u32) -> usize {
        events(w)
            .iter()
            .filter(|e| e.0 == to && e.1 == APPEAR && e.3[1] == 1)
            .count()
    }

    #[test]
    fn a_stealthed_hostile_in_sight_raises_appear_when_the_6_s_countdown_runs_out() {
        // Neither side is in the party: nothing arms the countdown, so it is raised at every update.
        let (mut w, _, me, foe) = setup(1, Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        w.now = 10.0;
        w.perceive_clock = 10.0;
        tick(&mut w, 16.0);
        assert_eq!(stealth_appears_to(&mut w, me), 1);
        tick(&mut w, 16.0);
        assert_eq!(stealth_appears_to(&mut w, me), 1);

        // A party member perceiving a stealthed hostile: first sighting at once, then every 6 s.
        let (mut w, _, me, foe) = setup(1, Vec3::new(5.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut w, me, 1); // party.rs ACTIVE
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        tick(&mut w, 100.0);
        assert_eq!(stealth_appears_to(&mut w, me), 1);
        assert_eq!(
            w.get(me).unwrap().creature.perception.stealth_countdown_ms,
            TEST_STEALTH_INTERVAL_MS
        );
        for _ in 0..50 {
            tick(&mut w, 100.0);
        }
        assert_eq!(stealth_appears_to(&mut w, me), 0);
        for _ in 0..10 {
            tick(&mut w, 100.0);
        }
        assert_eq!(stealth_appears_to(&mut w, me), 1);
        assert!(!perceives(&w, me, foe));
        // An update that meets no stealthed creature zeroes the countdown.
        w.get_mut(foe).unwrap().state.insert("stealth", 0);
        perceive(&mut w, BLIND);
        assert_eq!(w.get(me).unwrap().creature.perception.stealth_countdown_ms, 0.0);
    }

    /// Fixture: a global table whose STEALTH_CHECK_INTERVAL_MS Value is the one given.
    fn interval(ms: f32) -> crate::test_support::TableRows {
        crate::test_support::TableRows::default().float_hashed(
            crate::TABLE_GLOBAL,
            GLOBAL_VALUE_COLUMN,
            STEALTH_CHECK_INTERVAL_ROW,
            ms,
        )
    }

    /// The hero (in the party), a creature outside the party and an active follower, the hero's countdown at `ms`.
    fn countdown_world(ms: f32) -> (World, u32, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let outsider = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let member = w.add(ObjectType::Creature, "m", "m", area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, member, crate::game::party::membership::ACTIVE);
        w.get_mut(hero).unwrap().creature.perception.stealth_countdown_ms = ms;
        (w, hero, outsider, member)
    }

    fn countdown(w: &World, id: u32) -> f32 {
        w.get(id).unwrap().creature.perception.stealth_countdown_ms
    }

    /// `CCCreature::ResetStealthCheckCountdown` (0x006A3690): forced, a countdown still running is armed again (the run-out
    /// test is skipped, 0x006A3698).
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_forced_arms_a_running_countdown() {
        let (mut w, hero, outsider, _) = countdown_world(300.0);
        arm_stealth_check(&mut w, Some(&test_globals()), hero, outsider, true);
        assert_eq!(countdown(&w, hero), TEST_STEALTH_INTERVAL_MS);
    }

    /// Not forced, a countdown above 0 is left as it is (0x006A36A1).
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_unforced_leaves_a_running_countdown() {
        let (mut w, hero, outsider, _) = countdown_world(300.0);
        arm_stealth_check(&mut w, Some(&test_globals()), hero, outsider, false);
        assert_eq!(countdown(&w, hero), 300.0);
    }

    /// Not forced, a countdown at 0 or below is armed.
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_unforced_arms_a_run_out_countdown() {
        for ms in [0.0, -5.0] {
            let (mut w, hero, outsider, _) = countdown_world(ms);
            arm_stealth_check(&mut w, Some(&test_globals()), hero, outsider, false);
            assert_eq!(countdown(&w, hero), TEST_STEALTH_INTERVAL_MS, "from {ms}");
        }
    }

    /// A perceiver in the party against one outside it: armed (0x006A36CC-0x006A36CE).
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_a_member_against_an_outsider_arms() {
        let (mut w, hero, outsider, member) = countdown_world(0.0);
        arm_stealth_check(&mut w, Some(&test_globals()), member, outsider, false);
        assert_eq!(countdown(&w, member), TEST_STEALTH_INTERVAL_MS);
        arm_stealth_check(&mut w, Some(&test_globals()), hero, outsider, false);
        assert_eq!(countdown(&w, hero), TEST_STEALTH_INTERVAL_MS);
    }

    /// A perceiver outside the party against a member: armed (0x006A36D4-0x006A36D6 fall through).
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_an_outsider_against_a_member_arms() {
        let (mut w, hero, outsider, _) = countdown_world(0.0);
        arm_stealth_check(&mut w, Some(&test_globals()), outsider, hero, false);
        assert_eq!(countdown(&w, outsider), TEST_STEALTH_INTERVAL_MS);
    }

    /// Two on one side of the party, both in it or both out, leave the countdown as it is, even forced (0x006A36D0,
    /// 0x006A36D6).
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_the_same_side_arms_nothing() {
        let (mut w, hero, outsider, member) = countdown_world(0.0);
        let other = w.add(ObjectType::Creature, "p", "p", w.get(hero).unwrap().area, Vec3::ZERO);
        for force in [false, true] {
            arm_stealth_check(&mut w, Some(&test_globals()), hero, member, force);
            assert_eq!(countdown(&w, hero), 0.0, "both in, forced {force}");
            arm_stealth_check(&mut w, Some(&test_globals()), outsider, other, force);
            assert_eq!(countdown(&w, outsider), 0.0, "both out, forced {force}");
        }
    }

    /// The value is globals.gda's row 11 Value, cut toward zero to whole milliseconds (`_ftol2_sse`, 0x006A36ED).
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_arms_the_global_truncated() {
        let (mut w, hero, outsider, _) = countdown_world(0.0);
        arm_stealth_check(&mut w, Some(&interval(2500.9)), hero, outsider, false);
        assert_eq!(countdown(&w, hero), 2500.0);
    }

    /// With no such cell, GetGlobalFloat's default 0.0 (0x006A36D8): the countdown is armed to 0.
    #[test]
    fn reset_stealth_check_countdown_0x006a3690_without_the_cell_arms_zero() {
        let (mut w, hero, outsider, _) = countdown_world(300.0);
        arm_stealth_check(&mut w, None, hero, outsider, true);
        assert_eq!(countdown(&w, hero), 0.0);
    }

    /// survival.gda (112) rows 1 to 4 and ranges.gda (134) row 16, as ghilana reads them (COMBAT.md, "The Survival table").
    const SURVIVAL_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            // AddAbility asks abi_base for the ability's row (0x00669AB0).
            (1, "AbilityType", 100_052, 1),
            (112, "Range", 1, 60),
            (112, "Range", 2, 72),
            (112, "Range", 3, 85),
            (112, "Range", 4, 100),
            (112, "DetectLevel", 1, -2),
            (112, "DetectLevel", 2, 0),
            (112, "DetectLevel", 3, 2),
            (112, "DetectLevel", 4, 10_000),
            (112, "Stealth", 1, 0),
            (112, "Stealth", 2, 0),
            (112, "Stealth", 3, 0),
            (112, "Stealth", 4, 1),
        ],
        floats: &[(134, "PrimaryRange", 16, 71.0)],
        ..crate::test_support::Tables::NONE
    };

    /// The hero's level and abilities, and the party's tracking worked out as an AddAbility does.
    fn hero_has(w: &mut World, level: f32, abilities: &[i32]) {
        let hero = w.hero();
        let h = w.get_mut(hero).unwrap();
        h.properties.insert((15, crate::world::properties::BASE), level);
        for a in abilities.iter().copied() {
            h.abilities.give(crate::game::abilities::held::AbilityType::Talent, a);
        }
        refresh_survival(w, Some(&SURVIVAL_ROWS));
    }

    /// A world with the hero (the party's leader) at the origin of an area, and a hostile creature `at`, of `level`.
    fn tracking_world(at: Vec3, level: f32) -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        let foe = w.add(ObjectType::Creature, "o", "o", area, at);
        w.get_mut(foe).unwrap().state.insert("group", 1);
        w.get_mut(foe)
            .unwrap()
            .properties
            .insert((15, crate::world::properties::BASE), level);
        (w, hero, foe)
    }

    #[test]
    fn survival_ranges_and_detect_levels() {
        let mut w = World::default();
        assert_eq!(survival(&w).range, 0.0);
        hero_has(&mut w, 10.0, &[100_051]);
        let s = survival(&w);
        assert_eq!((s.rank, s.detect), (1, 8));
        assert!((s.range - 42.6).abs() < 0.01);
        let hero = w.hero();
        for a in [100_053, 100_052] {
            w.get_mut(hero)
                .unwrap()
                .abilities
                .give(crate::game::abilities::held::AbilityType::Talent, a);
        }
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        let s = survival(&w);
        assert_eq!((s.rank, s.detect), (3, 12));
        assert!((s.range - 60.35).abs() < 0.01);
        w.get_mut(hero)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, 100_054);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        let s = survival(&w);
        assert!(s.appear_every_update && s.range == 71.0 && s.detect == 10_010);
    }

    /// An active, living member besides the hero (in the party's active list, as `CCParty::Add` leaves it), of `level`
    /// and with `abilities`.
    fn member(w: &mut World, level: f32, abilities: &[i32]) -> u32 {
        let area = w.get(w.hero()).unwrap().area;
        let m = w.add(ObjectType::Creature, "m", "m", area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(w, m, crate::game::party::membership::ACTIVE);
        let o = w.get_mut(m).unwrap();
        o.properties.insert(
            (crate::game::creature_update::LEVEL, crate::world::properties::BASE),
            level,
        );
        for a in abilities.iter().copied() {
            o.abilities.give(crate::game::abilities::held::AbilityType::Talent, a);
        }
        w.set_dead_for_test(m, false);
        m
    }

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) keeps a party member's mirror at its property 15 Total
    /// (0x0071E49A), so the tracking test reads its Level, truncated (0x006B87E2), against the threshold (0x006B87EE):
    /// 12.9 is 12, tracked at a threshold of 12; 13 is not.
    #[test]
    fn refresh_creature_attributes_0x0071e300_a_members_level_is_its_property_15() {
        let mut w = World::default();
        let s = Survival {
            detect: 12,
            ..Survival::default()
        };
        let low = member(&mut w, 12.9, &[]);
        let high = member(&mut w, 13.0, &[]);
        for m in [low, high] {
            crate::game::creature_update::refresh_shown_level(&mut w, m);
        }
        assert!(tracked(&w, &s, low));
        assert!(!tracked(&w, &s, high));
    }

    /// A creature `RefreshCreatureAttributes` (0x0071E300) has never refreshed keeps the mirror as made, its Total 0.0
    /// (`CCreatureAttribute` 0x006A96C0): tracked at a threshold of 0 whatever its property 15, at -1 not. Once its update
    /// has refreshed it (`AIUpdate` 0x006BD6D5, every combatant, in the party or not), its level counts: 50 is past 0.
    #[test]
    fn refresh_creature_attributes_0x0071e300_an_outsiders_level_reads_zero_until_refreshed() {
        let (mut w, _, foe) = tracking_world(Vec3::new(5.0, 0.0, 0.0), 50.0);
        let at = |detect| Survival {
            detect,
            ..Survival::default()
        };
        assert!(tracked(&w, &at(0), foe));
        assert!(!tracked(&w, &at(-1), foe));
        crate::game::creature_update::refresh_shown_level(&mut w, foe);
        assert!(!tracked(&w, &at(0), foe));
        assert!(tracked(&w, &at(50), foe));
    }

    /// `~CCCreature` (0x006BAFE0) runs `CCParty::Remove(id, 1)`, which works the tracking out again without the member
    /// (0x00637990): the destroyed member's rank no longer counts, at once.
    #[test]
    fn creature_destructor_0x006bafe0_works_the_tracking_out_again_without_the_member() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 1]);
        let m = member(&mut w, 10.0, &[SURVIVAL_ABILITY + 3]);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert_eq!(survival(&w).rank, 3);
        w.destroy(m);
        assert_eq!(survival(&w).rank, 1);
    }

    /// The best rank is the highest of 100051 to 100054 over the living members (100054 tested first, 0x00631FD0).
    #[test]
    fn the_rank_is_the_highest_survival_rank_among_the_members() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 1]);
        member(&mut w, 10.0, &[SURVIVAL_ABILITY + 2, SURVIVAL_ABILITY + 3]);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert_eq!(survival(&w).rank, 3);
    }

    /// `CCParty::Remove` (0x006377E0) works the tracking out again once the member is out (0x00637990): the best rank
    /// falls back to the members left.
    #[test]
    fn remove_0x006377e0_works_the_tracking_out_again_without_the_member() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 1]);
        let m = member(&mut w, 10.0, &[SURVIVAL_ABILITY + 3]);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert_eq!(survival(&w).rank, 3);
        crate::game::party::membership::set_follower_state(&mut w, m, crate::game::party::membership::AVAILABLE);
        assert_eq!(survival(&w).rank, 1);
    }

    /// A dead member (slot 0x1D0, 0x00631FBE) adds neither its rank, its level nor its Sense Darkspawn.
    #[test]
    fn a_dead_member_adds_nothing() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 1]);
        let m = member(&mut w, 20.0, &[SURVIVAL_ABILITY + 4, SENSE_DARKSPAWN]);
        w.set_dead_for_test(m, true);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        let s = survival(&w);
        assert_eq!((s.rank, s.detect, s.darkspawn), (1, 8, false));
        assert!((s.range - 42.6).abs() < 0.01);
    }

    /// With a rank, +0x428 is the row's DetectLevel plus the members' best level, each truncated (0x00632039, 0x006321E2):
    /// row 2's 0 plus a member's 14.7 that has no Survival itself.
    #[test]
    fn the_threshold_is_detect_level_plus_the_best_truncated_level() {
        let mut w = World::default();
        hero_has(&mut w, 10.9, &[SURVIVAL_ABILITY + 2]);
        member(&mut w, 14.7, &[]);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert_eq!(survival(&w).detect, 14);
    }

    /// With a rank, +0x42C is the rank's row's Range times ranges.gda row 16's PrimaryRange over 100 (0x0063222C).
    #[test]
    fn the_range_is_the_ranks_range_percent_of_primary_range() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 2]);
        assert!((survival(&w).range - 72.0 * 71.0 / 100.0).abs() < 0.001);
    }

    /// With a rank, flag 0x10 is the rank's row's Stealth (0x006321C8): only row 4's in the fixture.
    #[test]
    fn the_every_update_flag_is_the_ranks_stealth() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 3]);
        assert!(!survival(&w).appear_every_update);
        member(&mut w, 10.0, &[SURVIVAL_ABILITY + 4]);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert!(survival(&w).appear_every_update);
    }

    /// Flag 0x20 is any living member's Sense Darkspawn, with a rank or not, and is cleared when none has it
    /// (0x00632048-0x00632063, 0x00632094-0x006320A1).
    #[test]
    fn sense_darkspawn_is_any_living_members() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 2]);
        let m = member(&mut w, 10.0, &[SENSE_DARKSPAWN]);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        let s = survival(&w);
        assert!(s.darkspawn && s.rank == 2);
        w.get_mut(m)
            .unwrap()
            .abilities
            .take(crate::game::abilities::held::AbilityType::Talent, SENSE_DARKSPAWN);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert!(!survival(&w).darkspawn);
    }

    /// With no rank: the threshold -1, the flags but 0x20 cleared and the tracked set (+0x418) emptied (0x006320A7-0x006320CD).
    #[test]
    fn no_rank_clears_the_threshold_the_flags_and_the_tracked_set() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 4]);
        assert!(survival(&w).appear_every_update);
        let hero = w.hero();
        w.tracked = vec![hero + 100];
        w.get_mut(hero)
            .unwrap()
            .abilities
            .take(crate::game::abilities::held::AbilityType::Talent, SURVIVAL_ABILITY + 4);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        let s = survival(&w);
        assert_eq!((s.rank, s.detect, s.appear_every_update), (0, -1, false));
        assert!(w.tracked.is_empty());
    }

    /// With no rank and no Sense Darkspawn the range is 0 (0x006320B0, returning at 0x006320DB).
    #[test]
    fn no_rank_and_no_sense_darkspawn_track_nothing() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 3]);
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .abilities
            .take(crate::game::abilities::held::AbilityType::Talent, SURVIVAL_ABILITY + 3);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert_eq!(survival(&w), Survival::default());
    }

    /// Sense Darkspawn with no rank: row 1's Range over PrimaryRange, the threshold -1, no every-update flag
    /// (0x0063211B-0x00632141).
    #[test]
    fn sense_darkspawn_alone_takes_row_1s_range_and_no_threshold() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[]);
        member(&mut w, 10.0, &[SENSE_DARKSPAWN]);
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        let s = survival(&w);
        assert_eq!(
            (s.rank, s.detect, s.darkspawn, s.appear_every_update),
            (0, -1, true, false)
        );
        assert!((s.range - 60.0 * 71.0 / 100.0).abs() < 0.001);
    }

    /// With a rank the tracked set is left as it is: only the no-rank branch clears it (0x006320AE).
    #[test]
    fn a_rank_keeps_the_tracked_set() {
        let mut w = World::default();
        let hero = w.hero();
        w.tracked = vec![hero + 100];
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 1]);
        assert_eq!(w.tracked, vec![hero + 100]);
    }

    /// Every call works everything out again from 0 (0x00631F35-0x00631F51): a stale stored rank is replaced.
    #[test]
    fn each_refresh_starts_from_nothing() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[SURVIVAL_ABILITY + 2]);
        w.survival.rank = 4;
        w.survival.detect = 99;
        refresh_survival(&mut w, Some(&SURVIVAL_ROWS));
        assert_eq!((survival(&w).rank, survival(&w).detect), (2, 10));
    }

    /// A caller with no tables at hand (a join from the host) takes the rows the first refresh with them kept.
    #[test]
    fn a_refresh_without_tables_uses_the_rows_kept() {
        let mut w = World::default();
        hero_has(&mut w, 10.0, &[]);
        member(&mut w, 10.0, &[SURVIVAL_ABILITY + 3]);
        refresh_survival(&mut w, None);
        let s = survival(&w);
        assert_eq!((s.rank, s.detect), (3, 12));
        assert!((s.range - 85.0 * 71.0 / 100.0).abs() < 0.001);
    }

    /// #213: the tracking test sits inside the leader's branch of 0x006B8540 (bVar3: the perceiver is the party's leader
    /// and the party's range is above 0), so another creature of the party never takes a hostile it cannot see, however
    /// well the party tracks: the leader takes it silently, a follower beside it not at all.
    #[test]
    fn only_the_leader_tracks_a_hostile_out_of_sight() {
        let (mut w, hero, foe) = tracking_world(Vec3::new(20.0, 0.0, 0.0), 8.0);
        let area = w.get(hero).unwrap().area;
        let follower = w.add(ObjectType::Creature, "f", "f", area, Vec3::ZERO);
        w.get_mut(follower).unwrap().state.insert("group", 0);
        hero_has(&mut w, 10.0, &[100_054]);
        perceive(&mut w, BLIND);
        assert!(tracked_by_party(&w, foe) && !perceives(&w, hero, foe));
        assert!(!perceives(&w, follower, foe));
        assert!(
            !events(&mut w)
                .iter()
                .any(|e| e.2 == foe && (e.0 == hero || e.0 == follower))
        );
        // In sight, the follower takes it as anyone does.
        perceive(&mut w, SEE);
        assert!(perceives(&w, follower, foe));

        // A follower's only range is the area query's sphere, its own 30 m (0x006B874B skips the own-range test for
        // any perceiver but the leader): at 40 m, in sight, the follower does not take it; the leader, whose query
        // is the party's 71 m and whose own range is 35 m, takes it silently as tracked.
        let (mut w, hero, foe) = tracking_world(Vec3::new(40.0, 0.0, 0.0), 8.0);
        let area = w.get(hero).unwrap().area;
        let follower = w.add(ObjectType::Creature, "f", "f", area, Vec3::ZERO);
        w.get_mut(follower).unwrap().state.insert("group", 0);
        hero_has(&mut w, 10.0, &[100_054]);
        perceive(&mut w, SEE);
        assert!(tracked_by_party(&w, foe) && !perceives(&w, hero, foe));
        assert!(!perceives(&w, follower, foe));
        assert!(!events(&mut w).iter().any(|e| e.2 == foe && e.0 == hero));
        w.get_mut(foe).unwrap().position = Vec3::new(29.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        assert!(perceives(&w, follower, foe));
    }

    #[test]
    fn survival_tracks_trackable_creatures_by_level_past_range_and_sight_for_the_leader() {
        // Survival 1 at level 10: Level 8 or less, out to 42.6 m, with no sight (BLIND), and silently.
        let (mut w, hero, foe) = tracking_world(Vec3::new(50.0, 0.0, 0.0), 8.0);
        hero_has(&mut w, 10.0, &[100_051]);
        perceive(&mut w, BLIND);
        assert!(!tracked_by_party(&w, foe)); // beyond 42.6 m
        w.get_mut(foe).unwrap().position = Vec3::new(40.0, 0.0, 0.0);
        perceive(&mut w, BLIND);
        assert!(tracked_by_party(&w, foe));
        assert!(!events(&mut w).iter().any(|e| e.0 == hero));
        // Kept while tracked even between 30 and 42.6 m, as it is let go at 60 only when untracked.
        perceive(&mut w, BLIND);
        assert!(events(&mut w).is_empty());

        // The level is the one the interface last showed (0x006B87DD): 0.0 for a hostile no update has refreshed, so Level 9
        // is tracked at rank 1 until its refresh shows its 9, past the threshold 8; one not Trackable is never tracked.
        let (mut w, _hero, foe) = tracking_world(Vec3::new(40.0, 0.0, 0.0), 9.0);
        hero_has(&mut w, 10.0, &[100_051]);
        perceive(&mut w, BLIND);
        assert!(tracked_by_party(&w, foe));
        crate::game::creature_update::refresh_shown_level(&mut w, foe);
        perceive(&mut w, BLIND);
        assert!(!tracked_by_party(&w, foe));
        let (mut w, _hero, foe) = tracking_world(Vec3::new(40.0, 0.0, 0.0), 8.0);
        hero_has(&mut w, 10.0, &[100_051]);
        w.get_mut(foe).unwrap().state.insert("can_be_tracked", 0);
        perceive(&mut w, BLIND);
        assert!(!tracked_by_party(&w, foe));
        // Every rank tracks a hostile no update has refreshed, whatever its Level (its shown level is 0.0, 0x006B87DD).
        /// Fixture: a rank's ability and a hostile's level, each tracked.
        const CASES: [(i32, f32); 4] = [(100_052, 10.0), (100_052, 11.0), (100_053, 12.0), (100_054, 60.0)];
        for (ability, level) in CASES {
            let tracked = true;
            let (mut w, _hero, foe) = tracking_world(Vec3::new(40.0, 0.0, 0.0), level);
            hero_has(&mut w, 10.0, &[ability]);
            perceive(&mut w, BLIND);
            assert_eq!(tracked_by_party(&w, foe), tracked, "{ability} {level}");
        }
    }

    /// 0x00478290 hands the tracking test (0x006B87DD) a party member's Attributes[15] float as it is, its Level
    /// total, and `_ftol` (0x008E34F0) truncates it before the compare with the threshold (0x006B87EE): at Survival 1 and
    /// the leader's level 10 (threshold 8), a member of total 8.9 is tracked and one of 9.0 is not; the read changes
    /// no total.
    #[test]
    fn a_members_level_total_is_read_as_is_and_truncated() {
        for (level, tracked) in [(8.9, true), (9.0, false)] {
            let (mut w, _hero, member) = tracking_world(Vec3::new(40.0, 0.0, 0.0), level);
            crate::game::party::membership::set_follower_state(&mut w, member, crate::game::party::membership::ACTIVE);
            crate::game::creature_update::refresh_shown_level(&mut w, member);
            hero_has(&mut w, 10.0, &[100_051]);
            assert_eq!(survival(&w).detect, 8);
            perceive(&mut w, BLIND);
            assert_eq!(tracked_by_party(&w, member), tracked, "{level}");
            assert_eq!(
                crate::world::properties::property(
                    &w,
                    member,
                    crate::game::creature_update::LEVEL,
                    crate::world::properties::TOTAL
                ),
                level
            );
        }
    }

    #[test]
    fn sense_darkspawn_tracks_race_7_at_42_6_m() {
        let (mut w, hero, ogre) = tracking_world(Vec3::new(40.0, 0.0, 0.0), 30.0);
        let area = w.get(ogre).unwrap().area;
        let other = w.add(ObjectType::Creature, "e", "e", area, Vec3::new(41.0, 0.0, 0.0));
        w.get_mut(other).unwrap().state.insert("group", 1);
        w.get_mut(ogre).unwrap().state.insert("race", 7);
        hero_has(&mut w, 5.0, &[4050]);
        let s = survival(&w);
        assert!(s.darkspawn && s.rank == 0 && (s.range - 42.6).abs() < 0.01);
        perceive(&mut w, BLIND);
        assert!(tracked_by_party(&w, ogre));
        assert!(!tracked_by_party(&w, other) && !perceives(&w, hero, other));
    }

    #[test]
    fn survival_4_raises_appear_for_a_seen_stealthed_every_update() {
        let (mut w, hero, foe) = tracking_world(Vec3::new(5.0, 0.0, 0.0), 1.0);
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        hero_has(&mut w, 1.0, &[100_054]);
        perceive(&mut w, SEE);
        perceive(&mut w, SEE);
        let to_hero: Vec<_> = events(&mut w)
            .into_iter()
            .filter(|e| e.0 == hero && e.1 == APPEAR)
            .collect();
        assert_eq!(to_hero.len(), 2);
        assert_eq!(to_hero[0].3, vec![1, 1, 0, 1]);
    }

    #[test]
    fn the_tracking_is_stored_and_worked_out_again_only_where_the_exe_does() {
        // 0x00631F30's six callers (COMBAT.md, "When 0x00631F30 runs"); nothing else refreshes it, a level-up not.
        let (mut w, hero, _) = tracking_world(Vec3::new(40.0, 0.0, 0.0), 8.0);
        hero_has(&mut w, 10.0, &[100_051]);
        assert_eq!(survival(&w).detect, 8);
        // A level-up is not a caller: the stored threshold stays what it was.
        w.get_mut(hero)
            .unwrap()
            .properties
            .insert((15, crate::world::properties::BASE), 12.0);
        assert_eq!(survival(&w).detect, 8);
        // AddAbility (253) is one: the level is read again.
        {
            let mut f = crate::scripting::commands::Functions::new(&mut w);
            f.data = Some(&SURVIVAL_ROWS);
            let ops = vec![
                Op::Const(I(0)),
                Op::Const(I(100_052)),
                Op::Const(O(hero)),
                Op::Action {
                    command: ADD_ABILITY,
                    args: 3,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("t", ops));
            let mut m = crate::scripting::machine::Machine::default();
            m.caller = hero;
            m.run(&script, &mut f).unwrap();
        }
        let s = survival(&w);
        assert_eq!((s.rank, s.detect), (2, 12));
        // The death of a member that is in the party, and its revive, are callers.
        let set_health = |w: &mut World, health: f32| {
            let mut f = crate::scripting::commands::Functions::new(w);
            f.data = Some(&SURVIVAL_ROWS);
            f.set_property(hero, crate::game::combat::HEALTH, crate::game::combat::CURRENT, health);
        };
        set_health(&mut w, 0.0);
        assert_eq!(survival(&w).rank, 0);
        set_health(&mut w, 5.0);
        assert_eq!(survival(&w).rank, 2);
    }

    /// The party's tracking is the leader's knowing where a creature is, not its perceiving it: the creature goes in the
    /// party's tracked set (0x006B1120 on party +0x418, 0x006B8971), the leader's own list (+0xC18) stays without it,
    /// no APPEAR is raised, and it is perceived once it is in the leader's own range. Seen in vanilla: a sleeping
    /// neutral 40 m away, tracked by Survival, is not in the hero's `IsPerceiving`.
    #[test]
    fn a_creature_the_party_tracks_is_not_perceived_by_the_leader_until_in_its_own_range() {
        let (mut w, hero, foe) = tracking_world(Vec3::new(40.0, 0.0, 0.0), 8.0);
        hero_has(&mut w, 10.0, &[100_054]);
        perceive(&mut w, SEE);
        assert!(tracked_by_party(&w, foe) && !perceives(&w, hero, foe));
        assert!(events(&mut w).is_empty());
        // The set is made afresh each pass: out of the party's range it is let go.
        w.get_mut(foe).unwrap().position = Vec3::new(75.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        assert!(!tracked_by_party(&w, foe));
        // In the leader's own range it is perceived, with its APPEAR.
        w.get_mut(foe).unwrap().position = Vec3::new(20.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        assert!(perceives(&w, hero, foe));
    }

    #[test]
    fn a_creature_out_of_the_perceivers_rooms_view_is_let_go() {
        // IsStillPerceived (0x006A8D60) asks `CRoom::SeesRoom` first: out of the rooms' view, lost within 60 m.
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        assert!(perceives(&w, me, foe));
        events(&mut w);
        let blind_rooms: &dyn Fn(&World, u32, u32) -> bool = &|_, a, b| a == b;
        perceive_with(&mut w, blind_rooms, SEE);
        assert!(!perceives(&w, me, foe));
        assert!(events(&mut w).iter().any(|e| e.0 == me && e.1 == DISAPPEAR));
    }

    /// +0xB80 (0x006B3291, 0x006B8C2F): an active party member's taking a creature in marks it seen by the party; the
    /// controlled creature's losing it clears the mark; a creature taken by one outside the party is not marked.
    #[test]
    fn the_party_marks_what_it_perceives() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        assert!(perceives(&w, me, foe) && !w.get(foe).unwrap().creature.seen_by_party);
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut w, me, crate::game::party::membership::ACTIVE);
        w.party_state.selection.put(&[me]);
        perceive(&mut w, SEE);
        assert!(w.get(foe).unwrap().creature.seen_by_party);
        w.get_mut(foe).unwrap().position = Vec3::new(90.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        assert!(!perceives(&w, me, foe));
        assert!(!w.get(foe).unwrap().creature.seen_by_party);
    }

    #[test]
    fn a_non_combatant_raises_and_hears_no_appear_unless_the_other_is_in_the_party() {
        // UpdatePerception is skipped for `Combatant` 1 (0x006BE4B0), and SendPerceptionAppear (0x006AFCF0) sends nothing
        // when either has it, the other not being an active party member, nor when the perceiver switched type 25 off.
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("combatant", 1);
        perceive(&mut w, SEE);
        assert!(perceives(&w, me, foe), "kept in the list all the same");
        assert!(events(&mut w).iter().all(|e| e.1 != APPEAR));
        let (mut w, _, me, _) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(me).unwrap().disabled_events.insert(APPEAR);
        perceive(&mut w, SEE);
        assert!(events(&mut w).iter().all(|e| e.0 != me));
    }

    #[test]
    fn disappear_is_suppressed_for_a_non_combatant_not_in_the_party_and_by_the_gate() {
        // 0x006B8B3B-0x006B8B88: not built for a lost creature that is not ACTIVE in the party when the perceiver's or
        // its own `Combatant` (+0xBD4) is 1, nor when the perceiver has type 26 switched off (0x00698490).
        let lose = |change: &dyn Fn(&mut World, u32, u32)| {
            let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
            perceive(&mut w, SEE);
            events(&mut w);
            change(&mut w, me, foe);
            w.get_mut(foe).unwrap().position = Vec3::new(60.0, 0.0, 0.0);
            perceive(&mut w, SEE);
            let lost = !perceives(&w, me, foe);
            (lost, events(&mut w).iter().any(|e| e.0 == me && e.1 == DISAPPEAR))
        };
        assert_eq!(lose(&|_, _, _| {}), (true, true));
        assert_eq!(
            lose(&|w, _, foe| {
                w.get_mut(foe).unwrap().state.insert("combatant", 1);
            }),
            (true, false)
        );
        assert_eq!(
            lose(&|w, me, _| {
                w.get_mut(me).unwrap().state.insert("combatant", 1);
            }),
            // The perceiver's own `Combatant` 1 keeps UpdatePerception from running at all (0x006BE4B0), so its list
            // stands; the test inside DISAPPEAR for it is unreachable once that gate is in.
            (false, false)
        );
        assert_eq!(
            lose(&|w, me, _| {
                w.get_mut(me).unwrap().disabled_events.insert(DISAPPEAR);
            }),
            (true, false)
        );
    }

    /// `Distance2D` (0x0067A000) is the root of dx² + dy², the difference's lanes 0 and 1 (0x0067A01D, 0x0067A021).
    #[test]
    fn distance_2d_is_the_ground_distance() {
        assert_eq!(distance_2d(Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0)), 5.0);
        assert_eq!(distance_2d(Vec3::new(1.0, 2.0, 0.0), Vec3::new(-2.0, -2.0, 0.0)), 5.0);
        assert_eq!(distance_2d(Vec3::new(7.0, -1.0, 0.0), Vec3::new(7.0, -1.0, 0.0)), 0.0);
    }

    /// The z term is 0 squared (`FLDZ`, 0x0067A02D to 0x0067A031): height never counts.
    #[test]
    fn distance_2d_ignores_height() {
        assert_eq!(distance_2d(Vec3::new(2.0, 3.0, 0.0), Vec3::new(2.0, 3.0, 100.0)), 0.0);
        assert_eq!(
            distance_2d(Vec3::new(0.0, 0.0, -50.0), Vec3::new(3.0, 4.0, 1000.0)),
            5.0
        );
    }

    /// Each difference is squared (0x0067A025, 0x0067A029), so the order of the points does not matter.
    #[test]
    fn distance_2d_is_symmetric() {
        let (a, b) = (Vec3::new(1.25, -7.5, 3.0), Vec3::new(-40.0, 12.125, -9.0));
        assert_eq!(distance_2d(a, b), distance_2d(b, a));
    }

    /// The sum of the exact squares is stored as a float (0x0067A033) before its root, which is stored as a float too
    /// (0x0067A040): 4097² + 1.5² = 16785411.25 rounds to 16785412, whose root rounds up to 4097 + 1/2048. Each square
    /// rounded to a float first (4097² to 16785408) would give a sum of 16785410 and a distance of 4097.0.
    #[test]
    fn distance_2d_rounds_the_exact_sum_once_then_the_root() {
        assert_eq!(
            distance_2d(Vec3::new(0.0, 0.0, 0.0), Vec3::new(4097.0, 1.5, 0.0)),
            4097.0 + 1.0 / 2048.0
        );
    }

    /// A sum past a float's range is infinite once stored (0x0067A033), though the difference fits a float.
    #[test]
    fn distance_2d_overflows_to_infinity() {
        assert_eq!(
            distance_2d(Vec3::new(0.0, 0.0, 0.0), Vec3::new(3e19, 0.0, 0.0)),
            f32::INFINITY
        );
    }

    /// A NaN in x or y gives NaN, which no "closer than" test passes (CanPerceive's `JP`, 0x006A2C9B); z is never read.
    #[test]
    fn distance_2d_nan_in_the_plane_only() {
        assert!(distance_2d(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)).is_nan());
        assert!(distance_2d(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, f32::NAN, 0.0)).is_nan());
        assert_eq!(
            distance_2d(Vec3::new(0.0, 0.0, f32::NAN), Vec3::new(3.0, 4.0, 0.0)),
            5.0
        );
    }

    /// TriggerPerception's `CanPerceive` (0x006A2BB0) takes the other only strictly under 60.0 (0x006A2C8D) by
    /// `Distance2D`: however far above, within it on the ground is in; 60 on the ground is out.
    #[test]
    fn trigger_perception_measures_60_on_the_ground_alone() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(59.0, 0.0, 200.0));
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(1)]);
        let (mut w, _, me, foe) = setup(1, Vec3::new(36.0, 48.0, 0.0));
        assert_eq!(call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), [I(0)]);
        assert!(!perceives(&w, me, foe));
    }

    /// `CCCreature::IsStillPerceived` (0x006A8D60) in the perception update: one perceived is kept under `KEEP_RANGE` by
    /// `Distance2D` whatever the height, and lost at exactly that distance on the ground.
    #[test]
    fn staying_perceived_measures_keep_range_on_the_ground() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        events(&mut w);
        w.get_mut(foe).unwrap().position = Vec3::new(36.0, 47.0, -300.0);
        perceive(&mut w, SEE);
        assert!(events(&mut w).is_empty() && perceives(&w, me, foe));
        w.get_mut(foe).unwrap().position = Vec3::new(36.0, 48.0, 0.0);
        assert_eq!(distance_2d(Vec3::ZERO, Vec3::new(36.0, 48.0, 0.0)), KEEP_RANGE);
        perceive(&mut w, SEE);
        assert_eq!(
            events(&mut w),
            [(me, DISAPPEAR, foe, vec![1]), (foe, DISAPPEAR, me, vec![1])]
        );
    }

    /// `IsStillPerceived` (0x006A8D60) with its third argument 0 compares `Distance2D` with the perceiver's own range,
    /// strictly (0x006A8E5C-0x006A8E65): height does not count, and exactly the range is out.
    #[test]
    fn still_perceived_in_own_range_by_the_ground_distance() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.set_range(20.0);
        w.get_mut(foe).unwrap().position = Vec3::new(12.0, 16.0, 500.0);
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, SEE));
        w.get_mut(foe).unwrap().position = Vec3::new(11.0, 16.0, 500.0);
        assert!(still_perceived_in_own_range(&w, me, foe, SEE, SEE));
    }

    /// `IsStillPerceived` (0x006A8D60) answers 0 for a perceiver in no area (0x006A8D78) or in no room (0x006A8D83), the
    /// other within its range and in sight.
    #[test]
    fn is_still_perceived_0x006a8d60_needs_the_perceivers_area_and_room() {
        let (mut w, _, me, foe) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        assert!(still_perceived_in_own_range(&w, me, foe, SEE, SEE));
        let no_room_of_mine: &dyn Fn(&World, u32, u32) -> bool = &|_, a, b| !(a == me && b == me);
        assert!(!still_perceived_in_own_range(&w, me, foe, no_room_of_mine, SEE));
        /// Fixture: an area id no object has.
        const NO_AREA: u32 = 99_999;
        for c in [me, foe] {
            w.get_mut(c).unwrap().area = NO_AREA;
        }
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, SEE));
    }

    /// The other must exist (`GetCreatureById`, 0x006A8D9C) and be in the perceiver's area (+0x254, 0x006A8DAE).
    #[test]
    fn is_still_perceived_0x006a8d60_needs_the_other_in_the_perceivers_area() {
        let (mut w, _, me, foe) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        /// Fixture: an id no object has.
        const NOBODY: u32 = 99_999;
        assert!(!still_perceived_in_own_range(&w, me, NOBODY, SEE, SEE));
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.get_mut(foe).unwrap().area = elsewhere;
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, SEE));
    }

    /// The perceiver's room must see the other's (`CRoom::SeesRoom` 0x00A285D0, 0x006A8DC4), with either argument: within
    /// range and with a clear ray it is lost all the same.
    #[test]
    fn is_still_perceived_0x006a8d60_needs_the_others_room_seen() {
        let (w, _, me, foe) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        let own_room_only: &dyn Fn(&World, u32, u32) -> bool = &|_, a, b| a == b;
        assert!(!still_perceived_in_own_range(&w, me, foe, own_room_only, SEE));
    }

    /// A dead perceiver (slot 0x1D0, 0x006A8DD8) perceives no one still.
    #[test]
    fn is_still_perceived_0x006a8d60_a_dead_perceiver_perceives_no_one() {
        let (mut w, _, me, foe) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        w.set_dead_for_test(me, true);
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, SEE));
    }

    /// The other must be active (slot 0x6C, 0x006A8DEB) and alive (slot 0x1D0, 0x006A8DFF).
    #[test]
    fn is_still_perceived_0x006a8d60_needs_the_other_active_and_alive() {
        let (mut w, _, me, foe) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().active = false;
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, SEE));
        w.get_mut(foe).unwrap().active = true;
        w.set_dead_for_test(foe, true);
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, SEE));
    }

    /// With its third argument 1 the range is the fixed `KEEP_RANGE` (0x00ADEF18, 0x006A8E4C), whatever the perceiver's
    /// own: one perceived at 40 m by a perceiver whose own range is 20 stays perceived.
    #[test]
    fn is_still_perceived_0x006a8d60_keeps_to_keep_range_past_the_own_range() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.set_range(20.0);
        perceive(&mut w, SEE);
        assert!(perceives(&w, me, foe));
        events(&mut w);
        w.get_mut(foe).unwrap().position = Vec3::new(40.0, 0.0, 0.0);
        perceive(&mut w, SEE);
        assert!(perceives(&w, me, foe));
        assert!(events(&mut w).iter().all(|e| !(e.0 == me && e.1 == DISAPPEAR)));
    }

    /// `IsStealthedHostileTo` (0x006A44D0, 0x006A8E79): a stealthed hostile is not still perceived, a stealthed friend is.
    #[test]
    fn is_still_perceived_0x006a8d60_loses_a_stealthed_hostile_not_a_friend() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, SEE));
        let (mut w, _, me, friend) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(friend).unwrap().state.insert("stealth", 1);
        assert!(still_perceived_in_own_range(&w, me, friend, SEE, SEE));
    }

    /// With its third argument 1 no line of sight is asked (0x006A8E8E): a hostile perceived stays so with every ray blocked.
    #[test]
    fn is_still_perceived_0x006a8d60_asks_no_ray_with_its_third_argument_1() {
        let (mut w, _, me, foe) = setup(1, Vec3::new(10.0, 0.0, 0.0));
        perceive(&mut w, SEE);
        assert!(perceives(&w, me, foe));
        events(&mut w);
        perceive(&mut w, BLIND);
        assert!(perceives(&w, me, foe));
        assert!(events(&mut w).is_empty());
    }

    /// With its third argument 0 the ray between the eyes must be clear (`CCArea::LineOfSight` 0x0067C3F0 at 0x006A8ECB):
    /// within range, in view, a blocked ray answers 0.
    #[test]
    fn is_still_perceived_0x006a8d60_needs_a_clear_ray_with_its_third_argument_0() {
        let (w, _, me, foe) = setup(0, Vec3::new(10.0, 0.0, 0.0));
        assert!(still_perceived_in_own_range(&w, me, foe, SEE, SEE));
        assert!(!still_perceived_in_own_range(&w, me, foe, SEE, BLIND));
    }

    /// Every room in view, every sight clear.
    fn see(_: &World, _: u32, _: u32) -> bool {
        true
    }

    /// Every room seen from every room: no branch of the creature tree is passed by.
    fn rooms(_: &World, _: u32) -> crate::world::rooms::RoomMask {
        crate::world::rooms::RoomMask::ALL
    }

    /// One frame's perception, every creature at its turn by id.
    fn perceive_all(w: &mut World) {
        let Some(frame) = begin_perception(w, &see, &rooms) else {
            return;
        };
        for id in w.ids() {
            perceive_one(
                w,
                &frame,
                id,
                Some(&test_globals()),
                Senses {
                    view: &see,
                    rooms: &rooms,
                    sight: &see,
                },
            );
        }
    }

    /// A party member (state `follower_state` 1, the party's ACTIVE) of group 0 at the origin and a creature of group 1, which
    /// the default matrix makes hostile to it, `at`.
    fn member_and_foe(at: Vec3) -> (World, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, me, 1);
        let foe = crate::test_support::creature(&mut w, area, 1, at);
        (w, me, foe)
    }

    /// `UpdatePerception` 0x006B8AB8: every id on the pending list that is still a creature gets its APPEAR (int 2 = 1), before
    /// the lost are let go (0x006B8AAF, then the walk at 0x006B8B0A): one lost in the same update hears APPEAR, then DISAPPEAR.
    #[test]
    fn update_perception_announces_a_pending_creature_before_it_is_lost() {
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let other = crate::test_support::creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        perceive_all(&mut w);
        crate::test_support::events(&mut w);
        // SetGroupHostility(0, 2, TRUE), then `other` into group 2 (SetGroupId): it goes on `me`'s pending list.
        crate::test_support::call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
        crate::test_support::call(&mut w, me, SET_GROUP_ID, &[O(other), I(2)]);
        // And it walks off past the 60 m kept range (0x006A8E65) before `me`'s next update.
        w.get_mut(other).unwrap().position = Vec3::new(70.0, 0.0, 0.0);
        perceive_all(&mut w);
        let mine: Vec<_> = crate::test_support::events(&mut w)
            .into_iter()
            .filter(|e| e.0 == me)
            .collect();
        assert_eq!(
            mine,
            [(me, APPEAR, other, vec![1, 0, 1, 0]), (me, DISAPPEAR, other, vec![1])]
        );
    }

    /// `UpdatePerception` 0x006B8AE1: the lost are walked in the perceived set's order, a `std::set` of ids, so several lost in
    /// one update reach the script in ascending id, whatever the order they were perceived in (0x006B8CBB, the walk's next).
    #[test]
    fn update_perception_loses_several_in_ascending_id() {
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let low = crate::test_support::creature(&mut w, area, 0, Vec3::new(70.0, 0.0, 0.0));
        let high = crate::test_support::creature(&mut w, area, 0, Vec3::new(0.0, 70.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.replace([high, low]);
        perceive_all(&mut w);
        let lost: Vec<u32> = crate::test_support::events(&mut w)
            .into_iter()
            .filter(|e| e.0 == me && e.1 == DISAPPEAR)
            .map(|e| e.2)
            .collect();
        assert_eq!(lost, [low, high]);
    }

    /// `AddPerceived` 0x006B3240 puts the id in a `std::set<uint>`: ascending, whatever the order perceived in.
    #[test]
    fn add_perceived_keeps_the_set_in_ascending_id() {
        let (mut w, area) = crate::test_support::world();
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let low = crate::test_support::creature(&mut w, area, 0, Vec3::new(70.0, 0.0, 0.0));
        let high = crate::test_support::creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        perceive_all(&mut w);
        assert_eq!(
            w.get(me).unwrap().creature.perception.perceived().collect::<Vec<_>>(),
            [high]
        );
        w.get_mut(low).unwrap().position = Vec3::new(6.0, 0.0, 0.0);
        perceive_all(&mut w);
        let set: Vec<u32> = w.get(me).unwrap().creature.perception.perceived().collect();
        assert!(set.contains(&low) && set.windows(2).all(|p| p[0] < p[1]));
    }

    /// `UpdatePerception` 0x006B8BCA: DISAPPEAR's int 0 is `IsHostileTo` of the lost one as it is then, 0 for a creature that no
    /// longer exists (0x006B8B4F: the id resolves to none; `IsCreatureHostile` 0x0064B900 answers 0 for a null one).
    #[test]
    fn update_perception_reports_a_destroyed_hostile_as_not_hostile() {
        let (mut w, me, foe) = member_and_foe(Vec3::new(5.0, 0.0, 0.0));
        perceive_all(&mut w);
        crate::test_support::events(&mut w);
        assert!(w.get(me).unwrap().creature.perception.perceives(foe));
        w.destroy(foe);
        perceive_all(&mut w);
        assert_eq!(crate::test_support::events(&mut w), [(me, DISAPPEAR, foe, vec![0])]);
    }

    /// `UpdatePerception` 0x006B8C00: only a creature lost for its stealth alone (every other test of `IsStillPerceived`
    /// 0x006A8D60 passed, within 60 m, 0x006A8E79) arms the stealth countdown; a stealthed hostile lost for its distance does
    /// not, and the countdown is zeroed as no stealthed hostile was met (0x006B8CFC).
    #[test]
    fn update_perception_arms_the_stealth_countdown_only_for_one_lost_to_stealth() {
        for (x, armed) in [(5.0, true), (70.0, false)] {
            let (mut w, me, foe) = member_and_foe(Vec3::new(x, 0.0, 0.0));
            w.get_mut(me).unwrap().creature.perception.replace([foe]);
            w.get_mut(foe).unwrap().state.insert("stealth", 1);
            perceive_all(&mut w);
            let countdown = w.get(me).unwrap().creature.perception.stealth_countdown_ms;
            assert_eq!(countdown > 0.0, armed, "a stealthed hostile lost at {x} m");
            assert!(!w.get(me).unwrap().creature.perception.perceives(foe));
        }
    }

    /// `FindPerceptionNewcomers` 0x006B8952: a stealthed hostile newcomer in sight, the countdown run out, raises APPEAR through
    /// `SendPerceptionAppear(cand, 0, flag)`, whose int 0 is the perceiver's hostility (0x006AFDAE): 1 here, as only a hostile
    /// takes this path (0x006B887A), and int 1 its stealth (+0x7F0), while it stays out of the perceived set (0x006B890D).
    #[test]
    fn find_perception_newcomers_tells_a_stealthed_hostile_as_hostile() {
        let (mut w, me, foe) = member_and_foe(Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        perceive_all(&mut w);
        let mine: Vec<_> = crate::test_support::events(&mut w)
            .into_iter()
            .filter(|e| e.0 == me)
            .collect();
        assert_eq!(mine, [(me, APPEAR, foe, vec![1, 1, 0, 0])]);
        assert!(!w.get(me).unwrap().creature.perception.perceives(foe));
    }

    /// `AddPerceived` (0x006B3240) marks what an active party member takes in as seen by the party (0x006B328B, the other there
    /// 0x006B328F) whether or not it was put in the set: TriggerPerception (166) on a stealthed hostile skips the insert
    /// (0x006B324D) and still marks it, so its selection ring is drawn.
    #[test]
    fn add_perceived_0x006b3240_marks_a_stealthed_hostile_seen_by_the_party() {
        let (mut w, me, foe) = member_and_foe(Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        crate::test_support::set_health(&mut w, me, 10.0);
        crate::test_support::set_health(&mut w, foe, 10.0);
        assert_eq!(
            crate::test_support::call(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]),
            [I(1)]
        );
        assert!(!w.get(me).unwrap().creature.perception.perceives(foe));
        assert!(w.get(foe).unwrap().creature.seen_by_party);
    }

    /// `FindPerceptionNewcomers` 0x006B87A9: a candidate that is not Trackable is never tracked by the party's leader, Sense
    /// Darkspawn or no; the level (0x006B87EE) and the darkspawn tests (0x006B8805 the race, 0x006B880F the party's flag 0x20)
    /// are reached only past it. Out of the leader's own range (0x006B879B) and of sight, a darkspawn is held in the party's
    /// tracked set only while it may be tracked (0x006B895F).
    #[test]
    fn find_perception_newcomers_tracks_only_a_trackable_darkspawn() {
        fn blind(_: &World, _: u32, _: u32) -> bool {
            false
        }
        for trackable in [1, 0] {
            let (mut w, area) = crate::test_support::world();
            let hero = w.hero();
            w.get_mut(hero).unwrap().active = true;
            crate::test_support::set_health(&mut w, hero, 10.0);
            let ogre = crate::test_support::creature(&mut w, area, 1, Vec3::new(40.0, 0.0, 0.0));
            crate::test_support::set_health(&mut w, ogre, 10.0);
            w.get_mut(ogre).unwrap().state.insert("race", 7);
            w.get_mut(ogre).unwrap().state.insert("can_be_tracked", trackable);
            w.survival = Survival {
                range: 45.0,
                darkspawn: true,
                ..Survival::default()
            };
            let Some(frame) = begin_perception(&mut w, &see, &rooms) else {
                panic!("no frame")
            };
            perceive_one(
                &mut w,
                &frame,
                hero,
                Some(&test_globals()),
                Senses {
                    view: &see,
                    rooms: &rooms,
                    sight: &blind,
                },
            );
            assert_eq!(w.tracked.contains(&ogre), trackable == 1, "Trackable {trackable}");
        }
    }

    /// Fixture: the perceivers' own perception range in the newcomer tests, in metres.
    const OWN_RANGE: f32 = 10.0;
    /// Fixture: the party's Survival range in the newcomer tests, in metres.
    const SURVIVAL_RANGE: f32 = 45.0;

    /// The hero (the party's leader, group 0, alive and active) at the origin of an area with [`OWN_RANGE`], and the
    /// party's tracking `survival`.
    fn newcomer_leader(survival: Survival) -> (World, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let h = w.get_mut(hero).unwrap();
        h.active = true;
        h.state.insert("group", 0);
        h.creature.perception.set_range(OWN_RANGE);
        crate::test_support::set_health(&mut w, hero, 10.0);
        w.survival = survival;
        (w, area, hero)
    }

    /// A living creature of `group` at `at`, with [`OWN_RANGE`].
    fn newcomer(w: &mut World, area: u32, group: i32, at: Vec3) -> u32 {
        let c = crate::test_support::creature(w, area, group, at);
        w.get_mut(c).unwrap().creature.perception.set_range(OWN_RANGE);
        crate::test_support::set_health(w, c, 10.0);
        c
    }

    /// `id`'s perception at its turn of one frame, every room seen, hostiles' sight answered by `sight`.
    fn scan(w: &mut World, id: u32, sight: &dyn Fn(&World, u32, u32) -> bool) {
        let Some(frame) = begin_perception(w, &see, &rooms) else {
            panic!("no frame")
        };
        perceive_one(
            w,
            &frame,
            id,
            Some(&test_globals()),
            Senses {
                view: &see,
                rooms: &rooms,
                sight,
            },
        );
    }

    /// `id`'s APPEARs, as (object, ints).
    fn appears(w: &mut World, id: u32) -> Vec<(u32, Vec<i32>)> {
        crate::test_support::events(w)
            .into_iter()
            .filter(|e| e.0 == id && e.1 == APPEAR)
            .map(|e| (e.2, e.3))
            .collect()
    }

    /// The party's tracking with the Survival range and `detect` as the Level threshold.
    fn tracking(detect: i32) -> Survival {
        Survival {
            range: SURVIVAL_RANGE,
            detect,
            ..Survival::default()
        }
    }

    /// `FindPerceptionNewcomers` (0x006B8540) clears the party's tracked set (+0x418, 0x006B8619) at the leader's pass with
    /// a Survival range only: with no range (0x006B85CF), or at another creature's pass, the set is left as it is.
    #[test]
    fn find_perception_newcomers_0x006b8540_clears_the_tracked_set_at_the_leaders_pass() {
        let gone = 0x7777;
        let (mut w, _, hero) = newcomer_leader(tracking(-1));
        w.tracked = vec![gone];
        scan(&mut w, hero, SEE);
        assert!(w.tracked.is_empty(), "the leader with a Survival range");
        let (mut w, _, hero) = newcomer_leader(Survival::default());
        w.tracked = vec![gone];
        scan(&mut w, hero, SEE);
        assert_eq!(w.tracked, [gone], "the leader with no Survival range");
        let (mut w, area, _) = newcomer_leader(tracking(-1));
        let other = newcomer(&mut w, area, 0, Vec3::new(0.0, 3.0, 0.0));
        w.tracked = vec![gone];
        scan(&mut w, other, SEE);
        assert_eq!(w.tracked, [gone], "another creature's pass");
    }

    /// `FindPerceptionNewcomers` (0x006B8540) queries the area out to the Survival range for the leader that has one
    /// (0x006B85E1), else out to the perceiver's own range (0x006B862B): a trackable hostile at 40 m is tracked inside the
    /// Survival range, one at 50 m is not met; with no Survival range, a friend at 8 m is met and one at 12 m is not.
    #[test]
    fn find_perception_newcomers_0x006b8540_queries_out_to_the_survival_or_the_own_range() {
        for (x, held) in [(40.0, true), (50.0, false)] {
            let (mut w, area, hero) = newcomer_leader(tracking(0));
            let foe = newcomer(&mut w, area, 1, Vec3::new(x, 0.0, 0.0));
            scan(&mut w, hero, BLIND);
            assert_eq!(w.tracked.contains(&foe), held, "a hostile at {x} m");
        }
        for (x, met) in [(8.0, true), (12.0, false)] {
            let (mut w, area, hero) = newcomer_leader(Survival::default());
            let friend = newcomer(&mut w, area, 0, Vec3::new(x, 0.0, 0.0));
            scan(&mut w, hero, SEE);
            assert_eq!(perceives(&w, hero, friend), met, "a friend at {x} m");
        }
    }

    /// `FindPerceptionNewcomers` (0x006B8540) never takes the perceiver itself (0x006B882D) nor one it perceives already
    /// (0x006B8845): no APPEAR for either.
    #[test]
    fn find_perception_newcomers_0x006b8540_takes_neither_itself_nor_one_perceived() {
        let (mut w, area, _) = newcomer_leader(Survival::default());
        let me = newcomer(&mut w, area, 0, Vec3::new(0.0, 1.0, 0.0));
        let friend = newcomer(&mut w, area, 0, Vec3::new(3.0, 1.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.replace([friend]);
        scan(&mut w, me, SEE);
        let told: Vec<u32> = appears(&mut w, me).into_iter().map(|e| e.0).collect();
        assert!(!told.contains(&me) && !told.contains(&friend), "{told:?}");
        let set: Vec<u32> = w.get(me).unwrap().creature.perception.perceived().collect();
        assert!(set.contains(&friend) && !set.contains(&me));
        assert_eq!(set.iter().filter(|&&p| p == friend).count(), 1);
    }

    /// `FindPerceptionNewcomers` (0x006B8540) for a perceiver not the leader skips the distance and tracking tests
    /// (0x006B874B): all it meets is in range, and nothing goes in the tracked set, however well the party tracks; a
    /// hostile out of sight is then only skipped.
    #[test]
    fn find_perception_newcomers_0x006b8540_takes_in_range_all_a_follower_meets() {
        let (mut w, area, _) = newcomer_leader(tracking(99));
        let me = newcomer(&mut w, area, 0, Vec3::new(0.0, 1.0, 0.0));
        let friend = newcomer(&mut w, area, 0, Vec3::new(8.0, 1.0, 0.0));
        let foe = newcomer(&mut w, area, 1, Vec3::new(-8.0, 1.0, 0.0));
        scan(&mut w, me, BLIND);
        assert!(perceives(&w, me, friend));
        assert!(!perceives(&w, me, foe));
        assert!(w.tracked.is_empty());
    }

    /// `FindPerceptionNewcomers` (0x006B8540) for the leader: in range is the 3D squared distance within its OWN range
    /// squared, inclusive (0x006B8790-0x006B879D), not the Survival range: a friend 10 m off (6, 0, 8) is perceived, one 11 m
    /// up is not. Tracked is Trackable with the Level within the threshold (0x006B87EE): the one past range is held.
    #[test]
    fn find_perception_newcomers_0x006b8540_the_leaders_range_is_its_own_in_3d() {
        let (mut w, area, hero) = newcomer_leader(tracking(0));
        let near = newcomer(&mut w, area, 0, Vec3::new(6.0, 0.0, 8.0));
        let above = newcomer(&mut w, area, 0, Vec3::new(0.0, 0.0, 11.0));
        scan(&mut w, hero, SEE);
        assert!(perceives(&w, hero, near));
        assert!(!perceives(&w, hero, above));
        assert_eq!(w.tracked, [above]);
    }

    /// `FindPerceptionNewcomers` (0x006B8540) skips a leader's candidate neither in range nor tracked (0x006B884B-0x006B8857):
    /// one not Trackable, past the own range, is neither perceived, held nor announced.
    #[test]
    fn find_perception_newcomers_0x006b8540_skips_one_neither_in_range_nor_tracked() {
        let (mut w, area, hero) = newcomer_leader(tracking(99));
        let friend = newcomer(&mut w, area, 0, Vec3::new(20.0, 0.0, 0.0));
        w.get_mut(friend).unwrap().state.insert("can_be_tracked", 0);
        scan(&mut w, hero, SEE);
        assert!(!perceives(&w, hero, friend));
        assert!(w.tracked.is_empty());
        assert!(appears(&mut w, hero).is_empty());
    }

    /// `FindPerceptionNewcomers` (0x006B8540): one not hostile is perceived with its APPEAR when in range (`AddPerceived`,
    /// 0x006B8966), and, tracked only, put in the party's tracked set (0x006B8979) with no event and not perceived.
    #[test]
    fn find_perception_newcomers_0x006b8540_perceives_a_friend_in_range_and_holds_one_tracked() {
        let (mut w, area, hero) = newcomer_leader(tracking(0));
        let near = newcomer(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        let far = newcomer(&mut w, area, 0, Vec3::new(20.0, 0.0, 0.0));
        scan(&mut w, hero, SEE);
        assert!(perceives(&w, hero, near));
        assert!(!perceives(&w, hero, far));
        assert_eq!(w.tracked, [far]);
        let told: Vec<u32> = appears(&mut w, hero).into_iter().map(|e| e.0).collect();
        assert_eq!(told, [near]);
    }

    /// `FindPerceptionNewcomers` (0x006B8540): a hostile in range is taken only in sight (the room walk 0x006B88C8, the ray
    /// 0x006B88DF); out of sight it is skipped (0x006B88ED), unless tracked, when it goes on out of range, into the
    /// tracked set and not perceived.
    #[test]
    fn find_perception_newcomers_0x006b8540_a_hostile_in_range_needs_sight_or_tracking() {
        for (sight, detect, perceived, held) in [
            (SEE, -1, true, false),
            (BLIND, -1, false, false),
            (BLIND, 0, false, true),
        ] {
            let (mut w, area, hero) = newcomer_leader(tracking(detect));
            let foe = newcomer(&mut w, area, 1, Vec3::new(5.0, 0.0, 0.0));
            scan(&mut w, hero, sight);
            assert_eq!(perceives(&w, hero, foe), perceived, "threshold {detect}");
            assert_eq!(w.tracked.contains(&foe), held, "threshold {detect}");
        }
    }

    /// `FindPerceptionNewcomers` (0x006B8540): a stealthed hostile is never perceived nor held. In range and with the
    /// countdown still running, it raises APPEAR only for the leader with flag 0x10 (0x006B891A), its a4 1 (0x006B8952),
    /// and does not re-arm the countdown (force 0, 0x006B8933). Out of range, though tracked, it is only skipped
    /// (0x006B890D), and still counts as a stealthed hostile met (0x006B890A): the countdown is not zeroed.
    #[test]
    fn find_perception_newcomers_0x006b8540_a_stealthed_hostile_is_announced_never_taken() {
        const RUNNING_MS: f32 = 100_000.0;
        for every in [true, false] {
            let (mut w, area, hero) = newcomer_leader(Survival {
                appear_every_update: every,
                ..tracking(-1)
            });
            let foe = newcomer(&mut w, area, 1, Vec3::new(5.0, 0.0, 0.0));
            w.get_mut(foe).unwrap().state.insert("stealth", 1);
            w.get_mut(hero).unwrap().creature.perception.stealth_countdown_ms = RUNNING_MS;
            scan(&mut w, hero, SEE);
            assert!(!perceives(&w, hero, foe) && !w.tracked.contains(&foe));
            let told = appears(&mut w, hero);
            let want: Vec<(u32, Vec<i32>)> = if every { vec![(foe, vec![1, 1, 0, 1])] } else { vec![] };
            assert_eq!(told, want, "every update {every}");
            assert!(w.get(hero).unwrap().creature.perception.stealth_countdown_ms <= RUNNING_MS);
            assert!(w.get(hero).unwrap().creature.perception.stealth_countdown_ms > 0.0);
        }
        let (mut w, area, hero) = newcomer_leader(tracking(0));
        let foe = newcomer(&mut w, area, 1, Vec3::new(20.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        w.get_mut(hero).unwrap().creature.perception.stealth_countdown_ms = RUNNING_MS;
        scan(&mut w, hero, SEE);
        assert!(!perceives(&w, hero, foe) && !w.tracked.contains(&foe));
        assert!(appears(&mut w, hero).is_empty());
        assert!(
            w.get(hero).unwrap().creature.perception.stealth_countdown_ms > 0.0,
            "a stealthed hostile was met"
        );
    }

    /// `FindPerceptionNewcomers` (0x006B8540): stealth is tested of a hostile alone (0x006B887A jumps past it): a stealthed
    /// friend in range is perceived with its APPEAR.
    #[test]
    fn find_perception_newcomers_0x006b8540_perceives_a_stealthed_friend() {
        let (mut w, area, hero) = newcomer_leader(Survival::default());
        let friend = newcomer(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(friend).unwrap().state.insert("stealth", 1);
        scan(&mut w, hero, BLIND);
        assert!(perceives(&w, hero, friend));
        let told: Vec<u32> = appears(&mut w, hero).into_iter().map(|e| e.0).collect();
        assert_eq!(told, [friend]);
    }

    /// Fixture: the milliseconds one update of the UpdatePerception tests is given.
    const UPDATE_MS: f32 = 100.0;
    /// Fixture: a countdown still running after one update, in milliseconds.
    const RUNNING: f32 = 500.0;
    /// Fixture: a place past the 60 m kept range, where a perceived creature is lost.
    const FAR: Vec3 = Vec3::new(70.0, 0.0, 0.0);

    /// A perceiver outside the party (`me`, group 0, at (0, 1, 0)) beside the leading hero, in a world whose next
    /// perception frame is [`UPDATE_MS`] after the last.
    fn perceiver_world() -> (World, u32, u32) {
        let (mut w, area, _) = newcomer_leader(Survival::default());
        let me = newcomer(&mut w, area, 0, Vec3::new(0.0, 1.0, 0.0));
        w.now += f64::from(UPDATE_MS) / 1000.0;
        (w, area, me)
    }

    /// The events `id` was sent, as (kind, object, ints).
    fn sent_to(w: &mut World, id: u32) -> Vec<(i32, u32, Vec<i32>)> {
        crate::test_support::events(w)
            .into_iter()
            .filter(|e| e.0 == id)
            .map(|e| (e.1, e.2, e.3))
            .collect()
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) does nothing for a dead perceiver (slot 0x1D0, 0x006B89F8), one in no area
    /// (0x006B8A0B) or one in no room (+0x41C, 0x006B8A1D): its countdown, pending list and perceived set stand, and it is
    /// sent nothing, though the one it perceives stands past the kept range.
    #[test]
    fn update_perception_0x006b89b0_a_dead_roomless_or_arealess_perceiver_does_nothing() {
        let no_room = |_: &World, a: u32, _: u32| a == u32::MAX;
        for case in ["dead", "no area", "no room"] {
            let (mut w, area, me) = perceiver_world();
            let friend = newcomer(&mut w, area, 0, FAR);
            let c = &mut w.get_mut(me).unwrap().creature;
            c.perception.replace([friend]);
            c.perception.pending = vec![friend];
            c.perception.stealth_countdown_ms = RUNNING;
            match case {
                "dead" => crate::test_support::set_health(&mut w, me, 0.0),
                "no area" => w.get_mut(me).unwrap().area = crate::scripting::value::OBJECT_INVALID,
                _ => {}
            }
            let view: &dyn Fn(&World, u32, u32) -> bool = if case == "no room" { &no_room } else { SEE };
            let Some(frame) = begin_perception(&mut w, view, &rooms) else {
                panic!("no frame")
            };
            perceive_one(
                &mut w,
                &frame,
                me,
                Some(&test_globals()),
                Senses {
                    view,
                    rooms: &rooms,
                    sight: SEE,
                },
            );
            let c = &w.get(me).unwrap().creature;
            assert_eq!(c.perception.perceived().collect::<Vec<_>>(), [friend], "{case}");
            assert_eq!(c.perception.pending, [friend], "{case}");
            assert_eq!(c.perception.stealth_countdown_ms, RUNNING, "{case}");
            assert!(sent_to(&mut w, me).is_empty(), "{case}");
        }
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) takes the update's milliseconds off the countdown only while it is above
    /// 0 (0x006B8A3D-0x006B8A48), and it has run out (+0xC3C) at 0 or below (0x006B8A55): with a stealthed hostile in sight
    /// (so it is not zeroed), one still running after the update raises no APPEAR, one run out does, and one already below
    /// 0 is not taken further down.
    #[test]
    fn update_perception_0x006b89b0_counts_the_countdown_down_while_above_zero() {
        for (start, left, told) in [
            (RUNNING, RUNNING - UPDATE_MS, false),
            (UPDATE_MS / 2.0, -UPDATE_MS / 2.0, true),
            (-UPDATE_MS, -UPDATE_MS, true),
        ] {
            let (mut w, area, me) = perceiver_world();
            let foe = newcomer(&mut w, area, 1, Vec3::new(5.0, 1.0, 0.0));
            w.get_mut(foe).unwrap().state.insert("stealth", 1);
            w.get_mut(me).unwrap().creature.perception.stealth_countdown_ms = start;
            scan(&mut w, me, SEE);
            let countdown = w.get(me).unwrap().creature.perception.stealth_countdown_ms;
            assert!((countdown - left).abs() < 0.01, "from {start}: {countdown}");
            let appeared = sent_to(&mut w, me).iter().any(|e| e.0 == APPEAR && e.1 == foe);
            assert_eq!(appeared, told, "from {start}");
        }
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) announces each pending id that is still a creature with
    /// `SendPerceptionAppear(o, 1, 0)` (0x006B8AAF, 0x006B8AB8), passes over one that is not, and empties the list
    /// (0x006B8AC6).
    #[test]
    fn update_perception_0x006b89b0_announces_the_pending_creatures_and_empties_the_list() {
        let (mut w, area, me) = perceiver_world();
        let friend = newcomer(&mut w, area, 0, Vec3::new(3.0, 1.0, 0.0));
        let thing = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 1.0, 0.0));
        let c = &mut w.get_mut(me).unwrap().creature;
        c.perception.replace([friend]);
        c.perception.pending = vec![thing, friend];
        scan(&mut w, me, SEE);
        let sent = sent_to(&mut w, me);
        assert!(sent.contains(&(APPEAR, friend, vec![0, 0, 1, 0])), "{sent:?}");
        assert!(!sent.iter().any(|e| e.1 == thing), "{sent:?}");
        assert!(w.get(me).unwrap().creature.perception.pending.is_empty());
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) takes out of the perceived set only those IsStillPerceived lets go
    /// (0x006B8C48): of two, the one past the kept range goes, the near one stays.
    #[test]
    fn update_perception_0x006b89b0_takes_out_only_the_lost() {
        let (mut w, area, me) = perceiver_world();
        let near = newcomer(&mut w, area, 0, Vec3::new(3.0, 1.0, 0.0));
        let far = newcomer(&mut w, area, 0, FAR);
        w.get_mut(me).unwrap().creature.perception.replace([near, far]);
        scan(&mut w, me, SEE);
        let set = &w.get(me).unwrap().creature.perception;
        assert!(set.perceives(near) && !set.perceives(far));
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0): DISAPPEAR's int 0 is the perceiver's IsHostileTo of the lost one
    /// (0x006B8BCA): 1 for a hostile, 0 for a friend. A lost active party member is told even when it is a non-combatant
    /// (Combatant 1), as the suppression asks that it be no active party member (0x006B8B53).
    #[test]
    fn update_perception_0x006b89b0_disappear_carries_the_hostility_and_spares_a_party_member() {
        let (mut w, area, me) = perceiver_world();
        let foe = newcomer(&mut w, area, 1, FAR);
        let friend = newcomer(&mut w, area, 0, Vec3::new(0.0, 80.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.replace([foe, friend]);
        scan(&mut w, me, SEE);
        let sent = sent_to(&mut w, me);
        assert!(sent.contains(&(DISAPPEAR, foe, vec![1])), "{sent:?}");
        assert!(sent.contains(&(DISAPPEAR, friend, vec![0])), "{sent:?}");
        let (mut w, _, me) = perceiver_world();
        let m = member(&mut w, 1.0, &[]);
        w.get_mut(m).unwrap().position = FAR;
        w.get_mut(m).unwrap().state.insert("combatant", 1);
        crate::test_support::set_health(&mut w, m, 10.0);
        w.get_mut(me).unwrap().creature.perception.replace([m]);
        scan(&mut w, me, SEE);
        let sent = sent_to(&mut w, me);
        assert!(sent.iter().any(|e| e.0 == DISAPPEAR && e.1 == m), "{sent:?}");
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) force-arms the countdown for one lost to stealth alone
    /// (`ResetStealthCheckCountdown(id, true)`, 0x006B8C07): a countdown still running is armed afresh to the interval.
    #[test]
    fn update_perception_0x006b89b0_force_arms_a_running_countdown_for_one_lost_to_stealth() {
        let (mut w, me, foe) = member_and_foe(Vec3::new(5.0, 0.0, 0.0));
        w.now += f64::from(UPDATE_MS) / 1000.0;
        w.get_mut(me).unwrap().creature.perception.replace([foe]);
        w.get_mut(me).unwrap().creature.perception.stealth_countdown_ms = RUNNING;
        w.get_mut(foe).unwrap().state.insert("stealth", 1);
        scan(&mut w, me, SEE);
        assert!(!perceives(&w, me, foe));
        assert_eq!(
            w.get(me).unwrap().creature.perception.stealth_countdown_ms,
            TEST_STEALTH_INTERVAL_MS
        );
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) clears the lost one's seen-by-party byte (+0xB80, 0x006B8C2F) only when
    /// the perceiver is the controlled creature (0x006B8C16): another perceiver's loss leaves it.
    #[test]
    fn update_perception_0x006b89b0_only_the_controlled_creatures_loss_clears_seen_by_party() {
        for controlled in [false, true] {
            let (mut w, area, me) = perceiver_world();
            let foe = newcomer(&mut w, area, 1, FAR);
            w.get_mut(foe).unwrap().creature.seen_by_party = true;
            w.get_mut(me).unwrap().creature.perception.replace([foe]);
            if controlled {
                w.party_state.selection.put(&[me]);
            }
            assert_eq!(
                crate::game::party::selection::controlled(&w) == me,
                controlled,
                "fixture"
            );
            scan(&mut w, me, SEE);
            assert!(!perceives(&w, me, foe));
            assert_eq!(
                w.get(foe).unwrap().creature.seen_by_party,
                !controlled,
                "controlled {controlled}"
            );
        }
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) runs the newcomer scan after the lost loop (0x006B8CE7): in one update a
    /// lost one's DISAPPEAR comes before a newcomer's APPEAR, and the newcomer is perceived.
    #[test]
    fn update_perception_0x006b89b0_takes_newcomers_after_the_lost() {
        let (mut w, area, me) = perceiver_world();
        let far = newcomer(&mut w, area, 0, FAR);
        let near = newcomer(&mut w, area, 0, Vec3::new(3.0, 1.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.replace([far]);
        scan(&mut w, me, SEE);
        let order: Vec<(i32, u32)> = sent_to(&mut w, me)
            .into_iter()
            .filter(|e| e.1 == far || e.1 == near)
            .map(|e| (e.0, e.1))
            .collect();
        assert_eq!(order, [(DISAPPEAR, far), (APPEAR, near)]);
        assert!(perceives(&w, me, near));
    }

    /// `CCCreature::UpdatePerception` (0x006B89B0) zeroes the countdown (0x006B8CFE) only when neither the lost loop
    /// (0x006B8C10) nor the newcomer scan (0x006B8CF0) met a stealthed hostile: one lost to stealth and not met again (out of
    /// sight) keeps it running; one lost to distance alone, stealth or no, does not.
    #[test]
    fn update_perception_0x006b89b0_zeroes_the_countdown_when_no_stealthed_hostile_was_met() {
        for (at, kept) in [(Vec3::new(5.0, 1.0, 0.0), true), (FAR, false)] {
            let (mut w, area, me) = perceiver_world();
            let foe = newcomer(&mut w, area, 1, at);
            w.get_mut(foe).unwrap().state.insert("stealth", 1);
            w.get_mut(me).unwrap().creature.perception.replace([foe]);
            w.get_mut(me).unwrap().creature.perception.stealth_countdown_ms = RUNNING;
            scan(&mut w, me, BLIND);
            assert!(!perceives(&w, me, foe));
            let countdown = w.get(me).unwrap().creature.perception.stealth_countdown_ms;
            assert_eq!(countdown > 0.0, kept, "lost at {at:?}: {countdown}");
        }
    }

    /// `CCCreature::QueuePerceivedOfGroup` 0x006B8470: the pending list takes an id by `push_back` (0x006B84CF) with no check for
    /// one already there, so two changes of the groups' hostility before the creature's update announce it twice.
    #[test]
    fn queue_perceived_of_group_pushes_without_a_contains_check() {
        let (mut w, me, foe) = member_and_foe(Vec3::new(5.0, 0.0, 0.0));
        perceive_all(&mut w);
        crate::test_support::events(&mut w);
        crate::test_support::call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(1), I(0)]);
        crate::test_support::call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(1), I(1)]);
        perceive_all(&mut w);
        let appears = crate::test_support::events(&mut w)
            .into_iter()
            .filter(|e| e.0 == me && e.1 == APPEAR && e.2 == foe)
            .count();
        assert_eq!(appears, 2);
    }

    /// `ForScript_GetPerceivedCreatureList` (0x006B3330, command 169): a filter other than 0 and 1 answers nothing (0x006B33C4),
    /// and every id of the set is pushed, one the world no longer has too (0x006B33CD).
    #[test]
    fn get_perceived_creature_list_0x006b33c4_takes_only_filters_0_and_1() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let seer = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let seen = crate::test_support::creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        let gone = 0x7777;
        w.get_mut(seer).unwrap().creature.perception.replace([gone, seen]);
        let list = |w: &mut World, filter| match &crate::test_support::call(w, hero, 169, &[O(seer), I(filter)])[..] {
            [crate::scripting::value::Value::Array(_, ids)] => ids.to_vec(),
            other => panic!("{other:?}"),
        };
        assert_eq!(list(&mut w, 0), [O(seen), O(gone)]);
        assert_eq!(list(&mut w, 2), []);
        assert_eq!(list(&mut w, -1), []);
    }
}

#[cfg(test)]
// Contracts of the explore mode's marking of the aimed area, through core's public API (the exe's address in each name).
mod mark_aimed_area_tests {
    use crate::game::combat::perception::creatures_near;
    use crate::game::combat::perception::rebuild_creature_trees;
    use crate::math::Vec3;
    use crate::world::World;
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
        w.party_state.selection.put(&[near]);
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
mod perceiving_hostiles_tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{IS_PERCEIVING_HOSTILES, RESET_REACTION, SET_REACTION_OVERRIDE};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use Value::{Int as I, Object as O};

    /// A creature of `group` in `area`, for `CCCreature::IsPerceivingHostiles` (0x006AC230).
    fn of_group(w: &mut World, area: u32, group: i32) -> u32 {
        let o = w.add(ObjectType::Creature, "g", "g", area, Vec3::ZERO);
        w.get_mut(o).unwrap().state.insert("group", group);
        o
    }

    /// An area holding a perceiver of group 3, with groups 3 and 5 hostile and 3 and 4 not.
    fn perceiver(w: &mut World) -> (u32, u32) {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        w.set_hostile(3, 5, true);
        w.set_hostile(3, 4, false);
        (area, of_group(w, area, 3))
    }

    fn perceives_hostiles(w: &mut World, c: u32) -> Vec<Value> {
        call(w, c, IS_PERCEIVING_HOSTILES, &[O(c)])
    }

    /// 0x006AC258 JZ 0x006AC281: an empty perceived set (+0xC18) answers FALSE.
    #[test]
    fn an_empty_perceived_set_perceives_no_hostile() {
        let mut w = World::default();
        let (_, c) = perceiver(&mut w);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
    }

    /// Only the set is walked: friends in it answer FALSE, and a hostile standing beside the creature but not in its set
    /// counts for nothing.
    #[test]
    fn friends_alone_in_the_set_and_a_hostile_outside_it_answer_false() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let kin = of_group(&mut w, area, 3);
        let neutral = of_group(&mut w, area, 4);
        let _foe = of_group(&mut w, area, 5);
        w.get_mut(c).unwrap().creature.perception.extend([kin, neutral]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
    }

    /// 0x006AC268 CMP EAX,1 / JZ 0x006AC28A: one hostile anywhere in the set, first, among friends or last, answers TRUE.
    #[test]
    fn one_hostile_anywhere_in_the_set_answers_true() {
        for at in 0..3 {
            let mut w = World::default();
            let (area, c) = perceiver(&mut w);
            let mut list = vec![of_group(&mut w, area, 3), of_group(&mut w, area, 4)];
            list.insert(at, of_group(&mut w, area, 5));
            w.get_mut(c).unwrap().creature.perception.replace(list);
            assert_eq!(perceives_hostiles(&mut w, c), [I(1)], "hostile at {at}");
        }
    }

    /// The test is IsObjectHostile's (0x006A2B80 to 0x0064BB40) with the perceiver first: a reaction override of 1 on
    /// either side makes a neutral of another group count; one of 0 makes a hostile group's member not count.
    #[test]
    fn a_reaction_override_decides_which_perceived_creature_counts() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let neutral = of_group(&mut w, area, 4);
        w.get_mut(c).unwrap().creature.perception.insert(neutral);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(neutral), I(1)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)], "the perceived one's override");
        call(&mut w, c, RESET_REACTION, &[O(neutral)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)], "the perceiver's override");

        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let foe = of_group(&mut w, area, 5);
        w.get_mut(c).unwrap().creature.perception.insert(foe);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(foe), I(0)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
    }

    /// No test of death: a dead hostile still in the set makes the answer TRUE.
    #[test]
    fn a_dead_hostile_still_in_the_set_counts() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let foe = of_group(&mut w, area, 5);
        w.set_dead_for_test(foe, true);
        w.get_mut(c).unwrap().creature.perception.insert(foe);
        assert!(w.creature_dead(foe));
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)]);
    }

    /// Nothing is changed: the set is the same after the question, whatever the answer.
    #[test]
    fn asking_leaves_the_perceived_set_as_it_was() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let list = vec![
            of_group(&mut w, area, 4),
            of_group(&mut w, area, 5),
            of_group(&mut w, area, 3),
        ];
        w.get_mut(c).unwrap().creature.perception.replace(list.clone());
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)]);
        assert_eq!(
            w.get(c).unwrap().creature.perception.perceived().collect::<Vec<_>>(),
            list
        );
    }
}
