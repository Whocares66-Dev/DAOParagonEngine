//! Which followers the party sends on each plan.

use super::*;
use crate::game::combat::perception::distance_2d;
use crate::game::commands::DEATHBLOW;
use crate::game::party::follower_info::for_script_set_follow_party_leader;

/// A spot this near on the ground is not issued (0x00ADDC94).
const NEAR: f32 = 1.0;

/// A slot past the walking formation is this long (0x00AE7308).
const SLOT_LENGTH_PAST: f32 = 5.0;

/// `should_move` with every personal space 0.5 m.
fn moves_with_half_metre_spaces(w: &mut World, follower: u32, leader: u32, slot: usize) -> bool {
    let data = crate::test_support::TableRows::default().float(
        crate::TABLE_APPEARANCE,
        "PerSpace",
        crate::test_support::ANY,
        0.5,
    );
    let f = functions_with(w, &data);
    should_move(f.game.world, f.game.tables, follower, leader, slot)
}

/// A move numbered `id`, the player's or not.
fn walk(id: u64, player: bool) -> CommandData {
    let mut c = CommandData {
        id,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    };
    c.set_flag(FLAG_PLAYER, player);
    c
}

/// When the party plans, it shall immediately send a follower only at a ground distance of at least
/// its personal space + its slot's length + 2 m from the leader's path's end, 2 m more if it stands.
/// [ShouldMove 0x00760980: 0x00760A06-0x00760AC2; 0x00C0D230, 0x00AE7108]
#[test]
fn a_follower_sets_off_past_its_start_distance() {
    let walking = Some(Vec3::ZERO);
    // (case, the follower's place, where the walking leader's path ends, half-metre spaces, the slot, perceived, sent)
    #[rustfmt::skip]
    let cases: [(&str, Vec3, Option<Vec3>, bool, usize, bool, bool); 14] = [
        ("a humanoid, slot 0, standing: 6.1 m", Vec3::new(0.0, -6.1, 0.0), None, false, 0, true, false),
        ("a humanoid, slot 0, standing: 6.2 m", Vec3::new(0.0, -6.2, 0.0), None, false, 0, true, true),
        (
            "a humanoid, slot 0, walking: 4.1 m to its end",
            Vec3::ZERO,
            Some(Vec3::new(0.0, 4.1, 0.0)),
            false,
            0,
            true,
            false,
        ),
        (
            "a humanoid, slot 0, walking: 4.2 m to its end",
            Vec3::ZERO,
            Some(Vec3::new(0.0, 4.2, 0.0)),
            false,
            0,
            true,
            true,
        ),
        ("6.1 m on the ground, 100 m above", Vec3::new(0.0, -6.1, 100.0), None, false, 0, true, false),
        ("6.2 m on the ground, 100 m below", Vec3::new(0.0, -6.2, -100.0), None, false, 0, true, true),
        ("slot 2, standing: 6.9 m", Vec3::new(0.0, -6.9, 0.0), None, true, 2, true, false),
        ("slot 2, standing: 6.9 m, not perceived", Vec3::new(0.0, -6.9, 0.0), None, true, 2, false, false),
        ("slot 2, standing: exactly 7 m", Vec3::new(0.0, -7.0, 0.0), None, true, 2, true, true),
        ("slot 2, standing: 7.1 m", Vec3::new(0.0, -7.1, 0.0), None, true, 2, true, true),
        ("slot 2, walking: 4.9 m", Vec3::new(0.0, -4.9, 0.0), walking, true, 2, true, false),
        ("slot 2, walking: 5.1 m", Vec3::new(0.0, -5.1, 0.0), walking, true, 2, true, true),
        (
            "slot 0, walking 10 m on: 13 m to its end",
            Vec3::new(0.0, -3.0, 0.0),
            Some(Vec3::new(0.0, 10.0, 0.0)),
            false,
            0,
            true,
            true,
        ),
        ("slot 0, standing: 3 m", Vec3::new(0.0, -3.0, 0.0), None, false, 0, true, false),
    ];
    for (case, at, path_end, half, slot, perceived, sent) in cases {
        let (mut w, f) = party(1, at);
        let hero = w.hero();
        if let Some(end) = path_end {
            walk_to(&mut w, hero, end, Vec2::new(0.0, 1.0));
        }
        if !perceived {
            w.creature_data_mut(hero).perception.forget_all();
        }
        let got = if half {
            moves_with_half_metre_spaces(&mut w, f[0], hero, slot)
        } else {
            let spaces = crate::world::game::human_spaces(&mut w);
            should_move(spaces.game.world, spaces.game.tables, f[0], hero, slot)
        };
        assert_eq!(got, sent, "{case}");
    }
}

/// When the party measures a slot, it shall immediately take the ground length of its walking offset, to within 1e-5 m,
/// and 5 m for a slot past the formation. [GetSlotLength 0x00760520; 0x00AE7308]
#[test]
fn a_slots_length_is_its_walking_offsets() {
    // (case, the slot, its length)
    let cases = [
        ("slot 0", 0, 1.802_775_6),
        ("slot 2", 2, 2.5),
        ("slot 3", 3, 4.272_001),
        ("slot 11", SLOTS, SLOT_LENGTH_PAST),
        ("slot 12", SLOTS + 1, SLOT_LENGTH_PAST),
        ("slot 100", 100, SLOT_LENGTH_PAST),
    ];
    for (case, slot, want) in cases {
        assert!((slot_length(slot) - want).abs() < 1e-5, "{case}: {}", slot_length(slot));
    }
    for (slot, &(x, y)) in WALKING.iter().enumerate() {
        let ground = distance_2d(Vec3::ZERO, Vec3::new(x, y, 0.0));
        assert!((slot_length(slot) - ground).abs() < 1e-6, "slot {slot}");
        assert_eq!(slot_length(slot), (x * x + y * y).sqrt(), "slot {slot}");
    }
    assert_ne!(slot_length(SLOTS - 1), SLOT_LENGTH_PAST);
}

/// When the party plans a follower past its start distance, it shall immediately send it if perceived and idle,
/// animating or on a move not the player's, else if unperceived; never if fighting or dead. [ShouldMove 0x00760980:
/// 0x00760B06, 0x00760B93, 0x00760BC1, 0x00760C0C, 0x00760C53]
#[test]
fn what_a_follower_is_doing_decides_whether_it_is_sent() {
    let noop: fn(&mut World, u32, u32) = |_, _, _| {};
    // (case, the setup given the leader and the follower, sent while perceived, sent while not perceived)
    #[rustfmt::skip]
    let cases: [(&str, fn(&mut World, u32, u32), bool, bool); 15] = [
        ("idle", noop, true, true),
        (
            "an animation queued",
            |w, _, f| w.orders_mut(f).unwrap().commands.push_back(command(PLAY_ANIMATION)),
            true,
            true,
        ),
        (
            "an animation under way",
            |w, _, f| w.orders_mut(f).unwrap().current = Some(command(PLAY_ANIMATION)),
            true,
            true,
        ),
        ("a move not the player's", |w, _, f| w.orders_mut(f).unwrap().current = Some(walk(1, false)), true, true),
        (
            "the player's move under way",
            |w, _, f| {
                w.orders_mut(f).unwrap().current = Some(walk(1, true));
                w.orders_mut(f).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
            },
            false,
            true,
        ),
        (
            "the player's move done, nothing queued",
            |w, _, f| w.orders_mut(f).unwrap().current = Some(walk(9, true)),
            true,
            true,
        ),
        (
            "the player's move done, the queue's first the player's",
            |w, _, f| {
                w.orders_mut(f).unwrap().current = Some(walk(1, true));
                w.orders_mut(f).unwrap().commands.push_back(walk(2, true));
            },
            false,
            true,
        ),
        (
            "the player's move done, the queue's first not",
            |w, _, f| {
                w.orders_mut(f).unwrap().current = Some(walk(1, true));
                w.orders_mut(f).unwrap().commands.push_back(walk(2, false));
            },
            true,
            true,
        ),
        (
            "a wait under way",
            |w, _, f| w.orders_mut(f).unwrap().current = Some(command(crate::game::commands::WAIT)),
            false,
            true,
        ),
        ("combat state 2", |w, _, f| set_combat(w, f, CombatState::from_script(2)), false, true),
        (
            "an attack target",
            |w, l, f| {
                let area = w.place(l).unwrap().area;
                let foe = creature(w, area, 0, Vec3::new(0.0, 30.0, 0.0));
                w.creature_data_mut(f).combat.set_attack_target(Some(foe));
            },
            false,
            true,
        ),
        (
            "in another area",
            |w, _, f| {
                let other = w.add(ObjectType::Area, "other", "", w.module(), Vec3::ZERO);
                w.put_in_area(f, other);
            },
            false,
            true,
        ),
        ("in combat", |w, _, f| set_combat(w, f, CombatState::InCombat), false, false),
        ("dead", |w, _, f| { w.set_dead_for_test(f, true); }, false, false),
        (
            "a wait under way, the leader in combat",
            |w, l, f| {
                w.orders_mut(f).unwrap().current = Some(command(crate::game::commands::WAIT));
                set_combat(w, l, CombatState::InCombat);
            },
            false,
            false,
        ),
    ];
    for (case, setup, if_perceived, if_not) in cases {
        for (perceived, sent) in [(true, if_perceived), (false, if_not)] {
            let (mut w, f) = party(1, BEHIND);
            let hero = w.hero();
            setup(&mut w, hero, f[0]);
            if !perceived {
                w.creature_data_mut(hero).perception.forget_all();
            }
            assert_eq!(moves(&mut w, f[0]), sent, "{case}, perceived {perceived}");
        }
    }
}

/// While the leader's command under way is a Deathblow, the party shall never send a follower; a Deathblow only queued
/// shall hold nobody. [ShouldMove 0x00760980: 0x00760AFC; GetCurrentCommandType 0x0073C600]
#[test]
fn a_leaders_deathblow_under_way_holds_the_followers() {
    // (case, the leader's setup, whether the follower is sent)
    let cases: [(&str, fn(&mut World, u32), bool); 3] = [
        (
            "a Deathblow under way",
            |w, l| w.orders_mut(l).unwrap().current = Some(command(DEATHBLOW)),
            false,
        ),
        (
            "a Deathblow queued, none begun",
            |w, l| w.orders_mut(l).unwrap().commands.push_back(command(DEATHBLOW)),
            true,
        ),
        (
            "a Deathblow queued behind a move under way",
            |w, l| {
                w.orders_mut(l).unwrap().current = Some(command(MOVE_TO_LOCATION));
                w.orders_mut(l).unwrap().commands.push_back(command(DEATHBLOW));
            },
            true,
        ),
    ];
    for (case, setup, sent) in cases {
        for perceived in [true, false] {
            let (mut w, f) = party(1, BEHIND);
            let hero = w.hero();
            setup(&mut w, hero);
            if !perceived {
                w.creature_data_mut(hero).perception.forget_all();
            }
            assert_eq!(moves(&mut w, f[0]), sent, "{case}, perceived {perceived}");
        }
    }
}

/// When the party asks whether the leader perceives a follower, it shall immediately answer whether the follower is in
/// the leader's own perception set. [LeaderPerceives 0x00760940]
#[test]
fn the_leader_perceives_whom_its_set_holds() {
    // (case, the setup given the hero and the two followers, the asker and the asked as indices of [hero, f0, f1], the
    // answer)
    #[rustfmt::skip]
    let cases: [(&str, fn(&mut World, &[u32]), (usize, usize), bool); 6] = [
        ("in its set", |_, _| {}, (0, 1), true),
        (
            "the other taken out, it still in",
            |w, o| {
                w.creature_data_mut(o[0]).perception.remove(o[1]);
            },
            (0, 2),
            true,
        ),
        ("taken out of its set", |w, o| { w.creature_data_mut(o[0]).perception.remove(o[1]); }, (0, 1), false),
        ("its set forgotten", |w, o| { w.creature_data_mut(o[0]).perception.forget_all(); }, (0, 2), false),
        (
            "only the follower perceives the leader",
            |w, o| {
                w.creature_data_mut(o[0]).perception.forget_all();
                w.creature_data_mut(o[1]).perception.insert(o[0]);
            },
            (0, 1),
            false,
        ),
        (
            "the follower asked of the leader",
            |w, o| {
                w.creature_data_mut(o[0]).perception.forget_all();
                w.creature_data_mut(o[1]).perception.insert(o[0]);
            },
            (1, 0),
            true,
        ),
    ];
    for (case, setup, (leader, follower), want) in cases {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let ids = [w.hero(), f[0], f[1]];
        setup(&mut w, &ids);
        assert_eq!(leader_perceives(&w, ids[leader], ids[follower]), want, "{case}");
    }
}

/// At each plan, the party shall immediately send the active members in their order, then the non-party followers, each
/// to its walking slot, and never the controlled creature. [PartyFollow::Update 0x00760DC0: 0x00760E61-0x00760F53]
#[test]
fn each_plan_serves_the_party_then_the_non_party_followers() {
    let (mut w, f) = party(2, BEHIND);
    let hero = w.hero();
    let mouse = non_party(&mut w, "mouse", BEHIND);
    assert!(w.party_state().membership.follow_order().eq([hero, f[0], f[1], mouse]));
    for_script_set_follow_party_leader(&mut w, mouse, false);
    w.activity_mut(f[1]).unwrap().active = false;
    follow_update(&mut commands(&mut w).game);
    let spot = |s: usize| Some(Vec3::new(WALKING[s].0, WALKING[s].1, 0.0));
    // (case, the creature, its spot, or none)
    let cases = [
        ("the first member", f[0], spot(0)),
        ("the second member, inactive", f[1], spot(1)),
        ("the non-party follower, no record to stop it", mouse, spot(2)),
        ("the controlled creature", hero, None),
    ];
    for (case, o, want) in cases {
        assert_eq!(goal(&w, o).map(|g| g.1), want, "{case}");
    }
}

/// At each plan, the party shall immediately send nobody for a dead controlled creature, in a mode other than explore
/// or combat, or while it holds its positions. [PartyFollow::Update 0x00760DC0: 0x00760E05, 0x00760F7A-0x00760F97]
#[test]
fn nobody_is_sent_for_a_dead_leader_another_mode_or_the_hold() {
    // (case, the setup, whether the follower's catch-up is kept)
    #[rustfmt::skip]
    let cases: [(&str, fn(&mut World), bool); 4] = [
        ("a dead controlled creature", |w| { let h = w.hero(); w.set_dead_for_test(h, true); }, true),
        ("a conversation", |w| { w.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog); }, false),
        ("holding, perceived", |w| w.party_state_mut().hold = true, false),
        (
            "holding, not perceived",
            |w| {
                w.party_state_mut().hold = true;
                let h = w.hero();
                w.creature_data_mut(h).perception.forget_all();
            },
            false,
        ),
    ];
    for (case, setup, kept) in cases {
        let (mut w, f) = party(1, BEHIND);
        w.creature_data_mut(f[0]).catch_up = 2.0;
        setup(&mut w);
        follow_update(&mut commands(&mut w).game);
        assert_eq!(goal(&w, f[0]), None, "{case}");
        assert_eq!(w.creature_data(f[0]).catch_up != 0.0, kept, "{case}: the catch-up");
    }
}

/// When the party plans, it shall immediately send a follower only on a slot under 11, its follow byte on, and more
/// than 1.0 m on the ground from its walking spot. [PartyFollow::Update 0x00760DC0: 0x00760FA8, 0x00760FB5, 0x00761004;
/// GetFollowPartyLeader 0x00632A80]
#[test]
fn a_follower_is_sent_on_a_slot_with_its_byte_on_away_from_its_spot() {
    /// The leader walking along +y to (0, 20): slot 0 is at (-1.5, -1).
    fn walking_party(at: Vec3) -> (World, u32, Option<u32>) {
        let (mut w, f) = party(1, at);
        let hero = w.hero();
        walk_to(&mut w, hero, Vec3::new(0.0, 20.0, 0.0), Vec2::new(0.0, 1.0));
        (w, f[0], None)
    }
    /// The hero and one member, the j-th of eleven non-party followers asked about.
    fn mice(j: usize) -> (World, u32, Option<u32>) {
        let (mut w, _) = party(1, BEHIND);
        let mice: Vec<u32> = (0..SLOTS)
            .map(|i| non_party(&mut w, &format!("m{i}"), BEHIND))
            .collect();
        (w, mice[j], None)
    }
    /// A member controlled and the hero 20 m behind it, the hero's follow byte as given.
    fn hero_behind(follows: bool) -> (World, u32, Option<u32>) {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        put(&mut w, hero, BEHIND);
        w.creature_data_mut(f[0]).perception.insert(hero);
        set_selection(&mut w, f[0], false);
        for_script_set_follow_party_leader(&mut w, hero, follows);
        (w, hero, None)
    }
    // (case, the world, the follower asked about and another, whether the follower is sent)
    #[rustfmt::skip]
    let cases: [(&str, fn() -> (World, u32, Option<u32>), bool); 12] = [
        (
            "its follow byte off",
            || {
                let (mut w, f) = party(2, BEHIND);
                for_script_set_follow_party_leader(&mut w, f[0], false);
                (w, f[0], Some(f[1]))
            },
            false,
        ),
        (
            "its follow byte set back on",
            || {
                let (mut w, f) = party(1, BEHIND);
                for_script_set_follow_party_leader(&mut w, f[0], false);
                for_script_set_follow_party_leader(&mut w, f[0], true);
                (w, f[0], None)
            },
            true,
        ),
        ("the hero, another controlled, its byte off", || hero_behind(false), false),
        ("the hero, another controlled, its byte on", || hero_behind(true), true),
        ("slot 10", || mice(SLOTS - 2), true),
        ("slot 11", || mice(SLOTS - 1), false),
        ("exactly 1 m from its spot", || walking_party(Vec3::new(-1.5, -1.0 - NEAR, 0.0)), false),
        ("1.01 m from its spot", || walking_party(Vec3::new(-1.5, -1.0 - NEAR - 0.01, 0.0)), true),
        ("0.9 m on the ground, 50 m above", || walking_party(Vec3::new(-1.5, -1.0 - NEAR + 0.1, 50.0)), false),
        ("1.5 m on the ground, 50 m above", || walking_party(Vec3::new(-1.5, -1.0 - NEAR - 0.5, 50.0)), true),
        (
            "one that should not move",
            || {
                let (mut w, f) = party(2, BEHIND);
                set_combat(&mut w, f[0], CombatState::InCombat);
                (w, f[0], Some(f[1]))
            },
            false,
        ),
        ("a far follower, its byte on", || { let (w, f) = party(1, BEHIND); (w, f[0], None) }, true),
    ];
    for (case, make, sent) in cases {
        let (mut w, o, other) = make();
        follow_update(&mut commands(&mut w).game);
        assert_eq!(goal(&w, o).map(|g| g.0), sent.then_some(MOVE_TO_LOCATION), "{case}");
        if let Some(other) = other {
            assert_eq!(
                goal(&w, other).map(|g| g.0),
                Some(MOVE_TO_LOCATION),
                "{case}: the other sent"
            );
        }
    }
}
