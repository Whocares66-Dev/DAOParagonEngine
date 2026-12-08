use super::super::Files;
use super::super::ambient::AmbientDialogs;
use super::super::line_rules::NO_REPLY;
use super::super::walk::Talk;
use super::DialogueMode;
use crate::game_modes::staging::{self, VoiceEnd};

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

impl DialogueMode {
    /// The replies offered, in the order shown.
    pub fn replies(&self) -> &[Reply] {
        &self.screen.replies
    }

    /// The line's time is up and its replies are offered (the timer below 0).
    pub fn offered(&self) -> bool {
        self.screen.timer.offered()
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

    /// The line's replies are on offer: past the line's time, not held back by its cut.
    pub fn offering(&self, held: bool) -> bool {
        !self.screen.replies.is_empty() && self.screen.timer.offered() && !held
    }

    /// A reply chosen now would be taken: on offer, and the lockout not running (0x0068D0A6).
    pub fn accepts_reply(&self, held: bool) -> bool {
        self.offering(held) && !self.screen.lockout.locked()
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
    pub(super) fn offer_shown(&mut self, talk: &mut Talk<'_>) {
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
