//! An area transition's rules as plain data (issue #392), moved out of the app's world/transition.rs: when a request is dropped, which
//! waypoint it arrives at, which loading screen it shows and how the party is placed about the arrival point. The app unloads and
//! loads the area, reads the walk grid and the ground and moves the camera; what it finds of them comes in as values or as the
//! `safe` closure of [`place_party`].

use crate::math::Vec3;
use crate::world::World;

/// A post-campaign save's kind as the loading state carries it ([`crate::save::ask::SaveKind::PostCampaign`]).
const SAVE_KIND_POST_CAMPAIGN: i32 = crate::save::ask::SaveKind::PostCampaign as i32;

/// A transition to the area the party is already in is dropped: the loading mode's state 7 (0x006C7236) finds the target's id
/// equal to the controlled creature's area and sets no load. Nothing is saved, unloaded or loaded, the waypoint isn't read and the
/// arrival isn't reached (DAOLib dev/LOAD_EVENTS.md:202; issue #140). Scripts move within an area with UT_LocalJump and
/// UT_TeamJump instead.
pub fn is_current_area(current: Option<&str>, target: &str) -> bool {
    current.is_some_and(|a| a.eq_ignore_ascii_case(target))
}

/// The point and turn of the waypoint a request names, by tag, without case, in the module's tag index
/// ([`World::get_waypoint_id_by_tag`], `CCModule::GetWaypointIdByTag` 0x005FF890): none for an empty tag or one no waypoint
/// has. Then the point is the origin, facing +y (0x006C7080, 0x006C7288 .. 0x006C7320: the request's tag empty or
/// GetWayPointById null; DAOLib dev/LOAD_EVENTS.md, "An arrival at an empty or unknown waypoint"; #72), and the party is
/// placed about it as about a waypoint (0x006C73C0).
pub fn find_waypoint(world: &World, waypoint: &str) -> Option<(Vec3, crate::math::Quat)> {
    if waypoint.is_empty() {
        return None;
    }
    let found = world.get(world.get_waypoint_id_by_tag(waypoint)?)?;
    Some((found.position, found.rotation))
}

/// The screen the engine shows: LightLoading when the area is in the list in memory (state 5), Loading when another list is
/// swapped in (state 4; 0x006C7080).
pub fn same_list(current: Option<&str>, target: Option<&str>) -> bool {
    current.is_some() && current == target
}

/// The kind `ReadArrivalPoint` (0x006C7080) sets through the loading mode's slot +0x38 (`SetLoadKind`, 0x006C7337) for an area
/// it finds the arrival in: the light loading (5, `PUSH 0x5` at 0x006C72AE, 0x006C7300, 0x006C7318) where the area is of the
/// list in memory, the area list swap (4, `PUSH 0x4` at 0x006C732C) where its list is another or none is current.
pub fn arrival_load_kind(same_list: bool) -> crate::gui::mode_effects::LoadKind {
    use crate::gui::mode_effects::LoadKind;
    if same_list {
        LoadKind::LightLoading
    } else {
        LoadKind::AreaListSwap
    }
}

/// Every area list's entries, each by its area's tag with its list: the order a list's entries are read in
/// ([`read_areas`], `CSAreaList::ReadAreas` 0x006FBFF0, from the list's own file `<list>.lst`, the `CResLST` the list is:
/// 0x006FA260), which its load builds them in and its area step walks them in ([`World::current_list_entries`]). A list
/// with no file, whose entries the exe would take from `ResMan::ListNames` over the OVERRIDE module folder's `are`
/// resources (0x006FC202), has the campaign tree's areas of it in the tree's order, naming no id.
#[derive(Clone, Debug, Default)]
pub struct ListOrder(pub Vec<ListEntry>);

/// The Area_ID of a list entry that names no id: what `CSAreaList::ReadAreas` reads where the element has no Area_ID (the
/// default pushed at 0x006FC0E5) and gives every entry it makes of an `are` resource's name (0x006FC25F), and the id
/// `WorldDatabase::AddObjectWithId` (0x004D6610) takes as not asked for.
pub const NO_AREA_ID: u32 = 0xFFFF_FFFF;

/// One entry of an area list (`CSAreaList::Entry`, 0x48 bytes): its area's id first, then its area's name. `id` is the
/// Area_ID the list's file gave it, none for [`NO_AREA_ID`]: the id `CSAreaList::LoadAreas` (0x006FABB0) asks for when it
/// makes the area ([`area_id_asked`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListEntry {
    pub area: String,
    pub list: String,
    pub id: Option<u32>,
}

impl ListEntry {
    /// An entry as it is read: the area's name, its list's, and the Area_ID its element of the list's Area_List holds, if
    /// it has one.
    pub fn read(area: &str, list: &str, area_id: Option<u32>) -> Self {
        Self {
            area: area.to_owned(),
            list: list.to_owned(),
            id: area_id.filter(|id| *id != NO_AREA_ID),
        }
    }
}

/// `CSAreaList::ReadAreas` (0x006FBFF0): the entries of the list `list` read from its file's Area_List, in the file's order
/// (the loop 0x006FC0D0-0x006FC165, element `index` from 0). `elements` are the Area_List's elements, each its Area_Name where
/// the element has that field and its Area_ID where it has that one: an element with no Area_Name is passed over (the found
/// flag tested at 0x006FC14A), one with no Area_ID names no id (the default [`NO_AREA_ID`] pushed at 0x006FC0E5). The name
/// is lowered (`CResRef::CopyLowered` 0x00A2A090 at 0x006FC145), and the entry names its area by the tag `tag_of` gives that
/// resource (the campaign's tree), by the lowered name where it gives none. The list read anew, its old entries are gone
/// (the resize to 0 at 0x006FC076).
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
            Some(ListEntry::read(&area, list, *id))
        })
        .collect()
}

impl ListOrder {
    /// The areas of a list, by tag, in the order its entries are read.
    pub fn areas(&self, list: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|e| e.list == list)
            .map(|e| e.area.as_str())
            .collect()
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

/// The area object of a tag, compared without case as the module's area map is keyed (`CClientExoApp::GetAreaById` on the id
/// the list's entry holds, called at 0x006FACDF): none where it is not built.
pub fn area_named(world: &World, tag: &str) -> Option<u32> {
    let mut found: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|id| {
            world.get(*id).is_some_and(|o| {
                o.kind == crate::world::state::object::ObjectType::Area && o.tag.eq_ignore_ascii_case(tag)
            })
        })
        .collect();
    found.sort_unstable();
    found.first().copied()
}

/// The areas of the list `arrived` is in whose load is still to run, by tag, in the list's order: `CSAreaList::LoadAreas`
/// (0x006FABB0), one entry a call from the list's cursor (+0xC8), makes and loads (`CCArea::Load` 0x0068B1B0) every area of the
/// list, the one arrived in among the others, each in its entry's turn (the cursor moved on at 0x006FADB6; the switch to the
/// area arrived in is the swap's next step, `SwitchToArrivalArea`). The swap's step 9 runs it until the list is done
/// (`UpdateAreaListSwap` 0x006C8D5F), and step 0xB then adds the waiting objects of every area of the list
/// ([`World::enter_waiting_objects`]), so each one's placed objects get their SPAWN at the list's load.
///
/// The area arrived in is among the answers, in its turn; another area already made is not made again. Where no list holds
/// `arrived` (a level shown alone) it is the one area to load.
///
/// Not ported, no shipped play reaching them: the "already loaded" answer 0x12 (0x006FAD28; a swap destroys the old list's
/// areas, 0x006FBEE0, before it reads the new list, and a game's load starts with none), a null from `operator new`
/// (0x006FAD4A) and a failed `CCArea::Load` (0x006FAD8B), each of which fails the whole load (`FailLoad`, 0x006C8D5F's
/// caller).
pub fn areas_to_build(world: &World, arrived: &str) -> Vec<String> {
    let Some(list) = world.list_named(arrived) else {
        return vec![arrived.to_owned()];
    };
    let mut order: Vec<String> = world
        .list_order
        .areas(&list)
        .into_iter()
        .filter(|tag| tag.eq_ignore_ascii_case(arrived) || area_named(world, tag).is_none())
        .map(str::to_owned)
        .collect();
    if !order.iter().any(|tag| tag.eq_ignore_ascii_case(arrived)) {
        order.insert(0, arrived.to_owned());
    }
    order
}

/// The id an area of a list is made under, as `CSAreaList::LoadAreas` (0x006FABB0) asks for it: the id its entry of the
/// list holds (the entry's first dword, read at 0x006FAC4F), and where the save tree has a struct of the area the id that
/// struct kept instead (`SaveGame::GetAreaStruct` 0x006439A0 at 0x006FACBB, its raw dword 0x17 at 0x006FACD1), so an area
/// comes back as the object it was. `CCArea::CCArea` (0x00688CB0, called at 0x006FAD72) hands it to
/// `CGameObjectArray::AddObject` (0x00A580E0): an id the world has free is granted, another, or none asked for
/// ([`NO_AREA_ID`]), is the next free one (`World::add_as`). The entry then holds the id the area got (0x006FADB4), which
/// the host need not keep: an entry's area is found by its tag ([`area_named`]).
pub fn area_id_asked(world: &World, tag: &str, saved: Option<u32>) -> Option<u32> {
    saved.or_else(|| {
        let list = world.list_named(tag)?;
        world.list_order.id(&list, tag)
    })
}

/// The areas a transition to `target` writes into the save tree and lets go, in the list's order ([`areas_in_list_order`]).
/// Within the list in memory, none: the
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
    match world.current_list() {
        Some(_) => areas_in_list_order(world),
        None => world
            .get(world.hero())
            .map(|h| h.area)
            .filter(|a| {
                world
                    .get(*a)
                    .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Area)
            })
            .into_iter()
            .collect(),
    }
}

/// The areas of the list in memory in the list's order, as `CSAreaList::WriteNextAreaToSave` (0x006FA5C0) writes them one a
/// call, its cursor walking the entries from the first (a swap's step 4 and a save's step 3 alike): each entry's area where
/// it is built (an entry naming no area passed over), then any area of the list no entry names, by id.
pub fn areas_in_list_order(world: &World) -> Vec<u32> {
    let Some(list) = world.current_list() else {
        return Vec::new();
    };
    let mut ordered: Vec<u32> = world
        .list_order
        .areas(list)
        .into_iter()
        .filter_map(|tag| area_named(world, tag))
        .collect();
    let mut rest: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|id| {
            !ordered.contains(id)
                && world
                    .get(*id)
                    .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Area && o.list == list)
        })
        .collect();
    rest.sort_unstable();
    ordered.dedup();
    ordered.extend(rest);
    ordered
}

/// The list left dropped (`UpdateAreaListSwap` 0x006C8800 step 5, `CCModule::DropAreaList` 0x005FE140): its destructor
/// (`CSAreaList::~CSAreaList` 0x006FBEE0) destroys each area of it with its contents (`CCArea::DestroyContents` 0x00684760),
/// with no event raised to any of them: every object in those areas but the party's travelling members, then the areas.
/// The areas were written into the save tree before (step 4); events still queued for the objects' ids stay queued, to
/// reach them when the list is built again under the same ids. Answers the objects let go, the areas excluded, in id order.
pub fn drop_area_list(world: &mut World, areas: &[u32]) -> Vec<u32> {
    use crate::world::state::object::ObjectType;
    let travelling = crate::game::party::membership::travelling(world);
    let mut gone: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|id| {
            world.get(*id).is_some_and(|o| {
                areas.contains(&o.area)
                    && matches!(
                        o.kind,
                        ObjectType::Creature
                            | ObjectType::Placeable
                            | ObjectType::Trigger
                            | ObjectType::Store
                            | ObjectType::Waypoint
                            | ObjectType::AreaOfEffect
                            | ObjectType::Sound
                    )
                    && !travelling.contains(id)
            })
        })
        .collect();
    gone.sort_unstable();
    for area in areas {
        if let Some(tag) = world.get(*area).map(|a| a.tag.clone()) {
            world.frame_effects.destroy_area(&tag); // `~CCArea` 0x0068A7E0
        }
    }
    let mut unloaded = gone.clone();
    unloaded.extend_from_slice(areas);
    world.unload(&unloaded);
    gone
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
/// the waypoint's way; their commands dropped (draw_made draws them in the new area). The hero is a pool member like any
/// other: controlled, it takes the point; with another creature controlled, its own slot behind that one (0x006C7588).
///
/// Every pool creature's movement controller is stopped hard and its path cleared first (0x006C74C9, 0x006C74D7), which
/// the host does on its walker (`World::hard_stops`, `World::path_clears`).
///
/// Left:
/// - 0x006C73E2, no player or no party: every caller runs inside a game, which has both.
/// - 0x006C753E, the loading state's byte +0x68 (each creature kept at its own place and facing, no safe search):
///   `UpdateGameLoad`'s path alone, and a game load's party is placed from the save tree, not through here.
/// - 0x006C75BF, `SlotLocation`'s free-ground step and its walk test to the leader (0x00760708): this fn holds the world and
///   the host's GetSafeLocation, no walk grid (`crate::game::party::follow::arrival_reach`'s `Left`). A slot counted negative
///   (nobody controlled, or the controlled creature outside the party) takes the table's last here.
/// - 0x006C76D0, the module's ArrivalPoint copied from the request: read only by `CCModule::WriteToSave`'s other branch
///   ([`module_write_to_save_entry`]'s `Left`).
/// - 0x006C76E0, `RefreshAreaCreatureLightSubsets` (0x005D6D10): the renderer's, made as the area is drawn.
/// - 0x006C74C7, the movement controller's owner id: a back-pointer Paragon's walker has no need of.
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
    let plays: Vec<u32> = crate::game::party::membership::members(world)
        .into_iter()
        .filter(|m| world.get(*m).is_some())
        .collect();
    let controlled = crate::game::party::selection::controlled(world);
    // The loop walks the whole pool, the hero too (0x006C7476): the controlled creature is put at the arrival point (its id
    // against `GetControlledCreatureId`'s, 0x006C7588) and every other member of the party at its slot (0x006C75BF), the hero
    // among them where another creature is controlled; each is then run through GetSafeLocation as any active member is
    // (0x006C762F, the CALL at 0x006C7636's fall-through). The app has put the hero on the point already (`put_hero`), so a
    // controlled hero is moved only where the search finds another spot.
    let members = plays.clone();
    let pool = crate::game::party::membership::pool(world);
    // Every creature of the pool, in the party or out of it, is stopped before it is placed: its movement controller hard
    // (`MovementController::HardStop` 0x00A63AF0 at 0x006C74C9) and its path cleared (`MovementPath::Clear` 0x00A62F30 at
    // 0x006C74D7); the host does both on the creature's walker.
    for &m in &pool {
        world.hard_stops.push(m);
        world.path_clears.push(m);
    }
    let rest: Vec<u32> = pool
        .into_iter()
        .filter(|m| *m != hero && !members.contains(m))
        .collect();
    for m in rest {
        world.put_in_area(m, area);
        crate::world::state::object::set_object_active(world, m, false); // CCObject::SetActive 0x00698CD0
    }
    let swapped = world.party_state.follow.swapped;
    for member in members {
        // A creature in neither list counts as the last (-1 past the table: slot_raw's), which the table's last slot takes as a
        // slot past it does.
        let slot =
            crate::game::party::follow::slot_of(world, member, controlled).unwrap_or(crate::game::party::follow::SLOTS);
        // The controlled creature is put at the arrival point itself (0x006C75D9).
        let (x, y) = if member == controlled {
            (0.0, 0.0)
        } else {
            crate::game::party::follow::slot_offset(slot, true, swapped)
        };
        let mut spot = arrival.at + arrival.right * x + arrival.ahead * y;
        // `GetSafeLocation` is run for a creature that `IsActive` (slot 0x6C, 0x006C762F).
        let mut moved = member != hero || member != controlled;
        if world.get(member).is_some_and(|o| o.is_active())
            && let Some(found) = safe(world, member, spot)
        {
            spot = found;
            moved = true;
        }
        if let Some(o) = world.get_mut(member) {
            o.position = spot;
            o.set_facing(arrival.facing);
            o.commands.clear();
            o.current = None;
            // A member's move ending clears its deactivation pending and no more (World::command_ended); this drop of its move is
            // silent, so it is cleared here.
            o.deactivating = false;
        }
        world.put_in_area(member, area);
        // sf-creatures (#18): placed, so that a member already drawn (one the area itself places, entered again: the camp's
        // Alistair, Daveth and Jory back from the Wilds, drawn by spawn_area where the script world had them, in the area left)
        // is moved to its slot rather than its old place copied back from its entity (places_to_world).
        if moved && !world.placed.contains(&member) {
            world.placed.push(member);
        }
    }
    // The area changed under the party: UpdateAILevel for every creature (the show/hide pass, 0x006AA890).
    crate::ai::ai_level::update_all_ai_levels(world);
    plays
}

/// The m2da_base table a post-campaign save's entry names are read from (`PUSH 0x120` at 0x005FED89).
pub const POST_CAMPAIGN_ENTRY_TABLE: i32 = 0x120;

/// The row of [`POST_CAMPAIGN_ENTRY_TABLE`] read (`PUSH 0x1` at 0x005FEDAB and 0x005FEDC3).
pub const POST_CAMPAIGN_ENTRY_ROW: i32 = 1;

/// The hash of the column naming a post-campaign save's entry list (`PUSH 0x64210c1b` at 0x005FEDA6).
pub const POST_CAMPAIGN_LIST_HASH: u32 = 0x6421_0C1B;

/// The hash of the column naming a post-campaign save's entry area (`PUSH 0x4f978e51` at 0x005FEDBE).
pub const POST_CAMPAIGN_AREA_HASH: u32 = 0x4F97_8E51;

/// The entry the module writes into the campaign struct: the area list (field 0x42CC) and the area (0x42CD) the game comes
/// back to, and the place in it (0x42CE, 0x42CF) of `creature`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedEntry {
    pub area_list: String,
    pub area: String,
    /// The creature whose position (+0x120) and orientation (+0x130) are the entry place.
    pub creature: u32,
}

/// `CCModule::WriteToSave` (0x005FEC00)'s entry: with a current area list (module +0x2CC, `JZ` at 0x005FEC91) and a
/// controlled creature (0x005FECA8) in an area (slot 0xA0, 0x005FECD6), the list's name (its +0x68 resref, 0x005FECDC to
/// 0x005FED02) and the creature's area's tag (0x005FED07 to 0x005FED34), and the creature's own place (0x005FEDF5,
/// 0x005FEE0A). A post-campaign save (`save_kind` [`SAVE_KIND_POST_CAMPAIGN`]) takes each name the table
/// [`POST_CAMPAIGN_ENTRY_TABLE`] gives at its row [`POST_CAMPAIGN_ENTRY_ROW`] instead (the string getter, slot +0x20, at
/// 0x005FEDAF and 0x005FEDC7, which leaves a name as it was where the cell is not there); `data` is the install's tables, none
/// where the install has no such table (`JZ` at 0x005FED97). None: the other branch (0x005FEE3F), which a save in play does
/// not take.
///
/// Left: the other branch's entry (0x005FEE3F to 0x005FEECF: the module's own list +0xD0, area +0x114 and place +0x150,
/// +0x160, the ones it was loaded with), taken with no current list or no controlled creature in an area: the one caller,
/// the loading mode's worker (`GameModeLoading::Worker` 0x006C6520, its state 2), hands the same list (module +0x2CC) to
/// `CSAreaList::PrepareSaveStructs` right after this call, and a save is asked for only in a game whose player controls a
/// creature. The test that the game is in the loading mode (`GameModeController::IsLoading` 0x00640070 at 0x005FED51) and
/// of that mode's data (0x005FED6C, 0x005FED76), which always hold in that worker. The creature's game object (its slot
/// 0x10, 0x005FECBC), which every creature has.
pub fn module_write_to_save_entry(
    world: &World,
    save_kind: i32,
    data: Option<&dyn crate::world::game::Data>,
) -> Option<SavedEntry> {
    let area_list = world.current_list()?.to_owned();
    let creature = crate::game::party::selection::controlled(world);
    let area = world
        .get(world.get(creature)?.area)
        .filter(|a| a.kind == crate::world::state::object::ObjectType::Area)?
        .tag
        .clone();
    let mut entry = SavedEntry {
        area_list,
        area,
        creature,
    };
    if save_kind == SAVE_KIND_POST_CAMPAIGN
        && let Some(data) = data
    {
        let cell = |hash: u32| data.m2da_string_hashed(POST_CAMPAIGN_ENTRY_TABLE, hash as i32, POST_CAMPAIGN_ENTRY_ROW);
        if let Some(list) = cell(POST_CAMPAIGN_LIST_HASH) {
            entry.area_list = list;
        }
        if let Some(area) = cell(POST_CAMPAIGN_AREA_HASH) {
            entry.area = area;
        }
    }
    Some(entry)
}

/// The hashes of [`POST_CAMPAIGN_ENTRY_TABLE`]'s columns a post-campaign save puts the hero at, x, y and z (`PUSH 0xcf96218c`
/// at 0x006C6799, `PUSH 0xd68d10cd` at 0x006C67AE, `PUSH 0xfda0430e` at 0x006C67C3).
pub const POST_CAMPAIGN_POSITION_HASHES: [u32; 3] = [0xCF96_218C, 0xD68D_10CD, 0xFDA0_430E];

/// The hashes of [`POST_CAMPAIGN_ENTRY_TABLE`]'s columns of the way a post-campaign save turns the hero, x, y and z
/// (`PUSH 0x256d749b` at 0x006C67F4, `PUSH 0x3c7645da` at 0x006C6809, `PUSH 0x175b1619` at 0x006C681E).
pub const POST_CAMPAIGN_ORIENTATION_HASHES: [u32; 3] = [0x256D_749B, 0x3C76_45DA, 0x175B_1619];

/// `GameModeLoading::Worker` (0x006C6520), state 5: the place and the turn (the saved quaternion) the hero's record is
/// written with (`CCPlayer::WriteToSave` 0x0069D450, the hero's record through its slot 0x54) where they are not the hero's
/// own. A post-campaign save (`save_kind` [`SAVE_KIND_POST_CAMPAIGN`], `CMP dword ptr [ESI + 0xc], 0x3` at 0x006C66E2) moves
/// the hero (`CCParty::GetHero` 0x006C6708) for the write: `CCObject::SetPosition(place, 0)` (0x006C67D7) to the place
/// [`POST_CAMPAIGN_ENTRY_TABLE`] gives at its row [`POST_CAMPAIGN_ENTRY_ROW`] (the float getter, slot +0x24, which leaves a 0
/// where the cell is not there: `FLDZ` at 0x006C6781 and 0x006C67DC) and `CCObject::SetOrientation` (0x006C6830) to the
/// vector the table gives; then, the record written (0x006C6841), back to the place (0x006C684F) and the vector (0x006C685E)
/// it had. Each `SetPosition` is the engine's whole one (`Functions::set_position`: no snap in the loading mode,
/// which the worker runs in; the areas of effect the hero carries taken along; the hero's regions refreshed, an EXIT and
/// then an ENTER queued where it stands in one), so the world is left as it was but for the events queued, which the
/// save's event queue (state 7, 0x006C6943) is written with. `f`'s data is the install's tables, none where the install has
/// no such table (`JZ` at 0x006C677B: the hero is not moved and the record is the hero's own). None: the hero's own place
/// and turn.
///
/// Left: the test of a player (the app's +0xD0, `JZ` at 0x006C66DC) and of a party (0x006C66F9), which a game in play has,
/// and the post-campaign save that finds no hero creature (`JZ` at 0x006C6719), which writes no player at all: the party
/// of a game in play has its hero.
pub fn game_mode_loading_worker_hero_place(
    f: &mut crate::scripting::commands::Functions<'_>,
    save_kind: i32,
) -> Option<([f32; 3], [f32; 4])> {
    if save_kind != SAVE_KIND_POST_CAMPAIGN {
        return None;
    }
    let data = f.game.tables?;
    let hero = f.game.world.hero();
    let (place, turn) = f.game.world.get(hero).map(|h| (h.position, h.orientation))?;
    let cells = |hashes: [u32; 3]| {
        let [x, y, z] = hashes.map(|hash| {
            data.m2da_float_hashed(POST_CAMPAIGN_ENTRY_TABLE, hash as i32, POST_CAMPAIGN_ENTRY_ROW)
                .unwrap_or(0.0)
        });
        Vec3::new(x, y, z)
    };
    let table_place = cells(POST_CAMPAIGN_POSITION_HASHES);
    let table_turn = cells(POST_CAMPAIGN_ORIENTATION_HASHES);
    f.set_position(hero, table_place, false); // CALL 0x00695540 at 0x006C67D7
    if let Some(h) = f.game.world.get_mut(hero) {
        h.orientation = table_turn; // CALL 0x00694CE0 at 0x006C6830
    }
    // `CCPlayer::WriteToSave` (CALL at 0x006C6841): the record's place and quaternion, read while the hero stands there.
    let written = f
        .game
        .world
        .get(hero)
        .map(|h| (h.position.to_array(), h.saved_rotation().to_array()));
    f.set_position(hero, place, false); // CALL 0x00695540 at 0x006C684F
    if let Some(h) = f.game.world.get_mut(hero) {
        h.orientation = turn; // CALL 0x00694CE0 at 0x006C685E
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::state::object::ObjectType;

    #[test]
    fn the_area_the_party_is_in_is_the_current_one_whatever_the_case() {
        assert!(is_current_area(Some("Lak303ar"), "lak303AR"));
        assert!(!is_current_area(Some("lak303ar"), "bhm100ar"));
        assert!(!is_current_area(None, "lak303ar"));
    }

    /// A world holding a waypoint at each given point, by tag, added in order.
    fn with_waypoints(points: &[(&str, Vec3)]) -> World {
        let mut w = World::default();
        let m = w.module();
        for &(tag, at) in points {
            w.add(ObjectType::Waypoint, tag, tag, m, at);
        }
        w
    }

    #[test]
    fn a_waypoint_is_found_by_tag_and_an_empty_or_unknown_one_is_none() {
        let b = Vec3::new(2.0, 0.0, 0.0);
        let w = with_waypoints(&[("wp_a", Vec3::new(1.0, 0.0, 0.0)), ("wp_b", b)]);
        assert_eq!(find_waypoint(&w, "wp_b").map(|(at, _)| at), Some(b));
        assert_eq!(find_waypoint(&w, "wp_c"), None);
        assert_eq!(find_waypoint(&w, ""), None);
    }

    #[test]
    fn the_light_screen_is_for_an_area_of_the_list_in_memory() {
        assert!(same_list(Some("a"), Some("a")));
        assert!(!same_list(Some("a"), Some("b")));
        assert!(!same_list(None, None));
        assert!(!same_list(Some("a"), None));
    }

    /// `ReadArrivalPoint` (0x006C7080) as `UpdateAreaTransition` (0x006C7380) runs it: an area of the list in memory sets the
    /// light loading (5, 0x006C72AE), another list's the swap (4, 0x006C732C); set from the transition's kind 7, either keeps
    /// the load active with the world map as its screen.
    #[test]
    fn update_area_transition_0x006c7380_the_arrival_sets_the_light_loading_or_the_swap() {
        use crate::gui::mode_effects::LoadKind;
        assert_eq!(arrival_load_kind(true), LoadKind::LightLoading);
        assert_eq!(arrival_load_kind(false), LoadKind::AreaListSwap);
        for same in [true, false] {
            let mut world = World::default();
            world.begin_loading(LoadKind::AreaTransition as i32);
            let failed = world.update_area_transition("a", |w| {
                w.set_load_kind(arrival_load_kind(same) as i32);
                true
            });
            assert!(failed.is_none());
            assert_eq!(world.interface.loading_kind, arrival_load_kind(same) as i32);
            assert!(world.interface.loading.active);
            assert!(world.interface.loading_world_map_asked);
        }
    }

    /// Lists "l" (a, b) and "m" (d), the party in a, so "l" is the list in memory.
    fn in_list_l() -> World {
        let mut w = World::default();
        let areas = [("a", "l"), ("b", "l"), ("d", "m")];
        w.list_order = ListOrder(areas.iter().map(|(a, l)| ListEntry::read(a, l, None)).collect());
        w.set_area_lists(areas.iter().map(|(a, l)| (a.to_string(), l.to_string())));
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        w.enter(a);
        w
    }

    /// The kind `ReadArrivalPoint` sets for `target`, run as `UpdateAreaTransition` (0x006C7380) calls it.
    fn read_kind(w: &mut World, target: &str) -> i32 {
        use crate::gui::mode_effects::LoadKind;
        let same = same_list(w.current_list(), w.list_of(target).as_deref());
        w.begin_loading(LoadKind::AreaTransition as i32);
        let failed = w.update_area_transition(target, |w| {
            w.set_load_kind(arrival_load_kind(same) as i32);
            true
        });
        assert!(failed.is_none());
        w.interface.loading_kind
    }

    /// 0x006C71C3 (`CResRef::EqualsWString` false): an area of another list than the one in memory sets the swap (4,
    /// `PUSH 0x4` at 0x006C732C) and the load goes on.
    #[test]
    fn read_arrival_point_0x006c71c3_an_area_of_another_list_sets_the_swap() {
        use crate::gui::mode_effects::LoadKind;
        let mut w = in_list_l();
        assert_eq!(read_kind(&mut w, "d"), LoadKind::AreaListSwap as i32);
        assert!(w.interface.loading.active);
    }

    /// 0x006C71DB (the module's area list, +0x2CC, null): with no list in memory any area sets the swap (4).
    #[test]
    fn read_arrival_point_0x006c71db_no_list_in_memory_sets_the_swap() {
        use crate::gui::mode_effects::LoadKind;
        let mut w = World::default();
        w.set_area_lists([("b".to_string(), "l".to_string())]);
        assert_eq!(w.current_list(), None);
        assert_eq!(read_kind(&mut w, "b"), LoadKind::AreaListSwap as i32);
    }

    /// `PUSH 0x5` at 0x006C72AE / 0x006C7300 / 0x006C7318: another area of the list in memory sets the light loading (5),
    /// whatever the case of its tag.
    #[test]
    fn read_arrival_point_0x006c72ae_an_area_of_the_list_in_memory_sets_the_light_loading() {
        use crate::gui::mode_effects::LoadKind;
        let mut w = in_list_l();
        assert_eq!(read_kind(&mut w, "b"), LoadKind::LightLoading as i32);
        let mut w = in_list_l();
        assert_eq!(read_kind(&mut w, "B"), LoadKind::LightLoading as i32);
        assert!(w.interface.loading.active);
    }

    /// 0x006C7246: the area the party is in is the current one (its tag without case), so nothing is set and the answer is
    /// false. `UpdateAreaTransition` then sets [`LOAD_KIND_NO_ARRIVAL`](crate::interface::mode_effects::LOAD_KIND_NO_ARRIVAL)
    /// (0x006C73AE), which ends the load.
    #[test]
    fn read_arrival_point_0x006c7246_the_area_the_party_is_in_answers_false_and_ends_the_load() {
        use crate::gui::mode_effects::{LOAD_KIND_NO_ARRIVAL, LoadKind};
        assert!(is_current_area(Some("a"), "A"));
        assert!(!is_current_area(Some("a"), "b"));
        let mut w = in_list_l();
        w.begin_loading(LoadKind::AreaTransition as i32);
        assert!(w.update_area_transition("a", |_| false).is_none());
        assert_eq!(w.interface.loading_kind, LOAD_KIND_NO_ARRIVAL);
        assert!(LoadKind::ends_load(LOAD_KIND_NO_ARRIVAL));
    }

    /// 0x006C7112: an area the module has no row for answers false without setting a kind; the caller's kind 1 follows,
    /// not a failure (no `FailLoad`: the load's error stays 0).
    #[test]
    fn read_arrival_point_0x006c7112_an_area_with_no_row_answers_false_and_sets_kind_1() {
        use crate::gui::mode_effects::{LOAD_KIND_NO_ARRIVAL, LoadKind};
        let mut w = in_list_l();
        w.begin_loading(LoadKind::AreaTransition as i32);
        let mut read = false;
        let failed = w.update_area_transition("nowhere", |_| {
            read = true;
            false
        });
        assert!(read);
        assert!(failed.is_none());
        assert_eq!(w.interface.loading_error, 0);
        assert_eq!(w.interface.loading_kind, LOAD_KIND_NO_ARRIVAL);
    }

    /// 0x006C7292 .. 0x006C72A7: a named waypoint gives the arrival its point and turn, found by tag without case
    /// (`GetWaypointIdByTag` 0x005FF890).
    #[test]
    fn read_arrival_point_0x006c7292_a_named_waypoint_gives_its_point_and_turn() {
        let at = Vec3::new(3.0, 4.0, 5.0);
        let turn = crate::math::Quat::from_rotation_z(1.0);
        let mut w = with_waypoints(&[("wp_arrive", at)]);
        let id = w.get_waypoint_id_by_tag("wp_arrive").unwrap();
        w.get_mut(id).unwrap().rotation = turn;
        assert_eq!(find_waypoint(&w, "wp_Arrive"), Some((at, turn)));
    }

    /// 0x006C7288 / 0x006C728E to 0x006C7316: an empty tag (+0x74 zero) or one no waypoint has finds none, and the arrival
    /// is the origin facing +y; a waypoint of the tag that is not a waypoint is not taken.
    #[test]
    fn read_arrival_point_0x006c7316_an_empty_or_unknown_waypoint_finds_none() {
        let mut w = with_waypoints(&[("wp_a", Vec3::new(1.0, 0.0, 0.0))]);
        let m = w.module();
        w.add(ObjectType::Placeable, "wp_b", "wp_b", m, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(find_waypoint(&w, ""), None);
        assert_eq!(find_waypoint(&w, "wp_c"), None);
        assert_eq!(find_waypoint(&w, "wp_b"), None);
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
        world.put_in_area(hero, area);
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
        world.put_in_area(hero, old);
        let mut ids = Vec::new();
        for (tag, state) in [("active", 1), ("away", 3)] {
            let id = world.add(ObjectType::Creature, tag, tag, old, Vec3::new(5.0, 5.0, 0.0));
            let o = world.get_mut(id).unwrap();
            o.state.insert("immortal", 1);
            o.state.insert("plot", 1);
            o.locals.ints.insert("MY_LOCAL".into(), 7);
            crate::game::party::membership::set_follower_state(&mut world, id, state);
            ids.push(id);
        }
        world.put_in_area(hero, new);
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
        world.put_in_area(hero, old);
        let ally = world.add(ObjectType::Creature, "ally", "ally", old, Vec3::new(5.0, 5.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut world, ally, 1);
        world.put_in_area(hero, new);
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
        crate::game::party::membership::set_follower_state(&mut world, away, 3);
        let mut plays = place_party(&mut world, arrival(), |_, _, spot| Some(spot));
        plays.sort_unstable();
        let mut expected = crate::game::party::membership::members(&world);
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
        crate::game::party::membership::add_non_party_follower(&mut world, follower);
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
        world.put_in_area(hero, area);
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

    /// The spot of `member`'s arrival slot behind `leader` about [`arrival`] (the arrival table, the sides not swapped).
    fn slot_spot(world: &World, member: u32, leader: u32) -> Vec3 {
        use crate::game::party::follow::{SLOTS, slot_of, slot_offset};
        let a = arrival();
        let (x, y) = slot_offset(slot_of(world, member, leader).unwrap_or(SLOTS), true, false);
        a.at + a.right * x + a.ahead * y
    }

    /// 0x006C7599 / 0x006C75BF: a member of the party other than the controlled creature goes to its arrival slot,
    /// counted behind the controlled creature (GetFollowerSlot 0x00631D90), facing the arrival's way, in the new area.
    #[test]
    fn place_party_0x006c75bf_puts_a_member_at_its_arrival_slot() {
        let (mut world, hero, ally) = world_with_party();
        let area = world.get(hero).unwrap().area;
        let at = slot_spot(&world, ally, hero);
        assert_ne!(at, arrival().at);
        let a = Arrival {
            facing: 90.0,
            ..arrival()
        };
        place_party(&mut world, a, |_, _, spot| Some(spot));
        let o = world.get(ally).unwrap();
        assert_eq!((o.area, o.position), (area, at));
        assert!((o.facing() - 90.0).abs() < 1e-3, "{}", o.facing());
        assert!(world.placed.contains(&ally));
    }

    /// 0x006C7476 / 0x006C7588: with another creature controlled, that creature takes the arrival point and the hero, a pool
    /// member like any other, its own slot behind it, not the point.
    #[test]
    fn place_party_0x006c7588_puts_the_hero_at_its_slot_when_another_is_controlled() {
        let (mut world, hero, ally) = world_with_party();
        crate::game::party::selection::set_selection(&mut world, ally, false);
        assert_eq!(crate::game::party::selection::controlled(&world), ally);
        let hero_at = slot_spot(&world, hero, ally);
        assert_ne!(hero_at, arrival().at);
        let mut asked = Vec::new();
        place_party(&mut world, arrival(), |_, member, spot| {
            asked.push(member);
            Some(spot)
        });
        assert_eq!(world.get(ally).unwrap().position, arrival().at);
        assert_eq!(world.get(hero).unwrap().position, hero_at);
        assert!(world.placed.contains(&hero), "the app moves the drawn hero to its slot");
        assert!(asked.contains(&hero) && asked.contains(&ally));
    }

    /// 0x006C7608 / 0x006C760A: a pool member outside the active party is deactivated, comes into the new area, and keeps its
    /// own place and facing; no safe place is asked for it (inactive, 0x006C762F).
    #[test]
    fn place_party_0x006c7608_deactivates_a_pool_member_outside_the_party_at_its_place() {
        let (mut world, hero, _) = world_with_party();
        let area = world.get(hero).unwrap().area;
        let old = world.add(ObjectType::Area, "old3", "old3", world.module(), Vec3::ZERO);
        let away = world.add(ObjectType::Creature, "away", "away", old, Vec3::new(1.0, 2.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut world, away, 3);
        world.get_mut(away).unwrap().set_facing(45.0);
        let mut asked = Vec::new();
        place_party(&mut world, arrival(), |_, member, spot| {
            asked.push(member);
            Some(spot)
        });
        let o = world.get(away).unwrap();
        assert!(!o.is_active());
        assert_eq!((o.area, o.position), (area, Vec3::new(1.0, 2.0, 0.0)));
        assert!((o.facing() - 45.0).abs() < 1e-3, "{}", o.facing());
        assert!(!asked.contains(&away));
    }

    /// 0x006C7664 / 0x006C766B: an active member takes the point GetSafeLocation finds, and keeps its slot's spot where it finds
    /// none; the search is asked at the slot's spot.
    #[test]
    fn place_party_0x006c766b_takes_the_safe_point_or_keeps_the_slot() {
        let (mut world, hero, ally) = world_with_party();
        let at = slot_spot(&world, ally, hero);
        place_party(&mut world, arrival(), |_, member, spot| {
            (member == ally).then(|| {
                assert_eq!(spot, at);
                Vec3::new(50.0, 60.0, 0.0)
            })
        });
        assert_eq!(world.get(ally).unwrap().position, Vec3::new(50.0, 60.0, 0.0));
        let (mut world, hero, ally) = world_with_party();
        let at = slot_spot(&world, ally, hero);
        place_party(&mut world, arrival(), |_, _, _| None);
        assert_eq!(world.get(ally).unwrap().position, at);
    }

    /// 0x006C74C9 / 0x006C74D7: every creature of the pool, in the party or outside it, has its movement controller stopped
    /// hard (`HardStop` 0x00A63AF0) and its path cleared (`MovementPath::Clear` 0x00A62F30); a non-party follower, in no
    /// pool, has neither.
    #[test]
    fn place_party_0x006c74c9_stops_every_pool_creature_and_clears_its_path() {
        let (mut world, hero, ally) = world_with_party();
        let area = world.get(hero).unwrap().area;
        let away = world.add(ObjectType::Creature, "away", "away", area, Vec3::new(1.0, 1.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut world, away, 3);
        let follower = world.add(ObjectType::Creature, "f", "f", area, Vec3::new(3.0, 4.0, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut world, follower);
        world.hard_stops.clear();
        world.path_clears.clear();
        place_party(&mut world, arrival(), |_, _, spot| Some(spot));
        for o in [hero, ally, away] {
            assert!(world.hard_stops.contains(&o), "{o} is stopped hard");
            assert!(world.path_clears.contains(&o), "{o}'s path is cleared");
        }
        assert!(!world.hard_stops.contains(&follower));
        assert!(!world.path_clears.contains(&follower));
    }

    /// The light loading's kind (`GameModeLoading::UpdateLightLoading` 0x006C8420, the routine of kind 5).
    const LIGHT_LOADING: i32 = crate::gui::mode_effects::LoadKind::LightLoading as i32;
    /// The area load steps' kind, which the light loading's last step sets (0x006C8689).
    const AREA_LOAD_STEPS: i32 = crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32;

    /// `UpdateLightLoading` (0x006C8420) step 0xD: `PlaceParty` (CALL 0x006C8647) puts the controlled creature at the arrival
    /// point itself, facing the arrival's way.
    #[test]
    fn update_light_loading_0x006c8420_places_the_controlled_creature_at_the_arrival() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.put_in_area(hero, area);
        world.begin_loading(LIGHT_LOADING);
        let arrival = Arrival {
            at: Vec3::new(4.0, 6.0, 1.0),
            right: Vec3::new(0.0, -1.0, 0.0),
            ahead: Vec3::new(1.0, 0.0, 0.0),
            facing: 90.0,
        };
        place_party(&mut world, arrival, |_, _, spot| Some(spot));
        let o = world.get(hero).unwrap();
        assert_eq!((o.area, o.position), (area, Vec3::new(4.0, 6.0, 1.0)));
        assert!((o.facing() - 90.0).abs() < 1e-3, "{}", o.facing());
    }

    /// `UpdateLightLoading` sets the loading mode's LOD gate right after `PlaceParty` (+0x14B := 1 at 0x006C8650): entered, the
    /// loading mode runs no LOD update (its enter clears the gate, 0x006C5953); once the party is placed it does.
    #[test]
    fn update_light_loading_0x006c8420_sets_the_lod_gate_after_the_party_is_placed() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.put_in_area(hero, area);
        world.begin_loading(LIGHT_LOADING);
        assert!(!world.should_update_lod(false));
        place_party(&mut world, arrival(), |_, _, spot| Some(spot));
        world.set_loading_lod();
        assert!(world.should_update_lod(false));
    }

    /// `UpdateLightLoading` step 0xE: the kind becomes 6, the area load steps (SetLoadKind through slot 0x38, 0x006C868D), whose
    /// case begins the fade; with no loading mode there is no load whose kind it sets.
    #[test]
    fn update_light_loading_0x006c8420_ends_in_the_area_load_steps() {
        let mut world = World::default();
        world.begin_loading(LIGHT_LOADING);
        assert_eq!(world.interface.loading_kind, LIGHT_LOADING);
        assert!(world.begin_area_load_steps(), "BeginFade of kind 6");
        assert_eq!(world.interface.loading_kind, AREA_LOAD_STEPS);
        let mut idle = World::default();
        let before = idle.interface.loading_kind;
        assert!(!idle.begin_area_load_steps());
        assert_eq!(idle.interface.loading_kind, before);
    }

    /// The light loading's kind (5) shows the world map as its load screen, as SetLoadKind's case for 5 calls
    /// `UseWorldMapAsScreen` (0x006C64AC), the same as the area transition's kind 7 (0x006C64CF) that the host begins with; kind 6
    /// leaves the screen as it was.
    #[test]
    fn update_light_loading_0x006c8420_uses_the_world_map_as_the_screen() {
        let transition = crate::gui::mode_effects::LoadKind::AreaTransition as i32;
        for kind in [LIGHT_LOADING, transition] {
            let mut world = World::default();
            world.begin_loading(kind);
            assert!(world.interface.loading_world_map_asked, "kind {kind}");
            world.begin_area_load_steps();
            assert!(world.interface.loading_world_map_asked, "kind 6 keeps the screen");
        }
    }

    /// The post-campaign table with its list cell and its area cell, each where given: the tests' tables, the entry table's
    /// cells by (table, column hash, row).
    fn post_campaign_cells(list: Option<&str>, area: Option<&str>) -> crate::test_support::TableRows {
        let mut cells = crate::test_support::TableRows::default();
        for (hash, value) in [(POST_CAMPAIGN_LIST_HASH, list), (POST_CAMPAIGN_AREA_HASH, area)] {
            if let Some(v) = value {
                cells = cells.text_hashed(POST_CAMPAIGN_ENTRY_TABLE, hash as i32, POST_CAMPAIGN_ENTRY_ROW, v);
            }
        }
        cells
    }

    /// A save's kind that is not the post-campaign one (a manual save).
    const MANUAL: i32 = 0;

    /// A world of the list "l" holding areas a and b, the party entered into a; the hero in a, a follower in b; the
    /// follower controlled where `follower_controlled`. Answers the world, the hero and the follower.
    fn entry_world(follower_controlled: bool) -> (World, u32, u32) {
        let mut w = World::default();
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.list_order = ListOrder(vec![ListEntry::read("a", "l", None), ListEntry::read("b", "l", None)]);
        w.set_area_lists([("a", "l"), ("b", "l")].map(|(a, l)| (a.to_string(), l.to_string())));
        w.enter(a);
        let hero = w.add(ObjectType::Creature, "hero", "hero", a, Vec3::new(1.0, 2.0, 0.0));
        let follower = w.add(
            ObjectType::Creature,
            "follower",
            "follower",
            b,
            Vec3::new(5.0, 6.0, 0.0),
        );
        w.party_state
            .selection
            .put(&[if follower_controlled { follower } else { hero }]);
        (w, hero, follower)
    }

    /// 0x005FECDC-0x005FED02: the entry list is the current list's name (+0x68 of module +0x2CC).
    #[test]
    fn module_write_to_save_0x005fecdc_the_entry_list_is_the_current_lists_name() {
        let (w, _, _) = entry_world(false);
        let entry = module_write_to_save_entry(&w, MANUAL, None).expect("the list branch");
        assert_eq!(entry.area_list, "l");
    }

    /// 0x005FED07-0x005FED34: the entry area is the controlled creature's area (slot 0xA0), not the hero's.
    #[test]
    fn module_write_to_save_0x005fed07_the_entry_area_is_the_controlled_creatures() {
        let (w, _, _) = entry_world(true);
        let entry = module_write_to_save_entry(&w, MANUAL, None).expect("the list branch");
        assert_eq!(entry.area, "b", "the follower's area, not the hero's a");
        let (w, _, _) = entry_world(false);
        assert_eq!(module_write_to_save_entry(&w, MANUAL, None).unwrap().area, "a");
    }

    /// 0x005FEDF5, 0x005FEE0A: the entry place is the controlled creature's position (+0x120) and orientation (+0x130).
    #[test]
    fn module_write_to_save_0x005fedf5_the_entry_place_is_the_controlled_creatures() {
        let (w, _, follower) = entry_world(true);
        assert_eq!(module_write_to_save_entry(&w, MANUAL, None).unwrap().creature, follower);
        let (w, hero, _) = entry_world(false);
        assert_eq!(module_write_to_save_entry(&w, MANUAL, None).unwrap().creature, hero);
    }

    /// 0x005FED7A-0x005FEDC7: a post-campaign save takes the list and the area from table 0x120's row 1.
    #[test]
    fn module_write_to_save_0x005fed7a_a_post_campaign_save_takes_the_tables_names() {
        let (w, _, _) = entry_world(false);
        let cells = post_campaign_cells(Some("post_list"), Some("post_area"));
        let entry = module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).unwrap();
        assert_eq!(
            (entry.area_list.as_str(), entry.area.as_str()),
            ("post_list", "post_area")
        );
    }

    /// 0x005FED7E: a save of another kind jumps past the table (`JNZ 0x005fedc9`), its names the list's and the area's.
    #[test]
    fn module_write_to_save_0x005fed7e_another_kind_keeps_the_lists_and_areas_names() {
        let (w, _, _) = entry_world(false);
        let cells = post_campaign_cells(Some("post_list"), Some("post_area"));
        for kind in [0, 1, 2] {
            let entry = module_write_to_save_entry(&w, kind, Some(&cells)).unwrap();
            assert_eq!(
                (entry.area_list.as_str(), entry.area.as_str()),
                ("l", "a"),
                "kind {kind}"
            );
        }
    }

    /// 0x005FEDAF, 0x005FEDC7: the getter writes only a cell that is there; with no table (0x005FED97) both names stay.
    #[test]
    fn module_write_to_save_0x005fedaf_a_missing_cell_leaves_its_name() {
        let (w, _, _) = entry_world(false);
        let only_area = post_campaign_cells(None, Some("post_area"));
        let entry = module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, Some(&only_area)).unwrap();
        assert_eq!((entry.area_list.as_str(), entry.area.as_str()), ("l", "post_area"));
        let only_list = post_campaign_cells(Some("post_list"), None);
        let entry = module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, Some(&only_list)).unwrap();
        assert_eq!((entry.area_list.as_str(), entry.area.as_str()), ("post_list", "a"));
        let entry = module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, None).unwrap();
        assert_eq!((entry.area_list.as_str(), entry.area.as_str()), ("l", "a"));
    }

    /// 0x005FEDF5-0x005FEE1A: the post-campaign names change nothing of the place, still the controlled creature's.
    #[test]
    fn module_write_to_save_0x005fedf5_a_post_campaign_save_keeps_the_controlled_creatures_place() {
        let (w, _, follower) = entry_world(true);
        let cells = post_campaign_cells(Some("post_list"), Some("post_area"));
        let entry = module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).unwrap();
        assert_eq!(entry.creature, follower);
    }

    /// 0x005FEC91, 0x005FECA8, 0x005FECD6, 0x005FEE3F: no current list, no controlled creature, or one in no area, is the
    /// module's own entry (each `JZ 0x005fee3f`, past the table's code): none here, whatever the table holds.
    #[test]
    fn module_write_to_save_0x005fee3f_no_list_or_no_controlled_creature_is_the_modules_entry() {
        let cells = post_campaign_cells(Some("post_list"), Some("post_area"));
        let (mut w, _, _) = entry_world(false);
        let nowhere = w.add(ObjectType::Creature, "nowhere", "nowhere", w.module(), Vec3::ZERO);
        w.party_state.selection.put(&[nowhere]);
        assert_eq!(w.current_list(), Some("l"));
        assert_eq!(
            module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)),
            None,
            "a controlled creature in no area"
        );
        let (mut w, _, _) = entry_world(false);
        w.party_state.selection.put(&[]);
        assert_eq!(
            module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)),
            None
        );
        let mut w = World::default();
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.add(ObjectType::Creature, "hero", "hero", a, Vec3::ZERO);
        w.party_state.selection.put(&[hero]);
        assert_eq!(w.current_list(), None);
        assert_eq!(
            module_write_to_save_entry(&w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)),
            None
        );
    }

    /// The post-campaign table with the place `position` and the turn `orientation`: the tests' float cells of the table, by
    /// column hash at its row.
    fn place_cells(position: [f32; 3], orientation: [f32; 3]) -> crate::test_support::TableRows {
        let mut cells = crate::test_support::TableRows::default();
        for (hashes, values) in [
            (POST_CAMPAIGN_POSITION_HASHES, position),
            (POST_CAMPAIGN_ORIENTATION_HASHES, orientation),
        ] {
            for (hash, value) in hashes.into_iter().zip(values) {
                cells = cells.float_hashed(POST_CAMPAIGN_ENTRY_TABLE, hash as i32, POST_CAMPAIGN_ENTRY_ROW, value);
            }
        }
        cells
    }

    /// A world in the loading mode (the worker's) whose hero stands in an area at (1, 2, 0) facing `facing`.
    fn hero_world(facing: Vec3) -> World {
        let (mut w, _) = crate::test_support::world();
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Loading);
        let hero = w.hero();
        let h = w.get_mut(hero).unwrap();
        h.position = Vec3::new(1.0, 2.0, 0.0);
        h.orientation = facing;
        w
    }

    /// The worker's state 5 for a save of `kind`, over `cells` as the install's tables.
    fn hero_place(
        w: &mut World,
        kind: i32,
        cells: Option<&crate::test_support::TableRows>,
    ) -> Option<([f32; 3], [f32; 4])> {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = cells.map(|c| c as &dyn crate::world::game::Data);
        game_mode_loading_worker_hero_place(&mut f, kind)
    }

    /// [`hero_world`] with the hero active and alive, and a trigger over (-1..1, -1..1) the hero is listed in.
    fn hero_on_plate(at: Vec3) -> (World, u32) {
        use crate::math::Vec2;
        let mut w = hero_world(Vec3::new(1.0, 0.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        crate::test_support::set_health(&mut w, hero, 10.0);
        let h = w.get_mut(hero).unwrap();
        h.active = true;
        h.position = at;
        h.creature.regions.push(trigger);
        (w, trigger)
    }

    /// The kinds of the events waiting in the queue for `to`, in the queue's order.
    fn waiting(w: &World, to: u32) -> Vec<i32> {
        w.pending_events()
            .into_iter()
            .filter(|e| e.0 == to)
            .map(|e| e.1.event.kind)
            .collect()
    }

    /// The quaternion a hero facing `facing` is saved with.
    fn saved_turn(facing: Vec3) -> [f32; 4] {
        let w = hero_world(facing);
        w.get(w.hero()).unwrap().saved_rotation().to_array()
    }

    /// 0x006C66E2-0x006C6830: a post-campaign save writes the hero's record at table 0x120 row 1's place, turned the way its
    /// three orientation columns give.
    #[test]
    fn game_mode_loading_worker_0x006c66e2_a_post_campaign_save_writes_the_tables_place() {
        let mut w = hero_world(Vec3::new(1.0, 0.0, 0.0));
        let cells = place_cells([10.0, 20.0, 3.0], [0.0, 1.0, 0.0]);
        let (position, orientation) =
            hero_place(&mut w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).expect("the table's place");
        assert_eq!(position, [10.0, 20.0, 3.0]);
        assert_eq!(orientation, saved_turn(Vec3::new(0.0, 1.0, 0.0)));
        assert_ne!(
            orientation,
            saved_turn(Vec3::new(1.0, 0.0, 0.0)),
            "not the hero's own turn"
        );
    }

    /// 0x006C6781, 0x006C67DC: each cell starts at 0 (`FLDZ`), and the getter writes only a cell that is there.
    #[test]
    fn game_mode_loading_worker_0x006c6781_a_missing_cell_is_zero() {
        let mut w = hero_world(Vec3::new(1.0, 0.0, 0.0));
        let mut cells = place_cells([10.0, 20.0, 3.0], [0.0, 1.0, 0.0]);
        let removed = [
            POST_CAMPAIGN_POSITION_HASHES[1] as i32,
            POST_CAMPAIGN_POSITION_HASHES[2] as i32,
        ];
        cells.hashed_floats.retain(|cell| !removed.contains(&cell.1));
        let (position, _) = hero_place(&mut w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).unwrap();
        assert_eq!(position, [10.0, 0.0, 0.0]);
        let (position, orientation) = hero_place(
            &mut w,
            SAVE_KIND_POST_CAMPAIGN,
            Some(&crate::test_support::TableRows::default()),
        )
        .unwrap();
        assert_eq!(position, [0.0, 0.0, 0.0]);
        assert_eq!(orientation, saved_turn(Vec3::ZERO));
    }

    /// 0x006C684F, 0x006C685E: the hero is put back after the record is written; it keeps its own place and turn.
    #[test]
    fn game_mode_loading_worker_0x006c684f_the_hero_keeps_its_own_place() {
        let mut w = hero_world(Vec3::new(1.0, 0.0, 0.0));
        let cells = place_cells([10.0, 20.0, 3.0], [0.0, 1.0, 0.0]);
        hero_place(&mut w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).unwrap();
        let hero = w.get(w.hero()).unwrap();
        assert_eq!(hero.position, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(hero.orientation, Vec3::new(1.0, 0.0, 0.0));
    }

    /// 0x006C67D7, 0x006C684F: each move is `CCObject::SetPosition(place, 0)`, whose `OnPositionChanged` (0x006B5EF0) refreshes the
    /// hero's regions (0x006B610A): out of the trigger it stood in (EXIT) and into it again (ENTER), listed in it as before.
    #[test]
    fn game_mode_loading_worker_0x006c67d7_the_move_and_the_move_back_refresh_the_heros_regions() {
        use crate::game::combat::aoe::{ENTER, EXIT};
        let (mut w, trigger) = hero_on_plate(Vec3::new(0.5, 0.0, 0.0));
        let cells = place_cells([10.0, 20.0, 3.0], [0.0, 1.0, 0.0]);
        let (position, _) = hero_place(&mut w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).unwrap();
        assert_eq!(position, [10.0, 20.0, 3.0]);
        assert_eq!(waiting(&w, trigger), [EXIT, ENTER]);
        let hero = w.get(w.hero()).unwrap();
        assert_eq!(hero.creature.regions, [trigger]);
        assert_eq!(hero.position, Vec3::new(0.5, 0.0, 0.0));
    }

    /// 0x0069555E: a hero already at the table's place is not moved (`SetPosition` with no force returns for an equal
    /// place), so its regions are not refreshed, a stale one included, and nothing is queued; the record still has the table's turn.
    #[test]
    fn game_mode_loading_worker_0x0069555e_a_hero_at_the_tables_place_queues_nothing() {
        let (mut w, trigger) = hero_on_plate(Vec3::new(10.0, 20.0, 3.0));
        let cells = place_cells([10.0, 20.0, 3.0], [0.0, 1.0, 0.0]);
        let (position, orientation) = hero_place(&mut w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).unwrap();
        assert_eq!(position, [10.0, 20.0, 3.0]);
        assert_eq!(orientation, saved_turn(Vec3::new(0.0, 1.0, 0.0)));
        assert!(waiting(&w, trigger).is_empty());
        let hero = w.get(w.hero()).unwrap();
        assert_eq!(hero.creature.regions, [trigger]);
        assert_eq!(hero.orientation, Vec3::new(1.0, 0.0, 0.0));
    }

    /// States 2 to 7 in order (0x006C664B, 0x006C6841, 0x006C6943): the module's entry is written before state 5's move and the
    /// event queue after it, so once the state has run the entry's creature stands at its own place and the move's events
    /// wait in the queue the save is written with (`World::pending_events`, `AIMaster::WriteEventQueue` 0x0064A9D0).
    #[test]
    fn game_mode_loading_worker_0x006c6943_the_moves_events_wait_for_the_event_queues_write() {
        let (mut w, trigger) = hero_on_plate(Vec3::new(0.5, 0.0, 0.0));
        let cells = place_cells([10.0, 20.0, 3.0], [0.0, 1.0, 0.0]);
        hero_place(&mut w, SAVE_KIND_POST_CAMPAIGN, Some(&cells)).unwrap();
        let hero = w.hero();
        let to: Vec<u32> = w.pending_events().into_iter().map(|e| e.0).collect();
        assert_eq!(to, [trigger, trigger]);
        assert!(w.pending_events().iter().all(|e| e.1.event.target == hero));
        assert_eq!(w.get(hero).unwrap().position, Vec3::new(0.5, 0.0, 0.0));
    }

    /// 0x006C66E6: a save of another kind (manual, auto, quick) writes the hero's own place, whatever the table holds, moves
    /// no one and queues nothing.
    #[test]
    fn game_mode_loading_worker_0x006c66e6_another_kind_writes_the_heros_own_place() {
        let (mut w, trigger) = hero_on_plate(Vec3::new(0.5, 0.0, 0.0));
        let cells = place_cells([10.0, 20.0, 3.0], [0.0, 1.0, 0.0]);
        for kind in [
            crate::save::ask::SaveKind::Manual.number(),
            1,
            crate::save::ask::SaveKind::Quick.number(),
        ] {
            assert_eq!(hero_place(&mut w, kind, Some(&cells)), None, "kind {kind}");
        }
        assert!(waiting(&w, trigger).is_empty());
        assert_eq!(w.get(w.hero()).unwrap().position, Vec3::new(0.5, 0.0, 0.0));
    }

    /// 0x006C677B: with no table a post-campaign save writes the hero's own place, and the hero is not moved.
    #[test]
    fn game_mode_loading_worker_0x006c677b_no_table_writes_the_heros_own_place() {
        let (mut w, trigger) = hero_on_plate(Vec3::new(0.5, 0.0, 0.0));
        assert_eq!(hero_place(&mut w, SAVE_KIND_POST_CAMPAIGN, None), None);
        assert!(waiting(&w, trigger).is_empty());
        assert_eq!(w.get(w.hero()).unwrap().position, Vec3::new(0.5, 0.0, 0.0));
    }
}

/// The area list in memory: its load builds every area of it (`CSAreaList::LoadAreas` 0x006FABB0), a swap drops them all
/// (`CSAreaList::~CSAreaList` 0x006FBEE0), and `CSAreaList::UpdateStep` (0x006FA700) updates one area of it a frame, its
/// effects holder (`CCArea::UpdateTimerAndEffects` 0x0067A050), the cursor back to 0 after the last.
#[cfg(test)]
mod area_list_step_tests {
    use crate::frame::update_step;
    use crate::game::effects::EffectData;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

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
        w.list_order = crate::world::transition::ListOrder(
            areas
                .iter()
                .map(|a| crate::world::transition::ListEntry::read(a, "l", None))
                .collect(),
        );
        w.set_area_lists(areas.iter().map(|a| (a.to_string(), "l".to_string())));
    }

    fn due_effect(w: &mut World, area: u32) {
        w.get_mut(area).unwrap().effects.push(EffectData {
            id: 7,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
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
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(w.get(a).unwrap().effects.is_empty(), "the first area's effect ended");
        assert_eq!(w.get(b).unwrap().effects.len(), 1, "the second waits for its step");
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(w.get(b).unwrap().effects.is_empty());
        assert!(
            !update_step(&mut crate::scripting::delivery::functions(&mut w)),
            "the pass is over"
        );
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
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(
            w.get(first).unwrap().effects.is_empty(),
            "the entry read first is stepped first"
        );
        assert_eq!(
            w.get(arrived).unwrap().effects.len(),
            1,
            "the area made first waits for its entry"
        );
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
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
            update_step(&mut crate::scripting::delivery::functions(&mut w)),
            "the missing area's entry is a step"
        );
        assert_eq!(w.area_cursor, 1);
        assert_eq!(w.get(a).unwrap().effects.len(), 1);
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(w.get(a).unwrap().effects.is_empty());
        assert!(
            !update_step(&mut crate::scripting::delivery::functions(&mut w)),
            "the pass is over"
        );
    }

    /// `CCModule::UpdateAreaList` (0x005FE200): with no current list (module +0x2CC null, JZ at 0x005FE20B) nothing is
    /// stepped, even where the areas of a list are there with their effects due: none of them is updated, every call.
    #[test]
    fn ccmodule_update_area_list_0x005fe200_with_no_list_steps_nothing() {
        let mut w = World::default();
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        list_of(&mut w, &["a", "b"]);
        due_effect(&mut w, a);
        due_effect(&mut w, b);
        assert_eq!(w.current_list(), None);
        for _ in 0..3 {
            assert!(!update_step(&mut crate::scripting::delivery::functions(&mut w)));
            assert_eq!(w.area_cursor, 0);
        }
        assert_eq!(w.get(a).unwrap().effects.len(), 1, "no area is updated");
        assert_eq!(w.get(b).unwrap().effects.len(), 1, "no area is updated");
    }

    /// `CCModule::UpdateAreaList` (0x005FE200) steps the list once a call (CALL 0x006FA700 at 0x005FE20D): the call past the
    /// last entry updates no area and answers false (the module's timer follows, 0x005FE216), and the call after it starts
    /// the list again at its first entry.
    #[test]
    fn ccmodule_update_area_list_0x005fe200_after_the_pass_starts_again_at_the_first_entry() {
        let (mut w, a, b) = two_areas();
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        due_effect(&mut w, a);
        due_effect(&mut w, b);
        assert!(
            !update_step(&mut crate::scripting::delivery::functions(&mut w)),
            "the pass is over"
        );
        assert_eq!(
            w.get(a).unwrap().effects.len(),
            1,
            "the call past the last updates no area"
        );
        assert_eq!(
            w.get(b).unwrap().effects.len(),
            1,
            "the call past the last updates no area"
        );
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(w.get(a).unwrap().effects.is_empty(), "the first entry again");
        assert_eq!(w.get(b).unwrap().effects.len(), 1);
        assert_eq!(w.area_cursor, 1);
    }

    /// 0x006FA71E-0x006FA726: a list of no entries counts 0, so every step takes 0x006FA746, answers 0 and keeps the
    /// cursor at 0.
    #[test]
    fn csarealist_update_step_0x006fa746_a_list_of_no_entries_answers_false_with_the_cursor_at_0() {
        let mut w = World::default();
        list_of(&mut w, &["a"]);
        w.current_list = Some("empty".into());
        for _ in 0..2 {
            assert!(!update_step(&mut crate::scripting::delivery::functions(&mut w)));
            assert_eq!(w.area_cursor, 0);
        }
    }

    /// Two lists: "l" of a and b, "m" of c and d, all built, each holding a due effect.
    fn two_lists() -> (World, [u32; 4]) {
        let mut w = World::default();
        let areas = [("a", "l"), ("b", "l"), ("c", "m"), ("d", "m")];
        w.list_order = crate::world::transition::ListOrder(
            areas
                .iter()
                .map(|(a, l)| crate::world::transition::ListEntry::read(a, l, None))
                .collect(),
        );
        w.set_area_lists(areas.iter().map(|(a, l)| (a.to_string(), l.to_string())));
        let ids = areas.map(|(a, _)| w.add(ObjectType::Area, a, a, w.module(), Vec3::ZERO));
        for id in ids {
            due_effect(&mut w, id);
        }
        (w, ids)
    }

    /// A new `CSAreaList` starts its cursor at 0 (0x006FBE50 zeroes +0xC4 at 0x006FBEA7): the old list's cursor is not
    /// carried over, so the first step of the new list updates its first entry.
    #[test]
    fn csarealist_update_step_a_new_list_starts_at_its_first_entry() {
        let (mut w, [a, _, c, d]) = two_lists();
        w.enter(a);
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert_eq!(w.area_cursor, 1);
        w.enter(d);
        assert_eq!(w.area_cursor, 0, "the new list's cursor");
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(
            w.get(c).unwrap().effects.is_empty(),
            "the new list's first entry is stepped first"
        );
        assert_eq!(w.get(d).unwrap().effects.len(), 1);
    }

    /// A door within the list makes no new `CSAreaList`: its cursor goes on where it was.
    #[test]
    fn csarealist_update_step_a_door_within_the_list_keeps_the_cursor() {
        let (mut w, [a, b, ..]) = two_lists();
        w.enter(a);
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        w.enter(b);
        assert_eq!(w.area_cursor, 1);
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert!(w.get(b).unwrap().effects.is_empty());
        assert!(
            !update_step(&mut crate::scripting::delivery::functions(&mut w)),
            "the pass is over"
        );
    }

    /// A campaign of two lists, "l" holding a, b and c in the tree's order and "m" holding d, the party in a, which alone is built.
    fn campaign() -> (World, u32) {
        let mut w = World::default();
        let areas = [("a", "l"), ("b", "l"), ("c", "l"), ("d", "m")];
        w.list_order = crate::world::transition::ListOrder(
            areas
                .iter()
                .map(|(a, l)| crate::world::transition::ListEntry::read(a, l, None))
                .collect(),
        );
        w.set_area_lists(areas.iter().map(|(a, l)| (a.to_string(), l.to_string())));
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        crate::world::area::enter_area(&mut w, a);
        (w, a)
    }

    /// The list "l" of these areas in this read order, each entry with the Area_ID its file gave it; none is built.
    fn listed(entries: &[(&str, Option<u32>)]) -> World {
        let mut w = World {
            list_order: crate::world::transition::ListOrder(
                entries
                    .iter()
                    .map(|(a, id)| crate::world::transition::ListEntry::read(a, "l", *id))
                    .collect(),
            ),
            ..Default::default()
        };
        w.set_area_lists(entries.iter().map(|(a, _)| (a.to_string(), "l".to_string())));
        w
    }

    /// The area of the list made as `CSAreaList::LoadAreas` makes it: under the id asked for it.
    fn make(w: &mut World, tag: &str, saved: Option<u32>) -> u32 {
        let asked = crate::world::transition::area_id_asked(w, tag, saved);
        crate::world::area::add_area_object(
            w,
            asked,
            tag,
            "",
            crate::world::state::script_variables::Locals::default(),
            None,
        )
    }

    /// One entry a call from the cursor, which moves on by one (0x006FADB6): the areas are loaded in the entries' read
    /// order, the area arrived in in its entry's turn, not first.
    #[test]
    fn csarealist_load_areas_0x006fadb6_loads_the_entries_in_read_order_the_arrival_in_its_turn() {
        let mut w = listed(&[("b", None), ("a", None), ("c", None)]);
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        crate::world::area::enter_area(&mut w, a);
        assert_eq!(crate::world::transition::areas_to_build(&w, "a"), ["b", "a", "c"]);
    }

    /// 0x006FAC12 not taken: with every entry's area loaded nothing more is made. Of a list whose other areas are built
    /// only the arrival's own turn is left, and an area found by its tag without case is not made again.
    #[test]
    fn csarealist_load_areas_0x006fac14_makes_nothing_once_the_list_is_loaded() {
        let (mut w, _) = campaign();
        assert_eq!(crate::world::transition::areas_to_build(&w, "a"), ["a", "b", "c"]);
        w.add(ObjectType::Area, "B", "b", w.module(), Vec3::ZERO);
        assert_eq!(crate::world::transition::areas_to_build(&w, "a"), ["a", "c"]);
        w.add(ObjectType::Area, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(crate::world::transition::areas_to_build(&w, "a"), ["a"]);
    }

    /// The loads are the current list's alone: another list's areas are not built, and an area of no list is loaded alone.
    #[test]
    fn csarealist_load_areas_0x006fabb0_loads_the_current_lists_areas_only() {
        let (w, _) = campaign();
        assert!(!crate::world::transition::areas_to_build(&w, "a").contains(&"d".to_string()));
        let mut alone = World::default();
        let level = alone.add(ObjectType::Area, "level", "level", alone.module(), Vec3::ZERO);
        crate::world::area::enter_area(&mut alone, level);
        assert_eq!(crate::world::transition::areas_to_build(&alone, "level"), ["level"]);
    }

    /// 0x006FACC4 taken (no struct in the save tree): the area is made under the id its entry holds, the entry's first
    /// dword (0x006FAC4F) pushed to `CCArea::CCArea` (0x006FAD52).
    #[test]
    fn csarealist_load_areas_0x006fac4f_an_unsaved_area_is_made_under_its_entrys_id() {
        let mut w = listed(&[("a", Some(700)), ("b", Some(650))]);
        assert_eq!(
            crate::world::transition::area_id_asked(&w, "B", None),
            Some(650),
            "the entry is found without case"
        );
        assert_eq!(make(&mut w, "a", None), 700);
        assert_eq!(make(&mut w, "b", None), 650);
    }

    /// 0x006FACD1: the id the save tree's struct kept (its raw dword 0x17) replaces the entry's.
    #[test]
    fn csarealist_load_areas_0x006facd1_the_saves_id_replaces_the_entrys() {
        let mut w = listed(&[("a", Some(700))]);
        assert_eq!(crate::world::transition::area_id_asked(&w, "a", Some(900)), Some(900));
        assert_eq!(make(&mut w, "a", Some(900)), 900);
    }

    /// An entry of no id (0xFFFFFFFF, or no Area_ID in its element) asks for none (`AddObjectWithId` 0x004D6610, askedId
    /// == -1): the area takes the world's next free id, the one any new object would.
    #[test]
    fn csarealist_load_areas_0x006fad52_an_entry_of_no_id_takes_the_next_free_id() {
        let mut w = listed(&[("a", Some(crate::world::transition::NO_AREA_ID)), ("b", None)]);
        assert_eq!(crate::world::transition::area_id_asked(&w, "a", None), None);
        assert_eq!(crate::world::transition::area_id_asked(&w, "b", None), None);
        let before = w.add(ObjectType::Waypoint, "wp", "wp", w.module(), Vec3::ZERO);
        let a = make(&mut w, "a", None);
        let b = make(&mut w, "b", None);
        assert_eq!((a, b), (before + 1, before + 2));
    }

    /// An id the world already has an object under is not granted (`TakeId` refusing in `AddObjectWithId` 0x004D6610): the
    /// area is still made, under the next free id.
    #[test]
    fn csarealist_load_areas_0x006fad72_an_id_already_taken_gives_the_next_free_one() {
        let mut w = World::default();
        let taken = w.add(ObjectType::Waypoint, "wp", "wp", w.module(), Vec3::ZERO);
        w.list_order =
            crate::world::transition::ListOrder(vec![crate::world::transition::ListEntry::read("a", "l", Some(taken))]);
        w.set_area_lists([("a".to_string(), "l".to_string())]);
        assert_eq!(crate::world::transition::area_id_asked(&w, "a", None), Some(taken));
        let a = make(&mut w, "a", None);
        assert_eq!(a, taken + 1);
        assert_eq!(w.get(a).unwrap().kind, ObjectType::Area);
        assert_eq!(
            w.get(taken).unwrap().kind,
            ObjectType::Waypoint,
            "the object there is untouched"
        );
    }

    /// 0x006FADB4: the entry names the area made, whatever id it got: the list finds its area and does not load it again.
    #[test]
    fn csarealist_load_areas_0x006fadb4_the_entry_names_the_area_made_whatever_its_id() {
        let mut w = World::default();
        let taken = w.add(ObjectType::Waypoint, "wp", "wp", w.module(), Vec3::ZERO);
        w.list_order = crate::world::transition::ListOrder(vec![
            crate::world::transition::ListEntry::read("a", "l", None),
            crate::world::transition::ListEntry::read("b", "l", Some(taken)),
        ]);
        w.set_area_lists([("a", "l"), ("b", "l")].map(|(a, l)| (a.to_string(), l.to_string())));
        let a = make(&mut w, "a", None);
        crate::world::area::enter_area(&mut w, a);
        let b = make(&mut w, "b", None);
        assert_ne!(b, taken);
        assert_eq!(crate::world::transition::area_named(&w, "b"), Some(b));
        assert_eq!(w.current_list_entries(), ["a", "b"]);
        assert_eq!(crate::world::transition::areas_to_build(&w, "a"), ["a"]);
    }

    /// With every area of the list built, GetObjectByTag finds an object of an area the party has not entered: the tag index
    /// holds every area of the list in memory and their objects (`World::by_tag`).
    #[test]
    fn an_object_of_an_area_of_the_list_not_entered_is_found_by_tag() {
        let (mut w, _) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let in_b = w.add(ObjectType::Creature, "keeper", "keeper", b, Vec3::ZERO);
        assert_eq!(w.by_tag("keeper", 0), Some(in_b));
    }

    /// The light loading (state 5, 0x006C7080 finding the target in the list in memory) lets no area go: the area left is kept.
    #[test]
    fn a_transition_within_the_list_lets_no_area_go_0x006c7080() {
        let (mut w, _) = campaign();
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        assert!(crate::world::transition::areas_to_let_go(&w, "b").is_empty());
    }

    /// A swap to another list drops the list (`CCModule::DropAreaList`), whose destructor destroys every area of it
    /// (`CSAreaList::~CSAreaList` 0x006FBEE0), the ones the party never entered too.
    #[test]
    fn a_swap_lets_go_every_area_of_the_list_0x006fbee0() {
        let (mut w, a) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        assert_eq!(crate::world::transition::areas_to_let_go(&w, "d"), [a, b]);
    }

    /// `CSAreaList::WriteNextAreaToSave` (0x006FA5C0) walks the list's entries from the first: a swap writes the areas of the
    /// list in its order, not in their ids' (b, made after a, listed before it).
    #[test]
    fn a_swap_writes_the_lists_areas_in_the_lists_order() {
        let (mut w, a) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.list_order = crate::world::transition::ListOrder(
            [("b", "l"), ("c", "l"), ("a", "l"), ("d", "m")]
                .iter()
                .map(|(t, l)| crate::world::transition::ListEntry::read(t, l, None))
                .collect(),
        );
        assert!(a < b);
        assert_eq!(crate::world::transition::areas_to_let_go(&w, "d"), [b, a]);
    }

    /// Every area let go goes with its contents (`CCArea::DestroyContents` 0x00684760 at 0x006FBF92, then the area's delete
    /// at 0x006FBF9F): once the swap's unload has run, neither the old list's areas nor their objects are in the world.
    #[test]
    fn cs_area_list_drop_0x006fbee0_destroys_each_area_with_its_contents() {
        let (mut w, a) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let in_a = w.add(ObjectType::Placeable, "chest", "chest", a, Vec3::ZERO);
        let in_b = w.add(ObjectType::Creature, "keeper", "keeper", b, Vec3::ZERO);
        let areas = crate::world::transition::areas_to_let_go(&w, "d");
        let mut gone: Vec<u32> = w
            .ids()
            .into_iter()
            .filter(|id| w.get(*id).is_some_and(|o| areas.contains(&o.area)))
            .collect();
        gone.extend(&areas);
        w.unload(&gone);
        for id in [a, b, in_a, in_b] {
            assert!(w.get(id).is_none(), "{id} is let go");
        }
        assert_eq!(w.by_tag("keeper", 0), None);
    }

    /// An entry whose id names no area is passed over (`GetAreaById` 0x005D5960 null, the JZ at 0x006FBF8E) and the rest
    /// are still let go: c, listed but never built, is not among the areas, a and b are.
    #[test]
    fn cs_area_list_drop_0x006fbee0_skips_an_entry_naming_no_area() {
        let (mut w, a) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        assert_eq!(crate::world::transition::area_named(&w, "c"), None);
        let areas = crate::world::transition::areas_to_let_go(&w, "d");
        assert_eq!(areas, [a, b]);
        assert!(
            areas
                .iter()
                .all(|id| w.get(*id).is_some_and(|o| o.kind == ObjectType::Area))
        );
    }

    /// The list is emptied (resize(0) at 0x006FBFB1, `_Tidy` at 0x006FBFC8): after the drop none of its areas is held as
    /// built, so the list's next load builds every one of them again.
    #[test]
    fn cs_area_list_drop_0x006fbee0_leaves_none_of_the_list_built() {
        let (mut w, a) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let areas = crate::world::transition::areas_to_let_go(&w, "d");
        w.unload(&areas);
        for tag in ["a", "b", "c"] {
            assert_eq!(
                crate::world::transition::area_named(&w, tag),
                None,
                "{tag} is not built"
            );
        }
        assert!(w.get(a).is_none() && w.get(b).is_none());
    }

    /// Area_List elements as a list's file holds them: each its Area_Name and Area_ID where it has them.
    fn element(name: Option<&str>, id: Option<u32>) -> (Option<String>, Option<u32>) {
        (name.map(str::to_owned), id)
    }

    /// `CSAreaList::ReadAreas` 0x006FBFF0 pushes the elements in the file's order (the loop 0x006FC0D0-0x006FC165).
    #[test]
    fn read_areas_0x006fbff0_keeps_the_file_order() {
        let entries = crate::world::transition::read_areas(
            "l",
            &[
                element(Some("c"), None),
                element(Some("a"), None),
                element(Some("b"), None),
            ],
            |_| None,
        );
        let names: Vec<&str> = entries.iter().map(|e| e.area.as_str()).collect();
        assert_eq!(names, ["c", "a", "b"]);
        assert!(entries.iter().all(|e| e.list == "l"));
    }

    /// An element with no Area_Name is passed over (the found flag at 0x006FC14A), the ones after it still read.
    #[test]
    fn read_areas_0x006fbff0_skips_an_element_with_no_area_name() {
        let entries = crate::world::transition::read_areas(
            "l",
            &[
                element(Some("a"), Some(1)),
                element(None, Some(2)),
                element(Some("b"), Some(3)),
            ],
            |_| None,
        );
        let got: Vec<(&str, Option<u32>)> = entries.iter().map(|e| (e.area.as_str(), e.id)).collect();
        assert_eq!(got, [("a", Some(1)), ("b", Some(3))]);
    }

    /// Each entry holds its element's Area_ID; with none, the default pushed at 0x006FC0E5 (`NO_AREA_ID`) names no id.
    #[test]
    fn read_areas_0x006fbff0_an_element_with_no_area_id_names_none() {
        let entries = crate::world::transition::read_areas(
            "l",
            &[
                element(Some("a"), Some(7)),
                element(Some("b"), None),
                element(Some("c"), Some(crate::world::transition::NO_AREA_ID)),
            ],
            |_| None,
        );
        let ids: Vec<Option<u32>> = entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, [Some(7), None, None]);
    }

    /// The name is lowered (`CResRef::CopyLowered` 0x00A2A090 at 0x006FC145); the tree's tag for it, looked up by the lowered
    /// name, names the entry where the tree has one.
    #[test]
    fn read_areas_0x006fbff0_lowers_the_area_name() {
        let entries = crate::world::transition::read_areas(
            "l",
            &[element(Some("Den100AR"), None), element(Some("LOT100AR"), None)],
            |name| (name == "lot100ar").then(|| "lot100ar_lothering".to_owned()),
        );
        let names: Vec<&str> = entries.iter().map(|e| e.area.as_str()).collect();
        assert_eq!(names, ["den100ar", "lot100ar_lothering"]);
    }

    /// A file with no Area_List, or an empty one, gives the list no entries (0x006FC0AB, 0x006FC0C8): its step has none
    /// to walk.
    #[test]
    fn read_areas_0x006fbff0_an_empty_area_list_gives_no_entries() {
        let mut w = World {
            list_order: crate::world::transition::ListOrder(crate::world::transition::read_areas("l", &[], |_| {
                Some("a".to_owned())
            })),
            ..Default::default()
        };
        assert!(w.list_order.0.is_empty());
        w.set_area_lists([("a".to_string(), "l".to_string())]);
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        w.enter(a);
        assert!(w.current_list_entries().is_empty());
    }

    /// The list read anew holds only this read's entries (the resize to 0 at 0x006FC076), which its step walks.
    #[test]
    fn read_areas_0x006fbff0_replaces_the_entries_held_before() {
        let mut w = World {
            list_order: crate::world::transition::ListOrder(crate::world::transition::read_areas(
                "l",
                &[element(Some("old"), None)],
                |_| None,
            )),
            ..Default::default()
        };
        w.list_order = crate::world::transition::ListOrder(crate::world::transition::read_areas(
            "l",
            &[element(Some("b"), None), element(Some("a"), None)],
            |_| None,
        ));
        w.set_area_lists([("a", "l"), ("b", "l")].map(|(a, l)| (a.to_string(), l.to_string())));
        let a = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        w.enter(a);
        assert_eq!(w.current_list_entries(), ["b", "a"]);
    }

    /// After the read the step starts at the first entry (+0xC4 and +0xC8 zeroed at 0x006FC361): entering the list read
    /// leaves the cursor at 0, wherever the last list's was.
    #[test]
    fn read_areas_0x006fbff0_the_step_starts_at_the_first_entry() {
        let (mut w, [a, _, _, d]) = two_lists();
        w.enter(a);
        assert!(update_step(&mut crate::scripting::delivery::functions(&mut w)));
        assert_eq!(w.area_cursor, 1);
        w.enter(d);
        assert_eq!(w.area_cursor, 0);
    }

    /// Only the dropped list's areas go: another list's area and the module are not among them.
    #[test]
    fn cs_area_list_drop_0x006fbee0_leaves_other_lists_and_the_module() {
        let (mut w, a) = campaign();
        let d = w.add(ObjectType::Area, "d", "d", w.module(), Vec3::ZERO);
        let areas = crate::world::transition::areas_to_let_go(&w, "d");
        assert_eq!(areas, [a]);
        w.unload(&areas);
        assert!(w.get(d).is_some(), "the other list's area stays");
        assert!(w.get(w.module()).is_some(), "the module stays");
    }

    /// `CSAreaList::WriteNextAreaToSave` 0x006FA5C0: the swap's walk visits each entry of the list once (the cursor +0xC8
    /// stepped at 0x006FA639), so every area of the list is written, none twice.
    #[test]
    fn csarealist_write_next_area_to_save_0x006fa5c0_writes_each_area_of_the_list_once() {
        let (mut w, a) = campaign();
        let b = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Area, "c", "c", w.module(), Vec3::ZERO);
        let written = crate::world::transition::areas_to_let_go(&w, "d");
        assert_eq!(written, [a, b, c]);
        let mut once = written.clone();
        once.dedup();
        assert_eq!(once, written);
    }

    /// 0x006FA5C3 to 0x006FA621: the walk is over this list's own entries (+0xB8 to +0xBC): an area of another list is
    /// not written with it.
    #[test]
    fn csarealist_write_next_area_to_save_0x006fa5c0_writes_only_the_lists_areas() {
        let (mut w, a) = campaign();
        let d = w.add(ObjectType::Area, "d", "d", w.module(), Vec3::ZERO);
        assert_eq!(w.get(d).unwrap().list, "m");
        let written = crate::world::transition::areas_to_let_go(&w, "d");
        assert_eq!(written, [a]);
        assert!(!written.contains(&d));
    }

    /// 0x006FA5EF: a list with no entry writes nothing: with no area the hero is in and no list known, none is written.
    #[test]
    fn csarealist_write_next_area_to_save_0x006fa5c0_an_empty_list_writes_nothing() {
        let w = World::default();
        assert!(crate::world::transition::areas_to_let_go(&w, "d").is_empty());
    }
}
