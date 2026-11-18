//! Who is in the party: the pool of creatures the player has, the active party drawn from it, each pool member's
//! follower record, the creatures that follow without joining, and the leader.
//!
//! `CCParty` holds membership as two ordered lists and a map ([`Membership`]): the pool (+0x244) in the order its members
//! joined, the active party (+0x234) in its own order, which the bar, the follow and a save walk, and the follower records
//! (+0x2A8) by id. The lists are the truth of membership; the record's state is a word beside them, and the two can
//! disagree (the hero told to leave keeps its record; a non-party follower told to join is in the pool alone).
//!
//! Every change of membership comes through one entry, `SetFollowerState` (0x0063B9A0), whatever asks for it: a script,
//! a creature's load, the hero's making, the party picker. It is made of four steps, each here as the exe has it:
//! - joining the pool (`AddToPool` 0x0063A020): the record made, the party's inventory shared, the tactics and party data
//!   made, the hero named;
//! - joining the active party (`Add` 0x00637560): the party's group, a place in the list by rank, the first member the
//!   leader and the selection, the creature made active and its AI level given again;
//! - leaving the active party (`Remove` 0x006377E0): control passed to the first member left where it held it, the
//!   creature out of the selection, its AI level given again; the sole member is refused;
//! - leaving the pool (`RemoveFromPartyPool` 0x0063B8B0): the record erased, the creature's own inventory and tactics
//!   again; the hero and the pool's last member are refused.
//!
//! A creature's destruction runs the two leaving steps with their refusals skipped (`~CCCreature` 0x006BAFE0).

use crate::ai::ai_level::update_ai_level;
use crate::ai::ai_level::update_all_ai_levels;
use crate::game::party::approval::ApprovalRecord;
use crate::game::party::approval::approval_records;
use crate::game::party::follower_info::FollowerChange;
use crate::game::party::follower_info::FollowerInfo;
use crate::game::party::follower_info::FollowerState;
use crate::game::party::item_abilities;
use crate::game::party::names;
use crate::game::party::selection::controlled;
use crate::game::party::selection::set_selection;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// script.ldf's `FOLLOWER_STATE_ACTIVE`, `_AVAILABLE`, `_UNAVAILABLE`, `_SUSPENDED` and `_LOCKEDACTIVE`: the numbers a
/// script, a save or the remote control gives `SetFollowerState` ([`FollowerState::script`] says which is which).
pub const ACTIVE: i32 = 1;
pub const AVAILABLE: i32 = 2;
pub const UNAVAILABLE: i32 = 3;
pub const SUSPENDED: i32 = 5;
pub const LOCKED_ACTIVE: i32 = 7;

/// The party's group id (party+0x1E4, what a creature added to the active party takes): GROUP_PC, 0, from CCParty's
/// constructor (0x0063A3C0), never changed.
pub const PARTY_GROUP: i32 = 0;

/// The party's membership as `CCParty` holds it: the active party (+0x234) and the pool (+0x244), each an ordered list of
/// ids, the follower records by id (+0x2A8), and the non-party followers (+0x260). Only this file's steps write them.
#[derive(Clone, Debug, Default)]
pub struct Membership {
    active: Vec<u32>,
    pool: Vec<u32>,
    records: std::collections::BTreeMap<u32, FollowerInfo>,
    non_party: Vec<u32>,
}

impl Membership {
    /// The active party in its order (`CCParty::IsInParty` 0x00631830 asks it).
    pub fn active(&self) -> &[u32] {
        &self.active
    }

    /// The pool in the order its members joined (`CCParty::IsInPartyPool` 0x006316F0 asks it).
    pub fn pool(&self) -> &[u32] {
        &self.pool
    }

    /// The non-party followers in the order they were added.
    pub fn non_party(&self) -> &[u32] {
        &self.non_party
    }

    /// A pool member's follower record.
    pub fn record(&self, o: u32) -> Option<&FollowerInfo> {
        self.records.get(&o)
    }

    pub(in crate::game::party) fn record_mut(&mut self, o: u32) -> Option<&mut FollowerInfo> {
        self.records.get_mut(&o)
    }

    /// An object given the id a save had for it (`World::rekey`, a load's first step).
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        for id in self.active.iter_mut().chain(&mut self.pool).chain(&mut self.non_party) {
            if *id == old {
                *id = new;
            }
        }
        if let Some(r) = self.records.remove(&old) {
            self.records.insert(new, r);
        }
    }

    /// An area's objects let go (`World::unload`): a non-party follower stays with its area (`RemovePartyFromArea`
    /// 0x006C8720 takes only the pool), so it leaves the list with it, and the area's load lists it again.
    pub(crate) fn forget_unloaded(&mut self, gone: &std::collections::HashSet<u32>) {
        self.non_party.retain(|o| !gone.contains(o));
    }
}

pub(crate) fn is_creature(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|o| o.kind == ObjectType::Creature)
}

/// Whether a creature is in the party's pool (`CCParty::IsInPartyPool` 0x006316F0).
pub fn in_pool(world: &World, o: u32) -> bool {
    world.party_state.membership.pool.contains(&o)
}

/// Whether a creature is in the active party (`CCParty::IsInParty` 0x00631830: the list +0x234 holds the id). A non-party
/// follower given ACTIVE is in the pool only, its record's state ACTIVE: `Add` refuses it the list (0x006375AB).
pub(crate) fn in_party(world: &World, o: u32) -> bool {
    world.party_state.membership.active.contains(&o)
}

/// `ScriptBackend::ForScript_GetFollowerState` (0x00632810): the creature's record's state as a script sees it, 0
/// (FOLLOWER_STATE_INVALID) for a creature with no record (0x0063284F).
pub fn follower_state(world: &World, o: u32) -> i32 {
    world.party_state.membership.record(o).map_or(0, |r| r.state.script())
}

/// The active party in its order.
pub fn members(world: &World) -> Vec<u32> {
    world.party_state.membership.active.clone()
}

/// The pool in its order. bhm100tr_jowan_caught finds Jowan and Lily, set UNAVAILABLE in the basement, by
/// Party_GetFollowerByTag's walk of this list.
pub fn pool(world: &World) -> Vec<u32> {
    world.party_state.membership.pool.clone()
}

/// `CCCreature::GetParty` (0x006A2CC0): the client's party object (`g_clientExoApp`+0xD0, its +0x58), none where the
/// world has no party (the JZ at 0x006A2CCD, 0 answered). Whether it has members is not asked.
pub fn get_party(world: &World) -> Option<u32> {
    let party = world.party();
    world.get(party).is_some().then_some(party)
}

/// `CCCreature::IsActivePartyMember` (0x006A2CE0): false with no party (`GetParty` 0x006A2CC0 answering 0, the JZ at
/// 0x006A2CEA), else whether the party's `IsInParty` (0x00631830) answers 1 for the creature's id ([`in_party`]).
pub fn is_active_party_member(world: &World, o: u32) -> bool {
    world.get(world.party()).is_some() && in_party(world, o)
}

/// `CCParty::IsNonPartyFollower` (0x00631870): whether the non-party followers' list (party +0x260) holds the id, a
/// comparison of ids alone (`Core::VectorContains` 0x008663A0).
pub fn is_non_party_follower(world: &World, o: u32) -> bool {
    world.party_state.membership.non_party.contains(&o)
}

/// The objects that go with the party from area to area: the pool (party+0x244), which is what
/// `GameModeLoading::RemovePartyFromArea` 0x006C8720 takes out of the old area and `PlaceParty` 0x006C73C0 places. A
/// non-party follower (party+0x260) is never in the pool (`AddNonPartyFollower` 0x006342E0 refuses a pool member), so it
/// stays in its area and is saved with that area's creatures (`CCCreature::SaveToStruct` 0x006B2470 writes its non-party
/// byte 0x3F97, `IsNonPartyFollower` 0x00631870).
pub fn travelling(world: &World) -> Vec<u32> {
    pool(world)
}

/// The party in the area entered: each member's area becomes it (each added to the area's object lists, the call at
/// 0x00682483 of 0x00682420), and the AI levels are worked out again.
pub fn adopt_party(world: &mut World, area: u32) {
    for m in travelling(world) {
        world.put_in_area(m, area); // CALL 0x00682420 at 0x00682483
    }
    update_all_ai_levels(world);
}

/// `CameraControllerExplore::CollectActivePartyMembers` (0x00770E80): the active party (+0x234) in its order, each with
/// whether the selection (+0x184) holds it (`VectorContains` 0x008663A0, 0x00770F62); none with no party (`GetParty`
/// 0x005D57C0, 0x00770EC6). The exe passes over an id that names no creature (0x00770F1C), which the list never holds
/// here. The camera's watched members and hostile targets are made of it.
pub fn collect_active_party_members(world: &World) -> Vec<(u32, bool)> {
    if get_party(world).is_none() {
        return Vec::new();
    }
    let selection = world.party_state.selection.ids();
    world
        .party_state
        .membership
        .active
        .iter()
        .map(|&m| (m, selection.contains(&m)))
        .collect()
}

/// Whether the party is in camp (`CCParty::IsInCamp` 0x0062F250, the attribute `InCamp` at +0x2E0): `UpdatePortraitsForArea`
/// (0x00631EB0) sets it to the controlled area's local int `AREA_PARTY_CAMP` being non-zero (the well-known variable id 5,
/// 0x004E8654 → "AREA_PARTY_CAMP"; read through 0x00702E90), and clears it where there is no area. It is set when the portraits
/// are updated for an area; here it follows the controlled creature's area.
pub fn in_camp(world: &World) -> bool {
    world
        .get(controlled(world))
        .and_then(|c| world.get(c.area))
        .and_then(|a| a.locals.ints.get("AREA_PARTY_CAMP"))
        .is_some_and(|v| *v != 0)
}

// The leader.

/// The party's leader (`GetPartyLeader`, the attribute +0x1E8 as it stands, 0x0066AC20): the first member to join the
/// empty active party (0x006376A3), or whom `SetPartyLeader` named since. A switch of control leaves it (0x006368F0 only
/// compares it).
pub fn leader(world: &World) -> u32 {
    world.party_state.leader
}

/// The leader's part of `ForScript_SetPartyLeader` (0x00636180) for a creature found: it is the leader (0x006361AF), and
/// where it is in the active party and not first, it is taken out of the list and put at its head, once
/// (`VectorContains`, then `VectorRemoveValue` and `InsertAt(0)` at 0x00636214-0x00636216): the creature it displaced keeps
/// the place after it, and later joins and leaves act on that list. `RebuildSelectedCreatures` and `RebuildBar` after it
/// refill views Paragon reads from the selection and the list as it asks.
pub fn set_leader(world: &mut World, o: u32) {
    world.party_state.leader = o;
    let active = &mut world.party_state.membership.active;
    if active.first() != Some(&o) && active.contains(&o) {
        active.retain(|&m| m != o);
        active.insert(0, o);
    }
}

/// `ScriptBackend::ForScript_SetPartyLeader` (0x00636180), the script command's (0x0066135A) and a load's (`CCParty::Load`,
/// 0x00637EDD): only an id naming a creature does anything (`GetCreatureById`, `JZ` at 0x00636199), in the active party or
/// not. It is made the leader and moved to the head of the active list ([`set_leader`]), and the talk tables are ordered by
/// its gender, female for 2 (`CMP [EAX + 0x50], 2` at 0x006361B7, `CTlkTable::SetGender` 0x006361D5).
pub fn for_script_set_party_leader(world: &mut World, o: u32) {
    if !is_creature(world, o) {
        return; // JZ at 0x00636199
    }
    set_leader(world, o);
    let female = world.get(o).and_then(|c| c.state.get("gender")).copied() == Some(crate::gui::portrait::GENDER_FEMALE); // 0x006361B7
    world.party_state.talk_female = Some(female); // CALL 0x004E5CF0 at 0x006361D5
}

/// A new game's join: the hero made ACTIVE where it is outside the pool, as its making does (`RestoreState` 0x006A8AC0's
/// `SetFollowerState(hero, 1)`, which `Add` makes the leader and the selection of the empty active party, 0x006376A3), then
/// the hero made the leader and the selection, as chargen's end leaves them.
pub fn join_new_game(world: &mut World) {
    let hero = world.hero();
    if !in_pool(world, hero) {
        set_follower_state(world, hero, ACTIVE);
    }
    world.party_state.leader = hero;
    set_selection(world, hero, false);
}

// The non-party followers.

/// `ScriptBackend::ForScript_AddNonPartyFollower` 0x006342E0, which the script command and the creature load both call: a
/// creature in neither the list nor the pool joins the list, UpdateAILevel is run on it (0x00634347), its LOD class made
/// the party's (0x00634352) and it is made active if IsActive says it is not (0x0063436E); the band pass is asked at once
/// (0x00634378); true. Else false.
pub fn add_non_party_follower(world: &mut World, o: u32) -> bool {
    let added = is_creature(world, o) && !in_pool(world, o) && !is_non_party_follower(world, o);
    if !added {
        return false;
    }
    world.party_state.membership.non_party.push(o);
    if let Some(c) = world.get_mut(o) {
        c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY; // 0x00634352
    }
    update_ai_level(world, o); // 0x00634347
    let active = world.get(o).is_some_and(|c| c.is_active()); // IsActive, 0x00634360
    if !active {
        world.set_active(o, true);
    }
    world.band_pass_due = true; // 0x00634378
    true
}

/// `ScriptBackend::ForScript_RemoveNonPartyFollower` (0x00631E00): only an id in the list does anything (0x00631E19): it
/// leaves the list, and the creature, where there is one, has its LOD class made 1 again (0x00631E80), its model no
/// unavailable levels (`SetUnavailableLevels(0)`, 0x00631E79) and UpdateAILevel run (slot 0x154, 0x00631E60), so its level
/// is chosen without the list's membership. It is not made inactive. The user-selected bool (+0xB70) it clears and the
/// party area slot it releases are the move marker's per-update pass's.
pub fn for_script_remove_non_party_follower(world: &mut World, o: u32) {
    let list = &mut world.party_state.membership.non_party;
    let Some(at) = list.iter().position(|&f| f == o) else {
        return;
    };
    list.remove(at);
    if let Some(c) = world.get_mut(o) {
        c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT; // 0x00631E80
        c.unavailable_levels = 0; // 0x00631E79
    }
    update_ai_level(world, o); // 0x00631E60
}

// The save.

/// What `CCParty::WriteToSave` (0x006343A0) writes of the party itself into the save's party struct. The inventory's part
/// (the call through slot 0x68 of +0x20C at 0x006346A6) and the plot manager's (`PlotManager::WriteToSave` 0x0075CE00 at
/// 0x00634688) are their own functions'.
#[derive(Clone, Debug, PartialEq)]
pub struct PartyWritten {
    /// The pool list (0x3F4C), the creatures to write in its order: the active party (+0x234) as it stands, then the
    /// pool's (+0x244) that are not in the active party (`Core::VectorContains` at 0x0063457D); the hero in neither pass
    /// (0x006344A0, 0x00634553). The exe also passes over an id that names no object (0x006344D5, 0x006345B7), which the
    /// lists never hold here: a creature destroyed leaves them ([`remove_destroyed`]).
    pub pool: Vec<u32>,
    /// The leader (0x3F96, +0x1E8).
    pub leader: u32,
    /// The controlled creature (0x3F8E, `GetControlledCreatureId` 0x005D5CA0 at 0x0063463A): OBJECT_INVALID where none
    /// is, never the hero in its place.
    pub selected: u32,
    /// The lines seen in the game (0x4077, the vector at +0x2F4), in the order they were spoken (the loop at 0x00634700).
    pub seen_lines: Vec<u32>,
    /// AutoLevelDefault (0x3FA3, +0x84).
    pub auto_level_default: bool,
    /// QuickbarLocked (0x3FA4, +0x94).
    pub quickbar_locked: bool,
    /// HoldPositions (0x3FA5, +0xA4).
    pub hold_positions: bool,
    /// The run byte (0x3FA6, +0x4A8).
    pub run: bool,
    /// QuickbarExpandValue (0x3FB6, +0xB4).
    pub quickbar_expand: f32,
    /// The party picker's GUI status (0x3F92, +0x74).
    pub picker_gui_status: i32,
    /// The backpack location's sort (0x3FAB, slot 0x2C of the inventory's +8 location at 0x00634871).
    pub backpack_sort: i32,
    /// The approval list (0x3F93, +0x300) in its order, each record's follower (0x3F94), approval (0x3F95) and
    /// description (0x3FA9).
    pub approval: Vec<ApprovalRecord>,
    /// The stored items (0x3FA0, the map at +0x434) in the map's key order: the item (0x3F9C) and its owner, slot and
    /// weapon set (0x3F9D to 0x3F9F).
    pub stored_items: Vec<(u32, crate::game::party::stored_items::StoredItem)>,
    /// The new-item list (0x3FA2, each id 0x3FA1): the backpack location's items (inventory +8) whose newly-acquired byte
    /// (+0x620) is set, in the location's order (0x00634BAE), then the second location's (+0x18, the plot items) the same
    /// way (0x00634C70).
    pub new_items: Vec<u32>,
}

/// `CCParty::WriteToSave` (0x006343A0): the party as the save's party struct takes it ([`PartyWritten`]). The selection,
/// the lists as lists, the records (each creature's own save carries its record), the timers and the formation's side are
/// not written.
pub fn write_to_save(world: &World) -> PartyWritten {
    let hero = world.hero();
    let m = &world.party_state.membership;
    let pool: Vec<u32> = m
        .active
        .iter()
        .chain(m.pool.iter().filter(|p| !m.active.contains(p)))
        .copied()
        .filter(|&o| o != hero)
        .collect();
    let newly_acquired = |plot: bool| {
        world.backpack(hero).iter().copied().filter(move |&i| {
            world
                .get(i)
                .and_then(|o| o.item.as_ref())
                .is_some_and(|d| d.plot == plot && d.newly_acquired)
        })
    };
    PartyWritten {
        pool,
        leader: leader(world),
        selected: controlled(world),
        seen_lines: world.lines_spoken.clone(),
        auto_level_default: world.party_state.auto_level_default,
        quickbar_locked: world.party_state.quickbar_locked,
        hold_positions: world.party_state.hold,
        run: world.party_state.run,
        quickbar_expand: world.party_state.quickbar_expand,
        picker_gui_status: world.interface.party_picker,
        backpack_sort: world.party_state.backpack_sort,
        approval: approval_records(world).to_vec(),
        stored_items: world.party_state.stored_items.iter().map(|(&i, s)| (i, *s)).collect(),
        new_items: newly_acquired(false).chain(newly_acquired(true)).collect(),
    }
}

/// `CCCreature::LoadFromStruct` (0x006BE980): whether a creature a save's load restores is active. The common read gives it
/// its saved SavegameObjectActive first (`CCObject::LoadFromStruct` 0x00698ED0, the byte +0x2C5 at 0x006990B9), then the
/// creature's read of SavegamePartyMembers (0x3F4B) writes that byte 1 for a follower saved ACTIVE or LOCKED_ACTIVE
/// (0x006BEA63 `CMP BL,0x1`, 0x006BEA68 `CMP BL,0x7`, the store at 0x006BEA6D), whatever Active it was saved with: a
/// member of the active party always comes back in play. Any other state, or none (0), leaves the saved flag.
pub fn load_from_struct_active(saved_active: bool, follower_state: i32) -> bool {
    saved_active || matches!(follower_state, ACTIVE | LOCKED_ACTIVE)
}

/// The party a load starts from (`CreateParty` at the load's step 10, before the hero's load at step 11): nobody in it, no
/// leader, nothing selected, so each creature the load reads joins by its saved state in the file's order, the hero
/// first.
pub fn empty_for_load(world: &mut World) {
    world.party_state.membership = Membership::default();
    world.party_state.selection = Default::default();
    world.party_state.leader = OBJECT_INVALID;
}

// The one entry and its four steps.

/// SetFollowerState from the host (a load's, the remote control's): the script function's own work.
pub fn set_follower_state(world: &mut World, o: u32, state: i32) {
    Functions::new(world).set_follower_state(o, state);
}

/// Why a creature leaves: asked by a state (a script, a load, the picker), which the party may refuse, or destroyed
/// (`~CCCreature` 0x006BAFE0 passes force 1), which skips both refusals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leaving {
    Asked,
    Destroyed,
}

impl Functions<'_> {
    /// `ScriptBackend::SetFollowerState` (0x0063B9A0), the one entry of membership: the script commands SetFollowerState
    /// (0x0065E6E0), AddToParty and RemoveFromParty, a creature's load (0x006BE980), the hero's making (`RestoreState`
    /// 0x006A8AC0) and the picker's apply all come here. Only a creature changes ([`FollowerChange`] says what each number
    /// asks):
    /// - leave (0): out of the active party, then, where that went through, out of the pool;
    /// - join (1, 7): into the pool with the state, then into the active party;
    /// - bench (2, 3, 5): out of the active party, then, where that went through, into the pool with the state.
    pub(crate) fn set_follower_state(&mut self, o: u32, state: i32) {
        let Some(change) = FollowerChange::of_script(state) else {
            return;
        };
        if !is_creature(self.world, o) {
            return;
        }
        match change {
            FollowerChange::Leave => {
                if remove(self.world, self.data, o, Leaving::Asked) {
                    remove_from_pool(self.world, o, Leaving::Asked);
                }
            }
            FollowerChange::Join(state) => {
                self.add_to_pool(o, state);
                self.add(o);
            }
            FollowerChange::Bench(state) => {
                if remove(self.world, self.data, o, Leaving::Asked) {
                    self.add_to_pool(o, state);
                }
            }
        }
    }

    /// `CCParty::AddToPool` (0x0063A020). A pool member only has its record's state rewritten. A newcomer (a creature) is
    /// appended to the pool with a new record, and then, in the exe's order:
    /// - it takes the party's auto-level default unless its own is forced (2), where it already has party data
    ///   (`SetAutoLevelUp` at 0x0063A0C1 runs before `EnsureCreatureAbilities` makes the data, 0x0063A11C);
    /// - its tactics are made anew (`EnsurePartyTactics` 0x006A9030);
    /// - its own backpack and money go into the party's (`JoinPartyInventory` 0x006A8C10, [`Self::join_inventory`]);
    /// - its party data is made (`EnsureCreatureAbilities` 0x0071CCD0) and the hero's item abilities given to it
    ///   (`GuiAbilitiesAddIfNotOwner` 0x00719B30);
    /// - a creature of rank 1 names the party after it (`SetHero` 0x00630240); any other whose tag is gen00fl_dog gives
    ///   the party's dog name its own name (0x0063A172), where the host has given it one.
    fn add_to_pool(&mut self, o: u32, state: FollowerState) {
        if let Some(r) = self.world.party_state.membership.record_mut(o) {
            r.state = state;
            return;
        }
        let m = &mut self.world.party_state.membership;
        m.pool.push(o);
        m.records.insert(o, FollowerInfo::new(state));
        if self.world.interface.quickbars.contains_key(&o) && self.world.interface.auto_level_up.get(&o) != Some(&2) {
            let auto = i32::from(self.world.party_state.auto_level_default);
            self.world.interface.auto_level_up.insert(o, auto); // 0x0063A0C1
        }
        crate::ai::tactics::party_tactics::PartyTactics::ensure(self.world, o); // 0x006A9030
        self.join_inventory(o); // 0x006A8C10
        crate::gui::quickbar::ensure_party_data(self.world, o); // CALL 0x0071CCD0 at 0x0063A11C
        item_abilities::on_join_pool(self.world, o); // 0x00719B30
        if self.world.is_hero(o) {
            names::set_hero(self.world, self.data, o); // CALL 0x00630240 at 0x0063A159
        } else if let Some(name) = self
            .world
            .get(o)
            .filter(|c| c.tag.eq_ignore_ascii_case("gen00fl_dog"))
            .and_then(|c| c.strings.get("name").filter(|n| !n.is_empty()).cloned())
        {
            self.world.party_state.names.dog = name; // 0x0063A172
        }
    }

    /// `CCParty::Add` (0x00637560): refused for a creature already in the active party or among the non-party followers
    /// (0x00637590, 0x006375AB). Else, in the exe's order:
    /// - it takes the party's group (`SetGroupId(0)`, [`Self::join_party_group`]);
    /// - it goes into the list by rank ([`join_at`]);
    /// - the first member of an empty list becomes the leader and the selection (0x0063769E, `SetSelection` 0x006376BB);
    /// - its AI level is given again (0x00637753), its LOD class made the party's (0x00637760), it is made active if it is
    ///   not, and the band pass is asked at once (0x00637786);
    /// - the party's survival tracking is worked out again (0x006377AD).
    ///
    /// The portrait, the off-screen indicator and the plot marker it refreshes are views the host derives from the list.
    /// Not kept, having no reader: the creature's owner id (+0xBDC) and the party's member records (+0x214).
    fn add(&mut self, o: u32) {
        let m = &self.world.party_state.membership;
        if m.active.contains(&o) || m.non_party.contains(&o) {
            return;
        }
        self.join_party_group(o);
        let at = join_at(self.world, o);
        let active = &mut self.world.party_state.membership.active;
        active.insert(at, o);
        if active.len() == 1 {
            self.world.party_state.leader = o;
            set_selection(self.world, o, false);
        }
        update_ai_level(self.world, o);
        if let Some(c) = self.world.get_mut(o) {
            c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        }
        if !self.world.get(o).is_some_and(|c| c.is_active()) {
            self.set_active(o, true);
        }
        self.world.band_pass_due = true;
        self.refresh_survival();
    }

    /// A creature joining the active party takes the party's group (`CCParty::Add` 0x00637560 calls the creature's
    /// SetGroupId, vtable +0x170, with party+0x1E4, 0, GROUP_PC); leaving the party leaves the group as it is. A plot
    /// follower such as Alistair (template GroupId 3; WR_SetFollowerState gives GROUP_FRIENDLY to every state but ACTIVE)
    /// so becomes the hero's group, hostile to what the party is hostile to (#68).
    pub(crate) fn join_party_group(&mut self, o: u32) {
        let old = crate::game::combat::perception::group(self.world, o);
        if old == PARTY_GROUP {
            return;
        }
        if let Some(c) = self.world.get_mut(o) {
            c.state.insert("group", PARTY_GROUP);
        }
        crate::game::combat::perception::group_changed(self.world, o, old);
    }

    /// A creature's own backpack and money into the party's, as the pool's join moves them (`CCCreature::JoinPartyInventory`
    /// 0x006A8C10): each item merged onto a stack of the party's where one takes it, else added while the backpack has room
    /// (only the global flag 2 is set, so no INVENTORY events and no CanAdd bypass). The old Inventory is then deleted with
    /// its list (slot 0 with 1, CALL at 0x006A8CCF): an item that fit nowhere is dropped from every list, the creature's own
    /// included, and its object is left as it was.
    fn join_inventory(&mut self, o: u32) {
        let party = self.world.party();
        let (items, money) = match self.world.get_mut(o) {
            Some(c) => (std::mem::take(&mut c.inventory), c.state.remove("money").unwrap_or(0)),
            None => return,
        };
        // The move of every other take, under 0x2 (the creature is in the pool already: its own list is walked, each
        // item still held by it); a refused item is left in that list.
        if let Some(c) = self.world.get_mut(o) {
            c.inventory = items.clone();
        }
        self.with_flags(crate::game::items::NO_EVENTS, |f| {
            for item in items {
                f.move_into(item, party);
            }
        });
        // The old Inventory deleted (0x006A8CCF): what it still lists is listed nowhere after.
        if let Some(c) = self.world.get_mut(o) {
            c.inventory.clear();
        }
        self.world.purse_add(party, money);
    }
}

/// Where `CCParty::Add` (0x006375E9) puts a creature in the active list: at the head for a creature whose CharType (+0x7D4,
/// [`crate::world::creature::char_type::NO_CHAR_TYPE`] where none is set) is 1 or that is the leader, at the end for
/// CharType 0, else before the first member whose CharType is higher, at the end where none is. A listed id with no
/// creature behind it is passed over, never the one to go before (`00637643 TEST EAX,EAX / JZ 0x00637653`).
fn join_at(world: &World, o: u32) -> usize {
    let rank = |id: u32| {
        world.get(id).map(|c| {
            c.state
                .get(crate::world::creature::char_type::CHAR_TYPE)
                .map_or(crate::world::creature::char_type::NO_CHAR_TYPE, |r| *r & 0xFF)
        })
    };
    let active = &world.party_state.membership.active;
    match rank(o).unwrap_or(0xFF) {
        1 => 0,
        _ if o == leader(world) => 0,
        0 => active.len(),
        r => active
            .iter()
            .position(|&m| rank(m).is_some_and(|m| m > r))
            .unwrap_or(active.len()),
    }
}

/// `CCParty::Remove` (0x006377E0): true at once for a creature not in the active party; false, nothing done, for the sole
/// member unless the creature is destroyed. Else, in the exe's order:
/// - it leaves the list, its level-up mark with it (`Notifications::SetLevelUp(id, 0)` 0x0063783A);
/// - where it was the controlled creature, the first member left is made the selection, or none with the list empty
///   (`SetSelection(first, 0, 1)` 0x00637882);
/// - its AI level is given again (slot 0x154, 0x006378F8), its model given no unavailable levels (0x00637913) and its LOD
///   class made 1 (0x0063791A);
/// - it is taken out of the selection (0x00637980), which runs the selection's observer;
/// - the party's survival tracking is worked out again without it (0x00637990).
///
/// Its group is left as it is. The portrait, floaty and plot marker it releases are views the host derives from the list.
fn remove(world: &mut World, data: Option<&dyn Data>, o: u32, why: Leaving) -> bool {
    let active = &mut world.party_state.membership.active;
    if !active.contains(&o) {
        return true;
    }
    if why == Leaving::Asked && active.len() < 2 {
        return false;
    }
    active.retain(|&m| m != o);
    world.interface.level_up_notices.push((o, false));
    if o == controlled(world) {
        let first = world
            .party_state
            .membership
            .active
            .first()
            .copied()
            .unwrap_or(OBJECT_INVALID);
        set_selection(world, first, false);
    }
    if world.get(o).is_some() {
        update_ai_level(world, o);
        if let Some(c) = world.get_mut(o) {
            c.unavailable_levels = 0;
            c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT;
        }
    }
    crate::game::party::selection::take_out(world, o);
    crate::game::combat::perception::refresh_survival(world, data);
    true
}

/// `CCParty::RemoveFromPartyPool` (0x0063B8B0): nothing for a creature not in the pool; unless the creature is destroyed,
/// refused for the pool's last member (0x0063B905) and for a creature of rank 1, the hero (0x0063B90E). Else it leaves the
/// pool, its record erased (0x0063B93E); its tactics go (`DestroyTactics` 0x006A3710), it has its own backpack again
/// (`CreateBackpack` 0x006A29A0: the party's is no longer its), and its party data is dropped (`UnregisterAttributes`
/// 0x00719B70, [`item_abilities::on_leave_pool`]).
///
/// Not kept: the party's hero attribute (+0x1F8) set to -1 where the hero goes (0x0063B983): Paragon's hero is the
/// world's, fixed at its making.
fn remove_from_pool(world: &mut World, o: u32, why: Leaving) {
    let m = &world.party_state.membership;
    if !m.pool.contains(&o) {
        return;
    }
    if why == Leaving::Asked && (m.pool.len() < 2 || world.is_hero(o)) {
        return;
    }
    let m = &mut world.party_state.membership;
    m.pool.retain(|&p| p != o);
    m.records.remove(&o);
    crate::ai::tactics::party_tactics::PartyTactics::destroy(world, o); // 0x006A3710
    item_abilities::on_leave_pool(world, o);
}

/// A creature's destructor takes it out of the party while there is one (`CCCreature::~CCCreature` 0x006BAFE0, the
/// player's party at 0x006BB103-0x006BB112): `Remove(id, 1)` then `RemoveFromPartyPool(id, 1)` (CALLs at 0x006BB120 and
/// 0x006BB131), forced, so the sole member and the hero go too.
pub(crate) fn remove_destroyed(world: &mut World, o: u32) {
    if world.get(world.party()).is_none() {
        return;
    }
    remove(world, None, o, Leaving::Destroyed);
    remove_from_pool(world, o, Leaving::Destroyed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::ai_level::AI_CONTROLLED;
    use crate::ai::ai_level::AI_MEMBER;
    use crate::ai::ai_level::ai_level;
    use crate::ai::ai_level::chosen_ai_level;
    use crate::game::combat::tests::call;
    use crate::game::party::selection::restore_selected;
    use crate::game::party::selection::selection;
    use crate::game::party::tests_support::before;
    use crate::game::party::tests_support::hero_a_b;
    use crate::game::party::tests_support::hero_and_follower;
    use crate::game::party::tests_support::non_party_followers;
    use crate::game::party::tests_support::tagged_follower;
    use crate::math::Vec3;
    use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
    use crate::scripting::commands::names::ADD_TO_PARTY;
    use crate::scripting::commands::names::GET_FOLLOWER_STATE;
    use crate::scripting::commands::names::GET_NUM_TACTICS;
    use crate::scripting::commands::names::REMOVE_FROM_PARTY;
    use crate::scripting::commands::names::REMOVE_NON_PARTY_FOLLOWER;
    use crate::scripting::commands::names::SET_FOLLOWER_STATE;
    use crate::scripting::commands::names::SET_PARTY_LEADER;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;

    /// #240: the hero is a member by its follower state. UNAVAILABLE takes it out of the active party (Fort Drakon's
    /// rescue, the Fade) and so out of IsPartyPerceivingHostiles' walk, keeping it in the pool; ACTIVE brings it back.
    #[test]
    fn an_unavailable_hero_leaves_the_active_party() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(members(&w), [hero, f]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(hero), I(UNAVAILABLE)]);
        assert_eq!(members(&w), [f]);
        assert!(!in_party(&w, hero));
        assert_eq!(pool(&w), [hero, f]);
        // INVALID is refused for the hero (0x0063B8B0).
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(hero), I(0)]);
        assert_eq!(pool(&w), [hero, f]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(hero), I(ACTIVE)]);
        // It joins again at the head of the active list: its CharType is 1 (0x006375E9).
        assert_eq!(members(&w), [hero, f]);
    }

    /// The active party is never emptied by a script: `CCParty::Remove` (0x006377E0) refuses its sole member, and
    /// `SetFollowerState` (0x0063B9A0) parks it (2, 3, 5) only where the removal went through, so the sole member keeps its
    /// state. Leaving the active party clears the member's level-up mark (`SetLevelUp(id, 0)`).
    #[test]
    fn the_sole_member_cannot_be_parked() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(hero), I(UNAVAILABLE)]);
        w.interface.level_up_notices.clear();
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED, 0] {
            call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(state)]);
            assert_eq!(members(&w), [f], "state {state}");
            assert_eq!(follower_state(&w, f), ACTIVE);
        }
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(hero), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(members(&w), [hero]);
        assert!(w.interface.level_up_notices.contains(&(f, false)));
    }

    /// `CCParty::Add` (0x00637560) refuses a non-party follower: given ACTIVE, it goes into the pool (`AddToPool`) and not into
    /// the active party.
    #[test]
    fn a_non_party_follower_given_active_stays_out_of_the_party() {
        let mut w = World::default();
        let hero = w.hero();
        let dog = w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        w.get_mut(dog).unwrap().state.insert("group", OTHER_GROUP);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(dog), I(ACTIVE)]);
        assert!(in_pool(&w, dog));
        assert!(!in_party(&w, dog));
        assert_eq!(members(&w), [hero]);
        // Refused before the SetGroupId at 0x006375DB (`006375b8 JNZ 0x006377cb`).
        assert_eq!(w.get(dog).unwrap().state.get("group"), Some(&OTHER_GROUP));
    }

    /// Fixture: a group id that is not the party's ([`PARTY_GROUP`]).
    const OTHER_GROUP: i32 = 3;

    /// A creature of the default world with the CharType given (creature +0x7D4), none set where `None`.
    fn joiner(w: &mut World, char_type: Option<i32>) -> u32 {
        let o = w.add(ObjectType::Creature, "j", "", w.module(), Vec3::ZERO);
        if let Some(t) = char_type {
            w.get_mut(o)
                .unwrap()
                .state
                .insert(crate::world::creature::char_type::CHAR_TYPE, t);
        }
        o
    }

    /// `CCParty::Add` 0x00637560 (`0063757e TEST EBX,EBX / JNZ 0x0063758b`): an id `GetCreatureById` finds no creature for is
    /// refused, so a placeable given ACTIVE joins nothing.
    #[test]
    fn add_0x00637560_refuses_what_is_no_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, chest, ACTIVE);
        assert!(!in_party(&w, chest));
        assert_eq!(members(&w), [hero]);
    }

    /// 0x00637560 (`00637599 CALL 0x008663a0 / TEST AL,AL / JNZ 0x006377cb`): a creature in the active list already is refused
    /// before anything is done: it is listed once, where it was, and the group a script gave it since stands (the SetGroupId
    /// at 0x006375DB is not reached).
    #[test]
    fn add_0x00637560_refuses_a_member_already_in_the_active_list() {
        let mut w = World::default();
        let hero = w.hero();
        let a = joiner(&mut w, None);
        let b = joiner(&mut w, None);
        set_follower_state(&mut w, a, ACTIVE);
        set_follower_state(&mut w, b, ACTIVE);
        w.get_mut(a).unwrap().state.insert("group", OTHER_GROUP);
        set_follower_state(&mut w, a, ACTIVE);
        assert_eq!(members(&w), [hero, a, b]);
        assert_eq!(w.get(a).unwrap().state.get("group"), Some(&OTHER_GROUP));
    }

    /// 0x00637560 (0x006375CC to 0x006375DB): the creature that joins is given the party's group (party +0x1E4) by its
    /// SetGroupId.
    #[test]
    fn add_0x00637560_gives_the_joiner_the_partys_group() {
        let mut w = World::default();
        let f = joiner(&mut w, None);
        w.get_mut(f).unwrap().state.insert("group", OTHER_GROUP);
        set_follower_state(&mut w, f, ACTIVE);
        assert_eq!(crate::game::combat::perception::group(&w, f), PARTY_GROUP);
    }

    /// 0x00637560 (`006375e3 CMP AL,0x1 / JZ 0x0063766f`, `InsertAt` 0 at 0x00637678): a creature whose CharType is 1 goes to
    /// index 0 of the list, before every member there, the hero that joined first among them.
    #[test]
    fn add_0x00637560_a_character_type_1_joins_at_the_head() {
        let mut w = World::default();
        let hero = w.hero();
        let a = joiner(&mut w, Some(2));
        let pc = joiner(&mut w, Some(1));
        set_follower_state(&mut w, a, ACTIVE);
        set_follower_state(&mut w, pc, ACTIVE);
        assert_eq!(members(&w), [pc, hero, a]);
    }

    /// 0x00637560 (`006375f5 CALL 0x0053cc40 / CMP EBP,EAX / JZ 0x0063766f`): the party's leader (+0x1E8) joins at index 0
    /// whatever its CharType, here 0, which would else send it to the end.
    #[test]
    fn add_0x00637560_the_leader_joins_at_the_head() {
        let mut w = World::default();
        let hero = w.hero();
        let a = joiner(&mut w, Some(2));
        let lead = joiner(&mut w, Some(0));
        set_follower_state(&mut w, a, ACTIVE);
        set_leader(&mut w, lead);
        set_follower_state(&mut w, lead, ACTIVE);
        assert_eq!(members(&w), [lead, hero, a]);
    }

    /// 0x00637560 (`006375fe CMP byte ptr [ESP+0x13],0x0 / JNZ 0x00637616`, `push_back` at 0x0063760C): CharType 0 joins at the
    /// end, with no walk of the list: after a member whose CharType is higher than its own.
    #[test]
    fn add_0x00637560_a_character_type_0_joins_at_the_end() {
        let mut w = World::default();
        let hero = w.hero();
        let a = joiner(&mut w, Some(5));
        let zero = joiner(&mut w, Some(0));
        set_follower_state(&mut w, a, ACTIVE);
        set_follower_state(&mut w, zero, ACTIVE);
        assert_eq!(members(&w), [hero, a, zero]);
    }

    /// 0x00637560 (the walk 0x00637618 to 0x0063765A, `0063764b CMP DL,[EAX+0x7d4] / JC 0x0063765c`): any other CharType goes
    /// before the first member whose CharType is higher, an unsigned byte compare; an equal one is not higher, so the joiner
    /// stands after it; with none higher it goes to the end (0x0063767F).
    #[test]
    fn add_0x00637560_other_character_types_join_before_the_first_higher() {
        let mut w = World::default();
        let hero = w.hero();
        let two = joiner(&mut w, Some(2));
        let five = joiner(&mut w, Some(5));
        set_follower_state(&mut w, two, ACTIVE);
        set_follower_state(&mut w, five, ACTIVE);
        let three = joiner(&mut w, Some(3));
        set_follower_state(&mut w, three, ACTIVE);
        assert_eq!(members(&w), [hero, two, three, five]);
        let five_too = joiner(&mut w, Some(5));
        set_follower_state(&mut w, five_too, ACTIVE);
        assert_eq!(members(&w), [hero, two, three, five, five_too]);
        let nine = joiner(&mut w, Some(9));
        set_follower_state(&mut w, nine, ACTIVE);
        assert_eq!(members(&w), [hero, two, three, five, five_too, nine]);
        // Unsigned: 0x80 is above 9, not below 2.
        let high = joiner(&mut w, Some(0x80));
        let ten = joiner(&mut w, Some(10));
        set_follower_state(&mut w, high, ACTIVE);
        set_follower_state(&mut w, ten, ACTIVE);
        assert!(before(&w, nine, ten) && before(&w, ten, high), "{:?}", members(&w));
    }

    /// `CCCreature::InitMembers` (0x006B4070): a creature is made with CharType 0 (0xFF at 0x006B419A, then 0 at 0x006B453E),
    /// so one whose template sets none joins like CharType 0: at the end, after a member whose CharType is higher.
    #[test]
    fn init_members_0x006b4070_an_untyped_creature_joins_at_the_end() {
        let mut w = World::default();
        let hero = w.hero();
        let five = joiner(&mut w, Some(5));
        let untyped = joiner(&mut w, None);
        set_follower_state(&mut w, five, ACTIVE);
        set_follower_state(&mut w, untyped, ACTIVE);
        assert_eq!(members(&w), [hero, five, untyped]);
        assert_eq!(crate::world::creature::char_type::NO_CHAR_TYPE, 0);
    }

    /// `CCCreature::InitMembers` (0x006B4070, 0 at 0x006B453E): an untyped member's CharType is 0, not above a joiner of 2
    /// (`CMP DL,[EAX+0x7d4] / JC` at 0x0063764B), so the joiner goes to the end, after it.
    #[test]
    fn init_members_0x006b4070_an_untyped_member_is_not_above_a_joiner() {
        let mut w = World::default();
        let hero = w.hero();
        let untyped = joiner(&mut w, None);
        set_follower_state(&mut w, untyped, ACTIVE);
        let two = joiner(&mut w, Some(2));
        set_follower_state(&mut w, two, ACTIVE);
        assert_eq!(members(&w), [hero, untyped, two]);
        // Alike for an explicit 0.
        let zero = joiner(&mut w, Some(0));
        set_follower_state(&mut w, zero, ACTIVE);
        let three = joiner(&mut w, Some(3));
        set_follower_state(&mut w, three, ACTIVE);
        assert_eq!(members(&w), [hero, untyped, two, zero, three]);
    }

    /// 0x00637560 (`00637643 TEST EAX,EAX / JZ 0x00637653`): a listed id whose creature is gone is stepped over in the walk,
    /// never the one the joiner goes before. No living member's CharType is above the joiner's, so it goes to the end, after
    /// the member listed behind the gone one.
    #[test]
    fn add_0x00637560_the_walk_passes_over_a_listed_id_with_no_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let ahead = joiner(&mut w, Some(2));
        let gone = joiner(&mut w, Some(2));
        let behind = joiner(&mut w, Some(2));
        for o in [ahead, gone, behind] {
            set_follower_state(&mut w, o, ACTIVE);
        }
        assert_eq!(members(&w), [hero, ahead, gone, behind]);
        w.destroy(gone);
        let four = joiner(&mut w, Some(4));
        set_follower_state(&mut w, four, ACTIVE);
        assert_eq!(members(&w), [hero, ahead, behind, four]);
    }

    /// 0x00637560 (`0063769e CMP ESI,0x1 / JNZ 0x006376c0`, then the leader's set at 0x006376B3 and `SetSelection(id, 0, 1)` at
    /// 0x006376BB): the creature that makes the list's count 1 becomes the leader and the selection, so the controlled
    /// creature; one joining a list that has a member changes neither. The list is empty here, a new party's.
    #[test]
    fn add_0x00637560_the_first_into_an_empty_list_leads_and_is_selected() {
        let mut w = World::default();
        w.create_party();
        assert!(members(&w).is_empty());
        let first = joiner(&mut w, None);
        set_follower_state(&mut w, first, ACTIVE);
        assert_eq!(members(&w), [first]);
        assert_eq!(leader(&w), first);
        assert_eq!(selection(&w), [first]);
        assert_eq!(controlled(&w), first);
        let second = joiner(&mut w, None);
        set_follower_state(&mut w, second, ACTIVE);
        assert_eq!(leader(&w), first);
        assert_eq!(selection(&w), [first]);
    }

    /// 0x00637560 (`00637760 MOV dword ptr [EBX+0x240],0x0`, and the float -1.0 of 0x00AE2E00 stored to the band pass's timer
    /// 0x00C33B44 at 0x00637786): the joiner is filed under LOD class 0 and the band pass is due at once.
    #[test]
    fn add_0x00637560_files_the_joiner_under_class_0_and_asks_the_band_pass() {
        let mut w = World::default();
        let f = joiner(&mut w, None);
        assert_eq!(
            w.get(f).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_CONSTRUCTED
        );
        w.band_pass_due = false;
        set_follower_state(&mut w, f, ACTIVE);
        assert_eq!(
            w.get(f).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        assert!(w.band_pass_due);
    }

    /// 0x00637560 (`0063776a CALL EDX / TEST AL,AL / JNZ 0x0063777e`, slot 0x140 with 1 at 0x0063777C; slot 0x154 at
    /// 0x00637755): a joiner that was inactive is activated, and its AI level is chosen again, a party member's.
    #[test]
    fn add_0x00637560_activates_the_joiner_and_chooses_its_ai_level() {
        let mut w = World::default();
        let hero = w.hero();
        let f = joiner(&mut w, None);
        crate::world::state::object::set_object_active(&mut w, f, false);
        assert!(!w.get(f).unwrap().is_active());
        set_follower_state(&mut w, f, ACTIVE);
        assert!(w.get(f).unwrap().is_active());
        assert_eq!(controlled(&w), hero);
        assert_eq!(w.get(f).unwrap().state.get("ai_level"), Some(&AI_MEMBER));
    }

    /// 0x00637560's end (`UpdateSurvival` at 0x006377AD, `RebuildSelectedCreatures` at 0x006377A6, the plot marker's slot 0x18C
    /// at 0x006377A2): the party's tracking is worked out again with the joiner counted, its Survival rank the party's; the
    /// selection stands as it was; and as a party member (`IsInParty` 0x00631830) it has no plot icon, a destination though
    /// it is.
    #[test]
    fn add_0x00637560_ends_with_the_partys_survival_and_markers_worked_out_again() {
        /// Fixture: Survival's second rank (abilities 100051 to 100054, `perception::refresh_survival`).
        const SURVIVAL_RANK_2: i32 = 100_052;
        let mut w = World::default();
        let hero = w.hero();
        let f = joiner(&mut w, None);
        w.get_mut(f)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, SURVIVAL_RANK_2);
        // Alive: the tracking counts no dead member (`perception::refresh_survival`).
        crate::test_support::set_health(&mut w, f, 5.0);
        assert_eq!(crate::game::combat::perception::survival(&w).rank, 0);
        assert_eq!(
            crate::gui::floaty_stats::plot_icon(true, true, in_party(&w, f), true, false),
            "PlotDestination"
        );
        set_follower_state(&mut w, f, ACTIVE);
        assert_eq!(crate::game::combat::perception::survival(&w).rank, 2);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(
            crate::gui::floaty_stats::plot_icon(true, true, in_party(&w, f), true, false),
            ""
        );
    }

    /// The active party keeps the order its members joined in, not their ids (+0x234).
    #[test]
    fn the_active_party_keeps_its_join_order() {
        let mut w = World::default();
        let hero = w.hero();
        let first = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let second = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(second), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(first), I(ACTIVE)]);
        assert_eq!(members(&w), [hero, second, first]);
        // Leaving and coming back goes to the end (CharType alike); a load joins by the same rank rule.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(second), I(2)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(second), I(ACTIVE)]);
        assert_eq!(members(&w), [hero, first, second]);
        let mut loaded = World::default();
        let a = loaded.add(ObjectType::Creature, "a", "", loaded.module(), Vec3::ZERO);
        let b = loaded.add(ObjectType::Creature, "b", "", loaded.module(), Vec3::ZERO);
        set_follower_state(&mut loaded, b, ACTIVE);
        set_follower_state(&mut loaded, a, ACTIVE);
        assert_eq!(members(&loaded), [loaded.hero(), b, a]);
    }

    /// The pool keeps the order its members first got a state in (+0x244), not their ids; a member's later state change
    /// leaves its place, and INVALID takes it out.
    #[test]
    fn the_pool_keeps_the_order_of_first_states() {
        let mut w = World::default();
        let hero = w.hero();
        let first = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let second = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(second), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(first), I(ACTIVE)]);
        assert_eq!(pool(&w), [hero, second, first]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(second), I(ACTIVE)]);
        assert_eq!(pool(&w), [hero, second, first]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(second), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(second), I(AVAILABLE)]);
        assert_eq!(pool(&w), [hero, first, second]);
    }

    /// `CCParty::GetPartyPoolCount` (0x0062F9B0) counts the members of the pool (+0x244), (end - begin) >> 2 at
    /// 0x0062F9C5: the hero and every follower with a state, ACTIVE or not, each once however often its state changes;
    /// a creature with no state, or set back to INVALID, is not counted.
    #[test]
    fn get_party_pool_count_0x0062f9b0_counts_each_pool_member_once() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let _outsider = w.add(ObjectType::Creature, "d", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, a, ACTIVE);
        set_follower_state(&mut w, b, UNAVAILABLE);
        set_follower_state(&mut w, c, SUSPENDED);
        assert_eq!(pool(&w).len(), 4);
        set_follower_state(&mut w, a, AVAILABLE);
        set_follower_state(&mut w, a, ACTIVE);
        assert_eq!(pool(&w).len(), 4);
        set_follower_state(&mut w, c, 0);
        assert_eq!(pool(&w).len(), 3);
        assert_eq!(pool(&w), [hero, a, b]);
    }

    /// 0x0062F9B0 on a pool with no members gives 0 (0x0062F9C2: the list never filled; an empty one's end - begin is 0):
    /// a new party, before the hero's making joins it.
    #[test]
    fn get_party_pool_count_0x0062f9b0_an_empty_pool_counts_zero() {
        let mut w = World::default();
        let _stranger = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.create_party();
        assert_eq!(pool(&w).len(), 0);
    }

    /// `CCParty::WriteToSave` (0x006343A0), the loop at 0x00634481: the pool list begins with the active party in the
    /// active list's stored order, the leader where `SetPartyLeader` moved it.
    #[test]
    fn write_to_save_0x006343a0_the_pool_list_begins_with_the_active_party_in_its_order() {
        let mut w = World::default();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        assert_eq!(write_to_save(&w).pool, [a, b]);
        set_leader(&mut w, b);
        assert_eq!(write_to_save(&w).pool, [b, a]);
    }

    /// 0x00634534 to 0x006345EF: after the active members come the pool's others in the pool's order, and a pool member
    /// already written with the active party is not written again (`VectorContains` at 0x0063457D).
    #[test]
    fn write_to_save_0x006343a0_the_pools_others_follow_each_creature_once() {
        let mut w = World::default();
        let p = tagged_follower(&mut w, "p", AVAILABLE);
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let q = tagged_follower(&mut w, "q", AVAILABLE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        assert_eq!(write_to_save(&w).pool, [a, b, p, q]);
    }

    /// 0x006344A0 and 0x00634553: the hero, in the active party and in the pool, is in neither pass of the list.
    #[test]
    fn write_to_save_0x006343a0_the_hero_is_not_in_the_pool_list() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        assert!(members(&w).contains(&hero) && pool(&w).contains(&hero));
        assert_eq!(write_to_save(&w).pool, [a]);
        // Out of the active party it is still in the pool, and still not written.
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(write_to_save(&w).pool, [a]);
    }

    /// 0x0063460B: the saved leader (0x3F96) is the party's leader.
    #[test]
    fn write_to_save_0x006343a0_the_leader_is_the_partys() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        assert_eq!(write_to_save(&w).leader, hero);
        set_leader(&mut w, a);
        assert_eq!(write_to_save(&w).leader, a);
    }

    /// 0x006361AF: a creature found is the leader, in the active party or not.
    #[test]
    fn for_script_set_party_leader_0x00636180_makes_any_creature_the_leader() {
        let mut w = World::default();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let out = w.add(ObjectType::Creature, "out", "", w.module(), Vec3::ZERO);
        for_script_set_party_leader(&mut w, a);
        assert_eq!(leader(&w), a);
        for_script_set_party_leader(&mut w, out);
        assert_eq!(leader(&w), out);
    }

    /// `JZ` at 0x00636199: an id naming no creature changes nothing, leader, order and talk gender alike.
    #[test]
    fn for_script_set_party_leader_0x00636180_a_non_creature_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        let order = members(&w);
        let talk = w.party_state.talk_female;
        for o in [thing, OBJECT_INVALID, 9999] {
            for_script_set_party_leader(&mut w, o);
            assert_eq!(leader(&w), hero, "{o}");
            assert_eq!(members(&w), order, "{o}");
            assert_eq!(w.party_state.talk_female, talk, "{o}");
        }
        assert_eq!(order, [hero, a]);
    }

    /// 0x006361B7, 0x006361D5: the talk table follows the new leader's gender, female for GENDER_FEMALE, else male, in
    /// the active party or not.
    #[test]
    fn for_script_set_party_leader_0x00636180_orders_the_talk_table_by_gender() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let woman = tagged_follower(&mut w, "w", ACTIVE);
        w.get_mut(woman).unwrap().state.insert("gender", GENDER_FEMALE);
        let man = w.add(ObjectType::Creature, "m", "", w.module(), Vec3::ZERO);
        w.get_mut(man).unwrap().state.insert("gender", 1);
        let unset = w.add(ObjectType::Creature, "u", "", w.module(), Vec3::ZERO);
        for_script_set_party_leader(&mut w, woman);
        assert_eq!(w.party_state.talk_female, Some(true));
        for_script_set_party_leader(&mut w, man);
        assert_eq!(w.party_state.talk_female, Some(false));
        for_script_set_party_leader(&mut w, woman);
        for_script_set_party_leader(&mut w, unset);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// 0x0063621F, 0x0063622D: a member not first is taken out and put at index 0, the others keeping their order.
    #[test]
    fn for_script_set_party_leader_0x00636180_moves_a_member_to_the_front() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        let c = tagged_follower(&mut w, "c", ACTIVE);
        for_script_set_party_leader(&mut w, b);
        assert_eq!(members(&w), [b, hero, a, c]);
        for_script_set_party_leader(&mut w, c);
        assert_eq!(members(&w), [c, b, hero, a]);
    }

    /// `JZ` at 0x00636216: the leader already first leaves the order.
    #[test]
    fn for_script_set_party_leader_0x00636180_a_first_member_keeps_the_order() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        for_script_set_party_leader(&mut w, hero);
        assert_eq!(members(&w), [hero, a]);
        for_script_set_party_leader(&mut w, a);
        for_script_set_party_leader(&mut w, a);
        assert_eq!(members(&w), [a, hero]);
    }

    /// `VectorContains`, `JZ` at 0x006361EE: a creature outside the active party, in the pool or not, is not added to it.
    #[test]
    fn for_script_set_party_leader_0x00636180_a_non_member_is_not_added() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let pooled = tagged_follower(&mut w, "p", AVAILABLE);
        let out = w.add(ObjectType::Creature, "out", "", w.module(), Vec3::ZERO);
        for o in [pooled, out] {
            for_script_set_party_leader(&mut w, o);
            assert_eq!(members(&w), [hero, a], "{o}");
            assert_eq!(leader(&w), o);
        }
    }

    /// The reorder is made once, at the call: a later leave and join act on the stored list, and the displaced creature
    /// keeps the slot after the leader.
    #[test]
    fn for_script_set_party_leader_0x00636180_the_order_is_stored_once() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        for_script_set_party_leader(&mut w, b);
        assert_eq!(members(&w), [b, hero, a]);
        let c = tagged_follower(&mut w, "c", ACTIVE);
        assert_eq!(members(&w), [b, hero, a, c]);
        set_follower_state(&mut w, b, AVAILABLE);
        assert_eq!(members(&w), [hero, a, c]);
        assert_eq!(leader(&w), b, "the leader is not changed by its leaving");
    }

    /// Who the player controls is not the function's: the selection stays.
    #[test]
    fn for_script_set_party_leader_0x00636180_leaves_the_selection() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        assert_eq!(controlled(&w), hero);
        for_script_set_party_leader(&mut w, a);
        assert_eq!(controlled(&w), hero);
        assert_eq!(leader(&w), a);
    }

    /// The script command SetPartyLeader (0x00661320) calls it (0x0066135A): the same leader, order and talk gender.
    #[test]
    fn for_script_set_party_leader_0x00636180_through_the_script_command() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        w.get_mut(a).unwrap().state.insert("gender", GENDER_FEMALE);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(a)]);
        assert_eq!(leader(&w), a);
        assert_eq!(members(&w), [a, hero]);
        assert_eq!(w.party_state.talk_female, Some(true));
    }

    /// `CCParty::Load` calls it with the saved leader (0x00637EDD): the leader, its place at the head of the active list and
    /// the talk gender are the function's, the gender set for a male leader too.
    #[test]
    fn for_script_set_party_leader_0x00636180_through_a_loads_restore() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        w.get_mut(a).unwrap().state.insert("gender", GENDER_FEMALE);
        restore_selected(&mut w, OBJECT_INVALID, a);
        assert_eq!(leader(&w), a);
        assert_eq!(members(&w), [a, hero]);
        assert_eq!(w.party_state.talk_female, Some(true));
        assert_eq!(controlled(&w), hero);
        restore_selected(&mut w, OBJECT_INVALID, hero);
        assert_eq!(leader(&w), hero);
        assert_eq!(members(&w), [hero, a]);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// `JZ` at 0x00636199, from the load's call (0x00637EDD): a saved leader naming no creature leaves the leader, the order
    /// and the talk gender as they were.
    #[test]
    fn for_script_set_party_leader_0x00636180_a_load_of_no_creature_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        for_script_set_party_leader(&mut w, a);
        let talk = w.party_state.talk_female;
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID] {
            restore_selected(&mut w, OBJECT_INVALID, o);
            assert_eq!(w.party_state.leader, a, "{o}");
            assert_eq!(members(&w), [a, hero], "{o}");
            assert_eq!(w.party_state.talk_female, talk, "{o}");
        }
    }

    /// 0x0063463A: the saved selection (0x3F8E) is the controlled creature, whoever the hero and the leader are.
    #[test]
    fn write_to_save_0x006343a0_the_selection_is_the_controlled_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        w.party_state.selection.put(&[a]);
        let written = write_to_save(&w);
        assert_eq!(written.selected, a);
        assert_eq!(written.leader, hero);
    }

    /// 0x005D5CAE: with no creature controlled the saved selection is -1, not the hero.
    #[test]
    fn write_to_save_0x006343a0_no_controlled_creature_saves_the_invalid_id() {
        let mut w = World::default();
        w.party_state.selection.put(&[]);
        let written = write_to_save(&w);
        assert_eq!(written.selected, OBJECT_INVALID);
        assert_ne!(written.selected, w.hero());
    }

    /// The loop at 0x00634700: the seen lines (0x4077) are written in the vector's order, the order spoken, not sorted.
    #[test]
    fn write_to_save_0x006343a0_the_seen_lines_keep_the_order_spoken() {
        let mut w = World::default();
        w.lines_spoken = vec![30, 10, 20];
        assert_eq!(write_to_save(&w).seen_lines, [30, 10, 20]);
    }

    /// 0x0063473A to 0x00634885: the party's settings are written as they stand.
    #[test]
    fn write_to_save_0x006343a0_the_settings_are_written_as_they_stand() {
        let mut w = World::default();
        w.party_state.auto_level_default = true;
        w.party_state.quickbar_locked = true;
        w.party_state.hold = true;
        w.party_state.run = true;
        w.party_state.quickbar_expand = 40.0;
        w.interface.party_picker = 1;
        w.party_state.backpack_sort = 2;
        let p = write_to_save(&w);
        assert!(p.auto_level_default && p.quickbar_locked && p.hold_positions && p.run);
        assert_eq!(p.quickbar_expand, 40.0);
        assert_eq!(p.picker_gui_status, 1);
        assert_eq!(p.backpack_sort, 2);
        // Each is its own field: one cleared leaves the others.
        w.party_state.hold = false;
        w.party_state.quickbar_locked = false;
        let p = write_to_save(&w);
        assert!(p.auto_level_default && !p.quickbar_locked && !p.hold_positions && p.run);
    }

    /// The loop at 0x00634906: each approval record with its follower's id, approval and description, in the list's order.
    #[test]
    fn write_to_save_0x006343a0_approval_records_keep_id_value_and_description() {
        let mut w = World::default();
        let a = tagged_follower(&mut w, "a", AVAILABLE);
        let b = tagged_follower(&mut w, "b", AVAILABLE);
        // The record of `b` was made first.
        for (f, approval, desc) in [(b, -12, 371), (a, 55, 372)] {
            crate::game::party::approval::for_script_set_follower_approval_enabled(&mut w, f, true);
            crate::game::party::approval::modify_follower_approval(&mut w, f, approval);
            crate::game::party::approval::for_script_set_follower_approval_description(&mut w, f, desc);
        }
        let record = |follower, approval, d| crate::game::party::approval::ApprovalRecord {
            follower,
            approval,
            description: Some(d),
        };
        assert_eq!(write_to_save(&w).approval, [record(b, -12, 371), record(a, 55, 372)]);
    }

    /// The loop at 0x00634A86: the stored items in the map's key order, each with its item, owner, slot and weapon set.
    #[test]
    fn write_to_save_0x006343a0_stored_items_are_written_in_item_order() {
        let mut w = World::default();
        let hero = w.hero();
        for (item, slot, weapon_set) in [(30, 3, 0), (10, 1, 1), (20, 2, 0)] {
            let stored = crate::game::party::stored_items::StoredItem {
                owner: hero,
                slot,
                weapon_set,
            };
            w.party_state.stored_items.insert(item, stored);
        }
        let got: Vec<(u32, u32, u32, u32)> = write_to_save(&w)
            .stored_items
            .iter()
            .map(|(item, s)| (*item, s.owner, s.slot, s.weapon_set))
            .collect();
        assert_eq!(got, [(10, hero, 1, 1), (20, hero, 2, 0), (30, hero, 3, 0)]);
    }

    /// 0x00634BAE and 0x00634C70: the new-item list is the backpack's items with the newly-acquired flag (+0x620), in the
    /// backpack's order, then the plot items' with it; an item without the flag is left out.
    #[test]
    fn write_to_save_0x006343a0_new_items_are_the_backpacks_then_the_plot_items() {
        let mut w = World::default();
        let party = w.party();
        let [plot, first, old, second, old_plot] = {
            let mut f = Functions::new(&mut w);
            ["plot", "first", "old", "second", "old_plot"].map(|resref| {
                let item = crate::game::items::saved::SavedItem {
                    resref: resref.into(),
                    stack: 1,
                    ..Default::default()
                };
                crate::game::items::saved::restore_item(&mut f, party, &item, crate::game::items::saved::Holding::Pack)
                    .unwrap()
            })
        };
        for (id, is_plot, new) in [
            (plot, true, true),
            (first, false, true),
            (old, false, false),
            (second, false, true),
            (old_plot, true, false),
        ] {
            let data = w.get_mut(id).unwrap().item.as_mut().unwrap();
            data.plot = is_plot;
            data.newly_acquired = new;
        }
        assert_eq!(write_to_save(&w).new_items, [first, second, plot]);
    }

    /// `ForScript_GetFollowerState` (0x00632810): an id with a follower-map entry answers the entry's state as stored
    /// (`MOV EAX,[EAX]` at 0x00632863 after Find 0x008170B0), whichever state it is, the hero's too.
    #[test]
    fn for_script_get_follower_state_0x00632810_answers_the_stored_state() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(follower_state(&w, f), ACTIVE);
        set_follower_state(&mut w, f, AVAILABLE);
        assert_eq!(follower_state(&w, f), AVAILABLE);
        set_follower_state(&mut w, f, SUSPENDED);
        assert_eq!(follower_state(&w, f), SUSPENDED);
        set_follower_state(&mut w, f, ACTIVE);
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(follower_state(&w, hero), UNAVAILABLE);
    }

    /// 0x00632810: an id the map has no entry for answers 0, FOLLOWER_STATE_INVALID (the iterator at end, 0x0063284F, and
    /// EBP's 0 returned at 0x0063286E): a creature never given a state, an id that is no object, OBJECT_INVALID.
    #[test]
    fn for_script_get_follower_state_0x00632810_answers_0_for_an_id_with_no_entry() {
        let mut w = World::default();
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        assert_eq!(follower_state(&w, stranger), 0);
        assert_eq!(follower_state(&w, chest), 0);
        assert_eq!(follower_state(&w, 9999), 0);
        assert_eq!(follower_state(&w, OBJECT_INVALID), 0);
    }

    /// 0x00632810: a map holding the hero's entry alone (count +0x2B4 tested at 0x00632817) answers 0 for every other id;
    /// a follower taken out with INVALID has its entry erased and answers 0 again.
    #[test]
    fn for_script_get_follower_state_0x00632810_answers_0_once_the_entry_is_erased() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, 0);
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(follower_state(&w, hero), ACTIVE);
        let other = w.add(ObjectType::Creature, "other", "", w.module(), Vec3::ZERO);
        assert_eq!(follower_state(&w, other), 0);
    }

    /// The hero's entry is the one its making gives it (SetFollowerState(hero, 1) from `RestoreState` 0x006A8AC0): a
    /// hero never given another state answers ACTIVE, and a state set later replaces it.
    #[test]
    fn for_script_get_follower_state_0x00632810_the_heros_entry_is_active_from_its_making() {
        let (mut w, hero, _) = hero_and_follower();
        assert_eq!(follower_state(&w, hero), ACTIVE);
        set_follower_state(&mut w, hero, AVAILABLE);
        assert_eq!(follower_state(&w, hero), AVAILABLE);
    }

    /// 0x00632810 only reads the map: asking twice answers the same, and the party and the pool are as they were.
    #[test]
    fn for_script_get_follower_state_0x00632810_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        let (party, in_pool_before) = (members(&w), pool(&w));
        for _ in 0..2 {
            assert_eq!(follower_state(&w, f), AVAILABLE);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(AVAILABLE)]);
        }
        assert_eq!(members(&w), party);
        assert_eq!(pool(&w), in_pool_before);
    }

    /// A world whose active party is `f` alone: the hero made UNAVAILABLE (0x0063B9A0, Remove 0x006377E0 going through as
    /// `f` is a second member), kept in the pool.
    fn sole_follower() -> (World, u32, u32) {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(members(&w), [f]);
        (w, hero, f)
    }

    /// `~CCCreature` (0x006BAFE0) runs `CCParty::Remove(id, 1)` (CALL 0x006BB120): the controlled member destroyed hands
    /// control to the active party's first left (`SetSelection` 0x00637882), and it leaves the active list.
    #[test]
    fn creature_destructor_0x006bafe0_hands_control_to_the_first_member_left() {
        let (mut w, hero, a, b) = hero_a_b();
        set_selection(&mut w, a, false);
        assert_eq!(controlled(&w), a, "fixture: a controlled");
        w.destroy(a);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert_eq!(members(&w), [hero, b]);
        assert!(!w.party_state.membership.active().contains(&a));
    }

    /// 0x006BB114 pushes force 1, which skips `Remove`'s refusal of the active party's sole member (0x006377FE): the sole
    /// member destroyed leaves the list and the selection empty (`SetSelection(-1)`, 0x0063787E), and the controlled id
    /// stays its own (`CCPlayer::SetControlled` 0x0069D554 ignores none).
    #[test]
    fn creature_destructor_0x006bafe0_removes_the_sole_member_by_force() {
        let (mut w, _, f) = sole_follower();
        w.destroy(f);
        assert!(members(&w).is_empty());
        assert!(w.party_state.selection.ids().is_empty());
        assert_eq!(controlled(&w), f);
    }

    /// `Remove` (0x00637980) takes a selected member that is not the controlled one out of the selection list itself
    /// (not only out of what a read of the selection finds); control stays as it was.
    #[test]
    fn creature_destructor_0x006bafe0_takes_a_selected_member_out_of_the_selection() {
        let (mut w, hero, a, _) = hero_a_b();
        w.party_state.selection.put(&[hero, a]);
        w.destroy(a);
        assert_eq!(w.party_state.selection.ids(), [hero]);
        assert_eq!(controlled(&w), hero);
    }

    /// `Remove` clears the destroyed member's level-up mark (`Notifications::SetLevelUp(id, 0)`, 0x0063783A).
    #[test]
    fn creature_destructor_0x006bafe0_clears_the_members_level_up_mark() {
        let (mut w, _, a, _) = hero_a_b();
        w.interface.level_up_notices.clear();
        w.destroy(a);
        assert_eq!(w.interface.level_up_notices, [(a, false)]);
    }

    /// `RemoveFromPartyPool(id, 1)` (CALL 0x006BB131) on a pool member outside the active party: it leaves the pool's order
    /// and its party data goes (`UnregisterAttributes` 0x00719B70); the active party is not touched and no level-up mark
    /// is cleared (`Remove` finds it in no active list, 0x006377F8).
    #[test]
    fn creature_destructor_0x006bafe0_takes_a_pool_member_out_of_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let f = w.add(ObjectType::Creature, "f", "", area, Vec3::ZERO);
        set_follower_state(&mut w, f, AVAILABLE);
        assert!(w.party_state.membership.pool().contains(&f), "fixture: pooled");
        w.party_state.item_abilities.insert(f, Vec::new());
        w.interface.auto_level_up.insert(f, 1);
        w.interface.level_up_notices.clear();
        w.destroy(f);
        assert!(!w.party_state.membership.pool().contains(&f));
        assert!(!w.party_state.item_abilities.contains_key(&f));
        assert!(!w.interface.auto_level_up.contains_key(&f));
        assert_eq!(members(&w), [hero]);
        assert!(w.interface.level_up_notices.is_empty());
    }

    /// With no party object (0x006BB109 / 0x006BB110 skip both calls) the party is not touched: the controlled member
    /// destroyed hands control to nobody, and its level-up mark is left.
    #[test]
    fn creature_destructor_0x006bafe0_leaves_the_party_alone_with_no_party_object() {
        let (mut w, _, a, _) = hero_a_b();
        set_selection(&mut w, a, false);
        let party = w.party();
        w.destroy(party);
        w.interface.level_up_notices.clear();
        w.destroy(a);
        assert_eq!(
            controlled(&w),
            a,
            "no party: nothing is taken out, the controlled id with it"
        );
        assert!(w.interface.level_up_notices.is_empty());
    }

    /// `Remove` gives the leaving member an AI level again (slot 0x154, 0x006378F8), and the destructor's `ClearAILevel`
    /// (0x0064B240, CALL 0x006BB20F) comes after it: the destroyed member holds no level (-1, slot 0x150 at 0x0064B27B) and
    /// is in none of the five level lists.
    #[test]
    fn creature_destructor_0x006bafe0_leaves_a_member_no_ai_level_after_its_removal() {
        let (mut w, _, a, _) = hero_a_b();
        assert!(ai_level(&w, a) >= 0, "fixture: levelled");
        let gone = w.destroy(a).unwrap();
        assert_eq!(gone.state.get("ai_level"), Some(&-1));
        assert!((0..=4).all(|level| !w.slice.list(level).contains(&a)));
    }

    /// `CCParty::Remove` 0x006377E0 on a creature not in the active list does nothing and answers true (`006377f8 JZ
    /// 0x0063799f`, EAX = 1): SetFollowerState's AVAILABLE then puts it in the pool, with no level-up mark cleared and
    /// the party and the selection as they were.
    #[test]
    fn remove_0x006377e0_a_non_member_goes_through_untouched() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.interface.level_up_notices.clear();
        set_follower_state(&mut w, f, AVAILABLE);
        assert!(in_pool(&w, f));
        assert_eq!(follower_state(&w, f), AVAILABLE);
        assert_eq!(members(&w), [hero]);
        assert_eq!(selection(&w), [hero]);
        assert!(w.interface.level_up_notices.is_empty());
    }

    /// 0x00637805-0x0063781D: unforced, the active party's sole member is refused (`CMP EAX,0x1 / JA`, else `XOR EAX,EAX`)
    /// before anything is touched: it stays the only member with its state, selected, filed as a member, its level-up
    /// mark left.
    #[test]
    fn remove_0x006377e0_refuses_the_sole_member_before_touching_anything() {
        let (mut w, _, f) = sole_follower();
        assert_eq!(selection(&w), [f]);
        w.interface.level_up_notices.clear();
        set_follower_state(&mut w, f, AVAILABLE);
        assert_eq!(members(&w), [f]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(selection(&w), [f]);
        assert_eq!(
            w.get(f).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        assert!(w.interface.level_up_notices.is_empty());
    }

    /// `VectorRemoveValue` (0x00637828) takes the one id out of the active list; the others keep their order.
    #[test]
    fn remove_0x006377e0_takes_the_member_out_and_keeps_the_rest_in_order() {
        let (mut w, hero, a, b) = hero_a_b();
        set_follower_state(&mut w, a, UNAVAILABLE);
        assert!(!in_party(&w, a));
        assert_eq!(members(&w), [hero, b]);
    }

    /// `Notifications::SetLevelUp(id, 0)` (0x0063783A): the removed member's level-up mark is cleared, once.
    #[test]
    fn remove_0x006377e0_clears_the_members_level_up_mark() {
        let (mut w, _, f) = hero_and_follower();
        w.interface.level_up_notices.clear();
        set_follower_state(&mut w, f, UNAVAILABLE);
        assert_eq!(w.interface.level_up_notices, [(f, false)]);
    }

    /// 0x00637853-0x00637882: the controlled creature removed, `SetSelection` is given the active list's first after the
    /// removal (`VectorAt(0)`), which takes control at level 4.
    #[test]
    fn remove_0x006377e0_the_controlled_one_leaving_selects_the_first_member() {
        let (mut w, hero, a, _) = hero_a_b();
        set_selection(&mut w, a, false);
        assert_eq!(controlled(&w), a);
        set_follower_state(&mut w, a, AVAILABLE);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(ai_level(&w, hero), AI_CONTROLLED);
    }

    /// The first is the active list's as it stands (+0x234), not the hero nor the leader by right: with `b` moved to the
    /// head (`SetPartyLeader` 0x00636180), the controlled hero leaving gives the selection to `b`.
    #[test]
    fn remove_0x006377e0_the_new_selection_is_the_lists_head() {
        let (mut w, hero, a, b) = hero_a_b();
        set_leader(&mut w, b);
        assert_eq!(members(&w), [b, hero, a]);
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
    }

    /// 0x00637972-0x0063798C: a selected creature that is not the controlled one leaves the selection, control staying
    /// where it was; a selection without it is left whole.
    #[test]
    fn remove_0x006377e0_a_selected_member_leaves_the_selection_control_kept() {
        let (mut w, hero, a, _) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        set_follower_state(&mut w, a, AVAILABLE);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, b],
            true
        ));
        set_follower_state(&mut w, a, AVAILABLE);
        assert_eq!(selection(&w), [hero, b]);
    }

    /// 0x0063790F-0x0063791A: the removed creature's model gets no unavailable levels (`SetUnavailableLevels(0)`) and it is
    /// filed under the class of those that left (+0x240 = 1).
    #[test]
    fn remove_0x006377e0_files_the_creature_as_left_with_no_unavailable_levels() {
        let (mut w, _, f) = hero_and_follower();
        w.get_mut(f).unwrap().unavailable_levels = 3;
        set_follower_state(&mut w, f, SUSPENDED);
        let c = w.get(f).unwrap();
        assert_eq!(c.unavailable_levels, 0);
        assert_eq!(c.lod_class, crate::rendering::model_lod_level::LOD_CLASS_LEFT);
    }

    /// Slot +0x154 on the creature (0x006378FA) is `UpdateAILevel`: out of the active list, a living creature of the
    /// controlled one's area drops from a member's 3 to the area's base of 1 (no band set).
    #[test]
    fn remove_0x006377e0_chooses_the_creatures_ai_level_again() {
        let (mut w, _, a, _) = hero_a_b();
        assert_eq!(ai_level(&w, a), AI_MEMBER);
        set_follower_state(&mut w, a, AVAILABLE);
        assert_eq!(ai_level(&w, a), 1);
    }

    /// `CCParty::Load` 0x00637D50's creature loop: each creature loaded joins under its saved follower state (its
    /// `LoadFromStruct` calls SetFollowerState): ACTIVE puts it in the active party, filed as a member; AVAILABLE in the pool
    /// alone.
    #[test]
    fn ccparty_load_0x00637d50_a_loaded_creature_joins_under_its_saved_state() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let idle = w.add(ObjectType::Creature, "i", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, active, ACTIVE);
        set_follower_state(&mut w, idle, AVAILABLE);
        assert!(in_party(&w, active));
        assert_eq!(
            w.get(active).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        assert!(in_pool(&w, idle));
        assert!(!in_party(&w, idle));
        assert_eq!(members(&w), [hero, active]);
    }

    /// 0x00637EB8-0x00637EDD: the saved leader goes through `SetPartyLeader`: it is the leader and heads the active list, the
    /// others after it in their order; the selection is not touched by it.
    #[test]
    fn ccparty_load_0x00637d50_the_saved_leader_heads_the_active_list() {
        let (mut w, hero, a, b) = hero_a_b();
        restore_selected(&mut w, OBJECT_INVALID, b);
        assert_eq!(leader(&w), b);
        assert_eq!(members(&w), [b, hero, a]);
        assert_eq!(selection(&w), [hero]);
    }

    /// 0x00637EE2-0x00637F0D: the saved selected creature (+0x208, default -1) becomes the selection once the party is
    /// placed (0x00638560); -1 leaves the selection the joins made.
    #[test]
    fn ccparty_load_0x00637d50_the_saved_selection_is_taken_and_none_leaves_the_joins() {
        let (mut w, hero, a, _) = hero_a_b();
        restore_selected(&mut w, OBJECT_INVALID, hero);
        assert_eq!(selection(&w), [hero]);
        restore_selected(&mut w, a, hero);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        assert_eq!(leader(&w), hero);
    }

    /// 0x00638353-0x00638375: a record enables the follower's approval (a new record at 0), adds the saved value to it and
    /// sets its description; a record with no description leaves the follower with none, though it had one.
    #[test]
    fn ccparty_load_0x00637d50_an_approval_record_enables_adds_and_describes() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        crate::game::party::tests_support::restore_rows(&mut w, &[(f as i32, 30, Some(7))]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 30, Some(7))]
        );
        crate::game::party::tests_support::restore_rows(&mut w, &[(f as i32, -10, None)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 20, None)]
        );
    }

    /// `CCParty::IsInParty` (0x00631830) is "the active list +0x234 holds the id": a creature given ACTIVE through
    /// SetFollowerState joins it (`CCParty::Add` 0x00637560), so it is in the party.
    #[test]
    fn is_in_party_0x00631830_an_active_follower_is_in_the_party() {
        let (w, _, f) = hero_and_follower();
        assert!(in_party(&w, f));
    }

    /// 0x00631830 on LOCKED_ACTIVE: 0x0063B9A0 puts states 1 and 7 alike into the active list, so it is in the party.
    #[test]
    fn is_in_party_0x00631830_a_locked_active_follower_is_in_the_party() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, LOCKED_ACTIVE);
        assert!(in_party(&w, f));
    }

    /// 0x00631830 on a pool member out of the active list (AVAILABLE, UNAVAILABLE, SUSPENDED: `Remove` 0x006377E0 took it
    /// out): not in the party, though in the pool.
    #[test]
    fn is_in_party_0x00631830_a_pool_member_out_of_the_active_list_is_not_in_the_party() {
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            let (mut w, _, f) = hero_and_follower();
            set_follower_state(&mut w, f, state);
            assert!(in_pool(&w, f), "state {state}");
            assert!(!in_party(&w, f), "state {state}");
        }
    }

    /// 0x00631830 on a non-party follower (party +0x260) given ACTIVE: `CCParty::Add` refuses it the active list
    /// (0x006375AB), so it is not in the party.
    #[test]
    fn is_in_party_0x00631830_a_non_party_follower_given_active_is_not_in_the_party() {
        let mut w = World::default();
        let hero = w.hero();
        let dog = w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        set_follower_state(&mut w, dog, ACTIVE);
        assert!(!in_party(&w, dog));
    }

    /// 0x00631830 on the hero: in the active list from its making, out of it once made UNAVAILABLE, back with ACTIVE.
    #[test]
    fn is_in_party_0x00631830_the_hero_is_in_the_party_until_made_unavailable() {
        let (mut w, hero, _) = hero_and_follower();
        assert!(in_party(&w, hero));
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert!(!in_party(&w, hero));
        set_follower_state(&mut w, hero, ACTIVE);
        assert!(in_party(&w, hero));
    }

    /// `CCCreature::GetParty` (0x006A2CC0): with a party, the client's party object (+0xD0, then its +0x58, 0x006A2CCF).
    #[test]
    fn get_party_0x006a2cc0_answers_the_party_object() {
        let (w, _, _) = hero_and_follower();
        assert_eq!(get_party(&w), Some(w.party()));
    }

    /// 0x006A2CC0 with no party (the null at +0xD0, the JZ at 0x006A2CCD, `XOR EAX, EAX` at 0x006A2CD3): 0, none.
    #[test]
    fn get_party_0x006a2cc0_answers_none_with_no_party() {
        let (mut w, _, _) = hero_and_follower();
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
    }

    /// 0x006A2CC0 reads only +0xD0 and +0x58, never the members: a party whose active list is empty is still the party.
    #[test]
    fn get_party_0x006a2cc0_answers_a_party_without_members() {
        let mut w = World::default();
        w.create_party();
        assert!(members(&w).is_empty());
        assert_eq!(get_party(&w), Some(w.party()));
    }

    /// 0x006A2CC0 only reads (two loads, no store): asked again it answers the same, and the party and its members stay.
    #[test]
    fn get_party_0x006a2cc0_changes_nothing() {
        let (w, hero, f) = hero_and_follower();
        let before = members(&w);
        for _ in 0..2 {
            assert_eq!(get_party(&w), Some(w.party()));
        }
        assert_eq!(members(&w), before);
        assert_eq!(follower_state(&w, hero), ACTIVE);
        assert_eq!(follower_state(&w, f), ACTIVE);
    }

    /// `CCCreature::IsActivePartyMember` (0x006A2CE0): with no party (`GetParty` 0x006A2CC0 answering 0, the JZ at 0x006A2CEA)
    /// false, though the creature is ACTIVE.
    #[test]
    fn is_active_party_member_0x006a2ce0_is_false_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let party = w.party();
        w.destroy(party);
        assert!(!is_active_party_member(&w, hero));
        assert!(!is_active_party_member(&w, f));
    }

    /// 0x006A2CE0 with a party: true where `IsInParty` (0x00631830) answers 1, an ACTIVE or LOCKED_ACTIVE follower and the hero.
    #[test]
    fn is_active_party_member_0x006a2ce0_is_true_for_one_in_the_active_list() {
        let (mut w, hero, f) = hero_and_follower();
        assert!(is_active_party_member(&w, hero));
        assert!(is_active_party_member(&w, f));
        set_follower_state(&mut w, f, LOCKED_ACTIVE);
        assert!(is_active_party_member(&w, f));
    }

    /// 0x006A2CE0 with a party: false where `IsInParty` answers 0 (`CMP EAX, 0x1` at 0x006A2D03): a creature never a follower,
    /// a pool member out of the active list.
    #[test]
    fn is_active_party_member_0x006a2ce0_is_false_for_one_out_of_the_active_list() {
        let (mut w, _, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        assert!(!is_active_party_member(&w, g));
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            set_follower_state(&mut w, f, state);
            assert!(!is_active_party_member(&w, f), "state {state}");
        }
    }

    /// 0x006A2CE0 on a non-party follower given ACTIVE: in the pool only, not in the active list, so false.
    #[test]
    fn is_active_party_member_0x006a2ce0_is_false_for_a_non_party_follower_given_active() {
        let mut w = World::default();
        let hero = w.hero();
        let dog = w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        set_follower_state(&mut w, dog, ACTIVE);
        assert!(!is_active_party_member(&w, dog));
    }

    /// 0x006A2CE0 only reads (`GetParty` 0x006A2CC0, the id's `Get` 0x0053CC40 and `IsInParty` 0x00631830 store nothing): asked
    /// again it answers the same, and the active party and the follower states are as they were.
    #[test]
    fn is_active_party_member_0x006a2ce0_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let before = members(&w);
        for _ in 0..2 {
            assert!(is_active_party_member(&w, hero));
            assert!(is_active_party_member(&w, f));
            assert!(!is_active_party_member(&w, g));
        }
        assert_eq!(members(&w), before);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(follower_state(&w, g), 0);
        assert!(w.get(w.party()).is_some());
    }

    /// 0x00631830 on an id the active list does not hold (a creature never a follower, the invalid id, an id with no
    /// object): false, VectorContains (0x008663A0) comparing values alone.
    #[test]
    fn is_in_party_0x00631830_an_id_not_in_the_active_list_is_not_in_the_party() {
        let (mut w, _, _) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        assert!(!in_party(&w, g));
        assert!(!in_party(&w, OBJECT_INVALID));
        assert!(!in_party(&w, 9999));
    }

    /// `CCParty::IsNonPartyFollower` (0x00631870) is "the list +0x260 holds the id": a creature AddNonPartyFollower
    /// (0x006342E0) put there is one.
    #[test]
    fn is_non_party_follower_0x00631870_an_added_creature_is_one() {
        let mut w = World::default();
        let hero = w.hero();
        let dog = w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO);
        assert!(!is_non_party_follower(&w, dog));
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        assert!(is_non_party_follower(&w, dog));
    }

    /// 0x00631870 on creatures never added to +0x260, the active party's members among them: not one.
    #[test]
    fn is_non_party_follower_0x00631870_a_party_member_is_not_one() {
        let (w, hero, f) = hero_and_follower();
        assert!(!is_non_party_follower(&w, hero));
        assert!(!is_non_party_follower(&w, f));
    }

    /// 0x00631870 after RemoveNonPartyFollower (0x00631E00) takes the creature out of +0x260: not one.
    #[test]
    fn is_non_party_follower_0x00631870_a_removed_creature_is_not_one() {
        let mut w = World::default();
        let hero = w.hero();
        let dog = w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dog)]);
        assert!(!is_non_party_follower(&w, dog));
    }

    /// RemoveNonPartyFollower (0x00631E00) takes the one id out of +0x260 (VectorRemoveValue 0x004E9640, CALL at 0x00631E3B);
    /// the others stay, in their order.
    #[test]
    fn remove_non_party_follower_0x00631e00_keeps_the_others_in_order() {
        let (mut w, hero, dogs) = non_party_followers(3);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[1])]);
        assert_eq!(w.party_state.membership.non_party(), [dogs[0], dogs[2]]);
        assert!(is_non_party_follower(&w, dogs[0]));
        assert!(!is_non_party_follower(&w, dogs[1]));
        assert!(is_non_party_follower(&w, dogs[2]));
    }

    /// The removed creature's LOD class +0x240 becomes 1 (`MOV [ESI+0x240],1` at 0x00631E80).
    #[test]
    fn remove_non_party_follower_0x00631e00_gives_lod_class_1() {
        let (mut w, hero, dogs) = non_party_followers(1);
        assert_eq!(
            w.get(dogs[0]).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[0])]);
        assert_eq!(
            w.get(dogs[0]).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_LEFT
        );
    }

    /// The removed creature's model has no unavailable levels (`SetUnavailableLevels(0)`, CALL 0x00695220 at 0x00631E79).
    #[test]
    fn remove_non_party_follower_0x00631e00_clears_the_unavailable_levels() {
        let (mut w, hero, dogs) = non_party_followers(1);
        w.get_mut(dogs[0]).unwrap().unavailable_levels =
            crate::rendering::model_lod_level::forced_unavailable_levels(2);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[0])]);
        assert_eq!(w.get(dogs[0]).unwrap().unavailable_levels, 0);
    }

    /// The removed creature's AI level is chosen again (`UpdateAILevel`, slot +0x154 at 0x00631E60): a level that no longer
    /// fits it (it went into combat with no update since) is replaced by the one chosen now.
    #[test]
    fn remove_non_party_follower_0x00631e00_chooses_the_ai_level_again() {
        let (mut w, hero, dogs) = non_party_followers(1);
        let dog = dogs[0];
        w.get_mut(dog)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let held = ai_level(&w, dog);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dog)]);
        let chosen = chosen_ai_level(&w, dog);
        assert_ne!(held, chosen, "the test's level must be stale");
        assert_eq!(ai_level(&w, dog), chosen);
    }

    /// The removed creature is not made inactive: nothing in 0x00631E56..0x00631E8A touches its active state.
    #[test]
    fn remove_non_party_follower_0x00631e00_leaves_the_creature_active() {
        let (mut w, hero, dogs) = non_party_followers(1);
        assert!(w.get(dogs[0]).unwrap().is_active());
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[0])]);
        assert!(w.get(dogs[0]).unwrap().is_active());
    }

    /// A creature not in +0x260 (never added, or removed already) is left as it was (`TEST AL,AL / JNZ` at 0x00631E19, else
    /// return 0): its class, levels and AI level stay, and the list is unchanged.
    #[test]
    fn remove_non_party_follower_0x00631e00_leaves_a_creature_not_in_the_list() {
        let (mut w, hero, dogs) = non_party_followers(1);
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        let removed = dogs[0];
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(removed)]);
        let other = w.add(ObjectType::Creature, "other", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(other)]), [I(1)]);
        for o in [stranger, removed] {
            {
                let c = w.get_mut(o).unwrap();
                c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
                c.unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
                c.creature
                    .combat
                    .set_state(crate::game::combat::combat_data::CombatState::InCombat);
            }
            let held = ai_level(&w, o);
            call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]);
            let c = w.get(o).unwrap();
            assert_eq!(c.lod_class, crate::rendering::model_lod_level::LOD_CLASS_PARTY);
            assert_eq!(
                c.unavailable_levels,
                crate::rendering::model_lod_level::forced_unavailable_levels(2)
            );
            assert_eq!(ai_level(&w, o), held, "no UpdateAILevel");
            assert_eq!(w.party_state.membership.non_party(), [other]);
        }
    }

    /// The script command pushes nothing: its handler drops the answer (CALL 0x00631E00 at 0x0066141A, `XOR EAX,EAX` at
    /// 0x0066141F), for a creature in the list and one not.
    #[test]
    fn remove_non_party_follower_0x00631e00_pushes_no_value() {
        let (mut w, hero, dogs) = non_party_followers(1);
        assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[0])]).is_empty());
        assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[0])]).is_empty());
    }

    /// 0x00631870 reads the list, not the follower state: a non-party follower given ACTIVE stays in +0x260 (`CCParty::Add`
    /// 0x00637560 refuses it the active list), so it is still one and not in the party.
    #[test]
    fn is_non_party_follower_0x00631870_a_non_party_follower_given_active_is_still_one() {
        let mut w = World::default();
        let hero = w.hero();
        let dog = w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        set_follower_state(&mut w, dog, ACTIVE);
        assert!(is_non_party_follower(&w, dog));
        assert!(!in_party(&w, dog));
    }

    /// 0x00631870 on the invalid id and an id with no object: false, VectorContains (0x008663A0) comparing values alone.
    #[test]
    fn is_non_party_follower_0x00631870_an_id_with_no_object_is_not_one() {
        let w = World::default();
        assert!(!is_non_party_follower(&w, OBJECT_INVALID));
        assert!(!is_non_party_follower(&w, 9999));
    }

    /// 0x0063B9A0 state 0: `Remove` (0x0063B9BB) goes through for a member that is not the sole one, then
    /// `RemoveFromPartyPool` (0x0063B9C9): out of the active party and the pool, its state gone.
    #[test]
    fn set_follower_state_0x0063b9a0_invalid_takes_a_member_out_of_party_and_pool() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, 0);
        assert_eq!(members(&w), [hero]);
        assert!(!in_party(&w, f));
        assert!(!in_pool(&w, f));
        assert_eq!(pool(&w), [hero]);
        assert_eq!(follower_state(&w, f), 0);
    }

    /// 0x0063B9A0 state 0 on a pool member outside the active party: `Remove` answers true for one not in the active list
    /// (0x006377F6), so `RemoveFromPartyPool` (0x0063B9C9) runs and it leaves the pool.
    #[test]
    fn set_follower_state_0x0063b9a0_invalid_takes_a_parked_follower_out_of_the_pool() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, UNAVAILABLE);
        assert_eq!(pool(&w), [hero, f]);
        set_follower_state(&mut w, f, 0);
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(members(&w), [hero]);
    }

    /// 0x0063B9A0 state 0 on the hero: `RemoveFromPartyPool` refuses a CharType 1 creature (0x0063B90E), so the hero stays
    /// in the pool.
    #[test]
    fn set_follower_state_0x0063b9a0_invalid_never_takes_the_hero_out_of_the_pool() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, hero, 0);
        assert!(in_pool(&w, hero));
        assert_eq!(pool(&w), [hero, f]);
    }

    /// Tactics unlike a new object's, as a save would give them: three rows of their own, off, a preset chosen and
    /// edited, AI off.
    fn used_tactics() -> crate::ai::tactics::saved::TacticsRecord {
        use crate::ai::tactics::saved::{TacticRowRecord, TacticsRecord};
        let row = |command| TacticRowRecord {
            command,
            command_param: command * 10,
            ..TacticRowRecord::default()
        };
        let rows = vec![row(5), row(6), row(7)];
        TacticsRecord {
            party_ai: false,
            edited: true,
            preset_kind: 2,
            preset_index: 1,
            rows: rows.clone(),
            preset_ids: vec![10, 20],
            custom_slots: vec![rows; 3],
        }
    }

    /// A creature's tactics as a save would write them, none where it has none.
    fn tactics_of(w: &World, o: u32) -> Option<crate::ai::tactics::saved::TacticsRecord> {
        crate::ai::tactics::party_tactics::PartyTactics::of(w, o).map(|t| t.record())
    }

    fn give_used_tactics(w: &mut World, o: u32) {
        crate::ai::tactics::party_tactics::PartyTactics::restore(w, o, &used_tactics());
    }

    /// `CCCreature::DestroyTactics` (0x006A3710, from `RemoveFromPartyPool` 0x0063B8B0): the creature's tactics object is
    /// deleted and its attribute (+0xC00) set to null (0x006A3741): a creature out of the pool has no tactics, and
    /// GetNumTactics answers 0.
    #[test]
    fn destroy_tactics_0x006a3710_a_creature_out_of_the_pool_has_no_tactics() {
        let (mut w, _, f) = hero_and_follower();
        give_used_tactics(&mut w, f);
        set_follower_state(&mut w, f, 0);
        assert_eq!(tactics_of(&w, f), None);
        assert_eq!(call(&mut w, f, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
    }

    /// 0x006A3736: the object is deleted, not kept: a creature that rejoins the pool gets a new object, as built at
    /// 0x007B1120, the same as a creature that never had one, and none of the rows or settings it had before.
    #[test]
    fn destroy_tactics_0x006a3710_a_rejoining_creature_gets_new_tactics() {
        let (mut w, _, f) = hero_and_follower();
        give_used_tactics(&mut w, f);
        set_follower_state(&mut w, f, 0);
        set_follower_state(&mut w, f, ACTIVE);
        let newcomer = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, newcomer, ACTIVE);
        assert_eq!(
            tactics_of(&w, f),
            Some(crate::ai::tactics::party_tactics::PartyTactics::new(f).record())
        );
        assert_eq!(tactics_of(&w, f), tactics_of(&w, newcomer));
    }

    /// The JZ at 0x006A3720: a creature with no tactics object is left as it was. One outside the pool has none, and a
    /// removal from it changes nothing: still no tactics, and a later join gives it new ones.
    #[test]
    fn destroy_tactics_0x006a3710_a_creature_without_tactics_is_left_alone() {
        let (mut w, _, _) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, g, 0);
        assert_eq!(tactics_of(&w, g), None);
        set_follower_state(&mut w, g, ACTIVE);
        assert_eq!(
            tactics_of(&w, g),
            Some(crate::ai::tactics::party_tactics::PartyTactics::new(g).record())
        );
    }

    /// DestroyTactics is reached only through `RemoveFromPartyPool` (0x0063B8B0): the sole member, whose `Remove` is refused
    /// (JZ at 0x0063B9C2), keeps its tactics as they were; so does a member parked (AVAILABLE) in the pool.
    #[test]
    fn destroy_tactics_0x006a3710_a_creature_kept_in_the_pool_keeps_its_tactics() {
        let (mut w, _, f) = sole_follower();
        give_used_tactics(&mut w, f);
        let before = tactics_of(&w, f);
        set_follower_state(&mut w, f, 0);
        assert_eq!(tactics_of(&w, f), before);

        let (mut w, _, f) = hero_and_follower();
        give_used_tactics(&mut w, f);
        let before = tactics_of(&w, f);
        set_follower_state(&mut w, f, AVAILABLE);
        assert_eq!(tactics_of(&w, f), before);
    }

    /// 0x0063B9A0 state 0 on the active party's sole member: `Remove` refuses it (0x00637814), the JZ at 0x0063B9C2 skips
    /// `RemoveFromPartyPool`, and it stays in the party and the pool, ACTIVE.
    #[test]
    fn set_follower_state_0x0063b9a0_invalid_leaves_the_sole_member_as_it_was() {
        let (mut w, hero, f) = sole_follower();
        set_follower_state(&mut w, f, 0);
        assert_eq!(members(&w), [f]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(pool(&w), [hero, f]);
    }

    /// 0x0063B9A0 state 0 on a creature outside the pool: `RemoveFromPartyPool` (0x0063B8B0) refuses it; nothing changes.
    #[test]
    fn set_follower_state_0x0063b9a0_invalid_on_a_creature_outside_the_pool_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, g, 0);
        assert!(!in_pool(&w, g));
        assert_eq!(follower_state(&w, g), 0);
        assert_eq!(members(&w), [hero, f]);
        assert_eq!(pool(&w), [hero, f]);
    }

    /// 0x0063B9A0 state 1 on a pooled follower out of the active party: `AddToPool` (0x0063B9D9) gives it state 1, `Add`
    /// (0x0063B9E1) puts it in the active party, which gives it the party's group (SetGroupId with party+0x1E4).
    #[test]
    fn set_follower_state_0x0063b9a0_active_brings_a_pooled_follower_into_the_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        assert_eq!(members(&w), [hero]);
        w.get_mut(f).unwrap().state.insert("group", 3);
        set_follower_state(&mut w, f, ACTIVE);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(members(&w), [hero, f]);
        assert_eq!(pool(&w), [hero, f]);
        assert_eq!(crate::game::combat::perception::group(&w, f), PARTY_GROUP);
    }

    /// 0x0063B9A0 state 7 shares state 1's case (the jump table's entries 1 and 7 both reach 0x0063B9D3): into the pool with
    /// state 7 and into the active party.
    #[test]
    fn set_follower_state_0x0063b9a0_locked_active_joins_pool_and_party_like_active() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, LOCKED_ACTIVE);
        assert_eq!(follower_state(&w, f), LOCKED_ACTIVE);
        assert!(in_pool(&w, f));
        assert!(in_party(&w, f));
        assert_eq!(members(&w), [hero, f]);
        assert_eq!(crate::game::combat::perception::group(&w, f), PARTY_GROUP);
    }

    /// 0x0063B9A0 state 1 on a creature new to the pool: `AddToPool` (0x0063A020) puts it in the pool and makes its party
    /// data (`EnsurePartyData`, 0x0063A11C), then `Add` puts it in the active party.
    #[test]
    fn set_follower_state_0x0063b9a0_active_on_a_newcomer_joins_the_pool_then_the_party() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        assert!(!w.interface.quickbars.contains_key(&f));
        set_follower_state(&mut w, f, ACTIVE);
        assert_eq!(pool(&w), [hero, f]);
        assert_eq!(members(&w), [hero, f]);
        assert!(
            w.interface.quickbars.contains_key(&f),
            "the pool's join makes the party data"
        );
    }

    /// 0x0063B9A0 states 1 and 7 on a member already: `AddToPool` sets the state, and `Add` (0x00637560) refuses one in the
    /// active list already (0x00637590), so it is in the party once, in its place.
    #[test]
    fn set_follower_state_0x0063b9a0_active_on_a_member_is_not_added_twice() {
        let (mut w, hero, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, g, ACTIVE);
        set_follower_state(&mut w, f, ACTIVE);
        assert_eq!(members(&w), [hero, f, g]);
        set_follower_state(&mut w, f, LOCKED_ACTIVE);
        assert_eq!(follower_state(&w, f), LOCKED_ACTIVE);
        assert_eq!(members(&w), [hero, f, g]);
        assert_eq!(pool(&w), [hero, f, g]);
    }

    /// 0x0063B9A0 states 2, 3 and 5 on a member that is not the sole one: `Remove` (0x0063B9F3) takes it out of the active
    /// party, `AddToPool` (0x0063BA00) keeps it in the pool with the state given.
    #[test]
    fn set_follower_state_0x0063b9a0_parking_a_member_keeps_it_in_the_pool() {
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            let (mut w, hero, f) = hero_and_follower();
            set_follower_state(&mut w, f, state);
            assert_eq!(members(&w), [hero], "state {state}");
            assert!(!in_party(&w, f), "state {state}");
            assert_eq!(follower_state(&w, f), state);
            assert_eq!(pool(&w), [hero, f], "state {state}");
        }
    }

    /// 0x0063B9A0 states 2, 3 and 5 on the active party's sole member: `Remove` refuses it, the JZ at 0x0063B9FA skips
    /// `AddToPool`, and it keeps its state and its place.
    #[test]
    fn set_follower_state_0x0063b9a0_parking_the_sole_member_changes_nothing() {
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            let (mut w, hero, f) = sole_follower();
            set_follower_state(&mut w, f, state);
            assert_eq!(members(&w), [f], "state {state}");
            assert_eq!(follower_state(&w, f), ACTIVE, "state {state}");
            assert_eq!(pool(&w), [hero, f], "state {state}");
        }
    }

    /// 0x0063B9A0 states 2, 3 and 5 on a creature out of the active party: `Remove` answers true for one not in the active
    /// list (0x006377F6), so `AddToPool` puts it in the pool with the state, not in the party.
    #[test]
    fn set_follower_state_0x0063b9a0_parking_an_outsider_puts_it_in_the_pool() {
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            let (mut w, hero, f) = hero_and_follower();
            let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
            set_follower_state(&mut w, g, state);
            assert_eq!(follower_state(&w, g), state);
            assert_eq!(pool(&w), [hero, f, g], "state {state}");
            assert_eq!(members(&w), [hero, f], "state {state}");
        }
    }

    /// 0x0063B9A0 states 4 and 6 (the jump table's entries to 0x0063BA06) and any past 7 (JA 0x0063BA06 at 0x0063B9AB): nothing,
    /// for a member and for a creature outside the pool alike.
    #[test]
    fn set_follower_state_0x0063b9a0_states_4_6_and_past_7_do_nothing() {
        for state in [4, 6, 8, 100] {
            let (mut w, hero, f) = hero_and_follower();
            let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
            set_follower_state(&mut w, f, state);
            set_follower_state(&mut w, g, state);
            assert_eq!(follower_state(&w, f), ACTIVE, "state {state}");
            assert_eq!(follower_state(&w, g), 0, "state {state}");
            assert_eq!(members(&w), [hero, f], "state {state}");
            assert_eq!(pool(&w), [hero, f], "state {state}");
        }
    }

    #[test]
    fn added_to_the_party_and_removed() {
        let mut w = World::default();
        let hero = w.hero();
        let alistair = w.add(
            ObjectType::Creature,
            "gen00fl_alistair",
            "gen00fl_alistair",
            OBJECT_INVALID,
            Vec3::ZERO,
        );
        // AddToParty, its second object unused; then RemoveFromParty: out of the party and the
        // pool, its state INVALID (0); the hero is left be.
        call(&mut w, hero, ADD_TO_PARTY, &[O(alistair), O(hero)]);
        assert_eq!(members(&w), [hero, alistair]);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(alistair)]);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(pool(&w), [hero]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(alistair)]), [I(0)]);
    }

    /// `SetPartyLeader` (0x00636180, command 625): the leader found is taken out of the active list and put at index 0 once
    /// (0x00636214), so the one it displaced stays at index 1: A then B leaves B, A, the rest, and a later join goes to the end.
    #[test]
    fn set_party_leader_0x00636180_reorders_the_stored_active_list_once() {
        use crate::game::party::membership::members;
        use crate::game::party::membership::set_follower_state;
        use crate::scripting::commands::names::SET_PARTY_LEADER;
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        set_follower_state(&mut w, hero, 1);
        let m: Vec<u32> = (0..3)
            .map(|i| {
                let c = creature(&mut w, area, 0, Vec3::new(i as f32, 0.0, 0.0));
                set_follower_state(&mut w, c, 1);
                c
            })
            .collect();
        assert_eq!(members(&w), [hero, m[0], m[1], m[2]]);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(m[0])]);
        assert_eq!(members(&w), [m[0], hero, m[1], m[2]]);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(m[2])]);
        assert_eq!(members(&w), [m[2], m[0], hero, m[1]]);
        // Already first: the list is left alone.
        call(&mut w, hero, SET_PARTY_LEADER, &[O(m[2])]);
        assert_eq!(members(&w), [m[2], m[0], hero, m[1]]);
        let late = creature(&mut w, area, 0, Vec3::new(9.0, 0.0, 0.0));
        set_follower_state(&mut w, late, 1);
        assert_eq!(members(&w), [m[2], m[0], hero, m[1], late]);
    }
}

/// `CCParty::AddToPool` (0x0063A020): what joining the pool does to the creature and to the party.
#[cfg(test)]
mod add_to_pool_tests {
    use crate::game::party::membership::set_follower_state;
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// A creature tagged gen00fl_dog gives the party's dog name its own name (0x0063A172); another creature does not.
    #[test]
    fn add_to_pool_0x0063a020_copies_the_dogs_name() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Creature, "gen00fl_alistair", "x", area, Vec3::ZERO);
        w.get_mut(other).unwrap().strings.insert("name", "Alistair".to_string());
        set_follower_state(&mut w, other, 2);
        assert_eq!(w.party_state.names.dog, "");
        let dog = w.add(ObjectType::Creature, "gen00fl_dog", "x", area, Vec3::ZERO);
        w.get_mut(dog).unwrap().strings.insert("name", "Barkspawn".to_string());
        set_follower_state(&mut w, dog, 2);
        assert_eq!(w.party_state.names.dog, "Barkspawn");
    }

    /// A creature in the pool given another state only takes the state (the follower map's Find and store,
    /// 0x0063A194-0x0063A1A8): its place in the pool, its tactics and its follower entry stay as they were.
    #[test]
    fn add_to_pool_0x0063a020_a_pool_member_only_takes_the_state() {
        let (mut w, area) = world();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        set_follower_state(&mut w, a, super::AVAILABLE);
        set_follower_state(&mut w, b, super::AVAILABLE);
        crate::ai::tactics::party_tactics::PartyTactics::of_mut(&mut w, a)
            .unwrap()
            .set_row_count(9);
        crate::game::party::follower_info::for_script_set_follower_sub_state(&mut w, a, 3);
        set_follower_state(&mut w, a, super::UNAVAILABLE);
        assert_eq!(super::follower_state(&w, a), super::UNAVAILABLE);
        assert_eq!(super::pool(&w), [hero, a, b]);
        assert_eq!(
            crate::ai::tactics::party_tactics::PartyTactics::of(&w, a)
                .unwrap()
                .rows()
                .len(),
            9
        );
        assert_eq!(
            crate::game::party::follower_info::record(&w, a).map(|r| r.sub_state),
            Some(3)
        );
    }

    /// A creature new to the pool is appended after those in it (push_back on +0x244 at 0x0063A08B) with the state given.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomer_is_appended_with_its_state() {
        let (mut w, area) = world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        set_follower_state(&mut w, b, super::UNAVAILABLE);
        set_follower_state(&mut w, a, super::AVAILABLE);
        assert_eq!(w.party_state.membership.pool().last(), Some(&a));
        let at = |o: u32| w.party_state.membership.pool().iter().position(|&p| p == o);
        assert!(at(b) < at(a), "joined in that order");
        assert_eq!(super::follower_state(&w, a), super::AVAILABLE);
        assert_eq!(super::follower_state(&w, b), super::UNAVAILABLE);
    }

    /// A newcomer's follower-map entry starts with sub-state 0, locked 0 and follow-the-leader 1 (the record built at
    /// 0x0063A0CC-0x0063A0DE and inserted by FUN_00636350 at 0x0063A0F9), whatever the entry it had before held.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomers_entry_starts_unlocked_following_with_no_sub_state() {
        let (mut w, area) = world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        set_follower_state(&mut w, a, super::AVAILABLE);
        crate::game::party::follower_info::for_script_set_follower_sub_state(&mut w, a, 3);
        crate::game::party::follower_info::for_script_set_follower_locked(&mut w, a, true);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, a, false);
        set_follower_state(&mut w, a, 0);
        set_follower_state(&mut w, a, super::AVAILABLE);
        assert_eq!(
            crate::game::party::follower_info::record(&w, a).copied(),
            Some(crate::game::party::follower_info::FollowerInfo::new(
                crate::game::party::follower_info::FollowerState::Available
            ))
        );
    }

    /// A newcomer has party tactics after the join (EnsurePartyTactics 0x006A9030 at 0x0063A100): a new PartyTactics'
    /// (0x007B1120), its first rows and none set.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomer_has_new_party_tactics() {
        let (mut w, area) = world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        set_follower_state(&mut w, a, super::AVAILABLE);
        assert_eq!(
            crate::ai::tactics::party_tactics::PartyTactics::of(&w, a),
            Some(&crate::ai::tactics::party_tactics::PartyTactics::new(a))
        );
    }

    /// The party's AutoLevelDefault goes to a newcomer with party data whose auto level-up is not 2 (0x0063A0A4); one
    /// with no party data takes nothing, its data made after (SetAutoLevelUp 0x00719B10 tests +0x1B4; EnsurePartyData at
    /// 0x0063A11C); a 2 stays.
    #[test]
    fn add_to_pool_0x0063a020_the_auto_level_default_reaches_a_creature_with_party_data() {
        let (mut w, area) = world();
        w.party_state.auto_level_default = true;
        let fresh = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let with_data = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let forced = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for o in [with_data, forced] {
            w.interface.quickbars.entry(o).or_default();
        }
        w.interface.auto_level_up.insert(with_data, 0);
        w.interface.auto_level_up.insert(forced, 2);
        for o in [fresh, with_data, forced] {
            set_follower_state(&mut w, o, super::AVAILABLE);
        }
        assert_eq!(w.interface.auto_level_up.get(&fresh).copied().unwrap_or(0), 0);
        assert_eq!(w.interface.auto_level_up.get(&with_data), Some(&1));
        assert_eq!(w.interface.auto_level_up.get(&forced), Some(&2));
    }

    /// A newcomer without party data is given it (EnsurePartyData at 0x0063A11C).
    #[test]
    fn add_to_pool_0x0063a020_a_newcomer_gets_party_data() {
        let (mut w, area) = world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        assert!(!w.interface.quickbars.contains_key(&a));
        set_follower_state(&mut w, a, super::AVAILABLE);
        assert!(w.interface.quickbars.contains_key(&a));
    }

    /// A newcomer's own inventory joins the party's (JoinPartyInventory 0x006A8C10 at 0x0063A10E): its money goes to the
    /// party's purse and it holds none of its own.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomers_money_joins_the_party() {
        let (mut w, area) = world();
        let party = w.party();
        w.set_money(party, 10);
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        w.get_mut(a).unwrap().state.insert(crate::game::items::money::MONEY, 50);
        set_follower_state(&mut w, a, super::AVAILABLE);
        assert_eq!(w.money(party), 60);
        assert_eq!(w.get(a).unwrap().state.get(crate::game::items::money::MONEY), None);
    }

    /// A newcomer is given the hero's item-ability instances (GuiAbilitiesAddIfNotOwner(4, creature) on the hero's stats,
    /// 0x0063A148): the ability and its item are its own after.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomer_gets_the_heros_item_abilities() {
        let (mut w, area) = world();
        let hero = w.hero();
        let potion = w.add(ObjectType::Item, "potion", "potion", area, Vec3::ZERO);
        w.party_state.item_abilities.insert(
            hero,
            vec![crate::game::party::item_abilities::ItemInstance {
                ability: 5,
                tag: "potion".into(),
                item: potion,
            }],
        );
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        set_follower_state(&mut w, a, super::AVAILABLE);
        let held = w.party_state.item_abilities.get(&a).cloned().unwrap_or_default();
        assert!(held.iter().any(|i| i.ability == 5 && i.item == potion), "{held:?}");
    }

    /// A newcomer whose CharType (+0x7D4) is 1 is made the party's hero (0x0063A14D, SetHero at 0x0063A159): its name is
    /// the party's first name. One of another CharType is not.
    #[test]
    fn add_to_pool_0x0063a020_a_char_type_1_newcomer_is_made_the_hero() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        w.get_mut(other).unwrap().strings.insert("name", "Other".to_string());
        w.get_mut(other)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 2);
        set_follower_state(&mut w, other, super::AVAILABLE);
        assert_eq!(w.party_state.names.first, "");
        let star = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        w.get_mut(star).unwrap().strings.insert("name", "Star".to_string());
        w.get_mut(star)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 1);
        set_follower_state(&mut w, star, super::AVAILABLE);
        assert_eq!(w.party_state.names.first, "Star");
    }

    /// A CharType 1 newcomer tagged gen00fl_dog takes the hero's branch alone (the JMP at 0x0063A15E skips the tag test):
    /// the dog's name is not its own name.
    #[test]
    fn add_to_pool_0x0063a020_a_char_type_1_dog_does_not_name_the_dog() {
        let (mut w, area) = world();
        let dog = w.add(ObjectType::Creature, "gen00fl_dog", "x", area, Vec3::ZERO);
        w.get_mut(dog).unwrap().strings.insert("name", "Rex".to_string());
        w.get_mut(dog)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 1);
        set_follower_state(&mut w, dog, super::AVAILABLE);
        assert_eq!(w.party_state.names.first, "Rex");
        assert_eq!(w.party_state.names.dog, "");
    }
}

/// `CCParty::RemoveFromPartyPool` (0x0063B8B0), as SetFollowerState's INVALID (0) reaches it, unforced.
#[cfg(test)]
mod remove_from_party_pool_tests {
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::follower_state;
    use crate::game::party::membership::in_pool;
    use crate::game::party::membership::pool;
    use crate::game::party::membership::set_follower_state;
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A pool member of `area`, AVAILABLE.
    fn pooled(w: &mut World, area: u32, tag: &str) -> u32 {
        let c = w.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        set_follower_state(w, c, AVAILABLE);
        assert!(in_pool(w, c));
        c
    }

    /// A creature not in the pool is refused (VectorContains at 0x0063B8CB, JNZ at 0x0063B8D2): nothing of it changes.
    #[test]
    fn remove_from_party_pool_0x0063b8b0_refuses_a_creature_not_in_the_pool() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        set_follower_state(&mut w, c, 0);
        assert!(!in_pool(&w, c));
        assert!(crate::ai::tactics::party_tactics::PartyTactics::of(&w, c).is_none());
    }

    /// The hero (CharType 1) is refused (0x0063B90E): it stays in the pool, ACTIVE, with its party data.
    #[test]
    fn remove_from_party_pool_0x0063b8b0_refuses_the_hero() {
        let (mut w, area) = world();
        let hero = w.hero();
        let a = pooled(&mut w, area, "a");
        assert!(w.interface.quickbars.contains_key(&hero));
        set_follower_state(&mut w, hero, 0);
        assert_eq!(pool(&w), [hero, a]);
        assert_eq!(follower_state(&w, hero), super::ACTIVE);
        assert!(w.interface.quickbars.contains_key(&hero));
    }

    /// Any creature whose CharType (+0x7D4) is 1 is refused alike (`CMP byte ptr [ESI+0x7d4],0x1` at 0x0063B90E), not the
    /// world's hero only: it keeps its place, its state and its party data.
    #[test]
    fn remove_from_party_pool_0x0063b8b0_refuses_any_char_type_1_creature() {
        let (mut w, area) = world();
        let hero = w.hero();
        let a = pooled(&mut w, area, "a");
        w.get_mut(a)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 1);
        set_follower_state(&mut w, a, 0);
        assert_eq!(pool(&w), [hero, a]);
        assert_eq!(follower_state(&w, a), AVAILABLE);
        assert!(w.interface.quickbars.contains_key(&a));
    }

    /// The pool's only member is refused (`CMP EAX,0x1 / JBE` at 0x0063B905). The exe's pool holds no destroyed creature
    /// (`~CCCreature` 0x006BAFE0 takes it out), so with the hero gone the one left is the only member.
    #[test]
    fn remove_from_party_pool_0x0063b8b0_refuses_the_pools_only_member() {
        let (mut w, area) = world();
        let hero = w.hero();
        let a = pooled(&mut w, area, "a");
        w.destroy(hero);
        set_follower_state(&mut w, a, 0);
        assert!(in_pool(&w, a));
        assert_eq!(follower_state(&w, a), AVAILABLE);
    }

    /// A creature taken out leaves the pool's order (VectorRemoveValue at 0x0063B92E) and its follower map entry (0x0063B93E):
    /// no state, and the others keep their order.
    #[test]
    fn remove_from_party_pool_0x0063b8b0_takes_the_creature_out_of_the_order() {
        let (mut w, area) = world();
        let hero = w.hero();
        let a = pooled(&mut w, area, "a");
        let b = pooled(&mut w, area, "b");
        let c = pooled(&mut w, area, "c");
        set_follower_state(&mut w, b, 0);
        assert!(!in_pool(&w, b));
        assert_eq!(follower_state(&w, b), 0);
        assert_eq!(pool(&w), [hero, a, c]);
        assert!(!w.party_state.membership.pool().contains(&b));
        let at = |o: u32| w.party_state.membership.pool().iter().position(|&p| p == o);
        assert!(at(a) < at(c));
    }

    /// A creature taken out loses its party tactics (DestroyTactics 0x006A3710 at 0x0063B949: its rows and follower entry
    /// are not kept) and its party data (UnregisterAttributes 0x00719B70 at 0x0063B962): quick bars, item-ability instances
    /// and auto level-up. The abilities it holds itself stay.
    #[test]
    fn remove_from_party_pool_0x0063b8b0_drops_tactics_and_party_data() {
        let (mut w, area) = world();
        let a = pooled(&mut w, area, "a");
        {
            let c = w.get_mut(a).unwrap();
            c.abilities.give(crate::game::abilities::held::AbilityType::Talent, 5);
        }
        w.interface.auto_level_up.insert(a, 1);
        w.party_state.item_abilities.insert(a, Vec::new());
        assert!(w.interface.quickbars.contains_key(&a));
        set_follower_state(&mut w, a, 0);
        let c = w.get(a).unwrap();
        assert!(c.creature.tactics.is_none());
        assert!(c.abilities.holds(5));
        assert_eq!(crate::game::party::follower_info::record(&w, a), None);
        assert!(!w.interface.quickbars.contains_key(&a));
        assert!(!w.interface.auto_level_up.contains_key(&a));
        assert!(!w.party_state.item_abilities.contains_key(&a));
    }

    /// A creature taken out has a new empty backpack of its own (CreateBackpack 0x006A29A0 at 0x0063B950): the party's
    /// money and items stay the party's, and its own purse starts at 0.
    #[test]
    fn remove_from_party_pool_0x0063b8b0_gives_the_creature_an_empty_backpack() {
        let (mut w, area) = world();
        let party = w.party();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        w.get_mut(a).unwrap().state.insert(crate::game::items::money::MONEY, 50);
        set_follower_state(&mut w, a, AVAILABLE);
        assert_eq!(w.money(a), 50, "a pool member's purse is the party's");
        set_follower_state(&mut w, a, 0);
        assert_eq!(w.money(party), 50);
        assert_eq!(w.money(a), 0);
        assert!(w.get(a).unwrap().inventory.is_empty());
    }
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::commands::CommandData;
    use crate::game::commands::MOVE_TO_LOCATION;
    use crate::game::party::follow::MOVE_DELAY;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::add_non_party_follower;
    use crate::game::party::membership::in_pool;
    use crate::game::party::membership::set_follower_state;
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// `AddNonPartyFollower` (0x006342E0, script command 351): a creature in neither the follower list nor the pool joins the list
    /// (TRUE); the creature's UpdateAILevel runs at once (0x00634347) and it is made active if IsActive is false (0x0063436E,
    /// 0x00634360). A creature already in the list gives FALSE (0x00634314).
    #[test]
    fn add_non_party_follower_0x006342e0_activates_the_creature_and_refuses_a_second_add() {
        let (mut w, area) = world();
        let hero = w.hero();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().active = false;
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
        assert!(w.get(dog).unwrap().is_active(), "SetActive(1) at 0x0063436E");
        assert!(w.party_state.membership.non_party().contains(&dog));
        assert!(
            w.get(dog).unwrap().state.contains_key("ai_level"),
            "UpdateAILevel ran (0x00634347)"
        );
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(0)]);
    }

    /// `AddNonPartyFollower` (0x006342E0): an id `GetObjectById` does not find answers FALSE (0x006342F8) and joins nothing; a member
    /// of the party pool answers FALSE (0x0063432F); the creature added is of LOD class 0 (`MOV [ESI+0x240],0`, 0x00634352), which
    /// the band pass reads from the list's membership; one already active is not made active again (0x00634360).
    #[test]
    fn add_non_party_follower_0x006342e0_refuses_a_stranger_and_a_pool_member_and_gives_class_0() {
        let (mut w, members) = party_of(1, Vec3::new(1.0, 0.0, 0.0));
        let hero = w.hero();
        assert_eq!(
            call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(9999)]),
            [I(0)],
            "0x006342F8"
        );
        assert_eq!(
            call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(members[0])]),
            [I(0)],
            "0x0063432F"
        );
        assert!(w.party_state.membership.non_party().is_empty());
        let area = w.get(hero).unwrap().area;
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        assert!(w.get(dog).unwrap().is_active());
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
        assert_eq!(w.party_state.membership.non_party(), [dog]);
        assert_eq!(
            w.get(dog).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY,
            "0x00634352"
        );
        assert!(w.get(dog).unwrap().is_active());
    }

    /// 0x006342E0: creatures in neither list join the end of the non-party list in the order added (push_back 0x00634338),
    /// each answering TRUE (0x00634387); nothing joins the pool.
    #[test]
    fn add_non_party_follower_0x006342e0_appends_to_the_list() {
        let (mut w, area) = world();
        let hero = w.hero();
        let a = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let b = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        assert!(add_non_party_follower(&mut w, b));
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(a)]), [I(1)]);
        assert_eq!(w.party_state.membership.non_party(), [b, a]);
        assert!(!in_pool(&w, a) && !in_pool(&w, b));
    }

    /// 0x006342F8: no creature by that id (a placeable, the invalid id, nothing) answers FALSE, lists nothing and asks no band
    /// pass.
    #[test]
    fn add_non_party_follower_0x006342e0_refuses_what_is_not_a_creature() {
        let (mut w, area) = world();
        let hero = w.hero();
        let thing = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        w.band_pass_due = false;
        for o in [thing, OBJECT_INVALID, 9999] {
            assert!(!add_non_party_follower(&mut w, o), "{o}");
            assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(o)]), [I(0)], "{o}");
        }
        assert!(w.party_state.membership.non_party().is_empty());
        assert!(!w.band_pass_due);
    }

    /// 0x00634314: one already listed answers FALSE and is listed once.
    #[test]
    fn add_non_party_follower_0x006342e0_refuses_one_already_listed() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        assert!(add_non_party_follower(&mut w, dog));
        w.band_pass_due = false;
        assert!(!add_non_party_follower(&mut w, dog));
        assert_eq!(w.party_state.membership.non_party(), [dog]);
        assert!(!w.band_pass_due);
    }

    /// 0x0063432F: a pool member answers FALSE, the hero (always in the pool) and a follower merely AVAILABLE among them; its
    /// class and activity stay as they were.
    #[test]
    fn add_non_party_follower_0x006342e0_refuses_a_pool_member_and_the_hero() {
        let (mut w, area) = world();
        let hero = w.hero();
        let f = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        set_follower_state(&mut w, f, AVAILABLE);
        w.get_mut(f).unwrap().active = false;
        let class = w.get(f).unwrap().lod_class;
        for o in [hero, f] {
            assert!(!add_non_party_follower(&mut w, o), "{o}");
        }
        assert!(w.party_state.membership.non_party().is_empty());
        assert!(!w.get(f).unwrap().is_active());
        assert_eq!(w.get(f).unwrap().lod_class, class);
    }

    /// 0x00634347, 0x00634352: the creature added has LOD class 0 and an AI level chosen at once.
    #[test]
    fn add_non_party_follower_0x006342e0_gives_class_0_and_updates_the_ai_level() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT;
        w.get_mut(dog).unwrap().state.remove("ai_level");
        assert!(add_non_party_follower(&mut w, dog));
        assert_eq!(
            w.get(dog).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        assert!(w.get(dog).unwrap().state.contains_key("ai_level"));
    }

    /// 0x0063435C..0x0063436E: an inactive creature added is made active; an active one stays so.
    #[test]
    fn add_non_party_follower_0x006342e0_activates_an_inactive_creature() {
        let (mut w, area) = world();
        let asleep = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let awake = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        w.get_mut(asleep).unwrap().active = false;
        assert!(add_non_party_follower(&mut w, asleep));
        assert!(add_non_party_follower(&mut w, awake));
        assert!(w.get(asleep).unwrap().is_active());
        assert!(w.get(awake).unwrap().is_active());
    }

    /// 0x00634370..0x00634378: an add sets the band-pass timer to -1, so the pass runs at once.
    #[test]
    fn add_non_party_follower_0x006342e0_asks_the_band_pass_at_once() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.band_pass_due = false;
        assert!(add_non_party_follower(&mut w, dog));
        assert!(w.band_pass_due);
    }

    /// `CCCreatureStats::EnsurePartyData` 0x0071CCD0 (the CALL in `AddToPool` at 0x0063A11C, the party data not there yet at
    /// 0x0071CD0C): a creature has party data once it has joined the pool and not before.
    #[test]
    fn ensure_party_data_0x0071cd0c_is_made_by_the_pool_join() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        assert!(!w.interface.quickbars.contains_key(&other));
        crate::game::party::membership::set_follower_state(&mut w, other, 1);
        assert!(w.interface.quickbars.contains_key(&other));
        assert!(w.interface.quickbars.contains_key(&w.hero()));
    }

    /// `CCCreatureStats::EnsurePartyData` 0x0071CCD0 reached again inside the pool (`AddToPool` 0x0063A020 for AVAILABLE, then
    /// ACTIVE): the party data is there (the JNZ at 0x0071CD0C), so nothing is made again and the bars keep what they hold.
    #[test]
    fn ensure_party_data_0x0071cd0c_a_move_inside_the_pool_keeps_the_data() {
        let (mut w, area) = world();
        let f = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        set_follower_state(&mut w, f, super::ACTIVE);
        w.interface.quickbars.get_mut(&f).unwrap().current = 3;
        set_follower_state(&mut w, f, AVAILABLE);
        set_follower_state(&mut w, f, super::ACTIVE);
        assert_eq!(w.interface.quickbars[&f].current, 3, "kept, not made again");
    }

    /// `CCCreatureStats::EnsurePartyData` 0x0071CCD0 after a leave: the party data went with the leave, so the join makes it
    /// anew (0x0062E460, stored at 0x0071CD40) and loads the creature's heroic properties fresh (`LoadHeroicDefinitions`
    /// 0x007966D0, the CALL at 0x0071CE34): neither the bars nor a heroic value from before the leave come back.
    #[test]
    fn ensure_party_data_0x0071ccd0_a_join_after_a_leave_starts_fresh() {
        // The first heroic property, id 1000 (HeroicStats row 0, `LoadHeroicDefinitions` 0x007966D0).
        let heroic = |w: &crate::world::World, f: u32| w.get(f).unwrap().properties.keys().any(|(p, _)| *p == 1000);
        let (mut w, area) = world();
        let f = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        set_follower_state(&mut w, f, super::ACTIVE);
        w.interface.quickbars.get_mut(&f).unwrap().current = 3;
        crate::world::properties::restore_heroic_property(&mut w, f, 0, 7.0, 0.0, None);
        assert!(heroic(&w, f), "a pool member holds its heroic value");
        set_follower_state(&mut w, f, 0);
        assert!(
            !w.interface.quickbars.contains_key(&f),
            "the leave takes the party data"
        );
        set_follower_state(&mut w, f, super::ACTIVE);
        assert_eq!(
            w.interface.quickbars[&f].current,
            crate::gui::quickbar::Quickbar::default().current,
            "made anew"
        );
        assert!(!heroic(&w, f), "the heroic value from before the leave is gone");
    }

    /// `GameModePartyPicker::HandleMessage_ClearPartyPickerMessage` (0x00767230) runs the unselect of slots 0 to 3 (0x00767284), and
    /// each that deselects nothing plays the Click (`PlayGUISound(0x40, "Click")`, `HandleMessage_UnselectPartyMemberMessage`
    /// 0x00767100): while the picker's status is not 2, all four.
    #[test]
    fn clear_party_picker_0x00767230_clicks_for_each_slot_left_alone() {
        let (w, _) = world();
        let (mut chosen, locked) = crate::game_modes::screens::picker_start(&w);
        assert_eq!(crate::game_modes::screens::picker_clear(&w, &mut chosen, &locked, 1), 4);
        assert_eq!(crate::game_modes::screens::PICKER_CLICK, 0x40);
    }

    /// `CCParty::Add` 0x00637560 (0x006375E9): a creature whose CharType is 1 joins at the head of the active list, whenever it joins;
    /// one with none set (the constructor's 0, `InitMembers` 0x006B453E) at the end.
    #[test]
    fn add_0x00637560_puts_a_character_type_1_at_the_head() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let b = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        let pc = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(pc)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 1);
        for o in [a, b, pc] {
            crate::game::party::membership::set_follower_state(&mut w, o, 1);
        }
        let order = crate::game::party::membership::members(&w);
        let at = |o: u32| order.iter().position(|&m| m == o).unwrap();
        assert!(at(pc) < at(a) && at(a) < at(b), "{order:?}");
    }

    /// A move under way retargeted in place (`CCCreature::MoveToLocation`, 0x006ADF70): its sub-action's int 0 takes the new start delay
    /// (SetInteger at 0x006AE030) with the new point, so a group move's member whose move is already queued is not left with its old delay.
    #[test]
    fn issue_move_retargets_a_move_under_way_with_the_new_delay_0x006ae030() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_LOCATION,
                ints: vec![0, 0, 300],
                ..CommandData::default()
            },
        );
        w.start_next(c, None);
        let spot = crate::game::commands::Location {
            area,
            position: Vec3::new(5.0, 0.0, 0.0),
            facing: 0.0,
            orientation: None,
        };
        crate::game::party::follow::issue_move(&mut Functions::new(&mut w), c, spot, true, true, 900);
        let current = w.get(c).unwrap().current.as_ref().unwrap();
        assert_eq!(current.ints[MOVE_DELAY], 900);
        assert_eq!(
            current.location.as_ref().map(|l| l.position),
            Some(Vec3::new(5.0, 0.0, 0.0))
        );
    }

    /// A non-party follower (party+0x260) is never in the pool (`AddNonPartyFollower` 0x006342E0 refuses a pool member), so it is
    /// not among the creatures `GameModeLoading::RemovePartyFromArea` 0x006C8720 / `PlaceParty` 0x006C73C0 walk; it stays with its
    /// area, and unloaded with it leaves the list (the area's load lists it again from its saved non-party byte, 0x00631870).
    #[test]
    fn remove_party_from_area_0x006c8720_leaves_a_non_party_follower_with_its_area() {
        let (mut w, area) = world();
        let hero = w.hero();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
        assert!(
            !crate::game::party::membership::pool(&w).contains(&dog),
            "never in the pool"
        );
        w.unload(&[dog]);
        assert!(
            w.party_state.membership.non_party().is_empty(),
            "unloaded with its area"
        );
    }

    /// `CCCreature::LoadFromStruct` 0x006BE980 lists a saved non-party creature through AddNonPartyFollower (0x006342E0, call
    /// 0x006BEB09): a creature outside the pool joins the list and is made active; a pool member is refused.
    #[test]
    fn load_from_struct_0x006be980_lists_a_non_party_byte_by_add_non_party_follower() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().active = false;
        assert!(crate::game::party::membership::add_non_party_follower(&mut w, dog));
        assert!(w.party_state.membership.non_party().contains(&dog));
        assert!(w.get(dog).unwrap().is_active());
        assert!(
            !crate::game::party::membership::add_non_party_follower(&mut w, dog),
            "already listed"
        );
        let pooled = crate::game::party::membership::pool(&w).first().copied();
        if let Some(m) = pooled {
            assert!(
                !crate::game::party::membership::add_non_party_follower(&mut w, m),
                "a pool member is refused (0x006342E0)"
            );
        }
    }

    /// `CCCreature::LoadFromStruct` 0x006BE980: a follower saved ACTIVE or LOCKED_ACTIVE is active whatever Active it was saved
    /// with (0x006BEA63, 0x006BEA68, the store at 0x006BEA6D); any other state, or none, leaves the saved flag.
    #[test]
    fn load_from_struct_0x006be980_forces_an_active_followers_flag() {
        use super::{ACTIVE, AVAILABLE, LOCKED_ACTIVE, SUSPENDED, UNAVAILABLE, load_from_struct_active};
        for state in [ACTIVE, LOCKED_ACTIVE] {
            assert!(load_from_struct_active(false, state), "state {state}");
        }
        for state in [0, AVAILABLE, UNAVAILABLE, SUSPENDED] {
            assert!(!load_from_struct_active(false, state), "state {state}");
            assert!(load_from_struct_active(true, state), "state {state}");
        }
    }

    /// 0x006BEA74 `TEST BL,BL; JZ 0x006beaba`: a saved state of 0 makes no SetFollowerState call and the creature stays out of
    /// the pool; a non-zero one puts it in.
    #[test]
    fn load_from_struct_0x006be980_only_a_non_zero_state_joins_the_pool() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        set_follower_state(&mut w, c, 0);
        assert!(!super::in_pool(&w, c));
        set_follower_state(&mut w, c, super::AVAILABLE);
        assert!(super::in_pool(&w, c));
    }

    /// `CCParty::Load` (0x00637D50) reads no saved active list: each creature it loads has `SetFollowerState` (0x0063B9A0) called,
    /// so `CCParty::Add` (0x00637560) places it by CharType, not by the order the save lists them.
    #[test]
    fn ccparty_load_0x00637d50_joins_by_adds_rank_not_the_saved_order() {
        let (mut w, area) = world();
        let late = creature(&mut w, area, 0, Vec3::ZERO);
        let early = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(late)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 5);
        w.get_mut(early)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 2);
        set_follower_state(&mut w, late, 1);
        set_follower_state(&mut w, early, 1);
        let members = crate::game::party::membership::members(&w);
        let at = |o| members.iter().position(|m| *m == o).unwrap();
        assert!(at(early) < at(late));
    }
}

#[cfg(test)]
mod collect_active_party_members_tests {
    use super::*;
    use crate::math::Vec3;

    /// A world whose active party is the hero and two followers `a` and `b`, made ACTIVE in that order.
    fn hero_and_two_followers() -> (crate::world::World, u32, u32, u32) {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, a, crate::game::party::membership::ACTIVE);
        crate::game::party::membership::set_follower_state(&mut w, b, crate::game::party::membership::ACTIVE);
        (w, hero, a, b)
    }

    /// `CollectActivePartyMembers` 0x00770E80: one entry for each active party member (+0x234), in the party's order,
    /// which a leader set by `SetPartyLeader` heads.
    #[test]
    fn collect_active_party_members_0x00770e80_in_the_partys_order() {
        let (mut w, hero, a, b) = hero_and_two_followers();
        let ids = |w: &crate::world::World| -> Vec<u32> {
            collect_active_party_members(w).into_iter().map(|(m, _)| m).collect()
        };
        assert_eq!(ids(&w), vec![hero, a, b]);
        crate::game::party::membership::set_leader(&mut w, b);
        assert_eq!(ids(&w), vec![b, hero, a]);
    }

    /// `CollectActivePartyMembers` 0x00770E80 (0x00770F54..0x00770F62): each entry says whether the selection (+0x184)
    /// holds it, whatever its place in the selection.
    #[test]
    fn collect_active_party_members_0x00770e80_marks_the_selected() {
        let (mut w, hero, a, b) = hero_and_two_followers();
        w.party_state.selection.put(&[b, hero]);
        assert_eq!(
            collect_active_party_members(&w),
            vec![(hero, true), (a, false), (b, true)]
        );
        w.party_state.selection.put(&[]);
        assert!(collect_active_party_members(&w).iter().all(|&(_, s)| !s));
    }

    /// `CollectActivePartyMembers` 0x00770E80: no party (`GetParty` null, 0x00770EC6) gives an empty list, whoever is
    /// active.
    #[test]
    fn collect_active_party_members_0x00770e80_empty_without_a_party() {
        let (mut w, _, _, _) = hero_and_two_followers();
        assert_eq!(collect_active_party_members(&w).len(), 3);
        let party = w.party();
        w.destroy(party);
        assert!(crate::game::party::membership::get_party(&w).is_none());
        assert!(collect_active_party_members(&w).is_empty());
    }

    /// `CollectActivePartyMembers` 0x00770E80: a party whose active list is empty (size 0, 0x00770EE5) gives an empty
    /// list.
    #[test]
    fn collect_active_party_members_0x00770e80_empty_with_no_active_member() {
        let mut w = crate::world::World::default();
        w.create_party();
        assert!(crate::game::party::membership::get_party(&w).is_some());
        assert!(collect_active_party_members(&w).is_empty());
    }
}
