//! A placeable on its area's walk grid: the patch its state stamps (`ApplyWalkPatch` 0x0074DBA0) at a placing, a
//! removal, an activation, a state change, a death and a grid read again; a detected trap's count
//! (`ForScript_SetTrapDetected` 0x0074FBD0, `StampTrapPatch` 0x0074E5E0); and the cells a patch covers (`Covers`
//! 0x0074DC40).

use super::*;
use crate::world::area_objects::Entry;
use crate::world::objects::placeables::on_model_ready;
use crate::world::objects::placeables::set_placeable_current_health;
use crate::world::objects::placeables::{covers, patch_covers};
use crate::world::objects::walk_patch::PatchWrite;

/// The states of the patched type: shut (its patch kind 7) and open (kind 1); and one past its two patches.
const SHUT_STATE: i32 = 0;
const OPEN_STATE: i32 = 1;
const PATCHLESS_STATE: i32 = 2;
/// A model's groups mask with Items clear (a tripwire's: Placeables and Nonwalkable) and one with it set (a corpse's).
const STAMPING_MASK: u32 = 0x8100_0004;
const ITEMS_MASK: u32 = 0x8100_0005;

/// When a placeable is put in its area while active, the placeable shall immediately stamp its state's patch, and lift
/// it as it is taken out or destroyed; an inactive one shall stamp none. [CCPlaceable::SetLocation 0x00750B10;
/// RemoveFromArea 0x00750A60; ~CCPlaceable 0x00751160; ApplyWalkPatch 0x0074DBA0]
#[test]
fn a_placeables_patch_is_on_the_grid_from_its_placing_to_its_removal() {
    let (mut w, area) = patched_area(false);
    let shut = unplaced(&mut w, SHUT_STATE, true);
    w.add_object(shut, area, Entry::Arrival);
    assert_eq!(cell_under(&w, area).0, SHUT_KIND);
    w.remove_object(shut);
    assert_eq!(cell_under(&w, area).0, OPEN_KIND, "lifted as it leaves");
    let asleep = unplaced(&mut w, SHUT_STATE, true);
    w.activity_mut(asleep).unwrap().active = false;
    w.add_object(asleep, area, Entry::Arrival);
    assert_eq!(
        cell_under(&w, area).0,
        OPEN_KIND,
        "an inactive placeable stamps nothing"
    );
    let door = unplaced(&mut w, SHUT_STATE, true);
    w.add_object(door, area, Entry::Arrival);
    w.destroy(door);
    assert_eq!(cell_under(&w, area).0, OPEN_KIND, "destroyed: lifted");
    // The state it has now is lifted, whatever state it was put down in.
    let door = unplaced(&mut w, OPEN_STATE, true);
    w.add_object(door, area, Entry::Arrival);
    words(&mut w, door).load(SHUT_STATE);
    w.apply_current_walk_patch(door, PatchWrite::Stamp);
    assert_eq!(cell_under(&w, area).0, SHUT_KIND);
    w.remove_object(door);
    assert_eq!(cell_under(&w, area).0, OPEN_KIND);
    // Through the stage: a door out of its area.
    let (mut w, p, _) = stage(DOOR, CLOSED);
    on_grid(&mut w, p, true, false);
    let area = w.place(p).unwrap().area;
    w.remove_object(p);
    let g = w.walk_grid(area).unwrap();
    assert!(
        (0..g.rows).all(|r| (0..g.columns).all(|c| g.kind(r, c) != SHUT_KIND)),
        "out of its area"
    );
}

/// When a placeable is deactivated, the placeable shall immediately lift its state's patch, and stamp it when
/// activated. [CCPlaceable::SetActive 0x0074F200; ApplyWalkPatch 0x0074DBA0]
#[test]
fn a_deactivated_placeable_lifts_its_patch_and_an_activated_one_stamps_it() {
    let (mut w, area) = patched_area(false);
    let door = unplaced(&mut w, SHUT_STATE, true);
    w.add_object(door, area, Entry::Arrival);
    w.set_active(door, false);
    assert_eq!(cell_under(&w, area).0, OPEN_KIND);
    w.set_active(door, true);
    assert_eq!(cell_under(&w, area).0, SHUT_KIND);
}

/// When a placeable's state changes, the placeable shall immediately lift the old state's patch and stamp the new
/// one's, active or not. [ForScript_SetPlaceableState 0x0074F9D0: 0x0074FB27, 0x0074FB4E; ApplyWalkPatch 0x0074DBA0]
#[test]
fn a_state_change_swaps_the_patch_in_the_call() {
    let (mut w, p, _) = stage(REMOVED_DOOR, CLOSED);
    on_grid(&mut w, p, true, true);
    #[rustfmt::skip]
    let steps = [(OPENED, OPEN_KIND, "the new state's patch"), (CLOSED, SHUT_KIND, "shut again")];
    for (s, kind, step) in steps {
        set_state(&mut w, p, s);
        assert_eq!(under(&w, p).0, kind, "{step}");
    }
    let (mut w, p, _) = stage(DOOR, OPENED);
    on_grid(&mut w, p, true, false);
    w.set_active(p, false);
    assert_eq!(under(&w, p).0, OPEN_KIND);
    set_state(&mut w, p, CLOSED);
    assert_eq!(under(&w, p).0, SHUT_KIND, "stamped though inactive");
}

/// Whenever a placeable that is not a door has no model in the scene or Items in its model's mask, the placeable shall
/// never stamp its patch; a door stamps whatever its mask. [ApplyWalkPatch 0x0074DBA0: 0x0074DBB3]
#[test]
fn only_a_door_or_a_model_without_items_shapes_stamps() {
    struct Case {
        name: &'static str,
        door: bool,
        mask: Option<u32>,
        stamps: bool,
    }
    const fn row(name: &'static str, door: bool, mask: Option<u32>, stamps: bool) -> Case {
        Case {
            name,
            door,
            mask,
            stamps,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("no model in the scene yet", false, None, false),
        row("a model with Items shapes", false, Some(ITEMS_MASK), false),
        row("a model with no Items shape", false, Some(STAMPING_MASK), true),
        row("a model with no shapes", false, Some(0), true),
        row("a door with no model in the scene", true, None, true),
        row("a door with Items shapes", true, Some(ITEMS_MASK), true),
    ];
    for case in cases {
        let (mut w, area) = patched_area(false);
        let p = unplaced(&mut w, SHUT_STATE, case.door);
        if let Some(mask) = case.mask {
            words(&mut w, p).take_collision_mask(mask);
        }
        w.add_object(p, area, Entry::Arrival);
        assert_eq!(cell_under(&w, area).0 == SHUT_KIND, case.stamps, "{}", case.name);
    }
}

/// When a placeable's model first enters the scene, the placeable shall immediately take its groups mask, kept at later
/// entries, and stamp its state's patch. [CCPlaceable::AddToScene 0x0074F7A0; OnModelReady 0x00751FB0; ApplyWalkPatch
/// 0x0074DBA0]
#[test]
fn a_models_entry_to_the_scene_stamps_a_placeable_that_is_no_door() {
    let (mut w, area) = patched_area(false);
    let p = unplaced(&mut w, SHUT_STATE, false);
    w.add_object(p, area, Entry::Arrival);
    assert_eq!(cell_under(&w, area).0, LEVEL_KIND, "no model in the scene: nothing");
    let masked = |mask| Masked {
        mask,
        removed_when_dead: false,
    };
    on_model_ready(
        &mut functions(&mut w, &masked(Some(STAMPING_MASK)), None).game,
        p,
        false,
    );
    assert_eq!(cell_under(&w, area).0, SHUT_KIND);
    on_model_ready(&mut functions(&mut w, &masked(Some(ITEMS_MASK)), None).game, p, false);
    assert_eq!(
        w.placeable(p).unwrap().collision_mask(),
        Some(STAMPING_MASK),
        "the first mask kept"
    );
    let (mut w, area) = patched_area(false);
    let bare = unplaced(&mut w, SHUT_STATE, false);
    w.add_object(bare, area, Entry::Arrival);
    on_model_ready(&mut functions(&mut w, &masked(None), None).game, bare, false);
    assert_eq!(cell_under(&w, area).0, LEVEL_KIND, "no model: never stamped");
    assert_eq!(w.placeable(bare).unwrap().collision_mask(), None);
}

/// When a placeable of a type removed when dead has its health set below 1, the placeable shall immediately lift its
/// patch and stamp none while dead; one of a kept type keeps it. [SetCurrentHealth 0x0074E8E0; ApplyWalkPatch
/// 0x0074DBA0: 0x0074DBC3; IsRemovedWhenDead 0x0074D1B0]
#[test]
fn a_placeable_of_a_type_removed_when_dead_loses_its_patch_as_it_dies() {
    use crate::world::doors::patch_lost_dead;
    for removed_when_dead in [true, false] {
        let (mut w, area) = patched_area(removed_when_dead);
        let door = unplaced(&mut w, SHUT_STATE, true);
        w.add_object(door, area, Entry::Arrival);
        set_placeable_current_health(
            &mut functions(
                &mut w,
                &Masked {
                    mask: None,
                    removed_when_dead,
                },
                None,
            )
            .game,
            door,
            0,
        );
        assert_eq!(
            cell_under(&w, area).0 == SHUT_KIND,
            !removed_when_dead,
            "removed when dead: {removed_when_dead}"
        );
        w.set_active(door, false);
        w.set_active(door, true);
        assert_eq!(
            cell_under(&w, area).0 == SHUT_KIND,
            !removed_when_dead,
            "dead, activated again"
        );
    }
    let (mut w, p, _) = stage(REMOVED_DOOR, CLOSED);
    on_grid(&mut w, p, true, true);
    call(
        &mut w,
        crate::scripting::commands::names::SET_PLACEABLE_HEALTH,
        &[Value::Object(p), Value::Int(0)],
    );
    assert_eq!(under(&w, p).0, OPEN_KIND, "through the script command");
    let (mut w, p, _) = stage(REMOVED_DOOR, CLOSED);
    on_grid(&mut w, p, true, true);
    w.placeable_mut(p).unwrap().durability.health = 5;
    crate::game::effects::death::drop_dying_health(&mut doors(&mut w).game, p);
    assert_eq!(
        (w.health_of(p), under(&w, p).0),
        (0, OPEN_KIND),
        "through the death command (ExecuteEffect 0x007AB33B)"
    );
    // The health as made is 0: such a placeable of a removed type is never stamped.
    #[rustfmt::skip]
    let cases = [("dead, removed type", Some(0), true, true), ("dead, kept type", Some(0), false, false), ("alive", Some(4), true, false), ("no health given", None, true, true)];
    for (case, health, removed, lost) in cases {
        let (mut w, p) = made();
        match health {
            Some(h) => w.placeable_mut(p).unwrap().durability.health = h,
            // No health given: the constructor's 0.
            None => w.placeable_mut(p).unwrap().durability.health = 0,
        }
        assert_eq!(patch_lost_dead(w.placeable(p), || removed), lost, "{case}");
    }
}

/// When a save's load gives a placeable of a type removed when dead a health below 1 while it waits to enter its area,
/// the load shall change no cell of the area's walk grid. [CCPlaceable::LoadFromStruct 0x0074FE30: SetCurrentHealth
/// 0x0074E8E0 at 0x0074FEC6; ApplyWalkPatch 0x0074DBA0; StampPatch 0x00A46CC0: AreaGridMap::Find by the area id, the
/// constructor's (0x006998D6) until CCObject::SetLocation 0x00696F90]
#[test]
fn a_dead_placeable_loaded_before_it_enters_its_area_leaves_the_grid() {
    let (mut w, area) = patched_area(true);
    let standing = unplaced(&mut w, SHUT_STATE, true);
    w.add_object(standing, area, Entry::Arrival);
    assert_eq!(cell_under(&w, area).0, SHUT_KIND);
    let loaded = w.add_waiting(None, ObjectType::Placeable, "p", "p", area, PATCHED_AT);
    w.model_state_mut(loaded).unwrap().appearance = 1;
    words(&mut w, loaded).durability.health = 5;
    w.placeable_mut(loaded).unwrap().load(SHUT_STATE);
    set_placeable_current_health(
        &mut functions(
            &mut w,
            &Masked {
                mask: None,
                removed_when_dead: true,
            },
            None,
        )
        .game,
        loaded,
        0,
    );
    assert_eq!(cell_under(&w, area).0, SHUT_KIND, "the load lifts nothing");
    assert_eq!(
        w.placeable(loaded).unwrap().durability.health,
        0,
        "the health is stored"
    );
}

#[test]
fn patch_revisions_require_a_grid_and_patch_but_not_a_nonempty_footprint() {
    let (mut w, area) = patched_area(false);
    let door = unplaced(&mut w, SHUT_STATE, true);
    let before = w.walk_grid_revision();
    w.apply_walk_patch(door, SHUT_STATE, PatchWrite::Stamp);
    w.count_trap_patch(door, PatchWrite::Stamp);
    assert_eq!(w.walk_grid_revision(), before, "no grid in the door's area");

    w.add_object(door, area, Entry::Arrival);
    let before = w.walk_grid_revision();
    for state in [-1, PATCHLESS_STATE] {
        w.apply_walk_patch(door, state, PatchWrite::Lift);
        assert_eq!(w.walk_grid_revision(), before, "invalid state {state}");
    }

    let mut types = patched_types(false);
    types.patches[0] = Default::default();
    w.set_walk_grid(area, open_grid(), Arc::new(types));
    let before = w.walk_grid_revision();
    w.apply_walk_patch(door, SHUT_STATE, PatchWrite::Stamp);
    assert_eq!(w.walk_grid_revision(), before + 1);
    w.count_trap_patch(door, PatchWrite::Stamp);
    assert_eq!(w.walk_grid_revision(), before + 2);
    assert_eq!(cell_under(&w, area), (LEVEL_KIND, 0));
}

#[test]
fn each_forced_trap_count_advances_the_revision_even_at_saturation() {
    let (mut w, area) = patched_area(false);
    let trap = unplaced(&mut w, SHUT_STATE, false);
    w.add_object(trap, area, Entry::Arrival);
    let before = w.walk_grid_revision();
    for (step, count) in [1, 2, 3, 3].into_iter().enumerate() {
        w.for_script_set_trap_detected(trap, 1, true);
        assert_eq!(w.walk_grid_revision(), before + step as u64 + 1);
        assert_eq!(cell_under(&w, area).1, count);
    }
    w.for_script_set_trap_detected(trap, 1, false);
    assert_eq!(w.walk_grid_revision(), before + 4);
}

/// When SetTrapDetected changes the value, the placeable shall immediately count its current patch's cells one up (not
/// 0) or one down (0), within 0 to 3. [ForScript_SetTrapDetected 0x0074FBD0; StampPlaceablePatch 0x00A46E60;
/// StampTrapPatch 0x0074E5E0: 0x0074E5ED]
#[test]
fn a_trap_detected_counts_its_cells_and_undetected_takes_the_count_off() {
    use crate::scripting::commands::names::SET_TRAP_DETECTED;

    let (mut w, area) = patched_area(false);
    let trap = unplaced(&mut w, SHUT_STATE, false);
    w.add_object(trap, area, Entry::Arrival);
    #[rustfmt::skip]
    let steps = [(1, false, 1, "counted, though its kinds never stamp"), (1, false, 1, "unchanged: nothing"), (3, false, 2, "another value counts again"), (3, true, 3, "forced"), (0, false, 2, "undetected: one off")];
    for (value, forced, count, step) in steps {
        w.for_script_set_trap_detected(trap, value, forced);
        assert_eq!(cell_under(&w, area).1, count, "{step}");
    }
    words(&mut w, trap).load(PATCHLESS_STATE);
    w.for_script_set_trap_detected(trap, 1, false);
    assert_eq!(cell_under(&w, area).1, 2, "a state with no patch counts nothing");
    assert_eq!(w.placeable(trap).unwrap().trap_detected(), 1, "the value is kept");
    // Through the script command, the count held within 0 to 3.
    let (mut w, p, _) = stage(CHEST, CLOSED);
    on_grid(&mut w, p, false, false);
    #[rustfmt::skip]
    let steps = [(1, 1), (1, 1), (2, 2), (0, 1), (0, 1)];
    for (value, count) in steps {
        call(&mut w, SET_TRAP_DETECTED, &[Value::Object(p), Value::Int(value)]);
        assert_eq!(under(&w, p).1, count, "SetTrapDetected {value}");
    }
    // The current state's patch, none past the count (a negative state read unsigned).
    let patch_of =
        |state: i32| crate::world::doors::patch_index(state).and_then(|i| ["closed", "open"].get(i).copied());
    assert_eq!([0, 1, 2, -1].map(patch_of), [Some("closed"), Some("open"), None, None]);
}

/// When its area's walk grid is read again, the placeable shall immediately stamp its patch if active and count its
/// trap if detected. [AddAreaGrid 0x00A48E30; RestoreState 0x007500D0]
#[test]
fn a_grid_read_again_is_stamped_by_the_areas_placeables() {
    let (mut w, area) = patched_area(false);
    let door = unplaced(&mut w, SHUT_STATE, true);
    w.add_object(door, area, Entry::Arrival);
    w.for_script_set_trap_detected(door, 1, false);
    let read_again = |w: &mut World| w.set_walk_grid(area, open_grid(), Arc::new(patched_types(false)));
    read_again(&mut w);
    assert_eq!(cell_under(&w, area), (SHUT_KIND, 1));
    w.set_active(door, false);
    read_again(&mut w);
    assert_eq!(cell_under(&w, area).0, LEVEL_KIND, "inactive: the level's own kind");
}

/// The cover requirement's placeable: of `appearance` ([`Patches`]) at (10, 10, 0), faced along `orientation`.
fn faced(appearance: i32, orientation: Vec3) -> (World, u32) {
    let (mut w, p) = made_of(appearance);
    w.place_mut(p).unwrap().position = Vec3::new(10.0, 10.0, 0.0);
    w.place_mut(p).unwrap().orientation = orientation;
    (w, p)
}

/// The far end of appearance 1's row patch from the placeable's place, unturned: the last cell (column 8) at 8 x 1 +
/// 0.25 + 5 in x and 0.25 in y.
const FAR_END: Vec2 = Vec2::new(13.25, 0.25);

/// Whenever a placeable is asked whether it covers a point, the placeable shall answer by its state's patch grown by
/// half a cell, turned from +y onto its orientation, in x and y. [CCPlaceable::Covers 0x0074DC40:
/// 0x0074DC84..0x0074DCA1, 0x0074DCAB, 0x0074DCB5; CellPosition 0x00A49B70; Quaternion::FromTo 0x004EDF80, 0x004EE000,
/// 0x004EE0CF; Geometry::PointInPolygon2D 0x004EB100]
#[test]
fn a_patch_covers_its_cells_and_margin_turned_with_the_placeable() {
    const fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }
    const EAST: Vec3 = Vec3::X;
    const NORTH: Vec3 = Vec3::Y;
    #[rustfmt::skip]
    let cases = [
        ("the row's far end", 1, NORTH, FAR_END, true),
        ("inside the half-cell margin", 1, NORTH, v(13.65, 0.25), true),
        ("a metre past the margin", 1, NORTH, v(14.75, 0.25), false),
        ("not the column's far end", 1, NORTH, v(5.25, 8.25), false),
        ("not back past the base", 1, NORTH, v(-4.0, 0.25), false),
        ("the column's far end", 2, NORTH, v(5.25, 8.25), true),
        ("not the row's far end from the column", 2, NORTH, FAR_END, false),
        ("no rows", 3, NORTH, FAR_END, false),
        ("no rows, its first cell", 3, NORTH, v(5.25, 0.25), false),
        ("no columns", 4, NORTH, FAR_END, false),
        ("no columns, its first cell", 4, NORTH, v(5.25, 0.25), false),
        ("no patch for the appearance", 9, NORTH, FAR_END, false),
        ("faced +x: (x, y) to (y, -x)", 1, EAST, v(0.25, -13.25), true),
        ("faced +x: not unturned", 1, EAST, FAR_END, false),
        ("a long orientation is made unit", 1, Vec3::new(3.0, 0.0, 0.0), v(0.25, -13.25), true),
        ("a zero orientation is +x", 1, Vec3::ZERO, v(0.25, -13.25), true),
        ("a zero orientation is not +y", 1, Vec3::ZERO, FAR_END, false),
        ("faced -y: a half turn", 1, Vec3::new(0.0, -1.0, 0.0), v(-13.25, -0.25), true),
        ("faced -y: not unturned", 1, Vec3::new(0.0, -1.0, 0.0), FAR_END, false),
    ];
    for (name, appearance, orientation, offset, covered) in cases {
        let (w, p) = faced(appearance, orientation);
        assert_eq!(
            covers(
                &Patches,
                w.placeable(p),
                w.place(p).unwrap(),
                w.model_state(p).unwrap(),
                Vec2::new(10.0, 10.0) + offset
            ),
            covered,
            "{}",
            name
        );
    }
    let (mut w, p) = faced(1, NORTH);
    words(&mut w, p).load(1);
    assert!(
        !covers(
            &Patches,
            w.placeable(p),
            w.place(p).unwrap(),
            w.model_state(p).unwrap(),
            Vec2::new(10.0, 10.0) + FAR_END
        ),
        "a state with no patch"
    );
    assert!(
        !covers(
            &crate::game::NO_TABLES,
            w.placeable(p),
            w.place(p).unwrap(),
            w.model_state(p).unwrap(),
            Vec2::new(10.0, 10.0)
        ),
        "no rules"
    );
    let (mut w, p) = faced(1, NORTH);
    w.place_mut(p).unwrap().position.z = 50.0;
    assert!(
        covers(
            &Patches,
            w.placeable(p),
            w.place(p).unwrap(),
            w.model_state(p).unwrap(),
            Vec2::new(10.0, 10.0) + FAR_END
        ),
        "height is not looked at"
    );
    // A 2 by 1 patch of 1 m cells: the angle sum of PointInPolygon2D takes a point 0.3 m past the margin as inside.
    let corners = [v(0.0, 0.0), v(1.0, 0.0), v(1.0, 0.0), v(0.0, 0.0)];
    let at = v(10.0, 10.0);
    #[rustfmt::skip]
    let points = [(NORTH, v(10.2, 10.1), true), (NORTH, v(10.0, 10.8), true), (NORTH, v(10.0, 13.0), false), (EAST, v(10.0, 9.0), true), (EAST, v(14.0, 10.0), false)];
    for (orientation, point, covered) in points {
        assert_eq!(
            patch_covers(&corners, 1.0, orientation, at, point),
            covered,
            "{point:?}"
        );
    }
}
