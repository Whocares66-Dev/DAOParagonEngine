//! The attack's requirements on the target's melee rings, asked through a whole attack (the ground page's properties 1
//! and 4; the rings' own requirements are `ground_contract_tests/`'s): the approach's claim and its release.

use super::*;
use crate::game::combat::melee_ring::claimants;

/// If an approach finds no place on any of its target's rings, then the attack shall end the command with -5 at that
/// update. [ApproachMelee 0x007AA560; MeleeRing::StandPoint 0x007CBA90, every point refused with no walk grid]
#[test]
fn an_approach_with_no_place_on_the_targets_rings_ends_with_minus_five() {
    let (mut s, a, t) = fight_with_no_ground(FAR);
    attack(&mut s, a, t, HIT);
    until_ended(&mut s, a);
    assert_eq!(s.completes(a), [(ATTACK, NO_SPACE)]);
}

/// When an attack command ends by a clear, the attack shall immediately release the claim its approach made on the
/// target's rings. [Commands::EndShared 0x00746900; ReleaseMeleeRingClaim 0x006A3610]
#[test]
fn a_commands_end_releases_its_claim_on_the_targets_ring() {
    /// More rings than a creature has (`CreateMeleeRings` 0x006AC2A0: ring 0 and tables 125 to 133).
    const RINGS: usize = 10;
    let held = |s: &Stage, t: u32, a: u32| (0..RINGS).any(|ring| claimants(&s.w, t, ring).contains(&a));
    let (mut s, a, t) = fight(FAR);
    attack(&mut s, a, t, HIT);
    s.frames(2);
    assert!(held(&s, t, a), "the approach claims a place");
    s.cmd(a, CLEAR_ALL_COMMANDS, &[O(a), I(1)]);
    assert!(!held(&s, t, a), "released in the end");
}
