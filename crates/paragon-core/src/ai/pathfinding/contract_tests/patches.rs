//! A placeable's patch on the grid (`Pathfinding::World::StampPatch` 0x00A46CC0, mode 0 the stamp and mode 1 the
//! lift), what the questions see of it at once, and the counters a detected trap and an area effect put on their cells
//! (`StampPlaceablePatch` 0x00A46E60, `CCAreaOfEffectObject::SetLocation` 0x007E60D0).

use super::*;
use crate::world::objects::placeable::set_placeable_state;
use crate::world::objects::placeable::set_trap_detected;

/// The patch requirements' grid side, 10 cells of 0.5 m.
const PATCH_SIDE: i32 = 10;
/// A place whose patch cell (row r, column c) lies over level cell (4 + r, 4 + c) unturned.
const PATCH_AT: Vec2 = Vec2::new(2.0, 2.0);
/// A place far below the grid's base: every patch cell over level cell (0, 0).
const PATCH_BELOW: Vec2 = Vec2::new(-5.0, -5.0);
/// A level byte's high four bits: both counters set, kept by every write of a kind.
const HIGH: u8 = 0xC0;

/// A patch of `columns` by `rows` 0.5 m cells from the origin, its bytes row by row.
fn patch_of(columns: i32, rows: i32, cells: Vec<u8>) -> WalkPatch {
    WalkPatch {
        columns,
        rows,
        cells,
        ..one_cell_patch()
    }
}

/// An open level grid with the bytes given at row 4 from column 4.
fn level(row_four: &[u8]) -> WalkGrid {
    let mut g = open_of(PATCH_SIDE);
    for (i, b) in row_four.iter().enumerate() {
        g.bytes[(4 * PATCH_SIDE + 4) as usize + i] = *b;
    }
    g
}

#[test]
fn a_nearly_vertical_patch_does_not_wall_off_the_ground_beside_it() {
    let mut g = level(&[]);
    let trunk = patch_of(1, 4, vec![WALL; 4]);
    let at = Vec2::new(2.0, 2.25);
    let up = Vec3::new(0.0, 0.01, 1.0);
    g.stamp(&trunk, at, up);
    assert_eq!(g.kind(4, 4), WALL);
    assert!(g.walkable(5, 4));
    assert!(g.walkable(7, 4));
    g.unstamp(&trunk, at, up);
    assert!(g.walkable(4, 4));
    g.count_patch(&trunk, at, up);
    assert_eq!(g.placeable_count(4, 4), 3);
    assert_eq!(g.placeable_count(5, 4), 0);
    g.uncount_patch(&trunk, at, up);
    assert_eq!(g.placeable_count(4, 4), 0);
}

/// When a placeable's patch is stamped, the walk grid shall immediately write each patch cell's kind on the cell under
/// it whose kind is below 8, the counters kept, column by column, row by row within. [StampPatch 0x00A46CC0 mode 0:
/// 0x00A46DFD-0x00A46E22; SetCellKind 0x00A49550; CellKind 0x00A49070]
#[test]
fn a_stamped_patch_writes_its_kinds_on_the_cells_under_it_below_kind_8() {
    struct Stamp {
        name: &'static str,
        before: &'static [u8],
        patch: (i32, i32, &'static [u8]),
        at: Vec2,
        cell: (i32, i32),
        byte: u8,
    }
    #[rustfmt::skip]
    let rows = [
        Stamp { name: "patch cell (0, 0) over level (4, 4)", before: &[], patch: (2, 2, &[1, 2, 3, 4]), at: PATCH_AT, cell: (4, 4), byte: 1 },
        Stamp { name: "patch column 1 over level column 5", before: &[], patch: (2, 2, &[1, 2, 3, 4]), at: PATCH_AT, cell: (4, 5), byte: 2 },
        Stamp { name: "patch row 1 over level row 5", before: &[], patch: (2, 2, &[1, 2, 3, 4]), at: PATCH_AT, cell: (5, 4), byte: 3 },
        Stamp { name: "patch (1, 1) over level (5, 5)", before: &[], patch: (2, 2, &[1, 2, 3, 4]), at: PATCH_AT, cell: (5, 5), byte: 4 },
        Stamp { name: "nothing beside the patch", before: &[], patch: (2, 2, &[1, 2, 3, 4]), at: PATCH_AT, cell: (4, 6), byte: 0 },
        Stamp { name: "nothing above it", before: &[], patch: (2, 2, &[1, 2, 3, 4]), at: PATCH_AT, cell: (3, 4), byte: 0 },
        Stamp { name: "a shut door's cell takes the kind, its counters kept", before: &[HIGH | DOOR], patch: (4, 1, &[2, 3, 4, 0x15]), at: PATCH_AT, cell: (4, 4), byte: HIGH | 2 },
        Stamp { name: "a wall is left", before: &[0, HIGH | WALL], patch: (4, 1, &[2, 3, 4, 0x15]), at: PATCH_AT, cell: (4, 5), byte: HIGH | WALL },
        Stamp { name: "kind 15 is left", before: &[0, 0, HIGH | 15], patch: (4, 1, &[2, 3, 4, 0x15]), at: PATCH_AT, cell: (4, 6), byte: HIGH | 15 },
        Stamp { name: "the patch byte's low four bits alone", before: &[0, 0, 0, HIGH], patch: (4, 1, &[2, 3, 4, 0x15]), at: PATCH_AT, cell: (4, 7), byte: HIGH | 5 },
        Stamp { name: "below the base, column 1 written after column 0", before: &[], patch: (2, 1, &[2, 3]), at: PATCH_BELOW, cell: (0, 0), byte: 3 },
        Stamp { name: "below the base, row 1 written after row 0", before: &[], patch: (1, 2, &[3, 2]), at: PATCH_BELOW, cell: (0, 0), byte: 2 },
        Stamp { name: "a wall written stops later cells", before: &[], patch: (2, 1, &[WALL, 3]), at: PATCH_BELOW, cell: (0, 0), byte: WALL },
        Stamp { name: "column by column: (1, 0)'s 9 before (0, 1)'s 8", before: &[], patch: (2, 2, &[1, WALL, OUTSIDE, 2]), at: PATCH_BELOW, cell: (0, 0), byte: OUTSIDE },
        Stamp { name: "a patch with no cell bytes writes 9", before: &[], patch: (2, 1, &[]), at: PATCH_AT, cell: (4, 5), byte: OUTSIDE },
        Stamp { name: "and nothing past its columns", before: &[], patch: (2, 1, &[]), at: PATCH_AT, cell: (4, 6), byte: 0 },
    ];
    for row in rows {
        let mut g = level(row.before);
        let (columns, rows, cells) = row.patch;
        g.stamp(&patch_of(columns, rows, cells.to_vec()), row.at, Vec3::Y);
        assert_eq!(
            g.bytes[(row.cell.0 * PATCH_SIDE + row.cell.1) as usize],
            row.byte,
            "{}",
            row.name
        );
    }
}

/// When a placeable's patch is stamped, the walk grid shall immediately turn it from +y to the placeable's facing, a
/// facing of no length as +x, its length not counted. [StampPatch 0x00A46CC0; FromTo 0x004EDF80; RotateVector
/// 0x004CB6D0]
#[test]
fn a_stamped_patch_is_turned_from_plus_y_to_the_facing() {
    struct Turn {
        name: &'static str,
        facing: Vec3,
        first: (i32, i32),
        second: (i32, i32),
    }
    // Patch cells (0.25, 0.25) and (0.75, 0.25), kinds 2 and 3, from (2, 2).
    #[rustfmt::skip]
    let rows = [
        Turn { name: "unturned, +y", facing: Vec3::Y, first: (4, 4), second: (4, 5) },
        Turn { name: "+x: (x, y) to (y, -x)", facing: Vec3::X, first: (3, 4), second: (2, 4) },
        Turn { name: "-y: the half turn", facing: -Vec3::Y, first: (3, 3), second: (3, 2) },
        Turn { name: "3 x: the length not counted", facing: Vec3::X * 3.0, first: (3, 4), second: (2, 4) },
        Turn { name: "no length: as +x", facing: Vec3::ZERO, first: (3, 4), second: (2, 4) },
    ];
    for row in rows {
        let mut g = level(&[]);
        g.stamp(&patch_of(2, 1, vec![2, 3]), PATCH_AT, row.facing);
        assert_eq!(
            [g.kind(row.first.0, row.first.1), g.kind(row.second.0, row.second.1)],
            [2, 3],
            "{}",
            row.name
        );
        let written = g.bytes.iter().filter(|&&b| b != 0).count();
        assert_eq!(written, 2, "{}: those two cells alone", row.name);
    }
}

/// When a placeable's patch is lifted, the walk grid shall immediately make each level cell under it of kind 7 or 8
/// kind 1, its counters kept, whatever the patch holds, and leave every other kind. [StampPatch 0x00A46CC0 mode 1:
/// 0x00A46DDF-0x00A46DF9]
#[test]
fn a_lifted_patch_opens_its_doors_and_walls_to_kind_1() {
    let mut g = level(&[HIGH | DOOR, HIGH | WALL, HIGH | STANDING, OUTSIDE, HIGH | 15]);
    g.unstamp(&patch_of(5, 1, vec![WALL; 5]), PATCH_AT, Vec3::Y);
    assert!(g.same_bytes(&level(&[
        HIGH | OPENED,
        HIGH | OPENED,
        HIGH | STANDING,
        OUTSIDE,
        HIGH | 15
    ])));
}

/// If the level grid has no rows or columns, then the walk grid shall never change for a stamp or a lift. [StampPatch
/// 0x00A46CC0: 0x00A46CFA-0x00A46D08]
#[test]
fn a_grid_of_no_cells_takes_no_patch() {
    let patch = patch_of(1, 1, vec![WALL]);
    let mut g = make(Vec::new(), 0);
    g.stamp(&patch, Vec2::ZERO, Vec3::Y);
    g.unstamp(&patch, Vec2::ZERO, Vec3::Y);
    assert!(g.same_bytes(&make(Vec::new(), 0)));
}

/// When a placeable's patch is stamped or lifted, the walk grid shall show it to the end test, the straight walk and
/// the cell search immediately, before the next question. [StampPatch 0x00A46CC0; IsFree 0x00A62A90; CanWalkStraight
/// 0x00A4BB80; Cost 0x00A45AA0]
#[test]
fn a_patch_changes_what_every_question_answers_at_once() {
    let mut g = open();
    let door = WalkPatch {
        cells: vec![DOOR],
        ..one_cell_patch()
    };
    let at = centre(&g, 5, 4) - Vec2::new(0.25, 0.25);
    let (a, b) = (centre(&g, 5, 1), centre(&g, 5, 8));
    g.stamp(&door, at, Vec3::Y);
    let (r, c) = g.point_cell(at + Vec2::new(0.25, 0.25));
    assert_eq!(g.kind(r, c), DOOR, "the patch's kind on the cell");
    assert!(!g.is_free(centre(&g, r, c), 0.5), "the end test sees it");
    assert!(!g.direct(a, b, Mover::default()), "the straight walk sees it");
    assert_eq!(
        g.step_cost((r, c), false, Mover::default(), true, (9, 9)),
        9.0,
        "the cell search pays for it"
    );
    g.unstamp(&door, at, Vec3::Y);
    assert_eq!(g.kind(r, c), OPENED, "lifted: kind 1");
    assert!(g.direct(a, b, Mover::default()), "and walked straight");
    let mut walled = open();
    walled.set_kind(r, c, OUTSIDE);
    walled.stamp(&door, at, Vec3::Y);
    assert_eq!(walled.kind(r, c), OUTSIDE, "no patch kind on the outside");
}

/// When a trap is detected or an area effect is placed, the walk grid shall immediately count its cells, so no straight
/// walk crosses them and a step onto one pays 2 more. [StampPlaceablePatch 0x00A46E60; AddPlaceableCounter 0x00A490B0;
/// CCAreaOfEffectObject::SetLocation 0x007E60D0]
#[test]
fn a_detected_trap_or_an_area_effect_counts_its_cells_against_straight_walks() {
    let g = open();
    let at = centre(&g, 5, 4) - Vec2::new(0.25, 0.25);
    let (a, b) = (centre(&g, 5, 1), centre(&g, 5, 8));
    let (r, c) = g.point_cell(at + Vec2::new(0.25, 0.25));
    let mut trap = open();
    trap.count_patch(&one_cell_patch(), at, Vec3::Y);
    assert_eq!(trap.placeable_count(r, c), 1, "the trap's cell counted");
    assert!(
        !trap.direct(a, b, Mover::default()),
        "no straight walk over a detected trap"
    );
    assert_eq!(
        trap.step_cost((r, c), false, Mover::default(), true, (9, 9)),
        3.0,
        "a step onto it: 1 + 2"
    );
    let mut effect = open();
    let place = effect.centre(5, 5);
    effect.mark_area_of_effect(3, place, 0.1, |p| p.xy().distance(place.xy()) < 0.1);
    assert_eq!(effect.placeable_count(5, 5), 1, "the area effect's own cell counted");
    assert!(
        !effect.direct(a, b, Mover::default()),
        "no straight walk over an area effect"
    );
}

/// When a script opens, shuts or marks a door's trap, the walk grid shall show the straight walk the change
/// immediately, before the script's next command. [ForScript_SetPlaceableState 0x0074F9D0; ForScript_SetTrapDetected
/// 0x0074FBD0; CCPlaceable::ApplyWalkPatch 0x0074DBA0; StampTrapPatch 0x0074E5E0]
#[test]
fn a_door_a_script_opens_is_open_to_the_next_question_in_the_same_step() {
    use crate::world::objects::walk_patch::test_types::{OneType, area_with_grid};
    let mut world = World::default();
    let shut = WalkPatch {
        cells: vec![DOOR],
        ..one_cell_patch()
    };
    let types = OneType {
        patches: vec![shut, one_cell_patch()],
        removed_when_dead: false,
    };
    let area = area_with_grid(&mut world, open(), types);
    let g = world.walk_grid(area).unwrap();
    let at = centre(g, 5, 4) - Vec2::new(0.25, 0.25);
    let (a, b) = (centre(g, 5, 1), centre(g, 5, 8));
    let door = world.add(
        ObjectType::Placeable,
        "door",
        "door",
        crate::scripting::value::OBJECT_INVALID,
        at.extend(0.0),
    );
    world.model_state_mut(door).unwrap().appearance = 1;
    if let Some(h) = world.placeable_mut(door) {
        h.durability.health = 1;
        h.base_type = Some(crate::world::objects::door::DOOR_BASE_TYPE);
    }
    world.add_object(door, area, crate::world::area_objects::Entry::Arrival);
    let walks = |w: &World| w.walk_grid(area).unwrap().direct(a, b, Mover::default());
    assert!(!walks(&world), "shut as it is put down");
    let mut f = crate::scripting::delivery::functions(&mut world);
    set_placeable_state(&mut f.game, door, 1);
    assert!(walks(f.game.world), "opened: open before the call returns");
    set_trap_detected(&mut f.game, door, 1);
    assert!(!walks(f.game.world), "a detected trap there: no straight walk");
    set_trap_detected(&mut f.game, door, 0);
    set_placeable_state(&mut f.game, door, 0);
    assert!(!walks(f.game.world), "shut again");
}
