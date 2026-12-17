//! What a script asks of an object's identity: whether an id names one (IsObjectValid), its type (GetObjectType), the
//! resource it was made from (GetResRef), its tag (GetTag), its area (GetArea) and the module's own id (GetModule).

use super::*;
use crate::scripting::commands::names::{
    GET_AREA, GET_ATTACK_TARGET, GET_MODULE, GET_OBJECT_ACTIVE, GET_OBJECT_TYPE, GET_RES_REF, GET_TAG, IS_OBJECT_VALID,
};

/// An id asked of and what the command answers of it.
#[derive(Debug)]
struct Answered {
    name: &'static str,
    id: u32,
    answer: Value,
}

/// When a script asks IsObjectValid of an id, the object table shall immediately answer 1 for any object it holds, an
/// area, the module, a world map and a pin included, and 0 for the party and an id it does not hold. [ISOBJECTVALID
/// 0x006593C0: slot 0x18's cast at 0x006593FD, an area and the module 0x0065940D-0x00659421, a world map and a pin
/// 0x00659423-0x00659434, the party's `JNZ` at 0x00659430, no object's `JZ` at 0x006593F4]
#[test]
fn is_object_valid_answers_whether_the_table_holds_an_object() {
    let (mut w, area) = world();
    let made = |w: &mut World, kind| object(w, area, kind, "t", Vec3::ZERO);
    let module = w.module();
    let [(_, party), (_, map), (_, pin)] = tableless(&mut w);
    #[rustfmt::skip]
    let rows = [
        Answered { name: "a creature", id: made(&mut w, ObjectType::Creature), answer: I(1) },
        Answered { name: "a placeable", id: made(&mut w, ObjectType::Placeable), answer: I(1) },
        Answered { name: "an item", id: made(&mut w, ObjectType::Item), answer: I(1) },
        Answered { name: "a trigger", id: made(&mut w, ObjectType::Trigger), answer: I(1) },
        Answered { name: "a waypoint", id: made(&mut w, ObjectType::Waypoint), answer: I(1) },
        Answered { name: "a store", id: made(&mut w, ObjectType::Store), answer: I(1) },
        Answered { name: "a sound", id: made(&mut w, ObjectType::Sound), answer: I(1) },
        Answered { name: "an area", id: area, answer: I(1) },
        Answered { name: "the module", id: module, answer: I(1) },
        Answered { name: "a world map", id: map, answer: I(1) },
        Answered { name: "a pin", id: pin, answer: I(1) },
        Answered { name: "the party", id: party, answer: I(0) },
        Answered { name: "a destroyed object", id: gone(&mut w, area), answer: I(0) },
        Answered { name: "an id never made", id: MISSING, answer: I(0) },
        Answered { name: "OBJECT_INVALID", id: OBJECT_INVALID, answer: I(0) },
    ];
    for row in rows {
        assert_eq!(
            ask_of(&mut w, area, IS_OBJECT_VALID, row.id),
            row.answer,
            "{}",
            row.name
        );
    }
}

/// When a script asks GetObjectActive of an id, the script command shall immediately answer 1 for an active object of
/// the game's object kinds and 0 for an area, the module, the party, a world map, a pin and an id the table does not
/// hold. [GetObjectProperty 0x00668A20, property 0x8D: the object by `GetObjectById` 0x005D5BE0, whose slot 0x18 cast
/// answers none for those; the answer's 0 pushed where none is found]
#[test]
fn get_object_active_answers_only_for_an_object_of_the_games_kinds() {
    let (mut w, area) = world();
    let made = |w: &mut World, kind| object(w, area, kind, "t", Vec3::ZERO);
    let module = w.module();
    let [(_, party), (_, map), (_, pin)] = tableless(&mut w);
    #[rustfmt::skip]
    let rows = [
        Answered { name: "a creature", id: made(&mut w, ObjectType::Creature), answer: I(1) },
        Answered { name: "a placeable", id: made(&mut w, ObjectType::Placeable), answer: I(1) },
        Answered { name: "an area", id: area, answer: I(0) },
        Answered { name: "the module", id: module, answer: I(0) },
        Answered { name: "the party", id: party, answer: I(0) },
        Answered { name: "a world map", id: map, answer: I(0) },
        Answered { name: "a pin", id: pin, answer: I(0) },
        Answered { name: "an id never made", id: MISSING, answer: I(0) },
    ];
    for row in rows {
        assert_eq!(
            ask_of(&mut w, area, GET_OBJECT_ACTIVE, row.id),
            row.answer,
            "{}",
            row.name
        );
    }
}

/// When a script asks GetObjectType of an id, the object shall immediately answer its OBJECT_TYPE_* mask, 1 shifted by
/// its type byte less 1, and 0 for an id the table does not hold. [GETOBJECTTYPE 0x00659470: the type byte at +0x14
/// shifted at 0x006594AB-0x006594B7; no object's `JZ` at 0x006594A9, 0 at 0x006594A0]
#[test]
fn get_object_type_answers_the_types_mask() {
    let (mut w, area) = world();
    let made = |w: &mut World, kind| object(w, area, kind, "t", Vec3::ZERO);
    let module = w.module();
    let [_, (_, map), (_, pin)] = tableless(&mut w);
    #[rustfmt::skip]
    let rows = [
        Answered { name: "a store", id: made(&mut w, ObjectType::Store), answer: I(16) },
        Answered { name: "a creature", id: made(&mut w, ObjectType::Creature), answer: I(32) },
        Answered { name: "an item", id: made(&mut w, ObjectType::Item), answer: I(64) },
        Answered { name: "a trigger", id: made(&mut w, ObjectType::Trigger), answer: I(128) },
        Answered { name: "a placeable", id: made(&mut w, ObjectType::Placeable), answer: I(512) },
        Answered { name: "a waypoint", id: made(&mut w, ObjectType::Waypoint), answer: I(4096) },
        Answered { name: "a sound", id: made(&mut w, ObjectType::Sound), answer: I(16384) },
        Answered { name: "the module", id: module, answer: I(4) },
        Answered { name: "an area", id: area, answer: I(8) },
        Answered { name: "a pin", id: pin, answer: I(1 << 16) },
        Answered { name: "a world map", id: map, answer: I(1 << 18) },
        Answered { name: "a destroyed object", id: gone(&mut w, area), answer: I(0) },
        Answered { name: "an id never made", id: MISSING, answer: I(0) },
        Answered { name: "OBJECT_INVALID", id: OBJECT_INVALID, answer: I(0) },
    ];
    for row in rows {
        assert_eq!(
            ask_of(&mut w, area, GET_OBJECT_TYPE, row.id),
            row.answer,
            "{}",
            row.name
        );
    }
}

/// When a script asks GetResRef of an id, the object shall immediately answer the resource it was made from as stored
/// (an area and the module their own), and the empty string for a
/// world map, a pin and an id the table does not hold. [GETRESREF 0x006594E0: slot 0x18's +0x1CC at 0x00659595, an
/// area's +0x80 through slot 8 at 0x006595B9, the module's through slot 0x1C at 0x006595F5, the empty string at `JNZ`
/// 0x006595EA and `JZ` 0x00659579]
#[test]
fn get_res_ref_answers_what_the_object_was_made_from() {
    let (mut w, _) = world();
    let module = module_named(&mut w, "the_module", "single player");
    let area = object_from(&mut w, module, ObjectType::Area, "camp_tag", "camp_res");
    let made = |w: &mut World, kind| object_from(w, area, kind, "tag", "Gen_Res01");
    let map = object_from(&mut w, module, ObjectType::Map, "m", "world_map");
    let pin = object_from(&mut w, module, ObjectType::MapPatch, "p", "map_pin");
    #[rustfmt::skip]
    let rows = [
        Answered { name: "a creature", id: made(&mut w, ObjectType::Creature), answer: text("Gen_Res01") },
        Answered { name: "a placeable", id: made(&mut w, ObjectType::Placeable), answer: text("Gen_Res01") },
        Answered { name: "an item", id: made(&mut w, ObjectType::Item), answer: text("Gen_Res01") },
        Answered { name: "a trigger", id: made(&mut w, ObjectType::Trigger), answer: text("Gen_Res01") },
        Answered { name: "a waypoint", id: made(&mut w, ObjectType::Waypoint), answer: text("Gen_Res01") },
        Answered { name: "a store", id: made(&mut w, ObjectType::Store), answer: text("Gen_Res01") },
        Answered { name: "a sound", id: made(&mut w, ObjectType::Sound), answer: text("Gen_Res01") },
        Answered { name: "an area, not its tag", id: area, answer: text("camp_res") },
        Answered { name: "the module", id: module, answer: text("single player") },
        Answered { name: "a world map", id: map, answer: text("") },
        Answered { name: "a pin", id: pin, answer: text("") },
        Answered { name: "a destroyed object", id: gone(&mut w, area), answer: text("") },
        Answered { name: "an id never made", id: MISSING, answer: text("") },
        Answered { name: "OBJECT_INVALID", id: OBJECT_INVALID, answer: text("") },
    ];
    for row in rows {
        assert_eq!(ask_of(&mut w, area, GET_RES_REF, row.id), row.answer, "{}", row.name);
    }
}

/// GetResRef (0x006594E0) reads wsA (+0x1CC), which a save restores from TemplateResRef (`CCObject::LoadFromStruct`
/// 0x00698ED0) apart from the pool reference's name (0x006BE980). Both were written from what `CreatePoolCreatures`
/// (0x00687570) made the creature with, the pool's resource as given: `LoadTemplate`'s wsA (0x006A27B0,
/// `ResRef::ToCString` 0x00A29F40 keeps the extension) and `CreaturePoolRef::Ensure(name)`; nothing else sets either
/// for a pooled creature, so a saved pooled creature answers that name, extension and all, though its template is
/// read by the name without it. (The cleanup's proof gave the two different names, which no save can hold.)
#[test]
fn get_res_ref_of_a_restored_pooled_creature_answers_its_saved_template() {
    let (mut w, area) = world();
    let wolf = object_from(&mut w, area, ObjectType::Creature, "wolf", "wolf");
    w.ensure_pool_ref(wolf, "wolf.utc");
    w.set_pool_available(wolf, false);
    assert_eq!(ask_of(&mut w, area, GET_RES_REF, wolf), text("wolf.utc"));
}

/// When a script asks GetTag of an id, the object shall immediately answer its tag as stored (an area's, the module's
/// and a pin's their own), and the empty string for the party, a world map and an id the table does not hold. [GETTAG
/// 0x006596A0: slot 0x18's +0xB8 at 0x0065973B, an area's +0x180 at 0x00659752, the module's +0x24C at 0x00659766, a
/// pin's +0x130 at 0x0065977A, the empty string at 0x0065976F and 0x00659723]
#[test]
fn get_tag_answers_the_tag_as_stored() {
    let (mut w, _) = world();
    let module = module_named(&mut w, "my_module", "my_module");
    let area = object_from(&mut w, module, ObjectType::Area, "camp_area", "camp");
    let made = |w: &mut World, kind| object_from(w, area, kind, "Gate_Guard", "res");
    let map = object_from(&mut w, module, ObjectType::Map, "wm_wow", "wm_wow");
    let pin = object_from(&mut w, module, ObjectType::MapPatch, "pin_lothering", "pin_lothering");
    let party = w.party();
    #[rustfmt::skip]
    let rows = [
        Answered { name: "a creature", id: made(&mut w, ObjectType::Creature), answer: text("Gate_Guard") },
        Answered { name: "a placeable", id: made(&mut w, ObjectType::Placeable), answer: text("Gate_Guard") },
        Answered { name: "an item", id: made(&mut w, ObjectType::Item), answer: text("Gate_Guard") },
        Answered { name: "a waypoint", id: made(&mut w, ObjectType::Waypoint), answer: text("Gate_Guard") },
        Answered { name: "an area", id: area, answer: text("camp_area") },
        Answered { name: "the module", id: module, answer: text("my_module") },
        Answered { name: "a pin", id: pin, answer: text("pin_lothering") },
        Answered { name: "a world map, not its tag", id: map, answer: text("") },
        Answered { name: "the party", id: party, answer: text("") },
        Answered { name: "an id never made", id: MISSING, answer: text("") },
        Answered { name: "OBJECT_INVALID", id: OBJECT_INVALID, answer: text("") },
    ];
    for row in rows {
        assert_eq!(ask_of(&mut w, area, GET_TAG, row.id), row.answer, "{}", row.name);
    }
}

/// When a script asks GetArea of an id, the object shall immediately answer the area it is in, whoever asks, and
/// OBJECT_INVALID for an area, the module, the party and an id that names no placed object. [GETAREA 0x00655000: the
/// object's +0x254 at 0x00655048, the -1 ESI starts with at 0x0065500C]
#[test]
fn get_area_answers_the_objects_own_area() {
    let (mut w, a) = world();
    let b = area(&mut w, "b");
    let c = creature(&mut w, a, "c", Vec3::ZERO);
    let chest = object(&mut w, b, ObjectType::Placeable, "p", Vec3::ZERO);
    let item = object(&mut w, b, ObjectType::Item, "i", Vec3::ZERO);
    // GetObjectById (0x005D5BE0) rejects even maps and pins placed in an area.
    let map = object(&mut w, a, ObjectType::Map, "m", Vec3::ZERO);
    let pin = object(&mut w, a, ObjectType::MapPatch, "p", Vec3::ZERO);
    let (module, party) = (w.module(), w.party());
    #[rustfmt::skip]
    let rows = [
        Answered { name: "a creature", id: c, answer: O(a) },
        Answered { name: "a placeable", id: chest, answer: O(b) },
        Answered { name: "an item, not the caller's area", id: item, answer: O(b) },
        Answered { name: "a world map", id: map, answer: O(OBJECT_INVALID) },
        Answered { name: "a pin", id: pin, answer: O(OBJECT_INVALID) },
        Answered { name: "an area", id: a, answer: O(OBJECT_INVALID) },
        Answered { name: "the module", id: module, answer: O(OBJECT_INVALID) },
        Answered { name: "the party", id: party, answer: O(OBJECT_INVALID) },
        Answered { name: "an id never made", id: MISSING, answer: O(OBJECT_INVALID) },
        Answered { name: "OBJECT_INVALID", id: OBJECT_INVALID, answer: O(OBJECT_INVALID) },
    ];
    for row in rows {
        assert_eq!(ask_of(&mut w, c, GET_AREA, row.id), row.answer, "{}", row.name);
    }
}

/// When a script asks GetArea or GetAttackTarget, the object shall immediately leave one object in place of its
/// argument, over what was beneath it. [the one handler 0x00655000 of both: one pop, one `StackPushObject`]
#[test]
fn get_area_and_get_attack_target_leave_one_object() {
    let (mut w, a) = world();
    let c = creature(&mut w, a, "c", Vec3::ZERO);
    for (name, command, result) in [
        ("GetArea", GET_AREA, a),
        ("GetAttackTarget", GET_ATTACK_TARGET, OBJECT_INVALID),
    ] {
        let (ran, stack) = run_cells(&mut w, c, command, &[I(7), O(c)], 1);
        assert!(ran, "{name}");
        assert_eq!(stack, [I(7), O(result)], "{name}");
    }
}

/// If a script asks IsObjectValid, GetObjectType, GetResRef, GetTag, GetArea or GetAttackTarget of a cell that is no
/// object, or of nothing, then the object shall immediately fail the script. [`StackPopObject` failing with -639:
/// ISOBJECTVALID at 0x006593D4, GETOBJECTTYPE at 0x0065948C, GETRESREF at 0x0065955B, GETTAG at 0x006596EB, the handler
/// of GETAREA and GETATTACKTARGET 0x00655000 at 0x0065501D]
#[test]
fn an_identity_ask_of_no_object_fails_the_script() {
    let (mut w, a) = world();
    #[rustfmt::skip]
    let commands = [
        ("IsObjectValid", IS_OBJECT_VALID), ("GetObjectType", GET_OBJECT_TYPE), ("GetResRef", GET_RES_REF),
        ("GetTag", GET_TAG), ("GetArea", GET_AREA), ("GetAttackTarget", GET_ATTACK_TARGET),
    ];
    for (name, command) in commands {
        for (case, cells) in [
            ("an int", vec![I(a as i32)]),
            ("a float", vec![F(1.0)]),
            ("a string", vec![text("res")]),
            ("nothing", vec![]),
        ] {
            let (ran, _) = run_cells(&mut w, a, command, &cells, 1);
            assert!(!ran, "{name} of {case}");
        }
    }
}

/// When a script asks GetModule, the module shall immediately leave its own id over what was on the stack, whoever
/// asks, popping nothing; IsObjectValid answers it 1. [GETMODULE 0x00669850: `CClientExoApp::GetModule` at 0x0066985A,
/// the module's +4 at 0x00669866, `StackPushObject` at 0x00669874; ECX from 0x00C327EC, not the command's object]
#[test]
fn get_module_answers_the_modules_own_id_whoever_asks() {
    let (mut w, area) = world();
    let (hero, module) = (w.hero(), w.module());
    for (case, caller) in [
        ("the hero", hero),
        ("an area", area),
        ("the module", module),
        ("no object", OBJECT_INVALID),
    ] {
        let (ran, stack) = run_cells(&mut w, caller, GET_MODULE, &[I(7)], 0);
        assert!(ran, "{case}");
        assert_eq!(stack, [I(7), O(module)], "{case}");
    }
    assert!(is_valid(&mut w, module));
}
