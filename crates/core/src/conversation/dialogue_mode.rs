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

use super::ambient::AmbientDialogs;
use super::file::ConversationFile;
use super::line_rules::{NO_REPLY, continue_waits_for_click};
use super::walk::{Conversation, Played, Talk, speaker_name_strref};
use super::{Files, Scripts};
use crate::game::combat::is_creature;
use crate::game_modes::game_mode_controller::FrameHost;
use crate::game_modes::staging::{self, CancelFade, EntryStep, LineTimer, Lockout, VoiceEnd};
use crate::gui::ConversationRequest;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// The object of the call a reply chosen makes into the conversation movie: `Conversation.HandleResponseSelection` (the
/// wide string at 0x00B0E0E8, pushed at 0x0068D168).
pub const RESPONSE_SELECTION_OBJECT: &str = "Conversation";
pub const RESPONSE_SELECTION_METHOD: &str = "HandleResponseSelection";

/// A reply on offer (`GameModeDialog` +0x1A4, the exe's vector of line indices with -1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// A reply line of the file.
    Line(u32),
    /// The continue with no reply behind it (-1): a shown line with no available reply.
    Continue,
}

impl Reply {
    /// The reply from the exe's vector entry.
    pub fn of(index: u32) -> Self {
        if index == NO_REPLY {
            Self::Continue
        } else {
            Self::Line(index)
        }
    }

    /// The reply line, none for the continue.
    pub fn line(self) -> Option<u32> {
        match self {
            Self::Line(i) => Some(i),
            Self::Continue => None,
        }
    }
}

/// The dialogue mode's line on screen: `GameModeDialog`'s fields but its conversation.
#[derive(Debug, Default)]
pub struct Screen {
    /// Forced (+0x20D): a slideshow's conversation, each line a picture and its text, nothing staged.
    forced: bool,
    /// The line shown (+0x174) and its speaker (+0x16C).
    shown: Option<u32>,
    /// The NPC line last played (+0x2C0), shown or passed over: `PlayLine`'s tail writes it for every line of a
    /// dialogue (0x007F2197), and the offers of a Skip (0x0068DCE4), a finished cut (0x0068DE90) and the timer
    /// (0x0068E209) are of its replies. After a shown line's continue walks through lines passed over, it is the last
    /// of them, whose replies are the ones on offer.
    npc_line: Option<u32>,
    speaker: u32,
    /// A line shown that the host has not yet voiced: it plays the voice, the gesture and the revert of the last one.
    unvoiced: bool,
    /// The replies offered, in the order shown (+0x1A4).
    replies: Vec<Reply>,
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

impl Screen {
    /// `ShowResponses` (0x00690B70): the replies offered, an empty list until the line's time is up.
    pub(super) fn offer(&mut self, replies: Vec<u32>) {
        self.replies = replies.into_iter().map(Reply::of).collect();
    }

    /// `PlayLine`'s tail in a dialogue (0x007F2197): the line played, shown or passed over, its action run, is the one
    /// whose replies the mode offers ([`Screen::npc_line`]).
    pub(super) fn played(&mut self, line: u32) {
        self.npc_line = Some(line);
    }

    /// `OfferReplies`'s pass-through writes the line's timer 0 (0x007F1E66).
    pub(super) fn passed_on(&mut self) {
        self.timer = LineTimer::default();
    }

    /// `ResetConversationState` (0x0068F420): no line shown, no reply, the timer 0, no reply queued.
    fn reset(&mut self) {
        let (forced, cancel_fade, entry_acts) = (self.forced, self.cancel_fade, std::mem::take(&mut self.entry_acts));
        *self = Self {
            forced,
            cancel_fade,
            entry_acts,
            speaker: OBJECT_INVALID,
            ..Default::default()
        };
    }
}

/// `Conversation::BeginOnce` (0x007EED30) the first time, `GameModeDialog::BeginConversation` (0x006913E0), reached
/// only from a line that is shown: the conversation's owner made the mode's (+0x170, 0x006914AF); the journal's record
/// opened (0x0069156F); the controlled creature's movement controller to state 0; the hostiles made inactive
/// (`DeactivateHostiles` 0x0068F6B0, its one caller here, after the screen is shown and before the owner is touched),
/// so the scripts of the lines passed over before this one have run by then and a conversation that shows no line
/// deactivates none; the mode's input group activated (`Activate` at 0x00691716) and its `began` byte set, which the
/// leave reads; the lockout 0 and the finished byte cleared (0x0069173C), so a bark's abort met before the first line,
/// by that line's clear of its speaker's barks, does not end the dialogue; with a camera partner and the owner creature
/// both there, the owner's commands cleared and the owner stopped and turned to face the partner; and last the roofs
/// shown (`ShowRoofsForScene(false)`, [`crate::game_modes::roof_fade::ShowRoofsForScene`]). The movements are the
/// host's ([`DialogueMode::take_entry_acts`]).
pub(super) fn begin_conversation(screen: &mut Screen, talk: &mut Talk<'_>, conversation: &Conversation) {
    talk.world.mode_states_mut().dialog.owner = Some(conversation.owner());
    talk.world.plots_mut().journal.begin_conversation();
    talk.scripts.with_game(talk.world, &mut |game| {
        crate::world::objects::script_commands::deactivate_hostiles(game);
    });
    {
        use crate::input::{modes::Slot, tables::Group};
        talk.world
            .input_mut()
            .modes
            .activate(Slot::GameMode, Group::GameModeDialog);
    }
    talk.world.mode_states_mut().dialog.began = true;
    screen.lockout = Lockout::default();
    talk.world.mode_states_mut().dialog.finished = false;
    let world = &mut *talk.world;
    let owner = conversation.owner();
    let controlled = crate::game::party::selection::controlled(world.party_state());
    let partner = staging::partner_is(controlled, owner, world.hero(), OBJECT_INVALID);
    let at = |id: u32| world.place(id).filter(|_| is_creature(world, id)).map(|o| o.position);
    let steps = staging::entry_steps(world.get(controlled).is_some(), at(owner), at(partner));
    for step in steps {
        match step {
            EntryStep::StopControlled => screen.entry_acts.push((controlled, step)),
            // The owner's `ClearAllCommands` with the install's tables, its end's work inside the call.
            EntryStep::ClearCommands => talk.scripts.with_game(world, &mut |game| {
                let tables = game.tables();
                game.world.clear_all_commands(tables, owner);
            }),
            _ => screen.entry_acts.push((owner, step)),
        }
    }
    world.tell(crate::game_modes::roof_fade::ShowRoofsForScene { restore: false });
}

/// `GameModeDialog::ShowLine` (0x0068E250) as far as the rules hold it, in its order: the journal's line (the speaker's
/// name strref and the line's text, `AddConversationLine` 0x006F25E0); the line and its speaker kept; then, for a
/// staged line (not a slideshow's) with no cut: the speaker and the camera partner made participants, the marked
/// participants removed and every one released (0x0068E3F1 to 0x0068E43F), and, for a speaker that is a creature, event
/// 86 delivered at once to the module (0x0068E7E7). A line's cut writes its run time to the timer once the host has
/// made it ([`DialogueMode::cut_line_shown`]); until then the timer stands at 0. The voice, the gesture and the camera
/// are the host's ([`DialogueMode::take_line_to_voice`]).
pub(super) fn show_line(
    screen: &mut Screen,
    talk: &mut Talk<'_>,
    conversation: &mut Conversation,
    speaker: u32,
    line: u32,
) {
    let text = conversation.file().text(line);
    let has_cut = conversation.file().line(line).is_some_and(|l| l.cutscene && !l.skip);
    let name = speaker_name_strref(talk.world, speaker);
    talk.world.plots_mut().journal.add_conversation_line(name, text);
    screen.shown = Some(line);
    screen.speaker = speaker;
    screen.unvoiced = true;
    screen.timer_pending = true;
    if screen.forced {
        return;
    }
    if has_cut {
        screen.timer = LineTimer::default();
        return;
    }
    let owner = conversation.owner();
    let controlled = crate::game::party::selection::controlled(talk.world.party_state());
    let partner = staging::partner_is(controlled, owner, talk.world.hero(), OBJECT_INVALID);
    let partner = is_creature(talk.world, partner).then_some(partner);
    conversation.stage_without_cut(talk, speaker, partner);
    if staging::sends_enters_dialogue(has_cut, is_creature(talk.world, speaker)) {
        super::participants::enters_dialogue(talk.world, talk.scripts, speaker);
    }
}

/// What a frame's voice is, as the host answers `AnimBase` for the line's speaker (`HasVoice`, `IsVoiceFinished`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceNow {
    /// The speaker's face still plays the conversation's voice.
    pub face_playing: bool,
    /// A line's cut is playing for this line (its update, not the voice's end, offers the replies).
    pub line_cut: bool,
}

/// What a Skip did (`HandleMessage_SkipDialogMessage` 0x0068DC10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipDialog {
    /// Ignored while the lockout runs (0x0068DC5A).
    Ignored,
    /// The line's cut sought its next skip marker (0x0068DCB1): the replies are not offered.
    Sought,
    /// No marker sought, and the replies offered. `cut_skipped`: a line's cut was playing and had no marker left, so it
    /// is marked skipped (its +0x1B4, 0x0068DCCE). `took`: the empty continue taken.
    Passed { cut_skipped: bool, took: bool },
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

    /// The line shown (+0x174).
    pub fn shown_line(&self) -> Option<u32> {
        self.conversation.as_ref().and(self.screen.shown)
    }

    /// The speaker of the line shown (+0x16C).
    pub fn speaker(&self) -> Option<u32> {
        self.shown_line().map(|_| self.screen.speaker)
    }

    /// The replies offered, in the order shown.
    pub fn replies(&self) -> &[Reply] {
        &self.screen.replies
    }

    /// The line's time is up and its replies are offered (the timer below 0).
    pub fn offered(&self) -> bool {
        self.screen.timer.offered()
    }

    /// A slideshow's (+0x20D).
    pub fn slideshow(&self) -> bool {
        self.screen.forced
    }

    /// The movie's `HasVO` and whether the voice has finished with replies other than a lone continue.
    pub fn has_voice(&self) -> bool {
        self.screen.has_voice
    }

    pub fn voice_over(&self) -> bool {
        self.screen.voice_over
    }

    /// Whether a voice stopped now has its speaker's face reset at once (`StopVoice`'s cancelFade, 0x00A5D360).
    pub fn resets_face(&self) -> bool {
        self.screen.cancel_fade.resets_face()
    }

    /// The line shown is staged (`ShowLine` 0x0068E476): not a slideshow's.
    pub fn stages_line(&self) -> bool {
        !self.screen.forced
    }

    /// The line shown plays its cut: staged, with a cut, and not a Skip line's.
    pub fn plays_cut(&self) -> bool {
        self.stages_line() && self.shown_file_line().is_some_and(|l| l.cutscene && !l.skip)
    }

    /// The line shown sets its speaker's and the camera partner's look-ats on each other (0x0068E678, 0x0068E6BC): a
    /// staged line with no cut.
    pub fn sets_look_ats(&self) -> bool {
        self.stages_line() && self.shown_file_line().is_some_and(|l| !l.cutscene)
    }

    fn shown_file_line(&self) -> Option<&super::file::FileLine> {
        let line = self.shown_line()?;
        self.file()?.line(line)
    }

    /// The continue waits for its click (+0x1B4): the line's NoVOIngame, cleared where its cut does not play until its
    /// voice.
    pub fn continue_waits_for_click(&self, cut_runs_on: bool) -> bool {
        let no_vo = self.shown_file_line().is_some_and(|l| l.no_vo_in_game);
        continue_waits_for_click(no_vo, cut_runs_on.then_some(false))
    }

    fn reply_text_state(&self, files: &dyn Files, reply: Reply) -> Option<bool> {
        reply
            .line()
            .map(|i| self.file().is_some_and(|f| !files.shows_no_text(f.text(i))))
    }

    /// Whether the first reply offered is a continue: the -1, or a reply with no text (0x0068DD25 to 0x0068DD61).
    fn first_reply_empty(&self, files: &dyn Files) -> bool {
        self.screen
            .replies
            .first()
            .is_some_and(|&r| !self.reply_text_state(files, r).unwrap_or(false))
    }

    /// Each offered reply's text state, as the select message tests it: none for the continue, else whether it has
    /// text.
    pub fn reply_texts(&self, files: &dyn Files) -> Vec<Option<bool>> {
        self.screen
            .replies
            .iter()
            .map(|&r| self.reply_text_state(files, r))
            .collect()
    }

    /// The steps of `BeginConversation` (0x006913E0) the host carries out on the creatures: the controlled creature's
    /// controller to state 0, the owner's pause, hard stop and turn.
    pub fn take_entry_acts(&mut self) -> Vec<(u32, EntryStep)> {
        std::mem::take(&mut self.screen.entry_acts)
    }

    /// A line shown that the host is to voice now (the rest of `ShowLine`: the last line's voice stopped and its revert
    /// played, this one's voice, gesture and length), answered once a line.
    pub fn take_line_to_voice(&mut self) -> bool {
        std::mem::take(&mut self.screen.unvoiced)
    }

    /// The host played the shown line's voice (or none): who speaks it, whether it has one, and the line's length, the
    /// voice's or 1.0 for a NoVOIngame line (`ShowLine` 0x0068E944, 0x0068E959), none for a slideshow's line or one
    /// whose speaker is gone, whose timer keeps what it held; less the lead (0x0068EC02). The update that showed the
    /// line runs its tail on the new timer, `dt` its seconds (0x0068E1C7). A line cut's voice and length are the cut's.
    pub fn line_voiced(
        &mut self,
        talk: &mut Talk<'_>,
        speaker: Option<u32>,
        has_voice: bool,
        length: Option<f32>,
        line_cut: bool,
        dt: f32,
    ) {
        self.screen.voice_speaker = speaker;
        self.screen.has_voice = has_voice;
        self.screen.voice_over = false;
        if line_cut {
            self.screen.voice_until = None;
            return;
        }
        self.screen.voice_until = has_voice.then_some(f32::INFINITY);
        if std::mem::take(&mut self.screen.timer_pending) {
            self.screen.timer.show(length);
            if self.screen.timer.tick(dt) {
                self.offer_shown(talk);
            }
        }
    }

    /// The conversation's voice began, `seconds` long, at `now`: a voice pending ends then.
    pub fn voice_began(&mut self, now: f32, seconds: f32) {
        if self.screen.voice_until == Some(f32::INFINITY) {
            self.screen.voice_until = Some(now + seconds);
        }
    }

    /// A line cut's voice started for the line shown: it ends then.
    pub fn cut_voice_until(&mut self, line: u32, until: f32) {
        if self.shown_line() == Some(line) {
            self.screen.voice_until = Some(until);
        }
    }

    /// A line cut with no voice of its own, its speak-line actions being all the voice it has: the line is not voiced
    /// after all.
    pub fn cut_is_silent(&mut self, line: u32, now: f32) {
        if self.shown_line() == Some(line) && self.screen.has_voice {
            self.screen.has_voice = false;
            self.screen.voice_until = Some(now);
        }
    }

    /// Whether the conversation's line has a voice playing at `now`.
    pub fn voice_speaking(&self, now: f32) -> bool {
        self.screen.voice_until.is_some_and(|t| now < t)
    }

    /// The line `line`'s cut was made: `ShowLine`'s cut branch writes its length to the timer, less the lead
    /// (0x0068E5BE-0x0068E5FF, then the tail).
    pub fn cut_line_shown(&mut self, line: u32, length: f32) {
        if self.shown_line() == Some(line) && std::mem::take(&mut self.screen.timer_pending) {
            self.screen.timer.show(Some(length));
        }
    }

    /// The line's cut holds its replies back: it plays, and they are not yet offered.
    pub fn cut_holds_replies(&self) -> bool {
        self.plays_cut() && !self.screen.timer.offered()
    }

    /// The line's replies are on offer: past the line's time, not held back by its cut.
    pub fn offering(&self, held: bool) -> bool {
        !self.screen.replies.is_empty() && self.screen.timer.offered() && !held
    }

    /// A reply chosen now would be taken: on offer, and the lockout not running (0x0068D0A6).
    pub fn accepts_reply(&self, held: bool) -> bool {
        self.offering(held) && !self.screen.lockout.locked()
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
        let accepted = match open_at {
            Some(line) => conversation.start_at(line),
            None => conversation.start(talk, barks),
        };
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

    /// `Enter` (0x0068FE40), the conversation's part, the mode already 4: the accepted conversation made the active
    /// one, its participants from now frozen, and its start line played (`PlayStartLine` at 0x0068FE81); a start line
    /// that does not play resets the mode's state (`ResetConversationState` at 0x0068FE8D: its owner none) and finishes
    /// the mode (0x0068FEB2), and the leave at the next update deletes the conversation.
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

    /// The dialogue mode's leave deleting its conversation (`GameModeDialog::Leave` 0x006910D0: whatever +0x1C8 holds,
    /// tested at 0x006912A6 and deleted by `~Conversation` 0x007F0F50 at 0x006912D0), as the controller's switch calls
    /// it ([`FrameHost::delete_conversation`]), its end action run: the conversation that ended, or one still on screen
    /// that a bark's abort finished ([`super::walk::abort_conversation`]); nothing where the mode holds none (a
    /// conversation handed to the barks).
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

    /// `HandleMessage_SelectResponseMessage` (0x0068D050, which the interface's model forwards to,
    /// `ConversationData::HandleMessage_SelectResponseMessage` 0x0068D260): reply `index` of those offered, chosen.
    /// Refused while the lockout runs, or where the reply is a continue and the continue does not wait for its click
    /// (`waits_for_click`, +0x1B4); an index past the replies is refused by `QueueReply` (0x0068D020). Else it is
    /// queued for the next update, over any queued, and the movie is told
    /// (`Conversation.HandleResponseSelection(index)`, an `InvokeCallbackMessage` 0x0068D20D): the call to post.
    pub fn select(
        &mut self,
        files: &dyn Files,
        waits_for_click: bool,
        index: usize,
    ) -> Option<crate::gui::views::Invoke> {
        let &reply = self.screen.replies.get(index)?;
        let text = self.reply_text_state(files, reply);
        if !handle_select_response_message(false, self.screen.lockout.left(), waits_for_click, &[text], 0) {
            return None;
        }
        self.screen.queued = Some(index);
        Some(crate::gui::views::Invoke {
            argument: Some(index.to_string()),
            ..crate::gui::views::Invoke::new(
                crate::gui::views::CONVERSATION_MOVIE,
                RESPONSE_SELECTION_OBJECT,
                RESPONSE_SELECTION_METHOD,
            )
        })
    }

    /// `HandleMessage_SkipDialogMessage` (0x0068DC10): ignored while the lockout runs (0x0068DC5A). Otherwise the face
    /// fade is cut (+0x2C9); a line's cut playing (`seek`) is asked for its next skip marker, and one found is all the
    /// Skip does (0x0068DCB1); with none, the replies are offered where the timer has not (`OfferReplies` at
    /// 0x0068DCFD), and a first reply that is a continue is queued (`TakeReply(0)` 0x0068DD89); with none to take the
    /// fade is put back (0x0068DDA3).
    ///
    /// The exe takes that continue inside the message's handler (`return TakeReply(0)`), where here it is queued and
    /// the update takes it. The host sends a Skip and runs the update in one system, the take first in the update
    /// ([`DialogueMode::update`]'s first step), so the continue is taken in the same frame and before anything else of
    /// the mode runs. What is not reproduced: a reply selected and a Skip in one frame. The exe takes the continue at
    /// once and then the selected index among the next line's replies at its update (`TakeReply(queuedReply)`,
    /// 0x0068DDF7); here the selection stays queued and the continue is not taken. Taking it at once wants the bark
    /// manager [`DialogueMode::take_reply`] is given, which a Skip from a line's cut does not reach.
    pub fn skip(&mut self, talk: &mut Talk<'_>, seek: Option<&mut dyn FnMut() -> bool>) -> SkipDialog {
        if self.conversation.is_none() || self.screen.lockout.locked() {
            return SkipDialog::Ignored;
        }
        self.screen.cancel_fade.skip();
        let cut_skipped = match seek {
            Some(seek) => {
                if seek() {
                    return SkipDialog::Sought;
                }
                true
            }
            None => false,
        };
        self.offer_pending(talk);
        let took = staging::skip_takes_reply(self.screen.replies.len(), self.first_reply_empty(talk.files));
        if took {
            self.screen.queued.get_or_insert(0);
        } else {
            self.screen.cancel_fade.skip_took_nothing();
        }
        SkipDialog::Passed { cut_skipped, took }
    }

    fn offer_pending(&mut self, talk: &mut Talk<'_>) {
        self.screen.timer_pending = false;
        if self.screen.timer.offer() {
            self.offer_shown(talk);
        }
    }

    /// The replies of the NPC line last played offered now (`OfferReplies` 0x007F1A40 on +0x2C0, from the timer, a
    /// finished cut or a Skip): the line shown, or the last line passed over after it, whose own offer showed these
    /// replies when the walk reached it. Nothing is passed on from here: the walk passes on from a line passed over in
    /// its own offer, as it plays it (the walk's `play`).
    fn offer_shown(&mut self, talk: &mut Talk<'_>) {
        let (Some(conversation), Some(line)) = (self.conversation.as_mut(), self.screen.npc_line) else {
            return;
        };
        conversation.offer_replies(talk, line, Some(&mut self.screen));
    }

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `Update` sees it: the replies offered
    /// at once where the timer has not (0x0068DE8E), and a lone continue that does not wait for its click taken by this
    /// update (0x0068DED1).
    pub fn cut_finished(&mut self, talk: &mut Talk<'_>, waits_for_click: bool) {
        self.offer_pending(talk);
        let first_empty = self.first_reply_empty(talk.files);
        if !waits_for_click && staging::lone_reply(self.screen.replies.len(), first_empty) {
            self.screen.continue_now = true;
        }
    }

    /// One frame of the mode (`GameModeDialog::Update` 0x0068DDD0), in its order:
    /// 1. a queued reply taken (`TakeReply`, 0x0068DDF7);
    /// 2. the lockout run down (0x0068DE0C);
    /// 3. a line without a cut: once the speaker's voice has finished, a lone continue queued with the lockout started,
    ///    else the movie told (0x0068DE4E to 0x0068DF0B); a line cut that has finished takes its lone continue now, the
    ///    lockout started (0x0068DED1, 0x0068DF4A);
    /// 4. the timer run down, the replies offered at 0 (0x0068E1C7).
    ///
    /// `held`: a line's cut holds the replies (its own update offers them), so only the lockout and the timer run.
    pub fn update(
        &mut self,
        talk: &mut Talk<'_>,
        barks: &mut AmbientDialogs,
        dt: f32,
        now: f32,
        voice: VoiceNow,
        held: bool,
    ) {
        if self.conversation.is_none() {
            return;
        }
        if held {
            self.screen.lockout.tick(dt);
            self.run_timer(talk, dt);
            return;
        }
        if let Some(index) = self.screen.queued.take() {
            self.take_reply(talk, barks, index);
            if self.conversation.is_none() {
                return;
            }
        }
        self.screen.lockout.tick(dt);
        if voice.line_cut {
            self.screen.voice_over = self.screen.voice_until.is_some_and(|t| now >= t);
        } else {
            let sound_playing = self.screen.voice_until.is_some_and(|t| now < t);
            let finished = staging::voice_finished(sound_playing, voice.face_playing);
            // The exe tests the offered list alone (0x0068DDD0, GameModeDialog.cpp's `offeredReplies.Count() == 1`),
            // with no test of the line's timer: a line that is played shows an empty list (`PlayLine`'s `ShowResponses`
            // of none, 0x007F1EF0), so the list holds a continue only once the offer has put it there.
            let lone = staging::lone_reply(self.screen.replies.len(), self.first_reply_empty(talk.files));
            match staging::voice_end(lone, self.screen.has_voice, finished) {
                VoiceEnd::TakeContinue => {
                    self.screen.queued.get_or_insert(0);
                    self.screen.lockout.start();
                    self.screen.voice_over = false;
                }
                VoiceEnd::TellMovie => self.screen.voice_over = true,
                VoiceEnd::Nothing => self.screen.voice_over = false,
            }
        }
        if std::mem::take(&mut self.screen.continue_now) {
            self.screen.lockout.start();
            self.take_reply(talk, barks, 0);
            if self.conversation.is_none() {
                return;
            }
        }
        self.run_timer(talk, dt);
    }

    /// The update's tail (0x0068E1C7): a timer not below 0 runs down by the frame, and at 0 the replies of the line
    /// shown are offered (`OfferReplies` at 0x0068E210); not while the line's length is still the host's to write.
    fn run_timer(&mut self, talk: &mut Talk<'_>, dt: f32) {
        if !self.screen.timer_pending && self.screen.timer.tick(dt) {
            self.offer_shown(talk);
        }
    }

    /// `GameModeDialog::TakeReply` (0x0068D8F0): the offered reply `index` taken. An index past the replies takes
    /// nothing (0x0068D9DC). A reply with text is journalled as the player's (`AddPlayerConversationLine` 0x006F26B0);
    /// then `Conversation::Advance` with it, the continue being none (0x0068D9FE), and the NPC line it leads to played;
    /// an Advance that answers false finishes the mode (`MarkFinished` 0x0068DBD5). The last line's voice is stopped
    /// and its revert played by the host as the next line is voiced, or as the conversation ends; the next line is
    /// voiced afresh even where it is the same line.
    pub fn take_reply(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs, index: usize) {
        let Some(&reply) = self.screen.replies.get(index) else {
            return;
        };
        let Some(conversation) = self.conversation.as_mut() else {
            return;
        };
        let reply = reply.line();
        if let Some(text) = reply
            .map(|r| conversation.file().text(r))
            .filter(|&t| !talk.files.shows_no_text(t))
        {
            talk.world.plots_mut().journal.add_player_line(text);
        }
        let next = conversation.advance(talk, reply);
        match next {
            Some(next) => {
                self.play_and_settle(talk, barks, |conversation, talk, screen, barks| {
                    conversation.play(talk, next, Some(screen), barks)
                });
            }
            None => self.close(talk),
        }
    }
}

/// The dialogue mode's parts the controller's switch calls on ([`FrameHost`]): the conversation's acceptance inside the
/// take (`AcceptData` 0x0068FDA0), its start line in the enter (0x0068FE40) and its deletion in the leave (0x006910D0),
/// each with the script machine and the files the conversation runs with.
pub struct DialogueHost<'a> {
    pub mode: &'a mut DialogueMode,
    pub barks: &'a mut AmbientDialogs,
    pub scripts: &'a mut dyn Scripts,
    pub files: &'a dyn Files,
    /// The line the remote control asks the next conversation accepted to open at, used once.
    pub open_at: Option<u32>,
}

impl FrameHost for DialogueHost<'_> {
    fn accept_conversation(&mut self, world: &mut World, request: ConversationRequest) -> bool {
        let mut talk = Talk {
            world,
            scripts: &mut *self.scripts,
            files: self.files,
        };
        self.mode.accept(&mut talk, self.barks, request, self.open_at.take())
    }

    fn enter_dialogue(&mut self, world: &mut World) {
        let mut talk = Talk {
            world,
            scripts: &mut *self.scripts,
            files: self.files,
        };
        self.mode.enter(&mut talk, self.barks);
    }

    fn delete_conversation(&mut self, world: &mut World) {
        self.mode.leave(&mut Talk {
            world,
            scripts: &mut *self.scripts,
            files: self.files,
        });
    }
}

/// `GameModeDialog::HandleMessage_SelectResponseMessage` (0x0068D050): whether a reply chosen (index `idx` of the
/// offered ones) is queued. Ignored once the mode is finished (+0x2BC) or while the lockout (+0x258) runs. A reply
/// offered with no text (or the continue) is not taken this way unless the continue waits for its click (+0x1B4): its
/// continue is taken by skip or by the voice's end. `offered[i]` is the reply's text state (none for the continue, else
/// whether it has text); an index past them is handed to `QueueReply`, which refuses it.
pub fn handle_select_response_message(
    finished: bool,
    lockout: f32,
    waits_for_click: bool,
    offered: &[Option<bool>],
    idx: usize,
) -> bool {
    if finished || lockout > 0.0 {
        return false;
    }
    let blocked = idx < offered.len() && !waits_for_click && !offered[idx].unwrap_or(false);
    !blocked
}
