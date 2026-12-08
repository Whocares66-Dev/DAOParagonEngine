use super::*;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world with one placed creature, the object whose dialog a template's load fills.
fn listened() -> (crate::world::World, u32) {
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
        },
        |_| {},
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

/// Whether a SPAWN is queued to `to`, the queue drained.
fn spawned(w: &mut World, to: u32) -> bool {
    std::iter::from_fn(|| w.next_due_to()).any(|(t, q)| t == to && q.event.kind == SPAWN)
}

/// `CCTrigger::ReadFields` (0x007993C0) runs `CCObject::ReadFields` before the trigger joins the area (0x00687C82):
/// an instance whose EnabledEvents lists SPAWN (inserted in +0x28C at 0x0069AF5F) is sent none at its first entry;
/// without the instance switching it off, the trigger's first entry sends its SPAWN.
#[test]
fn read_fields_0x0069af5f_a_triggers_switched_off_spawn_is_not_sent() {
    for (case, reactions, sent) in [
        ("switched off", spawn_off(), false),
        ("not switched off", InstanceReactions::default(), true),
    ] {
        let mut w = World::default();
        let t = trigger_with(&mut w, &reactions);
        assert_eq!(spawned(&mut w, t), sent, "{case}");
    }
}

/// `CCTrigger::SetLocation` (0x0079B6B0) pushes a trigger on its area's +0x1C0 (0x0079B716) only when its class's
/// slots 0x1D4 and 0x1D8 answer 0: the plain trigger, the transition and the trap (read as -1) and the music region
/// do; the reverb and sounds regions do not.
#[test]
fn set_location_0x0079b6b0_only_the_reverb_and_sounds_regions_stay_off_the_trigger_list() {
    assert!(!on_area_trigger_list(REVERB_REGION));
    assert!(!on_area_trigger_list(SOUNDS_REGION));
    assert!(on_area_trigger_list(MUSIC_REGION));
    for saved in [None, Some(0), Some(1), Some(2), Some(6)] {
        assert!(on_area_trigger_list(trigger_kind(saved)), "{saved:?}");
    }
}

/// When a trigger first enters an area, it shall queue SPAWN to itself, due at once, the event naming no creator
/// and no target of its own (the trigger is the queue entry's caller and target, not the event's).
/// [`CCTrigger::SetLocation` 0x0079B6B0: 0x0079B71B-0x0079B78D]
#[test]
fn set_location_0x0079b6b0_the_first_entry_queues_spawn_from_and_to_the_trigger_now() {
    let mut w = World::default();
    let t = trigger_with(&mut w, &InstanceReactions::default());
    let spawns: Vec<_> = std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| q.event.kind == SPAWN)
        .collect();
    assert_eq!(spawns.len(), 1);
    let (to, q) = &spawns[0];
    let none = crate::scripting::value::OBJECT_INVALID;
    assert_eq!((*to, q.event.target, q.event.creator), (t, none, none));
    assert_eq!(q.at, w.world_ms());
}

/// `CCTrigger::SetLocation` (0x0079B6B0): +0x500 is set at 0x0079B79F whether or not SPAWN was enabled (the `JNZ`
/// at 0x0079B731 skips only the event): a trigger whose SPAWN was off gets none later, its SPAWN switched on again.
/// The flag set (`TEST EAX, EAX; JNZ` at 0x0079B723), a trigger set into another area is sent no second SPAWN.
#[test]
fn set_location_0x0079b6b0_a_second_entry_sends_no_spawn() {
    for (case, reactions) in [("SPAWN off", spawn_off()), ("SPAWN on", InstanceReactions::default())] {
        let mut w = World::default();
        let t = trigger_with(&mut w, &reactions);
        spawned(&mut w, t);
        w.script_state_mut(t).unwrap().disabled_events.clear();
        set_into_another_area(&mut w, t);
        assert!(!spawned(&mut w, t), "{case}");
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

/// `CCArea::ReadPlaceableList` (0x00683380) loads a placeable (0x0074EFE0, its ReadFields at 0x0074F0FA) before
/// adding it to the area (0x006834DA): the instance's switched-off SPAWN, read first, holds back the add's SPAWN.
#[test]
fn read_fields_0x0069af5f_a_placeables_switched_off_spawn_read_before_the_add_is_not_sent() {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    w.read_instance_reactions(p, &spawn_off());
    w.add_to_area(p);
    assert!(!spawned(&mut w, p));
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

/// `CCArea::ReadPlaceableList` (0x00683380) adds the placeable once `LoadFromAreaInstance` (0x0074EFE0) has
/// returned: one a save restored (its first-entry flag set by its load) is sent no SPAWN, one placed fresh is sent
/// one.
#[test]
fn load_from_area_instance_0x0074efe0_the_add_follows_the_load_and_a_restored_one_gets_no_spawn() {
    let mut w = World::default();
    let fresh = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    let restored = w.add(ObjectType::Placeable, "q", "q", 0, Vec3::ZERO);
    w.read_instance_reactions(fresh, &InstanceReactions::default());
    w.add_to_area(fresh);
    w.mark_spawned(restored);
    w.add_to_area(restored);
    let queued: Vec<_> = std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| q.event.kind == SPAWN)
        .map(|(to, _)| to)
        .collect();
    assert!(queued.contains(&fresh) && !queued.contains(&restored));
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

/// Each byte is read with the creature's own as its default (0x006C09FA, 0x006C0A46): a template without the field
/// writes nothing of it, and the one it has does not write the other.
#[test]
fn read_fields_0x006c06f0_a_template_without_a_byte_leaves_the_creatures_own() {
    assert!(creature_template_state(&CreatureTemplateBytes::default()).is_empty());
    let mut state: std::collections::HashMap<&str, i32> = [
        ("creature.profile.no_permanent_death", 1),
        ("interaction.interactive", 0),
    ]
    .into();
    let read = |state: &mut std::collections::HashMap<&str, i32>, bytes| {
        state.extend(creature_template_state(&bytes));
        (
            state["creature.profile.no_permanent_death"],
            state["interaction.interactive"],
        )
    };
    let selectable = CreatureTemplateBytes {
        is_selectable: Some(1),
        ..Default::default()
    };
    assert_eq!(read(&mut state, selectable), (1, 1));
    let death = CreatureTemplateBytes {
        no_perm_death: Some(0),
        ..Default::default()
    };
    assert_eq!(read(&mut state, death), (0, 1));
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
    let template = creature_template_state(&CreatureTemplateBytes {
        is_selectable: Some(1),
        ..Default::default()
    });
    let unselectable = InstanceValues {
        is_selectable: Some(false),
        ..Default::default()
    };
    for (instance, interactive) in [(unselectable, 0), (InstanceValues::default(), 1)] {
        let mut state: std::collections::HashMap<&str, i32> = template.iter().copied().collect();
        state.extend(instance_state(&instance, ObjectType::Creature));
        assert_eq!(state["interaction.interactive"], interactive);
    }
}

/// 0x006C0B87 (`CResRef::CopyLowered`): a found DialogResRef is the creature's dialog in lower case, and
/// HasConversation is then 1. 0x006C0B6E: with no DialogResRef the copy and the HasConversation byte are both
/// jumped past. `CResRef::IsNotEmpty` (0x00A29F60) tests only the name's first byte (+0x21, `SETNZ` at 0x00A29F65):
/// a name of one character is set.
#[test]
fn read_fields_0x006c06f0_the_dialog_is_kept_in_lower_case_with_has_conversation() {
    for (dialog, kept) in [("PRE100_Duncan_Talk", "pre100_duncan_talk"), ("", ""), ("X", "x")] {
        let (mut world, id) = listened();
        load_template_dialog(world.get_mut(id).unwrap(), dialog);
        let o = world.get(id).unwrap();
        assert_eq!(o.dialog.conversation, kept);
        assert_eq!(o.dialog.is_set(), !dialog.is_empty(), "{dialog}");
    }
}

/// `CResRef::IsNotEmpty` (0x00A29F60): an instance's empty Conversation over a template's set one is an empty
/// resref, and HasConversation's byte becomes 0.
#[test]
fn is_not_empty_0x00a29f60_an_empty_instance_conversation_is_no_conversation() {
    let (mut w, area) = crate::test_support::world();
    let c = crate::test_support::creature(&mut w, area, 1, crate::math::Vec3::ZERO);
    load_template_dialog(w.get_mut(c).unwrap(), "template_dlg");
    w.read_instance_reactions(
        c,
        &InstanceReactions {
            conversation: Some(String::new()),
            ..Default::default()
        },
    );
    assert!(!w.get(c).unwrap().dialog.is_set());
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

/// The kinds a save keeps come back as the area's load makes them: the regions as themselves (`CCTrigger::Create`
/// 0x0067A690 cases 3 to 5), the template triggers as template triggers, and a class past 5 or none as a plain one
/// (Create's default case; 16112's default 0 at 0x00687B9D).
#[test]
fn a_triggers_kind_survives_its_save() {
    for kind in [-1, 3, 4, 5] {
        assert_eq!(trigger_kind(Some(trigger_type_of(kind))), kind);
    }
    assert_eq!([Some(1), Some(2), Some(9), None].map(trigger_kind), [-1; 4]);
}

/// Each class has its struct; none, a negative one and one past the music region are the plain trigger's.
#[test]
fn a_trigger_is_saved_as_its_classs_struct() {
    assert_eq!(trigger_save_label(Some(0)), "TRGR");
    assert_eq!(trigger_save_label(Some(MUSIC_REGION)), "TRAM");
    assert_eq!(trigger_save_label(Some(REVERB_REGION)), "TRAR");
    assert_eq!([None, Some(-1), Some(6)].map(trigger_save_label), ["TRGR"; 3]);
}

/// A row of apr_base as `cell` reads it: the columns given, none other.
fn row(cells: &'static [(&'static str, f32)]) -> impl Fn(&str) -> Option<f32> {
    move |column| cells.iter().find(|(c, _)| *c == column).map(|(_, v)| *v)
}

/// `CAppearance::SizeFromAprBase` (0x00748A40, the GetFloat at 0x00748A77): the radius is the row's PerSpace,
/// whatever the gender. The gender byte 2 reads Height_F (0x00748A7C-0x00748A8B), any other gender Height
/// (0x00748A9C).
#[test]
fn size_from_apr_base_0x00748a40_radius_is_per_space_and_a_woman_reads_height_f() {
    let cells = row(&[("PerSpace", 0.45), ("Height", 1.75), ("Height_F", 1.55)]);
    for (gender, height) in [(0, 1.75), (1, 1.75), (FEMALE_GENDER, 1.55), (3, 1.75)] {
        let size = size_from_apr_base(&cells, gender);
        assert_eq!((size.radius, size.height), (0.45, height), "{gender}");
    }
}

/// A row with no PerSpace keeps the preset radius 0.6 (0x00748A4D), and one with no cell in the height column the
/// preset height 1.8 (0x00748A5D): GetFloat writes only a cell it finds. A woman's row without Height_F keeps the
/// preset, not the man's Height.
#[test]
fn size_from_apr_base_0x00748a40_a_missing_cell_keeps_the_preset() {
    let size = |cells, gender| size_from_apr_base(row(cells), gender);
    let preset = |radius, height| AprBaseSize { radius, height };
    assert_eq!(size(&[("Height", 1.7)], 1), preset(PRESET_RADIUS, 1.7));
    assert_eq!(size(&[("PerSpace", 0.4)], 1), preset(0.4, PRESET_HEIGHT));
    assert_eq!(size(&[("Height", 1.75)], FEMALE_GENDER).height, PRESET_HEIGHT);
    assert_eq!(size(&[], FEMALE_GENDER), preset(PRESET_RADIUS, PRESET_HEIGHT));
}

/// A cell found holding 0 is stored as 0, the radius's and the height's: only a missing cell takes the preset.
#[test]
fn size_from_apr_base_0x00748a40_a_found_zero_is_kept() {
    let size = size_from_apr_base(row(&[("PerSpace", 0.0), ("Height_F", 0.0)]), FEMALE_GENDER);
    assert_eq!(
        size,
        AprBaseSize {
            radius: 0.0,
            height: 0.0
        }
    );
    assert_eq!(size.size(), 0.0);
}

/// Once `SetRadius` (0x00748AB9) and `SetHeight` (0x00748AC8) have run, +0x68 is sqrt((2 radius)^2 + height^2).
#[test]
fn size_from_apr_base_0x00748a40_size_is_the_diagonal() {
    let size = size_from_apr_base(row(&[("PerSpace", 0.5), ("Height", 1.5)]), 1);
    assert!((size.size() - (1.0f32 + 1.5 * 1.5).sqrt()).abs() < 1e-6);
    let preset = size_from_apr_base(row(&[]), 1);
    assert!((preset.size() - (1.2f32 * 1.2 + 1.8 * 1.8).sqrt()).abs() < 1e-6);
}

/// The height handed to `SetHeight` (0x00748AC8) is the gender's column over the 1.8 preset, the PerSpace cell
/// having no part in it: a reader of the height alone gets what the whole size holds.
#[test]
fn size_from_apr_base_0x00748a40_height_alone_matches_the_size() {
    let full = row(&[("PerSpace", 0.4), ("Height", 1.75), ("Height_F", 1.55)]);
    let no_space = row(&[("Height", 1.75), ("Height_F", 1.55)]);
    for gender in [0, 1, FEMALE_GENDER, 3] {
        let height = height_from_apr_base(&full, gender);
        assert_eq!(height, size_from_apr_base(&full, gender).height, "{gender}");
        assert_eq!(height, height_from_apr_base(&no_space, gender), "{gender}");
    }
    assert_eq!(height_from_apr_base(row(&[("PerSpace", 0.4)]), 1), PRESET_HEIGHT);
    assert_eq!(height_from_apr_base(row(&[("Height", 0.0)]), 1), 0.0);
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
        let area_vars = |l: &mut Locals| _ = l.ints.insert("AREA_VAR".into(), 2);
        let id = add_store(
            &mut world,
            area,
            "store_x",
            "store_tpl",
            at,
            active,
            Some(loads()),
            area_vars,
            |_| {},
        )
        .expect("a store whose template loads is placed");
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
    let first = add_store(
        &mut world,
        0,
        "s1",
        "s1",
        Vec3::ZERO,
        true,
        Some(loads()),
        |_| {},
        |_| {},
    )
    .unwrap();
    let mut read = false;
    let area_vars = |_: &mut Locals| read = true;
    let failed = add_store(&mut world, 0, "s2", "s2", Vec3::ZERO, true, None, area_vars, |_| {});
    assert!(
        !read,
        "the area's fields (+0x5C) are skipped when the template fails (JZ at 0x007EB941)"
    );
    let third = add_store(
        &mut world,
        0,
        "s3",
        "s3",
        Vec3::ZERO,
        true,
        Some(loads()),
        |_| {},
        |_| {},
    )
    .unwrap();
    assert_eq!(failed, None);
    assert_eq!(third, first + 2);
    assert!(world.get(first + 1).is_none());
    assert_eq!(world.get(third).map(|o| o.tag.as_str()), Some("s3"));
}
