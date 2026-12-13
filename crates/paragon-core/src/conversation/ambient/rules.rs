//! Ambient bark arming, range, clearing, and hash-map bucket ordering rules.

use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// How near the controlled creature must be to a bark's speaker for its line to show (and its voice to play): 35.0
/// (0x006FF3BF `fcomp [0x00b1524c]`, 0x006FF3CA `test ah, 0x41; jp` past the arming: at or under 35, Arm 0x006FF190).
pub const BARK_RANGE: f32 = 35.0;

/// What the ambient manager answers a line's request (`CAmbientDialogManager::RequestLine` 0x006FFAA0: `Arm`, then the
/// line played at once where the entry is ready).
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// False (`xor al, al` at 0x006FF227): `PlayLine` fails (0x007F209E) before its tail, the line neither marked nor
    /// acted.
    Refused,
    /// True, the entry not armed (0x006FF3CD `jp 0x006ff53e`): the speaker is missing, in another area or beyond 35 m.
    /// The entry stays as `StartAmbient` made it or the last line left it, and the manager's update advances it.
    Silent,
    /// True, armed (+4 the speaker, +8 the listener, +0x28 the line, +0x2C set), played once loaded (0x006FFAE4, or
    /// `Update` 0x006FF570 later).
    Plays,
}

/// Another live entry, as `Arm` compares with it: the owner it is keyed by, its conversation's participants
/// (`HasParticipant` 0x007F0930) and the time it was made (+0x18).
#[derive(Clone, Copy, Debug)]
pub struct ActiveBark<'a> {
    pub owner: u32,
    pub participants: &'a [u32],
    pub started: f64,
}

/// Whether `Clear(id, 0, 0)` (0x006FF8E0) and `Arm` take an entry for `id`: it is keyed by `id` (its owner), or its
/// conversation has `id` as a participant.
pub fn bark_of(owner: u32, participants: &[u32], id: u32) -> bool {
    owner == id || participants.contains(&id)
}

/// `CAmbientDialogManager::Clear(id, all, flag)` (0x006FF8E0) asked: every entry ended (`all`, 0x006FF997), or those of
/// `id` ([`bark_of`], 0x006FF99F and 0x006FF9B4), each through `EndEntry(entry, flag)` (0x006FF020), whose flag cuts
/// the speaker's face fade as its voice stops (`AnimBase::StopVoice(1, flag)` at 0x006FF0B0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarkClear {
    /// None for all of them.
    pub of: Option<u32>,
    pub cancel_fade: bool,
}

impl BarkClear {
    pub fn of(id: u32, cancel_fade: bool) -> Self {
        Self {
            of: Some(id),
            cancel_fade,
        }
    }

    /// `ClearAmbientDialogs(oCreature)` (`ScriptCommand::CLEARAMBIENTDIALOGS` 0x006510F0): `Clear(id, id == -1, 1)`, so
    /// OBJECT_INVALID (the default) ends every bark.
    pub fn script(id: u32) -> Self {
        Self {
            of: (id != OBJECT_INVALID).then_some(id),
            cancel_fade: true,
        }
    }

    /// Whether it ends the entry keyed by `owner` whose conversation has `participants` (`Clear` 0x006FF8E0: the key at
    /// 0x006FF99F, `HasParticipant` at 0x006FF9AD).
    pub fn takes(&self, owner: u32, participants: &[u32]) -> bool {
        self.of.is_none_or(|id| bark_of(owner, participants, id))
    }

    /// `CAmbientDialogManager::Clear` (0x006FF8E0) over the live entries: the indexes into `live` of those it ends
    /// ([`BarkClear::takes`]), in the order it ends them. It walks the list of the manager's map (+8, a
    /// `stdext::hash_map` keyed by the entry's owner) from its first node (0x006FF8FF) to its end (0x006FF985), each
    /// node's successor read before its entry is ended (0x006FF974, then `EndEntry` 0x006FF9BE): the list holds the
    /// map's buckets in ascending order, each bucket's keys ascending ([`BarkBuckets`]).
    ///
    /// Left, each a path shipped play does not take:
    /// - `_invalid_parameter_noinfo` (0x006FF91C, 0x006FF926, 0x006FF941, 0x006FF94B, 0x006FF965, 0x006FF96F,
    ///   0x006FF980): the checked iterator's assertions, of a container that is `this + 8` (0x006FF8F8) and a node the
    ///   loop leaves before the end.
    /// - the reads of `this + 0x30` and `this + 0x2C` (0x006FF930, 0x006FF955), taken with the loop's flag clear, which
    ///   ends the loop first (0x006FF9C3).
    /// - a node without an entry (0x006FF9A5): `StartAmbient` (0x006FF9E0) inserts each node with the entry it has just
    ///   made.
    /// - `HasParticipant` (0x007F0930) false for a conversation being deleted (+0x94): `EndEntry` (0x006FF020) takes
    ///   the entry off the map before it deletes its conversation, and the clears an end action asks for wait in
    ///   `BarkClears` until the next entry's turn or the next bark made ([`super::AmbientDialogs::clear_asked`]).
    pub fn ended(&self, live: &[ActiveBark], buckets: &BarkBuckets) -> Vec<usize> {
        let mut ended: Vec<usize> = (0..live.len())
            .filter(|&i| self.takes(live[i].owner, live[i].participants))
            .collect();
        ended.sort_by_key(|&i| (buckets.bucket(live[i].owner), live[i].owner));
        ended
    }
}

/// How many entries a bucket of the ambient manager's map holds before the map takes another bucket: the map's size
/// shifted right by 2 against its bucket count (0x004D5FDD `shr eax, 2`).
const BARK_BUCKET_SIZE: usize = 4;

/// The buckets of the ambient manager's map of entries (`CAmbientDialogManager` +4, a `stdext::hash_map` keyed by the
/// entry's owner, the key its own hash: the insert masks the key itself): its mask (+0x20 of the map) and its count of
/// buckets in use (+0x24), both 1 as the map is made (`_Hash` 0x00749F20 at 0x00749F7B). The map's list, which `Clear`
/// (0x006FF8E0) walks, holds the buckets in ascending order and each bucket's keys ascending (the insert, 0x004D5FD0,
/// walks back from its bucket's end past the greater keys), so the entries' order is by ([`BarkBuckets::bucket`],
/// owner). The manager is made once (`Get` 0x006FEFA0) and nothing takes a bucket back: the erase leaves both, and a
/// load ends the entries one by one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarkBuckets {
    mask: u32,
    count: u32,
}

impl Default for BarkBuckets {
    fn default() -> Self {
        Self { mask: 1, count: 1 }
    }
}

impl BarkBuckets {
    /// The map's insert (0x004D5FD0, from `StartAmbient` 0x006FF9E0) with `live` entries held before it: with a bucket
    /// count at or under a quarter of them (0x004D5FE8) it takes one more bucket, the mask doubled and one added once
    /// it is under the count (0x004D604F; where the bucket array must grow, 0x004D601B sets the same mask from the
    /// array's length, 9 at first and then the mask and 2), and the entries of the bucket split move to the new one by
    /// the new mask.
    pub fn insert(&mut self, live: usize) {
        if self.count as usize <= live / BARK_BUCKET_SIZE {
            if self.mask < self.count {
                self.mask = self.mask * 2 + 1;
            }
            self.count += 1;
        }
    }

    /// The bucket of the entry keyed by `owner` (the insert, 0x004D5FD0): the key under the mask, less the mask's upper
    /// half and one where that bucket is not in use yet.
    pub fn bucket(&self, owner: u32) -> u32 {
        let bucket = owner & self.mask;
        if bucket >= self.count {
            bucket - (self.mask >> 1) - 1
        } else {
            bucket
        }
    }
}

/// Part of `CAmbientDialogManager::Arm`: `CAmbientDialogManager::Arm` (0x006FF190) for the entry of `owner`, made at
/// `started`:
/// - refused while game mode 4 runs and `speaker` is a participant of the dialogue (0x006FF1E4 `GetGameMode`,
///   0x006FF21E `call IsParticipant`, 0x006FF225 `jz`, 0x006FF227 `xor al, al`), `in_dialogue` being that test;
/// - each other entry (its key not `owner`) that is `speaker`'s ([`bark_of`], 0x006FF305 `call HasParticipant`): one
///   made at our time or later refuses (0x006FF312 `fld [other+0x18]`, 0x006FF315 `fcomp [this+0x18]`, 0x006FF31A `test
///   ah, 5; jp 0x006ff227`), an older one is ended (0x006FF32A `call EndEntry(other, 1)`), the ones ended before a
///   refusal staying ended;
/// - then armed only where `near` ([`near_hero`]).
///
/// Answers the request and the indexes into `active` of the entries ended, ascending.
pub fn arm_ambient_dialog(
    in_dialogue: bool,
    speaker: u32,
    owner: u32,
    started: f64,
    active: &[ActiveBark],
    near: bool,
) -> (Request, Vec<usize>) {
    if in_dialogue {
        return (Request::Refused, Vec::new());
    }
    let conflicts = active
        .iter()
        .enumerate()
        .filter(|(_, other)| other.owner != owner && bark_of(other.owner, other.participants, speaker))
        .map(|(i, other)| (i, other.started));
    arbitrate(started, conflicts, || near)
}

/// Resolve conflicts in visit order. Check range only on acceptance, before any end scripts run.
pub(super) fn arbitrate(
    started: f64,
    conflicts: impl Iterator<Item = (usize, f64)>,
    near: impl FnOnce() -> bool,
) -> (Request, Vec<usize>) {
    let mut stopped = Vec::new();
    for (i, other_started) in conflicts {
        if other_started >= started {
            return (Request::Refused, stopped);
        }
        stopped.push(i);
    }
    (if near() { Request::Plays } else { Request::Silent }, stopped)
}

/// Whether the controlled creature is within a bark's range of its speaker, in its area (Arm 0x006FF190 at 0x006FF3CD:
/// `GetControlledCreature`, the areas through slot 0xA0 compared, then `|controlled - speaker| <= 35`). The speaker is
/// any object of the game's: the virtual asked at 0x006FF366 is slot 6 (+0x18), `AsObject`, which every `CCObject`
/// answers with itself (a placeable as a creature does) and only the module, an area and their like with none
/// (0x006FF36F: the line answers true, unarmed); the creature's is slot 4.
pub fn near_hero(world: &World, speaker: u32) -> bool {
    match (
        world.object(speaker).and(world.place(speaker)),
        world.place(crate::game::party::selection::controlled(world.party_state())),
    ) {
        (Some(s), Some(h)) => {
            let d = [
                s.position.x - h.position.x,
                s.position.y - h.position.y,
                s.position.z - h.position.z,
            ];
            s.area == h.area && (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= BARK_RANGE
        }
        _ => false,
    }
}

/// `Arm`'s first refusal (0x006FF1E4 to 0x006FF225): the game mode is 4, not finished (its `IsFinished`,
/// [`World::mode_finished`]), and `GameModeDialog::IsParticipant` (0x0068CC30, [`World::is_participant`]) names the
/// speaker.
pub fn speaker_in_dialogue(world: &World, speaker: u32) -> bool {
    world.game_mode_controller().mode() == crate::gui::GameMode::Dialog
        && !world.mode_finished()
        && world.is_participant(speaker)
}
