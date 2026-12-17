//! One conversation being played: the walk through its file's tree, who takes part, and what its end does.
//!
//! The exe's `Conversation` (0xA0 bytes, constructor 0x007F1850) is the same object whether it is shown as a dialogue
//! in game mode 4 or played as a bark beside the game; one byte (+0x35, [`Kind`]) says which, and a dialogue becomes a
//! bark the moment it reaches an ambient line. Its holder is always exactly one: the request, then the dialogue mode
//! ([`crate::conversation::dialogue_mode`]), or a bark's entry ([`crate::conversation::ambient`]).
//!
//! What happens, in order:
//! 1. **Start** ([`Conversation::start`], `Start` 0x007F2210, inside the game mode controller's take of the request):
//!    the starting list is tried in file order until a line is available; a line that will not show is passed over on
//!    the spot (marked, its action run, its replies searched, the walk going on through the first available empty
//!    reply), and the first line that will show becomes the start line. The start is refused where none is found or the
//!    start line is ambient.
//! 2. **The start line** ([`Conversation::play_start_line`], `PlayStartLine` 0x007F2370): the party's leader becomes
//!    the player's side, the owner and the player become participants, and the start line is played.
//! 3. **A line** ([`Conversation::play`], `PlayLine` 0x007F1EF0): its switches of phase 0, its speaker added; an
//!    ambient line turns a dialogue into a bark and is asked of the bark manager; any other is shown by the dialogue
//!    mode, or passed over (Skip, or neither text nor cut) and the walk goes on by itself through `OfferReplies` and
//!    `Advance`. Then the tail: marked seen, made the current line, its action run.
//! 4. **A reply** ([`Conversation::advance`], `Advance` 0x007F1910): the current line's switches of phase 1, the reply
//!    marked and its action run, then its first available NPC child played. A bark takes its first available reply by
//!    itself.
//! 5. **The end** ([`Conversation::end`], `~Conversation` 0x007F0F50): its end action runs once, every participant is
//!    given back, and a dialogue's mode is left.

mod playback;
mod teardown;

pub use playback::{Answer, ReplyOffer, advance, start_line_of_text};
pub use teardown::{abort_conversation, conversation_end_look_ats, speaker_name_strref};

use super::ambient::AmbientDialogs;
use super::file::ConversationFile;
use super::line_rules::{Spoken, first_available};
use super::participants::Participants;
use super::{Files, Scripts, tags};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use std::sync::Arc;

/// What every step of a walk runs with: the world, the scripts and plots, and the install's conversations and talk
/// tables.
pub struct Talk<'a> {
    pub world: &'a mut World,
    pub scripts: &'a mut dyn Scripts,
    pub files: &'a dyn Files,
}

/// How a conversation is played (`Conversation` +0x35).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Shown in game mode 4: one line on screen, the player's replies.
    Dialogue,
    /// A bark: floating text and voice over the speaker, the walk going on by itself. A dialogue becomes one at its
    /// first ambient line, and never the reverse.
    Bark,
}

/// What playing a line came to: `PlayLine`'s answer, and the one case its caller must act on, the conversation turned
/// into a bark (the mode lets it go and the bark manager takes it, `StartAmbient` 0x006FF9E0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Played {
    /// True: the line was shown, or passed over and the walk went on to one shown.
    GoesOn,
    /// False: the conversation ends here.
    Ends,
    /// The line is ambient and the conversation was a dialogue: it is a bark now, and the line's rest
    /// ([`Conversation::play_ambient_line`]) is the bark manager's to run once it holds it.
    BecameBark { line: u32 },
}

/// One conversation being played.
pub struct Conversation {
    file: Arc<ConversationFile>,
    /// The owner (+0x28): OBJECT_SELF of every condition and action, the speaker of a line whose tag finds no one.
    owner: u32,
    /// The other party `Open` was given (+0x2C): BeginConversation's initiator, none for a slideshow's; the listener of
    /// a line whose tag finds no one.
    other: u32,
    /// The player's side (+0x30): the party's leader as the start line plays; none once a bark.
    player: u32,
    /// The current line (+0x38): the last NPC line played or passed over.
    current: Option<u32>,
    /// The start line (+0x3C): the first line that will show, found by [`Self::start`].
    start: Option<u32>,
    /// What the walk has said: the once-a-conversation lines used (+0x60) and the lines passed over in a row (+0x90).
    spoken: Spoken,
    kind: Kind,
    /// Dialogue mode's `BeginConversation` has run for it (+0x34, `BeginOnce` 0x007EED30): at its first shown line.
    begun: bool,
    /// Who takes part (+0x70).
    participants: Participants,
    /// Its participants are the dialogue mode's: the mode holds it as its active conversation (+0x1C8), whose
    /// participants `GameModeDialog::IsParticipant` (0x0068CC30) names, so frozen (`World::frozen`). A request not yet
    /// entered and a bark freeze no one.
    freezes: bool,
    /// The camera turn offset each line's cut is handed (+0x80), zero from the constructor.
    camera_offset: Vec3,
}

impl Conversation {
    /// Part of `Conversation::Open` (0x007EF310) of a file found: its owner and other party stored, nothing walked yet.
    pub fn open(file: Arc<ConversationFile>, owner: u32, other: u32) -> Self {
        Self {
            file,
            owner,
            other,
            player: OBJECT_INVALID,
            current: None,
            start: None,
            spoken: Spoken::default(),
            kind: Kind::Dialogue,
            begun: false,
            participants: Participants::default(),
            freezes: false,
            camera_offset: Vec3::ZERO,
        }
    }

    pub fn file(&self) -> &ConversationFile {
        &self.file
    }

    pub fn owner(&self) -> u32 {
        self.owner
    }

    pub fn other(&self) -> u32 {
        self.other
    }

    /// The player's side (+0x30), none before the start line and once a bark.
    pub fn player(&self) -> u32 {
        self.player
    }

    /// The last NPC line played or passed over (+0x38).
    pub fn current_line(&self) -> Option<u32> {
        self.current
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Dialogue mode's `BeginConversation` has run for it (+0x34).
    pub fn begun(&self) -> bool {
        self.begun
    }

    pub fn participants(&self) -> &Participants {
        &self.participants
    }

    /// The participants a line's cut binds and lets go (the cutscene's `BindParticipant`, `MarkParticipantForRemoval`).
    pub fn participants_mut(&mut self) -> &mut Participants {
        &mut self.participants
    }

    pub fn camera_offset(&self) -> Vec3 {
        self.camera_offset
    }

    pub fn set_camera_offset(&mut self, offset: Vec3) {
        self.camera_offset = offset;
    }

    /// The speaker of a line of this conversation (`LineSpeaker` 0x007F0210).
    pub fn speaker_of(&self, world: &World, line: u32) -> u32 {
        tags::speaker_of(
            world,
            self.owner,
            self.file.line(line).map_or("", |l| l.speaker.as_str()),
        )
    }

    /// The listener of a line (`LineListener` 0x007F02F0).
    pub fn listener_of(&self, world: &World, line: u32) -> u32 {
        tags::listener_of(
            world,
            self.owner,
            self.file.line(line).map_or("", |l| l.listener.as_str()),
            self.other,
        )
    }

    /// `Start` (0x007F2210) with no start strref (+0x40 -1): `FirstAvailableStart` (0x007F14D0), then `PlayLine`
    /// (0x007F1EF0) with no start line yet ([`Self::play`]), which keeps the first line that will show as the start
    /// line and walks on past those passed over before it; true where a start line was found and it is not ambient,
    /// which is the dialogue mode's acceptance. None is found where none is available, a passed-over line's action
    /// cannot run, or the walk stops at a line passed over that offers worded replies (`OfferReplies` keeps them, shows
    /// nothing before dialogue mode is begun, and +0x3C stays -1).
    pub(super) fn start(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs) -> bool {
        let first = first_available(
            talk.world,
            talk.scripts,
            self.owner,
            &self.file.lines,
            &self.file.starts,
            false,
            &self.spoken,
        );
        if let Some(first) = first {
            self.play(talk, first, None, barks);
        }
        self.start_accepted()
    }

    /// `Start` with a start strref (+0x40), as the bark manager sets it for a bark read from a save (`Update`
    /// 0x006FF570): the first line of the list whose text strref is it, a player's line or an NPC's alike, becomes the
    /// start line.
    pub(super) fn start_at_text(&mut self, strref: u32) -> bool {
        self.start = start_line_of_text(self.file.lines.iter().map(|l| l.as_ref().map(|l| l.text)), strref);
        self.start_accepted()
    }

    /// A start line given, its conditions not asked (the remote control's way to open a conversation deep in its tree):
    /// accepted unless it is ambient, as `Start` answers.
    pub(super) fn start_at(&mut self, line: u32) -> bool {
        self.start = Some(line);
        self.start_accepted()
    }

    /// `Start`'s answer: a start line found and not ambient, the dialogue mode's acceptance.
    fn start_accepted(&self) -> bool {
        self.start
            .is_some_and(|line| !self.file.line(line).is_some_and(|l| l.ambient))
    }

    /// The start line [`Self::start`] found, if any.
    #[cfg(test)]
    pub fn start_line(&self) -> Option<u32> {
        self.start
    }

    /// What the walk has said: the once-a-conversation lines used and the lines passed over in a row.
    #[cfg(test)]
    pub(super) fn spoken_mut(&mut self) -> &mut Spoken {
        &mut self.spoken
    }
}
