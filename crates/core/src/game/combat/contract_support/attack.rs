//! Attack stages, script answers and observations.

use super::{
    ATTACK, ATTACK_SWING, COMMAND_ATTACK, COMMAND_COMPLETE, EventData, F, FRAME_MS, Hand, I, O, Op, Recorded,
    SET_ATTACK_DURATION, SET_ATTACK_RESULT, Stage, Vec3, attack_impact, command_pending, command_result, impact, on,
    open_body,
};

/// Where the attacker stands: the middle of the open ground.
pub(crate) const HERE: Vec3 = Vec3::new(10.0, 10.0, 0.0);
/// A distance between two humans' centres from which a melee attacker strikes without a step: inside the ring's stand
/// distance (the target's space 0.35 + 1.2, plus the attacker's 0.35: `MeleeRing::Claim` 0x007CC2B0) and within both
/// spaces and 1.2 m (`InMeleeReach` 0x006A3D00).
pub(crate) const CLOSE: f32 = 1.8;
/// A distance out of a melee attacker's reach.
pub(crate) const FAR: f32 = 6.0;
/// The swing clip's length, the time of its impact event and of its "Left" impact event, seconds.
pub(crate) const CLIP: f32 = 2.0;
pub(crate) const IMPACT: f32 = 1.0;
pub(crate) const LEFT_IMPACT: f32 = 0.5;
/// The clip less its blend, a fifth of it (`Animation::BlendLength` with the code -2.0, in `CCCreature::
/// PlayAttackAnimationRow` 0x006A41A0).
pub(crate) const SWING: f32 = CLIP - CLIP / 5.0;
/// The scripts' attack duration in a test that sets one.
pub(crate) const DURATION: f32 = 1.25;
/// A hit, as the scripts' COMBAT_RESULT_HIT.
pub(crate) const HIT: i32 = 1;
/// The id of the clip's attack-impact event (`CCCreature::OnAnimationEvent` 0x006C0BF0, its case for id 1), and of
/// its impact-reaction event (its case for id 2).
pub(crate) const EVENT_ATTACK_IMPACT: u32 = 1;
pub(crate) const EVENT_ATTACK_IMPACT_REACTION: u32 = 2;
/// The time of the reaction event in a test's clip that has one, seconds.
pub(crate) const REACTION: f32 = 0.5;
/// The most frames a test waits for a stage of the attack.
pub(crate) const MOST_FRAMES: usize = 100;

/// A body at `here` facing +x, with the swing clip and its marks.
pub(crate) fn body(here: Vec3) -> Recorded {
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
pub(crate) fn fight(away: f32) -> (Stage, u32, u32) {
    let (mut s, attacker, target) = fight_with_no_ground(away);
    s.give_open_ground();
    (s, attacker, target)
}

/// [`fight`] in an area with no walk grid.
pub(crate) fn fight_with_no_ground(away: f32) -> (Stage, u32, u32) {
    let mut s = Stage::new();
    s.data = Some(&crate::world::game::HUMAN_SPACES);
    let attacker = s.creature(HERE);
    let target = s.creature(HERE + Vec3::X * away);
    s.fighters.insert(attacker, body(HERE));
    s.show(attacker);
    (s, attacker, target)
}

/// `AddCommand(attacker, CommandAttack(target, forced))`.
pub(crate) fn attack(s: &mut Stage, attacker: u32, target: u32, forced: i32) {
    let command = s.cmd(attacker, COMMAND_ATTACK, &[O(target), I(forced)]).remove(0);
    s.give(attacker, &command);
}

/// `SetAttackResult(OBJECT_SELF, main, an impact effect, off, an impact effect)`.
pub(crate) fn set_results(main: i32, off: i32) -> Vec<Op> {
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
pub(crate) fn set_duration(seconds: f32) -> Vec<Op> {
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
pub(crate) fn answers(s: &mut Stage, attacker: u32, main: i32, off: i32) {
    let mut ops = set_results(main, off);
    ops.extend(command_result(1));
    s.listen(attacker, on(command_pending::KIND, ops));
}

/// Frames until the attacker's swing clip has begun: the seconds at which it began.
pub(crate) fn until_swing(s: &mut Stage, attacker: u32) -> f32 {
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
pub(crate) fn until(s: &mut Stage, since: f32, seconds: f32) {
    while s.now < since + seconds {
        s.frame(FRAME_MS);
    }
}

/// Frames until the attacker's Attack is its previous command: the seconds at which it was.
pub(crate) fn until_ended(s: &mut Stage, attacker: u32) -> f32 {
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
pub(crate) fn impacts(s: &mut Stage) -> Vec<(u32, EventData)> {
    let mut events = s.queued();
    events.retain(|(_, e)| e.kind == attack_impact::KIND);
    events
}

/// The result of the one COMMAND_COMPLETE the attacker's script has had, the queue drained first.
pub(crate) fn result_heard(s: &mut Stage, attacker: u32) -> i32 {
    s.drain();
    assert_eq!(s.ran(attacker, COMMAND_COMPLETE), 1);
    s.seen(attacker, &COMMAND_COMPLETE.to_string())
}

/// The attacker's two hands' records.
pub(crate) fn hands(s: &Stage, attacker: u32) -> [Hand; 2] {
    s.w.creature_data(attacker).attack.hands
}
