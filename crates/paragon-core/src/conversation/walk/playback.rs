//! Conversation line playback, reply offering, and tree advancing (`PlayStartLine`, `PlayLine`, `OfferReplies`,
//! `Advance`).

use super::{Conversation, Kind, Played, Talk};
use crate::conversation::ambient::{AmbientDialogs, BarkClear};
use crate::conversation::dialogue_mode::{self, Screen};
use crate::conversation::line_rules::{
    self, first_available, is_line_available, passed_over, run_action, spoken, switch,
};
use crate::conversation::participants::release_effects;
use crate::conversation::tags;

/// What `OfferReplies` (0x007F1A40, [`Conversation::offer_replies`]) did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyOffer {
    /// The replies were offered (where dialogue mode was begun) and the count of lines passed over is 0.
    Shown,
    /// The line is passed over with no reply that has text: the walk goes on through `Advance` (0x007F1910) with this
    /// reply, the first empty one available, none for the -1 of a line with none.
    PassedOn(Option<u32>),
}

impl Conversation {
    /// The tail of `PlayLine` (0x007F215A) records the line before its action. Only a successful action
    /// makes it the NPC line whose replies the dialogue mode offers (0x007F2197).
    fn finish_line(&mut self, talk: &mut Talk<'_>, line: u32, screen: Option<&mut Screen>) -> Played {
        let Some(l) = self.file.line(line) else {
            return Played::Ends;
        };
        spoken(talk.world, &mut self.spoken.used, line, l);
        self.current = Some(line);
        if !run_action(talk.world, talk.scripts, self.owner, &l.action, self.kind == Kind::Bark) {
            return Played::Ends;
        }
        if self.kind == Kind::Dialogue
            && let Some(screen) = screen
        {
            screen.played(line);
        }
        Played::GoesOn
    }

    /// `PlayStartLine` (0x007F2370): the player's side is the party's leader (party +0x1E8), the owner and then the
    /// player become participants, and the start line is played; with none it ends.
    pub(in crate::conversation) fn play_start_line(
        &mut self,
        talk: &mut Talk<'_>,
        screen: Option<&mut Screen>,
        barks: &mut AmbientDialogs,
    ) -> Played {
        self.player = crate::game::party::membership::leader(talk.world.party_state());
        self.participants
            .add_participant(self.owner, self.freezes.then_some(&mut *talk.world));
        self.participants
            .add_participant(self.player, self.freezes.then_some(&mut *talk.world));
        match self.start {
            Some(line) => self.play(talk, line, screen, barks),
            None => Played::Ends,
        }
    }

    /// A line played and the walk on past the lines not shown: `PlayLine` (0x007F1EF0) and, for a line passed over in a
    /// dialogue, `OfferReplies`'s pass-through (0x007F1E78) to `Advance` and the next `PlayLine`.
    pub(in crate::conversation) fn play(
        &mut self,
        talk: &mut Talk<'_>,
        mut line: u32,
        mut screen: Option<&mut Screen>,
        barks: &mut AmbientDialogs,
    ) -> Played {
        loop {
            let (played, passed) = self.play_line(talk, line, screen.as_deref_mut(), barks);
            if played != Played::GoesOn || !passed || self.kind == Kind::Bark {
                return played;
            }
            let ReplyOffer::PassedOn(reply) = self.offer_replies(talk, line, screen.as_deref_mut()) else {
                return Played::GoesOn;
            };
            match self.advance(talk, reply) {
                Some(next) => line = next,
                None => return Played::Ends,
            }
        }
    }

    /// `PlayLine` (0x007F1EF0). With no start line yet (+0x3C -1, `Start`'s probe, [`Self::start`]) a line that will
    /// show (ambient, or with text or a cut and no Skip) becomes the start line and is not played (no switches, no
    /// action; +0x90 is 0 after one not ambient, 0x007F1F84); a line passed over is counted and goes to the tail as
    /// below, its replies then offered.
    ///
    /// With the start line set, in its order:
    /// 1. its switches of phase 0 (0x007F1FC1), and its speaker added as a participant (0x007F1FEB);
    /// 2. an ambient line releases every participant (0x007F2000); the first one in a dialogue also takes the player
    ///    off the list and makes the conversation a bark (+0x35 = 1, 0x007F2033): [`Played::BecameBark`], the rest of
    ///    the line the bark manager's;
    /// 3. a line not ambient fails in a bark (0x007F20BC); in a dialogue its speaker's barks are cleared
    ///    (`Clear(speaker, 0, 0)` at 0x007F20DD), and it is passed over (Skip, or neither text nor cut: +0x90 counted)
    ///    or shown (dialogue mode begun at the first, `BeginOnce` 0x007EED30; `GameModeDialog::ShowLine` 0x0068E250;
    ///    +0x90 = 0);
    /// 4. the tail (0x007F215A): marked seen, made the current line, its action run, whose failure fails the line; in a
    ///    dialogue the line made the mode's NPC line (+0x2C0, 0x007F2197), shown or passed over, the probe's too; a
    ///    shown line has no replies until its time is up (`ShowResponses` of none, 0x007F21D5).
    ///
    /// Answers what was played and whether the line was passed over.
    ///
    /// Left: a dialogue line fails where the client app has no player (0x007F20C8): a conversation is only begun in a
    /// game, with the player loaded.
    fn play_line(
        &mut self,
        talk: &mut Talk<'_>,
        line: u32,
        screen: Option<&mut Screen>,
        barks: &mut AmbientDialogs,
    ) -> (Played, bool) {
        let Some(l) = self.file.line(line) else {
            return (Played::Ends, false);
        };
        if self.start.is_none() {
            if l.ambient || !passed_over(talk.files.line_shows_no_text(l), l) {
                if !l.ambient {
                    self.spoken.passed = 0;
                }
                self.start = Some(line);
                return (Played::GoesOn, false);
            }
            self.spoken.passed += 1;
            return (self.finish_line(talk, line, screen), true);
        }
        switch(talk.world, talk.scripts, self.owner, l, true);
        let speaker = tags::speaker_of(talk.world, self.owner, &l.speaker);
        let ambient = l.ambient;
        self.participants
            .add_participant(speaker, self.freezes.then_some(&mut *talk.world));
        if ambient {
            let released = self.participants.release_all(false);
            release_effects(talk.world, talk.scripts, &released);
            if self.kind == Kind::Dialogue {
                self.become_bark(talk);
                return (Played::BecameBark { line }, false);
            }
            let played = self.play_ambient_line(talk, line, barks);
            return (played, false);
        }
        let (Kind::Dialogue, Some(screen)) = (self.kind, screen) else {
            return (Played::Ends, false);
        };
        barks.clear(talk, BarkClear::of(speaker, false));
        let Some(l) = self.file.line(line) else {
            return (Played::Ends, false);
        };
        let passed = passed_over(talk.files.line_shows_no_text(l), l);
        if passed {
            self.spoken.passed += 1;
        } else {
            if !self.begun {
                self.begun = true;
                dialogue_mode::begin_conversation(screen, talk, self);
            }
            dialogue_mode::show_line(screen, talk, self, speaker, line);
            self.spoken.passed = 0;
        }
        let played = self.finish_line(talk, line, Some(screen));
        if played == Played::GoesOn && !passed {
            screen.offer(talk.world, Vec::new(), false);
        }
        (played, passed)
    }

    /// The ambient branch of `PlayLine` from 0x007F206E, the conversation the bark manager's: a line whose text is
    /// empty asks nothing and is counted passed over (0x007F2139); one with text is asked of the manager (`RequestLine`
    /// 0x006FFAA0, with the line's listener, `LineListener` 0x007F02F0), whose refusal fails the line before its tail
    /// (0x007F209E) and whose acceptance sets the count to 0 (0x007F212D). Then the tail, with DialogIsAmbient 1; a
    /// bark offers no replies.
    pub(in crate::conversation) fn play_ambient_line(
        &mut self,
        talk: &mut Talk<'_>,
        line: u32,
        barks: &mut AmbientDialogs,
    ) -> Played {
        let Some(l) = self.file.line(line) else {
            return Played::Ends;
        };
        if talk.files.line_shows_no_text(l) {
            self.spoken.passed += 1;
        } else {
            let speaker = tags::speaker_of(talk.world, self.owner, &l.speaker);
            let listener = tags::listener_of(talk.world, self.owner, &l.listener, self.other);
            if !barks.request_line(talk, self.owner, speaker, listener, line, l, &self.file.voice_bank) {
                return Played::Ends;
            }
            self.spoken.passed = 0;
        }
        self.finish_line(talk, line, None)
    }

    /// `OfferReplies` (0x007F1A40) for the NPC line `npc` of a dialogue. Each of its children that is a reply and
    /// available is kept in the file's order, one with no text only as the first such (0x007F1C21).
    /// - Where none with text is kept and the line was passed over, nothing is offered: the line's timer goes to 0
    ///   (0x007F1E66), the count of lines passed over goes up one (+0x90, 0x007F1E70), and the walk goes on through
    ///   `Advance` with the first empty reply, none for -1 ([`ReplyOffer::PassedOn`]).
    /// - Otherwise the replies go to `ShowResponses` (0x00690B70, [`line_rules::offered_replies`]) where dialogue mode
    ///   was begun (+0x34, 0x007F1DF7), and the count is 0 (0x007F1E22).
    pub(in crate::conversation) fn offer_replies(
        &mut self,
        talk: &mut Talk<'_>,
        npc: u32,
        screen: Option<&mut Screen>,
    ) -> ReplyOffer {
        let file = &self.file;
        let Some(l) = file.line(npc) else {
            return ReplyOffer::Shown;
        };
        let bark = self.kind == Kind::Bark;
        let collect_all = self.begun && screen.is_some();
        let mut available = Vec::new();
        let mut first = None;
        let mut worded = false;
        for &i in &l.children {
            let Some(r) = file.line(i).filter(|r| r.player) else {
                continue;
            };
            if is_line_available(talk.world, talk.scripts, self.owner, &self.spoken, i, r) {
                if first.is_none() {
                    first = Some(i);
                }
                if !worded && (bark || !talk.files.line_shows_no_text(r)) {
                    worded = true;
                }
                if collect_all {
                    available.push(i);
                }
            }
        }
        if !worded && passed_over(talk.files.line_shows_no_text(l), l) {
            if let Some(screen) = screen {
                screen.passed_on();
            }
            self.spoken.passed += 1;
            return ReplyOffer::PassedOn(first);
        }
        if self.begun
            && let Some(screen) = screen
        {
            let offered = line_rules::offered_replies(&available, bark, |i| {
                file.line(i)
                    .map_or((false, false), |r| (!talk.files.line_shows_no_text(r), r.fast_path))
            });
            let waits = !worded && l.no_vo_in_game;
            screen.offer(talk.world, offered, waits);
        }
        self.spoken.passed = 0;
        ReplyOffer::Shown
    }

    /// `Conversation::Advance` (0x007F1910) applies the current line's phase 1 switches,
    /// acts the chosen reply and finds its first available NPC child. A dialogue continue
    /// looks directly under the current line (0x007F197E). A bark chooses its own reply
    /// and re-enters Advance (0x007F1974), so the same switches run twice. The start line is asked for only where
    /// there is no current line (0x007F1910's `currentLine == -1` block), which it then becomes: the probe's walk on
    /// from a start passed over has a current line and no start line yet.
    pub(in crate::conversation) fn advance(&mut self, talk: &mut Talk<'_>, reply: Option<u32>) -> Option<u32> {
        if self.current.is_none() {
            self.current = Some(self.start?);
        }
        let left = self.file.line(self.current?)?;
        let lines = &self.file.lines;
        let owner = self.owner;
        let world = &mut *talk.world;
        let scripts = &mut *talk.scripts;
        switch(world, scripts, owner, left, false);
        let bark = self.kind == Kind::Bark;
        let reply = match reply {
            Some(index) => index,
            None if bark => {
                let index = first_available(world, scripts, owner, lines, &left.children, true, &self.spoken)?;
                switch(world, scripts, owner, left, false);
                index
            }
            None => return first_available(world, scripts, owner, lines, &left.children, false, &self.spoken),
        };
        let line = self.file.line(reply)?;
        // The mark survives a failed action (0x007F199D). A reply's own switches never run.
        spoken(world, &mut self.spoken.used, reply, line);
        if !run_action(world, scripts, owner, &line.action, bark) {
            return None;
        }
        first_available(world, scripts, owner, lines, &line.children, false, &self.spoken)
    }
}
