use super::*;
use crate::scripting::commands::names::SET_INDIVIDUAL_IMPACT_AOE_EVENT;
use crate::world::state::ai_master::NAMED_SCRIPT_EVENT;

/// script.ldf's EVENT_TYPE_INDIVIDUAL_IMPACT_AOE, the event SetIndividualImpactAOEEvent queues.
const INDIVIDUAL_IMPACT: i32 = 1066;

/// The most SetIndividualImpactAOEEvent adds to its base delay: `rand() % 150` ms (0x0065C720..0x0065C72F), s.
const IMPACT_SPREAD: f64 = 0.15;

/// A location as a script holds it, in `area` at `at`.
fn location(area: u32, at: Vec3) -> Value {
    crate::game::commands::script_commands::location_value(crate::game::commands::Location {
        area,
        position: at,
        facing: 0.0,
        orientation: None,
    })
}

/// A world with an area and a creature in it, the caller of SetIndividualImpactAOEEvent: (world, area, caller).
fn impact_caller() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    (w, area, me)
}

/// When a script calls SetIndividualImpactAOEEvent, the effect commands shall immediately pop its five arguments and
/// push nothing. [SetIndividualImpactAOEEvent 0x0065C580: 0x0065C5BF..0x0065C631]
#[test]
fn set_individual_impact_aoe_event_pops_five_and_pushes_nothing() {
    let (mut w, area, me) = impact_caller();
    let l = location(area, Vec3::ZERO);
    let args = [O(me), O(me), I(12), l, I(0)];
    let mut ops = vec![Op::Const(I(7))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command: SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        args: 5,
    });
    ops.push(Op::Retn);
    assert_eq!(run(&mut w, None, me, ops).0, [I(7)]);
}

/// When a script calls SetIndividualImpactAOEEvent, the effect commands shall queue event 1066 to the caller, from it,
/// with the caster, target and area, the ability, the location's floats and the calling script; the event's own target
/// is left as its constructor made it, no object (`CScriptEvent::CScriptEvent` 0x0069BAC0 sets creator and target to
/// -1, and the command writes the creator alone). [0x0065C580: 0x0065C71E, 0x0065C71F]
#[test]
fn the_individual_impact_is_queued_to_the_caller_with_its_arguments() {
    let (mut w, area, me) = impact_caller();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let them = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    let l = location(area, Vec3::new(1.0, 2.0, 3.0));
    cmd(
        &mut w,
        None,
        me,
        SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(caster), O(them), I(12), l, I(0)],
    );
    w.clock_mut().now = IMPACT_SPREAD;
    let (to, q) = w.next_due_to().unwrap();
    assert_eq!(
        (to, q.event.kind, q.event.creator, q.event.target),
        (me, INDIVIDUAL_IMPACT, me, OBJECT_INVALID)
    );
    assert_eq!(
        (q.event.data.objects(), q.event.data.ints()),
        (&[caster, them, area][..], &[12][..])
    );
    assert_eq!(q.event.data.floats(), [1.0, 2.0, 3.0]);
    assert_eq!(
        (q.event.data.strings(), q.script.as_deref()),
        (&["contract".to_owned()][..], Some("contract"))
    );
}

/// When a script calls SetIndividualImpactAOEEvent with a base delay of 1000 ms, the effect commands shall queue the
/// event due the base delay and the stream's draw below 150 ms later: from the launch state, 1000 ms and its first
/// draw. [0x0065C580: nBaseDelay + rand() % 150 at 0x0065C720..0x0065C72F]
#[test]
fn the_individual_impact_is_due_its_base_delay_and_one_draw_later() {
    /// The base delay a script gives, ms.
    const BASE_MS: i32 = 1000;
    /// The first draw below 150 of the CRT `rand()` stream from its launch state (`Randoms::default`, `_holdrand = 1`),
    /// ms (`rand() % 0x96`, `ScriptCommand.cpp:7520`).
    const FIRST_DRAW_MS: i32 = 41;
    let (mut w, area, me) = impact_caller();
    let l = location(area, Vec3::ZERO);
    let (start, start_ms) = (w.clock().now, w.world_ms());
    cmd(
        &mut w,
        None,
        me,
        SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(me), O(me), I(12), l, I(BASE_MS)],
    );
    w.clock_mut().now = start + 10.0;
    let queued = w.next_due().expect("queued");
    assert_eq!(queued.event.kind, INDIVIDUAL_IMPACT);
    let due_ms = (queued.at - start_ms) as i32;
    assert_eq!(
        due_ms,
        BASE_MS + FIRST_DRAW_MS,
        "the base delay and the stream's first draw"
    );
}

/// When a script queues the individual impact with a negative delay, the effect commands shall queue the event due
/// immediately, whether the time of day stays at or above 0 or the delay takes it below. [the due time 0x00A35B90;
/// below 0, CompareTimes 0x00A35BE0 answers -2 for it, so AddEventLater 0x0064A740 pushes it to the front (the CALL at
/// 0x0064A82E) and EventPending 0x0064A850 finds it due]
#[test]
fn a_negative_individual_impact_delay_is_due_at_once() {
    /// Fixture: a delay of twice the spread before now, ms.
    const EARLY: i32 = -2 * 150;
    // (case, the clock put at the day's start)
    for (case, at_start) in [("in the day", false), ("at the day's start", true)] {
        let (mut w, area, me) = impact_caller();
        let l = location(area, Vec3::new(1.0, 2.0, 3.0));
        if at_start {
            let (day, _) = w.world_timer();
            w.set_clocks(day, 0, 0.0);
        }
        cmd(
            &mut w,
            None,
            me,
            SET_INDIVIDUAL_IMPACT_AOE_EVENT,
            &[O(me), O(me), I(12), l, I(EARLY)],
        );
        assert!(w.next_due().is_some(), "{case}");
    }
}

/// When a save writes the queued individual impact, the world shall write it as the named script event (0x1D) with its
/// base fields alone, and deliver it as that event. [0x0065C580: PUSH 0x1d at 0x0065C71C; CCObject::EventHandler
/// 0x00698A50, 0x00698B2D; CAIEvent::WriteToSave 0x0079BF10]
#[test]
fn the_individual_impact_is_saved_and_given_as_the_named_script_event() {
    let (mut w, area, me) = impact_caller();
    let l = location(area, Vec3::ZERO);
    cmd(
        &mut w,
        None,
        me,
        SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(me), O(me), I(12), l, I(0)],
    );
    let written = w.write_event_queue();
    let [one] = &written[..] else {
        panic!("one event written")
    };
    assert_eq!(
        (one.id, one.script_template, one.data.is_none()),
        (NAMED_SCRIPT_EVENT, false, true)
    );
    w.clock_mut().now = IMPACT_SPREAD;
    let q = w.next_due().expect("not spent as a plain event with no handler");
    assert_eq!(q.event.plain, Some(NAMED_SCRIPT_EVENT));
}
