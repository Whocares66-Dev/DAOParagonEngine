//! Follower catch-up speed and placement after conversation.

use super::*;

/// A follower farther than this from the leader catches up (0x00AE1998), a metre more adding 1 / 2.5 m/s (0x0076050B).
const CATCH_UP_FROM: f32 = 2.0;

const CATCH_UP_PER: f32 = 2.5;

/// `IsStillPerceived`'s room and ray answers for `CatchUpMembers`: clear, or every ray blocked.
fn clear(_: &World, _: u32, _: u32) -> bool {
    true
}

fn blocked(_: &World, _: u32, _: u32) -> bool {
    false
}

/// When the plan sends a follower the leader perceives, the party shall immediately set its catch-up to (d - 2) / 2.5
/// m/s to within 1e-5, d its 3-D distance, if over 2 m, off the screen and out of combat. [SetCatchUp 0x00760460,
/// PartyFollow::Update 0x00761031]
#[test]
fn a_follower_sent_off_the_screen_catches_up() {
    let noop: fn(&mut World, u32, u32) = |_, _, _| {};
    // (case, the follower's place, the setup given the leader and the follower, its catch-up, none keeping the 7.0 it
    // had)
    #[rustfmt::skip]
    let cases: [(&str, Vec3, fn(&mut World, u32, u32), Option<f32>); 16] = [
        ("12 m behind", Vec3::new(0.0, -12.0, 0.0), noop, Some(4.0)),
        ("no combat data: out of combat", Vec3::new(0.0, -7.0, 0.0), noop, Some(2.0)),
        ("5 m in 3-D", Vec3::new(3.0, 0.0, 4.0), noop, Some((5.0 - CATCH_UP_FROM) / CATCH_UP_PER)),
        ("3 m above", Vec3::new(0.0, 0.0, 3.0), noop, Some((3.0 - CATCH_UP_FROM) / CATCH_UP_PER)),
        ("2.5 m behind", Vec3::new(0.0, -2.5, 0.0), noop, Some(0.5 / CATCH_UP_PER)),
        ("exactly 2 m behind", Vec3::new(0.0, -CATCH_UP_FROM, 0.0), noop, None),
        ("exactly 2 m above", Vec3::new(0.0, 0.0, CATCH_UP_FROM), noop, None),
        ("1.9 m behind", Vec3::new(0.0, -1.9, 0.0), noop, None),
        ("on the leader", Vec3::ZERO, noop, None),
        ("a place that is no number", Vec3::new(f32::NAN, 0.0, 0.0), noop, None),
        ("combat state 1", Vec3::new(0.0, -12.0, 0.0), |w, _, f| set_combat(w, f, CombatState::from_script(1)), None),
        ("combat state 2", Vec3::new(0.0, -12.0, 0.0), |w, _, f| set_combat(w, f, CombatState::from_script(2)), None),
        ("combat state -1", Vec3::new(0.0, -12.0, 0.0), |w, _, f| set_combat(w, f, CombatState::from_script(-1)), None),
        ("in combat", Vec3::new(0.0, -12.0, 0.0), |w, _, f| set_combat(w, f, CombatState::InCombat), None),
        (
            "the leader in combat",
            Vec3::new(0.0, -12.0, 0.0),
            |w, l, _| set_combat(w, l, CombatState::InCombat),
            Some(4.0),
        ),
        ("1 m behind", Vec3::new(0.0, -1.0, 0.0), noop, None),
    ];
    for (case, at, setup, want) in cases {
        let (mut w, f) = party(1, at);
        let hero = w.hero();
        w.creature_data_mut(f[0]).catch_up = 7.0;
        w.creature_data_mut(hero).catch_up = 3.0;
        setup(&mut w, hero, f[0]);
        set_catch_up(&mut w, hero, f[0], &mut |_, _| false);
        let got = w.creature_data(f[0]).catch_up;
        assert!((got - want.unwrap_or(7.0)).abs() < 1e-5, "{case}: {got}");
        assert_eq!(w.creature_data(hero).catch_up, 3.0, "{case}: the leader's untouched");
    }
    // Through the plan, a follower whose move is done included.
    let (mut w, follower, _) = with_a_finished_move();
    follow_update(&mut commands(&mut w).game);
    assert_eq!(
        w.creature_data(follower).catch_up,
        (20.0 - CATCH_UP_FROM) / CATCH_UP_PER
    );
    let (mut w, area) = world();
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    set_follower_state(&mut w, hero, ACTIVE);
    let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
    set_follower_state(&mut w, member, ACTIVE);
    w.creature_data_mut(hero).perception.insert(member);
    w.orders_mut(member).unwrap().current = Some(CommandData {
        id: 7,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    });
    follow_update(&mut functions(&mut w).game);
    let catch_up = w.creature_data(member).catch_up;
    assert!((catch_up - 3.2).abs() < 1e-4, "{catch_up:?}");
    assert_eq!(
        w.orders(member).unwrap().current.as_ref().map(|c| c.id),
        Some(7),
        "the done move left alone"
    );
}

/// The camera is consulted only for an eligible follower on the half-second planning tick.
#[test]
fn catch_up_projects_only_the_followers_current_position_when_a_plan_is_due() {
    let at = Vec3::new(0.0, -12.0, 0.0);
    for visible in [true, false] {
        let (mut w, f) = party(1, at);
        let mut projected = Vec::new();
        let mut on_screen = |_: &World, position| {
            projected.push(position);
            visible
        };
        let mut game = commands(&mut w);
        party_follow(&mut game.game, 0.1, &mut on_screen);
        party_follow(&mut game.game, 0.5, &mut on_screen);
        assert_eq!(projected, [at]);
        assert_eq!(w.creature_data(f[0]).catch_up, if visible { 0.0 } else { 4.0 });
    }
}

/// The movement controller starts with a zero offset (0x00A632D0).
/// Reassigning a creature's ID preserves its controller. Reusing the ID does not.
#[test]
fn a_rebuilt_creature_does_not_inherit_its_predecessors_catch_up_speed() {
    use crate::ai::movement::{SpeedColumn, get_speed};

    let (mut w, _) = party(0, Vec3::ZERO);
    let leader = w.hero();
    let area = w.place(leader).unwrap().area;
    let follower = non_party(&mut w, "old", Vec3::new(0.0, -12.0, 0.0));
    let speed = |w: &World, id| get_speed(w, &crate::game::NoTables, id, SpeedColumn::Run);
    let normal = speed(&w, follower);
    follow_update(&mut commands(&mut w).game);
    assert_eq!(speed(&w, follower), normal + 4.0);
    let id = follower + 100;
    w.rekey(follower, id);
    assert_eq!(speed(&w, id), normal + 4.0);
    crate::game::party::membership::for_script_remove_non_party_follower(&mut w, id);
    reset_catch_up(&mut w);
    assert_eq!(speed(&w, id), normal + 4.0);
    w.unload(&[id]);
    assert_eq!(w.add_as(Some(id), ObjectType::Creature, "new", "", area, BEHIND), id);
    assert_eq!(speed(&w, id), normal);
}

/// At the start of each plan of a living controlled creature, and at each SetSelection, the party shall immediately
/// zero the catch-up of the active party and the non-party followers, and no other's. [ResetCatchUp 0x00760C60,
/// PartyFollow::Update 0x00760E2E; SetSelection 0x00636B91]
#[test]
fn the_catch_up_is_zeroed_at_each_plan_and_selection() {
    // (case, what is done)
    let cases: [(&str, fn(&mut World, &[u32])); 2] = [
        ("a plan, in a conversation", |w, _| {
            w.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
            follow_update(&mut functions(w).game);
        }),
        ("SetSelection", |w, f| {
            set_selection(w, f[0], false);
        }),
    ];
    for (case, act) in cases {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        let dog = non_party(&mut w, "dog", Vec3::new(3.0, 0.0, 0.0));
        let gone = non_party(&mut w, "gone", Vec3::new(4.0, 0.0, 0.0));
        let area = w.place(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(5.0, 0.0, 0.0));
        for o in [hero, f[0], f[1], dog, gone, stranger] {
            w.creature_data_mut(o).catch_up = 2.0;
        }
        w.destroy(gone);
        act(&mut w, &f);
        for o in [hero, f[0], f[1], dog] {
            assert!(w.creature_data(o).catch_up == 0.0, "{case}: {o} zeroed");
        }
        assert!(w.creature(gone).is_none());
        assert_eq!(w.creature_data(stranger).catch_up, 2.0, "{case}: stranger kept");
    }
}

/// When a conversation ends, the party shall immediately put each active member that no longer perceives the controlled
/// creature on its walking slot about it, its position alone set. [CatchUpMembers 0x006326C0: 0x006326E7, 0x0063279B,
/// 0x006327DA; IsStillPerceived 0x006A8D60]
#[test]
fn a_conversations_end_places_the_members_out_of_sight() {
    // Walking slots 0 and 1 face +Y here (SlotLocation 0x007605B0).
    // Each case supplies the member, visibility and expected destination, if moved.
    #[rustfmt::skip]
    let cases: [(&str, fn() -> (World, u32), bool, Option<Vec3>); 8] = [
        (
            "holding: nobody is placed",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -100.0, 0.0));
                w.party_state_mut().hold = true;
                (w, f[0])
            },
            false,
            None,
        ),
        ("within its 30 m range, a ray clear", || { let (w, f) = party(1, BEHIND); (w, f[0]) }, true, None),
        (
            "past its 30 m range, a ray clear",
            || {
                let (w, f) = party(1, Vec3::new(0.0, -40.0, 0.0));
                (w, f[0])
            },
            true,
            Some(Vec3::new(-1.5, -1.0, 0.0)),
        ),
        ("every ray blocked", || { let (w, f) = party(1, Vec3::new(0.0, -5.0, 0.0)); (w, f[0]) }, false, Some(Vec3::new(-1.5, -1.0, 0.0))),
        (
            "the second of two, every ray blocked",
            || {
                let (w, f) = party(2, Vec3::new(0.0, -5.0, 0.0));
                (w, f[1])
            },
            false,
            Some(Vec3::new(1.5, -1.0, 0.0)),
        ),
        (
            "past the formation: the controlled creature's place",
            || {
                let (w, f) = party(SLOTS + 1, Vec3::new(0.0, -5.0, 0.0));
                (w, f[SLOTS])
            },
            false,
            Some(Vec3::ZERO),
        ),
        (
            "the controlled creature stays",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
                set_selection(&mut w, f[0], false);
                (w, f[0])
            },
            false,
            None,
        ),
        (
            "the hero, about the member controlled",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
                set_selection(&mut w, f[0], false);
                let h = w.hero();
                (w, h)
            },
            false,
            Some(Vec3::new(-1.5, -6.0, 0.0)),
        ),
    ];
    for (case, make, ray, destination) in cases {
        let (mut w, o) = make();
        let (before, area) = {
            let c = w.place(o).unwrap();
            (c.position, c.area)
        };
        let reaches: fn(&World, u32, u32) -> bool = if ray { clear } else { blocked };
        party_after_conversation(&mut crate::game::Game::bare(&mut w), &clear, &reaches);
        let after = w.place(o).unwrap();
        if let Some(want) = destination {
            assert!(near(after.position, want), "{case}: {:?}", after.position);
            assert_eq!(after.area, area, "{case}");
            assert!(w.is_placed(o), "{case}");
        } else {
            assert_eq!(after.position, before, "{case}");
            assert!(!w.is_placed(o), "{case}");
        }
    }
}

/// When a conversation ends and a member out of the controlled creature's sight is set on its walking slot, the party
/// shall move it as `SetPosition` moves an object: the area of effect attached to it (a sustained aura) follows it there.
/// [`CCParty::CatchUpMembers` 0x006326C0: `CCObject::SetPosition(spot, 0)` at 0x006327DA; `OnPositionChanged`
/// 0x00697AE0, `MoveLinkedObjects` 0x006969F0]
#[test]
fn a_member_caught_up_after_a_conversation_brings_its_aura() {
    let (mut w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
    let member = f[0];
    let area = w.place(member).unwrap().area;
    let aura = crate::game::combat::contract_support::sphere_at(&mut w, area, 0.0, 3.0);
    w.place_mut(aura).unwrap().position = w.place(member).unwrap().position;
    w.aoe_mut(aura).unwrap().owner = member;
    crate::game::combat::aoe::carry_attached(&mut crate::game::Game::bare(&mut w), member);
    let leader = controlled(w.party_state());
    let want = would_be_of(&mut w, member, leader).expect("a walking slot");
    party_after_conversation(&mut crate::game::Game::bare(&mut w), &clear, &blocked);
    let at = w.place(member).unwrap().position;
    assert!(near(at, want), "{at:?}");
    assert_eq!(w.place(aura).unwrap().position, at, "the aura follows");
}
