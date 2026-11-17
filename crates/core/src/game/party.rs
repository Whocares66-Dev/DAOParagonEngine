//! Script functions of the party (dev/plan.md, workstream 3): who is in it and who leads it, the
//! followers' states and approval, those who follow outside it, a creature's money and its
//! heartbeat. The party is the hero and the followers whose state is active; a follower's state,
//! sub-state and approval are kept on it (its `state`), who the player controls in the world.

use crate::scripting::value::OBJECT_INVALID;

pub mod approval;
pub mod follow;
pub mod follower_info;
pub mod item_abilities;
pub mod member_gui_stats;
pub mod membership;
pub mod names;
pub mod options;
pub mod party_ai;
pub mod party_bar;
pub mod picker_entry;
pub mod picker_stage;
pub mod player;
pub mod script_commands;
pub mod selection;
pub mod stored_items;
#[cfg(test)]
pub(crate) mod tests_support;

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
    pub stored_items: std::collections::BTreeMap<u32, crate::game::party::stored_items::StoredItem>,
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
