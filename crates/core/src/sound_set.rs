//! A creature's sound-set line: which line of an entry a `PlaySoundSet` plays, and whether it plays at all, as the
//! exe's backend decides it (`ScriptBackend::ForScript_PlaySoundSet` 0x006B5740 with the sound manager's shuffle
//! bags, `SoundManager::PickRandomSoundSetEntry` 0x005B8890 and `AddSoundSetEntries` 0x005B8970; DAOLib
//! `dev/script_commands/sounds.md`). The tables' values come from the host; the draws come from [`Randoms`].
//!
//! The manager keeps, per sound set and entry, a bag of the lines not yet played and the line played last. A line is
//! drawn from the bag by the C runtime's `rand` (`rand() % size`) and leaves it; an empty bag is dropped, and the next
//! play fills a new one with every line but the last played, so no line plays twice in a row across a refill.
//!
//! The bags live in the entry of the sound project the set names: `AddSoundSetEntries` finds it (`WStringMap::Find` 0x005B8060,
//! called at 0x005B89AF) and does nothing where the manager holds no such project; `LoadSoundSet` 0x005B80B0 is only a
//! project group's property getter (its slot 5, `CContentBank_FMOD::GetGroupProperty` 0x005C2290), not a registration.
//! Projects come in by `LoadProject` 0x005BA220 (`SyncProjects` 0x005BB040, a conversation's start) and go by `UnloadProject`
//! 0x005B8630 (`SyncProjects`, a creature's destruction, a conversation's end), taking their bags with them.
//! INFERRED: 0x005B89AF, which projects the manager holds is not told us by the host, so a set's bags here are never let go, and every
//! set counts as loaded.

use std::collections::HashMap;

use crate::random::Randoms;

/// The last played line `AddSoundSetEntries` leaves out of an entry never played (`OR EBX, 0xffffffff` at 0x005B89F9,
/// kept where the entry's last played is not found at 0x005B8A23): a line of `0xFFFFFFFF` is left out of its first bag.
pub const NO_LAST_PLAYED: i32 = -1;

/// The sound manager's shuffle bags: for each (set, entry), the lines left to play and the line played last.
#[derive(Clone, Debug, Default)]
pub struct SoundSetBags {
    bags: HashMap<(String, i32), Vec<i32>>,
    last: HashMap<(String, i32), i32>,
}

impl SoundSetBags {
    /// `PickRandomSoundSetEntry` (0x005B8890): a line of the bag by `rand() % size`, taken out of it (the rest keep their
    /// order) and kept as the last played. No bag, or an empty one (dropped here, as the exe erases it): `None`.
    pub fn pick_random_sound_set_entry(&mut self, randoms: &mut Randoms, set: &str, entry: i32) -> Option<i32> {
        let key = (set.to_owned(), entry);
        let bag = self.bags.get_mut(&key)?;
        if bag.is_empty() {
            self.bags.remove(&key);
            return None;
        }
        let i = randoms.crt_rand() as usize % bag.len();
        let line = bag.remove(i);
        self.last.insert(key, line);
        Some(line)
    }

    /// `AddSoundSetEntries` (0x005B8970): where the entry has no bag, a new one of `lines` in their order but the last
    /// played, every line equal to it left out. An entry never played leaves out lines of [`NO_LAST_PLAYED`]. An entry
    /// that has a bag is left as it is. (The exe's answer, whether a bag was made, is unused by its caller at 0x006B595A.)
    pub fn add_sound_set_entries(&mut self, set: &str, entry: i32, lines: &[i32]) {
        let key = (set.to_owned(), entry);
        if self.bags.contains_key(&key) {
            return;
        }
        let last = self.last.get(&key).copied().unwrap_or(NO_LAST_PLAYED);
        self.bags
            .insert(key, lines.iter().copied().filter(|l| *l != last).collect());
    }
}

/// What the tables say of the entry being played, read by the host.
#[derive(Clone, Debug)]
pub struct EntryTables {
    /// `sst_<set>` `Count` of the entry.
    pub count: i32,
    /// `sse_<set>` `StrID` of rows entry * 100 + i for i in 0..count, `None` where a row has none.
    pub lines: Vec<Option<i32>>,
    /// The call's probability override (0: the tables').
    pub override_probability: f32,
    /// The creature's flag (+0x969): the set's project says to ignore the probabilities, so every line plays.
    pub ignores_probabilities: bool,
    /// `ss_types` `Probability` of the entry, if the table has it.
    pub type_probability: Option<f32>,
    /// `ss_types` `BUseProbablityModifier`: 1 where the table lacks it.
    pub use_modifier: i32,
    /// `ss_probabilitymodif` `ProbabilityModifier` at the row `count`, if the table has one.
    pub modifier: Option<f32>,
}

/// The line `ForScript_PlaySoundSet` plays (a string reference of `sse_<set>`), or none. An entry of one line plays that
/// line; of more, the shuffle bag gives it (a refill when it is empty and every line has a row). Then the probability:
/// the override where it isn't 0; else 1 when the creature ignores probabilities, else the entry's `Probability` times
/// the count's modifier where the entry uses it; nothing at 0 or below; and the line plays when
/// `(RandomBelow(100) + 1) / 100` is not above it.
pub fn choose_line(
    bags: &mut SoundSetBags,
    randoms: &mut Randoms,
    set: &str,
    entry: i32,
    tables: &EntryTables,
) -> Option<i32> {
    if tables.count <= 0 {
        return None;
    }
    let first = (*tables.lines.first()?)?;
    let mut line = first;
    if tables.count >= 2 {
        line = bags.pick_random_sound_set_entry(randoms, set, entry).unwrap_or(-1);
        if line < 1 {
            let present: Vec<i32> = tables
                .lines
                .iter()
                .take(tables.count as usize)
                .flatten()
                .copied()
                .collect();
            if present.len() == tables.count as usize {
                bags.add_sound_set_entries(set, entry, &present);
                line = bags.pick_random_sound_set_entry(randoms, set, entry).unwrap_or(-1);
            }
        }
    }
    if line < 1 {
        return None;
    }
    let mut p = tables.override_probability;
    // A probability of 0 and the creature's flag (+0x969, tested at 0x006B59B7) make it 1 and skip the test below; any other
    // probability, a NaN included (0x006B59A6 treats an unordered compare as nonzero), goes through the test at 0x006B5A74
    // (`FCOMP` / `TEST AH,5` / `JP`), which returns for a value at or below 0, or a NaN, before the roll is drawn.
    if p == 0.0 && tables.ignores_probabilities {
        p = 1.0;
    } else {
        if p == 0.0 {
            p = tables.type_probability.unwrap_or(0.0);
            if tables.use_modifier > 0 {
                p *= tables.modifier.unwrap_or(1.0);
            }
        }
        if p.is_nan() || p <= 0.0 {
            return None;
        }
    }
    let roll = (randoms.random_below(100) + 1) as f32 / 100.0;
    (roll <= p).then_some(line)
}

/// `SetSoundSet`'s test (0x006BD1EB) of what `LoadSoundSet` gave: the creature's flag (+0x969) is raised only for a property
/// found and equal to 1; none found (no project, no such group property: 0x005B80F3 not taken) or any other value is not.
pub fn disables_2da_probabilities(property: Option<i32>) -> bool {
    property == Some(1)
}

/// What `CCCreature::PlaySoundSetVoice` (0x0069FE50) plays a sound-set line as: the creature's voice, its model's
/// `PlayVoice` (0x0069FF54) of the line's event, with no distance tested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundSetVoice {
    /// The line's voice event, `BuildVoiceOverName`'s (CALL at 0x0069FED3).
    pub event: String,
    /// Whether the creature's voice is stopped, its face's fade cut, before the line plays (`StopVoice(false, true)` at
    /// 0x0069FF12): a forced line's (0x0069FEFA) where the model has a voice (`HasVoice`, 0x0069FF03: with none there is
    /// nothing to stop), whether or not the line's event then sounds. An unforced line's voice replaces the creature's
    /// only where it plays (`PlayVoice`'s keepPrevious, the 1 pushed at 0x0069FF40), and leaves the face's fade.
    pub stop_previous: bool,
    /// The reverb preset the voice's event is given (`PlayVoice`'s last argument, pushed at 0x0069FF3F): the name the
    /// creature's body emitter holds (+0x870, whose first member it is: `SoundEmitter::SetReverbPresetName` 0x005B76B0
    /// stores it at 0x005B7704), empty where the emitter was never given one.
    pub reverb: String,
}

/// `CCCreature::PlaySoundSetVoice` (0x0069FE50): line `strref` of the creature's sound set `set`, `force` the backend's
/// (entry 18's included), `emitter_reverb` the reverb preset name of the creature's body emitter (+0x870).
///
/// Left: the creature with no set (+0x980 tested at 0x0069FE82), which the only caller has already turned away
/// (`ForScript_PlaySoundSet` tests the same length at 0x006B57BC); the creature with no model (0x0069FEF8), which the
/// host skips before it asks; and the face not clocked by the voice (0x0069FF1C: `EclipseGame` +0x254, the frame rate
/// the `capturemovie` option alone sets, is 0 in play, so `PlayVoice`'s faceSync is always true).
pub fn play_sound_set_voice(
    set: &str,
    strref: u32,
    force: bool,
    leader_female: bool,
    event_exists: impl Fn(&str) -> bool,
    emitter_reverb: &str,
) -> SoundSetVoice {
    SoundSetVoice {
        event: crate::conversation::playing::build_voice_over_name(set, strref, leader_female, event_exists),
        stop_previous: force,
        reverb: emitter_reverb.to_owned(),
    }
}

#[cfg(test)]
mod load_tests {
    use super::*;

    /// `SoundManager::LoadSoundSet` 0x005B80B0 (the lookup at 0x005B80F3, the property's getter called at 0x005B8109) and
    /// `SetSoundSet` 0x006BD1EB: only a found property of 1 raises the creature's flag.
    #[test]
    fn load_sound_set_0x005b80b0_raises_the_flag_only_for_a_found_property_of_one() {
        assert!(disables_2da_probabilities(Some(1)));
        assert!(!disables_2da_probabilities(Some(0)));
        assert!(!disables_2da_probabilities(Some(2)));
        assert!(
            !disables_2da_probabilities(None),
            "no project or property: the value is never written"
        );
    }

    /// 0x005B80CD / 0x005B80F3: a set whose project is not held (or held as null) answers false (0x005B8111) before the
    /// getter is called, so nothing is read and the flag stays down, however often it is asked.
    #[test]
    fn load_sound_set_0x005b80b0_no_project_answers_false() {
        let no_project: Option<i32> = None;
        for _ in 0..3 {
            assert!(!disables_2da_probabilities(no_project));
        }
    }

    /// 0x005B8109: a held project's answer is its `GetGroupProperty`'s, forwarded unchanged. The value as found, a
    /// float property's bits included (1.0's are not 1), decides; a group or property that is not there is `None`.
    #[test]
    fn load_sound_set_0x005b80b0_forwards_the_getters_answer() {
        for value in [-1, 0, 1, 2, 0x100, i32::MIN, i32::MAX] {
            assert_eq!(disables_2da_probabilities(Some(value)), value == 1);
        }
        assert!(!disables_2da_probabilities(Some(1.0f32.to_bits() as i32)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(count: i32) -> EntryTables {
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

    /// 0x005B88D6: an entry with no bag gives no line, and returns before `rand` (0x005B8909) is drawn.
    #[test]
    fn pick_random_sound_set_entry_0x005b8890_no_bag_gives_nothing_and_draws_nothing() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        let before = r;
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_x", 1), None);
        assert_eq!(r, before);
    }

    /// 0x005B88FB / 0x005B8907: an empty bag gives no line, draws nothing, and is erased (0x005B8948), so the next
    /// `AddSoundSetEntries` fills a new one rather than leaving the entry as it is.
    #[test]
    fn pick_random_sound_set_entry_0x005b8890_an_empty_bag_is_dropped() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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
            let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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

    /// Draws the (set, entry)'s bag to its end, asserting it held `expected` in that order: each draw takes the line
    /// at `rand() % size` (0x005B8910) out of what is left, so the order the lines come in pins the bag's.
    fn drain_expecting(bags: &mut SoundSetBags, r: &mut Randoms, set: &str, entry: i32, expected: &[i32]) {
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

    /// 0x005B89C9 / 0x005B89D3: an entry that has a bag keeps it as it is, its lines neither added to nor refilled, an
    /// empty bag (one of no lines) included.
    #[test]
    fn add_sound_set_entries_0x005b8970_an_entry_with_a_bag_is_left_as_it_is() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        bags.add_sound_set_entries("ss_x", 1, &[4, 4, 5, 6, 3]);
        drain_expecting(&mut bags, &mut r, "ss_x", 1, &[4, 4, 5, 6, 3]);
    }

    /// 0x005B8A2C / 0x005B8A63: every line equal to the entry's last played is left out of the refill, each of its copies.
    #[test]
    fn add_sound_set_entries_0x005b8970_leaves_out_every_copy_of_the_last_played() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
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
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        bags.add_sound_set_entries("ss_x", 1, &[NO_LAST_PLAYED, 5, NO_LAST_PLAYED, 6]);
        let mut model = r;
        let first = [5, 6][model.crt_rand() as usize % 2];
        drain_expecting(&mut bags, &mut r, "ss_x", 1, &[5, 6]);
        // The last played is the second line drawn, the one not drawn first; the refill leaves it out and keeps the rest.
        bags.add_sound_set_entries("ss_x", 1, &[NO_LAST_PLAYED, 5, 6]);
        drain_expecting(&mut bags, &mut r, "ss_x", 1, &[NO_LAST_PLAYED, first]);
    }

    /// 0x005B89AF / 0x005B89C9: the bag made and the last played compared are the (set, entry)'s own: a line last played
    /// on one is kept in another's bag, and a bag made for one leaves the others' as they are.
    #[test]
    fn add_sound_set_entries_0x005b8970_is_per_set_and_entry() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        bags.add_sound_set_entries("ss_a", 1, &[1]);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(1));
        bags.add_sound_set_entries("ss_b", 2, &[9]);
        bags.add_sound_set_entries("ss_a", 2, &[1, 2]);
        bags.add_sound_set_entries("ss_b", 1, &[1, 3]);
        drain_expecting(&mut bags, &mut r, "ss_a", 2, &[1, 2]);
        drain_expecting(&mut bags, &mut r, "ss_b", 1, &[1, 3]);
        drain_expecting(&mut bags, &mut r, "ss_b", 2, &[9]);
    }

    /// `WStringMap::Find` 0x005B8060 (0x005B809E): a key the map holds gives that key's own value, matched exactly, so a
    /// set whose name is a prefix of another's, or differs only in case, finds nothing of the other's.
    #[test]
    fn w_string_map_find_0x005b8060_a_held_key_gives_its_own_value() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        bags.add_sound_set_entries("ss_a", 1, &[5]);
        bags.add_sound_set_entries("ss_ab", 1, &[6]);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_A", 1), None);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_ab", 1), Some(6));
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(5));
    }

    /// `WStringMap::Find` 0x005B8060 (0x005B8079): a key the map lacks gives nothing and adds nothing, so the
    /// `AddSoundSetEntries` 0x005B8970 that follows fills a new bag of every line, and the bags already held are left whole.
    #[test]
    fn w_string_map_find_0x005b8060_a_missing_key_gives_nothing_and_changes_nothing() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        bags.add_sound_set_entries("ss_a", 1, &[3]);
        let before = r;
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), None);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), None);
        assert_eq!(r, before, "nothing drawn for a missing key");
        bags.add_sound_set_entries("ss_b", 1, &[9]);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_b", 1), Some(9));
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(3));
    }

    /// A line never plays twice in a row (a bag holds each line once, and a refill leaves out the line played last,
    /// 0x005B8970), and every line comes up.
    #[test]
    fn a_line_never_repeats_at_once() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        let t = tables(4);
        let plays: Vec<i32> = (0..200)
            .map(|_| choose_line(&mut bags, &mut r, "ss_x", 1, &t).expect("probability 1 always plays"))
            .collect();
        assert!(plays.windows(2).all(|w| w[0] != w[1]));
        for line in 100..104 {
            assert!(plays.contains(&line));
        }
    }

    /// An entry of one line plays it, bag or no bag; of none, nothing.
    #[test]
    fn a_single_line_entry_plays_its_line() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(1)), Some(100));
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(0)), None);
    }

    /// A probability of 0 never plays; the creature that ignores probabilities always does (0x006B5740).
    #[test]
    fn probabilities_gate_the_line() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        let mut t = tables(1);
        t.override_probability = 0.0;
        t.type_probability = Some(0.0);
        for _ in 0..50 {
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        }
        t.ignores_probabilities = true;
        for _ in 0..50 {
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), Some(100));
        }
    }

    /// `ForScript_PlaySoundSet` 0x006B5740: a probability that is NaN (0x006B5A74, `TEST AH,5 / JP`) returns before the roll
    /// is drawn, so the shared generator stays where it was.
    #[test]
    fn for_script_play_sound_set_0x006b5740_a_nan_probability_draws_no_roll() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        let before = r;
        let mut t = tables(1);
        t.override_probability = f32::NAN;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        assert_eq!(r, before);
        t.override_probability = 0.0;
        t.type_probability = Some(f32::NAN);
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        assert_eq!(r, before);
    }

    /// 0x0069FED3 (`BuildVoiceOverName` 0x007F2B70): `_f` where the leader is a woman and that event exists, else `_m`.
    #[test]
    fn play_sound_set_voice_0x0069fe50_event_follows_the_leader_and_the_f_event() {
        let v = play_sound_set_voice("ss_x", 12, false, true, |_| true, "");
        assert_eq!(v.event, "ss_x/VO/12_f");
        let v = play_sound_set_voice("ss_x", 12, false, true, |p| p.ends_with("_m"), "");
        assert_eq!(v.event, "ss_x/VO/12_m", "no _f event: _m");
        let v = play_sound_set_voice("ss_x", 12, false, false, |_| true, "");
        assert_eq!(v.event, "ss_x/VO/12_m", "a man leads: _m");
        let v = play_sound_set_voice("ss_x", 12, false, false, |_| false, "");
        assert_eq!(v.event, "ss_x/VO/12_m", "_m is not looked for");
    }

    /// 0x0069FEFA..0x0069FF12: a forced line stops the creature's voice, even where its own event is missing.
    #[test]
    fn play_sound_set_voice_0x0069fe50_forced_stops_the_voice() {
        let v = play_sound_set_voice("ss_x", 3, true, false, |_| false, "");
        assert!(v.stop_previous);
        assert_eq!(v.event, "ss_x/VO/3_m");
    }

    /// 0x0069FF40: an unforced line does not stop the voice itself (PlayVoice keeps it unless the line plays).
    #[test]
    fn play_sound_set_voice_0x0069fe50_unforced_keeps_the_voice() {
        let v = play_sound_set_voice("ss_x", 3, false, true, |_| true, "");
        assert!(!v.stop_previous);
    }

    /// 0x0069FF3F: the voice is given the reverb preset name the body emitter (+0x870) holds, none where it has none.
    #[test]
    fn play_sound_set_voice_0x0069fe50_takes_the_body_emitters_reverb() {
        for force in [false, true] {
            let v = play_sound_set_voice("ss_x", 3, force, false, |_| true, "cave");
            assert_eq!(v.reverb, "cave");
            let v = play_sound_set_voice("ss_x", 3, force, false, |_| true, "");
            assert_eq!(v.reverb, "");
        }
    }

    /// 0x0069FF54: the line is played as the creature's voice whatever the force or the events there are: the function
    /// has no gate of its own, and the line's event is the same forced or not.
    #[test]
    fn play_sound_set_voice_0x0069fe50_plays_as_the_creatures_voice_ungated() {
        for force in [false, true] {
            for exists in [false, true] {
                let v = play_sound_set_voice("ss_y", 1, force, false, |_| exists, "hall");
                assert_eq!(
                    v,
                    SoundSetVoice {
                        event: "ss_y/VO/1_m".into(),
                        stop_previous: force,
                        reverb: "hall".into(),
                    }
                );
            }
        }
    }

    /// `BuildVoiceOverName` (0x007F2B70) as 0x0069FED3 calls it: `EventExists` is asked of the `_f` event alone
    /// (0x007F2C57), and only where a woman leads (0x007F2C2A).
    #[test]
    fn play_sound_set_voice_0x0069fe50_asks_only_for_the_f_event() {
        let asked = std::cell::RefCell::new(Vec::new());
        let exists = |p: &str| {
            asked.borrow_mut().push(p.to_owned());
            false
        };
        play_sound_set_voice("ss_x", 12, false, false, exists, "");
        assert!(asked.borrow().is_empty(), "a man leads: nothing asked");
        play_sound_set_voice("ss_x", 12, true, true, exists, "");
        assert_eq!(*asked.borrow(), ["ss_x/VO/12_f"]);
    }
}
