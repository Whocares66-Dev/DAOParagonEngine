//! The follow's tests that stood in party.rs's `party_tests`.

use crate::game::commands::CommandData;
use crate::game::commands::DEATHBLOW;
use crate::game::commands::FLAG_PLAYER;
use crate::game::commands::FLAG_REGOAL;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::effects::EffectData;
use crate::game::effects::FLAG_DISABLE_INPUT;
use crate::game::party::follow::MOVE_DELAY;
use crate::game::party::follow::Motion;
use crate::game::party::follow::follow_update;
use crate::game::party::follow::get_follower_would_be_location;
use crate::game::party::follow::group_move;
use crate::game::party::follow::should_move;
use crate::game::party::follow::slot_of;
use crate::game::party::membership::restore_follower_state;
use crate::game::party::selection::select_all;
use crate::game::party::selection::selection;
use crate::game::party::tests_support::party_of;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::test_support::creature;
use crate::test_support::world;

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
    w.get_mut(m).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
    assert!(
        !should_move(&Functions::new(&mut w), m, hero, 0),
        "the player's move under way is left alone"
    );
    w.get_mut(m).unwrap().sub_actions = Default::default();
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
    w.get_mut(member).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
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
    let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
        .map(|q| (q.event.target, q.event.kind))
        .collect();
    assert!(raised.contains(&(clicked, crate::game::commands::PLAYER_COMMAND_ADDED)));
    assert!(!raised.iter().any(|&(o, _)| o == follower));
}
