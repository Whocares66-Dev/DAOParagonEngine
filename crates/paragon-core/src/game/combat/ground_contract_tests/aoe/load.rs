//! A load: the saved fields read back (`CCAreaOfEffectObject::ReadFields` 0x007E5060), the owner found again by the
//! effect that names it (the apply's second branch, 0x007A0230 at 0x007A0360), the loading mode's attach
//! (`AttachToObject` 0x007E64D0) and the placing at the owner (`RestoreState` 0x007E6410, the update 0x007E4AF0, slot
//! 62 `SetLocation` 0x007E60D0).

use super::*;
use crate::game::combat::aoe::{owned_areas_of_effect, read_fields, update_area_of_effect};
use crate::game::combat::contract_support::Listing::*;
use crate::game::effects::DURATION_TEMPORARY;

/// An area effect made in a new area, tagged "SET_BY_SCRIPT" as its object's load left it, then given `saved`: (world,
/// its id).
fn loaded(saved: AoeData) -> (World, u32) {
    let (mut w, area) = scan_world();
    let id = w.add(ObjectType::AreaOfEffect, "SET_BY_SCRIPT", "", area, Vec3::ZERO);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &PERSISTENT;
    read_fields(f.game.world, f.game.tables, id, saved);
    (w, id)
}

/// When an area effect is loaded, the area effect shall immediately hold its saved row, shape, sizes, creator, time
/// left, duration type, ability, flags, stationary and placing. [ReadFields 0x007E5060: 0x007E5266..0x007E53AC,
/// 0x007E53B2..0x007E53F0; SetShape 0x007E4920]
#[test]
fn a_loaded_area_effect_holds_its_saved_fields() {
    let saved = |shape, radius, width, length| AoeData {
        row: SPHERE_ROW,
        shape,
        radius,
        width,
        length,
        creator: 33,
        duration_ms: 1200,
        duration_type: DURATION_TEMPORARY,
        linked: true,
        ability: 11,
        flags: 5,
        stationary: true,
        ..AoeData::default()
    };
    // (case, shape saved, radius, width, length saved, radius held)
    let cases: [(&str, u8, f32, f32, f32, f32); 4] = [
        ("a rectangle: its radius the half diagonal", b'R', 9.0, 3.0, 4.0, 2.5),
        ("a sphere: its sizes as saved", b'S', 5.0, 3.0, 4.0, 5.0),
        ("no shape: its sizes as saved", 0, 7.0, 8.0, 9.0, 7.0),
        ("another byte: as saved", b'X', 5.0, 3.0, 4.0, 5.0),
    ];
    for (case, shape, radius, width, length, held) in cases {
        let (w, id) = loaded(saved(shape, radius, width, length));
        let a = record(&w, id);
        let fields = |a: &AoeData| {
            (
                a.row,
                a.shape,
                a.width,
                a.length,
                a.creator,
                a.duration_ms,
                a.duration_type,
                a.linked,
                a.ability,
            )
        };
        assert_eq!(fields(a), fields(&saved(shape, radius, width, length)), "{case}");
        assert_eq!((a.radius, a.flags, a.stationary), (held, 5, true), "{case}");
    }
}

/// After an area effect is loaded, the area effect shall never run the engine's heartbeat, saved pending or not.
/// [ReadFields 0x007E5060 at 0x007E53F5; Update 0x007E4AF0 at 0x007E4B63]
#[test]
fn a_loaded_area_effect_never_has_the_engines_heartbeat() {
    let (mut w, id) = loaded(AoeData {
        row: SPHERE_ROW,
        shape: b'S',
        radius: 3.0,
        heartbeat_pending: true,
        ..AoeData::default()
    });
    w.script_state_mut(id).unwrap().script = "plate".into();
    assert!(!record(&w, id).heartbeat_pending);
    for _ in 0..2 {
        assert!(
            with_scripts(&mut w, |f| {
                update_area_of_effect(&mut f.game, id, 16.0);
            })
            .is_empty()
        );
    }
}

/// When an area effect is loaded, the area effect shall immediately take its row's Label as its tag over the one its
/// object's load gave it, found first by that tag. [ReadFields 0x007E5060: 0x007E5442 through 0x00696590, 0x00602650 at
/// 0x007E54A5]
#[test]
fn a_loaded_area_effect_is_tagged_with_its_rows_label() {
    let (mut w, area) = scan_world();
    let id = w.add(ObjectType::AreaOfEffect, "SET_BY_SCRIPT", "", area, Vec3::ZERO);
    let older = w.add(
        ObjectType::Placeable,
        "AOE_PRESSURE_PLATE_SQR_DWF",
        "p",
        area,
        Vec3::ZERO,
    );
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &PERSISTENT;
    read_fields(
        f.game.world,
        f.game.tables,
        id,
        AoeData {
            row: PLATE_ROW,
            ..AoeData::default()
        },
    );
    assert_eq!(w.get(id).unwrap().tag, "AOE_PRESSURE_PLATE_SQR_DWF");
    assert!(w.tagged("SET_BY_SCRIPT").is_empty());
    assert_eq!(w.tagged("AOE_PRESSURE_PLATE_SQR_DWF"), [id, older]);
    assert_eq!(w.by_tag("AOE_PRESSURE_PLATE_SQR_DWF", 0), Some(id));
}

/// Open item 7: after a load, the area effect with no owner shall be attached to the holder whose area-of-effect effect
/// names it when that holder's effects are applied again, not by its own update, and stay ownerless, unmoved and
/// listing no one where none does. [ApplyAreaOfEffect 0x007A0230 at 0x007A0360, AttachToObject 0x007E64D0 at
/// 0x007A0370; Update 0x007E4AF0 has no holder search, CCAreaOfEffectObject.cpp:215-251]
#[test]
fn a_loaded_ownerless_area_effect_is_attached_by_the_effect_naming_it() {
    for mode in ["none", "aoe_field"] {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 0.0);
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "", area, Vec3::ZERO);
        let f = crate::scripting::delivery::functions(&mut w);
        read_fields(
            f.game.world,
            f.game.tables,
            aoe,
            AoeData {
                shape: b'S',
                radius: 1.0,
                ..AoeData::default()
            },
        );
        let named = mode != "none";
        if mode == "aoe_field" {
            w.effects_mut(c).unwrap().push(EffectData {
                kind: crate::game::effects::TYPE_AOE,
                aoe_object_id: Some(aoe),
                ..Default::default()
            });
        }
        update_area_of_effect(&mut crate::scripting::delivery::functions(&mut w).game, aoe, 0.0);
        assert_eq!(
            record(&w, aoe).owner,
            OBJECT_INVALID,
            "mode {mode}: the update attaches nothing"
        );
        let game = &mut crate::scripting::delivery::functions(&mut w).game;
        crate::game::effects::suspend::apply_all_effects(game, c, crate::game::effects::life::Notify::Quiet);
        let a = record(&w, aoe);
        let owner = if named { c } else { OBJECT_INVALID };
        assert_eq!((a.owner, a.linked), (owner, false), "mode {mode}");
        assert_eq!(
            owned_areas_of_effect(&mut w, c),
            if named { vec![aoe] } else { Vec::new() },
            "mode {mode}"
        );
        assert!(
            !listed(&w, c, aoe) && w.place(aoe).unwrap().position == Vec3::ZERO,
            "mode {mode}"
        );
    }
}

/// ApplyAreaOfEffect (0x007A0230) checks aoeObjectId alone. A script object in
/// slot 0 does not identify a saved instance and is overwritten on creation.
#[test]
fn a_script_object_alone_does_not_reuse_a_loaded_area_effect() {
    let (mut w, aoe) = loaded(AoeData {
        row: SPHERE_ROW,
        shape: b'S',
        radius: 1.0,
        ..AoeData::default()
    });
    let area = w.place(aoe).unwrap().area;
    let c = creature_at(&mut w, area, 0.0);
    let mut e = aoe_effect(SPHERE_ROW);
    e.script.set_object(0, aoe);
    assert_eq!(apply(&mut w, c, &mut e), AreaOfEffectApplied::Made);
    let made = e.aoe_object_id.unwrap();
    assert_ne!(made, aoe);
    assert_eq!(e.script.objects(), [made]);
    assert_eq!(owned_areas_of_effect(&mut w, c), [made]);
    assert_eq!(record(&w, aoe).owner, OBJECT_INVALID);
}

/// In the loading mode, when an area effect is attached to a creature, the area effect shall immediately list the
/// creature in it, so its placement queues that creature no ENTER. [AttachToObject 0x007E64D0: GetGameMode 9 at
/// 0x007E65D7, FindOrAppend at 0x007E65F3]
#[test]
fn in_the_loading_mode_an_attach_lists_its_creature_owner() {
    // (case, the loading mode, ENTER queued to the owner)
    for (case, loading, enter) in [
        ("loading: listed in silence", true, false),
        ("outside it: the scan's ENTER", false, true),
    ] {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 0.0);
        if loading {
            w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        }
        let mut e = aoe_effect(SPHERE_ROW);
        apply(&mut w, c, &mut e);
        let aoe = e.script.objects()[0];
        assert_eq!(regions(&w, c), [aoe], "{case}: listed once");
        let want = if enter { vec![(aoe, ENTER, c)] } else { Vec::new() };
        assert_eq!(crossings(&mut w), want, "{case}");
    }
    // An attach by itself, outside the loading mode, lists no one.
    let (mut w, area) = scan_world();
    let c = creature_at(&mut w, area, 0.0);
    let aoe = sphere_at(&mut w, area, 0.0, 3.0);
    crate::game::combat::aoe::attach_to_object(&mut w, aoe, c);
    assert!(regions(&w, c).is_empty());
}

/// An owner creature at (4, 0, 0) in one area and a sphere of radius 1 it owns at the origin of that area or another,
/// its placing at the owner pending, its heartbeat done: (world, owner's area, the area effect's area, owner, area
/// effect).
fn placing(same_area: bool) -> (World, u32, u32, u32, u32) {
    let (mut w, area) = scan_world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let owner = creature_at(&mut w, area, 4.0);
    let held = if same_area { area } else { other };
    let aoe = sphere_at(&mut w, held, 0.0, 1.0);
    let a = w.aoe_mut(aoe).unwrap();
    (a.owner, a.linked, a.heartbeat_pending) = (owner, true, false);
    (w, area, held, owner, aoe)
}

/// When an area effect whose placing at its owner is pending updates, the area effect shall immediately join its
/// owner's area at the owner's place and clear the pending. [Update 0x007E4AF0: 0x007E4B18..0x007E4B59, 0x007E4B2A,
/// 0x007E4B3A; SetLocation 0x007E60D0 at 0x007E6107]
#[test]
fn a_pending_placing_puts_the_area_effect_at_its_owner() {
    // (case, the area effect in its owner's area already, the owner (0 its own, else that id), place after, area after
    // its owner's, still pending)
    #[rustfmt::skip]
    let cases: [(&str, bool, u32, Vec3, bool, bool); 4] = [
        ("elsewhere: joins the owner's area at its place", false, 0, xyz(4.0, 0.0, 0.0), true, false),
        ("in the owner's already: stays, cleared", true, 0, Vec3::ZERO, true, false),
        ("no owner: stays pending", false, OBJECT_INVALID, Vec3::ZERO, false, true),
        ("an owner not there: stays pending", false, 0x7777, Vec3::ZERO, false, true),
    ];
    for (case, same, owner_id, at, in_owners, pending) in cases {
        let (mut w, area, held, _, aoe) = placing(same);
        if owner_id != 0 {
            record_mut(&mut w, aoe).owner = owner_id;
        }
        let waiting = w.queue_len();
        let ran = with_scripts(&mut w, |f| {
            update_area_of_effect(&mut f.game, aoe, 16.0);
        });
        let o = w.place(aoe).unwrap();
        assert_eq!(
            (o.position, o.area),
            (at, if in_owners { area } else { held }),
            "{case}"
        );
        assert_eq!(record(&w, aoe).linked, pending, "{case}");
        if same || pending {
            assert!(ran.is_empty() && w.queue_len() == waiting, "{case}: no scan, no event");
        }
    }
}

/// When a placing moves an area effect to another area, the area effect shall do in this order: run EXIT for each
/// listed creature inside, join the new area's lists last, lay its corners, scan. [SetLocation 0x007E60D0:
/// CCObject::SetLocation 0x00696F90 at 0x007E6118, 0x007E611D..0x007E6283, AddObject 0x0068BF90 at 0x00697001,
/// ScanCreatures 0x007E63F9]
#[test]
fn a_placing_into_another_area_leaves_the_old_and_joins_the_new() {
    let (mut w, area, other, owner, aoe) = placing(false);
    let there = creature_at(&mut w, other, 0.0);
    list_on(&mut w, there, aoe);
    let later = w.add(ObjectType::Placeable, "p", "p", area, xyz(4.0, 0.0, 0.0));
    let rect = rectangle_at(&mut w, other, 0.0);
    let a = record_mut(&mut w, rect);
    (a.owner, a.linked, a.heartbeat_pending) = (owner, true, false);
    let ran = with_scripts(&mut w, |f| {
        update_area_of_effect(&mut f.game, aoe, 16.0);
    });
    assert_eq!(
        ran,
        printed(EXIT, OBJECT_INVALID, there, 0, aoe, WhileUnlisted),
        "EXIT at once to the one left behind"
    );
    assert!(!listed(&w, there, aoe) && listed(&w, owner, aoe));
    assert_eq!(crossings(&mut w), [(aoe, ENTER, owner)], "the scan at the new place");
    let by_x: Vec<u32> = w
        .objects_by_x(area)
        .into_iter()
        .filter(|id| [aoe, later].contains(id))
        .collect();
    assert_eq!(by_x, [aoe, later], "the latest to join: before one of the same x");
    with_scripts(&mut w, |f| {
        update_area_of_effect(&mut f.game, rect, 16.0);
    });
    assert_eq!(
        record(&w, rect).corners,
        // A 2 m square centred at (4, 0), facing +Y (SetLocation, 0x007E60D0).
        [xy(5.0, 1.0), xy(5.0, -1.0), xy(3.0, -1.0), xy(3.0, 1.0)],
        "a rectangle's corners laid again"
    );
    assert_eq!(record(&w, aoe).corners, [Vec2::ZERO; 4], "a sphere's none");
}

/// ApplyAreaOfEffect (0x007A0230) calls AttachToObject (0x007E64D0) before returning 3. In loading
/// mode the owner is already inside when this call returns.
#[test]
fn proof_ability_reapply_attaches_before_update() {
    let (mut w, area) = scan_world();
    let c = creature_at(&mut w, area, 0.0);
    let aoe = sphere_at(&mut w, area, 0.0, 3.0);
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
    let mut effect = aoe_effect(SPHERE_ROW);
    effect.aoe_object_id = Some(aoe);
    assert_eq!(apply(&mut w, c, &mut effect), AreaOfEffectApplied::MadeAlready);
    assert_eq!((record(&w, aoe).owner, listed(&w, c, aoe)), (c, true));
}
