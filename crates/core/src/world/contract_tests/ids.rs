//! The object table's ids: the three pools an id is taken from, an id asked for, the wrap at a pool's limit, the pools'
//! cursors in a save and after a load, and what a lookup for "an object" or a game object answers.

use super::*;
use crate::scripting::value::OBJECT_INVALID;

/// The pools' starting cursors: each one below its base (`WorldDatabase::CreateIdPools` 0x004D59A0).
const FRESH: [u32; 3] = [0, 0x3FFF_FFFF, 0x7FFF_FFFF];
/// How far past the last id given a saved id lies.
const SAVED_ID_AHEAD: u32 = 100;
/// A save's last ids of the three pools, each within its pool's range (from 1, 0x40000000 and 0x80000000).
const SAVED_LAST_IDS: [u32; 3] = [9_000, 0x4000_0100, 0x8000_0200];
/// A pool number past the three.
const NO_POOL: u32 = 3;

/// A row of ids asked for in turn (none for an unasked one), the ids the world already holds, and what each is given.
struct Asked {
    name: &'static str,
    asks: &'static [Option<u32>],
    held: &'static [u32],
    given: &'static [Option<u32>],
    cursors: [u32; 3],
}

/// When an object is made, the object table shall immediately give the id asked for if no object holds it, else the
/// next free id of the pool its range names; none asked, or -1, the first pool's next. [`WorldDatabase::
/// AddObjectWithId` 0x004D6610, `AddObject` 0x004D6760, `IdPool::TakeId` 0x004D5E60, `TakeNextId` 0x004D5DC0]
#[test]
fn an_object_is_given_the_id_asked_for_else_its_pools_next() {
    #[rustfmt::skip]
    let rows = [
        Asked { name: "unasked ids run from 1", asks: &[None, None, None, None], held: &[], given: &[Some(1), Some(2), Some(3), Some(4)], cursors: [4, FRESH[1], FRESH[2]] },
        Asked { name: "-1 asks for none", asks: &[Some(OBJECT_INVALID), Some(OBJECT_INVALID), None], held: &[], given: &[Some(1), Some(2), Some(3)], cursors: [3, FRESH[1], FRESH[2]] },
        Asked { name: "a free id asked is granted, the cursor moved up to it", asks: &[Some(500), None], held: &[], given: &[Some(500), Some(501)], cursors: [501, FRESH[1], FRESH[2]] },
        Asked { name: "a free id below the cursor is granted, the cursor kept", asks: &[Some(300), Some(5), None], held: &[], given: &[Some(300), Some(5), Some(301)], cursors: [301, FRESH[1], FRESH[2]] },
        Asked { name: "a held id gives its pool's next", asks: &[Some(10), Some(10)], held: &[], given: &[Some(10), Some(11)], cursors: [11, FRESH[1], FRESH[2]] },
        Asked { name: "the second pool's", asks: &[Some(0x4000_0005), Some(0x4000_0005)], held: &[], given: &[Some(0x4000_0005), Some(0x4000_0006)], cursors: [0, 0x4000_0006, FRESH[2]] },
        Asked { name: "the third pool's", asks: &[Some(0x8000_0010), Some(0x8000_0010)], held: &[], given: &[Some(0x8000_0010), Some(0x8000_0011)], cursors: [0, FRESH[1], 0x8000_0011] },
        Asked { name: "0 is in no range: the second pool's", asks: &[Some(0x5000_0000), Some(0)], held: &[], given: &[Some(0x5000_0000), Some(0)], cursors: [0, 0x5000_0000, FRESH[2]] },
    ];
    for row in rows {
        let mut ids = fresh_ids();
        let mut held: Vec<u32> = row.held.to_vec();
        let given: Vec<Option<u32>> = row
            .asks
            .iter()
            .map(|&asked| {
                let id = ids.take(asked, |i| held.contains(&i));
                held.extend(id);
                id
            })
            .collect();
        assert_eq!(given, row.given, "{}", row.name);
        assert_eq!(ids.cursors(), row.cursors, "{}", row.name);
    }
    // The same through the world's own objects: a destroyed id is free again, and the object is stored under its id.
    let mut w = bare_world();
    let first = waypoint(&mut w, None);
    assert_eq!(waypoint(&mut w, None), first + 1, "one more than the last");
    let saved = first + SAVED_ID_AHEAD;
    assert_eq!(
        waypoint(&mut w, Some(saved)),
        saved,
        "a saved id above the counter is kept"
    );
    assert_eq!(waypoint(&mut w, None), saved + 1, "and later ids are above it");
    destroyed(&mut w, first);
    assert_eq!(
        waypoint(&mut w, Some(first)),
        first,
        "a saved id below the counter and free is kept"
    );
    assert_eq!(waypoint(&mut w, None), saved + 2, "and the counter stayed");
    assert_eq!(
        waypoint(&mut w, Some(saved)),
        saved + 3,
        "a saved id held already gives the next"
    );
    assert_eq!(
        waypoint_asked(&mut w, OBJECT_INVALID, "b"),
        saved + 4,
        "-1 asked is none asked"
    );
    assert_eq!(
        game_object(&w, saved + 4),
        Some((saved + 4, ObjectType::Waypoint)),
        "stored under the id given"
    );
}

/// If the pool of an asked id is full, then the object table shall immediately give no id and take none from another
/// pool. [`WorldDatabase::AddObject` 0x004D6760, `TakeNextId` 0x004D5DC0's full circle]
#[test]
fn a_full_pool_gives_no_id() {
    let mut ids = fresh_ids();
    ids.load(2, 0xFFFF_FFFD);
    assert_eq!(ids.take(Some(0x8000_0000), |_| true), None);
    assert_eq!(&ids.cursors()[..2], &FRESH[..2]);
}

/// A row of the pool an id falls in.
struct Range {
    id: u32,
    pool: usize,
}

/// When an id is asked of the object table, it shall immediately take it from the pool of its range: 1 to 0x3FFFFFFF
/// the first, 0x80000000 to 0xFFFFFFFE the third, every other the second. [`WorldDatabase::CreateIdPools` 0x004D59A0,
/// `AddObject` 0x004D6760]
#[test]
fn an_id_is_of_the_pool_whose_range_holds_it() {
    let rows = [
        Range { id: 1, pool: 0 },
        Range {
            id: 0x3FFF_FFFF,
            pool: 0,
        },
        Range {
            id: 0x4000_0000,
            pool: 1,
        },
        Range {
            id: 0x7FFF_FFFF,
            pool: 1,
        },
        Range {
            id: 0x8000_0000,
            pool: 2,
        },
        Range {
            id: 0xFFFF_FFFE,
            pool: 2,
        },
        Range { id: 0, pool: 1 },
        Range {
            id: OBJECT_INVALID,
            pool: 1,
        },
    ];
    for row in rows {
        assert_eq!(fresh_ids().pool_of(row.id), row.pool, "{:#x}", row.id);
    }
}

/// A row of a pool from base 10 below its limit: its state, the ids the world holds, and the next ids it gives.
struct Next {
    name: &'static str,
    pool: fn() -> crate::world::area_index::IdPool,
    held: fn(u32) -> bool,
    given: &'static [Option<u32>],
    cursor: u32,
}

/// When a pool gives its next id, the object table shall immediately count up from its cursor until its limit, then
/// wrap to base - 1 and give the first id no object holds. [`IdPool::TakeNextId` 0x004D5DC0]
#[test]
fn a_pool_counts_up_then_wraps_and_skips_held_ids() {
    #[rustfmt::skip]
    let rows = [
        Next { name: "unwrapped: up, unchecked", pool: || pool(10, 20, 9), held: |_| true, given: &[Some(10), Some(11), Some(12)], cursor: 12 },
        Next { name: "the limit wraps to base - 1", pool: || pool(10, 13, 9), held: |_| false, given: &[Some(10), Some(11), Some(12), Some(9)], cursor: 9 },
        Next { name: "base - 1 held: the next free", pool: || pool(10, 13, 12), held: |id| id == 9, given: &[Some(10)], cursor: 10 },
        Next { name: "wrapped: a free cursor id", pool: || wrapped_pool(10, 13), held: |id| id == 11, given: &[Some(10)], cursor: 10 },
        Next { name: "wrapped: held ids skipped", pool: || wrapped_pool(10, 20), held: |id| id == 10 || id == 11, given: &[Some(12)], cursor: 12 },
        Next { name: "wrapped: past the limit", pool: || wrapped_pool(10, 13), held: |id| id <= 14, given: &[Some(15)], cursor: 15 },
        Next { name: "at 0xFFFFFFFF back to base - 1", pool: || wrapped_pool(0xFFFF_FFF0, 0xFFFF_FFF2), held: |id| id != 0xFFFF_FFEF, given: &[Some(0xFFFF_FFEF)], cursor: 0xFFFF_FFEF },
        Next { name: "a full circle: none", pool: || pool(0xFFFF_FFF0, 0xFFFF_FFF2, 0xFFFF_FFF1), held: |_| true, given: &[None], cursor: 0xFFFF_FFFE },
    ];
    for row in rows {
        let mut p = (row.pool)();
        let given: Vec<Option<u32>> = row.given.iter().map(|_| p.take_next(row.held)).collect();
        assert_eq!(given, row.given, "{}", row.name);
        assert_eq!(p.cursor, row.cursor, "{}", row.name);
    }
}

/// A row of an id asked of a pool from base 10 below 20: the pool, the ids the world holds, the answer and the cursor
/// after.
struct Take {
    name: &'static str,
    wrapped_at: Option<u32>,
    cursor: u32,
    asked: u32,
    held: &'static [u32],
    granted: bool,
    cursor_after: u32,
}

/// When an id is asked of a pool, the object table shall immediately grant an unwrapped pool's id above its cursor
/// unchecked, any other only if free, and move the cursor up to a granted id, never down. [`IdPool:: TakeId`
/// 0x004D5E60]
#[test]
fn a_pool_grants_an_asked_id_by_its_cursor() {
    #[rustfmt::skip]
    let rows = [
        Take { name: "above, unwrapped: unchecked", wrapped_at: None, cursor: 9, asked: 15, held: &[15], granted: true, cursor_after: 15 },
        Take { name: "held at the cursor", wrapped_at: None, cursor: 15, asked: 15, held: &[15], granted: false, cursor_after: 15 },
        Take { name: "held below the cursor", wrapped_at: None, cursor: 15, asked: 12, held: &[12], granted: false, cursor_after: 15 },
        Take { name: "free below the cursor", wrapped_at: None, cursor: 15, asked: 11, held: &[15], granted: true, cursor_after: 15 },
        Take { name: "wrapped: held above", wrapped_at: Some(12), cursor: 12, asked: 17, held: &[17], granted: false, cursor_after: 12 },
        Take { name: "wrapped: free above moves the cursor", wrapped_at: Some(12), cursor: 12, asked: 17, held: &[], granted: true, cursor_after: 17 },
        Take { name: "wrapped: free below keeps it", wrapped_at: Some(12), cursor: 12, asked: 5, held: &[], granted: true, cursor_after: 12 },
    ];
    for row in rows {
        let mut p = match row.wrapped_at {
            Some(at) => {
                let mut p = wrapped_pool(10, 20);
                assert!(p.take_id(at, |_| false));
                p
            }
            None => pool(10, 20, row.cursor),
        };
        assert_eq!(
            p.take_id(row.asked, |i| row.held.contains(&i)),
            row.granted,
            "{}",
            row.name
        );
        assert_eq!(p.cursor, row.cursor_after, "{}", row.name);
    }
}

/// A row of a save's id entries: the pools' cursors, the ids then taken, and the entries written.
struct Written {
    name: &'static str,
    cursors: [u32; 3],
    then_taken: &'static [Option<u32>],
    written: [(u32, u32); 3],
}

/// When a save is written, the object table shall immediately write three entries in this order: pools 1, 0, 2, each
/// its pool number then its cursor as an unsigned 32-bit value, moving no cursor. [`WorldDatabase::WriteToSave`
/// 0x004D5AD0, `IdPool::Save` 0x004D5A20, `DefineSaveStruct` 0x004D64C0]
#[test]
fn a_save_writes_the_pools_1_0_2_with_their_cursors() {
    #[rustfmt::skip]
    let rows = [
        Written { name: "a fresh database", cursors: FRESH, then_taken: &[], written: [(1, 0x3FFF_FFFF), (0, 0), (2, 0x7FFF_FFFF)] },
        Written { name: "the cursors as read", cursors: [700, 0x4000_0050, 0x8000_0009], then_taken: &[], written: [(1, 0x4000_0050), (0, 700), (2, 0x8000_0009)] },
        Written { name: "the cursors as taken", cursors: [700, 0x4000_0050, 0x8000_0009], then_taken: &[None, Some(0x8000_0100)], written: [(1, 0x4000_0050), (0, 701), (2, 0x8000_0100)] },
        Written { name: "unsigned, the highest", cursors: [0x3FFF_FFFE, 0x7FFF_FFFE, 0xFFFF_FFFD], then_taken: &[], written: [(1, 0x7FFF_FFFE), (0, 0x3FFF_FFFE), (2, 0xFFFF_FFFD)] },
    ];
    for row in rows {
        let mut ids = ids_at(row.cursors);
        for &asked in row.then_taken {
            ids.take(asked, |_| false);
        }
        let before = ids.cursors();
        assert_eq!(ids.write_to_save(), row.written, "{}", row.name);
        assert_eq!(ids.cursors(), before, "{}: no cursor moved", row.name);
        let mut back = fresh_ids();
        for (pool, cursor) in row.written {
            back.load(pool, cursor);
        }
        assert_eq!(back.cursors(), before, "{}: read back", row.name);
    }
    // The world's own save: its pools' last ids in that order.
    let mut w = bare_world();
    for (pool, last) in SAVED_LAST_IDS.into_iter().enumerate() {
        pool_loaded(&mut w, pool as u32, last);
    }
    let [zero, one, two] = SAVED_LAST_IDS;
    assert_eq!(pools_written(&w), [(1, one), (0, zero), (2, two)], "the world's save");
}

/// A row of a save's id entries read: the entries in the file's order and the cursors after.
struct Read {
    name: &'static str,
    entries: &'static [(u32, u32)],
    cursors: [u32; 3],
}

/// When a save's id entries are read, the object table shall immediately set each named pool's cursor in the file's
/// order, skipping a pool above 2 and a cursor outside the pool's base to its limit. [`WorldDatabase::ReadFromSave`
/// 0x004D5D00: 0x004D5D88, 0x004D5D91, 0x004D5DA0; `IdPool::Load` 0x004D5CD0]
#[test]
fn a_saves_entries_set_the_pools_cursors_in_the_files_order() {
    #[rustfmt::skip]
    let rows = [
        Read { name: "none", entries: &[], cursors: FRESH },
        Read { name: "pool 0", entries: &[(0, 500)], cursors: [500, FRESH[1], FRESH[2]] },
        Read { name: "pool 1", entries: &[(1, 0x4000_0010)], cursors: [0, 0x4000_0010, FRESH[2]] },
        Read { name: "pool 2", entries: &[(2, 0x8000_0020)], cursors: [0, FRESH[1], 0x8000_0020] },
        Read { name: "every entry, in order", entries: &[(2, 0x8000_0002), (0, 7), (1, 0x4000_0001)], cursors: [7, 0x4000_0001, 0x8000_0002] },
        Read { name: "a later lower one replaces", entries: &[(0, 9), (0, 7)], cursors: [7, FRESH[1], FRESH[2]] },
        Read { name: "another pool number skipped", entries: &[(3, 500), (u32::MAX, 500), (0, 600)], cursors: [600, FRESH[1], FRESH[2]] },
        Read { name: "pool 0 past its limit", entries: &[(0, 500), (0, 0x4000_0000)], cursors: [500, FRESH[1], FRESH[2]] },
        Read { name: "pool 1 below its base", entries: &[(1, 500)], cursors: FRESH },
        Read { name: "pool 2 below its base", entries: &[(2, 0x7FFF_FFFE)], cursors: FRESH },
        Read { name: "pool 2 at its limit", entries: &[(2, 0xFFFF_FFFE)], cursors: FRESH },
        Read { name: "the ranges' ends kept", entries: &[(0, 1), (1, 0x7FFF_FFFE), (2, 0x8000_0000)], cursors: [1, 0x7FFF_FFFE, 0x8000_0000] },
    ];
    for row in rows {
        let mut ids = fresh_ids();
        for &(pool, cursor) in row.entries {
            ids.load(pool, cursor);
        }
        assert_eq!(ids.cursors(), row.cursors, "{}", row.name);
    }
    // The world's own load: each pool's saved last id, and another pool number passed over.
    let mut w = bare_world();
    for (pool, last) in SAVED_LAST_IDS.into_iter().enumerate() {
        pool_loaded(&mut w, pool as u32, last);
    }
    assert_eq!(id_cursors(&w), SAVED_LAST_IDS);
    pool_loaded(&mut w, NO_POOL, SAVED_LAST_IDS[0] + 1);
    assert_eq!(id_cursors(&w), SAVED_LAST_IDS, "another pool number");
}

/// After a save's cursors are read, the object table shall give each pool's next id one above its cursor, so a loaded
/// game's ids go on from the saved counters. [`IdPool::Load` 0x004D5CD0, `TakeNextId` 0x004D5DC0; the counters written
/// by 0x004D5AD0 and read by 0x004D5D00]
#[test]
fn ids_after_a_load_go_on_from_the_saved_cursor() {
    let mut ids = fresh_ids();
    ids.load(0, 9_000);
    assert_eq!(ids.take(None, |_| false), Some(9_001));
    let mut p = pool(10, 20, 14);
    assert_eq!(p.take_next(|_| false), Some(15));
    let mut p = pool(10, 20, 0);
    assert_eq!(p.take_next(|_| false), Some(10), "a cursor below the base is not taken");
    // Through the world's save and load.
    let mut w = bare_world();
    let first = waypoint(&mut w, None);
    let saved = first + SAVED_ID_AHEAD;
    waypoint(&mut w, Some(saved));
    let mut loaded = ids_saved_and_loaded(&w);
    assert_eq!(waypoint(&mut loaded, None), saved + 1, "a loaded game's next id");
}

/// Ids a save asks for, out of their order.
const SAVED_OUT_OF_ORDER: [u32; 4] = [900, 300, 700, 500];

/// Whatever order objects are made in, every pass over the world's objects shall take them in ascending id order: the
/// table's ids, its objects, and the update order past the objects the time slice ran. [the world's passes by id:
/// `World::ids`, `World::update_order` after `World_Update` 0x0064B010's slice; the order the objects held as a map by
/// id, kept by the entities' index]
#[test]
fn every_pass_over_the_objects_visits_them_in_ascending_id() {
    let mut w = bare_world();
    let made: Vec<u32> = SAVED_OUT_OF_ORDER
        .iter()
        .map(|&id| waypoint(&mut w, Some(id)))
        .collect();
    assert_eq!(made, SAVED_OUT_OF_ORDER, "fixture: each made under the id asked");
    let mut ascending = w.ids();
    ascending.sort_unstable();
    assert_eq!(w.ids(), ascending, "the table's ids");
    let objects: Vec<u32> = w.objects().map(|o| o.id).collect();
    assert_eq!(objects, ascending, "the table's objects");
    let rest: Vec<u32> = w.update_order().into_iter().filter(|id| made.contains(id)).collect();
    assert_eq!(rest, [300, 500, 700, 900], "the update order's rest");
}

/// An id a save kept for the module, above every id a new world gives.
const SAVED_MODULE_ID: u32 = 5_000;

/// When a load puts an object under the id its save kept, the object table shall immediately find it by that id alone,
/// with its own id field, its place in the ascending order and the world's link to it following. [`CCModule::CCModule`
/// 0x00604410 sets the module's id to the save's (0x0060478C) before `AddObject` registers it (CALL 0x0060477E)]
#[test]
fn an_object_put_under_its_saved_id_is_found_by_it_alone() {
    let mut w = bare_world();
    let made = w.module();
    w.restore_module_id(SAVED_MODULE_ID);
    assert_eq!(w.module(), SAVED_MODULE_ID);
    assert!(w.get(made).is_none(), "the id it was made under finds nothing");
    assert_eq!(w.get(SAVED_MODULE_ID).map(|o| o.id), Some(SAVED_MODULE_ID));
    assert_eq!(
        w.ids().last(),
        Some(&SAVED_MODULE_ID),
        "the highest id, last in the order"
    );
    assert_ne!(
        waypoint(&mut w, Some(SAVED_MODULE_ID)),
        SAVED_MODULE_ID,
        "the saved id is held"
    );
}

/// When the app looks an id up as "an object", the object table shall answer a placed object and never an area, the
/// module, the party, a world map, a pin or an id it does not hold. [`CClientExoApp::GetObjectById` 0x005D5BE0 casts
/// through slot +0x18 at 0x005D5C11]
#[test]
fn a_lookup_for_an_object_answers_placed_objects_alone() {
    let (mut w, area) = world();
    for kind in [
        ObjectType::Creature,
        ObjectType::Placeable,
        ObjectType::Item,
        ObjectType::Trigger,
        ObjectType::Waypoint,
        ObjectType::Store,
        ObjectType::Sound,
        ObjectType::Projectile,
        ObjectType::AreaOfEffect,
    ] {
        let o = object(&mut w, area, kind, "o", Vec3::ZERO);
        assert!(found_as_object(&w, o), "{kind:?}");
    }
    let module = w.module();
    let map = object(&mut w, module, ObjectType::Map, "m", Vec3::ZERO);
    let pin = object(&mut w, module, ObjectType::MapPatch, "pin", Vec3::ZERO);
    for id in [area, module, w.party(), map, pin] {
        assert!(exists(&w, id), "{id:#x}: in the table");
        assert!(!found_as_object(&w, id), "{id:#x}");
    }
    for id in [OBJECT_INVALID, gone(&mut w, area)] {
        assert!(!found_as_object(&w, id), "{id:#x}");
    }
}

/// When the engine looks an id up as a game object, the object table shall answer the object of that id of any type,
/// the module, an area and the party included, else nothing. [`CClientExoApp::GetGameObjectById` 0x005D5840]
#[test]
fn a_lookup_for_a_game_object_answers_any_type() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    let (module, party) = (w.module(), w.party());
    #[rustfmt::skip]
    let held = [(c, ObjectType::Creature), (area, ObjectType::Area), (module, ObjectType::Module), (party, ObjectType::Party)];
    for (id, kind) in held {
        assert_eq!(game_object(&w, id), Some((id, kind)), "{kind:?}");
    }
    for id in [MISSING, OBJECT_INVALID, 0, gone(&mut w, area)] {
        assert_eq!(game_object(&w, id), None, "{id:#x}");
    }
}
