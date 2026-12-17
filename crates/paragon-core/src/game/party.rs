//! The party: which creatures are the player's, and which of them the player controls right now (`CCParty`, with the
//! controlled id `CCPlayer` keeps). Its mechanisms, a file each:
//! - membership.rs: the pool, the active party, the follower records, the non-party followers, the leader, the save's
//!   list;
//! - follower_info.rs: a pool member's record and the script accessors of its fields;
//! - selection.rs: the selection and the controlled creature derived from it, the cycling, the click's select;
//! - party_bar.rs: the bar's four slots the interface reads;
//! - approval.rs: the approval records;
//! - follow.rs: the followers planned behind the controlled creature every half second, hold-positions, the click's
//!   move;
//! - item_abilities.rs, names.rs, options.rs, stored_items.rs, member_gui_stats.rs: what the party holds for the pool;
//! - player.rs: `CCPlayer`'s making of the party and the hero;
//! - picker_entry.rs, picker_stage.rs: the picker's rows and stage (the party's other half, its screens).

use crate::scripting::value::OBJECT_INVALID;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub mod approval;
#[cfg(test)]
mod contract_tests;
pub mod follow;
pub mod follower_info;
pub mod item_abilities;
pub mod member_gui_stats;
pub mod membership;
pub mod names;
pub mod options;
pub mod party_bar;
pub mod picker_entry;
pub mod picker_stage;
pub mod player;
pub mod selection;
pub mod stored_items;
#[cfg(test)]
pub(crate) mod tests_support;

/// One call of `CTlkTable::SetGender` (0x004E5CF0), told to the host ([`crate::world::World::tell`]) in call order
/// whenever `ForScript_SetPartyLeader` (0x006361D5) or leader `CCCreature::SetGender` (0x006A68C0) runs. A message,
/// not a polled boolean: every call — including a repeat of the same gender — reorders that gender's tables again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct TalkGender(pub bool);

/// The party (`CCParty`): who is in it ([`membership::Membership`]), who is selected and controlled
/// ([`selection::Selection`]), who leads, the approval records, and the words the party keeps for following, the
/// options and the interface. One resource of the Bevy world under [`World`](crate::world::World), which the rules reach
/// through
/// [`World::party_state`](crate::world::World::party_state) and
/// [`World::party_state_mut`](crate::world::World::party_state_mut), a host through `Res<PartyData>`.
#[derive(Clone, Debug, bevy_ecs::resource::Resource)]
pub struct PartyData {
    /// The pool, the active party, the follower records and the non-party followers (membership.rs).
    pub membership: membership::Membership,
    /// The selection and the controlled creature (selection.rs).
    pub selection: selection::Selection,
    /// The approval records (+0x300) in the order they were made (approval.rs).
    pub approval: Vec<approval::ApprovalRecord>,
    /// The party's leader (+0x1E8): the first member to join the empty active party, or whom `SetPartyLeader` named;
    /// apart from control (a switch of control leaves it). OBJECT_INVALID in a new party.
    pub leader: u32,
    /// The gender the talk tables were last ordered by `SetPartyLeader` (`CTlkTable::SetGender`, 0x006361D5): whether
    /// the new leader is female. None until it is called: the tables follow the hero's gender, as the campaign's load
    /// set them.
    pub talk_female: Option<bool>,
    /// Each pool member's item abilities (the `CreatureAbilities` instance list, +0x168 of its stats;
    /// `item_abilities.rs`).
    pub item_abilities: BTreeMap<u32, Vec<item_abilities::ItemInstance>>,
    /// #34: the party's HoldPositions (+0xA4, ToggleHoldPartyMessage 0x0062F1F0): the follow and
    /// its jumps stop while it is set, and the conversation's end places no one.
    pub hold: bool,
    /// The pack was found full at an add (+0x4A9): `CCParty`'s OnItemAdded sets it where the backpack's entries have
    /// reached its limit (0x006313DA), and the party's update takes it at its next half-second step, raising
    /// INVENTORY_FULL ([`follow::party_follow`]). Cleared by the party's construction (0x0063A8AD).
    pub inventory_full: bool,
    /// #34: the party's run/walk toggle (+0x4A8, ToggleRunWalk 0x0062EC60): whether the player's
    /// move orders run. A new party runs: the CCParty constructor (0x0063A3C0) writes 1 at 0x0063A8A6. A save
    /// keeps it as field 16294 `SavegamePartyRunInDriveMode` (written at 0x006347EC-0x006347FB), read back at
    /// 0x006380FD (`cmp al,1; sete cl`) and kept at the constructor's 1 where the field is absent (DAOLib
    /// dev/PARTY.md, "The run/walk toggle ..." 4d425e0; savegame.rs and capture.rs carry it).
    pub run: bool,
    /// #34: the follow's clock and sides (follow.rs).
    pub follow: follow::FollowState,
    /// Current destinations and last movement directions for formation placement.
    pub motion: HashMap<u32, follow::Motion>,
    /// The follow's catch-up (creature +0xB0C, the movement controller's speed offset +0xDC): the metres a second a
    /// follower runs faster than its run speed, set when the follow gives it a move (`PartyFollow::SetCatchUp`
    /// 0x00760460) and cleared at the start of the next plan (`ResetCatchUp` 0x00760C60); the host adds it to the run
    /// speed (`GetSpeed` 0x00A63120).
    pub catch_up: HashMap<u32, f32>,
    /// The creatures drawn in the camera's view (`IsObjectOnScreen` 0x007C4D20), the host's to give each frame.
    pub on_screen: HashSet<u32>,
    /// The hero's names and the dog's (names.rs).
    pub names: names::PartyNames,
    /// The purses written since `CCParty::UpdateMemberGuiStats` (0x0062FD60) last looked, by the purse's owner
    /// ([`World::pack_of`](crate::world::World::pack_of)): each is the change byte (+0x5C) of an Inventory's Money
    /// attribute, which a write sets and the pass clears (0x0062FEB2).
    pub money_changed: BTreeSet<u32>,
    /// Items taken out of a member and kept to be put back (the map at +0x434, `PartyStoredItem`; saved as 16288), by
    /// item id.
    pub stored_items: BTreeMap<u32, stored_items::StoredItem>,
    /// The party's auto-level-up default (`AutoLevelDefault`, the bool at +0x84, saved as 16291; the engine reads 1 as
    /// true): what `GetAutoLevelFollowers` answers and a creature joining the pool again takes (0x0063A0C1). False in a
    /// new party (the constructor 0x0063A3C0).
    pub auto_level_default: bool,
    /// The quick bar's lock (`Party.QuickbarLocked`, a bool attribute of the party, saved as 16292), the quickbar
    /// movie's own setting (Quickbar.as writes and observes it); false in a new party (0x0063A3C0).
    pub quickbar_locked: bool,
    /// The quick bar's expansion (`Party.QuickbarExpandValue`, a float attribute, saved as 16310): the pixels the
    /// movie's handle is dragged past the 14 slots, which the movie writes back after every drag; 0.0 in a new party
    /// (0x0063A3C0).
    pub quickbar_expand: f32,
    /// The backpack's sort (`Party.BackpackSort`, the backpack location's +0x38, saved as 16299: 0 by type, 1 by name,
    /// 2 newest first), which `SetBackpackSortMessage` sets through `CCParty::SetBackpackSort` (0x00630380); 0 in a new
    /// party (the location's constructor 0x007CAAE0).
    pub backpack_sort: i32,
}

impl Default for PartyData {
    fn default() -> Self {
        Self {
            membership: Default::default(),
            selection: Default::default(),
            approval: Vec::new(),
            leader: OBJECT_INVALID,
            talk_female: None,
            item_abilities: Default::default(),
            hold: false,
            inventory_full: false,
            run: true,
            follow: Default::default(),
            motion: Default::default(),
            catch_up: Default::default(),
            on_screen: Default::default(),
            names: Default::default(),
            money_changed: Default::default(),
            stored_items: Default::default(),
            auto_level_default: false,
            quickbar_locked: false,
            quickbar_expand: 0.0,
            backpack_sort: 0,
        }
    }
}

impl PartyData {
    /// A standing leader can still have a formation direction.
    pub fn moving_destination(&self, id: u32) -> Option<crate::math::Vec3> {
        self.motion.get(&id).and_then(|m| m.destination)
    }

    /// Moves every object-id reference in party state from `old` to `new` (`World::rekey`).
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        self.membership.rekey(old, new);
        self.selection.rekey(old, new);
        if self.leader == old {
            self.leader = new;
        }
        for record in &mut self.approval {
            if record.follower == old {
                record.follower = new;
            }
        }
        if let Some(abilities) = self.item_abilities.remove(&old) {
            self.item_abilities.insert(new, abilities);
        }
        if let Some(motion) = self.motion.remove(&old) {
            self.motion.insert(new, motion);
        }
        if let Some(catch_up) = self.catch_up.remove(&old) {
            self.catch_up.insert(new, catch_up);
        }
        if self.on_screen.remove(&old) {
            self.on_screen.insert(new);
        }
        if self.money_changed.remove(&old) {
            self.money_changed.insert(new);
        }
        if let Some(stored) = self.stored_items.remove(&old) {
            self.stored_items.insert(new, stored);
        }
        for stored in self.stored_items.values_mut() {
            if stored.owner == old {
                stored.owner = new;
            }
        }
    }
}

impl crate::world::World {
    /// The party's state ([`PartyData`]): who is in it, who is selected and controlled, who leads, and what the party
    /// keeps.
    pub fn party_state(&self) -> &PartyData {
        self.ecs().resource::<PartyData>()
    }

    /// [`World::party_state`](crate::world::World::party_state), to change it.
    pub fn party_state_mut(&mut self) -> &mut PartyData {
        self.ecs_mut().resource_mut::<PartyData>().into_inner()
    }
}

#[cfg(test)]
mod resource_tests {
    use crate::world::World;

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), the party's state it kept shall
    /// be the rules' world's; when a module is unloaded for the next, the next module's shall stand in its place.
    #[test]
    fn the_party_state_comes_with_the_world_moved_in_and_the_next_module() {
        let mut made = World::default();
        made.party_state_mut().hold = true;
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert!(world.party_state().hold, "the made world's");
        world.unload_module(World::default());
        assert!(!world.party_state().hold, "the next module's");
    }
}
