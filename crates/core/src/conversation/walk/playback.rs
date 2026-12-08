//! Conversation line playback, reply offering, and tree advancing (`PlayStartLine`, `PlayLine`, `OfferReplies`,
//! `Advance`).

use super::{Conversation, Kind, Played, Talk};
use crate::conversation::ambient::{AmbientDialogs, BarkClear};
use crate::conversation::dialogue_mode::{self, Screen};
use crate::conversation::file::{FileLine, line_at};
use crate::conversation::line_rules::{
    self, Spoken, first_available, is_line_available, passed_over, run_action, spoken, switch,
};
use crate::conversation::participants::release_effects;
use crate::conversation::{Scripts, tags};
use crate::world::World;
use std::collections::HashSet;

/// What `OfferReplies` (0x007F1A40, [`Conversation::offer_replies`]) did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyOffer {
    /// The replies were offered (where dialogue mode was begun) and the count of lines passed over is 0.
    Shown,
    /// The line is passed over with no reply that has text: the walk goes on through `Advance` (0x007F1910) with this
    /// reply, the first empty one available, none for the -1 of a line with none.
    PassedOn(Option<u32>),
}

/// What `Advance` (0x007F1910) goes on with: the reply taken, or -1, which a dialogue and a bark read two ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A reply taken in a dialogue.
    Reply(u32),
    /// A dialogue's continue with no reply behind it: the current line's own NPC children are searched, no reply acted.
    Continue,
    /// A bark's walk: the first available reply child taken by itself, acted with DialogIsAmbient 1.
    ByItself,
}

/// The tail every played line ends with (0x007F215A): marked seen (once a game, then once a conversation), made the
/// current line (+0x38), its action run with DialogIsAmbient the conversation's kind; false where the action cannot
/// run.
fn finish_line(
    talk: &mut Talk<'_>,
    owner: u32,
    kind: Kind,
    used: &mut HashSet<u32>,
    current: &mut Option<u32>,
    line: u32,
    l: &FileLine,
) -> bool {
    spoken(talk.world, used, line, l);
    *current = Some(line);
    run_action(talk.world, talk.scripts, owner, &l.action, kind == Kind::Bark)
}

impl Conversation {
    /// `PlayStartLine` (0x007F2370): the player's side is the party's leader (party +0x1E8), the owner and then the
    /// player become participants, and the start line is played; with none it ends.
    pub(in crate::conversation) fn play_start_line(
        &mut self,
        talk: &mut Talk<'_>,
        screen: Option<&mut Screen>,
        barks: &mut AmbientDialogs,
    ) -> Played {
        self.player = crate::game::party::membership::leader(talk.world.party_state());
        self.admit(talk.world, self.owner);
        self.admit(talk.world, self.player);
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
            if l.ambient || !passed_over(talk.files.shows_no_text(l.text), l) {
                if !l.ambient {
                    self.spoken.passed = 0;
                }
                self.start = Some(line);
                return (Played::GoesOn, false);
            }
            self.spoken.passed += 1;
            let played = if finish_line(
                talk,
                self.owner,
                self.kind,
                &mut self.spoken.used,
                &mut self.current,
                line,
                l,
            ) {
                if self.kind == Kind::Dialogue
                    && let Some(screen) = screen
                {
                    screen.played(line);
                }
                Played::GoesOn
            } else {
                Played::Ends
            };
            return (played, true);
        }
        switch(talk.world, talk.scripts, self.owner, l, true);
        let speaker = tags::speaker_of(talk.world, self.owner, &l.speaker);
        let ambient = l.ambient;
        self.admit(talk.world, speaker);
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
        let passed = passed_over(talk.files.shows_no_text(l.text), l);
        if passed {
            self.spoken.passed += 1;
            if !finish_line(
                talk,
                self.owner,
                self.kind,
                &mut self.spoken.used,
                &mut self.current,
                line,
                l,
            ) {
                return (Played::Ends, true);
            }
            screen.played(line);
            return (Played::GoesOn, true);
        }
        if !self.begun {
            self.begun = true;
            dialogue_mode::begin_conversation(screen, talk, self);
        }
        dialogue_mode::show_line(screen, talk, self, speaker, line);
        self.spoken.passed = 0;
        let Some(l) = self.file.line(line) else {
            return (Played::Ends, false);
        };
        if !finish_line(
            talk,
            self.owner,
            self.kind,
            &mut self.spoken.used,
            &mut self.current,
            line,
            l,
        ) {
            return (Played::Ends, false);
        }
        screen.played(line);
        screen.offer(Vec::new());
        (Played::GoesOn, false)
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
        if talk.files.shows_no_text(l.text) {
            self.spoken.passed += 1;
        } else {
            let speaker = tags::speaker_of(talk.world, self.owner, &l.speaker);
            let listener = tags::listener_of(talk.world, self.owner, &l.listener, self.other);
            if !barks.request_line(talk, self.owner, speaker, listener, line, l, &self.file.voice_bank) {
                return Played::Ends;
            }
            self.spoken.passed = 0;
        }
        if finish_line(
            talk,
            self.owner,
            self.kind,
            &mut self.spoken.used,
            &mut self.current,
            line,
            l,
        ) {
            Played::GoesOn
        } else {
            Played::Ends
        }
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
                if !worded && (bark || !talk.files.shows_no_text(r.text)) {
                    worded = true;
                }
                if collect_all {
                    available.push(i);
                }
            }
        }
        if !worded && passed_over(talk.files.shows_no_text(l.text), l) {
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
                    .map_or((false, false), |r| (!talk.files.shows_no_text(r.text), r.fast_path))
            });
            screen.offer(offered);
        }
        self.spoken.passed = 0;
        ReplyOffer::Shown
    }

    /// `Advance` (0x007F1910) from the current line by the reply taken, none for the continue with no reply behind it:
    /// the NPC line to play next, none where the walk ends ([`advance`]).
    pub(in crate::conversation) fn advance(&mut self, talk: &mut Talk<'_>, reply: Option<u32>) -> Option<u32> {
        let cur = self.current.or(self.start)?;
        advance(
            talk.world,
            talk.scripts,
            self.owner,
            &self.file.lines,
            &mut self.spoken,
            cur,
            match (reply, self.kind) {
                (Some(reply), _) => Answer::Reply(reply),
                (None, Kind::Dialogue) => Answer::Continue,
                (None, Kind::Bark) => Answer::ByItself,
            },
        )
    }
}

/// `Conversation::Advance` (0x007F1910) from the NPC line `cur`: the NPC line it plays next, or none where it answers
/// false:
/// 1. `cur`'s switches of phase 1 (0x007F1939);
/// 2. [`Answer::Continue`]: `cur`'s own NPC children are searched (0x007F197E), no reply acted; [`Answer::ByItself`]:
///    its first available reply child taken (`FirstAvailableReply` 0x007F11F0), none answering false, and Advance
///    starts again (0x007F1974) with `cur` unchanged, so its switches of phase 1 apply twice;
/// 3. a reply: marked seen (0x007F1700, 0x007F1640), then its action, DialogIsAmbient whether the walk is a bark's; one
///    that cannot be run answers false at once (0x007F199D), the marks staying;
/// 4. the first available NPC child of the reply (`FirstAvailable` at 0x007F19B9), which the caller plays.
///
/// The reply's own switches are never applied.
pub fn advance(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    lines: &[Option<FileLine>],
    said: &mut Spoken,
    cur: u32,
    answer: Answer,
) -> Option<u32> {
    let left = line_at(lines, cur)?;
    switch(world, scripts, owner, left, false);
    let reply = match answer {
        Answer::Reply(reply) => reply,
        Answer::Continue => {
            return first_available(world, scripts, owner, lines, &left.children, false, said);
        }
        Answer::ByItself => {
            let reply = first_available(world, scripts, owner, lines, &left.children, true, said)?;
            switch(world, scripts, owner, left, false);
            reply
        }
    };
    let r = line_at(lines, reply)?;
    spoken(world, &mut said.used, reply, r);
    if !run_action(world, scripts, owner, &r.action, answer == Answer::ByItself) {
        return None;
    }
    first_available(world, scripts, owner, lines, &r.children, false, said)
}

/// `Conversation::Start` (0x007F2210) with a start strref (+0x40 not -1): the first line of the list whose text strref
/// is it (`GetLineText` at each index in turn, the loop to 0x007F22E0); none where no line has that text. `texts` is
/// each line's text strref in the list's order, none for a line the list does not hold.
pub fn start_line_of_text(texts: impl IntoIterator<Item = Option<u32>>, strref: u32) -> Option<u32> {
    texts.into_iter().position(|t| t == Some(strref)).map(|i| i as u32)
}
