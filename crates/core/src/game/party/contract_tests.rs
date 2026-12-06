//! The party's requirements (the party as the exe has it, GOG 1.05), each the description of the one test that checks
//! it, a file a mechanism under `contract_tests/`. A test changes the party as a script does (the script commands), as
//! the player does (a click's select, the keys' cycling, a group move), as the controlled creature's update does (the
//! party's tick), or as a load does, and reads what a script, the player, the interface or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table. Timings over updates are asserted with [`crate::test_support::trace`].
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. A standing leader's formation: the exe turns the walking slots by the leader's last movement direction while it
//!    is still 0.99 long or more (`WouldBeLocation` 0x007608A1, the movement controller's +0xAB0), Paragon by its
//!    facing once the host stops giving its motion. Settled by reading when +0xAB0 is cleared, or by a standing
//!    leader's slots measured in the running game after a walk.
//! 2. A member past slot 10 placed after a conversation: the exe asks a safe place within 4 m (0x0076092B), Paragon
//!    takes the leader's place; the requirement states the case without a walk grid, where both agree.
//! 3. The arrival placement of a transition (`world/transition.rs` `place_party`) takes the arrival slot's offset
//!    alone, without `SlotLocation`'s free-ground, straight-walk and safe-place steps (0x006C75BF).
//! 4. The click's repeat guard (the same point within 1000 ms) is kept once for the party in Paragon and on each
//!    creature's steering in the exe (0x00764020); they differ only when control changes between two clicks.
//! 5. A player's move drops the queued moves before it is queued (`issue_move`); the exe's `MoveToLocation` queues it
//!    at once (0x006AE063) and the hard clear of commands.gda's row drops the non-static ones. They differ for a queued
//!    static move.
//! 6. What counts as the leader moving (`leader_motion`) and the start of the placement after a conversation are the
//!    app's (the app polls the dialogue where the exe's dialog mode calls `CatchUpMembers` on leaving); their timing is
//!    no core requirement until they are core's.
//! 7. A destroyed creature from outside the party left in the selection: Paragon's Select with the modifier and
//!    Deselect count the selection without it; the exe counts its ids list +0x184 (0x00639EBB, 0x00639DE6), which its
//!    destructor edits only for an active member (`~CCCreature` 0x006BAFE0 -> `Remove` 0x006377E0). Settled by reading
//!    the destructor and `RebuildSelectionIds` 0x00634260, or by the case played in the running game.
//! 8. Whether the destructor clears `CCPlayer` +0x5C when the controlled creature is a stranger (made controlled by
//!    `SetPrimaryControlled`) that is destroyed; Paragon keeps the id (0x0069D554) and the area queries answer none.
//! 9. "Members in the party, nobody ever controlled" is reached in the exe only inside a load (`LoadFromStruct` calls
//!    `SetControllable` at 0x006BEEA1 before the joins select anyone); its requirement puts the state directly until
//!    the order of those calls inside a load is settled.
//! 10. A hero with no stats: `names::set_hero` reads the background's row 0; no requirement states it until the branch
//!     of `SetHero` 0x00630240 for a creature without stats is decompiled and compared.
//! 11. The picker (the screens' contract, not here): Submit walks the movie's list, not the mode's entries
//!     (game_modes/screens.rs, gui/panels/party.rs); its leader test uses the hero where the exe compares with the
//!     leader attribute (0x0076C2CD); PARTYPICKER_INIT (104) runs at once where the screens' doc says queued
//!     (0x0076C827).
//! 12. The picker stage's frame rules (`crust_step`, `event_passed`) are asked as pure rules a frame; a requirement
//!     over the stage's frames needs the stage's state in core (it is the app's ui/picker_stage.rs).

use crate::ai::ai_level::{AI_CONTROLLED, AI_MEMBER, ai_level};
use crate::game::combat::tests::call;
use crate::game::party::approval::{ApprovalRecord, approval_records};
use crate::game::party::follow::party_follow;
use crate::game::party::follower_info::{FollowerInfo, FollowerState, record};
use crate::game::party::membership::{
    ACTIVE, AVAILABLE, LOCKED_ACTIVE, SUSPENDED, UNAVAILABLE, add_non_party_follower, empty_for_load, leader, members,
    pool, set_follower_state, write_to_save,
};
use crate::game::party::selection::{
    controlled, deselect, on_death, restore_selected, select, select_next, selection, set_selection, set_selection_list,
};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    ADJUST_FOLLOWER_APPROVAL, GET_FOLLOWER_APPROVAL, GET_FOLLOWER_STATE, GET_GROUP_ID, GET_MAIN_CONTROLLED,
    GET_PARTY_LEADER, IS_CONTROLLED, IS_FOLLOWER, REMOVE_NON_PARTY_FOLLOWER, SET_FOLLOW_PARTY_LEADER,
    SET_FOLLOWER_APPROVAL_ENABLED, SET_FOLLOWER_LOCKED, SET_FOLLOWER_STATE, SET_FOLLOWER_SUB_STATE, SET_PARTY_LEADER,
    SET_PRIMARY_CONTROLLED,
};
use crate::scripting::delivery::functions;
use crate::scripting::machine::{Host, Machine};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A new game's world: the hero alone in the party, controlled, in an area.
pub(super) fn hero_alone() -> (World, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
    w.put_in_area(hero, area);
    (w, hero)
}

/// A creature in the hero's area, in no party yet.
pub(super) fn stranger(w: &mut World, tag: &str) -> u32 {
    let area = w.place(w.hero()).unwrap().area;
    w.add(ObjectType::Creature, tag, "", area, Vec3::ZERO)
}

/// A creature made a follower in the state given, as a script makes it.
pub(super) fn follower(w: &mut World, tag: &str, state: i32) -> u32 {
    let c = stranger(w, tag);
    let hero = w.hero();
    call(w, hero, SET_FOLLOWER_STATE, &[O(c), I(state)]);
    c
}

/// What a script asks of one creature: one int answer.
pub(super) fn ask(w: &mut World, command: u16, o: u32) -> i32 {
    let hero = w.hero();
    match call(w, hero, command, &[O(o)])[..] {
        [I(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

/// What a script asks with no argument: one object answer.
pub(super) fn ask_object(w: &mut World, command: u16) -> u32 {
    let hero = w.hero();
    match call(w, hero, command, &[])[..] {
        [O(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

pub(super) fn set_state(w: &mut World, o: u32, state: i32) {
    let hero = w.hero();
    call(w, hero, SET_FOLLOWER_STATE, &[O(o), I(state)]);
}

pub(super) fn rank(w: &mut World, o: u32, r: i32) {
    w.creature_data_mut(o).profile.char_type = r;
}

/// A script command run on a machine holding `stack` (its last cell on top) with `args` arguments, as the exe's handler
/// is entered: what it answered and what the stack holds after.
pub(super) fn run_on(w: &mut World, command: u16, stack: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
    let mut m = Machine::default();
    for v in stack {
        m.push(v.clone());
    }
    let r = Host::call(&mut functions(w), &mut m, command, args);
    (r, m.stack().to_vec())
}

/// The selection and the controlled creature.
pub(super) fn control(w: &World) -> (Vec<u32>, u32) {
    (selection(w), controlled(w.party_state()))
}

/// The ON_SELECT events given since the queue was emptied.
pub(super) fn on_selects(w: &World) -> Vec<(u32, u32, u32)> {
    w.given_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == crate::game::party::selection::ON_SELECT)
        .map(|(to, q)| (to, q.event.creator, q.event.target))
        .collect()
}

mod approval;
mod follow;
mod inventory;
mod membership;
mod picker;
mod records;
mod selection;
