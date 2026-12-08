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

/// Draws the (set, entry)'s bag to its end, asserting it held `expected` in that order: each draw takes the line
/// at `rand() % size` (0x005B8910) out of what is left, so the order the lines come in pins the bag's.
pub(super) fn drain_expecting(bags: &mut SoundSetBags, r: &mut Randoms, set: &str, entry: i32, expected: &[i32]) {
    let mut left = expected.to_vec();
    let mut model = *r;
    while !left.is_empty() {
        let i = model.crt_rand() as usize % left.len();
        assert_eq!(bags.pick_random_sound_set_entry(r, set, entry), Some(left.remove(i)));
    }
    assert_eq!(*r, model);
    assert_eq!(
        bags.pick_random_sound_set_entry(r, set, entry),
        None,
        "the bag held no more"
    );
}

/// The manager holding each of `sets`' projects once (`LoadProject` 0x005BA220, its file loading).
pub(super) fn holding(sets: &[&str]) -> SoundSetBags {
    let mut bags = SoundSetBags::default();
    for set in sets {
        assert!(bags.load_project(set, true));
    }
    bags
}

/// 0x005B88D6: an entry with no bag gives no line, and returns before `rand` (0x005B8909) is drawn.
#[test]
fn pick_random_sound_set_entry_0x005b8890_no_bag_gives_nothing_and_draws_nothing() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    let before = r;
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    assert_eq!(r, before);
}

/// 0x005B88FB / 0x005B8907: an empty bag gives no line, draws nothing, and is erased (0x005B8948), so the next
/// `AddSoundSetEntries` fills a new one rather than leaving the entry as it is.
#[test]
fn pick_random_sound_set_entry_0x005b8890_an_empty_bag_is_dropped() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[7]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(7));
    let before = r;
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    assert_eq!(r, before);
    bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(8));
}

/// 0x005B8909 / 0x005B8910: the line is the bag's at `rand() % size`, one `rand` drawn.
#[test]
fn pick_random_sound_set_entry_0x005b8890_draws_rand_mod_size() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    let lines = [10, 20, 30, 40, 50];
    bags.add_sound_set_entries("ss_x", 1, &lines);
    let mut model = r;
    let i = model.crt_rand() as usize % lines.len();
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(lines[i]));
    assert_eq!(r, model);
}

/// `RemoveAt` 0x004A62E0 (a `vector::erase`): the line drawn leaves the bag and the rest keep their order, so each
/// later draw indexes what is left; the bag empties after as many draws as it had lines.
#[test]
fn pick_random_sound_set_entry_0x005b8890_takes_the_line_out_keeping_order() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    let mut left = vec![1, 2, 3, 4, 5, 6, 7];
    bags.add_sound_set_entries("ss_x", 1, &left);
    let mut model = r;
    while !left.is_empty() {
        let i = model.crt_rand() as usize % left.len();
        let expected = left.remove(i);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(expected));
    }
    assert_eq!(r, model);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
}

/// `RemoveAt` 0x004A62E0 removes nothing for an index at or past the length (0x004A6303); its caller's index is
/// `rand() % size` (0x005B8910), always inside the bag, so every draw takes exactly one line still in it, of any
/// bag size, and the bag gives as many lines as it was filled with, each once.
#[test]
fn pick_random_sound_set_entry_0x005b8890_each_draw_removes_one_line_in_range() {
    for size in 1..=9 {
        let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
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
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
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
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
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
    drain_expecting(&mut bags, &mut r, "ss_never", 1, &[7, 8]);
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
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[1, 2, 3]);
    let mut model = r;
    let mut left = vec![1, 2, 3];
    let first = left.remove(model.crt_rand() as usize % 3);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(first));
    bags.add_sound_set_entries("ss_x", 1, &[7, 8, 9]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &left);

    bags.add_sound_set_entries("ss_x", 2, &[]);
    bags.add_sound_set_entries("ss_x", 2, &[5]);
    assert_eq!(
        bags.pick_random_sound_set_entry(&mut r, "ss_x", 2),
        None,
        "the empty bag was kept"
    );
}

/// 0x005B8A44..0x005B8A83: a new bag holds the lines given, in their order, a line given twice held twice.
#[test]
fn add_sound_set_entries_0x005b8970_a_new_bag_keeps_the_lines_in_order() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[4, 4, 5, 6, 3]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[4, 4, 5, 6, 3]);
}

/// 0x005B8A2C / 0x005B8A63: every line equal to the entry's last played is left out of the refill, each of its
/// copies.
#[test]
fn add_sound_set_entries_0x005b8970_leaves_out_every_copy_of_the_last_played() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[1]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), Some(1));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    bags.add_sound_set_entries("ss_x", 1, &[1, 2, 1, 3, 1]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[2, 3]);
}

/// 0x005B89F9: an entry never played compares its lines against `NO_LAST_PLAYED`, so such a line is left out of the
/// first bag; once a line has played, a refill keeps it.
#[test]
fn add_sound_set_entries_0x005b8970_a_never_played_entry_leaves_out_no_last_played() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[NO_LAST_PLAYED, 5, NO_LAST_PLAYED, 6]);
    let mut model = r;
    let first = [5, 6][model.crt_rand() as usize % 2];
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[5, 6]);
    // The last played is the second line drawn, the one not drawn first; the refill leaves it out and keeps the
    // rest.
    bags.add_sound_set_entries("ss_x", 1, &[NO_LAST_PLAYED, 5, 6]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[NO_LAST_PLAYED, first]);
}

/// 0x005B89AF / 0x005B89C9: the bag made and the last played compared are the (set, entry)'s own: a line last
/// played on one is kept in another's bag, and a bag made for one leaves the others' as they are.
#[test]
fn add_sound_set_entries_0x005b8970_is_per_set_and_entry() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[1]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(1));
    bags.add_sound_set_entries("ss_b", 2, &[9]);
    bags.add_sound_set_entries("ss_a", 2, &[1, 2]);
    bags.add_sound_set_entries("ss_b", 1, &[1, 3]);
    drain_expecting(&mut bags, &mut r, "ss_a", 2, &[1, 2]);
    drain_expecting(&mut bags, &mut r, "ss_b", 1, &[1, 3]);
    drain_expecting(&mut bags, &mut r, "ss_b", 2, &[9]);
}

/// `WStringMap::Find` 0x005B8060 (0x005B809E): a key the map holds gives that key's own value, matched exactly, so
/// a set whose name is a prefix of another's, or differs only in case, finds nothing of the other's.
#[test]
fn w_string_map_find_0x005b8060_a_held_key_gives_its_own_value() {
    let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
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

/// `Core::MapTryFind<int,?>` 0x005B7A10 (0x005B7A57..0x005B7A61): an entry the map holds gives that entry's own
/// value: the bag (+0x24, called at 0x005B88D1 and 0x005B89C9) and the last played (+0x38, 0x005B8A19) of entry 2
/// are found under 2, not under the entry beside it.
#[test]
fn map_try_find_0x005b7a10_a_held_key_gives_its_own_entry() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[5]);
    bags.add_sound_set_entries("ss_x", 2, &[6]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 2), Some(6));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 2), None);
    // Entry 2's last played (6) is found under 2 and left out; entry 1's bag is found whole under 1.
    bags.add_sound_set_entries("ss_x", 2, &[6, 7]);
    drain_expecting(&mut bags, &mut r, "ss_x", 2, &[7]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[5]);
}

/// `Core::MapTryFind<int,?>` 0x005B7A10 (0x005B7A29..0x005B7A36, JZ at 0x005B7A59): an entry the map lacks gives
/// nothing: no bag gives no line and draws nothing (0x005B88D6), and no last played leaves out `NO_LAST_PLAYED`
/// (kept at 0x005B8A23).
#[test]
fn map_try_find_0x005b7a10_a_missing_key_gives_nothing() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    bags.add_sound_set_entries("ss_x", 1, &[4]);
    let before = r;
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 3), None);
    assert_eq!(r, before);
    bags.add_sound_set_entries("ss_x", 3, &[NO_LAST_PLAYED, 8]);
    drain_expecting(&mut bags, &mut r, "ss_x", 3, &[8]);
}

/// `Core::MapTryFind<int,?>` 0x005B7A10 looks up by `find` (0x0062AAF0), which puts nothing in: a draw on an entry
/// with no bag (0x005B88D1) leaves it with none, so `AddSoundSetEntries` (0x005B89C9) then makes a new bag rather
/// than keeping an empty one, and a missed last played (0x005B8A19) stays missing for the next refill.
#[test]
fn map_try_find_0x005b7a10_a_lookup_does_not_put_the_key_in() {
    let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
    bags.add_sound_set_entries("ss_x", 1, &[NO_LAST_PLAYED, 2, 3]);
    drain_expecting(&mut bags, &mut r, "ss_x", 1, &[2, 3]);
}
