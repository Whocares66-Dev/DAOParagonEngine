//! The command chain's requirements of event structures, the script commands the chain's files hold beside the commands:
//! an event's locations, resources and script, and the event listeners (RegisterEventListener, UnregisterEventListener,
//! EnableEvent), lodged here for scripting's events rollout. The locations, facings and what `CCObject::SetLocation` does
//! to an object set into or out of an area moved to the world's requirements (world/contract_tests/places.rs); what
//! `CCCreature::SetLocation` and `CCCreature::RemoveFromArea` do to a creature is the creature's
//! (world/creature/contract_tests/set_location.rs).

use super::*;
use crate::game::combat::tests::call;
use crate::math::angle::DEGREES_PER_RADIAN;
use crate::scripting::commands::names::{
    DELAY_EVENT, ENABLEV_EVENT, GET_AREA_FROM_LOCATION, GET_EVENT_LOCATION, GET_EVENT_RESOURCE,
    GET_FACING_FROM_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_POSITION_FROM_LOCATION, IS_LOCATION_VALID,
    REGISTER_EVENT_LISTENER, SET_EVENT_LOCATION, SET_EVENT_RESOURCE, SET_EVENT_SCRIPT, UNREGISTER_EVENT_LISTENER,
};
use crate::scripting::events::{LISTENER, event_script, gated};
use crate::scripting::value::Engine;
use crate::world::state::engine_structures::EngineData;
use std::f32::consts::FRAC_PI_2;

/// Fixture: an id no object has.
const MISSING: u32 = 0x0012_3456;
/// Fixture: an event type a script raises (the scripts' own begin at 1000).
const SCRIPT_EVENT: i32 = 1001;
/// Fixture: an event type an object listens to.
const HEARD: i32 = 14;

/// The objects of a test of places: a creature `c` in `area`, a second area `there`, a placeable, a world map and a pin
/// in `area`, three creatures `l` that listen, and a party object.
struct Places {
    w: World,
    c: u32,
    area: u32,
    there: u32,
    placeable: u32,
    map: u32,
    pin: u32,
    l: [u32; 3],
    party_object: u32,
}

/// Who a case row names, made an id by [`Places::id`].
#[derive(Clone, Copy, Debug)]
enum Who {
    C,
    Area,
    There,
    Module,
    Party,
    PartyObject,
    Placeable,
    Map,
    Pin,
    L0,
    L1,
    L2,
    Missing,
    Invalid,
}

fn places() -> Places {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "pin", "pin", area, Vec3::ZERO);
    let l = [0, 1, 2].map(|i| w.add(ObjectType::Creature, &format!("l{i}"), "l", area, Vec3::ZERO));
    let party_object = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    Places {
        w,
        c,
        area,
        there,
        placeable,
        map,
        pin,
        l,
        party_object,
    }
}

impl Places {
    fn id(&self, who: Who) -> u32 {
        match who {
            Who::C => self.c,
            Who::Area => self.area,
            Who::There => self.there,
            Who::Module => self.w.module(),
            Who::Party => self.w.party(),
            Who::PartyObject => self.party_object,
            Who::Placeable => self.placeable,
            Who::Map => self.map,
            Who::Pin => self.pin,
            Who::L0 => self.l[0],
            Who::L1 => self.l[1],
            Who::L2 => self.l[2],
            Who::Missing => MISSING,
            Who::Invalid => OBJECT_INVALID,
        }
    }

    /// One script command run by `c`: what it left on the stack.
    fn cmd(&mut self, command: u16, args: &[Value]) -> Vec<Value> {
        call(&mut self.w, self.c, command, args)
    }

    /// A location kept for a script.
    fn keep(&mut self, l: Location) -> Value {
        crate::scripting::delivery::functions(&mut self.w).keep_location(l)
    }
}

/// The event a script value holds.
fn event_of(w: &World, v: &Value) -> EventData {
    match v {
        Value::Engine(Engine { id, .. }) => match w.engine(*id) {
            Some(EngineData::Event(e)) => e.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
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

// ---------------------------------------------------------------------------------------------------------------------
// An event's locations, resources and script.

/// An event of a script's own type, its creator `creator`, held for a script, with `names` as its resources.
fn event_value(w: &mut World, creator: u32, names: &[&str]) -> Value {
    let mut e = EventData::new(SCRIPT_EVENT);
    e.creator = creator;
    e.resources = names.iter().map(|n| n.to_string()).collect();
    crate::scripting::delivery::functions(w).event_value(e)
}

/// SetEventLocation of a location in the creator's area at `position` at `index` on `ev`: the event it pushes.
fn set_event_vector(p: &mut Places, ev: Value, index: i32, position: Vec3) -> Value {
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
    // (case, the sets in order, the index asked, the position answered)
    let cases: [(&str, &[(i32, Vec3)], i32, Vec3); 13] = [
        ("no vectors", &[], 0, Vec3::ZERO),
        ("the first set makes the list", &[(0, a)], 0, a),
        ("each index its own: 1", &[(0, a), (1, b)], 1, b),
        ("each index its own: 0", &[(0, a), (1, b)], 0, a),
        ("one past the end", &[(0, a)], 1, Vec3::ZERO),
        ("two past the end", &[(0, a)], 2, Vec3::ZERO),
        (
            "a set inside replaces that one",
            &[(0, a), (1, b), (2, c), (1, replaced)],
            1,
            replaced,
        ),
        (
            "a set inside keeps the one before",
            &[(0, a), (1, b), (2, c), (1, replaced)],
            0,
            a,
        ),
        (
            "a set inside keeps the one after",
            &[(0, a), (1, b), (2, c), (1, replaced)],
            2,
            c,
        ),
        ("a set past the end grows to it", &[(0, a), (1, b), (3, c)], 3, c),
        ("a set past the end keeps the first", &[(0, a), (1, b), (3, c)], 0, a),
        ("a set past the end keeps the second", &[(0, a), (1, b), (3, c)], 1, b),
        ("past the grown end", &[(0, a), (1, b), (3, c)], 4, Vec3::ZERO),
    ];
    for (case, sets, index, answer) in cases {
        let mut p = places();
        let mut ev = event_value(&mut p.w, p.c, &[]);
        for &(i, at) in sets {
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
    // (case, creator, the location set's area, the creator moved to `there` after, the area answered)
    let cases = [
        ("the creator's area", Who::C, Who::Area, false, Who::Area),
        ("not the area of the location set", Who::C, Who::There, false, Who::Area),
        ("the creator's area after it moved", Who::C, Who::Area, true, Who::There),
    ];
    for (case, creator, set_in, moved, answer) in cases {
        let mut p = places();
        let creator = p.id(creator);
        let ev = event_value(&mut p.w, creator, &[]);
        let l = p.keep(faced(p.id(set_in), Vec3::new(3.0, 4.0, 5.0), 45.0));
        let ev = p.cmd(SET_EVENT_LOCATION, &[ev, I(0), l]).remove(0);
        if moved {
            p.w.put_in_area(p.c, p.there);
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
        let mut p = places();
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
    // (case, a vector set at index 0 from a location with an orientation, valid)
    let cases = [
        ("at the origin", None, 0),
        ("at a stored vector", Some(Vec3::new(1.0, 2.0, 3.0)), 1),
    ];
    for (case, set, valid) in cases {
        let mut p = places();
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
    let mut p = places();
    let c = p.c;
    let mut e = EventData::new(SCRIPT_EVENT);
    e.creator = c;
    e.target = c;
    e.ints = vec![4, 5];
    e.objects = vec![c];
    let ev = crate::scripting::delivery::functions(&mut p.w).event_value(e.clone());
    let ev = set_event_vector(&mut p, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    let mut got = event_of(&p.w, &ev);
    let at = p.cmd(GET_EVENT_LOCATION, &[ev, I(0)]);
    assert_eq!(p.cmd(GET_POSITION_FROM_LOCATION, &at), floats(Vec3::new(1.0, 2.0, 3.0)));
    got.locations.clear();
    assert_eq!(got, e);
}

/// What GetEventResource answers at index 0 for an event holding `name` alone.
fn event_resource(name: &str) -> Value {
    let mut p = places();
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
    // (case, name, taken)
    let cases = [
        ("empty", "", false),
        ("32 characters", at_most.as_str(), true),
        ("33 characters", over.as_str(), false),
        ("letters, digits and the punctuation", "Az09_-() x.nss", true),
        ("lower and upper case", "abcxyz.ABC", true),
        ("a digit extension", "ZZ.019", true),
        ("brackets, a space, a dash", "(a) b-c_d.e", true),
        ("a slash", "a/b.nss", false),
        ("a bang", "a!.nss", false),
        ("a letter past ASCII", "é.nss", false),
        ("a backslash", "a\\b.nss", false),
        ("a plus", "a+b.nss", false),
        ("a tab", "a\t.nss", false),
        ("no dot", "rules_core", false),
        ("a dot at index 0 alone", ".nss", false),
        ("a dot at index 1", "a.nss", true),
        ("an empty extension", "a.", true),
        ("an extension of 1", "a.n", true),
        ("an extension of 4", "a.nsst", false),
        ("two dots, the last counts", "a.b.nss", true),
        ("a dot at 0 and a later one", ".a.nss", true),
        ("a long last extension", "a.nss.dlgx", false),
        ("a long extension before the last", "a.dlgx.nss", true),
        ("a script's file", "rules_core.ncs", true),
        ("three dots, a long last", "a.b.c.ncsx", false),
        ("a template's file", "x.utc", true),
    ];
    for (case, name, taken) in cases {
        let want = if taken { name } else { "" };
        assert_eq!(event_resource(name), Value::Resource(want.into()), "{case}");
    }
}

/// When a script asks an event's resource at an index, GetEventResource shall immediately push one resource, the name
/// at an index below the count, else the empty name, the index compared unsigned. [GetEventResource 0x00659090:
/// 0x006590DC, 0x0065910B, `StackPushResource` 0x00A2D890 at 0x0065915F; `CScriptEvent::GetResource` 0x0069C0F0: the
/// `JZ`s at 0x0069C116 and 0x0069C11D, the `JNC` at 0x0069C13D, `GetOrDefault` 0x0069BD60 at 0x0069C140]
#[test]
fn get_event_resource_answers_the_name_at_the_index() {
    let three: &[&str] = &["a.utc", "b.dlg", "c.nss"];
    let two: &[&str] = &["a.utc", "b.dlg"];
    // (case, names, index, answer)
    let cases: [(&str, &[&str], i32, &str); 14] = [
        ("the first", three, 0, "a.utc"),
        ("the second", three, 1, "b.dlg"),
        ("the last", three, 2, "c.nss"),
        ("at the count", two, 2, ""),
        ("past the count", two, 3, ""),
        ("-1", two, -1, ""),
        ("-2", two, -2, ""),
        ("the least int", two, i32::MIN, ""),
        ("the greatest int", two, i32::MAX, ""),
        ("none held, 0", &[], 0, ""),
        ("none held, 1", &[], 1, ""),
        ("none held, -1", &[], -1, ""),
        ("a refused name before a taken one", &["rules_core", "a.utc"], 0, ""),
        ("a taken name after a refused one", &["rules_core", "a.utc"], 1, "a.utc"),
    ];
    for (case, names, index, answer) in cases {
        let mut p = places();
        let ev = event_value(&mut p.w, p.c, names);
        let got = p.cmd(GET_EVENT_RESOURCE, &[ev, I(index)]);
        assert_eq!(got, [Value::Resource(answer.into())], "{case}");
    }
}

/// When a script sets an event's resource at an index, SetEventResource shall immediately push the event with the name
/// stored unchecked at the index, the list grown with empty names to reach it (emptied for -1). [SetEventResource
/// 0x006591D0: 0x0065921C, 0x0065924B, 0x0065925F, 0x00659288; 0x0069CF90, `std::vector::resize` 0x0069CC70]
#[test]
fn set_event_resource_stores_the_name_at_the_index() {
    let four: &[&str] = &["rules_core.ncs", "rules_core", "a.b.c.ncsx", "x.utc"];
    // (case, names held, index, name, names after)
    let cases: [(&str, &[&str], i32, &str, &[&str]); 9] = [
        ("replaces the one at 0", &["a.utc"], 0, "b.dlg", &["b.dlg"]),
        (
            "replaces inside",
            &["a.utc", "b.dlg", "c.nss"],
            1,
            "x.utc",
            &["a.utc", "x.utc", "c.nss"],
        ),
        (
            "past the count grows with empty names",
            &["a.utc"],
            3,
            "x.utc",
            &["a.utc", "", "", "x.utc"],
        ),
        ("at the count grows by one", &["a.utc"], 1, "y.utc", &["a.utc", "y.utc"]),
        ("none held grows", &[], 2, "z.utc", &["", "", "z.utc"]),
        ("-1 empties the list", &["a.utc", "b.dlg"], -1, "x.utc", &[]),
        ("-2 changes nothing", four, -2, "y.utc", four),
        (
            "a name no resource has, stored as given",
            &[],
            0,
            "rules_core",
            &["rules_core"],
        ),
        ("into the first of none", &[], 0, "a.utc", &["a.utc"]),
    ];
    for (case, names, index, name, after) in cases {
        let mut p = places();
        let ev = event_value(&mut p.w, p.c, names);
        let pushed = p.cmd(
            SET_EVENT_RESOURCE,
            &[ev.clone(), I(index), Value::Resource(name.into())],
        );
        assert_eq!(pushed.len(), 1, "{case}: one event: {pushed:?}");
        let set = event_of(&p.w, &pushed[0]);
        assert_eq!(set.kind, SCRIPT_EVENT, "{case}");
        assert_eq!(set.resources, after, "{case}");
        assert_eq!(
            event_of(&p.w, &ev).resources,
            names,
            "{case}: the event passed keeps its names"
        );
    }
    // Stored unchecked, a refused name reads back empty.
    let mut p = places();
    let ev = event_value(&mut p.w, p.c, &[]);
    let set = p.cmd(SET_EVENT_RESOURCE, &[ev, I(0), Value::Resource("rules_core".into())]);
    assert_eq!(
        p.cmd(GET_EVENT_RESOURCE, &[set[0].clone(), I(0)]),
        [Value::Resource("".into())]
    );
}

/// When a script sets an object's event script, SetEventScript shall immediately store the name cut at its first `.`,
/// for a `CCObject`, an area or the module, and push nothing. [SetEventScript 0x00658AA0: find at 0x00658B55, Left at
/// 0x00658B64, +0x26C at 0x00658BBF, the area's +0x38C at 0x00658BE2, the module's +0x1F8 at 0x00658BFC]
#[test]
fn set_event_script_stores_the_name_cut_at_its_first_dot() {
    // (case, object, name, script after)
    let cases = [
        ("a script's file", Who::C, "creature_core.ncs", "creature_core"),
        ("cut at the first dot", Who::C, "a.b.ncs", "a"),
        ("cut at the only dot", Who::C, "a.b", "a"),
        ("no dot, kept whole", Who::C, "my_script", "my_script"),
        ("empty clears it", Who::C, "", ""),
        ("an area", Who::Area, "area_core.ncs", "area_core"),
        ("the module", Who::Module, "module_core.ncs", "module_core"),
    ];
    for (case, who, name, after) in cases {
        let mut p = places();
        let id = p.id(who);
        p.w.get_mut(id).unwrap().script = "before".into();
        assert_eq!(
            p.cmd(SET_EVENT_SCRIPT, &[O(id), Value::Resource(name.into())]),
            [],
            "{case}"
        );
        assert_eq!(p.w.get(id).unwrap().script, after, "{case}");
    }
}

/// If the object is none of a `CCObject`, an area or the module (the party, a world map, a pin, an id of nothing), then
/// SetEventScript shall immediately change no script and push nothing. [SetEventScript 0x00658AA0: the `JZ` at
/// 0x00658B9A, the `JNZ` at 0x00658BEC]
#[test]
fn set_event_script_of_what_holds_no_script_changes_nothing() {
    for who in [Who::PartyObject, Who::Map, Who::Pin, Who::Missing] {
        let mut p = places();
        let id = p.id(who);
        for o in [p.party_object, p.map, p.pin, p.c] {
            p.w.get_mut(o).unwrap().script = "kept".into();
        }
        assert_eq!(
            p.cmd(SET_EVENT_SCRIPT, &[O(id), Value::Resource("other.ncs".into())]),
            [],
            "{who:?}"
        );
        for o in [p.party_object, p.map, p.pin, p.c] {
            assert_eq!(p.w.get(o).unwrap().script, "kept", "{who:?}: {o:#x}");
        }
    }
}

/// After SetEventScript, an event queued before it with no script of its own shall run the new script when delivered,
/// the name not checked to exist. [SetEventScript 0x00658AA0; `RunEventScript` 0x00698960 reads +0x26C at the delivery]
#[test]
fn an_event_queued_before_set_event_script_runs_the_new_script() {
    let mut p = places();
    let c = p.c;
    let ev = event_value(&mut p.w, c, &[]);
    p.cmd(DELAY_EVENT, &[F(0.0), O(c), ev, Value::String("".into())]);
    p.cmd(SET_EVENT_SCRIPT, &[O(c), Value::Resource("no_such_script.ncs".into())]);
    let queued = p.w.next_given().expect("the event is queued");
    let own = queued.script.as_deref();
    assert_eq!(event_script(&p.w, None, c, queued.event.kind, own), "no_such_script");
}

// ---------------------------------------------------------------------------------------------------------------------
// The event listeners.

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

/// The steps of a listeners' case row run in order, each pushing nothing; then each check of a target, a type and its
/// listeners in order.
fn listeners_case(case: &str, acts: &[Act], checks: &[(Who, i32, &[Who])]) {
    let mut p = places();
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
            p.w.listeners_of(p.id(target), kind),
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
    let cases: [(&str, &[Act], &[(Who, i32, &[Who])]); 15] = [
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
    let cases: [(&str, &[Act], &[(Who, i32, &[Who])]); 13] = [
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
    let cases: [(&str, &[(Who, i32, i32)], &[(Who, i32, bool)]); 15] = [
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
        ("an area off", &[(Area, 0, SCRIPT_EVENT)], &[(Area, SCRIPT_EVENT, true)]),
        (
            "an area on again",
            &[(Area, 0, SCRIPT_EVENT), (Area, 1, SCRIPT_EVENT)],
            &[(Area, SCRIPT_EVENT, false)],
        ),
        (
            "the module off",
            &[(Module, 0, SCRIPT_EVENT)],
            &[(Module, SCRIPT_EVENT, true)],
        ),
        (
            "the module on again",
            &[(Module, 0, SCRIPT_EVENT), (Module, 1, SCRIPT_EVENT)],
            &[(Module, SCRIPT_EVENT, false)],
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
        let mut p = places();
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
