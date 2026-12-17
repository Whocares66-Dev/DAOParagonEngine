//! The sound manager's held projects and per-entry shuffle bags.

use std::collections::HashMap;

use paragon_math::random::Randoms;

/// The last played line `AddSoundSetEntries` leaves out of an entry never played (`OR EBX, 0xffffffff` at 0x005B89F9,
/// kept where the entry's last played is not found at 0x005B8A23): a line of `0xFFFFFFFF` is left out of its first bag.
pub const NO_LAST_PLAYED: i32 = -1;

/// A sound project's count (+0x20) while one load holds it: what its constructor gives it (`CContentBank::CContentBank`
/// 0x005BDFD0, `MOV dword ptr [EDI + 0x20], EBX` with EBX 1 at 0x005BE066) and what the unload that lets it go finds
/// (`CMP EAX, 0x1` at 0x005B82E2).
pub const SOLE_HOLDER: i32 = 1;

/// One held project's load count (+0x20), its entries' shuffle bags (+0x24), and their last played lines (+0x38).
#[derive(Clone, Debug)]
struct ProjectBags {
    count: i32,
    bags: HashMap<i32, Vec<i32>>,
    last: HashMap<i32, i32>,
}

/// The sound manager's projects and their shuffle bags: for each project held, how many loads hold it; for each
/// (set, entry), the lines left to play and the line played last.
#[derive(Clone, Debug, Default)]
pub struct SoundSetBags {
    /// The projects the manager holds (its map at +0x94), each owning its count, entry bags, and last played lines.
    projects: HashMap<String, ProjectBags>,
}

impl SoundSetBags {
    /// `SoundManager::LoadProject` (0x005BA220, its worker `SoundProjectMap::LoadProject` 0x005B9620): a project held
    /// is held once more (`ADD dword ptr [EAX + 0x20], 0x1` at 0x005B9689) whatever `exists` says, the map being asked
    /// first (0x005B965F); one not held is made and kept at [`SOLE_HOLDER`] where its file loads (`exists`, the bank's
    /// answer at 0x005B96C2), and is not kept where it does not (0x005B96C8). Answers whether the project is held
    /// after.
    ///
    /// Left: the empty name (0x005B9629), which `ForScript_SetSoundSet` turns away itself (0x006BD173); `music` while
    /// the manager's music is off (0x005B9650), no creature's set; and the precache (0x005B96F7), which this caller
    /// does not ask (the 0 pushed at 0x006BD179). The manager with no project map (+0x94 null, 0x005BA228): it is made
    /// with the manager. The host counts the creatures' holds and an instance's pin (0x005BAF30, released as the
    /// instance is deleted, 0x005BA350); the other callers (an instance's `Resolve` 0x005BA530, `SyncProjects`
    /// 0x005BB040, a conversation's start 0x006913E0, a bark's 0x006FE4A0, a cutscene's 0x007D8140) are not counted:
    /// the host plays their events from the whole bank.
    pub fn load_project(&mut self, name: &str, exists: bool) -> bool {
        if let Some(project) = self.projects.get_mut(name) {
            project.count += 1;
            return true;
        }
        if exists {
            self.projects.insert(
                name.to_owned(),
                ProjectBags {
                    count: SOLE_HOLDER,
                    bags: HashMap::new(),
                    last: HashMap::new(),
                },
            );
        }
        exists
    }

    /// `SoundManager::UnloadProject` (0x005B8630, its worker 0x005B82A0): a project not held answers false and nothing
    /// changes (0x005B82BC); one held by more than one load is held once less (`ADD EAX, -0x1` at 0x005B82EE); the last
    /// load's unload takes it out of the map (0x005B8309) and destroys it (slot 0, 0x005B8316:
    /// `CContentBank_FMOD::~CContentBank_FMOD` 0x005C0940 into `CContentBank::~CContentBank` 0x005BE080), and with it
    /// its entries' bags (+0x24, 0x005BE0C5) and their last played lines (+0x38, 0x005BE0D6), so the set loaded again
    /// starts with no bag and no line to leave out. Both of those answer true.
    ///
    /// Left: `force`, which lets a project go whatever its count (0x005B82E7): every caller passes 0 (0x005BA4AF,
    /// 0x005BB297, 0x006912B6, 0x006BB3DB, 0x006BD144, 0x006FF0CB, 0x007E1278). The manager with no project map (+0x94
    /// null, 0x005B8638): it is made with the manager. The callers that are not a creature's (a sound event's instance
    /// 0x005BA350, `SyncProjects` 0x005BB040, a conversation's end 0x006910D0, a bark's 0x006FF020, a cutscene's
    /// 0x007E10A0): the host plays their events from the whole bank and loads no project for them, so here only the
    /// creatures' holds are counted (0x006BD14D, 0x006BB3E4).
    pub fn unload_project(&mut self, name: &str) -> bool {
        let Some(project) = self.projects.get_mut(name) else {
            return false;
        };
        if project.count != SOLE_HOLDER {
            project.count -= 1;
            return true;
        }
        self.projects.remove(name);
        true
    }

    /// `PickRandomSoundSetEntry` (0x005B8890): a line of the bag by `rand() % size`, taken out of it (the rest keep
    /// their order) and kept as the last played. No bag, or an empty one (dropped here, as the exe erases it): `None`.
    pub fn pick_random_sound_set_entry(&mut self, randoms: &mut Randoms, set: &str, entry: i32) -> Option<i32> {
        let project = self.projects.get_mut(set)?;
        let bag = project.bags.get_mut(&entry)?;
        if bag.is_empty() {
            project.bags.remove(&entry);
            return None;
        }
        let i = randoms.crt_rand() as usize % bag.len();
        let line = bag.remove(i);
        project.last.insert(entry, line);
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
        self.add_sound_set_entries_iter(set, entry, lines.iter().copied(), lines.len());
    }

    pub(super) fn add_sound_set_entries_iter(
        &mut self,
        set: &str,
        entry: i32,
        lines: impl Iterator<Item = i32>,
        capacity: usize,
    ) {
        let Some(project) = self.projects.get_mut(set) else {
            return;
        };
        if project.bags.contains_key(&entry) {
            return;
        }
        let last = project.last.get(&entry).copied().unwrap_or(NO_LAST_PLAYED);
        let mut bag = Vec::with_capacity(capacity);
        bag.extend(lines.filter(|&line| line != last));
        project.bags.insert(entry, bag);
    }
}

/// One call the creatures make on the sound manager's projects, for the host's audio to carry out, told to it in the
/// order the calls were made ([`crate::world::World::tell`]): `ForScript_SetSoundSet` unloads the set it replaces
/// (0x006BD14D) before it loads the new one (0x006BD182), and a creature's destructor unloads (0x006BB3E4) between the
/// steps asked before and after it.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub enum ProjectStep {
    /// `UnloadProject` (0x005B8630) of the set a creature leaves: [`SoundSetBags::unload_project`].
    Unload(String),
    /// `LoadProject` (0x005BA220) of the set a creature is given, the creature and the set:
    /// [`SoundSetBags::load_project`], then the creature's `Disable2DAProbabilities` test.
    Load(u32, String),
}
