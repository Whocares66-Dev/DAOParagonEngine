//! Barks: conversations played as floating text and voice over their speaker while the game goes on.
//!
//! The exe's `CAmbientDialogManager` (a singleton, 0x006FEF20) keeps one `AmbientDialogEntry` per owner (0x006FE200), each
//! owning its [`Conversation`]. [`AmbientDialogs`] is that manager, [`BarkEntry`] an entry. A bark is born two ways: a
//! conversation whose start line is ambient, or a dialogue reaching an ambient line, is handed over (`StartAmbient`
//! 0x006FF9E0); and a bark read from a save is made again.
//!
//! What happens, in order:
//! 1. **Birth** ([`AmbientDialogs::start_ambient`]): the owner's earlier barks ended, an entry made and stamped with the game's
//!    clock, then the line the conversation reached played ([`Conversation::play_ambient_line`]).
//! 2. **A line asked for** ([`AmbientDialogs::request_line`], `RequestLine` 0x006FFAA0 -> `Arm` 0x006FF190): refused while its
//!    speaker is in the running dialogue, or when a newer bark involves that speaker (an older one is ended); armed only when
//!    the speaker is in the controlled creature's area within [`BARK_RANGE`]; an armed line plays at once (its resources are
//!    read synchronously): 7 seconds, or 2 and then the voice's end once a voice starts, its floating text, its gesture, the
//!    speaker and listener turned to each other (`PlayLine` 0x006FE4A0). The host plays it ([`BarkEvent::Play`]).
//! 3. **Each frame** ([`AmbientDialogs::update`], `Update` 0x006FF570, from every mode's base update): only while the game is
//!    not paused and the mode is explore or combat; a playing entry's timer runs down, and at 0, its voice done, the walk takes
//!    the first available reply by itself and plays its first available NPC child; a walk that ends ends the entry. Then the
//!    barks read from a save are made again.
//! 4. **The end** ([`AmbientDialogs::end_entry`], `EndEntry` 0x006FF020): text and voice stopped, look-ats cleared, the entry
//!    taken out, its conversation deleted, so its end action runs then ([`Conversation::end`]). `Clear` (0x006FF8E0) ends the
//!    entries of an object, or all.
//! 5. **Save and load** ([`AmbientDialogs::write_to_save`], [`AmbientDialogs::read_from_save`]): each entry's owner, speaker,
//!    conversation name and current line's text strref; made again at the line with that text.

use super::file::FileLine;
use super::walk::{Conversation, Played, Talk};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// How near the controlled creature must be to a bark's speaker for its line to show (and its voice to play): 35.0
/// (0x006FF3BF `fcomp [0x00b1524c]`, 0x006FF3CA `test ah, 0x41; jp` past the arming: at or under 35, Arm 0x006FF190).
pub const BARK_RANGE: f32 = 35.0;

/// What the ambient manager answers a line's request (`CAmbientDialogManager::RequestLine` 0x006FFAA0: `Arm`, then the line
/// played at once where the entry is ready).
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// False (`xor al, al` at 0x006FF227): `PlayLine` fails (0x007F209E) before its tail, the line neither marked nor acted.
    Refused,
    /// True, the entry not armed (0x006FF3CD `jp 0x006ff53e`): the speaker is missing, in another area or beyond 35 m. The
    /// entry stays as `StartAmbient` made it or the last line left it, and the manager's update advances it.
    Silent,
    /// True, armed (+4 the speaker, +8 the listener, +0x28 the line, +0x2C set), played once loaded (0x006FFAE4, or `Update`
    /// 0x006FF570 later).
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

/// `CAmbientDialogManager::Clear(id, all, flag)` (0x006FF8E0) asked: every entry ended (`all`, 0x006FF997), or those of `id`
/// ([`bark_of`], 0x006FF99F and 0x006FF9B4), each through `EndEntry(entry, flag)` (0x006FF020), whose flag cuts the speaker's
/// face fade as its voice stops (`AnimBase::StopVoice(1, flag)` at 0x006FF0B0).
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
            of: (id != crate::scripting::value::OBJECT_INVALID).then_some(id),
            cancel_fade: true,
        }
    }

    /// Whether it ends the entry keyed by `owner` whose conversation has `participants` (`Clear` 0x006FF8E0: the key at
    /// 0x006FF99F, `HasParticipant` at 0x006FF9AD).
    pub fn takes(&self, owner: u32, participants: &[u32]) -> bool {
        self.of.is_none_or(|id| bark_of(owner, participants, id))
    }

    /// `CAmbientDialogManager::Clear` (0x006FF8E0) over the live entries: the indexes into `live` of those it ends
    /// ([`BarkClear::takes`]), in the order it ends them. It walks the list of the manager's map (+8, a `stdext::hash_map` keyed
    /// by the entry's owner) from its first node (0x006FF8FF) to its end (0x006FF985), each node's successor read before its
    /// entry is ended (0x006FF974, then `EndEntry` 0x006FF9BE): the list holds the map's buckets in ascending order, each
    /// bucket's keys ascending ([`BarkBuckets`]).
    ///
    /// Left, each a path shipped play does not take:
    /// - `_invalid_parameter_noinfo` (0x006FF91C, 0x006FF926, 0x006FF941, 0x006FF94B, 0x006FF965, 0x006FF96F, 0x006FF980): the
    ///   checked iterator's assertions, of a container that is `this + 8` (0x006FF8F8) and a node the loop leaves before the end.
    /// - the reads of `this + 0x30` and `this + 0x2C` (0x006FF930, 0x006FF955), taken with the loop's flag clear, which ends
    ///   the loop first (0x006FF9C3).
    /// - a node without an entry (0x006FF9A5): `StartAmbient` (0x006FF9E0) inserts each node with the entry it has just made.
    /// - `HasParticipant` (0x007F0930) false for a conversation being deleted (+0x94): `EndEntry` (0x006FF020) takes the entry
    ///   off the map before it deletes its conversation, and the clears an end action asks for wait in `World::bark_clears`
    ///   until the next entry's turn or the next bark made ([`Self::clear_asked`]).
    pub fn ended(&self, live: &[ActiveBark], buckets: &BarkBuckets) -> Vec<usize> {
        let mut ended: Vec<usize> = (0..live.len())
            .filter(|&i| self.takes(live[i].owner, live[i].participants))
            .collect();
        ended.sort_by_key(|&i| (buckets.bucket(live[i].owner), live[i].owner));
        ended
    }
}

/// How many entries a bucket of the ambient manager's map holds before the map takes another bucket: the map's size shifted
/// right by 2 against its bucket count (0x004D5FDD `shr eax, 2`).
const BARK_BUCKET_SIZE: usize = 4;

/// The buckets of the ambient manager's map of entries (`CAmbientDialogManager` +4, a `stdext::hash_map` keyed by the entry's
/// owner, the key its own hash: the insert masks the key itself): its mask (+0x20 of the map) and its count of buckets in use
/// (+0x24), both 1 as the map is made (`_Hash` 0x00749F20 at 0x00749F7B). The map's list, which `Clear` (0x006FF8E0) walks,
/// holds the buckets in ascending order and each bucket's keys ascending (the insert, 0x004D5FD0, walks back from its bucket's
/// end past the greater keys), so the entries' order is by ([`BarkBuckets::bucket`], owner). The manager is made once (`Get`
/// 0x006FEFA0) and nothing takes a bucket back: the erase leaves both, and a load ends the entries one by one.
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
    /// The map's insert (0x004D5FD0, from `StartAmbient` 0x006FF9E0) with `live` entries held before it: with a bucket count
    /// at or under a quarter of them (0x004D5FE8) it takes one more bucket, the mask doubled and one added once it is under
    /// the count (0x004D604F; where the bucket array must grow, 0x004D601B sets the same mask from the array's length, 9 at
    /// first and then the mask and 2), and the entries of the bucket split move to the new one by the new mask.
    pub fn insert(&mut self, live: usize) {
        if self.count as usize <= live / BARK_BUCKET_SIZE {
            if self.mask < self.count {
                self.mask = self.mask * 2 + 1;
            }
            self.count += 1;
        }
    }

    /// The bucket of the entry keyed by `owner` (the insert, 0x004D5FD0): the key under the mask, less the mask's upper half
    /// and one where that bucket is not in use yet.
    pub fn bucket(&self, owner: u32) -> u32 {
        let bucket = owner & self.mask;
        if bucket >= self.count {
            bucket - (self.mask >> 1) - 1
        } else {
            bucket
        }
    }
}

/// Part of `CAmbientDialogManager::Arm`: `CAmbientDialogManager::Arm` (0x006FF190) for the entry of `owner`, made at `started`:
/// - refused while game mode 4 runs and `speaker` is a participant of the dialogue (0x006FF1E4 `GetGameMode`, 0x006FF21E
///   `call IsParticipant`, 0x006FF225 `jz`, 0x006FF227 `xor al, al`), `in_dialogue` being that test;
/// - each other entry (its key not `owner`) that is `speaker`'s ([`bark_of`], 0x006FF305 `call HasParticipant`): one made at
///   our time or later refuses (0x006FF312 `fld [other+0x18]`, 0x006FF315 `fcomp [this+0x18]`, 0x006FF31A `test ah, 5; jp
///   0x006ff227`), an older one is ended (0x006FF32A `call EndEntry(other, 1)`), the ones ended before a refusal staying ended;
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
    let mut stopped = Vec::new();
    for (i, other) in active.iter().enumerate() {
        if other.owner == owner || !bark_of(other.owner, other.participants, speaker) {
            continue;
        }
        if other.started >= started {
            return (Request::Refused, stopped);
        }
        stopped.push(i);
    }
    (if near { Request::Plays } else { Request::Silent }, stopped)
}

/// Whether the controlled creature is within a bark's range of its speaker, in its area (Arm 0x006FF190 at 0x006FF3CD:
/// `GetControlledCreature`, the areas through slot 0xA0 compared, then `|controlled - speaker| <= 35`). The speaker is any
/// object of the game's: the virtual asked at 0x006FF366 is slot 6 (+0x18), `AsObject`, which every `CCObject` answers
/// with itself (a placeable as a creature does) and only the module, an area and their like with none (0x006FF36F: the
/// line answers true, unarmed); the creature's is slot 4.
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

/// The save list of live barks (16530) and its fields: the owner, the speaker, the conversation's name and the strref of the
/// line it is at (`WriteToSave` 0x006FE900, `ReadFromSave` 0x006FED90).
pub const SAVE_AMBIENT_LIST: u32 = 0x4092;
pub const SAVE_AMBIENT_OWNER: u32 = 0x4093;
pub const SAVE_AMBIENT_SPEAKER: u32 = 0x4094;
pub const SAVE_AMBIENT_CONVERSATION: u32 = 0x4095;
pub const SAVE_AMBIENT_LINE: u32 = 0x4096;

/// A bark line's timer with no voice: `CAmbientDialogManager::PlayLine` (0x006FE4A0) stores 7.0 at 0x006FE501.
pub const BARK_SECONDS: f32 = 7.0;
/// A bark line's timer once its voice has started: 2.0, stored at 0x006FE72E. The line then stays as long as the voice
/// sounds (`Update` 0x006FF570: HasVoice, IsVoiceFinished), not by the timer.
pub const VOICED_BARK_SECONDS: f32 = 2.0;

/// How long a bark's line stays before the manager asks its speaker's voice: 2 s where its voice started, 7 s where none did.
pub fn bark_seconds(voiced: bool) -> f32 {
    if voiced { VOICED_BARK_SECONDS } else { BARK_SECONDS }
}

/// A bark under way (`AmbientDialogEntry`, 0x38 bytes, constructor 0x006FE200).
pub struct BarkEntry {
    /// Its owner (+0), the map's key.
    pub(super) owner: u32,
    /// The speaker and listener its last armed line gave it (+4, +8).
    pub(super) speaker: u32,
    pub(super) listener: u32,
    /// Its conversation (+0xC), owned; out of the entry only while one of its lines is played.
    pub(super) conversation: Option<Conversation>,
    /// The line's timer (+0x10).
    pub(super) timer: f32,
    /// When it was made (+0x18, the game's clock), of which `Arm` compares only the order.
    pub(super) started: f64,
    /// The speaker is put back in its pause as the line ends (+0x24).
    pub(super) revert_animation: bool,
    /// The line last armed (+0x28).
    pub(super) line: Option<u32>,
    /// Armed (+0x2C): a line waits for its resources. Paragon reads them synchronously, so an armed line plays at once.
    pub(super) armed: bool,
    /// The line's voice started: the host's answer to `PlayVoice`.
    pub(super) voiced: bool,
}

impl BarkEntry {
    /// `AmbientDialogEntry::AmbientDialogEntry` (0x006FE200), as `StartAmbient` (0x006FF9E0) makes it: keyed by the owner, its
    /// timer 0, no speaker, not reverting, not armed, made at `now`.
    pub(super) fn ambient_dialog_entry(owner: u32, now: f64) -> Self {
        Self {
            owner,
            speaker: OBJECT_INVALID,
            listener: OBJECT_INVALID,
            conversation: None,
            timer: 0.0,
            started: now,
            revert_animation: false,
            line: None,
            armed: false,
            voiced: false,
        }
    }

    pub fn owner(&self) -> u32 {
        self.owner
    }

    /// The speaker of the last line armed, none before one.
    pub fn speaker(&self) -> u32 {
        self.speaker
    }

    /// The line's voice started: the floating text shows a voiced line only with the subtitles at 2 or more (0x006FE4A0).
    pub fn voiced(&self) -> bool {
        self.voiced
    }

    /// The text strref of the conversation's current line (+0x38), as a save keeps it.
    pub fn line_text(&self) -> u32 {
        self.conversation
            .as_ref()
            .and_then(|c| c.current_line().map(|l| c.file().text(l)))
            .unwrap_or(u32::MAX)
    }

    /// The text strref of the line last armed, the one shown.
    pub fn shown_text(&self) -> u32 {
        match (&self.conversation, self.line) {
            (Some(c), Some(line)) => c.file().text(line),
            _ => u32::MAX,
        }
    }

    /// Its conversation's participants (`HasParticipant` 0x007F0930), none while it is out.
    fn participants(&self) -> Vec<u32> {
        self.conversation
            .as_ref()
            .map_or_else(Vec::new, |c| c.participants().ids())
    }
}

/// One saved bark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarkSave {
    pub owner: u32,
    pub speaker: u32,
    pub conversation: String,
    pub line_text: u32,
}

/// A line the host is to play over its speaker (the rest of `CAmbientDialogManager::PlayLine` 0x006FE4A0): its voice (unless
/// the line is NoVOIngame), its floating text and its gesture. The host answers a voice started with
/// [`AmbientDialogs::voice_started`].
#[derive(Clone, Debug, PartialEq)]
pub struct BarkPlay {
    pub owner: u32,
    pub speaker: u32,
    pub text: u32,
    pub voice_bank: String,
    pub no_vo_in_game: bool,
    pub animation: Option<u32>,
    /// Whether the speaker is a creature (`GetCreatureById` at `PlayLine`'s 0x006FE4A0 voice and text block): its voice and
    /// the line's floating text are a creature's alone; a speaker of another kind (a placeable) plays the line's gesture
    /// and holds its 7 seconds with neither.
    pub speaks: bool,
}

/// What the manager tells the host, in the order it happened.
#[derive(Clone, Debug, PartialEq)]
pub enum BarkEvent {
    /// A line armed and played now.
    Play(BarkPlay),
    /// A line's time is up (`Update` 0x006FF570): its floating text removed, and the speaker put back in its pause where the
    /// line reverts (animation 1 at 1.0, -2.0).
    LineOver { owner: u32, revert: Option<u32> },
    /// The entry ended (`EndEntry` 0x006FF020): its text and its voice stopped, the speaker's face at rest at once with
    /// `cancel_fade`.
    Ended { owner: u32, cancel_fade: bool },
}

/// What a running entry does in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarkTick {
    /// Nothing yet.
    Wait,
    /// The entry was armed and is ready: its line plays.
    PlayLine,
    /// The line is over: the walk goes on (`Conversation::Advance(-1)`); the speaker's animation reverted first where the
    /// entry says so.
    Advance { revert: bool },
}

/// One frame of an entry (`Update` 0x006FF570's loop): an armed entry plays its line once ready; a playing one takes `dt`
/// off its timer, and at 0 or below waits while its speaker's voice (`speaker_voice`, `Some(finished)` for a voiced line)
/// has not finished, else its line is over.
pub fn bark_tick(e: &mut BarkEntry, dt: f32, ready: bool, speaker_voice: Option<bool>) -> BarkTick {
    if e.armed {
        return if ready { BarkTick::PlayLine } else { BarkTick::Wait };
    }
    e.timer -= dt;
    if e.timer > 0.0 || speaker_voice == Some(false) {
        return BarkTick::Wait;
    }
    BarkTick::Advance {
        revert: e.revert_animation,
    }
}

/// The end of `CAmbientDialogManager::PlayLine` (0x006FE7CB to 0x006FE808): a bark's line turns its speaker and its listener
/// to each other, each the other's conversation look-at target (`SetLookAtTarget(other, 1)` 0x0069EAA0), only where the two
/// differ and both are creatures. Each is a call on the creature's record of its look-at ([`World::look_at`]), the speaker's
/// first.
pub fn play_line_look_ats(world: &mut World, speaker: u32, listener: u32) {
    if speaker == listener || !is_creature(world, speaker) || !is_creature(world, listener) {
        return;
    }
    for (me, other) in [(speaker, listener), (listener, speaker)] {
        if let Some(look) = world.look_at(me) {
            look.set_conversation_target(Some(other));
        }
    }
}

/// What `EndEntry` (0x006FF020) undoes of [`play_line_look_ats`]: the conversation look-at target cleared on the entry's
/// owner (0x006FF10D) and on its conversation's other party (+0x2C, 0x006FF12E), each where it is a creature.
pub fn end_entry_look_ats(world: &mut World, owner: u32, other: u32) {
    for id in [owner, other] {
        if is_creature(world, id)
            && let Some(look) = world.look_at(id)
        {
            look.set_conversation_target(None);
        }
    }
}

fn is_creature(world: &World, id: u32) -> bool {
    world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
}

/// `ReadFromSave` (0x006FED90) keeps each saved bark as a queued re-making (+0x34); the update takes them with
/// `SwapRemoveAt(0)`: the first, then the last moved into its place, and so on. The order the queue of `n` is taken in.
pub fn restore_order(n: usize) -> Vec<usize> {
    let mut queue: Vec<usize> = (0..n).collect();
    let mut order = Vec::with_capacity(n);
    while !queue.is_empty() {
        order.push(queue.swap_remove(0));
    }
    order
}

/// The bark manager (`CAmbientDialogManager`).
#[derive(Default)]
pub struct AmbientDialogs {
    entries: Vec<BarkEntry>,
    /// The buckets of the map of entries, which give the order `Clear`, `Arm`, the update and the save walk it in.
    buckets: BarkBuckets,
    /// The gate was shut at the last update (+0).
    gate_was_shut: bool,
    /// Barks read from a save, waiting to be made again (+0x34), in the order they are taken.
    saved: Vec<BarkSave>,
    /// What the host is to do, in order.
    events: Vec<BarkEvent>,
}

impl AmbientDialogs {
    /// The entries under way, in the order they were made.
    pub fn entries(&self) -> &[BarkEntry] {
        &self.entries
    }

    pub fn entry(&self, owner: u32) -> Option<&BarkEntry> {
        self.entries.iter().find(|e| e.owner == owner)
    }

    fn entry_mut(&mut self, owner: u32) -> Option<&mut BarkEntry> {
        self.entries.iter_mut().find(|e| e.owner == owner)
    }

    /// What the host is to do since the last call.
    pub fn take_events(&mut self) -> Vec<BarkEvent> {
        std::mem::take(&mut self.events)
    }

    /// The line's voice started (`PlayVoice` succeeded, 0x006FE72E): the line stays 2 seconds and then its voice's length.
    pub fn voice_started(&mut self, owner: u32) {
        if let Some(e) = self.entry_mut(owner) {
            e.timer = VOICED_BARK_SECONDS;
            e.voiced = true;
        }
    }

    /// The owners in the map's order (by bucket, each bucket's keys ascending, [`BarkBuckets`]).
    fn map_order(&self) -> Vec<u32> {
        let mut owners: Vec<u32> = self.entries.iter().map(|e| e.owner).collect();
        owners.sort_by_key(|&o| (self.buckets.bucket(o), o));
        owners
    }

    /// Each entry as `Clear` and `Arm` compare it, in the map's order: its owner, its conversation's participants, when made.
    fn compared(&self) -> Vec<(u32, Vec<u32>, f64)> {
        self.map_order()
            .into_iter()
            .filter_map(|o| self.entry(o).map(|e| (o, e.participants(), e.started)))
            .collect()
    }

    /// `StartAmbient` (0x006FF9E0) for a conversation that has become a bark at `line`: the owner's barks ended (`Clear(owner,
    /// 0, 0)`), a new entry made at the game's clock and put in the map, then the rest of the line played (`PlayLine` from
    /// 0x007F206E). Its answer is not the entry's: a line refused leaves the entry, which the next running update advances.
    /// The sound project's flag (+0x2D) is not held: Paragon reads a line's voice synchronously.
    ///
    /// The clears the world asked for before ([`Self::clear_asked`]) are done first: each is synchronous in the exe
    /// (`ClearAmbientDialogs` 0x006510F0, `BindParticipant`'s at 0x007F1EBA), so none reaches an entry made after it, as a
    /// dialogue's line action clearing the barks before the walk turns the dialogue into one.
    pub fn start_ambient(&mut self, talk: &mut Talk<'_>, conversation: Conversation, line: u32) {
        self.clear_asked(talk);
        let owner = conversation.owner();
        self.clear(talk, BarkClear::of(owner, false));
        self.buckets.insert(self.entries.len());
        self.entries
            .push(BarkEntry::ambient_dialog_entry(owner, talk.world.clock().now));
        let mut conversation = conversation;
        conversation.play_ambient_line(talk, line, self);
        self.put_back(talk, conversation);
    }

    /// A conversation given back to its entry after one of its lines was played; one whose entry ended meanwhile is deleted.
    fn put_back(&mut self, talk: &mut Talk<'_>, conversation: Conversation) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.owner == conversation.owner() && e.conversation.is_none())
        {
            Some(e) => e.conversation = Some(conversation),
            None => conversation.end(talk),
        }
    }

    /// `RequestLine` (0x006FFAA0): the owner's entry asked for the line `line` of `file`, said by `speaker` to `listener`. No
    /// entry, or `Arm` (0x006FF190, [`arm_ambient_dialog`]) refusing it, answers false; the entries `Arm` ended on the way stay
    /// ended (`EndEntry(other, 1)` at 0x006FF32A). Armed, the line plays now ([`Self::play_armed`]); armed or not, true.
    pub(super) fn request_line(
        &mut self,
        talk: &mut Talk<'_>,
        owner: u32,
        speaker: u32,
        listener: u32,
        line: u32,
        l: &FileLine,
        voice_bank: &str,
    ) -> bool {
        let Some(started) = self.entry(owner).map(|e| e.started) else {
            return false;
        };
        let in_dialogue = speaker_in_dialogue(talk.world, speaker);
        let compared = self.compared();
        let active: Vec<ActiveBark> = compared
            .iter()
            .map(|(owner, participants, started)| ActiveBark {
                owner: *owner,
                participants,
                started: *started,
            })
            .collect();
        let near = near_hero(talk.world, speaker);
        let (request, stopped) = arm_ambient_dialog(in_dialogue, speaker, owner, started, &active, near);
        for i in stopped {
            self.end_entry(talk, compared[i].0, true);
        }
        match request {
            Request::Refused => false,
            Request::Silent => true,
            Request::Plays => {
                if let Some(e) = self.entry_mut(owner) {
                    e.speaker = speaker;
                    e.listener = listener;
                    e.line = Some(line);
                    e.armed = true;
                }
                self.play_armed(talk.world, owner, l, voice_bank);
                true
            }
        }
    }

    /// `CAmbientDialogManager::PlayLine` (0x006FE4A0), the entry ready: its timer 7 seconds (0x006FE501), no longer armed, the
    /// line's RevertAnim kept (+0x24, 0x006FE7C8), the host told to play the voice, the text and the gesture, and the speaker
    /// and listener turned to each other.
    fn play_armed(&mut self, world: &mut World, owner: u32, l: &FileLine, voice_bank: &str) {
        let Some(e) = self.entry_mut(owner) else { return };
        e.timer = BARK_SECONDS;
        e.armed = false;
        e.voiced = false;
        e.revert_animation = l.revert_animation;
        let (speaker, listener) = (e.speaker, e.listener);
        let speaks = world.get(speaker).is_some_and(|o| o.kind == ObjectType::Creature);
        self.events.push(BarkEvent::Play(BarkPlay {
            owner,
            speaker,
            speaks,
            text: l.text,
            voice_bank: voice_bank.to_owned(),
            no_vo_in_game: l.no_vo_in_game,
            animation: l.animation,
        }));
        play_line_look_ats(world, speaker, listener);
    }

    /// `EndEntry(owner, cancelFade)` (0x006FF020): the floating text and the voice stopped (the host's), the look-ats of the
    /// owner and its conversation's other party cleared, the entry taken out of the map, then its conversation deleted, so its
    /// end action runs.
    pub fn end_entry(&mut self, talk: &mut Talk<'_>, owner: u32, cancel_fade: bool) {
        let Some(at) = self.entries.iter().position(|e| e.owner == owner) else {
            return;
        };
        let entry = self.entries.remove(at);
        self.events.push(BarkEvent::Ended { owner, cancel_fade });
        let other = entry.conversation.as_ref().map_or(OBJECT_INVALID, Conversation::other);
        end_entry_look_ats(talk.world, owner, other);
        if let Some(conversation) = entry.conversation {
            conversation.end(talk);
        }
    }

    /// `Clear(id, all, cancelFade)` (0x006FF8E0): the entries it takes ([`BarkClear::ended`]) ended in the map's order.
    pub fn clear(&mut self, talk: &mut Talk<'_>, clear: BarkClear) {
        let compared = self.compared();
        let active: Vec<ActiveBark> = compared
            .iter()
            .map(|(owner, participants, started)| ActiveBark {
                owner: *owner,
                participants,
                started: *started,
            })
            .collect();
        let owners: Vec<u32> = clear
            .ended(&active, &self.buckets)
            .into_iter()
            .map(|i| compared[i].0)
            .collect();
        for owner in owners {
            self.end_entry(talk, owner, clear.cancel_fade);
        }
    }

    /// The clears the world asked for (`World::bark_clears`: ClearAmbientDialogs, an object destroyed, a creature taken out of
    /// its area, a cut's first bind of a participant), each in turn, paused or not: `Clear` is its callers', not the update's.
    pub fn clear_asked(&mut self, talk: &mut Talk<'_>) {
        for clear in std::mem::take(&mut talk.world.bark_clears) {
            self.clear(talk, clear);
        }
    }

    /// `CAmbientDialogManager::Update` (0x006FF570). The gate is "not paused, and a mode whose barks run" (explore and combat:
    /// their slot 21). Shut, the first such update zeroes every entry's timer (`ResetEntryTimers` 0x006FE8A0) and nothing
    /// runs. Open, each entry still present, in the map's order, has its frame ([`bark_tick`]); a line over is told to the host,
    /// then `Advance(-1)` takes the first available reply and its first available NPC child is played; a walk that ends ends
    /// the entry (`EndEntry(owner, 0)`). Then the barks read from a save are made again. `voice_done` answers, for an entry's
    /// owner, whether its line's voice has finished (none for a line without one).
    pub fn update(&mut self, talk: &mut Talk<'_>, dt: f32, voice_done: &dyn Fn(u32) -> Option<bool>) {
        let running = !talk.world.paused() && talk.world.game_mode_controller().mode().ambient_barks();
        if !running {
            if !std::mem::replace(&mut self.gate_was_shut, true) {
                self.entries.iter_mut().for_each(|e| e.timer = 0.0);
            }
            return;
        }
        self.gate_was_shut = false;
        for owner in self.map_order() {
            let voice = voice_done(owner);
            let Some(e) = self.entry_mut(owner) else { continue };
            let revert = match bark_tick(e, dt, true, voice) {
                BarkTick::Advance { revert } => revert,
                BarkTick::Wait | BarkTick::PlayLine => continue,
            };
            let speaker = e.speaker;
            let Some(mut conversation) = e.conversation.take() else {
                continue;
            };
            self.events.push(BarkEvent::LineOver {
                owner,
                revert: revert.then_some(speaker),
            });
            let played = match conversation.advance(talk, None) {
                Some(next) => conversation.play(talk, next, None, self),
                None => Played::Ends,
            };
            self.put_back(talk, conversation);
            if played == Played::Ends {
                self.end_entry(talk, owner, false);
            }
            // What this entry's actions asked to clear, done before the next entry runs, as the exe's synchronous `Clear`.
            self.clear_asked(talk);
        }
        self.remake_saved(talk);
    }

    /// The barks read from a save made again (`Update` 0x006FF570, its tail): each conversation opened for the saved owner
    /// with the saved speaker as its other party (`Open(owner, speaker, name)` 0x006FF865), started at the line of the saved
    /// text (+0x40), and its start line played, which makes it a bark. Waits while an owner is not in the world yet.
    fn remake_saved(&mut self, talk: &mut Talk<'_>) {
        if self.saved.is_empty() || self.saved.iter().any(|b| talk.world.get(b.owner).is_none()) {
            return;
        }
        for saved in std::mem::take(&mut self.saved) {
            let Some(file) = talk.files.open(&saved.conversation) else {
                continue;
            };
            let mut conversation = Conversation::open(file, saved.owner, saved.speaker);
            conversation.start_at_text(saved.line_text);
            if let Played::BecameBark { line } = conversation.play_start_line(talk, None, self) {
                self.start_ambient(talk, conversation, line);
            }
        }
    }

    /// `WriteToSave` (0x006FE900): each entry, in the map's order, as its owner, speaker, conversation name and current line's
    /// text strref (list 16530).
    pub fn write_to_save(&self) -> Vec<BarkSave> {
        self.map_order()
            .into_iter()
            .filter_map(|o| self.entry(o))
            .map(|e| BarkSave {
                owner: e.owner,
                speaker: e.speaker,
                conversation: e
                    .conversation
                    .as_ref()
                    .map_or_else(String::new, |c| c.file().name.clone()),
                line_text: e.line_text(),
            })
            .collect()
    }

    /// `ReadFromSave` (0x006FED90): the barks of the save queued to be made again, in the order the update takes them
    /// ([`restore_order`]). The barks under way are let go with the world they ran in, their end actions not run (the load's
    /// `Clear`, `ResetWorldForLoad` 0x006C5E40, runs them on the world being replaced, which Paragon no longer holds).
    pub fn read_from_save(&mut self, saved: &[BarkSave]) {
        for e in std::mem::take(&mut self.entries) {
            self.events.push(BarkEvent::Ended {
                owner: e.owner,
                cancel_fade: false,
            });
        }
        self.saved = restore_order(saved.len())
            .into_iter()
            .map(|i| saved[i].clone())
            .collect();
    }
}

/// `Arm`'s first refusal (0x006FF1E4 to 0x006FF225): the game mode is 4, not finished (its `IsFinished`,
/// [`World::mode_finished`]), and `GameModeDialog::IsParticipant` (0x0068CC30, [`World::is_participant`]) names the speaker.
pub fn speaker_in_dialogue(world: &World, speaker: u32) -> bool {
    world.game_mode_controller().mode() == crate::gui::GameMode::Dialog
        && !world.mode_finished()
        && world.is_participant(speaker)
}
