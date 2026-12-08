use super::*;

/// Fixture: stage entries for the creatures given, in that order.
fn stage_entries(creatures: &[u32]) -> Vec<PickerStageEntry> {
    creatures
        .iter()
        .map(|&creature| PickerStageEntry {
            creature,
            hero: false,
            key: 0,
            stature: 0,
            blend_tree: String::new(),
            vfx: 0,
        })
        .collect()
}

/// Fixture: a hit on a creature's coarse selection actor.
fn selection(owner: u32) -> StageHit {
    StageHit {
        owner: Some(owner),
        groups: crate::input::pick::SELECTION,
    }
}

/// Fixture: a hit on a creature's body (the Creatures group, 0x2).
fn body(owner: u32) -> StageHit {
    StageHit {
        owner: Some(owner),
        groups: 0x2,
    }
}

/// Fixture: a hit on a Creatures shape with no owner (id -1).
const OWNERLESS: StageHit = StageHit {
    owner: None,
    groups: 0x2,
};

/// 0x007676C7: a ray that meets nothing picks nothing.
#[test]
fn pick_entry_under_cursor_0x007675b0_no_hits_pick_nothing() {
    assert_eq!(pick_entry_under_cursor(&[], &stage_entries(&[7, 8])), None);
}

/// 0x00767700..0x00767726: the nearest hit that is not a selection actor's names the creature, over another's
/// selection actor in front of it.
#[test]
fn pick_entry_under_cursor_0x007675b0_a_body_beats_a_selection_volume_in_front() {
    let entries = stage_entries(&[7, 8]);
    assert_eq!(pick_entry_under_cursor(&[selection(7), body(8)], &entries), Some(1));
    // The walk ends at the first body: one behind it does not count.
    assert_eq!(pick_entry_under_cursor(&[body(8), body(7)], &entries), Some(1));
}

/// 0x00767713..0x00767718, 0x0076773A: with only selection hits, the nearest one's creature.
#[test]
fn pick_entry_under_cursor_0x007675b0_the_first_selection_hit_is_kept() {
    let entries = stage_entries(&[7, 8]);
    assert_eq!(
        pick_entry_under_cursor(&[selection(8), selection(7)], &entries),
        Some(1)
    );
    assert_eq!(
        pick_entry_under_cursor(&[selection(7), selection(8)], &entries),
        Some(0)
    );
}

/// 0x00767726, 0x00767734..0x00767747: an ownerless hit ends the walk, and the first selection hit before it is
/// taken.
#[test]
fn pick_entry_under_cursor_0x007675b0_an_ownerless_hit_falls_back_to_the_selection_before_it() {
    let entries = stage_entries(&[7, 8]);
    assert_eq!(
        pick_entry_under_cursor(&[selection(8), selection(7), OWNERLESS, body(7)], &entries),
        Some(1)
    );
}

/// 0x0076774B..0x0076774F: an ownerless hit with no selection hit before it picks nothing, whatever is behind it.
#[test]
fn pick_entry_under_cursor_0x007675b0_an_ownerless_hit_first_picks_nothing() {
    let entries = stage_entries(&[7, 8]);
    assert_eq!(
        pick_entry_under_cursor(&[OWNERLESS, selection(7), body(8)], &entries),
        None
    );
}

/// 0x00767760..0x007677DC: the first entry, in the entries' order, with the creature named.
#[test]
fn pick_entry_under_cursor_0x007675b0_the_first_matching_entry_is_picked() {
    let entries = stage_entries(&[5, 7, 7]);
    assert_eq!(pick_entry_under_cursor(&[body(7)], &entries), Some(1));
}

/// 0x00767789: a creature no entry has picks nothing.
#[test]
fn pick_entry_under_cursor_0x007675b0_a_creature_with_no_entry_picks_nothing() {
    assert_eq!(
        pick_entry_under_cursor(&[body(9), selection(7)], &stage_entries(&[7, 8])),
        None
    );
}

/// 0x00767766: with no entries, a creature met picks nothing.
#[test]
fn pick_entry_under_cursor_0x007675b0_no_entries_pick_nothing() {
    assert_eq!(pick_entry_under_cursor(&[body(7)], &[]), None);
}
