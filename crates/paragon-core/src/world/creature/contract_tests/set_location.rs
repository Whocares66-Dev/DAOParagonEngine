//! The creature's requirements: a creature set into or out of an area (`CCCreature::SetLocation` 0x006B6BC0,
//! `CCCreature::RemoveFromArea` 0x006B6E60, and `CCObject::SetLocation` 0x00696F90 as they call it). The requirements
//! came whole, their sentences unchanged, from the command chain's contract_tests/places.rs; the rest of SetLocation
//! (the location values, `CCObject::SetLocation`'s own steps, the team, the scene, the facing) is the world's
//! (world/contract_tests/places.rs). A creature crossing triggers came from the world's placed.rs.

use super::*;
use crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE;
use crate::game::commands::{CLEARED, COMMAND_COMPLETE};
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::{EffectData, Visual};
use crate::math::Vec2;
use crate::scripting::commands::names::{ADD_COMMAND, COMMAND_PLAY_ANIMATION, SET_LOCATION};
use crate::scripting::events::SPAWN;
use crate::world::area_objects::EXIT;
use crate::world::resources::SyncRequests;

/// When SetLocation gives a creature a new place, its OnPositionChanged shall immediately refresh its triggers; given
/// the place it holds, its trigger set is left as it was. [SetLocation 0x0065B3B0: `SetPosition` with force 0 (PUSH 0
/// at 0x0065B463, CALL 0x0065B47E); the same place returns at the `JZ` at 0x00695568; OnPositionChanged 0x006955A7]
#[test]
fn set_location_refreshes_the_triggers_only_for_a_new_place() {
    let inside = Vec3::new(0.5, 0.0, 0.0);
    // (case, where the creature stands first, whether it is in the trigger after, ENTER queued)
    let cases = [
        ("a move onto the plate", Vec3::new(5.0, 0.0, 0.0), true),
        ("the place it holds", inside, false),
    ];
    for (case, from, listed) in cases {
        let (mut w, area, trigger, c) = plate(from);
        let l = crate::game::commands::script_commands::location_value(faced(area, inside, 0.0).with_vector(Vec3::X));
        call(&mut w, c, SET_LOCATION, &[O(c), l]);
        let at = w.place(c).unwrap();
        assert_eq!(
            (at.position, at.orientation),
            (inside, Vec3::X),
            "{case}: placed and turned"
        );
        assert_eq!(w.creature_data(c).regions == [trigger], listed, "{case}");
        let entered: Vec<i32> = std::iter::from_fn(|| w.next_given_to())
            .filter(|(to, _)| *to == trigger)
            .map(|(_, q)| q.event.kind)
            .collect();
        assert_eq!(
            entered == [crate::game::combat::aoe::ENTER],
            listed,
            "{case}: {entered:?}"
        );
    }
}

/// When a creature is set into an area by the class's SetLocation, its own effects and then its equipped items' shall
/// immediately be applied again, their visuals shown; the script's move within its area applies none.
/// [`CCObject::SetLocation` 0x00696F90: `ApplyAllEffects` at 0x00697057; `CCCreature::SetLocation` 0x006B6BC0:
/// `SetEquippedItemsEffectsActive(true)` at 0x006B6DEC, its ring placed again at 0x006B6DE3]
#[test]
fn a_creature_set_into_an_area_has_its_effects_applied_again() {
    // (case, how, into another area, shown)
    let cases = [
        ("the script's move within its area", By::Script, false, false),
        ("the script's move into another area", By::Script, true, true),
        ("the class's SetLocation within its area", By::Class, false, true),
    ];
    for (case, by, elsewhere, shown) in cases {
        let (mut w, c, here, there) = controlled_in_area();
        let item = w.add(ObjectType::Item, "i", "i", here, Vec3::ZERO);
        w.holdings_mut(c).unwrap().equipped.insert(SLOT, item);
        w.effects_mut(c).unwrap().push(stopped_visual(c, 1));
        w.effects_mut(item).unwrap().push(stopped_visual(item, 2));
        let area = if elsewhere { there } else { here };
        match by {
            By::Script => crate::game::commands::script_commands::set_location(
                &mut crate::scripting::delivery::functions(&mut w).game,
                c,
                area,
                GIVEN,
                None,
            ),
            By::Class => class_set_location(&mut w, c, area, GIVEN, SET_LOCATION_MODE_MOVE),
        }
        let want: &[(u32, i32, i32)] = if shown {
            &[(c, 1, VISUAL_ROW), (item, 2, VISUAL_ROW)]
        } else {
            &[]
        };
        assert_eq!(w.visuals().shown(), want, "{case}: the creature's, then the item's");
        assert_eq!(w.effects(item).unwrap()[0].visual.is_made(), shown, "{case}");
        if let By::Class = by {
            assert_eq!(
                w.told_on::<crate::world::creature::selection_ring::Located>(),
                [c],
                "{case}: its ring placed again"
            );
        }
    }
}

/// When a creature is set into no area, its equipped items' effects shall immediately be switched off, each visual
/// stopped at once and the effect kept, and switched on again, the visual made. [`CCCreature::RemoveFromArea`
/// 0x006B6E60: `SetEquippedItemsEffectsActive(false)` at 0x006B6F44; `RemoveAllEffects` 0x007A1710;
/// `RemoveVisualEffect` 0x007A0169; `CCCreature::SetLocation` 0x006B6BC0: `SetEquippedItemsEffectsActive(true)` at
/// 0x006B6DEC]
#[test]
fn a_creature_set_into_no_area_switches_its_items_effects_off_and_on() {
    for (case, in_area) in [("in an area", true), ("in no area", false)] {
        let mut p = places();
        let c = p.c;
        if !in_area {
            p.w.put_in_area(c, OBJECT_INVALID);
        }
        let item = p.w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        p.w.holdings_mut(c).unwrap().equipped.insert(SLOT, item);
        p.w.effects_mut(item).unwrap().push(EffectData {
            // Its visual made: `ApplyVisualEffect` 0x007A00A0 wrote the row into engine int 2.
            engine: DataArrays::from(Lists {
                ints: vec![0, 0, VISUAL_ROW],
                ..Default::default()
            }),
            visual: Visual::Made,
            ..stopped_visual(item, 1)
        });
        class_set_location(&mut p.w, c, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
        assert_eq!(
            p.w.visuals().stops(),
            [(item, 1, true)],
            "{case}: switched off, at once"
        );
        let effects = p.w.effects(item).unwrap();
        assert_eq!(effects.len(), 1, "{case}: kept");
        assert!(effects[0].visual.is_made(), "{case}: switched on again");
    }
}

/// When a creature is set at a place, the class's SetLocation shall immediately list it in each trigger its final place
/// lies in, the place given or the safe place a snap moved it to. [`CCObject::SetLocation` 0x00696F90: SetPosition at
/// 0x00696FD4, OnPositionChanged 0x006955A7, `RefreshTriggerMembership` at 0x006B610A; `CCCreature::SetLocation`
/// 0x006B6BC0: the physics controller made again at 0x006B6DC4, `SnapToGround`'s `SetPosition(spot, 0)` at 0x006B18FD]
#[test]
fn a_creature_set_at_a_place_is_listed_in_the_triggers_it_stands_in() {
    /// Fixture: the one safe place the snap search finds, inside the trigger.
    const SAFE_SPOT: Vec3 = Vec3::new(0.5, 0.0, 0.0);
    let snap = crate::test_support::Collision {
        snap: Some(Some(SAFE_SPOT)),
        ..crate::test_support::Collision::default()
    };
    // (case, into another area with an appearance and the snap's host, the place given, where it ends)
    #[rustfmt::skip]
    let cases = [
        ("moved within its area onto the trigger", false, Vec3::new(5.0, 0.0, 0.0), Vec3::new(5.0, 0.0, 0.0)),
        ("snapped from outside onto the trigger", true, Vec3::new(5.0, 0.0, 0.0), SAFE_SPOT),
    ];
    for (case, snapped, given, ends) in cases {
        let mut p = places();
        let c = p.c;
        p.w.set_dead_for_test(c, false);
        let area = if snapped { p.there } else { p.area };
        let centre = if snapped { Vec2::ZERO } else { Vec2::new(5.0, 0.0) };
        let trigger =
            p.w.add(ObjectType::Trigger, "t", "t", area, Vec3::new(centre.x, centre.y, 0.0));
        p.w.set_trigger_outlines(vec![(trigger, square(centre))]);
        assert!(!crate::game::combat::aoe::listed(&p.w, c, trigger), "{case}");
        let mut f = crate::scripting::delivery::functions(&mut p.w);
        if snapped {
            f.game.world.model_state_mut(c).unwrap().appearance = 1;
            f.game.tables = &snap;
        }
        crate::game::commands::script_commands::class_set_location(&mut f.game, c, area, given, SET_LOCATION_MODE_MOVE);
        assert_eq!(p.w.place(c).unwrap().position, ends, "{case}");
        assert!(crate::game::combat::aoe::listed(&p.w, c, trigger), "{case}");
        if snapped {
            assert_eq!(
                p.w.map_icon(c).map(|icon| icon.0),
                Some(Some((SAFE_SPOT.x, SAFE_SPOT.y))),
                "{case}: the map icon where it landed"
            );
        }
    }
}

/// When an object is set into another area, the areas of effect a creature holds shall immediately be at its new area
/// and place, and a placeable's stay where they were. [`CCCreature::SetLocation` 0x006B6BC0: the loop's slot 0xF8 at
/// 0x006B6D19, `ReattachAreasOfEffect` 0x006B3070 at 0x006B6D39; `MoveLinkedObjects` 0x006969F0 at 0x00697AE3, its list
/// filled by `AttachToObject` 0x007E64D0 for a creature alone (0x007E657F)]
#[test]
fn a_creatures_areas_of_effect_go_with_it_and_a_placeables_stay() {
    let at = Vec3::new(4.0, 5.0, 0.0);
    for (case, creature) in [("a creature's", true), ("a placeable's", false)] {
        let mut p = places();
        let (here, there) = (p.area, p.there);
        let holder = if creature { p.c } else { p.placeable };
        p.w.set_dead_for_test(p.c, false);
        let aoe = p.w.add(ObjectType::AreaOfEffect, "", "", here, Vec3::ZERO);
        p.w.insert_part(
            aoe,
            crate::game::combat::aoe::AoeData {
                shape: b'S',
                radius: 3.0,
                heartbeat_pending: false,
                owner: holder,
                ..crate::game::combat::aoe::AoeData::default()
            },
        );
        class_set_location(&mut p.w, holder, there, at, SET_LOCATION_MODE_MOVE);
        let h = p.w.place(holder).unwrap();
        assert_eq!((h.area, h.position), (there, at), "{case}: the holder moved");
        let a = p.w.place(aoe).unwrap();
        let want = if creature { (there, at) } else { (here, Vec3::ZERO) };
        assert_eq!((a.area, a.position), want, "{case}");
    }
}

/// When a creature holding no AI level is set into the controlled creature's area, it shall immediately hold one.
/// [`CCObject::SetLocation` 0x00696F90: UpdateAILevel, slot 0x154 at 0x0069704A]
#[test]
fn a_creature_set_into_an_area_has_its_ai_level_worked_out() {
    let (mut w, _, here, there) = controlled_in_area();
    let d = w.add(ObjectType::Creature, "d", "d", there, Vec3::ZERO);
    crate::ai::ai_level::clear_ai_level(&mut w, d);
    assert_eq!(crate::ai::ai_level::ai_level(&w, d), -1);
    class_set_location(&mut w, d, here, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert!(crate::ai::ai_level::ai_level(&w, d) >= 0);
}

/// When a creature first enters an area other than its own, `CCCreature::SetLocation` shall immediately queue SPAWN,
/// creator and target itself, where the event is enabled, and set its first-entry flag to 1. [`CCCreature::SetLocation`
/// 0x006B6BC0: 0x006B6BF5, 0x006B6C07, +0xC54 at 0x006B6C13, `IsEventEnabled(3)` 0x00698490 at 0x006B6C21, SPAWN at
/// 0x006B6C7F, the flag at 0x006B6C87]
#[test]
fn a_creatures_first_entry_to_another_area_queues_spawn() {
    // (case, SPAWN switched off, the places it is set to, SPAWN queued at the last, the flag after)
    let cases = [
        ("the first entry to another area", false, &[To::There][..], true, 1),
        ("a later entry to another", false, &[To::There, To::Here][..], false, 1),
        ("SPAWN switched off", true, &[To::There][..], false, 1),
        ("its own area", false, &[To::Here][..], false, 0),
        ("no area", false, &[To::Nowhere][..], false, 0),
    ];
    for (case, off, tos, spawned, flag) in cases {
        let (mut w, c, here, there) = creature_in_two_areas();
        w.creature_data_mut(c).lifecycle.spawned = false;
        if off {
            w.script_state_mut(c).unwrap().disabled_events.insert(SPAWN);
        }
        for (i, to) in tos.iter().enumerate() {
            let area = match to {
                To::Here => here,
                To::There => there,
                To::Nowhere => OBJECT_INVALID,
            };
            if i + 1 == tos.len() {
                while w.next_given().is_some() {}
            }
            class_set_location(&mut w, c, area, Vec3::new(i as f32, 0.0, 0.0), SET_LOCATION_MODE_MOVE);
        }
        let spawn = std::iter::from_fn(|| w.next_given_to()).find(|(_, q)| q.event.kind == SPAWN);
        assert_eq!(spawn.as_ref().map(|(to, _)| *to), spawned.then_some(c), "{case}");
        let got = i32::from(w.creature_data(c).lifecycle.spawned);
        assert_eq!(got, flag, "{case}");
    }
}

/// When a script moves a creature into an area it has not entered, the creature shall immediately queue SPAWN and stand
/// in that area. [CCCreature::SetLocation 0x006B6BC0: the first-entry flag +0xC54, SPAWN at 0x006B6C0D; the script's
/// SetLocation 0x0065B45B]
#[test]
fn a_creatures_first_entry_into_an_area_queues_spawn() {
    use crate::scripting::commands::names::GET_LOCATION;
    let (mut w, area) = world();
    let module = w.module();
    let elsewhere = object(&mut w, module, ObjectType::Area, "b", Vec3::ZERO);
    let marker = template_creature(&mut w, area, 0, Vec3::ZERO);
    let c = template_creature(&mut w, elsewhere, 0, Vec3::new(1.0, 0.0, 0.0));
    let here = call(&mut w, marker, GET_LOCATION, &[O(marker)]).remove(0);
    assert!(!w.has_queued(SPAWN), "fixture: none queued");
    call(&mut w, c, SET_LOCATION, &[O(c), here]);
    assert!(w.has_queued(SPAWN));
    assert_eq!(w.place(c).unwrap().area, area);
}

/// When a creature is set in an area, `CCCreature::SetLocation` shall immediately set up its movement path with its
/// model holder's level as it is then, none before a band was handed to the model. [`CCCreature::SetupMovementPath`
/// 0x006A2A40 at 0x006B6D22, the level read at 0x006A2AB5]
#[test]
fn a_creatures_movement_path_is_set_up_with_its_models_level() {
    /// Fixture: the band handed to the model.
    const BAND: i32 = 2;
    let (mut w, c, here, there) = creature_in_two_areas();
    class_set_location(&mut w, c, here, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(path_setups(&w), [(c, None)], "no band yet");
    crate::rendering::lod_band::set_band(&mut w, c, Some(BAND));
    let level = crate::rendering::lod_band::band(&w, c);
    assert!(level.is_some());
    w.forget_told::<crate::world::state::movement_controller::MovementPathSetUp>();
    class_set_location(&mut w, c, there, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(path_setups(&w), [(c, level)], "the band's level");
}

/// The movement paths set up that the host was told of, each creature with the model level read, in the order told.
fn path_setups(w: &World) -> Vec<(u32, Option<i32>)> {
    w.told::<crate::world::state::movement_controller::MovementPathSetUp>()
        .into_iter()
        .map(|s| (s.creature, s.model_level))
        .collect()
}

/// When a creature with an appearance is set into an area outside the loading mode, `CCCreature::SetLocation` shall
/// immediately snap it to the ground; one of appearance 0 it shall leave where it was put. [`CCCreature::SetLocation`
/// 0x006B6BC0: +0x7B0's +0x58 at 0x006B6DB0, the physics controller made again at 0x006B6DC4; `SnapToGround(1)`
/// 0x006B1790]
#[test]
fn a_creature_with_an_appearance_set_into_an_area_is_snapped_to_the_ground() {
    /// Fixture: the ground's height.
    const GROUND_Z: f32 = 5.0;
    let ground = crate::test_support::Collision {
        ground: Some(GROUND_Z),
        ..crate::test_support::Collision::default()
    };
    for (case, appearance, z) in [("an appearance", 1, GROUND_Z), ("appearance 0", 0, 0.0)] {
        let (mut w, c, _, there) = creature_in_two_areas();
        w.model_state_mut(c).unwrap().appearance = appearance;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = &ground;
        crate::game::commands::script_commands::class_set_location(
            &mut f.game,
            c,
            there,
            GIVEN,
            SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(w.place(c).unwrap().position, Vec3::new(GIVEN.x, GIVEN.y, z), "{case}");
    }
}

/// When a creature with a pool reference is set into an area, `CCCreature::SetLocation` shall immediately add it once
/// to that area's pool of its name; with no area or no reference no pool changes. [`CCCreature::SetLocation`
/// 0x006B6BC0: 0x006B6DF5, +0xB60 at 0x006B6DF7 and 0x006B6E04, `CCArea::AddPooledObject` 0x00687360 at 0x006B6E26]
#[test]
fn a_creature_set_into_an_area_joins_its_pool() {
    let (mut w, c, here, there) = creature_in_two_areas();
    w.ensure_pool_ref(c, "hurlock");
    class_set_location(&mut w, c, there, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    class_set_location(&mut w, c, there, Vec3::new(1.0, 0.0, 0.0), SET_LOCATION_MODE_MOVE);
    assert_eq!(w.pool(there, "hurlock"), Some(&[c][..]), "once");
    assert_eq!(w.pool(here, "hurlock"), None);
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    w.ensure_pool_ref(d, "genlock");
    class_set_location(&mut w, d, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.pool(here, "genlock"), None, "no area");
    let e = w.add(ObjectType::Creature, "e", "e", here, Vec3::ZERO);
    class_set_location(&mut w, e, there, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.pool(there, "e"), None, "no reference");
}

/// When a creature is set into an area, `CCCreature::SetLocation` shall immediately put its map icon at the creature's
/// place, so the map draws it there without gliding. [`CCCreature::SetLocation` 0x006B6BC0: +0xD10 from +0x120, the
/// MOVAPS at 0x006B6E43]
#[test]
fn a_creatures_map_icon_is_put_at_its_place() {
    let (mut w, c, _, there) = creature_in_two_areas();
    w.map_icon_mut(c).unwrap().0 = Some((3.0, 3.0));
    class_set_location(&mut w, c, there, GIVEN, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.map_icon(c).map(|icon| icon.0), Some(Some((GIVEN.x, GIVEN.y))));
    let shown = &mut w.map_icon_mut(c).unwrap().0;
    let drawn = crate::gui::panels::map::update_map_icon_position(shown, (GIVEN.x, GIVEN.y), 0.1, false);
    assert_eq!(drawn, (GIVEN.x, GIVEN.y), "drawn there at once");
}

/// When a creature is removed from its area, `CCCreature::RemoveFromArea` shall immediately ask its barks cleared with
/// the voice's fade cut, one request however often it is removed. [`CCCreature::RemoveFromArea` 0x006B6E60:
/// `CAmbientDialogManager::Clear(id, 0, 1)` at 0x006B6E81]
#[test]
fn a_creature_removed_from_its_area_has_its_barks_cleared() {
    let mut p = places();
    let c = p.c;
    for _ in 0..2 {
        crate::game::commands::script_commands::remove_from_area(
            &mut crate::scripting::delivery::functions(&mut p.w).game,
            c,
        );
        assert_eq!(
            p.w.bark_clears().0,
            [crate::conversation::ambient::BarkClear::of(c, true)]
        );
    }
}

/// When a creature is removed from its area, `CCCreature::RemoveFromArea` shall immediately clear its movement path,
/// whether it is in an area or not. [`CCCreature::RemoveFromArea` 0x006B6E60: `MovementPath::Clear` at 0x006B6E93]
#[test]
fn a_creature_removed_from_its_area_has_its_movement_path_cleared() {
    let mut p = places();
    let c = p.c;
    let d = p.w.add(ObjectType::Creature, "d", "d", OBJECT_INVALID, Vec3::ZERO);
    crate::game::commands::script_commands::remove_from_area(
        &mut crate::scripting::delivery::functions(&mut p.w).game,
        c,
    );
    crate::game::commands::script_commands::remove_from_area(
        &mut crate::scripting::delivery::functions(&mut p.w).game,
        d,
    );
    let cleared: Vec<u32> =
        p.w.told::<crate::world::state::movement_controller::PathCleared>()
            .into_iter()
            .map(|p| p.creature)
            .collect();
    assert_eq!(cleared, [c, d]);
}

/// When a creature in an area is removed from it, `CCCreature::RemoveFromArea` shall immediately clear its commands
/// hard, before it leaves the area, and answer that it did; one in no area keeps its commands.
/// [`CCCreature::RemoveFromArea` 0x006B6E60: the `JZ` at 0x006B6EA6, `ForScript_ClearAllCommands(1, 0)` at 0x006B6EB6,
/// `CCObject::RemoveFromArea` at 0x006B6F4B]
#[test]
fn a_creature_removed_from_its_area_has_its_commands_cleared_hard() {
    for (case, in_area) in [("in an area", true), ("in no area", false)] {
        let mut p = places();
        let c = playing(&mut p);
        if !in_area {
            p.w.put_in_area(c, OBJECT_INVALID);
        }
        assert_eq!(
            crate::game::commands::script_commands::remove_from_area(
                &mut crate::scripting::delivery::functions(&mut p.w).game,
                c
            ),
            in_area,
            "{case}: the answer"
        );
        assert_eq!(p.w.orders(c).unwrap().current.is_none(), in_area, "{case}");
        p.w.advance_step(&crate::game::NoTables);
        let completes: Vec<i32> = std::iter::from_fn(|| p.w.next_given())
            .filter(|q| q.event.kind == COMMAND_COMPLETE)
            .map(|q| q.event.data.ints()[1])
            .collect();
        let want: &[i32] = if in_area { &[CLEARED] } else { &[] };
        assert_eq!(completes, want, "{case}");
    }
    // Set into no area: cleared while still in the area, then out of it with the controlled creature's EXIT.
    let (mut w, c, _, _) = controlled_in_area();
    let play = call(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    call(&mut w, c, ADD_COMMAND, &[O(c), play, I(0), I(0), I(0)]);
    w.start_next(c, &crate::game::NoTables);
    class_set_location(&mut w, c, OBJECT_INVALID, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
    let place = w.place(c).unwrap();
    assert!(w.orders(c).unwrap().current.is_none() && place.area == OBJECT_INVALID && w.has_queued(EXIT));
}

/// When a creature is removed from its area, it shall immediately be listed in no region, EXIT queued to each it was
/// in. [`CCCreature::RemoveFromArea` 0x006B6E60: `ReattachAreasOfEffect` with the area -1 at 0x006B6ED2; 0x006AE100]
#[test]
fn a_creature_removed_from_its_area_leaves_every_region() {
    let mut p = places();
    let (c, area) = (p.c, p.area);
    let region = p.w.add(ObjectType::AreaOfEffect, "r", "r", area, Vec3::ZERO);
    p.w.insert_part(
        region,
        crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 3.0,
            ..crate::game::combat::aoe::AoeData::default()
        },
    );
    p.w.creature_data_mut(c).regions = vec![region];
    crate::game::commands::script_commands::remove_from_area(
        &mut crate::scripting::delivery::functions(&mut p.w).game,
        c,
    );
    assert!(p.w.creature_data(c).regions.is_empty());
    let exits: Vec<_> = crate::test_support::events(&mut p.w)
        .into_iter()
        .filter(|e| e.1 == EXIT)
        .map(|e| (e.0, e.2))
        .collect();
    assert_eq!(exits, [(region, region)]);
}

/// When a creature is removed from its area, each area of effect it holds shall immediately be taken out of the area,
/// the creatures inside it listed in it no longer; another's stays. [`CCCreature::RemoveFromArea` 0x006B6E60: slot 0xFC
/// at 0x006B6F32, `CCAreaOfEffectObject::RemoveFromArea` 0x007E5670]
#[test]
fn a_creature_removed_from_its_area_takes_its_areas_of_effect_out() {
    let mut p = places();
    let (owner, area) = (p.c, p.area);
    p.w.place_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    let other =
        p.w.add(ObjectType::Creature, "o", "o", area, Vec3::new(-10.0, 0.0, 0.0));
    let inside = p.w.add(ObjectType::Creature, "i", "i", area, Vec3::new(1.0, 0.0, 0.0));
    let aoe_of = |w: &mut World, holder: u32| {
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.insert_part(
            aoe,
            crate::game::combat::aoe::AoeData {
                shape: b'S',
                radius: 3.0,
                owner: holder,
                ..crate::game::combat::aoe::AoeData::default()
            },
        );
        aoe
    };
    let held = aoe_of(&mut p.w, owner);
    let others = aoe_of(&mut p.w, other);
    crate::game::combat::aoe::enter_regions(&mut p.w, inside, vec![held, others]);
    assert_eq!(p.w.creature_data(inside).regions, [held, others]);
    crate::game::commands::script_commands::remove_from_area(
        &mut crate::scripting::delivery::functions(&mut p.w).game,
        owner,
    );
    assert_eq!(p.w.creature_data(inside).regions, [others]);
}

/// When a creature is removed from its area, `CCCreature::RemoveFromArea` shall reset its root motion inside the call:
/// the clip it holds let go, nothing left for a later frame. [`CCCreature::RemoveFromArea` 0x006B6E60:
/// `ResetRootMotion` 0x006A2150 at 0x006B6F52]
#[test]
fn a_creature_removed_from_its_area_has_its_root_motion_reset() {
    let mut p = places();
    let c = p.c;
    p.w.creature_mut(c).unwrap().root_motion = crate::ai::movement::root_motion::holding_a_clip();
    crate::game::commands::script_commands::remove_from_area(
        &mut crate::scripting::delivery::functions(&mut p.w).game,
        c,
    );
    assert!(!p.w.creature_data(c).root_motion.is_root_motion_clip_held());
    assert!(p.w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// When a creature leaves one trigger and enters another, the creature shall immediately queue EXIT to the one left,
/// then ENTER to the one entered, each from the creature, and at its death EXIT to the one it stood in.
/// [`CCCreature::RefreshTriggerMembership` 0x006B2F70, `UpdateTriggerSet` 0x006AE100, `CCObject::QueueEvent`
/// 0x00698850]
#[test]
fn a_creature_crossing_triggers_makes_the_one_left_hear_exit_before_the_one_entered_hears_enter() {
    use crate::game::combat::aoe::{ENTER, EXIT};
    let (mut w, area, first, c) = plate(Vec3::new(0.5, 0.0, 0.0));
    let second = second_plate(&mut w, area, Vec2::new(10.0, 0.0));
    trigger_events(&mut w);
    triggers_refreshed(&mut w, c);
    assert_eq!(trigger_events(&mut w), [(first, ENTER, c)]);
    stand_at(&mut w, c, Vec3::new(10.5, 0.0, 0.0));
    triggers_refreshed(&mut w, c);
    assert_eq!(
        trigger_events(&mut w),
        [(first, EXIT, c), (second, ENTER, c)],
        "EXIT first"
    );
    alive(&mut w, c, false);
    triggers_refreshed(&mut w, c);
    assert_eq!(
        trigger_events(&mut w),
        [(second, EXIT, c)],
        "dead, out of every trigger"
    );
}
