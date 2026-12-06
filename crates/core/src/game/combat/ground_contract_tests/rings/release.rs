//! The rings' requirements: the release, `CCCreature::ReleaseMeleeRingClaim` (0x006A3610) from the shared end of every
//! command (`Commands::EndShared` 0x00746900 at 0x00746A65), and what a ring keeps after it.

use super::*;
use crate::game::combat::melee_ring::claimants;
use crate::game::commands::{ATTACK, CommandData};

/// `attacker`'s command under way: an attack on `target` (its object 0).
fn attacking(world: &mut World, attacker: u32, target: u32) {
    world.orders_mut(attacker).unwrap().current = Some(CommandData {
        kind: ATTACK,
        objects: vec![target],
        ..Default::default()
    });
}

/// `attacker`'s attack on `target` ends (a clear: the shared end runs however a command ends).
fn end_attack(world: &mut World, attacker: u32, target: u32) {
    attacking(world, attacker, target);
    world.clear_all_commands(&crate::game::NoTables, attacker);
    assert!(world.orders(attacker).unwrap().current.is_none(), "the command ended");
}

/// When a creature's command ends, the creature shall immediately release its claims on every ring of the command's
/// object 0 and keep its claims on other targets and every other attacker's. [ReleaseMeleeRingClaim 0x006A3610:
/// 0x006A3628, 0x006A362D, 0x006A3633; MeleeRings::ReleaseClaim 0x007CC060: 0x007CC074..0x007CC0A7;
/// MeleeRing::ReleaseClaim 0x007CC000; ClearClaimMargin 0x007CB1C0; EndShared 0x00746900 at 0x00746A65]
#[test]
fn a_commands_end_releases_its_claim_on_that_targets_rings() {
    #[derive(Clone, Copy)]
    enum Ends {
        /// The attacker's attack on the target it claimed on.
        OnTheTarget,
        /// The attacker's attack on a dragon whose hand ring it claimed.
        OnADragon,
        /// Its attack on another target.
        OnAnother,
        /// Its attack on a placeable, then on an id naming no object.
        OnNoCreature,
        /// Another creature's attack on the target, that creature holding nothing there.
        AnotherHoldingNothing,
    }
    /// The claim on the target after the end.
    #[derive(Clone, Copy, PartialEq)]
    enum Claim {
        Released,
        Kept,
    }
    use Claim::*;
    // (case, whose command ends on what, the claim on the target after)
    let cases = [
        ("the claim on the command's target goes", Ends::OnTheTarget, Released),
        ("on every ring of that target", Ends::OnADragon, Released),
        ("a command on another target keeps it", Ends::OnAnother, Kept),
        ("a command on no creature releases nothing", Ends::OnNoCreature, Kept),
        ("another creature's end keeps it", Ends::AnotherHoldingNothing, Kept),
    ];
    for (case, ends, after) in cases {
        let kept = after == Kept;
        let mut world = World::default();
        let dragon = matches!(ends, Ends::OnADragon);
        let target = creature(&mut world, if dragon { HANDS } else { HUMAN }, Vec3::ZERO);
        if dragon {
            world.model_state_mut(target).unwrap().posed.crust_nodes =
                vec![(LEFT, xyz(3.0, 0.0, 0.0)), (RIGHT, xyz(-3.0, 0.0, 0.0))];
        }
        let a = creature(&mut world, HUMAN, xyz(8.0, 0.0, 0.0));
        let held = claim(&mut world, a, target).unwrap();
        let ring = if dragon { 1 } else { 0 };
        assert_eq!(holders(&world, target, ring), [a], "{case}");
        match ends {
            Ends::OnTheTarget | Ends::OnADragon => end_attack(&mut world, a, target),
            Ends::OnAnother => {
                let other = creature(&mut world, HUMAN, xyz(0.0, 20.0, 0.0));
                claim(&mut world, a, other).unwrap();
                end_attack(&mut world, a, other);
                assert!(
                    holders(&world, other, 0).is_empty(),
                    "{case}: its claim on the other goes"
                );
            }
            Ends::OnNoCreature => {
                let area = world.place(target).unwrap().area;
                let chest = world.add(ObjectType::Placeable, "p", "p", area, xyz(0.0, 10.0, 0.0));
                let missing = (1..u32::MAX).find(|id| world.get(*id).is_none()).unwrap();
                end_attack(&mut world, a, chest);
                end_attack(&mut world, a, missing);
            }
            Ends::AnotherHoldingNothing => {
                let b = creature(&mut world, HUMAN, xyz(-8.0, 0.0, 0.0));
                end_attack(&mut world, b, target);
            }
        }
        for r in 0..3 {
            let want = if kept && r == ring { vec![a] } else { vec![] };
            assert_eq!(holders(&world, target, r), want, "{case}: ring {r}");
        }
        if !kept && !dragon {
            let next = creature(&mut world, HUMAN, xyz(8.0, 0.0, 0.0));
            assert_eq!(
                claim(&mut world, next, target),
                Some(held),
                "{case}: its place is given again"
            );
        }
    }
    // Through a whole attack: the claim its approach made is released when the command ends by a clear.
    /// More rings than a creature has (`CreateMeleeRings` 0x006AC2A0: ring 0 and tables 125 to 133).
    const RINGS: usize = 10;
    let held = |s: &Stage, t: u32, a: u32| (0..RINGS).any(|ring| claimants(&s.w, t, ring).contains(&a));
    let (mut s, a, t) = fight(FAR);
    attack(&mut s, a, t, HIT);
    s.frames(2);
    assert!(held(&s, t, a), "a whole attack: the approach claims a place");
    s.cmd(a, CLEAR_ALL_COMMANDS, &[O(a), I(1)]);
    assert!(!held(&s, t, a), "a whole attack: released in the end");
}

/// When a target dies, its rings shall never release a claim on them; each stays until its attacker's command ends.
/// [MeleeRings::ReleaseClaim 0x007CC060, whose callers are EndShared's release 0x006A3610 and ClaimNearest 0x007CC5E5]
#[test]
fn a_targets_death_releases_no_claim() {
    let mut world = World::default();
    let target = creature(&mut world, HUMAN, Vec3::ZERO);
    let a = creature(&mut world, HUMAN, xyz(RING_FAR, 0.0, 0.0));
    claim(&mut world, a, target).unwrap();
    attacking(&mut world, a, target);
    world.set_dead_for_test(target, true);
    assert_eq!(holders(&world, target, 0), [a], "dead: the claim stays");
    world.clear_all_commands(&crate::game::NoTables, a);
    assert!(holders(&world, target, 0).is_empty(), "the command's end releases it");
}

/// After its last claimant is released, the melee ring shall keep its bodies and near-only places until the owner's
/// next refresh, so a claim made before then still meets them. [MeleeRings::ReleaseClaim 0x007CC060, calling
/// MeleeRing:: ReleaseClaim 0x007CC000 alone; RefreshMeleeRing 0x006AC510 at 0x006AC579; ClaimNearest 0x007CC5B0 at
/// 0x007CC5E5]
#[test]
fn a_ring_its_last_claimant_leaves_keeps_its_marks_until_the_owners_refresh() {
    // The bodies.
    let mut world = World::default();
    let owner = creature(&mut world, HUMAN, Vec3::ZERO);
    let a = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(0), RING_FAR));
    assert_eq!(place_of(claim(&mut world, a, owner).unwrap(), Vec2::ZERO), 0);
    let body = creature(
        &mut world,
        NARROW,
        at_bearing(Vec3::ZERO, middle(0), radius(HUMAN_SPACE)),
    );
    perceive(&mut world, owner, &[body]);
    refresh_open(&mut world, owner);
    assert_eq!(bodies_on(&world, owner, 0, 0), [body]);
    // Its own claim again: the release it makes first leaves the body, which holds 38 to 2.
    let again = claim(&mut world, a, owner).unwrap();
    assert_eq!(place_of(again, Vec2::ZERO), 37, "the claim meets the body");
    crate::game::combat::melee_ring::release_melee_ring_claim(&mut world, a, owner);
    assert!(holders(&world, owner, 0).is_empty());
    assert_eq!(bodies_on(&world, owner, 0, 0), [body], "kept until the refresh");
    refresh_open(&mut world, owner);
    assert!(bodies_on(&world, owner, 0, 0).is_empty(), "emptied by it");
    // The near-only places.
    let mut world = World::default();
    let owner = creature(&mut world, HUMAN, Vec3::ZERO);
    let a = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
    claim(&mut world, a, owner).unwrap();
    refresh(
        &mut world,
        owner,
        &RingWalls {
            ring_clear: &|_, _| false,
            wedge_clear: &|_| false,
            cell_height: &|_| 0.0,
        },
    );
    crate::game::combat::melee_ring::release_melee_ring_claim(&mut world, a, owner);
    let from_afar = given(&mut world, owner, 20, RING_FAR);
    assert_eq!(from_afar, None, "near-only all round until the refresh");
    refresh_open(&mut world, owner);
    assert_eq!(given(&mut world, owner, 20, RING_FAR), Some(20), "emptied by it");
}
