//! The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
//! party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
//! 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).

mod common;

use common::{call, creature, world};
use paragon_core::Value::{Int as I, Object as O};
use paragon_core::script_commands::{
    ADD_NON_PARTY_FOLLOWER, REMOVE_FROM_PARTY, REMOVE_NON_PARTY_FOLLOWER, SET_CONTROLLABLE, SET_LOCAL_INT,
    SET_PARTY_LEADER,
};
use paragon_core::{
    CommandData, DEATHBLOW, EffectData, FLAG_DISABLE_INPUT, FLAG_PLAYER, FLAG_REGOAL, Functions, MOVE_DELAY,
    MOVE_TO_LOCATION, Motion, follow_update, get_follower_would_be_location, group_move, party_bar,
    restore_follower_state, select_all, selection, should_move, slot_of,
};

/// script.ldf's `EFFECT_FLAG_DISABLE_MOVEMENT`.
const DISABLE_MOVEMENT: i32 = 1;

/// Gives `o` an effect with these flags (`GetEffectsFlags` 0x00A64740 ORs them in).
fn disable(w: &mut paragon_core::World, o: u32, flags: i32) {
    w.get_mut(o).unwrap().effects.push(EffectData {
        flags,
        ..EffectData::default()
    });
}

/// The start delay a creature's first queued command keeps, if any (`MoveToLocation`'s int 0).
fn ordered_delay(w: &paragon_core::World, o: u32) -> Option<i32> {
    w.get(o).unwrap().commands.front().map(|c| c.ints[MOVE_DELAY])
}

/// `CCParty::MoveGroupTo` 0x00638A48 (`GetSelectionFiltered(0x81)`): a selected creature whose effects disable its movement
/// or its input is no mover: it gets no order and does not count toward the others' min(slot + 1, count) x 300 ms; the
/// controlled creature is ordered whenever any mover is left, its own effects aside (0x00638A86).
#[test]
fn move_group_to_0x006389f0_leaves_out_the_selected_whose_effects_disable_moving() {
    let (mut w, members) = party_of(3, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    select_all(&mut w);
    disable(&mut w, members[0], DISABLE_MOVEMENT);
    disable(&mut w, members[1], FLAG_DISABLE_INPUT);
    disable(&mut w, hero, FLAG_DISABLE_INPUT);
    group_move(&mut Functions::new(&mut w), [0.0, 10.0, 0.0], true, None);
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
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    select_all(&mut w);
    disable(&mut w, hero, DISABLE_MOVEMENT);
    disable(&mut w, members[0], FLAG_DISABLE_INPUT);
    group_move(&mut Functions::new(&mut w), [0.0, 10.0, 0.0], true, None);
    assert_eq!((ordered_delay(&w, hero), ordered_delay(&w, members[0])), (None, None));
}

/// `PartyFollow::Update` 0x00760F32-0x00760F3F: a follower is asked of by its kind and its appearance record, which every
/// creature has; whether it is active is not asked, so an inactive member far behind is still sent to its slot.
#[test]
fn party_follow_update_0x00760dc0_orders_an_inactive_member_too() {
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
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
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
    let (hero, m) = (w.hero(), members[0]);
    let area = w.get(hero).unwrap().area;
    let foe = creature(&mut w, area, 0, [0.0, 30.0, 0.0]);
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
    let member = creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    let stranger = creature(&mut w, area, 0, [5.0, 5.0, 0.0]);
    let leader_at = w.get(hero).unwrap().position;
    assert_eq!(slot_of(&w, stranger, hero), None);
    assert_eq!(
        get_follower_would_be_location(&w, stranger, hero, None),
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
    let member = creature(&mut w, area, 0, [10.0, 0.0, 0.0]);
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
    w.get_mut(hero).unwrap().orientation = [0.0, 3.0, 4.0];
    restore_follower_state(&mut w, hero, 1);
    let member = creature(&mut w, area, 0, [40.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    follow_update(&mut Functions::new(&mut w), None);
    let v = w.get(member).unwrap().orientation;
    assert!(
        (v[0]).abs() < 1e-6 && (v[1] - 0.6).abs() < 1e-6 && (v[2] - 0.8).abs() < 1e-6,
        "{v:?}"
    );
}

/// A hero, active and in the party, at the origin facing +y, and `n` active members at `at`, each perceived by it.
fn party_of(n: usize, at: [f32; 3]) -> (paragon_core::World, Vec<u32>) {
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
    let (mut w, members) = party_of(1, [0.0, -3.0, 0.0]);
    let hero = w.hero();
    assert!(
        !should_move(&Functions::new(&mut w), members[0], hero, 0),
        "3 m behind a standing leader: within its room"
    );
    w.party_state.motion.insert(
        hero,
        Motion {
            destination: [0.0, 10.0, 0.0],
            direction: [0.0, 1.0],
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
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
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

/// `PartyFollow::ShouldMove` 0x00760AFC: the leader's Deathblow holds the party while it is the head of the leader's
/// command list (`GetCurrentCommandType` 0x0073C600: under way, or the next queued with none begun); one queued behind
/// the command under way does not.
#[test]
fn party_follow_should_move_0x00760980_holds_for_the_leaders_head_deathblow() {
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    let deathblow = CommandData {
        kind: DEATHBLOW,
        ..CommandData::default()
    };
    w.get_mut(hero).unwrap().commands.push_back(deathblow.clone());
    assert!(
        !should_move(&Functions::new(&mut w), members[0], hero, 0),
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
    let (mut w, members) = party_of(2, [0.0, 8.0, 0.0]);
    w.get_mut(members[1]).unwrap().position = [0.0, -5.0, 0.0];
    select_all(&mut w);
    assert_eq!(selection(&w).last(), Some(&members[1]));
    group_move(&mut Functions::new(&mut w), [0.0, 10.0, 0.0], true, None);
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
    let (mut w, _) = party_of(1, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    w.get_mut(hero).unwrap().position = [3.0, 0.0, 0.0];
    w.party_state.follow.since_flip = 1.0;
    group_move(&mut Functions::new(&mut w), [3.0, 0.0, 0.0], true, None);
    assert!(!w.party_state.follow.swapped, "its own spot");
    group_move(&mut Functions::new(&mut w), [3.0, -5.0, 0.0], true, None);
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
    let member = creature(&mut w, area, 0, [10.0, 0.0, 0.0]);
    restore_follower_state(&mut w, member, 1);
    w.get_mut(hero).unwrap().creature.perceived.push(member);
    w.get_mut(member).unwrap().current = Some(CommandData {
        id: 7,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    });
    follow_update(&mut Functions::new(&mut w), None);
    let spot = |w: &paragon_core::World| w.get(member).unwrap().current.as_ref().and_then(|c| c.location);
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

/// `CCCreature::PlaceInPartyFormation` 0x006AA440, as `SetPosition` (0x006555F9) and `JumpToLocation` (0x007A426A) ask it: a
/// party member put onto the controlled creature's own spot takes its slot of the arrival formation about it; a spot
/// farther off, or the controlled creature itself, is left where it is asked.
#[test]
fn place_in_party_formation_0x006aa440_puts_a_member_sent_onto_the_leader_in_its_slot() {
    let (w, members) = party_of(1, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    let leader_at = w.get(hero).unwrap().position;
    let slot = paragon_core::place_in_party_formation(&w, members[0], leader_at);
    assert_ne!(slot, leader_at, "the member does not stand on the leader");
    let far = [leader_at[0] + 5.0, leader_at[1], leader_at[2]];
    assert_eq!(paragon_core::place_in_party_formation(&w, members[0], far), far);
    assert_eq!(paragon_core::place_in_party_formation(&w, hero, leader_at), leader_at);
}

/// `AddNonPartyFollower` (0x006342E0, script command 351): a creature in neither the follower list nor the pool joins the list
/// (TRUE); the creature's UpdateAILevel runs at once (0x00634347) and it is made active if IsActive is false (0x0063436E,
/// 0x00634360). A creature already in the list gives FALSE (0x00634314).
#[test]
fn add_non_party_follower_0x006342e0_activates_the_creature_and_refuses_a_second_add() {
    let (mut w, area) = world();
    let hero = w.hero();
    let dog = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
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
    let (mut w, members) = party_of(1, [1.0, 0.0, 0.0]);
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
    let dog = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    assert!(w.get(dog).unwrap().is_active());
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
    assert_eq!(
        w.party_state.non_party,
        [dog],
        "class 0 (0x00634352) is the list's membership"
    );
}

/// `SetPartyLeader` (0x00636180, script command 625): the talk table's gender is set from the new leader, female when its gender
/// byte is 2 (0x006361D5, `CTlkTable::SetGender`).
#[test]
fn set_party_leader_0x00636180_sets_the_talk_tables_gender_from_the_leader() {
    let (mut w, area) = world();
    let hero = w.hero();
    let woman = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    w.get_mut(woman).unwrap().state.insert("gender", 2);
    let man = creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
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
    let (mut w, members) = party_of(2, [0.0, -2.0, 0.0]);
    let hero = w.hero();
    select_all(&mut w);
    assert_eq!(selection(&w).len(), 3);
    common::set_health(&mut w, members[0], 0.0);
    paragon_core::select(&mut Functions::new(&mut w), members[0], true);
    assert!(!selection(&w).contains(&members[0]));
    assert_eq!(selection(&w), vec![hero, members[1]]);
}

/// `CCParty::CycleSelection` 0x00636CD0 (0x00636D98): with several selected and no other bar member selectable, the cycle
/// wraps to the controlled creature itself and SetSelection collapses the selection to it.
#[test]
fn cycle_selection_0x00636cd0_wraps_to_the_controlled_creature_and_collapses_the_selection() {
    let (mut w, members) = party_of(1, [0.0, -2.0, 0.0]);
    let hero = w.hero();
    select_all(&mut w);
    common::set_health(&mut w, members[0], 0.0);
    paragon_core::select_next(&mut w, 1);
    assert_eq!(selection(&w), vec![hero]);
}

/// `SelectNextCharacterMessage` (0x00636E20) and `SelectPreviousCharacterMessage` (0x00636E30): `CCParty::CycleSelection` with 1
/// or -1 (written over the message at 0x00636E20 and 0x00636E30), the next or the previous character along the bar, wrapping.
#[test]
fn select_next_and_previous_character_0x00636e20_cycle_along_the_bar() {
    /// Fixture: the members besides the hero.
    const MEMBERS: usize = 2;
    /// Fixture: where they stand.
    const AT: [f32; 3] = [0.0, -2.0, 0.0];
    let (mut w, members) = party_of(MEMBERS, AT);
    let hero = w.hero();
    paragon_core::select_next(&mut w, paragon_core::CYCLE_NEXT);
    assert_eq!(selection(&w), vec![members[0]]);
    paragon_core::select_next(&mut w, paragon_core::CYCLE_PREVIOUS);
    assert_eq!(selection(&w), vec![hero]);
    paragon_core::select_next(&mut w, paragon_core::CYCLE_PREVIOUS);
    assert_eq!(
        selection(&w),
        vec![members[1]],
        "the previous of the bar's first is its last"
    );
}

/// `CCParty::SetSelection` 0x006368F0 (0x00636B91): a changed selection resets the follow's catch-up, and the answer is 1
/// only where the creature was found (0x00636A9F, set at 0x00636B1B, returned at 0x00636B9D); each change is counted for the
/// host's music regions, which the old and the new creature's trigger loops (0x00636A1B, 0x00636B05) tell; the same
/// selection again is not (0x0063697E returns 0).
#[test]
fn set_selection_0x006368f0_resets_the_catch_up_and_answers_for_a_found_creature() {
    let (mut w, members) = party_of(1, [0.0, -2.0, 0.0]);
    let hero = w.hero();
    w.party_state.catch_up.insert(members[0], 1.0);
    let serial = w.party_state.selection_serial;
    assert!(paragon_core::set_selection(&mut w, members[0], false));
    assert_eq!(w.party_state.selection_serial, serial + 1);
    assert!(!paragon_core::set_selection(&mut w, members[0], false));
    assert_eq!(w.party_state.selection_serial, serial + 1);
    assert!(w.party_state.catch_up.is_empty());
    assert!(
        !paragon_core::set_selection(&mut w, u32::MAX, false),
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
    let other = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    assert!(!w.interface.quickbars.contains_key(&other));
    paragon_core::set_follower_state(&mut w, other, 1);
    assert!(w.interface.quickbars.contains_key(&other));
    assert!(w.interface.quickbars.contains_key(&w.hero()));
}

/// `CCPlayer::SetControlled` 0x0069D540 (CALL of `CCArea::SetCurrent` at 0x0069D5DC): when the controlled creature's area
/// changes, every object of the new area (current) and of the old one is asked to update its AI level (slot 0xA4,
/// `RequestAILevelUpdate`), so a bystander of the area left falls out of the lists and one of the area entered joins them.
#[test]
fn set_controlled_0x0069d540_updates_the_ai_levels_of_both_areas_when_the_area_changes() {
    let (mut w, here) = world();
    let there = w.add(paragon_core::ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let away = w.add(paragon_core::ObjectType::Area, "c", "c", w.module(), [0.0; 3]);
    let hero = w.hero();
    w.get_mut(hero).unwrap().area = away;
    let first = creature(&mut w, here, 0, [0.0; 3]);
    let near_first = creature(&mut w, here, 0, [5.0, 0.0, 0.0]);
    let second = creature(&mut w, there, 0, [0.0; 3]);
    let near_second = creature(&mut w, there, 0, [5.0, 0.0, 0.0]);
    assert_eq!(paragon_core::ai_level(&w, near_first), -1);
    paragon_core::set_selection(&mut w, first, false);
    assert!(
        paragon_core::ai_level(&w, near_first) >= 1,
        "the area made current wakes its objects"
    );
    assert_eq!(paragon_core::ai_level(&w, near_second), -1);
    paragon_core::set_selection(&mut w, second, false);
    assert_eq!(paragon_core::ai_level(&w, near_first), -1, "the area left is asked too");
    assert!(paragon_core::ai_level(&w, near_second) >= 1);
}

/// `GameModePartyPicker::HandleMessage_ClearPartyPickerMessage` (0x00767230) runs the unselect of slots 0 to 3 (0x00767284), and
/// each that deselects nothing plays the Click (`PlayGUISound(0x40, "Click")`, `HandleMessage_UnselectPartyMemberMessage`
/// 0x00767100): while the picker's status is not 2, all four.
#[test]
fn clear_party_picker_0x00767230_clicks_for_each_slot_left_alone() {
    let (w, _) = world();
    let (mut chosen, _) = paragon_core::screens::picker_start(&w);
    assert_eq!(paragon_core::screens::picker_clear(&w, &mut chosen, 1), 4);
    assert_eq!(paragon_core::screens::PICKER_CLICK, 0x40);
}

/// `CCParty::CatchUpMembers` 0x006326C0 (the call at 0x0063279B, `IsStillPerceived` 0x006A8D60 with its third argument 0): a
/// member is set on its walking slot when the controlled creature is out of the member's OWN perception range (30 m for a
/// creature with none), not only past the fixed 60 m, or when the ray between their eyes is blocked; one in its range with a
/// clear ray stays where it is, and only its position is set (0x006327DA), the area untouched.
#[test]
fn catch_up_members_0x006326c0_asks_the_members_own_range_and_the_ray() {
    let clear = |_: &paragon_core::World, _: u32, _: u32| true;
    let (mut w, members) = party_of(2, [0.0, -20.0, 0.0]);
    w.get_mut(members[1]).unwrap().position = [0.0, -40.0, 0.0];
    let area = w.get(members[1]).unwrap().area;
    paragon_core::party_after_conversation(&mut w, None, &clear, &clear);
    assert_eq!(
        w.get(members[0]).unwrap().position,
        [0.0, -20.0, 0.0],
        "in its range, in sight"
    );
    let moved = w.get(members[1]).unwrap().position;
    assert!(
        (moved[1] - -40.0).abs() > 1.0,
        "40 m is past a 30 m range, though not past 60 m: {moved:?}"
    );
    assert_eq!(w.get(members[1]).unwrap().area, area);
    // The same member within its range but with no ray to the controlled creature.
    let (mut w, members) = party_of(1, [0.0, -20.0, 0.0]);
    let blocked = |_: &paragon_core::World, _: u32, _: u32| false;
    paragon_core::party_after_conversation(&mut w, None, &clear, &blocked);
    assert_ne!(w.get(members[0]).unwrap().position, [0.0, -20.0, 0.0]);
}

/// `CCParty::Add` 0x00637560 (0x006375E9): a creature whose CharType is 1 joins at the head of the active list, whenever it joins;
/// one with none set (0xFF) at the end.
#[test]
fn add_0x00637560_puts_a_character_type_1_at_the_head() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let b = creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
    let pc = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    w.get_mut(pc).unwrap().state.insert(paragon_core::CHAR_TYPE, 1);
    for o in [a, b, pc] {
        paragon_core::set_follower_state(&mut w, o, 1);
    }
    let order = paragon_core::party_members(&w);
    let at = |o: u32| order.iter().position(|&m| m == o).unwrap();
    assert!(at(pc) < at(a) && at(a) < at(b), "{order:?}");
}

/// `CCParty::SetSelection` 0x00636B73: taking a creature other than the leader tells the training mode
/// (`TutorialControl::SendEvent(0x424, 0)`), which, waiting for it, gets the event on the controlled creature for `genev_tutorial`.
#[test]
fn set_selection_0x006368f0_sends_the_training_mode_its_select_another_event() {
    let (mut w, area) = world();
    let other = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    paragon_core::set_follower_state(&mut w, other, 1);
    w.interface.training_mode = 2;
    w.interface.tutorials.waiting = Some(paragon_core::tutorials::Waiting {
        step: 1,
        kind: 0x424,
        event: None,
    });
    let hero = w.hero();
    paragon_core::set_selection(&mut w, hero, false);
    assert_eq!(
        common::events(&mut w).iter().filter(|e| e.1 == 0x424).count(),
        0,
        "the leader is not another character"
    );
    paragon_core::set_selection(&mut w, other, false);
    let sent = common::events(&mut w);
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
    common::set_health(&mut w, hero, 0.0);
    let module = w.module();
    paragon_core::raise_entry_events(&mut w, hero);
    assert!(w.next_due_to().is_some(), "with the module: ENTER");
    while w.next_due_to().is_some() {}
    w.destroy(module);
    paragon_core::raise_entry_events(&mut w, hero);
    assert!(w.next_due_to().is_none(), "no module, no DEATH");
}

/// `CCCreature::IsControlled` (0x006A7D30), the term `CanGlow` ORs in: the creature's id equals the one controlled creature's
/// (the selection's first), `controlled` answers OBJECT_INVALID, the engine's -1, where none is selected.
#[test]
fn is_controlled_is_the_one_controlled_creatures_id_0x006a7d30() {
    let (mut w, area) = world();
    let hero = w.hero();
    let other = creature(&mut w, area, 0, [0.0; 3]);
    paragon_core::select(&mut Functions::new(&mut w), hero, false);
    let is_controlled = |w: &paragon_core::World, id: u32| id == paragon_core::controlled(w);
    assert!(is_controlled(&w, hero));
    assert!(!is_controlled(&w, other));
    assert_ne!(paragon_core::controlled(&w), other);
}

/// A move under way retargeted in place (`CCPlayer::IssueMove`, 0x006ADF70): its sub-action's int 0 takes the new start delay
/// (SetInteger at 0x006AE030) with the new point, so a group move's member whose move is already queued is not left with its old delay.
#[test]
fn issue_move_retargets_a_move_under_way_with_the_new_delay_0x006ae030() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    w.add_command(
        c,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0, 300],
            ..CommandData::default()
        },
    );
    w.start_next(c);
    let spot = paragon_core::Location {
        area,
        position: [5.0, 0.0, 0.0],
        facing: 0.0,
        orientation: None,
    };
    paragon_core::issue_move(&mut Functions::new(&mut w), c, spot, true, true, 900);
    let current = w.get(c).unwrap().current.as_ref().unwrap();
    assert_eq!(current.ints[MOVE_DELAY], 900);
    assert_eq!(current.location.as_ref().map(|l| l.position), Some([5.0, 0.0, 0.0]));
}

/// `QueueMoveToLocation` (0x0069EF30)'s player argument: the click's move is the player's (CALL 0x006AE08B, player 1), the
/// party's follow is not (PUSH 0x0 at 0x007610BB, CALL 0x007610D0), so only the click's raises PLAYER_COMMAND_ADDED and reads
/// as player-issued; both also set the move's data flag 6 from their own argument (1 the click, 0 the follow).
#[test]
fn queue_move_to_location_0x0069ef30_is_the_players_from_a_click_not_from_the_follow() {
    let (mut w, area) = world();
    let clicked = creature(&mut w, area, 1, [0.0; 3]);
    let follower = creature(&mut w, area, 1, [1.0, 0.0, 0.0]);
    /// Fixture: where both are sent.
    const SPOT: [f32; 3] = [5.0, 0.0, 0.0];
    let spot = paragon_core::Location {
        area,
        position: SPOT,
        facing: 0.0,
        orientation: None,
    };
    paragon_core::issue_move(&mut Functions::new(&mut w), clicked, spot, true, true, 0);
    paragon_core::issue_move(&mut Functions::new(&mut w), follower, spot, true, false, 0);
    let move_of = |w: &paragon_core::World, o: u32| w.get(o).unwrap().commands.front().cloned().unwrap();
    assert!(move_of(&w, clicked).player_issued && move_of(&w, clicked).flag(FLAG_PLAYER));
    assert!(!move_of(&w, follower).player_issued && !move_of(&w, follower).flag(FLAG_PLAYER));
    let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_due())
        .map(|q| (q.event.target, q.event.kind))
        .collect();
    assert!(raised.contains(&(clicked, paragon_core::PLAYER_COMMAND_ADDED)));
    assert!(!raised.iter().any(|&(o, _)| o == follower));
}

/// `CCParty::RebuildBar` 0x00635B60: the bar holds the first four of the active party (the walk stops once four slots are
/// filled, 0x00635CBC); `Party.SelectableMemberCount` counts the living of those walked (0x00635D1D, set at 0x00635F70) and
/// `Party.SelectedCount` the bar's slots that are selected (0x00635EDF), so a selected creature off the bar, or a dead
/// member, is no part of either.
#[test]
fn rebuild_bar_0x00635b60_counts_the_bars_living_and_selected_members() {
    let (mut w, members) = party_of(4, [0.0, -3.0, 0.0]);
    let hero = w.hero();
    let bar = party_bar(&w);
    assert_eq!(
        bar.members.len(),
        4,
        "the hero and three followers; the fifth member has no slot"
    );
    assert_eq!(bar.members[0], hero);
    assert_eq!(bar.selectable, 4);
    common::set_health(&mut w, members[0], 0.0);
    assert_eq!(party_bar(&w).selectable, 3, "a dead member is not selectable");
    // The selection holds the hero and the member left off the bar: only the hero is a slot.
    let off_bar = members[3];
    assert!(!party_bar(&w).members.contains(&off_bar));
    w.party_state.selection = vec![hero, off_bar];
    assert_eq!(party_bar(&w).selected, 1);
}

/// `CCCreature::RestoreState` 0x006A8AC0: the player's character's equipment (+0xBE0) and backpack (Inventory +0x8) are made
/// droppable, not its plot items (Inventory +0x18, never passed to `MakeAllItemsDroppable`: 0x006A8AF5); and every
/// creature has its AI level chosen (`UpdateAILevel`, vtable +0x154, 0x006A8B5D): the party member's is a live one.
#[test]
fn restore_state_0x006a8ac0_leaves_plot_items_and_chooses_the_ai_level() {
    let (mut w, area) = world();
    let hero = w.hero();
    let item = |w: &mut paragon_core::World, plot: bool| {
        let id = w.add(paragon_core::ObjectType::Item, "i", "i", area, [0.0; 3]);
        let mut data = paragon_core::ItemData::of(&paragon_core::ItemTemplate {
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
    paragon_core::restore_state(&mut w, hero);
    let droppable = |w: &paragon_core::World, i: u32| w.get(i).unwrap().item.as_ref().unwrap().droppable;
    assert!(droppable(&w, packed));
    assert!(!droppable(&w, plot), "a plot item is no part of the backpack's sweep");
    assert!(
        paragon_core::ai_level(&w, hero) >= 0,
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
    let dog = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
    assert!(!paragon_core::party_pool(&w).contains(&dog), "never in the pool");
    w.unload(&[dog]);
    assert!(w.party_state.non_party.is_empty(), "unloaded with its area");
}

/// `CCCreature::LoadFromStruct` 0x006BE980 lists a saved non-party creature through AddNonPartyFollower (0x006342E0, call
/// 0x006BEB09): a creature outside the pool joins the list and is made active; a pool member is refused.
#[test]
fn load_from_struct_0x006be980_lists_a_non_party_byte_by_add_non_party_follower() {
    let (mut w, area) = world();
    let dog = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    w.get_mut(dog).unwrap().active = false;
    assert!(paragon_core::add_non_party_follower(&mut w, dog));
    assert!(w.party_state.non_party.contains(&dog));
    assert!(w.get(dog).unwrap().is_active());
    assert!(!paragon_core::add_non_party_follower(&mut w, dog), "already listed");
    let pooled = paragon_core::party_pool(&w).first().copied();
    if let Some(m) = pooled {
        assert!(
            !paragon_core::add_non_party_follower(&mut w, m),
            "a pool member is refused (0x006342E0)"
        );
    }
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
    call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
    assert!(!w.party_state.selection_changed);
    assert!(w.party_state.catch_up.contains_key(&hero));
}

/// `CCParty::UpdateMemberGuiStats` 0x0062FD60, 0x0062FE98 and 0x0062FEBB: the Money attribute's change byte, set by any
/// write (a write of the same value too), queues EVENT_TYPE_PARTY_MONEY_CHANGED once per pass however many members are
/// walked; a pass with no write queues none.
#[test]
fn update_member_gui_stats_0x0062fd60_announces_the_purse_on_a_write_once_per_pass() {
    use paragon_core::{PARTY_MONEY_CHANGED, update_quickbars};
    let (mut w, members) = party_of(2, [0.0; 3]);
    assert_eq!(members.len(), 2);
    let money_events = |w: &mut paragon_core::World| {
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
    struct Table(std::sync::Arc<paragon_core::Script>);
    impl paragon_core::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<paragon_core::Script>> {
            (name == "sel").then(|| self.0.clone())
        }
    }
    let (mut w, members) = party_of(1, [0.0, -2.0, 0.0]);
    let member = members[0];
    // SetLocalInt(member, "picked", 1): command 64.
    let ops = vec![
        paragon_core::Op::Const(I(1)),
        paragon_core::Op::Const(paragon_core::Value::String("picked".into())),
        paragon_core::Op::Const(O(member)),
        paragon_core::Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
        paragon_core::Op::Retn,
    ];
    let mut table = Table(std::sync::Arc::new(paragon_core::Script::assemble("sel", ops)));
    w.get_mut(member).unwrap().script = "sel".into();
    let mut f = Functions::new(&mut w);
    f.scripts = Some(&mut table);
    assert!(paragon_core::select(&mut f, member, false));
    assert_eq!(w.get(member).unwrap().locals.ints.get("picked").copied(), Some(1));
}

/// `CCParty::SetSelection` 0x006368F0: a click's select (`Select` 0x00639E50) and a cycle
/// (`CycleSelection` 0x00636CD0) that take a creature play `PlayGUISound(0x2B, "Click")`; a selection that is already just
/// that creature, and a Shift's append (`AppendToSelection`), play none.
#[test]
fn set_selection_0x006368f0_clicks_when_the_selection_took_a_creature() {
    use paragon_core::{SELECTION_CLICK, SoundRequest};
    let (mut w, members) = party_of(1, [0.0, -2.0, 0.0]);
    let click = SoundRequest::Gui {
        row: SELECTION_CLICK,
        column: "Click",
    };
    assert_eq!(SELECTION_CLICK, 0x2B);
    paragon_core::select(&mut paragon_core::Functions::new(&mut w), members[0], false);
    assert_eq!(w.interface.sounds, vec![click.clone()]);
    // Already just it: no second click.
    w.interface.sounds.clear();
    paragon_core::select(&mut paragon_core::Functions::new(&mut w), members[0], false);
    assert!(w.interface.sounds.is_empty());
    // The cycle takes the hero: a click.
    paragon_core::select_next(&mut w, 1);
    assert_eq!(w.interface.sounds, vec![click]);
    // Shift appends, with no SetSelection.
    w.interface.sounds.clear();
    paragon_core::select(&mut paragon_core::Functions::new(&mut w), members[0], true);
    assert!(w.interface.sounds.is_empty());
}

/// `GameModeExplore::UpdateSelectedTargetMarker` 0x00712700: the first selected member's target (0x00712787), none as soon as another's
/// differs (0x007127A6), a dead member's counting as none (`AttackTarget` 0x0070B980), and none with no one selected.
#[test]
fn update_selected_target_marker_0x00712700_finds_the_target_every_selected_member_attacks() {
    let (mut w, members) = party_of(1, [0.0, -2.0, 0.0]);
    let (hero, m) = (w.hero(), members[0]);
    let area = w.get(hero).unwrap().area;
    let foe = creature(&mut w, area, 0, [0.0, 30.0, 0.0]);
    let other = creature(&mut w, area, 0, [5.0, 30.0, 0.0]);
    select_all(&mut w);
    assert_eq!(paragon_core::common_attack_target(&w, None), None, "nobody attacks");
    w.get_mut(hero).unwrap().creature.attack_target = Some(foe);
    assert_eq!(
        paragon_core::common_attack_target(&w, None),
        None,
        "the other member has none"
    );
    w.get_mut(m).unwrap().creature.attack_target = Some(foe);
    assert_eq!(paragon_core::common_attack_target(&w, None), Some(foe));
    w.get_mut(m).unwrap().creature.attack_target = Some(other);
    assert_eq!(paragon_core::common_attack_target(&w, None), None, "they differ");
    // A dead member's target is none, so it breaks the agreement it would have made.
    w.get_mut(m).unwrap().creature.attack_target = Some(foe);
    common::set_health(&mut w, m, 0.0);
    assert_eq!(paragon_core::attack_target(&w, m), None);
    assert_eq!(paragon_core::common_attack_target(&w, None), None);
}

/// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40: the toggle compares the selection's size with the living
/// count (CMP at 0x00636ECD): equal collapses to the first selected, else every controllable member is appended.
#[test]
fn toggle_full_party_select_0x00636e40_compares_sizes() {
    let (mut w, members) = party_of(2, [0.0, -20.0, 0.0]);
    let hero = w.hero();
    // Nobody selected beyond the hero: sizes differ (1 != 3), all are selected.
    select_all(&mut w);
    assert_eq!(selection(&w).len(), 3);
    // Equal sizes: collapse to the first selected.
    select_all(&mut w);
    assert_eq!(selection(&w), [hero]);
    // A dead member selected in place of a living one: size 3 == living 2 + hero? Kill one, so living is 2 and the
    // selection (all three) is larger: sizes differ, the append branch adds nothing and the selection stays.
    select_all(&mut w);
    common::set_health(&mut w, members[0], 0.0);
    let before = selection(&w);
    select_all(&mut w);
    assert_eq!(selection(&w), before, "3 selected != 2 living: no collapse");
}

/// `CCCreature::IsPickable` 0x006BA810: `(+0x42C && !stealth +0x7F0) || in-party +0x4F8` (0x006BA822 to 0x006BA82F).
#[test]
fn is_pickable_lets_a_party_member_through_stealth_and_non_interactive() {
    let (mut w, area) = world();
    let foe = creature(&mut w, area, 1, [0.0; 3]);
    let member = creature(&mut w, area, 0, [1.0; 3]);
    w.get_mut(member).unwrap().state.insert("follower_state", 1);
    assert!(paragon_core::is_pickable(&w, foe));
    for o in [foe, member] {
        w.get_mut(o).unwrap().state.insert("stealth", 1);
    }
    assert!(!paragon_core::is_pickable(&w, foe));
    assert!(paragon_core::is_pickable(&w, member));
    w.get_mut(member).unwrap().state.insert("interactive", 0);
    assert!(paragon_core::is_pickable(&w, member));
}

/// `CCParty::Load` (0x00637D50) reads no saved active list: each creature it loads has `SetFollowerState` (0x0063B9A0) called,
/// so `CCParty::Add` (0x00637560) places it by CharType, not by the order the save lists them.
#[test]
fn ccparty_load_0x00637d50_joins_by_adds_rank_not_the_saved_order() {
    let (mut w, area) = world();
    let late = creature(&mut w, area, 0, [0.0; 3]);
    let early = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(late).unwrap().state.insert(paragon_core::CHAR_TYPE, 5);
    w.get_mut(early).unwrap().state.insert(paragon_core::CHAR_TYPE, 2);
    restore_follower_state(&mut w, late, 1);
    restore_follower_state(&mut w, early, 1);
    let members = paragon_core::party_members(&w);
    let at = |o| members.iter().position(|m| *m == o).unwrap();
    assert!(at(early) < at(late));
}

/// The LOD class (`CCObject` +0x240, what `LodManager::UpdateObjectBand` 0x00618A90 files a distance under) is 2 as constructed
/// (0x00699AB2), 0 once a non-party follower (`AddNonPartyFollower` 0x00634352) or a party member (`CCParty::Add` 0x00637760), and
/// 1 once removed from either (`RemoveNonPartyFollower` 0x00631E80, `CCParty::Remove` 0x0063791A).
#[test]
fn lod_class_0x00618a90_follows_the_party_and_follower_lists() {
    use paragon_core::{LOD_CLASS_CONSTRUCTED, LOD_CLASS_LEFT, LOD_CLASS_PARTY};
    let (mut w, members) = party_of(1, [1.0, 0.0, 0.0]);
    let hero = w.hero();
    let area = w.get(hero).unwrap().area;
    let class = |w: &paragon_core::World, o: u32| w.get(o).unwrap().lod_class;
    assert_eq!(class(&w, members[0]), LOD_CLASS_PARTY, "CCParty::Add");
    call(&mut w, hero, REMOVE_FROM_PARTY, &[O(members[0])]);
    assert_eq!(class(&w, members[0]), LOD_CLASS_LEFT, "CCParty::Remove");
    let dog = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
    assert_eq!(class(&w, dog), LOD_CLASS_CONSTRUCTED);
    call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
    assert_eq!(class(&w, dog), LOD_CLASS_PARTY, "AddNonPartyFollower");
    call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dog)]);
    assert_eq!(class(&w, dog), LOD_CLASS_LEFT, "RemoveNonPartyFollower");
}
