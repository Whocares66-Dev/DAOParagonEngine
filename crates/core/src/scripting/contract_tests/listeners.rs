//! The scripting page's requirements of the listeners and the switched-off types: RegisterEventListener,
//! UnregisterEventListener and EnableEvent (moved whole from the command chain's places.rs, with the listener records'
//! cases the world's rollout left in `world/state/object.rs` and the module's switch of `scripting/events.rs` as rows),
//! and what a listener hears after its target's script (`CCObject::DeliverEventScript` 0x006985F0).

use super::*;
use crate::scripting::commands::names::{ENABLEV_EVENT, REGISTER_EVENT_LISTENER, UNREGISTER_EVENT_LISTENER};
use crate::scripting::events::{LISTENER, gated};
use crate::world::area_objects::ENTER;

/// Fixture: an event type an object listens to.
const HEARD: i32 = 14;

/// One step of a listeners' case row.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// RegisterEventListener(target, listener, type).
    Register(Who, Who, i32),
    /// UnregisterEventListener(target, listener, type).
    Unregister(Who, Who, i32),
    /// The listener put on the target's list directly, past RegisterEventListener's type filter.
    Listen(Who, Who, i32),
}

/// Who listens to `target`'s events of `kind`, in the order they are told.
fn listening(p: &Stage, target: u32, kind: i32) -> Vec<u32> {
    p.w.listeners_of(target, kind)
}

/// The steps of a listeners' case row run in order, each pushing nothing; then each check of a target, a type and its
/// listeners in order.
fn listeners_case(case: &str, acts: &[Act], checks: &[(Who, i32, &[Who])]) {
    let mut p = stage();
    for &act in acts {
        let (command, target, listener, kind) = match act {
            Act::Register(t, l, k) => (REGISTER_EVENT_LISTENER, t, l, k),
            Act::Unregister(t, l, k) => (UNREGISTER_EVENT_LISTENER, t, l, k),
            Act::Listen(t, l, k) => {
                let (t, l) = (p.id(t), p.id(l));
                p.w.listen(t, l, k);
                continue;
            }
        };
        let (t, l) = (p.id(target), p.id(listener));
        assert_eq!(
            p.cmd(command, &[O(t), O(l), I(kind)]),
            [],
            "{case}: {act:?} pushes nothing"
        );
    }
    for &(target, kind, want) in checks {
        let want: Vec<u32> = want.iter().map(|&w| p.id(w)).collect();
        assert_eq!(
            listening(&p, p.id(target), kind),
            want,
            "{case}: {target:?}'s type {kind}"
        );
    }
}

/// When a script registers a listener on a `CCObject`, an area or the module for a type below 105 but LISTENER's,
/// RegisterEventListener shall immediately append it, unchecked, to the target's list of that type.
/// [RegisterEventListener 0x00658DB0: 0x00658DBE, 0x00658DDD, 0x00658DF0, the `JZ` at 0x00658DFF, the signed `JGE` at
/// 0x00658E08, GetGameObjectById 0x005D5840 at 0x00658E1A and the `JZ` at 0x00658E23, the `JNZ` at 0x00658E81;
/// `CCObject::RegisterEventListener` 0x0069B270; `CCArea::RegisterEventListener` 0x00682930: 0x0068299E, the `JL` at
/// 0x006829DD, 0x00682A30; the module's 0x00601D00]
#[test]
fn register_event_listener_appends_the_listener_to_the_targets_type() {
    use Act::Register as R;
    use Who::*;
    // (case, steps, checks: target, type, listeners)
    let cases: [(&str, &[Act], &[(Who, i32, &[Who])]); 21] = [
        (
            "on a creature, its type alone",
            &[R(C, Placeable, HEARD)],
            &[(C, HEARD, &[Placeable]), (Placeable, HEARD, &[]), (C, 13, &[])],
        ),
        (
            "EVENT_TYPE_LISTENER is never registered",
            &[R(C, Placeable, LISTENER)],
            &[(C, LISTENER, &[])],
        ),
        ("105 is ignored", &[R(C, Placeable, 105)], &[(C, 105, &[])]),
        (
            "a script's type is ignored",
            &[R(C, Placeable, 1000)],
            &[(C, 1000, &[])],
        ),
        ("104 is taken", &[R(C, Placeable, 104)], &[(C, 104, &[Placeable])]),
        (
            "a negative type passes the signed test",
            &[R(C, Placeable, -1)],
            &[(C, -1, &[Placeable])],
        ),
        (
            "an area and the module",
            &[R(Area, C, HEARD), R(Module, C, HEARD)],
            &[(Area, HEARD, &[C]), (Module, HEARD, &[C])],
        ),
        ("the party", &[R(Party, C, HEARD)], &[(Party, HEARD, &[])]),
        ("a world map", &[R(Map, C, HEARD)], &[(Map, HEARD, &[])]),
        ("a pin", &[R(Pin, C, HEARD)], &[(Pin, HEARD, &[])]),
        ("an id of nothing", &[R(Missing, C, HEARD)], &[(Missing, HEARD, &[])]),
        (
            "a listener of no object, twice",
            &[R(C, Missing, HEARD), R(C, Missing, HEARD)],
            &[(C, HEARD, &[Missing, Missing])],
        ),
        (
            "an area's in registration order",
            &[R(Area, L2, 5), R(Area, L0, 5), R(Area, L1, 5)],
            &[(Area, 5, &[L2, L0, L1])],
        ),
        (
            "an area keeps copies and any id",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Area, L0, 5),
                R(Area, Area, 5),
                R(Area, Missing, 5),
            ],
            &[(Area, 5, &[L0, L1, L0, Area, Missing])],
        ),
        (
            "an area's record per type",
            &[
                R(Area, L0, 9),
                R(Area, L1, 2),
                R(Area, L2, 5),
                R(Area, L2, 9),
                R(Area, L0, 2),
            ],
            &[
                (Area, 9, &[L0, L2]),
                (Area, 2, &[L1, L0]),
                (Area, 5, &[L2]),
                (Area, 7, &[]),
            ],
        ),
        (
            "a creature's in registration order",
            &[R(C, L2, 5), R(C, L0, 5), R(C, L1, 5), R(C, Placeable, 5)],
            &[(C, 5, &[L2, L0, L1, Placeable])],
        ),
        ("a creature's twice", &[R(C, L0, 5), R(C, L0, 5)], &[(C, 5, &[L0, L0])]),
        (
            "a creature's record per type, before or after the others",
            &[R(C, L0, 5), R(C, L1, 9), R(C, L2, 2), R(C, Placeable, 7)],
            &[
                (C, 5, &[L0]),
                (C, 9, &[L1]),
                (C, 2, &[L2]),
                (C, 7, &[Placeable]),
                (C, 6, &[]),
            ],
        ),
        (
            "the target's own: another target has none",
            &[R(C, L0, 5), R(L1, L2, 5)],
            &[(C, 5, &[L0]), (L1, 5, &[L2]), (L2, 5, &[])],
        ),
        (
            "the module's in registration order, other types between",
            &[R(Module, L2, 5), R(Module, L0, 7), R(Module, L0, 5), R(Module, L1, 5)],
            &[
                (Module, 5, &[L2, L0, L1]),
                (Module, 7, &[L0]),
                (Module, 6, &[]),
                (Area, 5, &[]),
            ],
        ),
        (
            "the module's twice",
            &[R(Module, L0, 5), R(Module, L0, 5)],
            &[(Module, 5, &[L0, L0])],
        ),
    ];
    for (case, acts, checks) in cases {
        listeners_case(case, acts, checks);
    }
}

/// When a script unregisters a listener from a `CCObject`, an area or the module, UnregisterEventListener shall
/// immediately remove every copy of it from the target's list of that type, any type, the others kept in order.
/// [UnregisterEventListener 0x00658F20: 0x00658F2E, 0x00658F4D, 0x00658F60, the `JZ` at 0x00658F7E, slot +0x18 at
/// 0x00658F87, 0x00658FA2, 0x00658FB3, 0x00658FCC, 0x00658FDA, the `JNZ` at 0x00658FDC, 0x00658FF3; `CCObject::
/// UnregisterEventListener` 0x006983A0, 0x00697350; `CCArea::UnregisterEventListener` 0x0067FAF0: the `JZ` at
/// 0x0067FAFC, `Core::VectorRemoveValue` 0x004E9640 at 0x0067FB0E; `CCModule::UnregisterEventListener` 0x005FFD50]
#[test]
fn unregister_event_listener_removes_every_copy_from_the_targets_type() {
    use Act::{Listen as L, Register as R, Unregister as U};
    use Who::*;
    // (case, steps, checks: target, type, listeners)
    let cases: [(&str, &[Act], &[(Who, i32, &[Who])]); 15] = [
        (
            "every copy goes, the rest in order",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Area, L0, 5),
                R(Area, L2, 5),
                R(Area, L1, 5),
                U(Area, L0, 5),
            ],
            &[(Area, 5, &[L1, L2, L1])],
        ),
        (
            "emptied one by one",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Area, L0, 5),
                R(Area, L2, 5),
                R(Area, L1, 5),
                U(Area, L0, 5),
                U(Area, L1, 5),
                U(Area, L2, 5),
            ],
            &[(Area, 5, &[])],
        ),
        (
            "an emptied record is appended to again",
            &[R(Area, L0, 5), U(Area, L0, 5), R(Area, L1, 5), R(Area, L0, 5)],
            &[(Area, 5, &[L1, L0])],
        ),
        ("no record of the type", &[U(Area, L0, 5)], &[(Area, 5, &[])]),
        (
            "a listener the record does not hold",
            &[R(Area, L0, 5), R(Area, L1, 5), U(Area, L2, 5), U(Area, Invalid, 5)],
            &[(Area, 5, &[L0, L1])],
        ),
        (
            "only its type on its area",
            &[
                R(Area, L0, 5),
                R(Area, L0, 6),
                R(Area, L1, 6),
                R(There, L0, 5),
                U(Area, L0, 5),
            ],
            &[(Area, 5, &[]), (Area, 6, &[L0, L1]), (There, 5, &[L0])],
        ),
        (
            "the target popped first, then the listener",
            &[R(Area, L1, 5), R(L1, Area, 5), U(Area, L1, 5)],
            &[(Area, 5, &[]), (L1, 5, &[Area])],
        ),
        (
            "a creature loses every copy",
            &[R(L0, L1, 5), R(L0, L2, 5), R(L0, L1, 5), U(L0, L1, 5)],
            &[(L0, 5, &[L2])],
        ),
        (
            "a creature's others kept in order",
            &[
                R(C, L2, 5),
                R(C, L0, 5),
                R(C, L1, 5),
                R(C, L0, 5),
                R(C, Placeable, 5),
                U(C, L0, 5),
            ],
            &[(C, 5, &[L2, L1, Placeable])],
        ),
        (
            "a creature with no record, or not the listener",
            &[U(C, L0, 5), R(C, L1, 5), U(C, L0, 5), U(C, L1, 9)],
            &[(C, 5, &[L1])],
        ),
        (
            "the module's alone",
            &[
                R(Area, L0, 5),
                R(Area, L1, 5),
                R(Module, L0, 5),
                R(Module, L1, 5),
                U(Module, L0, 5),
            ],
            &[(Module, 5, &[L1]), (Area, 5, &[L0, L1])],
        ),
        (
            "an area's alone",
            &[R(Area, L0, 5), R(Area, L1, 5), R(Module, L0, 5), U(Area, L0, 5)],
            &[(Area, 5, &[L1]), (Module, 5, &[L0])],
        ),
        (
            "a creature's type alone",
            &[R(L0, L1, 5), R(L0, L2, 5), R(L0, L1, 6), U(L0, L1, 5)],
            &[(L0, 5, &[L2]), (L0, 6, &[L1])],
        ),
        (
            "no type filter",
            &[
                L(L0, L1, LISTENER),
                L(L0, L1, 0x69),
                L(L0, L1, 1000),
                L(L0, L1, -1),
                U(L0, L1, LISTENER),
                U(L0, L1, 0x69),
                U(L0, L1, 1000),
                U(L0, L1, -1),
            ],
            &[(L0, LISTENER, &[]), (L0, 0x69, &[]), (L0, 1000, &[]), (L0, -1, &[])],
        ),
        (
            "the party, an id of nothing, none",
            &[
                R(Area, L1, 5),
                R(PartyObject, L1, 5),
                U(PartyObject, L1, 5),
                U(Missing, L1, 5),
                U(Invalid, L1, 5),
            ],
            &[(PartyObject, 5, &[]), (Area, 5, &[L1])],
        ),
    ];
    for (case, acts, checks) in cases {
        listeners_case(case, acts, checks);
    }
}

/// When a script enables or disables an event type on a `CCObject`, an area or the module, EnableEvent shall
/// immediately hold back that type alone on that object for bEnable 0 and let it through for any other bEnable.
/// [EnableEvent 0x00658CC0: 0x00658CCE, 0x00658CEC, 0x00658D00, the `JZ` at 0x00658D1E, the `JNZ` at 0x00658D7C;
/// `CCObject::SetEventEnabled` 0x00698C00, the insert 0x00600E40, the erase 0x006010C0, `IsEventEnabled` 0x00698490;
/// the area's 0x00681750; `CCModule::SetEventEnabled` 0x00601610, `IsEventEnabled` 0x005FFE90]
#[test]
fn enable_event_holds_back_the_type_on_the_object() {
    use Who::*;
    // (case, EnableEvent calls: object, bEnable, type; checks: object, type, held back)
    let cases: [(&str, &[(Who, i32, i32)], &[(Who, i32, bool)]); 22] = [
        (
            "a type never switched off",
            &[],
            &[(C, 0, false), (C, HEARD, false), (C, 25, false), (C, 100, false)],
        ),
        ("0 switches a type off", &[(C, 0, HEARD)], &[(C, HEARD, true)]),
        (
            "1 switches it on, after two offs",
            &[(C, 0, HEARD), (C, 0, HEARD), (C, 1, HEARD)],
            &[(C, HEARD, false)],
        ),
        (
            "2 switches it on",
            &[(C, 0, HEARD), (C, 0, HEARD), (C, 2, HEARD)],
            &[(C, HEARD, false)],
        ),
        (
            "-1 switches it on",
            &[(C, 0, HEARD), (C, 0, HEARD), (C, -1, HEARD)],
            &[(C, HEARD, false)],
        ),
        (
            "the flag popped before the type: 7 on type 0",
            &[(C, 7, 0)],
            &[(C, 0, false), (C, 7, false)],
        ),
        (
            "the flag popped before the type: 0 on type 7",
            &[(C, 0, 7)],
            &[(C, 7, true), (C, 0, false)],
        ),
        ("an area off", &[(Area, 0, SCRIPTS_OWN)], &[(Area, SCRIPTS_OWN, true)]),
        (
            "an area on again",
            &[(Area, 0, SCRIPTS_OWN), (Area, 1, SCRIPTS_OWN)],
            &[(Area, SCRIPTS_OWN, false)],
        ),
        (
            "the module off",
            &[(Module, 0, SCRIPTS_OWN)],
            &[(Module, SCRIPTS_OWN, true)],
        ),
        (
            "the module on again",
            &[(Module, 0, SCRIPTS_OWN), (Module, 1, SCRIPTS_OWN)],
            &[(Module, SCRIPTS_OWN, false)],
        ),
        (
            "the module: 2 switches it on",
            &[(Module, 0, ENTER), (Module, 2, ENTER)],
            &[(Module, ENTER, false)],
        ),
        (
            "the module: -1 switches it on",
            &[(Module, 0, ENTER), (Module, -1, ENTER)],
            &[(Module, ENTER, false)],
        ),
        (
            "the module: on, never off",
            &[(Module, 1, ENTER)],
            &[(Module, ENTER, false)],
        ),
        (
            "the module: two offs, one on",
            &[(Module, 0, ENTER), (Module, 0, ENTER), (Module, 1, ENTER)],
            &[(Module, ENTER, false)],
        ),
        (
            "the module: that type alone",
            &[(Module, 0, ENTER + 1), (Module, 0, ENTER), (Module, 1, ENTER)],
            &[
                (Module, ENTER, false),
                (Module, ENTER + 1, true),
                (Module, ENTER - 1, false),
            ],
        ),
        (
            "the module: any type",
            &[(Module, 0, -5), (Module, 0, 1000), (Module, 0, 0)],
            &[(Module, -5, true), (Module, 1000, true), (Module, 0, true)],
        ),
        (
            "the party, a map, a pin: nothing",
            &[(Party, 0, HEARD), (Map, 0, HEARD), (Pin, 0, HEARD)],
            &[(Party, HEARD, false), (Map, HEARD, false), (Pin, HEARD, false)],
        ),
        (
            "an id of nothing: nothing, the caller neither",
            &[(Missing, 0, HEARD)],
            &[(Missing, HEARD, false), (C, HEARD, false)],
        ),
        (
            "that type on that object alone",
            &[(C, 0, HEARD)],
            &[(C, HEARD - 1, false), (C, HEARD + 1, false), (Placeable, HEARD, false)],
        ),
        (
            "a negative type, off and on, another kept off",
            &[(C, 0, HEARD), (C, 0, -5), (C, 1, -5)],
            &[(C, -5, false), (C, HEARD, true)],
        ),
        (
            "a script's type, off",
            &[(C, 0, HEARD), (C, 0, 1000)],
            &[(C, 1000, true), (C, HEARD, true)],
        ),
    ];
    for (case, calls, checks) in cases {
        let mut p = stage();
        for &(who, enable, kind) in calls {
            let id = p.id(who);
            assert_eq!(
                p.cmd(ENABLEV_EVENT, &[O(id), I(enable), I(kind)]),
                [],
                "{case}: pushes nothing"
            );
        }
        for &(who, kind, held) in checks {
            assert_eq!(gated(&p.w, p.id(who), kind), held, "{case}: {who:?}'s type {kind}");
        }
    }
}

/// The ops of `EnableEvent(target, FALSE, EVENT_TYPE_LISTENER)` run by a listener.
fn switch_listeners_off(target: u32) -> Vec<Op> {
    calling(ENABLEV_EVENT, 3, &[O(target), I(0), I(LISTENER)])
}

/// After the target's script, the receiver shall in this order tell each listener of the type, by registration, once a
/// registration, a new LISTENER event from the target, skipping no object. [DeliverEventScript 0x006985F0: 0x006986C1,
/// 0x006986D0, 0x006986E3, the walk 0x0069880E, 0x00698712, the new event 0x0069873E, its creator, 0x00698778]
#[test]
fn listeners_hear_in_registration_order_after_the_target() {
    let mut w = world();
    let a = area(&mut w);
    let source = object_in(&mut w, a, ObjectType::Creature, "s", "s");
    let first = object_in(&mut w, a, ObjectType::Creature, "a", "a");
    let second = object_in(&mut w, a, ObjectType::Creature, "b", "b");
    let mut book = reporters(&["s", "a", "b"]);
    for listener in [0x9999, first, second, first] {
        w.listen(source, listener, SCRIPTS_OWN);
    }
    queue(&mut w, source, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
    let done = drain(&mut w, &mut book);
    assert_eq!(
        ran(&done),
        [
            ("s", source, SCRIPTS_OWN),
            ("a", first, LISTENER),
            ("b", second, LISTENER),
            ("a", first, LISTENER)
        ]
    );
    let creators: Vec<&String> = done.log.iter().skip(1).step_by(2).collect();
    let source_hex = format!("{source:x}");
    assert!(
        creators[1..].iter().all(|c| **c == source_hex),
        "each from the target: {:?}",
        done.log
    );
}

/// Before each listener, the receiver shall ask the target's LISTENER gate again, so a target with it switched off, by a
/// listener told before too, or with no script, tells no listener after. [DeliverEventScript 0x006985F0: a script at
/// 0x00698661, the gate at 0x00698724 asked at each pass of the walk 0x0069880E]
#[test]
fn a_listener_gate_switched_off_stops_the_listeners_after_it() {
    struct Row {
        case: &'static str,
        /// The target has LISTENER switched off before the event.
        off_before: bool,
        /// The target has no script of its own.
        no_script: bool,
        /// Who is told: the first listener, the second.
        told: [bool; 2],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "switched off by the first listener", off_before: false, no_script: false, told: [true, false] },
        Row { case: "switched off before", off_before: true, no_script: false, told: [false, false] },
        Row { case: "a target with no script", off_before: false, no_script: true, told: [false, false] },
    ];
    for Row {
        case,
        off_before,
        no_script,
        told,
    } in rows
    {
        let mut w = world();
        let a = area(&mut w);
        let source = object_in(&mut w, a, ObjectType::Creature, "s", "s");
        let first = object_in(&mut w, a, ObjectType::Creature, "a", "a");
        let second = object_in(&mut w, a, ObjectType::Creature, "b", "b");
        let mut a_ops = reporter("a");
        a_ops.pop();
        a_ops.extend(switch_listeners_off(source));
        a_ops.push(Op::Retn);
        let mut book = reporters(&["s", "b"]).with("a", a_ops);
        w.listen(source, first, SCRIPTS_OWN);
        w.listen(source, second, SCRIPTS_OWN);
        if off_before {
            w.set_event_enabled(source, LISTENER, false);
        }
        if no_script {
            w.get_mut(source).unwrap().script.clear();
        }
        queue(&mut w, source, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
        let done = drain(&mut w, &mut book);
        let heard = [first, second].map(|l| ran(&done).iter().any(|r| r.1 == l));
        assert_eq!(heard, told, "{case}");
        if !no_script {
            assert_eq!(
                ran(&done).first(),
                Some(&("s", source, SCRIPTS_OWN)),
                "{case}: the target's own first"
            );
        }
    }
}

/// When an area or the module listens, the receiver shall tell it through its own script, whatever its switched-off
/// types, its event's target left OBJECT_INVALID, where an object listener's names it. [DeliverEventScript 0x006985F0:
/// an area at 0x006987A6 through `RunAreaEventScript` 0x0067D6D0, the module at 0x006987D1 through `RunEventScripts`
/// 0x005FEB00; an object's own delivery fills the target at 0x0069867B]
#[test]
fn an_area_listener_hears_through_its_own_script_with_no_target() {
    let mut w = world();
    let a = area(&mut w);
    let source = object_in(&mut w, a, ObjectType::Creature, "s", "s");
    let watcher = object_in(&mut w, a, ObjectType::Creature, "w", "w");
    w.get_mut(a).unwrap().script = "ar".into();
    w.set_event_enabled(a, LISTENER, false);
    use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TARGET, PRINT_OBJECT};
    let print_target = || {
        vec![
            i(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_TARGET, 1),
            action(PRINT_OBJECT, 2),
            Op::Retn,
        ]
    };
    let mut book = Book::default()
        .with("s", vec![Op::Retn])
        .with("ar", print_target())
        .with("w", print_target());
    w.listen(source, a, SCRIPTS_OWN);
    w.listen(source, watcher, SCRIPTS_OWN);
    queue(&mut w, source, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
    let done = drain(&mut w, &mut book);
    assert_eq!(
        ran(&done),
        [
            ("s", source, SCRIPTS_OWN),
            ("ar", a, LISTENER),
            ("w", watcher, LISTENER)
        ]
    );
    assert_eq!(done.log, [format!("{OBJECT_INVALID:x}"), format!("{watcher:x}")]);
}
