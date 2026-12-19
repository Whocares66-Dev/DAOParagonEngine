//! The dialogue: game mode 4, everything that exists only while a conversation is on screen.
//!
//! The exe's `GameModeDialog` (one instance, made by `GameModeController::Initialize` 0x00641870) holds the active
//! conversation and the line on screen: which line is shown and who speaks it, its timer, the replies offered, the
//! reply queued, the input lockout, the skip's face fade. [`DialogueMode`] is that object; its [`Screen`] is all of it
//! but the conversation, which the conversation's walk ([`crate::conversation::walk`]) calls back into as it shows a
//! line.
//!
//! What happens, in order:
//! 1. **The request taken** ([`DialogueMode::accept`], `GameModeDialog::AcceptData` 0x0068FDA0 inside the controller's
//!    take, through [`DialogueHost`]): the file opened, the start probed. Refused (no start line, or an ambient one),
//!    the start line is played there, so an ambient one becomes a bark, and the mode is not entered; the conversation
//!    is not deleted, so its end action does not run (0x0068FE22, 0x00640DDC). Accepted, the switch enters the mode and
//!    its enter plays the start line ([`DialogueMode::enter`], `GameModeDialog::Enter` 0x0068FE40).
//! 2. **Each line shown** ([`show_line`], `ShowLine` 0x0068E250): the journal's line, and for a line with no cut the
//!    speaker and the camera partner made participants and the module told event 86; the host plays the voice and
//!    reports its length, from which the line's timer runs.
//! 3. **Each frame** ([`DialogueMode::update`], `Update` 0x0068DDD0), in the exe's order: a queued reply taken; the
//!    lockout run down; a lone continue queued once the voice has finished; the timer run down, the replies offered
//!    at 0.
//! 4. **A reply** ([`DialogueMode::select`] and [`DialogueMode::skip`], the two messages): queued for the next update,
//!    which takes it (`TakeReply` 0x0068D8F0): journalled, then the walk's `Advance` and the next line played.
//! 5. **The end** ([`DialogueMode::close`]): the mode marked finished, the conversation held until the controller's
//!    next update leaves the mode, whose leave deletes it ([`DialogueMode::leave`]: its end action, its participants
//!    given back). A dialogue that reaches an ambient line is handed to the bark manager instead, the mode finished
//!    without the end action ([`DialogueMode::hand_to_barks`]).

mod host;
mod responses;
mod screen;

pub use host::DialogueHost;
pub use responses::{
    RESPONSE_SELECTION_METHOD, RESPONSE_SELECTION_OBJECT, Reply, SelectReplyError, SkipDialog, VoiceNow,
};
pub(super) use screen::{begin_conversation, show_line};

use super::ambient::AmbientDialogs;
use super::file::ConversationFile;
use super::walk::{Conversation, Played, StartAt, Talk};
use super::{Files, Scripts};
use crate::game_modes::staging::{CancelFade, EntryStep, LineTimer, Lockout};
use crate::gui::ConversationRequest;
use crate::world::World;

/// Identifies one ShowLine call, including consecutive visits to the same file and line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinePresentation(u64);

#[derive(Debug, Default, PartialEq, Eq)]
enum LineCut {
    #[default]
    Ordinary,
    Pending,
    Playing {
        play_until_vo: bool,
    },
}

/// The dialogue mode's line on screen: `GameModeDialog`'s fields but its conversation.
#[derive(Debug, Default)]
pub struct Screen {
    /// Forced (+0x20D): a slideshow's conversation, each line a picture and its text, nothing staged.
    forced: bool,
    /// The line shown (+0x174) and its speaker (+0x16C).
    shown: Option<u32>,
    /// The movie's NPCLine, independent of the shown DLG node. A cut can set it several times.
    npc_text: (u32, Option<String>),
    /// Display tag for the current text. The actor speaking in a cut can differ from the DLG speaker.
    npc_speaker: Option<String>,
    presentation: LinePresentation,
    cut: LineCut,
    /// The NPC line last played (+0x2C0), shown or passed over: `PlayLine`'s tail writes it for every line of a
    /// dialogue (0x007F2197), and the offers of a Skip (0x0068DCE4), a finished cut (0x0068DE90) and the timer
    /// (0x0068E209) are of its replies. After a shown line's continue walks through lines passed over, it is the last
    /// of them, whose replies are the ones on offer.
    npc_line: Option<u32>,
    speaker: u32,
    /// A line shown that the host has not yet voiced: it plays the voice and the gesture.
    unvoiced: bool,
    /// The line shown with no cut puts its speaker back in its pause once a reply is taken (+0x2C8, `ShowLine`'s
    /// `GetRevertAnim` 0x0068E973 area).
    revert: bool,
    /// The replies offered, in the order shown (+0x1A4).
    replies: Vec<Reply>,
    /// Whether an empty continue shows "(Continue.)" and waits for its click (+0x1B4, set by `ShowResponses`
    /// 0x00690B70 and cleared by `ResetConversationState` 0x0068F420).
    continue_waits_for_click: bool,
    /// The line's timer (+0x2C4).
    timer: LineTimer,
    /// The line's length is the host's to write (`ShowLine` writes it from `GetVoiceLength` 0x0068E959 or the cut's run
    /// time 0x0068E5FF, in the call; Paragon's host knows them once it has played the voice or made the cut): until
    /// then the timer is not run down.
    timer_pending: bool,
    /// A reply queued for the next update (+0x254): an index into the replies.
    queued: Option<usize>,
    /// The input lockout (+0x258): select and skip do nothing while it runs.
    lockout: Lockout,
    /// The skip's face fade (+0x2C9): a voice stopped now has its speaker's face reset at once.
    cancel_fade: CancelFade,
    /// The line has a voice (the movie's `HasVO`); the voice's speaker; when it ends (pending until it begins, none
    /// without one or for a line cut's until its speak-line action has started); and whether it has finished with
    /// replies other than a lone continue (the movie told each such frame, 0x0068CC60). The host's answers to
    /// `AnimBase`'s voice questions.
    has_voice: bool,
    voice_speaker: Option<u32>,
    voice_until: Option<f32>,
    voice_over: bool,
    /// A finished line cut asked for its lone empty reply to be taken (0x0068DED1).
    continue_now: bool,
    /// What `BeginConversation` (0x006913E0) asks of the creatures that the world cannot do itself, for the host.
    entry_acts: Vec<(u32, EntryStep)>,
}

/// The dialogue mode: its active conversation and its screen.
#[derive(Default)]
pub struct DialogueMode {
    /// The active conversation (+0x1C8).
    conversation: Option<Conversation>,
    /// The conversation `AcceptData` (0x0068FDA0) took and the enter has not yet made the active one (the mode's
    /// `pendingConversation`, moved by `Enter` 0x0068FE40), with its force byte.
    accepted: Option<(Conversation, bool)>,
    /// The conversation that ended and that the mode holds until its leave deletes it (`GameModeDialog::Leave`
    /// 0x006910D0): off the screen, its participants still frozen, its end action not yet run.
    ended: Option<Conversation>,
    screen: Screen,
}

impl DialogueMode {
    /// Whether a conversation is on screen.
    pub fn is_playing(&self) -> bool {
        self.conversation.is_some()
    }

    /// Whether the mode holds a conversation: on screen, or ended and waiting for the mode's leave.
    pub fn holds_conversation(&self) -> bool {
        self.conversation.is_some() || self.ended.is_some()
    }

    pub fn conversation(&self) -> Option<&Conversation> {
        self.conversation.as_ref()
    }

    pub fn conversation_mut(&mut self) -> Option<&mut Conversation> {
        self.conversation.as_mut()
    }

    /// The active conversation's file.
    pub fn file(&self) -> Option<&ConversationFile> {
        self.conversation.as_ref().map(Conversation::file)
    }

    /// `AcceptData` (0x0068FDA0), asked by the controller's take before the old mode is left: the file opened
    /// (`GameModeDialogData::Create` 0x0068CEE0, `Open` 0x007EF310), the start probed (`Conversation::Start`
    /// 0x007F2210, or the line `open_at` names, the remote control's), and then:
    /// - refused and not forced: the start line played where there is one, so an ambient start line becomes a bark
    ///   (`PlayStartLine` 0x007F2370 from 0x0068FDF1); then the mode's state reset (`ResetConversationState` at
    ///   0x0068FDF8), so the owner a dialogue that ended and waits for its leave still holds is dropped and that
    ///   dialogue's abort at its delete resumes no one's effects; the conversation is not deleted, so its end action
    ///   does not run (0x0068FE22, the parcel alone freed at 0x00640DDC); the take drops the request;
    /// - accepted, or forced (a slideshow's, 0x0068FDE3): held for the mode's enter ([`Self::enter`]).
    ///
    /// Answers whether the request was accepted.
    pub fn accept(
        &mut self,
        talk: &mut Talk<'_>,
        barks: &mut AmbientDialogs,
        request: ConversationRequest,
        open_at: Option<u32>,
    ) -> bool {
        let Some(file) = talk.files.open(&request.file) else {
            return false;
        };
        let mut conversation = Conversation::open(file, request.owner, request.other);
        let accepted = conversation.start(talk, barks, open_at.map_or(StartAt::FirstAvailable, StartAt::Line));
        if !accepted && !request.forced {
            if let Played::BecameBark { line } = conversation.play_start_line(talk, None, barks) {
                barks.start_ambient(talk, conversation, line);
            }
            talk.world.mode_states_mut().dialog.owner = None;
            return false;
        }
        self.accepted = Some((conversation, request.forced));
        true
    }

    /// Part of `Enter` (0x0068FE40), the conversation's part, the mode already 4: the accepted conversation made the
    /// active one, its participants from now frozen, and its start line played (`PlayStartLine` at 0x0068FE81); a start
    /// line that does not play resets the mode's state (`ResetConversationState` at 0x0068FE8D: its owner none) and
    /// finishes the mode (0x0068FEB2), and the leave at the next update deletes the conversation.
    pub fn enter(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs) {
        let Some((mut conversation, forced)) = self.accepted.take() else {
            return;
        };
        self.screen.forced = forced;
        self.screen.reset();
        self.screen.cancel_fade.enter();
        conversation.freeze_participants(talk.world);
        self.conversation = Some(conversation);
        let played = self.play_and_settle(talk, barks, |conversation, talk, screen, barks| {
            conversation.play_start_line(talk, Some(screen), barks)
        });
        if played == Some(Played::Ends) {
            talk.world.mode_states_mut().dialog.owner = None;
        }
    }

    /// A walk step played on the active conversation, then what it came to: going on, ended (the mode finished, the
    /// conversation held for its leave), or turned into a bark (handed to the bark manager). Answers what the step
    /// played, none where the mode held no conversation.
    fn play_and_settle(
        &mut self,
        talk: &mut Talk<'_>,
        barks: &mut AmbientDialogs,
        step: impl FnOnce(&mut Conversation, &mut Talk<'_>, &mut Screen, &mut AmbientDialogs) -> Played,
    ) -> Option<Played> {
        let conversation = self.conversation.as_mut()?;
        let played = step(conversation, talk, &mut self.screen, barks);
        match played {
            Played::GoesOn => {}
            Played::Ends => self.close(talk),
            Played::BecameBark { line } => self.hand_to_barks(talk, barks, line),
        }
        Some(played)
    }

    /// The dialogue reached an ambient line: `GameModeDialog::EndConversation` (0x0068F640, from
    /// `LeaveDialogueMode(true)` 0x007EED70) lets the conversation go without deleting it (finished, the state reset:
    /// the mode's owner none, `ResetConversationState` at 0x0068F676), and the bark manager takes it (`StartAmbient`
    /// 0x006FF9E0), playing the rest of the line. The mode is left at the next update with no conversation to delete,
    /// so no end action runs. The conversation keeps its begun byte (+0x34), so its delete as a bark aborts the mode
    /// ([`Conversation::end`]).
    pub fn hand_to_barks(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs, line: u32) {
        let Some(conversation) = self.conversation.take() else {
            return;
        };
        self.screen.reset();
        talk.world.mode_states_mut().dialog.owner = None;
        talk.world.mark_dialogue_finished();
        barks.start_ambient(talk, conversation, line);
    }

    /// The dialogue gone: `GameModeDialog::MarkFinished` (0x0068D810). The conversation leaves the screen and the mode
    /// holds it until the controller's next update (0x00641F9A) leaves the mode, whose leave (`GameModeDialog::Leave`
    /// 0x006910D0) deletes it ([`Self::leave`]: `~Conversation` 0x007F0F50, its end action, its participants given
    /// back) after the hostiles' reactivation and before the next mode's enter and its event 60. A conversation the
    /// mode no longer holds as mode 4 (a screen took the mode) is deleted now.
    pub fn close(&mut self, talk: &mut Talk<'_>) {
        let Some(conversation) = self.conversation.take() else {
            return;
        };
        self.screen.reset();
        if talk.world.mark_dialogue_finished() {
            self.ended = Some(conversation);
        } else {
            conversation.end(talk);
        }
    }

    /// Part of the dialogue mode's leave deleting its conversation (`GameModeDialog::Leave` 0x006910D0: whatever +0x1C8
    /// holds, tested at 0x006912A6 and deleted by `~Conversation` 0x007F0F50 at 0x006912D0), as the controller's switch
    /// calls it
    /// ([`FrameHost::delete_conversation`](crate::game_modes::game_mode_controller::FrameHost::delete_conversation)),
    /// its end action run: the conversation that ended, or one still on screen that a bark's abort finished
    /// ([`super::walk::abort_conversation`]); nothing where the mode holds none (a conversation handed to the barks).
    pub fn leave(&mut self, talk: &mut Talk<'_>) {
        if let Some(conversation) = self.ended.take().or_else(|| self.conversation.take()) {
            conversation.end(talk);
        }
    }

    /// A conversation let go with the world it plays in (the start menu's start-over): its participants given back and
    /// no end action run; one that had ended and waits for the leave is deleted with its end action. No mode is
    /// switched: the world is about to be made again. A load never meets one: it is a request the controller takes only
    /// once the dialogue mode has finished and its leave deleted the conversation.
    pub fn stop(&mut self, world: &mut World, scripts: &mut dyn Scripts, files: &dyn Files) {
        let mut talk = Talk { world, scripts, files };
        if let Some(mut conversation) = self.conversation.take() {
            self.screen.reset();
            conversation.let_go(&mut talk);
        } else if let Some(conversation) = self.ended.take() {
            conversation.end(&mut talk);
        }
    }
}
