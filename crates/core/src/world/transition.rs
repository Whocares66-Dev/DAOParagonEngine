//! An area transition's rules as plain data (issue #392), moved out of the app's world/transition.rs: when a request is dropped, which
//! waypoint it arrives at, which loading screen it shows and how the party is placed about the arrival point. The app unloads and
//! loads the area, reads the walk grid and the ground and moves the camera; what it finds of them comes in as values or as the
//! `safe` closure of [`place_party`].

use crate::math::Vec3;
use crate::world::{World, add_to_object_lists};

/// A transition to the area the party is already in is dropped: the loading mode's state 7 (0x006C7236) finds the target's id
/// equal to the controlled creature's area and sets no load. Nothing is saved, unloaded or loaded, the waypoint isn't read and the
/// arrival isn't reached (DAOLib dev/LOAD_EVENTS.md:202; issue #140). Scripts move within an area with UT_LocalJump and
/// UT_TeamJump instead.
pub fn is_current_area(current: Option<&str>, target: &str) -> bool {
    current.is_some_and(|a| a.eq_ignore_ascii_case(target))
}

/// The waypoint a request names among an area's, by tag, without case (`CCModule::GetWaypointIdByTag` 0x005FF890 over `GetObjectIdByTag`
/// 0x005FF580: the first of the type with the tag in the module's tag index): none for an empty tag or one no waypoint has. Then the point is the origin,
/// facing +y (0x006C7080, 0x006C7288 .. 0x006C7320: the request's tag empty or GetWayPointById null; DAOLib dev/LOAD_EVENTS.md,
/// "An arrival at an empty or unknown waypoint"; #72), and the party is placed about it as about a waypoint (0x006C73C0).
pub fn find_waypoint<'a, T: Copy>(waypoints: impl IntoIterator<Item = (&'a str, T)>, waypoint: &str) -> Option<T> {
    if waypoint.is_empty() {
        return None;
    }
    // The module's tag index (`CCModule::SetNamedSlot` 0x00602650): each tag cut to its first units, kept sorted by an ordinal
    // case-sensitive compare, a new entry put in at the lower bound, so before the equal ones already there.
    let mut index: Vec<(Vec<u16>, T)> = Vec::new();
    for (tag, at) in waypoints {
        let key = tag_units(tag);
        let lower = index.partition_point(|(k, _)| *k < key);
        index.insert(lower, (key, at));
    }
    // `CCModule::GetObjectIdByTag` (0x005FF580): the key is cut the same way (`ECString::Left` at 0x005FF5BF), the walk starts at
    // its case-sensitive lower bound (`FindTagIndex`, 0x005FF5DC) and goes on while the tags equal it without case (0x005FF662):
    // an entry that differs by case and sorts before the key is not reached, and of equal tags the newest comes first.
    let key = tag_units(waypoint);
    let lower = index.partition_point(|(k, _)| *k < key);
    index[lower..]
        .iter()
        .take_while(|(k, _)| units_equal_no_case(k, &key))
        .map(|&(_, at)| at)
        .next()
}

/// The tag index keeps the first 0x40 UTF-16 units of a tag (`ECString::Left` with 0x40 at 0x005FF5B2, 0x005FF5BF in
/// `GetObjectIdByTag`; `SetNamedSlot` 0x00602650 stores its entry's tag the same way).
const TAG_INDEX_UNITS: usize = 0x40;

fn tag_units(tag: &str) -> Vec<u16> {
    tag.encode_utf16().take(TAG_INDEX_UNITS).collect()
}

fn units_equal_no_case(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(&x, &y)| {
            let fold = |u: u16| u8::try_from(u).map_or(u, |b| u16::from(b.to_ascii_lowercase()));
            fold(x) == fold(y)
        })
}

/// The screen the engine shows: LightLoading when the area is in the list in memory (state 5), Loading when another list is
/// swapped in (state 4; 0x006C7080).
pub fn same_list(current: Option<&str>, target: Option<&str>) -> bool {
    current.is_some() && current == target
}

/// The campaign's areas in its tree's order, each by its tag with its list: the order a list's entries are read in
/// (`CSAreaList::ReadAreas` 0x006FBFF0 pushes each Area_List element at 0x006FC15C), which its load builds them in and its
/// area step walks them in ([`World::current_list_entries`]). Inferred: the exe reads the entries from the list's Area_List
/// in file order (Area_ID and Area_Name lowered, 0x006FC135), or with none from `ResMan::ListNames` over the OVERRIDE module
/// folder's `are` resources (0x006FC202); the campaign tree's order stands for both.
#[derive(Clone, Debug, Default)]
pub struct ListOrder(pub Vec<(String, String)>);

impl ListOrder {
    /// The areas of a list, by tag, in the order its entries are read.
    pub fn areas(&self, list: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(_, l)| l == list)
            .map(|(tag, _)| tag.as_str())
            .collect()
    }
}

/// The area object of a tag, compared without case as the module's area map is keyed (`CClientExoApp::GetAreaById` on the id
/// the list's entry holds, called at 0x006FACDF): none where it is not built.
pub fn area_named(world: &World, tag: &str) -> Option<u32> {
    let mut found: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|id| {
            world
                .get(*id)
                .is_some_and(|o| o.kind == crate::ObjectType::Area && o.tag.eq_ignore_ascii_case(tag))
        })
        .collect();
    found.sort_unstable();
    found.first().copied()
}

/// The areas of the current list its load builds that are not built yet, by tag, in the list's order: `CSAreaList::LoadAreas`
/// (0x006FABB0), one entry a call from the list's cursor (+0xC8), makes and loads (`CCArea::Load` 0x0068B1B0) every area of the
/// list, the one arrived in and the others alike; an area already made is not made again (`GetAreaById` answering one, the
/// "already loaded" message at 0x006FAD9C). The swap's step 9 runs it until the list is done (`UpdateAreaListSwap` 0x006C8D5F),
/// and step 0xB then adds the waiting objects of every area of the list (`IsAnyObjectLoading` 0x006C6EE0 calling
/// `CCArea::AddWaitingObjects` 0x0067F420 for each), so each one's placed objects get their SPAWN at the list's load.
pub fn areas_to_build(world: &World) -> Vec<String> {
    let Some(list) = world.current_list() else {
        return Vec::new();
    };
    world
        .list_order
        .areas(list)
        .into_iter()
        .filter(|tag| area_named(world, tag).is_none())
        .map(str::to_owned)
        .collect()
}

/// The areas a transition to `target` writes into the save tree and lets go, in id order. Within the list in memory, none: the
/// light loading (state 5, 0x006C7080 finding the target in the list at 0x006FA910) keeps every area of it, the one left too.
/// Another list's swap writes every area of the current list (`WriteNextAreaToSave`, state 4 step 4, 0x006C8C0D) and then drops
/// the list (`CCModule::DropAreaList`, step 5), whose destructor destroys each of its areas (`CSAreaList::~CSAreaList`
/// 0x006FBEE0: `CCArea::DestroyContents` and the area's delete for every entry). With no list known (a level shown alone), the
/// area the hero is in.
pub fn areas_to_let_go(world: &World, target: &str) -> Vec<u32> {
    let target_list = world.list_of(target);
    if same_list(world.current_list(), target_list.as_deref()) {
        return Vec::new();
    }
    let mut areas: Vec<u32> = match world.current_list() {
        Some(list) => world
            .ids()
            .into_iter()
            .filter(|id| {
                world
                    .get(*id)
                    .is_some_and(|o| o.kind == crate::ObjectType::Area && o.list == list)
            })
            .collect(),
        None => world
            .get(world.hero())
            .map(|h| h.area)
            .filter(|a| world.get(*a).is_some_and(|o| o.kind == crate::ObjectType::Area))
            .into_iter()
            .collect(),
    };
    areas.sort_unstable();
    areas
}

/// Where the party arrives: the waypoint's point, and its right and ahead directions (the waypoint's turn applied to x and y)
/// and facing in the game's degrees.
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    pub at: Vec3,
    pub right: Vec3,
    pub ahead: Vec3,
    pub facing: f32,
}

/// The hero where the transition put it: a place a script or a cutscene's end left queued for it (`World::placed`, applied in the
/// next frame) belongs to the area left, and would pull it back.
pub fn put_hero(world: &mut World, position: Vec3, facing: f32) {
    let hero = world.hero();
    world.placed.retain(|o| *o != hero);
    if let Some(o) = world.get_mut(hero) {
        o.position = position;
        o.set_facing(facing);
    }
}

/// The party's other members come along, each at its slot of the engine's arrival formation about the
/// waypoint (PlaceParty 0x006C73C0, which asks PartyFollow::SlotLocation 0x007605B0): the slot GetFollowerSlot counts from the
/// controlled creature (0x00631D90, `slot_of`), its offset (x right, y forward, metres) on the sides the party has (the byte
/// +0x450, flipped by a turn against the leader's facing, 0x0062EB50), turned to the waypoint's facing, at the nearest safe place
/// within 20 m (GetSafeLocation 0x0073E370 as 0x006C73C0 calls it: the spot if it is free, else square rings about it by half a
/// cell, a line from the spot to the place asked), which `safe` finds from the world, the member and the spot, putting the
/// point on the ground (0x0073E75B) or giving none, and which is asked only for a member that `IsActive` (0x006C762F); all facing
/// the waypoint's way; their commands dropped (draw_made draws them in the new area). Not yet: the walk test to the leader.
///
/// A non-party follower (`AddNonPartyFollower`, in the list at party+0x260 and not in the pool) is no part of the arrival: the
/// loop walks the pool at party+0x244 alone (0x006C742A, 0x006C76AE).
///
/// Answers the members to play row 1 on, in the pool's order: `CCCreature::Play(1, 1.0, 0x00AFF63C, 1)` (slot 0xB0, 0x006C7511)
/// for each creature of the pool that `IsInParty` (0x006C74EF), the controlled creature among them, after its movement is
/// stopped and its path cleared (here, its commands dropped); the app plays them.
///
/// The rest of the party pool comes too, whatever its state (AVAILABLE, UNAVAILABLE, SUSPENDED): not into the formation but
/// deactivated at its old place (the arrival, 0x006C73C0, walks the pool at party+0x244 and gives each member outside the active
/// party SetActive(false), its coordinates kept; lib-agent-2's reading). The scripts activate them there (bhm100tr_jowan_caught
/// finds UNAVAILABLE Jowan and Lily through Party_GetFollowerByTag).
pub fn place_party(
    world: &mut World,
    arrival: Arrival,
    mut safe: impl FnMut(&World, u32, Vec3) -> Option<Vec3>,
) -> Vec<u32> {
    let hero = world.hero();
    let Some(area) = world.get(hero).map(|h| h.area) else {
        return Vec::new();
    };
    let plays: Vec<u32> = crate::party::members(world)
        .into_iter()
        .filter(|m| world.get(*m).is_some())
        .collect();
    let controlled = crate::party::controlled(world);
    // The loop walks the whole pool, the hero too: when the hero is the controlled creature it is put at the arrival point and
    // then run through GetSafeLocation as any active member is (0x006C762F, the CALL at 0x006C7636's fall-through). The app has
    // put it on the point already (`put_hero`), so it is moved only where the search finds another spot.
    let members: Vec<u32> = plays
        .iter()
        .copied()
        .filter(|m| *m != hero || controlled == hero)
        .collect();
    let rest: Vec<u32> = crate::party::pool(world)
        .into_iter()
        .filter(|m| *m != hero && !members.contains(m))
        .collect();
    for m in rest {
        add_to_object_lists(world, m, area);
        crate::world::set_object_active(world, m, false); // CCObject::SetActive 0x00698CD0
    }
    let swapped = world.party_state.follow.swapped;
    for member in members {
        // A creature in neither list counts as the last (-1 past the table: slot_raw's), which the table's last slot takes as a
        // slot past it does.
        let slot = crate::party::follow::slot_of(world, member, controlled).unwrap_or(crate::party::follow::SLOTS);
        // The controlled creature is put at the arrival point itself (0x006C74B8).
        let (x, y) = if member == controlled {
            (0.0, 0.0)
        } else {
            crate::party::follow::slot_offset(slot, true, swapped)
        };
        let mut spot = arrival.at + arrival.right * x + arrival.ahead * y;
        // `GetSafeLocation` is run for a creature that `IsActive` (slot 0x6C, 0x006C762F).
        let mut moved = member != hero;
        if world.get(member).is_some_and(|o| o.is_active())
            && let Some(found) = safe(world, member, spot)
        {
            spot = found;
            moved = true;
        }
        add_to_object_lists(world, member, area);
        if let Some(o) = world.get_mut(member) {
            o.position = spot;
            o.set_facing(arrival.facing);
            o.commands.clear();
            o.current = None;
            // A member's move ending clears its deactivation pending and no more (World::command_ended); this drop of its move is
            // silent, so it is cleared here.
            o.deactivating = false;
        }
        // sf-creatures (#18): placed, so that a member already drawn (one the area itself places, entered again: the camp's
        // Alistair, Daveth and Jory back from the Wilds, drawn by spawn_area where the script world had them, in the area left)
        // is moved to its slot rather than its old place copied back from its entity (places_to_world).
        if moved && !world.placed.contains(&member) {
            world.placed.push(member);
        }
    }
    // The area changed under the party: UpdateAILevel for every creature (the show/hide pass, 0x006AA890).
    crate::party::update_all_ai_levels(world);
    plays
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;

    #[test]
    fn the_area_the_party_is_in_is_the_current_one_whatever_the_case() {
        assert!(is_current_area(Some("Lak303ar"), "lak303AR"));
        assert!(!is_current_area(Some("lak303ar"), "bhm100ar"));
        assert!(!is_current_area(None, "lak303ar"));
    }

    #[test]
    fn a_waypoint_is_found_by_tag_and_an_empty_or_unknown_one_is_none() {
        let points = [("wp_a", FIRST), ("wp_b", SECOND)];
        assert_eq!(find_waypoint(points, "wp_b"), Some(SECOND));
        assert_eq!(find_waypoint(points, "wp_c"), None);
        assert_eq!(find_waypoint(points, ""), None);
    }

    /// `GetObjectIdByTag` 0x005FF580 over the tag index `SetNamedSlot` 0x00602650 builds: of equal tags the newest is found
    /// (0x005FF5DC), a tag sorting before the key by case is missed (the walk starts at the case-sensitive lower bound), and
    /// a tag is cut to 0x40 units (0x005FF5BF).
    /// Fixture: the ids the test's waypoints carry.
    const FIRST: i32 = 1;
    /// Fixture: the second waypoint registered.
    const SECOND: i32 = 2;
    /// Fixture: tag units past the index's cut.
    const PAST_CUT: usize = 10;

    #[test]
    fn get_object_id_by_tag_walks_from_the_case_sensitive_lower_bound() {
        assert_eq!(find_waypoint([("wp", FIRST), ("wp", SECOND)], "WP"), Some(SECOND));
        // 'AB' sorts before 'ab', so the lower bound of 'ab' is past it.
        assert_eq!(find_waypoint([("AB", FIRST)], "ab"), None);
        assert_eq!(find_waypoint([("ab", FIRST)], "AB"), Some(FIRST));
        let long = "x".repeat(TAG_INDEX_UNITS + PAST_CUT);
        assert_eq!(find_waypoint([(&long[..TAG_INDEX_UNITS], FIRST)], &long), Some(FIRST));
    }

    #[test]
    fn the_light_screen_is_for_an_area_of_the_list_in_memory() {
        assert!(same_list(Some("a"), Some("a")));
        assert!(!same_list(Some("a"), Some("b")));
        assert!(!same_list(None, None));
        assert!(!same_list(Some("a"), None));
    }

    #[test]
    fn the_hero_put_by_a_transition_drops_its_queued_place() {
        let mut world = World::default();
        let hero = world.hero();
        world.placed.push(hero);
        put_hero(&mut world, Vec3::new(1.0, 2.0, 3.0), 90.0);
        assert!(world.placed.is_empty());
        let o = world.get(hero).unwrap();
        assert_eq!(o.position, Vec3::new(1.0, 2.0, 3.0));
        assert!((o.facing() - 90.0).abs() < 1e-3, "{}", o.facing());
    }

    #[test]
    fn the_party_arrives_about_the_waypoint_with_the_controlled_creature_on_it() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.get_mut(hero).unwrap().area = area;
        let arrival = Arrival {
            at: Vec3::new(10.0, 20.0, 0.5),
            right: Vec3::new(1.0, 0.0, 0.0),
            ahead: Vec3::new(0.0, 1.0, 0.0),
            facing: 0.0,
        };
        let mut asked = Vec::new();
        place_party(&mut world, arrival, |_, member, spot| {
            asked.push((member, spot));
            None
        });
        // No member beyond the hero, which is run through the safe search at the arrival point (0x006C762F) and, finding none,
        // is left where the transition put it.
        assert_eq!(asked, [(hero, Vec3::new(10.0, 20.0, 0.5))]);
        assert!(world.placed.is_empty());
    }

    /// A pool member crosses an area transition as the same object (the arrival, 0x006C73C0, adds the creature itself to the new
    /// area: slot +0xF8, which takes it out of the old; DAOLib dev/PARTY.md "On an area transition the whole party pool goes"): every
    /// property it left with arrives, the immortal flag (+0x2C0), its locals, its flags, in the active party or out of it.
    #[test]
    fn a_pool_member_arrives_with_every_property_it_left_with() {
        let mut world = World::default();
        let hero = world.hero();
        let old = world.add(ObjectType::Area, "old", "old", world.module(), Vec3::ZERO);
        let new = world.add(ObjectType::Area, "new", "new", world.module(), Vec3::ZERO);
        world.get_mut(hero).unwrap().area = old;
        let mut ids = Vec::new();
        for (tag, state) in [("active", 1), ("away", 3)] {
            let id = world.add(ObjectType::Creature, tag, tag, old, Vec3::new(5.0, 5.0, 0.0));
            let o = world.get_mut(id).unwrap();
            o.state.insert("immortal", 1);
            o.state.insert("plot", 1);
            o.locals.ints.insert("MY_LOCAL".into(), 7);
            crate::party::set_follower_state(&mut world, id, state);
            ids.push(id);
        }
        world.get_mut(hero).unwrap().area = new;
        let arrival = Arrival {
            at: Vec3::new(10.0, 20.0, 0.0),
            right: Vec3::new(1.0, 0.0, 0.0),
            ahead: Vec3::new(0.0, 1.0, 0.0),
            facing: 0.0,
        };
        place_party(&mut world, arrival, |_, _, spot| Some(spot));
        for id in ids {
            let o = world.get(id).expect("the member still exists");
            assert_eq!(o.area, new);
            assert_eq!(o.state.get("immortal"), Some(&1));
            assert_eq!(o.state.get("plot"), Some(&1));
            assert_eq!(o.locals.ints.get("MY_LOCAL"), Some(&7));
        }
    }

    fn world_with_party() -> (World, u32, u32) {
        let mut world = World::default();
        let hero = world.hero();
        let old = world.add(ObjectType::Area, "old", "old", world.module(), Vec3::ZERO);
        let new = world.add(ObjectType::Area, "new", "new", world.module(), Vec3::ZERO);
        world.get_mut(hero).unwrap().area = old;
        let ally = world.add(ObjectType::Creature, "ally", "ally", old, Vec3::new(5.0, 5.0, 0.0));
        crate::party::set_follower_state(&mut world, ally, 1);
        world.get_mut(hero).unwrap().area = new;
        (world, hero, ally)
    }

    fn arrival() -> Arrival {
        Arrival {
            at: Vec3::new(10.0, 20.0, 0.0),
            right: Vec3::new(1.0, 0.0, 0.0),
            ahead: Vec3::new(0.0, 1.0, 0.0),
            facing: 0.0,
        }
    }

    /// `place_party_plays_the_pause_row_on_the_party`: 0x006C74EF, `IsInParty` true: `Play(1, ...)` (slot 0xB0, 0x006C7511) on each
    /// pool creature of the party, the controlled creature among them, and on none outside it.
    #[test]
    fn place_party_plays_the_pause_row_on_the_party() {
        let (mut world, hero, ally) = world_with_party();
        let area = world.get(hero).unwrap().area;
        let away = world.add(ObjectType::Creature, "away", "away", area, Vec3::new(1.0, 1.0, 0.0));
        crate::party::set_follower_state(&mut world, away, 3);
        let mut plays = place_party(&mut world, arrival(), |_, _, spot| Some(spot));
        plays.sort_unstable();
        let mut expected = crate::party::members(&world);
        expected.sort_unstable();
        assert!(expected.contains(&hero) && expected.contains(&ally));
        assert_eq!(plays, expected);
        assert!(!plays.contains(&away));
    }

    /// `place_party_leaves_a_non_party_follower_out`: the loop (0x006C742A, 0x006C76AE) walks the pool alone; a follower in the
    /// list at party+0x260 is in no pool and keeps its area and place.
    #[test]
    fn place_party_leaves_a_non_party_follower_out() {
        let (mut world, _, _) = world_with_party();
        let old = world.add(ObjectType::Area, "old2", "old2", world.module(), Vec3::ZERO);
        let follower = world.add(ObjectType::Creature, "f", "f", old, Vec3::new(3.0, 4.0, 0.0));
        world.party_state.non_party.push(follower);
        place_party(&mut world, arrival(), |_, _, spot| {
            Some(Vec3::new(spot.x + 100.0, spot.y, spot.z))
        });
        let o = world.get(follower).unwrap();
        assert_eq!((o.area, o.position), (old, Vec3::new(3.0, 4.0, 0.0)));
    }

    /// `place_party_asks_the_safe_place_for_an_active_member_only`: 0x006C762F, `IsActive` false skips `GetSafeLocation`.
    #[test]
    fn place_party_asks_the_safe_place_for_an_active_member_only() {
        let (mut world, _, ally) = world_with_party();
        world.get_mut(ally).unwrap().active = false;
        let mut asked = Vec::new();
        place_party(&mut world, arrival(), |_, member, spot| {
            asked.push(member);
            Some(spot)
        });
        assert!(!asked.contains(&ally));
    }

    /// `GameModeLoading::PlaceParty` (0x006C73C0, the safe search at 0x006C762F): the pool walk includes the controlled creature, which
    /// is put at the arrival point and then run through `GetSafeLocation` as an active member is, so a blocked arrival point moves it.
    #[test]
    fn place_party_0x006c73c0_runs_the_controlled_creature_through_the_safe_search() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.get_mut(hero).unwrap().area = area;
        let arrival = Arrival {
            at: Vec3::new(10.0, 20.0, 0.5),
            right: Vec3::new(1.0, 0.0, 0.0),
            ahead: Vec3::new(0.0, 1.0, 0.0),
            facing: 0.0,
        };
        place_party(&mut world, arrival, |_, member, spot| {
            assert_eq!(member, hero);
            assert_eq!(spot, Vec3::new(10.0, 20.0, 0.5), "asked at the arrival point itself");
            Some(Vec3::new(13.0, 20.0, 0.5))
        });
        assert_eq!(world.get(hero).unwrap().position, Vec3::new(13.0, 20.0, 0.5));
        assert!(world.placed.contains(&hero), "the app moves the drawn hero to it");
    }
}

/// The area list in memory: its load builds every area of it (`CSAreaList::LoadAreas` 0x006FABB0), a swap drops them all
/// (`CSAreaList::~CSAreaList` 0x006FBEE0), and `CSAreaList::UpdateStep` (0x006FA700) updates one area of it a frame, its
/// effects holder (`CCArea::UpdateTimerAndEffects` 0x0067A050), the cursor back to 0 after the last.
#[cfg(test)]
mod area_list_step_tests {
    use crate::math::Vec3;
    use crate::{EffectData, Functions, ObjectType, World, world_update::update_step};

    /// A world with two areas of the list "l", the party in the first, the second holding a timed effect that is due.
    fn two_areas() -> (World, u32, u32) {
        let mut w = World::default();
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        list_of(&mut w, &["a", "b"]);
        w.enter(a);
        (w, a, b)
    }

    /// The list "l" of these areas, in this read order.
    fn list_of(w: &mut World, areas: &[&str]) {
        w.list_order = crate::transition::ListOrder(areas.iter().map(|a| (a.to_string(), "l".to_string())).collect());
        w.set_area_lists(areas.iter().map(|a| (a.to_string(), "l".to_string())));
    }

    fn due_effect(w: &mut World, area: u32) {
        w.get_mut(area).unwrap().effects.push(EffectData {
            id: 7,
            ends: Some(0.0),
            ..Default::default()
        });
    }

    /// 0x006FA766 not taken: the step at the cursor updates that area's effects holder, moves on and answers 1; the step past
    /// the last (0x006FA746 taken) resets the cursor and answers 0.
    #[test]
    fn csarealist_update_step_updates_one_area_per_call_then_wraps() {
        let (mut w, a, b) = two_areas();
        due_effect(&mut w, a);
        due_effect(&mut w, b);
        assert!(update_step(&mut Functions::new(&mut w)));
        assert!(w.get(a).unwrap().effects.is_empty(), "the first area's effect ended");
        assert_eq!(w.get(b).unwrap().effects.len(), 1, "the second waits for its step");
        assert!(update_step(&mut Functions::new(&mut w)));
        assert!(w.get(b).unwrap().effects.is_empty());
        assert!(!update_step(&mut Functions::new(&mut w)), "the pass is over");
        assert_eq!(w.area_cursor, 0);
    }

    /// The step walks the list's entries in their read order (`CSAreaList::ReadAreas` 0x006FBFF0), not the order the areas
    /// were made in: the area arrived in is made first, but an entry read before it is stepped first.
    #[test]
    fn csarealist_update_step_0x006fa700_walks_the_entries_in_read_order() {
        let mut w = World::default();
        let arrived = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let first = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        list_of(&mut w, &["b", "a"]);
        w.enter(arrived);
        due_effect(&mut w, arrived);
        due_effect(&mut w, first);
        assert!(update_step(&mut Functions::new(&mut w)));
        assert!(
            w.get(first).unwrap().effects.is_empty(),
            "the entry read first is stepped first"
        );
        assert_eq!(
            w.get(arrived).unwrap().effects.len(),
            1,
            "the area made first waits for its entry"
        );
        assert!(update_step(&mut Functions::new(&mut w)));
        assert!(w.get(arrived).unwrap().effects.is_empty());
    }

    /// 0x006FA766 taken: an entry whose area is not there (`GetAreaById` answering none) is passed over, and the step still
    /// moves the cursor on and answers 1, so the pass takes as many steps as the list has entries.
    #[test]
    fn csarealist_update_step_0x006fa766_passes_over_an_entry_with_no_area() {
        let mut w = World::default();
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        list_of(&mut w, &["gone", "a"]);
        w.enter(a);
        due_effect(&mut w, a);
        assert!(
            update_step(&mut Functions::new(&mut w)),
            "the missing area's entry is a step"
        );
        assert_eq!(w.area_cursor, 1);
        assert_eq!(w.get(a).unwrap().effects.len(), 1);
        assert!(update_step(&mut Functions::new(&mut w)));
        assert!(w.get(a).unwrap().effects.is_empty());
        assert!(!update_step(&mut Functions::new(&mut w)), "the pass is over");
    }

    /// 0x005FE200: with no current list nothing is stepped.
    #[test]
    fn csarealist_update_step_with_no_list_steps_nothing() {
        let mut w = World::default();
        assert!(!update_step(&mut Functions::new(&mut w)));
    }

    /// A campaign of two lists, "l" holding a, b and c in the tree's order and "m" holding d, the party in a, which alone is built.
    fn campaign() -> (World, u32) {
        let mut w = World::default();
        let areas = [("a", "l"), ("b", "l"), ("c", "l"), ("d", "m")];
        w.list_order =
            crate::transition::ListOrder(areas.iter().map(|(a, l)| (a.to_string(), l.to_string())).collect());
        w.set_area_lists(areas.iter().map(|(a, l)| (a.to_string(), l.to_string())));
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        crate::area_rules::enter_area(&mut w, a);
        (w, a)
    }

    /// `CSAreaList::LoadAreas` (0x006FABB0) makes every area of the list, in its read order, and not one already made (the
    /// "already loaded" branch at 0x006FAD9C).
    #[test]
    fn csarealist_load_areas_0x006fabb0_builds_the_lists_other_areas_in_order() {
        let (mut w, _) = campaign();
        assert_eq!(crate::transition::areas_to_build(&w), ["b", "c"]);
        w.add(ObjectType::Area, "B", "b", w.module(), Vec3::ZERO);
        assert_eq!(
            crate::transition::areas_to_build(&w),
            ["c"],
            "an area is found by its tag without case"
        );
    }

    /// With every area of the list built, GetObjectByTag finds an object of an area the party has not entered: the tag index
    /// holds every area of the list in memory and their objects (`World::by_tag`).
    #[test]
    fn an_object_of_an_area_of_the_list_not_entered_is_found_by_tag() {
        let (mut w, _) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let d = w.add(ObjectType::Area, "d", "d", w.module(), Vec3::ZERO);
        let in_b = w.add(ObjectType::Creature, "keeper", "keeper", b, Vec3::ZERO);
        w.add(ObjectType::Creature, "far", "far", d, Vec3::ZERO);
        assert_eq!(w.by_tag("keeper", 0), Some(in_b));
        assert_eq!(w.by_tag("far", 0), None, "another list's object is not in the index");
    }

    /// The light loading (state 5, 0x006C7080 finding the target in the list in memory) lets no area go: the area left is kept.
    #[test]
    fn a_transition_within_the_list_lets_no_area_go_0x006c7080() {
        let (mut w, _) = campaign();
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        assert!(crate::transition::areas_to_let_go(&w, "b").is_empty());
    }

    /// A swap to another list drops the list (`CCModule::DropAreaList`), whose destructor destroys every area of it
    /// (`CSAreaList::~CSAreaList` 0x006FBEE0), the ones the party never entered too.
    #[test]
    fn a_swap_lets_go_every_area_of_the_list_0x006fbee0() {
        let (mut w, a) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        assert_eq!(crate::transition::areas_to_let_go(&w, "d"), [a, b]);
    }
}
