//! Script functions of the party (dev/plan.md, workstream 3): who is in it and who leads it, the
//! followers' states and approval, those who follow outside it, a creature's money and its
//! heartbeat. The party is the hero and the followers whose state is active; a follower's state,
//! sub-state and approval are kept on it (its `state`), who the player controls in the world.

use crate::math::Vec3;
pub(crate) mod flee;
pub mod follow;
pub mod item_abilities;
pub mod names;
pub mod selection;

use crate::game::commands::Location;
use crate::scripting::commands::{
    ADD_CREATURE_MONEY, ADD_NON_PARTY_FOLLOWER, ADD_TO_PARTY, ADJUST_FOLLOWER_APPROVAL, END_HEARTBEAT,
    GET_AUTO_LEVEL_FOLLOWERS, GET_CREATURE_MONEY, GET_FOLLOW_PARTY_LEADER, GET_FOLLOWER_APPROVAL,
    GET_FOLLOWER_SUB_STATE, GET_FOLLOWER_WOULD_BE_LOCATION, GET_MAIN_CONTROLLED, INIT_HEARTBEAT, IS_FOLLOWER_LOCKED,
    IS_PARTY_AI_ENABLED, REMOVE_FROM_PARTY, REMOVE_NON_PARTY_FOLLOWER, SET_CONTROLLABLE, SET_CREATURE_MONEY,
    SET_FOLLOW_PARTY_LEADER, SET_FOLLOWER_APPROVAL_DESCRIPTION, SET_FOLLOWER_APPROVAL_ENABLED, SET_FOLLOWER_LOCKED,
    SET_FOLLOWER_STATE, SET_FOLLOWER_SUB_STATE, SET_PARTY_LEADER, SET_PRIMARY_CONTROLLED,
};
use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::{HolderEffects, ObjectType, World};

/// script.ldf's `FOLLOWER_STATE_ACTIVE`, `_AVAILABLE` and `_LOCKEDACTIVE`.
pub(crate) const ACTIVE: i32 = 1;
pub(crate) const AVAILABLE: i32 = 2;
/// `FOLLOWER_STATE_UNAVAILABLE` and `_SUSPENDED`: out of the party, still in its pool.
pub(crate) const UNAVAILABLE: i32 = 3;
pub(crate) const SUSPENDED: i32 = 5;
pub(crate) const LOCKED_ACTIVE: i32 = 7;

/// Approval's range in the game's interface, -100 to 100.
const APPROVAL: i32 = 100;

/// Who the player has selected and controls, who leads, the creatures following outside the party,
/// and the follow's state (follow.rs).
#[derive(Clone, Debug)]
pub struct PartyData {
    /// The approval records a load found no creature for (a follower of an area not entered yet): kept as loaded and written
    /// again while still none has one (`restore_approval`, `approval_records`).
    pub approval_unplaced: Vec<(i32, (i32, i32, Option<u32>))>,
    /// #34: the selection (party +0x184), in the order selected; the controlled creature is its
    /// first (the observer 0x00637220), and `IsControlled` answers for any in it. Empty means
    /// nobody is controlled (the engine's -1), not the hero: the hero enters it by the new game's
    /// join (`join_new_game`) or the load's restore (`restore_selected`).
    pub selection: Vec<u32>,
    /// The selection changed since the app last asked: set wherever the selection is edited, taken by the app, which sends
    /// the interface its `SelectionChanged` message. The exe's observer of the selection (`CCParty::OnSelectionChanged`
    /// 0x00637220) runs on each change and ends by resetting the screens' selected character (0x00637430).
    pub selection_changed: bool,
    /// How many times `CCParty::SetSelection` (0x006368F0) has changed the selection: the host's music regions leave and
    /// enter again by it (the exe's loops over the old and the new first creature's triggers, 0x00636A1B and 0x00636B05),
    /// which a count of changes tells it without a flag it would have to take.
    pub selection_serial: u64,
    /// The creatures `CCCreature::RefreshInputEffectGroups` (0x0069F200) is to be run on, in order, until the host takes them
    /// ([`take_input_group_refreshes`]): `SetSelection`'s call for the creature it selected (CALL after 0x00636B05) and
    /// `RefreshPoolMemberState`'s for a pool member that is the controlled one (0x006BBDCB).
    pub input_group_refreshes: Vec<u32>,
    /// #34: the party's leader (+0x1E8), `SetPartyLeader`'s, apart from control (a switch of control
    /// leaves it); none for the hero, the first to join the party.
    pub leader: u32,
    /// `AddNonPartyFollower`'s, in order.
    pub non_party: Vec<u32>,
    /// The gender the talk tables were last ordered by `SetPartyLeader` (`CTlkTable::SetGender`, 0x006361D5): whether the new
    /// leader is female. None until it is called: the tables follow the hero's gender, as the campaign's load set them.
    pub talk_female: Option<bool>,
    /// The active party's order (+0x234), the order its members joined in: the active list keeps it, not the creatures'
    /// ids. The hero, ACTIVE until a state is set, is first where it is not here.
    pub joined: Vec<u32>,
    /// The pool's order (+0x244): a creature is appended when its first state is set (0x0063A020) and taken out with
    /// state 0 (0x0063B8B0). A save lists the pool in it (CCParty::WriteToSave 0x006347B8 after the active list); a
    /// creature whose entry was not seen (none in a fresh world) comes after these, by id.
    pub pooled: Vec<u32>,
    /// Each pool member's item abilities (the `CreatureAbilities` instance list, +0x168 of its stats; `item_abilities.rs`).
    pub item_abilities: std::collections::BTreeMap<u32, Vec<item_abilities::ItemInstance>>,
    /// #34: the party's HoldPositions (+0xA4, ToggleHoldPartyMessage 0x0062F1F0): the follow and
    /// its jumps stop while it is set, and the conversation's end places no one.
    pub hold: bool,
    /// The pack was found full at an add (+0x4A9): `CCParty`'s OnItemAdded sets it where the backpack's entries have reached
    /// its limit (0x006313DA), and the party's update takes it at its next half-second step, raising INVENTORY_FULL
    /// ([`follow::party_follow`]). Cleared by the party's construction (0x0063A8AD).
    pub inventory_full: bool,
    /// #34: the party's run/walk toggle (+0x4A8, ToggleRunWalk 0x0062EC60): whether the player's
    /// move orders run. A new party runs: the CCParty constructor (0x0063A3C0) writes 1 at 0x0063A8A6. A save
    /// keeps it as field 16294 `SavegamePartyRunInDriveMode` (written at 0x006347EC-0x006347FB), read back at
    /// 0x006380FD (`cmp al,1; sete cl`) and kept at the constructor's 1 where the field is absent (DAOLib
    /// dev/PARTY.md, "The run/walk toggle ..." 4d425e0; savegame.rs and capture.rs carry it).
    pub run: bool,
    /// #34: the follow's clock and sides (follow.rs).
    pub follow: crate::game::party::follow::FollowState,
    /// #34: how the creatures walking a path move, the host's to give each frame (follow.rs).
    pub motion: std::collections::HashMap<u32, crate::game::party::follow::Motion>,
    /// The follow's catch-up (creature +0xB0C, the movement controller's speed offset +0xDC): the metres a second a follower
    /// runs faster than its run speed, set when the follow gives it a move (`PartyFollow::SetCatchUp` 0x00760460) and cleared
    /// at the start of the next plan (`ResetCatchUp` 0x00760C60); the host adds it to the run speed (`GetSpeed` 0x00A63120).
    pub catch_up: std::collections::HashMap<u32, f32>,
    /// The creatures drawn in the camera's view (`IsObjectOnScreen` 0x007C4D20), the host's to give each frame.
    pub on_screen: std::collections::HashSet<u32>,
    /// The hero's names and the dog's (names.rs).
    pub names: names::PartyNames,
    /// The purses written since `CCParty::UpdateMemberGuiStats` (0x0062FD60) last looked, by the purse's owner
    /// ([`World::pack_of`]): each is the change byte (+0x5C) of an Inventory's Money attribute, which a write sets and the
    /// pass clears (0x0062FEB2).
    pub money_changed: std::collections::BTreeSet<u32>,
    /// Items taken out of a member and kept to be put back (the map at +0x434, `PartyStoredItem`; saved as 16288), by item id.
    pub stored_items: std::collections::BTreeMap<u32, selection::StoredItem>,
    /// The party's auto-level-up default (`AutoLevelDefault`, the bool at +0x84, saved as 16291; the engine reads 1 as true):
    /// what `GetAutoLevelFollowers` answers and a creature joining the pool again takes (0x0063A0C1). False in a new party
    /// (the constructor 0x0063A3C0).
    pub auto_level_default: bool,
    /// The quick bar's lock (`Party.QuickbarLocked`, a bool attribute of the party, saved as 16292), the quickbar movie's
    /// own setting (Quickbar.as writes and observes it); false in a new party (0x0063A3C0).
    pub quickbar_locked: bool,
    /// The quick bar's expansion (`Party.QuickbarExpandValue`, a float attribute, saved as 16310): the pixels the movie's
    /// handle is dragged past the 14 slots, which the movie writes back after every drag; 0.0 in a new party (0x0063A3C0).
    pub quickbar_expand: f32,
    /// The backpack's sort (`Party.BackpackSort`, the backpack location's +0x38, saved as 16299: 0 by type, 1 by name, 2
    /// newest first), which `SetBackpackSortMessage` sets through `CCParty::SetBackpackSort` (0x00630380); 0 in a new party
    /// (the location's constructor 0x007CAAE0).
    pub backpack_sort: i32,
}

impl Default for PartyData {
    fn default() -> Self {
        Self {
            approval_unplaced: Vec::new(),
            selection: Vec::new(),
            selection_changed: false,
            selection_serial: 0,
            input_group_refreshes: Vec::new(),
            leader: OBJECT_INVALID,
            non_party: Vec::new(),
            talk_female: None,
            joined: Vec::new(),
            pooled: Vec::new(),
            item_abilities: Default::default(),
            hold: false,
            inventory_full: false,
            run: true,
            follow: Default::default(),
            motion: Default::default(),
            catch_up: Default::default(),
            on_screen: Default::default(),
            names: Default::default(),
            money_changed: std::collections::BTreeSet::new(),
            stored_items: Default::default(),
            auto_level_default: false,
            quickbar_locked: false,
            quickbar_expand: 0.0,
            backpack_sort: 0,
        }
    }
}

/// Whether a creature has an entry in the party's follower map (the exe's party+0x2A8, which
/// holds the sub-state, the lock and follow-the-leader): a member of the pool, whose adder
/// (0x0063A020) makes the entries and whose erase (0x0063B8B0, SetFollowerState INVALID) drops
/// them (DAOLib dev/PARTY.md).
fn has_follower_entry(world: &World, o: u32) -> bool {
    in_pool(world, o)
}

/// `ScriptBackend::ForScript_SetFollowerSubState` (0x00632880): the follower map's entry of the creature (party+0x2A8, found
/// at 0x006328A7) has its sub-state (+4) made the value given, any int (0x006328D5); with no entry nothing is written and
/// none is made (0x006328C3). Called by the script command (0x0065EAB5) and by a creature's load (`CCCreature::LoadFromStruct`
/// 0x006BE980, 0x006BEC1B, after its follower state is restored, so a creature the save left outside the pool keeps none).
pub fn for_script_set_follower_sub_state(world: &mut World, o: u32, sub_state: i32) {
    if has_follower_entry(world, o)
        && let Some(c) = world.get_mut(o)
    {
        c.state.insert("follower_substate", sub_state); // 0x006328D5
    }
}

/// `ScriptBackend::ForScript_SetFollowerLocked` (0x00632950): the follower map's entry of the creature (party+0x2A8, found at
/// 0x00632977) has its locked byte (+8) made the flag given (0x006329A5); with no entry nothing is written and none is made
/// (0x00632993). Both callers pass a bool: the script command its int's `SETNZ` (0x0065EBA4), a creature's load
/// (`CCCreature::LoadFromStruct` 0x006BE980) its saved byte's (0x006BEC47, the CALL at 0x006BEC55, after its follower state is
/// restored).
pub fn for_script_set_follower_locked(world: &mut World, o: u32, locked: bool) {
    if has_follower_entry(world, o)
        && let Some(c) = world.get_mut(o)
    {
        c.state.insert("follower_locked", locked.into()); // 0x006329A5
    }
}

/// `ScriptBackend::ForScript_SetFollowPartyLeader` (0x00632A20): the follower map's entry of the creature (party+0x2A8, found
/// at 0x00632A47) has its follow-the-leader byte (+9) made the flag given (0x00632A75); with no entry nothing is written and
/// none is made (0x00632A63). Both callers pass a bool: the script command its int's non-zero, a creature's load
/// (`CCCreature::LoadFromStruct` 0x006BE980) its saved byte's (`SETNZ` at 0x006BEC7B, the CALL at 0x006BEC89, after its
/// follower state is restored).
pub fn for_script_set_follow_party_leader(world: &mut World, o: u32, follow: bool) {
    if has_follower_entry(world, o)
        && let Some(c) = world.get_mut(o)
    {
        c.state.insert("follow_party_leader", follow.into()); // 0x00632A75
    }
}

/// `ScriptBackend::ForScript_GetFollowPartyLeader` (0x00632A80): the follower map's entry of the creature (party+0x2A8, found
/// at 0x00632AAA) answers its follow-the-leader byte (+9, 0x00632AD4); with no entry, TRUE (`MOV BL,1` at 0x00632A92). Read by
/// the script command (0x0065EBC0) and by the follow's update (`PartyFollow::Update` 0x00760DC0).
pub fn for_script_get_follow_party_leader(world: &World, o: u32) -> bool {
    if !has_follower_entry(world, o) {
        return true; // 0x00632AE0
    }
    world
        .get(o)
        .and_then(|c| c.state.get("follow_party_leader"))
        .is_none_or(|&f| f != 0) // 0x00632AD4; an entry is made with it 1 (0x0063A0D5)
}

/// Whether a creature is in the party's pool (+0x244, `CCParty::IsInPartyPool` 0x006316F0): the hero, or a follower with a
/// state but INVALID (`pool`, without the walk of every object).
pub fn in_pool(world: &World, o: u32) -> bool {
    o == world.hero()
        || matches!(
            follower_state(world, o),
            ACTIVE | AVAILABLE | UNAVAILABLE | SUSPENDED | LOCKED_ACTIVE
        )
}

/// `CCPlayer::DestroyParty` (0x0069DDA0): each creature of the pool (a copy of the list at +0x244) deleted, the areas of
/// effect it owns first (its list +0xB9C, the ones `ReattachAreasOfEffect` 0x006B3070 carries with their owner), then the
/// party object itself (+0x58, deleted and the pointer cleared). An id that names no creature is passed over, as
/// `GetCreatureById` answering none is. With no party object (`GetParty` none, 0x0069DDDC) the pool is not walked: its
/// members are left, and there is no party to delete (0x0069DEEB).
pub fn destroy_party(world: &mut World) {
    let party = world.party();
    if world.get(party).is_none() {
        return;
    }
    for member in pool(world) {
        if !is_creature(world, member) {
            continue;
        }
        let owned: Vec<u32> = world
            .ids()
            .into_iter()
            .filter(|&a| {
                world
                    .get(a)
                    .and_then(|o| o.aoe.as_ref())
                    .is_some_and(|a| a.owner == member)
            })
            .collect();
        for aoe in owned {
            world.destroy(aoe);
        }
        world.destroy(member);
    }
    world.destroy(party);
}

/// #34: the follower map's values a new entry starts with (0x0063A0D5/0x0063A0D9: follow 1, locked
/// 0; the sub-state 0), and the tactics object a creature gets with it (0x0063A100) or loses with
/// it (0x006A3710): both made anew when a creature joins the pool and when it leaves it.
fn renew_follower_entry(world: &mut World, o: u32) {
    if let Some(c) = world.get_mut(o) {
        for key in ["follow_party_leader", "follower_substate", "follower_locked"] {
            c.state.remove(key);
        }
        crate::game::combat::tactics::fresh_tactics(&mut c.creature);
    }
}

fn is_creature(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|o| o.kind == ObjectType::Creature)
}

/// A creature's follower state; the hero's is ACTIVE until one is set (#240). The exe's hero is a member like any
/// other: its making makes it ACTIVE (`CreateHero` 0x0069D910's template load ends in `RestoreState` 0x006A8AC0, which gives a
/// hero outside the pool `SetFollowerState(hero, 1)` -> 0x00637560; an imported hero's party, `CreateHeroFromChargen`
/// 0x0069DF10, called only by `ImportHeroFromSave` at 0x006D19E4, does it at 0x0069E015 where the record did not), and a
/// script's `SetFollowerState(hero, UNAVAILABLE)` takes it out of the active party (+0x234) through 0x006377E0, as the
/// Fade (`arl300pt_fade.nss`:87-229) and Fort Drakon's rescue (`denpt_captured.nss`:463) do (DAOLib dev/PARTY.md, "The
/// Fade's UNAVAILABLE hero" and 717). A save keeps the hero's state as any creature's (SavegamePartyMembers 16203).
///
/// `ScriptBackend::ForScript_GetFollowerState` (0x00632810): the party's follower map (+0x2A8) entry for the id, 0
/// (FOLLOWER_STATE_INVALID) where the map is empty (0x00632817) or holds no entry for it (0x0063284F). With no hero
/// there is no hero's entry: OBJECT_INVALID is 0 like any id the map lacks.
pub fn follower_state(world: &World, o: u32) -> i32 {
    let saved = world.get(o).and_then(|o| o.state.get("follower_state")).copied();
    match saved {
        Some(s) => s,
        None if o == world.hero() && o != OBJECT_INVALID => ACTIVE,
        None => 0,
    }
}

/// Whether a creature is in the player's party (`CCParty::IsInParty` 0x00631830): active in it (the hero too, by its follower state). A non-party follower
/// (party +0x260) given ACTIVE is in the pool only: `CCParty::Add` (0x00637560) refuses it the active list.
pub(crate) fn in_party(world: &World, o: u32) -> bool {
    matches!(follower_state(world, o), ACTIVE | LOCKED_ACTIVE) && !is_non_party_follower(world, o)
}

/// `CCCreature::GetParty` (0x006A2CC0): the client's party object (`g_clientExoApp`+0xD0, its +0x58), none where the
/// world has no party (the JZ at 0x006A2CCD, 0 answered). Whether it has members is not asked.
pub fn get_party(world: &World) -> Option<u32> {
    let party = world.party();
    world.get(party).is_some().then_some(party)
}

/// `CCCreature::IsActivePartyMember` (0x006A2CE0): false with no party (`GetParty` 0x006A2CC0 answering 0, the JZ at
/// 0x006A2CEA: a world whose party object is gone), else whether the party's `IsInParty` (0x00631830) answers 1 for the
/// creature's id ([`in_party`]).
pub fn is_active_party_member(world: &World, o: u32) -> bool {
    world.get(world.party()).is_some() && in_party(world, o)
}

/// `CCCreature::IsPickable` (0x006BA810, the creature's slot 0x190): its interactive byte (+0x42C) with no stealth (+0x7F0), or
/// else the cached in-party byte (+0x4F8, [`in_party`]): a stealthed or non-interactive party member is still pickable
/// (the second test, 0x006BA822 to 0x006BA82F). The rule is [`crate::gui::floaty_stats::is_pickable`]'s; this reads its inputs.
pub fn is_pickable(world: &World, o: u32) -> bool {
    let Some(obj) = world.get(o) else { return false };
    let interactive = obj.state.get("interactive").copied().unwrap_or(1) != 0;
    let stealth = obj.state.get("stealth").copied().unwrap_or(0) != 0;
    crate::gui::floaty_stats::is_pickable(interactive, stealth, in_party(world, o))
}

/// `CCParty::IsNonPartyFollower` (0x00631870): whether the non-party followers' list (party +0x260, `AddNonPartyFollower`)
/// holds the id, a comparison of ids alone (`Core::VectorContains` 0x008663A0).
pub fn is_non_party_follower(world: &World, o: u32) -> bool {
    world.party_state.non_party.contains(&o)
}

/// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): the controlled creature (`GetControlledCreature` 0x005D5CC0,
/// a creature alone), its area id (+0x254, `GetControlledCreatureAreaId` 0x005D5CD0) and that id as an area
/// (`GetAreaById` 0x005D5960: an object of the area type, else null). None where any of them is missing.
pub fn get_controlled_creature_area(world: &World) -> Option<u32> {
    world
        .get(controlled(world))
        .filter(|c| c.kind == crate::world::ObjectType::Creature)
        .map(|c| c.area)
        .filter(|&a| world.get(a).is_some_and(|o| o.kind == crate::world::ObjectType::Area))
}

/// `ScriptBackend::GetControlledArea` (0x0062FD10): the controlled creature's area, none with an empty party list (the
/// active list's `JZ`s at 0x0062FD19 and 0x0062FD26), no such creature (`GetCreatureById` 0x005D58C0, a creature alone:
/// `JZ` at 0x0062FD4A) or a creature in no area (`CCObject::Area` 0x00695180, the tail jump at 0x0062FD51: [`World::area`]).
/// The exe answers 0 for each, and the script commands then do nothing.
pub fn get_controlled_area(world: &World) -> Option<u32> {
    if members(world).is_empty() {
        return None;
    }
    let creature = controlled(world);
    world
        .get(creature)
        .filter(|c| c.kind == crate::world::ObjectType::Creature)?; // CALL 0x005D58C0 at 0x0062FD43
    world.area(creature) // JMP 0x00695180 at 0x0062FD51
}

/// The party in the order its members joined: the active list (+0x234), which `CCParty::Add` and `Remove` keep as states
/// change ([`note_joined`]), read as it stands, as `CCParty`'s own readers walk it (`FindMemberWithinRange2D` 0x00630120)
/// and not by a search of the world; the hero first where it is in the party by its state and has not joined by one.
pub fn members(world: &World) -> Vec<u32> {
    let hero = world.hero();
    let joined = &world.party_state.joined;
    let mut found: Vec<u32> = joined.iter().copied().filter(|&o| in_party(world, o)).collect();
    if !joined.contains(&hero) && in_party(world, hero) {
        found.insert(0, hero);
    }
    found
}

/// The pool's order kept as states are set (0x0063A020 appends, 0x0063B8B0 removes).
fn note_pooled(world: &mut World, o: u32) {
    let in_pool = in_pool(world, o);
    let pooled = &mut world.party_state.pooled;
    match pooled.iter().position(|p| *p == o) {
        Some(at) if !in_pool => {
            pooled.remove(at);
        }
        None if in_pool => pooled.push(o),
        _ => {}
    }
}

/// The active list's order kept as a creature's state changes: where it joins the active party it goes in by `CCParty::Add`'s
/// rule ([`join_at`]), taken out where it leaves it (`CCParty::Remove`).
fn note_joined(world: &mut World, o: u32) {
    world.party_state.joined.retain(|j| *j != o);
    if in_party(world, o) {
        // The exe's hero is in the list from its making (the first to join the empty list, index 0): it is put there before
        // another's place is found, so a join at the head (0x00637678, `InsertAt` 0) goes before the hero too.
        let hero = world.hero();
        if o != hero && !world.party_state.joined.contains(&hero) && in_party(world, hero) {
            world.party_state.joined.insert(0, hero);
        }
        let at = join_at(world, o); // `SetFollowerState` calls Add at 0x0063B9E1
        world.party_state.joined.insert(at, o);
    }
}

/// Where `CCParty::Add` (0x006375E9) puts a creature in the active list: at the head for a creature whose CharType (+0x7D4,
/// [`crate::world::NO_CHAR_TYPE`] where none is set) is 1 or that is the leader, at the end for CharType 0, else before the first member whose CharType
/// is higher, at the end where none is. A listed id with no creature behind it is passed over, never the one to go before
/// (`00637643 TEST EAX,EAX / JZ 0x00637653`).
///
/// The rest of `CCParty::Add` is `Functions::set_follower_state`'s join. Its slot 0x18C on the creature (0x006377A2) is
/// `CCObject::UpdatePlotMarker` (0x006979A0), whose icon [`crate::interface::floaty::FloatyLayer::markers`] gives again as
/// membership changes. Not ported, having no reader in what Paragon has of the exe: the creature's +0xBDC, which takes
/// the party's +0x1E0 (0x006375C6: a constructor argument of `CCParty`, stored at 0x0063A966; `Remove` writes -1 at
/// 0x006378A1), and the party's `PartyMemberRecord` list (+0x214, 0x006376C0 to 0x00637746: one record of 0x28 bytes for
/// each creature id that ever joined, the id and zeroes, `PartyMemberRecord` 0x0062EA80), which only the constructor
/// (0x0063A6B3), the copy (0x00639B3E) and the destructor (0x0063BC57) are otherwise seen to touch.
fn join_at(world: &World, o: u32) -> usize {
    // None for an id `GetCreatureById` (0x005D58C0) finds nothing for.
    let rank = |id: u32| {
        world.get(id).map(|c| {
            c.state
                .get(crate::world::CHAR_TYPE)
                .map_or(crate::world::NO_CHAR_TYPE, |r| *r & 0xFF)
        })
    };
    let joined = &world.party_state.joined;
    match rank(o).unwrap_or(0xFF) {
        1 => 0,
        _ if o == leader(world) => 0,
        0 => joined.len(),
        r => joined
            .iter()
            .position(|&m| rank(m).is_some_and(|m| m > r))
            .unwrap_or(joined.len()),
    }
}

/// The party pool, the hero first: every follower with a state, UNAVAILABLE (3) and SUSPENDED (5)
/// ones too. Read in the exe: the follower-state setter (0x0063B9A0) adds a creature to the pool
/// (FUN_0063a020, the backend's list at +0x244 that GetPartyPoolList answers) for any state but
/// INVALID and takes it out only for INVALID (FUN_0063b8b0). bhm100tr_jowan_caught finds Jowan and
/// Lily, set UNAVAILABLE in the basement, by Party_GetFollowerByTag's walk of this list.
pub fn pool(world: &World) -> Vec<u32> {
    with_states(world, &[ACTIVE, AVAILABLE, UNAVAILABLE, SUSPENDED, LOCKED_ACTIVE])
}

/// The objects that go with the party from area to area: the pool (party+0x244) and the hero, which is what
/// `GameModeLoading::RemovePartyFromArea` 0x006C8720 takes out of the old area and `PlaceParty` 0x006C73C0 places. A
/// non-party follower (party+0x260) is never in the pool (`AddNonPartyFollower` 0x006342E0 refuses a pool member), so it
/// stays in its area and is saved with that area's creatures (`CCCreature::SaveToStruct` 0x006B2470 writes its non-party
/// byte 0x3F97, `IsNonPartyFollower` 0x00631870).
pub fn travelling(world: &World) -> Vec<u32> {
    let mut all = pool(world);
    all.push(world.hero());
    all
}

/// The party and the hero in the area entered: the hero's and each member's area becomes it (each added to the area's
/// object lists, the call at 0x00682483 of 0x00682420), and the AI levels are worked out again.
pub fn adopt_party(world: &mut World, area: u32) {
    for m in travelling(world) {
        crate::world::add_to_object_lists(world, m, area); // CALL 0x00682420 at 0x00682483
    }
    update_all_ai_levels(world);
}

fn with_states(world: &World, states: &[i32]) -> Vec<u32> {
    let hero = world.hero();
    // Only a creature has a follower state (`SetFollowerState` takes a creature), and the pass over the objects is made by each
    // creature's update through the idle twitch, so the others are not asked.
    let mut found: Vec<u32> = world
        .objects
        .iter()
        .filter(|(_, x)| x.kind == crate::world::ObjectType::Creature)
        .map(|(&o, _)| o)
        .filter(|&o| o != hero && states.contains(&follower_state(world, o)))
        .collect();
    let pooled = &world.party_state.pooled;
    found.sort_by_key(|o| (pooled.iter().position(|p| p == o).unwrap_or(usize::MAX), *o));
    // The hero is in the pool always (INVALID is refused for it, 0x0063B8B0), in the active party by its state.
    if states.contains(&follower_state(world, hero)) {
        found.insert(0, hero);
    }
    found
}

// #34: control and selection, as lib-agent-2 read the exe (DAOLib dev/PARTY.md, "Control and
// selection, as the engine runs it", 2026-10-18): the selection is a list on the party (+0x184);
// control is its first entry, derived on every change (CCParty::SetSelection 0x006368F0 and its
// observer 0x00637220); the leader (+0x1E8) is apart and doesn't move with a switch. SetSelection
// takes any creature, in the party or not (SetPrimaryControlled's). A switch gives the new
// controlled creature AI level 4 and the old one 3 (2 in a fight) through
// CCCreature::UpdateAILevel, keeps both command queues, and focuses the camera (the host's).
// EVENT_TYPE_ON_SELECT (89) comes only from a click's select (Party::Select 0x00639E50). The
// selection is replaced where the engine replaces it: the controlled creature leaving the active
// party (0x006377E0: the first active member made the selection), a selected one dying (Deselect
// 0x00639DB0), made uncontrollable (0x00636C00).
// Departures: a destroyed creature drops out when the selection is read. An empty selection is the
// engine's: nobody controlled (-1), no hero in its place (lib-agent-2, 2026-10-19,
// scratch/lib-agent-2-sel-start.md: the selection starts as [hero] at a new game's join, the hero's
// SetFollowerState(hero, ACTIVE) -> 0x00637560 -> SetSelection 0x006376BB (`RestoreState` 0x006A8AC0 as the hero is made;
// 0x0069E015 in `CreateHeroFromChargen` 0x0069DF10 is the import's alone, its one caller 0x006D19E4), and at a load
// as the saved SavegameSelectedCharacter, 0x00638560 from 0x006C8276).

/// script.ldf's `EVENT_TYPE_ON_SELECT`.
pub const ON_SELECT: i32 = 89;
/// The party's group id (party+0x1E4, what a creature added to the active party takes): GROUP_PC,
/// 0, from CCParty's constructor (0x0063A3C0), never changed.
pub const PARTY_GROUP: i32 = 0;
/// `CSERVERAIMASTER_AI_LEVEL_*` of the chooser: very high for the controlled, normal for a party member.
const AI_CONTROLLED: i32 = 4;
const AI_MEMBER: i32 = 3;

/// The selection as it stands: the selected creatures that still exist, in the order selected;
/// empty where none is (nobody controlled).
pub fn selection(world: &World) -> Vec<u32> {
    world
        .party_state
        .selection
        .iter()
        .copied()
        .filter(|&o| is_creature(world, o))
        .collect()
}

/// The creature the player controls (`GetMainControlled`, the observer's CCPlayer+0x5C 0x00637329; `ControlledCreatureId` 0x00606F10,
/// -1 with no client app, reads the same):
/// the selection's first, OBJECT_INVALID (the engine's -1) where none is selected. It is the party
/// follow's leader.
pub fn controlled(world: &World) -> u32 {
    selection(world).first().copied().unwrap_or(OBJECT_INVALID)
}

/// What `CCParty::WriteToSave` (0x006343A0) writes of the party itself into the save's party struct. The inventory's part
/// (the call through slot 0x68 of +0x20C at 0x006346A6) and the plot manager's (`PlotManager::WriteToSave` 0x0075CE00 at
/// 0x00634688) are their own functions'.
#[derive(Clone, Debug, PartialEq)]
pub struct PartyWritten {
    /// The pool list (0x3F4C), the creatures to write in its order: the active party (+0x234) as it stands, then the
    /// pool's (+0x244) that are not in the active party (`Core::VectorContains` at 0x0063457D); the hero in neither pass
    /// (0x006344A0, 0x00634553), and an id that names no object passed over (0x006344D5, 0x006345B7).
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
    /// The approval list (0x3F93, +0x300), each record's follower (0x3F94), approval (0x3F95) and description (0x3FA9).
    pub approval: Vec<(i32, i32, Option<u32>)>,
    /// The stored items (0x3FA0, the map at +0x434) in the map's key order: the item (0x3F9C) and its owner, slot and
    /// weapon set (0x3F9D to 0x3F9F).
    pub stored_items: Vec<(u32, selection::StoredItem)>,
    /// The new-item list (0x3FA2, each id 0x3FA1): the backpack location's items (inventory +8) whose newly-acquired byte
    /// (+0x620) is set, in the location's order (0x00634BAE), then the second location's (+0x18, the plot items) the same
    /// way (0x00634C70).
    pub new_items: Vec<u32>,
}

/// `CCParty::WriteToSave` (0x006343A0): the party as the save's party struct takes it ([`PartyWritten`]).
///
/// Left, as the game cannot reach them or Paragon has no such thing: the list's size of the pool's count less one
/// (0x0063445F) is the pool without the hero, which is always in it ([`in_pool`]); the resize to 0 first (0x00634418)
/// clears a list the exe reuses and Paragon makes new each time; the save interface taken of each creature before its
/// write (slot 0x10 at 0x006344F8, 0x006345DA) is the exe's dispatch, the host writing the creature itself.
pub fn write_to_save(world: &World) -> PartyWritten {
    let hero = world.hero();
    let active = members_in_order(world);
    let pool: Vec<u32> = active
        .iter()
        .copied()
        .chain(pool(world).into_iter().filter(|m| !active.contains(m)))
        .filter(|&m| m != hero && world.get(m).is_some())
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
        approval: approval_records(world),
        stored_items: world.party_state.stored_items.iter().map(|(&i, s)| (i, *s)).collect(),
        new_items: newly_acquired(false).chain(newly_acquired(true)).collect(),
    }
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

/// A new game's join: the hero made ACTIVE (`SetFollowerState(hero, 1)` -> 0x00637560, which the hero's making runs in
/// `RestoreState` 0x006A8AC0; `CreateHeroFromChargen` 0x0069DF10's at 0x0069E015 is an import's alone, its one caller
/// `ImportHeroFromSave` at 0x006D19E4, not creation's end), and into the empty active party the first member to join
/// becomes the leader and
/// the selection (0x006376A3, SetSelection 0x006376BB). Paragon's hero is ACTIVE from its creation (`follower_state`'s
/// default; a script may make it UNAVAILABLE as the Fade does, `arl300pt_fade.nss`:87-229, and the selection then
/// moves to the first active member by 0x006377E0: DAOLib dev/PARTY.md, "Q1 start of the selection" and 4d425e0), so
/// the join is what is left of it.
pub fn join_new_game(world: &mut World) {
    let hero = world.hero();
    world.party_state.leader = hero;
    set_selection(world, hero, false);
}

/// A load's restore of the selected character (0x00638560, from 0x006C8276 after the party is
/// placed): SetSelection(saved) unless it is -1, with no controllable or alive test; a saved -1
/// leaves what the roster's joins selected. The leader is `SavegamePartyLeader`'s, given to
/// `ForScript_SetPartyLeader` as a script's is (`CCParty::Load`, 0x00637ED3-0x00637EDD): an id naming no creature
/// changes nothing, and the talk table follows the restored leader's gender.
pub fn restore_selected(world: &mut World, saved: u32, leader: u32) {
    for_script_set_party_leader(world, leader); // CALL 0x00636180 at 0x00637EDD
    if saved != OBJECT_INVALID {
        set_selection(world, saved, false);
    }
}

/// The party's leader (`GetPartyLeader`, party+0x1E8): `SetPartyLeader`'s while it exists, else
/// the hero, the first member to join the empty party (0x006376A3). A switch of control leaves it
/// (0x006368F0 only compares it: the party-rules reading of #34).
pub fn leader(world: &World) -> u32 {
    let l = world.party_state.leader;
    if world.get(l).is_some() { l } else { world.hero() }
}

/// The active party in its order (+0x234): the order its members joined in, as `SetPartyLeader` last moved the leader to
/// its head (`ForScript_SetPartyLeader`, 0x00636180: the stored list is reordered once, at the call, by [`set_leader`]; it
/// is not derived from the leader afterwards), so `members` is already in it.
pub fn members_in_order(world: &World) -> Vec<u32> {
    members(world)
}

/// The leader's part of `ForScript_SetPartyLeader` (0x00636180) for a creature found: it is the leader (0x006361AF), and
/// where it is in the active party and not first, it is taken out of the list and put at index 0 ([`move_to_front`]), once:
/// the order stays as it is left, so the creature it displaced keeps the slot after it, and later joins and leaves act on
/// that list. The creature test and the talk table's gender (0x00636199, 0x006361D5) are [`for_script_set_party_leader`]'s,
/// which the script command and a load go through.
pub fn set_leader(world: &mut World, o: u32) {
    world.party_state.leader = o;
    move_to_front(world, o);
}

/// `ScriptBackend::ForScript_SetPartyLeader` (0x00636180), the script command's (0x0066135A) and a load's (`CCParty::Load`,
/// 0x00637EDD): only an id naming a creature does anything (`GetCreatureById`, `JZ` at 0x00636199), in the active party or
/// not. It is made the leader (slot +0x54 on +0x1E8, 0x006361AF) and moved to the head of the active list ([`set_leader`],
/// 0x006361E7-0x0063622D), and the talk table is ordered by its gender, female for 2 (`CMP [EAX + 0x50], 2` at 0x006361B7,
/// `CTlkTable::SetGender` 0x006361D5). The rebuilds after a move (`RebuildSelectedCreatures` 0x00636234, `RebuildBar`
/// 0x0063623B) refill caches Paragon does not keep ([`move_to_front`]); the range check and the empty-list default
/// (0x00636205, 0x0063620F) cannot be met once `VectorContains` has found the id.
pub fn for_script_set_party_leader(world: &mut World, o: u32) {
    if !is_creature(world, o) {
        return; // JZ at 0x00636199
    }
    set_leader(world, o);
    let female = world.get(o).and_then(|c| c.state.get("gender")).copied() == Some(crate::gui::portrait::GENDER_FEMALE); // 0x006361B7
    world.party_state.talk_female = Some(female); // CALL 0x004E5CF0 at 0x006361D5
}

/// The leader moved to the head of the active party's stored list, where it is in it and not already first
/// (`ForScript_SetPartyLeader` 0x00636180: `VectorContains`, then `VectorRemoveValue` and `InsertAt(0)` at 0x00636214-0x00636216).
/// `RebuildSelectedCreatures` (0x00635B40, `FillSelectedCreatures` over the selection) and `RebuildBar` (0x00635B60, the
/// bar from the party) refill what Paragon reads from the selection and `members_in_order` as it asks, so nothing is
/// kept to refill.
fn move_to_front(world: &mut World, leader: u32) {
    let mut order = members(world);
    if order.first() != Some(&leader) && order.contains(&leader) {
        order.retain(|&o| o != leader);
        order.insert(0, leader);
        // Every member in the list, the hero too, so the order given is the one `members` reads.
        world.party_state.joined = order;
    }
}

/// The state key of `SetAILevel`'s lock (creature +0x2B4, DAOLib dev/PARTY.md:525 and
/// dev/script_commands/objects.md): any level but -1 pins the one set until a -1.
pub(crate) const AI_LOCK: &str = "ai_level_lock";
/// The state key of what the model holder stores at +0x150 (lib-agent-2's band reading, dev/PARTY.md): the level of
/// detail the camera-distance band it was handed draws ([`set_band`]). Absent for none (-1), else 0, 2 or 3; 1 only as
/// band 1 kept where no level of its row is free (0x00A5D5D0, 0x00A5D606).
pub(crate) const AI_BAND: &str = "ai_band";

/// What the band adds to the chooser's base (0x007C49B0, [C]): band 0 +2, band 2 +1, the others 0.
fn band_bonus(band: Option<i32>) -> i32 {
    match band {
        Some(0) => 2,
        Some(2) => 1,
        _ => 0,
    }
}

/// 0x007C49B0(creature, base): a dead creature gets `base - 1` with no band read; any other the base and the band's
/// bonus; clamped to 0..4.
fn banded(world: &World, o: u32, base: i32) -> i32 {
    let band = world.get(o).and_then(|c| c.state.get(AI_BAND).copied());
    let n = if world.creature_dead(o) {
        base - 1
    } else {
        base + band_bonus(band)
    };
    n.clamp(0, 4)
}

/// The level `UpdateAILevel` (0x006A53E0, DAOLib dev/PARTY.md:519, lib-agent-2's note of 2026-10-23) chooses, its tests
/// in this order [C 0x006A53EB..0x006A5481]: the controlled creature 4; a creature in combat 0x007C49B0(self, 2), 2..4
/// (before the party and area tests: a member or a creature of another area in combat is not 3 or -1); an active
/// party member 3; a creature in the controlled creature's area 0x007C49B0(self, 1), 1..3; else -1 (in no list: never
/// updated). With nobody controlled the area test fails.
pub fn chosen_ai_level(world: &World, o: u32) -> i32 {
    let Some(c) = world.get(o) else { return -1 };
    if o == controlled(world) {
        return AI_CONTROLLED;
    }
    if c.state.get("combat_state").is_some_and(|s| *s != 0) {
        return banded(world, o, 2);
    }
    if in_party(world, o) {
        return AI_MEMBER;
    }
    if world.get(controlled(world)).is_some_and(|there| there.area == c.area) {
        return banded(world, o, 1);
    }
    -1
}

/// A creature's AI level as the exe keeps it (+0x2B0): what `UpdateAILevel` last stored, or what a script pinned; -1
/// where none has (the constructor's).
pub fn ai_level(world: &World, o: u32) -> i32 {
    world
        .get(o)
        .and_then(|c| c.state.get("ai_level").copied())
        .unwrap_or(-1)
}

/// Whether the engine updates a creature at all: not at level -1 (no commands, no perception;
/// PARTY.md:525).
pub fn updated(world: &World, o: u32) -> bool {
    ai_level(world, o) >= 0
}

/// `UpdateAILevel` run (CCCreature slot 85) for a creature, from where the engine runs it: SetLocation (0x00696F90:
/// `World::place`), SetCombatState (0x006AE0A0), a change of control (0x0069D540) and the party code (0x006378F8), a
/// band change (0x0069F180) [I: the callers are not exhaustive]. The chosen level goes through
/// `ForScript_SetAILevel` (CALL 0x006A5481), which keeps a script's pin, the level held and a -1's clear
/// ([`for_script_set_ai_level`]). Not a creature: nothing.
pub fn update_ai_level(world: &mut World, o: u32) {
    if !is_creature(world, o) {
        return;
    }
    let level = chosen_ai_level(world, o);
    for_script_set_ai_level(world, o, level); // CALL 0x006A5481
}

/// `AIMaster::SetAILevel` (0x0064B400): a level above 4, -1 included (an unsigned compare, 0x0064B40C), changes nothing.
/// Else the object is cleared from the level it holds ([`clear_ai_level`], the CALL at 0x0064B420, made whenever +0x2B0 is
/// not -1) and `LevelList::AddUnique` (0x0064B2B0) appends it to the new level's (`push_back`), +0x2B0 then holding it.
/// There is no test of the level already held: set again, the object goes to the end of its list. So a turn that changes
/// another object's level moves it in the pass under way: taken from a list the pass has yet to walk, or put at the end of
/// one. The guards against the level held and the pin are `ForScript_SetAILevel`'s ([`for_script_set_ai_level`]).
pub(crate) fn store_ai_level(world: &mut World, o: u32, level: i32) {
    if !(0..=MAX_AI_LEVEL).contains(&level) {
        return;
    }
    clear_ai_level(world, o); // CALL 0x0064B420
    if world.get(o).is_none() {
        return;
    }
    world.slice.move_level(o, -1, level);
    ccobject_set_ai_level(world, o, level); // slot 0x150, CALL EAX at 0x0064B467
}

/// `CCObject::SetAILevel` (0x00699FC0, vtable slot 0x150, which every object class inherits): the level stored in +0x2B0
/// as given, whatever its value, with no list touched and no lock read. `AIMaster::SetAILevel` ([`store_ai_level`]) and
/// `ClearAILevel` ([`clear_ai_level`]) store through it after moving the lists; the instance read (`CCObject::ReadFields`,
/// CALL at 0x0069B18B) calls it alone.
///
/// After that lone call the object is in no list for the level it now holds (nor off the one it was in), until
/// `AIMaster::SetAILevel` or `ClearAILevel` next moves it: nothing in the frame lists an object (`ai_slice::begin_frame`).
pub(crate) fn ccobject_set_ai_level(world: &mut World, o: u32, level: i32) {
    if let Some(c) = world.get_mut(o) {
        c.state.insert("ai_level", level); // MOV [ECX + 0x2B0], EAX at 0x00699FC4
    }
}

/// The AI level any object holds (`CCObject` +0x2B0): a creature's [`ai_level`]; a placeable, a trigger and an area of
/// effect hold 0 from their making (`AIMaster::SetAILevel(this, 0)` in `CCPlaceable::InitFields` at 0x0074EF7A,
/// `CCTrigger::CCTrigger` at 0x0079B20B, `CCAreaOfEffectObject::CCAreaOfEffectObject` at 0x007E6085) until a script sets
/// another or it is cleared; any other object -1. An object not in the world: -1.
pub(crate) fn held_ai_level(world: &World, o: u32) -> i32 {
    let Some(c) = world.get(o) else { return -1 };
    let made = match c.kind {
        ObjectType::Placeable | ObjectType::Trigger | ObjectType::AreaOfEffect => 0,
        _ => -1,
    };
    c.state.get("ai_level").copied().unwrap_or(made)
}

/// The highest AI level a list exists for (`AIMaster::SetAILevel` 0x0064B400 takes 0..=4: `CMP EDI, 4; JA` at 0x0064B40C).
const MAX_AI_LEVEL: i32 = 4;

/// `AIMaster::ClearAILevel` (0x0064B240): an object at a level of 0..=4 (`CMP ESI, 4; JA` at 0x0064B24D) is erased from
/// that level's list (`LevelList::Remove` 0x0064B210, the rest keeping their order and the list's cursor +0x10 where it is)
/// and stores -1 (slot 0x150 with -1, 0x0064B277); any other held level changes nothing.
pub(crate) fn clear_ai_level(world: &mut World, o: u32) {
    let held = held_ai_level(world, o); // +0x2B0, read at 0x0064B247
    if !(0..=MAX_AI_LEVEL).contains(&held) {
        return;
    }
    world.slice.move_level(o, held, -1);
    ccobject_set_ai_level(world, o, -1); // slot 0x150, 0x0064B277
}

/// The objects of an area in the order of its object list (+0x694, [`crate::world::creature::area_by_x`]), the area itself
/// not among them (it is not in its own list).
fn objects_of_area(world: &World, area: u32) -> Vec<u32> {
    crate::world::creature::area_by_x(world, area)
        .into_iter()
        .filter(|&id| world.get(id).is_some_and(|o| o.kind != ObjectType::Area))
        .collect()
}

/// `CCArea::SetCurrent(area, current)` (0x006880E0), the new area's with `true` and the old one's with `false`, for the part the script world holds: each object of the area is asked
/// through slot 0xA4 (`CCObject::RequestAILevelUpdate` 0x00695170, which runs slot 0x154, `UpdateAILevel`), in the
/// list's order, whichever the flag is, slot 0xA4 taking and dropping it (the loop at 0x006880E0 over +0x694). Its other effects are the host's, which shows the area the controlled
/// creature is in (the explored map made current, the reverb presets, the portraits, the minimap's texture); the party's
/// byte +0x4AB it clears (0x006880E0) is written there and in the party's constructor and read nowhere (the stored
/// decompiles name no reader). Called by `CCPlayer::SetControlled` (0x0069D540), by `CCArea::RemoveObject` (0x0068B050) as the
/// controlled creature leaves the area, and by `CCArea::AddObject` (0x0068BF90, at 0x0068C0CE) as it is added to one.
pub(crate) fn set_current(world: &mut World, area: u32) {
    for o in objects_of_area(world, area) {
        request_ai_level_update(world, o); // slot 0xA4
    }
}

/// `CCObject::RequestAILevelUpdate` (0x00695170, slot 0xA4, its argument dropped): the object's own `UpdateAILevel`, slot
/// 0x154 (`CALL EDX` at 0x00695178): a creature's `CCCreature::UpdateAILevel` 0x006A53E0 ([`update_ai_level`]), a
/// placeable's `CCPlaceable::UpdateAILevel` 0x0074D840 ([`crate::world::objects::placeables::update_ai_level`]); any other
/// class's slot is `Stub::NoOp` (0x005BDCF0), so nothing.
pub(crate) fn request_ai_level_update(world: &mut World, o: u32) {
    match world.get(o).map(|c| c.kind) {
        Some(ObjectType::Creature) => update_ai_level(world, o),
        Some(ObjectType::Placeable) => crate::world::objects::placeables::update_ai_level(world, o),
        _ => {}
    }
}

/// `UpdateAILevel` for every creature: an area load or a change of the controlled creature's area (the exe's show/hide
/// pass 0x006AA890 and the full band pass of an area load, which run it).
pub fn update_all_ai_levels(world: &mut World) {
    for o in world.ids() {
        update_ai_level(world, o);
    }
}

/// `SetAILevel` (command 222, `ScriptCommand::SETAILEVEL` 0x00659E40), on the object `GetObjectById` finds (0x00659E80): -1
/// clears the lock (+0x2B4, 0x00659E9E) and runs the object's own `UpdateAILevel` (slot 0x154, `CALL EDX` at 0x00659EA8:
/// [`request_ai_level_update`], a creature's or a placeable's, nothing for another class). Any other value goes through `ForScript_SetAILevel` (0x0064B480) and the lock is
/// then set whatever it answered: it does nothing while the lock is already set (a second pin is ignored), nothing for
/// the level already held, and `AIMaster::SetAILevel` (0x0064B400) takes only 0..=4 (an unsigned compare: another
/// value stores nothing, though the lock is set). The exe's five level lists are this stored level
/// (`LevelList::AddUnique` 0x0064B2B0, `Remove` 0x0064B210, `ClearAILevel` 0x0064B240 are the store and its undo).
pub fn set_ai_level(world: &mut World, o: u32, level: i32) {
    if world.object(o).is_none() {
        return; // JZ at 0x00659E89
    }
    let Some(c) = world.get_mut(o) else { return };
    if level == -1 {
        c.state.insert(AI_LOCK, 0); // 0x00659E9E
        request_ai_level_update(world, o); // slot 0x154, CALL EDX at 0x00659EA8
        return;
    }
    for_script_set_ai_level(world, o, level); // CALL 0x0064B480 at 0x00659EC0
    if let Some(c) = world.get_mut(o) {
        c.state.insert(AI_LOCK, 1); // 0x00659EC5
    }
}

/// `ScriptBackend::ForScript_SetAILevel` (0x0064B480) alone, as `Orders::Talk` (0x007F64C0) calls it on its target: nothing while
/// the lock (+0x2B4) is set or for the level held; -1 clears the level (`AIMaster::ClearAILevel` 0x0064B240: a level of 0..=4
/// taken off its list, then slot 0x150 stores -1); 0..=4 stored (`AIMaster::SetAILevel` 0x0064B400); anything else nothing.
/// The lock is left as it is (the script command sets it after). The level held is the object's +0x2B0 ([`held_ai_level`]):
/// a placeable, trigger or area of effect holds 0 from its making, so 0 asked of a new one keeps its place on list 0, and -1
/// takes it off.
pub(crate) fn for_script_set_ai_level(world: &mut World, o: u32, level: i32) {
    let Some(c) = world.get(o) else { return };
    // ForScript_SetAILevel 0x0064B480: 0x0064B484 `cmp [eax+0x2b4], 0; jnz ret0`, 0x0064B491 `cmp [eax+0x2b0], edx; jnz`.
    let locked = c.state.get(AI_LOCK).is_some_and(|l| *l != 0);
    let held = held_ai_level(world, o); // +0x2B0, read at 0x0064B491
    if locked || held == level {
        return;
    }
    // ForScript_SetAILevel 0x0064B480: 0x0064B4A1 `cmp edx, -1; jnz`, then ClearAILevel 0x0064B240 (CALL at 0x0064B4A7).
    if level == -1 {
        clear_ai_level(world, o); // CALL 0x0064B4A7
        return;
    }
    // ForScript_SetAILevel 0x0064B480: 0x0064B4AF `cmp edx, 4; ja ret0` (unsigned), then SetAILevel, which tests it again.
    store_ai_level(world, o, level);
}

/// The band's thresholds for a game mode (slot 26 of each GameMode, 0x00616FF0): explore, combat, loading and the base
/// mode 10 and 29 m (0x00AE72F8, 0x00B0EB3C), a cutscene 19 and 39 m (0x00B0E6B4, 0x00B0E6B0).
pub(crate) fn band_edges(cutscene: bool) -> (f32, f32) {
    if cutscene { (19.0, 39.0) } else { (10.0, 29.0) }
}

/// The hysteresis of the band's outer edge (0x00618B60): 0.5 m.
pub(crate) const BAND_HYSTERESIS: f32 = 0.5;
/// The band pass runs every 1/3 s (0x00B03C10).
pub const BAND_PERIOD: f32 = 1.0 / 3.0;

/// The band a distance falls in, by the LodManager's bands' edges (each band's edge e and e + 0.5, set per game mode by
/// 0x00616FF0: 10 and 29 m for bands 0 and 2, band 1's 0, a cutscene's 19 and 39) and the band the creature has
/// (read 2026-10-23): beyond band 2's outer edge, 3 at once (0x00618A90); else the first band i whose edge the distance
/// is under (0x00618B60), or whose [e, e + 0.5) it is in, where a creature already in i or i + 1 keeps its band and any
/// other takes i. So 0 to 10.5 m is band 0 coming in and going out (band 1 never kept: no creature has it), and band 3
/// is kept down to 29 m. The band put in may be further out: a full band passes the object on (the cap of 10 objects,
/// `PutInBand` 0x006184E0, [`crate::game::performing::LodManager::put_in_band`]); the band compared with is the model's (object +0x70's slot 25, taken to give the stored band [I]).
pub fn band_of(distance: f32, previous: Option<i32>, cutscene: bool) -> i32 {
    let (near, mid) = band_edges(cutscene);
    if distance > mid + BAND_HYSTERESIS {
        return 3;
    }
    for (i, edge) in [near, 0.0, mid].into_iter().enumerate() {
        let i = i as i32;
        if distance < edge {
            return i;
        }
        if distance < edge + BAND_HYSTERESIS {
            return match previous {
                Some(p) if p == i || p == i + 1 => p,
                _ => i,
            };
        }
    }
    3
}

/// A band handed to a creature (object slot 81, 0x0069F180 -> `CCObject::SetModelLodLevel` 0x00695E00): the model
/// (holder slot 0x60, `GetAnimation` 0x0069A000) is handed the band through its slot 0x44 (`AnimBase::LodLevelFromBand`
/// 0x00A5D5D0, CALL at 0x00695E53), which stores at +0x150 not the band but the level it draws: the first of the band's row
/// of g_modelLodOrder that the object's unavailable levels leave free
/// ([`crate::rendering::model_node::lod_level_from_band`]), and answers whether that level is another than the one held
/// (0x00A5D60A). Only then does the creature run `UpdateAILevel` (0x0069F1AC). So a band whose level is the one held, as
/// any band of a cut actor pinned to one level, changes nothing. None is the band -1 (a kept [`crate::world::NO_MODEL_LEVEL`]
/// handed back by [`World::restore_lod_state`]): band 0's row, and the level -1, none stored, where no level of it is free.
///
/// Left: the band replaced by 0 while `EclipseGame` +0x258 is set (0x00695E0C-0x00695E14). That byte is cleared by the
/// constructor (0x0040DF06) and set only by `EclipseGame::ProcessCommandLineOption` (0x00404B10, at 0x00404E25) in its
/// movie capture option, with the capture's other switches: no player, script or save sets it, and Paragon has no such
/// option. The second argument of slot 0x44, whether the game is not loading (`GameModeController::IsLoading`
/// 0x00640070), goes to the model's reload (`AnimBase::ReloadModel` 0x00A68DB0) alone, which is the host's.
pub fn set_band(world: &mut World, o: u32, band: Option<i32>) {
    if !is_creature(world, o) {
        return;
    }
    let Some(c) = world.get_mut(o) else { return };
    // The level the model takes for the band (CALL 0x00A5CB10 at 0x00A5D5D5, the row walked at 0x00A5D5F0).
    let level = crate::rendering::model_node::lod_level_from_band(band, c.unavailable_levels).map(|l| l as i32);
    if c.state.get(AI_BAND).copied() == level {
        return;
    }
    match level {
        Some(l) => c.state.insert(AI_BAND, l),
        None => c.state.remove(AI_BAND),
    };
    update_ai_level(world, o);
}

/// What a creature's model holds at +0x150: the level of detail the band it was last handed draws ([`set_band`]), which is
/// the band itself while no level but 1 is unavailable.
pub fn band(world: &World, o: u32) -> Option<i32> {
    world.get(o).and_then(|c| c.state.get(AI_BAND).copied())
}

/// Where an object stands in the scene (CCObject +0x1A8 / +0x188 / +0x189, +0x18C..0x194, the fade's alpha; a creature's and a
/// placeable's alike): one in it has its model animated, and so raises its animation events; one out of it raises none
/// (DAOLib dev/COMBAT.md, "The impact comes from the animation": `CCObject::DispatchAnimationEvents` 0x0069A600 reads the
/// events the animation manager was given by the animations of the scene's objects; a placeable's are its sound's,
/// `CCPlaceable::OnAnimationEvent` 0x0074C360 and the base's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// What the pass last asked: shown, or hidden (`CCObject::SetVisible` 0x0069A950's +0x1A8 and the fade's target).
    shown: bool,
    /// The fade's alpha, 1 shown and 0 gone (`CCObject::UpdateFade` 0x00695A90).
    alpha: f32,
    /// The seconds spent out of the scene in all: an animation's clock does not run there, so what a command waits on the
    /// animation for is put back by this much (see [`Scene::away`]).
    away: f64,
    /// Whether the object is on `ClientAIMaster`'s list (app+0xC4, +0x431 "registered", 0x0069A991): `SetVisible(true)` puts it there
    /// (`AddObject` 0x00649BE0, the one caller 0x0069A9A6), and the fade's end at nothing takes it off
    /// (`CCObject::UpdateFade` 0x00695A90 -> `UnregisterObject`, also `SetVisible`'s immediate hide). Kept by
    /// [`World::track_visible`], which keeps the list's order.
    listed: bool,
    /// A hidden object whose fade has ended (`UpdateFade`'s else branch: the target alpha is not below the alpha, so the
    /// alpha is set to the target, the object unregistered and taken out of the scene) and is not shown again. Usually at
    /// alpha 0; at 1 for a creature hidden while nobody is controlled ([`fade_target`]), which then stays drawn but unlisted.
    settled: bool,
    /// A creature's byte +0xAA4, its movement controller's +0x74 ("drawn"): `CCCreature::SetVisible` (0x006AA890) stores its
    /// argument there at 0x006AA8E2 on a change of the visible byte, and nothing else writes it but the controller's
    /// constructor (0 at 0x00A6331F) and `MovementController::ReleaseAnimController` (0 at 0x00A630D9, from `~CCCreature`
    /// alone: the object is gone, [`controller_drawn`]'s false). Unlike [`drawn`] it does not wait out a hide's fade, and a `SetVisibilityTarget` or
    /// `SetVisibilityImmediate`, which do not go through `SetVisible`, leave it. Set as [`Scene::shown`] is at the start: an
    /// object here starts shown, as the exe's is once its first `SetVisible(1)` has run, and one loaded inactive hidden.
    controller_drawn: bool,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            shown: true,
            alpha: 1.0,
            away: 0.0,
            listed: true,
            settled: false,
            controller_drawn: true,
        }
    }
}

impl Scene {
    /// An object out of the scene from the start: one loaded inactive (`SetActive(0)` at load is `SetVisible(0)` in the
    /// loading mode, which is at once).
    pub fn gone() -> Self {
        Self {
            shown: false,
            alpha: 0.0,
            away: 0.0,
            listed: false,
            settled: true,
            controller_drawn: false,
        }
    }

    /// Brings [`Scene::listed`] to what the scene asks (shown, or hidden and not yet faded out); whether it changed.
    pub(crate) fn relist(&mut self) -> Option<bool> {
        let on = self.shown || (self.alpha > 0.0 && !self.settled);
        (std::mem::replace(&mut self.listed, on) != on).then_some(on)
    }

    /// Whether its model is in the scene's object list now: registered by a show, taken out at the end of a hide's fade.
    pub fn listed(&self) -> bool {
        self.listed
    }

    /// The visible byte (+0x1AC) `SetVisible` 0x0069A950 writes: shown, as the pass last asked.
    pub fn shown(&self) -> bool {
        self.shown
    }

    pub(crate) fn set_listed(&mut self, listed: bool) {
        self.listed = listed;
    }

    /// The seconds this creature has spent out of the scene. An animation does not advance while its model is out of it
    /// (its task is not in the scene manager's group), so the events of a clip begun before the creature left come that much
    /// later, when it is back: the arrow of a shot half played is let go late, not lost (DAOLib dev/COMBAT.md; the clip that
    /// follows a command's end replaces the old one, so a command that ends out of the scene never sees them).
    pub fn away(&self) -> f64 {
        self.away
    }
}

/// How far from the camera a creature is shown, by the graphics detail (`SetGraphicsDetailLevel` 0x00458EB0 writes
/// `g_creatureShowDistance`, 0x00BFD440, each time it applies the level: 0 gives 30 m, 1 gives 35, 3 gives 60 and any other
/// 50; the level is VideoOptions.GraphicsDetailLevel, clamped to 0..3 at start-up). `g_lowEndHardwareMode` (0x00C1EB51) makes
/// the level 0 there; it is set once at renderer start-up from the graphics device's capability (`StartRenderer` 0x00529D44
/// through `SetLowEndHardwareMode` 0x004591C0), which Paragon's device has, so it is false.
pub fn creature_show_distance(detail: i32) -> f32 {
    match detail {
        0 => 30.0,
        1 => 35.0,
        3 => 60.0,
        _ => 50.0,
    }
}

/// The distance under which a creature past its show distance is still shown when it is fighting a party member
/// (the double at 0x00B03BF8, 60.0, read in `LodManager::PutInBand` 0x006184E0 at 0x0061862D).
const FIGHT_SHOW_DISTANCE: f32 = 60.0;

/// How far from the camera any object but a creature is shown: `g_objectShowDistance` (0x00BFD444), 60 m, read by
/// `LodManager::PutInBand` (0x006184E0, at 0x00618697) and by nothing else; nothing writes it. The band's distance is a
/// door's halved (`LodManager::BandDistance` 0x006170F0, at 0x00617240: the placeable's BaseType +0x638 is 1), so a door is
/// shown to 120 m.
const OBJECT_SHOW_DISTANCE: f32 = 60.0;

/// Whether `LodManager::PutInBand` (0x006184E0) has an object shown at this distance, the band's own (a creature's size
/// factor and a dead creature's 1.2 in it, a door's 0.5, 0x006170F0; the entry's +4). A creature: shown nearer than the
/// show distance of the graphics detail; else shown, if still under 60 m, while its attack target (the combat data's +4,
/// `GetAttackTarget`) is in the active party (`CCParty::IsInParty` 0x00631830), so a fight with the party is kept
/// animated. Any other object (the branch where object slot 0x10, the creature cast, is null): shown nearer than
/// [`OBJECT_SHOW_DISTANCE`] and no exception, a used, animated or scripted placeable no more than another.
pub fn shown_at(world: &World, o: u32, distance: f32) -> bool {
    if world.get(o).is_some_and(|c| c.kind != ObjectType::Creature) {
        return distance < OBJECT_SHOW_DISTANCE;
    }
    if distance < world.interface.creature_show_distance {
        return true;
    }
    distance < FIGHT_SHOW_DISTANCE
        && world
            .get(o)
            .and_then(|c| c.creature.attack_target)
            .is_some_and(|target| members(world).contains(&target))
}

/// `SetVisible` (object slot 79, 0x0069A950's `CCObject::SetVisible`, or `CCCreature::SetVisible` 0x006AA890 over it; the
/// slot `LodManager::PutInBand` 0x006184E0 and `CCObject::SetActive` 0x00698CD0 both call, 0x13C). Nothing is done for an
/// object already as asked. In explore and combat a change fades over half a second (`UpdateFade` runs once at the call,
/// 0x0069AA5C, with the frame's `dt`, then each frame: [`tick_scene`]); in any other mode it is at once. `dt` is the
/// frame's real seconds, `game_dt` its game seconds (a caller outside the frame's systems, a script's `SetActive`, has none
/// to give: the frame's own tick makes the step).
///
/// The test of a dialogue's or a cutscene's objects is not here: it is the pass's own, before it calls
/// (`World::object_in_dialog_or_cutscene`).
pub fn set_visible(world: &mut World, o: u32, shown: bool, dt: f32, game_dt: f32) {
    use crate::gui::GameMode;
    if world.object(o).is_none() {
        return;
    }
    let fades = matches!(world.interface.game_mode, GameMode::Explore | GameMode::Combat);
    let target = fade_target_of(world, o, shown);
    let Some(c) = world.get_mut(o) else { return };
    if c.scene.shown == shown {
        return;
    }
    c.scene.shown = shown;
    c.scene.settled = false;
    let area = c.area;
    if shown && world.get(area).is_some() && !world.object_in_dialog_or_cutscene(o) {
        // A shown object, whose area is found (`GetAreaById`, CALL at 0x0069A9BF, `JZ` at 0x0069A9C6 skipping all of this when it is
        // not; the area's +0x62C goes to slot 0x104)
        // and which is not bound to the conversation or cutscene running (`IsObjectInDialogOrCutscene` 0x005D5600, CALL at
        // 0x0069A9EE, `JNZ` at 0x0069A9F5 skipping the slot 0x14 call for one it holds), has its effects applied again with the events off: holder slot 0x14 with the argument 0
        // (`SEffectsHolder::ApplyAllEffects` 0x007A17D0, `CALL EDX` at 0x0069AA02). Before the visibility is set (0x0069AA0F, 0x0069AA21).
        world.effects_requests.push((o, HolderEffects::Apply));
    }
    let Some(c) = world.get_mut(o) else { return };
    if shown {
        // `SetVisibilityImmediate` (0x00695C20) and `UpdateFade` (0x00695A90) both end in `SetFade` (0x00695060) with the
        // visibility's alpha, the one writer of the stored fade (+0x190) that a corpse's end leaves at 0: a creature shown
        // again (a pooled one taken, `SetActive` 0x00698CD0 -> `SetVisible(1)`) is drawn whole. The visibility's own alpha is
        // `Scene::alpha`, drawn beside the stored fade, so the stored fade goes back to none.
        c.creature.decay.fade = None;
    }
    let scene = &mut c.scene;
    if fades {
        step_fade(scene, dt, game_dt, target);
    } else {
        // `SetVisibilityImmediate` (0x00695C20): the alpha `GetFadeTargetAlpha`'s (CALL 0x00695C53).
        scene.alpha = target;
        scene.settled = !shown;
    }
    world.track_visible(o);
    if is_creature(world, o) {
        creature_visible_changed(world, o, shown);
    }
}

/// What `CCCreature::SetVisible` (0x006AA890) does after the object's own `SetVisible` (0x0069A950), for a change of the visible
/// byte (the early return for an argument equal to it is [`set_visible`]'s): the update throttle's accumulator (+0xD00) stored,
/// the wake-up value -1.0 on a show (`FLD` 0x006AA8B4) and 0.0 on a hide (`FLDZ` 0x006AA8AA), stored at 0x006AA8BC, the host's to apply as it holds the
/// throttle ([`World::visible_changed`]; the byte +0xCFC a hide clears, 0x006AA8AC, is made again by the host's pass each
/// frame before the throttle reads it, as `UpdateByte0xCFC` does), then slot 0x154, `UpdateAILevel` (the call at 0x006AA8CA, the level
/// that depends on being shown, [`update_ai_level`]). `UpdateCoarseSelectionActor` (0x006A6FF0, called at 0x006AA8CE) is the
/// host's: the capsule is posed from the creature's state each frame (input/controls.rs). `SetEquippedItemsEffectsActive`
/// (0x006A00D0, called at 0x006AA8D6) asks the equipped items' effects applied again on a show and taken off on a hide
/// ([`crate::game::effects::set_equipped_items_effects_active`]), then `RefreshControllerInteraction` (0x0069EBD0, called at
/// 0x006AA8DD) applies the physics controller's flag with the new visible byte. Last, the argument is stored in the byte
/// +0xAA4 (0x006AA8E2, the movement controller's +0x74: [`controller_drawn`]).
fn creature_visible_changed(world: &mut World, o: u32, shown: bool) {
    world.visible_changed.push((o, shown));
    update_ai_level(world, o);
    crate::game::effects::request_equipped_items_effects_active(world, o, shown); // CALL at 0x006AA8D6
    crate::ai::movement::refresh_controller_interaction(world, o); // RefreshControllerInteraction 0x0069EBD0, CALL at 0x006AA8DD
    if let Some(c) = world.get_mut(o) {
        c.scene.controller_drawn = shown; // MOV byte ptr [ESI + 0xaa4], BL at 0x006AA8E2
    }
}

/// A creature's byte +0xAA4 (its movement controller's +0x74, "drawn"), as `CCCreature::SetVisible` (0x006AA890) last stored it
/// (0x006AA8E2): what `MovementController::OnAnimEvent` (0x00A631F2), `SetDesiredFacing` (0x00A638B0), `IsMoving`
/// (0x00A630E0) and `CSSubActionHandler::TurnToward` (0x007A534A) and `MoveUpdate` (0x007A94EC) test. False for an object
/// gone from the world.
pub fn controller_drawn(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|c| c.scene.controller_drawn)
}

/// `CCObject::SetVisibilityTarget` (0x00695C00): the fade's target alone (the byte +0x18D, [`Scene::shown`]), which the next
/// frames' fade steps move the alpha toward; the object's own visible byte and the mode's immediacy are `SetVisible`'s
/// ([`set_visible`]; the exe's calls it at 0x0069AA21). Where the exe's `visibilityLock` (+0x1C8) is 1 it changes nothing; that
/// lock has two writers only, `CCObject::CCObject` (0 from EBX at 0x0069986A) and `CCObject::CCObject_copy` (the source's, 0x007518D6), so it is never 1
/// and not modelled. An object shown
/// again is taken back into the scene as `set_visible` does. The exe's only write is the byte (0x00695C11): a target the
/// same as the one already held changes nothing, so neither a settled fade is stirred nor a stored fade cleared (no
/// `UpdateFade` step runs where the state already equals the target, 0x00695AA2).
pub fn set_visibility_target(world: &mut World, o: u32, shown: bool) {
    let Some(c) = world.get_mut(o) else { return };
    if c.scene.shown == shown {
        return;
    }
    c.scene.shown = shown;
    c.scene.settled = false;
    if shown {
        // The fade steps that follow end in `SetFade` (`UpdateFade` 0x00695A90): see [`set_visible`].
        c.creature.decay.fade = None;
    }
    world.track_visible(o);
}

/// `CCObject::SetVisibilityImmediate` (0x00695C20): the state to the target at once, no fade, the alpha
/// `GetFadeTargetAlpha`'s (CALL 0x00695C53): whole or none, but whole for a creature hidden while nobody is controlled, as
/// [`set_visible`] has it in a mode that does not fade. The target is written with the state (+0x18D, 0x00695C42 and
/// 0x00695C4A: [`Scene::shown`]), so the fade steps that follow hold the alpha where it was put. The alpha is stored
/// through `SetFade` (0x00695060, CALL at 0x00695C6E), the stored fade (+0x190) a corpse's end leaves at 0: where it is
/// whole (a show, or the hide of a creature while nobody is controlled) a creature's stored fade goes back to none, as in
/// [`set_visible`].
///
/// Left:
/// - The visibility lock (+0x1C8, 0x00695C2C) that would stop all of it is never 1 ([`set_visibility_target`]).
/// - A hide's `SetFade(0)` also overwrites the stored fade the corpse's decay shares; here the corpse's fade is kept apart
///   from the visibility's alpha ([`scene_alpha`]) and a hide does not write it.
/// - The fade flag (+0x1A4, 0x00695C5C) is read and handed back to `SetFade` unchanged; no such flag is modelled.
/// - The exe's function neither unregisters the object nor takes its model out of the scene: `SetVisible` 0x0069A950 does
///   both after its own immediate hide (0x0069AA2D-0x0069AA58), `CCPlaceable::SetIsBodyBag` 0x0074BD70 does neither, so a
///   body bag hidden stays on `ClientAIMaster`'s list, drawn at nothing. Here the list is derived from the scene's state
///   ([`Scene::relist`]), so the bag is off it.
pub fn set_visibility_immediate(world: &mut World, o: u32, shown: bool) {
    let alpha = fade_target_of(world, o, shown); // CALL 0x00695C53
    let Some(c) = world.get_mut(o) else { return };
    c.scene.shown = shown;
    if alpha > 0.0 {
        // `SetFade` with the whole alpha (0x00695C6E): the target is 1 or 0 (`FLD1`, `FLDZ` in 0x00695A60).
        c.creature.decay.fade = None;
    }
    c.scene.alpha = alpha;
    c.scene.settled = !shown;
    world.track_visible(o);
}

/// The band a deactivated scene-controlled object is handed: the `3` pushed to slot 0x144 at 0x00698DE9, the last band the
/// pass gives (the last: [`band_of`]'s fall-through).
pub(crate) const DEACTIVATED_BAND: i32 = 3;

/// The scene-controlled objects' list (0x00C33C6C) that `CCObject::SetSceneControlled` (0x00698E50) keeps, which the LodManager's
/// band pass walks. An object is on it, once, while it is scene-controlled (+0x23E, set at 0x00698E59) and active (vtable slot
/// +0x6C `IsActive`, 0x00698E6A; 0x00698E9A pushes it unless `VectorIndexOf` finds it, 0x00698E8E); otherwise
/// it is off the list (`VectorRemoveValue` at 0x00698EB9). A creature is scene-controlled once it has an appearance
/// (`CCCreature::SetAppearance`, the call at 0x006C149C), and a placeable once its model loads (`CCPlaceable::LoadModel`, the call
/// at 0x00752679, `model_loaded`); no other kind of object is, and a destroyed one is off it (`~CCObject`, the call at
/// 0x0069A488: it is out of the world).
///
/// Left: the exe stores the list, in the order the objects were pushed (0x00698E9A), under the id `Attribute::Get` reads
/// (0x00698E70). It is derived here, in the world's order of ids, with no id to fetch: the band pass sorts its queues by
/// distance (`RebuildBands` 0x00618DC0), so the list's order gives no object its band.
pub fn scene_controlled_list(world: &World, model_loaded: impl Fn(u32) -> bool) -> Vec<u32> {
    world
        .ids()
        .into_iter()
        .filter(|&id| {
            world.get(id).is_some_and(|o| {
                o.active
                    && match o.kind {
                        ObjectType::Creature => true,
                        ObjectType::Placeable => model_loaded(id),
                        _ => false,
                    }
            })
        })
        .collect()
}

/// What `CCObject::SetActive` (0x00698CD0) does with the scene, after the flag and the journal's rebuilds: a deactivation is
/// `SetVisible(0)`, so the object fades out as the pass's hides do; an activation is `SetVisible(1)` only for an object
/// that is not scene-controlled, or is bound to the dialogue or cutscene running (`IsObjectInDialogOrCutscene`): any other
/// scene-controlled object is left to the band pass, which the activation asks for at once (the timer
/// `_g_lodManager_bandPassTimer`, 0x00C33B44, set to -1: [`World::band_pass_due`]) and which also puts the object back on
/// its list (a deactivation takes it off). A creature or a placeable is scene-controlled (as its model loads,
/// `SetSceneControlled` 0x00698E50).
pub fn active_changed(world: &mut World, o: u32, active: bool) {
    let controlled = world
        .get(o)
        .is_some_and(|c| matches!(c.kind, ObjectType::Creature | ObjectType::Placeable));
    if !active {
        set_visible(world, o, false, 0.0, 0.0);
        if controlled {
            // The scene-controlled object's slot 0x144 with 3 (CALL at 0x00698DE9, `SetModelLodLevel` 0x0069F180 for a creature,
            // 0x00695E00 for a placeable): the model drops to the last band, as the pass hands it one ([`set_band`]); a placeable
            // keeps no band here (its level is not stored).
            set_band(world, o, Some(DEACTIVATED_BAND));
        }
    } else {
        if !controlled || world.object_in_dialog_or_cutscene(o) {
            set_visible(world, o, true, 0.0, 0.0);
        }
        if controlled {
            world.band_pass_due = true;
        }
    }
}

/// Whether an object's model is drawn: active (or hidden by a deactivation and still fading out) and in the scene.
pub fn drawn(world: &World, o: u32) -> bool {
    world
        .get(o)
        .is_some_and(|c| (c.active || !c.scene.shown) && (c.scene.shown || c.scene.alpha > 0.0))
}

/// The half-second of a fade (`CCObject::UpdateFade` 0x00695A90: the frame's milliseconds over 500 each update).
const FADE_SECONDS: f32 = 0.5;

/// The double 500.0 at 0x00B03AA8, which `CCObject::UpdateFade` (0x00695A90, `FDIV` at 0x00695B0F and 0x00695B9F) divides
/// the frame's milliseconds by: a fade's length in milliseconds.
const FADE_MILLISECONDS: f64 = 500.0;

/// The double 1000.0 at 0x00AEBC00, by which `EC::ITimer::GetDeltaMilliseconds` (0x004CB240, at 0x004CB243) makes the
/// timer's seconds milliseconds.
pub const MS_PER_SECOND: f64 = 1000.0;

/// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240): the timer's frame delta (`ITimer` +0x10, a float of seconds) in whole
/// milliseconds. The float is loaded onto the x87 stack and multiplied by the double 1000.0 there (0x004CB240-0x004CB243),
/// so the product is exact (24 bits by 10), and `_ftol2_sse` (0x008E34F0) truncates it toward zero.
pub fn get_delta_milliseconds(delta: f32) -> i32 {
    (f64::from(delta) * MS_PER_SECOND) as i32
}

/// One `UpdateFade` (0x00695A90) of a scene: the alpha moves by the frame's whole milliseconds over 500 (the render timer's
/// `GetDeltaMilliseconds` 0x004CB240: `EclipseGame` +0xB8, a plain `ITimer` on the wall clock, updated once a frame by
/// `UpdateRenderTimer` 0x00402690), toward 1 shown and toward 0 hidden. The part of the frame past the fade's end is
/// spent out of the scene, and `game_dt` of it is counted for [`Scene::away`]. A frame of no whole millisecond still steps:
/// past the state test the exe runs the branches whatever the delta (0x00695B45), so a fade whose target is reached settles
/// on it, the alpha moving by nothing.
///
/// The step is the exe's x87 arithmetic: the milliseconds, read unsigned (`FILD` with 2^32 added to a negative, 0x00695B03-0x00695B09),
/// over the double 500 ([`FADE_MILLISECONDS`]), added to or taken from the alpha in double precision and rounded to a float
/// once (`FSTP float` at 0x00695BAE). Whatever the branch, the alpha handed to `SetFade` is then held to 0..1, 0 for one
/// at or below 0 (0x00695BB2-0x00695BD7).
///
/// Left: in the exe the step that brings a hidden object's alpha to 0 leaves it registered and in the scene, and the next
/// update's end branch unregisters it (0x00695B52-0x00695B85). Here an object at alpha 0 is off the list and out of the
/// scene by that same step ([`Scene::relist`], [`in_scene`], [`drawn`]): one frame sooner, a frame in which the exe's
/// object is drawn at nothing. The fade's end itself ([`Scene::settled`]) comes with the next update, as in the exe.
fn step_fade(scene: &mut Scene, dt: f32, game_dt: f32, target: f32) {
    let ms = get_delta_milliseconds(dt) as u32;
    let step = f64::from(ms) / FADE_MILLISECONDS;
    let dt = ms as f32 / MS_PER_SECOND as f32;
    if scene.settled {
        // Out of the scene: the object's clock does not run there (Paragon's own count, [`Scene::away`]).
        if scene.alpha <= 0.0 {
            scene.away += f64::from(game_dt);
        }
        return;
    }
    let alpha = if scene.shown {
        // Toward the target while it is above the alpha (`JP` at 0x00695AE8), else the alpha is the target (UpdateFade's
        // shown branch, 0x00695AEC).
        if target > scene.alpha {
            (f64::from(scene.alpha) + step) as f32
        } else {
            target
        }
    } else if target < scene.alpha {
        // Below the alpha (`TEST AH, 0x1` at 0x00695B42): the alpha falls by the step (0x00695BAC).
        let fading = (scene.alpha - target) * FADE_SECONDS;
        if dt > 0.0 {
            // The part of the frame past the fade's end, in the frame's game time (none in a frame of no millisecond).
            scene.away += f64::from(game_dt * (dt - fading).max(0.0) / dt);
        }
        (f64::from(scene.alpha) - step) as f32
    } else {
        // The hidden branch's end: the alpha is the target, and the object is unregistered and out of the scene
        // (0x00695B47-0x00695B85, `UnregisterObject` and slot 67). Only a target above the alpha reaches it before the alpha is 0.
        scene.settled = true;
        if target <= 0.0 {
            scene.away += f64::from(game_dt);
        }
        target
    };
    scene.alpha = if alpha > 0.0 { alpha.min(1.0) } else { 0.0 };
}

/// `CCObject::GetFadeTargetAlpha` (0x00695A60): the alpha a fade goes toward. A creature, with nobody controlled
/// (`CClientExoApp::GetControlledCreature` null: before the hero joins, between games), is wholly there whatever was asked, 1;
/// else 1 for the object asked shown (the byte +0x18D, [`Scene::shown`]) and 0 for one asked hidden. `UpdateFade` 0x00695A90
/// reads it for each step. (The exe asks the object's creature cast, slot 0x10, which only a creature answers.)
pub fn get_fade_target_alpha(world: &World, o: u32) -> f32 {
    world.get(o).map_or(1.0, |c| fade_target_of(world, o, c.scene.shown))
}

fn fade_target_of(world: &World, o: u32, shown: bool) -> f32 {
    let creature = world.get(o).is_some_and(|c| c.kind == ObjectType::Creature);
    if (creature && world.get(controlled(world)).is_none()) || shown {
        1.0
    } else {
        0.0
    }
}

/// A frame of the fades: an object hidden fades out and, at nothing, its model leaves the scene (the object's slot 67,
/// 0x006958D0's neighbour 0x00696F50, after unregistering it from the client AI master); one shown again is in the scene at
/// once and fades in. The clock is the render timer's, `dt` real seconds: `ClientAIMaster::Update` (0x0064A2D0) runs each
/// object's `UpdateFade` every frame, and its paused branch (`UpdateObjectsPaused` 0x0064A100, taken when the exo app's
/// paused byte +0x100 is set) runs it just the same, so neither a pause nor the game's speed holds or hastens a fade.
/// `game_dt` is the frame's game seconds, which the time away is counted in (a pause spends none out of the scene).
pub fn tick_scene(world: &mut World, dt: f32, game_dt: f32) {
    for id in world.ids() {
        let target = get_fade_target_alpha(world, id);
        if let Some(c) = world.object_mut(id) {
            step_fade(&mut c.scene, dt, game_dt, target);
        }
        world.track_visible(id);
    }
}

/// Whether an object's model is in the scene, so animated: shown, or hidden and not yet faded out. An object out of it
/// raises no animation event.
pub fn in_scene(world: &World, o: u32) -> bool {
    world.get(o).is_none_or(|c| c.scene.shown || c.scene.alpha > 0.0)
}

/// Whether an object is on `ClientAIMaster`'s id list (app+0xC4): shown, or hidden and not yet faded out (`SetVisible`
/// 0x0069A950 -> `AddObject` 0x00649BE0; `UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30). Only these get the
/// client update (slot 0x160): the movement controller, tilt, look-at, cooldowns.
pub fn client_listed(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|c| c.scene.listed())
}

/// `CCObject::GetAppliedFade` (0x00695140): the fade last handed to the object's model, +0x194 (`FLD [ECX + 0x194]`; the
/// decompile's +0x190, the stored fade, is wrong). Its readers are `CCObject::UpdateFade` 0x00695A90, which steps from it
/// (CALL 0x00695AA9, [`step_fade`]), and `CameraRig::GetObjectFade` 0x006C2550. Here it is the visibility fade's alpha: 1
/// in the scene and shown, 0 out of it, 1 for an object the world has not got (`GetObjectFade`'s `FLD1` at 0x006C2555).
///
/// Left, as `CCObject::ApplyFade`'s (0x00695080, the one writer of +0x194: it copies the stored fade +0x190 there at
/// 0x00695114-0x00695120 once the model has been given it, and only for an object with a model, +0x154) and its callers',
/// not this read's:
/// - Paragon keeps no applied fade apart from the stored one: [`Scene`]'s alpha is both, as if `ApplyFade` ran after every
///   `SetFade` (0x00695060). In the exe a creature's runs at the end of slot 0x160 (`CCCreature::RefreshIsInParty`
///   0x006BD4D0, CALL 0x006BD6EC), which `ThrottleUpdate` cuts short (0x006BD4D8-0x006BD4EB) on the frames it holds back,
///   while `ClientAIMaster::Update` 0x0064A2D0 runs `UpdateFade` every frame before it (0x0064A44C, then slot 0x160 at
///   0x0064A463): a throttled creature's fade moves only on the frames of its full update, by that frame's milliseconds
///   (in a pause `UpdateObjectsPaused` 0x0064A100 applies every frame, 0x0064A19C). Here it moves every frame.
/// - The stored fade has other writers through `SetFade`: the camera's near fade (`CameraRig::SetObjectFade` 0x006C2520),
///   which writes this alpha too ([`set_fade`]), and the corpse's decay (`UpdateCorpseDecay` 0x006BC670) and the dialogue
///   mode (0x0068D810, 0x0068DDD0), so in the exe a visibility fade starts from whatever they last applied. Here the
///   corpse's decay keeps its own alpha (`CorpseDecay::fade`) and this answers the visibility's and the near fade's.
pub fn scene_alpha(world: &World, o: u32) -> f32 {
    world.get(o).map_or(1.0, |c| c.scene.alpha)
}

/// `CCObject::SetFade` (0x00695060): the alpha stored as the object's fade (+0x190, `FSTP [ECX + 0x190]`), which
/// [`scene_alpha`] then answers ([`Scene`]'s alpha is the stored and the applied fade both) and the next step of a
/// hide's or a show's fade goes on from (`UpdateFade` 0x00695A90). The camera's near fade writes through it
/// (`CameraRig::SetObjectFade` 0x006C2520, [`crate::camera::near_fade::set_object_fade`]). The flag stored with it
/// (+0x1A4) is not modelled. The fade's state and target are not touched (the function writes those two fields alone).
pub fn set_fade(world: &mut World, o: u32, alpha: f32) {
    if let Some(c) = world.get_mut(o) {
        c.scene.alpha = alpha;
    }
    world.track_visible(o);
}

/// What an object's model is drawn at: its fade alpha times the alpha scale its alpha effects make (`SEffectsHolder::SetFadeScale`
/// 0x00699F60, +0x94, which the exe's open-door alpha also writes through slot 0x5C; the effects manager's apply and remove).
pub fn draw_alpha(world: &World, o: u32) -> f32 {
    world.get(o).map_or(1.0, |c| c.scene.alpha * c.fade_scale)
}

/// The seconds an object has spent out of the scene (see [`Scene::away`]); 0 for none.
pub fn away(world: &World, o: u32) -> f64 {
    world.get(o).map_or(0.0, |c| c.scene.away())
}

/// The selection made one creature (`CCParty::SetSelection` 0x006368F0): false where it already is just that. Control passes
/// to it, each AI level given; no command is cleared, no event raised. With `click` (the callers `CycleSelection` 0x00636CD0, its
/// call at 0x00636DFB, and `Select` 0x00639E50, its call at 0x00639F02, pass 1) and the id's creature found, the Click is played
/// (`PlayGUISound(`[`SELECTION_CLICK`]`, "Click")`, 0x00636B9D: the found byte is 1 and the click argument is 1; a selection
/// that was already just that creature returns before it, 0x00636A41), asked of the host as the scripts' sounds are.
pub fn set_selection(world: &mut World, o: u32, click: bool) -> bool {
    if world.party_state.selection == [o] {
        return false;
    }
    let old = controlled(world);
    // Any creature (step 4: id not -1 and a creature), in the party or not.
    world.party_state.selection = if is_creature(world, o) { vec![o] } else { Vec::new() };
    world.party_state.selection_changed = true;
    // The old first creature's triggers are told it is no longer the controlled (slot 0x1E8 with 1, 0x00636A1B) and the new
    // one's that it is (slot 0x1E4 with 1, 0x00636B05): of the triggers a creature holds (+0xBA8) only the music volumes act
    // on it (`CCTriggerAudioMusicVolume` 0x00799A80 and 0x00799380; the script, trap and transition triggers' slots are
    // no-ops, 0x00455850), and those the host keeps, so it is told by this count.
    world.party_state.selection_serial += 1;
    // `RefreshInputEffectGroups` (0x0069F200) on the creature selected: only where the id's creature was found.
    if is_creature(world, o) {
        world.party_state.input_group_refreshes.push(o);
    }
    // The training session's step for taking another character (`TutorialControl::SendEvent(0x424, 0)`, CALL at 0x00636B73), when
    // the id is not -1 and not the leader (0x00636B4C-0x00636B6A).
    if o != crate::scripting::value::OBJECT_INVALID && o != leader(world) {
        crate::gui::tutorials::queue_training_event(world, SELECTED_ANOTHER);
    }
    set_controlled(world, old);
    // The follow's catch-up is reset (`PartyFollow::ResetCatchUp`, at 0x00636B91), whatever the id.
    follow::reset_catch_up(world);
    // 1 only where the id's creature was found (the byte set at 0x00636B1B, after 0x00636A9F; the answer returned at
    // 0x00636B9D): -1 or a non-creature clears the selection and answers 0.
    let found = is_creature(world, o);
    if found && click {
        world.interface.sounds.push(crate::gui::sound::SoundRequest::Gui {
            row: SELECTION_CLICK,
            column: "Click",
        });
    }
    found
}

/// The creatures `RefreshInputEffectGroups` (0x0069F200) was called on since the host last asked, in order: the host runs
/// [`crate::game::creature_update::refresh_input_effect_groups`] on its input modes for each.
pub fn take_input_group_refreshes(world: &mut World) -> Vec<u32> {
    std::mem::take(&mut world.party_state.input_group_refreshes)
}

/// The interface sound row `SetSelection` (0x006368F0) plays: `PlayGUISound(0x2B, "Click")`.
pub const SELECTION_CLICK: i32 = 0x2B;

/// `EVENT_TYPE_TRAINING_SELECT_CHARACTER`'s number (1060): what a selection other than the leader's sends the training mode.
const SELECTED_ANOTHER: i32 = 0x424;

/// Whether a creature may be selected (Party::Select's test, and the cycling's): controllable
/// (+0x7F9) and alive. Who is offered (the party's members) is the callers'.
fn selectable(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|c| {
        c.kind == ObjectType::Creature
            && !world.creature_dead(o)
            && c.state.get("controllable").copied().unwrap_or(1) != 0
    })
}

/// #34: a creature dead (the death's Deselect, 0x00639DB0, DAOLib dev/COMBAT.md): out of the
/// selection where several are selected; the only one selected gives way to the next character
/// (`select_next`), and with none such stays selected, the corpse controlled. The engine's gate
/// (0x007AB49D-0x007AB4C2) is the creature's `IsInParty` byte +0x504, set at 0x006BD51E-0x006BD52E to
/// `CCParty::IsInParty(id)` (0x00631830) == 1, the follower state ACTIVE (DAOLib dev/PARTY.md, "The run/walk
/// toggle, the creature flag byte +0x504 ..." 4d425e0): here [`in_party`] (the hero, ACTIVE and LOCKED_ACTIVE:
/// `IsInParty` is only "the active party's list +0x234 holds the id" (0x00631835-0x0063183B), and SetFollowerState
/// 0x0063B9A0 puts states 1 and 7 alike into that list, 0x00637560; DAOLib dev/PARTY.md, the follower states).
pub fn on_death(world: &mut World, o: u32) {
    if in_party(world, o) {
        deselect(world, o);
    }
}

/// #34: a creature taken out of the active party (0x006377E0): if it was the controlled creature,
/// the active party's first is made the selection (0x0063784E-0x00637882, no controllable test),
/// or none; else it is taken out of the selection (0x006377E0's else branch, lib-agent-2's
/// pseudo-code); its AI level given again (0x006378F8).
fn left_active_party(world: &mut World, o: u32, was_controlled: bool) {
    // `Notifications::SetLevelUp(id, 0)` (0x006377E0: `00637831 PUSH 0x0 / PUSH ESI / LEA ECX,[EBX+0x330] / CALL 0x00629770`,
    // right after the id leaves the list): its level-up mark leaves with it; the creature's own flag (+0xB84) stays as it was.
    world.interface.level_up_notices.push((o, false));
    if was_controlled {
        let first = members_in_order(world).first().copied().unwrap_or(OBJECT_INVALID);
        set_selection(world, first, false);
    } else {
        world.party_state.selection.retain(|&p| p != o);
        world.party_state.selection_changed = true;
    }
    update_ai_level(world, o);
}

/// A creature's destructor (`CCCreature::~CCCreature` 0x006BAFE0) takes it out of the party while there is one (the
/// player app+0xD0 and its party +0x58, 0x006BB103-0x006BB112): `CCParty::Remove(id, 1)` (0x006377E0, CALL 0x006BB120) then
/// `CCParty::RemoveFromPartyPool(id, 1)` (0x0063B8B0, CALL 0x006BB131). The force (1) skips both refusals, so the active
/// party's sole member and the hero go too (0x006377FE, 0x0063B8ED).
///
/// `Remove`, for a creature in the active list (+0x234, 0x006377F1): it leaves the list (0x00637828), its level-up mark
/// with it (`SetLevelUp(id, 0)`, 0x0063783A); where it was the controlled creature the active party's first is made the
/// selection, or none with the list empty (`SetSelection(first, 0, 1)` 0x00637882), else it is taken out of the selection
/// (0x00637980), and its AI level is given again (slot 0x154, 0x006378F8), which the destructor's own `ClearAILevel` then
/// takes back (0x006BB20F): all [`left_active_party`]'s. It is filed under class 1 with no unavailable levels (0x0063791A,
/// 0x00637913), and the party's tracking is worked out again without it (0x00637990).
///
/// `RemoveFromPartyPool`, for a creature in the pool (+0x244, 0x0063B8CB): it leaves the pool's order (0x0063B92E), its
/// follower-map entry erased (0x0063B93E) and its party data dropped ([`item_abilities::on_leave_pool`]; `UnregisterAttributes`
/// 0x00719B70). Its tactics and new backpack (0x006A3710, 0x006A29A0) are the creature's, which goes. Not ported: the party's
/// hero attribute (+0x1F8) set to -1 where the hero goes (0x0063B983): Paragon's hero is the world's, fixed at its making.
pub(crate) fn remove_destroyed(world: &mut World, o: u32) {
    if world.get(world.party()).is_none() {
        return;
    }
    let was_in_pool = in_pool(world, o);
    if members(world).contains(&o) {
        let was_controlled = o == controlled(world);
        // Out of the active list is out of the party here (membership is the follower state, [`in_party`]): INVALID, which
        // the pool's erase below leaves as it is for a creature that goes, so the first member and the tracking are of the
        // members left.
        world.party_state.joined.retain(|&j| j != o);
        if let Some(c) = world.get_mut(o) {
            c.state.insert("follower_state", 0);
        }
        left_active_party(world, o, was_controlled);
        if let Some(c) = world.get_mut(o) {
            c.lod_class = crate::world::LOD_CLASS_LEFT;
            c.unavailable_levels = 0;
        }
        crate::game::combat::perception::refresh_survival(world, None);
    }
    if was_in_pool {
        world.party_state.pooled.retain(|&p| p != o);
        if let Some(c) = world.get_mut(o) {
            for key in ["follow_party_leader", "follower_substate", "follower_locked"] {
                c.state.remove(key);
            }
            c.state.insert("follower_state", 0);
        }
        item_abilities::on_leave_pool(world, o);
    }
}

/// A click's select (Party::Select 0x00639E50; `SelectCharacterMessage`'s handler 0x00639F90 is `Select(id, 0)`), of a controllable living creature: `add` false makes
/// it the selection, so controlled, and sends it ON_SELECT (89, the id its creator and its target, no object); `add`
/// true (Shift) appends it (`AppendToSelection` 0x006355A0), or takes it out where others are selected, control kept.
pub fn select(f: &mut crate::scripting::functions::Functions<'_>, o: u32, add: bool) -> bool {
    let world = &mut *f.world;
    // The Shift path takes a selected creature out whether or not it is still selectable (0x00639EB9, then 0x00639ED7),
    // where more than one is selected (+0x184's size, 0x00639EBB-0x00639ED4): the selection as read, the exe's list holding
    // no id whose creature is gone ([`deselect`]).
    let selected = selection(world);
    if add && selected.contains(&o) {
        if selected.len() > 1 {
            deselect(world, o);
        }
        return true;
    }
    if !selectable(world, o) {
        return false;
    }
    if add {
        selection::append_to_selection(world, o); // CALL 0x006355A0 at 0x00639EF0
        return true;
    }
    // SetSelection answering nonzero (0x00639F09 not taken) sends ON_SELECT, a new `CScriptEvent` (0x0069BAC0) with its
    // type (+0x20), creator (+0x24) and target (+0x28) set (0x00639F34-0x00639F4A) and its data arrays left empty.
    if set_selection(world, o, true) {
        let mut event = crate::scripting::events::EventData::new(ON_SELECT);
        event.creator = o;
        event.target = o;
        // `CCObject::RunEventScript` (0x00639F58, `CALL 0x00698960`): the script runs inside the select, not at the frame.
        f.run_event_script(o, event);
    }
    true
}

/// `GameModeExplore::HandleMessage_SelectPartyMemberUnderCursorMessage` (0x0070C0B0): the cursor's object (explore+0xCC,
/// the hover `UpdateCursor` 0x0070F270 keeps) is selected as a click selects it ([`select`], `CALL 0x00639E50`), the
/// message's byte (+4, the `1` of `SelectPartyMemberUnderCursorMessage 1`, bound with Shift) as `add`. The message is
/// handled whatever the select answers (`MOV AL,0x1` at 0x0070C0D2), so a member the select refuses is not passed on.
pub fn handle_message_select_party_member_under_cursor_message(
    f: &mut crate::scripting::functions::Functions<'_>,
    object: u32,
    add: bool,
) -> bool {
    select(f, object, add);
    true
}

/// `CCPlayer::SetControlled` (0x0069D540), as the selection's observer runs it on every change of the selection with the
/// selection's first (`CCParty::OnSelectionChanged` 0x00637220 -> `CCParty::SetControlled` 0x0062F260): `old` is the
/// creature controlled before the change. Nothing for a null creature (0x0069D554: the selection left with none, so no AI
/// level is refreshed and no area made current) or the one already controlled (0x0069D55C). Else the old and the new
/// creature's AI levels are given again (slot 0x154, 0x0069D5C2 and 0x0069D5CE), and where their areas differ (0x0069D5D2)
/// the new area is made the current one (CALL 0x006880E0 at 0x0069D5DC) and the old one not (0x0069D5E9).
fn set_controlled(world: &mut World, old: u32) {
    let new = controlled(world);
    if new == old || !is_creature(world, new) {
        return;
    }
    let area_of = |world: &World, o: u32| {
        world
            .get(o)
            .filter(|c| c.kind == ObjectType::Creature)
            .map(|c| c.area)
            .filter(|&a| world.get(a).is_some())
    };
    let (was_in, now_in) = (area_of(world, old), area_of(world, new));
    update_ai_level(world, old);
    update_ai_level(world, new);
    if was_in != now_in {
        if let Some(area) = now_in {
            set_current(world, area);
        }
        if let Some(area) = was_in {
            set_current(world, area);
        }
    }
}

/// `CCParty::Deselect` (0x00639DB0): nothing for a creature not selected (its own `VectorContains` test at 0x00639DC5, then
/// the creature looked up, 0x00639DD9); with more than one selected (0x00639DF5) it is taken out (0x00639E13, 0x00639E2C),
/// else the selection cycles to the next character (`CycleSelection(1)`, 0x00639DFE). Its callers need not test the
/// selection first. Taken out, the selected creatures' observer runs (slot +0x24 at 0x00639E38, `OnSelectionChanged`
/// 0x00637220): where it was the first, control passes to the next first ([`set_controlled`]).
///
/// The selection counted and kept is the one read ([`selection`]: the creatures that exist). The exe's two lists hold no
/// id whose creature is gone: a member destroyed is taken out of them (`~CCCreature` 0x006BAFE0 -> `CCParty::Remove`
/// 0x006377E0, [`remove_destroyed`]), and the observer rebuilds the ids from the creatures (`RebuildSelectionIds`
/// 0x00634260). Paragon's stored list drops the id of a selected creature outside the active party, which `Remove` does not
/// touch, only when read, so it is not counted here and goes as the list is written.
///
/// Not ported: its answer (AL 1 where it acted, 0x00639E05 and 0x00639E3C, else 0), which no caller reads (0x00639EE0,
/// 0x006A5F6A, 0x00712D81, 0x007AB4C7); the second list (+0x194, 0x00639E2C), the selection being kept once.
pub fn deselect(world: &mut World, o: u32) {
    let s = selection(world);
    if !s.contains(&o) {
        return;
    }
    if s.len() > 1 {
        let old = controlled(world);
        world.party_state.selection = s.into_iter().filter(|&c| c != o).collect();
        world.party_state.selection_changed = true;
        set_controlled(world, old);
    } else {
        select_next(world, 1);
    }
}

/// The party bar's slots (CCParty+0xC8, built by 0x00635B60): the active party in its order, the first four (the four-entry
/// arrays made at 0x00635B8F, the walk's `CMP dword ptr [ESP + 0x14], 0x4` at 0x00635CB7).
const BAR_SLOTS: usize = 4;

/// The party bar as the GUI's `Party.*` tokens read it (`CCParty::RebuildBar` 0x00635B60).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartyBar {
    /// `Party.Members`: the first four of the active party that exist and are no summoned creature, in the party's order
    /// (slots +0xC8; the empty slots read -1 and are not listed).
    pub members: Vec<u32>,
    /// Each slot's summon (+0x100, stored at 0x00635F2E), slot for slot with `members`: the member's `SummonedCreatureID`
    /// (+0x614, read at 0x00635DAC), `OBJECT_INVALID` (the attribute's -1) for a member with none.
    pub summons: Vec<u32>,
    /// `Party.SelectableMemberCount` (+0x154, set at 0x00635F70): the walked members that exist, are pickable
    /// ([`is_pickable`], vslot 0x190 at 0x00635D09) and are not dead (vslot 0x1D0 answering 0, 0x00635D1D). It is counted
    /// before the summoned skip (0x00635D28), so a summoned creature walked counts though it has no slot. A member of the
    /// party is always pickable (its in-party byte, +0x4F8), so in effect the living count.
    pub selectable: usize,
    /// `Party.SelectedCount` (+0x164, 0x00635EDF-0x00635EE6): the bar's slots whose member is in the selection (+0x184), and
    /// the slots whose summon is. The exe's member flag tests the selection against slot k of the bar the last rebuild
    /// stored (`GetAddress_0xC` of +0xC8 at 0x00635DDC, read before the new slots are set at 0x00635F18), not the member it
    /// has just put there (the summon's flag does test the new summon, 0x00635E62). A reorder within the four keeps the
    /// count. Only a rebuild that changes which ids are on the bar (a join or leave, `RefreshPoolMemberState` 0x006BBCB0)
    /// can count differently, and only until the next rebuild. Paragon builds the bar as it is read, keeping no earlier
    /// bar, so it counts the current slots.
    pub selected: usize,
}

/// `CCParty::RebuildBar` (0x00635B60), the bar of the active party (+0x238): the walk stops once four slots are filled
/// (0x00635CBC); a member with no creature is skipped (0x00635CF9) and takes no slot; one that is a summoned creature (its
/// `IsSummonedCreature` byte, +0x604+0xC, 0x00635D32) is counted where selectable but takes no slot either: it is on the
/// bar as its summoner's slot's summon. Not kept: the stored bar the member's selected flag reads (0x00635DDC, see
/// [`PartyBar::selected`]) and the per-slot flag arrays (+0xE4, +0x11C), which the GUI has from the selection itself.
pub fn party_bar(world: &World) -> PartyBar {
    use crate::game::creature_update::{IS_SUMMONED_CREATURE, SUMMONED_CREATURE_ID};
    let selection = selection(world);
    let mut bar = PartyBar::default();
    for id in members_in_order(world) {
        if bar.members.len() == BAR_SLOTS {
            break;
        }
        let Some(creature) = world.get(id).filter(|o| o.kind == ObjectType::Creature) else {
            continue;
        };
        if is_pickable(world, id) && !world.creature_dead(id) {
            bar.selectable += 1;
        }
        if creature.state.get(IS_SUMMONED_CREATURE).is_some_and(|&s| s != 0) {
            continue;
        }
        // The attribute is -1 until `RefreshPoolMemberState` finds a link (`PUSH -1` at 0x006BBED1).
        let summon = creature
            .state
            .get(SUMMONED_CREATURE_ID)
            .map_or(OBJECT_INVALID, |&s| s as u32);
        bar.selected += usize::from(selection.contains(&id)) + usize::from(selection.contains(&summon));
        bar.members.push(id);
        bar.summons.push(summon);
    }
    bar
}

impl PartyBar {
    /// The party's +0x100 as `RebuildBar` stores it (0x00635F2E): a four-entry array made all -1 (0x00635C27), each filled
    /// slot's summon written over its -1 (0x00635DB1), so the slots past the members, and a member with no summon, read
    /// `OBJECT_INVALID`.
    pub fn summon_slots(&self) -> [u32; BAR_SLOTS] {
        let mut slots = [OBJECT_INVALID; BAR_SLOTS];
        for (slot, &summon) in slots.iter_mut().zip(&self.summons) {
            *slot = summon;
        }
        slots
    }
}

/// The step `SelectNextCharacterMessage`'s handler hands `CCParty::CycleSelection` (`MOV dword ptr [ESP + 0x4], 0x1` at 0x00636E20).
pub const CYCLE_NEXT: i32 = 1;
/// The step `SelectPreviousCharacterMessage`'s handler hands it (`MOV dword ptr [ESP + 0x4], 0xffffffff` at 0x00636E30).
pub const CYCLE_PREVIOUS: i32 = -1;

/// The next (`step` 1) or previous (-1) character made the selection (0x00636CD0, `CycleSelection(1)` / `(-1)` by the handlers of
/// `SelectNextCharacterMessage` 0x00636E20 and `SelectPreviousCharacterMessage` 0x00636E30), from the
/// controlled creature along the bar, past the uncontrollable and the dead; nothing where the
/// controlled creature is not on the bar (nobody controlled, or a fifth member), as the exe's
/// index of -1 (0x00636D35) returns. Wrapping round to the controlled creature itself changes
/// nothing: it stays selected, a corpse if it is one.
pub fn select_next(world: &mut World, step: i32) {
    let mut party = members_in_order(world);
    party.truncate(BAR_SLOTS);
    let n = party.len() as i32;
    let Some(at) = party.iter().position(|&o| o == controlled(world)) else {
        return;
    };
    let at = at as i32;
    // Wrapping round reaches the controlled creature itself, taken before any test (0x00636D98): the selection collapses to it.
    let controlled = controlled(world);
    if let Some(next) = (1..=n)
        .map(|i| party[(at + step * i).rem_euclid(n) as usize])
        .find(|&o| o == controlled || selectable(world, o))
    {
        set_selection(world, next, true);
    }
}

/// Select all, a toggle (`CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40): where as many are selected
/// as the active party has living members, the selection collapses to its first (`SetSelection(first, 0, 1)`, no
/// Click), or stays empty where both are none; else every controllable living member is appended
/// (`SelectAllControllable` 0x00635860).
pub fn select_all(world: &mut World) {
    let living = members_in_order(world)
        .into_iter()
        .filter(|&o| world.get(o).is_some() && !world.creature_dead(o))
        .count();
    let s = selection(world);
    // The toggle compares the selection's size with the living count, not membership (CMP at 0x00636ECB, JNZ to
    // SelectAllControllable): a dead member selected, or no living member with someone selected, gives the append branch.
    if s.len() == living {
        if let Some(&first) = s.first() {
            set_selection(world, first, false); // ToggleFullPartySelect's call, 0x00636F0D
        }
        return;
    }
    selection::select_all_controllable(world); // 0x00636F39
}

/// The run/walk key (`CCParty::HandleMessage_ToggleRunWalkMessage` 0x0062EC60): flips the party's run/walk toggle
/// (+0x4A8) and answers that it took the message.
pub fn handle_message_toggle_run_walk_message(world: &mut World) -> bool {
    world.party_state.run = !world.party_state.run;
    true
}

/// The hold key (`CCParty::HandleMessage_ToggleHoldPartyMessage` 0x0062F1F0): sets the party's HoldPositions attribute
/// (+0xA4) to the opposite of its value (its byte +0xC, 0x00838210; the set through the attribute's slot +0x54, whose
/// observers the interface's tree follows, `gui.rs`'s copy into `tree.hold`), and answers that it took the message.
pub fn handle_message_toggle_hold_party_message(world: &mut World) -> bool {
    world.party_state.hold = !world.party_state.hold;
    true
}

/// F1 to F4 (`CCParty::HandleMessage_SelectPartyMemberIndexMessage` 0x00639FB0): the message's slot (its word at +4,
/// 0x00639FBA) names the party bar's member there (+0xC8, [`party_bar`]: a summoned creature or a missing one takes no
/// slot), which is selected as a click selects it ([`select`], `CALL 0x00639E50` at 0x0063A00C), the message's byte at +6
/// (0x0063A002, Shift's "Inclusive" bindings) adding it. A slot past the bar's members selects no one (`JNC` at
/// 0x00639FE3; the exe's empty slot holds -1, which `Select` finds no creature for). The message is always taken
/// (`MOV AL, 0x1` at 0x0063A014).
pub fn handle_message_select_party_member_index_message(
    f: &mut crate::scripting::functions::Functions<'_>,
    index: u16,
    add: bool,
) -> bool {
    if let Some(&member) = party_bar(&*f.world).members.get(usize::from(index)) {
        select(f, member, add);
    }
    true
}

/// The party AI switch of a follower (`IsPartyAIEnabled`, the tactics' `Enabled`, +0x5C): the
/// tactics screen's AI button sets it, the host's here. Only followers have tactics (a
/// follower-map entry's): one outside the pool has none and answers false.
pub fn party_ai(world: &World, o: u32) -> bool {
    is_creature(world, o) && in_pool(world, o) && world.get(o).is_some_and(|c| !c.creature.party_ai_off)
}

/// Switches a follower's party AI (the tactics screen's AI button).
pub fn set_party_ai(world: &mut World, o: u32, on: bool) {
    if let Some(c) = world.get_mut(o) {
        c.creature.party_ai_off = !on;
    }
}

/// `ScriptBackend::ForScript_AddNonPartyFollower` 0x006342E0, which the script command and the creature load both call: a
/// creature in neither the list nor the pool joins the list, UpdateAILevel is run on it (0x00634347) and it is made active if
/// IsActive says it is not (0x0063436E); true. Else false.
pub fn add_non_party_follower(world: &mut World, o: u32) -> bool {
    let creature = is_creature(world, o);
    let in_pool = pool(world).contains(&o);
    let list = &mut world.party_state.non_party;
    let added = creature && !in_pool && !list.contains(&o);
    if added {
        list.push(o);
        if let Some(c) = world.get_mut(o) {
            c.lod_class = crate::world::LOD_CLASS_PARTY; // 0x00634352
        }
        update_ai_level(world, o); // 0x00634347
        let active = world.get(o).is_some_and(|c| c.is_active()); // IsActive, 0x00634360
        if !active {
            world.set_active(o, true);
        }
        // The band pass is asked at once (0x00634378).
        world.band_pass_due = true;
    }
    added
}

/// A follower's state as a save's load puts it back (issue #20): the state as it was, with the
/// follower-map entry and tactics made anew as joining the pool makes them, and none of
/// SetFollowerState's work (the group, the activation, the selection): the save keeps those.
pub fn restore_follower_state(world: &mut World, o: u32, state: i32) {
    if !is_creature(world, o) || !(1..=7).contains(&state) {
        return;
    }
    if let Some(c) = world.get_mut(o) {
        c.state.insert("follower_state", state);
    }
    renew_follower_entry(world, o);
    note_pooled(world, o);
    // A pool member's load puts its follower state back through `ScriptBackend::SetFollowerState` (0x0063B9A0: CALL at 0x006BEAA1 in
    // `CCCreature::LoadFromStruct`, and at 0x006A8B46 in `CCreature::RestoreState`), which joins the pool through `AddToPool`
    // (CALLs at 0x0063B9D9 and 0x0063BA00), whose `EnsurePartyData` (CALL 0x0071CCD0 at 0x0063A11C) makes the data before
    // the stats' load gives it its saved bars (`LoadQuickbars` 0x0062C3D0, CALL at 0x0071EEE2, only where the data exists).
    crate::gui::quickbar::ensure_party_data(world, o); // 0x0063A11C, reached from 0x006BEAA1
    // A load reads no saved active list: `CCParty::Load` (0x00637D50) loads each creature of the saved list, whose
    // `LoadFromStruct` (0x006BE980) calls `SetFollowerState` (0x0063B9A0) and so `CCParty::Add` (0x00637560), the rank rule.
    // A member the save restores is in the active party as `CCParty::Add` leaves one (0x00637760).
    if in_party(world, o) // 0x006A8B06: RestoreState's add
        && let Some(c) = world.get_mut(o)
    {
        c.lod_class = crate::world::LOD_CLASS_PARTY;
    }
    note_joined(world, o);
}

/// `CCCreature::LoadFromStruct` (0x006BE980): whether a creature a save's load restores is active. The common read gives it
/// its saved SavegameObjectActive first (`CCObject::LoadFromStruct` 0x00698ED0, the byte +0x2C5 at 0x006990B9), then the
/// creature's read of SavegamePartyMembers (0x3F4B) writes that byte 1 for a follower saved ACTIVE or LOCKED_ACTIVE
/// (0x006BEA63 `CMP BL,0x1`, 0x006BEA68 `CMP BL,0x7`, the store at 0x006BEA6D), whatever Active it was saved with: a
/// member of the active party always comes back in play. Any other state, or none (0), leaves the saved flag.
pub fn load_from_struct_active(saved_active: bool, follower_state: i32) -> bool {
    saved_active || matches!(follower_state, ACTIVE | LOCKED_ACTIVE)
}

/// `CCCreature::ForScript_SetControllable` (0x006A5F40), which the script command (0x00660FF0) and a save's load of a
/// creature (`CCCreature::LoadFromStruct` 0x006BE980, the call at 0x006BEEA1 with SavegameCreatureControllable) both call:
/// the creature's controllable byte (+0x7F9), and for one made uncontrollable the party's Deselect of it (0x006A5F65), then,
/// where nobody is controlled after it (0x006A5F79), the first living controllable member of the active party selected
/// (`SelectFirstControllable` 0x00636C00).
pub fn for_script_set_controllable(world: &mut World, o: u32, controllable: bool) {
    let Some(c) = world.get_mut(o) else { return };
    c.state.insert("controllable", controllable.into());
    if controllable {
        return;
    }
    // CCParty::Deselect with the id whenever the party exists: it tests the selection itself.
    deselect(world, o); // CALL 0x006A5F65
    if controlled(world) == OBJECT_INVALID {
        // SelectFirstControllable 0x00636C00: with none found the loop ends and returns at 0x00636C2B; the
        // SetSelection(-1) tail (0x00636CAE) cannot be reached, so nothing is selected or reset.
        if let Some(first) = members_in_order(world) // 0x00636C00, called at 0x006A5F80
            .into_iter()
            .find(|&p| selectable(world, p))
        {
            set_selection(world, first, true); // 0x00636CA6, SelectFirstControllable's SetSelection(id, 1, 1)
        }
    }
}

/// The notice AdjustFollowerApproval(bNotify) queues on the party (party+0x330, type 8, 0x006298F0; Party.md): the raw
/// amount asked for, not the change made after the clamp. Each call is queued as it came, in order: the merging with the
/// follower's alert is `Notifications::AddApprovalChange`'s (`Alerts::add_approval_change`), which the host applies to each.
fn queue_approval_notice(world: &mut World, follower: u32, amount: i32) {
    world.interface.approval_notices.push((follower, amount));
}

/// The party's approval records as a save keeps them (PRTY's SavegamePartyApprovalList 16275, one APRV each: the follower's
/// object id and its Approval), those of the creatures SetFollowerApprovalEnabled made one for, by id, each with its
/// Desc (SavegamePartyApprovalDesc 16297, the string reference SetFollowerApprovalDescription gave; none until then).
pub fn approval_records(world: &World) -> Vec<(i32, i32, Option<u32>)> {
    let found: Vec<(i32, i32, Option<u32>)> = world
        .ids()
        .into_iter()
        .filter(|&o| {
            world
                .get(o)
                .is_some_and(|c| c.state.get("approval_enabled").copied().unwrap_or(0) != 0)
        })
        .map(|o| {
            let state = |k: &str| world.get(o).and_then(|c| c.state.get(k).copied());
            (
                o as i32,
                state("approval").unwrap_or(0),
                state("approval_description").map(|d| d as u32),
            )
        })
        .collect();
    // In the order the records were made (a file's own order on a load), then by id.
    let seq = |id: i32| {
        world
            .get(id as u32)
            .and_then(|c| c.state.get("approval_seq").copied())
            .unwrap_or(i32::MAX)
    };
    // Those a load had no creature for stand in their places, unless a creature has taken one since.
    let mut placed: Vec<(i32, (i32, i32, Option<u32>))> = found.iter().map(|r| (seq(r.0), *r)).collect();
    placed.sort_unstable();
    let unplaced = world
        .party_state
        .approval_unplaced
        .iter()
        .filter(|(_, r)| !found.iter().any(|f| f.0 == r.0));
    placed.extend(unplaced.copied());
    placed.sort_by_key(|(seq, r)| (*seq, r.0));
    placed.into_iter().map(|(_, r)| r).collect()
}

/// The next place in the approval list: one past the highest a record holds.
fn next_approval_seq(world: &World) -> i32 {
    world
        .ids()
        .into_iter()
        .filter_map(|o| world.get(o)?.state.get("approval_seq").copied())
        .chain(world.party_state.approval_unplaced.iter().map(|(s, _)| *s))
        .max()
        .map_or(0, |m| m + 1)
}

/// `ScriptBackend::ForScript_SetFollowerApprovalEnabled` (0x00635960): the party's approval list (+0x300) is searched for
/// the first record whose follower id (+0x58) is `follower` (`CMP` at 0x006359E8). Found, disabling deletes it (removed
/// from the list, 0x00635A32, and destroyed, slot +0x10 at 0x00635A40: its approval and description go with it) and
/// enabling leaves it; not found, enabling makes a new record (`PartyMemberApproval`, 0x00630580: approval 0, no
/// description) with that id (slot +0x54 at 0x00635A60) at the list's end (0x00635A69) and disabling does nothing. The id
/// need not be a creature's: one that is not keeps its record unplaced, as [`restore_approval`] keeps a load's. The list's
/// closing call (slot +0x24 on +0x300, 0x00635A77) keeps no state Paragon has.
pub fn for_script_set_follower_approval_enabled(world: &mut World, follower: u32, enabled: bool) {
    let mut own = is_creature(world, follower)
        && world
            .get(follower)
            .is_some_and(|c| c.state.get("approval_enabled").copied().unwrap_or(0) != 0);
    let mut unplaced = world
        .party_state
        .approval_unplaced
        .iter()
        .position(|(_, r)| r.0 as u32 == follower);
    // The exe's list has one record an id, whoever has the id: a record kept unplaced whose id a creature has since
    // taken is that creature's record (the match at 0x006359E8), so it is placed on it, in its place in the list.
    if !own
        && is_creature(world, follower)
        && let Some(at) = unplaced
    {
        let (seq, (_, approval, description)) = world.party_state.approval_unplaced.remove(at);
        if let Some(c) = world.get_mut(follower) {
            c.state.insert("approval_enabled", 1);
            c.state.insert("approval_seq", seq);
            c.state.insert("approval", approval);
            match description {
                Some(d) => c.state.insert("approval_description", d as i32),
                None => c.state.remove("approval_description"),
            };
        }
        own = true;
        unplaced = None;
    }
    if own || unplaced.is_some() {
        if !enabled {
            // The record deleted (0x00635A32, 0x00635A40).
            if own {
                if let Some(c) = world.get_mut(follower) {
                    for key in ["approval_enabled", "approval_seq", "approval", "approval_description"] {
                        c.state.remove(key);
                    }
                }
            } else if let Some(at) = unplaced {
                world.party_state.approval_unplaced.remove(at);
            }
        } else if !own
            && is_creature(world, follower)
            && let Some(at) = unplaced
        {
            // The record a load kept for this id is the one found (0x006359EC) and kept as it is: now that a creature has the
            // id it is held on the creature, its place, approval and description unchanged, so the creature's approval
            // changes (ModifyFollowerApproval 0x006311A0) reach it.
            let (seq, (_, approval, desc)) = world.party_state.approval_unplaced.remove(at);
            if let Some(c) = world.get_mut(follower) {
                c.state.insert("approval_enabled", 1);
                c.state.insert("approval_seq", seq);
                c.state.insert("approval", approval);
                match desc {
                    Some(d) => c.state.insert("approval_description", d as i32),
                    None => c.state.remove("approval_description"),
                };
            }
        }
        return; // 0x00635A29: enabled, the record is kept as it is
    }
    if !enabled {
        return; // 0x006359FC
    }
    // A new record at the list's end (0x00630580, 0x00635A60, 0x00635A69).
    let seq = next_approval_seq(world);
    if is_creature(world, follower)
        && let Some(c) = world.get_mut(follower)
    {
        c.state.insert("approval_enabled", 1);
        c.state.insert("approval_seq", seq);
        c.state.insert("approval", 0);
        c.state.remove("approval_description");
    } else {
        world
            .party_state
            .approval_unplaced
            .push((seq, (follower as i32, 0, None)));
    }
}

/// An approval changed by `amount`, held within -100..100: the 32-bit sum, wrapping as the exe's `ADD` does, at or
/// below -100 is -100, at or above 100 is 100 (`CMP EAX,-0x64` 0x0063122C, `CMP EAX,0x64` 0x0063123A).
fn approval_after(approval: i32, amount: i32) -> i32 {
    approval.wrapping_add(amount).clamp(-APPROVAL, APPROVAL)
}

/// `CCParty::ModifyFollowerApproval` (0x006311A0): the first approval record of the follower (the party's list +0x300,
/// matched on its id +0x58) has its approval (+0x68) changed by `amount` (`approval_after`); with no record nothing is
/// changed. The list's own call that ends it (slot +0x24 on +0x300, 0x00631279) keeps no state Paragon has.
fn modify_follower_approval(world: &mut World, follower: u32, amount: i32) {
    if let Some(c) = world.get_mut(follower)
        && c.state.get("approval_enabled").copied().unwrap_or(0) != 0
    {
        let v = approval_after(c.state.get("approval").copied().unwrap_or(0), amount);
        c.state.insert("approval", v);
    }
}

/// `ScriptBackend::ForScript_GetFollowerApproval` (0x006341C0): the approval (+0x68, 0x00634243) of the first record in the
/// party's approval list (+0x300) whose follower id (+0x58) is the one asked (`CMP` at 0x0063421E); 0 where none is
/// (0x00634237). The list holds the records SetFollowerApprovalEnabled made (a creature's own) and those a load kept for an
/// id no creature has (`approval_unplaced`), one record an id: a creature's taken over an unplaced one, as
/// [`approval_records`] lists them.
pub fn for_script_get_follower_approval(world: &World, follower: u32) -> i32 {
    if let Some(c) = world.get(follower)
        && c.state.get("approval_enabled").copied().unwrap_or(0) != 0
    {
        return c.state.get("approval").copied().unwrap_or(0); // 0x00634243
    }
    world
        .party_state
        .approval_unplaced
        .iter()
        .find(|(_, r)| r.0 as u32 == follower)
        .map_or(0, |(_, r)| r.1) // 0x00634237: no record, 0
}

/// `ScriptBackend::ForScript_SetFollowerApprovalDescription` (0x00631290): the first record in the party's approval list
/// (+0x300) whose follower id (+0x58) is `follower` (`CMP` at 0x0063130C) has its description (+0x78) replaced by the
/// string reference's LocString (0x0063134B..0x00631382), its approval and place kept; with no record nothing is written
/// and none is made (0x00631319). The list holds a creature's own record and those kept unplaced for an id no creature has
/// (`approval_unplaced`), one record an id, as [`for_script_get_follower_approval`] finds them. The list's closing call
/// (slot +0x24 on +0x300, 0x0063138E) keeps no state Paragon has.
pub fn for_script_set_follower_approval_description(world: &mut World, follower: u32, strref: u32) {
    if let Some(c) = world.get_mut(follower)
        && c.state.get("approval_enabled").copied().unwrap_or(0) != 0
    {
        c.state.insert("approval_description", strref as i32);
        return;
    }
    if let Some((_, record)) = world
        .party_state
        .approval_unplaced
        .iter_mut()
        .find(|(_, r)| r.0 as u32 == follower)
    {
        record.2 = Some(strref);
    }
}

/// A load's approvals (the PRTY step 16275 of dev/SAVES.md, after the pool is placed), as `CCParty::Load` (0x00637D50)
/// makes them: each record's follower has SetFollowerApprovalEnabled(id, 1) (0x0063835C: a record, approval 0, made
/// where it has none), then `ModifyFollowerApproval(id, saved)` (0x00638365: the saved approval added to it, held to
/// -100..100), then its description (0x00638375). A record for an id no creature has is kept unplaced, as the exe's list
/// would hold it; the list holds one record an id (SetFollowerApprovalEnabled makes none where one is, 0x006359EC), so a
/// save has no second record of an unplaced id to add to the first.
pub fn restore_approval(world: &mut World, records: &[(i32, i32, Option<u32>)]) {
    for &(id, level, desc) in records {
        let o = id as u32;
        if !is_creature(world, o) {
            // The new record's 0 changed by the saved approval (0x00638365).
            let seq = next_approval_seq(world);
            let record = (id, approval_after(0, level), desc);
            world.party_state.approval_unplaced.push((seq, record));
            continue;
        }
        for_script_set_follower_approval_enabled(world, o, true); // CALL 0x00635960 at 0x0063835C
        modify_follower_approval(world, o, level); // CALL 0x006311A0 at 0x00638365
        if let Some(c) = world.get_mut(o) {
            match desc {
                Some(d) => c.state.insert("approval_description", d as i32),
                None => c.state.remove("approval_description"),
            };
        }
    }
}

/// DoAutoSave's request (513), taken: whether a script asked for an autosave since the host last looked.
pub fn take_autosave(world: &mut World) -> bool {
    std::mem::take(&mut world.interface.autosave_asked)
}

/// SaveGamePostCampaign's request (kind 3, 0x00660BE0), taken: whether the script asked since the host last looked.
pub fn take_post_campaign_save(world: &mut World) -> bool {
    std::mem::take(&mut world.interface.post_campaign_save_asked)
}

/// The approval notices waiting for the interface (the floating "approval changed" text), taken: follower and amount.
pub fn take_approval_notices(world: &mut World) -> Vec<(u32, i32)> {
    std::mem::take(&mut world.interface.approval_notices)
}

/// The level-up marks waiting for the interface (`Notifications::SetLevelUp`'s calls), taken: creature and flag.
pub fn take_level_up_notices(world: &mut World) -> Vec<(u32, bool)> {
    std::mem::take(&mut world.interface.level_up_notices)
}

/// The alerts the gold, tactics and ability commands raised, taken in order (see [`crate::gui::AlertRequest`]).
pub fn take_alert_requests(world: &mut World) -> Vec<crate::gui::AlertRequest> {
    std::mem::take(&mut world.interface.alert_requests)
}

/// The party's "Items received" alert, if one was raised since the last take (`Interface::items_alert`): the host's
/// notifications movie shows it as `Party.Alerts`' type 3.
pub fn take_items_alert(world: &mut World) -> bool {
    std::mem::take(&mut world.interface.items_alert)
}

/// EVENT_TYPE_GIFT_ITEM (script.ldf).
pub const GIFT_ITEM: i32 = 82;

/// The gift screen's give (GiftItemMessage, GameModeGUI::HandleMessage 0x00718210): an EVENT_TYPE_GIFT_ITEM (0x52, the store at
/// 0x0071828C), the item its object 0, from the hero to the follower, and nothing else, no check of the item or the follower:
/// the follower's `rules_core` reckons the approval and the module's handler moves the item (approval_h's
/// Approval_HandleGift, sp_module_item_acq). The exe delivers it at once (`AIMaster::DeliverNow`, the CALL at 0x007182A6), so
/// its handler has run when the message returns, then drains the events due (`AIMaster::Update(0)`, the CALL at 0x007182B8:
/// the unbudgeted drain, [`crate::vm::events::dispatch`]), which the frame's own drain would otherwise do later. Without a
/// script runner (a test's world) the event waits, due now, for the dispatcher ([`Functions::run_event_script`]).
pub fn gift_item(f: &mut Functions<'_>, follower: u32, item: u32) {
    let mut event = crate::scripting::events::EventData::new(GIFT_ITEM);
    event.creator = f.world.hero();
    event.target = follower;
    event.objects.push(item);
    f.run_event_script(follower, event);
    if let Some(scripts) = f.scripts.as_deref_mut() {
        let done = crate::scripting::events::dispatch(f.world, scripts, f.data);
        f.log.extend(done.log);
    }
}

/// SetFollowerState from the host (the remote control's, for testing a party): the script function's own work.
pub fn set_follower_state(world: &mut World, o: u32, state: i32) {
    Functions::new(world).set_follower_state(o, state);
}

/// `CCCreature::RestoreState` (vtable +0x158, 0x006A8AC0), run after a creature's load from a template (`CCPlayer::
/// LoadCreatureFromTemplate` 0x0069D87B, `CCArea::CreateObjectFromTemplate` 0x0068631A) and after an area's restore of its
/// objects (`CCArea::RestoreStateOnObjects` 0x0067C120). For the player's character (CharType 1, byte +0x7D4: what the hero
/// maker 0x0069D910 sets, `SetIsPlayerCharacter` 0x0069E480): every item on it, worn and carried, becomes droppable
/// (`ItemLocation::MakeAllItemsDroppable` 0x007614B0, the item's byte +0x4B0 = 1), it takes the party's group
/// (`SetGroupId(0)`, vtable +0x170), and a character outside the pool becomes an ACTIVE follower
/// (`SetFollowerState(id, 1)`). For every creature its AI level is chosen (`UpdateAILevel` 0x006A53E0, vtable +0x154, called at 0x006A8B5D) and
/// its cached IsHostile follows (0x006A8BC8).
///
/// Left to the host, which is where Paragon keeps them: the party's selection refresh the player's character ends with
/// (`CCParty::OnSelectionChanged` 0x00637220, 0x006A8B4D: the selected flags (+0xB70) and the controlled creature are read from
/// [`selection`] here, never cached, and the camera's focus on a change of control is the camera's, `camera.rs`), and the
/// animation the exe replays (`CCCreature::Play` of `GetNextAnimation` with blend -1.0, 0x006A8B85), which the creature's
/// own animation state holds. A hero outside the pool is made ACTIVE where the exe's `IsInPartyPool` finds it outside
/// (0x006A8B38); the hero has no such state here, as `RemoveFromPartyPool` (0x0063B8B0) refuses it (0x0063B90E) and
/// [`in_pool`] says so.
///
/// The droppable sweep covers the equipment (+0xBE0) and the backpack (the Inventory's +0x8), not its plot items
/// (Inventory +0x18, a location of its own that 0x006A8AC0 never passes to `MakeAllItemsDroppable`).
pub fn restore_state(world: &mut World, id: u32) {
    if world.is_hero(id) {
        let mut items: Vec<u32> = world
            .backpack(id)
            .iter()
            .copied()
            .filter(|&i| !world.get(i).and_then(|o| o.item.as_ref()).is_some_and(|d| d.plot))
            .collect();
        if let Some(c) = world.get(id) {
            items.extend(c.equipped.values().chain(c.weapon_sets.values()).copied());
        }
        for item in items {
            if let Some(data) = world.get_mut(item).and_then(|o| o.item.as_mut()) {
                data.droppable = true;
            }
        }
        let mut f = Functions::new(world);
        f.join_party_group(id);
        if !in_pool(f.world, id) {
            f.set_follower_state(id, ACTIVE);
        }
    }
    update_ai_level(world, id);
    crate::game::combat::perception::cache_hostility(world, id);
}

impl Functions<'_> {
    /// A creature added to the active party takes the party's group (read: ForScript_ADDTOPARTY
    /// 0x0063B9A0, for states 1 and 7, calls 0x00637560, which calls the creature's SetGroupId
    /// (vtable +0x170, CCCreature 0x006B8450) with party+0x1E4, the party's group id: 0, GROUP_PC,
    /// set by CCParty's constructor 0x0063A3C0 and never written again; lib-agent-2's reading,
    /// 2026-10-18, lib-agent-2-party-group.md). A creature already in the active party is skipped
    /// (the join's own test of the lists at +0x234 and +0x260), so a script's later SetGroupId on
    /// a member stands; leaving the party (0x006377E0) leaves the group as it is. A plot
    /// follower such as Alistair (template GroupId 3; WR_SetFollowerState gives GROUP_FRIENDLY
    /// to every state but ACTIVE, and joins no SetGroupId) so becomes the hero's group, hostile
    /// to what the party is hostile to: left in GROUP_FRIENDLY, wolves (group 4, hostile to
    /// GROUP_PC only) were no enemies of his and his AI only waited (#68).
    fn join_party_group(&mut self, o: u32) {
        let old = crate::game::combat::perception::group(self.world, o);
        if old == PARTY_GROUP {
            return;
        }
        if let Some(c) = self.world.get_mut(o) {
            c.state.insert("group", PARTY_GROUP);
        }
        crate::game::combat::perception::group_changed(self.world, o, old);
    }

    /// SetFollowerState (706, 0x0065E6E0 to the switch 0x0063B9A0, DAOLib dev/PARTY.md, read again 2026-11-06): INVALID
    /// (0) takes it out of the active party and the pool, its follower-map entry erased (not the
    /// hero, nor the active party's sole member, nor a creature outside the pool: 0x006377E0 and 0x0063B8B0 refuse); ACTIVE (1)
    /// and LOCKEDACTIVE (7) put it in the pool and the active party, activating it (a non-party follower in the pool alone);
    /// AVAILABLE (2), UNAVAILABLE (3) and SUSPENDED (5) out of the active party, in the pool, except the active party's sole
    /// member, which keeps its state; 4 and LOADING (6) nothing. Joining the pool makes its follower-map entry and tactics anew; the controlled
    /// creature leaving the active party gives control to the active party's first (#34).
    fn set_follower_state(&mut self, o: u32, state: i32) {
        if !is_creature(self.world, o) || matches!(state, 4 | 6) || !(0..=7).contains(&state) {
            return;
        }
        let hero = self.world.hero();
        let was_member = in_party(self.world, o);
        let was_in_pool = in_pool(self.world, o);
        // `ScriptBackend::SetFollowerState` (0x0063B9A0, a jump table at 0x0063BA0C over 0..=7): 0 is `Remove` then, where it
        // succeeded, `RemoveFromPartyPool` (`0063b9bb CALL 0x006377e0 / TEST EAX,EAX / JZ 0x0063ba06 / ... / CALL 0x0063b8b0`);
        // AVAILABLE, UNAVAILABLE and SUSPENDED are `Remove` then, where it succeeded, `AddToPool` (`0063b9f3 CALL 0x006377e0 /
        // TEST EAX,EAX / JZ 0x0063ba05 / ... / CALL 0x0063a020`). `CCParty::Remove` (0x006377E0) answers true for a creature not
        // in the active list (`006377f6 TEST AL,AL / JZ 0x0063799f`), and refuses (false) the active party's sole member
        // (`00637814 CMP EAX,0x1 / JA 0x00637820`, else `XOR EAX,EAX`); `RemoveFromPartyPool` (0x0063B8B0) refuses a creature
        // not in the pool, a pool of one (`0063b905 CMP EAX,0x1 / JBE 0x0063b917`) or the hero (`0063b90e CMP byte ptr
        // [ESI+0x7d4],0x1 / JNZ 0x0063b920`). So the sole member keeps its state, and the hero is never taken out of the pool.
        // For the hero not the sole member, the exe's 0 takes it off the active list (Remove goes through) and leaves its map
        // state as it was (RemoveFromPartyPool refuses); membership is the follower state alone here, so that pairing has no
        // form and the set is refused whole (a structural difference, listed on the hand-back).
        let removed = !was_member || members(self.world).len() > 1;
        // `RemoveFromPartyPool` (0x0063B8B0, unforced from here) refuses any creature whose CharType (+0x7D4) is 1, the
        // world's hero or another (`CMP byte ptr [ESI+0x7d4],0x1 / JNZ` at 0x0063B90E), and the pool's only member
        // (`CMP EAX,0x1 / JBE` at 0x0063B905). The exe's list holds no destroyed creature (`~CCCreature` 0x006BAFE0 takes it
        // out, forced), so a member whose object is gone, the hero's too, is not counted.
        let pool_of_one = || {
            pool(self.world)
                .into_iter()
                .filter(|&p| is_creature(self.world, p))
                .count()
                < 2
        };
        let refused = match state {
            0 => !removed || !was_in_pool || o == hero || self.world.is_hero(o) || pool_of_one(),
            AVAILABLE | UNAVAILABLE | SUSPENDED => !removed,
            _ => false,
        };
        if refused {
            return;
        }
        // `CCParty::Add` (0x00637560) refuses a creature in the active list already (`00637590 LEA ESI,[EDI+0x234] / CALL
        // 0x008663a0 / ... / JNZ 0x006377cb`) or a non-party follower (`006375ab LEA ECX,[EDI+0x260] / CALL 0x008663a0 / ... / JNZ
        // 0x006377cb`): such a one is put in the pool with the state by `AddToPool` alone.
        let joins = matches!(state, ACTIVE | LOCKED_ACTIVE) && !was_member && !is_non_party_follower(self.world, o);
        let was_controlled = o == controlled(self.world);
        if state == 0 {
            if let Some(c) = self.world.get_mut(o) {
                c.state.remove("follower_state");
            }
            renew_follower_entry(self.world, o);
        } else {
            self.set_state(o, "follower_state", state);
            if !was_in_pool {
                renew_follower_entry(self.world, o);
            }
            if joins {
                self.set_active(o, true);
                self.join_party_group(o);
            }
        }
        // A creature joining the pool has its own Inventory replaced by the party's (0x0063A020 to
        // 0x006A8C10: DAOLib dev/script_commands/inventory.md, "The party's inventory is one object"):
        // its items moved in (merged into stacks, the slot limit kept: `join_inventory`), its money added
        // to the purse, and the old Inventory dropped. Leaving the pool (0x0063B8B0, or the creature's
        // destructor) gives the creature a new empty Inventory of its own (0x006A29A0); the party's and its
        // items stay as they are (lib-agent-2-pinv-events.md).
        // The pool's join copies the party's AutoLevelDefault to the creature's auto level-up unless that is 2 (forced), by
        // SetAutoLevelUp at 0x0063A0C1, before EnsureCreatureAbilities (0x0063A11C) makes the creature's abilities: so only a
        // creature that already has the data (one joining again) takes it (DAOLib dev/script_commands/inventory.md).
        if !was_in_pool
            && in_pool(self.world, o)
            && self.world.interface.quickbars.contains_key(&o)
            && self.world.interface.auto_level_up.get(&o) != Some(&2)
        {
            let auto = i32::from(self.world.party_state.auto_level_default);
            self.world.interface.auto_level_up.insert(o, auto);
        }
        // Then the party data is made where the creature has none (`EnsurePartyData`, CALL at 0x0063A11C).
        if !was_in_pool && in_pool(self.world, o) {
            crate::gui::quickbar::ensure_party_data(self.world, o); // CALL 0x0071CCD0 at 0x0063A11C
        }
        // The join's end (`AddToPool` 0x0063A020): a creature whose CharType (+0x7D4) is 1 is made the party's hero
        // (`CMP byte ptr [EDI+0x7D4],0x1 / JNZ` at 0x0063A14D, `CALL 0x00630240` at 0x0063A159), which names the party
        // after it ([`names::set_hero`]), and its tag is not looked at (`JMP 0x0063A1AA` at 0x0063A15E). The world's own
        // hero is in the pool as the world makes it (`in_pool`), so it never comes here; its names are set where it is made
        // (`game::party::names::set_hero`: chargen and a load).
        // Any other creature whose tag (+0xB8) is gen00fl_dog (0x0063A172) gives the party's dog name (+0x48C) its own
        // LocString text (+0xD4), here the object's "name" string where the host has given it one (core keeps no template
        // LocString, so a dog with no name there leaves the dog's name as it was).
        let joined_pool = !was_in_pool && in_pool(self.world, o);
        if joined_pool && self.world.is_hero(o) {
            names::set_hero(self.world, self.data, o); // CALL 0x00630240 at 0x0063A159
        } else if joined_pool
            && let Some(name) = self
                .world
                .get(o)
                .filter(|c| c.tag.eq_ignore_ascii_case("gen00fl_dog"))
                .and_then(|c| c.strings.get("name").filter(|n| !n.is_empty()).cloned())
        {
            self.world.party_state.names.dog = name;
        }
        if !was_in_pool && o != hero && in_pool(self.world, o) {
            self.join_inventory(o);
            item_abilities::on_join_pool(self.world, o);
        }
        if was_in_pool && !in_pool(self.world, o) {
            item_abilities::on_leave_pool(self.world, o);
        }
        if was_member && !in_party(self.world, o) {
            left_active_party(self.world, o, was_controlled);
        }
        note_pooled(self.world, o);
        if was_member != in_party(self.world, o) {
            note_joined(self.world, o);
            // `CCParty::Add` (0x00637560) asks the band pass at once (0x00637786).
            if !was_member {
                self.world.band_pass_due = true;
                // The first to join an empty active list is made the leader and the selection (`0063769e CMP ESI,0x1 / JNZ
                // 0x006376c0 / ... / CALL 0x006368f0`, the list's count 1 after the add).
                if members(self.world) == [o] {
                    self.world.party_state.leader = o;
                    set_selection(self.world, o, false);
                }
            }
        }
        // The party's tracking is worked out again by the add to the active party (0x006377AD, in 0x00637560) and by
        // the removal (0x00637990, in 0x006377E0): the two of 0x00631F30's six callers that are here (perception.rs).
        if was_member != in_party(self.world, o) {
            // `CCParty::Add` files the creature under class 0 (0x00637760), `Remove` under 1 (0x0063791A).
            let class = if in_party(self.world, o) {
                crate::world::LOD_CLASS_PARTY
            } else {
                crate::world::LOD_CLASS_LEFT
            };
            if let Some(c) = self.world.get_mut(o) {
                c.lod_class = class;
                if class == crate::world::LOD_CLASS_LEFT {
                    // `CCParty::Remove` also gives the model no unavailable levels (`SetUnavailableLevels(0)`, 0x00637913).
                    c.unavailable_levels = 0;
                }
            }
            self.refresh_survival();
        }
        // The party code runs UpdateAILevel (0x006378F8, 0x006342E0, 0x00631E00).
        update_ai_level(self.world, o);
    }

    /// A creature's own backpack and money into the party's (see `set_follower_state`), as the pool
    /// join's move does (CCCreature 0x006A8C10, lib-agent-2-pinv-events.md): each item merged onto a
    /// stack of the party's where one takes it, else added while the backpack has room (the limit kept:
    /// only the global flag 2 is set, so no INVENTORY events and no CanAdd bypass). The old Inventory is
    /// then deleted with its list (its scalar deleting destructor, slot 0 with 1, CALL at 0x006A8CCF), and
    /// the Backpack's destructor moves and deletes no item: an item that fit nowhere is dropped from every
    /// list, the creature's own included, and its object is left as it was.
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

    fn state(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }

    fn set_state(&mut self, o: u32, key: &'static str, v: i32) {
        if let Some(o) = self.world.get_mut(o) {
            o.state.insert(key, v);
        }
    }

    /// Whose money a creature's is: the party's purse (`Inventory`+0x28 of the party object) for a member
    /// of the party pool, else its own; none for anything not a creature.
    pub(crate) fn purse(&self, o: u32) -> Option<u32> {
        is_creature(self.world, o).then(|| self.world.pack_of(o))
    }

    /// A party function by its number (one `arity` lists).
    pub(crate) fn party_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // Money, a creature's alone, in copper: a member of the party pool's is the party's purse,
            // shared (the exe replaces its inventory with the party's when it joins the pool, its
            // money moved in: DAOLib dev/script_commands/inventory.md), kept on the party object;
            // SetFollowerState moves a joining creature's own money in. The notice (bNotify) is
            // the interface's.
            GET_CREATURE_MONEY => {
                // GetCreatureMoney (0x0066A980): 0 for anything not a creature.
                let o = m.pop_object()?;
                let v = if self.purse(o).is_some() {
                    self.world.money(o)
                } else {
                    0
                };
                m.push(Value::Int(v));
            }
            SET_CREATURE_MONEY => {
                // SetCreatureMoney (0x0066AA00 = SETGOLD): the total as given, no clamp (a negative one is
                // kept); nothing for anything not a creature. A member of the active party, bNotify set and the total
                // changed: `Notifications::AddMoney(new - old)` (0x0066AB16).
                let coppers = m.pop_int()?;
                let o = m.pop_object()?;
                let notify = m.pop_int()? != 0;
                if self.purse(o).is_some() {
                    let old = self.world.money(o);
                    self.world.set_money(o, coppers);
                    if notify && coppers != old && in_party(self.world, o) {
                        let change = coppers.wrapping_sub(old);
                        self.world
                            .interface
                            .alert_requests
                            .push(crate::gui::AlertRequest::Money(change));
                    }
                }
            }
            // AddCreatureMoney 0x0066AB30: handler (DAOLib dev/script_commands)
            ADD_CREATURE_MONEY => {
                // AddCreatureMoney (0x0066AB30 = ADDGOLD): `Money::Add` (0x007C9FE0) adds the amount to the total with no
                // clamp (a debit may take the purse below 0). A member of the active party, bNotify set and the amount
                // not 0: `Notifications::AddMoney(amount)` (0x0066AC04).
                let coppers = m.pop_int()?;
                let o = m.pop_object()?;
                let notify = m.pop_int()? != 0;
                if self.purse(o).is_some() {
                    self.world.purse_add(o, coppers);
                    if notify && coppers != 0 && in_party(self.world, o) {
                        self.world
                            .interface
                            .alert_requests
                            .push(crate::gui::AlertRequest::Money(coppers));
                    }
                }
            }

            // Control and leadership.
            // GetMainControlled 0x00660AE0: handler (DAOLib dev/script_commands)
            GET_MAIN_CONTROLLED => {
                // GetControlled (0x00660AE0): `GetControlledCreatureId` (0x005D5CA0 at 0x00660AF9) only where the client has a
                // party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x00660AF1 and 0x00660AF7: `get_party`); with none,
                // the -1 set up front (`OR EAX,-1` at 0x00660AEC), OBJECT_INVALID.
                let o = if get_party(self.world).is_some() {
                    controlled(self.world)
                } else {
                    OBJECT_INVALID
                };
                m.push(Value::Object(o)); // CALL 0x00A2D980 at 0x00660B05
            }
            SET_PRIMARY_CONTROLLED => {
                // SetPrimaryControlled (0x00661050, DAOLib dev/script_commands/spells_combat.md):
                // SetControllable(TRUE) on it, then, if it is alive, CCParty::SetSelection(id, 0, 1)
                // (0x006368F0): the selection made it, so it is controlled (#34, party.rs's
                // `set_selection`: a party member only, AI levels given, queues kept, no
                // ON_SELECT). The leader is left (the switch only compares it, 0x00636B25: the
                // party-rules reading of #34). All of it only where the client has a party (`GetParty` 0x005D57C0 at
                // 0x00661074, the JZ at 0x0066107D: `get_party`); with none, nothing. The exe crashes on an invalid or
                // non-creature object (SetControllable's null `this`, 0x00661092); here nothing is done.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066105B
                if get_party(self.world).is_some() && is_creature(self.world, o) {
                    for_script_set_controllable(self.world, o, true); // CALL 0x006A5F40 at 0x00661096
                    // The controllable byte (+0x7F9, 0x0066109F) was just set; the dead test is slot 0x1D0 (0x006610B2).
                    if !self.world.creature_dead(o) {
                        set_selection(self.world, o, false); // SetPrimaryControlled's call, 0x006610C2
                    }
                }
            }
            // SetPartyLeader 0x00661320: handler (DAOLib dev/script_commands)
            SET_PARTY_LEADER => {
                // SetPartyLeader (0x00636180, Party.md): the leader is any creature found, in the
                // active party or not; who the player controls does not change. Its move to the
                // front of the active party's stored list is done here, once (`move_to_front`, 0x00636216). The talk
                // table's gender is set from it (0x006361D5, called at 0x0066135A: female when the creature's gender is
                // 2), which the host's tables follow. Only where the client has a party (`GetParty` 0x005D57C0 at 0x0066134B,
                // the JZ at 0x00661352: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00661333
                if get_party(self.world).is_some() {
                    for_script_set_party_leader(self.world, o); // CALL 0x00636180 at 0x0066135A
                }
            }
            // SetControllable 0x00660FF0: handler (DAOLib dev/script_commands)
            SET_CONTROLLABLE => {
                // SetControllable (0x006A5F40, spells_combat.md): the flag on a creature alone. Made
                // uncontrollable, it is deselected (Deselect 0x00639DB0, as a death's: a sole
                // selected one gives way to the next character, or stays); only if nobody is then
                // controlled is the first member of the active party (in its order) controllable
                // and alive made the selection (0x00636C00), or none (-1: lib-agent-2-sel-start.md).
                let o = m.pop_object()?;
                let controllable = m.pop_int()? != 0;
                if !is_creature(self.world, o) {
                    return Ok(());
                }
                for_script_set_controllable(self.world, o, controllable);
            }
            // GetAutoLevelFollowers 0x00666300: handler (DAOLib dev/script_commands)
            GET_AUTO_LEVEL_FOLLOWERS => {
                // GetAutoLevelFollowers (0x00666300): the party's AutoLevelDefault (+0x84, getter 0x00838210), 0 or 1.
                m.push(Value::Int(i32::from(self.world.party_state.auto_level_default)));
            }

            // Followers.
            SET_FOLLOWER_STATE => {
                // SetFollowerState (0x0065E6E0): only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58,
                // the JZs at 0x0065E767 and 0x0065E776: `get_party`); with none, nothing. Before the set it sends online
                // telemetry ('GAME', with 'FJON' for a state not 0 on a creature outside the pool or 'FLEV' for 0 on one in
                // it) for a creature whose tag is not "player" (the `!=` 0x004C0E50 at 0x0065E890) and is a row of the
                // module's party picker table (column 0x88578372, 0x0065E8F9), the tag from its ninth character as the
                // text. `ForScript_SendOnlineTelemetry` (0x0047D4D0 at 0x0065E96A) returns at once with no online service
                // and changes no game state (gui/functions.rs), so it is not kept.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E732
                let state = m.pop_int()?; // CALL 0x00A2F3C0 at 0x0065E750
                if get_party(self.world).is_some() {
                    self.set_follower_state(o, state); // CALL 0x0063B9A0 at 0x0065E9B4
                }
            }
            // GetFollowerSubState 0x0065E9E0, IsFollowerLocked 0x0065EAD0: handler (DAOLib dev/script_commands)
            GET_FOLLOWER_SUB_STATE | IS_FOLLOWER_LOCKED => {
                // GetFollowerSubState, IsFollowerLocked (0x006328E0, 0x006329B0, Party.md): the
                // follower map's entry +4 and +8; 0 for a creature with no entry (not in the pool,
                // or not a creature at all). Both handlers ask only where the client has a party
                // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EA18 and 0x0065EA1F, 0x0065EB08 and
                // 0x0065EB0F: `get_party`); with none, 0 is pushed (`XOR ESI,ESI` at 0x0065E9F5, 0x0065EAE5).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E9F7, 0x0065EAE7
                let key = if command == GET_FOLLOWER_SUB_STATE {
                    "follower_substate"
                } else {
                    "follower_locked"
                };
                let v = if get_party(self.world).is_some() && has_follower_entry(self.world, o) {
                    self.state(o, key, 0)
                } else {
                    0
                };
                m.push(Value::Int(v));
            }
            // SetFollowerSubState 0x0065EA50, SetFollowerLocked 0x0065EB40: handler (DAOLib dev/script_commands)
            SET_FOLLOWER_SUB_STATE | SET_FOLLOWER_LOCKED => {
                // SetFollowerSubState (any int, as given), SetFollowerLocked (non-zero is 1)
                // (0x00632880, 0x00632950, Party.md): written to the follower map's entry, with no
                // event; a creature with no entry is given none. A locked follower's state is not
                // to be changed by the player through the interface (its doc comment), which has
                // no party picker yet; scripts may still change it. Both handlers write only where the
                // client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EAA3 and
                // 0x0065EAAA, 0x0065EB93 and 0x0065EB9A: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EA6E, 0x0065EB5E
                let v = m.pop_int()?; // CALL 0x00A2F3C0 at 0x0065EA8C, 0x0065EB7C
                if get_party(self.world).is_none() {
                    return Ok(());
                }
                if command == SET_FOLLOWER_SUB_STATE {
                    for_script_set_follower_sub_state(self.world, o, v); // CALL 0x00632880 at 0x0065EAB5
                } else {
                    for_script_set_follower_locked(self.world, o, v != 0); // SETNZ 0x0065EBA4, CALL 0x00632950 at 0x0065EBA9
                }
            }
            // GetFollowPartyLeader 0x0065EBC0: handler (DAOLib dev/script_commands)
            GET_FOLLOW_PARTY_LEADER => {
                // GetFollowPartyLeader (0x00632A80, Party.md): the follower map's entry +9; TRUE
                // for a creature with no entry (the backend's default). #34: a new entry is made
                // with it 1 (0x0063A0D5, DAOLib dev/PARTY.md), whoever the creature is. The handler asks only where the client
                // has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065EBF8 and 0x0065EBFF: `get_party`); with
                // none, 0 is pushed (`XOR ESI,ESI` at 0x0065EBD5), not the backend's TRUE.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EBD7
                let v = get_party(self.world).is_some() && for_script_get_follow_party_leader(self.world, o); // CALL 0x00632A80 at 0x0065EC06
                m.push(Value::Int(v.into())); // CALL 0x00A2D650 at 0x0065EC15
            }
            // SetFollowPartyLeader 0x0065EC30: handler (DAOLib dev/script_commands)
            SET_FOLLOW_PARTY_LEADER => {
                // SetFollowPartyLeader (0x00632A20, Party.md): non-zero is 1, written to the
                // follower map's entry, none given to a creature without one. Following itself is
                // the host's to play. The handler writes only where the client has a party (`g_clientExoApp`+0xD0 then its
                // +0x58, the JZs at 0x0065EC83 and 0x0065EC8A: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065EC4E
                let follow = m.pop_int()? != 0; // CALL 0x00A2F3C0 at 0x0065EC6C, SETNZ 0x0065EC94
                if get_party(self.world).is_some() {
                    for_script_set_follow_party_leader(self.world, o, follow); // CALL 0x00632A20 at 0x0065EC99
                }
            }
            // GetFollowerApproval 0x00661190 (ForScript_GetFollowerApproval 0x006341C0: the approval record of that follower id in the party's list, its approval attribute; 0 for none)
            GET_FOLLOWER_APPROVAL => {
                // Asked only where the client has a party (`GetParty` 0x005D57C0 at 0x006611B3, the JZ at 0x006611BE:
                // `get_party`); with none, the 0 set at 0x006611BA is pushed.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066119B
                let v = if get_party(self.world).is_some() {
                    for_script_get_follower_approval(self.world, o) // CALL 0x006341C0 at 0x006611C4
                } else {
                    0
                };
                m.push(Value::Int(v)); // CALL 0x00A2D650 at 0x006611D0
            }
            // AdjustFollowerApproval 0x006610D0: handler (DAOLib dev/script_commands)
            ADJUST_FOLLOWER_APPROVAL => {
                // Only where approval is enabled (SetFollowerApprovalEnabled made its record),
                // within -100..100 (0x006311A0, Party.md). bNotify queues the floating approval
                // notice for a pool member, record or not: the interface's, none here. All of it only where the client
                // has a party (`GetParty` 0x005D57C0 at 0x0066112E, the JZ at 0x00661135: `get_party`); with none, nothing.
                // bNotify is popped only for more than 2 arguments (0x0066110D), else 0: the default functions.rs puts in.
                // The handler queues an amount of 0 too; `Notifications::AddApprovalChange` (0x006298F0) adds nothing for
                // it (`Alerts::add_approval_change`), so none is queued here.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006610E5
                let amount = m.pop_int()?; // CALL 0x00A2F3C0 at 0x00661104
                let notify = m.pop_int()? != 0; // CALL 0x00A2F3C0 at 0x0066111F
                if get_party(self.world).is_none() {
                    return Ok(());
                }
                modify_follower_approval(self.world, o, amount); // CALL 0x006311A0 at 0x00661142
                // IsInPartyPool (0x006316F0 at 0x0066115F): the pool list +0x244.
                if notify && amount != 0 && pool(self.world).contains(&o) {
                    queue_approval_notice(self.world, o, amount);
                }
            }
            // SetFollowerApprovalEnabled 0x006611F0: handler (DAOLib dev/script_commands)
            SET_FOLLOWER_APPROVAL_ENABLED => {
                // Enabled with no record makes one, approval 0 and no description; disabled with
                // one deletes it, its approval and description lost (0x00635960, Party.md). Only where the client has a
                // party (`GetParty` 0x005D57C0 at 0x0066122B, the JZ at 0x00661232: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006611FE
                let enabled = m.pop_int()? != 0; // CALL 0x00A2F3C0 at 0x0066121C, SETNZ 0x0066123C
                if get_party(self.world).is_some() {
                    for_script_set_follower_approval_enabled(self.world, o, enabled); // CALL 0x00635960 at 0x00661243
                }
            }
            // SetFollowerApprovalDescription 0x00661250 (ForScript_SetFollowerApprovalDescription 0x00631290: the record of that follower id gets the description; none, nothing)
            SET_FOLLOWER_APPROVAL_DESCRIPTION => {
                // Only where the client has a party (`GetParty` 0x005D57C0 at 0x006612BA, the JZ at 0x006612C3: `get_party`);
                // with none, nothing. The int is the LocString's string reference (0x004D1C70 at 0x006612CE).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066127F
                let strref = m.pop_int()?; // CALL 0x00A2F3C0 at 0x006612AB
                if get_party(self.world).is_some() {
                    for_script_set_follower_approval_description(self.world, o, strref as u32); // CALL 0x00631290 at 0x006612E7
                }
            }
            // AddNonPartyFollower 0x00661370: handler (DAOLib dev/script_commands)
            ADD_NON_PARTY_FOLLOWER => {
                // AddNonPartyFollower (0x006342E0, called at 0x006613B0 only where the client has a party: `GetParty` 0x005D57C0
                // at 0x006613A0, the JZ at 0x006613A7, `get_party`; with none, the 0 set at 0x00661385 is pushed and nothing
                // changes), Party.md): a creature in neither the list nor
                // the party pool is added, UpdateAILevel run on it (0x00634347), its LOD class +0x240 made 0 (the party's,
                // read where the band pass lists its candidates: a member of the list is class 0) and it is made active
                // if IsActive says it is not (0x0063436E); TRUE. Else FALSE. The party's slot +0x64 is a no-op.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00661387
                // The LOD class +0x240 = 0 (`MOV [ESI+0x240],0` at 0x00634352) is the list's membership: the band pass reads a
                // member of it as class 0 (performer.rs), so there is no field to write.
                let added = get_party(self.world).is_some() && add_non_party_follower(self.world, o); // CALL 0x006342E0 at 0x006613B0
                m.push(Value::Int(added.into())); // CALL 0x00A2D650 at 0x006613BE
            }
            // RemoveNonPartyFollower 0x006613E0: handler (DAOLib dev/script_commands)
            REMOVE_NON_PARTY_FOLLOWER => {
                // RemoveNonPartyFollower (0x00631E00): only an id in the list does anything (0x00631E19): it leaves the list and
                // the creature, where there is one, has UpdateAILevel run on it (0x00631E60: slot 0x154), so its level is
                // chosen without the list's membership. It is not made inactive. Its LOD class +0x240 returning to 1 is the
                // list's membership again (the band pass reads it so); the exe also clears the bool at +0xB70 and the
                // model's unavailable levels (0x00631E79), and releases the party area slot, which move_marker.rs's
                // per-update pass does. All of it only where the client has a party (`GetParty` 0x005D57C0 at 0x0066140B, the
                // JZ at 0x00661412: `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x006613F3
                if get_party(self.world).is_none() {
                    return Ok(());
                }
                // CALL 0x00631E00 at 0x0066141A
                let list = &mut self.world.party_state.non_party;
                if let Some(at) = list.iter().position(|&f| f == o) {
                    list.remove(at);
                    if let Some(c) = self.world.get_mut(o) {
                        c.lod_class = crate::world::LOD_CLASS_LEFT; // 0x00631E80
                        c.unavailable_levels = 0; // SetUnavailableLevels(0), 0x00631E79
                    }
                    update_ai_level(self.world, o); // slot 0x154, 0x00631E60
                }
            }
            ADD_TO_PARTY => {
                // AddToParty (oCreatureToAdd, oPlayer), registered by the exe and commented out of
                // script.ldf; its second object is popped and never used. SetFollowerState(o,
                // ACTIVE) (0x0065E560, DAOLib dev/PARTY.md), only where the client has a party
                // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E5A3 and 0x0065E5AA:
                // `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E56D
                m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E58C
                if get_party(self.world).is_some() {
                    self.set_follower_state(o, ACTIVE); // CALL 0x0063B9A0 at 0x0065E5B2
                }
            }
            REMOVE_FROM_PARTY => {
                // RemoveFromParty (oCreature): SetFollowerState(oCreature, INVALID) (0x0065E5C0 to
                // 0x0063B9A0, 0x0065E5FF checked by lib-agent-2), only where the client has a party
                // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E5F3 and 0x0065E5FA:
                // `get_party`); with none, nothing.
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E5D3
                if get_party(self.world).is_some() {
                    self.set_follower_state(o, 0); // CALL 0x0063B9A0 at 0x0065E602
                }
            }
            // GetFollowerWouldBeLocation 0x00666650: handler (DAOLib dev/script_commands)
            GET_FOLLOWER_WOULD_BE_LOCATION => {
                // #34: GetFollowerWouldBeLocation (0x00632640 to 0x00760810(..., arrival 0), DAOLib
                // dev/PARTY.md): its slot of the walking formation about the controlled creature
                // (follow.rs's `get_follower_would_be_location`), on free ground by the host's walk grid
                // (`Data::free_formation_spot`: the cleanup the exe's `SlotLocation` makes, CALL 0x00632BB0 at 0x006666D5).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066668E
                let leader = controlled(self.world);
                let data = self.data;
                // The free-cell cleanup is `SlotLocation`'s `NearestFree` (CALL 0x0073E7F0 at 0x00760703, in `WouldBeLocation`).
                let ground = |spot: Vec3, toward: Vec3| data?.free_formation_spot(spot, toward); // CALL 0x0073E7F0 at 0x00760703
                // CALL 0x00632640 at 0x00632BCD, which calls `PartyFollow::WouldBeLocation` (CALL 0x00760810 at 0x00632691).
                let spot = crate::game::party::follow::get_follower_would_be_location(self, o, leader, Some(&ground)); // CALL 0x00632BB0 at 0x006666D5, 0x00632640 at 0x00632BCD, 0x00760810 at 0x00632691, 0x0073E370 at 0x0076092B
                // The location is the controlled creature's area and orientation vector (+0x254, +0x130: `MOVAPS` at 0x00666725,
                // 0x0066672C) at the spot; where the exe answered false, the default `CScriptLocation` (0x007ABD00, 0x006666F6).
                let l = match (self.world.get(leader), spot) {
                    (Some(l), Some(spot)) => Location {
                        area: l.area,
                        position: spot,
                        ..Location::default()
                    }
                    .with_vector(l.orientation),
                    _ => Location::empty(), // CALL 0x007ABD00 at 0x006666F6
                };
                let v = self.keep_location(l);
                m.push(v);
            }
            IS_PARTY_AI_ENABLED => {
                // #34: IsPartyAIEnabled (0x0066AC60): the follower's tactics' Enabled, on unless
                // switched off (party_ai); false for a creature with no tactics (not a follower).
                let o = m.pop_object()?;
                m.push(Value::Int(party_ai(self.world, o).into()));
            }

            // The heartbeat: kept on the creature; the host raises its events.
            // InitHeartbeat 0x00666380: handler (DAOLib dev/script_commands)
            INIT_HEARTBEAT => {
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00666395
                let interval = m.pop_float()?; // CALL 0x00A2F410 at 0x006663CC
                // `GetCreatureById` (0x005D58C0 at 0x006663B4): a creature alone; anything else, nothing (the JZ at 0x006663E3).
                if !is_creature(self.world, o) {
                    return Ok(());
                }
                if let Some(o) = self.world.get_mut(o) {
                    // ForScript_InitHeartbeat (0x0069F440): the interval (+0xC98) and the accumulator (+0xC9C) = 0.
                    o.creature.heartbeat = Some(interval);
                    o.creature.timers.heartbeat_s = 0.0;
                }
            }
            // EndHeartbeat 0x00666400: handler (DAOLib dev/script_commands)
            END_HEARTBEAT => {
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00666413
                // `GetCreatureById` (0x005D58C0 at 0x0066642F): a creature alone; anything else, nothing (the JZ at 0x00666436).
                if !is_creature(self.world, o) {
                    return Ok(());
                }
                // ForScript_EndHeartbeat (0x0069F460): the interval (+0xC98) and the sum (+0xC9C) both 0.0; an interval of 0
                // never beats (the update's `> 0` test), which `None` is.
                if let Some(o) = self.world.get_mut(o) {
                    o.creature.heartbeat = None;
                    o.creature.timers.heartbeat_s = 0.0;
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the party functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        GET_MAIN_CONTROLLED | GET_AUTO_LEVEL_FOLLOWERS => 0, // GetMainControlled, GetAutoLevelFollowers
        IS_FOLLOWER_LOCKED | GET_FOLLOW_PARTY_LEADER => 1,   // IsFollowerLocked, GetFollowPartyLeader
        // SetFollowerSubState, SetFollowerLocked, SetFollowPartyLeader, SetControllable
        SET_FOLLOWER_SUB_STATE | SET_FOLLOWER_LOCKED | SET_FOLLOW_PARTY_LEADER | SET_CONTROLLABLE => 2,
        // GetCreatureMoney, SetPrimaryControlled, SetPartyLeader, GetFollowerSubState,
        // GetFollowerApproval, AddNonPartyFollower, RemoveNonPartyFollower,
        // GetFollowerWouldBeLocation, IsPartyAIEnabled, EndHeartbeat
        GET_CREATURE_MONEY
        | SET_PRIMARY_CONTROLLED
        | SET_PARTY_LEADER
        | GET_FOLLOWER_SUB_STATE
        | GET_FOLLOWER_APPROVAL
        | ADD_NON_PARTY_FOLLOWER
        | REMOVE_NON_PARTY_FOLLOWER
        | GET_FOLLOWER_WOULD_BE_LOCATION
        | IS_PARTY_AI_ENABLED
        | END_HEARTBEAT => 1,
        REMOVE_FROM_PARTY => 1, // RemoveFromParty, not in script.ldf (the exe's registration)
        ADD_TO_PARTY => 2,      // AddToParty, not in script.ldf (the exe's registration)
        // SetFollowerState, SetFollowerApprovalEnabled, SetFollowerApprovalDescription,
        // InitHeartbeat
        SET_FOLLOWER_STATE | SET_FOLLOWER_APPROVAL_ENABLED | SET_FOLLOWER_APPROVAL_DESCRIPTION | INIT_HEARTBEAT => 2,
        ADD_CREATURE_MONEY | SET_CREATURE_MONEY | ADJUST_FOLLOWER_APPROVAL => 3, // AddCreatureMoney, SetCreatureMoney, AdjustFollowerApproval
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::scripting::commands::{
        ADD_CREATURE_MONEY, ADD_NON_PARTY_FOLLOWER, ADD_TACTIC_PRESET_ID, ADD_TO_PARTY, ADJUST_FOLLOWER_APPROVAL,
        END_HEARTBEAT, GET_AI_LEVEL, GET_AUTO_LEVEL_FOLLOWERS, GET_CREATURE_MONEY, GET_FOLLOW_PARTY_LEADER,
        GET_FOLLOWER_APPROVAL, GET_FOLLOWER_STATE, GET_FOLLOWER_SUB_STATE, GET_MAIN_CONTROLLED, GET_NUM_TACTICS,
        GET_PARTY_LEADER, GET_PARTY_LIST, GET_PARTY_POOL_LIST, GET_PARTY_SIZE, GET_TACTIC_COMMAND, INIT_HEARTBEAT,
        IS_CONTROLLED, IS_FOLLOWER, IS_FOLLOWER_LOCKED, IS_PARTY_AI_ENABLED, IS_TACTIC_ENABLED, REMOVE_FROM_PARTY,
        REMOVE_NON_PARTY_FOLLOWER, SET_AI_LEVEL, SET_COMBAT_STATE, SET_CONTROLLABLE, SET_CREATURE_MONEY,
        SET_FOLLOW_PARTY_LEADER, SET_FOLLOWER_APPROVAL_DESCRIPTION, SET_FOLLOWER_APPROVAL_ENABLED, SET_FOLLOWER_LOCKED,
        SET_FOLLOWER_STATE, SET_FOLLOWER_SUB_STATE, SET_GROUP_ID, SET_NUM_TACTICS, SET_PARTY_LEADER,
        SET_PRIMARY_CONTROLLED, SET_TACTIC_ENTRY,
    };
    use Value::{Int as I, Object as O};

    /// The hero and two more creatures in an area of their own, both made active members.
    fn hero_and_two(w: &mut World) -> (u32, u32, u32, u32) {
        use crate::math::Vec3;
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
        crate::world::add_to_object_lists(w, hero, area);
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        set_follower_state(w, a, ACTIVE);
        set_follower_state(w, b, ACTIVE);
        (hero, a, b, area)
    }

    /// The hero controlled alone, in an area of its own: the area.
    fn hero_in_an_area(w: &mut World) -> u32 {
        use crate::math::Vec3;
        let area = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
        let hero = w.hero();
        crate::world::add_to_object_lists(w, hero, area);
        w.party_state.selection = vec![hero];
        area
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): with the party's active list empty (`JZ`s at 0x0062FD19 and
    /// 0x0062FD26) there is no area, though the controlled creature stands in one.
    #[test]
    fn get_controlled_area_0x0062fd10_is_none_with_an_empty_party() {
        let mut w = World::default();
        hero_in_an_area(&mut w);
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("follower_state", 0);
        assert!(members(&w).is_empty());
        assert_eq!(controlled(&w), hero);
        assert_eq!(get_controlled_area(&w), None);
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): a controlled id that names no creature (`GetCreatureById`
    /// 0x005D58C0, `JZ` at 0x0062FD4A), gone or an object of another kind, gives no area.
    #[test]
    fn get_controlled_area_0x0062fd10_is_none_without_a_controlled_creature() {
        use crate::math::Vec3;
        let mut w = World::default();
        let area = hero_in_an_area(&mut w);
        let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        for id in [placeable, 99_999, OBJECT_INVALID] {
            w.party_state.selection = vec![id];
            assert!(!members(&w).is_empty());
            assert_eq!(get_controlled_area(&w), None, "controlled {id}");
        }
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): with a party and a controlled creature, the area its area id
    /// names (`CCObject::Area` 0x00695180, the tail jump at 0x0062FD51), the controlled one's and not the hero's.
    #[test]
    fn get_controlled_area_0x0062fd10_is_the_controlled_creatures_area() {
        use crate::math::Vec3;
        let mut w = World::default();
        let (hero, a, _, area) = hero_and_two(&mut w);
        let other = w.add(ObjectType::Area, "y", "y", w.module(), Vec3::ZERO);
        crate::world::add_to_object_lists(&mut w, a, other);
        w.party_state.selection = vec![hero];
        assert_eq!(get_controlled_area(&w), Some(area));
        w.party_state.selection = vec![a, hero];
        assert_eq!(get_controlled_area(&w), Some(other));
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): a controlled creature whose area id names nothing, or an object
    /// that is not an area, is in no area (`CCObject::Area`'s `JZ` at 0x0069518C).
    #[test]
    fn get_controlled_area_0x0062fd10_is_none_for_a_creature_in_no_area() {
        let mut w = World::default();
        hero_in_an_area(&mut w);
        let hero = w.hero();
        let module = w.module();
        for not_an_area in [99_999, module] {
            w.get_mut(hero).unwrap().area = not_an_area;
            assert_eq!(get_controlled_area(&w), None, "area id {not_an_area}");
        }
    }

    /// `CCPlayer::GetControlledCreature` (0x0069D2E0): the object behind the player's controlled id (+0x5C, read at
    /// 0x0069D2E0), the selection's first.
    #[test]
    fn get_controlled_creature_0x0069d2e0_is_the_selections_first() {
        let mut w = World::default();
        let (_, a, b, _) = hero_and_two(&mut w);
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[b, a], true));
        assert_eq!(controlled(&w), b);
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[a, b], true));
        assert_eq!(controlled(&w), a);
    }

    /// `CCPlayer::GetControlledCreature` (0x0069D2E0): with no controlled id, or one no object answers (`GetGameObjectById`
    /// null, `JZ` at 0x0069D2F4), there is none; a caller then does nothing for it: `CCArea::RemoveObject` (0x0068B050)
    /// queues no EXIT (0x0068B0FE).
    #[test]
    fn get_controlled_creature_0x0069d2e0_is_none_without_an_object() {
        let mut w = World::default();
        let (hero, _, _, area) = hero_and_two(&mut w);
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
        w.party_state.selection.push(0x7fff_0000);
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert!(w.get(controlled(&w)).is_none());
        assert!(!crate::scripting::events::queue_exit_of_removed(&mut w, hero, area));
    }

    /// `CClientExoApp::GetControlledCreatureId` (0x005D5CA0): the player's controlled id (+0x5C, read at 0x005D5CAA),
    /// the controlled creature and not the hero where another member is controlled.
    #[test]
    fn get_controlled_creature_id_0x005d5ca0_is_the_controlled_creature() {
        let mut w = World::default();
        let (hero, a, _, _) = hero_and_two(&mut w);
        w.party_state.selection = vec![a, hero];
        assert_eq!(controlled(&w), a);
        w.party_state.selection = vec![hero];
        assert_eq!(controlled(&w), hero);
    }

    /// `CClientExoApp::GetControlledCreatureId` (0x005D5CA0): with none controlled, OBJECT_INVALID (`OR EAX, -1` at
    /// 0x005D5CAE), never the hero in its place, though the hero is in the party.
    #[test]
    fn get_controlled_creature_id_0x005d5ca0_is_invalid_with_none_controlled() {
        let mut w = World::default();
        let (hero, _, _, _) = hero_and_two(&mut w);
        w.party_state.selection.clear();
        assert!(w.get(hero).is_some());
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    /// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): the area named by the controlled creature's +0x254
    /// (`GetControlledCreatureAreaId` 0x005D5CD0), that of the controlled member and not the hero's.
    #[test]
    fn get_controlled_creature_area_0x005d6b30_is_the_controlled_creatures_area() {
        use crate::math::Vec3;
        let mut w = World::default();
        let (hero, a, _, area) = hero_and_two(&mut w);
        w.party_state.selection = vec![hero];
        assert_eq!(get_controlled_creature_area(&w), Some(area));
        let other = w.add(ObjectType::Area, "y", "y", w.module(), Vec3::ZERO);
        w.get_mut(a).unwrap().area = other;
        w.party_state.selection = vec![a, hero];
        assert_eq!(get_controlled_creature_area(&w), Some(other));
    }

    /// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): with none controlled, the id is -1 (`OR ESI, -1` at
    /// 0x005D5CD1) and `GetAreaById` (0x005D5960) finds no object for it: none, though the hero stands in an area.
    #[test]
    fn get_controlled_creature_area_0x005d6b30_is_none_with_none_controlled() {
        let mut w = World::default();
        let (hero, _, _, area) = hero_and_two(&mut w);
        w.party_state.selection.clear();
        assert_eq!(w.get(hero).unwrap().area, area);
        assert_eq!(get_controlled_creature_area(&w), None);
    }

    /// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): `GetAreaById` (0x005D5960) answers 0 where the
    /// creature's area id names no object (0x005D598A) or an object of another type (+0x14 against the area type at
    /// 0x005D598F): none for an invalid id, an id never made and a placeable's.
    #[test]
    fn get_controlled_creature_area_0x005d6b30_is_none_where_the_id_names_no_area() {
        use crate::math::Vec3;
        let mut w = World::default();
        let (hero, _, _, area) = hero_and_two(&mut w);
        w.party_state.selection = vec![hero];
        w.get_mut(hero).unwrap().area = OBJECT_INVALID;
        assert_eq!(get_controlled_creature_area(&w), None);
        let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        w.get_mut(hero).unwrap().area = placeable;
        assert_eq!(get_controlled_creature_area(&w), None);
        let unmade = placeable + 1000;
        assert!(w.get(unmade).is_none());
        w.get_mut(hero).unwrap().area = unmade;
        assert_eq!(get_controlled_creature_area(&w), None);
    }

    /// `CCPlayer::GetControlledCreature` (0x0069D2E0) answers the controlled creature, not the hero: with another member
    /// selected first, `CCArea::RemoveObject` (0x0068B050) queues EXIT for that member's leaving (the id compared at
    /// 0x0068B115) and none for the hero's.
    #[test]
    fn get_controlled_creature_0x0069d2e0_is_the_controlled_member_not_the_hero() {
        let mut w = World::default();
        let (hero, a, _, area) = hero_and_two(&mut w);
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[a], true));
        assert_eq!(controlled(&w), a);
        assert!(!crate::scripting::events::queue_exit_of_removed(&mut w, hero, area));
        assert!(crate::scripting::events::queue_exit_of_removed(&mut w, a, area));
    }

    /// `CCArea::SetCurrent` (0x006880E0) walks the area's list (+0x694): by current x, as every `OnPositionChanged`
    /// (0x00697AE0) re-sorts it with `ResortObjectByX` (0x0067F660), and of equal x the later joiner first, as
    /// `AddToObjectLists` (0x00682450) inserts it by `FindObjectIndexByX` (0x006824AB); the area is not in its own list.
    #[test]
    fn set_current_0x006880e0_walks_the_area_list_in_its_order() {
        use crate::math::Vec3;
        /// Fixture: the x the first two joiners share.
        const SHARED_X: f32 = 5.0;
        /// Fixture: where the third joins, past the others.
        const FAR_X: f32 = 9.0;
        /// Fixture: where the third then moves, before the others and behind the hero (at 0).
        const NEAR_X: f32 = 1.0;
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let first = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(SHARED_X, 0.0, 0.0));
        let second = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(SHARED_X, 3.0, 0.0));
        let moved = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(FAR_X, 0.0, 0.0));
        assert_eq!(objects_of_area(&w, area), [hero, second, first, moved]);
        w.get_mut(moved).unwrap().position = Vec3::new(NEAR_X, 0.0, 0.0);
        assert_eq!(objects_of_area(&w, area), [hero, moved, second, first]);
    }

    /// `SetSceneControlled` (0x00698E59): the flag is a creature's from its appearance (0x006C149C) and a placeable's from its
    /// model's load (0x00752679); no other kind of object is scene-controlled, and a placeable whose model is not loaded is not.
    #[test]
    fn set_scene_controlled_0x00698e50_the_flag_is_a_creature_or_a_loaded_placeable() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let loaded = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let unloaded = w.add(ObjectType::Placeable, "q", "q", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        for o in [c, loaded, unloaded, item, trigger] {
            w.get_mut(o).unwrap().active = true;
        }
        let list = scene_controlled_list(&w, |id| id == loaded);
        assert!(list.contains(&c));
        assert!(list.contains(&loaded));
        assert!(!list.contains(&unloaded));
        assert!(!list.contains(&item));
        assert!(!list.contains(&trigger));
    }

    /// 0x00698E6A and 0x00698E9A: a scene-controlled object that is active is put on the list.
    #[test]
    fn set_scene_controlled_0x00698e50_an_active_object_is_on_the_list() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().active = true;
        assert_eq!(scene_controlled_list(&w, |_| true), [c]);
    }

    /// 0x00698E86 and 0x00698E8E: an object already on the list is not added a second time: each active creature and loaded
    /// placeable is on it once.
    #[test]
    fn set_scene_controlled_0x00698e50_an_object_is_on_the_list_once() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            w.get_mut(o).unwrap().active = true;
        }
        let list = scene_controlled_list(&w, |_| true);
        assert_eq!(list.iter().filter(|&&o| o == c).count(), 1);
        assert_eq!(list.iter().filter(|&&o| o == p).count(), 1);
        assert_eq!(list.len(), 2, "the inactive hero is not on it");
    }

    /// 0x00698EB9: an inactive scene-controlled object is taken off the list, and back on it when it is active again
    /// (`SetActive` 0x00698CD0: the deactivation's removal, the activation's band pass).
    #[test]
    fn set_scene_controlled_0x00698e50_an_inactive_object_is_off_the_list() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(c).unwrap().active = false;
        w.get_mut(p).unwrap().active = false;
        assert!(scene_controlled_list(&w, |_| true).is_empty());
        w.get_mut(c).unwrap().active = true;
        assert_eq!(scene_controlled_list(&w, |_| true), [c]);
        w.get_mut(c).unwrap().active = false;
        assert!(scene_controlled_list(&w, |_| true).is_empty());
    }

    /// 0x00698E5F to 0x00698EB9, from `~CCObject` (the call at 0x0069A488 with 0): a destroyed object is taken off the list,
    /// the others staying on it.
    #[test]
    fn set_scene_controlled_0x00698e50_a_destroyed_object_is_off_the_list() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            w.get_mut(o).unwrap().active = true;
        }
        assert_eq!(scene_controlled_list(&w, |_| true), [c, p]);
        w.destroy(c);
        assert_eq!(scene_controlled_list(&w, |_| true), [p]);
        w.destroy(p);
        assert!(scene_controlled_list(&w, |_| true).is_empty());
    }

    /// The visible byte (+0x1AC) `CCObject::SetVisible` writes (0x0069A985): an object in the scene has it, one loaded out of it
    /// (`Scene::gone`) has not. The floaties' "in the world" test (`CCObject::UpdatePlotMarker` 0x006979A0) reads it.
    #[test]
    fn the_visible_byte_is_the_scenes_shown() {
        assert!(Scene::default().shown());
        assert!(!Scene::gone().shown());
    }

    /// ForScript_SetAILevel (0x0064B480): -1 clears a held level of 0..=4 (0x0064B4A1 -> ClearAILevel 0x0064B240, its
    /// 0x0064B24D `ja` leaving any other); 0..=4 is stored, anything past 4 nothing (0x0064B4AF); a lock holds the level
    /// (0x0064B484).
    #[test]
    fn the_script_setter_clears_stores_and_respects_the_lock() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let level = |w: &World| ai_level(w, c);
        for_script_set_ai_level(&mut w, c, 2);
        assert_eq!(level(&w), 2);
        for_script_set_ai_level(&mut w, c, 7);
        assert_eq!(level(&w), 2, "past 4: nothing");
        for_script_set_ai_level(&mut w, c, -1);
        assert_eq!(level(&w), -1, "-1 clears it");
        w.get_mut(c).unwrap().state.insert(AI_LOCK, 1);
        for_script_set_ai_level(&mut w, c, 3);
        assert_eq!(level(&w), -1, "the lock holds");
    }

    /// `CCObject::SetAILevel` 0x00699FC0 moves no list: `AIMaster::SetAILevel` (0x0064B400, slot 0x150 at 0x0064B467) and
    /// `ClearAILevel` (0x0064B240, slot 0x150 at 0x0064B277) move the lists and store through it, the level held and the
    /// list agreeing after each; the instance read's lone call (0x0069B18B) stores the level and appends to no list.
    #[test]
    fn set_ai_level_0x00699fc0_the_store_itself_moves_no_list() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 1);
        assert_eq!((held_ai_level(&w, c), w.slice.list(1)), (1, &[c][..]));
        for_script_set_ai_level(&mut w, c, 2);
        assert_eq!(held_ai_level(&w, c), 2);
        assert!(w.slice.list(1).is_empty());
        assert_eq!(w.slice.list(2), &[c]);
        for_script_set_ai_level(&mut w, c, -1);
        assert_eq!(held_ai_level(&w, c), -1);
        assert!(w.slice.list(2).is_empty());
        let read = crate::world::area::InstanceReactions {
            ai_level: Some(3),
            ..Default::default()
        };
        w.read_instance_reactions(c, &read);
        assert_eq!(held_ai_level(&w, c), 3);
        assert!(w.slice.list(3).is_empty(), "the store appends to no list");
    }

    /// The stored level (+0x2B0) has three writers: `CCObject`'s constructor (-1, 0x00699B0A), its copy (0x00751A3F) and
    /// `CCObject::SetAILevel` (0x00699FC4), the body of slot +0x150, which `AIMaster::SetAILevel` (0x0064B467),
    /// `ClearAILevel` (0x0064B27B) and `CCObject::ReadFields` (0x0069AAD0, the call at 0x0069B18B) call. The read stores the
    /// instance's AILevel alone and sets the lock (+0x2B4, 0x0069B18D); what follows in the load, `CCCreature::RestoreState`
    /// (0x006A8AC0) and the creature's placing, runs `UpdateAILevel`, whose `ForScript_SetAILevel` (0x0064B480) returns at the
    /// lock, as a script's SetAILevel with a level does: the object holds its level on no list while the lock stands.
    #[test]
    fn read_fields_0x0069aad0_leaves_a_locked_level_on_no_list() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        let read = crate::world::area::InstanceReactions {
            ai_level: Some(3),
            ..Default::default()
        };
        w.read_instance_reactions(c, &read);
        update_ai_level(&mut w, c);
        set_ai_level(&mut w, c, 2);
        assert_eq!(held_ai_level(&w, c), 3);
        assert!((0..5).all(|level| !w.slice.list(level).contains(&c)));
    }

    /// `JNZ` at 0x0064B48B: with the lock set, no level asked changes the one held or its list.
    #[test]
    fn for_script_set_ai_level_0x0064b480_the_lock_holds_every_level() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 2);
        w.get_mut(c).unwrap().state.insert(AI_LOCK, 1);
        for level in [0, 3, 4, -1] {
            for_script_set_ai_level(&mut w, c, level);
            assert_eq!(held_ai_level(&w, c), 2, "{level}");
            assert_eq!(w.slice.list(2), &[c], "{level}");
        }
    }

    /// `JNZ` at 0x0064B497: the level held asked again returns before `AIMaster::SetAILevel`, so the object keeps its
    /// place in its list (SetAILevel itself would put it at the end).
    #[test]
    fn for_script_set_ai_level_0x0064b480_the_level_held_keeps_its_place() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        for_script_set_ai_level(&mut w, a, 2);
        for_script_set_ai_level(&mut w, b, 2);
        assert_eq!(w.slice.list(2), &[a, b]);
        for_script_set_ai_level(&mut w, a, 2);
        assert_eq!(w.slice.list(2), &[a, b]);
        assert_eq!(held_ai_level(&w, a), 2);
    }

    /// The level held is +0x2B0, 0 for a placeable from its making (0x0074EF7A): 0 asked of a new one is the level held,
    /// and its place on list 0 is kept.
    #[test]
    fn for_script_set_ai_level_0x0064b480_a_new_placeable_already_holds_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let q = w.add(ObjectType::Placeable, "q", "", here, Vec3::ZERO);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        let before = w.slice.list(0).to_vec();
        assert!(before.contains(&p) && before.contains(&q));
        for_script_set_ai_level(&mut w, p, 0);
        assert_eq!(w.slice.list(0), before.as_slice());
        assert_eq!(held_ai_level(&w, p), 0);
    }

    /// 0x0064B4A1, ClearAILevel (CALL 0x0064B4A7): -1 takes the object off its list and leaves it at -1.
    #[test]
    fn for_script_set_ai_level_0x0064b480_minus_1_clears_the_level() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        for_script_set_ai_level(&mut w, a, 3);
        for_script_set_ai_level(&mut w, b, 3);
        for_script_set_ai_level(&mut w, a, -1);
        assert_eq!(held_ai_level(&w, a), -1);
        assert_eq!(w.slice.list(3), &[b]);
    }

    /// -1 asked of a new placeable is not the level it holds (0, from its making), so ClearAILevel takes it off list 0.
    #[test]
    fn for_script_set_ai_level_0x0064b480_minus_1_takes_a_new_placeable_off_level_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        assert!(w.slice.list(0).contains(&p));
        for_script_set_ai_level(&mut w, p, -1);
        assert_eq!(held_ai_level(&w, p), -1);
        assert!(!w.slice.list(0).contains(&p));
    }

    /// `JMP 0x0064B400`: a new level of 0..=4 is stored, the object leaving its old list for the end of the new one.
    #[test]
    fn for_script_set_ai_level_0x0064b480_a_new_level_moves_to_the_end_of_its_list() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        // The two alone, in their list's order (the controlled hero holds 4 too).
        let ours = |w: &World, level: usize| {
            w.slice
                .list(level)
                .iter()
                .copied()
                .filter(|o| [a, b].contains(o))
                .collect::<Vec<_>>()
        };
        for_script_set_ai_level(&mut w, a, 1);
        for_script_set_ai_level(&mut w, b, 4);
        for_script_set_ai_level(&mut w, a, 4);
        assert_eq!(held_ai_level(&w, a), 4);
        assert!(ours(&w, 1).is_empty());
        assert_eq!(ours(&w, 4), [b, a]);
        assert_eq!(w.slice.list(4).last(), Some(&a), "at the end of the list");
        for_script_set_ai_level(&mut w, a, 0);
        assert_eq!(ours(&w, 0), [a]);
        assert_eq!(ours(&w, 4), [b]);
    }

    /// `CMP EDX, 4; JA` at 0x0064B4AF is unsigned: past 4, and a negative other than -1, change nothing.
    #[test]
    fn for_script_set_ai_level_0x0064b480_past_4_or_another_negative_changes_nothing() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 3);
        for level in [5, 100, -2, i32::MIN, i32::MAX] {
            for_script_set_ai_level(&mut w, c, level);
            assert_eq!(held_ai_level(&w, c), 3, "{level}");
            assert_eq!(w.slice.list(3), &[c], "{level}");
        }
    }

    /// The lock is not the function's: it leaves it unset. The script command SetAILevel (0x00659E40) sets it after the
    /// call whatever the call did, so a level past 4 pins the one held, and -1 unsets it.
    #[test]
    fn for_script_set_ai_level_0x0064b480_leaves_the_lock_to_the_script_command() {
        let mut w = World::default();
        let hero = w.hero();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 2);
        assert_eq!(w.get(c).unwrap().state.get(AI_LOCK).copied().unwrap_or(0), 0);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(7)]);
        assert_eq!(w.get(c).unwrap().state.get(AI_LOCK), Some(&1));
        assert_eq!(held_ai_level(&w, c), 2);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
        assert_eq!(held_ai_level(&w, c), 2, "pinned");
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]);
        assert_eq!(w.get(c).unwrap().state.get(AI_LOCK), Some(&0));
    }

    /// SETAILEVEL (0x00659E40) with -1: the lock cleared (0x00659E9E) and the creature's UpdateAILevel run (slot 0x154 at
    /// 0x00659EA8), so a pinned creature in the hero's area takes the level 1 the engine chooses.
    #[test]
    fn setailevel_0x00659e40_minus_1_unlocks_and_lets_a_creature_choose() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(4)]);
        assert_eq!(held_ai_level(&w, c), 4);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]);
        assert_eq!(w.get(c).unwrap().state.get(AI_LOCK), Some(&0));
        assert_eq!(held_ai_level(&w, c), 1);
    }

    /// -1 on a placeable runs its own UpdateAILevel (`CCPlaceable::UpdateAILevel` 0x0074D840, slot 0x154): pinned at 3, it
    /// takes the 1 a placeable in the controlled creature's area is given.
    #[test]
    fn setailevel_0x00659e40_minus_1_lets_a_placeable_choose() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let plate = w.add(ObjectType::Placeable, "plate", "", here, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 1);
        call(&mut w, hero, SET_AI_LEVEL, &[O(plate), I(3)]);
        assert_eq!(held_ai_level(&w, plate), 3);
        call(&mut w, hero, SET_AI_LEVEL, &[O(plate), I(-1)]);
        assert_eq!(w.get(plate).unwrap().state.get(AI_LOCK), Some(&0));
        assert_eq!(held_ai_level(&w, plate), 1);
    }

    /// -1 on an object whose slot 0x154 is `Stub::NoOp` (0x005BDCF0), an item: the lock is cleared and the level stays.
    #[test]
    fn setailevel_0x00659e40_minus_1_on_another_class_only_unlocks() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let item = w.add(ObjectType::Item, "i", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_AI_LEVEL, &[O(item), I(2)]);
        assert_eq!(held_ai_level(&w, item), 2);
        assert_eq!(w.get(item).unwrap().state.get(AI_LOCK), Some(&1));
        call(&mut w, hero, SET_AI_LEVEL, &[O(item), I(-1)]);
        assert_eq!(w.get(item).unwrap().state.get(AI_LOCK), Some(&0));
        assert_eq!(held_ai_level(&w, item), 2);
    }

    /// Another value goes through ForScript_SetAILevel (CALL at 0x00659EC0): 0..=4 stored on an unlocked object.
    #[test]
    fn setailevel_0x00659e40_a_level_is_stored() {
        let mut w = World::default();
        let hero = w.hero();
        for level in 0..=4 {
            let c = unlevelled(&mut w, 1)[0];
            call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(level)]);
            assert_eq!(held_ai_level(&w, c), level);
            assert_eq!(w.slice.list(level as usize).last(), Some(&c));
        }
    }

    /// 0x00659EC5: the lock is set after any value but -1, whatever was stored: past 4 stores nothing yet locks.
    #[test]
    fn setailevel_0x00659e40_any_other_value_locks() {
        let mut w = World::default();
        let hero = w.hero();
        for level in [2, 5, 100, -2] {
            let c = unlevelled(&mut w, 1)[0];
            call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(level)]);
            assert_eq!(w.get(c).unwrap().state.get(AI_LOCK), Some(&1), "{level}");
        }
        let c = unlevelled(&mut w, 1)[0];
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(9)]);
        assert_eq!(held_ai_level(&w, c), -1, "nothing stored");
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(2)]);
        assert_eq!(held_ai_level(&w, c), -1, "the lock holds");
    }

    /// The first pin holds against a second and the engine's update (ForScript_SetAILevel's lock test, 0x0064B48B) until -1.
    #[test]
    fn setailevel_0x00659e40_the_first_pin_holds_until_minus_1() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(0)]);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
        update_ai_level(&mut w, c);
        assert_eq!(held_ai_level(&w, c), 0);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
        assert_eq!(held_ai_level(&w, c), 3);
    }

    /// `GetObjectById` (CALL 0x005D5BE0 at 0x00659E80) finds no area, module or party, and nothing for an unknown id
    /// (JZ 0x00659E89): no level and no lock is given.
    #[test]
    fn setailevel_0x00659e40_an_id_get_object_by_id_misses_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let module = w.module();
        let party = w.party();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        assert!(w.get(area).is_some());
        for o in [area, module, party] {
            if w.get(o).is_none() {
                continue; // a world that holds no such object has nothing to change
            }
            let before = held_ai_level(&w, o);
            for level in [2, -1] {
                call(&mut w, hero, SET_AI_LEVEL, &[O(o), I(level)]);
                assert_eq!(held_ai_level(&w, o), before, "{o} {level}");
                assert_eq!(w.get(o).unwrap().state.get(AI_LOCK), None, "{o} {level}");
            }
        }
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(9999), I(2)]).is_empty());
        assert!(w.get(9999).is_none());
    }

    /// The command pushes nothing (0x00659ECF returns with the stack as popped), found object or not, -1 or not.
    #[test]
    fn setailevel_0x00659e40_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let c = unlevelled(&mut w, 1)[0];
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(2)]).is_empty());
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]).is_empty());
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(OBJECT_INVALID), I(2)]).is_empty());
    }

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
            w.get_mut(o).unwrap().state.insert(crate::world::CHAR_TYPE, t);
        }
        o
    }

    /// Whether `a` stands before `b` in the active party.
    fn before(w: &World, a: u32, b: u32) -> bool {
        let order = members(w);
        let at = |o: u32| order.iter().position(|&m| m == o).unwrap();
        at(a) < at(b)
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
        assert_eq!(crate::world::NO_CHAR_TYPE, 0);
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
    /// creature; one joining a list that has a member changes neither. The list is empty here by the hero's state, UNAVAILABLE
    /// as a script left it.
    #[test]
    fn add_0x00637560_the_first_into_an_empty_list_leads_and_is_selected() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("follower_state", UNAVAILABLE);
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
        assert_eq!(w.get(f).unwrap().lod_class, crate::world::LOD_CLASS_CONSTRUCTED);
        w.band_pass_due = false;
        set_follower_state(&mut w, f, ACTIVE);
        assert_eq!(w.get(f).unwrap().lod_class, crate::world::LOD_CLASS_PARTY);
        assert!(w.band_pass_due);
    }

    /// 0x00637560 (`0063776a CALL EDX / TEST AL,AL / JNZ 0x0063777e`, slot 0x140 with 1 at 0x0063777C; slot 0x154 at
    /// 0x00637755): a joiner that was inactive is activated, and its AI level is chosen again, a party member's.
    #[test]
    fn add_0x00637560_activates_the_joiner_and_chooses_its_ai_level() {
        let mut w = World::default();
        let hero = w.hero();
        let f = joiner(&mut w, None);
        crate::world::set_object_active(&mut w, f, false);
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
        w.get_mut(f).unwrap().abilities.add_ability(SURVIVAL_RANK_2);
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
        restore_follower_state(&mut loaded, b, ACTIVE);
        restore_follower_state(&mut loaded, a, ACTIVE);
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
    /// here the hero holds no pool state (INVALID, as before 0x0063A020 adds it) and no follower has one.
    #[test]
    fn get_party_pool_count_0x0062f9b0_an_empty_pool_counts_zero() {
        let mut w = World::default();
        let hero = w.hero();
        let _stranger = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).expect("the hero").state.insert("follower_state", 0);
        assert_eq!(pool(&w).len(), 0);
    }

    /// A world whose active party is the hero and one follower `f`, made ACTIVE by `SetFollowerState` (0x0063B9A0).
    /// A creature of the default world given a follower state.
    fn tagged_follower(w: &mut World, tag: &str, state: i32) -> u32 {
        let f = w.add(ObjectType::Creature, tag, "", w.module(), Vec3::ZERO);
        set_follower_state(w, f, state);
        f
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

    /// 0x006344D5 and 0x006345B7: an id that names no object (`GetObjectById` null) is passed over and takes no place.
    #[test]
    fn write_to_save_0x006343a0_an_id_with_no_object_is_passed_over() {
        let mut w = World::default();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        w.party_state.joined.insert(1, 9999);
        w.party_state.pooled.insert(0, 9998);
        assert_eq!(write_to_save(&w).pool, [a, b]);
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
        let order = members_in_order(&w);
        let talk = w.party_state.talk_female;
        for o in [thing, OBJECT_INVALID, 9999] {
            for_script_set_party_leader(&mut w, o);
            assert_eq!(leader(&w), hero, "{o}");
            assert_eq!(members_in_order(&w), order, "{o}");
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
        assert_eq!(members_in_order(&w), [b, hero, a, c]);
        for_script_set_party_leader(&mut w, c);
        assert_eq!(members_in_order(&w), [c, b, hero, a]);
    }

    /// `JZ` at 0x00636216: the leader already first leaves the order.
    #[test]
    fn for_script_set_party_leader_0x00636180_a_first_member_keeps_the_order() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        for_script_set_party_leader(&mut w, hero);
        assert_eq!(members_in_order(&w), [hero, a]);
        for_script_set_party_leader(&mut w, a);
        for_script_set_party_leader(&mut w, a);
        assert_eq!(members_in_order(&w), [a, hero]);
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
            assert_eq!(members_in_order(&w), [hero, a], "{o}");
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
        assert_eq!(members_in_order(&w), [b, hero, a]);
        let c = tagged_follower(&mut w, "c", ACTIVE);
        assert_eq!(members_in_order(&w), [b, hero, a, c]);
        set_follower_state(&mut w, b, AVAILABLE);
        assert_eq!(members_in_order(&w), [hero, a, c]);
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
        assert_eq!(members_in_order(&w), [a, hero]);
        assert_eq!(w.party_state.talk_female, Some(true));
    }

    /// Runs SetPartyLeader on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_party_leader_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::functions::Functions::new(w),
            &mut m,
            SET_PARTY_LEADER,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x00661333: one object is popped and nothing pushed; the cell beneath stays.
    #[test]
    fn set_party_leader_0x00661320_pops_one_object_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let (r, stack) = set_party_leader_on(&mut w, &[I(7), O(a)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7)]);
        assert_eq!(leader(&w), a);
        assert_eq!(members_in_order(&w), [a, hero]);
    }

    /// 0x0066133C: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; the leader stays.
    #[test]
    fn set_party_leader_0x00661320_a_failed_pop_is_an_error_and_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let (r, _) = set_party_leader_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_party_leader_on(&mut w, &[I(a as i32)]);
        assert!(r.is_err());
        assert_eq!(leader(&w), hero);
        assert_eq!(members_in_order(&w), [hero, a]);
        assert_eq!(w.party_state.talk_female, None);
    }

    /// 0x0066134B-0x00661352: with no party ForScript_SetPartyLeader is not called: leader, order and talk gender stay.
    #[test]
    fn set_party_leader_0x00661320_does_nothing_with_no_party() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        w.get_mut(a).unwrap().state.insert("gender", GENDER_FEMALE);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = set_party_leader_on(&mut w, &[O(a)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(leader(&w), hero);
        assert_eq!(members_in_order(&w), [hero, a]);
        assert_eq!(w.party_state.talk_female, None);
    }

    /// 0x0066135A to 0x00636180: a creature outside the active party is made the leader too; the active list is not
    /// changed for it (VectorContains finds it not).
    #[test]
    fn set_party_leader_0x00661320_makes_a_creature_outside_the_party_leader() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(outside)]);
        assert_eq!(leader(&w), outside);
        assert_eq!(members_in_order(&w), [hero, a]);
    }

    /// The talk gender follows each new leader: female for GENDER_FEMALE, else male.
    #[test]
    fn set_party_leader_0x00661320_sets_the_talk_gender_from_the_leader() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        w.get_mut(a).unwrap().state.insert("gender", GENDER_FEMALE);
        w.get_mut(b).unwrap().state.insert("gender", 1);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(a)]);
        assert_eq!(w.party_state.talk_female, Some(true));
        call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// JZ at 0x00636199 through the command: a placeable, OBJECT_INVALID or an id of nothing changes no leader, order or
    /// talk gender, and the command answers 0.
    #[test]
    fn set_party_leader_0x00661320_ignores_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID, 9999] {
            let (r, _) = set_party_leader_on(&mut w, &[O(o)]);
            assert_eq!(r, Ok(()), "{o}");
            assert_eq!(leader(&w), hero, "{o}");
            assert_eq!(members_in_order(&w), [hero, a], "{o}");
            assert_eq!(w.party_state.talk_female, None, "{o}");
        }
    }

    /// Runs GetAutoLevelFollowers on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn auto_level_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::functions::Functions::new(w),
            &mut m,
            GET_AUTO_LEVEL_FOLLOWERS,
            0,
        );
        (r, m.stack().to_vec())
    }

    /// 0x00666322: nothing is popped; one int is pushed over what the stack holds.
    #[test]
    fn get_auto_level_followers_0x00666300_pops_nothing_and_pushes_one_int() {
        let mut w = World::default();
        let (r, stack) = auto_level_on(&mut w, &[I(7), I(8)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7), I(8), I(0)]);
    }

    /// 0x00666313, 0x0066631E: the party's AutoLevelDefault byte (+0x84), zero-extended: 1 set, 0 clear.
    #[test]
    fn get_auto_level_followers_0x00666300_pushes_the_auto_level_default() {
        let mut w = World::default();
        w.party_state.auto_level_default = false;
        assert_eq!(auto_level_on(&mut w, &[]).1, [I(0)]);
        w.party_state.auto_level_default = true;
        assert_eq!(auto_level_on(&mut w, &[]).1, [I(1)]);
    }

    /// Each call reads the byte then: a change between calls is answered by the next, and a call changes nothing.
    #[test]
    fn get_auto_level_followers_0x00666300_follows_each_change() {
        let mut w = World::default();
        let hero = w.hero();
        for on in [true, false, true] {
            w.party_state.auto_level_default = on;
            assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(on.into())]);
            assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(on.into())]);
            assert_eq!(w.party_state.auto_level_default, on);
        }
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
        assert_eq!(members_in_order(&w), [a, hero]);
        assert_eq!(w.party_state.talk_female, Some(true));
        assert_eq!(controlled(&w), hero);
        restore_selected(&mut w, OBJECT_INVALID, hero);
        assert_eq!(leader(&w), hero);
        assert_eq!(members_in_order(&w), [hero, a]);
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
            assert_eq!(members_in_order(&w), [a, hero], "{o}");
            assert_eq!(w.party_state.talk_female, talk, "{o}");
        }
    }

    /// 0x0063463A: the saved selection (0x3F8E) is the controlled creature, whoever the hero and the leader are.
    #[test]
    fn write_to_save_0x006343a0_the_selection_is_the_controlled_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        w.party_state.selection = vec![a];
        let written = write_to_save(&w);
        assert_eq!(written.selected, a);
        assert_eq!(written.leader, hero);
    }

    /// 0x005D5CAE: with no creature controlled the saved selection is -1, not the hero.
    #[test]
    fn write_to_save_0x006343a0_no_controlled_creature_saves_the_invalid_id() {
        let mut w = World::default();
        w.party_state.selection.clear();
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
        for (f, seq, approval, desc) in [(b, 0, -12, 371), (a, 1, 55, 372)] {
            let state = &mut w.get_mut(f).unwrap().state;
            state.insert("approval_enabled", 1);
            state.insert("approval_seq", seq);
            state.insert("approval", approval);
            state.insert("approval_description", desc);
        }
        assert_eq!(
            write_to_save(&w).approval,
            [(b as i32, -12, Some(371)), (a as i32, 55, Some(372))]
        );
    }

    /// The loop at 0x00634A86: the stored items in the map's key order, each with its item, owner, slot and weapon set.
    #[test]
    fn write_to_save_0x006343a0_stored_items_are_written_in_item_order() {
        let mut w = World::default();
        let hero = w.hero();
        for (item, slot, weapon_set) in [(30, 3, 0), (10, 1, 1), (20, 2, 0)] {
            let stored = selection::StoredItem {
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

    fn hero_and_follower() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, ACTIVE);
        (w, hero, f)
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

    /// GetFollowerState (0x0065E670) with a party pushes the state 0x00632810 answers (CALL at 0x0065E6B6, pushed at
    /// 0x0065E6C4): a follower's state as stored, whichever it is.
    #[test]
    fn get_follower_state_0x0065e670_pushes_a_followers_stored_state() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(ACTIVE)]);
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            set_follower_state(&mut w, f, state);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(state)]);
        }
    }

    /// 0x0065E670 with a party: the hero never given a state pushes ACTIVE (its making's entry); a state a script
    /// sets on the hero is what is pushed after.
    #[test]
    fn get_follower_state_0x0065e670_pushes_the_heros_active_then_what_is_set() {
        let (mut w, hero, _) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(ACTIVE)]);
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(UNAVAILABLE)]);
    }

    /// 0x0065E670 with a party: OBJECT_INVALID, an id that is no object, a creature never given a state and a
    /// follower whose entry INVALID erased each push 0 (FOLLOWER_STATE_INVALID).
    #[test]
    fn get_follower_state_0x0065e670_pushes_0_for_an_id_with_no_entry() {
        let (mut w, hero, f) = hero_and_follower();
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, 0);
        for o in [OBJECT_INVALID, 9999, stranger, f] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0065E670 with no party (`g_clientExoApp`+0xD0's +0x58 null, the JZ at 0x0065E6AF): 0x00632810 is not asked and
    /// the 0 in ESI (0x0065E685) is pushed, for the hero and a follower with a stored state alike.
    #[test]
    fn get_follower_state_0x0065e670_pushes_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        for o in [hero, f, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0065E670 pops one object (0x0065E687) and pushes one int (0x0065E6C4): a value beneath its argument is left
    /// where it was, under the answer, with a party and without.
    #[test]
    fn get_follower_state_0x0065e670_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_FOLLOWER_STATE,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(AVAILABLE)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// IsFollower (0x00660CF0) with a party pushes IsInParty's answer (0x00631830 at 0x00660D2E): 1 for a follower
    /// set ACTIVE or LOCKED_ACTIVE.
    #[test]
    fn is_follower_0x00660cf0_pushes_1_for_an_active_member() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
        set_follower_state(&mut w, f, LOCKED_ACTIVE);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
    }

    /// 0x00660CF0: the hero, never given a state, is ACTIVE from its making and so in the party.
    #[test]
    fn is_follower_0x00660cf0_pushes_1_for_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(hero)]), [I(1)]);
    }

    /// 0x00660CF0: a creature outside the active party (never given a state, INVALID, AVAILABLE, UNAVAILABLE,
    /// SUSPENDED) pushes 0.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_a_creature_not_in_the_party() {
        let (mut w, hero, f) = hero_and_follower();
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(stranger)]), [I(0)]);
        for state in [0, AVAILABLE, UNAVAILABLE, SUSPENDED] {
            set_follower_state(&mut w, f, state);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)], "{state}");
        }
    }

    /// 0x00660CF0: a non-party follower (party +0x260) set ACTIVE is not on the active list IsInParty searches
    /// (+0x234), so 0 is pushed.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_a_non_party_follower() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "npf", "", w.module(), Vec3::ZERO);
        assert!(add_non_party_follower(&mut w, f));
        set_follower_state(&mut w, f, ACTIVE);
        assert!(is_non_party_follower(&w, f));
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)]);
    }

    /// 0x00660CF0 with no client party (`g_clientExoApp`+0xD0's +0x58 null, the JZs at 0x00660D20 and 0x00660D27):
    /// IsInParty is not asked and the 0 in ESI (0x00660CFD) is pushed, for the hero and an active follower alike.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        for o in [hero, f] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(o)]), [I(0)]);
        }
    }

    /// 0x00660CF0: OBJECT_INVALID and an id that is no object push 0.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_no_object() {
        let (mut w, hero, _) = hero_and_follower();
        for o in [OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(o)]), [I(0)]);
        }
    }

    /// 0x00660CF0 pops one object (0x00660CFF) and pushes one int (0x00660D3C): the cell beneath is left under the
    /// answer, with a party and without.
    #[test]
    fn is_follower_0x00660cf0_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: IS_FOLLOWER,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let (mut w, hero, f) = hero_and_follower();
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(1)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// SetFollowerSubState (0x00632880) on a pool member: its entry's sub-state (+4) is the value, which GetFollowerSubState
    /// (0x006328E0) answers (`MOV [EAX+4],ECX` at 0x006328D5).
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_writes_a_pool_members_entry() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(3)]);
        // The hero is in the pool, so it has an entry too.
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(hero), I(2)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(2)]);
    }

    /// GetFollowerSubState (0x006328E0) on a pool member, the hero among them: its entry's sub-state, the last set
    /// (`MOV EAX,[EAX+4]` at 0x00632933).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_answers_the_entrys_sub_state() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(6)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(-2)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(-2)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(hero), I(8)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(8)]);
    }

    /// A pool member never given a sub-state answers 0: its entry is made with 0 (AddToPool 0x0063A020).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_a_new_entry_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(0)]);
    }

    /// A creature never in the pool has no entry: 0 (the miss at 0x00632925, `MOV EAX,EBP` at 0x0063293F).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_no_entry_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        // Even a value on the creature itself is not an entry's.
        w.get_mut(f).unwrap().state.insert("follower_substate", 5);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// A creature that left the pool (SetFollowerState INVALID: RemoveFromPartyPool 0x0063B8B0 erases its entry) answers 0,
    /// whatever its sub-state was.
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_after_leaving_the_pool_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(4)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// An object that is not a creature, the invalid id and an id naming nothing: no entry, 0 (0x00632925).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_a_non_creature_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// The script command pushes the one int (StackPushInteger 0x00A2D650 at 0x0065EA34), entry or none.
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_pushes_one_int() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]).len(), 1);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(9999)]).len(), 1);
    }

    /// GetFollowerSubState's handler (0x0065E9E0) with no client party (the JZs at 0x0065EA18 and 0x0065EA1F skip
    /// 0x006328E0): the 0 set up front (`XOR ESI,ESI` at 0x0065E9F5) is pushed, though the pool member's sub-state was set.
    #[test]
    fn get_follower_sub_state_0x0065e9e0_answers_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(3)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// 0x0065E9E0 only reads: asked twice it answers the same, and the entry, the follower state and the pool stay.
    #[test]
    fn get_follower_sub_state_0x0065e9e0_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(-7)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(-7)]);
        }
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// SetFollowerSubState's handler (0x0065EA50) with no client party (the JZs at 0x0065EAA3 and 0x0065EAAA skip
    /// 0x00632880): nothing is written, the pool member's entry keeps its sub-state.
    #[test]
    fn set_follower_sub_state_0x0065ea50_writes_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(9)]);
        assert_eq!(w.get(f).unwrap().state.get("follower_substate").copied(), Some(3));
    }

    /// 0x0065EA50 with a client party hands the object popped first (0x0065EA6E) and the int popped second (0x0065EA8C)
    /// to 0x00632880 (the CALL at 0x0065EAB5): the pool member's sub-state is the int as given, negative or large, the
    /// last one set.
    #[test]
    fn set_follower_sub_state_0x0065ea50_sets_the_int_as_given_with_a_party() {
        let (mut w, hero, f) = hero_and_follower();
        assert!(get_party(&w).is_some());
        for v in [7, -4, i32::MAX, 0] {
            call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(v)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(v)]);
        }
        // Only the creature named is written: the hero's entry keeps its 0.
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(0)]);
    }

    /// 0x0065EA50 on a creature outside the pool: 0x00632880 finds no entry and makes none (0x006328C3), so nothing is
    /// kept for it and it is not brought into the pool.
    #[test]
    fn set_follower_sub_state_0x0065ea50_gives_a_creature_outside_the_pool_no_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(6)]).is_empty());
        assert_eq!(w.get(f).unwrap().state.get("follower_substate"), None);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// 0x0065EA50 pushes nothing (`XOR EAX,EAX` at 0x0065EABA), with a party and without one, and leaves the follower
    /// state and the pool as they were.
    #[test]
    fn set_follower_sub_state_0x0065ea50_pushes_no_value_and_keeps_the_state() {
        let (mut w, hero, f) = hero_and_follower();
        let before = (pool(&w), members(&w), follower_state(&w, f));
        assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(4)]).is_empty());
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        let party = w.party();
        w.destroy(party);
        assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]).is_empty());
    }

    /// SetFollowerLocked (0x00632950) on a pool member, the hero among them: the entry's locked byte (+8) is the flag, set
    /// and cleared, which IsFollowerLocked (0x006329B0) answers (`MOV [EAX+8],CL` at 0x006329A5).
    #[test]
    fn for_script_set_follower_locked_0x00632950_writes_a_pool_members_entry() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(o), I(1)]);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(1)]);
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(o), I(0)]);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(0)]);
        }
    }

    /// The script command's int is a bool (`SETNZ` at 0x0065EBA4): any non-zero locks, as 1; 0 unlocks.
    #[test]
    fn for_script_set_follower_locked_0x00632950_the_commands_int_is_a_bool() {
        let (mut w, hero, f) = hero_and_follower();
        for v in [1, -1, 256, i32::MAX, i32::MIN] {
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(0)]);
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(v)]);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)], "{v}");
        }
    }

    /// A creature with no entry (outside the pool) gets nothing (`JZ` at 0x00632993): no flag is kept for it, so it still
    /// answers 0 once it joins the pool and its entry is made.
    #[test]
    fn for_script_set_follower_locked_0x00632950_writes_nothing_without_an_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        for_script_set_follower_locked(&mut w, f, true);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        assert!(!w.get(f).unwrap().state.contains_key("follower_locked"));
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
    }

    /// Only +8 is written (0x006329A5): the entry's sub-state and follow-the-leader flag, the follower state and the pool
    /// stay as they were.
    #[test]
    fn for_script_set_follower_locked_0x00632950_leaves_sub_state_and_follow() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(7)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(7)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
    }

    /// A creature load (`CCCreature::LoadFromStruct` 0x006BE980) calls it (0x006BEC55) with the saved byte as a bool
    /// (0x006BEC47) after the saved follower state is restored (0x006BEAA1): kept for a creature put in the pool, none for one
    /// left outside.
    #[test]
    fn for_script_set_follower_locked_0x00632950_a_load_keeps_it_only_in_the_pool() {
        let mut w = World::default();
        let pooled = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, pooled, AVAILABLE);
        for_script_set_follower_locked(&mut w, pooled, true);
        for_script_set_follower_locked(&mut w, outside, true);
        assert_eq!(w.get(pooled).unwrap().state.get("follower_locked"), Some(&1));
        assert_eq!(w.get(outside).unwrap().state.get("follower_locked"), None);
    }

    /// IsFollowerLocked (0x006329B0) on a pool member, the hero among them: its entry's locked byte (+8), the last written
    /// (`MOV AL,[EAX+8]` at 0x00632A01).
    #[test]
    fn for_script_is_follower_locked_0x006329b0_answers_the_entrys_locked_byte() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            for_script_set_follower_locked(&mut w, o, true);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(1)]);
            for_script_set_follower_locked(&mut w, o, false);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(0)]);
        }
    }

    /// A pool member never locked answers 0: its entry is made with the locked byte 0 (AddToPool 0x0063A020).
    #[test]
    fn for_script_is_follower_locked_0x006329b0_a_new_entry_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(hero)]), [I(0)]);
    }

    /// A creature with no entry answers 0 (the miss at 0x006329ED, `MOV AL,BL` at 0x00632A0D): one never in the pool, even
    /// with a value on the creature itself, and one that was locked and then left the pool (its entry erased).
    #[test]
    fn for_script_is_follower_locked_0x006329b0_no_entry_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        w.get_mut(outside).unwrap().state.insert("follower_locked", 1);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(outside)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        // Rejoining makes a fresh entry, unlocked.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
    }

    /// An object that is not a creature, the invalid id and an id naming nothing: no entry, 0, one int pushed.
    #[test]
    fn for_script_is_follower_locked_0x006329b0_a_non_creature_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(0)]);
        }
    }

    /// Asking reads only: the locked byte, sub-state (+4) and follow flag (+9) stay, and no entry is made for a creature
    /// outside the pool.
    #[test]
    fn for_script_is_follower_locked_0x006329b0_is_a_pure_read() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        }
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(5)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(outside)]);
        assert!(!w.get(outside).unwrap().state.contains_key("follower_locked"));
        assert!(!in_pool(&w, outside));
    }

    /// IsFollowerLocked's handler (0x0065EAD0) with no client party (the JZs at 0x0065EB08 and 0x0065EB0F skip
    /// 0x006329B0): the 0 set up front (`XOR ESI,ESI` at 0x0065EAE5) is pushed, though the pool member is locked.
    #[test]
    fn is_follower_locked_0x0065ead0_answers_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(hero)]), [I(0)]);
    }

    /// 0x0065EAD0 pops one object (StackPopObject at 0x0065EAE7); with none on top, or a cell that is no object, the
    /// command fails the script (-0x27F, `MOV EAX,0xFFFFFD81` at 0x0065EAF0) and pushes nothing.
    #[test]
    fn is_follower_locked_0x0065ead0_fails_the_script_without_an_object() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        for cells in [vec![], vec![I(f as i32)], vec![Value::Float(1.0)]] {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: IS_FOLLOWER_LOCKED,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err(), "{cells:?}");
        }
        // The lock is still there, untouched by the failed calls.
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
    }

    /// 0x0065EAD0 pops its object alone and pushes the one int over the cell beneath it (StackPushInteger at 0x0065EB25).
    #[test]
    fn is_follower_locked_0x0065ead0_pops_the_object_alone() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        let ops = vec![
            crate::scripting::machine::Op::Const(I(5)),
            crate::scripting::machine::Op::Const(O(f)),
            crate::scripting::machine::Op::Action {
                command: IS_FOLLOWER_LOCKED,
                args: 1,
            },
            crate::scripting::machine::Op::Retn,
        ];
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(5), I(1)]);
    }

    /// SetFollowerLocked's handler (0x0065EB40) over the cells given (the first is the top): its result and the stack left.
    fn set_follower_locked(
        w: &mut World,
        hero: u32,
        cells: &[Value],
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .rev()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: SET_FOLLOWER_LOCKED,
            args: 2,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let result = machine.run(&script, &mut Functions::new(w));
        (result, machine.stack().to_vec())
    }

    /// 0x0065EB40 pops the object (0x0065EB5E), then the int (0x0065EB7C); either failing fails the script (-0x27F at
    /// 0x0065EB67) and nothing is written: no object on top, an int where the object goes, or no int beneath it.
    #[test]
    fn set_follower_locked_0x0065eb40_fails_the_script_without_its_arguments() {
        let (mut w, hero, f) = hero_and_follower();
        for cells in [
            vec![],
            vec![I(f as i32), I(1)],
            vec![O(f)],
            vec![O(f), Value::Float(1.0)],
            vec![I(1), O(f)],
        ] {
            assert!(set_follower_locked(&mut w, hero, &cells).0.is_err(), "{cells:?}");
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)], "{cells:?}");
        }
    }

    /// 0x0065EB40 with no client party (the JZs at 0x0065EB93 and 0x0065EB9A skip 0x00632950): nothing is written, the
    /// pool member keeps its locked byte, set or clear.
    #[test]
    fn set_follower_locked_0x0065eb40_writes_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(0)]);
        assert_eq!(w.get(f).unwrap().state.get("follower_locked").copied(), Some(1));
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(hero), I(1)]);
        assert_ne!(w.get(hero).unwrap().state.get("follower_locked").copied(), Some(1));
    }

    /// 0x0065EB40 answers 0 (`XOR EAX,EAX` at 0x0065EBAE) and pushes nothing, with a party and without one: its two
    /// arguments are popped and the cell beneath them stays.
    #[test]
    fn set_follower_locked_0x0065eb40_pops_its_two_arguments_and_pushes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        let (result, stack) = set_follower_locked(&mut w, hero, &[O(f), I(1), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = set_follower_locked(&mut w, hero, &[O(f), I(0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// GetFollowPartyLeader (0x00632A80) on a pool member, the hero among them: its entry's follow byte (+9), the last
    /// written (`MOV AL,[EAX+9]` at 0x00632AD4), through the function and the script command alike.
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_answers_the_entrys_follow_byte() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            for_script_set_follow_party_leader(&mut w, o, false);
            assert!(!for_script_get_follow_party_leader(&w, o));
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)]);
            for_script_set_follow_party_leader(&mut w, o, true);
            assert!(for_script_get_follow_party_leader(&w, o));
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
        }
    }

    /// A pool member never given the flag answers 1: its entry is made with the byte 1 (0x0063A0D5).
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_a_new_entry_answers_1() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            assert!(for_script_get_follow_party_leader(&w, o));
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
        }
    }

    /// No entry, TRUE (`MOV BL,1` at 0x00632A92, the miss at 0x00632AC6): a creature never in the pool though a 0 is stored on
    /// it, one that cleared its flag and left the pool, a placeable, the invalid id and one naming nothing.
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_no_entry_answers_1() {
        let (mut w, hero, f) = hero_and_follower();
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        w.get_mut(outside).unwrap().state.insert("follow_party_leader", 0);
        for_script_set_follow_party_leader(&mut w, f, false);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        w.get_mut(thing).unwrap().state.insert("follow_party_leader", 0);
        for o in [outside, f, thing, OBJECT_INVALID, 9999] {
            assert!(for_script_get_follow_party_leader(&w, o), "{o}");
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)], "{o}");
        }
    }

    /// Asking reads only: the follow byte, sub-state (+4) and locked byte (+8) stay, and no entry is made for a creature
    /// outside the pool.
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_is_a_pure_read() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        }
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(5)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]);
        assert!(!w.get(outside).unwrap().state.contains_key("follow_party_leader"));
        assert!(!in_pool(&w, outside));
    }

    /// GetFollowPartyLeader's handler (0x0065EBC0) with no client party (the JZs at 0x0065EBF8 and 0x0065EBFF skip
    /// 0x00632A80): the 0 set up front (`XOR ESI,ESI` at 0x0065EBD5) is pushed, not the backend's TRUE, for a following pool
    /// member and for a creature with no entry alike. The backend itself still answers as before (the follow's update reads
    /// it with no such check).
    #[test]
    fn get_follow_party_leader_0x0065ebc0_answers_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for o in [f, hero, outside, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)], "{o}");
        }
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        assert!(for_script_get_follow_party_leader(&w, outside));
    }

    /// 0x0065EBC0 pops one object (StackPopObject at 0x0065EBD7); with none on top, or a cell that is no object, the command
    /// fails the script (-0x27F, `MOV EAX,0xFFFFFD81` at 0x0065EBE0) and pushes nothing.
    #[test]
    fn get_follow_party_leader_0x0065ebc0_fails_the_script_without_an_object() {
        let (mut w, hero, f) = hero_and_follower();
        for cells in [vec![], vec![I(f as i32)], vec![Value::Float(1.0)]] {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_FOLLOW_PARTY_LEADER,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err(), "{cells:?}");
        }
    }

    /// 0x0065EBC0 pops its object alone and pushes one int, 0 or 1 (`MOVZX ESI,AL` at 0x0065EC0B, StackPushInteger at
    /// 0x0065EC15), over the cell beneath it.
    #[test]
    fn get_follow_party_leader_0x0065ebc0_pops_the_object_alone() {
        let (mut w, hero, f) = hero_and_follower();
        for (follow, answer) in [(false, 0), (true, 1)] {
            for_script_set_follow_party_leader(&mut w, f, follow);
            let ops = vec![
                crate::scripting::machine::Op::Const(I(5)),
                crate::scripting::machine::Op::Const(O(f)),
                crate::scripting::machine::Op::Action {
                    command: GET_FOLLOW_PARTY_LEADER,
                    args: 1,
                },
                crate::scripting::machine::Op::Retn,
            ];
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            machine.run(&script, &mut Functions::new(&mut w)).unwrap();
            assert_eq!(machine.stack(), [I(5), I(answer)]);
        }
    }

    /// SetFollowPartyLeader (0x00632A20) on a pool member, the hero among them: the entry's follow byte (+9) is the flag,
    /// cleared and set, which GetFollowPartyLeader (0x00632A80) answers (`MOV [EAX+9],CL` at 0x00632A75).
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_writes_a_pool_members_entry() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            for_script_set_follow_party_leader(&mut w, o, false);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)]);
            for_script_set_follow_party_leader(&mut w, o, true);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(o), I(0)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)]);
        }
    }

    /// The script command's int is a bool: any non-zero follows, stored as 1; 0 does not.
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_the_commands_int_is_a_bool() {
        let (mut w, hero, f) = hero_and_follower();
        for v in [1, -1, 256, i32::MAX, i32::MIN] {
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(v)]);
            assert_eq!(w.get(f).unwrap().state.get("follow_party_leader"), Some(&1), "{v}");
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)], "{v}");
        }
    }

    /// No entry, nothing written and none made (`JZ` at 0x00632A63): a creature outside the pool, a placeable, the invalid
    /// id and one naming nothing still answer the default 1, and the creature, joining the pool, follows on its fresh entry.
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_writes_nothing_without_an_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [f, thing, OBJECT_INVALID, 9999] {
            for_script_set_follow_party_leader(&mut w, o, false);
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(o), I(0)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
        }
        for o in [f, thing] {
            assert!(!w.get(o).unwrap().state.contains_key("follow_party_leader"));
            assert!(!in_pool(&w, o));
        }
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)]);
    }

    /// Only +9 is written (0x00632A75): the entry's sub-state (+4) and locked byte (+8), the follower state and the pool
    /// stay as they were, through the function and the script command alike.
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_leaves_sub_state_and_locked() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(7)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for_script_set_follow_party_leader(&mut w, f, false);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(7)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(7)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// SetFollowPartyLeader's handler (0x0065EC30) over the cells given (the first is the top): its result and the stack
    /// left.
    fn set_follow_party_leader(
        w: &mut World,
        hero: u32,
        cells: &[Value],
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .rev()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: SET_FOLLOW_PARTY_LEADER,
            args: 2,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let result = machine.run(&script, &mut Functions::new(w));
        (result, machine.stack().to_vec())
    }

    /// 0x0065EC30 pops the object (0x0065EC4E), then the int (0x0065EC6C); either failing fails the script (-0x27F at
    /// 0x0065EC57) and nothing is written: no object on top, an int where the object goes, or no int beneath it.
    #[test]
    fn set_follow_party_leader_0x0065ec30_fails_the_script_without_its_arguments() {
        let (mut w, hero, f) = hero_and_follower();
        for cells in [
            vec![],
            vec![I(f as i32), I(0)],
            vec![O(f)],
            vec![O(f), Value::Float(0.0)],
            vec![I(0), O(f)],
        ] {
            assert!(set_follow_party_leader(&mut w, hero, &cells).0.is_err(), "{cells:?}");
            assert_eq!(
                call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]),
                [I(1)],
                "{cells:?}"
            );
        }
    }

    /// 0x0065EC30 with no client party (the JZs at 0x0065EC83 and 0x0065EC8A skip 0x00632A20): nothing is written, the
    /// pool member keeps its follow byte, cleared or set.
    #[test]
    fn set_follow_party_leader_0x0065ec30_writes_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(1)]);
        assert_eq!(w.get(f).unwrap().state.get("follow_party_leader").copied(), Some(0));
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(hero), I(0)]);
        assert_ne!(w.get(hero).unwrap().state.get("follow_party_leader").copied(), Some(0));
    }

    /// GetControlled (0x00660AE0) with a client party: the controlled creature (GetControlledCreatureId 0x005D5CA0 at
    /// 0x00660AF9), the selection's first, the one selected last.
    #[test]
    fn get_controlled_0x00660ae0_answers_the_controlled_creature() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        set_selection(&mut w, f, false);
        assert_eq!(controlled(&w), f);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        set_selection(&mut w, hero, false);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
    }

    /// 0x00660AE0 with a client party and nobody selected: the party's -1, OBJECT_INVALID.
    #[test]
    fn get_controlled_0x00660ae0_answers_invalid_with_none_controlled() {
        let (mut w, hero, _) = hero_and_follower();
        w.party_state.selection.clear();
        assert!(get_party(&w).is_some());
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    /// 0x00660AE0 with no client party (the JZs at 0x00660AF1 and 0x00660AF7 skip 0x005D5CA0): the -1 set up front
    /// (`OR EAX,-1` at 0x00660AEC), OBJECT_INVALID, though a creature is still selected.
    #[test]
    fn get_controlled_0x00660ae0_answers_invalid_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_selection(&mut w, f, false);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        assert_eq!(selection(&w), [f]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    /// 0x00660AE0 pops nothing and pushes one object (StackPushObject at 0x00660B05) over the cells beneath.
    #[test]
    fn get_controlled_0x00660ae0_pops_nothing_and_pushes_one_object() {
        let (mut w, hero, _) = hero_and_follower();
        let ops = vec![
            crate::scripting::machine::Op::Const(I(5)),
            crate::scripting::machine::Op::Const(I(6)),
            crate::scripting::machine::Op::Action {
                command: GET_MAIN_CONTROLLED,
                args: 0,
            },
            crate::scripting::machine::Op::Retn,
        ];
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(5), I(6), O(hero)]);
    }

    /// 0x00660AE0 only reads: asked twice it answers the same, and the selection, the leader and the active party stay.
    #[test]
    fn get_controlled_0x00660ae0_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        set_selection(&mut w, f, false);
        let before = (selection(&w), leader(&w), members(&w));
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        }
        assert_eq!((selection(&w), leader(&w), members(&w)), before);
    }

    /// 0x0065EC30 answers 0 (`XOR EAX,EAX` at 0x0065EC9E) and pushes nothing, with a party and without one: its two
    /// arguments are popped and the cell beneath them stays.
    #[test]
    fn set_follow_party_leader_0x0065ec30_pops_its_two_arguments_and_pushes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        let (result, stack) = set_follow_party_leader(&mut w, hero, &[O(f), I(0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = set_follow_party_leader(&mut w, hero, &[O(f), I(1), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    /// A creature load (`CCCreature::LoadFromStruct` 0x006BE980) calls it (0x006BEC89) with the saved byte as a bool
    /// (0x006BEC7B) after the saved follower state is restored: kept for a creature put in the pool, none for one left
    /// outside (which still answers the default 1).
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_a_load_keeps_it_only_in_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let pooled = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, pooled, AVAILABLE);
        for_script_set_follow_party_leader(&mut w, pooled, false);
        for_script_set_follow_party_leader(&mut w, outside, false);
        assert_eq!(w.get(pooled).unwrap().state.get("follow_party_leader"), Some(&0));
        assert_eq!(w.get(outside).unwrap().state.get("follow_party_leader"), None);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]), [I(1)]);
    }

    /// Any int is stored as given: no clamp, no mapping (0x006328D1..0x006328D5).
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_keeps_any_int() {
        let (mut w, hero, f) = hero_and_follower();
        for v in [-7, 0, 1000, i32::MAX, i32::MIN] {
            call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(v)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(v)]);
        }
    }

    /// A creature with no entry (outside the pool) gets nothing (`JZ` at 0x006328C3): no sub-state is kept for it, so it
    /// still answers 0 once it joins the pool and its entry is made.
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_writes_nothing_without_an_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        for_script_set_follower_sub_state(&mut w, f, 5);
        assert!(!w.get(f).unwrap().state.contains_key("follower_substate"));
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]);
        assert!(!w.get(f).unwrap().state.contains_key("follower_substate"));
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// Only +4 is written (0x006328D5): the entry's lock and follow-the-leader flags stay as they were.
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_leaves_lock_and_follow() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(9)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(9)]);
    }

    /// A creature load (`CCCreature::LoadFromStruct` 0x006BE980) calls it (0x006BEC1B) after the saved follower state is
    /// restored (0x006BEAA1): a creature that state put in the pool keeps the saved sub-state, one it left outside keeps none.
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_a_load_keeps_it_only_in_the_pool() {
        let mut w = World::default();
        let pooled = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, pooled, AVAILABLE);
        for_script_set_follower_sub_state(&mut w, pooled, 4);
        for_script_set_follower_sub_state(&mut w, outside, 4);
        assert_eq!(w.get(pooled).unwrap().state.get("follower_substate"), Some(&4));
        assert_eq!(w.get(outside).unwrap().state.get("follower_substate"), None);
    }

    /// A world whose active party is `f` alone: the hero made UNAVAILABLE (0x0063B9A0, Remove 0x006377E0 going through as
    /// `f` is a second member), kept in the pool.
    fn sole_follower() -> (World, u32, u32) {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(members(&w), [f]);
        (w, hero, f)
    }

    /// A world whose active party is the hero, `a` and `b` in that order, the two in the hero's area and alive; the
    /// hero controlled.
    fn hero_a_b() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        for o in [a, b] {
            w.set_dead_for_test(o, false);
            set_follower_state(&mut w, o, ACTIVE);
        }
        assert_eq!(members(&w), [hero, a, b]);
        assert_eq!(controlled(&w), hero);
        (w, hero, a, b)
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
        assert!(!w.party_state.joined.contains(&a));
    }

    /// 0x006BB114 pushes force 1, which skips `Remove`'s refusal of the active party's sole member (0x006377FE): the sole
    /// member destroyed leaves the list empty and nobody is controlled (`SetSelection(-1)`, 0x0063787E).
    #[test]
    fn creature_destructor_0x006bafe0_removes_the_sole_member_by_force() {
        let (mut w, _, f) = sole_follower();
        w.destroy(f);
        assert!(members(&w).is_empty());
        assert!(w.party_state.selection.is_empty());
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    /// `Remove` (0x00637980) takes a selected member that is not the controlled one out of the selection list itself
    /// (not only out of what a read of the selection finds); control stays as it was.
    #[test]
    fn creature_destructor_0x006bafe0_takes_a_selected_member_out_of_the_selection() {
        let (mut w, hero, a, _) = hero_a_b();
        w.party_state.selection = vec![hero, a];
        w.destroy(a);
        assert_eq!(w.party_state.selection, [hero]);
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
        assert!(w.party_state.pooled.contains(&f), "fixture: pooled");
        w.party_state.item_abilities.insert(f, Vec::new());
        w.interface.auto_level_up.insert(f, 1);
        w.interface.level_up_notices.clear();
        w.destroy(f);
        assert!(!w.party_state.pooled.contains(&f));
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
        assert_eq!(controlled(&w), OBJECT_INVALID);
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
        assert_eq!(w.get(f).unwrap().lod_class, crate::world::LOD_CLASS_PARTY);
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
        assert_eq!(c.lod_class, crate::world::LOD_CLASS_LEFT);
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
        restore_follower_state(&mut w, active, ACTIVE);
        restore_follower_state(&mut w, idle, AVAILABLE);
        assert!(in_party(&w, active));
        assert_eq!(w.get(active).unwrap().lod_class, crate::world::LOD_CLASS_PARTY);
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

    /// The ON_SELECT events waiting (with no script runner `RunEventScript` leaves them queued, due now).
    fn on_selects(w: &World) -> Vec<crate::scripting::events::EventData> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == ON_SELECT)
            .map(|(_, q)| q.event.clone())
            .collect()
    }

    /// `CCParty::Select` 0x00639E50 (0x00639E83-0x00639EA6): an uncontrollable creature (+0x7F9 clear), a dead one (slot
    /// 0x1D0) and an id with no creature are neither selected nor appended, and nothing is sent.
    #[test]
    fn select_0x00639e50_refuses_what_cannot_be_selected() {
        let (mut w, hero, a, b) = hero_a_b();
        w.get_mut(a).unwrap().state.insert("controllable", 0);
        w.set_dead_for_test(b, true);
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.truncate_queue(0);
        for o in [a, b, GONE] {
            for add in [false, true] {
                select(&mut Functions::new(&mut w), o, add);
                assert_eq!(selection(&w), [hero], "{o} add {add}");
            }
        }
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639F02: a plain click makes the creature the whole selection, controlled, with the Click (SetSelection's click 1).
    #[test]
    fn select_0x00639e50_a_click_makes_the_creature_the_selection_with_a_click() {
        use crate::{game::party::SELECTION_CLICK, gui::sound::SoundRequest};
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, b],
            true
        ));
        w.interface.sounds.clear();
        select(&mut Functions::new(&mut w), a, false);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        assert_eq!(
            w.interface.sounds,
            [SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// 0x00639F34-0x00639F58: ON_SELECT (89) to the creature, it the creator (+0x24) and the target (+0x28), no data at all.
    #[test]
    fn select_0x00639e50_on_select_names_the_creature_creator_and_target_with_no_data() {
        let (mut w, _, a, _) = hero_a_b();
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), a, false);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        let e = &events[0];
        assert_eq!((e.creator, e.target), (a, a));
        assert!(e.objects.is_empty());
        assert!(e.ints.is_empty());
        assert!(e.strings.is_empty());
    }

    /// `SelectPartyMemberUnderCursorMessage 0` (0x0070C0B0): the cursor's object selected alone (`Select(id, 0)`), so
    /// controlled and sent ON_SELECT; the message handled.
    #[test]
    fn select_party_member_under_cursor_0x0070c0b0_byte_0_selects_the_object_alone() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, b],
            true
        ));
        w.truncate_queue(0);
        assert!(handle_message_select_party_member_under_cursor_message(
            &mut Functions::new(&mut w),
            a,
            false
        ));
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].creator, events[0].target), (a, a));
    }

    /// `SelectPartyMemberUnderCursorMessage 1` (0x0070C0B0, the byte at +4 as Select's add): an unselected member is
    /// appended with control kept and no ON_SELECT; again on it, with others selected, it is taken out.
    #[test]
    fn select_party_member_under_cursor_0x0070c0b0_byte_1_appends_then_takes_out() {
        let (mut w, hero, a, _) = hero_a_b();
        w.truncate_queue(0);
        assert!(handle_message_select_party_member_under_cursor_message(
            &mut Functions::new(&mut w),
            a,
            true
        ));
        assert_eq!(selection(&w), [hero, a]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
        assert!(handle_message_select_party_member_under_cursor_message(
            &mut Functions::new(&mut w),
            a,
            true
        ));
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
    }

    /// 0x0070C0D2 (`MOV AL,0x1`, Select's answer untested): a member Select refuses (not controllable) leaves the
    /// selection as it is, nothing sent, and the message is still handled.
    #[test]
    fn select_party_member_under_cursor_0x0070c0b0_is_handled_whatever_select_answers() {
        let (mut w, hero, a, _) = hero_a_b();
        w.get_mut(a).unwrap().state.insert("controllable", 0);
        w.truncate_queue(0);
        for add in [false, true] {
            assert!(handle_message_select_party_member_under_cursor_message(
                &mut Functions::new(&mut w),
                a,
                add
            ));
            assert_eq!(selection(&w), [hero], "add {add}");
            assert_eq!(controlled(&w), hero);
        }
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639F09: a click on the creature that is already the whole selection: SetSelection answers 0, no ON_SELECT.
    #[test]
    fn select_0x00639e50_no_on_select_for_the_selection_already_made() {
        let (mut w, hero, _, _) = hero_a_b();
        assert_eq!(w.party_state.selection, [hero]);
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), hero, false);
        assert_eq!(selection(&w), [hero]);
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639EE7-0x00639EF0: Shift on a creature not selected appends it after the others; control stays with the first,
    /// and no ON_SELECT.
    #[test]
    fn select_0x00639e50_shift_appends_control_kept() {
        let (mut w, hero, a, b) = hero_a_b();
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), b, true);
        select(&mut Functions::new(&mut w), a, true);
        assert_eq!(selection(&w), [hero, b, a]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639ED7 (`JBE`): Shift on the only one selected does nothing: no cycle to the next, as a Deselect would make,
    /// and no ON_SELECT.
    #[test]
    fn select_0x00639e50_shift_on_the_only_one_selected_does_nothing() {
        let (mut w, hero, _, _) = hero_a_b();
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), hero, true);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// `GameModeExplore::HandleMessage_CenterOnObjectUnderCursorMessage` 0x0070C100 is `Select(hover, 0)` (0x0070C106
    /// `PUSH 0x0`) and then the controller's slot 0x20 (`SnapToTarget` 0x0076FCE0): the member under the cursor replaces a
    /// selection of several, is controlled, and the camera's pan is cleared.
    #[test]
    fn center_on_object_under_cursor_0x0070c100_selects_the_hovered_member_alone_and_snaps() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, b],
            true
        ));
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(3.0, -4.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), a, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        assert_eq!(cam.focus, w.get(a).map(|o| o.position));
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// 0x0070C116-0x0070C12E: nothing tests the select's answer before the snap, so a member the select refuses (dead,
    /// slot 0x1D0) leaves the selection with the controlled creature and the camera still snaps to it.
    #[test]
    fn center_on_object_under_cursor_0x0070c100_a_refused_member_still_snaps_to_the_controlled() {
        let (mut w, hero, a, _) = hero_a_b();
        w.set_dead_for_test(a, true);
        w.truncate_queue(0);
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(1.0, 2.0),
            ..Default::default()
        };
        assert!(!select(&mut Functions::new(&mut w), a, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
        assert_eq!(cam.focus, w.get(hero).map(|o| o.position));
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// 0x0070C130 (`MOV AL, 0x1`): the message is handled every time, even when the hovered creature is already the whole
    /// selection; the select sends no ON_SELECT then (0x00639F09), and the snap is made all the same.
    #[test]
    fn center_on_object_under_cursor_0x0070c100_the_selection_already_made_is_handled_and_snaps() {
        let (mut w, hero, _, _) = hero_a_b();
        w.truncate_queue(0);
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(-2.0, 5.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), hero, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [hero]);
        assert!(on_selects(&w).is_empty());
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// `GameModeExplore::HandleMessage_CenterOnObjectMessage` 0x0070C140 is `Select(message +4, 0)` (0x0070C147 `PUSH 0x0`)
    /// and then the controller's slot 0x20 (`SnapToTarget` 0x0076FCE0): the member named replaces a selection of several,
    /// never joins it, is controlled, and the camera's pan is cleared.
    #[test]
    fn center_on_object_0x0070c140_selects_the_member_alone_and_snaps() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(3.0, 1.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), b, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// 0x0070C15C-0x0070C170: the select's answer is not tested before the snap, so an object it refuses (an
    /// uncontrollable member, or an id with no creature) leaves the selection and no ON_SELECT, and the camera still snaps
    /// to the controlled creature.
    #[test]
    fn center_on_object_0x0070c140_a_refused_object_still_snaps_to_the_controlled() {
        let (mut w, hero, a, _) = hero_a_b();
        w.get_mut(a).unwrap().state.insert("controllable", 0);
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.truncate_queue(0);
        for o in [a, GONE] {
            let mut cam = crate::camera::Camera {
                pan: crate::math::Vec2::new(1.0, 2.0),
                ..Default::default()
            };
            assert!(!select(&mut Functions::new(&mut w), o, false));
            cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
            assert_eq!(selection(&w), [hero], "{o}");
            assert_eq!(controlled(&w), hero, "{o}");
            assert_eq!(cam.pan, crate::math::Vec2::ZERO, "{o}");
        }
        assert!(on_selects(&w).is_empty());
    }

    /// 0x0070C172 (`MOV AL, 0x1`): handled every time, also for the creature already the whole selection, where the select
    /// sends no ON_SELECT (0x00639F09) and the snap is made all the same.
    #[test]
    fn center_on_object_0x0070c140_the_selection_already_made_is_handled_and_snaps() {
        let (mut w, hero, _, _) = hero_a_b();
        w.truncate_queue(0);
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(0.0, -6.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), hero, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!((selection(&w), controlled(&w)), (vec![hero], hero));
        assert!(on_selects(&w).is_empty());
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// `CCParty::HandleMessage_SelectCharacterMessage` 0x00639F90 is `Select(id, 0)` (0x00639F97 `PUSH 0x0`): the message's
    /// creature replaces a selection of several, never joins it, and is controlled.
    #[test]
    fn select_character_message_0x00639f90_replaces_the_selection() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        select(&mut Functions::new(&mut w), b, false);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
    }

    /// 0x00639F90 takes Select's plain path every time: one ON_SELECT to the message's creature, it the creator and the
    /// target, even where others were selected with it.
    #[test]
    fn select_character_message_0x00639f90_sends_one_on_select() {
        let (mut w, hero, a, _) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), a, false);
        assert_eq!(selection(&w), [a]);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].creator, events[0].target), (a, a));
    }

    /// 0x00639EBB-0x00639ED7: Shift's count is of the selected creatures. The exe's list holds no id whose creature is gone
    /// (`~CCCreature` 0x006BAFE0 -> `CCParty::Remove`; `RebuildSelectionIds` 0x00634260), so an id left in Paragon's stored
    /// list by a destroyed creature is not counted: the one creature selected stays, with no Deselect and no cycle.
    #[test]
    fn select_0x00639e50_shift_does_not_count_an_id_with_no_creature() {
        let (mut w, _, a, _) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.party_state.selection = vec![a, GONE];
        select(&mut Functions::new(&mut w), a, true);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
    }

    /// `CCParty::HandleMessage_SelectPartyMemberIndexMessage` 0x00639FB0 with the message's slot and its add byte.
    fn select_slot(w: &mut World, slot: u16, add: bool) -> bool {
        handle_message_select_party_member_index_message(&mut Functions::new(w), slot, add)
    }

    /// 0x0063A00C (`Select(bar[k], 0)`): slot k without add makes the bar's k-th member the whole selection, controlled,
    /// with one ON_SELECT naming it creator and target.
    #[test]
    fn select_party_member_index_message_0x00639fb0_selects_the_slots_member() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        w.truncate_queue(0);
        select_slot(&mut w, 2, false);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].creator, events[0].target), (b, b));
    }

    /// The add byte (+6, 0x0063A002) set: the slot's member is appended to the selection, control kept, no ON_SELECT.
    #[test]
    fn select_party_member_index_message_0x00639fb0_add_appends_the_slots_member() {
        let (mut w, hero, a, _) = hero_a_b();
        w.truncate_queue(0);
        select_slot(&mut w, 1, true);
        assert_eq!(selection(&w), [hero, a]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// Add on a slot whose member is selected with others takes it out (Select's Shift path, 0x00639EB9-0x00639ED7).
    #[test]
    fn select_party_member_index_message_0x00639fb0_add_on_a_selected_member_takes_it_out() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a, b],
            true
        ));
        select_slot(&mut w, 1, true);
        assert_eq!(selection(&w), [hero, b]);
        assert_eq!(controlled(&w), hero);
    }

    /// The slot indexes the bar (+0xC8, `RebuildBar` 0x00635B60), not the active list: a summoned member
    /// (`IsSummonedCreature`, 0x00635D32) takes no slot, so slot 1 is the member after it.
    #[test]
    fn select_party_member_index_message_0x00639fb0_a_summoned_member_takes_no_slot() {
        let (mut w, hero, a, b) = hero_a_b();
        w.get_mut(a)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
        assert_eq!(members_in_order(&w), [hero, a, b]);
        select_slot(&mut w, 1, false);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
    }

    /// `JNC` at 0x00639FE3: a slot at or past the bar's members selects no one, with or without add, and sends nothing;
    /// with a summoned member the bar is one shorter than the active list.
    #[test]
    fn select_party_member_index_message_0x00639fb0_a_slot_past_the_bar_selects_no_one() {
        let (mut w, hero, a, _) = hero_a_b();
        w.truncate_queue(0);
        for add in [false, true] {
            select_slot(&mut w, 3, add);
            assert_eq!(selection(&w), [hero]);
        }
        w.get_mut(a)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
        select_slot(&mut w, 2, false);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// A dead member keeps its slot (`RebuildBar` skips only a missing or summoned one): its slot selects no one, as
    /// `Select` refuses it, and the slot does not pass to the member after it.
    #[test]
    fn select_party_member_index_message_0x00639fb0_a_dead_members_slot_selects_no_one() {
        let (mut w, hero, a, _) = hero_a_b();
        w.set_dead_for_test(a, true);
        select_slot(&mut w, 1, false);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
    }

    /// `MOV AL, 0x1` at 0x0063A014: the message is taken whether a member was selected or none was.
    #[test]
    fn select_party_member_index_message_0x00639fb0_always_takes_the_message() {
        let (mut w, ..) = hero_a_b();
        assert!(select_slot(&mut w, 0, false));
        assert!(select_slot(&mut w, 3, true));
    }

    /// `CCParty::RestoreSelection` 0x00638560: a saved -1 (0x00638566 `CMP EAX,-1 / JZ`) calls nothing: a selection of
    /// several, its control and its serial stay as the joins left them.
    #[test]
    fn restore_selection_0x00638560_a_saved_none_changes_nothing() {
        let (mut w, hero, a, _) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[a, hero],
            true
        ));
        let serial = w.party_state.selection_serial;
        restore_selected(&mut w, OBJECT_INVALID, hero);
        assert_eq!(selection(&w), [a, hero]);
        assert_eq!(controlled(&w), a);
        assert_eq!(w.party_state.selection_serial, serial);
    }

    /// 0x00638570: any other id is SetSelection's, which takes any creature, in the active party or not: a creature out of
    /// the party is made the whole selection and controlled.
    #[test]
    fn restore_selection_0x00638560_takes_a_creature_outside_the_party() {
        let (mut w, hero, _, _) = hero_a_b();
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        assert!(!in_party(&w, stranger));
        restore_selected(&mut w, stranger, hero);
        assert_eq!(selection(&w), [stranger]);
        assert_eq!(controlled(&w), stranger);
    }

    /// 0x0063856D: the click argument pushed is 0, so a restored selection plays no Click.
    #[test]
    fn restore_selection_0x00638560_plays_no_click() {
        let (mut w, hero, a, _) = hero_a_b();
        w.interface.sounds.clear();
        restore_selected(&mut w, a, hero);
        assert_eq!(selection(&w), [a]);
        assert!(w.interface.sounds.is_empty());
    }

    /// A saved id no creature has is still SetSelection's, which then leaves the selection empty: nobody is controlled.
    #[test]
    fn restore_selection_0x00638560_an_id_with_no_creature_empties_the_selection() {
        let (mut w, hero, _, _) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        restore_selected(&mut w, GONE, hero);
        assert!(selection(&w).is_empty());
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    /// A saved id already the whole selection: SetSelection returns at once (0x00636A41), so nothing is told of a change.
    #[test]
    fn restore_selection_0x00638560_the_selection_already_made_is_left() {
        let (mut w, hero, _, _) = hero_a_b();
        assert_eq!(w.party_state.selection, [hero]);
        let serial = w.party_state.selection_serial;
        restore_selected(&mut w, hero, hero);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(w.party_state.selection_serial, serial);
    }

    /// 0x00638353-0x00638375: a record enables the follower's approval (a new record at 0), adds the saved value to it and
    /// sets its description; a record with no description leaves the follower with none, though it had one.
    #[test]
    fn ccparty_load_0x00637d50_an_approval_record_enables_adds_and_describes() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        restore_approval(&mut w, &[(f as i32, 30, Some(7))]);
        assert_eq!(approval_records(&w), [(f as i32, 30, Some(7))]);
        restore_approval(&mut w, &[(f as i32, -10, None)]);
        assert_eq!(approval_records(&w), [(f as i32, 20, None)]);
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
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("follower_state", UNAVAILABLE);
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

    /// A world with `n` creatures AddNonPartyFollower (0x006342E0) put in the list +0x260, in that order.
    fn non_party_followers(n: usize) -> (World, u32, Vec<u32>) {
        let mut w = World::default();
        let hero = w.hero();
        let dogs: Vec<u32> = (0..n)
            .map(|_| w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO))
            .collect();
        for &d in &dogs {
            assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(d)]), [I(1)]);
        }
        (w, hero, dogs)
    }

    /// RemoveNonPartyFollower (0x00631E00) takes the one id out of +0x260 (VectorRemoveValue 0x004E9640, CALL at 0x00631E3B);
    /// the others stay, in their order.
    #[test]
    fn remove_non_party_follower_0x00631e00_keeps_the_others_in_order() {
        let (mut w, hero, dogs) = non_party_followers(3);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[1])]);
        assert_eq!(w.party_state.non_party, [dogs[0], dogs[2]]);
        assert!(is_non_party_follower(&w, dogs[0]));
        assert!(!is_non_party_follower(&w, dogs[1]));
        assert!(is_non_party_follower(&w, dogs[2]));
    }

    /// The removed creature's LOD class +0x240 becomes 1 (`MOV [ESI+0x240],1` at 0x00631E80).
    #[test]
    fn remove_non_party_follower_0x00631e00_gives_lod_class_1() {
        let (mut w, hero, dogs) = non_party_followers(1);
        assert_eq!(w.get(dogs[0]).unwrap().lod_class, crate::world::LOD_CLASS_PARTY);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[0])]);
        assert_eq!(w.get(dogs[0]).unwrap().lod_class, crate::world::LOD_CLASS_LEFT);
    }

    /// The removed creature's model has no unavailable levels (`SetUnavailableLevels(0)`, CALL 0x00695220 at 0x00631E79).
    #[test]
    fn remove_non_party_follower_0x00631e00_clears_the_unavailable_levels() {
        let (mut w, hero, dogs) = non_party_followers(1);
        w.get_mut(dogs[0]).unwrap().unavailable_levels = crate::world::forced_unavailable_levels(2);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dogs[0])]);
        assert_eq!(w.get(dogs[0]).unwrap().unavailable_levels, 0);
    }

    /// The removed creature's AI level is chosen again (`UpdateAILevel`, slot +0x154 at 0x00631E60): a level that no longer
    /// fits it (it went into combat with no update since) is replaced by the one chosen now.
    #[test]
    fn remove_non_party_follower_0x00631e00_chooses_the_ai_level_again() {
        let (mut w, hero, dogs) = non_party_followers(1);
        let dog = dogs[0];
        w.get_mut(dog).unwrap().state.insert("combat_state", 1);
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
                c.lod_class = crate::world::LOD_CLASS_PARTY;
                c.unavailable_levels = crate::world::forced_unavailable_levels(2);
                c.state.insert("combat_state", 1);
            }
            let held = ai_level(&w, o);
            call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]);
            let c = w.get(o).unwrap();
            assert_eq!(c.lod_class, crate::world::LOD_CLASS_PARTY);
            assert_eq!(c.unavailable_levels, crate::world::forced_unavailable_levels(2));
            assert_eq!(ai_level(&w, o), held, "no UpdateAILevel");
            assert_eq!(w.party_state.non_party, [other]);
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

    /// Runs RemoveNonPartyFollower on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn remove_non_party_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::functions::Functions::new(w),
            &mut m,
            REMOVE_NON_PARTY_FOLLOWER,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x006613F3: one object popped, nothing pushed; the cell beneath stays.
    #[test]
    fn remove_non_party_follower_0x006613e0_pops_one_object_and_leaves_the_cell_beneath() {
        let (mut w, _, dogs) = non_party_followers(1);
        let (r, stack) = remove_non_party_on(&mut w, &[I(7), O(dogs[0])]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7)]);
        assert!(w.party_state.non_party.is_empty());
    }

    /// 0x006613FC: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; the list stays.
    #[test]
    fn remove_non_party_follower_0x006613e0_a_failed_pop_is_an_error_and_removes_nothing() {
        let (mut w, _, dogs) = non_party_followers(1);
        let (r, _) = remove_non_party_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = remove_non_party_on(&mut w, &[I(dogs[0] as i32)]);
        assert!(r.is_err());
        assert_eq!(w.party_state.non_party, dogs);
    }

    /// 0x0066140B-0x00661412: with no party ForScript_RemoveNonPartyFollower is not called: the follower stays listed, its
    /// LOD class and unavailable levels kept; the command answers 0.
    #[test]
    fn remove_non_party_follower_0x006613e0_removes_nothing_with_no_party() {
        let (mut w, _, dogs) = non_party_followers(1);
        let dog = dogs[0];
        w.get_mut(dog).unwrap().unavailable_levels = crate::world::forced_unavailable_levels(2);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = remove_non_party_on(&mut w, &[O(dog)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(w.party_state.non_party, [dog]);
        let c = w.get(dog).unwrap();
        assert_eq!(c.lod_class, crate::world::LOD_CLASS_PARTY);
        assert_eq!(c.unavailable_levels, crate::world::forced_unavailable_levels(2));
    }

    /// 0x00631E19: a pool member, a placeable, OBJECT_INVALID and an id of nothing are not in the list: nothing changes.
    #[test]
    fn remove_non_party_follower_0x006613e0_leaves_ids_not_listed() {
        let (mut w, hero, dogs) = non_party_followers(1);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        let class = w.get(hero).unwrap().lod_class;
        for o in [hero, thing, OBJECT_INVALID, 9999] {
            assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]).is_empty(), "{o}");
            assert_eq!(w.party_state.non_party, dogs, "{o}");
        }
        assert_eq!(w.get(hero).unwrap().lod_class, class);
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

    /// Tactics unlike a new object's: three rows of their own, off, a preset chosen and dirty, AI off.
    fn used_tactics() -> crate::game::combat::tactics::TacticsData {
        use crate::game::combat::tactics::{Tactic, TacticsData};
        let row = |command| Tactic {
            enabled: false,
            command,
            param: command * 10,
            ..Tactic::default()
        };
        let rows = vec![row(5), row(6), row(7)];
        TacticsData {
            enabled: false,
            dirty: true,
            preset_type: 2,
            preset_index: 1,
            entries: rows.clone(),
            presets: vec![10, 20],
            custom: vec![rows; 3],
        }
    }

    /// `CCCreature::DestroyTactics` (0x006A3710, from `RemoveFromPartyPool` 0x0063B8B0): the creature's tactics object is
    /// deleted and its attribute (+0xC00) set to null (0x006A3741): a creature out of the pool has no tactics, and
    /// GetNumTactics answers 0.
    #[test]
    fn destroy_tactics_0x006a3710_a_creature_out_of_the_pool_has_no_tactics() {
        use crate::game::combat::tactics::{restore_tactics, tactics_of};
        let (mut w, _, f) = hero_and_follower();
        assert!(restore_tactics(&mut w, f, used_tactics()));
        set_follower_state(&mut w, f, 0);
        assert_eq!(tactics_of(&w, f), None);
        assert_eq!(call(&mut w, f, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
    }

    /// 0x006A3736: the object is deleted, not kept: a creature that rejoins the pool gets a new object, as built at
    /// 0x007B1120, the same as a creature that never had one, and none of the rows or settings it had before.
    #[test]
    fn destroy_tactics_0x006a3710_a_rejoining_creature_gets_new_tactics() {
        use crate::game::combat::tactics::{TACTICS_AT_FIRST, Tactic, restore_tactics, tactics_of};
        let (mut w, _, f) = hero_and_follower();
        assert!(restore_tactics(&mut w, f, used_tactics()));
        set_follower_state(&mut w, f, 0);
        set_follower_state(&mut w, f, ACTIVE);
        let newcomer = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, newcomer, ACTIVE);
        let t = tactics_of(&w, f).unwrap();
        assert_eq!(Some(&t), tactics_of(&w, newcomer).as_ref());
        assert_eq!(t.entries, vec![Tactic::default(); TACTICS_AT_FIRST as usize]);
        assert!(t.enabled && !t.dirty);
        assert_eq!((t.preset_type, t.preset_index), (1, 0));
        assert!(t.presets.is_empty());
    }

    /// The JZ at 0x006A3720: a creature with no tactics object is left as it was. One outside the pool has none, and a
    /// removal from it changes nothing: still no tactics, and a later join gives it new ones.
    #[test]
    fn destroy_tactics_0x006a3710_a_creature_without_tactics_is_left_alone() {
        use crate::game::combat::tactics::{TACTICS_AT_FIRST, Tactic, tactics_of};
        let (mut w, _, _) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, g, 0);
        assert_eq!(tactics_of(&w, g), None);
        set_follower_state(&mut w, g, ACTIVE);
        assert_eq!(
            tactics_of(&w, g).unwrap().entries,
            vec![Tactic::default(); TACTICS_AT_FIRST as usize]
        );
    }

    /// DestroyTactics is reached only through `RemoveFromPartyPool` (0x0063B8B0): the sole member, whose `Remove` is refused
    /// (JZ at 0x0063B9C2), keeps its tactics as they were; so does a member parked (AVAILABLE) in the pool.
    #[test]
    fn destroy_tactics_0x006a3710_a_creature_kept_in_the_pool_keeps_its_tactics() {
        use crate::game::combat::tactics::{restore_tactics, tactics_of};
        let (mut w, _, f) = sole_follower();
        assert!(restore_tactics(&mut w, f, used_tactics()));
        let before = tactics_of(&w, f);
        set_follower_state(&mut w, f, 0);
        assert_eq!(tactics_of(&w, f), before);

        let (mut w, _, f) = hero_and_follower();
        assert!(restore_tactics(&mut w, f, used_tactics()));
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

    /// The journal's conversations: lines go to the newest record, none without one, the player's with speaker 0, and the
    /// 26th record lets the oldest go (Journal+0x19C = 25, 0x006F4A40).
    #[test]
    fn the_journal_keeps_25_conversations_newest_first() {
        let mut j = crate::world::Journal::default();
        j.add_conversation_line(5, 6);
        assert!(j.conversations.is_empty());
        j.begin_conversation();
        j.add_conversation_line(100, 7);
        j.add_player_line(8);
        assert_eq!(j.conversations, [vec![[100, 7, 0], [0, 8, 1]]]);
        for i in 0..30 {
            j.begin_conversation();
            j.add_conversation_line(i, i);
        }
        assert_eq!(j.conversations.len(), 25);
        assert_eq!(j.conversations[0], [[29, 29, 0]]);
        assert_eq!(j.conversations[24], [[5, 5, 0]]);
    }

    /// AdjustFollowerApproval(bNotify) queues the notice for a pool member, record or not, with the raw amount; a creature
    /// outside the pool gets none (Party.md). Each call is its own notice, in order: the merging is AddApprovalChange's
    /// (0x006298F0), which takes them one at a time.
    #[test]
    fn approval_notices() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
        // No record: nothing changes, the notice is queued all the same. No notify, no zero amount: none.
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(5), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(7), I(0)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(0), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(stranger), I(9), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        assert_eq!(w.interface.approval_notices, [(f, 5)]);
        // The raw amount past the clamp, each call queued as it came.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(200), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-205), I(1)]);
        assert_eq!(take_approval_notices(&mut w), [(f, 5), (f, 200), (f, -205)]);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// A played approval alert given +3 then -3 between frames: AddApprovalChange (0x006298F0) takes each call alone, so
    /// the first makes it New with 3 (0x00629A5E) and the second sums it to 0 and removes it (0x00629A69).
    #[test]
    fn approval_notices_reach_the_alert_one_call_at_a_time() {
        use crate::gui::panels::approval::Alerts;
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
        let mut alerts = Alerts::default();
        alerts.add_approval_change(f, String::new(), 5);
        alerts.list[0].new = false;
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(3), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-3), I(1)]);
        for (follower, amount) in take_approval_notices(&mut w) {
            alerts.add_approval_change(follower, String::new(), amount);
        }
        assert!(alerts.list.is_empty());
    }

    /// Runs AdjustFollowerApproval with `args` arguments on a machine holding `stack` (its last cell on top), as the exe's
    /// handler is entered.
    fn adjust_approval_on(w: &mut World, stack: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::functions::Functions::new(w),
            &mut m,
            ADJUST_FOLLOWER_APPROVAL,
            args,
        );
        (r, m.stack().to_vec())
    }

    /// A world with `f` in the pool (AVAILABLE) and its approval enabled.
    fn approving_follower() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        (w, hero, f)
    }

    /// 0x006610E5-0x0066110B: the object then the amount; either pop failing is 0xFFFFFD81, an error, and nothing changes.
    #[test]
    fn adjustfollowerapproval_0x006610d0_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, hero, f) = approving_follower();
        // Nothing on the stack: the object's pop fails.
        let (r, _) = adjust_approval_on(&mut w, &[], 3);
        assert!(r.is_err());
        // The object alone: the amount's pop fails.
        let (r, _) = adjust_approval_on(&mut w, &[O(f)], 2);
        assert!(r.is_err());
        // An int where the object is popped first.
        let (r, _) = adjust_approval_on(&mut w, &[I(1), O(f), I(5)], 3);
        assert!(r.is_err());
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x0066110D `CMP argc,2 / JLE`: with 2 arguments bNotify is not popped and stays 0 (0x006610DD): the approval changes,
    /// no notice; with 3 its pop failing is the error.
    #[test]
    fn adjustfollowerapproval_0x006610d0_bnotify_is_popped_only_past_two_arguments() {
        let (mut w, hero, f) = approving_follower();
        let (r, stack) = adjust_approval_on(&mut w, &[I(5), O(f)], 2);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(5)]);
        assert!(take_approval_notices(&mut w).is_empty(), "bNotify 0 by default");
        // Three arguments, the third missing: StackPopInteger fails.
        let (r, _) = adjust_approval_on(&mut w, &[I(5), O(f)], 3);
        assert!(r.is_err());
    }

    /// 0x0066112E-0x00661135: with no party, neither the approval nor a notice changes; the command answers 0.
    #[test]
    fn adjustfollowerapproval_0x006610d0_does_nothing_with_no_party() {
        let (mut w, _, f) = approving_follower();
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = adjust_approval_on(&mut w, &[I(1), I(5), O(f)], 3);
        assert_eq!(r, Ok(()));
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x00661142 `ModifyFollowerApproval(id, amount)`: an enabled follower's approval moves by the amount within
    /// -APPROVAL..APPROVAL; one with approval not enabled keeps 0.
    #[test]
    fn adjustfollowerapproval_0x006610d0_modifies_an_enabled_followers_approval_within_its_range() {
        let (mut w, hero, f) = approving_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(AVAILABLE)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(30), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(30)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-45), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-15)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(500), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-500), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(10), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(g)]), [I(0)]);
    }

    /// 0x0066115F-0x00661182: bNotify set and the creature in the pool: the notice with the raw amount, past the clamp, record
    /// or not; a creature outside the pool gets none.
    #[test]
    fn adjustfollowerapproval_0x006610d0_notifies_a_pool_member_with_the_raw_amount() {
        let (mut w, hero, f) = approving_follower();
        let unrecorded = w.add(ObjectType::Creature, "u", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(unrecorded), I(AVAILABLE)]);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(250), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(unrecorded), I(4), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(stranger), I(9), I(1)]);
        assert_eq!(take_approval_notices(&mut w), [(f, 250), (unrecorded, 4)]);
    }

    /// 0x00661147-0x0066114C: bNotify 0 queues no notice, though the approval changes.
    #[test]
    fn adjustfollowerapproval_0x006610d0_no_notice_without_bnotify() {
        let (mut w, hero, f) = approving_follower();
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(8), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(8)]);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x00661187 `XOR EAX,EAX`: once its values are popped the command answers 0 and pushes nothing, notice or not.
    #[test]
    fn adjustfollowerapproval_0x006610d0_returns_success_and_pushes_nothing() {
        let (mut w, _, f) = approving_follower();
        let (r, stack) = adjust_approval_on(&mut w, &[I(1), I(5), O(f)], 3);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        let (r, stack) = adjust_approval_on(&mut w, &[I(0), I(5), O(OBJECT_INVALID)], 3);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }

    /// Fixture: an area id other than the default world's own (whose area is OBJECT_INVALID, 0xFFFFFFFF, so `here + 1`
    /// overflows).
    const OTHER_AREA: u32 = 1000;

    /// The levels in the exe's order (0x006A53E0, PARTY.md:519-526): controlled 4, combat 2 + band before the party and
    /// the area, a member 3, the area 1 + band, else -1; SetAILevel pins until a -1.
    #[test]
    fn ai_levels_in_the_exes_order() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let near = w.add(ObjectType::Creature, "n", "", here, Vec3::ZERO);
        let far = w.add(ObjectType::Creature, "f", "", OTHER_AREA, Vec3::ZERO);
        let member = w.add(ObjectType::Creature, "m", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        assert_eq!(ai_level(&w, hero), 4);
        assert_eq!(ai_level(&w, near), 1);
        assert_eq!(ai_level(&w, far), -1);
        assert_eq!(ai_level(&w, member), 3);
        assert!(updated(&w, near) && !updated(&w, far));
        // The band adds 2 (0) or 1 (2) and is handed at once to the level.
        set_band(&mut w, near, Some(0));
        assert_eq!(ai_level(&w, near), 3);
        set_band(&mut w, near, Some(2));
        assert_eq!(ai_level(&w, near), 2);
        set_band(&mut w, near, Some(3));
        assert_eq!(ai_level(&w, near), 1);
        // Combat comes before the party and the area tests: a member 2..4, a creature of another area not -1.
        call(&mut w, hero, SET_COMBAT_STATE, &[O(member), I(1)]);
        assert_eq!(ai_level(&w, member), 2);
        set_band(&mut w, member, Some(0));
        assert_eq!(ai_level(&w, member), 4);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(far), I(1)]);
        assert_eq!(ai_level(&w, far), 2);
        // Out of combat again, band 0: 1 + 2.
        call(&mut w, hero, SET_COMBAT_STATE, &[O(near), I(0)]);
        set_band(&mut w, near, Some(0));
        assert_eq!(call(&mut w, hero, GET_AI_LEVEL, &[O(near)]), [I(3)]);
        // A pin holds against the events, -1 chooses again.
        call(&mut w, hero, SET_AI_LEVEL, &[O(near), I(0)]);
        set_band(&mut w, near, Some(2));
        assert_eq!(ai_level(&w, near), 0);
        call(&mut w, hero, SET_AI_LEVEL, &[O(near), I(-1)]);
        assert_eq!(ai_level(&w, near), 2);
    }

    /// Fixture: a creature in the hero's area, so its AI level is 1 and the band's bonus (0x007C49B0).
    fn banded_creature(w: &mut World) -> u32 {
        let here = w.get(w.hero()).unwrap().area;
        w.add(ObjectType::Creature, "banded", "", here, Vec3::ZERO)
    }

    /// Fixture: a creature of the hero's area, alive or dead, in combat (base 2) or not (base 1), drawn at `band`'s level:
    /// None is the level -1, which the model holds for no band with no level free (0x00A5D5D0).
    fn adjusted(dead: bool, in_combat: bool, band: Option<i32>) -> i32 {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        w.set_dead_for_test(c, dead);
        if in_combat {
            w.get_mut(c).unwrap().state.insert("combat_state", 1);
        }
        if band.is_none() {
            w.get_mut(c).unwrap().unavailable_levels = crate::world::MODEL_LEVELS;
        }
        set_band(&mut w, c, band);
        chosen_ai_level(&w, c)
    }

    /// 0x007C49C8 / 0x007C49E9: a dead creature is one under its base, whatever its band (the JNZ at 0x007C49C8 jumps
    /// past the holder's slot 0x64 call at 0x007C49D3).
    #[test]
    fn adjust_ai_level_for_band_0x007c49b0_dead_is_base_less_one() {
        for band in [None, Some(0), Some(2), Some(3)] {
            assert_eq!(adjusted(true, true, band), 1, "band {band:?}");
        }
    }

    /// 0x007C49D8 -> 0x007C49E4: a living creature drawn at level 0 is two over its base.
    #[test]
    fn adjust_ai_level_for_band_0x007c49b0_level_zero_adds_two() {
        assert_eq!(adjusted(false, false, Some(0)), 3);
    }

    /// 0x007C49DA..0x007C49DF: a living creature drawn at level 2 is one over its base.
    #[test]
    fn adjust_ai_level_for_band_0x007c49b0_level_two_adds_one() {
        assert_eq!(adjusted(false, false, Some(2)), 2);
        assert_eq!(adjusted(false, true, Some(2)), 3);
    }

    /// 0x007C49DD: any other level (3, or none: -1) adds nothing.
    #[test]
    fn adjust_ai_level_for_band_0x007c49b0_other_levels_add_nothing() {
        assert_eq!(adjusted(false, false, Some(3)), 1);
        assert_eq!(adjusted(false, false, None), 1);
        assert_eq!(adjusted(false, true, Some(3)), 2);
        assert_eq!(adjusted(false, true, None), 2);
    }

    /// 0x007C49EE..0x007C49F7: a result at or under 0 is 0; a dead creature at base 1 is at 0, not -1 (which would be
    /// "never updated").
    #[test]
    fn adjust_ai_level_for_band_0x007c49b0_floors_at_zero() {
        assert_eq!(adjusted(true, false, Some(0)), 0);
        assert_eq!(adjusted(true, false, None), 0);
    }

    /// 0x007C49F9..0x007C49FF: a result of 4 or more is 4; a living creature in combat (base 2) at level 0 is at 4.
    #[test]
    fn adjust_ai_level_for_band_0x007c49b0_caps_at_four() {
        assert_eq!(adjusted(false, true, Some(0)), 4);
    }

    /// The model stores the level the band draws, not the band (0x00A5D5F0-0x00A5D61B): the band itself with no level
    /// unavailable, and the one free level of a model pinned to it.
    #[test]
    fn set_model_lod_level_0x00695e00_stores_the_level_the_band_draws() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        for b in [0, 2, 3] {
            set_band(&mut w, c, Some(b));
            assert_eq!(band(&w, c), Some(b));
        }
        let pinned = banded_creature(&mut w);
        w.get_mut(pinned).unwrap().unavailable_levels = crate::world::forced_unavailable_levels(2);
        set_band(&mut w, pinned, Some(0));
        assert_eq!(band(&w, pinned), Some(2));
        // Band 1's row is 1, 0, 2, 3 and level 1 is never free (0x00A5CB10): level 0.
        set_band(&mut w, c, Some(1));
        assert_eq!(band(&w, c), Some(0));
    }

    /// A band whose level is the one held answers 0 (0x00A5D60A), so the creature does not run UpdateAILevel
    /// (0x0069F1AC): an area written behind its back is not seen.
    #[test]
    fn set_model_lod_level_0x00695e00_a_band_of_the_level_held_changes_nothing() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        w.get_mut(c).unwrap().unavailable_levels = crate::world::forced_unavailable_levels(2);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 2);
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(3));
        assert_eq!(band(&w, c), Some(2));
        assert_eq!(ai_level(&w, c), 2);
        // The same band again, with no level unavailable.
        let free = banded_creature(&mut w);
        set_band(&mut w, free, Some(0));
        w.get_mut(free).unwrap().area = OTHER_AREA;
        set_band(&mut w, free, Some(0));
        assert_eq!(ai_level(&w, free), 3);
    }

    /// A band of another level answers 1 (0x00A5D628) and the creature runs UpdateAILevel at once (0x0069F1BA), whose
    /// bonus is the new level's: also where the band is the same and the levels unavailable are others.
    #[test]
    fn set_model_lod_level_0x00695e00_a_changed_level_runs_update_ai_level() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        set_band(&mut w, c, Some(2));
        assert_eq!(ai_level(&w, c), 2);
        set_band(&mut w, c, Some(3));
        assert_eq!(ai_level(&w, c), 1);
        w.get_mut(c).unwrap().unavailable_levels = crate::world::forced_unavailable_levels(0);
        set_band(&mut w, c, Some(3));
        assert_eq!(band(&w, c), Some(0));
        assert_eq!(ai_level(&w, c), 3);
    }

    /// With every level unavailable the row's loop ends with the band kept (0x00A5D5FE-0x00A5D606): the band is stored.
    #[test]
    fn set_model_lod_level_0x00695e00_no_level_free_stores_the_band() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        w.get_mut(c).unwrap().unavailable_levels = crate::world::MODEL_LEVELS;
        for b in [3, 2, 1, 0] {
            set_band(&mut w, c, Some(b));
            assert_eq!(band(&w, c), Some(b));
        }
    }

    /// No band (-1) is band 0's row (`LodManager::LevelOrderRow` 0x00617024): the model takes band 0's first free level and,
    /// that being another than the one held, the creature runs UpdateAILevel with its bonus (0x00A5D628).
    #[test]
    fn lod_level_from_band_0x00a5d5d0_no_band_stores_band_0s_level() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, None);
        assert_eq!(band(&w, c), Some(0));
        assert_eq!(ai_level(&w, c), 3);
        let pinned = banded_creature(&mut w);
        w.get_mut(pinned).unwrap().unavailable_levels = crate::world::forced_unavailable_levels(3);
        set_band(&mut w, pinned, None);
        assert_eq!(band(&w, pinned), Some(3));
        assert_eq!(ai_level(&w, pinned), 1);
    }

    /// No band with every level unavailable keeps the band -1 as the level (0x00A5D606): another than a level held, so it
    /// is stored and UpdateAILevel runs with no bonus; the same -1 again is the level held and changes nothing (0x00A5D630).
    #[test]
    fn lod_level_from_band_0x00a5d5d0_no_band_with_no_level_free_is_level_minus_1() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        w.get_mut(c).unwrap().unavailable_levels = crate::world::MODEL_LEVELS;
        set_band(&mut w, c, None);
        assert_eq!(band(&w, c), None);
        assert_eq!(ai_level(&w, c), 1);
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, None);
        assert_eq!(ai_level(&w, c), 1);
    }

    /// `CCCreature::SetModelLodLevel` (0x0069F180) hands the band to `CCObject::SetModelLodLevel` (CALL 0x00695E00 at
    /// 0x0069F1A5): the creature keeps the level the band's row draws, a pinned model its one free level.
    #[test]
    fn set_model_lod_level_0x0069f180_stores_the_level_the_band_draws() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(3));
        assert_eq!(band(&w, c), Some(3));
        let pinned = banded_creature(&mut w);
        w.get_mut(pinned).unwrap().unavailable_levels = crate::world::forced_unavailable_levels(3);
        set_band(&mut w, pinned, Some(0));
        assert_eq!(band(&w, pinned), Some(3));
    }

    /// 0x0069F1AE-0x0069F1BA: a changed level runs slot 0x154, `UpdateAILevel`, at once: the creature's level is chosen
    /// again with the new band's bonus (band 0 +2, band 2 +1, band 3 none) and anything else that changed since.
    #[test]
    fn set_model_lod_level_0x0069f180_a_changed_level_runs_update_ai_level() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(2));
        assert_eq!(ai_level(&w, c), 2);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        set_band(&mut w, c, Some(3));
        assert_eq!(ai_level(&w, c), 1);
        // The area written behind the engine's back is seen at the next change of level.
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), -1);
    }

    /// The JZ at 0x0069F1AE: the same band again leaves the level held, so no `UpdateAILevel` runs and the creature's level
    /// stays as it was, though its area changed.
    #[test]
    fn set_model_lod_level_0x0069f180_the_level_held_runs_no_update() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(2));
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(2));
        assert_eq!(band(&w, c), Some(2));
        assert_eq!(ai_level(&w, c), 2);
    }

    /// Bands 0 and 1 both draw level 0 (band 1's row is 1, 0, 2, 3 and level 1 is never free): the second is no change of
    /// level, so no `UpdateAILevel` (0x0069F1AE).
    #[test]
    fn set_model_lod_level_0x0069f180_two_bands_of_one_level_are_no_change() {
        let mut w = World::default();
        let c = banded_creature(&mut w);
        set_band(&mut w, c, Some(0));
        assert_eq!(ai_level(&w, c), 3);
        w.get_mut(c).unwrap().area = OTHER_AREA;
        set_band(&mut w, c, Some(1));
        assert_eq!(band(&w, c), Some(0));
        assert_eq!(ai_level(&w, c), 3);
    }

    /// Only a creature's slot 0x144 is `CCCreature::SetModelLodLevel`: a placeable handed a band keeps none and its level is
    /// not chosen again here.
    #[test]
    fn set_model_lod_level_0x0069f180_is_a_creatures_only() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let before = held_ai_level(&w, p);
        set_band(&mut w, p, Some(0));
        assert_eq!(band(&w, p), None);
        assert_eq!(held_ai_level(&w, p), before);
    }

    /// The level is stored and changes only where the engine runs UpdateAILevel: a state written behind its back is not
    /// seen until one of them.
    #[test]
    fn the_stored_level_changes_at_the_events() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert_eq!(ai_level(&w, c), 1);
        w.get_mut(c).unwrap().area = OTHER_AREA;
        assert_eq!(ai_level(&w, c), 1);
        update_ai_level(&mut w, c);
        assert_eq!(ai_level(&w, c), -1);
    }

    /// `CCPlaceable::UpdateAILevel` (0x0074D840), run from `SetLocation` (0x00697042): a placeable in the controlled creature's area
    /// is at level 1 (the answer the CALL at 0x0074D8AE hands `ForScript_SetAILevel`), one in another area at 0, one a script pinned
    /// stays.
    #[test]
    fn a_placeable_takes_the_level_update_ai_level_chooses() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let plate = w.add(ObjectType::Placeable, "plate", "", here, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 1);
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(w.get(plate).unwrap().state.get("ai_level"), Some(&1));
        w.get_mut(plate).unwrap().area = OTHER_AREA;
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(w.get(plate).unwrap().state.get("ai_level"), Some(&0));
        w.get_mut(plate).unwrap().state.insert(AI_LOCK, 1);
        w.get_mut(plate).unwrap().area = here;
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(w.get(plate).unwrap().state.get("ai_level"), Some(&0));
    }

    /// `CCPlaceable::UpdateAILevel` (0x0074D840): a dead placeable (`ForScript_IsDead` 0x00695300, health at or below 0; the
    /// JNZ at 0x0074D879) in the controlled creature's area is at level 0, not 1.
    #[test]
    fn update_ai_level_0x0074d840_a_dead_placeable_in_the_controlled_area_is_at_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let plate = w.add(ObjectType::Placeable, "plate", "", here, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 0);
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(held_ai_level(&w, plate), 0);
    }

    /// `CCPlaceable::UpdateAILevel` (0x0074D840): an inactive placeable (IsActive false, 0x0074D86C) keeps the -1 set at
    /// 0x0074D847, alive and in the controlled creature's area though it is; `ForScript_SetAILevel` takes it off its level.
    #[test]
    fn update_ai_level_0x0074d840_an_inactive_placeable_is_at_minus_1() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let plate = w.add(ObjectType::Placeable, "plate", "", here, Vec3::ZERO);
        w.get_mut(plate).unwrap().state.insert("health", 1);
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(held_ai_level(&w, plate), 1);
        w.get_mut(plate).unwrap().active = false;
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(held_ai_level(&w, plate), -1);
    }

    /// `CCPlaceable::UpdateAILevel` (0x0074D840) is a placeable's own: `GetPlaceableById` of the object's id must give the
    /// object back (0x0074D85B), so a creature handed to it keeps the level it holds.
    #[test]
    fn update_ai_level_0x0074d840_leaves_anything_but_a_placeable() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", OTHER_AREA, Vec3::ZERO);
        let before = w.get(c).unwrap().state.get("ai_level").copied();
        crate::world::objects::placeables::update_ai_level(&mut w, c);
        assert_eq!(w.get(c).unwrap().state.get("ai_level").copied(), before);
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60): a creature (slot 0x10 non-null) with nobody controlled
    /// (`GetControlledCreature` 0x005D5CC0 null) is wholly there, 1, though asked hidden.
    #[test]
    fn get_fade_target_alpha_0x00695a60_a_creature_with_nobody_controlled_is_1() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.party_state.selection.clear();
        set_visibility_target(&mut w, c, false);
        assert_eq!(get_fade_target_alpha(&w, c), 1.0);
        set_visibility_target(&mut w, c, true);
        assert_eq!(get_fade_target_alpha(&w, c), 1.0);
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60) with someone controlled: an object asked shown (+0x18D 1, `JZ` at
    /// 0x00695A88) goes toward 1, a creature as a placeable.
    #[test]
    fn get_fade_target_alpha_0x00695a60_shown_is_1() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        for o in [c, p] {
            set_visibility_target(&mut w, o, true);
            assert_eq!(get_fade_target_alpha(&w, o), 1.0);
        }
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60) with someone controlled: an object asked hidden (+0x18D not 1) goes
    /// toward 0 (`FLDZ` at 0x00695A8A), a creature as a placeable.
    #[test]
    fn get_fade_target_alpha_0x00695a60_hidden_with_someone_controlled_is_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        for o in [c, p] {
            set_visibility_target(&mut w, o, false);
            assert_eq!(get_fade_target_alpha(&w, o), 0.0);
        }
    }

    /// `CCObject::GetFadeTargetAlpha` (0x00695A60): an object that is not a creature (slot 0x10 null, `JZ` at 0x00695A6C)
    /// never asks who is controlled: with nobody controlled its target is still 1 shown and 0 hidden.
    #[test]
    fn get_fade_target_alpha_0x00695a60_a_placeable_ignores_who_is_controlled() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        w.party_state.selection.clear();
        set_visibility_target(&mut w, p, false);
        assert_eq!(get_fade_target_alpha(&w, p), 0.0);
        set_visibility_target(&mut w, p, true);
        assert_eq!(get_fade_target_alpha(&w, p), 1.0);
    }

    /// `CCObject::SetVisibilityImmediate` (0x00695C20) takes its alpha from `GetFadeTargetAlpha` (0x00695A60, CALL at
    /// 0x00695C53): a creature hidden at once with nobody controlled is left at 1, a placeable at 0.
    #[test]
    fn set_visibility_immediate_0x00695c20_takes_the_fade_target() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        w.party_state.selection.clear();
        for o in [c, p] {
            set_visibility_target(&mut w, o, false);
            set_visibility_immediate(&mut w, o, false);
        }
        assert_eq!(scene_alpha(&w, c), 1.0);
        assert_eq!(scene_alpha(&w, p), 0.0);
    }

    /// `CCObject::RequestAILevelUpdate` (0x00695170) on a creature runs its slot 0x154 (`CALL EDX` at 0x00695178),
    /// `CCCreature::UpdateAILevel` 0x006A53E0: a creature of the controlled creature's area, no band, takes level 1.
    #[test]
    fn request_ai_level_update_0x00695170_a_creature_takes_its_chosen_level() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("ai_level", 3);
        request_ai_level_update(&mut w, c);
        assert_eq!(ai_level(&w, c), 1);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
    }

    /// `CCObject::RequestAILevelUpdate` (0x00695170) on a placeable runs `CCPlaceable::UpdateAILevel` 0x0074D840: 1 in the
    /// controlled creature's area, 0 in another, a script's lock (+0x2B4) kept.
    #[test]
    fn request_ai_level_update_0x00695170_a_placeable_takes_1_here_and_0_elsewhere() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("health", 1);
        w.get_mut(p).unwrap().state.insert("ai_level", 0);
        request_ai_level_update(&mut w, p);
        assert_eq!(held_ai_level(&w, p), 1);
        w.get_mut(p).unwrap().area = OTHER_AREA;
        request_ai_level_update(&mut w, p);
        assert_eq!(held_ai_level(&w, p), 0);
        w.get_mut(p).unwrap().state.insert(AI_LOCK, 1);
        w.get_mut(p).unwrap().area = here;
        request_ai_level_update(&mut w, p);
        assert_eq!(held_ai_level(&w, p), 0, "the lock holds");
    }

    /// `CCObject::RequestAILevelUpdate` (0x00695170) on any other object: its slot 0x154 is `Stub::NoOp` (0x005BDCF0),
    /// so a trigger keeps its level and no list changes.
    #[test]
    fn request_ai_level_update_0x00695170_another_object_changes_nothing() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let t = w.add(ObjectType::Trigger, "t", "", here, Vec3::ZERO);
        w.get_mut(t).unwrap().state.insert("ai_level", 2);
        let before = all_lists(&w);
        request_ai_level_update(&mut w, t);
        assert_eq!(held_ai_level(&w, t), 2);
        assert_eq!(all_lists(&w), before);
    }

    /// `CCArea::SetCurrent` (0x006880E0) asks each object of the area through slot 0xA4 (`RequestAILevelUpdate`
    /// 0x00695170): the area's placeable has its level chosen again as well as its creature.
    #[test]
    fn set_current_0x006880e0_updates_the_areas_placeables_too() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("health", 1);
        w.get_mut(p).unwrap().state.insert("ai_level", 0);
        w.get_mut(c).unwrap().state.insert("ai_level", 3);
        set_current(&mut w, here);
        assert_eq!(held_ai_level(&w, p), 1);
        assert_eq!(ai_level(&w, c), 1);
    }

    /// `CCObject::RequestAILevelUpdate` (0x00695170) reads nothing of its argument (`RET 0x4`), so `CCArea::SetCurrent`
    /// (0x006880E0) does the same for the new area's `true` and the old one's `false`: asking an area again changes nothing.
    #[test]
    fn request_ai_level_update_0x00695170_the_flag_makes_no_difference() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("health", 1);
        set_current(&mut w, here);
        let once = (held_ai_level(&w, p), ai_level(&w, c), all_lists(&w));
        set_current(&mut w, here);
        assert_eq!((held_ai_level(&w, p), ai_level(&w, c), all_lists(&w)), once);
    }

    /// A script's pin (`SetAILevel`, 0x00659E40) holds the first level set until a -1: a second pin is ignored, a level
    /// outside 0..=4 stores nothing but still locks, and the engine's own updates keep out (0x0064B480).
    #[test]
    fn a_pinned_level_holds_until_unpinned() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        set_ai_level(&mut w, c, 0);
        set_ai_level(&mut w, c, 4);
        assert_eq!(ai_level(&w, c), 0);
        update_ai_level(&mut w, c);
        assert_eq!(ai_level(&w, c), 0);
        set_ai_level(&mut w, c, -1);
        assert_eq!(ai_level(&w, c), 1);
        set_ai_level(&mut w, c, 9);
        assert_eq!(ai_level(&w, c), 1);
        update_ai_level(&mut w, c);
        assert_eq!(ai_level(&w, c), 1);
    }

    /// `LodManager::SetBandEdge` (0x00616FF0) stores a band's outer edge as its edge plus the double 0.5 (0x00AE70F8, `FADD`
    /// at 0x0061700A): from the edge up to, not at, edge + 0.5 a creature in that band or the next keeps it, and any other
    /// takes the band; at edge + 0.5 the window is over.
    #[test]
    fn set_band_edge_0x00616ff0_puts_the_outer_edge_half_a_metre_out() {
        // Band 2's window, 29 to 29.5 m: band 2 or 3 kept, band 0 taking 2.
        assert_eq!(band_of(29.0, Some(3), false), 3);
        assert_eq!(band_of(29.4, Some(2), false), 2);
        assert_eq!(band_of(29.2, Some(3), false), 3);
        assert_eq!(band_of(29.2, Some(0), false), 2);
        assert_eq!(band_of(28.9, Some(3), false), 2);
        // At the outer edge the window is over.
        assert_eq!(band_of(10.5, Some(0), false), 2);
        assert_eq!(band_of(29.5, Some(2), false), 3);
    }

    /// Band 2's edge outside a cutscene is 29 m (`GameMode::SetLodBandEdges` 0x006942E0, 0x00B0EB3C for band 2), so past its
    /// outer edge, 29.5 m, an object is in band 3 whatever band it had.
    #[test]
    fn set_band_edge_0x00616ff0_band_two_ends_at_29_and_a_half_metres() {
        assert_eq!(band_of(29.4, None, false), 2);
        assert_eq!(band_of(29.5, None, false), 3);
        assert_eq!(band_of(29.6, Some(2), false), 3);
        assert_eq!(band_of(1000.0, None, false), 3);
    }

    /// Band 0's edge outside a cutscene is 10 m (0x00AE72F8, `GameMode::SetLodBandEdges` 0x006942F7): under it band 0, and in
    /// 10 to 10.5 m a creature in band 0 or 1 keeps it and any other takes band 0; at 10.5 m it is past.
    #[test]
    fn set_band_edge_0x00616ff0_band_zero_ends_at_10_metres() {
        assert_eq!(band_of(9.9, None, false), 0);
        assert_eq!(band_of(9.9, Some(2), false), 0);
        assert_eq!(band_of(10.0, None, false), 0);
        assert_eq!(band_of(10.4, Some(0), false), 0);
        assert_eq!(band_of(10.2, Some(2), false), 0);
        assert_eq!(band_of(10.2, Some(1), false), 1);
        assert_eq!(band_of(10.5, None, false), 2);
    }

    /// Band 1's edge is 0 (`FLDZ` at 0x006942FC and 0x00691E92), its outer edge 0.5: no distance is under it, and its window
    /// [0, 0.5) is inside band 0's, which is tested first, so a creature that close is in band 0, a band-1 one too.
    #[test]
    fn set_band_edge_0x00616ff0_band_one_has_the_edge_zero() {
        assert_eq!(band_of(0.0, None, false), 0);
        assert_eq!(band_of(0.2, Some(1), false), 0);
        assert_eq!(band_of(0.2, Some(1), true), 0);
    }

    /// In a cutscene the edges are 19 m and 39 m (`GameModeCutscene::SetLodBandEdges` 0x00691E70: 0x00B0E6B4, 0x00B0E6B0), so
    /// the outer edges are 19.5 m and 39.5 m.
    #[test]
    fn set_band_edge_0x00616ff0_a_cutscenes_edges_are_19_and_39_metres() {
        assert_eq!(band_of(18.0, None, true), 0);
        assert_eq!(band_of(19.2, Some(2), true), 0);
        assert_eq!(band_of(19.5, None, true), 2);
        assert_eq!(band_of(38.0, None, true), 2);
        assert_eq!(band_of(39.2, Some(3), true), 3);
        assert_eq!(band_of(39.4, None, true), 2);
        assert_eq!(band_of(39.5, None, true), 3);
    }

    /// `CCCreature::SetVisible` (0x006AA890): the equipped items' effects are taken off on a hide (`SetEquippedItemsEffectsActive(false)`,
    /// CALL at 0x006AA8D6) and applied again on a show, after the creature's own apply; no change, no request.
    #[test]
    fn hiding_and_showing_a_creature_asks_for_its_equipped_items_effects_to_be_taken_off_and_applied() {
        let mut w = World::default();
        let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().equipped.insert(3, item);
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert_eq!(w.effects_requests, [(item, HolderEffects::Remove)]);
        w.effects_requests.clear();
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(
            w.effects_requests,
            [(c, HolderEffects::Apply), (item, HolderEffects::Apply)]
        );
        w.effects_requests.clear();
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.effects_requests.is_empty());
    }

    /// A creature of the hero's area, shown as it starts, in a mode whose changes fade.
    fn creature_in_explore() -> (World, u32) {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        (w, c)
    }

    /// `CCCreature::SetVisible` (0x006AA890): an argument equal to the visible byte returns at once (`CMP BL,[ESI+0x1AC]` / `JZ`
    /// at 0x006AA898): no throttle store, no equipped items' request, the byte +0xAA4 as it was, shown or hidden alike.
    #[test]
    fn set_visible_0x006aa890_changes_nothing_when_the_visible_byte_is_as_asked() {
        let (mut w, c) = creature_in_explore();
        let item = w.add(ObjectType::Item, "i", "", w.get(c).unwrap().area, Vec3::ZERO);
        w.get_mut(c).unwrap().equipped.insert(3, item);
        assert!(controller_drawn(&w, c), "fixture: a creature starts shown");
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.visible_changed.is_empty() && w.effects_requests.is_empty());
        assert!(controller_drawn(&w, c));
        set_visible(&mut w, c, false, 0.0, 0.0);
        w.visible_changed.clear();
        w.effects_requests.clear();
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(w.visible_changed.is_empty() && w.effects_requests.is_empty());
        assert!(!controller_drawn(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) runs the object's own `SetVisible` first (CALL 0x0069A950 at 0x006AA8A1): the
    /// visible byte follows the argument, and in explore a hide fades, the model drawn until its half second has run.
    #[test]
    fn set_visible_0x006aa890_runs_the_objects_own_set_visible() {
        let (mut w, c) = creature_in_explore();
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(!w.get(c).unwrap().scene.shown());
        assert!(drawn(&w, c), "the hide's fade has begun, not ended");
        tick_scene(&mut w, 1.0, 1.0);
        tick_scene(&mut w, 1.0, 1.0);
        assert!(!drawn(&w, c));
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.get(c).unwrap().scene.shown() && drawn(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) updates the AI level through slot 0x154 (`UpdateAILevel` 0x006A53E0, `CALL EDX` at
    /// 0x006AA8CA) on a change: a level left stale is the one `UpdateAILevel` chooses after a hide and after a show.
    #[test]
    fn set_visible_0x006aa890_updates_the_ai_level() {
        let (mut w, c) = creature_in_explore();
        for_script_set_ai_level(&mut w, c, AI_CONTROLLED);
        assert_ne!(
            chosen_ai_level(&w, c),
            AI_CONTROLLED,
            "fixture: not the controlled creature"
        );
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
        for_script_set_ai_level(&mut w, c, AI_CONTROLLED);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
    }

    /// `CCCreature::SetVisible` (0x006AA890) stores its argument in the byte +0xAA4 last (0x006AA8E2): a hide clears it at
    /// once, while the hide's fade still has the model drawn, so the creature's clip events are dropped from the hide on
    /// (`MovementController::OnAnimEvent` 0x00A631F2); a show sets it again.
    #[test]
    fn set_visible_0x006aa890_stores_the_drawn_byte_at_the_change() {
        let (mut w, c) = creature_in_explore();
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(drawn(&w, c), "fixture: the fade still runs");
        assert!(!controller_drawn(&w, c));
        assert!(!crate::ai::movement::on_anim_event(&w, c));
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(controller_drawn(&w, c));
        assert!(crate::ai::movement::on_anim_event(&w, c));
    }

    /// The byte +0xAA4 is `SetVisible`'s alone (0x006AA8E2): `SetVisibilityImmediate` (0x00695C20), which writes the fade's
    /// state without `SetVisible`, leaves it; and a creature gone from the world has none.
    #[test]
    fn set_visible_0x006aa890_drawn_byte_is_not_moved_by_set_visibility_immediate() {
        let (mut w, c) = creature_in_explore();
        set_visible(&mut w, c, false, 0.0, 0.0);
        set_visibility_immediate(&mut w, c, true);
        assert!(!controller_drawn(&w, c), "not drawn: SetVisible has not shown it");
        let (mut w, d) = creature_in_explore();
        set_visibility_immediate(&mut w, d, false);
        assert!(controller_drawn(&w, d), "drawn: SetVisible has not hidden it");
        w.destroy(d);
        assert!(!controller_drawn(&w, d));
    }

    /// `CCObject::SetVisible` (0x0069A950): an object shown whose area is found and which no conversation or cutscene holds has
    /// its effects applied again (CALL at 0x0069AA02); a hide, a show of an object as it is, and one the dialogue holds ask nothing.
    #[test]
    fn showing_an_object_asks_for_its_effects_to_be_applied_again_unless_the_dialogue_holds_it() {
        let mut w = World::default();
        let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(w.effects_requests.is_empty(), "a hide applies nothing");
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(w.effects_requests, [(c, HolderEffects::Apply)]);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(
            w.effects_requests,
            [(c, HolderEffects::Apply)],
            "already shown: the early return at 0x0069A95F"
        );
        w.effects_requests.clear();
        set_visible(&mut w, c, false, 0.0, 0.0);
        w.interface.game_mode = crate::gui::GameMode::Cutscene;
        w.scene_bound.insert(c);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(
            w.effects_requests.is_empty(),
            "IsObjectInDialogOrCutscene (0x005D5600) skips the apply"
        );
    }

    /// A creature far from the camera is out of the scene (so it plays no animation and raises no event) once its half-second
    /// fade is over, nearer or fighting a party member under 60 m it stays in, and the show distance follows the graphics detail
    /// (`LodManager::PutInBand` 0x006184E0, `SetGraphicsDetailLevel` 0x00458EB0).
    #[test]
    fn a_creature_far_from_the_camera_fades_out_of_the_scene_unless_fighting_the_party() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert!(in_scene(&w, c));
        // The detail picks the distance: 40 m is shown at the top level and not at the lowest.
        w.interface.creature_show_distance = creature_show_distance(3);
        assert!(shown_at(&w, c, 40.0));
        w.interface.creature_show_distance = creature_show_distance(0);
        assert!(!shown_at(&w, c, 40.0));
        // Hidden, it is still in the scene while it fades, and out after the half second; the time out is counted.
        set_visible(&mut w, c, false, 0.0, 0.0);
        tick_scene(&mut w, 0.3, 0.3);
        assert!(in_scene(&w, c));
        tick_scene(&mut w, 0.3, 0.3);
        assert!(!in_scene(&w, c));
        tick_scene(&mut w, 1.0, 1.0);
        assert!((away(&w, c) - 1.1).abs() < 1e-4, "{}", away(&w, c));
        // Shown again it is back in the scene at once.
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(in_scene(&w, c));
        // Under 60 m and fighting a party member, it is shown at any detail; with no target, not.
        w.get_mut(c).unwrap().creature.attack_target = Some(hero);
        assert!(shown_at(&w, c, 59.0) && !shown_at(&w, c, 61.0));
        w.get_mut(c).unwrap().creature.attack_target = None;
        assert!(!shown_at(&w, c, 59.0));
        // One bound to the conversation running is the pass's to leave as it was; not while its conversation is being
        // deleted (`Conversation::HasParticipant` answers false then).
        w.scene_bound.insert(c);
        w.interface.game_mode = crate::gui::GameMode::Dialog;
        assert!(w.object_in_dialog_or_cutscene(c));
        w.conversation_ending = true;
        assert!(!w.object_in_dialog_or_cutscene(c));
    }

    /// SetGraphicsDetailLevel 0x00458EB0: `g_creatureShowDistance` (0x00BFD440) is 30 m at level 0, 35 at 1, 60 at 3 and
    /// 50 at the rest, and `LodManager::PutInBand` (0x006184E0) shows a creature nearer than it, whatever level it holds now.
    #[test]
    fn set_graphics_detail_level_0x00458eb0_sets_the_creature_show_distance_by_the_level() {
        // 0x00458FC0, 0x00458F81, 0x00458F54 and 0x00458F20: the distance stored at 0x00459042.
        assert_eq!(creature_show_distance(0), 30.0);
        assert_eq!(creature_show_distance(1), 35.0);
        assert_eq!(creature_show_distance(2), 50.0);
        assert_eq!(creature_show_distance(3), 60.0);
        // A level changed in play: a creature at 40 m is shown at 3 and not once the distance is level 1's.
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert_eq!(w.interface.creature_show_distance, creature_show_distance(3));
        assert!(shown_at(&w, c, 40.0));
        w.interface.creature_show_distance = creature_show_distance(1);
        assert!(!shown_at(&w, c, 40.0) && shown_at(&w, c, 34.0));
    }

    /// A far fight between two creatures of no party is not kept animated: the show distance's exception is for a
    /// creature whose attack target is in the active party (`LodManager::PutInBand` 0x006184E0 at 0x0061862D: `IsInParty`
    /// of the combat data's target, 0x00631830), so out of the camera's show distance such a pair is out of the scene, and
    /// with it every swing's impact event (`CCCreature::OnAnimationEvent` 0x006C0BF0 is the only way a blow is raised,
    /// `OnAnimEventAttackImpact` -> 0x006A6230 -> 0x006A6080).
    #[test]
    fn a_far_fight_between_creatures_of_no_party_is_out_of_the_scene() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", here, Vec3::ZERO);
        w.interface.creature_show_distance = creature_show_distance(0);
        w.get_mut(a).unwrap().creature.attack_target = Some(b);
        w.get_mut(b).unwrap().creature.attack_target = Some(a);
        assert!(!shown_at(&w, a, 40.0) && !shown_at(&w, b, 40.0));
        // The same distance against the party keeps it in.
        w.get_mut(a).unwrap().creature.attack_target = Some(hero);
        assert!(shown_at(&w, a, 40.0));
        // Hidden, it is out of the scene once the fade is over and counts the time away.
        let shown = shown_at(&w, b, 40.0);
        set_visible(&mut w, b, shown, 0.0, 0.0);
        tick_scene(&mut w, 0.6, 0.6);
        assert!(!in_scene(&w, b) && away(&w, b) > 0.0);
    }

    /// `UpdateFade` (0x00695A90) runs its branches past the state test whatever the frame's whole milliseconds
    /// (0x00695B45): a hidden object whose alpha has reached its target settles (the state set, slot 0x108 called) on a
    /// frame of no millisecond, the alpha moving by nothing.
    #[test]
    fn update_fade_0x00695a90_settles_on_a_frame_of_no_millisecond() {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        set_visibility_immediate(&mut w, p, true);
        set_visible(&mut w, p, true, 0.0, 0.0);
        set_visible(&mut w, p, false, 0.0, 0.0);
        /// Fixture: a frame longer than the fade's half second.
        const PAST_THE_FADE: f32 = 0.6;
        // A frame past the fade: the alpha is at its target, the settle (UnregisterObject) still to come.
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        let scene = |w: &World| w.get(p).unwrap().scene;
        assert!(scene(&w).alpha == 0.0 && !scene(&w).settled);
        tick_scene(&mut w, 0.0, 0.0);
        assert!(scene(&w).settled, "a zero-ms frame settles it");
    }

    /// A world in a fading mode with `n` placeables, each shown and on `ClientAIMaster`'s list, for the flush's tests.
    fn listed_placeables(n: usize) -> (World, Vec<u32>) {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let ids: Vec<u32> = (0..n)
            .map(|i| {
                let p = w.add(ObjectType::Placeable, &format!("p{i}"), "", here, Vec3::ZERO);
                set_visibility_immediate(&mut w, p, true);
                set_visible(&mut w, p, true, 0.0, 0.0);
                p
            })
            .collect();
        for &p in &ids {
            assert!(w.visible_order().contains(&p), "fixture: listed");
        }
        (w, ids)
    }

    /// A frame longer than the fade's half second (`UpdateFade` 0x00695A90, 500 ms): a hidden placeable ends its fade in it.
    const PAST_THE_FADE: f32 = 0.6;

    /// `ClientAIMaster::AddObject` (0x00649BE0) appends the shown object's id at the list's end (push_back at 0x00649C10),
    /// after those already on it.
    #[test]
    fn add_object_0x00649be0_appends_at_the_end() {
        let (mut w, ids) = listed_placeables(2);
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        set_visibility_immediate(&mut w, p, true);
        set_visible(&mut w, p, true, 0.0, 0.0);
        let order = w.visible_order();
        assert_eq!(order.last(), Some(&p));
        let at = |o: u32| order.iter().position(|&v| v == o);
        assert!(at(ids[0]) < at(ids[1]) && at(ids[1]) < at(p));
    }

    /// `SetVisible` (0x0069A950) calls `AddObject` only while the registered byte (+0x431) is clear (0x0069A991): an object
    /// shown again while listed is not appended a second time, and keeps its place.
    #[test]
    fn add_object_0x00649be0_lists_an_object_once() {
        let (mut w, ids) = listed_placeables(2);
        let before = w.visible_order().to_vec();
        for _ in 0..3 {
            set_visible(&mut w, ids[0], true, 0.0, 0.0);
        }
        assert_eq!(w.visible_order(), before.as_slice());
        assert_eq!(w.visible_order().iter().filter(|&&v| v == ids[0]).count(), 1);
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80): an object whose fade-out ends in the client pass
    /// (`UpdateFade` 0x00695A90 -> `UnregisterObject` 0x00649C30, held while +0x5C is set) is off the id list once the pass
    /// is over (the flush's `ListRemoveValue` 0x00745230, CALL at 0x00649CBB).
    #[test]
    fn flush_deferred_removals_0x00649c80_takes_the_faded_object_off_the_list() {
        let (mut w, ids) = listed_placeables(1);
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        assert!(w.visible_order().contains(&ids[0]), "still fading: still listed");
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        assert!(!w.visible_order().contains(&ids[0]));
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) removes the held ids by value (`ListRemoveValue` 0x00745230):
    /// the objects still listed keep their places in registration order.
    #[test]
    fn flush_deferred_removals_0x00649c80_keeps_the_rest_of_the_list_in_order() {
        let (mut w, ids) = listed_placeables(3);
        let before = w.visible_order().to_vec();
        set_visible(&mut w, ids[1], false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        let expected: Vec<u32> = before.into_iter().filter(|&v| v != ids[1]).collect();
        assert_eq!(w.visible_order(), expected.as_slice());
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) runs over every held id (EDI from 0 to the vector's count,
    /// 0x00649C9C-0x00649CA1, stepping at 0x00649CC0): several objects faded out in one pass all leave the list.
    #[test]
    fn flush_deferred_removals_0x00649c80_removes_every_object_held_in_a_pass() {
        let (mut w, ids) = listed_placeables(4);
        for &p in &ids[..3] {
            set_visible(&mut w, p, false, 0.0, 0.0);
        }
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        for &p in &ids[..3] {
            assert!(!w.visible_order().contains(&p), "{p} off");
        }
        assert!(w.visible_order().contains(&ids[3]), "the one not hidden stays");
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) empties the held removals after it (FUN_005198d0(0),
    /// CALL at 0x00649CDB): an object faded out and then shown again is put back on the list once, at its end, and later
    /// passes do not take it off again.
    #[test]
    fn flush_deferred_removals_0x00649c80_holds_nothing_for_a_later_pass() {
        let (mut w, ids) = listed_placeables(2);
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        assert!(!w.visible_order().contains(&ids[0]));
        set_visible(&mut w, ids[0], true, 0.0, 0.0);
        for _ in 0..3 {
            tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        }
        let order = w.visible_order();
        assert_eq!(order.iter().filter(|&&v| v == ids[0]).count(), 1, "listed once");
        assert_eq!(
            order.last(),
            Some(&ids[0]),
            "appended at the end (AddObject 0x00649BE0)"
        );
        assert!(order.contains(&ids[1]));
    }

    /// `ClientAIMaster::FlushDeferredRemovals` (0x00649C80) with nothing held (+0x20 null, `JZ` at 0x00649C95, or no element)
    /// changes nothing on the list: a pass with no fade ending keeps it as it was.
    #[test]
    fn flush_deferred_removals_0x00649c80_with_nothing_held_changes_nothing() {
        let (mut w, _) = listed_placeables(3);
        let before = w.visible_order().to_vec();
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert_eq!(w.visible_order(), before.as_slice());
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) outside the client pass (+0x5C clear, `JZ` at 0x00649C47) takes the
    /// id off the list at once (`ListRemoveValue` 0x00745230, CALL at 0x00649C66): `SetVisible(0)` in a mode that does not
    /// fade unregisters the object in the call (0x0069AA42), with no frame passing.
    #[test]
    fn unregister_object_0x00649c30_outside_the_pass_removes_at_once() {
        let (mut w, ids) = listed_placeables(2);
        w.interface.game_mode = crate::gui::GameMode::Gui;
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        assert!(!w.visible_order().contains(&ids[0]));
        assert!(!client_listed(&w, ids[0]));
        assert!(w.visible_order().contains(&ids[1]));
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) removes by value (`ListRemoveValue` 0x00745230 -> 0x00744D50): the
    /// ids before and after the one taken off keep their order.
    #[test]
    fn unregister_object_0x00649c30_keeps_the_rest_in_order() {
        let (mut w, ids) = listed_placeables(3);
        w.interface.game_mode = crate::gui::GameMode::Gui;
        let before = w.visible_order().to_vec();
        set_visible(&mut w, ids[1], false, 0.0, 0.0);
        let expected: Vec<u32> = before.into_iter().filter(|&v| v != ids[1]).collect();
        assert_eq!(w.visible_order(), expected.as_slice());
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) of an id not on the list (`ListRemoveValue` 0x00745230 finds
    /// nothing to remove) leaves the list as it was: an object already unregistered by a hide, then destroyed
    /// (`~CCObject` 0x0069A140 unregisters it again), changes nothing for the others.
    #[test]
    fn unregister_object_0x00649c30_of_an_unlisted_id_changes_nothing() {
        let (mut w, ids) = listed_placeables(3);
        w.interface.game_mode = crate::gui::GameMode::Gui;
        set_visible(&mut w, ids[0], false, 0.0, 0.0);
        let before = w.visible_order().to_vec();
        w.destroy(ids[0]);
        assert_eq!(w.visible_order(), before.as_slice());
    }

    /// `ClientAIMaster::UnregisterObject` (0x00649C30) of a listed object that is destroyed (`~CCObject` 0x0069A140)
    /// takes it off the list, the rest kept in order.
    #[test]
    fn unregister_object_0x00649c30_from_the_destructor_removes_the_object() {
        let (mut w, ids) = listed_placeables(3);
        w.destroy(ids[1]);
        let order: Vec<u32> = w.visible_order().iter().copied().filter(|v| ids.contains(v)).collect();
        assert_eq!(order, [ids[0], ids[2]]);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240): the delta's seconds times the double 1000.0 (0x00AEBC00), truncated
    /// to whole milliseconds (`_ftol2_sse` 0x008E34F0).
    #[test]
    fn get_delta_milliseconds_0x004cb240_truncates_to_whole_milliseconds() {
        assert_eq!(get_delta_milliseconds(0.0169), 16);
        assert_eq!(get_delta_milliseconds(0.25), 250);
        assert_eq!(get_delta_milliseconds(1.9999), 1999);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240) multiplies the float by the double 1000.0 on the x87 stack (`FLD float`,
    /// `FMUL double`, 0x004CB240-0x004CB243), the product not rounded to a float: the largest float below each whole
    /// millisecond's seconds is the millisecond before, even where its product rounded to a float would be the millisecond.
    #[test]
    fn get_delta_milliseconds_0x004cb240_takes_the_product_unrounded() {
        let mut rounds_up_as_a_float = 0;
        for ms in 1..200 {
            // The largest float whose exact product is below `ms`.
            let mut x = (f64::from(ms) / MS_PER_SECOND) as f32;
            while f64::from(x) * MS_PER_SECOND >= f64::from(ms) {
                x = f32::from_bits(x.to_bits() - 1);
            }
            assert_eq!(get_delta_milliseconds(x), ms - 1, "{x:e}");
            if x * MS_PER_SECOND as f32 >= ms as f32 {
                rounds_up_as_a_float += 1;
            }
        }
        // The fixture holds deltas a float product would round up to the next millisecond.
        assert!(rounds_up_as_a_float > 0);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240) truncates toward zero (`_ftol2_sse` 0x008E34F0): a negative delta's
    /// milliseconds are rounded up, not down.
    #[test]
    fn get_delta_milliseconds_0x004cb240_truncates_toward_zero() {
        assert_eq!(get_delta_milliseconds(-0.0015), -1);
        assert_eq!(get_delta_milliseconds(-0.0009), 0);
    }

    /// `EC::ITimer::GetDeltaMilliseconds` (0x004CB240) of no delta is no millisecond.
    #[test]
    fn get_delta_milliseconds_0x004cb240_of_no_delta_is_zero() {
        assert_eq!(get_delta_milliseconds(0.0), 0);
    }

    /// `UpdateFade` (0x00695A90) moves the alpha by the render timer's whole milliseconds (`GetDeltaMilliseconds`
    /// 0x004CB240, CALL at 0x00695AC2) over 500 (0x00695B8B-0x00695BAC): a frame of 16.9 ms fades a hidden object by 16/500.
    #[test]
    fn update_fade_0x00695a90_moves_by_the_frames_whole_milliseconds() {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        set_visibility_immediate(&mut w, p, true);
        set_visible(&mut w, p, true, 0.0, 0.0);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.0169, 0.0169);
        let alpha = w.get(p).unwrap().scene.alpha;
        assert!((alpha - (1.0 - 16.0 / 500.0)).abs() < 1e-6, "{alpha}");
    }

    /// A world in explore (where a hide fades, `SetVisible` 0x0069A950) with one placeable shown and whole.
    fn fading_world() -> (World, u32) {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        (w, p)
    }

    /// `GetAppliedFade` (0x00695140) answers the fade as it stands (`FLD [ECX + 0x194]`, `RET`): 1 shown and whole, the
    /// value partway mid-fade with no rounding, 0 faded out; the alpha effects' scale (+0x198) is not in it.
    #[test]
    fn get_applied_fade_0x00695140_answers_the_fade_as_it_stands() {
        let (mut w, p) = fading_world();
        assert_eq!(scene_alpha(&w, p), 1.0);
        w.get_mut(p).unwrap().fade_scale = 0.5;
        assert_eq!(scene_alpha(&w, p), 1.0, "the scale is not in the fade");
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.1, 0.1);
        let partway = scene_alpha(&w, p);
        assert!((partway - (1.0 - 100.0 / 500.0)).abs() < 1e-6, "{partway}");
        tick_scene(&mut w, 1.0, 1.0);
        assert_eq!(scene_alpha(&w, p), 0.0);
    }

    /// `GetAppliedFade` (0x00695140) is a read alone (one `FLD` and a `RET`): asked twice it answers the same, and the
    /// fade's state, target and listing stand as they were.
    #[test]
    fn get_applied_fade_0x00695140_changes_nothing() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.1, 0.1);
        let before = w.get(p).unwrap().scene;
        let (target, listed) = (get_fade_target_alpha(&w, p), client_listed(&w, p));
        let first = scene_alpha(&w, p);
        assert_eq!(scene_alpha(&w, p), first);
        assert_eq!(w.get(p).unwrap().scene, before);
        assert_eq!(get_fade_target_alpha(&w, p), target);
        assert_eq!(client_listed(&w, p), listed);
    }

    /// `UpdateFade` (0x00695A90) steps from what `GetAppliedFade` answers (CALL 0x00695AA9): a hide's next step takes its
    /// milliseconds over 500 off that value (0x00695B8B-0x00695BAC), and a show partway through adds them to it
    /// (0x00695AFD-0x00695B1C), not to 0 or 1.
    #[test]
    fn update_fade_0x00695a90_steps_from_the_applied_fade() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.1, 0.1);
        let from = scene_alpha(&w, p);
        tick_scene(&mut w, 0.1, 0.1);
        let down = scene_alpha(&w, p);
        assert!((down - (from - 100.0 / 500.0)).abs() < 1e-6, "{from} then {down}");
        set_visible(&mut w, p, true, 0.05, 0.05);
        let up = scene_alpha(&w, p);
        assert!((up - (down + 50.0 / 500.0)).abs() < 1e-6, "{down} then {up}");
    }

    /// A delta of seconds that `GetDeltaMilliseconds` (0x004CB240) reads as `ms` whole milliseconds: half a millisecond
    /// over, so the float's rounding cannot take it below.
    fn frame_of(ms: u32) -> f32 {
        ((f64::from(ms) + 0.5) / MS_PER_SECOND) as f32
    }

    /// `UpdateFade` (0x00695A90) does nothing to an object whose fade has settled (the state +0x18C equal to the target
    /// +0x18D, `JZ` at 0x00695AA2): one faded out stays at 0 and unlisted, one shown and whole stays at 1.
    #[test]
    fn update_fade_0x00695a90_leaves_a_settled_fade_alone() {
        let (mut w, p) = fading_world();
        let here = w.get(w.hero()).unwrap().area;
        let q = w.add(ObjectType::Placeable, "q", "", here, Vec3::ZERO);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert!(!client_listed(&w, p), "fixture: the hide's fade has ended");
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), 0.0);
        assert!(!client_listed(&w, p) && !in_scene(&w, p));
        assert_eq!(scene_alpha(&w, q), 1.0, "shown and whole: unchanged");
        assert!(client_listed(&w, q));
    }

    /// `UpdateFade` (0x00695A90) on an object asked shown whose alpha is below the target adds the frame's whole
    /// milliseconds over 500 ([`FADE_MILLISECONDS`], 0x00695AFD-0x00695B1C), in double precision and rounded to a float once
    /// (`FSTP float` at 0x00695BAE): 0.6 goes to 0.8 in a 100 ms frame.
    #[test]
    fn update_fade_0x00695a90_shown_below_the_target_steps_up() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(200), frame_of(200));
        let from = scene_alpha(&w, p);
        set_visible(&mut w, p, true, 0.0, 0.0);
        assert_eq!(scene_alpha(&w, p), from, "a frame of no millisecond moves nothing");
        tick_scene(&mut w, frame_of(100), frame_of(100));
        let expected = (f64::from(from) + 100.0 / FADE_MILLISECONDS) as f32;
        assert_eq!(scene_alpha(&w, p), expected);
    }

    /// `UpdateFade` (0x00695A90) on an object asked shown whose alpha is at or above the target sets the alpha to the target
    /// (0x00695AEA-0x00695AF1): a shown object at 1 stays at 1 frame after frame, never stepping past it.
    #[test]
    fn update_fade_0x00695a90_shown_at_the_target_takes_the_target() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        set_visible(&mut w, p, true, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), 1.0);
        for _ in 0..3 {
            tick_scene(&mut w, frame_of(100), frame_of(100));
            assert_eq!(scene_alpha(&w, p), get_fade_target_alpha(&w, p));
            assert_eq!(scene_alpha(&w, p), 1.0);
        }
        assert!(client_listed(&w, p) && in_scene(&w, p));
    }

    /// `UpdateFade` (0x00695A90) on an object asked hidden whose alpha is above the target takes the frame's whole
    /// milliseconds over 500 off it (0x00695B89-0x00695BAC): 1 goes to 0.8 in a 100 ms frame, and the object is still on the
    /// client list and in the scene.
    #[test]
    fn update_fade_0x00695a90_hidden_above_the_target_steps_down_and_stays_listed() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), (1.0 - 100.0 / FADE_MILLISECONDS) as f32);
        assert!(client_listed(&w, p) && in_scene(&w, p));
        assert!(w.visible_order().contains(&p));
    }

    /// `UpdateFade` (0x00695A90) rounds each step to a float once, from the double sum (0x00695B8B-0x00695BAE): every
    /// millisecond count from 0.8 gives the double difference rounded, not a sum of floats.
    #[test]
    fn update_fade_0x00695a90_rounds_the_double_step_once() {
        for ms in 1..=300 {
            let (mut w, p) = fading_world();
            set_visible(&mut w, p, false, 0.0, 0.0);
            tick_scene(&mut w, frame_of(100), frame_of(100));
            let from = scene_alpha(&w, p);
            tick_scene(&mut w, frame_of(ms), frame_of(ms));
            let expected = (f64::from(from) - f64::from(ms) / FADE_MILLISECONDS) as f32;
            assert_eq!(scene_alpha(&w, p), expected.max(0.0), "{ms} ms");
        }
    }

    /// `UpdateFade` (0x00695A90) on an object asked hidden whose alpha is not above the target sets it to the target, and
    /// the object is taken off the client list (`UnregisterObject` 0x00649C30, 0x00695B52-0x00695B74) and out of the scene
    /// (slot 0x108, 0x00695B85), by the update after the step that brought the alpha to 0.
    #[test]
    fn update_fade_0x00695a90_hidden_at_the_target_ends_the_fade() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        assert_eq!(scene_alpha(&w, p), 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), get_fade_target_alpha(&w, p));
        assert!(!client_listed(&w, p) && !in_scene(&w, p));
        assert!(!w.visible_order().contains(&p));
    }

    /// `UpdateFade` (0x00695A90) holds the alpha to 0..1 whatever the branch (0x00695BB2-0x00695BD7): a show step past 1
    /// gives 1, a hide step past 0 gives 0.
    #[test]
    fn update_fade_0x00695a90_holds_the_alpha_to_zero_and_one() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        set_visible(&mut w, p, true, 0.0, 0.0);
        tick_scene(&mut w, frame_of(300), frame_of(300));
        assert_eq!(scene_alpha(&w, p), 1.0, "0.8 + 0.6 held to 1");
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, frame_of(450), frame_of(450));
        assert!(scene_alpha(&w, p) > 0.0);
        tick_scene(&mut w, frame_of(200), frame_of(200));
        assert_eq!(scene_alpha(&w, p), 0.0, "0.1 - 0.4 held to 0");
    }

    /// `SetVisibilityTarget` (0x00695C00) of hidden on a shown object writes the target (+0x18D, 0x00695C11): the next fade
    /// step (`UpdateFade` 0x00695A90) takes the frame's milliseconds over 500 off its alpha, not all of it at once.
    #[test]
    fn set_visibility_target_0x00695c00_hidden_fades_a_shown_object_out() {
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), (1.0 - 100.0 / FADE_MILLISECONDS) as f32);
        assert!(in_scene(&w, p) && client_listed(&w, p), "still fading");
    }

    /// `SetVisibilityTarget` (0x00695C00) of shown on a hidden object, faded out or fading, turns the fade: the following
    /// steps raise the alpha toward 1 from where it stood (`UpdateFade` 0x00695AFD-0x00695B1C).
    #[test]
    fn set_visibility_target_0x00695c00_shown_fades_a_hidden_object_in() {
        // Faded out and settled.
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert!(w.get(p).unwrap().scene.settled, "fixture: faded out");
        set_visibility_target(&mut w, p, true);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), (100.0 / FADE_MILLISECONDS) as f32);
        // Partway through a fade out.
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        let from = scene_alpha(&w, p);
        set_visibility_target(&mut w, p, true);
        tick_scene(&mut w, frame_of(50), frame_of(50));
        assert_eq!(scene_alpha(&w, p), (f64::from(from) + 50.0 / FADE_MILLISECONDS) as f32);
    }

    /// `SetVisibilityTarget` (0x00695C00) writes only the target byte (0x00695C11): the alpha is not moved in the call,
    /// either way.
    #[test]
    fn set_visibility_target_0x00695c00_moves_no_alpha_in_the_call() {
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        assert_eq!(scene_alpha(&w, p), 1.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        let partway = scene_alpha(&w, p);
        set_visibility_target(&mut w, p, true);
        assert_eq!(scene_alpha(&w, p), partway);
        set_visibility_target(&mut w, p, false);
        assert_eq!(scene_alpha(&w, p), partway);
    }

    /// `SetVisibilityTarget` (0x00695C00) of the target already held writes the same byte: nothing changes. A settled fade
    /// stays as it was (`UpdateFade` 0x00695A90 returns at 0x00695AA2 with state and target equal), and a shown creature's
    /// stored fade is not reset (no `SetFade` 0x00695060 runs).
    #[test]
    fn set_visibility_target_0x00695c00_the_same_target_changes_nothing() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        let before = w.get(p).unwrap().scene;
        assert!(before.settled, "fixture: faded out");
        set_visibility_target(&mut w, p, false);
        assert_eq!(w.get(p).unwrap().scene, before);
        assert!(!client_listed(&w, p));
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.decay.fade = Some(0.5);
        set_visibility_target(&mut w, c, true);
        assert_eq!(crate::game::combat::decay::corpse_fade(&w, c), Some(0.5));
        assert_eq!(scene_alpha(&w, c), 1.0);
    }

    /// `SetVisibilityImmediate` (0x00695C20) of shown puts a faded-out object at alpha 1 in the call (`GetFadeTargetAlpha`
    /// then `SetFade`, 0x00695C51-0x00695C6E), with no fade.
    #[test]
    fn set_visibility_immediate_0x00695c20_shows_at_once() {
        let (mut w, p) = fading_world();
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, PAST_THE_FADE, PAST_THE_FADE);
        tick_scene(&mut w, 0.0, 0.0);
        assert_eq!(scene_alpha(&w, p), 0.0, "fixture: faded out");
        set_visibility_immediate(&mut w, p, true);
        assert_eq!(scene_alpha(&w, p), 1.0);
        assert!(in_scene(&w, p));
    }

    /// `SetVisibilityImmediate` (0x00695C20) of hidden puts a placeable, and a creature while someone is controlled, at
    /// alpha 0 in the call, the fade settled (state and target both 0).
    #[test]
    fn set_visibility_immediate_0x00695c20_hides_at_once() {
        let (mut w, p) = fading_world();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert!(w.get(controlled(&w)).is_some(), "fixture: someone controlled");
        for o in [p, c] {
            set_visibility_immediate(&mut w, o, false);
            assert_eq!(scene_alpha(&w, o), 0.0);
            assert!(w.get(o).unwrap().scene.settled);
            assert!(!in_scene(&w, o));
        }
    }

    /// `SetVisibilityImmediate` (0x00695C20) writes the target with the state (0x00695C3A-0x00695C4A): the fade steps after
    /// it hold the alpha where it was put, whatever target was held before, a hidden object at 0 and a shown one at 1.
    #[test]
    fn set_visibility_immediate_0x00695c20_writes_the_target_too() {
        // Shown, its target shown: hidden at once, it stays at 0.
        let (mut w, p) = fading_world();
        set_visibility_immediate(&mut w, p, false);
        assert_eq!(get_fade_target_alpha(&w, p), 0.0);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        assert_eq!(scene_alpha(&w, p), 0.0);
        // Its target hidden, partway through the fade: shown at once, it stays at 1.
        let (mut w, p) = fading_world();
        set_visibility_target(&mut w, p, false);
        tick_scene(&mut w, frame_of(100), frame_of(100));
        set_visibility_immediate(&mut w, p, true);
        assert_eq!(get_fade_target_alpha(&w, p), 1.0);
        for _ in 0..3 {
            tick_scene(&mut w, frame_of(100), frame_of(100));
            assert_eq!(scene_alpha(&w, p), 1.0);
        }
        assert!(in_scene(&w, p) && client_listed(&w, p));
    }

    /// `SetVisibilityImmediate` (0x00695C20) of shown stores the whole alpha as the object's fade (`SetFade` 0x00695060, CALL
    /// at 0x00695C6E): a creature whose corpse fade ended at 0 is drawn whole again.
    #[test]
    fn set_visibility_immediate_0x00695c20_a_show_stores_the_whole_alpha() {
        let (mut w, _) = fading_world();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.decay.fade = Some(0.0);
        set_visibility_immediate(&mut w, c, true);
        assert_eq!(crate::game::combat::decay::corpse_fade(&w, c), None, "drawn whole");
        assert_eq!(scene_alpha(&w, c), 1.0);
    }

    /// `CameraRig::GetObjectFade` (0x006C2550) answers 1 for an id with no object (`FLD1` at 0x006C2555, the `JZ` at
    /// 0x006C2568 passing over the `GetAppliedFade` call).
    #[test]
    fn get_object_fade_0x006c2550_is_one_for_no_object() {
        let (w, _) = fading_world();
        assert_eq!(scene_alpha(&w, OBJECT_INVALID), 1.0);
    }

    /// `SetVisibilityImmediate` (0x00695C20) hands `SetFade` (0x00695060, CALL 0x00695C6E) the alpha `GetFadeTargetAlpha`
    /// answered (CALL 0x00695C53), not its argument: a creature hidden while nobody is controlled is handed 1 (`FLD1` at
    /// 0x00695A7D), so its corpse fade that ended at 0 is whole again; hidden while someone is controlled it is handed 0, and
    /// the corpse's own fade is left as it was.
    #[test]
    fn set_visibility_immediate_0x00695c20_the_stored_fade_follows_the_alpha() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.decay.fade = Some(0.0);
        assert!(w.get(controlled(&w)).is_some(), "fixture: someone controlled");
        set_visibility_immediate(&mut w, c, false);
        assert_eq!(scene_alpha(&w, c), 0.0);
        assert_eq!(
            crate::game::combat::decay::corpse_fade(&w, c),
            Some(0.0),
            "a hide at 0 writes no fade of the corpse's"
        );
        w.party_state.selection.clear();
        set_visibility_immediate(&mut w, c, false);
        assert_eq!(scene_alpha(&w, c), 1.0, "a creature, nobody controlled");
        assert_eq!(
            crate::game::combat::decay::corpse_fade(&w, c),
            None,
            "SetFade(1.0): drawn whole"
        );
    }

    /// `CCPlayer::SetControlled` (0x0069D540) returns at once for a null creature (0x0069D554): a selection left with no
    /// creature refreshes no AI level, so the creature that was controlled keeps the level it had.
    #[test]
    fn set_controlled_0x0069d540_does_nothing_for_no_creature() {
        let mut w = World::default();
        let hero = w.hero();
        update_ai_level(&mut w, hero);
        let before = ai_level(&w, hero);
        set_selection(&mut w, OBJECT_INVALID, false);
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert_eq!(ai_level(&w, hero), before);
    }

    /// An object hidden fades down to nothing, except a creature hidden while nobody is controlled, which `UpdateFade`'s target
    /// (`GetFadeTargetAlpha` 0x00695A60) keeps wholly there: its fade ends at once at 1, unlisted from the AI master, still
    /// drawn. Any other object's target is 0 whoever is controlled.
    #[test]
    fn a_creature_hidden_with_nobody_controlled_is_not_faded_out() {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        assert_eq!(get_fade_target_alpha(&w, a), 1.0);
        set_visible(&mut w, a, false, 0.0, 0.0);
        assert_eq!(
            get_fade_target_alpha(&w, a),
            0.0,
            "controlled: a hidden creature goes to nothing"
        );
        tick_scene(&mut w, 0.6, 0.6);
        assert!(!in_scene(&w, a));
        w.party_state.selection.clear();
        assert_eq!(get_fade_target_alpha(&w, a), 1.0);
        let b = w.add(ObjectType::Creature, "b", "", here, Vec3::ZERO);
        set_visible(&mut w, b, false, 0.0, 0.0);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.6, 0.6);
        assert_eq!(scene_alpha(&w, b), 1.0, "nobody controlled: the creature stays there");
        assert!(!w.visible_order().contains(&b), "but is off the AI master's list");
        assert!(!in_scene(&w, p), "a placeable's target is 0 whoever is controlled");
    }

    /// A deactivated object leaves the scene through the same fade as the pass's hides, and is drawn until it has; one
    /// loaded inactive was never drawn; an activation hands the object back to the band pass, which it asks for at once
    /// (`CCObject::SetActive` 0x00698CD0: `SetVisible(0)`, and for a scene-controlled object not bound to a conversation no
    /// `SetVisible(1)` but the pass's timer set to -1).
    #[test]
    fn a_deactivated_object_fades_out_and_an_activation_asks_the_band_pass() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        assert!(drawn(&w, p));
        w.set_active(p, false);
        tick_scene(&mut w, 0.3, 0.3);
        assert!(drawn(&w, p), "still fading out");
        tick_scene(&mut w, 0.3, 0.3);
        assert!(!drawn(&w, p));
        assert!(!w.band_pass_due);
        w.set_active(p, true);
        assert!(w.band_pass_due, "the pass is asked for");
        assert!(!drawn(&w, p), "an activation does not show it: the pass does");
        // Loaded inactive, it is never drawn, and activated it waits for the pass the same way.
        let q = w.add(ObjectType::Placeable, "q", "", here, Vec3::ZERO);
        w.get_mut(q).unwrap().set_loaded_active(false);
        assert!(!drawn(&w, q));
    }

    /// A placeable is shown by one distance whatever the graphics detail, 60 m, with no exception for what the party is
    /// fighting, and one beyond it fades out of the scene as a creature does (`LodManager::PutInBand` 0x006184E0 with
    /// `g_objectShowDistance` 0x00BFD444, then the same `CCObject::SetVisible` 0x0069A950).
    #[test]
    fn a_placeable_beyond_sixty_metres_fades_out_of_the_scene() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        assert!(in_scene(&w, p));
        for detail in 0..=3 {
            w.interface.creature_show_distance = creature_show_distance(detail);
            assert!(shown_at(&w, p, 59.0) && !shown_at(&w, p, 61.0), "detail {detail}");
        }
        let shown = shown_at(&w, p, 61.0);
        set_visible(&mut w, p, shown, 0.016, 0.016);
        assert!(in_scene(&w, p) && scene_alpha(&w, p) < 1.0, "it fades, not vanishes");
        tick_scene(&mut w, 0.6, 0.6);
        assert!(!in_scene(&w, p));
        // Back inside 60 m it is in the scene again at once.
        let shown = shown_at(&w, p, 10.0);
        set_visible(&mut w, p, shown, 0.016, 0.016);
        assert!(in_scene(&w, p));
    }

    /// A fade runs on the render clock and is not held by a pause (`ClientAIMaster::Update` 0x0064A2D0 and its paused branch
    /// 0x0064A100 both run `UpdateFade`, whose dt is the wall-clock timer's), while the time spent out of the scene, which the
    /// events' postponement is counted in, is game time and a pause spends none.
    #[test]
    fn a_fade_goes_on_in_a_pause_and_a_pause_spends_no_game_time_away() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.set_paused(true);
        set_visible(&mut w, c, false, 0.0, 0.0);
        tick_scene(&mut w, 0.3, 0.0);
        tick_scene(&mut w, 0.3, 0.0);
        assert!(!in_scene(&w, c), "the fade ended in a pause");
        tick_scene(&mut w, 1.0, 0.0);
        assert_eq!(away(&w, c), 0.0);
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) takes its paused branch while the exo app's byte +0x100 is set (0x0064A2FC, to
    /// `UpdateObjectsPaused` 0x0064A100, which runs no slot 0x160): no listed object's client update runs in a pause, and every
    /// one runs again once the game goes on.
    #[test]
    fn client_update_0x0064a2d0_runs_no_client_update_while_paused() {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        assert!(!w.client_update_held());
        w.set_paused(true);
        assert!(w.client_update_held(), "paused: the paused branch, no slot 0x160");
        w.set_paused(false);
        assert!(!w.client_update_held());
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) walks its whole id list (+0x10), unfiltered by kind (0x0064A440-0x0064A475): a
    /// creature and a placeable alike, in the order they were put on it. One whose fade-out has ended is off the list and gets
    /// no client update; one still fading out stays on it.
    #[test]
    fn client_update_0x0064a2d0_lists_every_shown_object_whatever_its_kind_until_it_has_faded_out() {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let d = w.add(ObjectType::Creature, "d", "", here, Vec3::ZERO);
        assert!(client_listed(&w, c) && client_listed(&w, p) && client_listed(&w, d));
        let order = |w: &World| {
            w.visible_order()
                .iter()
                .copied()
                .filter(|x| [c, p, d].contains(x))
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&w), [c, p, d]);
        set_visible(&mut w, p, false, 0.0, 0.0);
        tick_scene(&mut w, 0.2, 0.2);
        assert!(client_listed(&w, p), "still fading out: still listed");
        tick_scene(&mut w, 0.4, 0.4);
        assert!(!client_listed(&w, p), "faded out: off the list");
        assert_eq!(order(&w), [c, d]);
    }

    /// The objects whose fade-out ends in the loop are unregistered after it (+0x5C set at 0x0064A41F, so `UnregisterObject`
    /// 0x00649C30 defers them; `FlushDeferredRemovals` 0x00649C80 at 0x0064A47D): the walk is not disturbed, so the first and
    /// the last of the list both end their fade in the same frame and the one between them keeps its place.
    #[test]
    fn client_update_0x0064a2d0_visits_every_listed_object_though_one_leaves_the_list_in_the_loop() {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Placeable, "a", "", here, Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, "b", "", here, Vec3::ZERO);
        let c = w.add(ObjectType::Placeable, "c", "", here, Vec3::ZERO);
        set_visible(&mut w, a, false, 0.0, 0.0);
        set_visible(&mut w, c, false, 0.0, 0.0);
        tick_scene(&mut w, 0.6, 0.6);
        assert!(
            !client_listed(&w, a) && !client_listed(&w, c),
            "both ended in the one frame"
        );
        assert!(!in_scene(&w, a) && !in_scene(&w, c));
        assert!(client_listed(&w, b));
        let order: Vec<u32> = w
            .visible_order()
            .iter()
            .copied()
            .filter(|x| [a, b, c].contains(x))
            .collect();
        assert_eq!(order, [b]);
    }

    /// A save's approval records are the creatures with approval enabled and their approval, and a load makes them again.
    #[test]
    fn approval_records_round_trip() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        assert!(approval_records(&w).is_empty());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-40), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, -40, Some(1234)), (g as i32, 0, None)]);
        let saved = approval_records(&w);
        let mut fresh = World::default();
        let f2 = fresh.add(ObjectType::Creature, "f", "", fresh.module(), Vec3::ZERO);
        assert_eq!(f2, f);
        restore_approval(&mut fresh, &saved);
        let hero2 = fresh.hero();
        assert_eq!(call(&mut fresh, hero2, GET_FOLLOWER_APPROVAL, &[O(f2)]), [I(-40)]);
        // The record exists again, so the approval moves; the one with no creature yet is kept as saved, to be written again
        // (a follower of an area not entered).
        call(&mut fresh, hero2, ADJUST_FOLLOWER_APPROVAL, &[O(f2), I(10), I(0)]);
        assert_eq!(call(&mut fresh, hero2, GET_FOLLOWER_APPROVAL, &[O(f2)]), [I(-30)]);
        assert_eq!(
            approval_records(&fresh),
            [(f2 as i32, -30, Some(1234)), (g as i32, 0, None)]
        );
    }

    /// A world with a follower whose approval record SetFollowerApprovalEnabled made, its approval then set to `start`.
    fn approving(start: i32) -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(start), I(0)]);
        (w, hero, f)
    }

    fn approval_of(w: &mut World, hero: u32, f: u32) -> Vec<Value> {
        call(w, hero, GET_FOLLOWER_APPROVAL, &[O(f)])
    }

    /// Runs GetFollowerApproval on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn get_approval_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::functions::Functions::new(w),
            &mut m,
            GET_FOLLOWER_APPROVAL,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x0066119B-0x006611A4: the object's pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error;
    /// nothing is pushed over what was there.
    #[test]
    fn getfollowerapproval_0x00661190_a_failed_pop_is_an_error_and_pushes_nothing() {
        let (mut w, _, _) = approving(30);
        let (r, stack) = get_approval_on(&mut w, &[]);
        assert!(r.is_err());
        assert!(stack.is_empty());
        let (r, _) = get_approval_on(&mut w, &[I(7)]);
        assert!(r.is_err());
    }

    /// 0x006611B3-0x006611BE: with no party the 0 set at 0x006611BA is pushed, though the follower's record holds 30.
    #[test]
    fn getfollowerapproval_0x00661190_answers_0_with_no_party() {
        let (mut w, _, f) = approving(30);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = get_approval_on(&mut w, &[O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(0)]);
    }

    /// 0x006611C4: with a party the record's approval is pushed; a creature with no record, and an invalid id, answer 0.
    #[test]
    fn getfollowerapproval_0x00661190_answers_the_records_approval_or_0() {
        let (mut w, hero, f) = approving(-20);
        let other = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        assert_eq!(approval_of(&mut w, hero, f), [I(-20)]);
        assert_eq!(approval_of(&mut w, hero, other), [I(0)]);
        assert_eq!(approval_of(&mut w, hero, OBJECT_INVALID), [I(0)]);
    }

    /// Runs SetFollowerApprovalEnabled on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_approval_enabled_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::functions::Functions::new(w),
            &mut m,
            SET_FOLLOWER_APPROVAL_ENABLED,
            2,
        );
        (r, m.stack().to_vec())
    }

    /// The ids of the approval records the party keeps.
    fn record_ids(w: &World) -> Vec<i32> {
        approval_records(w).into_iter().map(|(id, _, _)| id).collect()
    }

    /// 0x006611FE-0x00661223: the object then the int; either pop failing is 0xFFFFFD81, an error, and no record is made.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_a_failed_pop_is_an_error_and_changes_nothing() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let (r, _) = set_approval_enabled_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_approval_enabled_on(&mut w, &[O(f)]);
        assert!(r.is_err());
        // The int on top where the object is popped first.
        let (r, _) = set_approval_enabled_on(&mut w, &[O(f), I(1)]);
        assert!(r.is_err());
        assert!(record_ids(&w).is_empty());
    }

    /// 0x0066122B-0x00661232: with no party no record is made or deleted; the command answers 0.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_does_nothing_with_no_party() {
        let (mut w, _, f) = approving(30);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = set_approval_enabled_on(&mut w, &[I(0), O(f)]);
        assert_eq!(r, Ok(()));
        let (r, _) = set_approval_enabled_on(&mut w, &[I(1), O(g)]);
        assert_eq!(r, Ok(()));
        assert_eq!(record_ids(&w), [f as i32]);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
    }

    /// 0x0066123C `SETNZ`: any non-zero int (-1, 2) enables; a follower with no record gets one at 0, one with a record
    /// keeps it and its approval.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_enabling_makes_a_record_at_0_or_keeps_one() {
        let (mut w, hero, f) = approving(30);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let h = w.add(ObjectType::Creature, "h", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(-1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(h), I(2)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(record_ids(&w), [f as i32, g as i32, h as i32]);
        assert_eq!(
            approval_of(&mut w, hero, f),
            [I(30)],
            "a kept record keeps its approval"
        );
        assert_eq!(approval_of(&mut w, hero, g), [I(0)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(h), I(7), I(0)]);
        assert_eq!(approval_of(&mut w, hero, h), [I(7)], "the new record takes adjustments");
    }

    /// 0x00661243 with 0: the record is deleted; GetFollowerApproval answers 0 and AdjustFollowerApproval no longer changes
    /// it.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_disabling_deletes_the_record() {
        let (mut w, hero, f) = approving(30);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        assert!(record_ids(&w).is_empty());
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        // Enabled again, the record starts over at 0.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    }

    /// 0x00661248 `XOR EAX,EAX`: once both are popped the command answers 0 and pushes nothing, over the cells beneath.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_returns_success_and_pushes_nothing() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let (r, stack) = set_approval_enabled_on(&mut w, &[I(5), I(1), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(5)]);
    }

    /// 0x006611D0-0x006611DE: once the object is popped exactly one int is pushed, over the cells beneath, and the command
    /// succeeds.
    #[test]
    fn getfollowerapproval_0x00661190_pushes_one_int_and_succeeds() {
        let (mut w, _, f) = approving(12);
        let (r, stack) = get_approval_on(&mut w, &[I(5), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(5), I(12)]);
    }

    /// GetFollowerApproval (0x006341C0): a follower's record answers its approval (+0x68, 0x00634243), as adjusted and held
    /// to -100..100, through the function and the script command alike.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_answers_the_records_approval() {
        let (mut w, hero, f) = approving(30);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
        assert_eq!(approval_of(&mut w, hero, f), [I(30)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-45), I(0)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -15);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(500), I(0)]);
        assert_eq!(for_script_get_follower_approval(&w, f), APPROVAL);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
    }

    /// A record just made answers 0: SetFollowerApprovalEnabled makes it with approval 0.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_a_new_record_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    }

    /// No record with the id, 0 (`XOR EAX,EAX` at 0x00634237): never enabled though a value is stored on the creature, a
    /// record disabled since (deleted), a placeable and an id naming nothing.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_no_record_answers_0() {
        let (mut w, hero, f) = approving(40);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        let never = w.add(ObjectType::Creature, "n", "", w.module(), Vec3::ZERO);
        w.get_mut(never).unwrap().state.insert("approval", 25);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [f, never, thing, OBJECT_INVALID, 9999] {
            assert_eq!(for_script_get_follower_approval(&w, o), 0, "{o}");
            assert_eq!(approval_of(&mut w, hero, o), [I(0)], "{o}");
        }
        // Enabled again, a new record: 0, not the deleted one's 40.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
    }

    /// The match is the id alone (`CMP` at 0x0063421E): a record a load kept for an id no creature has answers its approval.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_matches_a_loaded_records_id() {
        let mut w = World::default();
        let hero = w.hero();
        let none = 9999;
        restore_approval(&mut w, &[(none, -20, None)]);
        assert_eq!(for_script_get_follower_approval(&w, none as u32), -20);
        assert_eq!(approval_of(&mut w, hero, none as u32), [I(-20)]);
        assert_eq!(for_script_get_follower_approval(&w, 9998), 0);
    }

    /// One record an id, the first match answering (`JZ` at 0x00634222): a creature that has the id of a record a load kept
    /// unplaced answers that record, and enabling it finds that record and makes no second (`JZ` at 0x006359EC): an
    /// approval change is then added to the loaded approval (0x006311A0).
    #[test]
    fn for_script_get_follower_approval_0x006341c0_a_creatures_record_answers_before_an_unplaced_one() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.party_state.approval_unplaced.push((0, (f as i32, -20, None)));
        assert_eq!(for_script_get_follower_approval(&w, f), -20);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -20);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(7), I(0)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -13);
        assert_eq!(approval_of(&mut w, hero, f), [I(-13)]);
        assert_eq!(approval_records(&w), [(f as i32, -13, None)]);
    }

    /// Asking reads only: the approval, its description and the records stay as they were.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_is_a_pure_read() {
        let (mut w, hero, f) = approving(12);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(77)]);
        let other = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        for _ in 0..2 {
            assert_eq!(approval_of(&mut w, hero, f), [I(12)]);
            assert_eq!(approval_of(&mut w, hero, other), [I(0)]);
        }
        assert_eq!(approval_records(&w), [(f as i32, 12, Some(77))]);
    }

    /// The script command (0x00661190) pushes the one int, record or none.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_pushes_one_int() {
        let (mut w, hero, f) = approving(5);
        assert_eq!(approval_of(&mut w, hero, f).len(), 1);
        assert_eq!(approval_of(&mut w, hero, 9999).len(), 1);
    }

    /// Enabled with no record (0x006359FE..0x00635A69): a record is made, its approval 0.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_enabling_makes_a_record_at_0() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        assert!(approval_records(&w).is_empty());
        for_script_set_follower_approval_enabled(&mut w, f, true);
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// The new record's Desc is PartyMemberApproval's empty LocString (0x00630604): a description the creature carried
    /// before is not the record's.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_new_record_has_no_description() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.get_mut(f).unwrap().state.insert("approval_description", 55);
        w.get_mut(f).unwrap().state.insert("approval", 30);
        for_script_set_follower_approval_enabled(&mut w, f, true);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// Enabled with a record (`JNZ` at 0x00635A29): the record stays as it was, approval and description kept.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_enabling_again_keeps_the_record() {
        let (mut w, hero, f) = approving(-35);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(88)]);
        for_script_set_follower_approval_enabled(&mut w, f, true);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, -35, Some(88))]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-35)]);
    }

    /// Disabled with a record (0x00635A32, 0x00635A40): the record is deleted; the approval answers 0 and no longer
    /// moves, and a description finds no record.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_disabling_deletes_the_record() {
        let (mut w, hero, f) = approving(60);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(9)]);
        for_script_set_follower_approval_enabled(&mut w, f, false);
        assert!(approval_records(&w).is_empty());
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(20), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(10)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        assert!(approval_records(&w).is_empty());
    }

    /// Disabled then enabled: a fresh record, approval 0 and no description, the deleted one's lost.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_reenabling_starts_afresh() {
        let (mut w, hero, f) = approving(45);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(3)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    }

    /// Disabled with no record (`JZ` at 0x006359FC): nothing changes, the other records stay.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_disabling_without_a_record_changes_nothing() {
        let (mut w, hero, f) = approving(15);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        for_script_set_follower_approval_enabled(&mut w, g, false);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(0)]);
        for_script_set_follower_approval_enabled(&mut w, 9999, false);
        assert_eq!(approval_records(&w), [(f as i32, 15, None)]);
        assert_eq!(approval_of(&mut w, hero, g), [I(0)]);
    }

    /// A new record is pushed to the list's end (push_back 0x00635A69): after those there, a re-enabled one included.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_new_record_goes_last() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for o in [c, a, b] {
            call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(1)]);
        }
        let ids = |w: &World| approval_records(w).iter().map(|r| r.0 as u32).collect::<Vec<_>>();
        assert_eq!(ids(&w), [c, a, b]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(c), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(c), I(1)]);
        assert_eq!(ids(&w), [a, b, c]);
        // Enabling one with a record does not move it.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(a), I(1)]);
        assert_eq!(ids(&w), [a, b, c]);
    }

    /// The match is on the id alone (`CMP` at 0x006359E8): an id with no creature has a record made and deleted.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_any_id_has_a_record() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(9999), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, None), (9999, 0, None)]);
        assert_eq!(approval_of(&mut w, hero, 9999), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(9999), I(0)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// A record a load kept for an id no creature has is found (0x006359EC): enabling keeps its saved approval, and
    /// disabling deletes it.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_finds_a_loaded_unplaced_record() {
        let mut w = World::default();
        let none = 9999;
        restore_approval(&mut w, &[(none, -20, Some(4))]);
        for_script_set_follower_approval_enabled(&mut w, none as u32, true);
        assert_eq!(for_script_get_follower_approval(&w, none as u32), -20);
        assert_eq!(approval_records(&w), [(none, -20, Some(4))]);
        for_script_set_follower_approval_enabled(&mut w, none as u32, false);
        assert!(approval_records(&w).is_empty());
        assert_eq!(for_script_get_follower_approval(&w, none as u32), 0);
    }

    /// CCParty::Load's enable (0x0063835C) on a follower that already has a record makes no new one: the saved approval
    /// is added to the one there (0x00638365).
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_load_adds_to_an_existing_record() {
        let (mut w, hero, f) = approving(10);
        restore_approval(&mut w, &[(f as i32, 25, None)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(35)]);
        assert_eq!(approval_records(&w), [(f as i32, 35, None)]);
    }

    /// The loop leaves at the first match (0x006359EC) and removes that record alone (0x00635A32): the other followers'
    /// records keep their approvals, descriptions and order.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_touches_only_the_matching_record() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for (o, approval, desc) in [(a, 10, 71), (b, 20, 72), (c, 30, 73)] {
            for_script_set_follower_approval_enabled(&mut w, o, true);
            call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(o), I(approval), I(0)]);
            call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(o), I(desc)]);
        }
        for_script_set_follower_approval_enabled(&mut w, b, false);
        assert_eq!(
            approval_records(&w),
            [(a as i32, 10, Some(71)), (c as i32, 30, Some(73))]
        );
        // Enabling one that has a record leaves the others too.
        for_script_set_follower_approval_enabled(&mut w, c, true);
        assert_eq!(
            approval_records(&w),
            [(a as i32, 10, Some(71)), (c as i32, 30, Some(73))]
        );
    }

    /// The follower's record gets the strref as its description (the LocString copied into +0x78, 0x0063134B..0x00631382).
    #[test]
    fn set_follower_approval_description_0x00631290_writes_the_records_description() {
        let (mut w, hero, f) = approving(0);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(1234))]);
    }

    /// A second call replaces the description: the last strref given is kept.
    #[test]
    fn set_follower_approval_description_0x00631290_replaces_an_earlier_one() {
        let (mut w, hero, f) = approving(0);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(77)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(77))]);
    }

    /// With no record for the id (never enabled, or disabled since), nothing is written and no record is made
    /// (0x00631312..0x00631329).
    #[test]
    fn set_follower_approval_description_0x00631290_does_nothing_without_a_record() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert!(approval_records(&w).is_empty());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert!(approval_records(&w).is_empty());
        // Enabled again, the record has no description from the calls made without one.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// Only the description changes: the record's approval and its place in the list stay.
    #[test]
    fn set_follower_approval_description_0x00631290_keeps_approval_and_order() {
        let (mut w, hero, f) = approving(-40);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(g), I(25), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(6)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-40)]);
        assert_eq!(approval_of(&mut w, hero, g), [I(25)]);
        assert_eq!(
            approval_records(&w),
            [(f as i32, -40, Some(6)), (g as i32, 25, Some(5))]
        );
    }

    /// Only the named follower's record changes (the walk stops at the id equal to the one given, 0x0063130C).
    #[test]
    fn set_follower_approval_description_0x00631290_leaves_other_records() {
        let (mut w, hero, f) = approving(0);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(3)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(9)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(3)), (g as i32, 0, Some(9))]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(g), I(11)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(3)), (g as i32, 0, Some(11))]);
    }

    /// Runs SetFollowerApprovalDescription on a machine holding `stack` (its last cell on top), as the exe's handler is
    /// entered.
    fn set_description_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::functions::Functions::new(w),
            &mut m,
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            2,
        );
        (r, m.stack().to_vec())
    }

    /// 0x0066127F then 0x006612AB: the object is popped first, then the int; the handler pushes nothing.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_pops_the_object_then_the_int() {
        let (mut w, _, f) = approving(0);
        let (r, stack) = set_description_on(&mut w, &[I(42), O(f)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(42))]);
    }

    /// 0x00661288: either pop failing is 0xFFFFFD81, an error, and no description is written.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_a_failed_pop_is_an_error_and_writes_nothing() {
        let (mut w, _, f) = approving(0);
        let (r, _) = set_description_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_description_on(&mut w, &[O(f)]);
        assert!(r.is_err());
        // The int on top where the object is popped first.
        let (r, _) = set_description_on(&mut w, &[O(f), I(42)]);
        assert!(r.is_err());
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// 0x006612BA-0x006612C3: with no party nothing is written; the command answers 0.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_writes_nothing_with_no_party() {
        let (mut w, _, f) = approving(30);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = set_description_on(&mut w, &[I(42), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(approval_records(&w), [(f as i32, 30, None)]);
    }

    /// The backend called directly: the record of the id gets the string reference, its approval kept; an id with no
    /// record makes none.
    #[test]
    fn for_script_set_follower_approval_description_0x00631290_writes_only_a_records_description() {
        let (mut w, _, f) = approving(-15);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        for_script_set_follower_approval_description(&mut w, f, 500);
        for_script_set_follower_approval_description(&mut w, g, 600);
        for_script_set_follower_approval_description(&mut w, OBJECT_INVALID, 700);
        assert_eq!(approval_records(&w), [(f as i32, -15, Some(500))]);
    }

    /// A record kept for an id no creature has is in the exe's list (+0x300) too: the match at 0x0063130C finds it and its
    /// description is written, its approval and place kept.
    #[test]
    fn set_follower_approval_description_0x00631290_reaches_an_unplaced_record() {
        let (mut w, hero, f) = approving(10);
        let none: i32 = 9999;
        assert!(w.get(none as u32).is_none());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(none as u32), I(1)]);
        call(
            &mut w,
            hero,
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            &[O(none as u32), I(88)],
        );
        assert_eq!(approval_records(&w), [(f as i32, 10, None), (none, 0, Some(88))]);
    }

    /// A load's unplaced record whose creature then appears keeps the description written to it while unplaced
    /// (SetFollowerApprovalEnabled 0x00635960 places the same record on the creature).
    #[test]
    fn set_follower_approval_description_0x00631290_on_an_unplaced_record_survives_its_placing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.party_state.approval_unplaced.push((0, (f as i32, -20, None)));
        for_script_set_follower_approval_description(&mut w, f, 31);
        assert_eq!(approval_records(&w), [(f as i32, -20, Some(31))]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, -20, Some(31))]);
        assert!(w.party_state.approval_unplaced.is_empty());
    }

    /// ModifyFollowerApproval (0x006311A0) adds the amount to the record's approval (`ADD EAX,EDI` at 0x0063122A).
    #[test]
    fn modify_follower_approval_0x006311a0_adds_the_amount() {
        let (mut w, hero, f) = approving(10);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(5), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(15)]);
        let (mut w, hero, f) = approving(-40);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-30)]);
    }

    /// A sum at or past 100 is 100 (`CMP EAX,0x64; JGE` at 0x0063123A, 0x0063125F).
    #[test]
    fn modify_follower_approval_0x006311a0_holds_the_top_at_100() {
        let (mut w, hero, f) = approving(90);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(50), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-1), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(99)]);
    }

    /// A sum at or below -100 is -100 (`CMP EAX,-0x64; JLE` at 0x0063122C, 0x00631258).
    #[test]
    fn modify_follower_approval_0x006311a0_holds_the_bottom_at_minus_100() {
        let (mut w, hero, f) = approving(-90);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-500), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(1), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-99)]);
    }

    /// A follower with no record has none made and its approval stays 0: the search finds nothing (0x00631218).
    #[test]
    fn modify_follower_approval_0x006311a0_without_a_record_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(25), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        assert!(approval_records(&w).is_empty());
    }

    /// The sum is a 32-bit `ADD` (0x0063122A) compared signed: 1 + i32::MAX wraps negative, so it is -100, not 100.
    #[test]
    fn modify_follower_approval_0x006311a0_wraps_the_sum_as_32_bits() {
        let (mut w, hero, f) = approving(1);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(i32::MAX), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-APPROVAL)]);
        let (mut w, hero, f) = approving(-1);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(i32::MIN), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
    }

    /// `CCParty::Load` (0x00637D50) enables the record, then ModifyFollowerApproval(id, saved) (0x00638365): a saved value
    /// past the range is held to it, and a second record of the same follower adds to the first.
    #[test]
    fn modify_follower_approval_0x006311a0_on_a_load_clamps_and_adds() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        restore_approval(
            &mut w,
            &[(f as i32, 150, None), (g as i32, 20, None), (g as i32, 30, Some(7))],
        );
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
        assert_eq!(approval_of(&mut w, hero, g), [I(50)]);
        assert_eq!(
            approval_records(&w),
            [(f as i32, APPROVAL, None), (g as i32, 50, Some(7))]
        );
        // An id no creature has yet: the same rule on the record kept for it, a new record's 0 changed by the saved value.
        let none = 9999;
        restore_approval(&mut w, &[(none, -150, None)]);
        assert!(approval_records(&w).contains(&(none, -APPROVAL, None)));
    }

    /// The gift screen's give is an EVENT_TYPE_GIFT_ITEM to the follower with the item as its object 0 (0x00718210); with no
    /// script runner it waits due now.
    #[test]
    fn a_gift_is_an_event_to_the_follower() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "", w.module(), Vec3::ZERO);
        gift_item(&mut Functions::new(&mut w), f, item);
        let events = w.take_due_events_for_test();
        assert_eq!(events.len(), 1);
        assert_eq!(
            (events[0].kind, events[0].target, events[0].objects.clone()),
            (GIFT_ITEM, f, vec![item])
        );
        assert_eq!(events[0].creator, w.hero());
        assert!(
            events[0].ints.is_empty() && events[0].strings.is_empty(),
            "object 0 the only argument"
        );
    }

    /// `GameModeGUI::HandleMessage_GiftItemMessage` (0x00718210): after the gift's DeliverNow (0x007182A6) the message drains
    /// the events due, unbudgeted (`AIMaster::Update(0)`, the CALL at 0x007182B8): one already waiting, due now, runs inside
    /// the call, after the follower's handler.
    #[test]
    fn gift_item_drains_the_events_due_after_the_gift() {
        struct Loads(Vec<String>);
        impl crate::scripting::events::Scripts for Loads {
            fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                self.0.push(name.to_owned());
                None
            }
        }
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.get_mut(f).unwrap().script = "gifted".into();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        w.get_mut(g).unwrap().script = "waiting".into();
        let item = w.add(ObjectType::Item, "i", "", w.module(), Vec3::ZERO);
        let at = w.now;
        w.queue_to(
            g,
            crate::scripting::events::Queued {
                at,
                event: crate::scripting::events::EventData::new(GIFT_ITEM),
                script: None,
            },
        );
        let mut scripts = Loads(Vec::new());
        let mut functions = Functions::new(&mut w);
        functions.scripts = Some(&mut scripts);
        gift_item(&mut functions, f, item);
        assert_eq!(scripts.0, ["gifted", "waiting"], "the gift first, then the drain");
        assert!(w.take_due_events_for_test().is_empty());
    }

    /// `GameModeGUI::HandleMessage_GiftItemMessage` (0x00718210): `AIMaster::DeliverNow` (the CALL at 0x007182A6) runs the
    /// follower's handler before the message returns, so nothing is left queued.
    #[test]
    fn gift_item_delivers_the_event_at_once() {
        struct Loads(Vec<String>);
        impl crate::scripting::events::Scripts for Loads {
            fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                self.0.push(name.to_owned());
                None
            }
        }
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.get_mut(f).unwrap().script = "gifted".into();
        let item = w.add(ObjectType::Item, "i", "", w.module(), Vec3::ZERO);
        let mut scripts = Loads(Vec::new());
        let mut functions = Functions::new(&mut w);
        functions.scripts = Some(&mut scripts);
        gift_item(&mut functions, f, item);
        assert_eq!(scripts.0, ["gifted"], "the handler ran inside the call");
        assert!(w.take_due_events_for_test().is_empty());
    }

    /// The money notice (`Notifications::AddMoney`) is raised for a member of the active party, with bNotify and a
    /// change: AddGold's amount (0x0066AC04), SetGold's difference (0x0066AB16); never for a creature outside the party.
    #[test]
    fn money_changes_raise_the_notice_for_the_active_party_only() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(150), O(hero), I(1)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(0), O(hero), I(1)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(1)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(1)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(130), O(hero), I(0)]);
        assert_eq!(take_alert_requests(&mut w), [Money(150), Money(-50)]);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    #[test]
    fn money() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(150), O(hero), I(1)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-50), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(100)]);
        // Money::Add (0x007C9FE0) does not clamp: a debit may take the purse below 0. No notice with bNotify 0.
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-500), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-400)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(7), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(7)]);
        // SetCreatureMoney does not clamp (inventory.md, 0x0066AA00).
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(-5), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-5)]);
        // The party pool's purse is one; a creature outside it has its own; a placeable none.
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(3), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(f)]), [I(40)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(9), O(chest), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(chest)]), [I(0)]);
        // Joining the pool, a creature's own money goes into the party's purse.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(43)]);
        // Changing state within the pool moves nothing more.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(43)]);
    }

    /// GETGOLD (0x0066A980) on a creature outside the pool: its own purse (+0xBF0 -> +0x28 -> +0x90) as stored, pushed at
    /// 0x0066A9E1, a negative total too.
    #[test]
    fn getgold_0x0066a980_pushes_a_creatures_own_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(0)]);
        for coppers in [12, -7, i32::MAX] {
            w.set_money(stranger, coppers);
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(coppers)]);
        }
    }

    /// 0x0066A980 on a member of the party pool: its inventory (+0x28) is the party's, so the hero and every pool member,
    /// active or parked, answer the one shared total; a creature outside the pool keeps its own.
    #[test]
    fn getgold_0x0066a980_a_pool_member_pushes_the_partys_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, ACTIVE);
        set_follower_state(&mut w, g, AVAILABLE);
        w.set_money(stranger, 3);
        w.set_money(hero, 75);
        for o in [hero, f, g] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(75)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
    }

    /// 0x0066A980 on what is no creature: `GetCreatureById` (0x005D58C0) finds none, the JZ at 0x0066A9B4 skips the reads,
    /// and the 0 in ESI (0x0066A98D) is pushed, though a placeable holds money of its own.
    #[test]
    fn getgold_0x0066a980_pushes_0_for_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(chest, 9);
        assert_eq!(w.money(chest), 9);
        let module = w.module();
        for o in [chest, module, OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0066A980 pops one object (0x0066A98F) and pushes one int (0x0066A9E1): a value beneath its argument stays, under
    /// the answer, for a creature and for anything else.
    #[test]
    fn getgold_0x0066a980_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_CREATURE_MONEY,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.set_money(hero, 40);
        let (result, stack) = run(&mut w, hero, &[O(hero), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(40)]);
        let (result, stack) = run(&mut w, hero, &[O(chest), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// 0x0066A980 only reads the attribute (`SmartData::Attribute::Get` 0x0053CC40): the total, the attribute's changed
    /// mark and the notices are as they were.
    #[test]
    fn getgold_0x0066a980_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        w.set_money(hero, 40);
        w.party_state.money_changed.clear();
        let _ = take_alert_requests(&mut w);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
        }
        assert_eq!(w.money(hero), 40);
        assert!(w.party_state.money_changed.is_empty());
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00): `Money::Subtract(old)` then `Money::Add(new)` (0x0066AAB0, 0x0066AACD) leave the total
    /// exactly the amount given, with no clamp, whatever it held before.
    #[test]
    fn setgold_0x0066aa00_sets_the_total_as_given() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(250), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(250)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(-30), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-30)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(0)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MAX)]);
    }

    /// SETGOLD (0x0066AA00): a party pool member's inventory (+0xBF0) is the party's, so setting a member's money sets
    /// the purse the hero and every member read, an active member's or one at camp.
    #[test]
    fn setgold_0x0066aa00_on_a_pool_member_sets_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(60), O(active), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(60)]);
        }
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(15), O(camp), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(15)]);
        }
    }

    /// SETGOLD (0x0066AA00): a creature outside the pool has an inventory, and money, of its own; setting it leaves the
    /// party's purse as it was.
    #[test]
    fn setgold_0x0066aa00_on_a_stranger_leaves_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(80), O(hero), I(0)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(5), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(5)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(80)]);
    }

    /// SETGOLD (0x0066AA00): `GetCreatureById` (0x005D58C0) finds no creature for a placeable or OBJECT_INVALID, and
    /// the JZ at 0x0066AA6E skips everything: no purse changes and no notice, bNotify set or not.
    #[test]
    fn setgold_0x0066aa00_on_a_non_creature_does_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(20), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        for o in [chest, OBJECT_INVALID] {
            assert!(call(&mut w, hero, SET_CREATURE_MONEY, &[I(99), O(o), I(1)]).is_empty());
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(20)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// SETGOLD (0x0066AA00): for an active party member with bNotify set and a changed total, one
    /// `Notifications::AddMoney(new - old)` (0x0066AB09 to 0x0066AB16): a fall is a negative change.
    #[test]
    fn setgold_0x0066aa00_notifies_the_change_for_an_active_member() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        let member = w.add(ObjectType::Creature, "m", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(130), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(30)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(member), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-90)]);
    }

    /// SETGOLD (0x0066AA00): no notice with bNotify 0 (0x0066AAF6), with the total unchanged (0x0066AAFC), or for a
    /// creature `IsInParty` (0x00631830 at 0x0066AAE8) does not answer for: a stranger, or a pool member at camp; the
    /// money is still set.
    #[test]
    fn setgold_0x0066aa00_gives_no_notice_without_notify_change_or_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(50), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(70), O(hero), I(0)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(70)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(70), O(hero), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(9), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(9)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(12), O(camp), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(12)]);
    }

    /// SETGOLD (0x0066AA00): the notice's change is a 32-bit `SUB EDX,EBX` (0x0066AB0D): from i32::MIN to i32::MAX it
    /// wraps to -1.
    #[test]
    fn setgold_0x0066aa00_change_wraps_in_32_bits() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MIN), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MAX)]);
    }

    /// ADDGOLD (0x0066AB30): `Money::Add` (0x007C9FE0 at 0x0066ABBC) adds the amount to the total with no clamp: a debit
    /// takes the purse below 0.
    #[test]
    fn addgold_0x0066ab30_adds_with_no_clamp() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(30), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(25), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(55)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-80), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(-25)]);
    }

    /// ADDGOLD (0x0066AB30): `Money::Add`'s sum is a 32-bit ADD (0x007C9FF8): i32::MAX plus 1 is i32::MIN.
    #[test]
    fn addgold_0x0066ab30_sum_wraps_in_32_bits() {
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(1), O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(i32::MIN)]);
    }

    /// ADDGOLD (0x0066AB30): a pool member's inventory (+0xBF0) is the party's: an add to an active member or one at
    /// camp raises the one purse every member and the hero read.
    #[test]
    fn addgold_0x0066ab30_on_a_pool_member_adds_to_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(10), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(active), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(7), O(camp), I(0)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(22)]);
        }
    }

    /// ADDGOLD (0x0066AB30): a creature outside the pool has a purse of its own; an add to it leaves the party's.
    #[test]
    fn addgold_0x0066ab30_on_a_stranger_leaves_the_party_purse() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(40), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(6), O(stranger), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(4), O(stranger), I(0)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(10)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(40)]);
    }

    /// ADDGOLD (0x0066AB30): `GetCreatureById` (0x005D58C0) finds no creature for a placeable or OBJECT_INVALID; the
    /// JZ at 0x0066AB9E skips the add and the notice.
    #[test]
    fn addgold_0x0066ab30_on_a_non_creature_does_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(20), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        for o in [chest, OBJECT_INVALID] {
            assert!(call(&mut w, hero, ADD_CREATURE_MONEY, &[I(9), O(o), I(1)]).is_empty());
            assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(o)]), [I(0)]);
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(20)]);
        assert!(take_alert_requests(&mut w).is_empty());
    }

    /// ADDGOLD (0x0066AB30): an active member, bNotify set and an amount not 0: one `Notifications::AddMoney(amount)`
    /// (0x0066ABF9 to 0x0066AC04), the amount as given, a debit's negative; not the change of the total.
    #[test]
    fn addgold_0x0066ab30_notifies_the_amount_for_an_active_member() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        let member = w.add(ObjectType::Creature, "m", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(100), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(12), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(12)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(-30), O(member), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(-30)]);
        // From i32::MAX the total wraps, the notice is still the amount.
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(i32::MAX), O(hero), I(0)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(2), O(hero), I(1)]);
        assert_eq!(take_alert_requests(&mut w), [Money(2)]);
    }

    /// ADDGOLD (0x0066AB30): no notice with bNotify 0 (0x0066ABE5), an amount of 0 (0x0066ABEC), or a creature
    /// `IsInParty` (0x00631830, the JZ at 0x0066ABDE) does not answer for: a stranger, a pool member at camp. The money
    /// is still added.
    #[test]
    fn addgold_0x0066ab30_gives_no_notice_without_notify_amount_or_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(50), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(5), O(hero), I(0)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(55)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(0), O(hero), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(3), O(stranger), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(stranger)]), [I(3)]);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(4), O(camp), I(1)]);
        assert!(take_alert_requests(&mut w).is_empty());
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(59)]);
    }

    /// ADDGOLD (0x0066AB30) pops the amount (0x0066AB4D), the object (0x0066AB6C), then bNotify (0x0066AB80).
    #[test]
    fn addgold_0x0066ab30_pops_amount_object_then_notify() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, ADD_CREATURE_MONEY, &[I(8), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(8)]);
        assert_eq!(take_alert_requests(&mut w), [Money(8)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60): `PartyTactics::Of` (0x007AD0D0) finds tactics for a pool member, active or at camp,
    /// and its Enabled byte (+0x5C, read at 0x0066AC96) is pushed as 1 while the AI is on.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_1_for_a_pool_member_with_ai_on() {
        let mut w = World::default();
        let hero = w.hero();
        let active = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let camp = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
        for o in [hero, active, camp] {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(o)]), [I(1)], "creature {o}");
        }
    }

    /// ISPARTYAIENABLED (0x0066AC60): the pushed int is the tactics' Enabled as it stands: 0 once the AI is switched off,
    /// 1 again once it is back on.
    #[test]
    fn ispartyaienabled_0x0066ac60_follows_the_ai_switch() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        set_party_ai(&mut w, f, false);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(hero)]), [I(1)]);
        set_party_ai(&mut w, f, true);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60): with no tactics (`PartyTactics::Of` null: a creature outside the pool, a placeable,
    /// OBJECT_INVALID) the JZ at 0x0066AC91 keeps the 0 set at 0x0066AC6D.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_0_without_tactics() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [stranger, chest, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(o)]), [I(0)], "object {o}");
        }
    }

    /// ISPARTYAIENABLED (0x0066AC60): a creature removed from the pool has no tactics, so 0 though its AI was never
    /// switched off; joining again gives 1.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_0_after_leaving_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60) pops one object (0x0066AC6F) and pushes one int (0x0066ACA5); asking changes
    /// neither the switch nor the creature's place in the party.
    #[test]
    fn ispartyaienabled_0x0066ac60_pushes_one_int_and_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        set_party_ai(&mut w, f, false);
        let state = follower_state(&w, f);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        }
        assert!(!party_ai(&w, f));
        assert_eq!(follower_state(&w, f), state);
        assert!(in_pool(&w, f));
    }

    /// SETGOLD (0x0066AA00) pops the amount (0x0066AA1D), the object (0x0066AA3C), then bNotify (0x0066AA50).
    #[test]
    fn setgold_0x0066aa00_pops_amount_object_then_notify() {
        use crate::gui::AlertRequest::Money;
        let mut w = World::default();
        let hero = w.hero();
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(0), O(hero), I(0)]);
        let _ = take_alert_requests(&mut w);
        call(&mut w, hero, SET_CREATURE_MONEY, &[I(7), O(hero), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(7)]);
        assert_eq!(take_alert_requests(&mut w), [Money(7)]);
    }

    #[test]
    fn followers_join_lead_and_approve() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "follower", "", w.module(), Vec3::ZERO);
        let party = |w: &mut World| call(w, hero, GET_PARTY_LIST, &[O(hero)]);
        assert_eq!(party(&mut w), [Value::array(0x43, vec![O(hero)])]);
        // GETPARTYSIZE counts the same list.
        assert_eq!(call(&mut w, hero, GET_PARTY_SIZE, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)]);
        // Not a member, still controlled (#34: SetSelection takes any creature); then back.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(f)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(hero)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(hero)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        // The hero is ACTIVE from the start (RewardXP's "is party member"); a follower INVALID
        // until set.
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(ACTIVE)]);
        assert_eq!(party(&mut w), [Value::array(0x43, vec![O(hero), O(f)])]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(f)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(f)]), [I(1)]);
        // Control doesn't move the leader (#34).
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(hero)]);
        // Leaving the party gives control back; it stays in the pool.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        assert_eq!(
            call(&mut w, hero, GET_PARTY_POOL_LIST, &[]),
            [Value::array(0x43, vec![O(hero), O(f)])]
        );
        // Approval moves only once enabled, within -100..100, and is lost when disabled.
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(150), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(APPROVAL)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        // Disabling then enabling again: approval 0 and no description.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-30), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-30)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(-30)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
        assert!(!w.get(f).unwrap().state.contains_key("approval_description"));
        // Following outside the party: not for one in the pool; out of it, added and made
        // active. Removed, it stays active.
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        w.get_mut(f).unwrap().active = false;
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(1)]);
        assert!(w.get(f).unwrap().active);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(f)]);
        assert!(w.party_state.non_party.is_empty());
        assert!(w.get(f).unwrap().active);
        // The heartbeat is kept until ended.
        call(&mut w, hero, INIT_HEARTBEAT, &[O(f), Value::Float(2.0)]);
        assert_eq!(w.get(f).unwrap().creature.heartbeat, Some(2.0));
        call(&mut w, hero, END_HEARTBEAT, &[O(f)]);
        assert_eq!(w.get(f).unwrap().creature.heartbeat, None);
    }

    #[test]
    fn init_heartbeat_keeps_the_interval_as_given() {
        // ForScript_InitHeartbeat (0x0069F440): FLD/FSTP of the float to +0xC98, with no clamp or rounding.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for interval in [2.5, 0.0, -3.0, 0.1] {
            call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(interval)]);
            assert_eq!(w.get(c).unwrap().creature.heartbeat, Some(interval));
        }
    }

    #[test]
    fn init_heartbeat_resets_the_running_sum() {
        // FLDZ/FSTP to +0xC9C: the sum toward an earlier heartbeat is discarded.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.heartbeat = Some(1.0);
        w.get_mut(c).unwrap().creature.timers.heartbeat_s = 0.9;
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.0);
    }

    #[test]
    fn init_heartbeat_makes_the_next_heartbeat_wait_a_whole_interval() {
        // With the sum reset, the update's heartbeat (0x006BE889) counts from 0: half an interval later the sum is
        // that half, not past the interval, where 0.9 + 0.5 would have fired and reset it.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.heartbeat = Some(1.0);
        w.get_mut(c).unwrap().creature.timers.heartbeat_s = 0.9;
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        crate::game::creature_update::heartbeat(&mut w, c, 500.0);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.5);
    }

    /// InitHeartbeat (0x00666380) looks the id up with `GetCreatureById` (0x005D58C0 at 0x006663B4): a placeable, the
    /// module, OBJECT_INVALID and an id with no object find no creature, and the JZ at 0x006663E3 skips 0x0069F440.
    #[test]
    fn init_heartbeat_0x00666380_does_nothing_on_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        w.get_mut(chest).unwrap().creature.timers.heartbeat_s = 0.7;
        let module = w.module();
        for o in [chest, module, OBJECT_INVALID, 9999] {
            call(&mut w, hero, INIT_HEARTBEAT, &[O(o), Value::Float(2.0)]);
        }
        let chest = w.get(chest).unwrap();
        assert_eq!(chest.creature.heartbeat, None);
        assert_eq!(chest.creature.timers.heartbeat_s, 0.7);
        assert_eq!(w.get(module).unwrap().creature.heartbeat, None);
    }

    /// EndHeartbeat (0x00666400) on a creature: ForScript_EndHeartbeat (0x0069F460) makes the interval 0, which the
    /// update's heartbeat (0x006BE889, `> 0` only) never counts toward: however long the update, no sum gathers.
    #[test]
    fn end_heartbeat_0x00666400_stops_the_creatures_heartbeat() {
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        call(&mut w, hero, END_HEARTBEAT, &[O(c)]);
        assert!(w.get(c).unwrap().creature.heartbeat.is_none_or(|i| i == 0.0));
        crate::game::creature_update::heartbeat(&mut w, c, 5000.0);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.0);
    }

    /// 0x0069F460's FSTP to +0xC9C: the sum gathered toward the next heartbeat is 0 after EndHeartbeat, so a heartbeat
    /// begun again counts from 0 (half an interval later the sum is that half).
    #[test]
    fn end_heartbeat_0x00666400_resets_the_running_sum() {
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        w.get_mut(c).unwrap().creature.timers.heartbeat_s = 0.9;
        call(&mut w, hero, END_HEARTBEAT, &[O(c)]);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.0);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        crate::game::creature_update::heartbeat(&mut w, c, 500.0);
        assert_eq!(w.get(c).unwrap().creature.timers.heartbeat_s, 0.5);
    }

    /// 0x00666400 looks the id up with `GetCreatureById` (0x005D58C0 at 0x0066642F): a placeable, OBJECT_INVALID and an
    /// id with no object find no creature, and the JZ at 0x00666436 skips 0x0069F460.
    #[test]
    fn end_heartbeat_0x00666400_does_nothing_on_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        {
            let o = w.get_mut(chest).unwrap();
            o.creature.heartbeat = Some(2.0);
            o.creature.timers.heartbeat_s = 0.7;
        }
        for o in [chest, OBJECT_INVALID, 9999] {
            call(&mut w, hero, END_HEARTBEAT, &[O(o)]);
        }
        let chest = w.get(chest).unwrap();
        assert_eq!(chest.creature.heartbeat, Some(2.0));
        assert_eq!(chest.creature.timers.heartbeat_s, 0.7);
    }

    /// 0x00666400 pops one object (0x00666413) and pushes nothing (it returns 0 at 0x0066643F): a value beneath its
    /// argument stays on the stack, for a creature and for anything else.
    #[test]
    fn end_heartbeat_0x00666400_pops_one_object_and_pushes_nothing() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: END_HEARTBEAT,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [c, chest] {
            let (result, stack) = run(&mut w, hero, &[O(o), I(5)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(5)]);
        }
    }

    /// 0x00666380 pops the object (0x00666395) and then the float (0x006663CC) and pushes nothing (it returns 0 at
    /// 0x006663F4): a value beneath its two arguments stays on the stack, for a creature and for anything else.
    #[test]
    fn init_heartbeat_0x00666380_pops_object_then_float_and_pushes_nothing() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: INIT_HEARTBEAT,
                args: 2,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        let (result, stack) = run(&mut w, hero, &[O(c), Value::Float(3.0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        assert_eq!(w.get(c).unwrap().creature.heartbeat, Some(3.0));
        let (result, stack) = run(&mut w, hero, &[O(chest), Value::Float(3.0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    #[test]
    fn sub_state_locked_following_and_control() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        // Out of the pool, it has no follower entry: nothing is kept, the getters answer 0, and
        // GetFollowPartyLeader TRUE (Party.md).
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(4)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(a)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
        // In the pool, the sub-state and the lock round-trip.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(a)]), [I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(1)]);
        // A new follower-map entry follows (#34: made with 1, 0x0063A0D5), in the party or not,
        // until told not to.
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(0)]);
        // The primary controlled made uncontrollable gives control to the next controllable.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(b), I(0)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        // SetPrimaryControlled makes it controllable again.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(b)]);
        assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(0)]);
    }

    #[test]
    fn leader_control_and_party_ai() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // SetPartyLeader: any creature leads, control unchanged; a placeable does not.
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(stranger)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(door)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        // SetPrimaryControlled: control, the lead left (#34: the switch only compares it); a
        // placeable changes nothing (the exe crashes); a dead member is made controllable, not
        // controlled.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(door)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        w.set_dead_for_test(b, true);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(b), I(0)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        assert_eq!(w.get(b).unwrap().state["controllable"], 1);
        // The controlled made uncontrollable: the first of the party controllable and alive
        // (the hero), not the dead.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        // SetControllable on a placeable keeps nothing.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(door), I(0)]);
        assert!(!w.get(door).unwrap().state.contains_key("controllable"));
        // IsPartyAIEnabled: a pool member's tactics' Enabled; FALSE for anything with no tactics.
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(a)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(door)]), [I(0)]);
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

    /// AddToParty (0x0065E560) with the client's party: SetFollowerState(o, ACTIVE) (`PUSH 0x1` at 0x0065E5AF, CALL
    /// 0x0063B9A0 at 0x0065E5B2): a creature outside the pool joins the pool and the active party, ACTIVE.
    #[test]
    fn add_to_party_0x0065e560_makes_a_newcomer_an_active_member() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
        assert_eq!(follower_state(&w, g), ACTIVE);
        assert!(in_pool(&w, g));
        assert!(in_party(&w, g));
        assert_eq!(members(&w), [hero, g]);
    }

    /// 0x0065E560 on a pool member out of the active party (AVAILABLE): ACTIVE brings it back into the party.
    #[test]
    fn add_to_party_0x0065e560_brings_a_pooled_follower_into_the_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        assert!(!in_party(&w, f));
        call(&mut w, hero, ADD_TO_PARTY, &[O(f), O(hero)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(members(&w), [hero, f]);
    }

    /// 0x0065E560 acts on the first object popped (0x0065E56D into [ESP], passed at 0x0065E5AC); the second (0x0065E58C,
    /// [ESP+4]) is never read: whatever it is, only the first joins, and the second is left as it was.
    #[test]
    fn add_to_party_0x0065e560_uses_the_first_object_only() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let h = w.add(ObjectType::Creature, "h", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(h)]);
        assert!(in_party(&w, g));
        assert!(!in_pool(&w, h));
        assert_eq!(follower_state(&w, h), 0);
        let k = w.add(ObjectType::Creature, "k", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADD_TO_PARTY, &[O(k), O(OBJECT_INVALID)]);
        assert!(in_party(&w, k));
        assert_eq!(members(&w), [hero, g, k]);
    }

    /// 0x0065E560 with no client party (the JZs at 0x0065E5A3 and 0x0065E5AA skip the call): nothing changes, the creature
    /// stays outside the pool and the party.
    #[test]
    fn add_to_party_0x0065e560_does_nothing_with_no_party() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let pool_before = pool(&w);
        call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
        assert_eq!(follower_state(&w, g), 0);
        assert!(!in_pool(&w, g));
        assert!(!in_party(&w, g));
        assert_eq!(pool(&w), pool_before);
    }

    /// 0x0065E560 answers 0 (`XOR EAX,EAX` at 0x0065E5B7) and pushes nothing, with a party and without one.
    #[test]
    fn add_to_party_0x0065e560_pushes_no_value() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        assert!(call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]).is_empty());
        let party = w.party();
        w.destroy(party);
        let k = w.add(ObjectType::Creature, "k", "", w.module(), Vec3::ZERO);
        assert!(call(&mut w, hero, ADD_TO_PARTY, &[O(k), O(hero)]).is_empty());
    }

    /// RemoveFromParty (0x0065E5C0) with the client's party: SetFollowerState(o, 0) (`PUSH 0x0` at 0x0065E5FF, CALL
    /// 0x0063B9A0 at 0x0065E602): a member not the sole one leaves the active party and the pool, its state 0.
    #[test]
    fn remove_from_party_0x0065e5c0_takes_a_member_out_of_party_and_pool() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert!(!in_party(&w, f));
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(members(&w), [hero]);
        assert_eq!(pool(&w), [hero]);
    }

    /// 0x0065E5C0 on a pool member outside the active party (AVAILABLE): state 0's `Remove` answers true for it, so it
    /// leaves the pool too.
    #[test]
    fn remove_from_party_0x0065e5c0_takes_a_parked_follower_out_of_the_pool() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        assert!(in_pool(&w, f));
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(pool(&w), [hero]);
    }

    /// 0x0065E5C0 through SetFollowerState's refusals: the hero never leaves the pool (`RemoveFromPartyPool` 0x0063B8B0),
    /// and the active party's sole member stays in it (`CCParty::Remove` 0x006377E0).
    #[test]
    fn remove_from_party_0x0065e5c0_keeps_the_hero_and_the_sole_member() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
        assert!(in_pool(&w, hero));
        assert_eq!(pool(&w), [hero, f]);

        let mut w = World::default();
        let hero = w.hero();
        assert_eq!(members(&w), [hero]);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(pool(&w), [hero]);
        assert!(in_party(&w, hero));
    }

    /// 0x0065E5C0 with no client party (the JZs at 0x0065E5F3 and 0x0065E5FA skip the call): nothing changes, the member
    /// stays ACTIVE in the pool.
    #[test]
    fn remove_from_party_0x0065e5c0_does_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let pool_before = pool(&w);
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert!(in_pool(&w, f));
        assert_eq!(pool(&w), pool_before);
    }

    /// 0x0065E5C0 answers 0 (`XOR EAX,EAX` at 0x0065E607) and pushes nothing, with a party and without one.
    #[test]
    fn remove_from_party_0x0065e5c0_pushes_no_value() {
        let (mut w, hero, f) = hero_and_follower();
        assert!(call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]).is_empty());
        let party = w.party();
        w.destroy(party);
        assert!(call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]).is_empty());
    }

    /// SetFollowerState's handler (0x0065E6E0) pops the object (0x0065E732), then the state (0x0065E750), and with the
    /// client's party calls `ScriptBackend::SetFollowerState` with both (CALL 0x0063B9A0 at 0x0065E9B4): ACTIVE puts a
    /// newcomer in the pool and the active party.
    #[test]
    fn set_follower_state_0x0065e6e0_active_makes_a_newcomer_a_member() {
        let mut w = World::default();
        let hero = w.hero();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
        assert_eq!(follower_state(&w, g), ACTIVE);
        assert!(in_pool(&w, g));
        assert_eq!(members(&w), [hero, g]);
    }

    /// 0x0065E6E0 passes the state as given: AVAILABLE parks a member in the pool, and 0 then takes it out of the pool.
    #[test]
    fn set_follower_state_0x0065e6e0_passes_the_state_as_given() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(follower_state(&w, f), AVAILABLE);
        assert!(in_pool(&w, f));
        assert!(!in_party(&w, f));
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(members(&w), [hero]);
    }

    /// 0x0065E6E0 with no client party (the JZs to 0x0065E9B9 at 0x0065E767 and 0x0065E776): SetFollowerState is skipped,
    /// so a member stays ACTIVE in the pool and a newcomer stays outside it.
    #[test]
    fn set_follower_state_0x0065e6e0_does_nothing_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let pool_before = pool(&w);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
        assert_eq!(follower_state(&w, f), ACTIVE);
        assert_eq!(follower_state(&w, g), 0);
        assert!(!in_pool(&w, g));
        assert_eq!(pool(&w), pool_before);
    }

    /// 0x0065E6E0's telemetry branch (the pool join 'FJON' and leave 'FLEV' kinds) always ends at the call (0x0065E9A8): a
    /// join and a leave by the script leave the party just as `ScriptBackend::SetFollowerState` alone does.
    #[test]
    fn set_follower_state_0x0065e6e0_ends_as_set_follower_state_alone() {
        let script = |states: &[i32]| {
            let mut w = World::default();
            let hero = w.hero();
            let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
            for &s in states {
                call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(s)]);
            }
            (members(&w), pool(&w), follower_state(&w, g), in_pool(&w, g))
        };
        let host = |states: &[i32]| {
            let mut w = World::default();
            let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
            for &s in states {
                set_follower_state(&mut w, g, s);
            }
            (members(&w), pool(&w), follower_state(&w, g), in_pool(&w, g))
        };
        for states in [&[ACTIVE][..], &[ACTIVE, 0], &[AVAILABLE], &[ACTIVE, AVAILABLE, ACTIVE]] {
            assert_eq!(script(states), host(states), "states {states:?}");
        }
    }

    /// 0x0065E6E0 pushes nothing (`XOR EAX,EAX` at 0x0065E9B9), with a party and without one.
    #[test]
    fn set_follower_state_0x0065e6e0_pushes_no_value() {
        let (mut w, hero, f) = hero_and_follower();
        assert!(call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]).is_empty());
        let party = w.party();
        w.destroy(party);
        assert!(call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]).is_empty());
    }

    #[test]
    fn unavailable_and_suspended_followers_stay_in_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let jowan = w.add(ObjectType::Creature, "bhm100cr_jowan", "", w.module(), Vec3::ZERO);
        let lily = w.add(ObjectType::Creature, "bhm200cr_lily", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(ACTIVE)]);
        // JOWAN_BETRAYED: both UNAVAILABLE, out of the party, in its pool still; one SUSPENDED
        // alike. LOADING (6) changes nothing; INVALID takes it out of the pool.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(UNAVAILABLE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(SUSPENDED)]);
        assert_eq!(members(&w), [hero]);
        assert_eq!(
            call(&mut w, hero, GET_PARTY_POOL_LIST, &[]),
            [Value::array(0x43, vec![O(hero), O(jowan), O(lily)])]
        );
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(6)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(lily)]), [I(SUSPENDED)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(0)]);
        assert_eq!(pool(&w), [hero, lily]);
    }

    #[test]
    fn a_follower_joining_the_active_party_takes_the_party_group() {
        // #68: Alistair's template is GROUP_NEUTRAL, WR_SetFollowerState's other states give
        // GROUP_FRIENDLY, and joining the active party (0x00637560) gives the party's group, so
        // what is hostile to the hero (the Wilds' wolves, group 4) is hostile to him and his AI
        // finds enemies to fight.
        let mut w = World::default();
        let hero = w.hero();
        let alistair = w.add(ObjectType::Creature, "gen00fl_alistair", "", w.module(), Vec3::ZERO);
        w.set_hostile(0, 4, true);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(AVAILABLE)]);
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
        assert!(!w.hostile(crate::game::combat::perception::group(&w, alistair), 4));
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
        assert_eq!(crate::game::combat::perception::group(&w, alistair), 0);
        assert!(w.hostile(crate::game::combat::perception::group(&w, alistair), 4));
        // Already a member: a script's SetGroupId stands through ACTIVE again (the join skips a
        // creature already in the party's lists).
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
        assert_eq!(crate::game::combat::perception::group(&w, alistair), 5);
        // Out of the party again, the scripts' own group (FRIENDLY) is theirs to set.
        call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(UNAVAILABLE)]);
        assert_eq!(crate::game::combat::perception::group(&w, alistair), 2);
    }

    /// Creatures in the hero's area holding no level (+0x2B0 -1) and in no list: placed, they were given one
    /// (SetLocation 0x00696F90 runs `UpdateAILevel`), which `ClearAILevel` (0x0064B240) takes back.
    fn unlevelled(w: &mut World, n: usize) -> Vec<u32> {
        let here = w.get(w.hero()).unwrap().area;
        (0..n)
            .map(|i| {
                let id = w.add(ObjectType::Creature, &format!("u{i}"), "", here, Vec3::ZERO);
                clear_ai_level(w, id);
                id
            })
            .collect()
    }

    /// The five level lists as they stand.
    fn all_lists(w: &World) -> Vec<Vec<u32>> {
        (0..5).map(|l| w.slice.list(l).to_vec()).collect()
    }

    /// `AIMaster::ClearAILevel` (0x0064B240): an object at a level of 0..=4 is erased from that level's list
    /// (`LevelList::Remove` 0x0064B210, CALL at 0x0064B263), the others on it keeping their order.
    #[test]
    fn clear_ai_level_0x0064b240_erases_the_object_from_its_list_in_order() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 3);
        for &id in &ids {
            store_ai_level(&mut w, id, 2);
        }
        assert_eq!(w.slice.list(2), ids.as_slice());
        clear_ai_level(&mut w, ids[1]);
        assert_eq!(w.slice.list(2), &[ids[0], ids[2]]);
        for l in [0, 1, 3, 4] {
            assert!(!w.slice.list(l).contains(&ids[1]));
        }
    }

    /// `AIMaster::ClearAILevel` (0x0064B240) then stores -1 through slot 0x150 (CALL at 0x0064B27B): the object is no
    /// longer updated.
    #[test]
    fn clear_ai_level_0x0064b240_leaves_the_object_at_minus_1() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 1);
        store_ai_level(&mut w, ids[0], 3);
        assert!(updated(&w, ids[0]));
        clear_ai_level(&mut w, ids[0]);
        assert_eq!(ai_level(&w, ids[0]), -1);
        assert!(!updated(&w, ids[0]));
    }

    /// `LevelList::Remove` (0x0064B210) answers 1 whether or not the id was listed (MOV EAX,1 at 0x0064B22D), so
    /// `ClearAILevel` (0x0064B240) stores -1 (the `JNZ` at 0x0064B26D never taken) for an object holding a level its list
    /// does not have.
    #[test]
    fn clear_ai_level_0x0064b240_stores_minus_1_though_the_list_lacks_the_object() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 1);
        w.get_mut(ids[0]).unwrap().state.insert("ai_level", 1);
        assert!(w.slice.list(1).is_empty(), "held but not listed");
        clear_ai_level(&mut w, ids[0]);
        assert_eq!(ai_level(&w, ids[0]), -1);
    }

    /// `AIMaster::ClearAILevel` (0x0064B240) of an object holding a level outside 0..=4 (`CMP ESI, 4; JA` at 0x0064B24D,
    /// unsigned, -1 included) returns 0 untouched: its level and every list stay as they were.
    #[test]
    fn clear_ai_level_0x0064b240_a_level_outside_0_to_4_changes_nothing() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        store_ai_level(&mut w, ids[1], 2);
        let before = all_lists(&w);
        clear_ai_level(&mut w, ids[0]);
        assert_eq!(ai_level(&w, ids[0]), -1);
        assert_eq!(all_lists(&w), before);
        w.get_mut(ids[0]).unwrap().state.insert("ai_level", MAX_AI_LEVEL + 1);
        clear_ai_level(&mut w, ids[0]);
        assert_eq!(ai_level(&w, ids[0]), MAX_AI_LEVEL + 1);
        assert_eq!(all_lists(&w), before);
    }

    /// A placeable holds level 0 from its making (`SetAILevel(this, 0)` in `CCPlaceable::InitFields` at 0x0074EF7A), so
    /// `AIMaster::ClearAILevel` (0x0064B240) takes it off list 0 and leaves it at -1.
    #[test]
    fn clear_ai_level_0x0064b240_takes_a_new_placeable_off_level_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        assert_eq!(held_ai_level(&w, p), 0);
        assert!(w.slice.list(0).contains(&p), "made at level 0");
        clear_ai_level(&mut w, p);
        assert_eq!(held_ai_level(&w, p), -1);
        assert!(!w.slice.list(0).contains(&p));
    }

    /// A trigger and an area of effect hold level 0 from their making too (`SetAILevel(this, 0)` at 0x0079B20B and
    /// 0x007E6085), so `AIMaster::ClearAILevel` (0x0064B240) takes each off list 0 and leaves it at -1, where a later
    /// frame does not list it again.
    #[test]
    fn clear_ai_level_0x0064b240_takes_a_new_trigger_and_area_of_effect_off_level_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let t = w.add(ObjectType::Trigger, "t", "", here, Vec3::ZERO);
        let a = w.add(ObjectType::AreaOfEffect, "a", "", here, Vec3::ZERO);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        for o in [t, a] {
            assert!(w.slice.list(0).contains(&o), "made at level 0");
            clear_ai_level(&mut w, o);
            assert_eq!(held_ai_level(&w, o), -1);
            assert!(!w.slice.list(0).contains(&o));
        }
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        assert!(!w.slice.list(0).contains(&t) && !w.slice.list(0).contains(&a));
    }

    /// `AIMaster::SetAILevel` (0x0064B400) clears the level held before it lists the new one (CALL at 0x0064B420), reading
    /// the same +0x2B0: a new placeable moved to level 2 leaves list 0, on which it was made.
    #[test]
    fn clear_ai_level_0x0064b240_set_ai_level_moves_a_new_placeable_off_level_0() {
        let mut w = World::default();
        let here = w.get(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        assert!(w.slice.list(0).contains(&p), "made at level 0");
        store_ai_level(&mut w, p, 2);
        assert!(!w.slice.list(0).contains(&p));
        assert_eq!(w.slice.list(2), &[p]);
        assert_eq!(held_ai_level(&w, p), 2);
    }

    /// `AIMaster::SetAILevel` (0x0064B400): `CMP EDI, 4; JA` at 0x0064B40C is unsigned, so a level above 4 and -1 alike
    /// return 0 before anything is touched: the object keeps its level and its place, no list changes.
    #[test]
    fn set_ai_level_0x0064b400_a_level_past_4_or_minus_1_changes_nothing() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        store_ai_level(&mut w, a, 2);
        store_ai_level(&mut w, b, 2);
        let before = all_lists(&w);
        for level in [MAX_AI_LEVEL + 1, -1] {
            store_ai_level(&mut w, a, level);
            assert_eq!(ai_level(&w, a), 2);
            assert_eq!(all_lists(&w), before);
        }
    }

    /// A null object (`TEST ESI, ESI; JZ` at 0x0064B414) returns 0: no list changes.
    #[test]
    fn set_ai_level_0x0064b400_no_object_changes_nothing() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 1);
        store_ai_level(&mut w, ids[0], 1);
        let before = all_lists(&w);
        store_ai_level(&mut w, crate::scripting::value::OBJECT_INVALID, 1);
        assert_eq!(all_lists(&w), before);
    }

    /// An object holding a level of 0..=4 is cleared from it first (`ClearAILevel`, CALL at 0x0064B420): it is listed at
    /// the new level only, the rest of the old list keeping their order.
    #[test]
    fn set_ai_level_0x0064b400_takes_the_object_off_its_old_list() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        for id in [a, b, c] {
            store_ai_level(&mut w, id, 1);
        }
        store_ai_level(&mut w, b, 3);
        assert_eq!(w.slice.list(1), &[a, c]);
        assert_eq!(w.slice.list(3), &[b]);
        assert_eq!(ai_level(&w, b), 3);
    }

    /// The object is appended to the end of the new level's list (`AddUnique` 0x0064B451, a `push_back`), after those
    /// there in their order, and the level is stored on it (slot 0x150, CALL at 0x0064B467).
    #[test]
    fn set_ai_level_0x0064b400_appends_to_the_new_list_and_stores_the_level() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        store_ai_level(&mut w, a, 0);
        store_ai_level(&mut w, b, 0);
        assert_eq!(ai_level(&w, c), -1);
        store_ai_level(&mut w, c, 0);
        assert_eq!(w.slice.list(0), &[a, b, c]);
        assert_eq!(ai_level(&w, c), 0);
    }

    /// The only test of +0x2B0 is against -1 (0x0064B416): set to the level it holds, the object is cleared (0x0064B420)
    /// and appended again (0x0064B451), so it goes to the end of its own list.
    #[test]
    fn set_ai_level_0x0064b400_the_level_held_set_again_goes_to_the_end() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        for id in [a, b, c] {
            store_ai_level(&mut w, id, 2);
        }
        store_ai_level(&mut w, a, 2);
        assert_eq!(w.slice.list(2), &[b, c, a]);
        assert_eq!(ai_level(&w, a), 2);
    }

    /// `CCParty::Deselect` (0x00639DB0): a creature not selected changes nothing, even where one other is selected (its own
    /// `VectorContains` test); a selected one is taken out of several, and the only one selected cycles to the next.
    #[test]
    fn deselect_0x00639db0_tests_the_selection_itself() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        assert_eq!(selection(&w), [hero]);
        w.party_state.selection_changed = false;
        deselect(&mut w, a);
        assert_eq!(selection(&w), [hero], "not selected: the selection stays");
        assert!(!w.party_state.selection_changed);
        // SetControllable(FALSE) on an unselected creature leaves the one selected (Deselect at 0x006A5F6A).
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(selection(&w), [hero]);
    }

    /// 0x00639DD9: a selected id whose creature is gone (`GetCreatureById` null) changes nothing: the stored list keeps it
    /// and the others.
    #[test]
    fn deselect_0x00639db0_an_id_with_no_creature_changes_nothing() {
        let (mut w, hero, a, _) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.party_state.selection = vec![a, GONE, hero];
        w.party_state.selection_changed = false;
        deselect(&mut w, GONE);
        assert_eq!(w.party_state.selection, [a, GONE, hero]);
        assert!(!w.party_state.selection_changed);
    }

    /// 0x00639E0C-0x00639E13: one of several selected, not the first, is taken out, the rest in their order; control stays
    /// with the first and the change is marked.
    #[test]
    fn deselect_0x00639db0_takes_one_of_several_out() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a, b],
            true
        ));
        w.party_state.selection_changed = false;
        deselect(&mut w, a);
        assert_eq!(selection(&w), [hero, b]);
        assert_eq!(controlled(&w), hero);
        assert!(w.party_state.selection_changed);
    }

    /// 0x00639E38: the observer run after the removal (`OnSelectionChanged` 0x00637220 -> `CCPlayer::SetControlled`
    /// 0x0069D540) passes control to the new first when the first was taken out: both AI levels are chosen again (slot 0x154
    /// at 0x0069D5C2 and 0x0069D5CE), the new first the controlled one's and the old a member's.
    #[test]
    fn deselect_0x00639db0_the_first_taken_out_passes_control_and_the_ai_levels() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a, b],
            true
        ));
        update_all_ai_levels(&mut w);
        assert_eq!(ai_level(&w, hero), AI_CONTROLLED);
        assert_eq!(ai_level(&w, a), AI_MEMBER);
        deselect(&mut w, hero);
        assert_eq!(selection(&w), [a, b]);
        assert_eq!(controlled(&w), a);
        assert_eq!(ai_level(&w, a), AI_CONTROLLED);
        assert_eq!(ai_level(&w, hero), AI_MEMBER);
    }

    /// 0x00639DFA-0x00639DFE: the only one selected is not dropped: `CycleSelection(1)` gives the selection to the next
    /// character; with none other it stays.
    #[test]
    fn deselect_0x00639db0_the_only_one_selected_cycles_on() {
        let (mut w, hero, a, _) = hero_a_b();
        deselect(&mut w, hero);
        assert_eq!(selection(&w), [a]);
        let mut alone = World::default();
        let h = alone.hero();
        deselect(&mut alone, h);
        assert_eq!(selection(&alone), [h]);
    }

    /// 0x00639DE6-0x00639DFE: the count is of the selected creatures. The exe's list holds no id whose creature is gone
    /// (`~CCCreature` 0x006BAFE0 -> `CCParty::Remove`; `RebuildSelectionIds` 0x00634260), so an id left in Paragon's stored
    /// list by a destroyed creature is not counted: the one creature selected cycles on, and somebody stays controlled.
    #[test]
    fn deselect_0x00639db0_does_not_count_an_id_with_no_creature() {
        let (mut w, _, a, b) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.party_state.selection = vec![a, GONE];
        deselect(&mut w, a);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
    }

    /// The death's sub-action (0x007AAC10, CALL at 0x007AB4C2) deselects a creature of the party: [`on_death`] for the hero,
    /// the only one selected, hands control to the next character; a creature outside the party is left selected.
    #[test]
    fn deselect_0x00639db0_a_party_death_hands_control_on() {
        let (mut w, hero, a, _) = hero_a_b();
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[a, stranger],
            true
        ));
        on_death(&mut w, stranger);
        assert_eq!(selection(&w), [a, stranger]);
    }

    #[test]
    fn selection_control_and_the_leader() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        assert_eq!(selection(&w), [hero]);
        // A click's select: control to it, AI levels 4 and 3, ON_SELECT to it; queues kept.
        w.add_command(hero, crate::game::commands::CommandData::default());
        assert!(select(
            &mut crate::scripting::functions::Functions::new(&mut w),
            a,
            false
        ));
        assert_eq!(controlled(&w), a);
        assert_eq!(w.get(a).unwrap().state.get("ai_level"), Some(&4));
        assert_eq!(w.get(hero).unwrap().state.get("ai_level"), Some(&3));
        assert_eq!(w.get(hero).unwrap().commands.len(), 1);
        let (to, q) = w.next_due_to().unwrap();
        assert_eq!(
            (to, q.event.kind, q.event.creator, q.event.target),
            (a, ON_SELECT, a, a)
        );
        assert!(
            q.event.objects.is_empty(),
            "no data: creator and target alone (0x00639F34-0x00639F4A)"
        );
        // SetPrimaryControlled: no ON_SELECT.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
        assert_eq!(controlled(&w), b);
        assert!(w.next_due_to().is_none());
        // Shift adds without moving control; IsControlled answers for every one selected.
        select(&mut crate::scripting::functions::Functions::new(&mut w), hero, true);
        assert_eq!(selection(&w), [b, hero]);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(a)]), [I(0)]);
        select(&mut crate::scripting::functions::Functions::new(&mut w), hero, true);
        assert_eq!(selection(&w), [b]);
        // Select all, and back to the first selected.
        select_all(&mut w);
        assert_eq!(selection(&w), [b, hero, a]);
        select_all(&mut w);
        assert_eq!(selection(&w), [b]);
        // The next character, past the uncontrollable; the only one deselected gives way.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        select_next(&mut w, 1);
        assert_eq!(controlled(&w), a);
        deselect(&mut w, a);
        assert_eq!(controlled(&w), b);
        // SetPartyLeader leads without control, and heads the party's order.
        call(&mut w, hero, SET_PARTY_LEADER, &[O(a)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(a)]);
        assert_eq!(controlled(&w), b);
        assert_eq!(members_in_order(&w), [a, hero, b]);
    }

    #[test]
    fn the_selection_starts_as_the_hero_and_is_never_the_hero_by_default() {
        // A world started directly (the load's stand-in) selects the hero, led by it.
        let mut w = World::default();
        let hero = w.hero();
        assert_eq!(w.party_state.selection, [hero]);
        assert_eq!(controlled(&w), hero);
        assert_eq!(leader(&w), hero);
        // A new game's join, as chargen's end makes it, from an empty selection: [hero], leader hero.
        w.party_state.selection.clear();
        w.party_state.leader = OBJECT_INVALID;
        assert_eq!(selection(&w), Vec::<u32>::new());
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
        join_new_game(&mut w);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert_eq!(w.party_state.leader, hero);
        // A load's restore: the saved character, with none (-1) leaving the selection alone.
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        restore_selected(&mut w, OBJECT_INVALID, hero);
        assert_eq!(selection(&w), [hero]);
        restore_selected(&mut w, a, hero);
        assert_eq!(selection(&w), [a]);
        assert_eq!(leader(&w), hero);
    }

    #[test]
    fn the_hero_dying_selected_passes_control() {
        // A new game: the hero selected by the join. The hero falling with a member standing
        // gives the member control (the Korcari Wilds); the leader stays the hero.
        let mut w = World::default();
        let hero = w.hero();
        w.party_state.selection.clear();
        join_new_game(&mut w);
        let jory = w.add(ObjectType::Creature, "pre100cr_jory", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jory), I(ACTIVE)]);
        assert_eq!(selection(&w), [hero]);
        w.set_dead_for_test(hero, true);
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [jory]);
        assert_eq!(controlled(&w), jory);
        assert_eq!(leader(&w), hero);
    }

    #[test]
    fn with_everyone_dead_the_corpse_stays_selected() {
        let mut w = World::default();
        let hero = w.hero();
        let jory = w.add(ObjectType::Creature, "pre100cr_jory", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jory), I(ACTIVE)]);
        // A member that is uncontrollable is passed over, so no one qualifies.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(jory), I(0)]);
        w.set_dead_for_test(hero, true);
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        // Both dead, the last selected one stays selected.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(jory), I(1)]);
        w.set_dead_for_test(jory, true);
        on_death(&mut w, hero);
        assert_eq!(controlled(&w), hero);
        // Several selected: the dead one is only taken out.
        w.party_state.selection = vec![hero, jory];
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [jory]);
    }

    #[test]
    fn toggle_hold_party_0x0062f1f0_releases_a_held_party() {
        let mut w = World::default();
        w.party_state.hold = true;
        handle_message_toggle_hold_party_message(&mut w);
        assert!(!w.party_state.hold);
    }

    #[test]
    fn toggle_hold_party_0x0062f1f0_holds_a_free_party() {
        let mut w = World::default();
        w.party_state.hold = false;
        handle_message_toggle_hold_party_message(&mut w);
        assert!(w.party_state.hold);
    }

    #[test]
    fn toggle_hold_party_0x0062f1f0_always_takes_the_message() {
        let mut w = World::default();
        w.party_state.hold = false;
        assert!(handle_message_toggle_hold_party_message(&mut w));
        assert!(handle_message_toggle_hold_party_message(&mut w));
        assert!(!w.party_state.hold);
        // The run/walk toggle beside it is untouched.
        let run = w.party_state.run;
        handle_message_toggle_hold_party_message(&mut w);
        assert_eq!(w.party_state.run, run);
    }

    #[test]
    fn toggle_run_walk_0x0062ec60_makes_a_running_party_walk() {
        let mut w = World::default();
        w.party_state.run = true;
        handle_message_toggle_run_walk_message(&mut w);
        assert!(!w.party_state.run);
    }

    #[test]
    fn toggle_run_walk_0x0062ec60_makes_a_walking_party_run() {
        let mut w = World::default();
        w.party_state.run = false;
        handle_message_toggle_run_walk_message(&mut w);
        assert!(w.party_state.run);
    }

    #[test]
    fn toggle_run_walk_0x0062ec60_always_takes_the_message() {
        let mut w = World::default();
        w.party_state.run = true;
        assert!(handle_message_toggle_run_walk_message(&mut w));
        assert!(handle_message_toggle_run_walk_message(&mut w));
        assert!(w.party_state.run);
    }

    #[test]
    fn controlled_creature_id_0x00606f10_is_the_controlled_creature_not_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        set_selection(&mut w, a, false);
        assert_eq!(controlled(&w), a);
        // GetMainControlled reads the same field the callers of 0x00606F10 do.
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        // Several selected: the first is the controlled one.
        w.party_state.selection = vec![a, hero];
        assert_eq!(controlled(&w), a);
    }

    #[test]
    fn controlled_creature_id_0x00606f10_is_minus_one_with_nobody_controlled() {
        let mut w = World::default();
        let hero = w.hero();
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert_eq!(controlled(&w), u32::MAX); // the engine's -1
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    #[test]
    fn get_controlled_creature_0x00694990_is_the_selected_creature_not_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        w.party_state.selection = vec![a, hero];
        assert_eq!(controlled(&w), a);
    }

    #[test]
    fn get_controlled_creature_0x00694990_is_null_with_nobody_selected() {
        let mut w = World::default();
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    #[test]
    fn get_controlled_creature_0x00694990_is_a_creature_alone() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        // An id naming no creature (GetCreatureById 0x005D58C0 gives null for it): nobody.
        w.party_state.selection = vec![p];
        assert_eq!(controlled(&w), OBJECT_INVALID);
        // A selected creature since destroyed: nobody either.
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.party_state.selection = vec![a];
        w.destroy(a);
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    #[test]
    fn an_empty_selection_means_nobody_is_controlled() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        // Both uncontrollable: the sole selected hero is kept by Deselect (it is the only one left).
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert_eq!(controlled(&w), hero);
        // A selection set empty (a load's saved none with no joiner): nobody, and no cycling.
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert!(selection(&w).is_empty());
        select_next(&mut w, 1);
        select_all(&mut w);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(hero)]), [I(0)]);
        // SetControllable(FALSE) on the sole selected: Deselect passes control to the next living controllable.
        let mut w = World::default();
        let hero = w.hero();
        w.party_state.selection = vec![hero];
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        // a is controllable and alive: it is the controlled.
        assert_eq!(controlled(&w), a);
    }

    #[test]
    fn control_passes_on_leaving_the_party_and_dying() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // The controlled creature leaving the active party: the active party's first is selected.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(AVAILABLE)]);
        assert_eq!(selection(&w), [hero]);
        // A selected one dying is deselected; the only one selected gives way to the next.
        select(&mut crate::scripting::functions::Functions::new(&mut w), b, false);
        select(&mut crate::scripting::functions::Functions::new(&mut w), hero, true);
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [b]);
        w.set_dead_for_test(b, true);
        on_death(&mut w, b);
        // The only one selected, dead: the next character alive (the hero) is selected.
        assert_eq!(controlled(&w), hero);
        // Joining the active party activates; the sole member can't be made INVALID.
        w.get_mut(a).unwrap().active = false;
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        assert!(w.get(a).unwrap().active);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(hero), I(0)]);
        assert!(in_pool(&w, hero));
    }

    /// The controlled creature's orientation vector in the test of 0x00666650.
    const LEADER_ORIENTATION: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    #[test]
    fn the_follower_would_be_location() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // The hero at the origin facing +y: a in slot 0, b in slot 1, behind and to each side.
        let near = |p: Vec3, q: Vec3| (p - q).to_array().iter().all(|d| d.abs() < 1e-4);
        let spot = would_be_of(&mut w, a, hero, None).unwrap();
        assert!(near(spot, Vec3::new(-1.5, -1.0, 0.0)), "{spot:?}");
        let spot = would_be_of(&mut w, b, hero, None).unwrap();
        assert!(near(spot, Vec3::new(1.5, -1.0, 0.0)), "{spot:?}");
        // One in neither list: -1 (0x00631DE4), past the table; with no host to search, the leader's own place.
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        let spot = would_be_of(&mut w, stranger, hero, None).unwrap();
        assert!(near(spot, Vec3::new(0.0, 0.0, 0.0)), "{spot:?}");
        // The controlled creature itself: the exe answers false (0x00632640 `param_1 != param_2`).
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(would_be_of(&mut w, hero, hero, None), None);
        // The host's free ground replaces the slot's spot (the cleanup of `SlotLocation`).
        let free = w.get(hero).unwrap().position;
        let ground = |_: Vec3, _: Vec3| Some(free);
        assert_eq!(would_be_of(&mut w, a, hero, Some(&ground)), Some(free));
    }

    /// `get_follower_would_be_location` with a host-less `Functions` over `w`.
    fn would_be_of(
        w: &mut World,
        o: u32,
        leader: u32,
        ground: Option<crate::game::party::follow::Ground>,
    ) -> Option<Vec3> {
        crate::game::party::follow::get_follower_would_be_location(
            &crate::scripting::functions::Functions::new(w),
            o,
            leader,
            ground,
        )
    }

    /// A hero in an area with one ACTIVE follower `a` in it, for the tests of 0x00666650.
    fn hero_and_follower_in_area() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        (w, hero, area, a)
    }

    /// GetFollowerWouldBeLocation (0x00666650): the position is the spot 0x00632640 -> 0x00760810 gives the follower's
    /// slot behind the controlled creature (MOVAPS at 0x0066671D): slot 0 behind the hero at the origin is to its left.
    #[test]
    fn get_follower_would_be_location_0x00666650_positions_at_the_slots_spot() {
        let (mut w, hero, _, a) = hero_and_follower_in_area();
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        let l = kept_location(&w, &got);
        assert_eq!(Some(l.position), would_be_of(&mut w, a, hero, None));
        let near = |p: Vec3, q: Vec3| (p - q).to_array().iter().all(|d| d.abs() < 1e-4);
        assert!(near(l.position, Vec3::new(-1.5, -1.0, 0.0)), "{:?}", l.position);
    }

    /// 0x00666650: the location holds the controlled creature's area (+0x254 at 0x00666714) and orientation vector
    /// (+0x130, MOVAPS at 0x00666725), not the follower's: a follower in another area and facing elsewhere is answered
    /// with the hero's.
    #[test]
    fn get_follower_would_be_location_0x00666650_takes_the_controlled_creatures_area_and_orientation() {
        let (mut w, hero, area, a) = hero_and_follower_in_area();
        w.get_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "", w.module(), Vec3::ZERO);
        {
            let f = w.get_mut(a).unwrap();
            f.area = elsewhere;
            f.orientation = Vec3::new(1.0, 0.0, 0.0);
        }
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        let l = kept_location(&w, &got);
        assert_eq!((l.area, l.orientation), (area, Some(LEADER_ORIENTATION)));
    }

    /// 0x00666650 for the controlled creature itself: 0x00632640 answers false (its `param_1 != param_2`, 0x00632652) and
    /// the default CScriptLocation (0x007ABD00) is pushed.
    #[test]
    fn get_follower_would_be_location_0x00666650_of_the_controlled_creature_is_the_default_location() {
        let (mut w, hero, _, _) = hero_and_follower_in_area();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        w.get_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(hero)]);
        assert_eq!(kept_location(&w, &got), Location::empty());
    }

    /// 0x00666650 for a creature in neither list: its slot is past the table (0x00760819) and, with no host to search,
    /// the answer is the controlled creature's own place, in its area and with its orientation.
    #[test]
    fn get_follower_would_be_location_0x00666650_past_the_table_is_the_controlled_creatures_place() {
        let (mut w, hero, area, _) = hero_and_follower_in_area();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        w.get_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::new(9.0, 9.0, 0.0));
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(stranger)]);
        let l = kept_location(&w, &got);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(3.0, 4.0, 0.0), Some(LEADER_ORIENTATION))
        );
    }

    /// 0x00666650 pops one object (0x0066668E) and pushes one location (StackPushEngineStructure type 1, 0x00666739): a
    /// value beneath its argument stays, under the answer.
    #[test]
    fn get_follower_would_be_location_0x00666650_pops_one_object_and_pushes_one_location() {
        let (mut w, hero, _, a) = hero_and_follower_in_area();
        let mut ops: Vec<crate::scripting::machine::Op> = [O(a), I(5)]
            .iter()
            .rev()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: GET_FOLLOWER_WOULD_BE_LOCATION,
            args: 1,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let result = machine.run(&script, &mut Functions::new(&mut w));
        assert!(result.is_ok());
        let stack = machine.stack().to_vec();
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], I(5));
        assert!(matches!(stack[1], Value::Engine(_)), "{:?}", stack[1]);
    }

    /// 0x00666650 only reads: the follower stays where it is, the party and the controlled creature are as they were, and
    /// a second call answers the same location.
    #[test]
    fn get_follower_would_be_location_0x00666650_changes_nothing() {
        let (mut w, hero, _, a) = hero_and_follower_in_area();
        w.get_mut(a).unwrap().position = Vec3::new(7.0, 2.0, 0.0);
        let before = (members(&w), pool(&w), controlled(&w));
        let first = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        let first = kept_location(&w, &first);
        let second = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        assert_eq!(kept_location(&w, &second), first);
        assert_eq!(w.get(a).unwrap().position, Vec3::new(7.0, 2.0, 0.0));
        assert_eq!((members(&w), pool(&w), controlled(&w)), before);
    }

    /// The location a GetFollowerWouldBeLocation call keeps, from the value it pushed.
    fn kept_location(w: &World, got: &[Value]) -> Location {
        let Value::Engine(crate::scripting::value::Engine { id, .. }) = got[0] else {
            panic!("{got:?}")
        };
        let Some(crate::world::EngineData::Location(l)) = w.engine(id) else {
            panic!("no location")
        };
        *l
    }

    /// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): the follower's slot is taken about the controlled
    /// creature, `CClientExoApp::GetControlledCreatureId` (0x00632BD6, pushed at 0x00632BE4), not the leader: controlling
    /// another member moves the answer to its formation.
    #[test]
    fn get_follower_formation_position_for_controlled_0x00632bb0_is_about_the_controlled_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::new(10.0, 0.0, 0.0));
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        let about_hero = would_be_of(&mut w, b, hero, None).unwrap();
        set_selection(&mut w, a, false);
        assert_eq!(controlled(&w), a);
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(b)]);
        let l = kept_location(&w, &got);
        let about_a = would_be_of(&mut w, b, a, None).unwrap();
        assert_eq!((l.area, l.position), (area, about_a));
        assert_ne!(l.position, about_hero);
        // The controlled creature itself now answers false (0x00632640's `param_1 != param_2`), the hero does not.
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        assert_eq!(kept_location(&w, &got), Location::empty());
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(hero)]);
        assert_ne!(kept_location(&w, &got), Location::empty());
    }

    /// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): with nobody controlled the id passed is -1
    /// (`GetControlledCreatureId` 0x005D5CAE, `OR EAX,-1`), so there is no leader and the answer is the default location.
    #[test]
    fn get_follower_formation_position_for_controlled_0x00632bb0_with_nobody_controlled_has_no_leader() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.get_mut(hero).unwrap().area = area;
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        w.party_state.selection = Vec::new();
        assert_eq!(controlled(&w), crate::scripting::value::OBJECT_INVALID);
        let got = call(&mut w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(a)]);
        assert_eq!(kept_location(&w, &got), Location::empty());
    }

    #[test]
    fn tactics_rules() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        // Party AI: on for a follower, false for one with no tactics.
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(stranger)]), [I(0)]);
        call(&mut w, hero, SET_NUM_TACTICS, &[O(f), I(3), I(0)]);
        // A row is enabled only with a target, a condition and a command.
        call(
            &mut w,
            hero,
            SET_TACTIC_ENTRY,
            &[O(f), I(1), I(1), I(1), I(2), I(3), I(0)],
        );
        call(
            &mut w,
            hero,
            SET_TACTIC_ENTRY,
            &[O(f), I(2), I(1), I(1), I(0), I(3), I(0)],
        );
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(2)]), [I(0)]);
        // Off: no tactics counted, the rows kept.
        set_party_ai(&mut w, f, false);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
        set_party_ai(&mut w, f, true);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(3)]);
        // #34: one outside the pool has no tactics: 0 rows, nothing kept.
        call(&mut w, hero, SET_NUM_TACTICS, &[O(stranger), I(5), I(0)]);
        call(&mut w, hero, ADD_TACTIC_PRESET_ID, &[O(stranger), I(1)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(stranger)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_TACTIC_COMMAND, &[O(stranger), I(1)]), [I(0)]);
        // Joining the pool, a new object: 4 rows, on; leaving it (INVALID), dropped; back, anew.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(stranger)]), [I(4)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(hero)]), [I(4)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(4)]);
        assert_eq!(call(&mut w, hero, GET_TACTIC_COMMAND, &[O(f), I(1)]), [I(0)]);
    }

    /// `SetPartyLeader` (0x00636180, command 625): the leader found is taken out of the active list and put at index 0 once
    /// (0x00636214), so the one it displaced stays at index 1: A then B leaves B, A, the rest, and a later join goes to the end.
    #[test]
    fn set_party_leader_0x00636180_reorders_the_stored_active_list_once() {
        use crate::game::party::{members_in_order, restore_follower_state};
        use crate::scripting::commands::SET_PARTY_LEADER;
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        restore_follower_state(&mut w, hero, 1);
        let m: Vec<u32> = (0..3)
            .map(|i| {
                let c = creature(&mut w, area, 0, Vec3::new(i as f32, 0.0, 0.0));
                restore_follower_state(&mut w, c, 1);
                c
            })
            .collect();
        assert_eq!(members_in_order(&w), [hero, m[0], m[1], m[2]]);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(m[0])]);
        assert_eq!(members_in_order(&w), [m[0], hero, m[1], m[2]]);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(m[2])]);
        assert_eq!(members_in_order(&w), [m[2], m[0], hero, m[1]]);
        // Already first: the list is left alone.
        call(&mut w, hero, SET_PARTY_LEADER, &[O(m[2])]);
        assert_eq!(members_in_order(&w), [m[2], m[0], hero, m[1]]);
        let late = creature(&mut w, area, 0, Vec3::new(9.0, 0.0, 0.0));
        restore_follower_state(&mut w, late, 1);
        assert_eq!(members_in_order(&w), [m[2], m[0], hero, m[1], late]);
    }

    /// A creature in the module, given `state` where one is given.
    fn follower(w: &mut World, state: Option<i32>) -> u32 {
        let c = w.add(ObjectType::Creature, "f", "f", w.module(), Vec3::ZERO);
        if let Some(s) = state {
            restore_follower_state(w, c, s);
        }
        c
    }

    /// An area of effect owned by `owner`.
    fn aoe_of(w: &mut World, owner: u32) -> u32 {
        let a = w.add(ObjectType::AreaOfEffect, "aoe", "", w.module(), Vec3::ZERO);
        w.get_mut(a).unwrap().aoe.as_mut().unwrap().owner = owner;
        a
    }

    /// `CCPlayer::DestroyParty` (0x0069DDA0): every creature of the pool (+0x244) is deleted, whatever its pool state,
    /// each member walked (0x0069DEC0, the loop back at 0x0069DECF).
    #[test]
    fn destroy_party_0x0069dda0_deletes_every_pool_creature() {
        let mut w = World::default();
        let members: Vec<u32> = [ACTIVE, AVAILABLE, UNAVAILABLE, SUSPENDED, LOCKED_ACTIVE]
            .into_iter()
            .map(|s| follower(&mut w, Some(s)))
            .collect();
        destroy_party(&mut w);
        for m in members {
            assert!(w.get(m).is_none(), "{m} is deleted");
        }
    }

    /// 0x0069DDA0: the hero is in the pool (+0x244), so it goes with the followers.
    #[test]
    fn destroy_party_0x0069dda0_deletes_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        assert!(w.get(hero).is_some());
        destroy_party(&mut w);
        assert!(w.get(hero).is_none());
    }

    /// 0x0069DDA0: each member's own areas of effect (its list +0xB9C) are deleted with it (0x0069DEAF), all of them
    /// (the inner loop back at 0x0069DEB6), the hero's too.
    #[test]
    fn destroy_party_0x0069dda0_deletes_each_members_areas_of_effect() {
        let mut w = World::default();
        let hero = w.hero();
        let f = follower(&mut w, Some(ACTIVE));
        let owned = [
            (aoe_of(&mut w, f), f),
            (aoe_of(&mut w, f), f),
            (aoe_of(&mut w, hero), hero),
        ];
        w.destroyed.clear();
        destroy_party(&mut w);
        let at = |id: u32| w.destroyed.iter().position(|&d| d == id);
        for (a, owner) in owned {
            assert!(w.get(a).is_none(), "{a} is deleted");
            assert!(
                at(a).is_some() && at(a) < at(owner),
                "{a} goes before its owner (0x0069DEAF, then 0x0069DEC0)"
            );
        }
    }

    /// 0x0069DDA0: only the pool and its members' own lists are walked: a creature with no follower state, an area of
    /// effect it owns, and one with no owner stay, while a member beside them goes.
    #[test]
    fn destroy_party_0x0069dda0_leaves_what_is_outside_the_pool() {
        let mut w = World::default();
        let stranger = follower(&mut w, None);
        let theirs = aoe_of(&mut w, stranger);
        let nobodys = aoe_of(&mut w, OBJECT_INVALID);
        let member = follower(&mut w, Some(ACTIVE));
        destroy_party(&mut w);
        assert!(w.get(stranger).is_some());
        assert!(w.get(theirs).is_some());
        assert!(w.get(nobodys).is_some());
        assert!(w.get(member).is_none());
    }

    /// 0x0069DE55: a pool id that names no creature (the hero already deleted, as `ResetForCharGen` 0x0069E120 does
    /// before it) is passed over, and the walk goes on to the members after it (0x0069DEC8).
    #[test]
    fn destroy_party_0x0069dda0_passes_over_an_id_with_no_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let f = follower(&mut w, Some(ACTIVE));
        let aoe = aoe_of(&mut w, f);
        w.destroy(hero);
        destroy_party(&mut w);
        assert!(w.get(f).is_none());
        assert!(w.get(aoe).is_none());
    }

    /// 0x0069DEF3: the party object (the player's +0x58) is deleted after the pool, and the player is left with no
    /// party (0x0069DEF5) until one is made again.
    #[test]
    fn destroy_party_0x0069dda0_deletes_the_party_object() {
        let mut w = World::default();
        let party = w.party();
        let f = follower(&mut w, Some(ACTIVE));
        assert!(w.get(party).is_some());
        w.destroyed.clear();
        destroy_party(&mut w);
        assert!(w.get(party).is_none());
        assert!(w.get(w.party()).is_none(), "the player names no party");
        let at = |id: u32| w.destroyed.iter().position(|&d| d == id).unwrap();
        assert!(at(f) < at(party), "the pool goes first");
    }

    /// 0x0069DDDC: with no party object (`GetParty` none) the pool is not walked: its creatures and what they own stay.
    #[test]
    fn destroy_party_0x0069dda0_without_a_party_leaves_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let f = follower(&mut w, Some(ACTIVE));
        let aoe = aoe_of(&mut w, f);
        let party = w.party();
        w.destroy(party);
        w.destroyed.clear();
        destroy_party(&mut w);
        assert!(w.get(hero).is_some());
        assert!(w.get(f).is_some());
        assert!(w.get(aoe).is_some());
        assert!(w.destroyed.is_empty(), "nothing is deleted");
    }
}

/// `CCParty::AddToPool` (0x0063A020): what joining the pool does to the creature and to the party.
#[cfg(test)]
mod add_to_pool_tests {
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::{game::party::set_follower_state, world::ObjectType};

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
        {
            let c = w.get_mut(a).unwrap();
            c.creature.num_tactics = 9;
            c.state.insert("follower_substate", 3);
        }
        set_follower_state(&mut w, a, super::UNAVAILABLE);
        assert_eq!(super::follower_state(&w, a), super::UNAVAILABLE);
        assert_eq!(super::pool(&w), [hero, a, b]);
        assert_eq!(w.party_state.pooled.iter().filter(|&&p| p == a).count(), 1);
        let c = w.get(a).unwrap();
        assert_eq!(c.creature.num_tactics, 9);
        assert_eq!(c.state.get("follower_substate"), Some(&3));
    }

    /// A creature new to the pool is appended after those in it (push_back on +0x244 at 0x0063A08B) with the state given.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomer_is_appended_with_its_state() {
        let (mut w, area) = world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        set_follower_state(&mut w, b, super::UNAVAILABLE);
        set_follower_state(&mut w, a, super::AVAILABLE);
        assert_eq!(w.party_state.pooled.last(), Some(&a));
        let at = |o: u32| w.party_state.pooled.iter().position(|&p| p == o);
        assert!(at(b) < at(a), "joined in that order");
        assert_eq!(super::follower_state(&w, a), super::AVAILABLE);
        assert_eq!(super::follower_state(&w, b), super::UNAVAILABLE);
    }

    /// A newcomer's follower-map entry starts with sub-state 0, locked 0 and follow-the-leader 1 (the record built at
    /// 0x0063A0CC-0x0063A0DE and inserted by FUN_00636350 at 0x0063A0F9), whatever was kept of an entry it had before.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomers_entry_starts_unlocked_following_with_no_sub_state() {
        let (mut w, area) = world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        {
            let c = w.get_mut(a).unwrap();
            c.state.insert("follower_substate", 3);
            c.state.insert("follower_locked", 1);
            c.state.insert("follow_party_leader", 0);
        }
        set_follower_state(&mut w, a, super::AVAILABLE);
        let c = w.get(a).unwrap();
        assert_eq!(c.state.get("follower_substate").copied().unwrap_or(0), 0);
        assert_eq!(c.state.get("follower_locked").copied().unwrap_or(0), 0);
        assert_eq!(c.state.get("follow_party_leader").copied().unwrap_or(1), 1);
    }

    /// A newcomer has party tactics after the join (EnsurePartyTactics 0x006A9030 at 0x0063A100): a new PartyTactics'
    /// (0x007B1120), its first rows and none set.
    #[test]
    fn add_to_pool_0x0063a020_a_newcomer_has_new_party_tactics() {
        let (mut w, area) = world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        set_follower_state(&mut w, a, super::AVAILABLE);
        let c = w.get(a).unwrap();
        assert_eq!(c.creature.num_tactics, crate::game::combat::tactics::TACTICS_AT_FIRST);
        assert!(c.creature.tactics.is_empty());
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
        w.get_mut(a).unwrap().state.insert(crate::world::MONEY, 50);
        set_follower_state(&mut w, a, super::AVAILABLE);
        assert_eq!(w.money(party), 60);
        assert_eq!(w.get(a).unwrap().state.get(crate::world::MONEY), None);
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
        w.get_mut(other).unwrap().state.insert(crate::world::CHAR_TYPE, 2);
        set_follower_state(&mut w, other, super::AVAILABLE);
        assert_eq!(w.party_state.names.first, "");
        let star = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        w.get_mut(star).unwrap().strings.insert("name", "Star".to_string());
        w.get_mut(star).unwrap().state.insert(crate::world::CHAR_TYPE, 1);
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
        w.get_mut(dog).unwrap().state.insert(crate::world::CHAR_TYPE, 1);
        set_follower_state(&mut w, dog, super::AVAILABLE);
        assert_eq!(w.party_state.names.first, "Rex");
        assert_eq!(w.party_state.names.dog, "");
    }
}

/// `CCParty::RemoveFromPartyPool` (0x0063B8B0), as SetFollowerState's INVALID (0) reaches it, unforced.
#[cfg(test)]
mod remove_from_party_pool_tests {
    use super::{AVAILABLE, follower_state, in_pool, pool};
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::{
        game::party::set_follower_state,
        world::{ObjectType, World},
    };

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
        w.get_mut(c).unwrap().creature.num_tactics = 9;
        w.get_mut(c).unwrap().state.insert("follower_substate", 3);
        set_follower_state(&mut w, c, 0);
        assert!(!in_pool(&w, c));
        let o = w.get(c).unwrap();
        assert_eq!(o.creature.num_tactics, 9);
        assert_eq!(o.state.get("follower_substate"), Some(&3));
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
        w.get_mut(a).unwrap().state.insert(crate::world::CHAR_TYPE, 1);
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
        assert!(!w.party_state.pooled.contains(&b));
        let at = |o: u32| w.party_state.pooled.iter().position(|&p| p == o);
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
            c.creature.num_tactics = 9;
            c.state.insert("follower_substate", 3);
            c.abilities.add_ability(5);
        }
        w.interface.auto_level_up.insert(a, 1);
        w.party_state.item_abilities.insert(a, Vec::new());
        assert!(w.interface.quickbars.contains_key(&a));
        set_follower_state(&mut w, a, 0);
        let c = w.get(a).unwrap();
        assert_eq!(c.creature.num_tactics, crate::game::combat::tactics::TACTICS_AT_FIRST);
        assert_eq!(c.state.get("follower_substate"), None);
        assert!(c.abilities.contains(&5));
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
        w.get_mut(a).unwrap().state.insert(crate::world::MONEY, 50);
        set_follower_state(&mut w, a, AVAILABLE);
        assert_eq!(w.money(a), 50, "a pool member's purse is the party's");
        set_follower_state(&mut w, a, 0);
        assert_eq!(w.money(party), 50);
        assert_eq!(w.money(a), 0);
        assert!(w.get(a).unwrap().inventory.is_empty());
    }
}

#[cfg(test)]
// `MovementController::ReleaseAnimController` (0x00A630C0), reached only from `~CCCreature` through
// `CCCreature::ReleaseAnimationState` (0x006A06B0, its JMP at 0x006A0706): the anim controller held (+0x70) is deleted and
// no longer held, and the byte +0x74 ("drawn", what `CCCreature::SetVisible` stores) is cleared whether one was held or not.
// In Paragon the anim controller's state is the creature's `Walker`, gone with it, and "drawn" is [`super::controller_drawn`].
mod release_anim_controller_tests {
    use super::{controller_drawn, set_visible};
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::ObjectType;

    /// A creature shown and released holds nothing any more (+0x70 set to 0 at 0x00A630D2): it is gone from the world.
    #[test]
    fn release_anim_controller_0x00a630c0_leaves_nothing_held() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.destroy(c).is_some());
        assert!(w.get(c).is_none());
    }

    /// Releasing with nothing held (the JZ at 0x00A630C8) is no failure: a second release finds nothing and does nothing.
    #[test]
    fn release_anim_controller_0x00a630c0_with_nothing_held_does_nothing() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "d", "", area, Vec3::ZERO);
        assert!(w.destroy(c).is_some());
        assert!(w.destroy(c).is_none());
        assert!(!controller_drawn(&w, c));
        assert!(w.get(other).is_some(), "another creature is untouched");
    }

    /// The byte +0x74 is cleared either way (0x00A630D9): a creature drawn before its release is not drawn after it, so its
    /// clip events no longer reach its walker (`MovementController::OnAnimEvent` 0x00A631F0 reads the same byte).
    #[test]
    fn release_anim_controller_0x00a630c0_leaves_the_creature_not_drawn() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(controller_drawn(&w, c), "drawn before the release");
        assert!(crate::ai::movement::on_anim_event(&w, c));
        w.destroy(c);
        assert!(!controller_drawn(&w, c));
        assert!(
            !crate::ai::movement::on_anim_event(&w, c),
            "its clip events are dropped"
        );
    }
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};

    use super::{AVAILABLE, add_non_party_follower, in_pool, set_follower_state};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::ObjectType;

    use crate::scripting::commands::{
        ADD_NON_PARTY_FOLLOWER, REMOVE_FROM_PARTY, REMOVE_NON_PARTY_FOLLOWER, SET_CONTROLLABLE, SET_LOCAL_INT,
        SET_PARTY_LEADER, SET_PRIMARY_CONTROLLED,
    };

    use crate::{
        game::{
            commands::{CommandData, DEATHBLOW, FLAG_PLAYER, FLAG_REGOAL, MOVE_TO_LOCATION},
            effects::{EffectData, FLAG_DISABLE_INPUT},
            party::{
                follow::{
                    MOVE_DELAY, Motion, follow_update, get_follower_would_be_location, group_move, should_move, slot_of,
                },
                party_bar, restore_follower_state, select_all, selection,
            },
        },
        scripting::functions::Functions,
    };

    /// script.ldf's `EFFECT_FLAG_DISABLE_MOVEMENT`.
    const DISABLE_MOVEMENT: i32 = 1;

    /// Gives `o` an effect with these flags (`GetEffectsFlags` 0x00A64740 ORs them in).
    fn disable(w: &mut crate::world::World, o: u32, flags: i32) {
        w.get_mut(o).unwrap().effects.push(EffectData {
            flags,
            ..EffectData::default()
        });
    }

    /// The start delay a creature's first queued command keeps, if any (`MoveToLocation`'s int 0).
    fn ordered_delay(w: &crate::world::World, o: u32) -> Option<i32> {
        w.get(o).unwrap().commands.front().map(|c| c.ints[MOVE_DELAY])
    }

    /// `CCParty::MoveGroupTo` 0x00638A48 (`GetSelectionFiltered(0x81)`): a selected creature whose effects disable its movement
    /// or its input is no mover: it gets no order and does not count toward the others' min(slot + 1, count) x 300 ms; the
    /// controlled creature is ordered whenever any mover is left, its own effects aside (0x00638A86).
    #[test]
    fn move_group_to_0x006389f0_leaves_out_the_selected_whose_effects_disable_moving() {
        let (mut w, members) = party_of(3, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        disable(&mut w, members[0], DISABLE_MOVEMENT);
        disable(&mut w, members[1], FLAG_DISABLE_INPUT);
        disable(&mut w, hero, FLAG_DISABLE_INPUT);
        group_move(&mut Functions::new(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(ordered_delay(&w, members[0]), None, "held by its effect");
        assert_eq!(ordered_delay(&w, members[1]), None, "held by its effect");
        // Slot 2, the one mover left: min(3, 1) x 300 (of all four selected it would be 900); the movers' last (itself) is
        // farther from the point than the controlled creature (30 m to 10 m), so no extra.
        assert_eq!(ordered_delay(&w, members[2]), Some(300));
        assert!(ordered_delay(&w, hero).is_some(), "the controlled creature still goes");
    }

    /// `CCParty::MoveGroupTo` 0x00638A53-0x00638A62: with every selected creature's effects disabling its movement or input,
    /// the move orders nobody, the controlled creature neither.
    #[test]
    fn move_group_to_0x006389f0_orders_nobody_when_no_mover_is_left() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        disable(&mut w, hero, DISABLE_MOVEMENT);
        disable(&mut w, members[0], FLAG_DISABLE_INPUT);
        group_move(&mut Functions::new(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!((ordered_delay(&w, hero), ordered_delay(&w, members[0])), (None, None));
    }

    /// `PartyFollow::Update` 0x00760F32-0x00760F3F: a follower is asked of by its kind and its appearance record, which every
    /// creature has; whether it is active is not asked, so an inactive member far behind is still sent to its slot.
    #[test]
    fn party_follow_update_0x00760dc0_orders_an_inactive_member_too() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(members[0]).unwrap().active = false;
        follow_update(&mut Functions::new(&mut w), None);
        let order = w.get(members[0]).unwrap().commands.front().map(|c| c.kind);
        assert_eq!(order, Some(MOVE_TO_LOCATION));
    }

    /// `PartyFollow::ShouldMove` 0x00760B93-0x00760BA6: a follower whose combat data still holds an attack target (a click's
    /// attack leaves it until combat is left or the target is gone) is not followed back, whatever its command; it is only
    /// jumped once the leader no longer perceives it.
    #[test]
    fn party_follow_should_move_0x00760980_holds_a_follower_with_an_attack_target() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let (hero, m) = (w.hero(), members[0]);
        let area = w.get(hero).unwrap().area;
        let foe = creature(&mut w, area, 0, Vec3::new(0.0, 30.0, 0.0));
        assert!(
            should_move(&Functions::new(&mut w), m, hero, 0),
            "idle and far: it follows"
        );
        w.get_mut(m).unwrap().creature.attack_target = Some(foe);
        assert!(
            !should_move(&Functions::new(&mut w), m, hero, 0),
            "its target kept, idle"
        );
        w.get_mut(hero).unwrap().creature.perceived.clear();
        assert!(
            should_move(&Functions::new(&mut w), m, hero, 0),
            "out of perception: jumped"
        );
    }

    /// `GetFollowerSlot` 0x00631DE4 (`JL` on the index among the followers outside the party, then `OR EAX, -1`): a creature
    /// neither in the active party (0x00631DAF, 0x00631DBA) nor among those followers has slot -1, past the table, so
    /// GetFollowerWouldBeLocation gives it the leader's own place rather than a formation slot.
    #[test]
    fn get_follower_slot_0x00631d90_gives_a_stranger_no_slot() {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        restore_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        restore_follower_state(&mut w, member, 1);
        let stranger = creature(&mut w, area, 0, Vec3::new(5.0, 5.0, 0.0));
        let leader_at = w.get(hero).unwrap().position;
        assert_eq!(slot_of(&w, stranger, hero), None);
        assert_eq!(
            get_follower_would_be_location(&Functions::new(&mut w), stranger, hero, None),
            Some(leader_at)
        );
        assert_eq!(
            slot_of(&w, member, hero),
            Some(0),
            "the member behind the leader takes the first slot"
        );
    }

    /// `PartyFollow::Update` 0x00761031: a perceived follower gets its catch-up (`SetCatchUp` 0x00760460: off screen, out of
    /// combat, (d - 2) / 2.5 more than 2 m from the leader) before its command is looked at, so one whose current move has no
    /// sub-action left (0x0076104F) still runs faster to catch up, though its move is neither retargeted nor replaced.
    #[test]
    fn party_follow_update_0x00760dc0_gives_a_finished_move_its_catch_up() {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        restore_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
        restore_follower_state(&mut w, member, 1);
        w.get_mut(hero).unwrap().creature.perceived.push(member);
        let o = w.get_mut(member).unwrap();
        o.current = Some(CommandData {
            id: 7,
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        o.finished = Some((7, 0));
        follow_update(&mut Functions::new(&mut w), None);
        let catch_up = w.party_state.catch_up.get(&member).copied();
        assert!(catch_up.is_some_and(|c| (c - 3.2).abs() < 1e-4), "{catch_up:?}");
        assert_eq!(
            w.get(member).unwrap().current.as_ref().map(|c| c.id),
            Some(7),
            "the finished move is left alone"
        );
    }

    /// `PartyFollow::Update` 0x00761111 to 0x0076111C: a follower the leader does not perceive is jumped to its slot, turned
    /// first to the leader's orientation vector normalized in 3-D (`Vector3::Normalized`, then `CCObject::SetOrientation`), so a
    /// tilted leader's tilt goes with it rather than its yaw alone.
    #[test]
    fn party_follow_update_0x00760dc0_turns_a_jumped_follower_to_the_leaders_vector() {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        w.get_mut(hero).unwrap().orientation = Vec3::new(0.0, 3.0, 4.0);
        restore_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(40.0, 0.0, 0.0));
        restore_follower_state(&mut w, member, 1);
        follow_update(&mut Functions::new(&mut w), None);
        let v = w.get(member).unwrap().orientation;
        assert!(
            (v.x).abs() < 1e-6 && (v.y - 0.6).abs() < 1e-6 && (v.z - 0.8).abs() < 1e-6,
            "{v:?}"
        );
    }

    /// A hero, active and in the party, at the origin facing +y, and `n` active members at `at`, each perceived by it.
    fn party_of(n: usize, at: Vec3) -> (crate::world::World, Vec<u32>) {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        w.get_mut(hero).unwrap().set_facing(0.0);
        restore_follower_state(&mut w, hero, 1);
        let members = (0..n)
            .map(|_| {
                let m = creature(&mut w, area, 0, at);
                restore_follower_state(&mut w, m, 1);
                w.get_mut(hero).unwrap().creature.perceived.push(m);
                m
            })
            .collect();
        (w, members)
    }

    /// `PartyFollow::ShouldMove` 0x00760A06-0x00760AA7: a follower sets off by its distance from where a walking leader is
    /// going (its path's end), not from where the leader is, and a standing leader is given 2 m more of room; so a follower
    /// close behind a leader who has just set off on a long walk follows, and the same follower behind a standing leader
    /// stays.
    #[test]
    fn party_follow_should_move_0x00760980_measures_a_walking_leader_from_its_paths_end() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        assert!(
            !should_move(&Functions::new(&mut w), members[0], hero, 0),
            "3 m behind a standing leader: within its room"
        );
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 10.0, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        assert!(
            should_move(&Functions::new(&mut w), members[0], hero, 0),
            "13 m from where the leader walks to"
        );
    }

    /// `PartyFollow::ShouldMove` 0x00760BC1-0x00760BF8: a move holds a follower back only while it is the player's: its flag 6
    /// read from the current command while that has sub-actions left, else from the queue's first. A player's move that has
    /// finished its walk, nothing queued after it, holds it back no more.
    #[test]
    fn party_follow_should_move_0x00760980_lets_a_finished_players_move_follow() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let (hero, m) = (w.hero(), members[0]);
        let mut order = CommandData {
            id: 9,
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        };
        order.set_flag(FLAG_PLAYER, true);
        w.get_mut(m).unwrap().current = Some(order);
        assert!(
            !should_move(&Functions::new(&mut w), m, hero, 0),
            "the player's move under way is left alone"
        );
        w.get_mut(m).unwrap().finished = Some((9, 0));
        assert!(
            should_move(&Functions::new(&mut w), m, hero, 0),
            "its walk done, the follower follows"
        );
    }

    /// `PartyFollow::ShouldMove` 0x00760AFC: the leader's Deathblow holds the party while it is the command under way
    /// (`GetCurrentCommandType` 0x0073C600 alone; the queue's first is read only for the follower's own type, 0x00760AD0 on);
    /// one queued, with none begun or behind the command under way, does not.
    #[test]
    fn party_follow_should_move_0x00760980_holds_for_the_leaders_head_deathblow() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let deathblow = CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        };
        w.get_mut(hero).unwrap().commands.push_back(deathblow.clone());
        assert!(
            should_move(&Functions::new(&mut w), members[0], hero, 0),
            "queued at the head, none begun"
        );
        w.get_mut(hero).unwrap().current = Some(CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        assert!(
            should_move(&Functions::new(&mut w), members[0], hero, 0),
            "behind the command under way"
        );
        w.get_mut(hero).unwrap().current = Some(deathblow);
        assert!(!should_move(&Functions::new(&mut w), members[0], hero, 0), "under way");
    }

    /// `CCParty::MoveGroupTo` 0x00638B4B-0x00638BDE: the extra 300 ms is the whole group's or nobody's, by whether the
    /// controlled creature is farther from the point than the selection's last creature; a member nearer the point than the
    /// controlled creature gets no extra of its own.
    #[test]
    fn move_group_to_0x006389f0_puts_the_groups_extra_wait_by_its_last_creature() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, 8.0, 0.0));
        w.get_mut(members[1]).unwrap().position = Vec3::new(0.0, -5.0, 0.0);
        select_all(&mut w);
        assert_eq!(selection(&w).last(), Some(&members[1]));
        group_move(&mut Functions::new(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let delay = |o: u32| {
            let c = w.get(o).unwrap();
            c.commands.front().map(|c| c.ints[MOVE_DELAY])
        };
        assert_eq!((delay(members[0]), delay(members[1])), (Some(300), Some(600)));
    }

    /// `CCParty::MoveGroupTo` 0x00638A9F-0x00638B25: the formation's sides swap only for a point strictly behind the controlled
    /// creature; a point exactly where it stands takes its orientation for the way, and so is ahead and swaps nothing.
    #[test]
    fn move_group_to_0x006389f0_swaps_sides_only_behind() {
        let (mut w, _) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
        w.party_state.follow.since_flip = 1.0;
        group_move(&mut Functions::new(&mut w), Vec3::new(3.0, 0.0, 0.0), true, None);
        assert!(!w.party_state.follow.swapped, "its own spot");
        group_move(&mut Functions::new(&mut w), Vec3::new(3.0, -5.0, 0.0), true, None);
        assert!(w.party_state.follow.swapped, "behind it");
    }

    /// `PartyFollow::Update` 0x00761042 (`SetVector(1)`, `SetFlag(3, 1)`, `SetFlag(1, 1)`, `SetFlag(6, 0)` on the front sub-action
    /// of a move under way): the retarget sets flag 3 whether or not the spot moved, and the move update (0x007A9307) is the one
    /// that clears it, so a follow of a standing leader still has its follower's path searched again at every plan.
    #[test]
    fn party_follow_update_0x00760dc0_sets_the_regoal_flag_on_a_move_under_way_even_for_the_same_spot() {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        restore_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
        restore_follower_state(&mut w, member, 1);
        w.get_mut(hero).unwrap().creature.perceived.push(member);
        w.get_mut(member).unwrap().current = Some(CommandData {
            id: 7,
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        follow_update(&mut Functions::new(&mut w), None);
        let spot = |w: &crate::world::World| w.get(member).unwrap().current.as_ref().and_then(|c| c.location);
        let first = spot(&w).expect("retargeted in place");
        assert!(w.get(member).unwrap().current.as_ref().unwrap().flag(FLAG_REGOAL));
        // The move update takes the flag (0x007A9307); the next plan, for the same spot, sets it again.
        w.get_mut(member)
            .unwrap()
            .current
            .as_mut()
            .unwrap()
            .set_flag(FLAG_REGOAL, false);
        follow_update(&mut Functions::new(&mut w), None);
        assert_eq!(spot(&w), Some(first));
        assert!(w.get(member).unwrap().current.as_ref().unwrap().flag(FLAG_REGOAL));
    }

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
        assert!(w.party_state.non_party.contains(&dog));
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
        assert!(w.party_state.non_party.is_empty());
        let area = w.get(hero).unwrap().area;
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        assert!(w.get(dog).unwrap().is_active());
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
        assert_eq!(w.party_state.non_party, [dog]);
        assert_eq!(
            w.get(dog).unwrap().lod_class,
            crate::world::LOD_CLASS_PARTY,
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
        assert_eq!(w.party_state.non_party, [b, a]);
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
        assert!(w.party_state.non_party.is_empty());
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
        assert_eq!(w.party_state.non_party, [dog]);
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
        assert!(w.party_state.non_party.is_empty());
        assert!(!w.get(f).unwrap().is_active());
        assert_eq!(w.get(f).unwrap().lod_class, class);
    }

    /// 0x00634347, 0x00634352: the creature added has LOD class 0 and an AI level chosen at once.
    #[test]
    fn add_non_party_follower_0x006342e0_gives_class_0_and_updates_the_ai_level() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().lod_class = crate::world::LOD_CLASS_LEFT;
        w.get_mut(dog).unwrap().state.remove("ai_level");
        assert!(add_non_party_follower(&mut w, dog));
        assert_eq!(w.get(dog).unwrap().lod_class, crate::world::LOD_CLASS_PARTY);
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

    /// Runs AddNonPartyFollower on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn add_non_party_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, ADD_NON_PARTY_FOLLOWER, 1);
        (r, m.stack().to_vec())
    }

    /// 0x00661387, 0x006613BE: one object popped, one int pushed over the cell beneath.
    #[test]
    fn add_non_party_follower_0x00661370_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let (r, stack) = add_non_party_on(&mut w, &[I(7), O(dog)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7), I(1)]);
        assert_eq!(w.party_state.non_party, [dog]);
    }

    /// 0x00661390: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; nothing is pushed
    /// or listed.
    #[test]
    fn add_non_party_follower_0x00661370_a_failed_pop_is_an_error_and_adds_nothing() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let (r, stack) = add_non_party_on(&mut w, &[]);
        assert!(r.is_err());
        assert!(stack.is_empty());
        let (r, _) = add_non_party_on(&mut w, &[I(dog as i32)]);
        assert!(r.is_err());
        assert!(w.party_state.non_party.is_empty());
    }

    /// 0x006613A0-0x006613A7: with no party the backend is not called: the 0 set at 0x00661385 is pushed, the creature is
    /// not listed and stays inactive.
    #[test]
    fn add_non_party_follower_0x00661370_answers_0_and_adds_nothing_with_no_party() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().active = false;
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::get_party(&w), None);
        let (r, stack) = add_non_party_on(&mut w, &[O(dog)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(0)]);
        assert!(w.party_state.non_party.is_empty());
        assert!(!w.get(dog).unwrap().is_active());
    }

    /// Through the command, a creature already listed and a pool member both answer 0 and the list keeps one entry.
    #[test]
    fn add_non_party_follower_0x00661370_answers_0_for_one_listed_or_pooled() {
        let (mut w, area) = world();
        let hero = w.hero();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let f = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        set_follower_state(&mut w, f, AVAILABLE);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(0)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(hero)]), [I(0)]);
        // GetCreatureById answers null for an object that is no creature (0x006342F8): the area.
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(area)]), [I(0)]);
        assert_eq!(w.party_state.non_party, [dog]);
    }

    /// `SetPartyLeader` (0x00636180, script command 625): the talk table's gender is set from the new leader, female when its gender
    /// byte is 2 (0x006361D5, `CTlkTable::SetGender`).
    #[test]
    fn set_party_leader_0x00636180_sets_the_talk_tables_gender_from_the_leader() {
        let (mut w, area) = world();
        let hero = w.hero();
        let woman = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(woman).unwrap().state.insert("gender", 2);
        let man = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(man).unwrap().state.insert("gender", 1);
        assert_eq!(w.party_state.talk_female, None);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(woman)]);
        assert_eq!(w.party_state.talk_female, Some(true));
        assert_eq!(w.party_state.leader, woman);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(man)]);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// `CCParty::Select` 0x00639E50 (0x00639EB9, 0x00639ED7): Shift on a selected creature takes it out of a larger selection
    /// whether or not it is still selectable (dead here), and does nothing where it is the only one selected.
    #[test]
    fn select_0x00639e50_shift_takes_a_selected_creature_out_even_if_dead() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        assert_eq!(selection(&w).len(), 3);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        crate::game::party::select(&mut Functions::new(&mut w), members[0], true);
        assert!(!selection(&w).contains(&members[0]));
        assert_eq!(selection(&w), vec![hero, members[1]]);
    }

    /// `CCParty::CycleSelection` 0x00636CD0 (0x00636D98): with several selected and no other bar member selectable, the cycle
    /// wraps to the controlled creature itself and SetSelection collapses the selection to it.
    #[test]
    fn cycle_selection_0x00636cd0_wraps_to_the_controlled_creature_and_collapses_the_selection() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        crate::game::party::select_next(&mut w, 1);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// `SelectNextCharacterMessage` (0x00636E20) and `SelectPreviousCharacterMessage` (0x00636E30): `CCParty::CycleSelection` with 1
    /// or -1 (written over the message at 0x00636E20 and 0x00636E30), the next or the previous character along the bar, wrapping.
    #[test]
    fn select_next_and_previous_character_0x00636e20_cycle_along_the_bar() {
        /// Fixture: the members besides the hero.
        const MEMBERS: usize = 2;
        /// Fixture: where they stand.
        const AT: Vec3 = Vec3::new(0.0, -2.0, 0.0);
        let (mut w, members) = party_of(MEMBERS, AT);
        let hero = w.hero();
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[0]]);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![hero]);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_PREVIOUS);
        assert_eq!(
            selection(&w),
            vec![members[1]],
            "the previous of the bar's first is its last"
        );
    }

    /// `SelectNextCharacterMessage` 0x00636E20: `CycleSelection` with a step of 1 (`MOV [ESP + 0x4], 0x1`; `JMP 0x00636CD0`),
    /// forward along the bar one member at a time, the bar's last wrapping round to its first.
    #[test]
    fn select_next_character_message_0x00636e20_steps_forward_along_the_bar_and_wraps() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        assert_eq!(crate::game::party::CYCLE_NEXT, 1);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[0]]);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[1]]);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![hero], "the next of the bar's last is its first");
    }

    /// `SelectPreviousCharacterMessage` 0x00636E30: `CycleSelection` with a step of -1 (`MOV [ESP + 0x4], 0xffffffff`;
    /// `JMP 0x00636CD0`), backward along the bar one member at a time, the bar's first wrapping round to its last.
    #[test]
    fn select_previous_character_message_0x00636e30_steps_backward_along_the_bar_and_wraps() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        assert_eq!(crate::game::party::CYCLE_PREVIOUS, -1);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_PREVIOUS);
        assert_eq!(
            selection(&w),
            vec![members[1]],
            "the previous of the bar's first is its last"
        );
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![members[0]]);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// `CCParty::CycleSelection` 0x00636CD0 (0x00636DFB): the member reached is selected through `SetSelection(id, 1, 1)`: it is
    /// the selection alone and the Click (row `SELECTION_CLICK`) plays.
    #[test]
    fn cycle_selection_0x00636cd0_selects_the_next_member_with_a_click() {
        use crate::{game::party::SELECTION_CLICK, gui::sound::SoundRequest};
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        assert_eq!(crate::game::party::controlled(&w), w.hero());
        w.interface.sounds.clear();
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[0]]);
        assert_eq!(
            w.interface.sounds,
            vec![SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// 0x00636DCE (+0x7F9 controllable byte 0) and 0x00636DE2 (slot 0x1D0, dead): such a member is passed over for the one after
    /// it, in either direction.
    #[test]
    fn cycle_selection_0x00636cd0_passes_over_the_uncontrollable_and_the_dead() {
        let (mut w, members) = party_of(3, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::test_support::set_health(&mut w, members[0], 0.0);
        w.get_mut(members[1]).unwrap().state.insert("controllable", 0);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[2]]);
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![hero], "back past both to the hero");
    }

    /// 0x00636D35: a controlled creature not on the bar (a fifth member), or nobody controlled, gives an index of -1 and the
    /// cycle returns: nothing is selected or changed, no Click.
    #[test]
    fn cycle_selection_0x00636cd0_does_nothing_when_the_controlled_creature_is_off_the_bar() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -2.0, 0.0));
        let off_bar = members[3];
        assert!(!party_bar(&w).members.contains(&off_bar));
        w.party_state.selection = vec![off_bar];
        w.party_state.selection_changed = false;
        w.interface.sounds.clear();
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![off_bar]);
        assert!(!w.party_state.selection_changed);
        assert!(w.interface.sounds.is_empty());
        w.party_state.selection.clear();
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_PREVIOUS);
        assert!(selection(&w).is_empty());
        assert!(!w.party_state.selection_changed);
    }

    /// The cycle walks the bar (+0xC8) alone: with the bar's other members dead, the fifth member, living and controllable, is
    /// not reached; the walk wraps to the controlled creature.
    #[test]
    fn cycle_selection_0x00636cd0_never_reaches_a_member_off_the_bar() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        for &m in &members[..3] {
            crate::test_support::set_health(&mut w, m, 0.0);
        }
        w.party_state.selection = vec![hero, members[3]];
        crate::game::party::select_next(&mut w, crate::game::party::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// `CCParty::SetSelection` 0x006368F0 (0x00636B91): a changed selection resets the follow's catch-up, and the answer is 1
    /// only where the creature was found (0x00636A9F, set at 0x00636B1B, returned at 0x00636B9D); each change is counted for the
    /// host's music regions, which the old and the new creature's trigger loops (0x00636A1B, 0x00636B05) tell; the same
    /// selection again is not (0x0063697E returns 0).
    #[test]
    fn set_selection_0x006368f0_resets_the_catch_up_and_answers_for_a_found_creature() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.catch_up.insert(members[0], 1.0);
        let serial = w.party_state.selection_serial;
        assert!(crate::game::party::set_selection(&mut w, members[0], false));
        assert_eq!(w.party_state.selection_serial, serial + 1);
        assert!(!crate::game::party::set_selection(&mut w, members[0], false));
        assert_eq!(w.party_state.selection_serial, serial + 1);
        assert!(w.party_state.catch_up.is_empty());
        assert!(
            !crate::game::party::set_selection(&mut w, u32::MAX, false),
            "not a creature: selection cleared, answer 0"
        );
        assert!(selection(&w).is_empty());
        let _ = hero;
    }

    /// `CCCreatureStats::EnsurePartyData` 0x0071CCD0 (the CALL in `AddToPool` at 0x0063A11C, the party data not there yet at
    /// 0x0071CD0C): a creature has party data once it has joined the pool and not before.
    #[test]
    fn ensure_party_data_0x0071cd0c_is_made_by_the_pool_join() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        assert!(!w.interface.quickbars.contains_key(&other));
        crate::game::party::set_follower_state(&mut w, other, 1);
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

    /// `CCPlayer::SetControlled` 0x0069D540 (CALL of `CCArea::SetCurrent` at 0x0069D5DC): when the controlled creature's area
    /// changes, every object of the new area (current) and of the old one is asked to update its AI level (slot 0xA4,
    /// `RequestAILevelUpdate`), so a bystander of the area left falls out of the lists and one of the area entered joins them.
    #[test]
    fn set_controlled_0x0069d540_updates_the_ai_levels_of_both_areas_when_the_area_changes() {
        let (mut w, here) = world();
        let there = w.add(crate::world::ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let away = w.add(crate::world::ObjectType::Area, "c", "c", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = away;
        let first = creature(&mut w, here, 0, Vec3::ZERO);
        let near_first = creature(&mut w, here, 0, Vec3::new(5.0, 0.0, 0.0));
        let second = creature(&mut w, there, 0, Vec3::ZERO);
        let near_second = creature(&mut w, there, 0, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(crate::game::party::ai_level(&w, near_first), -1);
        crate::game::party::set_selection(&mut w, first, false);
        assert!(
            crate::game::party::ai_level(&w, near_first) >= 1,
            "the area made current wakes its objects"
        );
        assert_eq!(crate::game::party::ai_level(&w, near_second), -1);
        crate::game::party::set_selection(&mut w, second, false);
        assert_eq!(
            crate::game::party::ai_level(&w, near_first),
            -1,
            "the area left is asked too"
        );
        assert!(crate::game::party::ai_level(&w, near_second) >= 1);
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

    /// `CCParty::CatchUpMembers` 0x006326C0 (the call at 0x0063279B, `IsStillPerceived` 0x006A8D60 with its third argument 0): a
    /// member is set on its walking slot when the controlled creature is out of the member's OWN perception range (30 m for a
    /// creature with none), not only past the fixed 60 m, or when the ray between their eyes is blocked; one in its range with a
    /// clear ray stays where it is, and only its position is set (0x006327DA), the area untouched.
    #[test]
    fn catch_up_members_0x006326c0_asks_the_members_own_range_and_the_ray() {
        let clear = |_: &crate::world::World, _: u32, _: u32| true;
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(members[1]).unwrap().position = Vec3::new(0.0, -40.0, 0.0);
        let area = w.get(members[1]).unwrap().area;
        crate::game::party::follow::party_after_conversation(&mut w, None, &clear, &clear);
        assert_eq!(
            w.get(members[0]).unwrap().position,
            Vec3::new(0.0, -20.0, 0.0),
            "in its range, in sight"
        );
        let moved = w.get(members[1]).unwrap().position;
        assert!(
            (moved.y - -40.0).abs() > 1.0,
            "40 m is past a 30 m range, though not past 60 m: {moved:?}"
        );
        assert_eq!(w.get(members[1]).unwrap().area, area);
        // The same member within its range but with no ray to the controlled creature.
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let blocked = |_: &crate::world::World, _: u32, _: u32| false;
        crate::game::party::follow::party_after_conversation(&mut w, None, &clear, &blocked);
        assert_ne!(w.get(members[0]).unwrap().position, Vec3::new(0.0, -20.0, 0.0));
    }

    /// `CCParty::Add` 0x00637560 (0x006375E9): a creature whose CharType is 1 joins at the head of the active list, whenever it joins;
    /// one with none set (the constructor's 0, `InitMembers` 0x006B453E) at the end.
    #[test]
    fn add_0x00637560_puts_a_character_type_1_at_the_head() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let b = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        let pc = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(pc).unwrap().state.insert(crate::world::CHAR_TYPE, 1);
        for o in [a, b, pc] {
            crate::game::party::set_follower_state(&mut w, o, 1);
        }
        let order = crate::game::party::members(&w);
        let at = |o: u32| order.iter().position(|&m| m == o).unwrap();
        assert!(at(pc) < at(a) && at(a) < at(b), "{order:?}");
    }

    /// `CCParty::SetSelection` 0x00636B73: taking a creature other than the leader tells the training mode
    /// (`TutorialControl::SendEvent(0x424, 0)`), which, waiting for it, gets the event on the controlled creature for `genev_tutorial`.
    #[test]
    fn set_selection_0x006368f0_sends_the_training_mode_its_select_another_event() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::set_follower_state(&mut w, other, 1);
        w.interface.training_mode = 2;
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: 0x424,
            event: None,
        });
        let hero = w.hero();
        crate::game::party::set_selection(&mut w, hero, false);
        assert_eq!(
            crate::test_support::events(&mut w)
                .iter()
                .filter(|e| e.1 == 0x424)
                .count(),
            0,
            "the leader is not another character"
        );
        crate::game::party::set_selection(&mut w, other, false);
        let sent = crate::test_support::events(&mut w);
        assert_eq!(
            sent.iter()
                .filter(|e| e.1 == 0x424)
                .map(|e| (e.0, e.3.clone()))
                .collect::<Vec<_>>(),
            [(other, vec![2])]
        );
    }

    /// `CCPlayer::RaiseEntryEvents`: with no module the JZ at 0x0069DAA7 leaves the function, so the dead entrant's DEATH
    /// (0x0069DB27, 0x0069DB35) is not raised either. With a module (0x0069DABD not taken) ENTER is queued.
    #[test]
    fn raise_entry_events_raises_nothing_without_a_module_0x0069daa7() {
        let (mut w, _) = world();
        let hero = w.hero();
        crate::test_support::set_health(&mut w, hero, 0.0);
        let module = w.module();
        crate::game::party::selection::raise_entry_events(&mut w, hero);
        assert!(w.next_due_to().is_some(), "with the module: ENTER");
        while w.next_due_to().is_some() {}
        w.destroy(module);
        crate::game::party::selection::raise_entry_events(&mut w, hero);
        assert!(w.next_due_to().is_none(), "no module, no DEATH");
    }

    /// `CCCreature::IsControlled` (0x006A7D30), the term `CanGlow` ORs in: the creature's id equals the one controlled creature's
    /// (the selection's first), `controlled` answers OBJECT_INVALID, the engine's -1, where none is selected.
    #[test]
    fn is_controlled_is_the_one_controlled_creatures_id_0x006a7d30() {
        let (mut w, area) = world();
        let hero = w.hero();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::select(&mut Functions::new(&mut w), hero, false);
        let is_controlled = |w: &crate::world::World, id: u32| id == crate::game::party::controlled(w);
        assert!(is_controlled(&w, hero));
        assert!(!is_controlled(&w, other));
        assert_ne!(crate::game::party::controlled(&w), other);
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
        w.start_next(c);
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

    /// `QueueMoveToLocation` (0x0069EF30)'s player argument: the click's move is the player's (CALL 0x006AE08B, player 1), the
    /// party's follow is not (PUSH 0x0 at 0x007610BB, CALL 0x007610D0), so only the click's raises PLAYER_COMMAND_ADDED and reads
    /// as player-issued; both also set the move's data flag 6 from their own argument (1 the click, 0 the follow).
    #[test]
    fn queue_move_to_location_0x0069ef30_is_the_players_from_a_click_not_from_the_follow() {
        let (mut w, area) = world();
        let clicked = creature(&mut w, area, 1, Vec3::ZERO);
        let follower = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
        /// Fixture: where both are sent.
        const SPOT: Vec3 = Vec3::new(5.0, 0.0, 0.0);
        let spot = crate::game::commands::Location {
            area,
            position: SPOT,
            facing: 0.0,
            orientation: None,
        };
        crate::game::party::follow::issue_move(&mut Functions::new(&mut w), clicked, spot, true, true, 0);
        crate::game::party::follow::issue_move(&mut Functions::new(&mut w), follower, spot, true, false, 0);
        let move_of = |w: &crate::world::World, o: u32| w.get(o).unwrap().commands.front().cloned().unwrap();
        assert!(move_of(&w, clicked).player_issued && move_of(&w, clicked).flag(FLAG_PLAYER));
        assert!(!move_of(&w, follower).player_issued && !move_of(&w, follower).flag(FLAG_PLAYER));
        let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_due())
            .map(|q| (q.event.target, q.event.kind))
            .collect();
        assert!(raised.contains(&(clicked, crate::game::commands::PLAYER_COMMAND_ADDED)));
        assert!(!raised.iter().any(|&(o, _)| o == follower));
    }

    /// `CCParty::RebuildBar` 0x00635B60: the bar holds the first four of the active party (the walk stops once four slots are
    /// filled, 0x00635CBC); `Party.SelectableMemberCount` counts the living of those walked (0x00635D1D, set at 0x00635F70) and
    /// `Party.SelectedCount` the bar's slots that are selected (0x00635EDF), so a selected creature off the bar, or a dead
    /// member, is no part of either.
    #[test]
    fn rebuild_bar_0x00635b60_counts_the_bars_living_and_selected_members() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let bar = party_bar(&w);
        assert_eq!(
            bar.members.len(),
            4,
            "the hero and three followers; the fifth member has no slot"
        );
        assert_eq!(bar.members[0], hero);
        assert_eq!(bar.selectable, 4);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        assert_eq!(party_bar(&w).selectable, 3, "a dead member is not selectable");
        // The selection holds the hero and the member left off the bar: only the hero is a slot.
        let off_bar = members[3];
        assert!(!party_bar(&w).members.contains(&off_bar));
        w.party_state.selection = vec![hero, off_bar];
        assert_eq!(party_bar(&w).selected, 1);
    }

    /// 0x00635CC2-0x00635D85: slot k takes the k-th member walked, in the active party's order, the leader first; a leader
    /// set to a follower (`SetPartyLeader` 0x00636180, which rebuilds the bar at 0x0063623B) moves it to slot 0.
    #[test]
    fn rebuild_bar_0x00635b60_fills_the_slots_in_the_partys_order() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        assert_eq!(party_bar(&w).members, crate::game::party::members_in_order(&w));
        assert_eq!(party_bar(&w).members, vec![hero, members[0], members[1]]);
        super::set_leader(&mut w, members[1]);
        assert_eq!(party_bar(&w).members, vec![members[1], hero, members[0]]);
    }

    /// 0x00635CB7: the walk stops once four slots are filled, so of six members only the first four have a slot.
    #[test]
    fn rebuild_bar_0x00635b60_holds_at_most_four_members() {
        let (w, members) = party_of(5, Vec3::new(0.0, -3.0, 0.0));
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![w.hero(), members[0], members[1], members[2]]);
        assert!(!bar.members.contains(&members[3]) && !bar.members.contains(&members[4]));
        assert_eq!(bar.selectable, 4, "only the walked four are counted");
    }

    /// 0x00635CF9: a party id with no creature takes no slot, so the member after it takes the slot instead and the
    /// counts leave it out.
    #[test]
    fn rebuild_bar_0x00635b60_gives_a_member_with_no_creature_no_slot() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        assert!(w.destroy(members[0]).is_some());
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, members[1], members[2], members[3]]);
        assert_eq!(bar.selectable, 4);
    }

    /// 0x00635D1D: a dead member is not selectable but keeps its slot (the summoned skip at 0x00635D39, not the dead test,
    /// takes a slot away).
    #[test]
    fn rebuild_bar_0x00635b60_keeps_a_dead_members_slot_but_does_not_count_it() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
        crate::test_support::set_health(&mut w, members[1], 0.0);
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![w.hero(), members[0], members[1]]);
        assert_eq!(bar.selectable, 2);
    }

    /// 0x00635E17, 0x00635EDF: SelectedCount is the bar's slots whose member is in the selection, each slot once, whatever
    /// the selection's order or size.
    #[test]
    fn rebuild_bar_0x00635b60_counts_each_selected_slot_once() {
        let (mut w, members) = party_of(3, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        // The test world starts with its hero selected (`World::default`, `restore_selected`).
        w.party_state.selection.clear();
        assert_eq!(party_bar(&w).selected, 0, "nothing selected");
        w.party_state.selection = vec![members[2], hero, members[0]];
        assert_eq!(party_bar(&w).selected, 3);
        w.party_state.selection = vec![members[1]];
        assert_eq!(party_bar(&w).selected, 1);
    }

    /// 0x00635CAD: with no member in the party the walk is skipped: no slot is filled and both counts are 0.
    #[test]
    fn rebuild_bar_0x00635b60_of_an_empty_party_is_empty() {
        let (mut w, _) = party_of(0, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        restore_follower_state(&mut w, hero, super::UNAVAILABLE);
        w.party_state.selection = vec![hero];
        assert!(crate::game::party::members_in_order(&w).is_empty());
        assert_eq!(party_bar(&w), crate::game::party::PartyBar::default());
    }

    /// 0x00635D09 (`IsPickable` 0x006BA810): a member of the party is pickable through stealth and a cleared interactive
    /// byte (its in-party byte, 0x006BA82F), so it is still counted selectable.
    #[test]
    fn rebuild_bar_0x00635b60_counts_a_stealthed_member_selectable() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
        let state = &mut w.get_mut(members[0]).unwrap().state;
        state.insert("stealth", 1);
        state.insert("interactive", 0);
        assert!(crate::game::party::is_pickable(&w, members[0]));
        assert_eq!(party_bar(&w).selectable, 2);
    }

    /// 0x00635D28-0x00635D39: a summoned creature in the active party (`IsSummonedCreature`, +0x604) is counted selectable,
    /// the count being taken before the test, but takes no slot and adds nothing to SelectedCount; the slot goes to the
    /// member after it, so a sixth walked member still gets the fourth slot.
    #[test]
    fn rebuild_bar_0x00635b60_gives_a_summoned_creature_no_slot_but_counts_it_selectable() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let summoned = members[0];
        w.get_mut(summoned)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
        w.party_state.selection = vec![summoned];
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, members[1], members[2], members[3]]);
        assert_eq!(bar.summons.len(), 4);
        assert_eq!(bar.selectable, 5, "the summoned creature and the four with a slot");
        assert_eq!(bar.selected, 0, "the selected summoned creature is no slot's member");
        // A cleared byte (`RefreshPoolMemberState` stores 0 at 0x006BBEB3) gives it its slot back.
        w.get_mut(summoned)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 0);
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, summoned, members[1], members[2]]);
        assert_eq!((bar.selectable, bar.selected), (4, 1));
    }

    /// 0x00635DAC, 0x00635F2E: each slot carries its member's `SummonedCreatureID` (+0x614), -1 where it has none, whether
    /// the attribute was never set or stores -1.
    #[test]
    fn rebuild_bar_0x00635b60_lists_each_slots_summon() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let pet = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let key = crate::game::creature_update::SUMMONED_CREATURE_ID;
        w.get_mut(members[0]).unwrap().state.insert(key, pet as i32);
        w.get_mut(members[1]).unwrap().state.insert(key, -1);
        let bar = party_bar(&w);
        assert_eq!(bar.members, vec![hero, members[0], members[1]]);
        assert_eq!(
            bar.summons,
            vec![
                crate::scripting::value::OBJECT_INVALID,
                pet,
                crate::scripting::value::OBJECT_INVALID
            ]
        );
        // +0x100 as stored (0x00635C27, 0x00635F2E): four entries, the slot past the three members -1 too.
        assert_eq!(
            bar.summon_slots(),
            [
                crate::scripting::value::OBJECT_INVALID,
                pet,
                crate::scripting::value::OBJECT_INVALID,
                crate::scripting::value::OBJECT_INVALID
            ]
        );
    }

    /// 0x00635E62, 0x00635EDF-0x00635EE6: SelectedCount adds a slot's selected summon to its selected member, so a slot
    /// with both selected counts twice; a summon no slot carries is not counted.
    #[test]
    fn rebuild_bar_0x00635b60_counts_a_selected_summon() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let pet = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.party_state.selection = vec![pet];
        assert_eq!(party_bar(&w).selected, 0, "no slot carries it yet");
        w.get_mut(members[0])
            .unwrap()
            .state
            .insert(crate::game::creature_update::SUMMONED_CREATURE_ID, pet as i32);
        assert_eq!(party_bar(&w).selected, 1);
        w.party_state.selection = vec![members[0], pet];
        assert_eq!(party_bar(&w).selected, 2);
        w.party_state.selection = vec![hero];
        assert_eq!(party_bar(&w).selected, 1);
    }

    /// `CCCreature::RestoreState` 0x006A8AC0: the player's character's equipment (+0xBE0) and backpack (Inventory +0x8) are made
    /// droppable, not its plot items (Inventory +0x18, never passed to `MakeAllItemsDroppable`: 0x006A8AF5); and every
    /// creature has its AI level chosen (`UpdateAILevel`, vtable +0x154, 0x006A8B5D): the party member's is a live one.
    #[test]
    fn restore_state_0x006a8ac0_leaves_plot_items_and_chooses_the_ai_level() {
        let (mut w, area) = world();
        let hero = w.hero();
        let item = |w: &mut crate::world::World, plot: bool| {
            let id = w.add(crate::world::ObjectType::Item, "i", "i", area, Vec3::ZERO);
            let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                base_item: 1,
                stack: 1,
                ..Default::default()
            });
            data.plot = plot;
            data.droppable = false;
            data.owner = hero;
            w.get_mut(id).unwrap().item = Some(data);
            let pack = w.pack_of(hero);
            w.get_mut(pack).unwrap().inventory.push(id);
            id
        };
        let (packed, plot) = (item(&mut w, false), item(&mut w, true));
        crate::game::party::restore_state(&mut w, hero);
        let droppable = |w: &crate::world::World, i: u32| w.get(i).unwrap().item.as_ref().unwrap().droppable;
        assert!(droppable(&w, packed));
        assert!(!droppable(&w, plot), "a plot item is no part of the backpack's sweep");
        assert!(
            crate::game::party::ai_level(&w, hero) >= 0,
            "UpdateAILevel ran for the player's character"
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
        assert!(!crate::game::party::pool(&w).contains(&dog), "never in the pool");
        w.unload(&[dog]);
        assert!(w.party_state.non_party.is_empty(), "unloaded with its area");
    }

    /// `CCCreature::LoadFromStruct` 0x006BE980 lists a saved non-party creature through AddNonPartyFollower (0x006342E0, call
    /// 0x006BEB09): a creature outside the pool joins the list and is made active; a pool member is refused.
    #[test]
    fn load_from_struct_0x006be980_lists_a_non_party_byte_by_add_non_party_follower() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().active = false;
        assert!(crate::game::party::add_non_party_follower(&mut w, dog));
        assert!(w.party_state.non_party.contains(&dog));
        assert!(w.get(dog).unwrap().is_active());
        assert!(
            !crate::game::party::add_non_party_follower(&mut w, dog),
            "already listed"
        );
        let pooled = crate::game::party::pool(&w).first().copied();
        if let Some(m) = pooled {
            assert!(
                !crate::game::party::add_non_party_follower(&mut w, m),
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
        restore_follower_state(&mut w, c, 0);
        assert!(!super::in_pool(&w, c));
        restore_follower_state(&mut w, c, super::AVAILABLE);
        assert!(super::in_pool(&w, c));
    }

    /// `CCParty::SelectFirstControllable` 0x00636C00: with no living controllable member the loop ends at 0x00636C2B and
    /// returns; no SetSelection runs, so the selection is not marked changed and the follow's catch-up is not reset.
    #[test]
    fn select_first_controllable_0x00636c00_selects_nothing_when_no_member_can_be() {
        let (mut w, _) = world();
        let hero = w.hero();
        w.party_state.selection.clear();
        w.party_state.selection_changed = false;
        w.party_state.catch_up.insert(hero, 1.0);
        w.interface.sounds.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert!(!w.party_state.selection_changed);
        assert!(w.party_state.catch_up.contains_key(&hero));
        assert!(w.party_state.selection.is_empty(), "the selection is left as it was");
        assert!(w.interface.sounds.is_empty(), "no SetSelection, no Click");
    }

    /// 0x00636C04-0x00636CA6: the walk starts at the active party's first; with all of them selectable the first is chosen,
    /// not a later one nor the creature made uncontrollable.
    #[test]
    fn select_first_controllable_0x00636c00_takes_the_first_member_in_the_partys_order() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        assert_eq!(crate::game::party::members_in_order(&w)[0], hero);
        w.party_state.selection.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[1]), I(0)]);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// 0x00636C62: a member whose controllable byte (+0x7F9) is 0 is passed over, though it is first: the next is chosen.
    #[test]
    fn select_first_controllable_0x00636c00_passes_over_an_uncontrollable_member() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert_eq!(selection(&w), vec![members[0]]);
    }

    /// 0x00636C77: a dead member (slot 0x1D0) is passed over, though it is first and controllable.
    #[test]
    fn select_first_controllable_0x00636c00_passes_over_a_dead_member() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::test_support::set_health(&mut w, hero, 0.0);
        w.party_state.selection.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[1]), I(0)]);
        assert_eq!(selection(&w), vec![members[0]]);
    }

    /// 0x00636C9F-0x00636CA6: the choice goes through `SetSelection(id, 1, 1)`: it is the selection alone, controlled, the change
    /// flagged and the Click (row `SELECTION_CLICK`) played.
    #[test]
    fn select_first_controllable_0x00636c00_selects_with_a_click() {
        use crate::{game::party::SELECTION_CLICK, gui::sound::SoundRequest};
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.clear();
        w.party_state.selection_changed = false;
        w.interface.sounds.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(0)]);
        assert_eq!(selection(&w), vec![hero]);
        assert_eq!(crate::game::party::controlled(&w), hero);
        assert!(w.party_state.selection_changed);
        assert_eq!(
            w.interface.sounds,
            vec![SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// Runs SetControllable on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_controllable_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, SET_CONTROLLABLE, 2);
        (r, m.stack().to_vec())
    }

    /// 0x00660FFD-0x00661023: the object is popped first, the int second; either pop failing (0x00661006) is the error, and
    /// no creature's flag is written.
    #[test]
    fn setcontrollable_0x00660ff0_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        // Nothing on the stack: the object's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[]);
        assert!(r.is_err());
        // The object alone: the int's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[O(c)]);
        assert!(r.is_err());
        assert!(!w.get(c).unwrap().state.contains_key("controllable"));
        // The int on top where the object is popped first: the object's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[O(c), I(0)]);
        assert!(r.is_err());
        assert!(!w.get(c).unwrap().state.contains_key("controllable"));
    }

    /// 0x00661038-0x0066103D `CMP [ESP+4],0; SETNZ CL`: any non-zero int (-1, 2) makes the creature controllable, 0 does not.
    #[test]
    fn setcontrollable_0x00660ff0_any_non_zero_int_is_controllable() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let hero = w.hero();
        for v in [-1, 2, 1] {
            call(&mut w, hero, SET_CONTROLLABLE, &[O(c), I(0)]);
            assert_eq!(w.get(c).unwrap().state["controllable"], 0);
            call(&mut w, hero, SET_CONTROLLABLE, &[O(c), I(v)]);
            assert_eq!(w.get(c).unwrap().state["controllable"], 1, "int {v}");
        }
    }

    /// 0x0066102F-0x00661036: GetCreatureById finds no creature for a placeable or OBJECT_INVALID; nothing is written and the
    /// command still succeeds.
    #[test]
    fn setcontrollable_0x00660ff0_no_creature_does_nothing_and_succeeds() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "door", "", area, Vec3::ZERO);
        let (r, _) = set_controllable_on(&mut w, &[I(0), O(door)]);
        assert_eq!(r, Ok(()));
        assert!(!w.get(door).unwrap().state.contains_key("controllable"));
        let (r, _) = set_controllable_on(&mut w, &[I(1), O(OBJECT_INVALID)]);
        assert_eq!(r, Ok(()));
    }

    /// 0x00661043: made uncontrollable, the controlled creature is deselected and the first living controllable member of the
    /// active party is selected (0x006A5F40); made controllable, only the flag changes and the selection stays.
    #[test]
    fn setcontrollable_0x00660ff0_uncontrollable_hands_control_on_controllable_only_sets_the_flag() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.clear();
        super::set_selection(&mut w, members[0], true);
        assert_eq!(crate::game::party::controlled(&w), members[0]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(1)]);
        assert_eq!(selection(&w), vec![members[0]], "controllable: the selection stays");
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(0)]);
        assert_eq!(w.get(members[0]).unwrap().state["controllable"], 0);
        assert_eq!(crate::game::party::controlled(&w), hero);
    }

    /// 0x00661048 `XOR EAX,EAX`: once both values are popped the command answers 0 and pushes nothing, creature or not.
    #[test]
    fn setcontrollable_0x00660ff0_returns_success_and_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "", area, Vec3::ZERO);
        let (r, stack) = set_controllable_on(&mut w, &[I(1), O(c)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        let (r, stack) = set_controllable_on(&mut w, &[I(1), O(door)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }

    /// Runs SetPrimaryControlled on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_primary_controlled_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, SET_PRIMARY_CONTROLLED, 1);
        (r, m.stack().to_vec())
    }

    /// 0x0066105B-0x00661064: the object's pop failing (an empty stack, or an int where the object is) is 0xFFFFFD81, an
    /// error, and nothing is selected.
    #[test]
    fn setprimarycontrolled_0x00661050_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        let (r, _) = set_primary_controlled_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_primary_controlled_on(&mut w, &[I(members[0] as i32)]);
        assert!(r.is_err());
        assert_eq!(super::controlled(&w), hero);
    }

    /// 0x00661074-0x0066107D: with no party (GetParty answers 0) nothing is done: the flag is left and nobody is selected;
    /// the command still answers 0.
    #[test]
    fn setprimarycontrolled_0x00661050_does_nothing_with_no_party() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let m0 = members[0];
        let hero = w.hero();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(m0), I(0)]);
        let before = selection(&w);
        let party = w.party();
        w.destroy(party);
        assert_eq!(super::get_party(&w), None);
        let (r, _) = set_primary_controlled_on(&mut w, &[O(m0)]);
        assert_eq!(r, Ok(()));
        assert_eq!(w.get(m0).unwrap().state["controllable"], 0);
        assert_eq!(selection(&w), before);
    }

    /// 0x00661096 `ForScript_SetControllable(1)`: an uncontrollable creature is made controllable, a dead one too.
    #[test]
    fn setprimarycontrolled_0x00661050_makes_it_controllable_dead_or_alive() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        for &m0 in &members {
            call(&mut w, hero, SET_CONTROLLABLE, &[O(m0), I(0)]);
        }
        crate::test_support::set_health(&mut w, members[1], 0.0);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[0])]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[1])]);
        assert_eq!(w.get(members[0]).unwrap().state["controllable"], 1);
        assert_eq!(w.get(members[1]).unwrap().state["controllable"], 1);
    }

    /// 0x006610B8-0x006610C2 `SetSelection(id, 0, 1)`: a living creature becomes the selection alone and is controlled; its
    /// click argument is 0, so no Click is played.
    #[test]
    fn setprimarycontrolled_0x00661050_selects_a_living_creature_without_a_click() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        super::set_selection(&mut w, hero, true);
        w.interface.sounds.clear();
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[1])]);
        assert_eq!(selection(&w), vec![members[1]]);
        assert_eq!(super::controlled(&w), members[1]);
        assert!(w.interface.sounds.is_empty(), "SetSelection's click argument is 0");
    }

    /// 0x006610B2-0x006610B6: a dead creature (slot 0x1D0 not 0) is not selected; whoever was controlled stays.
    #[test]
    fn setprimarycontrolled_0x00661050_a_dead_creature_is_not_selected() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        super::set_selection(&mut w, hero, false);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[0])]);
        assert_eq!(selection(&w), vec![hero]);
        assert_eq!(super::controlled(&w), hero);
    }

    /// 0x006610C8 `XOR EAX,EAX`: once the object is popped the command answers 0 and pushes nothing, selected or not.
    #[test]
    fn setprimarycontrolled_0x00661050_returns_success_and_pushes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let (r, stack) = set_primary_controlled_on(&mut w, &[O(members[0])]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        crate::test_support::set_health(&mut w, members[0], 0.0);
        let (r, stack) = set_primary_controlled_on(&mut w, &[O(members[0])]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }

    /// `CCParty::UpdateMemberGuiStats` 0x0062FD60, 0x0062FE98 and 0x0062FEBB: the Money attribute's change byte, set by any
    /// write (a write of the same value too), queues EVENT_TYPE_PARTY_MONEY_CHANGED once per pass however many members are
    /// walked; a pass with no write queues none.
    #[test]
    fn update_member_gui_stats_0x0062fd60_announces_the_purse_on_a_write_once_per_pass() {
        use crate::{game::party::selection::PARTY_MONEY_CHANGED, gui::quickbar::update_quickbars};
        let (mut w, members) = party_of(2, Vec3::ZERO);
        assert_eq!(members.len(), 2);
        let money_events = |w: &mut crate::world::World| {
            std::iter::from_fn(|| w.next_due_to())
                .filter(|(_, q)| q.event.kind == PARTY_MONEY_CHANGED)
                .map(|(_, q)| q.event.ints)
                .collect::<Vec<_>>()
        };
        update_quickbars(&mut Functions::new(&mut w));
        assert!(money_events(&mut w).is_empty());
        let party = w.party();
        w.set_money(party, 0);
        update_quickbars(&mut Functions::new(&mut w));
        assert_eq!(money_events(&mut w), [vec![0]]);
        update_quickbars(&mut Functions::new(&mut w));
        assert!(money_events(&mut w).is_empty());
    }

    /// `CCParty::Select` 0x00639E50 (0x00639F58, `CALL 0x00698960`): the ON_SELECT script runs inside the select call, so what
    /// it writes is there when select returns, not at the next dispatch.
    #[test]
    fn select_0x00639e50_runs_on_select_inside_the_call() {
        struct Table(std::sync::Arc<crate::scripting::machine::Script>);
        impl crate::scripting::events::Scripts for Table {
            fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                (name == "sel").then(|| self.0.clone())
            }
        }
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let member = members[0];
        // SetLocalInt(member, "picked", 1): command 64.
        let ops = vec![
            crate::scripting::machine::Op::Const(I(1)),
            crate::scripting::machine::Op::Const(crate::scripting::value::Value::String("picked".into())),
            crate::scripting::machine::Op::Const(O(member)),
            crate::scripting::machine::Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            crate::scripting::machine::Op::Retn,
        ];
        let mut table = Table(std::sync::Arc::new(crate::scripting::machine::Script::assemble(
            "sel", ops,
        )));
        w.get_mut(member).unwrap().script = "sel".into();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut table);
        assert!(crate::game::party::select(&mut f, member, false));
        assert_eq!(w.get(member).unwrap().locals.ints.get("picked").copied(), Some(1));
    }

    /// `CCParty::SetSelection` 0x006368F0: a click's select (`Select` 0x00639E50) and a cycle
    /// (`CycleSelection` 0x00636CD0) that take a creature play `PlayGUISound(0x2B, "Click")`; a selection that is already just
    /// that creature, and a Shift's append (`AppendToSelection`), play none.
    #[test]
    fn set_selection_0x006368f0_clicks_when_the_selection_took_a_creature() {
        use crate::{game::party::SELECTION_CLICK, gui::sound::SoundRequest};
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let click = SoundRequest::Gui {
            row: SELECTION_CLICK,
            column: "Click",
        };
        assert_eq!(SELECTION_CLICK, 0x2B);
        crate::game::party::select(
            &mut crate::scripting::functions::Functions::new(&mut w),
            members[0],
            false,
        );
        assert_eq!(w.interface.sounds, vec![click.clone()]);
        // Already just it: no second click.
        w.interface.sounds.clear();
        crate::game::party::select(
            &mut crate::scripting::functions::Functions::new(&mut w),
            members[0],
            false,
        );
        assert!(w.interface.sounds.is_empty());
        // The cycle takes the hero: a click.
        crate::game::party::select_next(&mut w, 1);
        assert_eq!(w.interface.sounds, vec![click]);
        // Shift appends, with no SetSelection.
        w.interface.sounds.clear();
        crate::game::party::select(
            &mut crate::scripting::functions::Functions::new(&mut w),
            members[0],
            true,
        );
        assert!(w.interface.sounds.is_empty());
    }

    /// `CCParty::SetSelection` 0x006368F0 (0x00636955-0x00636982): a selection that is exactly the id asked for returns 0 at once:
    /// no Click though `click` is 1, no input-group refresh, no change flagged, the catch-up kept.
    #[test]
    fn set_selection_0x006368f0_of_the_selection_already_made_changes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let m = members[0];
        assert!(crate::game::party::set_selection(&mut w, m, false));
        w.interface.sounds.clear();
        w.party_state.input_group_refreshes.clear();
        w.party_state.selection_changed = false;
        w.party_state.catch_up.insert(m, 1.0);
        let serial = w.party_state.selection_serial;
        assert!(!crate::game::party::set_selection(&mut w, m, true));
        assert!(w.interface.sounds.is_empty());
        assert!(w.party_state.input_group_refreshes.is_empty());
        assert!(!w.party_state.selection_changed);
        assert_eq!(w.party_state.selection_serial, serial);
        assert_eq!(w.party_state.catch_up.get(&m), Some(&1.0));
        assert_eq!(selection(&w), vec![m]);
    }

    /// 0x00636A7D (the selection emptied) and 0x00636AAC (the id pushed): a creature selected is the whole selection, the others
    /// dropped, and so the controlled creature; the answer is 1 (0x00636B1B).
    #[test]
    fn set_selection_0x006368f0_replaces_the_whole_selection_with_the_creature() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![hero, members[0]];
        assert!(crate::game::party::set_selection(&mut w, members[1], false));
        assert_eq!(selection(&w), vec![members[1]]);
        assert_eq!(crate::game::party::controlled(&w), members[1]);
        assert!(w.party_state.selection_changed);
    }

    /// 0x00636A89 (-1 skips the push) and 0x00636A9F (no creature found): the selection is left empty, nobody controlled, and the
    /// answer is 0; an object that is no creature is no creature found.
    #[test]
    fn set_selection_0x006368f0_of_no_creature_empties_the_selection() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![hero, members[0]];
        assert!(!crate::game::party::set_selection(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            false
        ));
        assert!(selection(&w).is_empty());
        assert_eq!(
            crate::game::party::controlled(&w),
            crate::scripting::value::OBJECT_INVALID
        );
        let area = w.get(hero).unwrap().area;
        let chest = w.add(
            crate::world::ObjectType::Placeable,
            "chest",
            "",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        w.party_state.selection = vec![hero];
        assert!(!crate::game::party::set_selection(&mut w, chest, false));
        assert!(w.party_state.selection.is_empty());
    }

    /// 0x00636952: the early return asks for a selection of one; where the id is selected among others, it is not refused but
    /// made the selection alone, answering 1.
    #[test]
    fn set_selection_0x006368f0_of_one_among_several_selected_narrows_to_it() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![members[0], hero];
        w.party_state.input_group_refreshes.clear();
        assert!(crate::game::party::set_selection(&mut w, members[0], false));
        assert_eq!(selection(&w), vec![members[0]]);
        assert_eq!(w.party_state.input_group_refreshes, vec![members[0]]);
    }

    /// 0x00636B20: `RefreshInputEffectGroups` is run on the creature selected, once a call; for -1 on nobody.
    #[test]
    fn set_selection_0x006368f0_refreshes_the_input_groups_of_the_creature_found() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.input_group_refreshes.clear();
        crate::game::party::set_selection(&mut w, members[0], false);
        crate::game::party::set_selection(&mut w, hero, false);
        assert_eq!(
            crate::game::party::take_input_group_refreshes(&mut w),
            vec![members[0], hero]
        );
        crate::game::party::set_selection(&mut w, crate::scripting::value::OBJECT_INVALID, false);
        assert!(crate::game::party::take_input_group_refreshes(&mut w).is_empty());
    }

    /// 0x00636B25-0x00636B73: the training event goes by the party's leader (+0x1E8), not by the hero: with a follower made
    /// leader, selecting the hero is selecting another character and sends `SendEvent(0x424, 0)`.
    #[test]
    fn set_selection_0x006368f0_sends_the_training_event_for_anyone_but_the_leader() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::set_follower_state(&mut w, other, 1);
        super::set_leader(&mut w, other);
        w.interface.training_mode = 2;
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: super::SELECTED_ANOTHER,
            event: None,
        });
        crate::game::party::set_selection(&mut w, other, false);
        assert_eq!(
            crate::test_support::events(&mut w)
                .iter()
                .filter(|e| e.1 == super::SELECTED_ANOTHER)
                .count(),
            0,
            "the leader is not another character"
        );
        let hero = w.hero();
        crate::game::party::set_selection(&mut w, hero, false);
        let sent: Vec<u32> = crate::test_support::events(&mut w)
            .iter()
            .filter(|e| e.1 == super::SELECTED_ANOTHER)
            .map(|e| e.0)
            .collect();
        assert_eq!(sent, vec![hero]);
    }

    /// 0x00636B9D-0x00636BA6: the Click wants both the creature found and `click` 1: a found creature with `click` 0, and -1
    /// with `click` 1, play nothing.
    #[test]
    fn set_selection_0x006368f0_clicks_only_for_a_found_creature_and_a_click() {
        use crate::{game::party::SELECTION_CLICK, gui::sound::SoundRequest};
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        w.interface.sounds.clear();
        crate::game::party::set_selection(&mut w, members[0], false);
        assert!(w.interface.sounds.is_empty());
        crate::game::party::set_selection(&mut w, crate::scripting::value::OBJECT_INVALID, true);
        assert!(w.interface.sounds.is_empty());
        let hero = w.hero();
        assert!(crate::game::party::set_selection(&mut w, hero, true));
        assert_eq!(
            w.interface.sounds,
            vec![SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// 0x00636B94: the follow's catch-up is reset whatever the id, -1 too.
    #[test]
    fn set_selection_0x006368f0_resets_the_catch_up_for_any_id() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        w.party_state.catch_up.insert(members[0], 1.0);
        assert!(!crate::game::party::set_selection(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            false
        ));
        assert!(!w.party_state.catch_up.contains_key(&members[0]));
    }

    /// `GameModeExplore::UpdateSelectedTargetMarker` 0x00712700: the first selected member's target (0x00712787), none as soon as another's
    /// differs (0x007127A6), a dead member's counting as none (`AttackTarget` 0x0070B980), and none with no one selected.
    #[test]
    fn update_selected_target_marker_0x00712700_finds_the_target_every_selected_member_attacks() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let (hero, m) = (w.hero(), members[0]);
        let area = w.get(hero).unwrap().area;
        let foe = creature(&mut w, area, 0, Vec3::new(0.0, 30.0, 0.0));
        let other = creature(&mut w, area, 0, Vec3::new(5.0, 30.0, 0.0));
        select_all(&mut w);
        assert_eq!(
            crate::game::party::selection::common_attack_target(&w, None),
            None,
            "nobody attacks"
        );
        w.get_mut(hero).unwrap().creature.attack_target = Some(foe);
        assert_eq!(
            crate::game::party::selection::common_attack_target(&w, None),
            None,
            "the other member has none"
        );
        w.get_mut(m).unwrap().creature.attack_target = Some(foe);
        assert_eq!(crate::game::party::selection::common_attack_target(&w, None), Some(foe));
        w.get_mut(m).unwrap().creature.attack_target = Some(other);
        assert_eq!(
            crate::game::party::selection::common_attack_target(&w, None),
            None,
            "they differ"
        );
        // A dead member's target is none, so it breaks the agreement it would have made.
        w.get_mut(m).unwrap().creature.attack_target = Some(foe);
        crate::test_support::set_health(&mut w, m, 0.0);
        assert_eq!(crate::game::party::selection::attack_target(&w, m), None);
        assert_eq!(crate::game::party::selection::common_attack_target(&w, None), None);
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (0x00636EFE-0x00636F0D): as many selected as there are
    /// living members collapses the selection to its first, through `SetSelection(first, 0, 1)`: no Click.
    #[test]
    fn toggle_full_party_select_0x00636e40_collapses_to_the_first_selected_without_a_click() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![members[1], hero, members[0]];
        w.interface.sounds.clear();
        select_all(&mut w);
        assert_eq!(selection(&w), [members[1]]);
        assert!(w.interface.sounds.is_empty(), "click 0: no Click");
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (0x00636F39): a selection smaller than the living count
    /// runs `SelectAllControllable`: the unselected members are appended in the party's order behind those already selected.
    #[test]
    fn toggle_full_party_select_0x00636e40_appends_every_controllable_member_when_sizes_differ() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![members[1]];
        select_all(&mut w);
        assert_eq!(selection(&w), [members[1], hero, members[0]]);
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (CMP at 0x00636ECB): sizes, not membership. With a dead
    /// member selected beside every living one, 3 selected differ from 2 living: no collapse, and the append adds nobody.
    #[test]
    fn toggle_full_party_select_0x00636e40_a_dead_member_selected_keeps_it_from_collapsing() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        crate::test_support::set_health(&mut w, members[0], 0.0);
        w.party_state.selection = vec![hero, members[0], members[1]];
        select_all(&mut w);
        assert_eq!(selection(&w), [hero, members[0], members[1]]);
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (0x00636E50-0x00636EAA): the living count has no
    /// controllable test, so a living uncontrollable member keeps every controllable one selected from collapsing (2 != 3),
    /// and the append (`SelectAllControllable`) passes it over.
    #[test]
    fn toggle_full_party_select_0x00636e40_counts_an_uncontrollable_living_member() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(members[1]).unwrap().state.insert("controllable", 0);
        w.party_state.selection = vec![hero, members[0]];
        select_all(&mut w);
        assert_eq!(selection(&w), [hero, members[0]]);
    }

    /// `CCParty::OnSelectionChanged` 0x00637220 (0x00637329-0x0063736F): control is the selection's first, whatever order the
    /// selection was made in, and nobody (-1) once the selection is empty.
    #[test]
    fn on_selection_changed_0x00637220_controls_the_selections_first_or_nobody() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[members[1], hero],
            true
        ));
        assert_eq!(crate::game::party::controlled(&w), members[1]);
        w.party_state.selection.clear();
        assert_eq!(
            crate::game::party::controlled(&w),
            crate::scripting::value::OBJECT_INVALID
        );
    }

    /// `CCParty::OnSelectionChanged` 0x00637220 (+0xB70 slot +0x54: 1 at 0x006372BD for each selected, 0 at 0x00637322 for each
    /// active member outside the selection): the flag `IsControlled` answers is exactly membership of the selection.
    #[test]
    fn on_selection_changed_0x00637220_marks_the_selected_and_unmarks_the_rest() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        for o in [hero, members[0], members[1]] {
            assert_eq!(
                call(&mut w, hero, crate::scripting::commands::IS_CONTROLLED, &[O(o)]),
                [I(1)]
            );
        }
        crate::game::party::set_selection(&mut w, members[0], false);
        assert_eq!(
            call(
                &mut w,
                hero,
                crate::scripting::commands::IS_CONTROLLED,
                &[O(members[0])]
            ),
            [I(1)]
        );
        for o in [hero, members[1]] {
            assert_eq!(
                call(&mut w, hero, crate::scripting::commands::IS_CONTROLLED, &[O(o)]),
                [I(0)]
            );
        }
    }

    /// `CCParty::OnSelectionChanged` 0x00637220 (`RebuildBar` at 0x006373B5): the bar's selected count follows each change.
    #[test]
    fn on_selection_changed_0x00637220_rebuilds_the_bars_selected_count() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        crate::game::party::set_selection(&mut w, members[0], false);
        assert_eq!(party_bar(&w).selected, 1);
        select_all(&mut w);
        assert_eq!(party_bar(&w).selected, 3);
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (JZ at 0x00636ED3): nobody selected and nobody living,
    /// 0 == 0, neither collapses nor appends: the selection stays empty.
    #[test]
    fn toggle_full_party_select_0x00636e40_does_nothing_with_nobody_selected_or_living() {
        let (mut w, _) = party_of(0, Vec3::ZERO);
        let hero = w.hero();
        crate::test_support::set_health(&mut w, hero, 0.0);
        w.party_state.selection.clear();
        w.party_state.selection_changed = false;
        select_all(&mut w);
        assert!(selection(&w).is_empty());
        assert!(!w.party_state.selection_changed);
    }

    /// `CCCreature::IsPickable` 0x006BA810: `(+0x42C && !stealth +0x7F0) || in-party +0x4F8` (0x006BA822 to 0x006BA82F).
    #[test]
    fn is_pickable_lets_a_party_member_through_stealth_and_non_interactive() {
        let (mut w, area) = world();
        let foe = creature(&mut w, area, 1, Vec3::ZERO);
        let member = creature(&mut w, area, 0, Vec3::new(1.0, 1.0, 1.0));
        w.get_mut(member).unwrap().state.insert("follower_state", 1);
        assert!(crate::game::party::is_pickable(&w, foe));
        for o in [foe, member] {
            w.get_mut(o).unwrap().state.insert("stealth", 1);
        }
        assert!(!crate::game::party::is_pickable(&w, foe));
        assert!(crate::game::party::is_pickable(&w, member));
        w.get_mut(member).unwrap().state.insert("interactive", 0);
        assert!(crate::game::party::is_pickable(&w, member));
        // Out of stealth, the interactive byte alone decides an outsider (0x006BA817).
        w.get_mut(foe).unwrap().state.insert("stealth", 0);
        assert!(crate::game::party::is_pickable(&w, foe));
        w.get_mut(foe).unwrap().state.insert("interactive", 0);
        assert!(!crate::game::party::is_pickable(&w, foe));
    }

    /// `CCParty::Load` (0x00637D50) reads no saved active list: each creature it loads has `SetFollowerState` (0x0063B9A0) called,
    /// so `CCParty::Add` (0x00637560) places it by CharType, not by the order the save lists them.
    #[test]
    fn ccparty_load_0x00637d50_joins_by_adds_rank_not_the_saved_order() {
        let (mut w, area) = world();
        let late = creature(&mut w, area, 0, Vec3::ZERO);
        let early = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(late).unwrap().state.insert(crate::world::CHAR_TYPE, 5);
        w.get_mut(early).unwrap().state.insert(crate::world::CHAR_TYPE, 2);
        restore_follower_state(&mut w, late, 1);
        restore_follower_state(&mut w, early, 1);
        let members = crate::game::party::members(&w);
        let at = |o| members.iter().position(|m| *m == o).unwrap();
        assert!(at(early) < at(late));
    }

    /// The LOD class (`CCObject` +0x240, what `LodManager::UpdateObjectBand` 0x00618A90 files a distance under) is 2 as constructed
    /// (0x00699AB2), 0 once a non-party follower (`AddNonPartyFollower` 0x00634352) or a party member (`CCParty::Add` 0x00637760), and
    /// 1 once removed from either (`RemoveNonPartyFollower` 0x00631E80, `CCParty::Remove` 0x0063791A).
    #[test]
    fn lod_class_0x00618a90_follows_the_party_and_follower_lists() {
        use crate::world::{LOD_CLASS_CONSTRUCTED, LOD_CLASS_LEFT, LOD_CLASS_PARTY};
        let (mut w, members) = party_of(1, Vec3::new(1.0, 0.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let class = |w: &crate::world::World, o: u32| w.get(o).unwrap().lod_class;
        assert_eq!(class(&w, members[0]), LOD_CLASS_PARTY, "CCParty::Add");
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(members[0])]);
        assert_eq!(class(&w, members[0]), LOD_CLASS_LEFT, "CCParty::Remove");
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(class(&w, dog), LOD_CLASS_CONSTRUCTED);
        call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
        assert_eq!(class(&w, dog), LOD_CLASS_PARTY, "AddNonPartyFollower");
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dog)]);
        assert_eq!(class(&w, dog), LOD_CLASS_LEFT, "RemoveNonPartyFollower");
    }
}
