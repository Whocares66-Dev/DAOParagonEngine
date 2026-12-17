//! An area transition's rules as plain data (issue #392), moved out of the app's world/transition.rs: when a request is
//! dropped, which waypoint it arrives at, which loading screen it shows and how the party is placed about the arrival
//! point. The app unloads and loads the area, reads the walk grid and the ground and moves the camera; what it finds of
//! them comes in as values or as the `safe` closure of [`place_party`].

use crate::ai::ai_level;
use crate::game::party::follow;
use crate::game::party::membership;
use crate::game::party::selection;
use crate::math::Vec3;
use crate::tables::post_game_save;
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;
use crate::world::state::object;
use crate::world::state::object::place::Place;
use crate::world::state::object_table::Objects;

/// A post-campaign save's kind as the loading state carries it ([`crate::save::ask::SaveKind::PostCampaign`]).
const SAVE_KIND_POST_CAMPAIGN: i32 = crate::save::ask::SaveKind::PostCampaign as i32;

/// A transition to the area the party is already in is dropped: the loading mode's state 7 (0x006C7236) finds the
/// target's id equal to the controlled creature's area and sets no load. Nothing is saved, unloaded or loaded, the
/// waypoint isn't read and the arrival isn't reached (DAOLib dev/LOAD_EVENTS.md:202; issue #140). Scripts move within
/// an area with UT_LocalJump and UT_TeamJump instead.
pub fn is_current_area(current: Option<&str>, target: &str) -> bool {
    current.is_some_and(|a| a.eq_ignore_ascii_case(target))
}

/// The point and turn of the waypoint a request names, by tag, without case, in the module's tag index
/// ([`World::get_waypoint_id_by_tag`], `CCModule::GetWaypointIdByTag` 0x005FF890): none for an empty tag or one no
/// waypoint has. Then the point is the origin, facing +y (0x006C7080, 0x006C7288 .. 0x006C7320: the request's tag empty
/// or GetWayPointById null; DAOLib dev/LOAD_EVENTS.md, "An arrival at an empty or unknown waypoint"; #72), and the
/// party is placed about it as about a waypoint (0x006C73C0).
pub fn find_waypoint(world: &World, waypoint: &str) -> Option<(Vec3, crate::math::Quat)> {
    if waypoint.is_empty() {
        return None;
    }
    let found = world.place(world.get_waypoint_id_by_tag(waypoint)?)?;
    Some((found.position, found.rotation))
}

/// The screen the engine shows: LightLoading when the area is in the list in memory (state 5), Loading when another
/// list is swapped in (state 4; 0x006C7080).
pub fn same_list(current: Option<&str>, target: Option<&str>) -> bool {
    current.is_some() && current == target
}

/// The kind `ReadArrivalPoint` (0x006C7080) sets through the loading mode's slot +0x38 (`SetLoadKind`, 0x006C7337) for
/// an area it finds the arrival in: the light loading (5, `PUSH 0x5` at 0x006C72AE, 0x006C7300, 0x006C7318) where the
/// area is of the list in memory, the area list swap (4, `PUSH 0x4` at 0x006C732C) where its list is another or none is
/// current.
pub fn arrival_load_kind(same_list: bool) -> crate::gui::mode_effects::LoadKind {
    use crate::gui::mode_effects::LoadKind;
    if same_list {
        LoadKind::LightLoading
    } else {
        LoadKind::AreaListSwap
    }
}

/// Set the load kind for an arrival. Both arrival kinds use the world map as their load screen and
/// begin a loading state if one is not already active.
pub fn begin_transition_load(
    interface: &mut crate::gui::Interface,
    mut marks: bevy_ecs::change_detection::Mut<'_, crate::save::marks::SaveMarks>,
    same_list: bool,
) {
    let kind = arrival_load_kind(same_list) as i32;
    interface.loading_kind = kind;
    interface.loading_world_map_asked = crate::gui::mode_effects::LoadKind::uses_world_map_as_screen(kind);
    if !interface.loading.active {
        interface.loading.active = true;
        interface.loading_error = 0;
        marks.begin_load();
    }
}

/// Every area list's entries, each by its area's tag with its list: the order a list's entries are read in
/// ([`read_areas`], `CSAreaList::ReadAreas` 0x006FBFF0, from the list's own file `<list>.lst`, the `CResLST` the list
/// is: 0x006FA260), which its load builds them in and its area step walks them in ([`World::current_list_entries`]). A
/// list with no file, whose entries the exe would take from `ResMan::ListNames` over the OVERRIDE module folder's `are`
/// resources (0x006FC202), has the campaign tree's areas of it in the tree's order, naming no id.
#[derive(Clone, Debug, Default)]
pub struct ListOrder(pub Vec<ListEntry>);

/// The Area_ID of a list entry that names no id: what `CSAreaList::ReadAreas` reads where the element has no Area_ID
/// (the default pushed at 0x006FC0E5) and gives every entry it makes of an `are` resource's name (0x006FC25F), and the
/// id `WorldDatabase::AddObjectWithId` (0x004D6610) takes as not asked for.
pub const NO_AREA_ID: u32 = 0xFFFF_FFFF;

/// One entry of an area list (`CSAreaList::Entry`, 0x48 bytes): its area's id first, then its area's name. `id` is the
/// Area_ID the list's file gave it, none for [`NO_AREA_ID`]: the id `CSAreaList::LoadAreas` (0x006FABB0) asks for when
/// it makes the area ([`area_id_asked`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListEntry {
    pub area: String,
    pub list: String,
    pub id: Option<u32>,
}

impl ListEntry {
    /// An entry as it is read: the area's name, its list's, and the Area_ID its element of the list's Area_List holds,
    /// if it has one.
    pub fn read(area: &str, list: &str, area_id: Option<u32>) -> Self {
        Self::from_tag(area.to_owned(), list, area_id)
    }

    fn from_tag(area: String, list: &str, area_id: Option<u32>) -> Self {
        Self {
            area,
            list: list.to_owned(),
            id: area_id.filter(|id| *id != NO_AREA_ID),
        }
    }
}

/// `CSAreaList::ReadAreas` (0x006FBFF0): the entries of the list `list` read from its file's Area_List, in the file's
/// order (the loop 0x006FC0D0-0x006FC165, element `index` from 0). `elements` are the Area_List's elements, each its
/// Area_Name where the element has that field and its Area_ID where it has that one: an element with no Area_Name is
/// passed over (the found flag tested at 0x006FC14A), one with no Area_ID names no id (the default [`NO_AREA_ID`]
/// pushed at 0x006FC0E5). The name is lowered (`CResRef::CopyLowered` 0x00A2A090 at 0x006FC145), and the entry names
/// its area by the tag `tag_of` gives that resource (the campaign's tree), by the lowered name where it gives none. The
/// list read anew, its old entries are gone (the resize to 0 at 0x006FC076).
pub fn read_areas(
    list: &str,
    elements: &[(Option<String>, Option<u32>)],
    tag_of: impl Fn(&str) -> Option<String>,
) -> Vec<ListEntry> {
    elements
        .iter()
        .filter_map(|(name, id)| {
            let name = name.as_deref()?.to_ascii_lowercase();
            let area = tag_of(&name).filter(|t| !t.is_empty()).unwrap_or(name);
            Some(ListEntry::from_tag(area, list, *id))
        })
        .collect()
}

impl ListOrder {
    /// The areas of a list, by tag, in the order its entries are read.
    pub fn areas(&self, list: &str) -> Vec<&str> {
        self.area_tags(list).collect()
    }

    fn area_tags<'a>(&'a self, list: &str) -> impl Iterator<Item = &'a str> {
        self.0.iter().filter(move |e| e.list == list).map(|e| e.area.as_str())
    }

    /// The id the entry of an area of a list holds, the area found by its tag without case: none where the list has no
    /// such entry or its entry names no id.
    pub fn id(&self, list: &str, area: &str) -> Option<u32> {
        self.0
            .iter()
            .find(|e| e.list == list && e.area.eq_ignore_ascii_case(area))
            .and_then(|e| e.id)
    }
}

/// The area object of a tag, compared without case as the module's area map is keyed (`CClientExoApp::GetAreaById` on
/// the id the list's entry holds, called at 0x006FACDF): none where it is not built.
pub fn area_named(world: &World, tag: &str) -> Option<u32> {
    built_areas(world).find_map(|(id, area)| area.tag.eq_ignore_ascii_case(tag).then_some(id))
}

fn built_areas(world: &World) -> impl Iterator<Item = (u32, &object::Object)> {
    let ecs = world.ecs();
    ecs.resource::<Objects>().iter().filter_map(|(id, entity)| {
        let area = ecs.get::<object::Object>(entity)?;
        (area.kind == object::ObjectType::Area).then_some((id, area))
    })
}

/// The areas of the list `arrived` is in whose load is still to run, by tag, in the list's order:
/// `CSAreaList::LoadAreas` (0x006FABB0), one entry a call from the list's cursor (+0xC8), makes and loads
/// (`CCArea::Load` 0x0068B1B0) every area of the list, the one arrived in among the others, each in its entry's turn
/// (the cursor moved on at 0x006FADB6; the switch to the area arrived in is the swap's next step,
/// `SwitchToArrivalArea`). The swap's step 9 runs it until the list is done (`UpdateAreaListSwap` 0x006C8D5F), and step
/// 0xB then adds the waiting objects of every area of the list ([`World::enter_waiting_objects`]), so each one's placed
/// objects get their SPAWN at the list's load.
///
/// The area arrived in is among the answers, in its turn; another area already made is not made again. Where no list
/// holds `arrived` (a level shown alone) it is the one area to load.
///
/// Not ported, no shipped play reaching them: the "already loaded" answer 0x12 (0x006FAD28; a swap destroys the old
/// list's areas, 0x006FBEE0, before it reads the new list, and a game's load starts with none), a null from `operator
/// new` (0x006FAD4A) and a failed `CCArea::Load` (0x006FAD8B), each of which fails the whole load (`FailLoad`,
/// 0x006C8D5F's caller).
pub fn areas_to_build(world: &World, arrived: &str) -> Vec<String> {
    let Some(list) = world.list_named(arrived) else {
        return vec![arrived.to_owned()];
    };
    let built: Vec<_> = built_areas(world).map(|(_, area)| area.tag.as_str()).collect();
    let mut order: Vec<String> = world
        .module_lists()
        .list_order
        .area_tags(&list)
        .filter(|tag| tag.eq_ignore_ascii_case(arrived) || !built.iter().any(|area| area.eq_ignore_ascii_case(tag)))
        .map(str::to_owned)
        .collect();
    if !order.iter().any(|tag| tag.eq_ignore_ascii_case(arrived)) {
        order.insert(0, arrived.to_owned());
    }
    order
}

/// The id an area of a list is made under, as `CSAreaList::LoadAreas` (0x006FABB0) asks for it: the id its entry of the
/// list holds (the entry's first dword, read at 0x006FAC4F), and where the save tree has a struct of the area the id
/// that struct kept instead (`SaveGame::GetAreaStruct` 0x006439A0 at 0x006FACBB, its raw dword 0x17 at 0x006FACD1), so
/// an area comes back as the object it was. `CCArea::CCArea` (0x00688CB0, called at 0x006FAD72) hands it to
/// `CGameObjectArray::AddObject` (0x00A580E0): an id the world has free is granted, another, or none asked for
/// ([`NO_AREA_ID`]), is the next free one (`World::add_as`). The entry then holds the id the area got (0x006FADB4),
/// which the host need not keep: an entry's area is found by its tag ([`area_named`]).
pub fn area_id_asked(world: &World, tag: &str, saved: Option<u32>) -> Option<u32> {
    saved.or_else(|| {
        let list = world.list_named(tag)?;
        world.module_lists().list_order.id(&list, tag)
    })
}

/// The areas a transition to `target` writes into the save tree and lets go, in the list's order
/// ([`areas_in_list_order`]). Within the list in memory, none: the light loading (state 5, 0x006C7080 finding the
/// target in the list at 0x006FA910) keeps every area of it, the one left too. Another list's swap writes every area of
/// the current list (`WriteNextAreaToSave`, state 4 step 4, 0x006C8C0D) and then drops the list
/// (`CCModule::DropAreaList`, step 5), whose destructor destroys each of its areas (`CSAreaList::~CSAreaList`
/// 0x006FBEE0: `CCArea::DestroyContents` and the area's delete for every entry). With no list known (a level shown
/// alone), the area the hero is in.
pub fn areas_to_let_go(world: &World, target: &str) -> Vec<u32> {
    let target_list = world.list_of(target);
    if same_list(world.current_list(), target_list.as_deref()) {
        return Vec::new();
    }
    match world.current_list() {
        Some(_) => areas_in_list_order(world),
        None => world
            .place(world.hero())
            .map(|h| h.area)
            .filter(|a| world.get(*a).is_some_and(|o| o.kind == object::ObjectType::Area))
            .into_iter()
            .collect(),
    }
}

/// The areas of the list in memory in the list's order, as `CSAreaList::WriteNextAreaToSave` (0x006FA5C0) writes them
/// one a call, its cursor walking the entries from the first (a swap's step 4 and a save's step 3 alike): each entry's
/// area where it is built (an entry naming no area passed over), then any area of the list no entry names, by id.
pub fn areas_in_list_order(world: &World) -> Vec<u32> {
    let Some(list) = world.current_list() else {
        return Vec::new();
    };
    let built: Vec<_> = built_areas(world).collect();
    let mut ordered: Vec<u32> = world
        .module_lists()
        .list_order
        .area_tags(list)
        .filter_map(|tag| {
            built
                .iter()
                .find_map(|(id, area)| area.tag.eq_ignore_ascii_case(tag).then_some(*id))
        })
        .collect();
    ordered.dedup();
    for (id, area) in built {
        if area.list == list && !ordered.contains(&id) {
            ordered.push(id);
        }
    }
    ordered
}

/// The list left dropped (`UpdateAreaListSwap` 0x006C8800 step 5, `CCModule::DropAreaList` 0x005FE140): its destructor
/// (`CSAreaList::~CSAreaList` 0x006FBEE0) destroys each area of it with its contents (`CCArea::DestroyContents`
/// 0x00684760), with no event raised to any of them: every projectile (`ClearProjectiles` 0x00442940 in each area's
/// destruction, before its listed objects go: [`crate::game::combat::projectile_manager::clear_projectiles`]), every
/// object in those areas but the party's travelling members, then the areas. The areas were written into the save tree
/// before (step 4); events still queued for the objects' ids stay queued, to reach them when the list is built again
/// under the same ids. Answers the objects let go, the areas excluded, in id order.
pub fn drop_area_list(world: &mut World, areas: &[u32]) -> Vec<u32> {
    use object::ObjectType;
    if areas.is_empty() {
        world.unload(&[]);
        return Vec::new();
    }
    crate::game::combat::projectile_manager::clear_projectiles(world);
    let ecs = world.ecs();
    let travelling = world.party_state().membership.pool();
    let mut gone: Vec<u32> = ecs
        .resource::<Objects>()
        .iter()
        .filter_map(|(id, entity)| {
            let o = ecs.get::<object::Object>(entity)?;
            (matches!(
                o.kind,
                ObjectType::Creature
                    | ObjectType::Placeable
                    | ObjectType::Trigger
                    | ObjectType::Store
                    | ObjectType::Waypoint
                    | ObjectType::AreaOfEffect
                    | ObjectType::Sound
            ) && ecs.get::<Place>(entity).is_some_and(|p| areas.contains(&p.area))
                && !travelling.contains(&id))
            .then_some(id)
        })
        .collect();
    for area in areas {
        if let Some(tag) = world.get(*area).map(|a| a.tag.clone()) {
            world.frame_effects_mut().destroy_area(&tag); // `~CCArea` 0x0068A7E0
        }
    }
    let object_count = gone.len();
    gone.extend_from_slice(areas);
    world.unload(&gone);
    gone.truncate(object_count);
    gone
}

/// Where the party arrives: the waypoint's point, and its right and ahead directions (the waypoint's turn applied to x
/// and y) and facing in the game's degrees.
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    pub at: Vec3,
    pub right: Vec3,
    pub ahead: Vec3,
    pub facing: f32,
}

/// The hero where the transition put it: a teleport a script or a cutscene's end told of it and the host has yet to
/// take (`World::is_placed`) belongs to the area left, and is let go.
pub fn put_hero(world: &mut World, position: Vec3, facing: f32) {
    let hero = world.hero();
    world.unmark_placed(hero);
    if let Some(o) = world.place_mut(hero) {
        o.position = position;
        o.set_facing(facing);
    }
}

/// The party's other members come along, each at its slot of the engine's arrival formation about the waypoint
/// (PlaceParty 0x006C73C0, which asks PartyFollow::SlotLocation 0x007605B0): the slot GetFollowerSlot counts from the
/// controlled creature (0x00631D90, `slot_of`), its offset (x right, y forward, metres) on the sides the party has (the
/// byte +0x450, flipped by a turn against the leader's facing, 0x0062EB50), turned to the waypoint's facing, at the
/// nearest safe place within 20 m (GetSafeLocation 0x0073E370 as 0x006C73C0 calls it: the spot if it is free, else
/// square rings about it by half a cell, a line from the spot to the place asked), which `safe` finds from the world,
/// the member and the spot, putting the point on the ground (0x0073E75B) or giving none, and which is asked only for a
/// member that `IsActive` (0x006C762F); all facing the waypoint's way; their commands dropped (draw_made draws them in
/// the new area). The hero is a pool member like any other: controlled, it takes the point; with another creature
/// controlled, its own slot behind that one (0x006C7588).
///
/// Every pool creature's movement controller is stopped hard and its path cleared first (0x006C74C9, 0x006C74D7), which
/// the host does on its walker (told: `HardStopped`, `PathCleared`).
///
/// Left:
/// - 0x006C73E2, no player or no party: every caller runs inside a game, which has both.
/// - 0x006C753E, the loading state's byte +0x68 (each creature kept at its own place and facing, no safe search):
///   `UpdateGameLoad`'s path alone, and a game load's party is placed from the save tree, not through here.
/// - 0x006C75BF, `SlotLocation`'s free-ground step and its walk test to the leader (0x00760708): this fn holds the
///   world and the host's GetSafeLocation, no walk grid (`crate::game::party::follow::arrival_reach`'s `Left`). A slot
///   counted negative (nobody controlled, or the controlled creature outside the party) takes the table's last here.
/// - 0x006C76D0, the module's ArrivalPoint copied from the request: read only by `CCModule::WriteToSave`'s other branch
///   ([`module_write_to_save_entry`]'s `Left`).
/// - 0x006C76E0, `RefreshAreaCreatureLightSubsets` (0x005D6D10): the renderer's, made as the area is drawn.
/// - 0x006C74C7, the movement controller's owner id: a back-pointer Paragon's walker has no need of.
///
/// A non-party follower (`AddNonPartyFollower`, in the list at party+0x260 and not in the pool) is no part of the
/// arrival: the loop walks the pool at party+0x244 alone (0x006C742A, 0x006C76AE).
///
/// Answers the members to play row 1 on, in the pool's order: `CCCreature::Play(1, 1.0, 0x00AFF63C, 1)` (slot 0xB0,
/// 0x006C7511) for each creature of the pool that `IsInParty` (0x006C74EF), the controlled creature among them, after
/// its movement is stopped and its path cleared (here, its commands dropped); the app plays them.
///
/// The rest of the party pool comes too, whatever its state (AVAILABLE, UNAVAILABLE, SUSPENDED): not into the formation
/// but deactivated at its old place (the arrival, 0x006C73C0, walks the pool at party+0x244 and gives each member
/// outside the active party SetActive(false), its coordinates kept; lib-agent-2's reading). The scripts activate them
/// there (bhm100tr_jowan_caught finds UNAVAILABLE Jowan and Lily through Party_GetFollowerByTag).
pub fn place_party(
    world: &mut World,
    arrival: Arrival,
    mut safe: impl FnMut(&World, u32, Vec3) -> Option<Vec3>,
) -> Vec<u32> {
    let hero = world.hero();
    let Some(area) = world.place(hero).map(|h| h.area) else {
        return Vec::new();
    };
    // The host places the formation before the area's arrival callbacks. A carried
    // aura scans here, so deferring this until those callbacks loses its ENTERs.
    world.prepare_party_arrival(area);
    let plays: Vec<u32> = world
        .party_state()
        .membership
        .active()
        .iter()
        .copied()
        .filter(|m| world.get(*m).is_some())
        .collect();
    let controlled = selection::controlled(world.party_state());
    // The loop walks the whole pool, the hero too (0x006C7476): the controlled creature is put at the arrival point
    // (its id against `GetControlledCreatureId`'s, 0x006C7588) and every other member of the party at its slot
    // (0x006C75BF), the hero among them where another creature is controlled; each is then run through GetSafeLocation
    // as any active member is (0x006C762F, the CALL at 0x006C7636's fall-through). The app has put the hero on the
    // point already (`put_hero`), so a controlled hero is moved only where the search finds another spot.
    let pool = membership::pool(world);
    // Every creature of the pool, in the party or out of it, is stopped before it is placed: its movement controller
    // hard (`MovementController::HardStop` 0x00A63AF0 at 0x006C74C9) and its path cleared (`MovementPath::Clear`
    // 0x00A62F30 at 0x006C74D7); the host does both on the creature's walker.
    for &m in &pool {
        world.tell(crate::world::state::movement_controller::HardStopped { creature: m });
        world.tell(crate::world::state::movement_controller::PathCleared { creature: m });
    }
    // Every pool creature is then put in the area through its slot 0xF8 (`creature->SetLocation(area, &safe, 0)`, the
    // loop's last call but one, 0x006C73C0): `CCCreature::SetLocation` 0x006B6BC0, whose head queues the creature's
    // SPAWN where its first-entry flag (+0xC54) is clear and sets the flag ([`World::add_to_area`]). A hero just made
    // is the one pool creature no area's read and no script's CreateObject has put in an area: its first arrival is
    // where player_core's SPAWN gives it its heartbeat (InitHeartbeat at player_core.ncs 0x120a). A creature a save
    // restored has the flag set by its load (`CCCreature::LoadFromStruct` 0x006BE980). The exe sends it only where the
    // creature's area is another (0x006B6BC0's first test); the load has put the hero in the area already
    // ([`crate::world::area::enter_area`]), so the flag alone decides here.
    for &m in &pool {
        world.add_to_area(m);
    }
    for m in pool.into_iter().filter(|m| *m != hero && !plays.contains(m)) {
        world.put_in_area(m, area);
        object::set_object_active(world, m, false); // CCObject::SetActive 0x00698CD0
    }
    let swapped = world.party_state().follow.swapped;
    for &member in &plays {
        // A creature in neither list counts as the last (-1 past the table: slot_raw's), which the table's last slot
        // takes as a slot past it does.
        let slot = follow::slot_of(world, member, controlled).unwrap_or(crate::game::party::follow::SLOTS);
        // The controlled creature is put at the arrival point itself (0x006C75D9).
        let (x, y) = if member == controlled {
            (0.0, 0.0)
        } else {
            follow::slot_offset(slot, true, swapped)
        };
        let mut spot = arrival.at + arrival.right * x + arrival.ahead * y;
        // `GetSafeLocation` is run for a creature that `IsActive` (slot 0x6C, 0x006C762F).
        let mut moved = member != hero || member != controlled;
        if world
            .activity(member)
            .is_some_and(crate::world::state::activity::Activity::is_active)
            && let Some(found) = safe(world, member, spot)
        {
            spot = found;
            moved = true;
        }
        if let Some(o) = world.place_mut(member) {
            o.position = spot;
            o.set_facing(arrival.facing);
        }
        // A member's move ending clears its deactivation pending and no more (World::command_ended); this drop of its
        // move is silent, so it is cleared here.
        if let Some(a) = world.activity_mut(member) {
            a.deactivating = false;
        }
        if let Some(q) = world.orders_mut(member) {
            q.commands.clear();
            q.current = None;
        }
        world.put_in_area(member, area);
        // `CCCreature::SetLocation` (0x006B6BC0, CALL at 0x006B6DEC) resumes the equipped items' effects after
        // placing the creature in the new area, pairing symmetrically with `party_leaves_area`'s
        // `SetEquippedItemsEffectsActive(false)` (`CCCreature::RemoveFromArea` 0x006B6F44) so weapon/item VFX
        // such as Flaming Weapons and runes survive area transitions.
        world.with_installed_tables(|f| {
            // As in creature_set_location_tail, bring the creature's attached areas into the new
            // area before resuming equipment. RemoveFromArea left them outside every area.
            crate::game::combat::aoe::carry_attached(f, member);
            crate::game::effects::suspend::set_equipped_items_effects_active(f, member, true);
        });
        // sf-creatures (#18): placed as a teleport, so that a member already drawn (one the area itself places, entered
        // again: the camp's Alistair, Daveth and Jory back from the Wilds, drawn by spawn_area where the script world
        // had them, in the area left) is put at its slot with no streak of its effects along the way.
        if moved {
            world.mark_placed(member);
        }
    }
    // The area changed under the party: UpdateAILevel for every creature (the show/hide pass, 0x006AA890).
    ai_level::update_all_ai_levels(world);
    plays
}

/// The row of [`post_game_save`] a post-campaign save's entry is read at (`PUSH 0x1` at 0x005FEDAB and 0x005FEDC3).
pub const POST_CAMPAIGN_ENTRY_ROW: i32 = 1;

/// The entry the module writes into the campaign struct: the area list (field 0x42CC) and the area (0x42CD) the game
/// comes back to, and the place in it (0x42CE, 0x42CF) of `creature`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedEntry {
    pub area_list: String,
    pub area: String,
    /// The creature whose position (+0x120) and orientation (+0x130) are the entry place.
    pub creature: u32,
}

/// `CCModule::WriteToSave` (0x005FEC00)'s entry: with a current area list (module +0x2CC, `JZ` at 0x005FEC91) and a
/// controlled creature (0x005FECA8) in an area (slot 0xA0, 0x005FECD6), the list's name (its +0x68 resref, 0x005FECDC
/// to 0x005FED02) and the creature's area's tag (0x005FED07 to 0x005FED34), and the creature's own place (0x005FEDF5,
/// 0x005FEE0A). A post-campaign save (`save_kind` [`SAVE_KIND_POST_CAMPAIGN`]) takes each name the table
/// [`post_game_save`] gives at its row [`POST_CAMPAIGN_ENTRY_ROW`] instead (the string getter, slot +0x20, at
/// 0x005FEDAF and 0x005FEDC7, which leaves a name as it was where the cell is not there), where the tables hold that
/// table (`JZ` at 0x005FED97 on its lookup, [`post_game_save::present`]). None: the other branch (0x005FEE3F), which a
/// save in play does not take.
///
/// Left: the other branch's entry (0x005FEE3F to 0x005FEECF: the module's own list +0xD0, area +0x114 and place +0x150,
/// +0x160, the ones it was loaded with), taken with no current list or no controlled creature in an area: the one
/// caller, the loading mode's worker (`GameModeLoading::Worker` 0x006C6520, its state 2), hands the same list (module
/// +0x2CC) to `CSAreaList::PrepareSaveStructs` right after this call, and a save is asked for only in a game whose
/// player controls a creature. The test that the game is in the loading mode (`GameModeController::IsLoading`
/// 0x00640070 at 0x005FED51) and of that mode's data (0x005FED6C, 0x005FED76), which always hold in that worker. The
/// creature's game object (its slot 0x10, 0x005FECBC), which every creature has.
pub fn module_write_to_save_entry(world: &World, save_kind: i32, tables: &dyn Data) -> Option<SavedEntry> {
    let area_list = world.current_list()?.to_owned();
    let creature = selection::controlled(world.party_state());
    let area = world
        .get(world.place(creature)?.area)
        .filter(|a| a.kind == object::ObjectType::Area)?
        .tag
        .clone();
    let mut entry = SavedEntry {
        area_list,
        area,
        creature,
    };
    if save_kind == SAVE_KIND_POST_CAMPAIGN && post_game_save::present(tables) {
        // The string getter (slot +0x20, 0x005FEDAF and 0x005FEDC7) writes a name only where its cell is there.
        if let Some(list) = post_game_save::area_list(tables, POST_CAMPAIGN_ENTRY_ROW) {
            entry.area_list = list;
        }
        if let Some(area) = post_game_save::area(tables, POST_CAMPAIGN_ENTRY_ROW) {
            entry.area = area;
        }
    }
    Some(entry)
}

/// `GameModeLoading::Worker` (0x006C6520), state 5: the place and the turn (the saved quaternion) the hero's record is
/// written with (`CCPlayer::WriteToSave` 0x0069D450, the hero's record through its slot 0x54) where they are not the
/// hero's own. A post-campaign save (`save_kind` [`SAVE_KIND_POST_CAMPAIGN`], `CMP dword ptr [ESI + 0xc], 0x3` at
/// 0x006C66E2) moves the hero (`CCParty::GetHero` 0x006C6708) for the write: `CCObject::SetPosition(place, 0)`
/// (0x006C67D7) to the place [`post_game_save`] gives at its row [`POST_CAMPAIGN_ENTRY_ROW`] (the float getter, slot
/// +0x24, which leaves a 0 where the cell is not there: `FLDZ` at 0x006C6781 and 0x006C67DC) and
/// `CCObject::SetOrientation` (0x006C6830) to the vector the table gives; then, the record written (0x006C6841), back
/// to the place (0x006C684F) and the vector (0x006C685E) it had. Each `SetPosition` is the engine's whole one
/// (`placement::set_position`: no snap in the loading mode, which the worker runs in; the areas of effect the hero
/// carries taken along; the hero's regions refreshed, an EXIT and then an ENTER queued where it stands in one), so the
/// world is left as it was but for the events queued, which the save's event queue (state 7, 0x006C6943) is written
/// with. Where the tables hold no such table (`JZ` at 0x006C677B on its lookup, [`post_game_save::present`]) the hero
/// is not moved and the record is the hero's own. None: the hero's own place and turn.
///
/// Left: the test of a player (the app's +0xD0, `JZ` at 0x006C66DC) and of a party (0x006C66F9), which a game in play
/// has, and the post-campaign save that finds no hero creature (`JZ` at 0x006C6719), which writes no player at all: the
/// party of a game in play has its hero.
pub fn game_mode_loading_worker_hero_place(
    world: &mut World,
    tables: &dyn Data,
    save_kind: i32,
) -> Option<([f32; 3], [f32; 4])> {
    if save_kind != SAVE_KIND_POST_CAMPAIGN || !post_game_save::present(tables) {
        return None;
    }
    let hero = world.hero();
    let (place, turn) = world.place(hero).map(|h| (h.position, h.orientation))?;
    // The float getter (slot +0x24) leaves its out's 0 where the cell is absent (`FLDZ` at 0x006C6781, 0x006C67DC).
    let row = POST_CAMPAIGN_ENTRY_ROW;
    let table_place = Vec3::new(
        post_game_save::position_x(tables, row),
        post_game_save::position_y(tables, row),
        post_game_save::position_z(tables, row),
    );
    let table_turn = Vec3::new(
        post_game_save::orientation_x(tables, row),
        post_game_save::orientation_y(tables, row),
        post_game_save::orientation_z(tables, row),
    );
    placement::set_position(world, tables, hero, table_place, false); // CALL 0x00695540 at 0x006C67D7
    if let Some(h) = world.place_mut(hero) {
        h.orientation = table_turn; // CALL 0x00694CE0 at 0x006C6830
    }
    // `CCPlayer::WriteToSave` (CALL at 0x006C6841): the record's place and quaternion, read while the hero stands
    // there.
    let written = world.get(hero).zip(world.place(hero)).map(|(h, h_place)| {
        (
            h_place.position.to_array(),
            h_place.saved_rotation(h, world.placeable(hero)).to_array(),
        )
    });
    placement::set_position(world, tables, hero, place, false); // CALL 0x00695540 at 0x006C684F
    if let Some(h) = world.place_mut(hero) {
        h.orientation = turn; // CALL 0x00694CE0 at 0x006C685E
    }
    written
}
