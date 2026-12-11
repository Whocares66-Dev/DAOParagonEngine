use super::{aoe_of, apply_area_state};
use crate::save::savegame::SaveTree;
use crate::save::test_support::saved_effect;
use paragon_assets::save::find_save;
use paragon_core::game::combat::aoe::AoeData;
use paragon_core::game::effects::DURATION_TEMPORARY;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{SavedAoe, SavedEffect};

/// An area with an area of effect at (1, 2, 3) facing 90, its script "plate" and tag "t", its own fields `a`:
/// (world, area of effect).
fn aoe_world(a: AoeData) -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
    let id = w.add(
        ObjectType::AreaOfEffect,
        "t",
        "",
        area,
        paragon_core::math::Vec3::new(1.0, 2.0, 3.0),
    );
    w.place_mut(id).unwrap().set_facing(90.0);
    w.script_state_mut(id).unwrap().script = "plate".into();
    w.insert_part(id, a);
    (w, id)
}

/// The struct `aoe_of` writes for the area of effect of [`aoe_world`] with the fields `a`.
fn saved(a: AoeData) -> SavedAoe {
    let (w, id) = aoe_world(a);
    aoe_of(
        w.get(id).unwrap(),
        w.aoe(id),
        w.place(id).unwrap(),
        w.script_state(id).unwrap(),
    )
    .unwrap()
}

/// `CCAreaOfEffectObject::SaveToStruct` (0x007E4C70) writes the object's own fields first (`CCObject::SaveToStruct`
/// 0x00697EE0 at 0x007E4C79): its id, place, turn, event script and tag.
#[test]
fn save_to_struct_0x007e4c70_writes_the_objects_own_fields() {
    let (w, id) = aoe_world(AoeData::default());
    let (o, place) = (w.get(id).unwrap(), w.place(id).unwrap());
    let s = aoe_of(o, w.aoe(id), place, w.script_state(id).unwrap()).unwrap();
    assert_eq!(s.id, Some(id));
    assert_eq!(s.position, Some([1.0, 2.0, 3.0]));
    assert_eq!(s.orientation, Some(place.saved_rotation(o, None).to_array()));
    assert_eq!(
        (s.event_script.as_deref(), s.tag.as_deref()),
        (Some("plate"), Some("t"))
    );
}

/// `CCAreaOfEffectObject::SaveToStruct` (0x007E4C70) writes each of the area of effect's own fields as it stands,
/// one row a field (the struct's field, the write and the object's offset).
#[test]
fn save_to_struct_0x007e4c70_writes_each_field_as_it_stands() {
    type Row = (&'static str, fn(&mut AoeData), fn(&SavedAoe) -> bool);
    let rows: [Row; 14] = [
        (
            "16603 (`SetInt32` at 0x007E4C8C): the row, +0x4CC",
            |a| a.row = 10,
            |s| s.row == Some(10),
        ),
        (
            "16604 (`SetUInt8` at 0x007E4CA7): the shape byte, +0x483: S",
            |a| a.shape = b'S',
            |s| s.shape == Some(b'S'),
        ),
        ("16604: the shape byte R", |a| a.shape = b'R', |s| s.shape == Some(b'R')),
        ("16604: the shape byte 0", |a| a.shape = 0, |s| s.shape == Some(0)),
        (
            "16605-16607 (`SetFloat` at 0x007E4CBA, 0x007E4CCD, 0x007E4CE0): radius, width and length (+0x468, +0x46C, +0x470), each its own and unchanged",
            |a| (a.radius, a.width, a.length) = (0.25, 1.5, 2.75),
            |s| (s.radius, s.width, s.length) == (Some(0.25), Some(1.5), Some(2.75)),
        ),
        (
            "16608 (`SetInt32` at 0x007E4CFB): the creator's id, +0x4AC",
            |a| a.creator = 7,
            |s| s.creator == Some(7),
        ),
        (
            "16608: an invalid creator is -1 as an Int32",
            |a| a.creator = OBJECT_INVALID,
            |s| s.creator == Some(OBJECT_INVALID) && s.creator.unwrap() as i32 == -1,
        ),
        (
            "16609 (`SetUInt32` at 0x007E4D16): the milliseconds left, +0x4B8, as the countdown left them",
            |a| (a.duration_ms, a.duration_type) = (70, DURATION_TEMPORARY),
            |s| s.duration_ms == Some(70),
        ),
        (
            "16610 (`SetUInt8` at 0x007E4D29): the duration type, +0x4BC",
            |a| a.duration_type = DURATION_TEMPORARY,
            |s| s.duration_type == Some(DURATION_TEMPORARY),
        ),
        (
            "16611 (`SetUInt8` at 0x007E4D44): whether its placing at its owner is pending, +0x4C4: pending",
            |a| a.linked = true,
            |s| s.linked == Some(true),
        ),
        ("16611: not pending", |a| a.linked = false, |s| s.linked == Some(false)),
        (
            "16750 and 16751 (`SetInt32` at 0x007E4D57 and 0x007E4D6A): its ability (+0x4D4) and its flags (+0x4DC)",
            |a| (a.ability, a.flags) = (12, 5),
            |s| (s.ability, s.flags) == (Some(12), Some(5)),
        ),
        (
            "16752 (`SetUInt8` at 0x007E4D95): whether it was applied at a location, +0x4A4: stationary",
            |a| a.stationary = true,
            |s| s.stationary == Some(true),
        ),
        (
            "16752: not stationary",
            |a| a.stationary = false,
            |s| s.stationary == Some(false),
        ),
    ];
    for (case, set, written) in rows {
        let mut data = AoeData::default();
        set(&mut data);
        assert!(written(&saved(data)), "{case}");
    }
}

/// No write of 0x007E4C70 reads +0x118, +0x49C, +0x4D8 or the corners (+0x4C8): two areas of effect that differ
/// only in owner, effect, first heartbeat and corners save the same.
#[test]
fn save_to_struct_0x007e4c70_writes_no_owner_effect_heartbeat_or_corners() {
    let one = saved(AoeData {
        owner: 3,
        effect: 9,
        heartbeat_pending: true,
        ..Default::default()
    });
    let other = saved(AoeData {
        owner: OBJECT_INVALID,
        effect: -1,
        heartbeat_pending: false,
        corners: [paragon_core::math::Vec2::new(1.0, 1.0); 4],
        ..Default::default()
    });
    assert_eq!(one, other);
}

/// The party-wide properties are the hero's record alone (SavegameHeroicPartyStatList 16352): Lyna/Slot_10's
/// property 2001 (index 1) reads 1589 from any creature in the game; read from the save and written back. Skipped
/// without the save.
#[test]
fn the_party_wide_properties_come_from_the_heroes_record() {
    let Some(path) = find_save("Lyna/Slot_10") else {
        return;
    };
    let save = crate::savegame::open(&path).expect("save");
    let save_hero = save.hero.as_ref().expect("hero");
    let saved = save_hero
        .heroic_party_stats
        .iter()
        .find(|s| s.property == 1)
        .expect("index 1 (2001) in the hero's record");
    assert_eq!(saved.base, Some(1589.0));
    assert!(
        save.party
            .as_ref()
            .unwrap()
            .pool
            .iter()
            .all(|m| m.heroic_party_stats.is_empty()),
        "no other record holds it"
    );
    let mut world = World::default();
    for s in &save_hero.heroic_party_stats {
        let saved = paragon_core::world::properties::property::SavedProperty {
            index: s.property,
            base: s.base.unwrap_or(0.0),
            ..Default::default()
        };
        paragon_core::world::properties::save::restore_party_property(&mut world, &saved);
    }
    let party = paragon_core::world::properties::save::party_properties_saved(&world);
    assert!(party.iter().any(|p| p.index == 1 && p.base == 1589.0));
    // Written back by capture for the hero only.
    let again =
        crate::save::capture::game_record::capture(&world, None, &SaveTree::default(), &Default::default(), &|_, _| {
            None
        })
        .expect("capture");
    assert!(
        again
            .hero
            .as_ref()
            .unwrap()
            .heroic_party_stats
            .iter()
            .any(|s| s.property == 1 && s.base == Some(1589.0))
    );
    assert!(
        again
            .party
            .as_ref()
            .unwrap()
            .pool
            .iter()
            .all(|m| m.heroic_party_stats.is_empty())
    );
}

/// The saved effects `ids` with the priorities `priorities`, read back onto a new area as the load does it, the
/// effects at load time 100.
fn read_effect_list(ids: &[i32], priorities: &[i32]) -> (World, u32) {
    let saved: Vec<SavedEffect> = ids
        .iter()
        .zip(priorities)
        .map(|(&id, &priority)| SavedEffect {
            id,
            saved_priority: Some(priority),
            ..saved_effect()
        })
        .collect();
    let mut world = World::default();
    let module = world.module();
    let area = world.add(ObjectType::Area, "area", "area", module, paragon_core::math::Vec3::ZERO);
    apply_area_state(&mut world, area, &[], &saved);
    (world, area)
}

/// `EffectList::ReadFromSave` (0x00A64B10): each element of the save's list (0x40EF) is one effect on the holder's
/// list, in the save's order (index 0 up to the count, 0x00A64B80..0x00A64BFC; `AddEffect` 0x00A64900 pushes it
/// last).
#[test]
fn effect_list_read_from_save_lists_every_saved_effect_in_order() {
    let (world, area) = read_effect_list(&[3, 1, 2], &[1, 1, 1]);
    let ids: Vec<i32> = world
        .effects(area)
        .unwrap()
        .with_invalid()
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, [3, 1, 2]);
}

/// Each listed effect is filled by `CGameEffect::ReadFromSave` (0x00A64BDE): its id is the save's, and its fields
/// come back as they were saved.
#[test]
fn effect_list_read_from_save_fills_each_effect_from_its_saved_struct() {
    let (world, area) = read_effect_list(&[41], &[981]);
    let e = &world.effects(area).unwrap().with_invalid()[0];
    assert_eq!(
        (e.id, e.kind, e.duration_type),
        (41, 1014, paragon_core::game::effects::DURATION_TEMPORARY)
    );
    assert_eq!((e.creator, e.ability, e.flags), (77, 10_001, 0x30));
    assert_eq!((e.animation, e.priority), (148, 981));
    assert_eq!(e.script.ints(), [7, 8]);
    assert_eq!(e.engine.ints(), [1, 2, 3]);
}

/// The loop only reads and lists (0x00A64BDE, 0x00A64BE6): an effect read back is not applied, and comes back valid
/// (+0x48 left 0), so it can be the list's top.
#[test]
fn effect_list_read_from_save_lists_the_effects_valid_and_unapplied() {
    let (world, area) = read_effect_list(&[41], &[981]);
    let o = world.effects(area).unwrap();
    let e = &o.with_invalid()[0];
    assert!(!e.invalid && !e.top_skipped);
    assert_eq!(
        e.engine.flags(),
        [1],
        "its engine flags are the save's, none set by an apply"
    );
    assert_eq!(
        paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
        Some(41)
    );
}

/// The top after the read is the one `AddEffect` (0x00A64900) leaves adding each in order: the highest priority
/// above 0, the latest of equals (`JG` at 0x00A6493A: a new effect takes the top at a priority no lower).
#[test]
fn effect_list_read_from_save_leaves_the_latest_highest_priority_on_top() {
    let (world, area) = read_effect_list(&[1, 2, 3, 4], &[5, 9, 9, 3]);
    let o = world.effects(area).unwrap();
    assert_eq!(
        paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
        Some(3)
    );
    let (world, area) = read_effect_list(&[1, 2], &[0, 0]);
    let o = world.effects(area).unwrap();
    assert_eq!(
        paragon_core::game::effects::animation::top_animation_effect(o).map(|e| e.id),
        None,
        "no top at priority 0"
    );
}

/// A save with no effects gives the holder none (`JZ` 0x00A64B71, `JBE` 0x00A64B88).
#[test]
fn effect_list_read_from_save_an_empty_list_gives_no_effects() {
    let (world, area) = read_effect_list(&[], &[]);
    assert!(world.effects(area).unwrap().with_invalid().is_empty());
}
