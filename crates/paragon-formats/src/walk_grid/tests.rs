use super::*;
use crate::gff4::LIST;
use crate::gff4::test_file::{At, F32, Gff4, S8, S16, S32, STRUCT_REF, STRUCT_REFS, U8, U16, VECTOR3};

/// The templates of a grid: the AreaGridArea, a sector and the static physics.
struct Shapes {
    navi: u16,
    sector: u16,
    physics: u16,
}

/// The grid's templates, the AreaGridArea's at index `at` and the other two after it.
fn shapes(b: &mut Gff4, at: u16) -> Shapes {
    let (sector, physics) = (at + 1, at + 2);
    let navi = b.template(
        *b"NAVI",
        &[
            (COLUMNS, S32, 0),
            (ROWS, S32, 0),
            (CELL_SIZE, F32, 0),
            (CLEARANCE, F32, 0),
            (BASE, VECTOR3, 0),
            (NORMAL, VECTOR3, 0),
            (CELLS, U8, LIST),
            (HEIGHTS, S16, LIST),
            (SECTOR_SIZE, S32, 0),
            (SECTORS, sector, STRUCT_REFS),
            (MEMORY, U8, LIST),
            (SOUND_DATA, S8, LIST),
            (LIGHT_SUBSETS16, U16, LIST),
            (COLLISION, physics, STRUCT_REF),
        ],
    );
    b.template(*b"SECT", &[(SECTOR_OFFSET, U16, 0), (SECTOR_ENTRANCES, U8, 0)]);
    b.template(*b"PHYS", &[(COLLISION_DATA, U8, LIST)]);
    Shapes { navi, sector, physics }
}

/// Sectors of (offset, entrances), added and listed in the grid.
fn add_sectors(b: &mut Gff4, k: &Shapes, g: At, sectors: &[(u16, u8)]) {
    let added: Vec<At> = sectors
        .iter()
        .map(|&(offset, count)| {
            let s = b.add_unset(k.sector);
            b.u16(s, SECTOR_OFFSET, offset);
            b.u8(s, SECTOR_ENTRANCES, count);
            s
        })
        .collect();
    b.structs(g, SECTORS, &added);
}

/// A grid of 4 by 2 cells of 0.5 m with a sector size of 2: two first-level blocks and one second-level block,
/// three sectors. Block 0 has an entrance at its cell 3 whose one edge leads east to block 1's entrance 0 and
/// whose parent is the second level's entrance 0; block 1 an entrance at its cell 0 with an edge back west and an
/// edge north, off the level, left out; the second level's block an entrance at (8, 4) sixteenths.
fn grid(b: &mut Gff4, k: &Shapes) -> At {
    let g = b.add_unset(k.navi);
    b.i32(g, COLUMNS, 4);
    b.i32(g, ROWS, 2);
    b.f32(g, CELL_SIZE, 0.5);
    b.f32(g, CLEARANCE, 0.75);
    b.floats(g, BASE, &[-1.0, -2.0, 0.0]);
    b.floats(g, NORMAL, &[0.0, 0.0, 2.0]);
    b.list(g, CELLS, 8, &[1, 1, 9, 10, 1, 1, 1, 1]);
    let heights: Vec<u8> = [16i16, -16, 0, 0, 0, 0, 0, 32]
        .iter()
        .flat_map(|h| h.to_le_bytes())
        .collect();
    b.list(g, HEIGHTS, 8, &heights);
    b.list(g, SOUND_DATA, 8, &[0xFF, 5, 5, 5, 5, 5, 5, 0xFF]);
    b.list(g, LIGHT_SUBSETS16, 2, &[1, 0, 2, 0]);
    b.i32(g, SECTOR_SIZE, 2);
    // The memory: block 0's parent byte at 0, its record at 1 and 2 and its edge at 3; block 1's parent byte at 4,
    // its record at 5 and 6 and its edges at 7 and 8; the second level's record at 9 and 10.
    // Neighbours (0x00A4AB80) reads the high three bits as direction. The low five are entrance zero.
    let memory = [0, 3, 1, 0x20, 0xFF, 0, 2, 0x60, 0, 0x84, 0];
    b.list(g, MEMORY, memory.len() as u32, &memory);
    add_sectors(b, k, g, &[(1, 1), (5, 1), (9, 1)]);
    let p = b.add_unset(k.physics);
    b.list(p, COLLISION_DATA, 3, b"NXS");
    b.child(g, COLLISION, p);
    g
}

/// A layout whose top struct holds the grid under EnvAreaPathfindExport.
fn layout() -> Vec<u8> {
    let mut b = Gff4::new(*b"ARL ", *b"V1.0");
    // Templates by index: the top 0, the export 1, the grid's from 2.
    let top = b.template(*b"ARL ", &[(PATHFIND_EXPORT, 1, STRUCT_REF)]);
    let export = b.template(*b"PFEX", &[(GRID_AREA, 2, STRUCT_REF)]);
    let k = shapes(&mut b, 2);
    let t = b.add_unset(top);
    let e = b.add_unset(export);
    b.child(t, PATHFIND_EXPORT, e);
    let g = grid(&mut b, &k);
    b.child(e, GRID_AREA, g);
    b.bytes()
}

/// A grid made alone, its AreaGridArea the top struct, by `fill`.
fn alone(fill: impl FnOnce(&mut Gff4, &Shapes, At)) -> Vec<u8> {
    let mut b = Gff4::new(*b"NAVI", *b"V1.0");
    let k = shapes(&mut b, 0);
    let g = b.add_unset(k.navi);
    fill(&mut b, &k, g);
    b.bytes()
}

/// The grid's fields and its lists of cells shall read as written, the normal too, the padding half the
/// cell where the struct has none, and the 16-bit light subsets read where it has no 8-bit list.
#[test]
fn a_grid_reads_its_cells() {
    let g = read(&layout()).expect("a grid");
    assert_eq!((g.columns, g.rows, g.cell_size, g.clearance), (4, 2, 0.5, 0.75));
    assert_eq!(g.padding, 0.25);
    assert_eq!(g.base, [-1.0, -2.0, 0.0]);
    assert_eq!(g.normal, [0.0, 0.0, 2.0]);
    assert_eq!(g.cells, [1, 1, 9, 10, 1, 1, 1, 1]);
    assert_eq!(g.heights, [16, -16, 0, 0, 0, 0, 0, 32]);
    assert_eq!(g.sounds, [-1, 5, 5, 5, 5, 5, 5, -1]);
    assert!(g.light_subsets.is_empty());
    assert_eq!(g.light_subsets16, [1, 2]);
    assert_eq!(g.collision, b"NXS");
}

/// EntranceCell (0x00A49E30) uses cells and SuperEntranceCell (0x00A49F70) uses sixteenths.
/// The malformed north edge is a reader safety check. Neighbours (0x00A4AB80) trusts the file, but
/// WalkGrid::node_cell indexes directly by the block and entrance returned here.
#[test]
fn the_coarse_levels_decode() {
    let g = read(&layout()).expect("a grid");
    assert_eq!(g.levels.len(), 2);
    let first = &g.levels[0];
    assert_eq!((first.block_cells, first.columns, first.rows), (2, 2, 1));
    assert_eq!(
        first.blocks[0],
        [Entrance {
            column: 1,
            row: 1,
            edges: vec![Edge { block: 1, entrance: 0 }],
            parent: Some(0),
        }]
    );
    assert_eq!(
        first.blocks[1],
        [Entrance {
            column: 2,
            row: 0,
            edges: vec![Edge { block: 0, entrance: 0 }],
            parent: None,
        }]
    );
    let second = &g.levels[1];
    assert_eq!((second.block_cells, second.columns, second.rows), (4, 1, 1));
    assert_eq!(
        second.blocks[0],
        [Entrance {
            column: 2,
            row: 1,
            edges: Vec::new(),
            parent: None,
        }]
    );
}

/// A cell size under the floor shall be raised to it, the padding still half the size as written; a normal of no
/// length shall be kept as written; sectors that fit neither cut give no coarse levels.
#[test]
fn the_load_floors_the_cell_and_keeps_a_normal() {
    let bytes = alone(|b, _, g| {
        b.f32(g, CELL_SIZE, 0.004);
        b.i32(g, SECTOR_SIZE, 16);
        b.i32(g, COLUMNS, 32);
        b.i32(g, ROWS, 32);
    });
    let file = gff4::File::parse(&bytes).expect("a GFF4");
    let grid = Grid::of(&file.root().expect("a root"));
    // AreaGridEntry::Load (0x00A48900) uses the original size for padding.
    assert_eq!(grid.cell_size, 0.01);
    assert_eq!(grid.padding, 0.002);
    assert_eq!(grid.normal, [0.0; 3]);
    assert!(grid.levels.is_empty());
}

/// A grid struct without the sector size shall read it as 16, the default the exe's load reads it with.
/// [MapAbstraction::Load 0x00A4A9F0: 0x00A4AAA6]
#[test]
fn a_grid_without_its_sector_size_has_16() {
    let mut b = Gff4::new(*b"NAVI", *b"V1.0");
    let navi = b.template(
        *b"NAVI",
        &[
            (COLUMNS, S32, 0),
            (ROWS, S32, 0),
            (SECTORS, 1, STRUCT_REFS),
            (MEMORY, U8, LIST),
        ],
    );
    let sector = b.template(*b"SECT", &[(SECTOR_OFFSET, U16, 0), (SECTOR_ENTRANCES, U8, 0)]);
    let g = b.add_unset(navi);
    b.i32(g, COLUMNS, 4);
    b.i32(g, ROWS, 2);
    // Load only reads the sector size when both lists exist.
    let block = b.add_unset(sector);
    b.u16(block, SECTOR_OFFSET, 0);
    b.u8(block, SECTOR_ENTRANCES, 1);
    b.structs(g, SECTORS, &[block]);
    b.list(g, MEMORY, 2, &[0, 0]);
    let bytes = b.bytes();
    let file = gff4::File::parse(&bytes).expect("a GFF4");
    let grid = Grid::of(&file.root().expect("a root"));
    assert_eq!(grid.sector_size, 16);
    assert_eq!(grid.levels[0].block_cells, 16);
}

/// A sector's offset less than the one before shall be taken 0x10000 further, and a sector whose records then run
/// past the memory shall have no entrances.
#[test]
fn a_sector_past_the_memory_has_no_entrances() {
    let bytes = alone(|b, k, g| {
        b.i32(g, COLUMNS, 4);
        b.i32(g, ROWS, 2);
        b.i32(g, SECTOR_SIZE, 2);
        b.list(g, MEMORY, 3, &[0, 0, 0]);
        add_sectors(b, k, g, &[(1, 1), (0, 1)]);
    });
    let file = gff4::File::parse(&bytes).expect("a GFF4");
    let root = file.root().expect("a root");
    let grid = Grid::of(&root);
    assert_eq!(grid.levels.len(), 1);
    assert_eq!(grid.levels[0].blocks[0].len(), 1);
    assert!(grid.levels[0].blocks[1].is_empty());
}

/// A placeable's patches shall be one a state in the file's order, a state without a grid a grid of nothing.
#[test]
fn patches_are_one_a_state() {
    let mut b = Gff4::new(*b"PWK ", *b"V1.0");
    // Templates by index: the top 0, a state 1, the grid's from 2.
    let top = b.template(*b"PWK ", &[(ROOM_LIST, 1, STRUCT_REFS)]);
    let state = b.template(*b"STAT", &[(GRID_AREA, 2, STRUCT_REF)]);
    let k = shapes(&mut b, 2);
    let t = b.add_unset(top);
    let empty = b.add_unset(state);
    let full = b.add_unset(state);
    let g = grid(&mut b, &k);
    b.child(full, GRID_AREA, g);
    b.structs(t, ROOM_LIST, &[empty, full]);
    let states = patches(&b.bytes()).expect("patches");
    assert_eq!(states.len(), 2);
    assert_eq!(states[0], Grid::default());
    assert_eq!(states[1].cells.len(), 8);
}

/// A layout without a grid, and bytes cut short, shall be refused.
#[test]
fn what_has_no_grid_is_refused() {
    let mut b = Gff4::new(*b"ARL ", *b"V1.0");
    let top = b.template(*b"ARL ", &[(PATHFIND_EXPORT, 0, STRUCT_REF)]);
    b.add_unset(top);
    assert!(read(&b.bytes()).is_err());
    assert!(read(&layout()[..24]).is_err());
    assert!(patches(&layout()[..24]).is_err());
}
