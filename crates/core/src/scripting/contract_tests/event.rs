//! The scripting page's requirements of the event a script holds: `Event`, its readers and setters, `IsEventValid`,
//! `GetCurrentEvent`, an event's locations and resources (`CScriptEvent` 0x0069BAC0 and the script commands over it,
//! the page's property 5).

use super::*;
use crate::game::commands::Location;
use crate::math::angle::DEGREES_PER_RADIAN;
use crate::scripting::commands::names::{
    DELAY_EVENT, EVENT, GET_AREA_FROM_LOCATION, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_FLOAT,
    GET_EVENT_INTEGER, GET_EVENT_LOCATION, GET_EVENT_OBJECT, GET_EVENT_RESOURCE, GET_EVENT_STRING, GET_EVENT_TARGET,
    GET_EVENT_TYPE, GET_FACING_FROM_LOCATION, GET_LOCAL_EVENT, GET_ORIENTATION_FROM_LOCATION,
    GET_POSITION_FROM_LOCATION, HANDLE_EVENT, HANDLE_EVENT_STRING, IS_EVENT_VALID, IS_LOCATION_VALID,
    SET_EVENT_CREATOR, SET_EVENT_FLOAT, SET_EVENT_INTEGER, SET_EVENT_LOCATION, SET_EVENT_OBJECT, SET_EVENT_RESOURCE,
    SET_EVENT_STRING, SET_EVENT_TYPE, SIGNAL_EVENT,
};
use std::f32::consts::FRAC_PI_2;

/// Fixture: an id no object has.
const STRAY: u32 = 0x0001_2345;

/// When a script calls Event(t), the script command Event shall immediately push a new event of type t, its creator
/// OBJECT_SELF as given, its target OBJECT_INVALID and every list empty, one apart from any other.
/// [Event 0x006580D0: 0x00658102, operator_new 0x00658126, 0x0065814F, 0x00658152; CScriptEvent 0x0069BAC0: 0x0069BB03,
/// 0x0069BB06, 0x0069BAE9, 0x0069BB09]
#[test]
fn event_makes_a_new_event_of_the_type_from_the_scripts_object() {
    struct Row {
        case: &'static str,
        caller: Option<u32>,
        kind: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the hero's", caller: None, kind: 17 },
        Row { case: "an id that is no object, not looked up", caller: Some(STRAY), kind: 1 },
        Row { case: "type 0", caller: None, kind: 0 },
    ];
    for Row { case, caller, kind } in rows {
        let mut w = world();
        let caller = caller.unwrap_or_else(|| w.hero());
        let made = call(&mut w, caller, EVENT, &[I(kind)]);
        let e = event_of(&w, one(&made));
        assert_eq!((e.kind, e.creator, e.target), (kind, caller, OBJECT_INVALID), "{case}");
        let mut empty = EventData::new(kind);
        empty.creator = caller;
        assert_eq!(e, empty, "{case}: every list empty");
        let other = call(&mut w, caller, EVENT, &[I(kind)]);
        let set = call(&mut w, caller, SET_EVENT_INTEGER, &[one(&made).clone(), I(0), I(9)]);
        assert_eq!(event_of(&w, one(&set)).data.ints(), [9], "{case}");
        assert!(
            event_of(&w, one(&other)).data.ints().is_empty(),
            "{case}: each call its own event"
        );
    }
}

/// When a script asks IsEventValid, the script command IsEventValid shall immediately push 1 for an event whose type is
/// not 0, and 0 for type 0 or the null event, whatever else the event holds. [IsEventValid 0x006581B0: the null test
/// 0x006581D4, the type at 0x006581D8, the `JZ` at 0x006581DB]
#[test]
fn is_event_valid_answers_by_the_type_alone() {
    struct Row {
        case: &'static str,
        kind: Option<i32>,
        valid: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "type 1", kind: Some(1), valid: 1 },
        Row { case: "type 42", kind: Some(42), valid: 1 },
        Row { case: "a negative type", kind: Some(-1), valid: 1 },
        Row { case: "type 0 with a creator and an int", kind: Some(0), valid: 0 },
        Row { case: "the null event", kind: None, valid: 0 },
    ];
    for Row { case, kind, valid } in rows {
        let mut w = world();
        let hero = w.hero();
        let e = match kind {
            Some(kind) => {
                let mut e = event(kind, hero, OBJECT_INVALID);
                e.data.set_ints(vec![9]);
                kept_event(&mut w, e)
            }
            None => null_event(&mut w),
        };
        assert_eq!(call(&mut w, hero, IS_EVENT_VALID, &[e]).stack, [I(valid)], "{case}");
    }
}

/// When a script reads an event's type, creator or target, the script command shall immediately push the field as
/// stored, unchecked: for the null event type 0 and creator OBJECT_INVALID. [GetEventType 0x00658390: 0x006583B2,
/// 0x006583B8, 0x006583E1; GetEventCreator 0x006582A0: 0x006582B7, 0x006582D5; GetEventTarget 0x00659030: 0x00659052,
/// 0x0065907B]
#[test]
fn an_events_type_creator_and_target_read_as_stored() {
    struct Row {
        case: &'static str,
        command: u16,
        null: bool,
        answer: Value,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the type", command: GET_EVENT_TYPE, null: false, answer: I(9) },
        Row { case: "the creator, no object", command: GET_EVENT_CREATOR, null: false, answer: O(STRAY) },
        Row { case: "the target, no object", command: GET_EVENT_TARGET, null: false, answer: O(0x2222) },
        Row { case: "the null event's type", command: GET_EVENT_TYPE, null: true, answer: I(0) },
        Row { case: "the null event's creator", command: GET_EVENT_CREATOR, null: true, answer: O(OBJECT_INVALID) },
    ];
    for Row {
        case,
        command,
        null,
        answer,
    } in rows
    {
        let mut w = world();
        let hero = w.hero();
        let mut stored = event(9, STRAY, 0x2222);
        stored.data.set_ints(vec![77]);
        let e = if null {
            null_event(&mut w)
        } else {
            kept_event(&mut w, stored.clone())
        };
        assert_eq!(
            call(&mut w, hero, command, std::slice::from_ref(&e)).stack,
            std::slice::from_ref(&answer),
            "{case}"
        );
        assert_eq!(
            call(&mut w, hero, command, std::slice::from_ref(&e)).stack,
            [answer],
            "{case}: again"
        );
        if !null {
            assert_eq!(event_of(&w, &e), stored, "{case}: the event read is left as it was");
        }
    }
    // GetLocalEvent's answer for an object that is not there is the null event.
    let mut w = world();
    let hero = w.hero();
    let e = call(&mut w, hero, GET_LOCAL_EVENT, &[O(OBJECT_INVALID), st("x")]);
    assert_eq!(*one(&e), null_event(&mut w));
}

/// A list of an event as a case row holds it.
#[derive(Clone, Copy, Debug)]
enum List {
    Ints,
    Floats,
    Objects,
    Strings,
}

impl List {
    fn get(self) -> u16 {
        match self {
            List::Ints => GET_EVENT_INTEGER,
            List::Floats => GET_EVENT_FLOAT,
            List::Objects => GET_EVENT_OBJECT,
            List::Strings => GET_EVENT_STRING,
        }
    }
    fn set(self) -> u16 {
        match self {
            List::Ints => SET_EVENT_INTEGER,
            List::Floats => SET_EVENT_FLOAT,
            List::Objects => SET_EVENT_OBJECT,
            List::Strings => SET_EVENT_STRING,
        }
    }
    /// The cell of the list's type holding `n` (a string's text is n's digits).
    fn cell(self, n: i32) -> Value {
        match self {
            List::Ints => I(n),
            List::Floats => F(n as f32),
            List::Objects => O(n as u32),
            List::Strings => st(&n.to_string()),
        }
    }
    /// The list's value where an index has none.
    fn default(self) -> Value {
        match self {
            List::Ints => I(0),
            List::Floats => F(0.0),
            List::Objects => O(OBJECT_INVALID),
            List::Strings => st(""),
        }
    }
    /// An event of type 5 holding `items` in this list, and 9 in each other list.
    fn holding(self, items: &[i32]) -> EventData {
        let mut e = event(5, OBJECT_INVALID, OBJECT_INVALID);
        e.data.set_ints(vec![9]);
        e.data.set_floats(vec![9.0]);
        e.data.set_objects(vec![9]);
        e.data.set_strings(vec!["9".into()]);
        match self {
            List::Ints => e.data.set_ints(items.to_vec()),
            List::Floats => e.data.set_floats(items.iter().map(|&n| n as f32).collect()),
            List::Objects => e.data.set_objects(items.iter().map(|&n| n as u32).collect()),
            List::Strings => e.data.set_strings(items.iter().map(i32::to_string).collect()),
        }
        e
    }
    /// The length of this list in `e`.
    fn len(self, e: &EventData) -> usize {
        match self {
            List::Ints => e.data.ints().len(),
            List::Floats => e.data.floats().len(),
            List::Objects => e.data.objects().len(),
            List::Strings => e.data.strings().len(),
        }
    }
    /// `e` with this list emptied.
    fn without(self, mut e: EventData) -> EventData {
        match self {
            List::Ints => e.data.set_ints(Vec::new()),
            List::Floats => e.data.set_floats(Vec::new()),
            List::Objects => e.data.set_objects(Vec::new()),
            List::Strings => e.data.set_strings(Vec::new()),
        }
        e
    }
}

/// When a script reads an event's int, float, object or string at an index, the script command shall immediately push
/// the element there, else 0, 0.0, OBJECT_INVALID or the empty string. [GetEventInteger 0x00650740, `GetInteger`
/// 0x00A5A220; GetEventFloat 0x00650860, `GetFloat` 0x00A5A250: the `JNC` at 0x00A5A26C, `FLDZ` 0x00A5A279;
/// GetEventObject 0x00650990, `GetObject` 0x00A5A2B0: 0x00A5A2CC, 0x00A5A2D9, pushed unchecked at 0x006509DB;
/// GetEventString 0x00650AB0, `GetString` 0x00A5A2E0, `s_emptyString` 0x00C4C12C]
#[test]
fn an_events_list_reads_the_element_or_the_lists_default() {
    use List::*;
    struct Row {
        case: &'static str,
        list: List,
        items: &'static [i32],
        index: i32,
        /// The element answered, or none for the list's default.
        answer: Option<i32>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an int inside", list: Ints, items: &[-1, 42, 9], index: 1, answer: Some(42) },
        Row { case: "an int of -1 inside", list: Ints, items: &[-1, 42, 9], index: 0, answer: Some(-1) },
        Row { case: "an int past the end", list: Ints, items: &[3], index: 1, answer: None },
        Row { case: "an int at -1", list: Ints, items: &[3], index: -1, answer: None },
        Row { case: "an int of none", list: Ints, items: &[], index: 0, answer: None },
        Row { case: "a float inside", list: Floats, items: &[-1, 3, 0], index: 1, answer: Some(3) },
        Row { case: "a float past the end", list: Floats, items: &[4], index: 1, answer: None },
        Row { case: "a float at -1", list: Floats, items: &[4], index: -1, answer: None },
        Row { case: "a float of none", list: Floats, items: &[], index: 0, answer: None },
        Row { case: "an object inside", list: Objects, items: &[5, 7, 9], index: 2, answer: Some(9) },
        Row { case: "an object no object is, unchecked", list: Objects, items: &[0x1234_5678, 0], index: 0, answer: Some(0x1234_5678) },
        Row { case: "object id 0, unchecked", list: Objects, items: &[0x1234_5678, 0], index: 1, answer: Some(0) },
        Row { case: "an object past the end", list: Objects, items: &[5, 7], index: 2, answer: None },
        Row { case: "an object far past the end", list: Objects, items: &[5, 7], index: 100, answer: None },
        Row { case: "an object at -1", list: Objects, items: &[5, 7], index: -1, answer: None },
        Row { case: "an object at the least int", list: Objects, items: &[5, 7], index: i32::MIN, answer: None },
        Row { case: "an object of none", list: Objects, items: &[], index: 0, answer: None },
        Row { case: "a string inside", list: Strings, items: &[1, 2, 3], index: 2, answer: Some(3) },
        Row { case: "a string past the end", list: Strings, items: &[1, 2], index: 2, answer: None },
        Row { case: "a string at -1", list: Strings, items: &[1, 2], index: -1, answer: None },
        Row { case: "a string of none", list: Strings, items: &[], index: 1, answer: None },
    ];
    for Row {
        case,
        list,
        items,
        index,
        answer,
    } in rows
    {
        let mut w = world();
        let hero = w.hero();
        let held = list.holding(items);
        let e = kept_event(&mut w, held.clone());
        let want = answer.map_or(list.default(), |n| list.cell(n));
        // A cell under the arguments stays, the answer on top of it.
        let ran = call(&mut w, hero, list.get(), &[e.clone(), I(index), I(77)]);
        assert_eq!(ran.stack, [I(77), want], "{case}");
        assert_eq!(event_of(&w, &e), held, "{case}: the event read is left as it was");
    }
    // The null event's int is -1 at any index, GetInteger not asked.
    let mut w = world();
    let hero = w.hero();
    for index in [0, 7] {
        let null = null_event(&mut w);
        assert_eq!(
            call(&mut w, hero, GET_EVENT_INTEGER, &[null, I(index)]).stack,
            [I(-1)],
            "{index}"
        );
    }
}

/// When a script sets an event's int, float, object or string at an index, the script command shall immediately push a
/// copy with the value there, the list grown to reach it (emptied for -1). [SetEventInteger 0x006507C0: 0x0065081C,
/// `SetInteger` 0x00A5B710; SetEventFloat 0x006508F0, `SetFloat` 0x00A5B7D0 at 0x0065094C; SetEventObject 0x00650A10:
/// 0x00650A7A, `SetObject` 0x00A5B950; SetEventString 0x00650BC0: 0x00650C78, `SetString` 0x00A5BA10]
#[test]
fn an_events_list_is_set_in_a_copy() {
    use List::*;
    struct Row {
        case: &'static str,
        list: List,
        items: &'static [i32],
        index: i32,
        value: i32,
        /// The list after, the list's default where the growth put one (`None`).
        after: &'static [Option<i32>],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an int inside", list: Ints, items: &[1, 2, 3], index: 1, value: 20, after: &[Some(1), Some(20), Some(3)] },
        Row { case: "an int past the end grows with zeros", list: Ints, items: &[6], index: 3, value: -4, after: &[Some(6), None, None, Some(-4)] },
        Row { case: "an int into none", list: Ints, items: &[], index: 1, value: 8, after: &[None, Some(8)] },
        Row { case: "an int at -1 empties the list", list: Ints, items: &[1, 2], index: -1, value: 9, after: &[] },
        Row { case: "a float inside", list: Floats, items: &[1, 2], index: 0, value: -3, after: &[Some(-3), Some(2)] },
        Row { case: "a float past the end grows with zeros", list: Floats, items: &[], index: 1, value: 2, after: &[None, Some(2)] },
        Row { case: "an object inside", list: Objects, items: &[10, 11], index: 0, value: 99, after: &[Some(99), Some(11)] },
        Row { case: "an object at the end grows by one", list: Objects, items: &[10, 11], index: 2, value: 99, after: &[Some(10), Some(11), Some(99)] },
        Row { case: "an object past the end grows with 0, not OBJECT_INVALID", list: Objects, items: &[10], index: 4, value: 99, after: &[Some(10), Some(0), Some(0), Some(0), Some(99)] },
        Row { case: "an object into none", list: Objects, items: &[], index: 0, value: 42, after: &[Some(42)] },
        Row { case: "OBJECT_INVALID stored as given", list: Objects, items: &[], index: 0, value: -1, after: &[Some(-1)] },
        Row { case: "an object at -1 empties the list", list: Objects, items: &[10, 11, 12], index: -1, value: 99, after: &[] },
        Row { case: "an int at -2 changes nothing", list: Ints, items: &[1, 2], index: -2, value: 9, after: &[Some(1), Some(2)] },
        Row { case: "a float far past the end", list: Floats, items: &[1, 2], index: 5, value: 6, after: &[Some(1), Some(2), None, None, None, Some(6)] },
        Row { case: "a float at -1 empties the list", list: Floats, items: &[1, 2], index: -1, value: 7, after: &[] },
        Row { case: "a string at -1 empties the list", list: Strings, items: &[1, 2], index: -1, value: 26, after: &[] },
        Row { case: "a string into none", list: Strings, items: &[], index: 0, value: 7, after: &[Some(7)] },
        Row { case: "a string inside", list: Strings, items: &[1, 2], index: 0, value: 26, after: &[Some(26), Some(2)] },
        Row { case: "a string past the end grows with empty strings", list: Strings, items: &[1], index: 2, value: 3, after: &[Some(1), None, Some(3)] },
    ];
    for Row {
        case,
        list,
        items,
        index,
        value,
        after,
    } in rows
    {
        let mut w = world();
        let hero = w.hero();
        let mut given = list.holding(items);
        given.kind = SCRIPTS_OWN;
        given.creator = 7;
        given.target = 8;
        let e = kept_event(&mut w, given.clone());
        let pushed = call(&mut w, hero, list.set(), &[e.clone(), I(index), list.cell(value)]);
        let got: Vec<Value> = (0..after.len() as i32)
            .map(|i| one(&call(&mut w, hero, list.get(), &[one(&pushed).clone(), I(i)])).clone())
            .collect();
        let want: Vec<Value> = after
            .iter()
            .map(|a| a.map_or(list.default(), |n| list.cell(n)))
            .collect();
        assert_eq!(got, want, "{case}");
        let set = event_of(&w, one(&pushed));
        assert_eq!(list.len(&set), after.len(), "{case}: the list's length");
        assert_eq!(
            list.without(set),
            list.without(given.clone()),
            "{case}: every other field as it was"
        );
        assert_eq!(event_of(&w, &e), given, "{case}: the event given unchanged");
    }
    // SetEventString at -1 writes the shared default, not GetString's own empty string: a read outside is still empty.
    let mut w = world();
    let hero = w.hero();
    let e = kept_event(&mut w, List::Strings.holding(&[1]));
    let set = call(&mut w, hero, SET_EVENT_STRING, &[e.clone(), I(-1), st("spoil")]);
    assert_eq!(
        call(&mut w, hero, GET_EVENT_STRING, &[one(&set).clone(), I(0)]).stack,
        [st("")]
    );
    assert_eq!(call(&mut w, hero, GET_EVENT_STRING, &[e, I(5)]).stack, [st("")]);
}

/// When a script sets an event's type or creator, the script command shall immediately push a copy with that field as
/// given, unchecked, and every other field as it was, the event given unchanged. [SetEventType 0x006583F0: 0x006583FF,
/// 0x00658432, 0x00658441; SetEventCreator 0x00658310: 0x0065831F, 0x00658352, 0x00658361]
#[test]
fn an_events_type_or_creator_is_set_in_a_copy() {
    struct Row {
        case: &'static str,
        command: u16,
        value: Value,
        /// The event as the set leaves it.
        changed: fn(EventData) -> EventData,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the type", command: SET_EVENT_TYPE, value: I(58), changed: |e| EventData { kind: 58, ..e } },
        Row { case: "the creator, no object", command: SET_EVENT_CREATOR, value: O(STRAY), changed: |e| EventData { creator: STRAY, ..e } },
    ];
    for Row {
        case,
        command,
        value,
        changed,
    } in rows
    {
        let mut w = world();
        let hero = w.hero();
        let mut given = event(6, hero, 8);
        given.data.set_ints(vec![0, 8]);
        let e = kept_event(&mut w, given.clone());
        let pushed = call(&mut w, hero, command, &[e.clone(), value]);
        assert_eq!(event_of(&w, one(&pushed)), changed(given.clone()), "{case}");
        assert_eq!(event_of(&w, &e), given, "{case}: the event given unchanged");
    }
}

/// If a script sets a field of the null event, then the script command shall immediately push the null event back,
/// unwritten, so its type reads 0, its creator OBJECT_INVALID and its int -1. [SetEventType 0x006583F0: the `JZ` at
/// 0x0065842C; SetEventCreator 0x00658310: 0x0065834C; SetEventInteger 0x006507C0: 0x00650810;
/// CopyGameDefinedStructure 0x00674AF0: 0x00674B20, 0x00674C5B]
#[test]
fn a_setter_of_the_null_event_pushes_it_back_null() {
    struct Row {
        case: &'static str,
        command: u16,
        /// The cells after the event, the hero given.
        cells: fn(u32) -> Vec<Value>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "SetEventType", command: SET_EVENT_TYPE, cells: |_| vec![I(7)] },
        Row { case: "SetEventCreator", command: SET_EVENT_CREATOR, cells: |hero| vec![O(hero)] },
        Row { case: "SetEventInteger", command: SET_EVENT_INTEGER, cells: |_| vec![I(1), I(7)] },
    ];
    for Row { case, command, cells } in rows {
        let mut w = world();
        let hero = w.hero();
        let null = null_event(&mut w);
        let mut args = vec![null.clone()];
        args.extend(cells(hero));
        let out = call(&mut w, hero, command, &args);
        assert_eq!(out.stack, std::slice::from_ref(&null), "{case}");
        assert_eq!(
            call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&null)).stack,
            [I(0)],
            "{case}"
        );
        assert_eq!(
            call(&mut w, hero, GET_EVENT_CREATOR, std::slice::from_ref(&null)).stack,
            [O(OBJECT_INVALID)],
            "{case}"
        );
        assert_eq!(
            call(&mut w, hero, GET_EVENT_INTEGER, &[null, I(0)]).stack,
            [I(-1)],
            "{case}"
        );
    }
}

/// A cell of a failed-pop case row.
#[derive(Clone, Copy)]
enum Cell {
    /// The event.
    E,
    /// The receiving creature.
    C,
    In(i32),
    Fl(f32),
    /// The string "rec".
    Str,
    /// The resource "rec".
    Res,
}

impl Cell {
    fn value(self, e: &Value, c: u32) -> Value {
        match self {
            Cell::E => e.clone(),
            Cell::C => O(c),
            Cell::In(n) => I(n),
            Cell::Fl(f) => F(f),
            Cell::Str => st("rec"),
            Cell::Res => res("rec"),
        }
    }
}

/// If an event command pops a cell of another type, or none, then the script command shall immediately fail the run,
/// push no answer, queue nothing and run no script. [StackPopEngineStructure, StackPopInteger 0x00A2F3C0 and their like:
/// -639; Event 0x0065810B; IsEventValid 0x006581C6; GetEventType 0x006583A6; GetEventCreator 0x006582C3; GetEventTarget
/// 0x00659046; GetEventInteger 0x0065074F, 0x0065076E; SetEventInteger 0x006507CF..0x00650802; GetEventFloat 0x0065086F,
/// 0x0065088E; SetEventFloat 0x006508FF..0x00650932; GetEventObject 0x0065099F, 0x006509BE; SetEventObject
/// 0x00650A1F..0x00650A52; GetEventString 0x00650AFC..0x00650B2F; SetEventString 0x00650C0C..0x00650C4F; SetEventType
/// 0x00658408; SetEventCreator 0x00658328; SignalEvent 0x00657E60, 0x00657E82, 0x00657E9D; DelayEvent 0x00657FDE;
/// HandleEvent 0x00658721, 0x0065874C; HandleEvent_String 0x00658931, 0x0065895C]
#[test]
fn an_event_command_given_a_cell_of_another_type_fails_the_run() {
    use Cell::*;
    struct Row {
        case: &'static str,
        command: u16,
        /// The cells pushed, the first on top.
        cells: &'static [Cell],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "Event of a float", command: EVENT, cells: &[Fl(1.0)] },
        Row { case: "IsEventValid of an int", command: IS_EVENT_VALID, cells: &[In(1)] },
        Row { case: "GetEventType of an int", command: GET_EVENT_TYPE, cells: &[In(5)] },
        Row { case: "GetEventCreator of an object", command: GET_EVENT_CREATOR, cells: &[C] },
        Row { case: "GetEventTarget of an object", command: GET_EVENT_TARGET, cells: &[C] },
        Row { case: "GetEventInteger, the two swapped", command: GET_EVENT_INTEGER, cells: &[In(1), E] },
        Row { case: "GetEventInteger, a float index", command: GET_EVENT_INTEGER, cells: &[E, Fl(1.0)] },
        Row { case: "SetEventInteger, no event", command: SET_EVENT_INTEGER, cells: &[In(1), E, In(8)] },
        Row { case: "SetEventInteger, a float index", command: SET_EVENT_INTEGER, cells: &[E, Fl(1.0), In(8)] },
        Row { case: "SetEventInteger, a float value", command: SET_EVENT_INTEGER, cells: &[E, In(1), Fl(8.0)] },
        Row { case: "GetEventFloat, the two swapped", command: GET_EVENT_FLOAT, cells: &[In(1), E] },
        Row { case: "GetEventFloat, a float index", command: GET_EVENT_FLOAT, cells: &[E, Fl(1.0)] },
        Row { case: "SetEventFloat, no event", command: SET_EVENT_FLOAT, cells: &[In(1), E, Fl(2.5)] },
        Row { case: "SetEventFloat, a float index", command: SET_EVENT_FLOAT, cells: &[E, Fl(1.0), Fl(2.5)] },
        Row { case: "SetEventFloat, an int value", command: SET_EVENT_FLOAT, cells: &[E, In(1), In(2)] },
        Row { case: "GetEventObject, the two swapped", command: GET_EVENT_OBJECT, cells: &[In(0), E] },
        Row { case: "GetEventObject, no event", command: GET_EVENT_OBJECT, cells: &[In(0), In(0)] },
        Row { case: "GetEventObject, a float index", command: GET_EVENT_OBJECT, cells: &[E, Fl(0.0)] },
        Row { case: "SetEventObject, no event", command: SET_EVENT_OBJECT, cells: &[In(0), In(0), C] },
        Row { case: "SetEventObject, a float index", command: SET_EVENT_OBJECT, cells: &[E, Fl(0.0), C] },
        Row { case: "SetEventObject, an int value", command: SET_EVENT_OBJECT, cells: &[E, In(0), In(7)] },
        Row { case: "GetEventString, the two swapped", command: GET_EVENT_STRING, cells: &[In(0), E] },
        Row { case: "GetEventString, a float index", command: GET_EVENT_STRING, cells: &[E, Fl(0.0)] },
        Row { case: "SetEventString, no event", command: SET_EVENT_STRING, cells: &[In(0), In(0), Str] },
        Row { case: "SetEventString, a float index", command: SET_EVENT_STRING, cells: &[E, Fl(0.0), Str] },
        Row { case: "SetEventString, an int value", command: SET_EVENT_STRING, cells: &[E, In(0), In(7)] },
        Row { case: "SetEventType, no event", command: SET_EVENT_TYPE, cells: &[In(1), In(2)] },
        Row { case: "SetEventType, a float type", command: SET_EVENT_TYPE, cells: &[E, Fl(2.0)] },
        Row { case: "SetEventCreator, no event", command: SET_EVENT_CREATOR, cells: &[In(1), C] },
        Row { case: "SetEventCreator, an int creator", command: SET_EVENT_CREATOR, cells: &[E, In(1)] },
        Row { case: "SignalEvent, an int object", command: SIGNAL_EVENT, cells: &[In(0), E, In(1)] },
        Row { case: "SignalEvent, an int event", command: SIGNAL_EVENT, cells: &[C, In(5), In(0)] },
        Row { case: "SignalEvent, a float flag", command: SIGNAL_EVENT, cells: &[C, E, Fl(1.0)] },
        Row { case: "DelayEvent, int seconds", command: DELAY_EVENT, cells: &[In(1), C, E, Str] },
        Row { case: "DelayEvent, an int object", command: DELAY_EVENT, cells: &[Fl(0.0), In(1), E, Str] },
        Row { case: "DelayEvent, an int event", command: DELAY_EVENT, cells: &[Fl(0.0), C, In(5), Str] },
        Row { case: "DelayEvent, an int script", command: DELAY_EVENT, cells: &[Fl(0.0), C, E, In(1)] },
        Row { case: "HandleEvent, an int event", command: HANDLE_EVENT, cells: &[In(1001), Res] },
        Row { case: "HandleEvent, a string name", command: HANDLE_EVENT, cells: &[E, Str] },
        Row { case: "HandleEvent_String, an int event", command: HANDLE_EVENT_STRING, cells: &[In(1001), Str] },
        Row { case: "HandleEvent_String, a resource name", command: HANDLE_EVENT_STRING, cells: &[E, Res] },
    ];
    for Row { case, command, cells } in rows {
        let mut w = world();
        let c = creature(&mut w, "rec");
        let mut book = reporters(&["rec"]);
        let e = kept_event(&mut w, event(SCRIPTS_OWN, c, OBJECT_INVALID));
        let cells: Vec<Value> = cells.iter().map(|cell| cell.value(&e, c)).collect();
        let mut ops = calling(command, cells.len() as u8, &cells);
        ops.push(Op::Retn);
        let ran = run_with(&mut w, &mut book, c, ops);
        assert!(!ran.ok(), "{case}: {:?}", ran.stack);
        assert!(
            ran.stack.len() <= cells.len(),
            "{case}: no answer pushed over the arguments: {:?}",
            ran.stack
        );
        assert!(queued(&w).is_empty(), "{case}: nothing queued");
        assert!(
            !ran.printed.iter().any(|l| l.starts_with("rec")),
            "{case}: no script ran: {:?}",
            ran.printed
        );
    }
}

/// When a script asks GetCurrentEvent, the script command shall immediately push a copy of OBJECT_SELF's current event,
/// and the null event for none, no object or the party. [GetCurrentEvent 0x00658210: `[ECX+8]`, EDI zeroed at
/// 0x0065821C, the `JZ` at 0x00658227, +0x2A8 at 0x00658243, an area's +0x3C4 at 0x0065825F, the module's +0x390 at
/// 0x00658278; `StackPushEngineStructure` 0x00A2D920]
#[test]
fn get_current_event_answers_a_copy_of_the_running_objects_own() {
    #[derive(Clone, Copy)]
    enum Runs {
        Holder,
        Other,
        Area,
        Module,
        Party,
        Stray,
        Invalid,
    }
    struct Row {
        case: &'static str,
        runs: Runs,
        /// The type of the event answered, none for the null event.
        answer: Option<i32>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the object handling an event", runs: Runs::Holder, answer: Some(7) },
        Row { case: "another object, with none", runs: Runs::Other, answer: None },
        Row { case: "an area's", runs: Runs::Area, answer: Some(3) },
        Row { case: "the module's", runs: Runs::Module, answer: Some(4) },
        Row { case: "the party, with one set on it", runs: Runs::Party, answer: None },
        Row { case: "an id of nothing", runs: Runs::Stray, answer: None },
        Row { case: "OBJECT_INVALID", runs: Runs::Invalid, answer: None },
    ];
    for Row { case, runs, answer } in rows {
        let mut w = world();
        let a = area(&mut w);
        let holder = object_in(&mut w, a, ObjectType::Creature, "c", "");
        let other = object_in(&mut w, a, ObjectType::Creature, "d", "");
        let (module, party) = (w.module(), w.party());
        let mut handled = event(7, holder, OBJECT_INVALID);
        handled.data.set_ints(vec![11, 12]);
        let currents = [
            (holder, handled.clone()),
            (a, EventData::new(3)),
            (module, EventData::new(4)),
            (party, handled),
        ];
        for (o, e) in currents {
            w.get_mut(o).unwrap().current_event = Some(e);
        }
        let caller = match runs {
            Runs::Holder => holder,
            Runs::Other => other,
            Runs::Area => a,
            Runs::Module => module,
            Runs::Party => party,
            Runs::Stray => STRAY,
            Runs::Invalid => OBJECT_INVALID,
        };
        let got = call(&mut w, caller, GET_CURRENT_EVENT, &[]);
        match answer {
            None => assert_eq!(*one(&got), null_event(&mut w), "{case}"),
            Some(kind) => assert_eq!(event_of(&w, one(&got)).kind, kind, "{case}"),
        }
    }
    // A copy: a set on it leaves the object's own, which reads as before.
    let mut w = world();
    let c = creature(&mut w, "");
    let mut handled = event(7, c, OBJECT_INVALID);
    handled.data.set_ints(vec![11, 12]);
    w.get_mut(c).unwrap().current_event = Some(handled.clone());
    let got = call(&mut w, c, GET_CURRENT_EVENT, &[]);
    let set = call(&mut w, c, SET_EVENT_INTEGER, &[one(&got).clone(), I(0), I(99)]);
    assert_eq!(
        call(&mut w, c, GET_EVENT_INTEGER, &[one(&set).clone(), I(0)]).stack,
        [I(99)]
    );
    assert_eq!(current_event(&w, c), Some(handled), "the object's own event unchanged");
    let again = call(&mut w, c, GET_CURRENT_EVENT, &[]);
    assert_eq!(
        call(&mut w, c, GET_EVENT_INTEGER, &[one(&again).clone(), I(0)]).stack,
        [I(11)]
    );
    assert_eq!(call(&mut w, c, GET_EVENT_CREATOR, &[one(&again).clone()]).stack, [O(c)]);
}

// ---------------------------------------------------------------------------------------------------------------------
// An event's locations and resources, moved whole from the command chain's places.rs.

/// SetEventLocation of a location in the creator's area at `position` at `index` on `ev`: the event it pushes.
fn set_event_vector(p: &mut Stage, ev: Value, index: i32, position: Vec3) -> Value {
    let l = p.keep(faced(p.area, position, 0.0));
    p.cmd(SET_EVENT_LOCATION, &[ev, I(index), l]).remove(0)
}

/// When a script asks an event's location at an index, GetEventLocation shall immediately push one location at the
/// position SetEventLocation last stored at that index, or at the origin past the stored ones. [GetEventLocation
/// 0x00658470: 0x006584DE, the `JZ` at 0x006584F5, the `JLE` at 0x00658500, `GetVector` 0x00A59F10 at 0x00658503,
/// 0x00658561; SetEventLocation 0x006585F0, `CDataArrays::SetVector` 0x00A5A9B0: 0x00A5A9DD..0x00A5AA12, the `JC` at
/// 0x00A5AA1F, SetSize at 0x00A5AA28, the store at 0x00A5AA3C]
#[test]
fn get_event_location_answers_the_position_set_at_the_index() {
    let [a, b, c] = [
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 5.0, 6.0),
        Vec3::new(7.0, 8.0, 9.0),
    ];
    let replaced = Vec3::new(9.0, 8.0, 7.0);
    struct Row {
        case: &'static str,
        /// The sets in order: (index, position).
        sets: Vec<(i32, Vec3)>,
        index: i32,
        answer: Vec3,
    }
    let row = |case, sets: &[(i32, Vec3)], index, answer| Row {
        case,
        sets: sets.to_vec(),
        index,
        answer,
    };
    let inside = [(0, a), (1, b), (2, c), (1, replaced)];
    let past = [(0, a), (1, b), (3, c)];
    let rows = [
        row("no vectors", &[], 0, Vec3::ZERO),
        row("the first set makes the list", &[(0, a)], 0, a),
        row("each index its own: 1", &[(0, a), (1, b)], 1, b),
        row("each index its own: 0", &[(0, a), (1, b)], 0, a),
        row("one past the end", &[(0, a)], 1, Vec3::ZERO),
        row("two past the end", &[(0, a)], 2, Vec3::ZERO),
        row("a set inside replaces that one", &inside, 1, replaced),
        row("a set inside keeps the one before", &inside, 0, a),
        row("a set inside keeps the one after", &inside, 2, c),
        row("a set past the end grows to it", &past, 3, c),
        row("a set past the end keeps the first", &past, 0, a),
        row("a set past the end keeps the second", &past, 1, b),
        row("past the grown end", &past, 4, Vec3::ZERO),
    ];
    for Row {
        case,
        sets,
        index,
        answer,
    } in rows
    {
        let mut p = stage();
        let mut ev = event_value(&mut p.w, p.c, &[]);
        for (i, at) in sets {
            ev = set_event_vector(&mut p, ev, i, at);
        }
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(index)]);
        assert_eq!(got.len(), 1, "{case}: one location: {got:?}");
        assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &got), floats(answer), "{case}");
    }
}

/// When a script asks an event's location, GetEventLocation shall immediately give it the area its creator is in at the
/// call, and area 0 for a creator that is no `CCObject`. [GetEventLocation 0x00658470: GetObjectById 0x005D5BE0 at
/// 0x00658520, EDI cleared at 0x0065851E, +0x254 at 0x00658529; SetEventLocation 0x006585F0 copies x, y and z alone,
/// 0x0065864E..0x0065866B]
#[test]
fn get_event_location_is_in_the_creators_area_now() {
    struct Row {
        case: &'static str,
        creator: Who,
        set_in: Who,
        /// The creator moved to `there` after the set.
        moved: bool,
        answer: Who,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the creator's area", creator: Who::C, set_in: Who::Area, moved: false, answer: Who::Area },
        Row { case: "not the area of the location set", creator: Who::C, set_in: Who::There, moved: false, answer: Who::Area },
        Row { case: "the creator's area after it moved", creator: Who::C, set_in: Who::Area, moved: true, answer: Who::There },
    ];
    for Row {
        case,
        creator,
        set_in,
        moved,
        answer,
    } in rows
    {
        let mut p = stage();
        let creator = p.id(creator);
        let ev = event_value(&mut p.w, creator, &[]);
        let l = p.keep(faced(p.id(set_in), Vec3::new(3.0, 4.0, 5.0), 45.0));
        let ev = p.cmd(SET_EVENT_LOCATION, &[ev, I(0), l]).remove(0);
        if moved {
            let (c, there) = (p.c, p.there);
            p.w.put_in_area(c, there);
        }
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
        assert_eq!(p.cmd(GET_AREA_FROM_LOCATION, &got), [O(p.id(answer))], "{case}");
        assert_eq!(
            p.cmd(GET_POSITION_FROM_LOCATION, &got),
            floats(Vec3::new(3.0, 4.0, 5.0)),
            "{case}"
        );
    }
    for creator in [Who::Invalid, Who::Missing, Who::Module, Who::Area, Who::Party] {
        let mut p = stage();
        let creator_id = p.id(creator);
        let ev = event_value(&mut p.w, creator_id, &[]);
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
        assert_eq!(
            p.cmd(GET_AREA_FROM_LOCATION, &got),
            [O(0)],
            "a creator {creator:?} gives area 0"
        );
    }
}

/// When a script asks an event's location, GetEventLocation shall immediately give it the empty orientation (0, 0, 0),
/// so it is valid only off the origin. [GetEventLocation 0x00658470: 0x00658577; IsLocationValid 0x0065AE20;
/// SetEventLocation 0x006585F0 keeps no orientation]
#[test]
fn an_event_location_has_the_empty_orientation() {
    struct Row {
        case: &'static str,
        /// A vector set at index 0 from a location with an orientation.
        set: Option<Vec3>,
        valid: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "at the origin", set: None, valid: 0 },
        Row { case: "at a stored vector", set: Some(Vec3::new(1.0, 2.0, 3.0)), valid: 1 },
    ];
    for Row { case, set, valid } in rows {
        let mut p = stage();
        let mut ev = event_value(&mut p.w, p.c, &[]);
        if let Some(at) = set {
            let l = p.keep(faced(p.there, at, 0.0).with_vector(Vec3::X));
            ev = p.cmd(SET_EVENT_LOCATION, &[ev, I(0), l]).remove(0);
        }
        let got = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
        assert_eq!(p.cmd(GET_ORIENTATION_FROM_LOCATION, &got), floats(Vec3::ZERO), "{case}");
        assert_eq!(p.cmd(IS_LOCATION_VALID, &got), [I(valid)], "{case}");
        assert_eq!(
            p.cmd(GET_FACING_FROM_LOCATION, &got),
            [F(exe_degrees(-FRAC_PI_2))],
            "{case}"
        );
    }
}

/// When a script sets an event's location, SetEventLocation shall immediately push the event given with that vector set
/// and its type, creator, target, ints and objects as they were. [SetEventLocation 0x006585F0: 0x00658686]
#[test]
fn set_event_location_changes_only_the_vector() {
    let mut p = stage();
    let c = p.c;
    let mut e = event(SCRIPTS_OWN, c, c);
    e.data.set_ints(vec![4, 5]);
    e.data.set_objects(vec![c]);
    let ev = kept_event(&mut p.w, e.clone());
    let ev = set_event_vector(&mut p, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    let mut got = event_of(&p.w, &ev);
    let at = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
    assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &at), floats(Vec3::new(1.0, 2.0, 3.0)));
    got.data.set_vectors(Vec::new());
    assert_eq!(got, e);
}

/// What GetEventResource answers at index 0 for an event holding `name` alone.
fn event_resource(name: &str) -> Value {
    let mut p = stage();
    let ev = event_value(&mut p.w, p.c, &[name]);
    p.cmd(GET_EVENT_RESOURCE, &[ev, I(0)]).remove(0)
}

/// When a script asks an event's resource, GetEventResource shall immediately answer the name held where it is a
/// resource's name (the table's rows: its length, its characters, its last `.`), else the empty name. [GetEventResource
/// 0x00659090: `ECResMan::IsValidResourceName` 0x004C55F0 non-strict (the PUSH 0 at 0x00659137), 0x0065914F;
/// 0x004C55FE, 0x004C5604, 0x004C563C..0x004C569C]
#[test]
fn get_event_resource_answers_a_valid_resource_name_or_empty() {
    let at_most = format!("{}.nss", "a".repeat(28));
    let over = format!("{}.nss", "a".repeat(29));
    struct Row<'a> {
        case: &'static str,
        name: &'a str,
        taken: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "empty", name: "", taken: false },
        Row { case: "32 characters", name: at_most.as_str(), taken: true },
        Row { case: "33 characters", name: over.as_str(), taken: false },
        Row { case: "letters, digits and the punctuation", name: "Az09_-() x.nss", taken: true },
        Row { case: "lower and upper case", name: "abcxyz.ABC", taken: true },
        Row { case: "a digit extension", name: "ZZ.019", taken: true },
        Row { case: "brackets, a space, a dash", name: "(a) b-c_d.e", taken: true },
        Row { case: "a slash", name: "a/b.nss", taken: false },
        Row { case: "a bang", name: "a!.nss", taken: false },
        Row { case: "a letter past ASCII", name: "é.nss", taken: false },
        Row { case: "a backslash", name: "a\\b.nss", taken: false },
        Row { case: "a plus", name: "a+b.nss", taken: false },
        Row { case: "a tab", name: "a\t.nss", taken: false },
        Row { case: "no dot", name: "rules_core", taken: false },
        Row { case: "a dot at index 0 alone", name: ".nss", taken: false },
        Row { case: "a dot at index 1", name: "a.nss", taken: true },
        Row { case: "an empty extension", name: "a.", taken: true },
        Row { case: "an extension of 1", name: "a.n", taken: true },
        Row { case: "an extension of 4", name: "a.nsst", taken: false },
        Row { case: "two dots, the last counts", name: "a.b.nss", taken: true },
        Row { case: "a dot at 0 and a later one", name: ".a.nss", taken: true },
        Row { case: "a long last extension", name: "a.nss.dlgx", taken: false },
        Row { case: "a long extension before the last", name: "a.dlgx.nss", taken: true },
        Row { case: "a script's file", name: "rules_core.ncs", taken: true },
        Row { case: "three dots, a long last", name: "a.b.c.ncsx", taken: false },
        Row { case: "a template's file", name: "x.utc", taken: true },
    ];
    for Row { case, name, taken } in rows {
        let want = if taken { name } else { "" };
        assert_eq!(event_resource(name), res(want), "{case}");
    }
}

/// When a script asks an event's resource at an index, GetEventResource shall immediately push one resource, the name
/// at an index below the count, else the empty name, the index compared unsigned. [GetEventResource 0x00659090:
/// 0x006590DC, 0x0065910B, `StackPushResource` 0x00A2D890 at 0x0065915F; `CScriptEvent::GetResource` 0x0069C0F0: the
/// `JZ`s at 0x0069C116 and 0x0069C11D, the `JNC` at 0x0069C13D, `GetOrDefault` 0x0069BD60 at 0x0069C140]
#[test]
fn get_event_resource_answers_the_name_at_the_index() {
    const THREE: &[&str] = &["a.utc", "b.dlg", "c.nss"];
    const TWO: &[&str] = &["a.utc", "b.dlg"];
    struct Row {
        case: &'static str,
        names: &'static [&'static str],
        index: i32,
        answer: &'static str,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the first", names: THREE, index: 0, answer: "a.utc" },
        Row { case: "the second", names: THREE, index: 1, answer: "b.dlg" },
        Row { case: "the last", names: THREE, index: 2, answer: "c.nss" },
        Row { case: "at the count", names: TWO, index: 2, answer: "" },
        Row { case: "past the count", names: TWO, index: 3, answer: "" },
        Row { case: "-1", names: TWO, index: -1, answer: "" },
        Row { case: "-2", names: TWO, index: -2, answer: "" },
        Row { case: "the least int", names: TWO, index: i32::MIN, answer: "" },
        Row { case: "the greatest int", names: TWO, index: i32::MAX, answer: "" },
        Row { case: "none held, 0", names: &[], index: 0, answer: "" },
        Row { case: "none held, 1", names: &[], index: 1, answer: "" },
        Row { case: "none held, -1", names: &[], index: -1, answer: "" },
        Row { case: "a refused name before a taken one", names: &["rules_core", "a.utc"], index: 0, answer: "" },
        Row { case: "a taken name after a refused one", names: &["rules_core", "a.utc"], index: 1, answer: "a.utc" },
    ];
    for Row {
        case,
        names,
        index,
        answer,
    } in rows
    {
        let mut p = stage();
        let ev = event_value(&mut p.w, p.c, names);
        assert_eq!(p.cmd(GET_EVENT_RESOURCE, &[ev, I(index)]), [res(answer)], "{case}");
    }
}

/// When a script sets an event's resource at an index, SetEventResource shall immediately push the event with the name
/// stored unchecked at the index, the list grown with empty names to reach it (emptied for -1). [SetEventResource
/// 0x006591D0: 0x0065921C, 0x0065924B, 0x0065925F, 0x00659288; 0x0069CF90, `std::vector::resize` 0x0069CC70]
#[test]
fn set_event_resource_stores_the_name_at_the_index() {
    const FOUR: &[&str] = &["rules_core.ncs", "rules_core", "a.b.c.ncsx", "x.utc"];
    struct Row {
        case: &'static str,
        names: &'static [&'static str],
        index: i32,
        name: &'static str,
        after: &'static [&'static str],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "replaces the one at 0", names: &["a.utc"], index: 0, name: "b.dlg", after: &["b.dlg"] },
        Row { case: "replaces inside", names: &["a.utc", "b.dlg", "c.nss"], index: 1, name: "x.utc", after: &["a.utc", "x.utc", "c.nss"] },
        Row { case: "past the count grows with empty names", names: &["a.utc"], index: 3, name: "x.utc", after: &["a.utc", "", "", "x.utc"] },
        Row { case: "at the count grows by one", names: &["a.utc"], index: 1, name: "y.utc", after: &["a.utc", "y.utc"] },
        Row { case: "none held grows", names: &[], index: 2, name: "z.utc", after: &["", "", "z.utc"] },
        Row { case: "-1 empties the list", names: &["a.utc", "b.dlg"], index: -1, name: "x.utc", after: &[] },
        Row { case: "-2 changes nothing", names: FOUR, index: -2, name: "y.utc", after: FOUR },
        Row { case: "a name no resource has, stored as given", names: &[], index: 0, name: "rules_core", after: &["rules_core"] },
        Row { case: "into the first of none", names: &[], index: 0, name: "a.utc", after: &["a.utc"] },
    ];
    for Row {
        case,
        names,
        index,
        name,
        after,
    } in rows
    {
        let mut p = stage();
        let ev = event_value(&mut p.w, p.c, names);
        let pushed = p.cmd(SET_EVENT_RESOURCE, &[ev.clone(), I(index), res(name)]);
        assert_eq!(pushed.len(), 1, "{case}: one event: {pushed:?}");
        let set = event_of(&p.w, &pushed[0]);
        assert_eq!(set.kind, SCRIPTS_OWN, "{case}");
        assert_eq!(set.resources, after, "{case}");
        assert_eq!(
            event_of(&p.w, &ev).resources,
            names,
            "{case}: the event passed keeps its names"
        );
    }
    // Stored unchecked, a refused name reads back empty.
    let mut p = stage();
    let ev = event_value(&mut p.w, p.c, &[]);
    let set = p.cmd(SET_EVENT_RESOURCE, &[ev, I(0), res("rules_core")]);
    assert_eq!(p.cmd(GET_EVENT_RESOURCE, &[set[0].clone(), I(0)]), [res("")]);
}

/// An event of a script's own type, its creator `creator`, held for a script, with `names` as its resources.
fn event_value(w: &mut World, creator: u32, names: &[&str]) -> Value {
    let mut e = event(SCRIPTS_OWN, creator, OBJECT_INVALID);
    e.resources = names.iter().map(|n| n.to_string()).collect();
    kept_event(w, e)
}

/// The degrees `Vector3::ToAngle` (0x004EE570) gives for an arctangent of `radians`: the float times the exe's degrees
/// per radian (the double at 0x00AF0E50), rounded to a float; a quarter turn is 90.00008.
fn exe_degrees(radians: f32) -> f32 {
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// A location in `area` at `position` held by its engine facing alone.
fn faced(area: u32, position: Vec3, facing: f32) -> Location {
    Location {
        area,
        position,
        facing,
        orientation: None,
    }
}

/// `(x, y, z)` as a script command pushes a vector.
fn floats(v: Vec3) -> Vec<Value> {
    vec![F(v.x), F(v.y), F(v.z)]
}
