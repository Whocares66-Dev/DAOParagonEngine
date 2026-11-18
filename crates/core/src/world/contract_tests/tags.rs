//! The module's tag index: every object in memory found by its tag, as GetObjectByTag, SetTag, a transition's arrival
//! waypoint and the engine's lookups by tag read it.

use super::*;
use crate::scripting::value::OBJECT_INVALID;

/// When an object is registered under a tag, by being made or by SetTag, the module shall immediately put it first
/// among that tag's objects for GetObjectByTag(tag, n). [`CCModule::SetNamedSlot` 0x00602650, inserting at
/// `FindTagIndex` 0x005FF370's lower bound at 0x00602724; `ForScript_GetObjectByTag` 0x005FF450; SetTag registering
/// again 0x00600270]
#[test]
fn get_object_by_tag_answers_the_latest_registered_first() {
    struct Registered {
        name: &'static str,
        /// The objects made under "gate" (0 a placeable in a, 1 a creature in b, 2 a waypoint in a), then SetTag of these
        /// indices to "gate" (3 a placeable first tagged "door").
        set_tag: &'static [usize],
        found: &'static [usize],
    }
    let rows = [
        Registered {
            name: "as made",
            set_tag: &[],
            found: &[2, 1, 0],
        },
        Registered {
            name: "the oldest tagged again",
            set_tag: &[0],
            found: &[0, 2, 1],
        },
        Registered {
            name: "another given the tag",
            set_tag: &[3],
            found: &[3, 2, 1, 0],
        },
        Registered {
            name: "two given it in turn",
            set_tag: &[1, 3],
            found: &[3, 1, 2, 0],
        },
    ];
    for row in rows {
        let (mut w, _, a, b) = two_areas();
        let os = [
            object(&mut w, a, ObjectType::Placeable, "gate", Vec3::ZERO),
            object(&mut w, b, ObjectType::Creature, "gate", Vec3::ZERO),
            object(&mut w, a, ObjectType::Waypoint, "gate", Vec3::ZERO),
            object(&mut w, a, ObjectType::Placeable, "door", Vec3::ZERO),
        ];
        object(&mut w, a, ObjectType::Waypoint, "Gate", Vec3::ZERO);
        for &i in row.set_tag {
            set_tag(&mut w, os[i], "gate");
        }
        let found: Vec<u32> = (0..=row.found.len() as i32)
            .map(|n| by_tag(&mut w, "gate", n))
            .collect();
        let mut want: Vec<u32> = row.found.iter().map(|&i| os[i]).collect();
        want.push(OBJECT_INVALID);
        assert_eq!(found, want, "{}", row.name);
        assert_eq!(by_tag(&mut w, "gate", -1), OBJECT_INVALID, "{}", row.name);
    }
}

/// When GetObjectByTag is asked for a tag, the module shall immediately compare the tag's first 64 UTF-16 units with the
/// registered tags' first 64, case and all. [`CCModule::FindTagIndex` 0x005FF370: the `CMP DX, word ptr [ECX]` at
/// 0x005FF3FB; `ECString::Left(tag, 0x40)` at 0x00601893 and in 0x005FF450, 0x00602689..0x00602699]
#[test]
fn get_object_by_tag_compares_the_first_64_units_with_their_case() {
    struct Asked {
        name: &'static str,
        registered: String,
        asked: String,
        found: bool,
    }
    let stem = "x".repeat(crate::world::module::TAG_INDEX_UNITS);
    let rows = [
        Asked {
            name: "the same",
            registered: "Chest".into(),
            asked: "Chest".into(),
            found: true,
        },
        Asked {
            name: "lower case",
            registered: "Chest".into(),
            asked: "chest".into(),
            found: false,
        },
        Asked {
            name: "upper case",
            registered: "Chest".into(),
            asked: "CHEST".into(),
            found: false,
        },
        Asked {
            name: "agreeing in the first 64",
            registered: format!("{stem}a"),
            asked: format!("{stem}b"),
            found: true,
        },
        Asked {
            name: "the first 64 alone",
            registered: format!("{stem}a"),
            asked: stem.clone(),
            found: true,
        },
        Asked {
            name: "63 of them",
            registered: format!("{stem}a"),
            asked: stem[1..].to_owned(),
            found: false,
        },
        Asked {
            name: "a tag nobody has",
            registered: "somebody".into(),
            asked: "nobody".into(),
            found: false,
        },
        Asked {
            name: "a longer tag begun by it",
            registered: "gate_north".into(),
            asked: "gate".into(),
            found: false,
        },
    ];
    for row in rows {
        let (mut w, a) = world();
        let o = object(&mut w, a, ObjectType::Placeable, &row.registered, Vec3::ZERO);
        let want = if row.found { o } else { OBJECT_INVALID };
        assert_eq!(by_tag(&mut w, &row.asked, 0), want, "{}", row.name);
    }
}

/// A row of SetTag(o, tag): the object, the tag, the tag it then has, and whether it is then the first of "guard" (the older
/// of two guards it is, made first).
struct Retag {
    name: &'static str,
    who: fn(&World, u32, u32) -> u32,
    tag: &'static str,
    char_type: Option<i32>,
    kept: bool,
    first_of_its_old_tag: bool,
}

/// When a script asks SetTag(o, tag), the object shall immediately take the tag and be the latest registered under it;
/// an empty tag changes nothing, and a refused "player" registers the old tag again. [`SETTAG` 0x006693E0,
/// `RemoveObjectFromTagIndex` 0x00600270, `SetNamedSlot` 0x00602650]
#[test]
fn set_tag_gives_the_tag_and_puts_the_object_first_under_it() {
    let older: fn(&World, u32, u32) -> u32 = |_, a, _| a;
    let rows = [
        Retag {
            name: "a tag as given",
            who: older,
            tag: "Watcher_2 b",
            char_type: None,
            kept: false,
            first_of_its_old_tag: false,
        },
        Retag {
            name: "its own tag: first",
            who: older,
            tag: "guard",
            char_type: None,
            kept: true,
            first_of_its_old_tag: true,
        },
        Retag {
            name: "an empty tag: nothing",
            who: older,
            tag: "",
            char_type: None,
            kept: true,
            first_of_its_old_tag: false,
        },
        Retag {
            name: "Player is another tag",
            who: older,
            tag: "Player",
            char_type: None,
            kept: false,
            first_of_its_old_tag: false,
        },
        Retag {
            name: "player for a creature of type 1",
            who: older,
            tag: "player",
            char_type: Some(1),
            kept: false,
            first_of_its_old_tag: false,
        },
        Retag {
            name: "player refused: the old tag again, first",
            who: older,
            tag: "player",
            char_type: Some(0),
            kept: true,
            first_of_its_old_tag: true,
        },
    ];
    for row in rows {
        let (mut w, area) = world();
        let a = object(&mut w, area, ObjectType::Creature, "guard", Vec3::ZERO);
        let b = object(&mut w, area, ObjectType::Creature, "guard", Vec3::ZERO);
        let o = (row.who)(&w, a, b);
        if let Some(t) = row.char_type {
            of_char_type(&mut w, o, t);
        }
        set_tag(&mut w, o, row.tag);
        let want = if row.kept { "guard" } else { row.tag };
        assert_eq!(tag_of(&w, o), want, "{}", row.name);
        assert_eq!(
            by_tag(&mut w, want, 0),
            if row.kept && !row.first_of_its_old_tag { b } else { o },
            "{}",
            row.name
        );
    }
}

/// If SetTag's object is an area, the module, the party or an id of nothing, or "player" is given to a placeable, then the
/// object shall immediately keep its tag. [`SETTAG` 0x006693E0, the object's cast and the creature's character
/// type]
#[test]
fn set_tag_leaves_what_is_not_an_object_and_player_to_a_creature() {
    let (mut w, area) = world();
    let (module, party) = (w.module(), w.party());
    let chest = object(&mut w, area, ObjectType::Placeable, "chest", Vec3::ZERO);
    of_char_type(&mut w, chest, 1);
    for (o, tag) in [
        (area, "elsewhere"),
        (module, "elsewhere"),
        (party, "elsewhere"),
        (chest, "player"),
    ] {
        let before = tag_of(&w, o);
        set_tag(&mut w, o, tag);
        assert_eq!(tag_of(&w, o), before, "{o}");
    }
    let nothing = gone(&mut w, area);
    set_tag(&mut w, nothing, "elsewhere");
    assert_eq!(by_tag(&mut w, "elsewhere", 0), OBJECT_INVALID);
}

/// A row of the engine's GetObjectIdByTag: what is registered (type, tag) in order, the asked tag, type and skip, and the
/// index found.
struct ById {
    name: &'static str,
    registered: &'static [(ObjectType, &'static str)],
    asked: &'static str,
    kind: ObjectType,
    skip: usize,
    found: Option<usize>,
}

/// When the engine asks for the skip-th object of a type by tag, the module shall immediately walk its index from the
/// tag's case-sensitive lower bound to the first tag differing other than in A-Z case. [`CCModule::GetObjectIdByTag`
/// 0x005FF580: `Left` 0x005FF5BF, `FindTagIndex` 0x005FF5DC, `EqualsNoCase` 0x005FF65B and `JZ` 0x005FF662, the type
/// 0x005FF6CC, the count 0x005FF6D5, none 0x005FF71C; `WideEqualNoCase` 0x004C0350]
#[test]
fn get_object_id_by_tag_walks_from_the_lower_bound_without_case() {
    use ObjectType::{Placeable as P, Waypoint as W};
    let rows = [
        ById {
            name: "the same case",
            registered: &[(W, "wp_gate")],
            asked: "wp_gate",
            kind: W,
            skip: 0,
            found: Some(0),
        },
        ById {
            name: "another case reached",
            registered: &[(W, "wp_gate")],
            asked: "wp_GATE",
            kind: W,
            skip: 0,
            found: Some(0),
        },
        ById {
            name: "no such tag",
            registered: &[(P, "chest")],
            asked: "nobody",
            kind: P,
            skip: 0,
            found: None,
        },
        ById {
            name: "only another type",
            registered: &[(P, "chest")],
            asked: "chest",
            kind: W,
            skip: 0,
            found: None,
        },
        ById {
            name: "below the lower bound: never reached",
            registered: &[(W, "AB")],
            asked: "ab",
            kind: W,
            skip: 0,
            found: None,
        },
        ById {
            name: "above it: reached",
            registered: &[(W, "ab")],
            asked: "AB",
            kind: W,
            skip: 0,
            found: Some(0),
        },
        ById {
            name: "reached before another tag",
            registered: &[(W, "aB")],
            asked: "Ab",
            kind: W,
            skip: 0,
            found: Some(0),
        },
        ById {
            name: "stopped by another tag between",
            registered: &[(W, "aB"), (P, "Ac")],
            asked: "Ab",
            kind: W,
            skip: 0,
            found: None,
        },
        ById {
            name: "another type passed over",
            registered: &[(W, "same"), (P, "same")],
            asked: "same",
            kind: W,
            skip: 0,
            found: Some(0),
        },
        ById {
            name: "skip 0: the newest",
            registered: &[(W, "t"), (P, "t"), (W, "t")],
            asked: "t",
            kind: W,
            skip: 0,
            found: Some(2),
        },
        ById {
            name: "skip 1 counts the type alone",
            registered: &[(W, "t"), (P, "t"), (W, "t")],
            asked: "t",
            kind: W,
            skip: 1,
            found: Some(0),
        },
        ById {
            name: "skip past the last",
            registered: &[(W, "t"), (P, "t"), (W, "t")],
            asked: "t",
            kind: W,
            skip: 2,
            found: None,
        },
        ById {
            name: "a letter outside A to Z is not folded",
            registered: &[(W, "\u{e9}t\u{e9}")],
            asked: "\u{c9}t\u{e9}",
            kind: W,
            skip: 0,
            found: None,
        },
        ById {
            name: "A to Z folded beside it",
            registered: &[(W, "\u{e9}t\u{e9}")],
            asked: "\u{e9}T\u{e9}",
            kind: W,
            skip: 0,
            found: Some(0),
        },
        ById {
            name: "the whole tag",
            registered: &[(W, "gate_north")],
            asked: "gate",
            kind: W,
            skip: 0,
            found: None,
        },
        ById {
            name: "the whole tag in upper case",
            registered: &[(W, "gate_north")],
            asked: "GATE_NORTH",
            kind: W,
            skip: 0,
            found: Some(0),
        },
    ];
    for row in rows {
        let mut w = bare_world();
        let m = w.module();
        let ids: Vec<u32> = row
            .registered
            .iter()
            .map(|&(k, t)| object(&mut w, m, k, t, Vec3::ZERO))
            .collect();
        assert_eq!(
            id_by_tag(&w, row.asked, row.kind, row.skip),
            row.found.map(|i| ids[i]),
            "{}",
            row.name
        );
    }
    let mut w = bare_world();
    let m = w.module();
    let stem = "x".repeat(crate::world::module::TAG_INDEX_UNITS);
    let o = object(&mut w, m, W, &format!("{stem}a"), Vec3::ZERO);
    assert_eq!(id_by_tag(&w, &format!("{stem}B"), W, 0), Some(o), "the first 64 units");
    assert_eq!(id_by_tag(&w, &stem[1..], W, 0), None, "63 of them");
}

/// When the engine asks for a waypoint by its tag, the module shall immediately answer the latest registered waypoint
/// whose tag matches without case, passing over every other type. [`CCModule::GetWaypointIdByTag` 0x005FF890: the type
/// byte from 0x00B59402, `PUSH 0x0` at 0x005FF89B, `GetObjectIdByTag` 0x005FF580]
#[test]
fn a_waypoint_by_tag_is_the_latest_registered_waypoint() {
    let mut w = bare_world();
    let m = w.module();
    assert_eq!(waypoint_by_tag(&w, "wp"), None, "none made");
    let older = object(&mut w, m, ObjectType::Waypoint, "wp", Vec3::ZERO);
    let newest = object(&mut w, m, ObjectType::Waypoint, "wp", Vec3::ZERO);
    object(&mut w, m, ObjectType::Placeable, "wp", Vec3::ZERO);
    object(&mut w, m, ObjectType::Trigger, "wp", Vec3::ZERO);
    object(&mut w, m, ObjectType::Placeable, "chest", Vec3::ZERO);
    assert_eq!(waypoint_by_tag(&w, "wP"), Some(newest));
    assert_eq!(waypoint_by_tag(&w, "chest"), None);
    w.retag(older, "wp");
    assert_eq!(waypoint_by_tag(&w, "wp"), Some(older), "tagged again, the latest");
}

/// When a script asks UT_GetNearestObjectByTag(o, tag, self), the area shall immediately answer the nearest of any type
/// or activity in o's area tagged so without case, o itself only if self is not 0.
/// [`GETSINGLENEARESTOBJECTBYTAG` 0x0066DB20: type -1 and count 1 at 0x0066DBF7..0x0066DC01, self handed on at
/// 0x0066DBF2 and tested at 0x00684B08; `GetNearestObjects` 0x006849C0, the search filter 0x0067FEC0]
#[test]
fn the_nearest_object_by_tag_is_of_any_type_or_activity_in_the_area() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Found {
        Me,
        Near,
        Far,
    }
    struct Case {
        name: &'static str,
        include_self: i32,
        /// The tag of the creature 2 m off (`me` is "guard", a placeable 9 m off "guard").
        near_tag: &'static str,
        near_active: bool,
        found: Found,
    }
    let rows = [
        Case {
            name: "a nearer creature of another case over a farther placeable",
            include_self: 0,
            near_tag: "GUARD",
            near_active: true,
            found: Found::Near,
        },
        Case {
            name: "itself, asked",
            include_self: 1,
            near_tag: "GUARD",
            near_active: true,
            found: Found::Me,
        },
        Case {
            name: "itself, by any int but 0",
            include_self: -5,
            near_tag: "GUARD",
            near_active: true,
            found: Found::Me,
        },
        Case {
            name: "an inactive match",
            include_self: 0,
            near_tag: "guard",
            near_active: false,
            found: Found::Near,
        },
        Case {
            name: "another tag passed over",
            include_self: 0,
            near_tag: "other",
            near_active: true,
            found: Found::Far,
        },
    ];
    for row in rows {
        let (mut w, area) = empty_area();
        let me = object(&mut w, area, ObjectType::Creature, "guard", Vec3::ZERO);
        let far = object(&mut w, area, ObjectType::Placeable, "guard", Vec3::new(9.0, 0.0, 0.0));
        let near = object(
            &mut w,
            area,
            ObjectType::Creature,
            row.near_tag,
            Vec3::new(2.0, 0.0, 0.0),
        );
        active_byte(&mut w, near, row.near_active);
        let module = w.module();
        object(&mut w, module, ObjectType::Creature, "guard", Vec3::new(1.0, 0.0, 0.0));
        let want = match row.found {
            Found::Me => me,
            Found::Near => near,
            Found::Far => far,
        };
        assert_eq!(
            nearest_by_tag_from(&mut w, me, "guard", row.include_self),
            want,
            "{}",
            row.name
        );
    }
}

/// If UT_GetNearestObjectByTag's reference is no placed object, stands in no area, or its area holds no match, then the
/// area shall immediately answer OBJECT_INVALID. [`GETSINGLENEARESTOBJECTBYTAG` 0x0066DB20: `GetObjectById` 0x005D5BE0
/// and `JZ` at 0x0066DBE1, `CCObject::Area` 0x00695180 and `JZ` at 0x0066DBEC, the empty list 0x0066DC15..0x0066DC20]
#[test]
fn the_nearest_object_by_tag_of_no_placed_reference_or_no_match_is_none() {
    #[derive(Clone, Copy)]
    enum Reference {
        AnArea,
        TheModule,
        TheParty,
        NoObject,
        InTheModule,
        MatchElsewhere,
    }
    struct Case {
        name: &'static str,
        reference: Reference,
    }
    let rows = [
        Case {
            name: "an area",
            reference: Reference::AnArea,
        },
        Case {
            name: "the module",
            reference: Reference::TheModule,
        },
        Case {
            name: "the party",
            reference: Reference::TheParty,
        },
        Case {
            name: "no object",
            reference: Reference::NoObject,
        },
        Case {
            name: "an object standing in the module, beside a match",
            reference: Reference::InTheModule,
        },
        Case {
            name: "a match in another area alone",
            reference: Reference::MatchElsewhere,
        },
    ];
    let (mut w, area) = empty_area();
    let elsewhere = super::area(&mut w, "b");
    let module = w.module();
    let in_area = object(&mut w, area, ObjectType::Placeable, "r", Vec3::ZERO);
    object(&mut w, elsewhere, ObjectType::Placeable, "t", Vec3::new(1.0, 0.0, 0.0));
    let in_module = object(&mut w, module, ObjectType::Placeable, "r", Vec3::ZERO);
    object(&mut w, module, ObjectType::Placeable, "t", Vec3::new(1.0, 0.0, 0.0));
    let party = w.party();
    for row in rows {
        let reference = match row.reference {
            Reference::AnArea => elsewhere,
            Reference::TheModule => module,
            Reference::TheParty => party,
            Reference::NoObject => OBJECT_INVALID,
            Reference::InTheModule => in_module,
            Reference::MatchElsewhere => in_area,
        };
        assert_eq!(
            nearest_by_tag_from(&mut w, reference, "t", 1),
            OBJECT_INVALID,
            "{}",
            row.name
        );
    }
}

/// When a script asks GetArea, GetNameStrRef, HasConversation or IsObjectValid of an area, the module or the party, the
/// object shall immediately answer none, 0, 0, and 1 but 0 for the party. [`CClientExoApp::GetObjectById` 0x005D5BE0's
/// cast; GetArea 223, GetNameStrRef 0x00669370, HasConversation 0x0065DB60, IsObjectValid 206]
#[test]
fn areas_the_module_and_the_party_are_not_placed_objects_to_the_object_commands() {
    use crate::scripting::commands::names::{GET_AREA, GET_NAME_STRREF, HAS_CONVERSATION, IS_OBJECT_VALID};
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    let (module, party) = (w.module(), w.party());
    w.get_mut(area).expect("the area").state.insert("has_conversation", 1);
    assert_eq!(ask_of(&mut w, c, GET_AREA, c), Value::Object(area));
    assert_eq!(ask_of(&mut w, c, GET_AREA, area), Value::Object(OBJECT_INVALID));
    assert_eq!(ask_of(&mut w, c, GET_NAME_STRREF, c), Value::Int(-1));
    assert_eq!(ask_of(&mut w, c, GET_NAME_STRREF, area), Value::Int(0));
    assert_eq!(ask_of(&mut w, c, GET_NAME_STRREF, OBJECT_INVALID), Value::Int(0));
    assert_eq!(ask_of(&mut w, c, HAS_CONVERSATION, area), Value::Int(0));
    assert_eq!(ask_of(&mut w, c, IS_OBJECT_VALID, area), Value::Int(1));
    assert_eq!(ask_of(&mut w, c, IS_OBJECT_VALID, module), Value::Int(1));
    assert_eq!(ask_of(&mut w, c, IS_OBJECT_VALID, party), Value::Int(0));
}
