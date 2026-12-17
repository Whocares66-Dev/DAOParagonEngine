//! A placeable's fields: what it holds as made (`InitFields` 0x0074EA90), what its template gives it (`ReadFields`
//! 0x00750370, `InitFromTemplate` 0x0074BB60), its name set by a script (`ForScript_SetLocName` 0x0074CFC0), and what
//! the scripts' getters answer of them.

use super::*;
use crate::scripting::commands::names::{
    DEPRECATED_GET_MAX_HEALTH, GET_PLACEABLE_AUTO_REMOVE_KEY, GET_PLACEABLE_BASE_TYPE, GET_PLACEABLE_KEY_REQUIRED,
    GET_PLACEABLE_KEY_TAG, GET_PLACEABLE_PICK_LOCK_LEVEL, GET_PLACEABLE_POPUP_TEXT, GET_PLACEABLE_STATE,
    GET_PLACEABLE_TREASURE_CATEGORY, GET_PLACEABLE_TREASURE_RANK,
};
use crate::world::objects::placeable::saved::read_fields;
use crate::world::objects::placeables::{IS_BODY_BAG, for_script_set_loc_name};

/// A placeable as made with its template's fields read by its class from these fields by label, each a whole number as
/// the file holds it (read at the field's width); of a label given twice the later stands.
fn read(fields: &[(&'static str, i64)]) -> (World, u32) {
    let (mut w, p) = made();
    read_into(&mut w, p, fields);
    (w, p)
}

/// `read_fields` over `fields` by label, on the placeable `p`.
fn read_into(w: &mut World, p: u32, fields: &[(&'static str, i64)]) {
    use crate::world::state::record::{Label, Value as Field};
    let template = crate::test_support::Fields::of(
        fields
            .iter()
            .map(|&(label, v)| (Label::Name(label), Field::Int(v as i32))),
    );
    read_fields(&mut crate::scripting::delivery::functions(w).game, p, &template);
}

/// A field of the placeable by its path, as its word (`World::object_field`, then `Value::word`).
fn word(w: &World, p: u32, key: &str) -> i32 {
    w.object_field(p, key)
        .and_then(|v| v.word())
        .unwrap_or_else(|| panic!("missing numeric field {key}"))
}

/// When a placeable is made, the placeable shall immediately hold its constructor's fields: AutoRemoveKey 1, a lock of
/// 10, health 0, state 0, cannot-add 1. [CCPlaceable::InitFields 0x0074EA90: 0x0074EC82, 0x0074EC94, 0x0074ECC8,
/// 0x0074ECD2, 0x0074ECFC, 0x0074EEC4, 0x0074EED0, 0x0074EEF0]
#[test]
fn a_placeable_as_made_holds_the_constructors_fields() {
    use crate::game::items::loot::{CANNOT_ADD, DESTROY_WHEN_EMPTY};
    let (w, p) = made();
    let fields = [
        "placeable.lock.key.auto_remove",
        "placeable.lock.pick_lock",
        "placeable.lock.key_required",
        CANNOT_ADD,
        DESTROY_WHEN_EMPTY,
    ]
    .map(|key| word(&w, p, key));
    assert_eq!(fields, [1, 10, 0, 1, 0]);
    assert!(w.placeable(p).unwrap().container.lootable_object.is_none());
    assert_eq!(
        (w.health_of(p), stored(&w, p), transition_playing(&w, p)),
        (0, 0, false)
    );
    assert!(w.is_dead(p), "a template giving no Health leaves it dead");
    assert!(usable_now(&w, p));
}

/// When a template's fields are read, the placeable shall immediately keep each field the template has, as read, and
/// leave each it lacks as it was. [CCPlaceable::ReadFields 0x00750370; ReadFieldINT 0x00A37050: 0x00A37088, 0x00A3708F]
#[test]
fn a_templates_fields_are_kept_as_read_and_a_missing_one_left() {
    struct Case {
        name: &'static str,
        field: &'static str,
        value: i64,
        key: &'static str,
        kept: i32,
    }
    const fn row(name: &'static str, field: &'static str, value: i64, key: &'static str, kept: i32) -> Case {
        Case {
            name,
            field,
            value,
            key,
            kept,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("AutoRemoveKey's low byte", "AutoRemoveKey", 0, "placeable.lock.key.auto_remove", 0),
        row("KeyRequired's low byte", "KeyRequired", 0x101, "placeable.lock.key_required", 1),
        row("TrapFlag's low byte", "TrapFlag", 1, crate::game::traps::TRAP_FLAG, 1),
        row("PickLock whole", "PickLock", 10000, "placeable.lock.pick_lock", 10000),
        row("TrapDisarm whole", "TrapDisarm", -3, "placeable.trap.checks.disarm", -3),
        row("TrapDetection whole", "TrapDetection", 70000, "placeable.trap.checks.detection", 70000),
        row("Rank at +0x6BC", "Rank", 3, "placeable.container.treasure_rank", 3),
        row("TreasureCategory at +0x6C0", "TreasureCategory", 13, "placeable.container.treasure_category", 13),
        row("an INT's 32 bits signed", "PickLock", 0xFFFF_FFFF, "placeable.lock.pick_lock", -1),
        row("a 0 held is read, not taken for absent", "PickLock", 0, "placeable.lock.pick_lock", 0),
        row("Health a signed word", "Health", 0x1_0064, "placeable.durability.health", 100),
        row("MaxHealth a signed word", "MaxHealth", 0xFFFF, "placeable.durability.max_health", -1),
        row("IsBodyBag set", "IsBodyBag", 1, IS_BODY_BAG, 1),
        row("IsBodyBag clear", "IsBodyBag", 0, IS_BODY_BAG, 0),
        row("Static 1 makes it plot", "Static", 1, "protection.plot", 1),
        row("Static 0 leaves plot", "Static", 0, "protection.plot", 0),
        row("Static 2 leaves plot", "Static", 2, "protection.plot", 0),
        row("a field the template lacks", "NotAField", 9, "placeable.lock.pick_lock", 10),
    ];
    for case in cases {
        let (w, p) = read(&[("Health", 1), (case.field, case.value)]);
        assert_eq!(word(&w, p, case.key), case.kept, "{}", case.name);
    }
    let (mut w, p) = read(&[("PickLock", 25), ("Static", 1)]);
    read_into(&mut w, p, &[("Static", 0)]);
    assert_eq!(
        word(&w, p, "placeable.lock.pick_lock"),
        25,
        "missing PickLock retains its value"
    );
    assert!(
        seen_standing(&w, p).protection.plot,
        "Static zero leaves an existing plot flag"
    );
    let (w, p) = read(&[]);
    assert!(
        !seen_standing(&w, p).interaction.interactive,
        "the health's call, with no health"
    );
    let (w, p) = read(&[("Health", 5), ("NotAField", 9)]);
    assert_eq!(word(&w, p, "placeable.durability.health"), 5);
    assert!(seen_standing(&w, p).interaction.interactive);
    let (w, p) = read(&[("Health", 1), ("PickLock", 25)]);
    let keys = [
        "placeable.trap.checks.disarm",
        "placeable.trap.checks.detection",
        "placeable.container.treasure_rank",
        "placeable.container.treasure_category",
    ];
    assert_eq!(keys.map(|k| word(&w, p, k)), [0; 4], "as made");
}

/// When a template gives DieWhenEmpty, the placeable shall immediately keep it, and a non-zero one shall also stop
/// items being added. [CCPlaceable::ReadFields 0x00750370: 0x00750813, 0x0075081B]
#[test]
fn die_when_empty_is_kept_and_a_set_one_stops_adding() {
    use crate::game::items::loot::{CANNOT_ADD, DESTROY_WHEN_EMPTY};
    for (die, cannot_add) in [(1, 1), (0, 0)] {
        let (mut w, p) = made();
        words(&mut w, p).container.cannot_add_items = false;
        read_into(&mut w, p, &[("DieWhenEmpty", die)]);
        assert_eq!(
            (word(&w, p, DESTROY_WHEN_EMPTY), word(&w, p, CANNOT_ADD)),
            (die as i32, cannot_add)
        );
    }
}

/// When a template's fields are read, the placeable shall make them in this order: the health's call, which below 1
/// clears the interactive byte, then Useable's byte over it, then Static's plot. [CCPlaceable::ReadFields 0x00750370:
/// 0x00750491, 0x007506F8, 0x007506FF, 0x00750705, 0x00750748]
#[test]
fn useable_overrides_the_interactivity_set_by_health() {
    #[rustfmt::skip]
    let cases = [("health 0", vec![("Health", 0)], false), ("health below 0", vec![("Health", -4)], false), ("no Health", vec![("MaxHealth", 9)], false), ("health 1", vec![("Health", 1)], true), ("Useable over a dead health", vec![("Health", 0), ("Useable", 1)], true), ("Useable 0 over a living one", vec![("Health", 9), ("Useable", 0)], false), ("Useable 7 is 1", vec![("Health", 9), ("Useable", 7)], true)];
    for (case, fields, interactive) in cases {
        let (w, p) = read(&fields);
        assert_eq!(seen_standing(&w, p).interaction.interactive, interactive, "{case}");
    }
    let (w, p) = read(&[("Useable", 1), ("Static", 1), ("Rank", 2), ("AutoRemoveKey", 1)]);
    assert_eq!(
        [
            "placeable.lock.key.auto_remove",
            "interaction.interactive",
            "protection.plot",
            "placeable.container.treasure_rank"
        ]
        .map(|k| word(&w, p, k)),
        [1, 1, 1, 2]
    );
}

/// When a placeable is made from a template that loads, the placeable shall immediately hold the template's tag,
/// script, appearance and fields. [CCPlaceable::InitFromTemplate 0x0074BB30, 0x0074BB60]
#[test]
fn a_placeable_made_from_its_template_holds_the_templates_fields() {
    /// A template `lever.utp` with its own tag, script, state and appearance.
    struct Lever;
    impl Data for Lever {
        fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
            (resref == "lever.utp").then(|| crate::world::game::ObjectTemplate {
                tag: "the_lever".into(),
                script: "lever_script".into(),
                state: vec![("protection.plot", 1)],
                appearance: 12,
                ..Default::default()
            })
        }
    }
    /// CreateObject's type mask of a placeable.
    const PLACEABLE_TYPE: i32 = 512;
    let mut w = World::default();
    let area = area_of(&mut w);
    // CreateObject makes nothing without the party's controlled creature in an area (0x00669550).
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut no_rules(&mut w).game, hero, false);
    let at = crate::game::commands::Location {
        area,
        position: Vec3::new(3.0, 4.0, 0.0),
        facing: 90.0,
        orientation: None,
    };
    let made = crate::world::objects::create::create_object(
        &mut functions(&mut w, &Lever, None).game,
        PLACEABLE_TYPE,
        "lever",
        at,
        "",
        true,
        crate::scripting::commands::NO_PERM_DEATH_CLEAR,
    );
    let o = seen(&w, made);
    let script = w.script_state(made).unwrap().script.as_str();
    assert_eq!(
        (o.kind, o.tag.as_str(), script, w.model_state(made).unwrap().appearance),
        (ObjectType::Placeable, "the_lever", "lever_script", 12)
    );
    assert!(seen_standing(&w, made).protection.plot);
}

/// When a script sets a placeable's name, the placeable shall immediately hold the LocString's text and string
/// reference whole, what it lacks gone. [CCPlaceable::ForScript_SetLocName 0x0074CFC0: 0x0074CFEF..0x0074CFF5,
/// 0x0074CFFC]
#[test]
fn a_name_set_by_a_script_replaces_the_name_whole() {
    use crate::scripting::commands::names::{GET_NAME, GET_NAME_STRREF};
    let (mut w, p) = made();
    let talk = crate::test_support::Strings::default()
        .string(7, "Unused")
        .string(8, "Lever");
    // GetName (0x0066BBA0) prefers literal text. GetNameStrRef must still expose
    // any associated reference, and stop exposing it once the name is replaced.
    for (literal, reference, shown, id) in [
        (Some("Corpse"), None, "Corpse", -1),
        (Some("Old"), Some(7), "Old", 7),
        (None, Some(8), "Lever", 8),
        (Some("New"), None, "New", -1),
    ] {
        for_script_set_loc_name(&mut w, p, literal.map(str::to_owned), reference);
        let mut ask = |command| call_with(&mut w, Some(&talk), OBJECT_INVALID, command, &[Value::Object(p)]);
        assert_eq!(ask(GET_NAME), [Value::String(shown.into())]);
        assert_eq!(ask(GET_NAME_STRREF), [Value::Int(id)]);
    }
}

/// Which of a placeable's fields a getter answers.
#[derive(Clone, Copy, Debug)]
enum Field {
    Int(&'static str),
    Text(&'static str),
}

/// When a script runs one of the placeable's getters, the script command shall immediately push one value, the
/// placeable's field as stored, and 0, "" or -1 for anything not a placeable. [GETPLACEABLEAUTOREMOVEKEY 0x0065F020,
/// GETPLACEABLEKEYREQUIRED 0x0065F080, GETPLACEABLEKEYTAG 0x0065F0E0, GETPLACEABLEPICKLOCKLEVEL 0x0065F1C0,
/// GETPLACEABLETREASURERANK 0x0065F220, GETPLACEABLETREASURECATEGORY 0x0065F280, GETPLACEABLESTATE 0x0065F590]
#[test]
fn a_placeables_getters_answer_its_fields_and_nothing_else_has_them() {
    use Field::{Int, Text};
    let text = |s: &str| Value::String(s.into());
    #[rustfmt::skip]
    let cases = [
        (GET_PLACEABLE_AUTO_REMOVE_KEY, Int("placeable.lock.key.auto_remove"), Value::Int(7), Value::Int(1), Value::Int(0)),
        (GET_PLACEABLE_KEY_REQUIRED, Int("placeable.lock.key_required"), Value::Int(7), Value::Int(0), Value::Int(0)),
        (GET_PLACEABLE_PICK_LOCK_LEVEL, Int("placeable.lock.pick_lock"), Value::Int(70_000), Value::Int(10), Value::Int(0)),
        (GET_PLACEABLE_TREASURE_RANK, Int("placeable.container.treasure_rank"), Value::Int(70_000), Value::Int(0), Value::Int(0)),
        (GET_PLACEABLE_TREASURE_CATEGORY, Int("placeable.container.treasure_category"), Value::Int(70_000), Value::Int(0), Value::Int(0)),
        (GET_PLACEABLE_KEY_TAG, Text("placeable.lock.key.name"), text("Lab Key_01"), text(""), text("")),
    ];
    for (command, field, set, as_made, not_placeable) in cases {
        let (mut w, p) = made();
        let ask = |w: &mut World, o: u32| call_with(w, None, OBJECT_INVALID, command, &[Value::Object(o)]);
        assert_eq!(ask(&mut w, p), std::slice::from_ref(&as_made), "{}: as made", command);
        let area = w.place(p).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for o in [p, c, area] {
            match (field, &set) {
                (Int(key), Value::Int(v)) => {
                    _ = w.set_object_field(o, key, crate::world::state::record::Value::Int(*v));
                }
                (Text(key), Value::String(v)) => {
                    _ = w.set_object_field(o, key, crate::world::state::record::Value::Text(v.to_string()));
                }
                _ => unreachable!(),
            }
        }
        assert_eq!(ask(&mut w, p), std::slice::from_ref(&set), "{}: as stored", command);
        let module = w.module();
        for o in [c, area, module, OBJECT_INVALID] {
            assert_eq!(
                ask(&mut w, o),
                std::slice::from_ref(&not_placeable),
                "{}: object {o}",
                command
            );
        }
    }
    // GetPlaceableState: the state held, 0 never set, -1 for anything not a placeable; one object popped, one int
    // pushed.
    let (mut w, p) = made();
    let ask = |w: &mut World, o: u32| call_with(w, None, OBJECT_INVALID, GET_PLACEABLE_STATE, &[Value::Object(o)]);
    assert_eq!(ask(&mut w, p), [Value::Int(0)], "never set");
    words(&mut w, p).load(3);
    assert_eq!(ask(&mut w, p), [Value::Int(3)]);
    let area = w.place(p).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let module = w.module();
    for o in [c, area, module, OBJECT_INVALID] {
        assert_eq!(ask(&mut w, o), [Value::Int(-1)], "object {o}");
    }
}

/// When a template is read, the getters shall answer its fields from then on: a whole int past a short's range.
/// [CCPlaceable::ReadFields 0x00750370; GETPLACEABLEPICKLOCKLEVEL 0x0065F1C0; GETPLACEABLETREASURECATEGORY 0x0065F280]
#[test]
fn the_getters_answer_a_templates_fields() {
    #[rustfmt::skip]
    let cases = [(GET_PLACEABLE_AUTO_REMOVE_KEY, "AutoRemoveKey", 0), (GET_PLACEABLE_KEY_REQUIRED, "KeyRequired", 1), (GET_PLACEABLE_PICK_LOCK_LEVEL, "PickLock", 40_000), (GET_PLACEABLE_TREASURE_RANK, "Rank", 40_000), (GET_PLACEABLE_TREASURE_CATEGORY, "TreasureCategory", 40_000)];
    for (command, field, value) in cases {
        let (mut w, p) = read(&[("Rank", 3), ("Health", 1), (field, value)]);
        assert_eq!(
            call_with(&mut w, None, OBJECT_INVALID, command, &[Value::Object(p)]),
            [Value::Int(value as i32)],
            "{field}"
        );
    }
}

/// When an area's instance gives a placeable and a creature a Rank and a TreasureCategory, the placeable shall hold
/// them as its treasure's, which GetPlaceableTreasureRank and GetPlaceableTreasureCategory answer, and the creature as
/// its own, which GetCreatureRank and GetCreatureTreasureCategory answer; neither class's getter answers the other's.
/// [CCPlaceable::ReadFields 0x00750370: +0x6BC at 0x0075099B, +0x6C0; CCCreature::ReadFields 0x006C06F0: +0x4B0,
/// +0xBD0; GETPLACEABLETREASURERANK 0x0065F220 and GETCREATURERANK 0x0066BB30, each answering 0 for the other class]
#[test]
fn a_rank_and_a_category_are_each_classs_own() {
    use crate::scripting::commands::names::{GET_CREATURE_RANK, GET_CREATURE_TREASURE_CATEGORY};
    use crate::world::area::{InstanceValues, instance_state};
    let (mut w, p) = made();
    let area = w.place(p).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let given = |rank, category| InstanceValues {
        rank: Some(rank),
        treasure_category: Some(category),
        ..InstanceValues::default()
    };
    read_into(&mut w, p, &[("Rank", 3), ("TreasureCategory", 13)]);
    for (key, v) in instance_state(&given(5, 7), ObjectType::Creature) {
        w.set_object_field(c, key, crate::world::state::record::Value::Int(v));
    }
    let mut ask = |command, o| call_with(&mut w, None, OBJECT_INVALID, command, &[Value::Object(o)]);
    assert_eq!(ask(GET_PLACEABLE_TREASURE_RANK, p), [Value::Int(3)]);
    assert_eq!(ask(GET_PLACEABLE_TREASURE_CATEGORY, p), [Value::Int(13)]);
    assert_eq!(ask(GET_CREATURE_RANK, c), [Value::Int(5)]);
    assert_eq!(ask(GET_CREATURE_TREASURE_CATEGORY, c), [Value::Int(7)]);
    assert_eq!(ask(GET_PLACEABLE_TREASURE_RANK, c), [Value::Int(0)]);
    assert_eq!(ask(GET_CREATURE_RANK, p), [Value::Int(0)]);
}

/// When a script runs GetPlaceableBaseType(o), the script command shall immediately push the placeable's byte if set,
/// else its BaseType's low 8 bits, else 0. [GETPLACEABLEBASETYPE 0x0065EFC0: 0x0065EFF4, 0x0065EFF6]
#[test]
fn get_placeable_base_type_answers_the_byte_or_its_types_low_8_bits() {
    let base = |v: i32| crate::test_support::TableRows::default().int(93, "BaseType", 7, v);
    let ask = |w: &mut World, data: &dyn Data, o: u32| {
        call_with(
            w,
            Some(data),
            OBJECT_INVALID,
            GET_PLACEABLE_BASE_TYPE,
            &[Value::Object(o)],
        )
    };
    #[rustfmt::skip]
    let cases = [
        ("the table's 220", 7, 220, None, 220),
        ("the low byte of 0x1FF", 7, 0x1FF, None, 0xFF),
        ("the low byte of 0x105", 7, 0x105, None, 5),
        ("-1 is 255", 7, -1, None, 255),
        ("no row for the appearance", 8, 220, None, 0),
        ("the host's byte first", 7, 220, Some(1), 1),
        ("a non-door sight blocker", 7, 0x108, None, 8),
        ("loaded non-blocker", 7, 1, Some(2), 2),
    ];
    for (case, appearance, cell, byte, answer) in cases {
        let (mut w, p) = made_of(appearance);
        if let Some(b) = byte
            && let Some(h) = w.placeable_mut(p)
        {
            h.base_type = Some(b);
        }
        assert_eq!(ask(&mut w, &base(cell), p), [Value::Int(answer)], "{case}");
        w.activity_mut(p).unwrap().active = true;
        let (shapes, blocks) = crate::world::objects::placeables::collision_for(
            w.activity(p).unwrap(),
            w.placeable(p),
            w.model_state(p).unwrap(),
            &base(cell),
        );
        assert_eq!(blocks, matches!(answer, 1 | 8), "sight, {case}");
        assert_eq!(
            matches!(shapes, crate::world::objects::placeables::Shapes::Door { .. }),
            answer == 1,
            "door mask, {case}"
        );
    }
    let (mut w, p) = made_of(7);
    assert_eq!(
        call_with(
            &mut w,
            None,
            OBJECT_INVALID,
            GET_PLACEABLE_BASE_TYPE,
            &[Value::Object(p)]
        ),
        [Value::Int(0)],
        "no tables"
    );
    words(&mut w, p).base_type = Some(1);
    assert_eq!(
        call_with(
            &mut w,
            None,
            OBJECT_INVALID,
            GET_PLACEABLE_BASE_TYPE,
            &[Value::Object(p)]
        ),
        [Value::Int(1)],
        "the byte, no tables"
    );
    let area = w.place(p).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = 7;
    for o in [c, area, OBJECT_INVALID] {
        assert_eq!(ask(&mut w, &base(220), o), [Value::Int(0)], "object {o}");
    }
}

/// When a script runs GetPlaceablePopupText(o), the script command shall immediately push the placeable's LocPopupText
/// resolved through the talk table, else "". [GETPLACEABLEPOPUPTEXT 0x0065F2E0: 0x0065F312, 0x0065F32A, 0x0065F35D,
/// 0x0065F37F; LocString::Resolve 0x004D1D50, 0x004D1E41]
#[test]
fn get_placeable_popup_text_answers_the_resolved_text_of_a_placeable_alone() {
    let talk = crate::test_support::Strings::default().string(77, "Pull the lever");
    let text = |s: &str| [Value::String(s.into())];
    let ask = |w: &mut World, data: Option<&dyn Data>, o: u32| {
        call_with(w, data, OBJECT_INVALID, GET_PLACEABLE_POPUP_TEXT, &[Value::Object(o)])
    };
    let (mut w, p) = made();
    let area = w.place(p).unwrap().area;
    let (q, bare) = (made_in(&mut w, area), made_in(&mut w, area));
    w.placeable_mut(p).unwrap().labels.popup.strref = Some(77);
    w.placeable_mut(q).unwrap().labels.popup.strref = Some(5);
    assert_eq!(ask(&mut w, None, p), text(""), "no talk table yet");
    assert_eq!(ask(&mut w, Some(&talk), p), text("Pull the lever"));
    assert_eq!(ask(&mut w, Some(&talk), p), text("Pull the lever"), "asked again");
    assert_eq!(ask(&mut w, Some(&talk), q), text(""), "a string the table lacks");
    assert_eq!(ask(&mut w, Some(&talk), bare), text(""), "no LocPopupText");
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let module = w.module();
    for o in [c, area, module, OBJECT_INVALID] {
        assert_eq!(ask(&mut w, Some(&talk), o), text(""), "object {o}");
    }
}

/// GETPLACEABLEPOPUPTEXT (0x0065F2E0) calls LocString::GetText (0x004D1EB0) on the placeable's own string. Resolve
/// (0x004D1D50) keeps a lookup's text only where the talk table had the string; one it lacks is left unresolved and
/// looked up again at the next read. (A resolved string's kept text is the one talk table's, `g_tlkTable`, loaded once
/// for the session, which every later read would answer the same: Paragon reads the table at each ask.)
#[test]
fn an_unresolved_popup_text_is_looked_up_again() {
    let (mut w, p) = made();
    words(&mut w, p).labels.popup.strref = Some(77);
    let talk = crate::test_support::Strings::default().string(77, "Pull the lever");
    let lacking = crate::test_support::Strings::default();
    let ask = |w: &mut World, data: &dyn Data| {
        call_with(
            w,
            Some(data),
            OBJECT_INVALID,
            GET_PLACEABLE_POPUP_TEXT,
            &[Value::Object(p)],
        )
    };
    assert_eq!(ask(&mut w, &lacking), [Value::String("".into())]);
    assert_eq!(ask(&mut w, &talk), [Value::String("Pull the lever".into())]);
    assert_eq!(ask(&mut w, &talk), [Value::String("Pull the lever".into())]);
}

/// When a script asks a placeable's maximum health, the placeable shall immediately answer its MaxHealth as kept, 0 as
/// made, apart from its health. [CCPlaceable::GetMaxHealth 0x00750F60; Deprecated_GetMaxHealth 0x0065A2C0, slot +0x128]
#[test]
fn a_placeables_maximum_health_is_its_own_field_apart_from_its_health() {
    let ask =
        |w: &mut World, p: u32| call_with(w, None, OBJECT_INVALID, DEPRECATED_GET_MAX_HEALTH, &[Value::Object(p)]);
    let (mut w, p) = made();
    assert_eq!(ask(&mut w, p), [Value::Int(0)], "as made");
    words(&mut w, p).durability.health = 90;
    assert_eq!(
        ask(&mut w, p),
        [Value::Int(0)],
        "the health neither replaces nor raises it"
    );
    for max in [70, 1, 0, -1, 40_000] {
        words(&mut w, p).durability.max_health = max;
        assert_eq!(ask(&mut w, p), [Value::Int(max)]);
    }
    assert_eq!(w.health_of(p), 90);
}

#[test]
fn audit_save_template_state_and_body_bag_visibility_are_applied_together() {
    // CCPlaceable::ReadFields 0x00750370 calls SetIsBodyBag 0x0074BD70
    // and reads InitialState before Useable, including on the instance pass.
    let (world, id) = read(&[("IsBodyBag", 1), ("InitialState", 3)]);
    assert_eq!(
        (
            stored(&world, id),
            crate::world::objects::scene::scene_alpha(&world, id)
        ),
        (3, 0.0)
    );
}
