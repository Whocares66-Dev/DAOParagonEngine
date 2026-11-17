//! The party's contract, asked at its boundary: the twelve properties of the area's page (the party as the exe has it,
//! GOG 1.05), in the page's order. A test changes the party as a script does (the script commands), as the player does
//! (a click's select, the keys' cycling, a group move), as the controlled creature's update does (the party's tick), or
//! as a load does, and reads what a script, the player or a save is given. Every property here is exact: membership,
//! order, the selection and the events are counts and ids.

use crate::ai::ai_level::{AI_CONTROLLED, AI_MEMBER, ai_level};
use crate::game::combat::tests::call;
use crate::game::commands::{JUMP_TO_LOCATION, MOVE_TO_LOCATION};
use crate::game::party::approval::{ApprovalRecord, approval_records};
use crate::game::party::follow::{group_move, party_follow};
use crate::game::party::follower_info::{FollowerInfo, FollowerState, record};
use crate::game::party::membership::{
    ACTIVE, AVAILABLE, LOCKED_ACTIVE, SUSPENDED, UNAVAILABLE, add_non_party_follower, empty_for_load, leader, members,
    pool, set_follower_state, write_to_save,
};
use crate::game::party::selection::{
    controlled, deselect, on_death, restore_selected, select, select_next, selection, set_selection, set_selection_list,
};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADJUST_FOLLOWER_APPROVAL, GET_FOLLOWER_APPROVAL, GET_FOLLOWER_STATE, GET_GROUP_ID, GET_MAIN_CONTROLLED,
    GET_PARTY_LEADER, IS_CONTROLLED, IS_FOLLOWER, REMOVE_NON_PARTY_FOLLOWER, SET_FOLLOW_PARTY_LEADER,
    SET_FOLLOWER_APPROVAL_ENABLED, SET_FOLLOWER_LOCKED, SET_FOLLOWER_STATE, SET_FOLLOWER_SUB_STATE, SET_PARTY_LEADER,
    SET_PRIMARY_CONTROLLED,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::world::World;
use crate::world::creature::char_type::CHAR_TYPE;
use crate::world::state::object::ObjectType;

/// A new game's world: the hero alone in the party, controlled, in an area.
fn hero_alone() -> (World, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
    w.get_mut(hero).unwrap().area = area;
    (w, hero)
}

/// A creature in the hero's area, in no party yet.
fn stranger(w: &mut World, tag: &str) -> u32 {
    let area = w.get(w.hero()).unwrap().area;
    w.add(ObjectType::Creature, tag, "", area, Vec3::ZERO)
}

/// A creature made a follower in the state given, as a script makes it.
fn follower(w: &mut World, tag: &str, state: i32) -> u32 {
    let c = stranger(w, tag);
    let hero = w.hero();
    call(w, hero, SET_FOLLOWER_STATE, &[O(c), I(state)]);
    c
}

/// What a script asks of one creature: one int answer.
fn ask(w: &mut World, command: u16, o: u32) -> i32 {
    let hero = w.hero();
    match call(w, hero, command, &[O(o)])[..] {
        [I(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

/// What a script asks with no argument: one object answer.
fn ask_object(w: &mut World, command: u16) -> u32 {
    let hero = w.hero();
    match call(w, hero, command, &[])[..] {
        [O(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

fn set_state(w: &mut World, o: u32, state: i32) {
    let hero = w.hero();
    call(w, hero, SET_FOLLOWER_STATE, &[O(o), I(state)]);
}

fn rank(w: &mut World, o: u32, r: i32) {
    w.get_mut(o).unwrap().state.insert(CHAR_TYPE, r);
}

/// The ON_SELECT events given since the queue was emptied.
fn on_selects(w: &World) -> Vec<(u32, u32, u32)> {
    w.given_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == crate::game::party::selection::ON_SELECT)
        .map(|(to, q)| (to, q.event.creator, q.event.target))
        .collect()
}

// 1. SetFollowerState: what each number does.

/// 0x0063B9A0, 0x0063A020, 0x00637560: 1 or 7 puts a creature in the pool with a new record {state, 0, unlocked, follows},
/// new tactics and the party's inventory, and in the active party; scripts read the state and the membership.
#[test]
fn joining_puts_a_creature_in_the_pool_and_the_active_party() {
    for (number, state) in [
        (ACTIVE, FollowerState::Active),
        (LOCKED_ACTIVE, FollowerState::LockedActive),
    ] {
        let (mut w, _) = hero_alone();
        let c = stranger(&mut w, "c");
        w.get_mut(c).unwrap().creature.num_tactics = 9;
        set_state(&mut w, c, number);
        assert!(pool(&w).contains(&c) && members(&w).contains(&c), "{number}");
        assert_eq!(record(&w, c).copied(), Some(FollowerInfo::new(state)));
        assert_eq!(w.pack_of(c), w.party(), "the party's inventory is its");
        assert_eq!(
            w.get(c).unwrap().creature.num_tactics,
            crate::game::combat::tactics::TACTICS_AT_FIRST
        );
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, c), number);
        assert_eq!(ask(&mut w, IS_FOLLOWER, c), 1);
    }
}

/// 0x0063A020: a pool member given another state only has its record's state rewritten; its sub-state, lock and follow
/// byte stay.
#[test]
fn a_change_of_state_keeps_the_rest_of_the_record() {
    let (mut w, hero) = hero_alone();
    let c = follower(&mut w, "c", AVAILABLE);
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(c), I(4)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(c), I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(c), I(0)]);
    for (number, state) in [
        (ACTIVE, FollowerState::Active),
        (UNAVAILABLE, FollowerState::Unavailable),
    ] {
        set_state(&mut w, c, number);
        let expected = FollowerInfo {
            state,
            sub_state: 4,
            locked: true,
            follows_leader: false,
        };
        assert_eq!(record(&w, c).copied(), Some(expected), "{number}");
    }
}

/// 0x006377E0 then 0x0063A020: 2, 3 and 5 take a creature out of the active party and keep it in the pool with the state.
#[test]
fn benching_keeps_a_creature_in_the_pool_out_of_the_active_party() {
    for number in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
        let (mut w, _) = hero_alone();
        let c = follower(&mut w, "c", ACTIVE);
        set_state(&mut w, c, number);
        assert!(!members(&w).contains(&c), "{number}");
        assert!(pool(&w).contains(&c));
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, c), number);
        assert_eq!(ask(&mut w, IS_FOLLOWER, c), 0);
    }
}

/// 0x006377E0 then 0x0063B8B0: 0 takes a creature out of both lists; its record and tactics go and it has its own
/// inventory again.
#[test]
fn leaving_takes_a_creature_out_of_the_pool_and_the_active_party() {
    let (mut w, _) = hero_alone();
    let c = follower(&mut w, "c", ACTIVE);
    w.get_mut(c).unwrap().creature.num_tactics = 9;
    set_state(&mut w, c, 0);
    assert!(!members(&w).contains(&c) && !pool(&w).contains(&c));
    assert_eq!(record(&w, c), None);
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, c), 0);
    assert_eq!(w.pack_of(c), c);
    assert_eq!(
        w.get(c).unwrap().creature.num_tactics,
        crate::game::combat::tactics::TACTICS_AT_FIRST
    );
}

/// 0x0063B9A0's switch passes over 4, 6 and anything above 7 (and below 0): nothing changes, for a stranger or a member.
#[test]
fn other_numbers_change_nothing() {
    for number in [4, 6, 8, -1] {
        let (mut w, _) = hero_alone();
        let c = follower(&mut w, "c", AVAILABLE);
        let s = stranger(&mut w, "s");
        let (lists, records) = (
            (members(&w), pool(&w)),
            (record(&w, c).copied(), record(&w, s).copied()),
        );
        set_state(&mut w, c, number);
        set_state(&mut w, s, number);
        assert_eq!((members(&w), pool(&w)), lists, "{number}");
        assert_eq!((record(&w, c).copied(), record(&w, s).copied()), records, "{number}");
    }
}

// 2. Where the lists and the records disagree.

/// 0x006377E0 answering false: the sole active member is taken out by no state, and its state is unchanged.
#[test]
fn the_sole_active_member_cannot_be_taken_out() {
    for number in [0, AVAILABLE, UNAVAILABLE, SUSPENDED] {
        let (mut w, hero) = hero_alone();
        set_state(&mut w, hero, number);
        assert_eq!(members(&w), [hero], "{number}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, hero), ACTIVE);
    }
}

/// 0x0063B8B0 refuses a creature of rank 1: the hero told to leave with others active leaves the active party and keeps
/// its place in the pool with its record as it was, so GetFollowerState answers ACTIVE where IsFollower answers FALSE.
#[test]
fn the_hero_told_to_leave_keeps_its_record_out_of_the_active_party() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    set_state(&mut w, hero, 0);
    assert_eq!(members(&w), [a]);
    assert!(pool(&w).contains(&hero));
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, hero), ACTIVE);
    assert_eq!(ask(&mut w, IS_FOLLOWER, hero), 0);
}

/// 0x0063B8B0 refuses the pool's last member: told to leave, it stays in the pool as it was.
#[test]
fn the_last_of_the_pool_stays_in_it() {
    let (mut w, _) = hero_alone();
    w.create_party();
    let c = follower(&mut w, "c", AVAILABLE);
    assert_eq!(pool(&w), [c]);
    set_state(&mut w, c, 0);
    assert_eq!(pool(&w), [c]);
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, c), AVAILABLE);
}

/// 0x006375AB: a non-party follower given ACTIVE joins the pool but not the active party, before and after it leaves the
/// non-party list (0x00631830 reads the list, not the state).
#[test]
fn a_non_party_follower_given_active_is_in_the_pool_alone() {
    let (mut w, hero) = hero_alone();
    let c = stranger(&mut w, "c");
    assert!(add_non_party_follower(&mut w, c));
    set_state(&mut w, c, ACTIVE);
    assert!(pool(&w).contains(&c) && !members(&w).contains(&c));
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, c), ACTIVE);
    assert_eq!(ask(&mut w, IS_FOLLOWER, c), 0);
    call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(c)]);
    assert_eq!(ask(&mut w, IS_FOLLOWER, c), 0);
    assert!(!members(&w).contains(&c));
}

// 3. The active party's order, its first member, its group.

/// 0x00637560: a creature of rank 1 or the leader goes first, rank 0 last, any other rank before the first member of a
/// higher rank; GetPartyList answers that order.
#[test]
fn members_join_in_the_order_of_their_rank() {
    let (mut w, hero) = hero_alone();
    let three = stranger(&mut w, "three");
    let zero = stranger(&mut w, "zero");
    let two = stranger(&mut w, "two");
    let other_one = stranger(&mut w, "one");
    let named = stranger(&mut w, "named");
    for (c, r) in [(three, 3), (zero, 0), (two, 2), (other_one, 1), (named, 0)] {
        rank(&mut w, c, r);
    }
    set_state(&mut w, three, ACTIVE);
    set_state(&mut w, zero, ACTIVE);
    assert_eq!(members(&w), [hero, three, zero]);
    set_state(&mut w, two, ACTIVE);
    assert_eq!(
        members(&w),
        [hero, two, three, zero],
        "before the first of a higher rank"
    );
    set_state(&mut w, other_one, ACTIVE);
    assert_eq!(members(&w), [other_one, hero, two, three, zero], "rank 1 first");
    call(&mut w, hero, SET_PARTY_LEADER, &[O(named)]);
    set_state(&mut w, named, ACTIVE);
    assert_eq!(members(&w)[0], named, "the leader first, whatever its rank");
}

/// 0x0063769E: the first to join an empty active party is the leader and the whole selection, so controlled.
#[test]
fn the_first_to_join_an_empty_party_leads_and_is_selected() {
    let (mut w, _) = hero_alone();
    w.create_party();
    let c = follower(&mut w, "c", ACTIVE);
    assert_eq!(leader(&w), c);
    assert_eq!(selection(&w), [c]);
    assert_eq!(controlled(&w), c);
}

/// 0x00637560 puts a joining member in group 0 and makes it active; 0x006377E0 leaves the group as it is.
#[test]
fn joining_takes_the_party_group_and_leaving_keeps_it() {
    let (mut w, _) = hero_alone();
    let c = stranger(&mut w, "c");
    w.get_mut(c).unwrap().state.insert("group", 3);
    w.set_active(c, false);
    set_state(&mut w, c, ACTIVE);
    assert_eq!(ask(&mut w, GET_GROUP_ID, c), 0);
    assert!(w.get(c).unwrap().is_active());
    set_state(&mut w, c, AVAILABLE);
    assert_eq!(ask(&mut w, GET_GROUP_ID, c), 0);
}

// 4. Control is the selection's first.

/// 0x00637220, 0x006316D0: after any change of the selection the controlled creature is its first, and IsControlled
/// answers TRUE for every selected creature.
#[test]
fn the_controlled_creature_is_the_first_selected() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    let b = follower(&mut w, "b", ACTIVE);
    assert!(set_selection_list(&mut w, &[a, b], true));
    assert_eq!(ask_object(&mut w, GET_MAIN_CONTROLLED), a);
    assert_eq!([a, b, hero].map(|o| ask(&mut w, IS_CONTROLLED, o)), [1, 1, 0]);
    set_selection(&mut w, b, false);
    assert_eq!(ask_object(&mut w, GET_MAIN_CONTROLLED), b);
}

/// 0x006368F0, 0x0069D540: a switch of control clears no command of either creature and gives both a new AI level.
#[test]
fn a_switch_of_control_keeps_both_commands_and_gives_both_ai_levels() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    for o in [hero, a] {
        w.get_mut(o)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData::default());
    }
    set_selection(&mut w, a, false);
    assert_eq!([hero, a].map(|o| w.get(o).unwrap().commands.len()), [1, 1]);
    assert_eq!((ai_level(&w, a), ai_level(&w, hero)), (AI_CONTROLLED, AI_MEMBER));
}

/// 0x0069D554: when the selection empties the controlled id stays the last controlled creature's.
#[test]
fn an_emptied_selection_keeps_the_last_controlled_creature() {
    let (mut w, hero) = hero_alone();
    set_selection(&mut w, OBJECT_INVALID, false);
    assert!(selection(&w).is_empty());
    assert_eq!(ask_object(&mut w, GET_MAIN_CONTROLLED), hero);
}

// 5. ON_SELECT.

/// 0x00639E50: a click's select of a controllable living creature that changes the selection runs ON_SELECT (89) on it at
/// once, it the creator and the target; cycling, SetPrimaryControlled, Shift's add, the box and the engine's own
/// replacements raise none.
#[test]
fn only_a_clicks_select_raises_on_select() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    let b = follower(&mut w, "b", ACTIVE);
    w.truncate_queue(0);
    w.take_raised_now();
    select(&mut Functions::new(&mut w), a, false);
    assert_eq!(on_selects(&w), [(a, a, a)]);
    w.take_raised_now();
    select(&mut Functions::new(&mut w), a, false);
    select_next(&mut w, 1);
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(hero)]);
    select(&mut Functions::new(&mut w), b, true);
    set_selection_list(&mut w, &[a], true);
    set_state(&mut w, a, AVAILABLE);
    assert!(on_selects(&w).is_empty());
}

// 6. A selected member dying, made uncontrollable, leaving.

/// 0x00639DB0: a selected member that dies with others selected is taken out, and control passes to the next selected.
#[test]
fn a_selected_member_dying_among_others_leaves_the_selection() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    set_selection_list(&mut w, &[hero, a], true);
    w.set_dead_for_test(hero, true);
    on_death(&mut w, hero);
    assert_eq!(selection(&w), [a]);
    assert_eq!(controlled(&w), a);
}

/// 0x00639DB0 -> 0x00636CD0: alone selected, control passes to the next controllable living member after it on the bar,
/// wrapping; a summoned creature has no slot on the bar and is passed over; with nobody to take it, it stays.
#[test]
fn a_sole_selected_member_dying_gives_control_along_the_bar() {
    let (mut w, hero) = hero_alone();
    let summoned = follower(&mut w, "summoned", ACTIVE);
    w.get_mut(summoned)
        .unwrap()
        .state
        .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
    let a = follower(&mut w, "a", ACTIVE);
    let b = follower(&mut w, "b", ACTIVE);
    w.get_mut(b).unwrap().state.insert("controllable", 0);
    set_selection(&mut w, a, false);
    w.set_dead_for_test(a, true);
    on_death(&mut w, a);
    assert_eq!(
        controlled(&w),
        hero,
        "past the uncontrollable, wrapping, the summoned passed over"
    );
    w.set_dead_for_test(hero, true);
    on_death(&mut w, hero);
    assert_eq!(selection(&w), [hero], "nobody to take it");
    deselect(&mut w, hero);
    assert_eq!(controlled(&w), hero);
}

/// 0x006377E0: the controlled creature leaving the active party gives the selection to the first member left, living or
/// not.
#[test]
fn the_controlled_creature_leaving_gives_control_to_the_first_member() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    set_selection(&mut w, a, false);
    w.set_dead_for_test(hero, true);
    set_state(&mut w, a, AVAILABLE);
    assert_eq!(selection(&w), [hero]);
    assert_eq!(controlled(&w), hero);
}

// 7. The leader.

/// 0x00636180: SetPartyLeader makes the creature the leader and moves it to the head of the active party; the selection
/// does not change, and a switch of control does not change the leader (0x006368F0).
#[test]
fn set_party_leader_moves_the_leader_first_and_leaves_control() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    let b = follower(&mut w, "b", ACTIVE);
    call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
    assert_eq!(ask_object(&mut w, GET_PARTY_LEADER), b);
    assert_eq!(members(&w), [b, hero, a]);
    assert_eq!(controlled(&w), hero);
    set_selection(&mut w, a, false);
    assert_eq!(ask_object(&mut w, GET_PARTY_LEADER), b);
}

// 8. Approval.

/// 0x00635960, 0x006311A0, 0x006341C0: with approval enabled for an id, adjusting moves it by the amount held within
/// -100..100, and asking answers it; disabling deletes the record and its value; with no record nothing changes and the
/// answer is 0.
#[test]
fn approval_is_kept_within_its_range_while_enabled() {
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(30), I(0)]);
    assert_eq!(ask(&mut w, GET_FOLLOWER_APPROVAL, f), 0, "no record, no change");
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    for (amount, after) in [(70, 70), (45, 100), (-250, -100), (30, -70)] {
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(amount), I(0)]);
        assert_eq!(ask(&mut w, GET_FOLLOWER_APPROVAL, f), after, "{amount}");
    }
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
    assert_eq!(ask(&mut w, GET_FOLLOWER_APPROVAL, f), 0);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    assert_eq!(ask(&mut w, GET_FOLLOWER_APPROVAL, f), 0, "a new record");
}

/// 0x006610D0: the notice goes out, when asked for and the amount is not 0, for any pool member, record or not, and for
/// nobody outside the pool.
#[test]
fn the_approval_notice_goes_out_for_a_pool_member() {
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    let s = stranger(&mut w, "s");
    for o in [f, s] {
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(1)]);
    }
    let g = follower(&mut w, "g", AVAILABLE);
    for (o, amount, notify) in [(f, 5, 1), (f, 0, 1), (f, 6, 0), (s, 7, 1), (g, 8, 1)] {
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(o), I(amount), I(notify)]);
    }
    assert_eq!(
        crate::gui::interface_queues::take_approval_notices(&mut w),
        [(f, 5), (g, 8)]
    );
}

/// 0x00635960: the records are keyed by the raw id, a creature's or not, and kept in the order they were made.
#[test]
fn approval_records_are_kept_by_id_in_the_order_made() {
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    /// Fixture: an id no object has, as a save's record for a follower not loaded yet.
    const NOT_LOADED: u32 = 0x7FFF_0001;
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    crate::game::party::approval::for_script_set_follower_approval_enabled(&mut w, NOT_LOADED, true);
    crate::game::party::approval::modify_follower_approval(&mut w, NOT_LOADED, -20);
    let record = |follower, approval| ApprovalRecord {
        follower,
        approval,
        description: None,
    };
    assert_eq!(approval_records(&w), [record(f, 0), record(NOT_LOADED, -20)]);
}

// 9. The party's tick.

/// Scripts that have none: each event asked of one is logged as "no script {name} for event {kind} of {object}".
struct NoScripts;

impl crate::scripting::events::Scripts for NoScripts {
    fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        None
    }
}

/// 0x00630F60: each time 0.5 s of the controlled creature's updates has gathered, a backpack that filled since raises
/// INVENTORY_FULL (85) on the module at once, once; before then nothing.
#[test]
fn a_full_backpack_is_told_at_the_half_second() {
    let (mut w, _) = hero_alone();
    let module = w.module();
    w.get_mut(module).unwrap().script = "mod_core".into();
    w.party_state.inventory_full = true;
    let tick = |w: &mut World, seconds| {
        let mut scripts = NoScripts;
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        party_follow(&mut f, seconds, None);
        std::mem::take(&mut f.log)
    };
    assert!(tick(&mut w, 0.3).is_empty());
    assert_eq!(
        tick(&mut w, 0.3),
        [format!("no script mod_core for event 85 of {module}")]
    );
    assert!(!w.party_state.inventory_full);
    assert!(tick(&mut w, 0.6).is_empty(), "once");
}

// 10, 11. Following and holding.

/// A world whose hero leads one follower `distance` behind it, perceived.
fn leading(distance: f32) -> (World, u32) {
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", ACTIVE);
    w.get_mut(f).unwrap().position = Vec3::new(0.0, -distance, 0.0);
    w.get_mut(hero).unwrap().creature.perceived.push(f);
    (w, f)
}

/// The follow's half-second plan, with the install's add behaviours.
fn plan(w: &mut World) {
    let mut f = Functions::new(w);
    f.data = Some(&crate::game::commands::queue::CommandsGda);
    party_follow(&mut f, 0.6, None);
}

/// The kind of what a creature is doing or is to do first, and whether the player gave it.
fn doing(w: &World, o: u32) -> Option<(i32, bool)> {
    let c = w.get(o)?;
    let d = c.current.as_ref().or(c.commands.front())?;
    Some((d.kind, d.player_issued))
}

/// 0x00760DC0, 0x00760980: a follower far behind its leader is given a running MoveToLocation of its own within the
/// half second, not the player's; one the leader no longer perceives is given a jump instead.
#[test]
fn a_follower_far_behind_is_moved_to_its_spot() {
    let (mut w, f) = leading(20.0);
    plan(&mut w);
    assert_eq!(doing(&w, f), Some((MOVE_TO_LOCATION, false)));
    let (mut w, f) = leading(20.0);
    let hero = w.hero();
    w.get_mut(hero).unwrap().creature.perceived.clear();
    plan(&mut w);
    assert_eq!(doing(&w, f).map(|d| d.0), Some(JUMP_TO_LOCATION));
}

/// 0x00760F8A, 0x006389F0: holding, no follower is moved or jumped; a click's group move still moves every selected
/// member.
#[test]
fn holding_stops_the_follow_but_not_a_group_move() {
    for perceived in [true, false] {
        let (mut w, f) = leading(20.0);
        let hero = w.hero();
        if !perceived {
            w.get_mut(hero).unwrap().creature.perceived.clear();
        }
        w.party_state.hold = true;
        plan(&mut w);
        assert_eq!(doing(&w, f), None, "perceived {perceived}");
    }
    let (mut w, f) = leading(20.0);
    w.party_state.hold = true;
    crate::game::party::selection::select_all(&mut w);
    let mut fs = Functions::new(&mut w);
    fs.data = Some(&crate::game::commands::queue::CommandsGda);
    group_move(&mut fs, Vec3::new(10.0, 10.0, 0.0), true, None);
    assert_eq!(doing(&w, f).map(|d| d.0), Some(MOVE_TO_LOCATION));
}

// 12. The save and the load.

/// 0x006343A0: a save holds the pool, the active members first in their order, but the hero, the leader and the
/// controlled id; not the selection as a list.
#[test]
fn a_save_writes_the_pool_the_leader_and_the_controlled_creature() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", AVAILABLE);
    let b = follower(&mut w, "b", ACTIVE);
    let c = follower(&mut w, "c", ACTIVE);
    call(&mut w, hero, SET_PARTY_LEADER, &[O(c)]);
    set_selection_list(&mut w, &[b, hero], true);
    let saved = write_to_save(&w);
    assert_eq!(saved.pool, [c, b, a]);
    assert_eq!((saved.leader, saved.selected), (c, b));
}

/// 0x00637D50, 0x006BE980, 0x00638560: a load joins the creatures by their saved states in the file's order, so the
/// active order is the join rule's, then sets the leader, and once the party is placed the selection is the saved
/// controlled creature alone.
#[test]
fn a_load_rebuilds_the_party_from_the_saved_states() {
    let (mut w, hero) = hero_alone();
    let a = stranger(&mut w, "a");
    let b = stranger(&mut w, "b");
    let c = stranger(&mut w, "c");
    rank(&mut w, a, 3);
    rank(&mut w, c, 2);
    empty_for_load(&mut w);
    for (o, state) in [(hero, ACTIVE), (a, ACTIVE), (b, UNAVAILABLE), (c, ACTIVE)] {
        set_follower_state(&mut w, o, state);
    }
    restore_selected(&mut w, a, c);
    assert_eq!(members(&w), [c, hero, a], "the leader first, then by rank");
    assert_eq!(pool(&w), [hero, a, b, c]);
    assert_eq!(leader(&w), c);
    assert_eq!(selection(&w), [a]);
}
