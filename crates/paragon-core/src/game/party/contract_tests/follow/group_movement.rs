//! Group move destinations and staggered starts.

use super::*;
use crate::game::effects::EffectData;
use crate::game::effects::FLAG_DISABLE_INPUT;
use crate::game::party::selection::selection;

/// Each group mover's start is put off this much more, milliseconds (0x006389F0).
const STAGGER_MS: i32 = 300;

/// script.ldf's `EFFECT_FLAG_DISABLE_MOVEMENT`.
const DISABLE_MOVEMENT: i32 = 1;

/// Gives `o` an effect with these flags (`GetEffectsFlags` 0x00A64740 ORs them in).
fn disable(w: &mut World, o: u32, flags: i32) {
    w.effects_mut(o).unwrap().push(EffectData {
        flags,
        ..EffectData::default()
    });
}

/// The start delay a creature's first queued command keeps, if any (`MoveToLocation`'s int 0).
fn delay_of(w: &World, o: u32) -> Option<i32> {
    w.orders(o).unwrap().commands.front().map(|c| c.ints[MOVE_DELAY])
}

/// When the player orders a group move to a point, the party shall immediately order the controlled creature to the
/// point, the player's, run as asked, with no start delay, its only order. [MoveGroupTo 0x006389F0: 0x00638A48,
/// 0x00638A53]
#[test]
fn a_group_move_sends_the_controlled_creature_to_the_point() {
    // (case, the world, the point, run)
    #[rustfmt::skip]
    let cases: [(&str, fn() -> World, Vec3, bool); 4] = [
        ("run, only it selected", || party(2, Vec3::new(0.0, -100.0, 0.0)).0, Vec3::new(0.0, 10.0, 0.0), true),
        ("walked, all selected", || group(2, BEHIND).0, Vec3::new(4.0, 10.0, 0.0), false),
        (
            "its input disabled",
            || {
                let (mut w, _) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                w
            },
            Vec3::new(0.0, 10.0, 0.0),
            true,
        ),
        (
            "the party holding",
            || {
                let (mut w, _) = group(1, BEHIND);
                w.party_state_mut().hold = true;
                w
            },
            Vec3::new(10.0, 10.0, 0.0),
            true,
        ),
    ];
    for (case, make, point, run) in cases {
        let mut w = make();
        let hero = w.hero();
        group_move(&mut commands(&mut w).game, point, run, None);
        let orders = queued(&w, hero);
        assert_eq!(orders.len(), 1, "{case}");
        let c = &orders[0];
        assert_eq!(c.location.unwrap().position, point, "{case}");
        assert!(c.flag(FLAG_PLAYER), "{case}");
        assert_eq!((c.flag(FLAG_RUN), c.ints[0]), (run, i32::from(run)), "{case}");
        assert_eq!(c.ints[MOVE_DELAY], 0, "{case}");
    }
    // Holding, a selected member is moved all the same.
    let (mut w, f) = group(1, BEHIND);
    w.party_state_mut().hold = true;
    group_move(&mut commands(&mut w).game, Vec3::new(10.0, 10.0, 0.0), true, None);
    assert_eq!(goal(&w, f[0]).map(|g| g.0), Some(MOVE_TO_LOCATION));
    // Only the controlled creature selected: nobody else is ordered.
    let (mut w, f) = party(2, Vec3::new(0.0, -100.0, 0.0));
    group_move(&mut commands(&mut w).game, Vec3::new(0.0, 10.0, 0.0), true, None);
    assert_eq!((goal(&w, f[0]), goal(&w, f[1])), (None, None));
}

/// When the player orders a group move, the party shall immediately order each other selected mover to its walking slot
/// about the point, turned by the way to it, at its height, to within 1e-4 m. [MoveGroupTo 0x006389F0: 0x00638A86,
/// 0x00638A9F, 0x00638B4B-0x00638BDE]
#[test]
fn a_group_move_sends_each_mover_to_its_slot_about_the_point() {
    fn from(at: Vec3, orientation: Vec3) -> (World, Vec<u32>) {
        let (mut w, f) = group(1, BEHIND);
        let h = w.hero();
        put(&mut w, h, at);
        w.place_mut(h).unwrap().orientation = orientation;
        (w, f)
    }
    // (case, the world, the point, the follower asked about, its spot)
    let cases: [(&str, fn() -> (World, Vec<u32>), Vec3, usize, Vec3); 7] = [
        (
            "along +x, at the point's height",
            || group(1, BEHIND),
            Vec3::new(10.0, 0.0, 2.0),
            0,
            Vec3::new(9.0, 1.5, 2.0),
        ),
        (
            "along +y, slot 1",
            || group(2, BEHIND),
            Vec3::new(0.0, 12.0, 0.0),
            1,
            Vec3::new(1.5, 11.0, 0.0),
        ),
        (
            "at a right angle: the sides kept",
            || group(1, BEHIND),
            Vec3::new(5.0, 0.0, 0.0),
            0,
            Vec3::new(4.0, 1.5, 0.0),
        ),
        (
            "behind: the sides swapped first",
            || group(1, BEHIND),
            Vec3::new(0.0, -10.0, 0.0),
            0,
            Vec3::new(-1.5, -9.0, 0.0),
        ),
        (
            "a way of 1 mm or less: east, behind it facing -x",
            || from(Vec3::new(5.0, 5.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)),
            Vec3::new(5.0, 5.0005, 0.0),
            0,
            Vec3::new(4.0, 3.5005, 0.0),
        ),
        (
            "its own spot: its orientation -x",
            || from(Vec3::new(5.0, 5.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)),
            Vec3::new(5.0, 5.0, 0.0),
            0,
            Vec3::new(6.0, 3.5, 0.0),
        ),
        (
            "its own spot, from (3, 0): the sides kept",
            || from(Vec3::new(3.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
            Vec3::new(3.0, 0.0, 0.0),
            0,
            Vec3::new(1.5, -1.0, 0.0),
        ),
    ];
    for (case, make, point, i, want) in cases {
        let (mut w, f) = make();
        group_move(&mut commands(&mut w).game, point, true, None);
        let (kind, spot, _) = goal(&w, f[i]).expect(case);
        assert_eq!(kind, MOVE_TO_LOCATION, "{case}");
        assert!(near(spot, want), "{case}: {spot:?}");
        let c = w.orders(f[i]).unwrap().commands.front().unwrap().clone();
        assert!(
            c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN),
            "{case}: the player's, run as asked"
        );
        assert_eq!(c.floats.first(), Some(&0.0), "{case}: distance 0");
    }
    // On the free ground toward the point, the ground asked once a mover.
    let (mut w, f) = group(2, BEHIND);
    let point = Vec3::new(0.0, 10.0, 0.0);
    let asked = std::cell::RefCell::new(Vec::new());
    let ground = |_: Option<&crate::ai::pathfinding::grid::WalkGrid>, spot: Vec3, toward: Vec3| {
        asked.borrow_mut().push((spot, toward));
        (spot.x < 0.0).then_some(Vec3::new(-0.5, 9.5, 0.0))
    };
    group_move(&mut commands(&mut w).game, point, true, Some(&ground));
    assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::new(-0.5, 9.5, 0.0));
    assert!(near(
        goal(&w, f[1]).unwrap().1,
        Vec3::new(WALKING[1].0, 10.0 + WALKING[1].1, 0.0)
    ));
    assert!(asked.borrow().iter().all(|&(_, toward)| toward == point));
    assert_eq!(asked.borrow().len(), 2);
}

/// When the player orders a group move, the party shall immediately put each mover's start off min(slot + 1, movers) x
/// 300 ms, a fifth while the controlled creature fights; an effect-held one is no mover. [MoveGroupTo 0x006389F0:
/// 0x00638AD5, 0x00638B0D, 0x00638C83-0x00638CB7]
#[test]
fn a_group_moves_starts_are_put_off_by_slot() {
    // (case, the world, the start delays of the followers in order, none for no order; whether the controlled creature
    // is ordered)
    let cases: [(&str, fn() -> (World, Vec<u32>), &[Option<i32>], bool); 8] = [
        (
            "three movers",
            || group(3, BEHIND),
            &[Some(STAGGER_MS), Some(2 * STAGGER_MS), Some(3 * STAGGER_MS)],
            true,
        ),
        (
            "the third alone selected",
            || {
                let (mut w, f) = group(3, BEHIND);
                let h = w.hero();
                crate::game::party::selection::set_selection_list(&mut w, &[h, f[2]], true);
                (w, f)
            },
            &[None, None, Some(2 * STAGGER_MS)],
            true,
        ),
        (
            "a follower fighting: the whole",
            || {
                let (mut w, f) = group(1, BEHIND);
                set_combat(&mut w, f[0], CombatState::InCombat);
                (w, f)
            },
            &[Some(STAGGER_MS)],
            true,
        ),
        (
            "the controlled creature fighting: a fifth",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                set_combat(&mut w, h, CombatState::InCombat);
                (w, f)
            },
            &[Some(STAGGER_MS / 5)],
            true,
        ),
        (
            "two held by their effects",
            || {
                let (mut w, f) = group(3, BEHIND);
                let h = w.hero();
                disable(&mut w, f[0], DISABLE_MOVEMENT);
                disable(&mut w, f[1], FLAG_DISABLE_INPUT);
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[None, None, Some(STAGGER_MS)],
            true,
        ),
        (
            "the controlled creature's input disabled",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[Some(STAGGER_MS)],
            true,
        ),
        (
            "no mover left: its movement and the follower's input",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, DISABLE_MOVEMENT);
                disable(&mut w, f[0], FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[None],
            false,
        ),
        (
            "no mover left: both inputs",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                disable(&mut w, f[0], FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[None],
            false,
        ),
    ];
    for (case, make, delays, ordered) in cases {
        let (mut w, f) = make();
        let hero = w.hero();
        group_move(&mut commands(&mut w).game, Vec3::new(0.0, 10.0, 0.0), true, None);
        let got: Vec<Option<i32>> = f.iter().map(|&o| delay_of(&w, o)).collect();
        assert_eq!(got, delays, "{case}");
        assert_eq!(goal(&w, hero).is_some(), ordered, "{case}: the controlled creature");
    }
}

/// When the controlled creature is farther on the ground from a group move's point than the movers' last, the party
/// shall immediately put every mover's start off 300 ms more (a fifth in a fight). [MoveGroupTo 0x006389F0: 0x00638B0D]
#[test]
fn a_group_moves_starts_wait_for_a_controlled_creature_farther_off() {
    // (case, the world, the start delays of the followers in order)
    let cases: [(&str, fn() -> (World, Vec<u32>), &[Option<i32>]); 5] = [
        (
            "farther than the movers' last",
            || group(2, Vec3::new(0.0, 9.0, 0.0)),
            &[Some(2 * STAGGER_MS), Some(3 * STAGGER_MS)],
        ),
        (
            "as far: nothing more",
            || group(1, Vec3::new(0.0, 20.0, 0.0)),
            &[Some(STAGGER_MS)],
        ),
        (
            "as far on the ground, 50 m apart in height",
            || {
                let (mut w, f) = group(1, Vec3::new(0.0, 20.0, 0.0));
                let h = w.hero();
                put(&mut w, h, Vec3::new(0.0, 0.0, -50.0));
                (w, f)
            },
            &[Some(STAGGER_MS)],
        ),
        (
            "the movers' last is the selection's last",
            || {
                let (mut w, f) = group(2, Vec3::new(0.0, 8.0, 0.0));
                put(&mut w, f[1], Vec3::new(0.0, -5.0, 0.0));
                assert_eq!(selection(&w).last(), Some(&f[1]));
                (w, f)
            },
            &[Some(STAGGER_MS), Some(2 * STAGGER_MS)],
        ),
        (
            "farther, fighting: a fifth",
            || {
                let (mut w, f) = group(2, Vec3::new(0.0, 2.0, 0.0));
                let h = w.hero();
                set_combat(&mut w, h, CombatState::InCombat);
                (w, f)
            },
            &[Some(2 * STAGGER_MS / 5), Some(3 * STAGGER_MS / 5)],
        ),
    ];
    for (case, make, delays) in cases {
        let (mut w, f) = make();
        group_move(&mut commands(&mut w).game, Vec3::new(0.0, 10.0, 0.0), true, None);
        let got: Vec<Option<i32>> = f.iter().map(|&o| delay_of(&w, o)).collect();
        assert_eq!(got, delays, "{case}");
    }
}
