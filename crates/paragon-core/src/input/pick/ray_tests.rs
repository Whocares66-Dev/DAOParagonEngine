use super::*;

/// Fixture ids: an object whose slot 0x194 answers true, one whose answers false, one passed over, a second taken
/// one, and a dead creature (taken by its verdict, slot 0x1D0 not 0).
const TAKEN: u32 = 7;
const REFUSED: u32 = 8;
const PASSED: u32 = 9;
const OTHER_TAKEN: u32 = 10;
const DEAD: u32 = 11;
/// The id the pick kept before, in the tests that watch it.
const BEFORE: u32 = 99;

fn ground(walkable: bool) -> Hit {
    Hit {
        distance: 0.0,
        met: Met::Ground { walkable, at: [0.0; 3] },
        selection: false,
    }
}

/// A hit on an object's shape outside the selection group.
fn body(id: u32) -> Hit {
    Hit {
        distance: 0.0,
        met: Met::Object(id),
        selection: false,
    }
}

/// A hit on a creature's selection actor.
fn selection(id: u32) -> Hit {
    Hit::of(0.0, SELECTION, Some(id), [0.0; 3])
}

fn floor(walkable: bool) -> Picked {
    let at = [0.0; 3];
    Picked::Ground { walkable, at }
}

/// The pick's answer over `hits` with flag B, every room seen and no id kept.
fn seen(hits: &[Hit]) -> Picked {
    walk(hits, true, false, None).0
}

/// The pick's answer and the id kept after, with flag B, every room seen and [`BEFORE`] kept.
fn kept(hits: &[Hit]) -> (Picked, Option<u32>) {
    walk(hits, true, false, Some(BEFORE))
}

/// The pick over `hits` with every room seen (or none, `hidden`) and the fixture ids' verdicts; the id kept after.
fn walk(hits: &[Hit], flag_b: bool, hidden: bool, before: Option<u32>) -> (Picked, Option<u32>) {
    let mut last = before;
    let picked = pick(
        hits,
        flag_b,
        &mut last,
        |_| hidden,
        |id| match id {
            REFUSED => Verdict::Stop,
            PASSED => Verdict::Skip,
            _ => Verdict::Take,
        },
        |id| id != DEAD,
    );
    (picked, last)
}

/// 0x0070EB82-0x0070EB9B, 0x0070ED88: ground in a seen room is taken and ends the walk, so what is behind walkable
/// ground is not reached, with flag B or without.
#[test]
fn pick_under_cursor_0x0070eaa0_walkable_ground_in_a_seen_room_ends_the_walk() {
    let floor_then_exit = [ground(true), body(TAKEN)];
    for flag_b in [true, false] {
        assert_eq!(walk(&floor_then_exit, flag_b, false, None).0, floor(true));
    }
}

/// 0x0070EB82-0x0070EB97: with flag B unwalkable ground is taken and the walk goes on, to the object behind it or,
/// with none, to that ground as the answer; without flag B any ground ends the walk.
#[test]
fn pick_under_cursor_0x0070eaa0_flag_b_walks_on_past_unwalkable_ground() {
    let wall_then_exit = [ground(false), body(TAKEN)];
    assert_eq!(seen(&wall_then_exit), Picked::Object(TAKEN));
    assert_eq!(seen(&[ground(false)]), floor(false));
    assert_eq!(walk(&wall_then_exit, false, false, None).0, floor(false));
    // The last ground taken is the answer.
    assert_eq!(seen(&[ground(false), ground(true)]), floor(true));
}

/// 0x0070EB5B-0x0070EB7D: ground in a room never seen ends the walk with no ground taken, unless flag B is set and
/// it is unwalkable, when it is taken and the walk goes on.
#[test]
fn pick_under_cursor_0x0070eaa0_ground_in_a_room_never_seen() {
    let floor_then_exit = [ground(true), body(TAKEN)];
    let wall_then_exit = [ground(false), body(TAKEN)];
    assert_eq!(walk(&floor_then_exit, true, true, None).0, Picked::Nothing);
    assert_eq!(walk(&wall_then_exit, false, true, None).0, Picked::Nothing);
    assert_eq!(walk(&[ground(false)], true, true, None).0, floor(false));
    assert_eq!(walk(&wall_then_exit, true, true, None).0, Picked::Object(TAKEN));
}

/// When the cursor's ray ends on a shape of neither kind, the pick shall keep that shape's owner as the object last
/// picked, none for a shape with no owner, and answer nothing. [PickUnderCursor 0x0070EAA0: 0x0070EDBE,
/// 0x0070EDC1; World::Raycast 0x006497A0 writes the record's id whatever its kind]
#[test]
fn a_hit_of_neither_kind_leaves_its_shapes_owner_as_the_object_last_picked() {
    /// A group the classifier gives no kind (0x200), on a shape with an owner and on one with none.
    const NO_KIND: u32 = 0x200;
    let owned = Hit::of(0.0, NO_KIND, Some(TAKEN), [0.0; 3]);
    assert_eq!(kept(&[owned, body(TAKEN)]), (Picked::Nothing, Some(TAKEN)));
    let unowned = Hit::of(0.0, NO_KIND, None, [0.0; 3]);
    assert_eq!(kept(&[unowned]), (Picked::Nothing, None));
}

/// 0x0070EBC6 to 0x0070EDBE: a hit of neither kind ends the walk with a record that is no object and no ground,
/// ground taken before it included.
#[test]
fn pick_under_cursor_0x0070eaa0_a_hit_of_neither_kind_ends_with_nothing() {
    let other = Hit::of(0.0, 0, None, [0.0; 3]);
    assert!(matches!(other.met, Met::Other { owner: None, .. }));
    assert_eq!(seen(&[other, ground(true)]), Picked::Nothing);
    assert_eq!(seen(&[ground(false), other, body(TAKEN)]), Picked::Nothing);
}

/// 0x0070ED0C: an object passed over is walked past, to the object or the ground behind it.
#[test]
fn pick_under_cursor_0x0070eaa0_an_object_passed_over_is_walked_past() {
    assert_eq!(seen(&[body(PASSED), ground(true)]), floor(true));
    assert_eq!(seen(&[body(PASSED), body(TAKEN)]), Picked::Object(TAKEN));
    assert_eq!(seen(&[selection(PASSED), ground(true)]), floor(true));
}

/// 0x0070ED8E-0x0070EDC1: an object met outside the selection group whose slot 0x194 answers is picked at once,
/// and the kept id becomes its id.
#[test]
fn pick_under_cursor_0x0070eaa0_a_direct_hit_is_taken_and_kept() {
    let hits = [body(TAKEN), ground(true), body(OTHER_TAKEN)];
    assert_eq!(kept(&hits), (Picked::Object(TAKEN), Some(TAKEN)));
}

/// 0x0070ED9A-0x0070EDA5: a direct hit whose slot 0x194 answers false ends the pick with nothing, the ground and
/// the fallback met before it included, and the kept id becomes none.
#[test]
fn pick_under_cursor_0x0070eaa0_a_direct_hit_refused_ends_with_nothing() {
    assert_eq!(kept(&[body(REFUSED), ground(true)]), (Picked::Nothing, None));
    let behind = [selection(TAKEN), ground(false), body(REFUSED)];
    assert_eq!(kept(&behind), (Picked::Nothing, None));
}

/// 0x0070ECC7-0x0070ECFE, 0x0070ED2A-0x0070ED4B: a selection hit on a living creature takes nothing on the spot;
/// after the walk the creature beats the ground taken, and the kept id becomes its id.
#[test]
fn pick_under_cursor_0x0070eaa0_a_selection_hit_is_a_fallback_that_beats_the_ground() {
    let taken = (Picked::Object(TAKEN), Some(TAKEN));
    assert_eq!(kept(&[selection(TAKEN), ground(true)]), taken);
    // The ground first ends the walk: the selection hit behind it is not reached.
    assert_eq!(seen(&[ground(true), selection(TAKEN)]), floor(true));
    // With nothing behind it the fallback is still the answer.
    assert_eq!(seen(&[selection(TAKEN)]), Picked::Object(TAKEN));
}

/// 0x0070ED8E returns without reading the fallback: a direct hit later in the walk wins over a selection hit met
/// before it.
#[test]
fn pick_under_cursor_0x0070eaa0_a_direct_hit_behind_a_selection_hit_wins() {
    let hits = [selection(TAKEN), body(OTHER_TAKEN), ground(true)];
    assert_eq!(kept(&hits), (Picked::Object(OTHER_TAKEN), Some(OTHER_TAKEN)));
}

/// 0x0070ECE4-0x0070ECFE: of several living creatures' selection hits the first met is the fallback, unless a
/// later one is the creature the last pick kept, which replaces it.
#[test]
fn pick_under_cursor_0x0070eaa0_the_last_picks_creature_replaces_the_fallback() {
    let two = [selection(TAKEN), selection(OTHER_TAKEN), ground(true)];
    let with_last = |last: Option<u32>| walk(&two, true, false, last);
    assert_eq!(with_last(None).0, Picked::Object(TAKEN));
    assert_eq!(with_last(Some(BEFORE)).0, Picked::Object(TAKEN));
    let other = (Picked::Object(OTHER_TAKEN), Some(OTHER_TAKEN));
    assert_eq!(with_last(Some(OTHER_TAKEN)), other);
    assert_eq!(with_last(Some(TAKEN)).0, Picked::Object(TAKEN));
}

/// 0x0070ECE0: a selection hit on a dead creature (slot 0x1D0 not 0) is no fallback, even the last pick's.
#[test]
fn pick_under_cursor_0x0070eaa0_a_dead_creatures_selection_hit_is_no_fallback() {
    let dead_then_floor = [selection(DEAD), ground(true)];
    assert_eq!(walk(&dead_then_floor, true, false, Some(DEAD)).0, floor(true));
    assert_eq!(seen(&[selection(DEAD), selection(TAKEN)]), Picked::Object(TAKEN));
    // The same creature's body is a direct hit, dead or not.
    assert_eq!(seen(&[body(DEAD), ground(true)]), Picked::Object(DEAD));
}

/// 0x0070ED6E-0x0070ED77: a fallback whose slot 0x194 answers false gives nothing, even with ground taken, and
/// the kept id becomes none.
#[test]
fn pick_under_cursor_0x0070eaa0_a_fallback_refused_gives_nothing() {
    assert_eq!(kept(&[selection(REFUSED), ground(true)]), (Picked::Nothing, None));
}

/// 0x0070EDD1-0x0070EDEE write nothing to +0x6E8: with the ground the answer the kept id is as it was. 0x0070EDF2:
/// with nothing met or taken it becomes none.
#[test]
fn pick_under_cursor_0x0070eaa0_the_ground_leaves_the_kept_id_and_nothing_clears_it() {
    assert_eq!(kept(&[ground(true)]), (floor(true), Some(BEFORE)));
    assert_eq!(kept(&[]), (Picked::Nothing, None));
    assert_eq!(kept(&[body(PASSED)]), (Picked::Nothing, None));
    // Ground in a room never seen, not taken.
    let hidden = walk(&[ground(true)], true, true, Some(BEFORE));
    assert_eq!(hidden, (Picked::Nothing, None));
}

/// A record's selection flag is its groups' 0x20000 bit (0x0070ECC7), beside the classifier's kind.
#[test]
fn pick_under_cursor_0x0070eaa0_a_record_is_a_selection_hit_by_its_groups() {
    assert_eq!(selection(TAKEN).met, Met::Object(TAKEN));
    assert!(selection(TAKEN).selection);
    assert!(Hit::of(0.0, 0x2 | SELECTION, Some(TAKEN), [0.0; 3]).selection);
    for groups in [0x1, 0x2, 0x4, 0x20] {
        let hit = Hit::of(0.0, groups, Some(TAKEN), [0.0; 3]);
        assert!(!hit.selection, "groups {groups:#x}");
    }
}

/// World::ClassifyHit (0x00648B70): Items 0x1, Creatures 0x2, Placeables 0x4 or the selection group with an owner
/// is the object, kind 2, with the owner's id.
#[test]
fn classify_hit_0x00648b70_an_object_group_with_an_owner_is_that_object() {
    let at = [0.0; 3];
    for groups in [0x1, 0x2, 0x4, SELECTION] {
        assert_eq!(classify(groups, Some(7), at), Met::Object(7), "groups {groups:#x}");
    }
    // An object's group with static geometry too: the object test comes first.
    assert_eq!(classify(0x4 | 0x20, Some(7), at), Met::Object(7));
}

/// An object's group with no owner (+0x28 is -1) gets no kind, even with the ground's groups beside it: that branch
/// writes nothing (0x00648BAF).
#[test]
fn classify_hit_0x00648b70_an_object_group_with_no_owner_is_neither_not_the_ground() {
    let at = [0.0; 3];
    for groups in [0x1, 0x2, 0x4, SELECTION, 0x4 | 0x20, 0x1 | 0x8] {
        assert!(
            matches!(classify(groups, None, at), Met::Other { owner: None, .. }),
            "groups {groups:#x}"
        );
    }
}

/// With no object's group, static geometry 0x20 or a trigger's 0x8 is the ground, kind 1, at the point met; that
/// branch writes the kind alone (0x00648BA1), so the hit's +0x28 makes no difference to it.
#[test]
fn classify_hit_0x00648b70_static_geometry_or_a_trigger_is_the_ground() {
    let at = [1.0, 2.0, 3.0];
    for groups in [0x20, 0x8, 0x28] {
        assert_eq!(
            classify(groups, None, at),
            Met::Ground { walkable: true, at },
            "groups {groups:#x}"
        );
        assert_eq!(
            classify(groups, Some(7), at),
            Met::Ground { walkable: true, at },
            "groups {groups:#x}"
        );
    }
}

/// With neither an object's group nor the ground's, the hit gets no kind (0x00648B9B).
#[test]
fn classify_hit_0x00648b70_any_other_group_is_neither() {
    let at = [0.0; 3];
    for groups in [0, 0x10, 0x200, 0x1000, 0x8000_0000] {
        assert!(
            matches!(classify(groups, None, at), Met::Other { owner: None, .. }),
            "groups {groups:#x}"
        );
        assert!(
            matches!(classify(groups, Some(7), at), Met::Other { owner: Some(7), .. }),
            "groups {groups:#x}"
        );
    }
}

/// Bits outside the six the classifier tests do not change the kind: Nonwalkable, 0x1000 and the high bits.
#[test]
fn classify_hit_0x00648b70_other_bits_do_not_change_the_kind() {
    let at = [0.0; 3];
    let extra = NONWALKABLE | 0x1000 | 0x8200_0000;
    assert_eq!(classify(0x4 | extra, Some(7), at), Met::Object(7));
    assert!(matches!(
        classify(0x4 | extra, None, at),
        Met::Other { owner: None, .. }
    ));
    assert!(matches!(classify(0x20 | extra, None, at), Met::Ground { .. }));
    assert!(matches!(
        classify(extra, Some(7), at),
        Met::Other { owner: Some(7), .. }
    ));
    // Walkability is Raycast's (0x0064992B), not the kind's: the ground stays the ground either way.
    assert_eq!(classify(0x20, None, at), Met::Ground { walkable: true, at });
    assert_eq!(
        classify(0x20 | NONWALKABLE, None, at),
        Met::Ground { walkable: false, at }
    );
}

/// Fixture: a creature's body shape's groups (Creatures, 0x2).
const BODY: u32 = 0x2;
/// Fixture: a level shape's groups (static geometry, 0x20).
const LEVEL: u32 = 0x20;
/// The buffer both callers hand `World::Raycast` (PUSH 0x20 at 0x0070B673).
const BUFFER: usize = 0x20;

/// `World::Raycast` over `(name, owner, groups)` hits: the names kept, in order.
fn kept_names(met: &[(u32, Option<u32>, u32)], most: usize, selection_volumes: bool) -> Vec<u32> {
    raycast(met.iter().copied(), most, selection_volumes, |&(_, owner, groups)| {
        (owner, groups)
    })
    .into_iter()
    .map(|(name, _, _)| name)
    .collect()
}

/// 0x006498B3-0x006498C1: without the selection-volume flag a later hit of an owner already written is passed over,
/// even when either is in the selection group; the first met is the one kept.
#[test]
fn raycast_0x006497a0_keeps_the_first_hit_of_each_owner() {
    let met = [(1, Some(7), BODY), (2, Some(8), BODY), (3, Some(7), BODY)];
    assert_eq!(kept_names(&met, BUFFER, false), [1, 2]);
    let with_selection = [(1, Some(7), SELECTION), (2, Some(7), BODY), (3, Some(7), SELECTION)];
    assert_eq!(kept_names(&with_selection, BUFFER, false), [1]);
}

/// 0x006498C7-0x006498D4: with the flag set, two hits of one owner are both kept when either's groups hold
/// 0x20000, the new hit's or the kept one's; two of neither are still one.
#[test]
fn raycast_0x006497a0_a_selection_hit_is_no_repeat_with_the_flag() {
    let selection_first = [(1, Some(7), SELECTION), (2, Some(7), BODY)];
    assert_eq!(kept_names(&selection_first, BUFFER, true), [1, 2]);
    let body_first = [(1, Some(7), BODY), (2, Some(7), SELECTION | BODY)];
    assert_eq!(kept_names(&body_first, BUFFER, true), [1, 2]);
    let two_bodies = [(1, Some(7), BODY), (2, Some(7), BODY), (3, Some(7), SELECTION)];
    assert_eq!(kept_names(&two_bodies, BUFFER, true), [1, 3]);
}

/// 0x006498B3: a hit with no owner (+0x28 is -1) is never a repeat: every level shape is written, with the flag or
/// without.
#[test]
fn raycast_0x006497a0_hits_with_no_owner_are_all_kept() {
    let met = [(1, None, LEVEL), (2, None, LEVEL), (3, None, LEVEL | NONWALKABLE)];
    for flag in [false, true] {
        assert_eq!(kept_names(&met, BUFFER, flag), [1, 2, 3]);
    }
}

/// 0x006498A9-0x006498DE: only records written are compared, so a hit passed over makes no later one a repeat.
#[test]
fn raycast_0x006497a0_compares_with_the_records_written_only() {
    // Hit 2 is passed over as a repeat of 1; with the flag hit 3 (selection) and 4 (body) are each compared with 1
    // and 3 alone: 3 is kept, 4 a repeat of 1.
    let met = [
        (1, Some(7), BODY),
        (2, Some(7), BODY),
        (3, Some(7), SELECTION),
        (4, Some(7), BODY),
    ];
    assert_eq!(kept_names(&met, BUFFER, true), [1, 3]);
}

/// 0x00649942-0x0064994B, 0x0064996C: at most `most` records are written, the walk ending when the buffer is full;
/// the hits passed over take no place.
#[test]
fn raycast_0x006497a0_writes_at_most_its_buffer() {
    let many: Vec<(u32, Option<u32>, u32)> = (0..40).map(|i| (i, Some(i), BODY)).collect();
    let kept = kept_names(&many, BUFFER, true);
    assert_eq!(kept.len(), BUFFER);
    assert_eq!(kept, (0..32).collect::<Vec<_>>());
    let repeats = [
        (1, Some(7), BODY),
        (2, Some(7), BODY),
        (3, Some(8), BODY),
        (4, Some(9), BODY),
    ];
    assert_eq!(kept_names(&repeats, 2, false), [1, 3]);
    assert_eq!(kept_names(&repeats, 0, false), [1]);
}

/// 0x00649945: records are written in the order the scene reports the hits, whatever their owners.
#[test]
fn raycast_0x006497a0_keeps_the_scenes_order() {
    let met = [
        (1, Some(9), BODY),
        (2, None, LEVEL),
        (3, Some(4), SELECTION),
        (4, Some(1), BODY),
    ];
    assert_eq!(kept_names(&met, BUFFER, true), [1, 2, 3, 4]);
}

/// The pick over Raycast's records (0x0070EAA0 over 0x00648B70): with the flag a creature's selection hit and its
/// body behind it are both written, so a dead creature (no fallback by its selection actor) is still taken by its
/// body; without the flag the body is dropped and the pick falls to the ground behind.
#[test]
fn raycast_0x006497a0_the_pick_meets_both_a_creatures_selection_actor_and_its_body() {
    let met = [
        (1.0, Some(DEAD), SELECTION),
        (2.0, Some(DEAD), BODY),
        (3.0, None, LEVEL),
    ];
    let picked = |flag: bool| {
        let kept = raycast(met, BUFFER, flag, |&(_, owner, groups)| (owner, groups));
        let hits: Vec<Hit> = kept
            .iter()
            .map(|&(d, owner, groups)| Hit::of(d, groups, owner, [0.0; 3]))
            .collect();
        seen(&hits)
    };
    assert_eq!(picked(true), Picked::Object(DEAD));
    assert_eq!(picked(false), floor(true));
}

/// 0x00649914-0x0064993C: a record written carries its hit's kind (ClassifyHit 0x00648B70), distance (+0x24), owner
/// (+0x28), groups (+0x20) and the walkable byte, the groups' bit 24 inverted (0x0064992B-0x00649933): a
/// Nonwalkable level shape's record is ground not walkable, a selection actor's is a selection hit on its owner.
#[test]
fn raycast_0x006497a0_a_record_carries_its_hits_kind_owner_and_walkable_byte() {
    let at = [1.0, 2.0, 3.0];
    let met = [
        (1.5, Some(7), SELECTION),
        (2.5, None, LEVEL | NONWALKABLE),
        (3.5, None, LEVEL),
        (4.5, Some(7), BODY),
    ];
    let records: Vec<Hit> = raycast(met, BUFFER, true, |&(_, owner, groups)| (owner, groups))
        .into_iter()
        .map(|(distance, owner, groups)| Hit::of(distance, groups, owner, at))
        .collect();
    let ground = |walkable| Met::Ground { walkable, at };
    let record = |distance, met, selection| Hit {
        distance,
        met,
        selection,
    };
    assert_eq!(
        records,
        [
            record(1.5, Met::Object(7), true),
            record(2.5, ground(false), false),
            record(3.5, ground(true), false),
            record(4.5, Met::Object(7), false),
        ]
    );
}

/// CastCursorRay 0x0070B590 reuses its slots. World::Raycast 0x006497A0 writes the new point and walkability,
/// but ClassifyHit 0x00648B70 leaves the old type intact for an ownerless object-group hit.
#[test]
fn proof_camera_unclassified_hit_keeps_the_previous_rays_ground_kind() {
    let mut kinds = RecordKinds::default();
    let mut slot = [Hit::of(2.0, LEVEL, None, [0.0; 3])];
    kinds.reuse(&mut slot);
    assert_eq!(seen(&slot), floor(true));
    let at = [1.0, 2.0, 3.0];
    let mut slot = [Hit::of(1.0, BODY | NONWALKABLE, None, at)];
    kinds.reuse(&mut slot);
    assert_eq!(seen(&slot), Picked::Ground { walkable: false, at });
}
