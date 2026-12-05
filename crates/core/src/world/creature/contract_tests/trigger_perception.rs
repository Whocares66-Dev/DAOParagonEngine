//! The creature's requirements: the scripts' TriggerPerception (166), a perceiver made to perceive another at once
//! (`ScriptCommand::TRIGGERPERCEPTION` 0x0065A7B0, `CCCreature::TriggerPerception` 0x006B32A0, `CanPerceive`
//! 0x006A2BB0).

use super::*;
use crate::scripting::commands::names::TRIGGER_PERCEPTION;

/// The perceiver's perception range in these tests, in metres.
const RANGE: f32 = 20.0;
/// A group the default matrix makes hostile to the perceiver's (0).
const HOSTILE: i32 = 1;

/// TriggerPerception(perceiver, other) run by the perceiver: its answer.
fn trigger(w: &mut World, perceiver: u32, other: u32) -> i32 {
    int(w, perceiver, TRIGGER_PERCEPTION, &[O(perceiver), O(other)])
}

/// Whether TriggerPerception takes the other in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Taken,
    Refused,
}

/// A row's change to the pair (perceiver, other) in `area`: the two objects the call is then given.
type Change = fn(&mut World, u32, u32, u32) -> (u32, u32);

fn as_made(_: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    (a, b)
}
fn high_above(w: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    w.place_mut(b).unwrap().position = Vec3::new(59.0, 0.0, 200.0);
    (a, b)
}
fn sixty_on_the_ground(w: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    w.place_mut(b).unwrap().position = Vec3::new(36.0, 48.0, 0.0);
    (a, b)
}
fn itself(_: &mut World, a: u32, _: u32, _: u32) -> (u32, u32) {
    (a, a)
}
fn perceiver_dead(w: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    set(w, a, HEALTH, CURRENT, 0.0);
    (a, b)
}
fn other_dead(w: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    set(w, b, HEALTH, CURRENT, 0.0);
    (a, b)
}
fn other_inactive(w: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    w.activity_mut(b).unwrap().active = false;
    (a, b)
}
fn other_elsewhere(w: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(b, elsewhere);
    (a, b)
}
fn other_a_placeable(w: &mut World, a: u32, _: u32, area: u32) -> (u32, u32) {
    (a, placeable(w, area, Vec3::new(1.0, 0.0, 0.0)))
}
fn both_in_no_area(w: &mut World, a: u32, b: u32, _: u32) -> (u32, u32) {
    for c in [a, b] {
        w.put_in_area(c, OBJECT_INVALID);
    }
    (a, b)
}
fn both_in_a_placeables_id(w: &mut World, a: u32, b: u32, area: u32) -> (u32, u32) {
    let chest = placeable(w, area, Vec3::ZERO);
    for c in [a, b] {
        w.put_in_area(c, chest);
    }
    (a, b)
}
fn perceiver_a_placeable(w: &mut World, _: u32, b: u32, area: u32) -> (u32, u32) {
    (placeable(w, area, Vec3::ZERO), b)
}
fn no_perceiver(_: &mut World, _: u32, b: u32, _: u32) -> (u32, u32) {
    (OBJECT_INVALID, b)
}

/// When a script calls TriggerPerception on one the creature may perceive and does not, perception shall immediately
/// take it in, queue APPEAR and answer 1; in a refused row, answer 0 alone. [ScriptCommand::TRIGGERPERCEPTION
/// 0x0065A7B0: no creature 0x0065A7FC, its room 0x0065A827; TriggerPerception 0x006B32A0: itself 0x006B32B5;
/// CanPerceive 0x006A2BB0: no area 0x006A2BB9, the other's kind and area 0x006A2BDD-0x006A2BF2, dead
/// 0x006A2C14-0x006A2C42, inactive 0x006A2C32, under 60.0 by Distance2D 0x006A2C8D; no sight asked]
#[test]
fn trigger_perception_takes_the_other_in_at_once() {
    use Answer::*;
    // (case, the change, the answer): a hostile 40 m off, past the perceiver's range.
    const CASES: [(&str, Change, Answer); 13] = [
        ("past its range, within 60 m", as_made, Taken),
        ("59 m on the ground, 200 m above", high_above, Taken),
        ("60 m on the ground", sixty_on_the_ground, Refused),
        ("the perceiver itself", itself, Refused),
        ("a dead perceiver", perceiver_dead, Refused),
        ("a dead other", other_dead, Refused),
        ("an inactive other", other_inactive, Refused),
        ("the other in another area", other_elsewhere, Refused),
        ("the other a placeable", other_a_placeable, Refused),
        ("both in no area", both_in_no_area, Refused),
        ("both in a placeable's id", both_in_a_placeables_id, Refused),
        ("a perceiver that is a placeable", perceiver_a_placeable, Refused),
        ("no perceiver", no_perceiver, Refused),
    ];
    for (name, change, answer) in CASES {
        let (mut w, area) = world();
        let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(40.0, 0.0, 0.0), RANGE);
        let (a, b) = change(&mut w, me, foe, area);
        told(&mut w, a);
        let caller = if w.get(a).is_some() { a } else { me };
        let got = int(&mut w, caller, TRIGGER_PERCEPTION, &[O(a), O(b)]);
        assert_eq!(got, i32::from(answer == Taken), "{name}");
        if answer == Taken {
            assert!(perceives(&mut w, a, b), "{name}");
            assert_eq!(told(&mut w, a), [(APPEAR, b, vec![1, 0, 0, 0])], "{name}");
        } else {
            assert!(w.creature(a).is_none_or(|c| !c.perception.perceives(b)), "{name}");
            assert!(told(&mut w, a).iter().all(|e| e.0 != APPEAR), "{name}");
        }
    }
}

/// When a script calls TriggerPerception for one already perceived, perception shall immediately answer 0 and queue
/// nothing; the next update keeps it within 60 m, though past the range. [TriggerPerception 0x006B32A0 through
/// AddPerceived 0x006B3240, 0x008704D0; IsStillPerceived 0x006A8D60]
#[test]
fn trigger_perception_of_one_perceived_answers_0() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(40.0, 0.0, 0.0), RANGE);
    assert_eq!(trigger(&mut w, me, foe), 1);
    told(&mut w, me);
    assert_eq!(trigger(&mut w, me, foe), 0);
    assert!(told(&mut w, me).is_empty());
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(perceives(&mut w, me, foe));
    assert!(told(&mut w, me).iter().all(|e| e.0 != DISAPPEAR));
}

/// When a script calls TriggerPerception, perception shall immediately take the first argument as the perceiver and the
/// second as the one it perceives. [ScriptCommand::TRIGGERPERCEPTION 0x0065A7B0: the pops 0x0065A7BD, 0x0065A7DC]
#[test]
fn trigger_perception_takes_the_perceiver_first() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(10.0, 0.0, 0.0), RANGE);
    assert_eq!(trigger(&mut w, foe, me), 1);
    assert!(perceives(&mut w, foe, me) && !perceives(&mut w, me, foe));
    assert_eq!(told(&mut w, foe), [(APPEAR, me, vec![1, 0, 0, 0])]);
}

/// TriggerPerception run in a script with `args` (the first on top) and `data` as the install's: the stack it leaves,
/// or none where the script aborted.
fn run(w: &mut World, data: Option<&dyn crate::world::game::Data>, args: &[Value]) -> Option<Vec<Value>> {
    use crate::scripting::machine::{Machine, Op, Script};
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: TRIGGER_PERCEPTION,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data;
    machine.run(&script, &mut f).ok()?;
    Some(machine.stack().to_vec())
}

/// If a script calls TriggerPerception with an argument that is no object, then perception shall immediately take no
/// one in, the script aborted. [ScriptCommand::TRIGGERPERCEPTION 0x0065A7B0: a failed pop returns -0x27F, 0x0065A7C6]
#[test]
fn trigger_perception_without_an_object_aborts() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(10.0, 0.0, 0.0), RANGE);
    for args in [[I(5), O(foe)], [O(me), I(5)]] {
        assert!(run(&mut w, None, &args).is_none(), "{args:?}");
    }
    assert!(!perceives(&mut w, me, foe));
    assert!(told(&mut w, me).is_empty());
}

/// When a script calls TriggerPerception and the perceiver's room is not found or does not see the other's, perception
/// shall answer 0 and queue nothing; with rooms that see, 1. [ScriptCommand::TRIGGERPERCEPTION 0x0065A7B0: GetRoomById
/// 0x0067B430 at 0x0065A827]
#[test]
fn trigger_perception_needs_the_perceivers_room_to_see() {
    use Answer::*;
    // (case, the rooms as the install gives them, the answer)
    const CASES: [(&str, RoomsSee, Answer); 2] = [
        ("rooms that do not see", RoomsSee(false), Refused),
        ("rooms that see", RoomsSee(true), Taken),
    ];
    for (case, rooms, answer) in CASES {
        let (mut w, area) = world();
        let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(10.0, 0.0, 0.0), RANGE);
        let got = run(&mut w, Some(&rooms), &[O(me), O(foe)]);
        assert_eq!(got, Some(vec![I(i32::from(answer == Taken))]), "{case}");
        assert_eq!(perceives(&mut w, me, foe), answer == Taken, "{case}");
        assert_eq!(told(&mut w, me).is_empty(), answer == Refused, "{case}");
    }
}

/// When a script calls TriggerPerception on a stealthed hostile, perception shall queue APPEAR (int 1 = 1) and answer 1
/// at each call, never taking it in; a stealthed friend it takes in. [TriggerPerception 0x006B32A0 to AddPerceived
/// 0x006B3240, the insert skipped at 0x006B324D; IsStealthedHostileTo 0x006A44D0]
#[test]
fn trigger_perception_announces_a_stealthed_hostile_without_taking_it_in() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(40.0, 0.0, 0.0), RANGE);
    template_field(&mut w, foe, "creature.concealment.stealth_mode", 1);
    for call in ["first", "again"] {
        assert_eq!(trigger(&mut w, me, foe), 1, "{call}");
        assert_eq!(told(&mut w, me), [(APPEAR, foe, vec![1, 1, 0, 0])], "{call}");
        assert!(!perceives(&mut w, me, foe), "{call}");
    }
    let (mut w, area) = world();
    let (me, friend) = perceiver_and(&mut w, area, 0, Vec3::new(40.0, 0.0, 0.0), RANGE);
    template_field(&mut w, friend, "creature.concealment.stealth_mode", 1);
    assert_eq!(trigger(&mut w, me, friend), 1);
    assert!(perceives(&mut w, me, friend));
}

/// Whether the other is in its set after the call.
#[derive(Clone, Copy, PartialEq)]
enum Set {
    In,
    Out,
}

/// When an active party member is made to perceive a creature by TriggerPerception, perception shall immediately mark
/// it seen by the party, a stealthed hostile it does not take in as well. [AddPerceived 0x006B3240: 0x006B328B,
/// 0x006B3291; the script command pushes IsActivePartyMember at 0x0065A83A as 0x006B32A0's second argument, and
/// CanPerceive is given only the area, the room and the position, 0x006B32CB-0x006B32D3]
#[test]
fn trigger_perception_by_a_party_member_marks_what_it_meets() {
    // (case, the other's stealth mode, in the set after)
    const CASES: [(&str, i32, Set); 2] = [("a hostile", 0, Set::In), ("a stealthed hostile", 1, Set::Out)];
    for (case, stealth, set) in CASES {
        let (mut w, area) = world();
        let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(5.0, 0.0, 0.0), RANGE);
        join_party(&mut w, me);
        template_field(&mut w, foe, "creature.concealment.stealth_mode", stealth);
        assert_eq!(trigger(&mut w, me, foe), 1, "{case}");
        assert_eq!(perceives(&mut w, me, foe), set == Set::In, "{case}");
        assert!(
            crate::test_support::creature_data(w.get(foe).unwrap()).seen_by_party,
            "{case}"
        );
        assert_eq!(told(&mut w, me).len(), 1, "{case}: its APPEAR");
    }
}
