//! One conversation being played: the walk through its file's tree, who takes part, and what its end does.
//!
//! The exe's `Conversation` (0xA0 bytes, constructor 0x007F1850) is the same object whether it is shown as a dialogue in
//! game mode 4 or played as a bark beside the game; one byte (+0x35, [`Kind`]) says which, and a dialogue becomes a bark the
//! moment it reaches an ambient line. Its holder is always exactly one: the request, then the dialogue mode
//! ([`crate::conversation::dialogue_mode`]), or a bark's entry ([`crate::conversation::ambient`]).
//!
//! What happens, in order:
//! 1. **Start** ([`Conversation::start`], `Start` 0x007F2210, inside the game mode controller's take of the request): the
//!    starting list is tried in file order until a line is available; a line that will not show is passed over on the spot
//!    (marked, its action run, its replies searched, the walk going on through the first available empty reply), and the
//!    first line that will show becomes the start line. The start is refused where none is found or the start line is
//!    ambient.
//! 2. **The start line** ([`Conversation::play_start_line`], `PlayStartLine` 0x007F2370): the party's leader becomes the
//!    player's side, the owner and the player become participants, and the start line is played.
//! 3. **A line** ([`Conversation::play`], `PlayLine` 0x007F1EF0): its switches of phase 0, its speaker added; an ambient line
//!    turns a dialogue into a bark and is asked of the bark manager; any other is shown by the dialogue mode, or passed over
//!    (Skip, or neither text nor cut) and the walk goes on by itself through `OfferReplies` and `Advance`. Then the tail:
//!    marked seen, made the current line, its action run.
//! 4. **A reply** ([`Conversation::advance`], `Advance` 0x007F1910): the current line's switches of phase 1, the reply marked
//!    and its action run, then its first available NPC child played. A bark takes its first available reply by itself.
//! 5. **The end** ([`Conversation::end`], `~Conversation` 0x007F0F50): its end action runs once, every participant is given
//!    back, and a dialogue's mode is left.

use super::ambient::AmbientDialogs;
use super::dialogue_mode::{self, Screen};
use super::file::{ConversationFile, FileLine, line_at};
use super::line_rules::{self, Spoken, first_available, is_line_available, passed_over, run_action, spoken, switch};
use super::participants::{Participants, erase, release_effects};
use super::{Files, Scripts, tags};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// What every step of a walk runs with: the world, the scripts and plots, and the install's conversations and talk tables.
pub struct Talk<'a> {
    pub world: &'a mut World,
    pub scripts: &'a mut dyn Scripts,
    pub files: &'a dyn Files,
}

impl Talk<'_> {
    /// Whether a string of the talk tables is empty (no strref is).
    pub fn text_empty(&self, strref: u32) -> bool {
        strref == u32::MAX || self.files.text_empty(strref)
    }
}

/// How a conversation is played (`Conversation` +0x35).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Shown in game mode 4: one line on screen, the player's replies.
    Dialogue,
    /// A bark: floating text and voice over the speaker, the walk going on by itself. A dialogue becomes one at its first
    /// ambient line, and never the reverse.
    Bark,
}

/// What playing a line came to: `PlayLine`'s answer, and the one case its caller must act on, the conversation turned into
/// a bark (the mode lets it go and the bark manager takes it, `StartAmbient` 0x006FF9E0).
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
    /// The other party `Open` was given (+0x2C): BeginConversation's initiator, none for a slideshow's; the listener of a
    /// line whose tag finds no one.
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
    /// Its participants are the dialogue mode's: the mode holds it as its active conversation (+0x1C8), whose participants
    /// `GameModeDialog::IsParticipant` (0x0068CC30) names, so frozen (`World::frozen`). A request not yet entered and a bark
    /// freeze no one.
    freezes: bool,
    /// The camera turn offset each line's cut is handed (+0x80), zero from the constructor.
    camera_offset: Vec3,
}

impl Conversation {
    /// `Conversation::Open` (0x007EF310) of a file found: its owner and other party stored, nothing walked yet.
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

    pub(super) fn file_arc(&self) -> &Arc<ConversationFile> {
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

    /// The mode takes it as its active conversation (+0x1C8, `GameModeDialog::Enter` 0x0068FE40): its participants from now
    /// are the mode's, so frozen.
    pub(super) fn freeze_participants(&mut self, world: &mut World) {
        self.freezes = true;
        for id in self.participants.ids() {
            world.insert_frozen(id);
        }
    }

    /// `AddParticipant` (0x007F19E0): listed, and frozen where the conversation is the mode's.
    fn admit(&mut self, world: &mut World, id: u32) {
        self.participants.add_participant(id);
        if self.freezes {
            world.insert_frozen(id);
        }
    }

    /// `Start` (0x007F2210): the start line found by the probe ([`probe_start`]); true where there is one and it is not
    /// ambient, which is the dialogue mode's acceptance.
    pub(super) fn start(&mut self, talk: &mut Talk<'_>) -> bool {
        let file = Arc::clone(&self.file);
        let probe = probe_start(
            talk.world,
            talk.scripts,
            self.owner,
            &file.lines,
            &file.starts,
            &mut self.spoken,
            |t| talk.files.text_empty(t) || t == u32::MAX,
        );
        self.start = match probe {
            StartProbe::Opening(line) => Some(line),
            StartProbe::Refused => None,
        };
        self.start
            .is_some_and(|line| !file.line(line).is_some_and(|l| l.ambient))
    }

    /// `Start` with a start strref (+0x40), as the bark manager sets it for a bark read from a save (`Update` 0x006FF570): the
    /// first line of the list whose text strref is it, a player's line or an NPC's alike, becomes the start line.
    pub(super) fn start_at_text(&mut self, strref: u32) -> bool {
        self.start = start_line_of_text(self.file.lines.iter().map(|l| l.as_ref().map(|l| l.text)), strref);
        self.start
            .is_some_and(|line| !self.file.line(line).is_some_and(|l| l.ambient))
    }

    /// A start line given, its conditions not asked (the remote control's way to open a conversation deep in its tree):
    /// accepted unless it is ambient, as `Start` answers.
    pub(super) fn start_at(&mut self, line: u32) -> bool {
        self.start = Some(line);
        !self.file.line(line).is_some_and(|l| l.ambient)
    }

    /// The participants of a staged line with no cut (`GameModeDialog::ShowLine` 0x0068E3F1 to 0x0068E43F): the speaker and
    /// the camera partner added, the marked participants (the last cut's actors this line did not bind again) released and
    /// taken off the list (`RemoveMarkedParticipants` 0x007F12E0), then every bound one released (`ReleaseAllParticipants(0)`
    /// 0x007F0870).
    pub(super) fn stage_without_cut(&mut self, talk: &mut Talk<'_>, speaker: u32, partner: Option<u32>) {
        self.admit(talk.world, speaker);
        if let Some(partner) = partner {
            self.admit(talk.world, partner);
        }
        let (released, erased) = self.participants.remove_marked();
        release_effects(talk.world, talk.scripts, &released);
        if self.freezes {
            erase(talk.world, &erased);
        }
        let released = self.participants.release_all(false);
        release_effects(talk.world, talk.scripts, &released);
    }

    /// The start line [`Self::start`] found, if any.
    pub fn start_line(&self) -> Option<u32> {
        self.start
    }

    /// `PlayStartLine` (0x007F2370): the player's side is the party's leader (party +0x1E8), the owner and then the player
    /// become participants, and the start line is played; with none it ends.
    pub(super) fn play_start_line(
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
    pub(super) fn play(
        &mut self,
        talk: &mut Talk<'_>,
        line: u32,
        mut screen: Option<&mut Screen>,
        barks: &mut AmbientDialogs,
    ) -> Played {
        let mut line = line;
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

    /// `PlayLine` (0x007F1EF0) with the start line set, in its order:
    /// 1. its switches of phase 0 (0x007F1FC1), and its speaker added as a participant (0x007F1FEB);
    /// 2. an ambient line releases every participant (0x007F2000); the first one in a dialogue also takes the player off the
    ///    list and makes the conversation a bark (+0x35 = 1, 0x007F2033): [`Played::BecameBark`], the rest of the line the
    ///    bark manager's;
    /// 3. a line not ambient fails in a bark (0x007F20BC); in a dialogue its speaker's barks are cleared (`Clear(speaker, 0,
    ///    0)` at 0x007F20DD), and it is passed over (Skip, or neither text nor cut: +0x90 counted) or shown (dialogue mode
    ///    begun at the first, `BeginOnce` 0x007EED30; `GameModeDialog::ShowLine` 0x0068E250; +0x90 = 0);
    /// 4. the tail (0x007F215A): marked seen, made the current line, its action run, whose failure fails the line; a shown
    ///    line has no replies until its time is up (`ShowResponses` of none, 0x007F21D5).
    ///
    /// Answers what was played and whether the line was passed over.
    ///
    /// Left: a dialogue line fails where the client app has no player (0x007F20C8): a conversation is only begun in a game,
    /// with the player loaded.
    fn play_line(
        &mut self,
        talk: &mut Talk<'_>,
        line: u32,
        screen: Option<&mut Screen>,
        barks: &mut AmbientDialogs,
    ) -> (Played, bool) {
        let file = Arc::clone(&self.file);
        let Some(l) = file.line(line) else {
            return (Played::Ends, false);
        };
        switch(talk.world, talk.scripts, self.owner, l, true);
        let speaker = tags::speaker_of(talk.world, self.owner, &l.speaker);
        self.admit(talk.world, speaker);
        if l.ambient {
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
        barks.clear(talk, super::ambient::BarkClear::of(speaker, false));
        let passed = passed_over(talk.text_empty(l.text), l);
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
        if !self.tail(talk, line, l) {
            return (Played::Ends, passed);
        }
        if !passed {
            screen.offer(Vec::new());
        }
        (Played::GoesOn, passed)
    }

    /// The tail every played line ends with (0x007F215A): marked seen (once a game, then once a conversation), made the
    /// current line (+0x38), its action run with DialogIsAmbient the conversation's kind; false where the action cannot run.
    fn tail(&mut self, talk: &mut Talk<'_>, line: u32, l: &FileLine) -> bool {
        spoken(talk.world, &mut self.spoken.used, line, l);
        self.current = Some(line);
        run_action(talk.world, talk.scripts, self.owner, &l.action, self.kind == Kind::Bark)
    }

    /// The first ambient line of a dialogue (`PlayLine` 0x007F2019 to 0x007F2033): the player taken off the list
    /// (`RemoveParticipant` 0x007F1370) and forgotten, the conversation a bark. Its participants are no longer the mode's
    /// (`GameModeDialog::EndConversation` 0x0068F640 lets the conversation go), so none of them is frozen by it.
    fn become_bark(&mut self, talk: &mut Talk<'_>) {
        let player = std::mem::replace(&mut self.player, OBJECT_INVALID);
        let (released, listed) = self.participants.remove(player);
        release_effects(talk.world, talk.scripts, &released.into_iter().collect::<Vec<_>>());
        self.kind = Kind::Bark;
        if std::mem::take(&mut self.freezes) {
            let mut ids = self.participants.ids();
            if listed {
                ids.push(player);
            }
            erase(talk.world, &ids);
        }
    }

    /// The ambient branch of `PlayLine` from 0x007F206E, the conversation the bark manager's: a line whose text is empty asks
    /// nothing and is counted passed over (0x007F2139); one with text is asked of the manager (`RequestLine` 0x006FFAA0, with
    /// the line's listener, `LineListener` 0x007F02F0), whose refusal fails the line before its tail (0x007F209E) and whose
    /// acceptance sets the count to 0 (0x007F212D). Then the tail, with DialogIsAmbient 1; a bark offers no replies.
    pub(super) fn play_ambient_line(&mut self, talk: &mut Talk<'_>, line: u32, barks: &mut AmbientDialogs) -> Played {
        let file = Arc::clone(&self.file);
        let Some(l) = file.line(line) else {
            return Played::Ends;
        };
        if talk.text_empty(l.text) {
            self.spoken.passed += 1;
        } else {
            let speaker = tags::speaker_of(talk.world, self.owner, &l.speaker);
            let listener = self.listener_of(talk.world, line);
            if !barks.request_line(talk, self.owner, speaker, listener, line, l, &file.voice_bank) {
                return Played::Ends;
            }
            self.spoken.passed = 0;
        }
        if self.tail(talk, line, l) {
            Played::GoesOn
        } else {
            Played::Ends
        }
    }

    /// `OfferReplies` (0x007F1A40) for the NPC line `npc` of a dialogue. Each of its children that is a reply and available is
    /// kept in the file's order, one with no text only as the first such (0x007F1C21).
    /// - Where none with text is kept and the line was passed over, nothing is offered: the line's timer goes to 0 (0x007F1E66),
    ///   the count of lines passed over goes up one (+0x90, 0x007F1E70), and the walk goes on through `Advance` with the first
    ///   empty reply, none for -1 ([`ReplyOffer::PassedOn`]).
    /// - Otherwise the replies go to `ShowResponses` (0x00690B70, [`line_rules::offered_replies`]) where dialogue mode was
    ///   begun (+0x34, 0x007F1DF7), and the count is 0 (0x007F1E22).
    pub(super) fn offer_replies(&mut self, talk: &mut Talk<'_>, npc: u32, screen: Option<&mut Screen>) -> ReplyOffer {
        let file = Arc::clone(&self.file);
        let Some(l) = file.line(npc) else {
            return ReplyOffer::Shown;
        };
        let mut available = Vec::new();
        for &i in &l.children {
            let Some(r) = file.line(i).filter(|r| r.player) else {
                continue;
            };
            if is_line_available(talk.world, talk.scripts, self.owner, &self.spoken, i, r) {
                available.push(i);
            }
        }
        let bark = self.kind == Kind::Bark;
        let worded = available.iter().any(|&i| bark || !talk.text_empty(file.text(i)));
        if !worded && passed_over(talk.text_empty(l.text), l) {
            if let Some(screen) = screen {
                screen.passed_on();
            }
            self.spoken.passed += 1;
            return ReplyOffer::PassedOn(available.first().copied());
        }
        if self.begun
            && let Some(screen) = screen
        {
            let offered = line_rules::offered_replies(&available, bark, |i| {
                file.line(i)
                    .map_or((false, false), |r| (!talk.text_empty(r.text), r.fast_path))
            });
            screen.offer(offered);
        }
        self.spoken.passed = 0;
        ReplyOffer::Shown
    }

    /// `Advance` (0x007F1910) from the current line by the reply taken, none for the continue with no reply behind it: the NPC
    /// line to play next, none where the walk ends ([`advance`]).
    pub(super) fn advance(&mut self, talk: &mut Talk<'_>, reply: Option<u32>) -> Option<u32> {
        let cur = self.current.or(self.start)?;
        let file = Arc::clone(&self.file);
        advance(
            talk.world,
            talk.scripts,
            self.owner,
            &file.lines,
            &mut self.spoken,
            cur,
            match (reply, self.kind) {
                (Some(reply), _) => Answer::Reply(reply),
                (None, Kind::Dialogue) => Answer::Continue,
                (None, Kind::Bark) => Answer::ByItself,
            },
        )
    }

    /// `Conversation::MakeLineCutscene` (0x007F0960), what it does to the participants once the line's cut is built: for a
    /// StageAtCurrentLocation line (0x007F0B5C) every participant but the line's `speaker` and the conversation's own player
    /// (+0x30, the start line's, none once a bark) is released; any other line's cut releases no one. The cut itself is the
    /// cutscene's.
    pub fn make_line_cutscene(
        &mut self,
        stage_at_current_location: bool,
        speaker: u32,
    ) -> Vec<super::participants::Released> {
        if !stage_at_current_location {
            return Vec::new();
        }
        self.participants.release_others(speaker, self.player)
    }

    /// `~Conversation` (0x007F0F50), the conversation deleted, in its order: the ending byte set (+0x94, so its participants
    /// no longer count as in conversation, `HasParticipant` 0x007F0930); the end action run once (its answer dropped,
    /// 0x007F0FE8), DialogIsAmbient whether it had become a bark; every bound participant released; every listed creature's
    /// look-at put back ([`conversation_end_look_ats`]); dialogue mode left (`LeaveDialogueMode(false)` 0x007EED70): for a
    /// conversation that began it, the mode's `AbortConversation` (0x0068F470) resumes the owner's effects, the owner being
    /// still the mode's (+0x170) unless the conversation became a bark, whose `EndConversation` reset it.
    ///
    /// Not ported, a fault of the exe's left out on purpose: a conversation that began as a dialogue and became a bark keeps
    /// its `dialogueModeEntered` byte (`LeaveDialogueMode(true)` at its first ambient line calls `EndConversation` 0x0068F640
    /// and does not clear it), so its delete calls the mode's `AbortConversation` all the same, against whatever the dialogue
    /// mode holds by then: with a newer dialogue open, that one's owner has its effects resumed, its line's cut is deleted,
    /// its shown line, speaker and replies are reset and the mode is marked finished. Here a bark's end leaves a newer
    /// dialogue alone.
    pub(super) fn end(mut self, talk: &mut Talk<'_>) {
        talk.world.conversation_state_mut().ending = true;
        let end = self.file.end.clone();
        run_action(talk.world, talk.scripts, self.owner, &end, self.kind == Kind::Bark);
        self.let_go(talk);
        if std::mem::take(&mut self.begun) && self.kind == Kind::Dialogue {
            abort_conversation(talk.world, talk.scripts, self.owner);
        }
        talk.world.conversation_state_mut().ending = false;
    }

    /// The participants given back as the conversation goes, with no end action (`~Conversation`'s release, 0x007F0F94 to
    /// 0x007F109E): every bound one released (`ReleaseAllParticipants(0)` 0x007F0870), every listed creature's look-at put back,
    /// and none frozen by it any more.
    pub(super) fn let_go(&mut self, talk: &mut Talk<'_>) {
        let released = self.participants.release_all(false);
        release_effects(talk.world, talk.scripts, &released);
        let listed = self.participants.ids();
        conversation_end_look_ats(talk.world, &listed);
        if std::mem::take(&mut self.freezes) {
            erase(talk.world, &listed);
        }
    }
}

/// What `OfferReplies` (0x007F1A40, [`Conversation::offer_replies`]) did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyOffer {
    /// The replies were offered (where dialogue mode was begun) and the count of lines passed over is 0.
    Shown,
    /// The line is passed over with no reply that has text: the walk goes on through `Advance` (0x007F1910) with this reply, the
    /// first empty one available, none for the -1 of a line with none.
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

/// `Conversation::Advance` (0x007F1910) from the NPC line `cur`: the NPC line it plays next, or none where it answers false:
/// 1. `cur`'s switches of phase 1 (0x007F1939);
/// 2. [`Answer::Continue`]: `cur`'s own NPC children are searched (0x007F197E), no reply acted; [`Answer::ByItself`]: its first
///    available reply child taken (`FirstAvailableReply` 0x007F11F0), none answering false, and Advance starts again
///    (0x007F1974) with `cur` unchanged, so its switches of phase 1 apply twice;
/// 3. a reply: marked seen (0x007F1700, 0x007F1640), then its action, DialogIsAmbient whether the walk is a bark's; one that
///    cannot be run answers false at once (0x007F199D), the marks staying;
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

/// What `Conversation::Start`'s probe (0x007F2210 with +0x40 = -1) found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartProbe {
    /// The start line (+0x3C), which `PlayStartLine` (0x007F2370) then plays.
    Opening(u32),
    /// No start line: none is available, a passed-over line's action could not be run, or the walk stopped at a line passed
    /// over that offers worded replies (`OfferReplies` keeps them but shows nothing before dialogue mode is begun, and +0x3C
    /// stays -1).
    Refused,
}

/// `Conversation::Start`'s probe: `FirstAvailableStart` (0x007F14D0), then `PlayLine` (0x007F1EF0) with +0x3C still -1. A line
/// that will show (ambient, or with text or a cut and no Skip) becomes the start line and is not played here (no switches, no
/// action). A line passed over is spoken as `PlayLine`'s tail has it: +0x90 counted, marked seen, its action run (+0x35
/// clear), a failed one answering false; then `OfferReplies` (0x007F1A40): worded replies refuse the start, else the first
/// empty reply, or none, goes to `Advance` (0x007F1910), whose NPC line the probe goes on with. `empty` tells whether a
/// string's text is empty. `said.passed` is +0x90, 0 once a start line is found that is not ambient.
pub fn probe_start(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    lines: &[Option<FileLine>],
    starts: &[u32],
    said: &mut Spoken,
    empty: impl Fn(u32) -> bool,
) -> StartProbe {
    let Some(mut at) = first_available(world, scripts, owner, lines, starts, false, said) else {
        return StartProbe::Refused;
    };
    loop {
        let Some(l) = line_at(lines, at) else {
            return StartProbe::Refused;
        };
        if l.ambient || !passed_over(empty(l.text), l) {
            if !l.ambient {
                said.passed = 0;
            }
            return StartProbe::Opening(at);
        }
        said.passed += 1;
        spoken(world, &mut said.used, at, l);
        if !run_action(world, scripts, owner, &l.action, false) {
            return StartProbe::Refused;
        }
        let available: Vec<u32> = l
            .children
            .iter()
            .copied()
            .filter(|&i| {
                line_at(lines, i).is_some_and(|r| r.player && is_line_available(world, scripts, owner, said, i, r))
            })
            .collect();
        if available
            .iter()
            .any(|&i| line_at(lines, i).is_some_and(|r| !empty(r.text)))
        {
            return StartProbe::Refused;
        }
        let answer = available.first().map_or(Answer::Continue, |&r| Answer::Reply(r));
        match advance(world, scripts, owner, lines, said, at, answer) {
            Some(next) => at = next,
            None => return StartProbe::Refused,
        }
    }
}

/// `Conversation::Start` (0x007F2210) with a start strref (+0x40 not -1): the first line of the list whose text strref is it
/// (`GetLineText` at each index in turn, the loop to 0x007F22E0); none where no line has that text. `texts` is each line's
/// text strref in the list's order, none for a line the list does not hold.
pub fn start_line_of_text(texts: impl IntoIterator<Item = Option<u32>>, strref: u32) -> Option<u32> {
    texts.into_iter().position(|t| t == Some(strref)).map(|i| i as u32)
}

/// What of `GameModeDialog::AbortConversation` (0x0068F470) the world holds: the owner, found as a creature (`GetCreatureById`
/// 0x005D58C0), has its effects resumed inside the call (`CCObject::ResumeEffects`, CALL at 0x0068F4E1), with the install's
/// tables ([`Scripts::with_game`]). The cut player's teardown, the telemetry, the state reset and `MarkFinished` are the
/// mode's own.
pub fn abort_conversation(world: &mut World, scripts: &mut dyn Scripts, owner: u32) {
    if is_creature(world, owner) {
        scripts.with_game(world, &mut |game| {
            crate::game::effects::suspend::resume_effects(game, owner)
        });
    }
}

/// The look-ats `~Conversation` (0x007F0F50) puts back for its participants, after `ReleaseAllParticipants(0)` and before
/// `LeaveDialogueMode(0)`: its loop over the whole list (0x007F1000 to 0x007F109E), in list order, for each id that is a
/// creature: the eye offset cleared and no longer kept (0x007F1071, 0x007F1083), the conversation look-at target (slot 1)
/// cleared (`SetLookAtTarget(-1, 1)` 0x0069EAA0) and the look-at resumed (`ResumeLookAt` 0x006A0040): calls on the creature's
/// record of its look-at ([`World::look_at`]).
pub fn conversation_end_look_ats(world: &mut World, participants: &[u32]) {
    for &id in participants {
        if !is_creature(world, id) {
            continue;
        }
        let Some(look) = world.look_at(id) else {
            continue;
        };
        look.release_eye_offset();
        look.set_conversation_target(None);
        look.resume();
    }
}

/// `CClientExoApp::GetCreatureById` (0x005D58C0) answering one: the id is an object's, and that object a creature.
pub(super) fn is_creature(world: &World, id: u32) -> bool {
    world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
}

/// The speaker's name strref the journal records (`GameModeDialog::ShowLine` 0x0068E250: the object's name's strref, the
/// template's LocName as `ReadFields` 0x0069AAD0 reads it, which `SetLocName` replaces), 0xFFFFFFFF where it has none.
pub fn speaker_name_strref(world: &World, speaker: u32) -> u32 {
    world
        .get(speaker)
        .and_then(|o| o.name.strref.as_ref())
        .map_or(u32::MAX, |&s| s as u32)
}
