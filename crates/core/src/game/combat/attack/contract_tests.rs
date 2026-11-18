//! The attack's requirements (the combat page's part 5, properties 1 to 5 and 12; the ground page's 1 and 4; the
//! commands page's 8), each the description of the one test that checks it, a file a mechanism under `contract_tests/`:
//! the command's start, the scripts' COMMAND_PENDING, the swing's and the shot's run, the results and the clip, the
//! impact and the records, the lunge and the side attack, the line of sight, reach and personal space, the turn, and
//! the deathblow. A test makes and queues an Attack as a script does and runs the attacker's update as the app's
//! performer runs it ([`Stage::frame`]), or calls the step the command system calls (the swing's pending, a run's test,
//! the turn, the sight ray, the deathblow's choice), and reads what a script, the host or the next step is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table.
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
//! 5. The Partsbased column of a deathblow's key is 1 with the gore option, whose byte (0x00838210) the reading names
//!    no option for; the key's matching is a requirement with the gore given, the option behind it is not.

use crate::game::carrier::recorded::Recorded;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::attack::swing::FLAG_SWING_DISABLED;
use crate::game::combat::attack::tests_support::{KIT, armed, command_result, impact};
use crate::game::combat::attack::{ATTACK_IMPACT, COMMAND_PENDING, FAILED, RESULT_DEATHBLOW, RESULT_MISS};
use crate::game::commands::contract_tests::{FRAME_MS, Stage, on, open_body};
use crate::game::commands::{ATTACK, CLEARED, COMMAND_COMPLETE, SUCCESSFUL};
use crate::game::swing::{ATTACK_SWING, NO_SPACE};
use crate::math::Vec3;
use crate::scripting::commands::names::{CLEAR_ALL_COMMANDS, COMMAND_ATTACK, SET_ATTACK_DURATION, SET_ATTACK_RESULT};
use crate::scripting::events::EventData;
use crate::scripting::machine::Op;
use crate::scripting::value::Value;
use crate::test_support::{ANY, Tables, set_health};
use Value::{Float as F, Int as I, Object as O};

/// Where the attacker stands: the middle of the open ground.
const HERE: Vec3 = Vec3::new(10.0, 10.0, 0.0);
/// A distance between two humans' centres from which a melee attacker strikes without a step: inside the ring's stand
/// distance (the target's space 0.35 + 1.2, plus the attacker's 0.35: `MeleeRing::Claim` 0x007CC2B0) and within both
/// spaces and 1.2 m (`InMeleeReach` 0x006A3D00).
const CLOSE: f32 = 1.8;
/// A distance out of a melee attacker's reach.
const FAR: f32 = 6.0;
/// The swing clip's length, the time of its impact event and of its "Left" impact event, seconds.
const CLIP: f32 = 2.0;
const IMPACT: f32 = 1.0;
const LEFT_IMPACT: f32 = 0.5;
/// The clip less its blend, a fifth of it (`Animation::BlendLength` with the code -2.0, in `CCCreature::
/// PlayAttackAnimationRow` 0x006A41A0).
const SWING: f32 = CLIP - CLIP / 5.0;
/// The scripts' attack duration in a test that sets one.
const DURATION: f32 = 1.25;
/// A hit, as the scripts' COMBAT_RESULT_HIT.
const HIT: i32 = 1;
/// The id of the clip's attack-impact event (`CCCreature::OnAnimationEvent` 0x006C0BF0, its case for id 1), and of
/// its impact-reaction event (its case for id 2).
const EVENT_ATTACK_IMPACT: u32 = 1;
const EVENT_ATTACK_IMPACT_REACTION: u32 = 2;
/// The time of the reaction event in a test's clip that has one, seconds.
const REACTION: f32 = 0.5;
/// The most frames a test waits for a stage of the attack.
const MOST_FRAMES: usize = 100;

/// A body at `here` facing +x, with the swing clip and its marks.
fn body(here: Vec3) -> Recorded {
    let mut body = open_body(here);
    body.clips.insert(ATTACK_SWING, CLIP);
    body.marks.insert(
        ATTACK_SWING,
        vec![
            (IMPACT, EVENT_ATTACK_IMPACT, ""),
            (LEFT_IMPACT, EVENT_ATTACK_IMPACT, "Left"),
        ],
    );
    body
}

/// A stage with an attacker at [`HERE`] facing its target, `away` metres along +x, every creature's personal space a
/// human's. The attacker is shown, so it hears its swing clip's events.
fn fight(away: f32) -> (Stage, u32, u32) {
    let (mut s, attacker, target) = fight_with_no_ground(away);
    s.give_open_ground();
    (s, attacker, target)
}

/// [`fight`] in an area with no walk grid.
fn fight_with_no_ground(away: f32) -> (Stage, u32, u32) {
    let mut s = Stage::new();
    s.data = Some(&crate::world::game::HUMAN_SPACES);
    let attacker = s.creature(HERE);
    let target = s.creature(HERE + Vec3::X * away);
    s.fighters.insert(attacker, body(HERE));
    s.show(attacker);
    (s, attacker, target)
}

/// `AddCommand(attacker, CommandAttack(target, forced))`.
fn attack(s: &mut Stage, attacker: u32, target: u32, forced: i32) {
    let command = s.cmd(attacker, COMMAND_ATTACK, &[O(target), I(forced)]).remove(0);
    s.give(attacker, &command);
}

/// `SetAttackResult(OBJECT_SELF, main, an impact effect, off, an impact effect)`.
fn set_results(main: i32, off: i32) -> Vec<Op> {
    let mut ops = impact(9.0);
    ops.push(Op::Const(I(off)));
    ops.extend(impact(5.0));
    ops.push(Op::Const(I(main)));
    ops.push(Op::SelfObject);
    ops.push(Op::Action {
        command: SET_ATTACK_RESULT,
        args: 5,
    });
    ops
}

/// `SetAttackDuration(OBJECT_SELF, seconds)`.
fn set_duration(seconds: f32) -> Vec<Op> {
    vec![
        Op::Const(F(seconds)),
        Op::SelfObject,
        Op::Action {
            command: SET_ATTACK_DURATION,
            args: 2,
        },
    ]
}

/// The attacker's script answers COMMAND_PENDING with the two hands' results and the command result 1.
fn answers(s: &mut Stage, attacker: u32, main: i32, off: i32) {
    let mut ops = set_results(main, off);
    ops.extend(command_result(1));
    s.listen(attacker, on(COMMAND_PENDING, ops));
}

/// Frames until the attacker's swing clip has begun: the seconds at which it began.
fn until_swing(s: &mut Stage, attacker: u32) -> f32 {
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if !s.fighters[&attacker].played.is_empty() {
            return s.now;
        }
    }
    let body = &s.fighters[&attacker];
    panic!("no swing began: {:?} {:?}", body.asked, body.lines);
}

/// Frames until `seconds` after `since`.
fn until(s: &mut Stage, since: f32, seconds: f32) {
    while s.now < since + seconds {
        s.frame(FRAME_MS);
    }
}

/// Frames until the attacker's Attack is its previous command: the seconds at which it was.
fn until_ended(s: &mut Stage, attacker: u32) -> f32 {
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if s.current(attacker) == 0 && s.previous(attacker) == ATTACK {
            return s.now;
        }
    }
    let body = &s.fighters[&attacker];
    panic!("the attack never ended: {:?} {:?}", body.asked, body.lines);
}

/// The ATTACK_IMPACT events queued, taken off the queue: to whom, and the event.
fn impacts(s: &mut Stage) -> Vec<(u32, EventData)> {
    let mut events = s.queued();
    events.retain(|(_, e)| e.kind == ATTACK_IMPACT);
    events
}

/// The result of the one COMMAND_COMPLETE the attacker's script has had, the queue drained first.
fn result_heard(s: &mut Stage, attacker: u32) -> i32 {
    s.drain();
    assert_eq!(s.ran(attacker, COMMAND_COMPLETE), 1);
    s.seen(attacker, &COMMAND_COMPLETE.to_string())
}

/// The attacker's two hands' records.
fn hands(s: &Stage, attacker: u32) -> [Hand; 2] {
    s.w.get(attacker).unwrap().creature.attack.hands
}

mod deathblow;
mod impact;
mod lunge;
mod pending;
mod reach;
mod results;
mod ring;
mod run;
mod sight;
mod start;
mod turn;
