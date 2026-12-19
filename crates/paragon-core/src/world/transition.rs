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

/// Where the party arrives: the waypoint's point, and its ahead direction (the waypoint's turn applied to y) and facing
/// in the game's degrees.
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    pub at: Vec3,
    pub ahead: Vec3,
    pub facing: f32,
}

/// Part of `GameModeLoading::PlaceParty` (0x006C73C0): its final GetSafeLocation
/// at 0x006C7664 searches the destination before SetLocation changes the mover's area.
pub fn arrival_spot(
    world: &World,
    tables: &dyn Data,
    area: u32,
    member: u32,
    spot: Vec3,
    scene: &dyn crate::ai::pathfinding::placement::Scene<placement::SafeProbe>,
) -> Option<Vec3> {
    use crate::ai::pathfinding::placement::{ARRIVAL_REACH, SafeLocationAsk};
    use placement::SafeSearch;
    let grid = world.walk_grid(area)?;
    let probe = placement::safe_probe_in(world, tables, member, area, false);
    let ask = SafeLocationAsk {
        min_radius: 0.0,
        max_radius: ARRIVAL_REACH,
        reachable: true,
        snap: true,
    };
    Some(match grid.get_safe_location(Some(scene), spot, ask, &probe) {
        SafeSearch::Found(point) | SafeSearch::Stopped(point) => point,
        // Improvement over the exe (B02): ground a failed slot immediately.
        // Paragon does not step a standing creature's controller on arrival.
        SafeSearch::Nothing => spot.xy().extend(scene.ground_height(spot)),
    })
}

/// How [`place_party`] finds each creature's place: the loading state's byte +0x68 (`loadedFromSave`), which
/// `GameModeLoading::PlaceParty` (0x006C73C0) reads once (0x006C753E).
pub enum PartyPlacing<'a> {
    /// An arrival (the byte clear): the party about the arrival point, and `safe`, the host's `GetSafeLocation`
    /// (0x0073E370 as 0x006C73C0 calls it: within 20 m, the creature's movement path, reachable 1, snap 1, no creature
    /// check, a least radius of 0), which answers the nearest safe place about a spot for a creature, on the ground,
    /// or none.
    Arrival(Arrival, &'a mut dyn FnMut(&World, u32, Vec3) -> Option<Vec3>),
    /// A saved game's load (the byte set): each creature at the place and facing it was read with, nobody
    /// deactivated, no safe place sought.
    Loaded,
}

/// `GameModeLoading::PlaceParty` (0x006C73C0): every creature of the party pool (party+0x244, in its order; the hero
/// is a pool member like any other) put in `area`, the area arrived in. For each, in the exe's order:
/// 1. Its movement controller stopped hard and its path cleared (0x006C74C9, 0x006C74D7), which the host does on its
///    walker (told: `HardStopped`, `PathCleared`).
/// 2. For one that `IsInParty` (0x006C74EF), `CCCreature::Play(1, 1.0, 0x00AFF63C, 1)` (slot 0xB0, 0x006C7511): the
///    members answered, in the pool's order, for the app to play row 1 on.
/// 3. Its place. On an arrival ([`PartyPlacing::Arrival`]) a member of the active party takes the arrival point where
///    it is the controlled creature (its id against `GetControlledCreatureId`'s, 0x006C7588), else its slot of the
///    arrival formation about the point (`PartyFollow::SlotLocation` 0x007605B0 at 0x006C75BF,
///    [`follow::slot_location`] with its arrival flag: the slot `GetFollowerSlot` counts from the controlled creature,
///    0x00631D90, its offset turned to the waypoint's way, moved to free ground, about the point where it has no
///    straight walk to it), and the waypoint's facing; any other pool member is deactivated (`SetActive(0)`) and keeps its own place and
///    facing. On a saved game's load ([`PartyPlacing::Loaded`]) each keeps its own, and nobody is deactivated.
/// 4. On an arrival, for a creature that `IsActive` (slot 0x6C, 0x006C762F), the nearest safe place within 20 m of
///    that place (`GetSafeLocation`), the place itself where none is found.
/// 5. The creature's slot 0xF8 with the area, the place and 0
///    ([`crate::game::commands::script_commands::class_set_location`]: `CCCreature::SetLocation`
///    0x006B6BC0, whole), then `SetOrientation` with the facing.
///
/// Step 5 is where everything a placement does happens, per creature and in the pool's order: its first SPAWN; where
/// it is still in the area left (a transition within the list), its leaving first, the controlled creature's EXIT
/// queued to that area; its entry, the controlled creature's ENTER queued to `area`; its effects applied again; the
/// areas of effect it owns brought along; ENTER queued to each trigger and area of effect it is placed in; its
/// equipped items' effects resumed. Nothing is delivered here: the area's load steps drain the queue
/// ([`crate::world::area::area_load_steps`]).
///
/// Answers the members of step 2. Nothing, and nobody placed, where `area` is no area or the world has no party
/// (0x006C73E2).
///
/// Left:
/// - 0x006C75BF, a slot counted negative (nobody controlled, or the controlled creature outside the party): the
///   table's last here.
/// - 0x006C76D0, the module's ArrivalPoint copied from the request: read only by `CCModule::WriteToSave`'s other branch
///   ([`module_write_to_save_entry`]'s `Left`).
/// - 0x006C76E0, `RefreshAreaCreatureLightSubsets` (0x005D6D10): the renderer's, made as the area is drawn.
/// - 0x006C74C7, the movement controller's owner id: a back-pointer Paragon's walker has no need of.
///
/// A non-party follower (`AddNonPartyFollower`, in the list at party+0x260 and not in the pool) is no part of the
/// placement: the loop walks the pool alone (0x006C742A, 0x006C76AE). The pool members outside the active party come
/// too, whatever their state (AVAILABLE, UNAVAILABLE, SUSPENDED), deactivated at their old place by their own
/// `SetActive(0)` ([`crate::world::objects::script_commands::set_active`]): the scripts activate
/// them there (bhm100tr_jowan_caught finds UNAVAILABLE Jowan and Lily through Party_GetFollowerByTag).
pub fn place_party(world: &mut World, area: u32, mut placing: PartyPlacing<'_>) -> Vec<u32> {
    use crate::game::commands::script_commands::{SET_LOCATION_MODE_MOVE, class_set_location};
    use crate::world::state::movement_controller::{HardStopped, PathCleared};
    let is_area = world.get(area).is_some_and(|a| a.kind == object::ObjectType::Area);
    if !is_area || membership::get_party(world).is_none() {
        return Vec::new();
    }
    let controlled = selection::controlled(world.party_state());
    let mut plays = Vec::new();
    for m in membership::pool(world) {
        // `GetCreatureById` (0x006C7476): an id of the pool that names no creature is passed over.
        let Some(own) = world
            .get(m)
            .filter(|o| o.kind == object::ObjectType::Creature)
            .and(world.place(m))
            .map(|p| p.position)
        else {
            continue;
        };
        // Step 1.
        world.tell(HardStopped { creature: m });
        world.tell(PathCleared { creature: m });
        // Step 2.
        let in_party = membership::in_party(world, m);
        if in_party {
            plays.push(m);
        }
        // Steps 3 and 4.
        let mut spot = own;
        let mut facing = None;
        if let PartyPlacing::Arrival(arrival, safe) = &mut placing {
            if in_party {
                // The controlled creature is put at the point itself (0x006C75D9), every other member at its slot
                // (`SlotLocation` 0x007605B0 at 0x006C75BF).
                spot = if m == controlled {
                    arrival.at
                } else {
                    let slot = follow::slot_raw(world, m, controlled); // CALL 0x00631D90
                    world.with_installed_tables(|g| {
                        follow::slot_location(g, controlled, (arrival.at, arrival.ahead), slot, m, area, true)
                    })
                };
                facing = Some(arrival.facing);
            } else {
                // `creature->SetActive(0)` (slot 0x140, `CCCreature::SetActive` 0x006B5D90) before its `SetLocation`.
                world.with_installed_tables(|game| crate::world::objects::script_commands::set_active(game, m, false));
            }
            if world
                .activity(m)
                .is_some_and(crate::world::state::activity::Activity::is_active)
                && let Some(found) = safe(world, m, spot)
            {
                spot = found;
            }
        }
        // A member's move ending clears its deactivation pending and no more (World::command_ended); its commands'
        // clearing as it leaves its area is silent, so it is cleared here.
        if in_party && let Some(a) = world.activity_mut(m) {
            a.deactivating = false;
        }
        // Step 5.
        world.with_installed_tables(|game| class_set_location(game, m, area, spot, SET_LOCATION_MODE_MOVE));
        if let Some(facing) = facing
            && let Some(o) = world.place_mut(m)
        {
            o.set_facing(facing);
        }
    }
    // The loading mode's LOD pass, due from the placement on (`updateLod`, set right after `PlaceParty` at
    // 0x006C8650), runs `UpdateAILevel` for every creature through the show/hide pass (0x006AA890): the area changed
    // under the party.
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

#[cfg(test)]
mod place_party_tests {
    use super::*;
    use crate::game::party::membership::{ACTIVE, AVAILABLE, set_follower_state};
    use crate::world::state::object::ObjectType;

    /// `GameModeLoading::PlaceParty` (0x006C73C0) deactivates every pool member not in the active party on an arrival
    /// transition without exempting the hero (e.g. solo-companion sequences where the hero is out of the active party).
    #[test]
    fn place_party_deactivates_hero_when_hero_is_not_in_active_party() {
        let mut w = World::default();
        let old = w.add(ObjectType::Area, "old", "old", w.module(), Vec3::ZERO);
        let new = w.add(ObjectType::Area, "new", "new", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, old);
        w.set_active(hero, true);

        let rescuer = w.add(ObjectType::Creature, "rescuer", "rescuer", old, Vec3::ZERO);
        set_follower_state(&mut w, rescuer, ACTIVE);
        set_follower_state(&mut w, hero, AVAILABLE);
        w.party_state_mut().selection.put(&[rescuer]);

        assert!(w.activity(hero).unwrap().is_active());
        assert!(!membership::in_party(&w, hero));

        let arrival = Arrival {
            at: Vec3::new(10.0, 20.0, 0.0),
            ahead: Vec3::X,
            facing: 0.0,
        };
        let mut no_safe = |_: &World, _: u32, _: Vec3| None;
        let played = place_party(&mut w, new, PartyPlacing::Arrival(arrival, &mut no_safe));

        assert_eq!(played, [rescuer]);
        assert!(!w.activity(hero).unwrap().is_active());
        assert_eq!(w.place(hero).unwrap().area, new);
        assert!(w.activity(rescuer).unwrap().is_active());
    }
}
