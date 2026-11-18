//! Where a save says the game stands: the module's entry (the list, the area and the creature it is written with) and
//! the hero's record's place, which a post-campaign save takes from the epilogue's table.

use super::*;

/// A row of the module's entry: who is controlled, the save's kind and table, and the entry written.
struct Entry {
    name: &'static str,
    follower_controlled: bool,
    kind: i32,
    cells: Option<(Option<&'static str>, Option<&'static str>)>,
    list: &'static str,
    area: &'static str,
}

/// When a save is written, the module shall immediately write as its entry the current list, the controlled creature's
/// area and that creature, a post-campaign save taking table 0x120's cells. [`CCModule::WriteToSave` 0x005FEC20:
/// 0x005FECDC..0x005FED02, 0x005FED07..0x005FED34, 0x005FED7A..0x005FEDC7, 0x005FED7E, 0x005FEDAF, 0x005FEDF5,
/// 0x005FEE0A]
#[test]
fn a_saves_entry_is_the_current_list_and_the_controlled_creatures_area() {
    let both = Some((Some("post_list"), Some("post_area")));
    #[rustfmt::skip]
    let rows = [
        Entry { name: "a manual save, the hero controlled", follower_controlled: false, kind: 0, cells: None, list: "l", area: "a" },
        Entry { name: "a follower controlled in b", follower_controlled: true, kind: 0, cells: None, list: "l", area: "b" },
        Entry { name: "a post-campaign save", follower_controlled: false, kind: POST_CAMPAIGN, cells: both, list: "post_list", area: "post_area" },
        Entry { name: "the post-campaign table, no list cell", follower_controlled: false, kind: POST_CAMPAIGN, cells: Some((None, Some("post_area"))), list: "l", area: "post_area" },
        Entry { name: "the post-campaign table, no area cell", follower_controlled: false, kind: POST_CAMPAIGN, cells: Some((Some("post_list"), None)), list: "post_list", area: "a" },
        Entry { name: "a post-campaign save with no table", follower_controlled: false, kind: POST_CAMPAIGN, cells: None, list: "l", area: "a" },
        Entry { name: "a save of kind 0", follower_controlled: false, kind: 0, cells: both, list: "l", area: "a" },
        Entry { name: "a save of kind 1", follower_controlled: false, kind: 1, cells: both, list: "l", area: "a" },
        Entry { name: "a save of kind 2", follower_controlled: false, kind: 2, cells: both, list: "l", area: "a" },
        Entry { name: "a post-campaign save, a follower controlled", follower_controlled: true, kind: POST_CAMPAIGN, cells: both, list: "post_list", area: "post_area" },
    ];
    for row in rows {
        let (w, hero, follower) = entry_world(row.follower_controlled);
        let cells = row.cells.map(|(list, area)| post_campaign_names(list, area));
        let creature = if row.follower_controlled { follower } else { hero };
        let want = Some((row.list.to_owned(), row.area.to_owned(), creature));
        assert_eq!(save_entry(&w, row.kind, cells.as_ref()), want, "{}", row.name);
    }
}

/// If a save is written with no current list, no controlled creature or one in no area, then the module shall
/// immediately write its own entry, whatever the post-campaign table holds. [`CCModule::WriteToSave` 0x005FEC20:
/// 0x005FEC91, 0x005FECA8, 0x005FECD6, each `JZ 0x005fee3f`]
#[test]
fn with_no_list_or_no_controlled_creature_in_an_area_the_entry_is_the_modules_own() {
    let cells = post_campaign_names(Some("post_list"), Some("post_area"));
    let (mut w, _, _) = entry_world(false);
    let module = w.module();
    let nowhere = object(&mut w, module, ObjectType::Creature, "nowhere", Vec3::ZERO);
    selection_put(&mut w, &[nowhere]);
    assert_eq!(
        save_entry(&w, POST_CAMPAIGN, Some(&cells)),
        None,
        "controlled in no area"
    );
    let (mut w, _, _) = entry_world(false);
    selection_put(&mut w, &[]);
    assert_eq!(save_entry(&w, POST_CAMPAIGN, Some(&cells)), None, "nobody controlled");
    let mut w = bare_world();
    let a = area(&mut w, "a");
    let hero = object(&mut w, a, ObjectType::Creature, "hero", Vec3::ZERO);
    selection_put(&mut w, &[hero]);
    assert_eq!(save_entry(&w, POST_CAMPAIGN, Some(&cells)), None, "no current list");
}

/// A row of the hero's record: the save's kind, the table's place with the position cells left out, and the record.
struct Record {
    name: &'static str,
    kind: i32,
    table: bool,
    missing: &'static [usize],
    record: Option<([f32; 3], Vec3)>,
}

/// When a post-campaign save is written, the area transition shall immediately write the hero's record at table 0x120
/// row 1's place and turn, a missing cell as 0; any other at the hero's own. [`GameModeLoading::Worker` 0x006C6520
/// state 5: 0x006C66E2, 0x006C66E6, 0x006C677B, `FLDZ` 0x006C6781, 0x006C67DC, 0x006C6830]
#[test]
fn a_post_campaign_save_writes_the_heros_record_at_the_tables_place() {
    let table_turn = Vec3::new(0.0, 1.0, 0.0);
    #[rustfmt::skip]
    let rows = [
        Record { name: "the table's place", kind: POST_CAMPAIGN, table: true, missing: &[], record: Some(([10.0, 20.0, 3.0], table_turn)) },
        Record { name: "y and z missing", kind: POST_CAMPAIGN, table: true, missing: &[1, 2], record: Some(([10.0, 0.0, 0.0], table_turn)) },
        Record { name: "no table", kind: POST_CAMPAIGN, table: false, missing: &[], record: None },
        Record { name: "a manual save", kind: crate::save::ask::SaveKind::Manual.number(), table: true, missing: &[], record: None },
        Record { name: "an auto save", kind: 1, table: true, missing: &[], record: None },
        Record { name: "a quick save", kind: crate::save::ask::SaveKind::Quick.number(), table: true, missing: &[], record: None },
    ];
    for row in rows {
        let (mut w, trigger) = hero_on_plate(Vec3::new(0.5, 0.0, 0.0));
        let cells = row
            .table
            .then(|| post_campaign_place([10.0, 20.0, 3.0], table_turn.to_array(), row.missing));
        let want = row.record.map(|(at, turn)| (at, saved_turn(turn)));
        assert_eq!(hero_record(&mut w, row.kind, cells.as_ref()), want, "{}", row.name);
        if row.record.is_none() {
            assert!(waiting_for(&w, trigger).is_empty(), "{}: the hero not moved", row.name);
        }
    }
    let (mut w, _) = hero_on_plate(Vec3::new(0.5, 0.0, 0.0));
    let empty = crate::test_support::TableRows::default();
    let record = hero_record(&mut w, POST_CAMPAIGN, Some(&empty));
    assert_eq!(
        record,
        Some(([0.0; 3], saved_turn(Vec3::ZERO))),
        "an empty table: every cell 0"
    );
}

/// A row of the post-campaign move: where the hero stands, and the trigger's events the move and the move back queue.
struct Moved {
    name: &'static str,
    at: Vec3,
    events: &'static [i32],
}

/// When a post-campaign save moves the hero to the table's place and back, the area transition shall immediately queue
/// in this order the trigger's EXIT and ENTER where it moved. [`GameModeLoading::Worker` 0x006C6520: `SetPosition`
/// 0x006C67D7, 0x006C684F, `SetOrientation` 0x006C685E; `CCCreature::OnPositionChanged` 0x006B5EF0 at 0x006B610A;
/// `SetPosition`'s equal place 0x0069555E; the queue written after, state 7 0x006C6943]
#[test]
fn the_post_campaign_move_and_move_back_queue_the_triggers_exit_then_enter() {
    use crate::game::combat::aoe::{ENTER, EXIT};
    let rows = [
        Moved {
            name: "standing on the trigger",
            at: Vec3::new(0.5, 0.0, 0.0),
            events: &[EXIT, ENTER],
        },
        Moved {
            name: "already at the table's place",
            at: Vec3::new(10.0, 20.0, 3.0),
            events: &[],
        },
    ];
    for row in rows {
        let (mut w, trigger) = hero_on_plate(row.at);
        let cells = post_campaign_place([10.0, 20.0, 3.0], [0.0, 1.0, 0.0], &[]);
        let record = hero_record(&mut w, POST_CAMPAIGN, Some(&cells));
        assert_eq!(record.map(|r| r.0), Some([10.0, 20.0, 3.0]), "{}", row.name);
        let hero = w.hero();
        assert_eq!(waiting_for(&w, trigger), row.events, "{}", row.name);
        assert!(
            waiting(&w).iter().all(|&(to, _)| to == trigger),
            "{}: nothing else queued",
            row.name
        );
        assert_eq!(regions(&w, hero), [trigger], "{}", row.name);
        assert_eq!(position_of(&w, hero), row.at, "{}", row.name);
        assert_eq!(orientation_vector(&w, hero), Vec3::new(1.0, 0.0, 0.0), "{}", row.name);
    }
}
