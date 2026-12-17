use paragon_math::random::Randoms;

use super::bags_tests::{drain_expecting, holding};
use super::*;

/// 0x005B82BC: a name the manager holds no project for answers false (0x005B8324), a project whose load failed
/// (0x005B96C8, never put in the map) included, and the projects held keep their count and their bags.
#[test]
fn unload_project_0x005b8630_a_project_not_held_answers_false_and_changes_nothing() {
    let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
    assert!(bags.load_project("ss_a", true));
    bags.add_sound_set_entries("ss_a", 1, &[5]);
    assert!(!bags.unload_project("ss_b"));
    assert!(!bags.load_project("ss_c", false));
    assert!(!bags.unload_project("ss_c"));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(5));
    assert!(bags.unload_project("ss_a"), "still held by its one load");
    assert!(!bags.unload_project("ss_a"));
}

/// 0x005B82E2 / 0x005B82EE: a project held by more than one load is held once less and answers true (0x005B82F7);
/// it stays, its bag and its last played line as they were.
#[test]
fn unload_project_0x005b8630_a_project_held_twice_is_held_once_less_and_keeps_its_bags() {
    let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
    assert!(bags.load_project("ss_a", true));
    assert!(bags.load_project("ss_a", true));
    bags.add_sound_set_entries("ss_a", 1, &[7]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(7));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
    bags.add_sound_set_entries("ss_a", 2, &[1, 2, 3]);
    assert!(bags.unload_project("ss_a"));
    // The last played line (7) is still left out of the refill, and the other entry's bag is whole.
    bags.add_sound_set_entries("ss_a", 1, &[7, 8]);
    drain_expecting(&mut bags, &mut r, "ss_a", 1, &[8]);
    drain_expecting(&mut bags, &mut r, "ss_a", 2, &[2, 1, 3]);
    assert!(bags.unload_project("ss_a"), "the one hold left");
}

/// 0x005B8316 (`CContentBank::~CContentBank` 0x005BE080): the project destroyed takes its entries' bags (+0x24,
/// 0x005BE0C5) and their last played lines (+0x38, 0x005BE0D6): loaded again, its entry has no bag, and its first
/// refill leaves out only lines of `NO_LAST_PLAYED`, the line played before the unload kept. Another project's are
/// whole.
#[test]
fn unload_project_0x005b8630_the_project_takes_its_bags_and_last_played_lines() {
    let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
    assert!(bags.load_project("ss_a", true));
    assert!(bags.load_project("ss_b", true));
    bags.add_sound_set_entries("ss_a", 1, &[7]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(7));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
    bags.add_sound_set_entries("ss_a", 1, &[7, 8]);
    bags.add_sound_set_entries("ss_a", 2, &[4, 5]);
    bags.add_sound_set_entries("ss_b", 1, &[3]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), Some(3));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), None);

    assert!(bags.unload_project("ss_a"));
    assert!(bags.load_project("ss_a", true));
    let before = r;
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 2), None);
    assert_eq!(r, before, "no bag: nothing drawn");
    bags.add_sound_set_entries("ss_a", 1, &[7, 8]);
    drain_expecting(&mut bags, &mut r, "ss_a", 1, &[7, 8]);
    // "ss_b" still remembers its last played line.
    bags.add_sound_set_entries("ss_b", 1, &[3, 9]);
    drain_expecting(&mut bags, &mut r, "ss_b", 1, &[9]);
}

/// LoadProject (0x005B9620) checks the existing project before its file. UnloadProject (0x005B82A0)
/// preserves the bag until the last release. A fresh load must check the file again.
#[test]
fn each_load_of_a_held_project_requires_an_unload_even_when_the_file_disappears() {
    for extra_loads in [&[][..], &[false], &[true, true], &[true, false]] {
        let mut bags = holding(&["ss_a", "ss_b"]);
        let mut r = Randoms::default();
        bags.add_sound_set_entries("ss_a", 1, &[1, 2]);
        for &exists in extra_loads {
            assert!(bags.load_project("ss_a", exists));
        }
        assert!(bags.unload_project("ss_b"));
        assert!(!bags.unload_project("ss_b"));
        for _ in extra_loads {
            assert!(bags.unload_project("ss_a"));
        }
        drain_expecting(&mut bags, &mut r, "ss_a", 1, &[2, 1]);
        bags.add_sound_set_entries("ss_a", 1, &[6]);
        assert!(bags.unload_project("ss_a"));
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
        assert!(!bags.unload_project("ss_a"));
        assert!(!bags.load_project("ss_a", false));
        assert!(!bags.unload_project("ss_a"));
        assert!(bags.load_project("ss_a", true));
        assert!(bags.unload_project("ss_a"));
        assert!(!bags.unload_project("ss_a"));
    }
}

/// 0x005B96C2 / 0x005B96E0 / 0x005B96FF: a project not held whose file loads is kept in the map and the call
/// answers true; it is held once (`SOLE_HOLDER`, 0x005BE066), so its entries get bags and one unload lets it go.
#[test]
fn load_project_0x005ba220_a_project_whose_file_loads_is_kept_with_one_holder() {
    let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[1, 2]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
    assert!(bags.load_project("ss_a", true));
    bags.add_sound_set_entries("ss_a", 1, &[1, 2]);
    drain_expecting(&mut bags, &mut r, "ss_a", 1, &[2, 1]);
    assert!(bags.unload_project("ss_a"), "its one holder");
    assert!(!bags.unload_project("ss_a"), "gone at that unload");
}

/// 0x005B96C6 / 0x005B96C8 / 0x005B96D4: a project not held whose file does not load is destroyed, never put in the
/// map, and the call answers false: its set gets no bag, an unload of it finds nothing, and the projects held are
/// as they were. A later load whose file loads keeps it.
#[test]
fn load_project_0x005ba220_a_project_whose_file_does_not_load_is_not_kept() {
    let (mut bags, mut r) = (holding(&["ss_a"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[4]);
    assert!(!bags.load_project("ss_b", false));
    assert!(!bags.load_project("ss_b", false));
    let before = r;
    bags.add_sound_set_entries("ss_b", 1, &[7, 8]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), None);
    assert_eq!(r, before, "no bag: nothing drawn");
    assert!(!bags.unload_project("ss_b"));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(4));
    assert!(bags.load_project("ss_b", true));
    assert!(
        bags.unload_project("ss_b"),
        "held once: the failed loads counted nothing"
    );
    assert!(!bags.unload_project("ss_b"));
}

/// 0x005B9689: the load of a held project only raises its count; no project is made (0x005B96AA not reached), so
/// its entries' bags and last played lines are as they were.
#[test]
fn load_project_0x005ba220_a_held_project_loaded_again_keeps_its_bags_and_last_played_lines() {
    let (mut bags, mut r) = (holding(&["ss_a"]), Randoms::default());
    bags.add_sound_set_entries("ss_a", 1, &[7]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(7));
    assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
    bags.add_sound_set_entries("ss_a", 2, &[1, 2, 3]);
    assert!(bags.load_project("ss_a", true));
    assert!(bags.load_project("ss_a", false));
    // The line played last (7) is still left out of the refill, and the other entry's bag is whole.
    bags.add_sound_set_entries("ss_a", 1, &[7, 8]);
    drain_expecting(&mut bags, &mut r, "ss_a", 1, &[8]);
    bags.add_sound_set_entries("ss_a", 2, &[9]);
    drain_expecting(&mut bags, &mut r, "ss_a", 2, &[2, 1, 3]);
}
