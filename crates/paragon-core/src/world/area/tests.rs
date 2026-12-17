use super::*;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A placed creature before the template and instance are read.
fn placed_creature() -> (crate::world::World, u32) {
    let mut world = crate::world::World::default();
    let id = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    (world, id)
}

/// script.ldf's `EVENT_TYPE_SPAWN`, the event `World::add_to_area` queues at an object's first entry.
const SPAWN: i32 = 3;

/// An instance block whose EnabledEvents switches SPAWN off.
fn spawn_off() -> InstanceReactions {
    InstanceReactions {
        enabled_events: vec![SPAWN],
        ..Default::default()
    }
}

/// A trigger made from a template whose script is `template_core`, with the instance block `reactions`.
fn trigger_with(w: &mut World, reactions: &InstanceReactions) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    add_trigger(
        w,
        area,
        TriggerObject {
            restored: false,
            class: 0,
            tag: "t",
            template: "t",
            at: Vec3::ZERO,
            active: true,
            template_locals: Some(TemplateLocals {
                script: "template_core".into(),
                locals: Locals::default(),
            }),
            region_script: "",
            reactions,
            music: None,
        },
        |_| {},
    )
}

/// The script's SetLocation of `o` into `area` at `at`.
fn set_location(w: &mut World, o: u32, area: u32, at: Vec3) {
    let game = &mut crate::scripting::delivery::functions(w).game;
    crate::game::commands::script_commands::set_location(game, o, area, at, None);
}

/// `o` set into a new area by the script's SetLocation.
fn set_into_another_area(w: &mut World, o: u32) {
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    set_location(w, o, other, Vec3::ZERO);
}

/// Whether the due queue contains a SPAWN for `to`, consuming up to the first match.
fn spawned(w: &mut World, to: u32) -> bool {
    std::iter::from_fn(|| w.next_due_to()).any(|(t, q)| t == to && q.event.kind == SPAWN)
}

/// `CCTrigger::ReadFields` (0x007993C0) disables the instance's listed events before entry.
/// `CCTrigger::SetLocation` (0x0079B6B0) queues SPAWN to the trigger immediately if enabled
/// and records the first entry even if SPAWN was disabled (0x0079B79F).
#[test]
fn a_trigger_gets_spawn_only_on_first_entry_and_only_if_enabled() {
    let none = crate::scripting::value::OBJECT_INVALID;
    for (reactions, enabled) in [(spawn_off(), false), (InstanceReactions::default(), true)] {
        let mut w = World::default();
        let t = trigger_with(&mut w, &reactions);
        let spawns: Vec<_> = std::iter::from_fn(|| w.next_due_to())
            .filter(|(_, q)| q.event.kind == SPAWN)
            .map(|(to, q)| (to, q.event.target, q.event.creator, q.at))
            .collect();
        let first = (t, none, none, w.world_ms());
        assert_eq!(
            spawns.as_slice(),
            enabled.then_some(first).as_slice(),
            "enabled={enabled}"
        );
        w.script_state_mut(t).unwrap().disabled_events.clear();
        set_into_another_area(&mut w, t);
        assert!(!spawned(&mut w, t), "second entry, initially enabled={enabled}");
    }
}

/// `CCTrigger::SetLocation` (0x0079B6B0): after its SPAWN the base `CCObject::SetLocation` (CALL 0x00696F90 at
/// 0x0079B7A9) puts the trigger in the area at the position given.
#[test]
fn set_location_0x0079b6b0_then_the_base_set_location_places_the_trigger() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let t = w.add(
        ObjectType::Trigger,
        "t",
        "t",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    let at = Vec3::new(3.0, 4.0, 0.0);
    set_location(&mut w, t, area, at);
    let o = w.place(t).unwrap();
    assert_eq!((o.area, o.position), (area, at));
    assert!(spawned(&mut w, t), "the first entry's SPAWN queued");
}

/// `CCArea::ReadPlaceableList` (0x00683380) adds the placeable after `LoadFromAreaInstance`
/// (0x0074EFE0) has read the disabled events (0x0069AF5F) or restored its first-entry flag.
/// Only AddWaitingObjects (0x0067F420) invokes SetLocation (0x00750B10) and queues SPAWN.
#[test]
fn only_a_fresh_placeable_with_spawn_enabled_receives_spawn() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let [fresh, disabled, restored] = ["fresh", "disabled", "restored"]
        .map(|tag| w.add_waiting(None, ObjectType::Placeable, tag, "p", area, Vec3::ZERO));
    w.read_instance_reactions(fresh, &InstanceReactions::default());
    w.read_instance_reactions(disabled, &spawn_off());
    w.mark_spawned(restored);
    assert!(!std::iter::from_fn(|| w.next_due_to()).any(|(_, q)| q.event.kind == SPAWN));
    w.enter_waiting_objects(&[area], &crate::game::NoTables);
    let queued: Vec<_> = std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| q.event.kind == SPAWN)
        .map(|(to, _)| to)
        .collect();
    assert_eq!(queued, [fresh]);
}

/// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0): the template first (0x0074F0BE), then the instance's fields
/// over it (`ReadFields` 0x00750370 at 0x0074F0FA), each read with the current value as its default: a field the
/// instance has replaces the template's, one it lacks leaves it.
#[test]
fn load_from_area_instance_0x0074f0fa_the_instances_fields_go_over_the_templates() {
    use crate::test_support::Fields;
    use crate::world::state::record::{Label::Name, Value::Int};
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    let template = Fields::of([
        (Name("TeamId"), Int(-1)),
        (Name("Rank"), Int(1)),
        (Name("PickLock"), Int(30)),
        (Name("Useable"), Int(1)),
        (Name("Health"), Int(5)),
    ]);
    let instance = Fields::of([(Name("TeamId"), Int(134)), (Name("Useable"), Int(0))]);
    let mut f = crate::scripting::delivery::functions(&mut w);
    crate::world::objects::placeable::saved::read_fields(&mut f.game, p, &template);
    crate::world::objects::placeable::saved::read_fields(&mut f.game, p, &instance);
    assert_eq!(w.standing(p).unwrap().allegiance.team, 134);
    assert!(!w.standing(p).unwrap().interaction.interactive);
    assert_eq!(w.placeable(p).map(|h| h.container.treasure_rank), Some(1));
    assert_eq!(w.placeable(p).map(|h| h.lock.pick_lock), Some(30));
}

/// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0): an instance with no TemplateResRef loads no template (the `JZ`
/// at 0x0074F0A7), but its own fields are still read (0x0074F0FA) and the add still follows the load.
#[test]
fn load_from_area_instance_0x0074f0a7_an_instance_without_a_template_still_reads_its_fields() {
    use crate::test_support::Fields;
    use crate::world::state::record::{Label::Name, Value::Int};
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    let instance = Fields::of([(Name("TeamId"), Int(134)), (Name("PickLock"), Int(20))]);
    let mut f = crate::scripting::delivery::functions(&mut w);
    crate::world::objects::placeable::saved::read_fields(&mut f.game, p, &instance);
    drop(f);
    let plot = InstanceReactions {
        plot: Some(true),
        ..Default::default()
    };
    w.read_instance_reactions(p, &plot);
    w.add_to_area(p);
    assert_eq!(w.standing(p).unwrap().allegiance.team, 134);
    assert_eq!(w.placeable(p).map(|h| h.lock.pick_lock), Some(20));
    assert!(w.standing(p).unwrap().protection.plot);
    assert!(spawned(&mut w, p));
}

/// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0): the CCObject part of the placeable's reader (0x0069AAD0, from
/// `ReadFields` at 0x007503C9) reads the instance's EventScript and Plot over the template's before the add.
#[test]
fn load_from_area_instance_0x007503c9_the_instances_object_block_goes_over_the_templates() {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    w.script_state_mut(p).unwrap().script = "template_core".into();
    w.standing_mut(p).unwrap().protection.plot = false;
    w.read_instance_reactions(
        p,
        &InstanceReactions {
            event_script: Some("instance_core".into()),
            plot: Some(true),
            ..Default::default()
        },
    );
    assert_eq!(w.script_state(p).unwrap().script, "instance_core");
    assert!(w.standing(p).unwrap().protection.plot);
    // An instance without the block keeps the template's.
    let q = w.add(ObjectType::Placeable, "q", "q", 0, Vec3::ZERO);
    w.script_state_mut(q).unwrap().script = "template_core".into();
    w.read_instance_reactions(q, &InstanceReactions::default());
    assert_eq!(w.script_state(q).unwrap().script, "template_core");
}

/// 0x006C0A13 (`MOVZX EDX, AL`) and 0x006C0A26: the template's NoPermDeath byte is +0xBD8 as it is, widened.
/// 0x006C0A68 (`TEST AL, AL`, `SETNZ AL`) and 0x006C0A70: SetObjectInteractive is given whether IsSelectable is not
/// 0.
#[test]
fn read_fields_0x006c06f0_no_perm_death_is_widened_and_is_selectable_is_its_truth() {
    let death = |v| CreatureTemplateBytes {
        no_perm_death: Some(v),
        ..Default::default()
    };
    let selectable = |v| CreatureTemplateBytes {
        is_selectable: Some(v),
        ..Default::default()
    };
    // (case, the bytes, the state)
    assert!(creature_template_state(&CreatureTemplateBytes::default()).is_empty());
    let cases = [
        ("NoPermDeath 1", death(1), ("creature.profile.no_permanent_death", 1)),
        ("NoPermDeath 0", death(0), ("creature.profile.no_permanent_death", 0)),
        (
            "NoPermDeath, the byte not its truth",
            death(200),
            ("creature.profile.no_permanent_death", 200),
        ),
        ("IsSelectable 1", selectable(1), ("interaction.interactive", 1)),
        ("IsSelectable 7", selectable(7), ("interaction.interactive", 1)),
        ("IsSelectable 0", selectable(0), ("interaction.interactive", 0)),
    ];
    for (case, bytes, state) in cases {
        assert_eq!(creature_template_state(&bytes), [state], "{case}");
    }
}

/// 0x006C0AB5 and 0x006C0AC0: the instance's Trackable is +0xB94 as the int it holds; an instance without it writes
/// nothing.
#[test]
fn read_fields_0x006c06f0_an_instances_trackable_is_stored_as_its_int() {
    let state = |trackable| {
        let values = InstanceValues {
            trackable,
            ..Default::default()
        };
        instance_state(&values, ObjectType::Creature)
    };
    for trackable in [0, 1, -3] {
        assert_eq!(state(Some(trackable)), [("creature.concealment.trackable", trackable)]);
    }
    assert!(state(None).is_empty());
}

/// The instance's read follows the template's with the flag as it then stands for its default (0x006C0A46): its
/// IsSelectable stands over the template's, and an instance without one leaves the template's.
#[test]
fn read_fields_0x006c06f0_an_instances_is_selectable_stands_over_its_templates() {
    use crate::world::state::record::Value::Int;
    for (template, instance, expected) in [
        (1, Some(false), false),
        (1, None, true),
        (0, Some(true), true),
        (0, None, false),
    ] {
        let (mut world, id) = placed_creature();
        let bytes = CreatureTemplateBytes {
            is_selectable: Some(template),
            ..Default::default()
        };
        let fields = InstanceValues {
            is_selectable: instance,
            ..Default::default()
        };
        for (key, value) in creature_template_state(&bytes)
            .into_iter()
            .chain(instance_state(&fields, ObjectType::Creature))
        {
            assert!(world.set_object_field(id, key, Int(value)), "{key}");
        }
        assert_eq!(
            world.standing(id).unwrap().interaction.interactive,
            expected,
            "{template}, {instance:?}"
        );
    }
}

/// 0x006C0B87 (`CResRef::CopyLowered`): a found DialogResRef is the creature's dialog in lower case, and
/// HasConversation is then 1. 0x006C0B6E: with no DialogResRef the copy and the HasConversation byte are both
/// jumped past. `CResRef::IsNotEmpty` (0x00A29F60) tests only the name's first byte (+0x21, `SETNZ` at 0x00A29F65):
/// a name of one character is set.
#[test]
fn read_fields_0x006c06f0_the_dialog_is_kept_in_lower_case_with_has_conversation() {
    for (dialog, kept, has_dialog) in [
        ("PRE100_Duncan_Talk", "pre100_duncan_talk", true),
        ("", "", false),
        ("X", "x", true),
    ] {
        let (mut world, id) = placed_creature();
        load_template_dialog(world.get_mut(id).unwrap(), dialog);
        let o = world.get(id).unwrap();
        assert_eq!(o.dialog.conversation, kept);
        assert_eq!(o.dialog.is_set(), has_dialog, "{dialog}");
    }
}

/// A restored placeable stands between the rooms of the file's placeable at its place, whatever that one's
/// template, and between none when it has been moved (`CCArea::ReadPlaceableList` 0x00683380: X failing 0x006835B4
/// `JZ 0x0068369c` or 0x006835C3 `JNZ 0x006836a2`, Y failing `Math::IsWithinTolerance` 0x004EDDE0 at 0x006835F1 `JZ
/// 0x006836a2`).
#[test]
fn a_restored_placeables_rooms_are_the_file_placeables_at_its_place() {
    let file = [(Vec2::new(1.0, 2.0), (3, 4)), (Vec2::new(5.0, 6.0), (7, -1))];
    assert_eq!(saved_placeable_rooms(Vec2::new(5.0, 6.0), file), (7, -1));
    assert_eq!(saved_placeable_rooms(Vec2::new(5.0, 6.001), file), (-1, -1));
    assert_eq!(saved_placeable_rooms(Vec2::new(5.001, 6.0), file), (-1, -1));
    // The ends are inside: the tolerance itself still matches (the float 1e-6 at 0x00B0D94C).
    assert_eq!(
        saved_placeable_rooms(Vec2::new(1e-6, 0.0), [(Vec2::new(0.0, 0.0), (2, 2))]),
        (2, 2)
    );
}

/// SavegameAreaTriggerType (16112) and the corresponding save structs (DAOLib SAVE_WRITER.md,
/// “The trigger base”). The area's template-backed kinds share -1. Only the two audio
/// regions with reverb stay off the trigger list (CCTrigger::SetLocation, 0x0079B6B0).
#[test]
fn trigger_classes_select_the_save_struct_area_kind_and_trigger_list() {
    for (class, label, kind, listed) in [
        (None, "TRGR", -1, true),
        (Some(-1), "TRGR", -1, true),
        (Some(0), "TRGR", -1, true),
        (Some(1), "TRAT", -1, true),
        (Some(2), "TRTP", -1, true),
        (Some(3), "TRAR", 3, false),
        (Some(4), "TRAV", 4, false),
        (Some(5), "TRAM", 5, true),
        (Some(6), "TRGR", -1, true),
        (Some(9), "TRGR", -1, true),
    ] {
        assert_eq!(trigger_save_label(class), label, "{class:?}");
        assert_eq!(trigger_kind(class), kind, "{class:?}");
        assert_eq!(on_area_trigger_list(kind), listed, "{class:?}");
    }
    for (kind, saved) in [(-1, 0), (3, 3), (4, 4), (5, 5)] {
        assert_eq!(trigger_type_of(kind), saved, "kind {kind}");
    }
}

/// `CAppearance::SizeFromAprBase` (0x00748A40) uses Height_F only for gender 2.
/// Only missing cells leave the 0.6 and 1.8 presets in place.
#[test]
fn apr_base_size_uses_the_gender_column_and_preserves_explicit_zeroes() {
    let full = &[("PerSpace", 0.45), ("Height", 1.75), ("Height_F", 1.55)][..];
    let no_space = &[("Height", 1.75), ("Height_F", 1.55)][..];
    for (cells, gender, radius, height) in [
        (full, 0, 0.45, 1.75),
        (full, 1, 0.45, 1.75),
        (full, 2, 0.45, 1.55),
        (full, 3, 0.45, 1.75),
        (no_space, 0, 0.6, 1.75),
        (no_space, 1, 0.6, 1.75),
        (no_space, 2, 0.6, 1.55),
        (no_space, 3, 0.6, 1.75),
        (&[("Height", 1.7)], 1, 0.6, 1.7),
        (&[("PerSpace", 0.4)], 1, 0.4, 1.8),
        (&[("Height", 1.75)], 2, 0.6, 1.8),
        (&[], 2, 0.6, 1.8),
        (&[("PerSpace", 0.0), ("Height_F", 0.0)], 2, 0.0, 0.0),
        (&[("Height", 0.0)], 1, 0.6, 0.0),
    ] {
        let read = |column: &str| cells.iter().find(|(c, _)| *c == column).map(|(_, v)| *v);
        assert_eq!(
            size_from_apr_base(read, gender),
            AprBaseSize { radius, height },
            "{cells:?}, {gender}"
        );
        assert_eq!(height_from_apr_base(read, gender), height, "{cells:?}, {gender}");
    }
}

/// `SetRadius` (0x007484A0) and `SetHeight` (0x007484E0) store the diagonal across the diameter and height.
#[test]
fn appearance_size_is_the_diagonal() {
    for (radius, height, diagonal) in [
        (0.0, 0.0, 0.0),
        (0.5, 1.5, 1.802_775_6),
        (0.6, 1.8, 2.163_330_8),
        (1.5, 4.0, 5.0),
    ] {
        let size = AprBaseSize { radius, height };
        assert!((size.size() - diagonal).abs() < 1e-6, "{size:?}");
    }
}

/// A creature the siege's pool made is saved under its resource's name, and must come back under its template's:
/// with the extension on, no model or template is found and the creature stands bodiless, its commands never
/// carried out (#411; `CreatePool` 0x006598D0 takes a resource, `create_object` strips the extension).
#[test]
fn a_pooled_creature_comes_back_under_its_templates_name() {
    assert_eq!(template_name("arl101cr_undead.utc"), "arl101cr_undead");
    assert_eq!(template_name("ARL101CR_UNDEAD.UTC"), "ARL101CR_UNDEAD");
    assert_eq!(template_name("arl101cr_undead"), "arl101cr_undead");
    assert_eq!(template_name("é"), "é");
}

/// A store template that loads, its script `store_core` and its one variable TEMPLATE_VAR 1.
fn loads() -> TemplateLocals {
    let mut locals = Locals::default();
    locals.ints.insert("TEMPLATE_VAR".into(), 1);
    TemplateLocals {
        script: "store_core".to_owned(),
        locals,
    }
}

/// `Store::LoadFromStruct` (0x007EB7F0) reads the area's fields only over a loaded template: the store is active as
/// the area has it and the area's variables lie over the template's. `CCArea::ReadStoreList` (0x0067AC00): a store
/// that loads joins the area, the add-to-area slot +0xF8 called with the area and the store's location (`PUSH EBX`
/// / `LEA EAX,[ESI + 0x120]` at 0x0067AD22, 0x0067AE09): it is the area's object, where it was read, under its tag
/// and template.
#[test]
fn read_store_list_0x0067ac00_a_loaded_store_joins_the_area_with_the_areas_fields() {
    for active in [false, true] {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "area", 0, Vec3::ZERO);
        let at = Vec3::new(3.0, 4.0, 1.0);
        let id = add_store(
            &mut world,
            area,
            "store_x",
            "store_tpl",
            at,
            active,
            Some(loads()),
            |_| {},
        )
        .expect("a store whose template loads is placed");
        let area_vars = InstanceReactions {
            ints: vec![("AREA_VAR".into(), 2)],
            ..Default::default()
        };
        world.read_instance_reactions(id, &area_vars);
        let o = world.get(id).expect("the store is in the world");
        assert_eq!(o.kind, ObjectType::Store);
        assert_eq!((o.tag.as_str(), o.resref.as_str()), ("store_x", "store_tpl"));
        let place = world.place(id).unwrap();
        assert_eq!((place.area, place.position), (area, at));
        assert_eq!(world.activity(id).unwrap().active, active);
        let s = world.script_state(id).unwrap();
        assert_eq!(s.script, "store_core");
        assert_eq!(s.locals.ints.get("TEMPLATE_VAR"), Some(&1));
        assert_eq!(s.locals.ints.get("AREA_VAR"), Some(&2));
    }
}

/// A store whose template does not load fails `Store::LoadFromStruct` (0x007EB997 answers the template's load) and
/// `CCArea::ReadStoreList` deletes it (0x0067AD17, 0x0067ADFA): no store is placed, but the id its constructor took
/// (`CCObject::CCObject` 0x00699670, `CGameObjectArray::AddObject`) stays spent, so what comes after numbers on
/// past it. The stores are made one after another in the list's order (0x0067AD2C, 0x0067AE1C), each taking its id
/// at its construction: their ids rise in that order.
#[test]
fn read_store_list_0x0067ac00_stores_take_ids_in_list_order_past_a_failed_one() {
    let mut world = World::default();
    let first = add_store(&mut world, 0, "s1", "s1", Vec3::ZERO, true, Some(loads()), |_| {}).unwrap();
    let failed = add_store(&mut world, 0, "s2", "s2", Vec3::ZERO, true, None, |_| {});
    let third = add_store(&mut world, 0, "s3", "s3", Vec3::ZERO, true, Some(loads()), |_| {}).unwrap();
    assert_eq!(failed, None);
    assert_eq!(third, first + 2);
    assert!(world.get(first + 1).is_none());
    assert_eq!(world.get(third).map(|o| o.tag.as_str()), Some("s3"));
}
