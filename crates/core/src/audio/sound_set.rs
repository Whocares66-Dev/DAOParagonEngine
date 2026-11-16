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
//! 0x005B8630 (`SyncProjects`, a creature's destruction, a conversation's end), taking their bags with them: a project is
//! held once for each load of its name ([`SoundSetBags::load_project`]) and goes at the unload of its last
//! ([`SoundSetBags::unload_project`]). The creatures' loads and unloads reach the host in the exe's order by
//! [`project_steps`]. A set whose project is not held (its load failed) gets no bag, so an entry of several lines
//! plays none of them and draws nothing.

use std::collections::HashMap;

use crate::random::Randoms;

/// The last played line `AddSoundSetEntries` leaves out of an entry never played (`OR EBX, 0xffffffff` at 0x005B89F9,
/// kept where the entry's last played is not found at 0x005B8A23): a line of `0xFFFFFFFF` is left out of its first bag.
pub const NO_LAST_PLAYED: i32 = -1;

/// A sound project's count (+0x20) while one load holds it: what its constructor gives it (`CContentBank::CContentBank`
/// 0x005BDFD0, `MOV dword ptr [EDI + 0x20], EBX` with EBX 1 at 0x005BE066) and what the unload that lets it go finds
/// (`CMP EAX, 0x1` at 0x005B82E2).
pub const SOLE_HOLDER: i32 = 1;

/// The sound manager's projects and their shuffle bags: for each project held, how many loads hold it; for each
/// (set, entry), the lines left to play and the line played last.
#[derive(Clone, Debug, Default)]
pub struct SoundSetBags {
    /// The projects the manager holds (its map at +0x94), each with its count (+0x20).
    projects: HashMap<String, i32>,
    bags: HashMap<(String, i32), Vec<i32>>,
    last: HashMap<(String, i32), i32>,
}

impl SoundSetBags {
    /// `SoundManager::LoadProject` (0x005BA220, its worker `SoundProjectMap::LoadProject` 0x005B9620): a project held is
    /// held once more (`ADD dword ptr [EAX + 0x20], 0x1` at 0x005B9689) whatever `exists` says, the map being asked
    /// first (0x005B965F); one not held is made and kept at [`SOLE_HOLDER`] where its file loads (`exists`, the bank's
    /// answer at 0x005B96C2), and is not kept where it does not (0x005B96C8). Answers whether the project is held after.
    ///
    /// Left: the empty name (0x005B9629), which `ForScript_SetSoundSet` turns away itself (0x006BD173); `music` while the
    /// manager's music is off (0x005B9650), no creature's set; and the precache (0x005B96F7), which this caller does not
    /// ask (the 0 pushed at 0x006BD179). The manager with no project map (+0x94 null, 0x005BA228): it is made with the
    /// manager. The callers that are not a creature's (a sound event's instance 0x005BA530 and 0x005BAF30,
    /// `SyncProjects` 0x005BB040, a conversation's start 0x006913E0, a bark's 0x006FE4A0, a cutscene's 0x007D8140): the
    /// host plays their events from the whole bank and loads no project for them, as [`Self::unload_project`] counts
    /// only the creatures' holds.
    pub fn load_project(&mut self, name: &str, exists: bool) -> bool {
        if let Some(count) = self.projects.get_mut(name) {
            *count += 1;
            return true;
        }
        if exists {
            self.projects.insert(name.to_owned(), SOLE_HOLDER);
        }
        exists
    }

    /// `SoundManager::UnloadProject` (0x005B8630, its worker 0x005B82A0): a project not held answers false and nothing
    /// changes (0x005B82BC); one held by more than one load is held once less (`ADD EAX, -0x1` at 0x005B82EE); the last
    /// load's unload takes it out of the map (0x005B8309) and destroys it (slot 0, 0x005B8316:
    /// `CContentBank_FMOD::~CContentBank_FMOD` 0x005C0940 into `CContentBank::~CContentBank` 0x005BE080), and with it its
    /// entries' bags (+0x24, 0x005BE0C5) and their last played lines (+0x38, 0x005BE0D6), so the set loaded again starts
    /// with no bag and no line to leave out. Both of those answer true.
    ///
    /// Left: `force`, which lets a project go whatever its count (0x005B82E7): every caller passes 0 (0x005BA4AF,
    /// 0x005BB297, 0x006912B6, 0x006BB3DB, 0x006BD144, 0x006FF0CB, 0x007E1278). The manager with no project map
    /// (+0x94 null, 0x005B8638): it is made with the manager. The callers that are not a creature's (a sound event's
    /// instance 0x005BA350, `SyncProjects` 0x005BB040, a conversation's end 0x006910D0, a bark's 0x006FF020, a cutscene's
    /// 0x007E10A0): the host plays their events from the whole bank and loads no project for them, so here only the
    /// creatures' holds are counted (0x006BD14D, 0x006BB3E4).
    pub fn unload_project(&mut self, name: &str) -> bool {
        let Some(count) = self.projects.get_mut(name) else {
            return false;
        };
        if *count != SOLE_HOLDER {
            *count -= 1;
            return true;
        }
        self.projects.remove(name);
        self.bags.retain(|(set, _), _| set != name);
        self.last.retain(|(set, _), _| set != name);
        true
    }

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

    /// `AddSoundSetEntries` (0x005B8970): a set whose project the manager does not hold (`WStringMap::Find` 0x005B8060
    /// at 0x005B89AF giving none, 0x005B89B8: one never loaded, one whose load failed, one unloaded) gets no bag. In a
    /// held project, where the entry has no bag, a new one of `lines` in their order but the last played, every line
    /// equal to it left out. An entry never played leaves out lines of [`NO_LAST_PLAYED`]. An entry that has a bag is
    /// left as it is.
    ///
    /// Left: the exe's answer, whether a bag was made, which its only caller drops (0x006B595A, going straight on to
    /// `PickRandomSoundSetEntry`); and the manager with no project map (+0x94 null, 0x005B89A1), which is made with the
    /// manager.
    pub fn add_sound_set_entries(&mut self, set: &str, entry: i32, lines: &[i32]) {
        if !self.projects.contains_key(set) {
            return;
        }
        let key = (set.to_owned(), entry);
        if self.bags.contains_key(&key) {
            return;
        }
        let last = self.last.get(&key).copied().unwrap_or(NO_LAST_PLAYED);
        self.bags
            .insert(key, lines.iter().copied().filter(|l| *l != last).collect());
    }
}

/// One call the creatures make on the sound manager's projects, for the host's audio to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectStep {
    /// `UnloadProject` (0x005B8630) of the set a creature leaves: [`SoundSetBags::unload_project`].
    Unload(String),
    /// `LoadProject` (0x005BA220) of the set a creature is given, the creature and the set:
    /// [`SoundSetBags::load_project`], then the creature's `Disable2DAProbabilities` test.
    Load(u32, String),
}

/// The creatures' loads (`World::sound_set_loads`) and unloads (`World::sound_set_unloads`, each with the number of
/// loads asked before it) as one list in the order the exe made the calls: `ForScript_SetSoundSet` unloads the set it
/// replaces (0x006BD14D) before it loads the new one (0x006BD182), and a creature's destructor unloads (0x006BB3E4)
/// between the loads asked before and after it. The order decides whether a project's count reaches its last holder.
pub fn project_steps(loads: Vec<(u32, String)>, unloads: Vec<(usize, String)>) -> Vec<ProjectStep> {
    let mut steps = Vec::with_capacity(loads.len() + unloads.len());
    let mut unloads = unloads.into_iter().peekable();
    for (asked, (creature, set)) in loads.into_iter().enumerate() {
        while let Some((_, name)) = unloads.next_if(|(before, _)| *before <= asked) {
            steps.push(ProjectStep::Unload(name));
        }
        steps.push(ProjectStep::Load(creature, set));
    }
    steps.extend(unloads.map(|(_, name)| ProjectStep::Unload(name)));
    steps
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

/// The sound-set entry `ForScript_PlaySoundSet` forces: COMBAT DEATH, 18 (`CMP dword ptr [ESP + 0x8c], 0x12` at
/// 0x006B5774, the force byte set at 0x006B578C).
pub const SOUND_SET_COMBAT_DEATH: i32 = 18;

/// `ScriptBackend::ForScript_PlaySoundSet` (0x006B5740) before its tables: entry [`SOUND_SET_COMBAT_DEATH`] is forced
/// whatever `force` says (0x006B578C); an unforced line returns while the creature's model plays a voice (0x006B57B6),
/// and any line where the creature's set (+0x96C) is empty (its length +0x980, 0x006B57BC), before any table is read or
/// any draw made. Answers the force the line goes on with ([`choose_line`], then `PlaySoundSetVoice`'s, 0x006B5AB3), or
/// `None` where it stops.
pub fn for_script_play_sound_set_gate(entry: i32, force: bool, voice_playing: bool, set: &str) -> Option<bool> {
    let forced = force || entry == SOUND_SET_COMBAT_DEATH;
    if (!forced && voice_playing) || set.is_empty() {
        return None;
    }
    Some(forced)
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
        event: crate::conversation::playing::build_voice_over_name(set, strref, leader_female, event_exists).event,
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

    /// The manager holding each of `sets`' projects once (`LoadProject` 0x005BA220, its file loading).
    fn holding(sets: &[&str]) -> SoundSetBags {
        let mut bags = SoundSetBags::default();
        for set in sets {
            assert!(bags.load_project(set, true));
        }
        bags
    }

    /// 0x005B89AF / 0x005B89B8: a set whose project the manager does not hold (never loaded, its load failed at
    /// 0x005B96C8, or unloaded) gets no bag: the draw after it gives nothing and draws nothing, and a held project's bag
    /// is left whole. Loaded, the same call makes the bag.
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

    /// `ForScript_PlaySoundSet` 0x006B5740 (0x006B595A, 0x006B5968, 0x006B5987): an entry of several lines in a set with
    /// no project gets no bag, so no line plays and neither the bag's `rand` nor the probability's roll is drawn; an
    /// entry of one line (0x006B58C6) asks no bag and plays.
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

    /// 0x005B8A2C / 0x005B8A63: every line equal to the entry's last played is left out of the refill, each of its copies.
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
        // The last played is the second line drawn, the one not drawn first; the refill leaves it out and keeps the rest.
        bags.add_sound_set_entries("ss_x", 1, &[NO_LAST_PLAYED, 5, 6]);
        drain_expecting(&mut bags, &mut r, "ss_x", 1, &[NO_LAST_PLAYED, first]);
    }

    /// 0x005B89AF / 0x005B89C9: the bag made and the last played compared are the (set, entry)'s own: a line last played
    /// on one is kept in another's bag, and a bag made for one leaves the others' as they are.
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

    /// `WStringMap::Find` 0x005B8060 (0x005B809E): a key the map holds gives that key's own value, matched exactly, so a
    /// set whose name is a prefix of another's, or differs only in case, finds nothing of the other's.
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
        drain_expecting(&mut bags, &mut r, "ss_a", 2, &[1, 2, 3]);
        assert!(bags.unload_project("ss_a"), "the one hold left");
    }

    /// 0x005B8300..0x005B831B: a project at the count its constructor gives (`SOLE_HOLDER`, 0x005BE066) is taken out of
    /// the map (0x005B8309) and destroyed (0x005B8316), answering true; the same name again finds nothing.
    #[test]
    fn unload_project_0x005b8630_the_last_holder_lets_the_project_go() {
        let mut bags = SoundSetBags::default();
        assert!(bags.load_project("ss_a", true));
        assert!(bags.unload_project("ss_a"));
        assert!(!bags.unload_project("ss_a"));
        // Loaded again it is a new project, held once.
        assert!(bags.load_project("ss_a", true));
        assert!(bags.unload_project("ss_a"));
        assert!(!bags.unload_project("ss_a"));
    }

    /// 0x005B8316 (`CContentBank::~CContentBank` 0x005BE080): the project destroyed takes its entries' bags (+0x24,
    /// 0x005BE0C5) and their last played lines (+0x38, 0x005BE0D6): loaded again, its entry has no bag, and its first
    /// refill leaves out only lines of `NO_LAST_PLAYED`, the line played before the unload kept. Another project's are whole.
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

    /// `SoundProjectMap::LoadProject` 0x005B9620 (0x005B9689) with 0x005B82EE: each load of a held name is one more
    /// unload before the project goes; the bag lasts until the last of them. A held name is held once more whether or
    /// not its file would load, the map being asked first (0x005B965F).
    #[test]
    fn unload_project_0x005b8630_each_load_is_matched_by_one_unload() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        assert!(bags.load_project("ss_a", true));
        assert!(bags.load_project("ss_a", true));
        assert!(bags.load_project("ss_a", false));
        bags.add_sound_set_entries("ss_a", 1, &[1, 2]);
        assert!(bags.unload_project("ss_a"));
        assert!(bags.unload_project("ss_a"));
        drain_expecting(&mut bags, &mut r, "ss_a", 1, &[1, 2]);
        bags.add_sound_set_entries("ss_a", 1, &[6]);
        assert!(bags.unload_project("ss_a"));
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
        assert!(!bags.unload_project("ss_a"));
    }

    /// The calls' order (0x006BD14D before 0x006BD182; 0x006BB3E4 where the destructor ran): an unload comes before
    /// the load asked after it and after the loads asked before it, unloads asked together keeping their own order.
    #[test]
    fn unload_project_0x005b8630_project_steps_keep_the_calls_order() {
        let loads = vec![(1, "a".to_owned()), (2, "b".to_owned())];
        let unloads = vec![
            (0, "x".to_owned()),
            (1, "a".to_owned()),
            (1, "y".to_owned()),
            (2, "b".to_owned()),
        ];
        assert_eq!(
            project_steps(loads, unloads),
            [
                ProjectStep::Unload("x".to_owned()),
                ProjectStep::Load(1, "a".to_owned()),
                ProjectStep::Unload("a".to_owned()),
                ProjectStep::Unload("y".to_owned()),
                ProjectStep::Load(2, "b".to_owned()),
                ProjectStep::Unload("b".to_owned()),
            ]
        );
        assert!(project_steps(Vec::new(), Vec::new()).is_empty());
    }

    /// 0x006BD14D then 0x006BD182, replayed on the manager: two creatures share a set; the one that changes its set
    /// leaves the project held by the other, bag and all, and the other's unload lets it go.
    #[test]
    fn unload_project_0x005b8630_a_shared_set_lasts_until_its_last_creature_leaves_it() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        let replay = |bags: &mut SoundSetBags, steps: Vec<ProjectStep>| {
            for step in steps {
                match step {
                    ProjectStep::Unload(set) => {
                        bags.unload_project(&set);
                    }
                    ProjectStep::Load(_, set) => {
                        bags.load_project(&set, true);
                    }
                }
            }
        };
        replay(
            &mut bags,
            project_steps(vec![(1, "ss_a".to_owned()), (2, "ss_a".to_owned())], Vec::new()),
        );
        bags.add_sound_set_entries("ss_a", 1, &[4]);
        // Creature 1 takes "ss_b": "ss_a" unloaded, then "ss_b" loaded.
        replay(
            &mut bags,
            project_steps(vec![(1, "ss_b".to_owned())], vec![(0, "ss_a".to_owned())]),
        );
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), Some(4));
        bags.add_sound_set_entries("ss_a", 1, &[4, 5]);
        // Creature 2 is destroyed.
        replay(&mut bags, project_steps(Vec::new(), vec![(0, "ss_a".to_owned())]));
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
        assert!(!bags.unload_project("ss_a"));
        assert!(bags.unload_project("ss_b"));
    }

    /// 0x005B96C2 / 0x005B96E0 / 0x005B96FF: a project not held whose file loads is kept in the map and the call answers
    /// true; it is held once (`SOLE_HOLDER`, 0x005BE066), so its entries get bags and one unload lets it go.
    #[test]
    fn load_project_0x005ba220_a_project_whose_file_loads_is_kept_with_one_holder() {
        let (mut bags, mut r) = (SoundSetBags::default(), Randoms::default());
        bags.add_sound_set_entries("ss_a", 1, &[1, 2]);
        assert_eq!(bags.pick_random_sound_set_entry(&mut r, "ss_a", 1), None);
        assert!(bags.load_project("ss_a", true));
        bags.add_sound_set_entries("ss_a", 1, &[1, 2]);
        drain_expecting(&mut bags, &mut r, "ss_a", 1, &[1, 2]);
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

    /// 0x005B9689 / 0x005B968F: a project already held is held once more and the call answers true: three loads take
    /// three unloads, the third letting the project go; another project's count is its own.
    #[test]
    fn load_project_0x005ba220_a_project_held_is_held_once_more() {
        let mut bags = holding(&["ss_a", "ss_b"]);
        assert!(bags.load_project("ss_a", true));
        assert!(bags.load_project("ss_a", true));
        assert!(bags.unload_project("ss_b"));
        assert!(!bags.unload_project("ss_b"), "held once, whatever \"ss_a\"'s count");
        for _ in 0..3 {
            assert!(bags.unload_project("ss_a"));
        }
        assert!(!bags.unload_project("ss_a"));
    }

    /// 0x005B965F before 0x005B96AA: the map is asked before the bank makes a project, so a held name is held once more
    /// and answers true where its file would not load now; let go, the same load answers false and keeps nothing.
    #[test]
    fn load_project_0x005ba220_a_held_project_is_held_once_more_whatever_its_file() {
        let mut bags = holding(&["ss_a"]);
        assert!(bags.load_project("ss_a", false));
        assert!(bags.unload_project("ss_a"));
        assert!(bags.unload_project("ss_a"), "the second load counted");
        assert!(!bags.unload_project("ss_a"));
        assert!(!bags.load_project("ss_a", false));
        assert!(!bags.unload_project("ss_a"));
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
        drain_expecting(&mut bags, &mut r, "ss_a", 2, &[1, 2, 3]);
    }

    /// A line never plays twice in a row (a bag holds each line once, and a refill leaves out the line played last,
    /// 0x005B8970), and every line comes up.
    #[test]
    fn a_line_never_repeats_at_once() {
        let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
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
        let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(1)), Some(100));
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(0)), None);
    }

    /// A probability of 0 never plays; the creature that ignores probabilities always does (0x006B5740).
    #[test]
    fn probabilities_gate_the_line() {
        let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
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
        let (mut bags, mut r) = (holding(&["ss_x", "ss_a", "ss_ab", "ss_b"]), Randoms::default());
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

    /// Plays `t` (an entry of one line, 100) many times, asserting each plays exactly when the roll the exe draws,
    /// `(RandomBelow(100) + 1) / 100` (0x006B5A78..0x006B5A9B), is not above `p` (0x006B5AAA), one roll drawn each.
    fn plays_exactly_at_or_below(t: &EntryTables, p: f32) {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        let (mut played, mut refused) = (0, 0);
        for _ in 0..300 {
            let mut model = r;
            let roll = (model.random_below(100) + 1) as f32 / 100.0;
            let got = choose_line(&mut bags, &mut r, "ss_x", 1, t);
            assert_eq!(got, (roll <= p).then_some(100), "roll {roll} against {p}");
            assert_eq!(r, model, "one roll drawn");
            if got.is_some() {
                played += 1;
            } else {
                refused += 1;
            }
        }
        assert!(played > 0 && refused > 0, "both sides of the roll seen");
    }

    /// 0x006B5774 / 0x006B578C: entry 18 is forced whatever the caller's force; any other keeps the caller's.
    #[test]
    fn for_script_play_sound_set_0x006b5740_forces_combat_death() {
        assert_eq!(
            for_script_play_sound_set_gate(SOUND_SET_COMBAT_DEATH, false, false, "ss_x"),
            Some(true)
        );
        assert_eq!(
            for_script_play_sound_set_gate(SOUND_SET_COMBAT_DEATH, false, true, "ss_x"),
            Some(true),
            "forced, so the voice playing does not stop it"
        );
        assert_eq!(for_script_play_sound_set_gate(5, false, false, "ss_x"), Some(false));
        assert_eq!(for_script_play_sound_set_gate(5, true, false, "ss_x"), Some(true));
    }

    /// 0x006B579F..0x006B57B6: an unforced line stops while the creature's voice plays; a forced one goes on.
    #[test]
    fn for_script_play_sound_set_0x006b5740_an_unforced_line_waits_for_the_voice() {
        assert_eq!(for_script_play_sound_set_gate(5, false, true, "ss_x"), None);
        assert_eq!(for_script_play_sound_set_gate(5, true, true, "ss_x"), Some(true));
        assert_eq!(for_script_play_sound_set_gate(5, false, false, "ss_x"), Some(false));
    }

    /// 0x006B57BC: a creature with no set stops, forced or not.
    #[test]
    fn for_script_play_sound_set_0x006b5740_no_set_stops() {
        for (entry, force) in [(5, false), (5, true), (SOUND_SET_COMBAT_DEATH, false)] {
            assert_eq!(for_script_play_sound_set_gate(entry, force, false, ""), None);
        }
    }

    /// 0x006B5860: a Count of 0 or below (a missing one reads 0) plays nothing and draws nothing, rows or no rows.
    #[test]
    fn for_script_play_sound_set_0x006b5740_no_count_plays_nothing() {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
        let before = r;
        let mut t = tables(2);
        for count in [0, -1] {
            t.count = count;
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        }
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(0)), None);
        assert_eq!(r, before, "nothing drawn");
        drain_expecting(&mut bags, &mut r, "ss_x", 1, &[7, 8]);
    }

    /// 0x006B58A1: row entry*100 with no StrID (or no sse_ table) plays nothing and draws nothing, a Count above 1 and
    /// a bag ready included: the bag is not drawn.
    #[test]
    fn for_script_play_sound_set_0x006b5740_no_first_row_plays_nothing() {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
        let before = r;
        for count in [1, 3] {
            let mut t = tables(count);
            t.lines[0] = None;
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
            t.lines.clear();
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        }
        assert_eq!(r, before, "nothing drawn");
        drain_expecting(&mut bags, &mut r, "ss_x", 1, &[7, 8]);
    }

    /// 0x006B58AC / 0x006B5982: a Count of 1 plays row entry*100's StrID without the bag; a StrID below 1 plays nothing
    /// and draws no roll.
    #[test]
    fn for_script_play_sound_set_0x006b5740_one_line_plays_its_row_without_the_bag() {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        bags.add_sound_set_entries("ss_x", 1, &[7]);
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(1)), Some(100));
        let mut t = tables(1);
        for strid in [0, -3] {
            t.lines[0] = Some(strid);
            let before = r;
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
            assert_eq!(r, before, "no roll");
        }
        drain_expecting(&mut bags, &mut r, "ss_x", 1, &[7]);
    }

    /// 0x006B58BB / 0x006B58C6: with a Count above 1 the bag's line plays, not the rows', and no refill is asked.
    #[test]
    fn for_script_play_sound_set_0x006b5740_several_lines_play_the_bags() {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
        let mut model = r;
        let mut left = vec![7, 8];
        let first = left.remove(model.crt_rand() as usize % 2);
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)), Some(first));
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)), Some(left[0]));
    }

    /// 0x006B58F0..0x006B5987: the bag is refilled from the rows only where every one of the Count rows has a StrID;
    /// a row missing leaves no bag and plays nothing. A bag's line below 1 is drawn again after the refill call, which
    /// leaves a bag that is there as it is (0x005B8970).
    #[test]
    fn for_script_play_sound_set_0x006b5740_refills_only_from_every_row() {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        let mut t = tables(3);
        t.lines[2] = None;
        let before = r;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        assert_eq!(r, before, "no bag made: nothing drawn");
        let line = choose_line(&mut bags, &mut r, "ss_x", 1, &tables(3)).expect("every row: refilled");
        assert!((100..103).contains(&line));

        bags.add_sound_set_entries("ss_x", 2, &[0, 0]);
        assert_eq!(
            choose_line(&mut bags, &mut r, "ss_x", 2, &tables(3)),
            None,
            "0, then the kept bag's 0"
        );
        // The bag is empty now: dropped, refilled from the rows (none is the last played 0) and drawn.
        let line = choose_line(&mut bags, &mut r, "ss_x", 2, &tables(3)).expect("refilled");
        assert!((100..103).contains(&line));
    }

    /// 0x006B59A6 / 0x006B5A66: an override other than 0 is the probability, over the tables and the creature's flag;
    /// at or below 0 it plays nothing and draws no roll.
    #[test]
    fn for_script_play_sound_set_0x006b5740_an_override_is_the_probability() {
        let mut t = tables(1);
        t.override_probability = 0.4;
        t.type_probability = Some(1.0);
        t.ignores_probabilities = true;
        plays_exactly_at_or_below(&t, 0.4);
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        let before = r;
        for p in [-0.5, -1.0] {
            t.override_probability = p;
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        }
        assert_eq!(r, before, "no roll");
    }

    /// 0x006B59B7 / 0x006B5ACB: with an override of 0, the creature that ignores probabilities plays at 1 whatever the
    /// tables say, a roll still drawn.
    #[test]
    fn for_script_play_sound_set_0x006b5740_the_flag_plays_at_one() {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        let mut t = tables(1);
        t.override_probability = 0.0;
        t.ignores_probabilities = true;
        for type_probability in [None, Some(0.0), Some(-1.0)] {
            t.type_probability = type_probability;
            let mut model = r;
            model.random_below(100);
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), Some(100));
            assert_eq!(r, model, "one roll drawn");
        }
    }

    /// 0x006B59E8..0x006B5A5F: with an override of 0 and the flag clear, the probability is ss_types' (0 where missing:
    /// nothing plays, no roll), times the modifier at row Count where BUseProbablityModifier is above 0 (a missing
    /// modifier leaves it); a product at or below 0 plays nothing.
    #[test]
    fn for_script_play_sound_set_0x006b5740_the_tables_probability() {
        let mut t = tables(1);
        t.override_probability = 0.0;
        t.type_probability = Some(0.5);
        t.use_modifier = 0;
        t.modifier = Some(0.0);
        plays_exactly_at_or_below(&t, 0.5);
        t.use_modifier = 1;
        t.type_probability = Some(0.25);
        t.modifier = Some(2.0);
        plays_exactly_at_or_below(&t, 0.5);
        t.modifier = None;
        t.type_probability = Some(0.3);
        plays_exactly_at_or_below(&t, 0.3);

        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        let before = r;
        t.type_probability = None;
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        t.type_probability = Some(0.5);
        t.modifier = Some(-1.0);
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        t.modifier = Some(0.0);
        assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), None);
        assert_eq!(r, before, "no roll");
    }

    /// 0x006B5A78..0x006B5AC4: the line plays when (RandomBelow(100) + 1) / 100 is not above the probability, one draw
    /// of the shared generator; a probability of 1 always plays, one of 0.01 only on the lowest roll.
    #[test]
    fn for_script_play_sound_set_0x006b5740_the_roll() {
        let mut t = tables(1);
        t.override_probability = 0.37;
        plays_exactly_at_or_below(&t, 0.37);
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        t.override_probability = 0.01;
        for _ in 0..300 {
            let mut model = r;
            let low = model.random_below(100) == 0;
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t).is_some(), low);
        }
        t.override_probability = 1.0;
        for _ in 0..50 {
            assert_eq!(choose_line(&mut bags, &mut r, "ss_x", 1, &t), Some(100));
        }
    }

    /// 0x006B5AB3..0x006B5AC4: `PlaySoundSetVoice` is handed the force byte as 0x006B578C left it, so entry 18's line
    /// stops the creature's voice though the caller forced nothing; another entry's stops it only on the caller's force.
    #[test]
    fn for_script_play_sound_set_0x006b5740_hands_the_voice_the_adjusted_force() {
        let stops = |entry: i32, force: bool| {
            let forced = for_script_play_sound_set_gate(entry, force, false, "ss_x").expect("goes on");
            play_sound_set_voice("ss_x", 100, forced, false, |_| true, "").stop_previous
        };
        assert!(stops(SOUND_SET_COMBAT_DEATH, false));
        assert!(stops(5, true));
        assert!(!stops(5, false));
    }

    /// 0x006B57B6 / 0x006B57BF jump past every table read and draw (to 0x006B5B00): played in the exe's order, the
    /// gate then the line, a line stopped for the voice or for the empty set leaves the bag and both generators as they
    /// were, where the same line let through draws from them.
    #[test]
    fn for_script_play_sound_set_0x006b5740_the_gates_come_before_the_draws() {
        let (mut bags, mut r) = (holding(&["ss_x"]), Randoms::default());
        bags.add_sound_set_entries("ss_x", 1, &[7, 8]);
        let play = |bags: &mut SoundSetBags, r: &mut Randoms, voice_playing: bool, set: &str| {
            for_script_play_sound_set_gate(1, false, voice_playing, set)?;
            choose_line(bags, r, "ss_x", 1, &tables(2))
        };
        let before = r;
        assert_eq!(play(&mut bags, &mut r, true, "ss_x"), None);
        assert_eq!(play(&mut bags, &mut r, false, ""), None);
        assert_eq!(r, before, "nothing drawn");
        let line = play(&mut bags, &mut r, false, "ss_x").expect("let through");
        assert!(line == 7 || line == 8);
        assert_ne!(r, before, "the bag's draw and the roll");
        let other = play(&mut bags, &mut r, false, "ss_x").expect("the bag was whole: its other line");
        assert_eq!(line + other, 15);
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

    /// 0x0069FED3 asks `BuildVoiceOverName` (0x007F2B70) for both names (the event path's string at 0x0069FEC7, the line
    /// name's at 0x0069FEC2): the voice's event is the event path, bank and all, not the bare line name.
    #[test]
    fn play_sound_set_voice_0x0069fe50_plays_the_event_path_not_the_line_name() {
        let v = play_sound_set_voice("ss_x", 12, false, true, |_| true, "");
        let name = crate::conversation::playing::build_voice_over_name("ss_x", 12, true, |_| true);
        assert_eq!(v.event, name.event);
        assert_ne!(v.event, name.line);
    }
}
