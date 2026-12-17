//! Bark entries, playback events, per-frame ticking, look-at helpers, and save restore order.

use crate::conversation::walk::Conversation;
use crate::game::combat::is_creature;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// A bark line's timer with no voice: `CAmbientDialogManager::PlayLine` (0x006FE4A0) stores 7.0 at 0x006FE501.
pub const BARK_SECONDS: f32 = 7.0;
/// A bark line's timer once its voice has started: 2.0, stored at 0x006FE72E. The line then stays as long as the voice
/// sounds (`Update` 0x006FF570: HasVoice, IsVoiceFinished), not by the timer.
pub const VOICED_BARK_SECONDS: f32 = 2.0;

/// A bark under way (`AmbientDialogEntry`, 0x38 bytes, constructor 0x006FE200).
pub struct BarkEntry {
    /// Its owner (+0), the map's key.
    pub(in crate::conversation) owner: u32,
    /// The speaker and listener its last armed line gave it (+4, +8).
    pub(in crate::conversation) speaker: u32,
    pub(in crate::conversation) listener: u32,
    /// Its conversation (+0xC), owned; out of the entry only while one of its lines is played.
    pub(in crate::conversation) conversation: Option<Conversation>,
    /// The line's timer (+0x10).
    pub(in crate::conversation) timer: f32,
    /// When it was made (+0x18, the game's clock), of which `Arm` compares only the order.
    pub(in crate::conversation) started: f64,
    /// The speaker is put back in its pause as the line ends (+0x24).
    pub(in crate::conversation) revert_animation: bool,
    /// The line last armed (+0x28). Its armed byte (+0x2C: a line waits for its resources) is not held: Paragon reads
    /// them synchronously, so an armed line plays at once, in the call that arms it (`RequestLine` 0x006FFAA0).
    pub(in crate::conversation) line: Option<u32>,
    /// The line's voice started: the host's answer to `PlayVoice`.
    pub(in crate::conversation) voiced: bool,
}

impl BarkEntry {
    /// `AmbientDialogEntry::AmbientDialogEntry` (0x006FE200), as `StartAmbient` (0x006FF9E0) makes it: keyed by the
    /// owner, its timer 0, no speaker, not reverting, made at `now`.
    pub(in crate::conversation) fn ambient_dialog_entry(owner: u32, now: f64) -> Self {
        Self {
            owner,
            speaker: OBJECT_INVALID,
            listener: OBJECT_INVALID,
            conversation: None,
            timer: 0.0,
            started: now,
            revert_animation: false,
            line: None,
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

    /// The line's voice started: the floating text shows a voiced line only with the subtitles at 2 or more
    /// (0x006FE4A0).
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

    /// Whether this entry is owned by `id` or its conversation currently has `id` as a participant (`HasParticipant`
    /// 0x007F0930). Checks `owner == id` first to avoid querying participants when possible.
    pub(super) fn involves(&self, id: u32) -> bool {
        self.owner == id
            || self
                .conversation
                .as_ref()
                .is_some_and(|c| c.participants().contains(id))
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

/// A line the host is to play over its speaker (the rest of `CAmbientDialogManager::PlayLine` 0x006FE4A0): its voice
/// (unless the line is NoVOIngame), its floating text and its gesture. The host answers a voice started with
/// [`super::AmbientDialogs::voice_started`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarkPlay {
    pub owner: u32,
    pub speaker: u32,
    pub text: u32,
    pub inline_text: Option<String>,
    pub voice_bank: String,
    pub no_vo_in_game: bool,
    pub animation: Option<u32>,
    /// Whether the speaker is a creature (`GetCreatureById` at `PlayLine`'s 0x006FE4A0 voice and text block): its voice
    /// and the line's floating text are a creature's alone; a speaker of another kind (a placeable) plays the line's
    /// gesture and holds its 7 seconds with neither.
    pub speaks: bool,
}

/// What the manager tells the host, in the order it happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarkEvent {
    /// A line armed and played now.
    Play(BarkPlay),
    /// A line's time is up (`Update` 0x006FF570): its floating text removed, and the speaker put back in its pause
    /// where the line reverts (animation 1 at 1.0, -2.0).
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
    /// The line is over: the walk goes on (`Conversation::Advance(-1)`); the speaker's animation reverted first where
    /// the entry says so.
    Advance { revert: bool },
}

/// One frame of an entry (`Update` 0x006FF570's loop): a playing one takes `dt` off its timer, and at 0 or below waits
/// while its speaker's voice (`speaker_voice`, `Some(finished)` for a voiced line) has not finished, else its line is
/// over. The loop's branch for an armed entry, its line played once its resources are ready, is never taken: a line is
/// played in the call that arms it ([`super::AmbientDialogs::request_line`]).
pub fn bark_tick(e: &mut BarkEntry, dt: f32, speaker_voice: Option<bool>) -> BarkTick {
    e.timer -= dt;
    if e.timer > 0.0 || speaker_voice == Some(false) {
        return BarkTick::Wait;
    }
    BarkTick::Advance {
        revert: e.revert_animation,
    }
}

/// The end of `CAmbientDialogManager::PlayLine` (0x006FE7CB to 0x006FE808): a bark's line turns its speaker and its
/// listener to each other, each the other's conversation look-at target (`SetLookAtTarget(other, 1)` 0x0069EAA0), only
/// where the two differ and both are creatures. Each is a call on the creature's record of its look-at
/// ([`World::look_at`]), the speaker's first.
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

/// What `EndEntry` (0x006FF020) undoes of [`play_line_look_ats`]: the conversation look-at target cleared on the
/// entry's owner (0x006FF10D) and on its conversation's other party (+0x2C, 0x006FF12E), each where it is a creature.
pub fn end_entry_look_ats(world: &mut World, owner: u32, other: u32) {
    for id in [owner, other] {
        if is_creature(world, id)
            && let Some(look) = world.look_at(id)
        {
            look.set_conversation_target(None);
        }
    }
}

/// Part of `ReadFromSave` (0x006FED90) keeps each saved bark as a queued re-making (+0x34); the update takes them with
/// `SwapRemoveAt(0)`: the first, then the last moved into its place, and so on. The order the queue of `n` is taken in.
pub fn restore_order(n: usize) -> Vec<usize> {
    let mut queue: Vec<usize> = (0..n).collect();
    let mut order = Vec::with_capacity(n);
    while !queue.is_empty() {
        order.push(queue.swap_remove(0));
    }
    order
}
