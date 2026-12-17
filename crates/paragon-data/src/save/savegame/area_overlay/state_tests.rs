use super::{aoe_of, apply_area_state};
use crate::save::savegame::saved_objects::apply_creature;
use crate::save::test_support::{captured, party_world, saved_effect};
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
    // 0x00697EE0 writes the yaw about +Z. A quarter turn has sin(45°) = cos(45°).
    let [x, y, z, w] = s.orientation.expect("area effect orientation");
    assert_eq!((x, y), (0.0, 0.0));
    let half = std::f32::consts::FRAC_1_SQRT_2;
    assert!((z - half).abs() < 1e-6 && (w - half).abs() < 1e-6, "{z}, {w}");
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

/// CreatureProperties::Load (0x00795E30) and WriteToSave (0x00797000) use list 16352
/// only on the hero. Lyna/Slot_10 has 1589 for property 2001 (list index 1).
#[test]
fn the_party_wide_properties_come_from_the_heroes_record() {
    let stats = if let Some(path) = find_save("Lyna/Slot_10") {
        let save = crate::savegame::open(&path).expect("save");
        let stats = save.hero.expect("hero").heroic_party_stats;
        assert!(stats.iter().any(|s| s.property == 1 && s.base == Some(1589.0)));
        assert!(save.party.unwrap().pool.iter().all(|m| m.heroic_party_stats.is_empty()));
        stats
    } else {
        vec![paragon_formats::save::Stat {
            property: 1,
            base: Some(1589.0),
            ..Default::default()
        }]
    };
    let (mut world, ids) = party_world(&[("follower", 1)]);
    let hero = world.hero();
    let mut record = paragon_formats::save::SavedCreature {
        heroic_party_stats: stats,
        has_stats: true,
        ..Default::default()
    };
    apply_creature(
        &mut paragon_core::scripting::delivery::functions(&mut world),
        hero,
        &record,
    );
    // A follower's conflicting value must not overwrite the party's.
    record
        .heroic_party_stats
        .iter_mut()
        .find(|s| s.property == 1)
        .unwrap()
        .base = Some(42.0);
    apply_creature(
        &mut paragon_core::scripting::delivery::functions(&mut world),
        ids[0],
        &record,
    );
    for id in [hero, ids[0]] {
        assert_eq!(
            world.property(id, 2001, paragon_core::world::properties::PropertyValue::Base),
            1589.0
        );
    }
    let party = paragon_core::world::properties::save::party_properties_saved(&world);
    assert!(party.iter().any(|p| p.index == 1 && p.base == 1589.0));
    let again = captured(&world);
    assert!(!again.party.as_ref().unwrap().pool.is_empty());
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

/// EffectList::ReadFromSave (0x00A64B10) appends in save order. AddEffect (0x00A64900) gives the latest
/// effect with the highest positive priority the top animation. A missing or empty list leaves none.
#[test]
fn restored_area_effects_keep_their_order_and_top_animation() {
    for (entries, top) in [
        (vec![], None),
        (vec![(41, 981)], Some(41)),
        (vec![(3, 1), (1, 1), (2, 1)], Some(2)),
        (vec![(1, 5), (2, 9), (3, 9), (4, 3)], Some(3)),
        (vec![(1, 0), (2, 0)], None),
    ] {
        let saved: Vec<_> = entries
            .iter()
            .map(|&(id, priority)| SavedEffect {
                id,
                saved_priority: Some(priority),
                ..saved_effect()
            })
            .collect();
        let (mut world, area) = crate::save::test_support::bare_area();
        apply_area_state(&mut world, area, &[], &saved);
        let effects = world.effects(area).unwrap();
        let restored: Vec<_> = effects.with_invalid().iter().map(|e| (e.id, e.priority)).collect();
        assert_eq!(restored, entries);
        assert_eq!(
            paragon_core::game::effects::animation::top_animation_effect(effects).map(|e| e.id),
            top,
            "{entries:?}"
        );
        // ReadFromSave fills the list without applying its effects (0x00A64BDE, 0x00A64BE6).
        for effect in effects.with_invalid() {
            assert!(!effect.invalid && !effect.top_skipped && !effect.started);
            assert_eq!(
                (effect.kind, effect.duration_type, effect.animation),
                (1014, DURATION_TEMPORARY, 148)
            );
            assert_eq!((effect.creator, effect.ability, effect.flags), (77, 10_001, 0x30));
            assert_eq!(effect.script.ints(), [7, 8]);
            assert_eq!(effect.engine.ints(), [1, 2, 3]);
            assert_eq!(effect.engine.flags(), [1]);
        }
    }
}
