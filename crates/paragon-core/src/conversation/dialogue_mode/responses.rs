use super::super::Files;
use super::super::ambient::AmbientDialogs;
use super::super::line_rules::NO_REPLY;
use super::super::walk::{Played, ReplyOffer, Talk};
use super::{DialogueMode, LineCut};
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

/// Why a numbered reply could not be queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectReplyError {
    NoConversation,
    NotOffered,
    LockedOut,
    OutOfRange,
    AutomaticContinue,
}

impl DialogueMode {
    /// The replies offered, in the order shown.
    pub fn replies(&self) -> &[Reply] {
        &self.screen.replies
    }

    /// Whether replies are currently offered (`offeredReplies`, cleared on `ShowLine` and populated by
    /// `ShowResponses`).
    pub fn offered(&self) -> bool {
        !self.screen.replies.is_empty()
    }

    fn reply_is_empty(&self, files: &dyn Files, reply: Reply) -> bool {
        reply
            .line()
            .zip(self.file())
            .and_then(|(i, file)| file.line(i))
            .is_none_or(|line| files.line_shows_no_text(line))
    }

    /// Whether the first reply offered is a continue: the -1, or a reply with no text (0x0068DD25 to 0x0068DD61).
    fn first_reply_empty(&self, files: &dyn Files) -> bool {
        self.screen
            .replies
            .first()
            .is_some_and(|&r| self.reply_is_empty(files, r))
    }

    /// `HandleMessage_SelectResponseMessage` (0x0068D050, which the interface's model forwards to,
    /// `ConversationData::HandleMessage_SelectResponseMessage` 0x0068D260): reply `index` of those offered, chosen.
    /// Refused while the lockout runs, or where the reply is a continue and the continue does not wait for its click
    /// (+0x1B4); an index past the replies is refused by `QueueReply` (0x0068D020). Else it is
    /// queued for the next update, over any queued, and the movie is told
    /// (`Conversation.HandleResponseSelection(index)`, an `InvokeCallbackMessage` 0x0068D20D): the call to post.
    pub fn select(
        &mut self,
        files: &dyn Files,
        finished: bool,
        cut_runs_on: bool,
        index: usize,
    ) -> Result<crate::gui::views::Invoke, SelectReplyError> {
        if !self.is_playing() || finished {
            return Err(SelectReplyError::NoConversation);
        }
        if self.screen.replies.is_empty() {
            return Err(SelectReplyError::NotOffered);
        }
        if self.screen.lockout.locked() {
            return Err(SelectReplyError::LockedOut);
        }
        let &reply = self.screen.replies.get(index).ok_or(SelectReplyError::OutOfRange)?;
        if !self.continue_waits_for_click(cut_runs_on) && self.reply_is_empty(files, reply) {
            return Err(SelectReplyError::AutomaticContinue);
        }

        self.screen.queued = Some(index);
        Ok(crate::gui::views::Invoke {
            argument: Some(index.to_string()),
            ..crate::gui::views::Invoke::new(
                crate::gui::views::CONVERSATION_MOVIE,
                RESPONSE_SELECTION_OBJECT,
                RESPONSE_SELECTION_METHOD,
            )
        })
    }

    /// `HandleMessage_SkipDialogMessage` (0x0068DC10): ignored while the mode is finished or the lockout runs
    /// (0x0068DC5A). Otherwise the face fade is cut (+0x2C9); a line's cut playing (`seek`) is asked for its next skip
    /// marker, and one found is all the Skip does (0x0068DCB1); with none, the replies are offered where the timer has
    /// not (`OfferReplies` at 0x0068DCFD), and a first reply that is a continue is taken synchronously (`TakeReply(0)`
    /// 0x0068DD89); with none to take the fade is put back (0x0068DDA3).
    pub fn skip(
        &mut self,
        talk: &mut Talk<'_>,
        barks: &mut AmbientDialogs,
        seek: Option<&mut dyn FnMut(&mut crate::world::World) -> bool>,
    ) -> SkipDialog {
        if self.conversation.is_none() || talk.world.mode_states().dialog.finished || self.screen.lockout.locked() {
            return SkipDialog::Ignored;
        }
        self.screen.cancel_fade.skip();
        let cut_skipped = match seek {
            Some(seek) => {
                if seek(talk.world) {
                    return SkipDialog::Sought;
                }
                true
            }
            None => false,
        };
        self.offer_pending(talk, barks);
        let took = !talk.world.mode_states().dialog.finished
            && self.conversation.is_some()
            && staging::skip_takes_reply(self.screen.replies.len(), self.first_reply_empty(talk.files));
        if took {
            self.take_reply(talk, barks, 0);
        } else {
            self.screen.cancel_fade.skip_took_nothing();
        }
        SkipDialog::Passed { cut_skipped, took }
    }

    /// ShowLine (0x0068E250) reads HasVoice and GetVoiceLength after PlayVoice. An ordinary
    /// request stops its previous voice before Resolve (0x00A5DA60), so a refusal leaves no
    /// event and a zero-length line. Offer its replies once, even if the sample had a duration.
    pub fn voice_refused(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs, speaker: u32) {
        if self.speaker() != Some(speaker) || self.plays_cut() || !self.waiting_for_voice() {
            return;
        }
        self.screen.has_voice = false;
        self.screen.voice_until = None;
        self.offer_pending(talk, barks);
    }

    fn offer_pending(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs) {
        self.screen.timer_pending = false;
        if self.screen.timer.offer() {
            self.offer_shown(talk, barks);
        }
    }

    /// The replies of the NPC line last played offered now (`OfferReplies` 0x007F1A40 on +0x2C0, from the timer, a
    /// finished cut or a Skip): the line shown, or the last line passed over after it. A line that passes on
    /// ([`ReplyOffer::PassedOn`]) goes on through its first empty reply to the next line, which is played
    /// (`return Advance(firstEmpty)` at 0x007F1E78). Each of the three callers drops `OfferReplies`'s answer
    /// (0x0068DCFD, 0x0068DE8E, 0x0068E210), so a walk that ends here leaves the mode as it is: `MarkFinished`
    /// (0x0068D810) is `TakeReply`'s alone (0x0068DBD5). A line that turns the dialogue into a bark is handed over
    /// inside `PlayLine` (0x007F2033), whatever the answer.
    pub(super) fn offer_shown(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs) {
        let (Some(conversation), Some(line)) = (self.conversation.as_mut(), self.screen.npc_line) else {
            return;
        };
        let ReplyOffer::PassedOn(first) = conversation.offer_replies(talk, line, Some(&mut self.screen)) else {
            return;
        };
        let Some(next) = conversation.advance(talk, first) else {
            return;
        };
        let played = conversation.play(talk, next, Some(&mut self.screen), barks);
        if let Played::BecameBark { line } = played {
            self.hand_to_barks(talk, barks, line);
        }
    }

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `Update` sees it: the replies offered
    /// at once where the timer has not (0x0068DE8E), and a lone continue that does not wait for its click (+0x1B4,
    /// written by `ShowResponses`) taken by this update (0x0068DED1).
    pub fn cut_finished(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs) {
        if self.conversation.is_none() || talk.world.mode_states().dialog.finished {
            return;
        }
        let before = self.screen.presentation;
        self.offer_pending(talk, barks);
        if talk.world.mode_states().dialog.finished || self.conversation.is_none() || self.screen.presentation != before
        {
            return;
        }
        let first_empty = self.first_reply_empty(talk.files);
        if !self.screen.continue_waits_for_click && staging::lone_reply(self.screen.replies.len(), first_empty) {
            self.screen.continue_now = true;
        }
    }

    /// ActionSpeakLine::Update (0x007CF840) tells the movie when speech finishes even while
    /// the cut still holds replies. The host tracks the current voice by its playback deadline.
    fn update_cut_voice(&mut self, now: f32) {
        self.screen.voice_over = self.screen.has_voice && self.screen.voice_until.is_some_and(|t| now >= t);
    }

    /// One frame of the mode (`GameModeDialog::Update` 0x0068DDD0), in its order:
    /// 1. a queued reply taken (`TakeReply`, 0x0068DDF7);
    /// 2. the lockout run down (0x0068DE0C);
    /// 3. a line without a cut: once the speaker's voice has finished, a lone continue queued with the lockout started,
    ///    else the movie told (0x0068DE4E to 0x0068DF0B); a line cut that has finished takes its lone continue now, the
    ///    lockout started (0x0068DED1, 0x0068DF4A);
    /// 4. the timer run down, the replies offered at 0 (0x0068E1C7).
    ///
    /// `held`: a line's cut holds the replies. Its lockout, voice and timer still advance.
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
            if talk.world.mode_states().dialog.finished {
                return;
            }
            self.update_cut_voice(now);
            self.screen.lockout.tick(dt);
            self.fade_camera_partner(talk.world);
            self.run_timer(talk, barks, dt);
            return;
        }
        if let Some(index) = self.screen.queued.take() {
            self.take_reply(talk, barks, index);
            if self.conversation.is_none() {
                return;
            }
        }
        if talk.world.mode_states().dialog.finished {
            return;
        }
        self.screen.lockout.tick(dt);
        self.fade_camera_partner(talk.world);
        if voice.line_cut {
            self.update_cut_voice(now);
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
            if self.conversation.is_none() || talk.world.mode_states().dialog.finished {
                return;
            }
        }
        self.run_timer(talk, barks, dt);
    }

    /// Part of `GameModeDialog::Update` (0x0068DDD0): while the mode is not finished, the camera partner's fade
    /// (`CCObject::SetFade` 0x00695060) each update, 1 on a line with a cut (0x0068DE58) and 0 on one without
    /// (0x0068E0C2), so the shot past it does not show it.
    fn fade_camera_partner(&self, world: &mut crate::world::World) {
        if world.mode_states().dialog.finished {
            return;
        }
        if let Some(partner) = world.dialogue_camera_partner() {
            let alpha = if self.plays_cut() { 1.0 } else { 0.0 };
            crate::world::objects::scene::set_fade(world, partner, alpha);
        }
    }

    /// The update's tail (0x0068E1C7): a timer not below 0 runs down by the frame, and at 0 the replies of the line
    /// shown are offered (`OfferReplies` at 0x0068E210); not while the line's length is still the host's to write.
    fn run_timer(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs, dt: f32) {
        if !self.screen.timer_pending && self.screen.timer.tick(dt) {
            self.offer_shown(talk, barks);
        }
    }

    /// `GameModeDialog::TakeReply` (0x0068D8F0): first, where the line shown has no cut and its speaker exists and the
    /// line reverts, the speaker put back in its pause (`Play(1, 1.0, -2.0, 1)` at 0x0068D98C,
    /// [`crate::animation::play::played`], the host showing it), after its voice is stopped (`Screen::stop_voice`).
    /// Then the offered reply `index` taken; an index past the replies takes nothing (0x0068D9DC).
    /// A reply with text is journalled as the player's (`AddPlayerConversationLine` 0x006F26B0); then
    /// `Conversation::Advance` with it, the continue being none (0x0068D9FE), and the NPC line it leads to played; an
    /// Advance that answers false finishes the mode (`MarkFinished` 0x0068DBD5). The next line is voiced afresh even
    /// where it is the same line.
    pub fn take_reply(&mut self, talk: &mut Talk<'_>, barks: &mut AmbientDialogs, index: usize) {
        self.screen.stop_voice(talk.world);
        let speaker = self.screen.speaker;
        if self.screen.cut == LineCut::Ordinary && self.screen.revert && talk.world.get(speaker).is_some() {
            talk.scripts.with_game(talk.world, &mut |game| {
                let (pause, fifth) = (
                    crate::game::performing::PAUSE_ROW,
                    crate::game::performing::BLEND_CODE_FIFTH,
                );
                crate::animation::play::played(game.world, game.tables, speaker, pause, 1.0, fifth, true);
            });
        }
        let Some(&reply) = self.screen.replies.get(index) else {
            return;
        };
        let Some(conversation) = self.conversation.as_mut() else {
            return;
        };
        let reply = reply.line();
        if let Some(text) = reply
            .and_then(|r| conversation.file().line(r))
            .filter(|line| !talk.files.line_shows_no_text(line))
            .map(|line| line.text)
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
