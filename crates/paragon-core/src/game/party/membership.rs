//! Who is in the party: the pool of creatures the player has, the active party drawn from it, each pool member's
//! follower record, the creatures that follow without joining, and the leader.
//!
//! `CCParty` holds membership as two ordered lists and a map ([`Membership`]): the pool (+0x244) in the order its
//! members joined, the active party (+0x234) in its own order, which the bar, the follow and a save walk, and the
//! follower records (+0x2A8) by id. The lists are the truth of membership; the record's state is a word beside them,
//! and the two can disagree (the hero told to leave keeps its record; a non-party follower told to join is in the pool
//! alone).
//!
//! Every change of membership comes through one entry, `SetFollowerState` (0x0063B9A0), whatever asks for it: a script,
//! a creature's load, the hero's making, the party picker. It is made of four steps, each here as the exe has it:
//! - joining the pool (`AddToPool` 0x0063A020): the record made, the party's inventory shared, the tactics and party
//!   data made, the hero named;
//! - joining the active party (`Add` 0x00637560): the party's group, a place in the list by rank, the first member the
//!   leader and the selection, the creature made active and its AI level given again;
//! - leaving the active party (`Remove` 0x006377E0): control passed to the first member left where it held it, the
//!   creature out of the selection, its AI level given again; the sole member is refused;
//! - leaving the pool (`RemoveFromPartyPool` 0x0063B8B0): the record erased, the creature's own inventory and tactics
//!   again; the hero and the pool's last member are refused.
//!
//! A creature's destruction runs the two leaving steps with their refusals skipped (`~CCCreature` 0x006BAFE0).

use crate::ai::ai_level::update_ai_level;
use crate::game::Game;
use crate::game::combat::is_creature;
use crate::game::combat::perception;
use crate::game::items::inventory;
use crate::game::party::follower_info::FollowerChange;
use crate::game::party::follower_info::FollowerInfo;
use crate::game::party::follower_info::FollowerState;
use crate::game::party::item_abilities;
use crate::game::party::names;
use crate::game::party::selection::controlled;
use crate::game::party::selection::set_selection;
use crate::gui::quickbar;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::creature::appearance;
use crate::world::game::Data;
use crate::world::objects::script_commands;

mod save;

pub use save::{PartyWritten, empty_for_load, load_from_struct_active, write_to_save};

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

/// The party's membership as `CCParty` holds it: the active party (+0x234) and the pool (+0x244), each an ordered list
/// of ids, the follower records by id (+0x2A8), and the non-party followers (+0x260). Only this module's steps write
/// them.
#[derive(Clone, Debug, Default, bevy_reflect::Reflect)]
pub struct Membership {
    active: Vec<u32>,
    pool: Vec<u32>,
    #[reflect(ignore)]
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

    /// PartyFollow visits active members first, then non-party followers. Add (0x006375AB)
    /// and AddNonPartyFollower (0x006342E0) keep the lists disjoint.
    pub fn follow_order(&self) -> impl Iterator<Item = u32> + '_ {
        self.active.iter().chain(&self.non_party).copied()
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

/// Whether a creature is in the party's pool (`CCParty::IsInPartyPool` 0x006316F0).
pub fn in_pool(world: &World, o: u32) -> bool {
    world.party_state().membership.pool.contains(&o)
}

/// Whether a creature is in the active party (`CCParty::IsInParty` 0x00631830: the list +0x234 holds the id). A
/// non-party follower given ACTIVE is in the pool only, its record's state ACTIVE: `Add` refuses it the list
/// (0x006375AB).
pub fn in_party(world: &World, o: u32) -> bool {
    world.party_state().membership.active.contains(&o)
}

/// `ScriptBackend::ForScript_GetFollowerState` (0x00632810): the creature's record's state as a script sees it, 0
/// (FOLLOWER_STATE_INVALID) for a creature with no record (0x0063284F).
pub fn follower_state(world: &World, o: u32) -> i32 {
    world.party_state().membership.record(o).map_or(0, |r| r.state.script())
}

/// The active party in its order.
pub fn members(world: &World) -> Vec<u32> {
    world.party_state().membership.active.clone()
}

/// The pool in its order. bhm100tr_jowan_caught finds Jowan and Lily, set UNAVAILABLE in the basement, by
/// Party_GetFollowerByTag's walk of this list.
pub fn pool(world: &World) -> Vec<u32> {
    world.party_state().membership.pool.clone()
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
    world.party_state().membership.non_party.contains(&o)
}

/// The objects that go with the party from area to area: the pool (party+0x244), which is what
/// `GameModeLoading::RemovePartyFromArea` 0x006C8720 takes out of the old area and `PlaceParty` 0x006C73C0 places. A
/// non-party follower (party+0x260) is never in the pool (`AddNonPartyFollower` 0x006342E0 refuses a pool member), so
/// it stays in its area and is saved with that area's creatures (`CCCreature::SaveToStruct` 0x006B2470 writes its
/// non-party byte 0x3F97, `IsNonPartyFollower` 0x00631870).
pub fn travelling(world: &World) -> Vec<u32> {
    pool(world)
}

/// `CameraControllerExplore::CollectActivePartyMembers` (0x00770E80): the active party (+0x234) in its order, each with
/// whether the selection (+0x184) holds it (`VectorContains` 0x008663A0, 0x00770F62); none with no party (`GetParty`
/// 0x005D57C0, 0x00770EC6: `party` is `None` where the party object is not there). The exe passes over an id that
/// names no creature (0x00770F1C), which the list never holds here. The camera's watched members and hostile targets
/// are made of it.
pub fn collect_active_party_members(party: Option<&super::PartyData>) -> Vec<(u32, bool)> {
    let Some(party) = party else {
        return Vec::new();
    };
    let selection = party.selection.ids();
    party
        .membership
        .active()
        .iter()
        .map(|&m| (m, selection.contains(&m)))
        .collect()
}

/// Whether the party is in camp (`CCParty::IsInCamp` 0x0062F250, the attribute `InCamp` at +0x2E0):
/// `UpdatePortraitsForArea` (0x00631EB0) sets it to the controlled area's local int `AREA_PARTY_CAMP` being non-zero
/// (the well-known variable id 5, 0x004E8654 → "AREA_PARTY_CAMP"; read through 0x00702E90), and clears it where there
/// is no area. It is set when the portraits are updated for an area; here it follows the controlled creature's area.
pub fn in_camp(world: &World) -> bool {
    world
        .place(controlled(world.party_state()))
        .and_then(|c| world.script_state(c.area))
        .and_then(|a| a.locals.ints.get("AREA_PARTY_CAMP"))
        .is_some_and(|v| *v != 0)
}

// The leader.

/// The party's leader (`GetPartyLeader`, the attribute +0x1E8 as it stands, 0x0066AC20): the first member to join the
/// empty active party (0x006376A3), or whom `SetPartyLeader` named since. A switch of control leaves it (0x006368F0
/// only compares it).
pub fn leader(party: &crate::game::party::PartyData) -> u32 {
    party.leader
}

/// The leader's part of `ForScript_SetPartyLeader` (0x00636180) for a creature found: it is the leader (0x006361AF),
/// and where it is in the active party and not first, it is taken out of the list and put at its head, once
/// (`VectorContains`, then `VectorRemoveValue` and `InsertAt(0)` at 0x00636214-0x00636216): the creature it displaced
/// keeps the place after it, and later joins and leaves act on that list. `RebuildSelectedCreatures` and `RebuildBar`
/// after it refill views Paragon reads from the selection and the list as it asks.
pub fn set_leader(world: &mut World, o: u32) {
    world.party_state_mut().leader = o;
    let active = &mut world.party_state_mut().membership.active;
    if active.first() != Some(&o) && active.contains(&o) {
        active.retain(|&m| m != o);
        active.insert(0, o);
    }
}

/// `ScriptBackend::ForScript_SetPartyLeader` (0x00636180), the script command's (0x0066135A) and a load's
/// (`CCParty::Load`, 0x00637EDD): only an id naming a creature does anything (`GetCreatureById`, `JZ` at 0x00636199),
/// in the active party or not. It is made the leader and moved to the head of the active list ([`set_leader`]), and the
/// talk tables are ordered by its gender, female for 2 (`CMP [EAX + 0x50], 2` at 0x006361B7, `CTlkTable::SetGender`
/// 0x006361D5), inside the call ([`order_talk_tables`]).
pub fn for_script_set_party_leader(world: &mut World, o: u32) {
    if !is_creature(world, o) {
        return; // JZ at 0x00636199
    }
    set_leader(world, o);
    let female = appearance::gender(world.creature(o)) == crate::gui::portrait::GENDER_FEMALE; // 0x006361B7
    order_talk_tables(world, female); // CALL 0x004E5CF0 at 0x006361D5
}

/// One call of the talk tables' `SetGender` (0x004E5CF0) for a leader of that gender, as `ForScript_SetPartyLeader`
/// (0x006361D5) and the leader's `CCCreature::SetGender` (0x006A6904, 0x006A691A) make it: the gender is kept
/// ([`crate::game::party::PartyData::talk_female`]) and the tables of the world's installed machine are ordered before
/// this returns ([`Data::set_talk_gender`](crate::world::game::Data::set_talk_gender)), so the string the calling
/// script reads next is that gender's. Where no installed machine holds talk tables (a world without one, a host
/// without tables) the call is told instead ([`crate::game::party::TalkGender`]), for the host that holds them to
/// make. One call is made one way alone: the exe's reorder is not idempotent, a second call for a gender moving its
/// tables again.
pub(crate) fn order_talk_tables(world: &mut World, female: bool) {
    world.party_state_mut().talk_female = Some(female);
    let ordered = world.with_tables(|tables| tables.is_some_and(|tables| tables.set_talk_gender(female)));
    if !ordered {
        world.tell(crate::game::party::TalkGender(female));
    }
}

/// A new game's join: the hero made ACTIVE where it is outside the pool, as its making does (`RestoreState`
/// 0x006A8AC0's `SetFollowerState(hero, 1)`, which `Add` makes the leader and the selection of the empty active party,
/// 0x006376A3), then the hero made the leader and the selection, as chargen's end leaves them.
pub fn join_new_game(world: &mut World) {
    let hero = world.hero();
    if !in_pool(world, hero) {
        set_follower_state(world, hero, ACTIVE);
    }
    world.party_state_mut().leader = hero;
    set_selection(world, hero, false);
}

// The non-party followers.

/// `ScriptBackend::ForScript_AddNonPartyFollower` 0x006342E0, which the script command and the creature load both call:
/// a creature in neither the list nor the pool joins the list, UpdateAILevel is run on it (0x00634347), its LOD class
/// made the party's (0x00634352) and it is made active if IsActive says it is not (0x0063436E: its `SetActive`, its
/// effects resumed and its snap made inside the call with the game's tables); the band pass is asked at once
/// (0x00634378); true. Else false.
pub fn add_non_party_follower(game: &mut Game<'_>, o: u32) -> bool {
    let world = &mut *game.world;
    let added = is_creature(world, o) && !in_pool(world, o) && !is_non_party_follower(world, o);
    if !added {
        return false;
    }
    world.party_state_mut().membership.non_party.push(o);
    if let Some(c) = world.model_state_mut(o) {
        c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY; // 0x00634352
    }
    update_ai_level(world, o); // 0x00634347
    let active = world
        .activity(o)
        .is_some_and(crate::world::state::activity::Activity::is_active); // IsActive, 0x00634360
    if !active {
        crate::world::objects::script_commands::set_active(game, o, true);
    }
    game.world.tell(crate::game::performing::BandPassAsked); // 0x00634378
    true
}

/// `ScriptBackend::ForScript_RemoveNonPartyFollower` (0x00631E00): only an id in the list does anything (0x00631E19):
/// it leaves the list, and the creature, where there is one, has its LOD class made 1 again (0x00631E80), its model no
/// unavailable levels (`SetUnavailableLevels(0)`, 0x00631E79) and UpdateAILevel run (slot 0x154, 0x00631E60), so its
/// level is chosen without the list's membership. It is not made inactive. The user-selected bool (+0xB70) it clears
/// and the party area slot it releases are the move marker's per-update pass's.
pub fn for_script_remove_non_party_follower(world: &mut World, o: u32) {
    let list = &mut world.party_state_mut().membership.non_party;
    let Some(at) = list.iter().position(|&f| f == o) else {
        return;
    };
    list.remove(at);
    if let Some(c) = world.model_state_mut(o) {
        c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT; // 0x00631E80
        c.unavailable_levels = 0; // 0x00631E79
    }
    update_ai_level(world, o); // 0x00631E60
}

// The one entry and its four steps.

/// SetFollowerState from the host (a load's, the remote control's): the script function's own work.
pub fn set_follower_state(world: &mut World, o: u32, state: i32) {
    world.with_installed_tables(|f| script_backend_set_follower_state(f, o, state));
}

/// Why a creature leaves: asked by a state (a script, a load, the picker), which the party may refuse, or destroyed
/// (`~CCCreature` 0x006BAFE0 passes force 1), which skips both refusals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leaving {
    Asked,
    Destroyed,
}

/// `ScriptBackend::SetFollowerState` (0x0063B9A0), the one entry of membership: the script commands SetFollowerState
/// (0x0065E6E0), AddToParty and RemoveFromParty, a creature's load (0x006BE980), the hero's making (`RestoreState`
/// 0x006A8AC0) and the picker's apply all come here. Only a creature changes ([`FollowerChange`] says what each number
/// asks):
/// - leave (0): out of the active party, then, where that went through, out of the pool;
/// - join (1, 7): into the pool with the state, then into the active party;
/// - bench (2, 3, 5): out of the active party, then, where that went through, into the pool with the state.
pub(crate) fn script_backend_set_follower_state(game: &mut Game<'_>, o: u32, state: i32) {
    let Some(change) = FollowerChange::of_script(state) else {
        return;
    };
    if !is_creature(game.world, o) {
        return;
    }
    match change {
        FollowerChange::Leave => {
            if remove(game.world, game.tables, o, Leaving::Asked) {
                remove_from_pool(game.world, o, Leaving::Asked);
            }
        }
        FollowerChange::Join(state) => {
            add_to_pool(game, o, state);
            add(game, o);
        }
        FollowerChange::Bench(state) => {
            if remove(game.world, game.tables, o, Leaving::Asked) {
                add_to_pool(game, o, state);
            }
        }
    }
}

/// The tag `CCParty::AddToPool` tests for the dog (the wide string at 0x00B05EF8, pushed at 0x0063A160), compared by
/// `ECString::operator==(const wchar_t *)` (0x004C0E10), which is `wstring::compare` over both lengths: exact, case and
/// all.
const DOG_TAG: &str = "gen00fl_dog";

/// `CCParty::AddToPool` (0x0063A020). A pool member only has its record's state rewritten. A newcomer (a creature) is
/// appended to the pool with a new record, and then, in the exe's order:
/// - it takes the party's auto-level default unless its own is forced (2), where it already has party data
///   (`SetAutoLevelUp` at 0x0063A0C1 runs before `EnsureCreatureAbilities` makes the data, 0x0063A11C);
/// - its tactics are made anew (`EnsurePartyTactics` 0x006A9030);
/// - its own backpack and money go into the party's (`JoinPartyInventory` 0x006A8C10, [`join_inventory`]);
/// - its party data is made (`EnsureCreatureAbilities` 0x0071CCD0) and the hero's item abilities given to it
///   (`GuiAbilitiesAddIfNotOwner` 0x00719B30);
/// - a creature of rank 1 names the party after it (`SetHero` 0x00630240); any other whose tag is gen00fl_dog gives
///   the party's dog name its own name (0x0063A172), where the host has given it one.
fn add_to_pool(game: &mut Game<'_>, o: u32, state: FollowerState) {
    if let Some(r) = game.world.party_state_mut().membership.record_mut(o) {
        r.state = state;
        return;
    }
    let m = &mut game.world.party_state_mut().membership;
    m.pool.push(o);
    m.records.insert(o, FollowerInfo::new(state));
    if game.world.interface().quickbars.contains_key(&o) && game.world.interface().auto_level_up.get(&o) != Some(&2) {
        let auto = i32::from(game.world.party_state().auto_level_default);
        game.world.interface_mut().auto_level_up.insert(o, auto); // 0x0063A0C1
    }
    crate::ai::tactics::party_tactics::PartyTactics::ensure(game.world, o); // 0x006A9030
    join_inventory(game, o); // 0x006A8C10
    quickbar::ensure_party_data(game.world, o); // CALL 0x0071CCD0 at 0x0063A11C
    item_abilities::on_join_pool_in(game, o); // 0x00719B30
    if game.world.is_hero(o) {
        names::set_hero(game.world, game.tables, o); // CALL 0x00630240 at 0x0063A159
    } else if let Some(name) = game
        .world
        .get(o)
        .filter(|c| c.tag == DOG_TAG)
        .map(|c| c.name.get_text(|id| game.tables.string(id as i32)))
    {
        game.world.party_state_mut().names.dog = name; // 0x0063A172
    }
}

/// `CCParty::Add` (0x00637560): refused for a creature already in the active party or among the non-party followers
/// (0x00637590, 0x006375AB). Else, in the exe's order:
/// - it takes the party's group (`SetGroupId(0)`, [`join_party_group`]);
/// - it goes into the list by rank ([`join_at`]);
/// - the first member of an empty list becomes the leader and the selection (0x0063769E, `SetSelection` 0x006376BB);
/// - its AI level is given again (0x00637753), its LOD class made the party's (0x00637760), it is made active if it is
///   not, and the band pass is asked at once (0x00637786);
/// - the party's survival tracking is worked out again (0x006377AD).
///
/// The portrait, the off-screen indicator and the plot marker it refreshes are views the host derives from the list.
/// Not kept, having no reader: the creature's owner id (+0xBDC) and the party's member records (+0x214).
fn add(game: &mut Game<'_>, o: u32) {
    let m = &game.world.party_state().membership;
    if m.active.contains(&o) || m.non_party.contains(&o) {
        return;
    }
    join_party_group(game.world, o);
    let at = join_at(game.world, o);
    let membership = &mut game.world.party_state_mut().membership;
    membership.active.insert(at, o);
    let len = membership.active.len();
    if len == 1 {
        game.world.party_state_mut().leader = o;
        set_selection(game.world, o, false);
    }
    update_ai_level(game.world, o);
    if let Some(c) = game.world.model_state_mut(o) {
        c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    }
    if !game
        .world
        .activity(o)
        .is_some_and(crate::world::state::activity::Activity::is_active)
    {
        script_commands::set_active(game, o, true);
    }
    game.world.tell(crate::game::performing::BandPassAsked);
    perception::refresh_survival(game.world, game.tables);
}

/// A creature joining the active party takes the party's group (`CCParty::Add` 0x00637560 calls the creature's
/// SetGroupId, vtable +0x170, with party+0x1E4, 0, GROUP_PC); leaving the party leaves the group as it is. A plot
/// follower such as Alistair (template GroupId 3; WR_SetFollowerState gives GROUP_FRIENDLY to every state but ACTIVE)
/// so becomes the hero's group, hostile to what the party is hostile to (#68).
pub(crate) fn join_party_group(world: &mut World, o: u32) {
    world.set_group_id(o, PARTY_GROUP);
}

/// `CCCreature::JoinPartyInventory` (0x006A8C10) merges a recruit's pack and purse without inventory events.
/// Improvement over the exe: the recruit loses its private pack at 0x006A8CCF, so refusing a transfer
/// deletes the excess. Allow this transfer to exceed the party limit, leaving the limit itself unchanged.
fn join_inventory(game: &mut Game<'_>, o: u32) {
    use crate::game::items::{NO_CAN_ADD, NO_EVENTS};

    const INLINE_ITEMS: usize = 32;

    let party = game.world.party();
    let Some(holdings) = game.world.holdings_mut(o) else {
        return;
    };
    let money = std::mem::take(&mut holdings.purse.money);
    // Moves can change the creature's inventory. Keep its original order while each item is still held for its move.
    let mut inline = [0; INLINE_ITEMS];
    let overflow;
    let items = if let Some(items) = inline.get_mut(..holdings.inventory.len()) {
        items.copy_from_slice(&holdings.inventory);
        &*items
    } else {
        overflow = holdings.inventory.clone();
        &overflow[..]
    };
    inventory::with_flags(game, NO_EVENTS | NO_CAN_ADD, |game| {
        for &item in items {
            inventory::move_into(game, item, party);
        }
    });
    // The old Inventory deleted (0x006A8CCF): what it still lists is listed nowhere after.
    if let Some(c) = game.world.holdings_mut(o) {
        c.inventory.clear();
    }
    game.world.purse_add(party, money);
}

/// Where `CCParty::Add` (0x006375E9) puts a creature in the active list: at the head for a creature whose CharType
/// (+0x7D4, [`crate::world::creature::char_type::NO_CHAR_TYPE`] where none is set) is 1 or that is the leader, at the
/// end for CharType 0, else before the first member whose CharType is higher, at the end where none is. A listed id
/// with no creature behind it is passed over, never the one to go before (`00637643 TEST EAX,EAX / JZ 0x00637653`).
fn join_at(world: &World, o: u32) -> usize {
    let rank = |id: u32| world.creature(id).map(|c| c.profile.char_type & 0xFF);
    let active = &world.party_state().membership.active;
    match rank(o).unwrap_or(0xFF) {
        1 => 0,
        _ if o == leader(world.party_state()) => 0,
        0 => active.len(),
        r => active
            .iter()
            .position(|&m| rank(m).is_some_and(|m| m > r))
            .unwrap_or(active.len()),
    }
}

/// `CCParty::Remove` (0x006377E0): true at once for a creature not in the active party; false, nothing done, for the
/// sole member unless the creature is destroyed. Else, in the exe's order:
/// - it leaves the list, its level-up mark with it (`Notifications::SetLevelUp(id, 0)` 0x0063783A);
/// - where it was the controlled creature, the first member left is made the selection, or none with the list empty
///   (`SetSelection(first, 0, 1)` 0x00637882);
/// - its AI level is given again (slot 0x154, 0x006378F8), its model given no unavailable levels (0x00637913) and its
///   LOD class made 1 (0x0063791A);
/// - it is taken out of the selection (0x00637980), which runs the selection's observer;
/// - the party's survival tracking is worked out again without it (0x00637990).
///
/// Its group is left as it is. The portrait, floaty and plot marker it releases are views the host derives from the
/// list.
fn remove(world: &mut World, tables: &dyn Data, o: u32, why: Leaving) -> bool {
    let active = &mut world.party_state_mut().membership.active;
    if !active.contains(&o) {
        return true;
    }
    if why == Leaving::Asked && active.len() < 2 {
        return false;
    }
    active.retain(|&m| m != o);
    world.tell(crate::gui::LevelUpNotice {
        creature: o,
        set: false,
    });
    if o == controlled(world.party_state()) {
        let first = world
            .party_state()
            .membership
            .active
            .first()
            .copied()
            .unwrap_or(OBJECT_INVALID);
        set_selection(world, first, false);
    }
    if world.get(o).is_some() {
        update_ai_level(world, o);
        if let Some(c) = world.model_state_mut(o) {
            c.unavailable_levels = 0;
            c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT;
        }
    }
    crate::game::party::selection::take_out(world, o);
    perception::refresh_survival(world, tables);
    true
}

/// `CCParty::RemoveFromPartyPool` (0x0063B8B0): nothing for a creature not in the pool; unless the creature is
/// destroyed, refused for the pool's last member (0x0063B905) and for a creature of rank 1, the hero (0x0063B90E). Else
/// it leaves the pool, its record erased (0x0063B93E); its tactics go (`DestroyTactics` 0x006A3710), it has its own
/// backpack again (`CreateBackpack` 0x006A29A0: the party's is no longer its), and its party data is dropped
/// (`UnregisterAttributes` 0x00719B70, [`item_abilities::on_leave_pool`]).
///
/// Not kept: the party's hero attribute (+0x1F8) set to -1 where the hero goes (0x0063B983): Paragon's hero is the
/// world's, fixed at its making.
fn remove_from_pool(world: &mut World, o: u32, why: Leaving) {
    let m = &world.party_state().membership;
    if !m.pool.contains(&o) {
        return;
    }
    if why == Leaving::Asked && (m.pool.len() < 2 || world.is_hero(o)) {
        return;
    }
    let m = &mut world.party_state_mut().membership;
    m.pool.retain(|&p| p != o);
    m.records.remove(&o);
    crate::ai::tactics::party_tactics::PartyTactics::destroy(world, o); // 0x006A3710
    if let Some(h) = world.holdings_mut(o) {
        // `CCCreature::CreateBackpack` (0x006A29A0): a fresh private inventory, keeping equipped gear.
        h.inventory.clear();
        h.recipes.clear();
        h.purse = crate::world::state::object::Purse::default();
    }
    item_abilities::on_leave_pool(world, o);
}

/// A creature's destructor takes it out of the party while there is one (`CCCreature::~CCCreature` 0x006BAFE0, the
/// player's party at 0x006BB103-0x006BB112): `Remove(id, 1)` then `RemoveFromPartyPool(id, 1)` (CALLs at 0x006BB120 and
/// 0x006BB131), forced, so the sole member and the hero go too.
pub(crate) fn remove_destroyed(world: &mut World, o: u32) {
    if world.get(world.party()).is_none() {
        return;
    }
    world.with_installed_tables(|f| {
        let tables = f.tables;
        remove(f.world, tables, o, Leaving::Destroyed);
        remove_from_pool(f.world, o, Leaving::Destroyed);
    });
}

#[cfg(test)]
mod tests {
    use super::{AVAILABLE, inventory, set_follower_state};
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::state::object::ObjectType;

    #[test]
    fn pool_join_preserves_order_for_an_inventory_larger_than_the_inline_snapshot() {
        let (mut world, area) = world();
        let party = world.party();
        let follower = creature(&mut world, area, 1, Vec3::ZERO);
        let items: [u32; 34] = world.with_installed_tables(|f| {
            std::array::from_fn(|index| {
                let tag = format!("item{index}");
                let item = f.world.add(ObjectType::Item, &tag, "", area, Vec3::ZERO);
                let data = ItemData::of(&ItemTemplate {
                    stack: 1,
                    plot: index == 33,
                    ..Default::default()
                });
                f.world.insert_part(item, data);
                inventory::put_in(f, follower, item);
                item
            })
        });
        world.set_max_slots(party, 32);

        set_follower_state(&mut world, follower, AVAILABLE);

        let packed = world.backpack(party);
        assert_eq!(packed, items);
        assert_eq!(world.backpack_entries(party), 33);
        assert_eq!(world.max_slots(party), 32);
        assert!(world.holdings(follower).unwrap().inventory.is_empty());
    }

    /// The installed machine's tables for the talk-table tests: each `SetGender` asked of them, and whether they hold
    /// talk tables to order.
    struct TalkTables {
        asked: std::sync::Mutex<Vec<bool>>,
        holds: bool,
    }

    impl crate::world::game::Data for TalkTables {
        fn set_talk_gender(&self, female: bool) -> bool {
            self.asked.lock().unwrap().push(female);
            self.holds
        }
    }

    struct TalkHost(std::sync::Arc<TalkTables>);

    impl crate::scripting::delivery::ScriptHost for TalkHost {
        fn with(&self, run: &mut dyn FnMut(&mut dyn crate::scripting::events::Scripts, &dyn crate::world::game::Data)) {
            run(&mut crate::scripting::delivery::NoScripts, &*self.0);
        }
    }

    /// A world whose installed machine answers with `holds`, its hero the leader, and a woman beside it.
    fn talk_world(holds: bool) -> (crate::world::World, std::sync::Arc<TalkTables>, u32, u32) {
        let (mut w, area) = world();
        let tables = std::sync::Arc::new(TalkTables {
            asked: std::sync::Mutex::default(),
            holds,
        });
        w.set_script_host(std::sync::Arc::new(TalkHost(tables.clone())));
        let hero = w.hero();
        w.creature_data_mut(hero).identity.gender = 1;
        let woman = creature(&mut w, area, 0, Vec3::ZERO);
        w.creature_data_mut(woman).identity.gender = crate::gui::portrait::GENDER_FEMALE;
        (w, tables, hero, woman)
    }

    /// `ForScript_SetPartyLeader` (0x00636180) calls `CTlkTable::SetGender` (0x004E5CF0) inside itself (0x006361D5):
    /// the installed machine's tables are asked once for each call before it returns, a repeat of a gender too, and
    /// nothing is left told for a later frame to make a second time.
    #[test]
    fn set_party_leader_0x00636180_orders_the_hosts_talk_tables_inside_each_call() {
        let (mut w, tables, hero, woman) = talk_world(true);
        for (leader, asked) in [
            (woman, &[true][..]),
            (woman, &[true, true]),
            (hero, &[true, true, false]),
        ] {
            super::for_script_set_party_leader(&mut w, leader);
            assert_eq!(*tables.asked.lock().unwrap(), asked);
            assert_eq!(w.party_state().talk_female, asked.last().copied());
        }
        // An id naming no creature reaches no table (`JZ` at 0x00636199).
        super::for_script_set_party_leader(&mut w, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(tables.asked.lock().unwrap().len(), 3);
        assert!(w.told::<crate::game::party::TalkGender>().is_empty());
    }

    /// `CCCreature::SetGender` (0x006A68C0) orders the tables inside the call for the leader alone (0x006A68F5).
    #[test]
    fn the_leaders_set_gender_0x006a68c0_orders_the_hosts_talk_tables_inside_the_call() {
        let (mut w, tables, _, woman) = talk_world(true);
        crate::world::creature::setters::set_gender(&mut w, woman);
        assert!(tables.asked.lock().unwrap().is_empty(), "not the leader");
        super::set_leader(&mut w, woman);
        crate::world::creature::setters::set_gender(&mut w, woman);
        crate::world::creature::setters::set_gender(&mut w, woman);
        assert_eq!(*tables.asked.lock().unwrap(), [true, true]);
        assert!(w.told::<crate::game::party::TalkGender>().is_empty());
    }

    /// A machine without talk tables, and a world without a machine, order nothing: each call is told once, in order,
    /// for the host that holds the tables.
    #[test]
    fn a_call_no_installed_tables_took_is_told_once() {
        use crate::game::party::TalkGender;
        let (mut w, tables, hero, woman) = talk_world(false);
        super::for_script_set_party_leader(&mut w, woman);
        super::for_script_set_party_leader(&mut w, hero);
        assert_eq!(*tables.asked.lock().unwrap(), [true, false]);
        assert_eq!(w.told::<TalkGender>(), [TalkGender(true), TalkGender(false)]);

        let (mut w, area) = world();
        let woman = creature(&mut w, area, 0, Vec3::ZERO);
        w.creature_data_mut(woman).identity.gender = crate::gui::portrait::GENDER_FEMALE;
        super::for_script_set_party_leader(&mut w, woman);
        assert_eq!(w.told::<TalkGender>(), [TalkGender(true)]);
    }
}
