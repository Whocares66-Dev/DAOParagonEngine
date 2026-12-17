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
        groups: 0x20000, // PickEntryUnderCursor 0x00767700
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

/// PickEntryUnderCursor 0x007675B0 stops at the first body, falling back to the nearest
/// selection hit if that body has no owner or none was hit. It returns the first matching entry.
#[test]
fn pick_entry_under_cursor_resolves_hits_in_camera_order() {
    let entries = [7, 8];
    let cases: &[(&[StageHit], &[u32], Option<usize>)] = &[
        (&[], &entries, None),
        (&[selection(7), body(8)], &entries, Some(1)),
        (&[body(8), body(7)], &entries, Some(1)),
        (&[selection(8), selection(7)], &entries, Some(1)),
        (&[selection(7), selection(8)], &entries, Some(0)),
        (&[selection(8), selection(7), OWNERLESS, body(7)], &entries, Some(1)),
        (&[OWNERLESS, selection(7), body(8)], &entries, None),
        (&[body(7)], &[5, 7, 7], Some(1)),
        (&[body(9), selection(7)], &entries, None),
        (&[body(7)], &[], None),
    ];
    for &(hits, creatures, expected) in cases {
        assert_eq!(
            pick_entry_under_cursor(hits, &stage_entries(creatures)),
            expected,
            "{hits:?} against {creatures:?}"
        );
    }
}
