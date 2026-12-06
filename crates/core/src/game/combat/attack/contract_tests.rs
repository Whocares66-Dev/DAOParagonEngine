//! The attack's requirements (the combat page's part 5, properties 1 to 5; the ground page's 1 and 4; the commands
//! page's 8), each the description of the one test that checks it, a file a mechanism under `contract_tests/`: the
//! command's start, the scripts' COMMAND_PENDING, the swing's and the shot's run, the results and the clip, the impact
//! and the records, the lunge and the side attack, the line of sight, reach and personal space, and the turn. A test
//! makes and queues an Attack as a script does and runs the attacker's update as the app's performer runs it
//! ([`Stage::frame`]), or calls the step the command system calls (the swing's pending, a run's test, the turn, the
//! sight ray), and reads what a script, the host or the next step is given. The deathblow (property 12), its row of
//! table 102 and its sync place included, is one file of the combat page's: `contract_tests/deathblow.rs`.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table.
//!
//! # Components
//!
//! A sentence's subject is one of these, the module that holds the rule as the exe names it:
//!
//! - the attack command: `Commands::AttackStart` 0x00742FD0 and the sub-actions it queues (`CSSubActionHandler::Swing`
//!   0x007A87C0, `ShotPending` 0x007A6490, `AimWait`, `TurnToward` 0x007A51F0, the approach), with the creature's swing
//!   methods they call (`SignalAttackPending` 0x006A4000, `GetSwingResults` 0x006A40D0, `PlayAttackAnimationRow`
//!   0x006A41A0, `RaiseAttackImpact` 0x006A6080);
//! - the creature: `CCCreature`'s own answers (personal space 0x006A21A0, the strike point, reach);
//! - the area: `CCArea::LineOfSight` 0x0067C700 and the sight ray's hits (the world's; lodged here until its rollout);
//! - the placeable: `CCPlaceable`'s strike point and sight block, moved to
//!   world/objects/placeable/contract_tests/points.rs.
//!
//! The stage's attacker has the body of the carriers' own tests ([`Recorded`]): it stands on open ground, has a swing
//! clip of [`CLIP`] seconds with its impact event at [`IMPACT`] and a "Left" one at [`LEFT_IMPACT`], and takes a turn
//! whole.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. A merged result of 0 (two hands the table has no row for: a hit beside a backstab, a block beside a hit) plays
//!    nothing and the swing succeeds at once in the exe (`Swing` 0x007A8991, `JZ 0x007a8a7f`); the merge is a
//!    requirement (`the_hands_results_merge_into_the_one_the_clip_is_picked_by`), the stage's swing of such a pair is
//!    no test until its time and its command's end are measured against the exe's branch.
//! 2. The weapons' on-hit events after an impact (a result other than 0 and 3, `RaiseAttackImpact` 0x006A6080 from
//!    0x006A61A1) are the items' rule (`item_props::landed_blow`); only which hand's weapon they take is stated here.
//! 3. The swing's claim on the target's ring fits its stand point with a radius the caller gives (`swing_lunge`'s
//!    `RingFit`; the app passes 0.0), where the exe's `MeleeRingSpot` 0x006A8EE0 takes the attacker's own personal
//!    space (slot 39 at 0x006A8F47): the ground page's gap, on the rings' open list. The lunge's requirements give a
//!    fit that answers every point, where both agree.
//! 4. `swing::attack_impact` (one ATTACK_IMPACT a hand from a copy of the records, due now) has no caller but tests;
//!    a shot's impact is its projectile's (`CProjectile::RaiseAttackImpact` 0x007E87C0), the record part's.

use crate::game::combat::contract_support::*;

/// Where the scripted scenes' target stands from the attacker at the origin: 2 m along +x.
const TWO_AHEAD: Vec3 = Vec3::new(2.0, 0.0, 0.0);

/// An effect whose flags are `flags`, held by `o`.
fn hold_flags(w: &mut World, o: u32, flags: i32) {
    w.effects_mut(o).unwrap().push(EffectData {
        flags,
        ..EffectData::default()
    });
}

/// A placeable in `area` at `at` of health `health`.
fn placeable(w: &mut World, area: u32, at: Vec3, health: i32) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", area, at);
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = health;
    }
    p
}

mod impact;
mod lunge;
mod pending;
mod reach;
mod results;
mod run;
mod sight;
mod start;
mod turn;
