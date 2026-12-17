use paragon_math::random::Randoms;

use super::*;

pub(super) fn tables(count: i32) -> EntryTables {
    EntryTables {
        count,
        lines: (0..count).map(|i| Some(100 + i)).collect(),
        override_probability: 1.0,
        ignores_probabilities: false,
        type_probability: Some(1.0),
        use_modifier: 0,
        modifier: None,
    }
}

/// Expected *draw order* for 0x005B8890 from the CRT launch seed 1. The first draws at 0x008E6A8E are
/// 41, 18467, 6334, 26500, 19169, 15724, 11478. Check consumption separately from the selected lines.
pub(super) fn drain_expecting(bags: &mut SoundSetBags, r: &mut Randoms, set: &str, entry: i32, expected: &[i32]) {
    let mut stream = *r;
    for &line in expected {
        assert_eq!(
            bags.pick_random_sound_set_entry(r, set, entry),
            Some(line),
            "{set} {entry}"
        );
        stream.crt_rand();
        assert_eq!(*r, stream, "one CRT draw per line");
    }
    assert_eq!(
        bags.pick_random_sound_set_entry(r, set, entry),
        None,
        "the bag held no more"
    );
    assert_eq!(*r, stream, "an empty bag consumes nothing");
}

/// The manager holding each of `sets`' projects once (`LoadProject` 0x005BA220, its file loading).
pub(super) fn holding(sets: &[&str]) -> SoundSetBags {
    let mut bags = SoundSetBags::default();
    for set in sets {
        assert!(bags.load_project(set, true));
    }
    bags
}

/// 0x005B88FB / 0x005B8907: an empty bag gives no line, draws nothing, and is erased (0x005B8948), so the next
/// `AddSoundSetEntries` fills a new one rather than leaving the entry as it is.
#[test]
fn pick_random_sound_set_entry_0x005b8890_an_empty_bag_is_dropped() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[7]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(7));
    let before = r;
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    assert_eq!(r, before);
    bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(8));
}

/// 0x005B8909..0x005B8910 indexes by rand() % size. RemoveAt (0x004A62E0) preserves the remaining order.
/// AddSoundSetEntries (0x005B8A44..0x005B8A83) retains duplicates, so both copies of 4 can play.
#[test]
fn draws_take_one_line_at_a_time_in_crt_order() {
    for (lines, expected) in [
        (&[10, 20, 30, 40, 50][..], &[20, 50, 30, 10, 40][..]),
        (&[1, 2, 3, 4, 5, 6, 7], &[7, 6, 5, 1, 4, 2, 3]),
        (&[4, 4, 5, 6, 3], &[4, 3, 5, 4, 6]),
    ] {
        let mut bags = holding(&["ss_x"]);
        bags.add_sound_set_entries("ss_x", 1, lines);
        drain_expecting(&mut bags, &mut Randoms::default(), "ss_x", 1, expected);
    }
}

/// `RemoveAt` 0x004A62E0 removes nothing for an index at or past the length (0x004A6303); its caller's index is
/// `rand() % size` (0x005B8910), always inside the bag, so every draw takes exactly one line still in it, of any
/// bag size, and the bag gives as many lines as it was filled with, each once.
#[test]
fn pick_random_sound_set_entry_0x005b8890_each_draw_removes_one_line_in_range() {
    for size in 1..=9 {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        let lines: Vec<i32> = (1..=size).collect();
        bags.add_sound_set_entries("ss_x", 1, &lines);
        let mut left = lines.clone();
        for _ in 0..size {
            let line = bags.pick_random_sound_set_entry(&mut r, "ss_x", 1).unwrap();
            let at = left.iter().position(|l| *l == line).expect("a line still in the bag");
            left.remove(at);
        }
        assert!(left.is_empty());
        let before = r;
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
        assert_eq!(r, before);
    }
}

/// 0x005B892E / 0x005B8934: the line drawn is kept as the entry's last played, which a refill
/// (`AddSoundSetEntries` 0x005B8970) leaves out.
#[test]
fn pick_random_sound_set_entry_0x005b8890_keeps_the_last_played() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[1, 2]);
    let first = bags.pick_random_sound_set_entry(&mut r, "ss_x", 1).unwrap();
    let second = bags.pick_random_sound_set_entry(&mut r, "ss_x", 1).unwrap();
    assert_ne!(first, second);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    bags.add_sound_set_entries("ss_x", 1, &[1, 2]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(first));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
}

/// 0x005B88CB: the bag and the last played are the (set, entry)'s own; a draw on one leaves the others whole.
#[test]
fn pick_random_sound_set_entry_0x005b8890_bags_are_per_set_and_entry() {
    let (mut bags, mut r) = (holding(&["ss_a", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[1]);
    bags.add_sound_set_entries("ss_a", 2, &[1, 2]);
    bags.add_sound_set_entries("ss_b", 1, &[1, 2]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(1));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
    for (set, entry) in [("ss_a", 2), ("ss_b", 1)] {
        let mut drawn = vec![
            bags.pick_random_sound_set_entry(&mut r, set, entry).unwrap(),
            bags.pick_random_sound_set_entry(&mut r, set, entry).unwrap(),
        ];
        drawn.sort();
        assert_eq!(drawn, [1, 2]);
    }
    // Line 1 was last played on ("ss_a", 1) : a refill there leaves it out.
    bags.add_sound_set_entries("ss_a", 1, &[1, 2]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(2));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
}

/// 0x005B89AF / 0x005B89B8: a set whose project the manager does not hold (never loaded, its load failed at
/// 0x005B96C8, or unloaded) gets no bag: the draw after it gives nothing and draws nothing, and a held project's
/// bag is left whole. Loaded, the same call makes the bag.
#[test]
fn add_sound_set_entries_0x005b8970_a_set_with_no_project_gets_no_bag() {
    let (mut bags, mut r) = (holding(&["ss_a", "ss_gone"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[3, 4]);
    assert!(!bags.load_project("ss_failed", false));
    assert!(bags.unload_project("ss_gone"));
    let before = r;
    for set in ["ss_never", "ss_failed", "ss_gone"] {
        bags.add_sound_set_entries(set, 1, &[7, 8]);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, set, 1), None);
    }
    assert_eq!(r, before, "no bag: nothing drawn");
    // The project loaded after: the entry had no bag made, so this call makes it.
    assert!(bags.load_project("ss_never", true));
    bags.add_sound_set_entries("ss_never", 1, &[7, 8]);
    drain_expecting(&mut bags, &mut r, "ss_never", 1, &[8, 7]);
    drain_expecting(&mut bags, &mut r, "ss_a", 1, &[3, 4]);
}

/// `ForScript_PlaySoundSet` 0x006B5740 (0x006B595A, 0x006B5968, 0x006B5987): an entry of several lines in a set
/// with no project gets no bag, so no line plays and neither the bag's `rand` nor the probability's roll is drawn;
/// an entry of one line (0x006B58C6) asks no bag and plays.
#[test]
fn add_sound_set_entries_0x005b8970_no_project_plays_no_line_of_several_and_draws_nothing() {
    let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
    let before = r;
    for _ in 0..3 {
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)), None);
    }
    assert_eq!(r, before);
    assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(1)), Some(100));
    assert!(bags.load_project("ss_x", true));
    assert!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)).is_some());
}

/// 0x005B89C9 / 0x005B89D3: an entry that has a bag keeps it as it is, its lines neither added to nor refilled, an
/// empty bag (one of no lines) included.
#[test]
fn add_sound_set_entries_0x005b8970_an_entry_with_a_bag_is_left_as_it_is() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[1, 2, 3]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(3));
    bags.add_sound_set_entries("ss_x", 1, &[7, 8, 9]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[2, 1]);

    bags.add_sound_set_entries("ss_x", 2, &[]);
    bags.add_sound_set_entries("ss_x", 2, &[5]);
    assert_eq!(
        bags.pick_random_sound_set_entry(&mut r, "ss_x", 2),
        None,
        "the empty bag was kept"
    );
}

/// 0x005B8A2C / 0x005B8A63: every line equal to the entry's last played is left out of the refill, each of its
/// copies.
#[test]
fn add_sound_set_entries_0x005b8970_leaves_out_every_copy_of_the_last_played() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[1]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(1));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    bags.add_sound_set_entries("ss_x", 1, &[1, 2, 1, 3, 1]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[3, 2]);
}

/// 0x005B89F9: an entry never played compares its lines against `NO_LAST_PLAYED`, so such a line is left out of the
/// first bag; once a line has played, a refill keeps it.
#[test]
fn add_sound_set_entries_0x005b8970_a_never_played_entry_leaves_out_no_last_played() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[-1, 5, -1, 6]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[6, 5]);
    // The last played 5 is now excluded in place of the initial sentinel.
    bags.add_sound_set_entries("ss_x", 1, &[-1, 5, 6]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[-1, 6]);
}

/// 0x005B89AF / 0x005B89C9: the bag made and the last played compared are the (set, entry)'s own: a line last
/// played on one is kept in another's bag, and a bag made for one leaves the others' as they are.
#[test]
fn add_sound_set_entries_0x005b8970_is_per_set_and_entry() {
    let (mut bags, mut r) = (holding(&["ss_a", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[1]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(1));
    bags.add_sound_set_entries("ss_b", 2, &[9]);
    bags.add_sound_set_entries("ss_a", 2, &[1, 2]);
    bags.add_sound_set_entries("ss_b", 1, &[1, 3]);
    drain_expecting(&mut bags, &mut r, "ss_a", 2, &[2, 1]);
    drain_expecting(&mut bags, &mut r, "ss_b", 1, &[1, 3]);
    drain_expecting(&mut bags, &mut r, "ss_b", 2, &[9]);
}

/// `WStringMap::Find` 0x005B8060 (0x005B809E): a key the map holds gives that key's own value, matched exactly, so
/// a set whose name is a prefix of another's, or differs only in case, finds nothing of the other's.
#[test]
fn w_string_map_find_0x005b8060_a_held_key_gives_its_own_value() {
    let (mut bags, mut r) = (holding(&["ss_a", "ss_ab"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[5]);
    bags.add_sound_set_entries("ss_ab", 1, &[6]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_A", 1), None);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_ab", 1), Some(6));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(5));
}

/// `WStringMap::GetFoundValue` 0x005B78D0 (0x005B78F4): a found key's value is that key's own, matched exactly, and
/// reading it changes no other key's: the count a load raises (0x005B9689) and an unload lowers (0x005B82EE) is
/// the named project's alone, so one held twice outlives one unload while its neighbours keep their own counts.
#[test]
fn get_found_value_0x005b78d0_a_found_key_gives_its_own_value() {
    let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
    assert!(bags.load_project("ss_a", true));
    assert!(bags.load_project("ss_ab", true));
    assert!(
        bags.load_project("ss_a", false),
        "a held project is found whatever `exists` says"
    );
    bags.add_sound_set_entries("ss_a", 1, &[4]);
    bags.add_sound_set_entries("ss_ab", 1, &[7]);
    assert!(bags.unload_project("ss_a"));
    assert!(bags.unload_project("ss_ab"));
    assert!(!bags.unload_project("ss_ab"), "ss_ab's own count of one let it go");
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_ab", 1), None);
    assert_eq!(
        bags.pick_random_sound_set_entry(&mut r, "ss_a", 1),
        Some(4),
        "ss_a's count of two kept it"
    );
    assert!(bags.unload_project("ss_a"));
    assert!(!bags.unload_project("ss_a"));
}

/// `WStringMap::Find` 0x005B8060 (0x005B8079): a key the map lacks gives nothing and adds nothing, so the
/// draw finds nothing, and the lookup does not put the key in: `AddSoundSetEntries` 0x005B8970 (0x005B89B8) still
/// finds no project after it and makes no bag. The bags already held are left whole.
#[test]
fn w_string_map_find_0x005b8060_a_missing_key_gives_nothing_and_changes_nothing() {
    let (mut bags, mut r) = (holding(&["ss_a"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[3]);
    let before = r;
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), None);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), None);
    bags.add_sound_set_entries("ss_b", 1, &[9]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), None);
    assert_eq!(r, before, "nothing drawn for a missing key");
    assert!(!bags.unload_project("ss_b"), "the lookups added no project");
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(3));
}

/// A missing entry consumes no draw and creates no bag (0x005B88D6, 0x005B7A10). A subsequent
/// AddSoundSetEntries (0x005B8970) omits -1, even if a neighbouring entry has a bag.
#[test]
fn missing_entry_leaves_room_for_the_first_refill() {
    for (entry, lines, expected) in [(1, &[-1, 2, 3][..], &[3, 2][..]), (3, &[-1, 8], &[8])] {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        bags.add_sound_set_entries("ss_x", 2, &[4]);
        let before = r;
        for _ in 0..2 {
            assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", entry), None);
        }
        assert_eq!(r, before);
        bags.add_sound_set_entries("ss_x", entry, lines);
        drain_expecting(&mut bags, &mut r, "ss_x", entry, expected);
        drain_expecting(&mut bags, &mut r, "ss_x", 2, &[4]);
    }
}
