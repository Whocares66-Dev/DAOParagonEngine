//! A conversation as it plays: the state the exe's `Conversation` object and its dialogue mode keep for it, and the rules
//! that play a line (`PlayLine` 0x007F1EF0), pass over the ones not shown (`OfferReplies` 0x007F1A40), and end it
//! (`~Conversation` 0x007F0F50). The file's lines come through [`Line`]; the talk tables through [`Run::text_empty`]; the
//! barks under way through [`ClearBarks`]. The app (crates/paragon/src/conversation/dialogue.rs) keeps the file, the voice,
//! the camera and the movie.

use super::participants::{Participants, Released, admit, erase, release_effects};
use super::{Check, Line, Scripts};
use crate::game_modes::game_mode_controller::FrameHost;
use crate::game_modes::staging::{CancelFade, LineTimer, Lockout};
use crate::math::Vec3;
use crate::world::World;
use std::collections::HashSet;

/// The object of the call a reply chosen makes into the conversation movie: the `Conversation` of the path
/// `Conversation.HandleResponseSelection` (the wide string at 0x00B0E0E8, pushed at 0x0068D168).
pub const RESPONSE_SELECTION_OBJECT: &str = "Conversation";
/// The method of that call: the `HandleResponseSelection` of the same path (0x00B0E0E8).
pub const RESPONSE_SELECTION_METHOD: &str = "HandleResponseSelection";

/// What the conditions and actions run with: the world, the scripts, the talk tables and the owner.
pub struct Run<'a> {
    pub world: &'a mut World,
    pub scripts: &'a mut dyn Scripts,
    /// Whether a string of the talk tables is empty, by its id (no id, `u32::MAX`, is).
    pub text_empty: &'a dyn Fn(u32) -> bool,
    pub owner: u32,
    /// The conversation's count of lines passed over in a row (+0x90): IsLineAvailable fails from 1000.
    pub passed: u32,
}

/// A conversation at its deletion (`Conversation::~Conversation` 0x007F0F50), which the dialogue mode's leave makes for
/// the mode's own (`GameModeDialog::Leave` 0x006910D0, [`FrameHost::delete_conversation`]): the ending byte set (+0x94),
/// the end action run (its answer dropped, 0x007F0FE8), every participant released ([`let_go`]), and dialogue mode
/// left (`LeaveDialogueMode(false)`, CALL at 0x007F10A7), which for a conversation that began it aborts it in the mode
/// (`AbortConversation` 0x0068F470) unless it went ambient.
struct Ending<'a, C: Check> {
    owner: u32,
    ambient: bool,
    begun: bool,
    participants: &'a mut Participants,
    scripts: &'a mut dyn Scripts,
    end: &'a C,
    deleted: bool,
}

impl<C: Check> FrameHost for Ending<'_, C> {
    fn delete_conversation(&mut self, w: &mut World) {
        if std::mem::replace(&mut self.deleted, true) {
            return;
        }
        w.conversation_ending = true;
        super::run_action(w, &mut *self.scripts, self.owner, self.end, self.ambient);
        let_go(w, &mut *self.scripts, self.participants);
        if super::leave_dialogue_mode(&mut self.begun, false) == super::LeaveMode::Abort {
            super::abort_conversation(w, (!self.ambient).then_some(self.owner));
        }
        w.conversation_ending = false;
    }
}

/// What `CAmbientDialogManager::Clear(speaker, 0, 0)` (0x006FF8E0) does for a line a dialogue speaks (`PlayLine` 0x007F20DD):
/// every entry keyed by the speaker or whose conversation has it as a participant ([`super::bark_of`]) ended (`EndEntry`
/// 0x006FF020), its conversation deleted, so its end action run.
pub trait ClearBarks {
    fn clear_speaker(&mut self, world: &mut World, scripts: &mut dyn Scripts, speaker: u32);
}

/// A conversation under way, without its file.
pub struct Playing {
    pub owner: u32,
    pub owner_tag: String,
    /// The conversation's file, without its extension.
    pub file: String,
    /// The NPC line shown, and the player lines it offers.
    pub line: u32,
    pub replies: Vec<u32>,
    /// The lines spoken that show once in a conversation (Visibility 1).
    pub once: HashSet<u32>,
    /// The line whose voice was asked for, and when that voice ends (none without one, or a line cut's until its speak-line
    /// action has started).
    pub voiced: Option<u32>,
    pub voice_until: Option<f32>,
    /// The line has a voice (the movie's `Conversation.HasVO`), a line cut's before its action has started too.
    pub spoken: bool,
    /// The line's timer (`+0x2C4`, [`LineTimer`]): set as the line is shown (ShowLine 0x0068E250), counted down by the update
    /// (0x0068E1C7), the replies offered once it runs out, its cut finishes or the line is skipped; below 0 while they are on
    /// offer.
    pub timer: LineTimer,
    /// A reply queued (`+0x254`, `QueueReply` 0x0068D020), taken at the start of the next update: the lone continue the update
    /// found (0x0068DDD0); an index into the offered replies.
    pub queued: Option<usize>,
    /// Who speaks the line's voice, and whether it is finished (`AnimBase::IsVoiceFinished` 0x00A5D440: the sound and the face
    /// both ended) with other replies than a lone continue: the movie is told each such frame (0x0068CC60). A line cut's is
    /// the sound's.
    pub voice_speaker: Option<u32>,
    pub voice_over: bool,
    /// Skip is ignored for a second after the update takes a lone continue (`+0x258`, [`Lockout`]).
    pub lockout: Lockout,
    /// A line cut's finish asked for the lone empty reply to be taken ([`Playing::cut_finished`]).
    pub continue_now: bool,
    /// Lines passed over in a row (the conversation's +0x90, 0x007F1EF0): a shown line sets it to 0.
    pub passed: u32,
    /// A slideshow's (BeginSlideshow, built forced): no participants, the Slideshow scene, which shows each line's picture.
    pub slideshow: bool,
    /// Ambient (+0x35): set by the first ambient line it plays ([`Playing::show_line`]), when it is handed over as a bark.
    pub ambient: bool,
    /// The player's participant (+0x30): the party's leader as the start line plays (`PlayStartLine` 0x007F2370), taken off
    /// the list by the ambient switch.
    pub player: u32,
    /// Its other party (+0x2C): none (-1) as the constructor leaves it (0x007F18A0), then what `Conversation::Open`
    /// (0x007EF310, at 0x007EF358) is given: `BeginConversation`'s initiator (`CCObject::BeginConversation` 0x006976B0
    /// through `GameModeDialogData::Create` 0x0068CEE0), none for a slideshow's. A line with no listener of its own has it
    /// listen ([`super::listener_of`]).
    pub other: u32,
    /// Dialogue mode begun (+0x34, `BeginOnce` 0x007EED30): at its first line shown.
    pub begun: bool,
    /// `GameModeDialog::BeginConversation` (0x006913E0) is due: the first line was shown ([`Playing::show_line`]), and its
    /// entry steps are the caller's to do.
    pub begin_due: bool,
    /// Its participants (`Conversation` +0x70): who is frozen.
    pub participants: Participants,
    /// The camera offset its line cuts hand on (`Conversation` +0x80, zero from the constructor 0x007F1850).
    pub camera_offset: Vec3,
}

impl Playing {
    /// A conversation taken by the mode (`GameModeDialog::AcceptData` 0x0068FDA0), at its opening line, before its enter plays
    /// it; the player participant (+0x30) is set by the start line (`PlayStartLine` 0x007F2370).
    pub fn new(owner: u32, owner_tag: &str, file: &str, line: u32, once: HashSet<u32>, slideshow: bool) -> Self {
        Self {
            owner,
            owner_tag: owner_tag.to_owned(),
            file: file.to_owned(),
            line,
            replies: Vec::new(),
            once,
            voiced: None,
            voice_until: None,
            spoken: false,
            timer: Default::default(),
            queued: None,
            voice_speaker: None,
            voice_over: false,
            lockout: Default::default(),
            continue_now: false,
            passed: 0,
            slideshow,
            ambient: false,
            player: crate::scripting::value::OBJECT_INVALID,
            other: crate::scripting::value::OBJECT_INVALID,
            begun: false,
            begin_due: false,
            participants: Participants::default(),
            camera_offset: Vec3::ZERO,
        }
    }

    /// Whether the line shown is staged (`GameModeDialog::ShowLine` 0x0068E250, `cmp byte [esi+0x20D], 0` at 0x0068E476): only
    /// where the conversation is not forced (a slideshow's) does it make the line's cut (`MakeLineCutscene`, 0x0068E53C) or,
    /// with none, add the speaker and the camera partner, set their look-ats, place the camera and keep walkers out; a
    /// slideshow's line has its text and picture alone (0x0068E48B-0x0068E50F).
    pub fn stages_line(&self) -> bool {
        !self.slideshow
    }

    /// Whether the line `l` shown plays its cut: the line is staged ([`Self::stages_line`]) and has one, and is not a Skip line
    /// (`PlayLine` 0x007F1EF0 passes those over before `ShowLine`, 0x007F20EC).
    pub fn plays_cut<L: Line>(&self, l: &L) -> bool {
        self.stages_line() && l.has_cutscene() && !l.skip()
    }

    /// Whether the line `l` shown sets its speaker's and the camera partner's look-ats on each other (`GameModeDialog::ShowLine`
    /// 0x0068E250, `SetLookAtTarget` at 0x0068E678 and 0x0068E6BC): only on the branch of a staged line
    /// ([`Self::stages_line`]) with no cut (0x0068E60A); a line's cut and a slideshow's line set none.
    pub fn sets_look_ats<L: Line>(&self, l: &L) -> bool {
        self.stages_line() && !l.has_cutscene()
    }

    /// Whether the first reply offered is the empty "continue" (`Skip` 0x0068DC10 and the update's lone-reply test, 0x0068DDD0).
    pub fn first_reply_empty<L: Line>(&self, lines: &[Option<L>], text_empty: &dyn Fn(u32) -> bool) -> bool {
        self.replies
            .first()
            .is_some_and(|&r| r == super::NO_REPLY || super::line_at(lines, r).is_some_and(|r| text_empty(r.text())))
    }

    /// Shows an NPC line: its switches at its start, its action done, the replies it offers found. A line passed over goes on
    /// by itself where none of its replies has text (through the first that holds) or it has none (to its first NPC child
    /// that holds): OfferReplies' pass-through (0x007F1E78), whose Advance's false it passes up. False ends the conversation.
    /// A line that made the conversation ambient stops here: it goes on as a bark ([`Playing::ambient`], the caller's to hand
    /// over).
    pub fn arrive<L: Line>(
        &mut self,
        run: &mut Run<'_>,
        lines: &[Option<L>],
        npc: u32,
        barks: &mut dyn ClearBarks,
    ) -> bool {
        let going_on = self.arrive_through(run, lines, npc, barks);
        self.passed = run.passed;
        going_on
    }

    /// `Conversation::PlayStartLine` (0x007F2370), as the mode's enter plays it (`GameModeDialog::Enter` 0x0068FE40): the
    /// player (+0x30) taken as the party's leader (`GetParty` +0x1E8, 0x007F23A7), the owner (+0x28) and then the player made
    /// participants (`AddParticipant` at 0x007F23B5 and 0x007F23C0), so frozen; then, with a start line (+0x3C not -1,
    /// 0x007F23C9), that line played ([`Playing::arrive`]: `PlayLine` 0x007F2431), whose answer it gives; with none, false
    /// (0x007F2447), and the caller ends the conversation. `start` is +0x3C: the opening `Conversation::Start` found, none
    /// where it found none (a forced conversation, which the mode takes all the same). Its log (0x007F23D4) is behind
    /// `Stub::ReturnFalse` (0x005C5E80), so never written.
    pub fn play_start_line<L: Line>(
        &mut self,
        run: &mut Run<'_>,
        lines: &[Option<L>],
        start: Option<u32>,
        barks: &mut dyn ClearBarks,
    ) -> bool {
        self.player = crate::game::party::membership::leader(run.world);
        admit(run.world, &mut self.participants, self.owner);
        admit(run.world, &mut self.participants, self.player);
        match start {
            Some(line) => self.arrive(run, lines, line, barks),
            None => false,
        }
    }

    /// The loop of [`Playing::arrive`]: `PlayLine` counts a line passed over (+0x90 + 1, 0x007F2139) and calls `OfferReplies`
    /// for it (0x007F21A2, [`Playing::offer_replies`]), whose pass-through counts it again before `Advance`; a line shown sets
    /// the count to 0. The pass-through ends when IsLineAvailable fails at 1000 in a row.
    fn arrive_through<L: Line>(
        &mut self,
        run: &mut Run<'_>,
        lines: &[Option<L>],
        npc: u32,
        barks: &mut dyn ClearBarks,
    ) -> bool {
        let mut npc = npc;
        loop {
            if !self.show_line(run, lines, npc, barks) {
                return false;
            }
            if self.ambient {
                return true;
            }
            if run.passed == 0 {
                return true;
            }
            let ReplyOffer::PassedOn(reply) = self.offer_replies(run, lines, npc) else {
                return true;
            };
            let next = super::advance(
                run.world,
                &mut *run.scripts,
                run.owner,
                lines,
                &mut self.once,
                run.passed,
                npc,
                reply,
                false,
            );
            match next {
                Some(n) => npc = n,
                None => return false,
            }
        }
    }

    /// An NPC line played (`PlayLine` 0x007F1EF0 with +0x3C set: the start line as the mode's enter plays it, and every line
    /// after). In its order:
    /// 1. its switches at its start (phase 0, 0x007F1FC1), and its speaker added to the participants (0x007F1FEB), so frozen;
    /// 2. an ambient line releases every participant (0x007F2000); the first one also takes the player (+0x30) off the list and
    ///    makes the conversation ambient (+0x35 = 1, 0x007F2033): the caller leaves dialogue mode without deleting it
    ///    (`GameModeDialog::EndConversation` 0x0068F640) and hands it to the ambient manager (`StartAmbient` 0x006FF9E0),
    ///    which asks for the line (`RequestLine` 0x006FFAA0) and only then marks it and runs its action;
    /// 3. a line not ambient in an ambient conversation fails (0x007F20BC: no marks, no action); else its speaker's barks are
    ///    cleared there and then (`CAmbientDialogManager::Clear(speaker, 0, 0)` at 0x007F20DD, [`ClearBarks`]), and a line
    ///    passed over is counted (+0x90), any other is shown: dialogue mode begun at the first (`BeginOnce` 0x007EED30,
    ///    [`Playing::begin_due`]), the journal's line added (`ShowLine` 0x0068E3D4: AddConversationLine 0x006F25E0, the
    ///    speaker's name strref and the line's; a line passed over is not, and a conversation that goes ambient before one
    ///    is shown has no record, both seen against the original's saves, #373; the speaker's strref is its object's name's,
    ///    [`super::speaker_name_strref`]), +0x90 = 0;
    /// 4. the tail (0x007F215A): marked seen (Visibility 2 then 1), then its action; one that cannot be run fails the line;
    ///    else the replies it offers found (`OfferReplies`, the caller's pass-through for a line passed over).
    ///
    /// It answers what `PlayLine` answers: false ends the conversation. The rest of an ambient line (its request, its count,
    /// its tail) is [`super::request_bark_line`], and `PlayLine` with no start line yet (+0x3C -1) is [`super::probe_start`].
    ///
    /// Left:
    /// - A dialogue line fails where the client app has no player (0x007F20C8, +0xD0 null): a conversation is only begun
    ///   in a game, by the scripts' BeginConversation or the app's start, with the player loaded.
    /// - `LeaveDialogueMode(true)`'s false (0x007F2044): it always answers true (0x007EED91 `mov al, 1`).
    pub fn show_line<L: Line>(
        &mut self,
        run: &mut Run<'_>,
        lines: &[Option<L>],
        npc: u32,
        barks: &mut dyn ClearBarks,
    ) -> bool {
        let Some(l) = super::line_at(lines, npc) else {
            return false;
        };
        // 0x007F1FC1 `call ApplyLineActiveSwitches(line, 0)`; 0x007F1FE1 `call LineSpeaker`; 0x007F1FEB `call AddParticipant`.
        super::switch(run.world, self.owner, l, true);
        let speaker = super::speaker_of(run.world, self.owner, l.speaker());
        admit(run.world, &mut self.participants, speaker);
        // 0x007F1FFA `test al, al; jz` (not ambient) past 0x007F2000 `call ReleaseAllParticipants(0)`; 0x007F2019
        // `cmp byte [esi+0x35], 0; jnz` past the switch: 0x007F2021 `call RemoveParticipant(+0x30)`, 0x007F2033 +0x35 = 1.
        if l.ambient() {
            let released = self.participants.release_all(false);
            release_effects(run.world, run.scripts, &released);
            if !self.ambient {
                let (released, listed) = self.participants.remove(self.player);
                release_effects(run.world, run.scripts, &released.into_iter().collect::<Vec<_>>());
                if listed {
                    erase(run.world, &[self.player]);
                }
                self.player = crate::scripting::value::OBJECT_INVALID;
                self.ambient = true;
            }
            self.line = npc;
            return true;
        }
        // 0x007F20BC `cmp byte [esi+0x35], 0; jnz fail`; 0x007F20DD `call CAmbientDialogManager::Clear(speaker, 0, 0)`.
        if self.ambient {
            return false;
        }
        barks.clear_speaker(run.world, &mut *run.scripts, speaker);
        // 0x007F20EC `test al, al; jnz passed` (Skip), 0x007F20FB `jnz show` (text), 0x007F2107 `test al, al; jz passed` (no
        // cut); show: 0x007F2110 `test al, al; jz fail` (BeginOnce), 0x007F2128 `call ShowLine`, 0x007F212D +0x90 = 0.
        let passed = super::passed_over((run.text_empty)(l.text()), l);
        if passed {
            run.passed += 1;
        } else {
            let once = super::begin_once(&mut self.begun, true);
            if once.begin {
                // GameModeDialog::BeginConversation (0x006913E0): the journal's record opened (BeginConversationRecord at
                // 0x0069156F); the rest of its steps are the caller's.
                run.world.journal.begin_conversation();
                self.begin_due = true;
            }
            if !once.answer {
                return false;
            }
            let name = super::speaker_name_strref(run.world, speaker);
            run.world.journal.add_conversation_line(name, l.text());
            run.passed = 0;
        }
        // The tail: 0x007F215D `call MarkLineSeenInGame`, 0x007F2165 `call MarkLineUsedThisConversation`, 0x007F216D +0x38,
        // 0x007F2170 `call RunLineAction`, 0x007F2177 `test al, al; jz fail`.
        super::spoken(run.world, &mut self.once, npc, l);
        self.line = npc;
        // A line with a cut: `ShowLine` writes the cut's length to the timer (0x0068E5FF); the host makes the cut after the
        // line is shown ([`Playing::cut_line_shown`]), so until then the timer stands at 0, offering nothing. A slideshow's line
        // makes no cut and writes no length (0x0068E485).
        if self.plays_cut(l) {
            self.timer = Default::default();
        }
        if !super::run_action(run.world, &mut *run.scripts, run.owner, l.action(), false) {
            return false;
        }
        // 0x007F2183 `test bl, bl; jz shown`: a line passed over has its replies offered by the caller (`OfferReplies` at
        // 0x007F21A2, [`Playing::offer_replies`]); a line shown has none until its offer (`ShowResponses` of an empty vector
        // and 0, CALL at 0x007F21D5).
        if !passed {
            self.replies.clear();
        }
        true
    }

    /// `Conversation::OfferReplies` (0x007F1A40) for the NPC line `npc`. Each of its children that is a player's line (the
    /// struct's label `RPLY`, 0x007F1BA9) and available (`IsLineAvailable` 0x007F0D30, CALL at 0x007F1BBB) is kept in the
    /// file's order: one with no text in a conversation not ambient (+0x35, 0x007F1BC4; `GetText`'s length at 0x007F1BEE)
    /// only as the first such (0x007F1C21), any other in the vector (0x007F1C37).
    /// - Where the vector has a reply, it is offered with the flag 0 (0x007F1C5C).
    /// - Where it has none and the line is shown (no Skip, 12214 read at 0x007F1D13, and text or a cut, 12211 at 0x007F1D67:
    ///   [`super::passed_over`]), the first empty reply is offered alone, or -1 where there is none (0x007F1DA2), with the line's
    ///   NoVOIngame as the flag (12216, 0x007F1DE5; read where the flag is wanted, [`super::show_responses_continue`]).
    /// - Where it has none and the line is passed over, nothing is offered: the line's timer goes to 0 (`FSTP` at 0x007F1E66),
    ///   the count of lines passed over goes up one (+0x90, 0x007F1E70), and the answer is `Advance` with the first empty
    ///   reply, none for -1 (CALL at 0x007F1E78): [`ReplyOffer::PassedOn`], which the caller advances with.
    ///
    /// An offer goes to `GameModeDialog::ShowResponses` (0x00690B70; [`super::offered_replies`] has its order) only where
    /// dialogue mode was begun (+0x34, 0x007F1DF7), and then the count of lines passed over is 0 (0x007F1E22).
    pub fn offer_replies<L: Line>(&mut self, run: &mut Run<'_>, lines: &[Option<L>], npc: u32) -> ReplyOffer {
        // `GetLine` of the line the caller played or shows (+0x2C0): always one of the file's.
        let Some(l) = super::line_at(lines, npc) else {
            return ReplyOffer::Shown;
        };
        let mut available = Vec::new();
        for &i in l.children() {
            let Some(r) = super::line_at(lines, i).filter(|r| r.is_player()) else {
                continue;
            };
            if super::is_line_available(run.world, &mut *run.scripts, run.owner, &self.once, run.passed, i, r) {
                available.push(i);
            }
        }
        let empty = |i: u32| super::line_at(lines, i).is_none_or(|r| (run.text_empty)(r.text()));
        let worded = available.iter().any(|&i| self.ambient || !empty(i));
        if !worded && super::passed_over((run.text_empty)(l.text()), l) {
            self.timer = LineTimer::default();
            run.passed += 1;
            return ReplyOffer::PassedOn(available.first().copied());
        }
        if self.begun {
            self.replies = super::offered_replies(&available, self.ambient, |i| {
                super::line_at(lines, i).map_or((false, false), |r| (!(run.text_empty)(r.text()), r.fast_path()))
            });
        }
        run.passed = 0;
        self.passed = 0;
        ReplyOffer::Shown
    }

    /// The replies of the line shown (+0x2C0) offered now, as the dialogue mode offers them (`OfferReplies` 0x007F1A40 after
    /// its timer's offer). Nothing is passed on from here. +0x2C0 is the line `PlayLine` last played in a conversation not
    /// ambient (0x007F2197): one shown, which is never passed on, or one passed over whose replies had text at `PlayLine`'s
    /// own offer (0x007F21A2; with none it went on to the next line). The second is offered again only where the timer
    /// stood at 0 from a pass-through just before it (0x007F1E66), at the next update's tail or a Skip, and would be passed
    /// on (`Advance`, 0x007F1E78) only if every such reply's condition had turned false since `PlayLine`'s offer, with no
    /// script of the conversation run between the two: not ported.
    fn offer_shown<L: Line>(&mut self, run: &mut Run<'_>, lines: &[Option<L>]) {
        let npc = self.line;
        self.offer_replies(run, lines, npc);
    }

    /// The update's tail (`GameModeDialog::Update` 0x0068E1C7): the line's timer runs down by `dt`, and where it runs out the
    /// replies of the line shown are offered (`OfferReplies` CALL at 0x0068E210).
    pub fn tick_timer<L: Line>(&mut self, run: &mut Run<'_>, lines: &[Option<L>], dt: f32) {
        if self.timer.tick(dt) {
            self.offer_shown(run, lines);
        }
    }

    /// A dialogue gone. The mode is marked finished (`GameModeDialog::MarkFinished` 0x0068D810, its +0x2BC) and the
    /// controller's switch is made, whose leave of the dialogue mode (`GameModeDialog::Leave` 0x006910D0) deletes the
    /// conversation ([`Ending`], `~Conversation` 0x007F0F50) after the party's catch-up and the hostiles' reactivation,
    /// and before the next mode's enter and its event 60. The exe makes that switch at the head of the controller's next
    /// update (0x00641F9A); here it is made in this call, because the host drops the conversation on the next line: the
    /// same order inside the leave, a frame earlier. A conversation that is not the mode's (the mode is no longer 4: an
    /// ambient one, or a screen took the mode) is deleted here, as its own manager deletes it. The destructor sets
    /// +0x94 first, so its participants are no longer the scene's own (`World::object_in_dialog_or_cutscene`), runs the end
    /// action `end` (its answer dropped, 0x007F0FE8), then releases every participant ([`let_go`]), and leaves dialogue mode
    /// (`LeaveDialogueMode(false)`, CALL at 0x007F10A7): for a conversation that began it (+0x34, `begun`) the mode's
    /// `AbortConversation` (0x0068F470, [`super::abort_conversation`]) resumes the owner's effects; the owner is still the
    /// mode's (+0x170) unless the conversation went ambient, whose `EndConversation` reset it.
    pub fn close(&mut self, run: &mut Run<'_>, end: &impl Check) {
        let mut ending = Ending {
            owner: run.owner,
            ambient: self.ambient,
            begun: self.begun,
            participants: &mut self.participants,
            scripts: &mut *run.scripts,
            end,
            deleted: false,
        };
        if run.world.mark_dialogue_finished() {
            run.world.switch_mode_now_with(&mut ending);
        }
        if !ending.deleted {
            ending.delete_conversation(run.world);
        }
    }

    /// A conversation stopped without its end (an area transition, a load): its participants let go inside the controller's
    /// take, then the owner's ambient behaviour going on. The conversation's +0x2BC set (0x0068D810), the controller takes
    /// what was asked during it, the stack first (a mode asked from a reply), else its standing base mode, explore or combat,
    /// never the stack mode the conversation was asked from (`World::mark_dialogue_finished`). A cutscene a reply loaded
    /// (LoadCutscene) is such a stack request, its cut waiting with it (`World::load_cutscene`): the conversation ends into
    /// it. A line's own cut is not a mode request: it plays in mode 4 for its line.
    pub fn finish(&mut self, world: &mut World, scripts: &mut dyn Scripts) {
        let participants = &mut self.participants;
        world.leave_dialogue_with(|w| let_go(w, scripts, participants));
    }

    /// `GameModeDialog::HandleMessage_SkipDialogMessage` 0x0068DC10: a Skip of the conversation mode (Escape, the slideshow's
    /// click). Ignored while the lockout after a continue taken runs (+0x258 above 0, 0x0068DC5A). Otherwise the cancel-fade
    /// flag is set (+0x2C9, 0x0068DC67); a line's cut playing (`seek`: the player at +0x208 in state 3, which a line's cut
    /// keeps to its end and while it holds its last frame, 0x0068DC9F) is asked for its next skip marker
    /// (`SeekToNextSkipMarker` 0x007CF2E0), and one sought is all the Skip does (0x0068DCB1). With none, the cut is marked
    /// skipped (its +0x1B4, 0x0068DCCE), the replies of the line shown are offered where the timer has not (`OfferReplies`
    /// CALL at 0x0068DCFD, [`Playing::offer_replies`], read from `lines` with `run`'s world), and then a first reply that is
    /// the empty continue ([`Playing::first_reply_empty`]: the vector's -1 or a line with no text, 0x0068DD25-0x0068DD61) is
    /// taken (`TakeReply(0)`, 0x0068DD89: queued here, before the update that takes it at its start); with none to take the
    /// flag is cleared again (0x0068DDA3).
    pub fn handle_message_skip_dialog_message<L: Line>(
        &mut self,
        run: &mut Run<'_>,
        lines: &[Option<L>],
        fade: &mut CancelFade,
        seek: Option<&mut dyn FnMut() -> bool>,
    ) -> SkipDialog {
        if self.lockout.locked() {
            return SkipDialog::Ignored;
        }
        fade.skip();
        let cut_skipped = match seek {
            Some(seek) => {
                if seek() {
                    return SkipDialog::Sought;
                }
                true
            }
            None => false,
        };
        if self.timer.offer() {
            self.offer_shown(run, lines);
        }
        let took = !self.replies.is_empty() && self.first_reply_empty(lines, run.text_empty);
        if took {
            self.queued.get_or_insert(0);
        } else {
            fade.skip_took_nothing();
        }
        SkipDialog::Passed { cut_skipped, took }
    }

    /// Whether the line's cut holds its replies back: `shown` (the line shown) has a cut that plays (not a Skip line's), and
    /// its replies are not yet offered (`GameModeDialog::Update`'s cut path, 0x0068DE4E, runs no voice's end; the movie shows
    /// no reply before the offer).
    pub fn cut_holds_replies<L: Line>(&self, shown: Option<&L>) -> bool {
        shown.is_some_and(|l| self.plays_cut(l)) && !self.timer.offered()
    }

    /// The line's cut was made: `ShowLine`'s cut branch writes its length to the line's timer, less the lead
    /// (0x0068E5BE-0x0068E5FF, then the tail 0x0068EBFC).
    pub fn cut_line_shown(&mut self, length: f32) {
        self.timer.show(Some(length));
    }

    /// Whether the conversation's line has a voice playing at `now` (the player's lines speaking, +0xE8, which
    /// `CutscenePlayer::IsFinished` 0x007CD290 waits on for a PlayUntilVo cut).
    pub fn voice_speaking(&self, now: f32) -> bool {
        self.voice_until.is_some_and(|t| now < t)
    }

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `GameModeDialog::Update` sees it: the replies
    /// of the line shown are offered at once where the line's timer has not offered them (0x0068DE8E; `OfferReplies` CALL at
    /// 0x0068DE9D, [`Playing::offer_replies`], read from `lines` with `run`'s world), and a lone reply that is empty, with the
    /// offer showing no "(Continue.)", is then taken by itself (0x0068DED1: one reply, whose text is empty, and +0x1B4 clear).
    pub fn cut_finished<L: Line>(&mut self, run: &mut Run<'_>, lines: &[Option<L>], shows_continue: bool) {
        if self.timer.offer() {
            self.offer_shown(run, lines);
        }
        let first_empty = self.first_reply_empty(lines, run.text_empty);
        if !shows_continue && crate::game_modes::staging::lone_reply(self.replies.len(), first_empty) {
            self.continue_now = true;
        }
    }

    /// The conversation's voice began, `seconds` long, at `now`: where the line's voice was pending (a line cut's, or a
    /// line's own) it ends then.
    pub fn voice_began(&mut self, now: f32, seconds: f32) {
        if self.voice_until == Some(f32::INFINITY) {
            self.voice_until = Some(now + seconds);
        }
    }

    /// A line cut with no voice of its own, its speak-line actions being all the voice it has (DAOLib dev/PLOTS.md, "the
    /// line's own voice isn't played"): the line is not voiced after all, and what waits on its voice goes on.
    pub fn cut_is_silent(&mut self, now: f32) {
        if self.spoken {
            self.spoken = false;
            self.voice_until = Some(now);
        }
    }

    /// Whether the line's replies are on offer: past the line's offer time, not held back by its cut. In the game they are
    /// not shown before, so there is nothing to choose.
    pub fn offering(&self, held: bool) -> bool {
        !self.replies.is_empty() && self.timer.offered() && !held
    }

    /// Whether a reply chosen now would be taken ([`Playing::select_reply`]): the replies on offer, and the lockout after
    /// a continue taken not running (`HandleMessage_SelectResponseMessage` 0x0068D050 returns while +0x258 is above 0,
    /// 0x0068D0A6).
    pub fn accepts_reply(&self, held: bool) -> bool {
        self.offering(held) && !self.lockout.locked()
    }

    /// `GameModeDialog::TakeReply` (0x0068D8F0): the offered reply `index` taken, as the update (0x0068DDF7), a Skip's first
    /// empty reply (0x0068DD20) and a script's `SENDDIALOGREPLY` take it. Answers the reply that `Conversation::Advance`
    /// (0x007F1910, the caller's) goes on with, [`None`] for the line's own continue (-1, 0x0068D9FE), or no answer for an
    /// index past the offered replies (0x0068D9DC: nothing journalled, nothing advanced). A reply line whose text is not
    /// empty (`text_empty`, the talk tables; `LocString::GetText`'s length tested at 0x0068DB6E) is added to the journal as
    /// the player's (`Journal::AddPlayerConversationLine` 0x006F26B0, CALL at 0x0068DB86).
    ///
    /// Before that it stops the last line's speaker's voice (`AnimBase::StopVoice` 0x00A5D360, CALL at 0x0068D987) and,
    /// for a line marked RevertAnim (+0x2C8), plays its pause (row 1, 0x0068D9B5), the line having had no cut (+0x20C,
    /// 0x0068D93D): the host does both as the next line's voice is asked for, or as the conversation ends. So the voice
    /// asked for is forgotten here, and the line shown next is voiced again even where the reply leads back to the same
    /// line (its `ShowLine` 0x0068E250 runs again in full).
    pub fn take_reply<L: Line>(
        &mut self,
        world: &mut World,
        lines: &[Option<L>],
        text_empty: &dyn Fn(u32) -> bool,
        index: usize,
    ) -> Option<Option<u32>> {
        let reply = *self.replies.get(index)?;
        self.voiced = None;
        let reply = (reply != super::NO_REPLY).then_some(reply);
        if let Some(text) = reply
            .and_then(|r| super::line_at(lines, r))
            .map(|r| r.text())
            .filter(|&t| !text_empty(t))
        {
            world.journal.add_player_line(text);
        }
        Some(reply)
    }

    /// A reply chosen, index `index` of the offered ones (`HandleMessage_SelectResponseMessage` 0x0068D050): refused while
    /// the lockout runs (0x0068D0A6), or where the reply has no text and the line shows no "(Continue.)" (`continue_text`,
    /// +0x1B4; `offered` as [`super::handle_select_response_message`] takes it); else `QueueReply` (0x0068D020) writes it to
    /// the slot the next update takes (+0x254, 0x0068D03D), over any reply already there, so one choice is one reply taken.
    /// An index past the offered replies is refused (0x0068D03B). Answers whether it was queued.
    pub fn select_reply(&mut self, continue_text: bool, offered: &[Option<bool>], index: usize) -> bool {
        let queued = super::handle_select_response_message(false, self.lockout.left(), continue_text, offered, index)
            && index < self.replies.len();
        if queued {
            self.queued = Some(index);
        }
        queued
    }

    /// `GameModeDialog::HandleMessage_SelectResponseMessage` 0x0068D050: a reply chosen ([`Playing::select_reply`]) that
    /// `QueueReply` took (0x0068D160) is told to the conversation movie, `Conversation.HandleResponseSelection` with the index
    /// as its one argument in decimal (`ECString::FromLong` 0x004C2770), sent as an `InvokeCallbackMessage` (0x0068D20D) that
    /// the GUI plays into the movie when it is loaded. A reply refused tells it nothing. Answers the call to post.
    pub fn handle_select_response_message(
        &mut self,
        continue_text: bool,
        offered: &[Option<bool>],
        index: usize,
    ) -> Option<crate::gui::views::Invoke> {
        self.select_reply(continue_text, offered, index)
            .then(|| crate::gui::views::Invoke {
                argument: Some(index.to_string()),
                ..crate::gui::views::Invoke::new(
                    crate::gui::views::CONVERSATION_MOVIE,
                    RESPONSE_SELECTION_OBJECT,
                    RESPONSE_SELECTION_METHOD,
                )
            })
    }
}

/// What `OfferReplies` (0x007F1A40, [`Playing::offer_replies`]) did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyOffer {
    /// The replies were offered (where dialogue mode was begun) and the count of lines passed over is 0: answers true.
    Shown,
    /// The line is passed over with no reply that has text: its answer is `Advance` (0x007F1910) with this reply, the first
    /// empty one available, none for the -1 of a line with none.
    PassedOn(Option<u32>),
}

/// What a Skip did ([`Playing::handle_message_skip_dialog_message`], 0x0068DC10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipDialog {
    /// Ignored while the lockout runs (0x0068DC5A): nothing changed, no marker sought.
    Ignored,
    /// The line's cut sought its next skip marker (0x0068DCB1): the replies are not offered, the cancel-fade flag stays set.
    Sought,
    /// No marker sought, and the replies offered. `cut_skipped`: a line's cut was playing and had no marker left, so the
    /// player is marked skipped (its +0x1B4, 0x0068DCCE: its sounds stopped and its faces' fade cancelled as it is let go,
    /// `~ActionSound` 0x007D9209, `~ActionAnimateFace` 0x007D9944). `took`: the empty continue taken.
    Passed { cut_skipped: bool, took: bool },
}

/// The participants let go as `~Conversation` does (0x007F0F50): every bound one released (`ReleaseAllParticipants`
/// 0x007F0870(0): `ReleaseLookAt` 0x007F2800, its looks built again from what it has equipped, the helmet the cuts took off
/// back on), then every one listed has its look-at put back ([`super::conversation_end_look_ats`], the loop at 0x007F1000),
/// and the list gone with the conversation, so none of them frozen.
pub fn let_go(world: &mut World, scripts: &mut dyn Scripts, participants: &mut Participants) {
    let released = participants.release_all(false);
    release_effects(world, scripts, &released);
    let listed = participants.ids();
    super::conversation_end_look_ats(world, &listed);
    erase(world, &listed);
}

/// The gender `Conversation::BuildVoiceOverName` compares the party leader's with (`CMP ..., 2` at 0x007F2C2A): 2, a woman.
const VOICE_FEMALE_GENDER: i32 = 2;

/// Whether a line's voice is looked for as `_f` first: `BuildVoiceOverName` (0x007F2B70) takes the party leader (the party's
/// attribute +0x1E8, then `GetCreatureById`, whose null answer is `_m`, 0x007F2C1F) and asks for the female event when that
/// creature's gender is 2 (0x007F2C2A); the voice is the `_f` event where it exists (0x007F2C5E), else `_m`. The speaker's own
/// gender is never read, so a bark's voice follows the leader as a conversation's does.
pub fn voice_female(world: &World) -> bool {
    world
        .get(world.party_state.leader)
        .is_some_and(|l| l.state.get("gender") == Some(&VOICE_FEMALE_GENDER))
}

/// The suffix of a line's voice for a female party leader (the wide string at 0x00B2466C).
pub const VOICE_SUFFIX_FEMALE: &str = "_f";
/// The suffix of a line's voice otherwise (the wide string at 0x00B23654).
pub const VOICE_SUFFIX_MALE: &str = "_m";

/// What `BuildVoiceOverName` (0x007F2B70) writes: the voice's event path (`outEventPath`, 0x007F2CAA) and the line's name
/// (`outLineName`, 0x007F2CF2), the strref in decimal (`FromUnsignedLong` 0x004C2840) with the same suffix: the name of the
/// line's sample and of its face (`<line>.fxe`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceOverName {
    pub event: String,
    pub line: String,
}

/// `Conversation::BuildVoiceOverName` (0x007F2B70): the voice of a line of a bank, the event `<bank>/VO/<strref>` (the format at
/// 0x007F2BEF) and the line `<strref>`, each with `_f` where the party leader is a woman ([`voice_female`]) and the bank has
/// that event (`SoundManager::EventExists`, 0x007F2C5E), else with `_m`, which is not looked for.
///
/// The event's strref is written signed (`%ls/VO/%ld`, the wide string at 0x00B24674) and the line's unsigned
/// (`FromUnsignedLong`'s `%lu`, 0x007F2CCC): a line with no text, which `ShowLine` hands over unguarded (0x0068E89C), is
/// the event `<bank>/VO/-1_m` and the line `4294967295_m`.
///
/// Left: the client app not yet made (0x007F2BFF), which no caller in play meets; the null tests of the two outputs
/// (0x007F2C8E, 0x007F2CC3), which only skip a write the caller did not ask for, where both are returned here.
pub fn build_voice_over_name(
    bank: &str,
    strref: u32,
    leader_female: bool,
    event_exists: impl Fn(&str) -> bool,
) -> VoiceOverName {
    let base = format!("{bank}/VO/{}", strref.cast_signed());
    let suffix = if leader_female && event_exists(&format!("{base}{VOICE_SUFFIX_FEMALE}")) {
        VOICE_SUFFIX_FEMALE
    } else {
        VOICE_SUFFIX_MALE
    };
    VoiceOverName {
        event: format!("{base}{suffix}"),
        line: format!("{strref}{suffix}"),
    }
}

/// Whether the hero is female (gender 2), who hears a line's female voice where there is one.
pub fn hero_female(world: &World) -> bool {
    world
        .get(world.hero())
        .is_some_and(|h| h.state.get("gender") == Some(&VOICE_FEMALE_GENDER))
}

impl Playing {
    /// `Conversation::MakeLineCutscene` (0x007F0960), what it does to the participants once the line's cut is built (the null
    /// test at 0x007F0AFE returns before it): for a StageAtCurrentLocation line (0x007F0B5C) every participant but the line's
    /// `speaker` (`LineSpeaker` 0x007F0210) and the conversation's own player (+0x30, read from `this` at 0x007F0C15: the
    /// start line's, none after the ambient switch, not the party's leader of now) is released
    /// ([`Participants::release_others`]); any other line's cut releases no one. Answers the released, for the caller's
    /// `release_effects`.
    ///
    /// The cut itself is the app's (crates/paragon/src/conversation/cutscene.rs `follow_dialogue`): the choice of the named
    /// `.cut` or the line's own (0x007F09D0), the camera offset handed on (0x007F0B19) and the stage speaker (0x007F0B71)
    /// are read from the install there. Not ported: the player's back-pointers (0x007F0B04) and its blocking load
    /// (0x007F0B2B), which are the exe's object links and resource streaming.
    pub fn make_line_cutscene(&mut self, stage_at_current_location: bool, speaker: u32) -> Vec<Released> {
        if !stage_at_current_location {
            return Vec::new();
        }
        self.participants.release_others(speaker, self.player)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::ReleaseShown;
    use crate::world::state::object::ObjectType;

    #[derive(Clone, Default)]
    struct C {
        script: String,
        parameter: i32,
    }

    impl Check for C {
        fn plot(&self) -> &str {
            ""
        }
        fn flag(&self) -> i32 {
            -1
        }
        fn test(&self) -> u8 {
            1
        }
        fn script(&self) -> &str {
            &self.script
        }
        fn parameter(&self) -> i32 {
            self.parameter
        }
    }

    #[derive(Clone, Default)]
    struct L {
        player: bool,
        speaker: String,
        text: u32,
        ambient: bool,
        action: C,
        children: Vec<u32>,
        cutscene: bool,
        condition: C,
        fast: bool,
        switches: Vec<(String, i32)>,
        visibility: i32,
    }

    impl Line for L {
        type Check = C;
        fn is_player(&self) -> bool {
            self.player
        }
        fn speaker(&self) -> &str {
            &self.speaker
        }
        fn text(&self) -> u32 {
            self.text
        }
        fn ambient(&self) -> bool {
            self.ambient
        }
        fn visibility(&self) -> i32 {
            self.visibility
        }
        fn condition(&self) -> &C {
            &self.condition
        }
        fn action(&self) -> &C {
            &self.action
        }
        fn children(&self) -> &[u32] {
            &self.children
        }
        fn fast_path(&self) -> bool {
            self.fast
        }
        fn skip(&self) -> bool {
            false
        }
        fn has_cutscene(&self) -> bool {
            self.cutscene
        }
        fn switches(&self) -> &[(String, i32)] {
            &self.switches
        }
    }

    /// Scripts that all run and answer nothing, recording which ran.
    #[derive(Default)]
    struct Ran(Vec<String>);

    impl Scripts for Ran {
        fn run(&mut self, _: &mut World, name: &str, _: u32) -> Result<Option<i32>, String> {
            self.0.push(name.to_owned());
            Ok(None)
        }
        fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
            None
        }
        fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
    }

    /// The speakers whose barks a line cleared.
    #[derive(Default)]
    struct Cleared(Vec<u32>);

    impl ClearBarks for Cleared {
        fn clear_speaker(&mut self, _: &mut World, _: &mut dyn Scripts, speaker: u32) {
            self.0.push(speaker);
        }
    }

    /// The fixture's talk tables: every string but id 0 and no id has text.
    fn text_empty(id: u32) -> bool {
        id == 0 || id == u32::MAX
    }

    fn playing_of(owner: u32, player: u32) -> Playing {
        let mut playing = Playing::new(owner, "", "", 0, HashSet::new(), false);
        playing.player = player;
        playing
    }

    /// `GameModeDialog::ResetConversationState` (0x0068F420) writes 0.0 to the line timer (+0x2C4, the `FSTP` at
    /// 0x0068F429): a conversation the mode takes starts with its timer at 0, not below it, so no reply is on offer until a
    /// line is shown, whatever the last conversation's timer was.
    #[test]
    fn reset_conversation_state_0x0068f420_starts_the_line_timer_at_zero() {
        let mut last = playing_of(9, 1);
        last.replies = vec![3];
        last.timer.offer();
        assert!(last.timer.offered());
        drop(last);
        let mut next = playing_of(9, 1);
        assert_eq!(next.timer, LineTimer::default());
        assert!(!next.timer.offered());
        next.replies = vec![3];
        assert!(!next.offering(false), "nothing offered before a line is shown");
    }

    /// Shows the line 0 of `lines` in `owner`'s conversation `playing` (`PlayLine` 0x007F1EF0, its `ShowLine`).
    fn show_first(world: &mut World, owner: u32, playing: &mut Playing, lines: &[Option<L>]) -> bool {
        let mut scripts = Ran::default();
        let mut run = Run {
            world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        playing.show_line(&mut run, lines, 0, &mut Cleared::default())
    }

    /// `GameModeDialog::ShowLine` 0x0068E250: a forced conversation's line (a slideshow's, +0x20D tested at 0x0068E476) is not
    /// staged: no cut is made for it, so the timer is not zeroed to wait on one and no cut holds its replies, and with no length
    /// written the common tail takes the lead off what the timer held (0x0068EBFC). A conversation not forced makes the line's
    /// cut, whose replies wait on it.
    #[test]
    fn game_mode_dialog_show_line_0x0068e250_stages_nothing_for_a_slideshow() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let lines = vec![Some(L {
            text: 5,
            cutscene: true,
            ..Default::default()
        })];
        let shown = lines[0].as_ref();
        let mut slides = Playing::new(owner, "", "", 0, HashSet::new(), true);
        slides.timer.show(Some(2.3));
        assert!(show_first(&mut world, owner, &mut slides, &lines));
        assert!(!slides.stages_line());
        assert!(!slides.plays_cut(shown.unwrap()));
        assert!((slides.timer.seconds() - 2.0).abs() < 1e-6, "no cut waited on");
        assert!(!slides.cut_holds_replies(shown));
        slides.timer.show(None);
        assert!((slides.timer.seconds() - 1.7).abs() < 1e-6, "the lead off what it held");
        let mut talk = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        talk.timer.show(Some(2.3));
        assert!(show_first(&mut world, owner, &mut talk, &lines));
        assert!(talk.stages_line());
        assert!(talk.plays_cut(shown.unwrap()));
        assert_eq!(talk.timer.seconds(), 0.0, "waiting on the cut");
        assert!(talk.cut_holds_replies(shown));
    }

    /// `GameModeDialog::ShowLine` 0x0068E250 (0x0068E35A-0x0068E3D4, before the +0x20D test at 0x0068E476): every line shown is
    /// added to the journal with its speaker's name strref and its own, a slideshow's as much as any other.
    #[test]
    fn game_mode_dialog_show_line_0x0068e250_adds_the_journal_line_for_a_slideshow_too() {
        let lines = vec![Some(L {
            text: 5,
            ..Default::default()
        })];
        for slideshow in [false, true] {
            let mut world = World::default();
            let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
            let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            world.get_mut(owner).unwrap().state.insert("name_strref", 4242);
            let mut playing = Playing::new(owner, "", "", 0, HashSet::new(), slideshow);
            assert!(show_first(&mut world, owner, &mut playing, &lines));
            assert_eq!(world.journal.conversations[0], [[4242, 5, 0]]);
        }
    }

    /// `GameModeDialog::ShowLine` 0x0068E250 (`SetLookAtTarget` at 0x0068E678 and 0x0068E6BC, on the branch at 0x0068E60A): the
    /// speaker and the camera partner are set to look at each other by a staged line with no cut only; a line's cut
    /// (0x0068E549 not taken) and a slideshow's line (0x0068E485 not taken) set no look-at.
    #[test]
    fn game_mode_dialog_show_line_0x0068e250_sets_look_ats_for_a_staged_line_with_no_cut() {
        let plain = L::default();
        let cut = L {
            cutscene: true,
            ..Default::default()
        };
        let talk = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        assert!(talk.sets_look_ats(&plain));
        assert!(!talk.sets_look_ats(&cut));
        let slides = Playing::new(9, "", "", 0, HashSet::new(), true);
        assert!(!slides.sets_look_ats(&plain));
        assert!(!slides.sets_look_ats(&cut));
    }

    /// `GameModeDialog::ShowLine` 0x0068E250, a line's cut (0x0068E5BE-0x0068E5FF, then the tail 0x0068EBFC): the timer is the cut's
    /// run time, or [`crate::game_modes::staging::NO_VOICE_SECONDS`] where the cut plays until its voice and the line is NoVOIngame, less
    /// [`crate::game_modes::staging::LINE_LEAD`], none below 0.
    #[test]
    fn game_mode_dialog_show_line_0x0068e250_times_a_line_cut_by_its_run_time() {
        use crate::game_modes::staging::{LINE_LEAD, NO_VOICE_SECONDS, cut_line_length};
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        playing.cut_line_shown(cut_line_length(4.3, false, false));
        assert!((playing.timer.seconds() - (4.3 - LINE_LEAD)).abs() < 1e-6);
        playing.cut_line_shown(cut_line_length(4.3, true, true));
        assert!((playing.timer.seconds() - (NO_VOICE_SECONDS - LINE_LEAD)).abs() < 1e-6);
        playing.cut_line_shown(cut_line_length(4.3, true, false));
        assert!((playing.timer.seconds() - (4.3 - LINE_LEAD)).abs() < 1e-6);
        playing.cut_line_shown(cut_line_length(4.3, false, true));
        assert!((playing.timer.seconds() - (4.3 - LINE_LEAD)).abs() < 1e-6);
        playing.cut_line_shown(cut_line_length(0.1, false, false));
        assert_eq!(playing.timer.seconds(), 0.0, "none below 0");
        assert!(!playing.timer.offered());
    }

    /// Ends `owner`'s conversation `playing`, begun, through its destructor's leave (`Playing::close`); the effects asked for.
    fn close_begun(
        world: &mut World,
        owner: u32,
        playing: &mut Playing,
    ) -> Vec<(u32, crate::world::state::effects_holder::HolderEffects)> {
        playing.begun = true;
        let mut scripts = Ran::default();
        let mut run = Run {
            world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        playing.close(&mut run, &C::default());
        std::mem::take(&mut run.world.effects_requests)
    }

    /// `ResetConversationState` (0x0068F420) puts -1 in the mode's owner (+0x170, 0x0068F43E): a conversation gone ambient,
    /// whose `EndConversation` (0x0068F640) ran the reset, leaves `AbortConversation` (0x0068F470) no owner at its teardown,
    /// so no effects are resumed; one not ambient still has its owner there, whose effects are resumed.
    #[test]
    fn reset_conversation_state_0x0068f420_leaves_an_ambient_conversations_abort_no_owner() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let mut ambient = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        ambient.ambient = true;
        assert!(close_begun(&mut world, owner, &mut ambient).is_empty());
        let mut dialogue = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(
            close_begun(&mut world, owner, &mut dialogue),
            [(owner, crate::world::state::effects_holder::HolderEffects::Resume)]
        );
    }

    /// `~Conversation` (0x007F0F50) calls `LeaveDialogueMode(false)` (CALL at 0x007F10A7): a conversation whose dialogue mode
    /// was never begun (+0x34 clear, 0x007EED9B `jz`) is not aborted, so its owner's effects are not resumed.
    #[test]
    fn leave_dialogue_mode_0x007eed70_does_not_abort_a_conversation_never_begun_at_its_teardown() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        assert!(!playing.begun);
        let mut scripts = Ran::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        playing.close(&mut run, &C::default());
        assert!(run.world.effects_requests.is_empty(), "no AbortConversation");
    }

    /// Scripts that log, in the order called, each script run and each look-at released, with what the world held then:
    /// whether the conversation was ending (+0x94) and how many eye offsets the destructor's loop had let go.
    #[derive(Default)]
    struct Seen(Vec<String>);

    impl Scripts for Seen {
        fn run(&mut self, world: &mut World, name: &str, _: u32) -> Result<Option<i32>, String> {
            self.0.push(format!("run {name} ending={}", world.conversation_ending));
            Ok(None)
        }
        fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(&mut self, world: &mut World, id: u32) -> Option<ReleaseShown> {
            self.0.push(format!(
                "release {id} ending={} looks={}",
                world.conversation_ending,
                world.eye_offset_releases.len()
            ));
            None
        }
        fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
    }

    /// A world with an owner creature in an area, and two more creatures: the owner, `a` and `b`.
    fn three_creatures() -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let a = world.add(ObjectType::Creature, "ca", "ca", area, Vec3::ZERO);
        let b = world.add(ObjectType::Creature, "cb", "cb", area, Vec3::ZERO);
        (world, owner, a, b)
    }

    /// Runs `playing`'s destructor (`Playing::close`) with the end action's script `end`; the scripts' log.
    fn close_logged(world: &mut World, owner: u32, playing: &mut Playing, end: &str) -> Vec<String> {
        let mut scripts = Seen::default();
        let mut run = Run {
            world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        let end = C {
            script: end.into(),
            parameter: 0,
        };
        playing.close(&mut run, &end);
        scripts.0
    }

    /// `~Conversation` (0x007F0F50) sets +0x94 first (0x007F0F80), so the end action (0x007F0FE8) and the release of each
    /// participant (0x007F0FF1) both run with the conversation ending.
    #[test]
    fn conversation_dtor_0x007f0f50_is_ending_through_its_end_action_and_release() {
        let (mut world, owner, a, _) = three_creatures();
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        playing.participants.bind_participant(a);
        assert!(!world.conversation_ending);
        let log = close_logged(&mut world, owner, &mut playing, "end");
        assert_eq!(
            log,
            [
                "run end ending=true".to_owned(),
                format!("release {a} ending=true looks=0")
            ]
        );
    }

    /// `~Conversation` (0x007F0F50) runs the file's end action once (`RunAction`, CALL at 0x007F0FE8) before it releases
    /// any participant (`ReleaseAllParticipants`, CALL at 0x007F0FF1).
    #[test]
    fn conversation_dtor_0x007f0f50_runs_the_end_action_once_before_the_release() {
        let (mut world, owner, a, b) = three_creatures();
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        playing.participants.bind_participant(a);
        playing.participants.bind_participant(b);
        let log = close_logged(&mut world, owner, &mut playing, "end");
        assert_eq!(log.iter().filter(|l| l.starts_with("run ")).count(), 1);
        assert!(log[0].starts_with("run end"), "the end action first: {log:?}");
    }

    /// `ReleaseAllParticipants(0)` (0x007F0870, CALL at 0x007F0FF1) releases every bound participant, in list order, and
    /// leaves one that was listed but never bound alone.
    #[test]
    fn conversation_dtor_0x007f0f50_releases_only_the_bound_participants() {
        let (mut world, owner, a, b) = three_creatures();
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        playing.participants.add_participant(owner);
        playing.participants.bind_participant(a);
        playing.participants.bind_participant(b);
        let log = close_logged(&mut world, owner, &mut playing, "");
        let released: Vec<&String> = log.iter().filter(|l| l.starts_with("release ")).collect();
        assert_eq!(
            released,
            [
                &format!("release {a} ending=true looks=0"),
                &format!("release {b} ending=true looks=0")
            ]
        );
    }

    /// The loop over the participant list (0x007F1000 to 0x007F109E) runs after the release (no eye offset let go while
    /// any participant is released) and visits every participant, bound or not, in list order. For each creature it clears
    /// and stops keeping the eye offset (0x007F1071, 0x007F1083), clears slot 1 (`SetLookAtTarget(-1, 1)` at 0x007F108A)
    /// and resumes the look-at (`ResumeLookAt` at 0x007F1091).
    #[test]
    fn conversation_dtor_0x007f0f50_puts_back_every_participants_look_at_after_the_release() {
        let (mut world, owner, a, b) = three_creatures();
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        playing.participants.add_participant(a);
        playing.participants.bind_participant(b);
        let log = close_logged(&mut world, owner, &mut playing, "");
        assert_eq!(log, [format!("release {b} ending=true looks=0")]);
        assert_eq!(world.eye_offset_releases, [a, b]);
        assert_eq!(world.talk_look_ats, [(a, None), (b, None)]);
        assert_eq!(world.look_resumes, [a, b]);
    }

    /// `GetCreatureById` (0x005D58C0, CALL at 0x007F105D) finds no creature for a placeable or for an id with no object:
    /// those get no look-at writes (`JZ` at 0x007F1066), and the loop continues to the creature after them.
    #[test]
    fn conversation_dtor_0x007f0f50_skips_the_look_at_of_what_is_no_creature() {
        let (mut world, owner, a, _) = three_creatures();
        let area = world.get(owner).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let gone = 9999;
        assert!(world.get(gone).is_none());
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        playing.participants.add_participant(chest);
        playing.participants.add_participant(gone);
        playing.participants.add_participant(a);
        close_logged(&mut world, owner, &mut playing, "");
        assert_eq!(world.eye_offset_releases, [a]);
        assert_eq!(world.talk_look_ats, [(a, None)]);
        assert_eq!(world.look_resumes, [a]);
    }

    /// The participant list goes with the conversation (`_Tidy` of +0x70 at 0x007F10AE): none of the participants it
    /// admitted is still frozen once it is deleted.
    #[test]
    fn conversation_dtor_0x007f0f50_holds_none_of_its_participants_after() {
        let (mut world, owner, a, b) = three_creatures();
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        admit(&mut world, &mut playing.participants, a);
        admit(&mut world, &mut playing.participants, b);
        playing.participants.bind_participant(b);
        assert!(world.frozen.contains(&a) && world.frozen.contains(&b));
        close_logged(&mut world, owner, &mut playing, "");
        assert!(world.frozen.is_empty());
        assert!(!world.conversation_ending, "the host clears +0x94 with the object gone");
    }

    /// `~Conversation` (0x007F0F50) leaves dialogue mode last (`LeaveDialogueMode(false)`, CALL at 0x007F10A7, after the
    /// loop's end at 0x007F10A3): a conversation that began the mode (+0x34) has it aborted, which resumes its owner's
    /// effects, with every participant's look-at put back as well; one that never began it has only the look-ats.
    #[test]
    fn conversation_dtor_0x007f0f50_leaves_dialogue_mode_after_the_look_ats() {
        for begun in [true, false] {
            let (mut world, owner, a, _) = three_creatures();
            let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
            playing.begun = begun;
            playing.participants.add_participant(owner);
            playing.participants.add_participant(a);
            close_logged(&mut world, owner, &mut playing, "");
            assert_eq!(world.look_resumes, [owner, a], "begun {begun}");
            let resumed =
                world.effects_requests == [(owner, crate::world::state::effects_holder::HolderEffects::Resume)];
            assert_eq!(resumed, begun, "the owner's effects resumed only by a mode begun");
            assert_eq!(world.effects_requests.is_empty(), !begun);
        }
    }

    /// A conversation stopped without its end (`Playing::finish`: an area transition or a load) is deleted all the same, so
    /// its destructor's loop (0x007F1000) puts back each participant's look-at too.
    #[test]
    fn conversation_dtor_0x007f0f50_puts_back_the_look_ats_of_a_conversation_stopped() {
        let (mut world, owner, a, b) = three_creatures();
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        playing.participants.add_participant(a);
        playing.participants.bind_participant(b);
        playing.finish(&mut world, &mut Seen::default());
        assert_eq!(world.eye_offset_releases, [a, b]);
        assert_eq!(world.talk_look_ats, [(a, None), (b, None)]);
        assert_eq!(world.look_resumes, [a, b]);
    }

    /// PlayLine (0x007F1EF0) and HasParticipant (0x007F0930): every line's speaker joins the participants and is frozen while
    /// it stays listed, a third party (a companion interjecting) as much as the owner; a line spoken clears its speaker's
    /// barks (0x007F20DD); the first line shown begins dialogue mode once (BeginOnce 0x007EED30) and opens the journal's
    /// record, each line recorded with its speaker's current name strref (ShowLine 0x0068E381).
    #[test]
    fn a_lines_speaker_is_frozen_as_a_participant() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let alistair = world.add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            area,
            Vec3::new(2.0, 0.0, 0.0),
        );
        // Its name's strref now, as SetLocName left it (ShowLine 0x0068E381 reads the object's +0xD4).
        world.get_mut(alistair).unwrap().state.insert("name_strref", 4242);
        let mut scripts = Ran::default();
        let lines = vec![
            Some(L {
                text: 5,
                ..Default::default()
            }),
            Some(L {
                speaker: "alistair".into(),
                text: 7,
                ..Default::default()
            }),
        ];
        let mut playing = playing_of(owner, world.hero());
        let mut cleared = Cleared::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        assert!(playing.show_line(&mut run, &lines, 0, &mut cleared));
        assert!(
            playing.begin_due && playing.begun,
            "the first line shown begins dialogue mode"
        );
        playing.begin_due = false;
        assert!(!run.world.frozen.contains(&alistair));
        assert!(playing.show_line(&mut run, &lines, 1, &mut cleared));
        assert!(!playing.begin_due, "begun once");
        assert!(run.world.frozen.contains(&alistair), "the interjecting speaker is held");
        assert_eq!(cleared.0, [owner, alistair]);
        assert_eq!(
            run.world.journal.conversations[0],
            [[u32::MAX, 5, 0], [4242, 7, 0]],
            "the journal names each speaker by its object's name strref, none for one with none"
        );
        // The conversation gone: none of them frozen.
        let_go(run.world, run.scripts, &mut playing.participants);
        assert!(run.world.frozen.is_empty());
    }

    /// `GameModeDialog::BeginConversation` (0x006913E0), from `BeginOnce` (0x007EED30): the first line shown begins dialogue
    /// mode, and with it opens one journal record (`BeginConversationRecord`, 0x0069156F) before the line is added to it
    /// (`ShowLine` 0x0068E3D4); later lines neither begin it again nor open another record, and each is shown (the answer 1,
    /// 0x006918BD).
    #[test]
    fn begin_conversation_0x006913e0_begins_once_and_opens_one_journal_record() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let mut scripts = Ran::default();
        let lines = vec![
            Some(L {
                text: 5,
                ..Default::default()
            }),
            Some(L {
                text: 6,
                ..Default::default()
            }),
        ];
        let mut playing = playing_of(owner, world.hero());
        let mut cleared = Cleared::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        assert!(run.world.journal.conversations.is_empty());
        assert!(playing.show_line(&mut run, &lines, 0, &mut cleared));
        assert!(playing.begun && playing.begin_due);
        assert_eq!(run.world.journal.conversations.len(), 1, "one record opened");
        assert_eq!(run.world.journal.conversations[0].len(), 1, "the first line in it");
        playing.begin_due = false;
        assert!(
            playing.show_line(&mut run, &lines, 1, &mut cleared),
            "a later line is shown"
        );
        assert!(!playing.begin_due, "not begun again");
        assert_eq!(run.world.journal.conversations.len(), 1, "no second record");
        assert_eq!(run.world.journal.conversations[0].len(), 2);
    }

    /// PlayLine's ambient switch (0x007F2000..0x007F2069): an ambient line releases the participants, takes the player off the
    /// list and makes the conversation ambient; its marks and its action wait for the ambient manager's request, so nothing
    /// of it runs here.
    #[test]
    fn the_first_ambient_line_makes_the_conversation_ambient() {
        let mut world = World::default();
        let mut scripts = Ran::default();
        let hero = world.hero();
        let lines = vec![
            Some(L::default()),
            Some(L {
                ambient: true,
                action: C {
                    script: "s".into(),
                    parameter: 2,
                },
                ..Default::default()
            }),
        ];
        let mut playing = playing_of(9, hero);
        admit(&mut world, &mut playing.participants, 9);
        admit(&mut world, &mut playing.participants, hero);
        let mut cleared = Cleared::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner: 9,
            passed: 0,
        };
        assert!(playing.show_line(&mut run, &lines, 0, &mut cleared));
        assert!(!playing.ambient, "a line not ambient changes nothing");
        assert!(playing.show_line(&mut run, &lines, 1, &mut cleared));
        assert!(playing.ambient);
        assert!(!run.world.frozen.contains(&hero), "the player is off the list");
        assert!(scripts.0.is_empty(), "the ambient line's action waits for its request");
    }

    /// `OfferReplies` 0x007F1A40, `ShowResponses` 0x00690B70: an NPC line with no reply child offers the empty "continue"
    /// (-1, 0x007F1DA2), which the mode's update then takes by itself when its voice ends; a line whose only reply has no
    /// text offers that reply (0x007F1C28). Each is offered at its timer's run out (0x0068E210), not at its show.
    #[test]
    fn offer_replies_0x007f1a40_a_shown_line_with_no_worded_reply_offers_the_first_empty_or_continue() {
        let mut world = World::default();
        let mut scripts = Ran::default();
        let lines = vec![
            Some(L {
                text: 5,
                ..Default::default()
            }),
            Some(L {
                text: 5,
                children: vec![2],
                ..Default::default()
            }),
            Some(L {
                player: true,
                text: u32::MAX,
                ..Default::default()
            }),
        ];
        let mut playing = playing_of(9, world.hero());
        let mut cleared = Cleared::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner: 9,
            passed: 0,
        };
        assert!(playing.show_line(&mut run, &lines, 0, &mut cleared));
        playing.tick_timer(&mut run, &lines, 1.0);
        assert_eq!(
            playing.replies,
            [crate::conversation::NO_REPLY],
            "no reply child: the -1 continue"
        );
        assert!(playing.first_reply_empty(&lines, &text_empty));
        assert!(crate::game_modes::staging::lone_reply(playing.replies.len(), true));
        // A line whose only reply has no text offers that reply, the empty "continue" the file wrote.
        assert!(playing.show_line(&mut run, &lines, 1, &mut cleared));
        playing.timer.show(Some(0.0));
        playing.tick_timer(&mut run, &lines, 1.0);
        assert_eq!(playing.replies, [2]);
        assert!(playing.first_reply_empty(&lines, &text_empty), "its text is empty");
    }

    /// A conversation whose line is shown, its timer not yet run out, with these replies. Dialogue mode is not begun, so
    /// an offer (`OfferReplies` 0x007F1A40, +0x34 clear at 0x007F1DF7) leaves them as they are.
    fn shown_with(replies: Vec<u32>) -> Playing {
        let mut playing = playing_of(9, 1);
        playing.replies = replies;
        playing.timer.show(Some(5.0));
        playing
    }

    /// `playing`'s Skip (`handle_message_skip_dialog_message`), its offer reading `lines` in a world of its own.
    fn skip(
        playing: &mut Playing,
        fade: &mut CancelFade,
        seek: Option<&mut dyn FnMut() -> bool>,
        lines: &[Option<L>],
    ) -> SkipDialog {
        let mut world = World::default();
        let mut scripts = Ran::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner: 9,
            passed: 0,
        };
        playing.handle_message_skip_dialog_message(&mut run, lines, fade, seek)
    }

    /// `playing`'s line cut finished (`cut_finished`), its offer reading `lines` in a world of its own.
    fn finish_cut(playing: &mut Playing, lines: &[Option<L>], shows_continue: bool) {
        let mut world = World::default();
        let mut scripts = Ran::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner: 9,
            passed: 0,
        };
        playing.cut_finished(&mut run, lines, shows_continue);
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: while the lockout (+0x258) is above 0 (0x0068DC5A) a Skip is ignored:
    /// the cancel-fade flag untouched, no marker sought, the timer not offered, nothing taken. At exactly 0 it is taken.
    #[test]
    fn skip_dialog_0x0068dc10_is_ignored_while_the_lockout_is_above_zero() {
        let mut fade = CancelFade::default();
        let mut playing = shown_with(vec![crate::conversation::NO_REPLY]);
        playing.lockout.start();
        let mut asked = false;
        let mut seek = || {
            asked = true;
            false
        };
        assert_eq!(skip(&mut playing, &mut fade, Some(&mut seek), &[]), SkipDialog::Ignored);
        assert!(!asked, "the cut is not asked");
        assert!(!fade.resets_face());
        assert!(!playing.timer.offered());
        assert_eq!(playing.queued, None);
        playing.lockout.tick(crate::game_modes::staging::SKIP_LOCKOUT);
        assert_eq!(playing.lockout.left(), 0.0);
        assert_eq!(
            skip(&mut playing, &mut fade, None, &[]),
            SkipDialog::Passed {
                cut_skipped: false,
                took: true
            },
            "at 0 the Skip is taken"
        );
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: a Skip not ignored sets the cancel-fade flag (+0x2C9, 0x0068DC67), and a
    /// marker sought leaves it set.
    #[test]
    fn skip_dialog_0x0068dc10_sets_the_cancel_fade_flag() {
        let mut fade = CancelFade::default();
        let mut playing = shown_with(vec![3]);
        let mut seek = || true;
        skip(&mut playing, &mut fade, Some(&mut seek), &[]);
        assert!(fade.resets_face());
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: a line's cut playing that seeks a marker (0x0068DCB1) is all the Skip
    /// does: the replies not offered, nothing taken, the cut not marked skipped, the flag left set.
    #[test]
    fn skip_dialog_0x0068dc10_a_marker_sought_is_all_it_does() {
        let mut fade = CancelFade::default();
        let mut playing = shown_with(vec![crate::conversation::NO_REPLY]);
        let mut asked = 0;
        let mut seek = || {
            asked += 1;
            true
        };
        assert_eq!(skip(&mut playing, &mut fade, Some(&mut seek), &[]), SkipDialog::Sought);
        assert_eq!(asked, 1);
        assert!(!playing.timer.offered());
        assert_eq!(playing.queued, None);
        assert!(fade.resets_face());
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: a line's cut with no marker left is marked skipped (its +0x1B4,
    /// 0x0068DCCE), and the Skip goes on to offer the replies and take the empty continue.
    #[test]
    fn skip_dialog_0x0068dc10_marks_a_cut_with_no_marker_left_skipped() {
        let mut fade = CancelFade::default();
        let mut playing = shown_with(vec![crate::conversation::NO_REPLY]);
        let mut seek = || false;
        assert_eq!(
            skip(&mut playing, &mut fade, Some(&mut seek), &[]),
            SkipDialog::Passed {
                cut_skipped: true,
                took: true
            }
        );
        assert!(playing.timer.offered());
        assert_eq!(playing.queued, Some(0));
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: with no line's cut playing (0x0068DC9D) nothing is sought and no cut is
    /// marked skipped.
    #[test]
    fn skip_dialog_0x0068dc10_with_no_cut_marks_nothing_skipped() {
        let mut fade = CancelFade::default();
        let mut playing = shown_with(vec![3]);
        assert_eq!(
            skip(&mut playing, &mut fade, None, &[]),
            SkipDialog::Passed {
                cut_skipped: false,
                took: false
            }
        );
        assert!(playing.timer.offered());
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: replies not yet offered (the timer not below 0, 0x0068DCE2) are offered
    /// now, the timer set below 0 (-1.0, 0x0068DCF6); a timer already below 0 is left as it was.
    #[test]
    fn skip_dialog_0x0068dc10_offers_the_replies_once() {
        let mut fade = CancelFade::default();
        let mut playing = shown_with(vec![3]);
        assert!(!playing.timer.offered());
        skip(&mut playing, &mut fade, None, &[]);
        assert!(playing.timer.offered());
        assert_eq!(playing.timer.seconds(), -1.0);
        let mut zero = shown_with(vec![3]);
        zero.timer.show(Some(0.0));
        assert!(!zero.timer.offered(), "a timer at 0 is not below it");
        skip(&mut zero, &mut fade, None, &[]);
        assert!(zero.timer.offered(), "a timer at 0 is offered too");
        let before = playing.timer;
        skip(&mut playing, &mut fade, None, &[]);
        assert_eq!(playing.timer, before, "already offered");
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: a first reply that is the vector's -1 (0x0068DD28) or a line with empty
    /// text (0x0068DD5D) is taken, `TakeReply(0)` (0x0068DD89), and the flag stays set; the test is on the first reply alone.
    #[test]
    fn skip_dialog_0x0068dc10_takes_an_empty_first_reply() {
        let lines = [
            Some(L {
                text: 5,
                ..Default::default()
            }),
            Some(L {
                text: u32::MAX,
                ..Default::default()
            }),
        ];
        let text_empty = |t: u32| t == u32::MAX;
        for replies in [vec![crate::conversation::NO_REPLY], vec![1], vec![1, 0]] {
            let mut fade = CancelFade::default();
            let mut playing = shown_with(replies.clone());
            assert!(playing.first_reply_empty(&lines, &text_empty), "{replies:?}");
            assert_eq!(
                skip(&mut playing, &mut fade, None, &lines),
                SkipDialog::Passed {
                    cut_skipped: false,
                    took: true
                }
            );
            assert_eq!(playing.queued, Some(0), "{replies:?}");
            assert!(fade.resets_face(), "{replies:?}");
        }
        // A reply already queued is the one taken, the Skip's continue not put over it.
        let mut fade = CancelFade::default();
        let mut queued = shown_with(vec![1, 0]);
        queued.queued = Some(1);
        skip(&mut queued, &mut fade, None, &lines);
        assert_eq!(queued.queued, Some(1));
    }

    /// `HandleMessage_SkipDialogMessage` 0x0068DC10: with no replies (0x0068DD10) or a first one with text (0x0068DD61)
    /// nothing is taken and the cancel-fade flag is cleared again (0x0068DDA3).
    #[test]
    fn skip_dialog_0x0068dc10_clears_the_flag_when_it_takes_nothing() {
        let lines = [Some(L {
            text: 5,
            ..Default::default()
        })];
        let text_empty = |t: u32| t == u32::MAX;
        for replies in [vec![], vec![0], vec![0, crate::conversation::NO_REPLY]] {
            let mut fade = CancelFade::default();
            fade.skip();
            let mut playing = shown_with(replies.clone());
            assert!(!playing.first_reply_empty(&lines, &text_empty), "{replies:?}");
            assert_eq!(
                skip(&mut playing, &mut fade, None, &lines),
                SkipDialog::Passed {
                    cut_skipped: false,
                    took: false
                }
            );
            assert_eq!(playing.queued, None, "{replies:?}");
            assert!(!fade.resets_face(), "{replies:?}");
        }
    }

    /// `GameModeDialog::Enter` (0x0068FE40): the mode is entered before the start line is played (`GameMode::Enter` at
    /// 0x0068FE76, `PlayStartLine` at 0x0068FE81), and a start line that does not play marks the mode finished at once (+0x2BC
    /// at 0x0068FEB2) while the rest of the enter still runs (the area entries let go, 0x0068FECB). So the conversation ends
    /// with no line shown: the mode is left at the take, and the owner and the player the start line admitted are let go.
    #[test]
    fn game_mode_dialog_enter_finishes_the_mode_when_the_start_line_does_not_play() {
        use crate::gui::GameMode;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let player = world.add(ObjectType::Creature, "p", "p", area, Vec3::ZERO);
        world.switch_mode_at_once(GameMode::Explore, true);
        world.enter_conversation();
        assert_eq!(
            world.game_mode_controller.mode(),
            GameMode::Dialog,
            "entered before the line"
        );
        let mut playing = playing_of(owner, player);
        admit(&mut world, &mut playing.participants, owner);
        admit(&mut world, &mut playing.participants, player);
        let mut scripts = Ran::default();
        let mut run = Run {
            world: &mut world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        playing.close(&mut run, &C::default());
        assert!(
            !playing.begun,
            "no line was shown, so the mode's conversation never began"
        );
        assert_ne!(
            world.game_mode_controller.mode(),
            GameMode::Dialog,
            "finished, so left at the take"
        );
        assert!(world.frozen.is_empty(), "the participants are let go");
        assert!(
            world.take_area_entries_released(),
            "the rest of the enter ran all the same"
        );
    }

    /// `GameModeDialog::Update` at a finished cut (0x0068DE8E to 0x0068DED1): the replies are offered, and a lone empty reply
    /// is taken by itself unless the offer shows "(Continue.)".
    #[test]
    fn a_finished_cut_offers_the_replies_and_takes_a_lone_empty_one() {
        let mut playing = playing_of(9, 1);
        playing.replies = vec![crate::conversation::NO_REPLY];
        finish_cut(&mut playing, &[], true);
        assert!(
            playing.timer.offered() && !playing.continue_now,
            "the continue is shown, so waited for"
        );
        finish_cut(&mut playing, &[], false);
        assert!(playing.continue_now);
    }

    /// An NPC line with these children: text 5 where `shown`, else none and no cut (passed over).
    fn npc(shown: bool, children: Vec<u32>) -> Option<L> {
        Some(L {
            text: if shown { 5 } else { 0 },
            children,
            ..Default::default()
        })
    }

    /// A player's reply with this text (`u32::MAX`: none).
    fn reply(text: u32) -> Option<L> {
        Some(L {
            player: true,
            text,
            ..Default::default()
        })
    }

    /// A player's reply with text whose condition's script answers 0 under [`Ran`] (no answer): never available.
    fn unavailable() -> Option<L> {
        Some(L {
            player: true,
            text: 7,
            condition: C {
                script: "no".into(),
                parameter: 0,
            },
            ..Default::default()
        })
    }

    /// `run` over `world` and `scripts` for the owner 9, `passed` lines passed over.
    fn run_on<'a>(world: &'a mut World, scripts: &'a mut dyn Scripts, passed: u32) -> Run<'a> {
        Run {
            world,
            scripts,
            text_empty: &text_empty,
            owner: 9,
            passed,
        }
    }

    /// A conversation that has begun dialogue mode (+0x34), at its line 0.
    fn begun() -> Playing {
        let mut playing = playing_of(9, 1);
        playing.begun = true;
        playing
    }

    /// `OfferReplies` (0x007F1A40) keeps only children that are player lines (label RPLY, 0x007F1BA9) and available
    /// (`IsLineAvailable`, CALL at 0x007F1BBB): an NPC child and a reply whose condition fails are not offered.
    #[test]
    fn offer_replies_0x007f1a40_offers_only_available_player_children() {
        let lines = vec![npc(true, vec![1, 2, 3]), npc(true, vec![]), unavailable(), reply(8)];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = begun();
        let offer = playing.offer_replies(&mut run_on(&mut world, &mut scripts, 0), &lines, 0);
        assert_eq!(offer, ReplyOffer::Shown);
        assert_eq!(playing.replies, [3]);
    }

    /// `OfferReplies` (0x007F1A40) pushes every available reply with text in the file's order (0x007F1C37) and leaves the
    /// empty ones out; `ShowResponses` (0x00690B70) puts the first FastPath one on top.
    #[test]
    fn offer_replies_0x007f1a40_offers_every_worded_reply_fast_path_first() {
        let fast = Some(L {
            player: true,
            text: 9,
            fast: true,
            ..Default::default()
        });
        let lines = vec![npc(true, vec![1, 2, 3, 4]), reply(u32::MAX), reply(7), reply(8), fast];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = begun();
        playing.offer_replies(&mut run_on(&mut world, &mut scripts, 0), &lines, 0);
        assert_eq!(playing.replies, [4, 2, 3]);
    }

    /// `OfferReplies` (0x007F1A40) in an ambient conversation (+0x35 set, 0x007F1BC8) reads no reply's text: every available
    /// reply goes into the vector (0x007F1C37), the empty ones too, in the file's order.
    #[test]
    fn offer_replies_0x007f1a40_keeps_every_available_reply_of_an_ambient_conversation() {
        let lines = vec![npc(true, vec![1, 2, 3]), reply(u32::MAX), unavailable(), reply(7)];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = begun();
        playing.ambient = true;
        let offer = playing.offer_replies(&mut run_on(&mut world, &mut scripts, 0), &lines, 0);
        assert_eq!(offer, ReplyOffer::Shown);
        assert_eq!(playing.replies, [1, 3]);
    }

    /// `OfferReplies` (0x007F1A40) with no available reply with text, for a line shown: the first available empty reply
    /// alone (0x007F1C28, pushed at 0x007F1DA2), or the -1 continue where none is available.
    #[test]
    fn offer_replies_0x007f1a40_offers_the_first_empty_reply_or_the_continue_for_a_shown_line() {
        let cases: [(Vec<u32>, Vec<u32>); 3] = [
            (vec![1, 2], vec![1]),
            (vec![], vec![crate::conversation::NO_REPLY]),
            (vec![3], vec![crate::conversation::NO_REPLY]),
        ];
        for (children, offered) in cases {
            let lines = vec![npc(true, children.clone()), reply(u32::MAX), reply(0), unavailable()];
            let (mut world, mut scripts) = (World::default(), Ran::default());
            let mut playing = begun();
            let offer = playing.offer_replies(&mut run_on(&mut world, &mut scripts, 0), &lines, 0);
            assert_eq!(offer, ReplyOffer::Shown, "{children:?}");
            assert_eq!(playing.replies, offered, "{children:?}");
        }
    }

    /// `OfferReplies` (0x007F1A40) with no available reply with text, for a line passed over (no text and no cut): nothing
    /// offered, the line's timer to 0 (0x007F1E66), the count of lines passed over up one (0x007F1E70), and `Advance` given
    /// the first available empty reply, or -1 (none) where there is none (0x007F1E78).
    #[test]
    fn offer_replies_0x007f1a40_passes_a_line_passed_over_on_with_its_first_empty_reply() {
        for (children, on) in [(vec![1, 2], Some(1)), (vec![], None), (vec![3], None)] {
            let lines = vec![npc(false, children.clone()), reply(u32::MAX), reply(0), unavailable()];
            let (mut world, mut scripts) = (World::default(), Ran::default());
            let mut playing = begun();
            playing.replies = vec![7];
            playing.timer.show(Some(3.0));
            let mut run = run_on(&mut world, &mut scripts, 2);
            assert_eq!(
                playing.offer_replies(&mut run, &lines, 0),
                ReplyOffer::PassedOn(on),
                "{children:?}"
            );
            assert_eq!(run.passed, 3, "{children:?}");
            assert_eq!(playing.timer.seconds(), 0.0, "{children:?}");
            assert_eq!(playing.replies, [7], "nothing offered: {children:?}");
        }
    }

    /// `OfferReplies` (0x007F1A40): a line passed over with an available reply that has text is not passed on; its replies
    /// are offered and the count of lines passed over goes back to 0 (0x007F1E22).
    #[test]
    fn offer_replies_0x007f1a40_offers_the_worded_replies_of_a_line_passed_over() {
        let lines = vec![npc(false, vec![1, 2]), reply(u32::MAX), reply(7)];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = begun();
        playing.passed = 2;
        let mut run = run_on(&mut world, &mut scripts, 2);
        assert_eq!(playing.offer_replies(&mut run, &lines, 0), ReplyOffer::Shown);
        assert_eq!(playing.replies, [2]);
        assert_eq!((run.passed, playing.passed), (0, 0));
    }

    /// `OfferReplies` (0x007F1A40) calls `ShowResponses` only where the conversation has begun dialogue mode (+0x34,
    /// 0x007F1DF7): one that has not leaves the offered replies as they were, and still answers true with the count at 0.
    #[test]
    fn offer_replies_0x007f1a40_shows_nothing_before_dialogue_mode_is_begun() {
        let lines = vec![npc(true, vec![1]), reply(7)];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = playing_of(9, 1);
        assert!(!playing.begun);
        playing.replies = vec![4];
        let mut run = run_on(&mut world, &mut scripts, 3);
        assert_eq!(playing.offer_replies(&mut run, &lines, 0), ReplyOffer::Shown);
        assert_eq!(playing.replies, [4]);
        assert_eq!(run.passed, 0);
        playing.begun = true;
        playing.offer_replies(&mut run, &lines, 0);
        assert_eq!(playing.replies, [1]);
    }

    /// `OfferReplies` (0x007F1A40): every offer sets the count of lines passed over (+0x90) to 0 (0x007F1E22) and answers
    /// true (0x007F1E31).
    #[test]
    fn offer_replies_0x007f1a40_resets_the_count_of_lines_passed_over() {
        let lines = vec![npc(true, vec![1]), reply(u32::MAX)];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = begun();
        playing.passed = 5;
        let mut run = run_on(&mut world, &mut scripts, 5);
        assert_eq!(playing.offer_replies(&mut run, &lines, 0), ReplyOffer::Shown);
        assert_eq!((run.passed, playing.passed), (0, 0));
    }

    /// Scripts whose every condition answers whether the gate is open.
    struct Gate(bool);

    impl Scripts for Gate {
        fn run(&mut self, _: &mut World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(Some(i32::from(self.0)))
        }
        fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
            None
        }
        fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
    }

    /// PlayLine (0x007F1EF0) gives a line shown no replies (`ShowResponses` of an empty vector, CALL at 0x007F21D5): they are
    /// found by `OfferReplies` only at the offer (the timer's run out, 0x0068E210), so a reply's condition counts as it stands
    /// then, not as it stood at the show.
    #[test]
    fn offer_replies_0x007f1a40_reads_the_conditions_at_the_offer_not_the_show() {
        let gated = Some(L {
            player: true,
            text: 7,
            condition: C {
                script: "gate".into(),
                parameter: 0,
            },
            ..Default::default()
        });
        let lines = vec![npc(true, vec![1]), gated];
        for (at_show, at_offer, offered) in [
            (false, true, vec![1]),
            (true, false, vec![crate::conversation::NO_REPLY]),
        ] {
            let mut world = World::default();
            let mut gate = Gate(at_show);
            let mut playing = playing_of(9, 1);
            playing.replies = vec![4];
            assert!(playing.show_line(
                &mut run_on(&mut world, &mut gate, 0),
                &lines,
                0,
                &mut Cleared::default()
            ));
            assert!(playing.replies.is_empty(), "none at the show");
            gate.0 = at_offer;
            playing.tick_timer(&mut run_on(&mut world, &mut gate, 0), &lines, 1.0);
            assert_eq!(playing.replies, offered, "gate {at_show} then {at_offer}");
        }
    }

    /// `GameModeDialog::Update`'s tail (0x0068E1C7): the timer runs down and offers the replies (`OfferReplies` at
    /// 0x0068E210) only once it runs out, and only once.
    #[test]
    fn offer_replies_0x007f1a40_comes_at_the_timers_run_out() {
        let lines = vec![npc(true, vec![1]), reply(7)];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = begun();
        playing.timer.show(Some(2.0));
        let mut run = run_on(&mut world, &mut scripts, 0);
        playing.tick_timer(&mut run, &lines, 0.1);
        assert!(playing.replies.is_empty() && !playing.timer.offered());
        playing.tick_timer(&mut run, &lines, 10.0);
        assert_eq!(playing.replies, [1]);
        playing.replies.clear();
        playing.tick_timer(&mut run, &lines, 10.0);
        assert!(playing.replies.is_empty(), "offered once");
    }

    /// `HandleMessage_SkipDialogMessage` (0x0068DC10) offers the replies (`OfferReplies` at 0x0068DCFD) before its first-empty
    /// test (0x0068DD25), which reads the replies just offered: a lone empty reply found by the offer is taken.
    #[test]
    fn offer_replies_0x007f1a40_from_skip_is_read_by_its_first_empty_test() {
        let lines = vec![npc(true, vec![1]), reply(u32::MAX)];
        let mut fade = CancelFade::default();
        let mut playing = shown_with(Vec::new());
        playing.begun = true;
        assert_eq!(
            skip(&mut playing, &mut fade, None, &lines),
            SkipDialog::Passed {
                cut_skipped: false,
                took: true
            }
        );
        assert_eq!(playing.replies, [1]);
        assert_eq!(playing.queued, Some(0));
    }

    /// `GameModeDialog::Update` at a finished cut offers the replies (`OfferReplies` at 0x0068DE9D) before its lone-reply
    /// test (0x0068DED1): a lone empty reply the offer found is taken by itself where no "(Continue.)" is shown.
    #[test]
    fn offer_replies_0x007f1a40_from_a_finished_cut_is_read_by_its_lone_reply_test() {
        let lines = vec![npc(true, vec![1]), reply(u32::MAX)];
        let mut playing = shown_with(Vec::new());
        playing.begun = true;
        finish_cut(&mut playing, &lines, false);
        assert_eq!(playing.replies, [1]);
        assert!(playing.continue_now);
    }

    /// PlayLine (0x007F1EF0) calls `OfferReplies` for a line passed over (0x007F21A2), whose `Advance` with its first empty
    /// reply (0x007F1E78) plays that reply's NPC child: the conversation goes on to it, the count back at 0 once it is shown.
    #[test]
    fn offer_replies_0x007f1a40_passes_through_to_the_empty_replys_next_line() {
        let lines = vec![
            npc(false, vec![1]),
            Some(L {
                player: true,
                text: u32::MAX,
                children: vec![2],
                ..Default::default()
            }),
            npc(true, vec![]),
        ];
        let (mut world, mut scripts) = (World::default(), Ran::default());
        let mut playing = playing_of(9, 1);
        let mut run = run_on(&mut world, &mut scripts, 0);
        assert!(playing.arrive(&mut run, &lines, 0, &mut Cleared::default()));
        assert_eq!(playing.line, 2);
        assert_eq!(playing.passed, 0);
        assert!(playing.replies.is_empty(), "the line shown offers at its timer");
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050 and `QueueReply` 0x0068D020: a reply chosen while the lockout after a
    /// continue runs is ignored (0x0068D0A6), and accepted once it has run out; one chosen writes the slot the next update
    /// takes (+0x254), in place of a reply already queued, so it is taken once and never carried to the next line (#258).
    #[test]
    fn select_response_0x0068d050_waits_out_the_lockout_and_replaces_the_queued_reply() {
        let worded = [Some(true), Some(true)];
        let mut playing = playing_of(9, 1);
        playing.replies = vec![3, 4];
        playing.timer.offer();
        assert!(playing.accepts_reply(false));
        assert!(!playing.accepts_reply(true), "held back by the line's cut");
        playing.lockout.start();
        assert!(!playing.accepts_reply(false), "the lockout runs");
        assert!(
            !playing.select_reply(false, &worded, 1),
            "ignored while the lockout runs"
        );
        assert_eq!(playing.queued, None);
        playing.lockout.tick(crate::game_modes::staging::SKIP_LOCKOUT);
        assert!(playing.accepts_reply(false), "run out at 0");
        playing.queued = Some(0);
        assert!(playing.select_reply(false, &worded, 1));
        assert_eq!(playing.queued, Some(1), "the choice replaces the reply queued");
        assert!(!playing.select_reply(false, &worded, 2), "past the offered replies");
        assert_eq!(playing.queued, Some(1));
        // An empty reply is not chosen this way unless the line shows "(Continue.)".
        let empty = [Some(false)];
        playing.replies = vec![3];
        playing.queued = None;
        assert!(!playing.select_reply(false, &empty, 0));
        assert!(playing.select_reply(true, &empty, 0));
        assert_eq!(playing.queued, Some(0));
    }

    /// Lines for `TakeReply`: 0 the NPC line, 1 a reply with text leading to the NPC line 3, 2 a reply with no text and no
    /// child, 3 an NPC line.
    fn reply_lines() -> Vec<Option<L>> {
        vec![
            Some(L {
                text: 5,
                children: vec![1, 2],
                ..Default::default()
            }),
            Some(L {
                player: true,
                text: 7,
                children: vec![3],
                ..Default::default()
            }),
            Some(L {
                player: true,
                text: 0,
                ..Default::default()
            }),
            Some(L {
                text: 9,
                ..Default::default()
            }),
        ]
    }

    /// A world with its conversation's journal record opened (`BeginConversationRecord`), and a conversation at line 0
    /// offering `replies`.
    fn taking(replies: Vec<u32>) -> (World, Playing) {
        let mut world = World::default();
        world.journal.begin_conversation();
        let mut playing = playing_of(9, 1);
        playing.replies = replies;
        (world, playing)
    }

    /// `GameModeDialog::TakeReply` 0x0068D8F0: the reply at the index is the one Advance goes on with (0x0068DBC1).
    #[test]
    fn take_reply_0x0068d8f0_answers_the_offered_reply_at_the_index() {
        let lines = reply_lines();
        let (mut world, mut playing) = taking(vec![1, 2]);
        assert_eq!(playing.take_reply(&mut world, &lines, &text_empty, 1), Some(Some(2)));
        assert_eq!(playing.take_reply(&mut world, &lines, &text_empty, 0), Some(Some(1)));
    }

    /// `GameModeDialog::TakeReply` 0x0068D8F0: the -1 continue (0x0068D9FE) is taken as no reply line, so Advance(-1) goes on
    /// through the line's own children, and nothing is journalled (the branch at 0x0068DA67 not taken).
    #[test]
    fn take_reply_0x0068d8f0_takes_the_continue_as_no_reply_and_journals_nothing() {
        let lines = reply_lines();
        let (mut world, mut playing) = taking(vec![crate::conversation::NO_REPLY]);
        assert_eq!(playing.take_reply(&mut world, &lines, &text_empty, 0), Some(None));
        assert!(world.journal.conversations[0].is_empty());
    }

    /// `GameModeDialog::TakeReply` 0x0068D8F0: an index at or past the offered replies takes nothing (0x0068D9DC to the end
    /// at 0x0068DBDA): no answer for Advance, no journal line, and the voice asked for is kept.
    #[test]
    fn take_reply_0x0068d8f0_past_the_offered_replies_takes_nothing() {
        let lines = reply_lines();
        let (mut world, mut playing) = taking(vec![1]);
        playing.voiced = Some(0);
        assert_eq!(playing.take_reply(&mut world, &lines, &text_empty, 1), None);
        assert_eq!(playing.voiced, Some(0));
        assert!(world.journal.conversations[0].is_empty());
        let (mut world, mut none) = taking(Vec::new());
        assert_eq!(none.take_reply(&mut world, &lines, &text_empty, 0), None);
    }

    /// `GameModeDialog::TakeReply` 0x0068D8F0: a reply whose text is not empty (0x0068DB6E) is added to the journal as the
    /// player's line (`AddPlayerConversationLine` 0x006F26B0 at 0x0068DB86: speaker 0, the reply flag set); one with empty
    /// text is not.
    #[test]
    fn take_reply_0x0068d8f0_journals_a_reply_with_text_only() {
        let lines = reply_lines();
        let (mut world, mut playing) = taking(vec![1, 2]);
        playing.take_reply(&mut world, &lines, &text_empty, 1);
        assert!(world.journal.conversations[0].is_empty(), "no text, no journal line");
        playing.take_reply(&mut world, &lines, &text_empty, 0);
        assert_eq!(world.journal.conversations[0], [[0, 7, 1]]);
    }

    /// `GameModeDialog::TakeReply` 0x0068D8F0: the reply taken goes to `Conversation::Advance` (0x007F1910, CALL at
    /// 0x0068DBCA); a reply leading to an NPC line goes on there, and one leading nowhere answers false, which ends the
    /// conversation (`MarkFinished` 0x0068D810 at 0x0068DBD5).
    #[test]
    fn take_reply_0x0068d8f0_advances_with_the_reply_and_ends_where_advance_fails() {
        let lines = reply_lines();
        let (mut world, mut playing) = taking(vec![1, 2]);
        let mut scripts = Ran::default();
        for (index, next) in [(0, Some(3)), (1, None)] {
            let reply = playing.take_reply(&mut world, &lines, &text_empty, index).unwrap();
            let went = crate::conversation::advance(
                &mut world,
                &mut scripts,
                9,
                &lines,
                &mut playing.once,
                0,
                playing.line,
                reply,
                false,
            );
            assert_eq!(went, next);
        }
    }

    /// `GameModeDialog::TakeReply` 0x0068D8F0 journals the reply (0x0068DB86) before `Conversation::Advance` runs
    /// (0x0068DBCA): a reply with text that leads nowhere is in the journal though its Advance ends the conversation.
    #[test]
    fn take_reply_0x0068d8f0_journals_the_reply_before_an_advance_that_ends_the_conversation() {
        let lines = vec![
            Some(L {
                text: 5,
                children: vec![1],
                ..Default::default()
            }),
            Some(L {
                player: true,
                text: 7,
                ..Default::default()
            }),
        ];
        let (mut world, mut playing) = taking(vec![1]);
        let mut scripts = Ran::default();
        let reply = playing.take_reply(&mut world, &lines, &text_empty, 0).unwrap();
        assert_eq!(world.journal.conversations[0], [[0, 7, 1]]);
        let went = crate::conversation::advance(
            &mut world,
            &mut scripts,
            9,
            &lines,
            &mut playing.once,
            0,
            playing.line,
            reply,
            false,
        );
        assert_eq!(went, None);
        assert_eq!(world.journal.conversations[0], [[0, 7, 1]]);
    }

    /// `GameModeDialog::TakeReply` 0x0068D8F0 stops the last speaker's voice (`StopVoice` at 0x0068D987) and plays its revert
    /// (0x0068D9B5) whatever the next line is, and `ShowLine` 0x0068E250 then voices that line in full: a reply taken
    /// forgets the voice asked for, so a reply leading back to the same line has it voiced again.
    #[test]
    fn take_reply_0x0068d8f0_has_the_next_line_voiced_again_even_the_same_one() {
        let lines = reply_lines();
        let (mut world, mut playing) = taking(vec![1, crate::conversation::NO_REPLY]);
        playing.voiced = Some(playing.line);
        playing.take_reply(&mut world, &lines, &text_empty, 0);
        assert_eq!(playing.voiced, None);
        playing.voiced = Some(playing.line);
        playing.take_reply(&mut world, &lines, &text_empty, 1);
        assert_eq!(playing.voiced, None, "the continue too");
    }

    /// A conversation with its replies on offer and the lockout run out, so only `QueueReply`'s own bound decides.
    fn offering(replies: Vec<u32>) -> Playing {
        let mut playing = playing_of(9, 1);
        playing.replies = replies;
        playing.timer.offer();
        playing
    }

    /// `QueueReply` 0x0068D020: an index below the count of offered replies is written to the slot the next update takes
    /// (+0x254, 0x0068D03D), and the call answers true (0x0068D043); the last offered index is in range too.
    #[test]
    fn queue_reply_0x0068d020_queues_an_index_below_the_offered_count() {
        let worded = [Some(true), Some(true), Some(true)];
        let mut playing = offering(vec![3, 4, 5]);
        assert!(playing.select_reply(false, &worded, 0));
        assert_eq!(playing.queued, Some(0));
        let mut last = offering(vec![3, 4, 5]);
        assert!(last.select_reply(false, &worded, 2), "the last offered reply");
        assert_eq!(last.queued, Some(2));
    }

    /// `QueueReply` 0x0068D020: an index at or past the count of offered replies is refused (`JBE` at 0x0068D03B): the call
    /// answers false (0x0068D048) and the slot keeps what it held, a reply already queued or none.
    #[test]
    fn queue_reply_0x0068d020_refuses_an_index_at_or_past_the_offered_count() {
        let mut playing = offering(vec![3, 4]);
        assert!(!playing.select_reply(true, &[], 2), "at the count");
        assert_eq!(playing.queued, None);
        assert!(!playing.select_reply(true, &[], 7), "past the count");
        assert_eq!(playing.queued, None);
        playing.queued = Some(1);
        assert!(!playing.select_reply(true, &[], 2));
        assert_eq!(playing.queued, Some(1), "the reply queued stays");
    }

    /// `QueueReply` 0x0068D020: with no replies offered (the vector empty, its begin null at 0x0068D028) every index is
    /// refused, index 0 too, and the slot is left as it was.
    #[test]
    fn queue_reply_0x0068d020_refuses_every_index_with_no_replies() {
        let mut playing = offering(Vec::new());
        assert!(!playing.select_reply(true, &[], 0));
        assert_eq!(playing.queued, None);
        playing.queued = Some(0);
        assert!(!playing.select_reply(true, &[], 0));
        assert_eq!(playing.queued, Some(0));
    }

    /// `QueueReply` 0x0068D020: the store at 0x0068D03D does not look at the slot, so a valid index replaces a reply already
    /// queued, a lower one as well as a higher one.
    #[test]
    fn queue_reply_0x0068d020_replaces_a_reply_already_queued() {
        let worded = [Some(true), Some(true), Some(true)];
        let mut playing = offering(vec![3, 4, 5]);
        playing.queued = Some(0);
        assert!(playing.select_reply(false, &worded, 2));
        assert_eq!(playing.queued, Some(2));
        assert!(playing.select_reply(false, &worded, 1));
        assert_eq!(playing.queued, Some(1), "a lower index replaces it too");
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050: while the skip lockout (+0x258) is above 0 (the FCOMP with 0 at
    /// 0x0068D0A8) a reply chosen is refused, nothing queued and the movie told nothing; at exactly 0 it is taken.
    #[test]
    fn select_response_0x0068d050_is_refused_while_the_lockout_is_above_zero() {
        let worded = [Some(true), Some(true)];
        let mut playing = offering(vec![3, 4]);
        playing.lockout.start();
        assert_eq!(playing.handle_select_response_message(false, &worded, 1), None);
        assert_eq!(playing.queued, None);
        playing.lockout.tick(crate::game_modes::staging::SKIP_LOCKOUT / 2.0);
        assert_eq!(
            playing.handle_select_response_message(false, &worded, 1),
            None,
            "still above 0"
        );
        assert_eq!(playing.queued, None);
        playing.lockout.tick(crate::game_modes::staging::SKIP_LOCKOUT / 2.0);
        assert_eq!(playing.lockout.left(), 0.0);
        assert!(
            playing.handle_select_response_message(false, &worded, 1).is_some(),
            "at 0"
        );
        assert_eq!(playing.queued, Some(1));
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050: a reply in range with the cut flag (+0x1B4) clear is refused when it
    /// is the vector's -1 (0x0068D0EC) or its text is empty (0x0068D125); a worded one beside them is taken.
    #[test]
    fn select_response_0x0068d050_refuses_an_empty_reply_with_the_cut_flag_clear() {
        let offered = [None, Some(false), Some(true)];
        let mut playing = offering(vec![3, 4, 5]);
        assert_eq!(
            playing.handle_select_response_message(false, &offered, 0),
            None,
            "the -1 slot"
        );
        assert_eq!(
            playing.handle_select_response_message(false, &offered, 1),
            None,
            "no text"
        );
        assert_eq!(playing.queued, None);
        assert!(
            playing.handle_select_response_message(false, &offered, 2).is_some(),
            "worded"
        );
        assert_eq!(playing.queued, Some(2));
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050: with the cut flag (+0x1B4) set the text test is skipped (JNZ at
    /// 0x0068D0E2), so the vector's -1 and a reply with no text are handed to `QueueReply` and taken.
    #[test]
    fn select_response_0x0068d050_takes_an_empty_reply_with_the_cut_flag_set() {
        let offered = [None, Some(false), Some(true)];
        let mut playing = offering(vec![3, 4, 5]);
        assert!(playing.handle_select_response_message(true, &offered, 0).is_some());
        assert_eq!(playing.queued, Some(0), "the -1 slot");
        assert!(playing.handle_select_response_message(true, &offered, 1).is_some());
        assert_eq!(playing.queued, Some(1), "no text");
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050: a worded reply in range is queued by `QueueReply` (0x0068D159),
    /// its index written to the slot the next update takes (+0x254) over one already queued.
    #[test]
    fn select_response_0x0068d050_queues_through_queue_reply() {
        let worded = [Some(true), Some(true), Some(true)];
        let mut playing = offering(vec![3, 4, 5]);
        assert!(playing.handle_select_response_message(false, &worded, 1).is_some());
        assert_eq!(playing.queued, Some(1));
        assert!(playing.handle_select_response_message(false, &worded, 2).is_some());
        assert_eq!(playing.queued, Some(2), "replaces the reply queued");
        assert!(playing.handle_select_response_message(false, &worded, 0).is_some());
        assert_eq!(playing.queued, Some(0), "a lower index too");
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050: an index at or past the offered replies skips the text test (JBE at
    /// 0x0068D0DA) and reaches `QueueReply` (0x0068D159), which refuses it: the slot stays as it was and the movie is told
    /// nothing, the cut flag set or clear.
    #[test]
    fn select_response_0x0068d050_refuses_an_index_past_the_offered_replies() {
        let worded = [Some(true), Some(true), Some(true)];
        let mut playing = offering(vec![3, 4, 5]);
        assert_eq!(playing.handle_select_response_message(false, &worded, 3), None);
        assert_eq!(playing.queued, None);
        playing.queued = Some(2);
        assert_eq!(
            playing.handle_select_response_message(false, &worded, 3),
            None,
            "past the offered"
        );
        assert_eq!(
            playing.handle_select_response_message(true, &worded, 3),
            None,
            "the cut flag does not help"
        );
        assert_eq!(playing.queued, Some(2));
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050: a reply queued tells the conversation movie (0x00B0E0C8)
    /// `Conversation.HandleResponseSelection` (0x00B0E0E8) with the index in decimal as its one argument (0x004C2770); a
    /// refused one tells it nothing.
    #[test]
    fn select_response_0x0068d050_tells_the_movie_the_reply_queued() {
        let worded = [Some(true), Some(true), Some(true)];
        let mut playing = offering(vec![3, 4, 5]);
        let call = playing
            .handle_select_response_message(false, &worded, 2)
            .expect("the movie is told");
        assert_eq!(call.movie, crate::gui::views::CONVERSATION_MOVIE);
        assert_eq!(call.object, RESPONSE_SELECTION_OBJECT);
        assert_eq!(call.method, RESPONSE_SELECTION_METHOD);
        assert_eq!(call.argument.as_deref(), Some("2"));
        assert_eq!(call.movie, "conversation");
        assert_eq!(
            format!("{}.{}", call.object, call.method),
            "Conversation.HandleResponseSelection"
        );
        assert!(!call.is_stop_movie());
        assert_eq!(
            playing.handle_select_response_message(false, &[Some(false)], 0),
            None,
            "a refused reply tells nothing"
        );
        let first = playing.handle_select_response_message(false, &worded, 0).unwrap();
        assert_eq!(first.argument.as_deref(), Some("0"));
    }

    /// `HandleMessage_SelectResponseMessage` 0x0068D050 answers whether the reply was queued (AL from `QueueReply` at
    /// 0x0068D22C, 0 at 0x0068D230): a call is answered exactly when the slot was written.
    #[test]
    fn select_response_0x0068d050_answers_whether_the_reply_was_queued() {
        let worded = [Some(true), Some(true)];
        for (index, expect) in [(0, true), (1, true), (2, false), (5, false)] {
            let mut playing = offering(vec![3, 4]);
            let call = playing.handle_select_response_message(false, &worded, index);
            assert_eq!(call.is_some(), expect, "{index}");
            assert_eq!(playing.queued, expect.then_some(index), "{index}");
        }
    }

    /// `GameModeDialog::Leave` 0x006910D0 drops a queued reply (+0x254 set to -1 at 0x00691142): the slot is the conversation's
    /// own, so the next conversation starts with no reply queued whatever the last one left in it.
    #[test]
    fn game_mode_dialog_leave_0x006910d0_leaves_no_reply_queued_for_the_next_conversation() {
        let mut last = playing_of(9, 1);
        last.replies = vec![3];
        last.queued = Some(0);
        drop(last);
        let next = Playing::new(9, "", "c", 0, HashSet::new(), false);
        assert_eq!(next.queued, None);
    }

    /// `Conversation::BuildVoiceOverName` 0x007F2B70: the `_f` voice is asked for when the party leader's gender is 2
    /// (0x007F2C2A), whoever speaks; a leader that is not an object answers `_m` (0x007F2C1F).
    #[test]
    fn build_voice_over_name_0x007f2b70_follows_the_party_leaders_gender() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        assert!(!voice_female(&world), "no leader object: _m");
        world.party_state.leader = leader;
        world
            .get_mut(leader)
            .unwrap()
            .state
            .insert("gender", VOICE_FEMALE_GENDER);
        assert!(voice_female(&world));
        world.get_mut(leader).unwrap().state.insert("gender", 1);
        assert!(!voice_female(&world));
    }

    /// A spoken line's voice (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0, CALL 0x007DC329 with the line's strref and the
    /// field-5563 bank): `<bank>/VO/<strref>` (0x007F2BEF) with `_f` only for a female leader where that event exists
    /// (0x007F2C5E), else `_m`, which is not looked for.
    #[test]
    fn action_speak_line_0x007dc0d0_builds_its_voice_from_the_bank_and_the_strref() {
        let asked = std::cell::RefCell::new(Vec::new());
        let exists = |found: bool| {
            let asked = &asked;
            move |name: &str| {
                asked.borrow_mut().push(name.to_owned());
                found
            }
        };
        assert_eq!(
            build_voice_over_name("vo_bank", 123, true, exists(true)).event,
            "vo_bank/VO/123_f"
        );
        assert_eq!(
            build_voice_over_name("vo_bank", 123, true, exists(false)).event,
            "vo_bank/VO/123_m"
        );
        assert_eq!(*asked.borrow(), ["vo_bank/VO/123_f", "vo_bank/VO/123_f"]);
        asked.borrow_mut().clear();
        assert_eq!(
            build_voice_over_name("vo_bank", 123, false, exists(true)).event,
            "vo_bank/VO/123_m"
        );
        assert!(asked.borrow().is_empty(), "a male leader's line asks for no event");
    }

    /// `BuildVoiceOverName` (0x007F2B70): the event path is `%ls/VO/%ld` (0x00B24674, formatted at 0x007F2BEF) with the
    /// suffix after it.
    #[test]
    fn build_voice_over_name_0x007f2b70_formats_the_event_path() {
        let name = build_voice_over_name("bhm100_jowan", 36451, false, |_| true);
        assert_eq!(name.event, format!("bhm100_jowan/VO/36451{VOICE_SUFFIX_MALE}"));
        let name = build_voice_over_name("bhm100_jowan", 7, true, |_| true);
        assert_eq!(name.event, format!("bhm100_jowan/VO/7{VOICE_SUFFIX_FEMALE}"));
    }

    /// `BuildVoiceOverName` (0x007F2B70): the line name is the strref in decimal (`FromUnsignedLong` 0x004C2840, 0x007F2CCC),
    /// no bank, with the event's own suffix (0x007F2CD1 pushes the same ESI).
    #[test]
    fn build_voice_over_name_0x007f2b70_names_the_line_with_the_events_suffix() {
        let female = build_voice_over_name("b", 36454, true, |_| true);
        assert_eq!(female.line, format!("36454{VOICE_SUFFIX_FEMALE}"));
        assert!(female.event.ends_with(VOICE_SUFFIX_FEMALE));
        let male = build_voice_over_name("b", 36454, true, |_| false);
        assert_eq!(male.line, format!("36454{VOICE_SUFFIX_MALE}"));
        assert!(male.event.ends_with(VOICE_SUFFIX_MALE));
    }

    /// `BuildVoiceOverName` (0x007F2B70): the event's strref is written signed (`%ld` of 0x00B24674, 0x007F2BEF), so the
    /// line with no text `ShowLine` hands over (0x0068E89C) is the event `<bank>/VO/-1`, and the `_f` event asked about is
    /// that one's.
    #[test]
    fn build_voice_over_name_0x007f2b70_writes_the_events_strref_signed() {
        let name = build_voice_over_name("b", u32::MAX, false, |_| false);
        assert_eq!(name.event, "b/VO/-1_m");
        let asked = std::cell::RefCell::new(Vec::new());
        let name = build_voice_over_name("b", 0x8000_0000, true, |event| {
            asked.borrow_mut().push(event.to_owned());
            true
        });
        assert_eq!(name.event, "b/VO/-2147483648_f");
        assert_eq!(*asked.borrow(), ["b/VO/-2147483648_f"]);
        assert_eq!(
            build_voice_over_name("b", 0x7FFF_FFFF, false, |_| false).event,
            "b/VO/2147483647_m"
        );
    }

    /// `BuildVoiceOverName` (0x007F2B70): the line's strref is written unsigned (`FromUnsignedLong`'s `%lu`, 0x007F2CCC),
    /// where the same call's event is signed: the line with no text is `4294967295`.
    #[test]
    fn build_voice_over_name_0x007f2b70_writes_the_lines_strref_unsigned() {
        let name = build_voice_over_name("b", u32::MAX, true, |_| true);
        assert_eq!(name.line, "4294967295_f");
        assert_eq!(name.event, "b/VO/-1_f");
        assert_eq!(
            build_voice_over_name("b", 0x8000_0000, false, |_| false).line,
            "2147483648_m"
        );
    }

    /// `BuildVoiceOverName` (0x007F2B70): a female leader whose `_f` event is missing gets `_m` in both names, and the `_m`
    /// event is never asked about (JZ 0x007F2C5E, no second `EventExists`).
    #[test]
    fn build_voice_over_name_0x007f2b70_does_not_look_for_the_m_event() {
        let asked = std::cell::RefCell::new(Vec::new());
        let name = build_voice_over_name("b", 5, true, |event| {
            asked.borrow_mut().push(event.to_owned());
            false
        });
        assert_eq!(
            name,
            VoiceOverName {
                event: "b/VO/5_m".into(),
                line: "5_m".into()
            }
        );
        assert_eq!(*asked.borrow(), ["b/VO/5_f"]);
    }

    /// `BuildVoiceOverName` (0x007F2B70): `_f` only for a female leader (0x007F2C2A) whose `_f` event exists (0x007F2C5E), the
    /// event asked being the `_f` one; any other way `_m`.
    #[test]
    fn build_voice_over_name_0x007f2b70_takes_f_only_where_its_event_exists() {
        let asked = std::cell::RefCell::new(Vec::new());
        let only = |event: &str| {
            asked.borrow_mut().push(event.to_owned());
            event == "b/VO/9_f"
        };
        let name = build_voice_over_name("b", 9, true, only);
        assert_eq!(
            name,
            VoiceOverName {
                event: "b/VO/9_f".into(),
                line: "9_f".into()
            }
        );
        assert_eq!(*asked.borrow(), ["b/VO/9_f"]);
        let name = build_voice_over_name("b", 10, true, only);
        assert_eq!(
            name,
            VoiceOverName {
                event: "b/VO/10_m".into(),
                line: "10_m".into()
            }
        );
    }

    /// `BuildVoiceOverName` (0x007F2B70): a party leader that is no creature (`GetCreatureById` null, 0x007F2C1F) or not
    /// female asks for no event and names `_m`.
    #[test]
    fn build_voice_over_name_0x007f2b70_asks_nothing_for_a_male_or_missing_leader() {
        let mut world = World::default();
        assert!(!voice_female(&world), "no leader");
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.party_state.leader = leader;
        world.get_mut(leader).unwrap().state.insert("gender", 1);
        let asked = std::cell::Cell::new(false);
        let name = build_voice_over_name("b", 3, voice_female(&world), |_| {
            asked.set(true);
            true
        });
        assert!(!asked.get());
        assert_eq!(name.line, "3_m");
        assert_eq!(name.event, "b/VO/3_m");
    }

    /// `BuildVoiceOverName` (0x007F2B70) reads the party leader alone (`GetParty` +0x1E8, 0x007F2C06): a female hero who does
    /// not lead hears the male voice, a female leader the female one, whoever speaks.
    #[test]
    fn build_voice_over_name_0x007f2b70_follows_the_leader_not_the_hero() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.party_state.leader = leader;
        world.get_mut(leader).unwrap().state.insert("gender", 1);
        let hero = world.hero();
        if let Some(h) = world.get_mut(hero) {
            h.state.insert("gender", VOICE_FEMALE_GENDER);
        }
        assert_eq!(
            build_voice_over_name("b", 1, voice_female(&world), |_| true).line,
            "1_m"
        );
        world
            .get_mut(leader)
            .unwrap()
            .state
            .insert("gender", VOICE_FEMALE_GENDER);
        assert_eq!(
            build_voice_over_name("b", 1, voice_female(&world), |_| true).line,
            "1_f"
        );
    }

    /// 0x007F0C15 compares each record against the conversation's own +0x30, read from `this`: the player the start line
    /// set is kept bound, and the party's leader of now, where that is someone else, is released like any other.
    #[test]
    fn make_line_cutscene_0x007f0960_keeps_the_conversations_player_not_the_leader_of_now() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let player = world.add(ObjectType::Creature, "p", "p", area, Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.party_state.leader = leader;
        assert_eq!(crate::game::party::membership::leader(&world), leader);
        let mut playing = playing_of(owner, player);
        for id in [owner, player, leader] {
            playing.participants.bind_participant(id);
        }
        let released = playing.make_line_cutscene(true, owner);
        assert_eq!(released.iter().map(|r| r.id).collect::<Vec<_>>(), [leader]);
        assert_eq!(playing.participants.bound_ids(), [owner, player]);
    }

    /// 0x007F0B5C: a cut whose line is not StageAtCurrentLocation returns before the loop, so no participant is released
    /// or marked.
    #[test]
    fn make_line_cutscene_0x007f0960_releases_no_one_unless_staged_at_the_current_location() {
        let mut playing = playing_of(1, 2);
        for id in [1, 2, 3] {
            playing.participants.bind_participant(id);
        }
        assert!(playing.make_line_cutscene(false, 1).is_empty());
        assert_eq!(playing.participants.bound_ids(), [1, 2, 3]);
        assert_eq!(playing.participants.remove_marked(), (Vec::new(), Vec::new()));
    }

    /// A world with an owner and a party leader who is not the owner.
    fn owner_and_leader() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "p", "p", area, Vec3::ZERO);
        world.party_state.leader = leader;
        (world, owner, leader)
    }

    /// Plays the start line `start` of `owner`'s conversation `playing` (`PlayStartLine` 0x007F2370): its answer and the
    /// scripts that ran.
    fn play_start(
        world: &mut World,
        owner: u32,
        playing: &mut Playing,
        lines: &[Option<L>],
        start: Option<u32>,
    ) -> (bool, Vec<String>) {
        let mut scripts = Ran::default();
        let mut run = Run {
            world,
            scripts: &mut scripts,
            text_empty: &text_empty,
            owner,
            passed: 0,
        };
        let answer = playing.play_start_line(&mut run, lines, start, &mut Cleared::default());
        (answer, scripts.0)
    }

    fn acting_line(ambient: bool) -> L {
        L {
            text: 5,
            ambient,
            action: C {
                script: "act".to_owned(),
                parameter: 0,
            },
            ..Default::default()
        }
    }

    /// 0x007F239C..0x007F23AC: +0x30 is the party's leader (`GetParty`, its +0x1E8), set first, with a start line or none.
    #[test]
    fn play_start_line_0x007f2370_takes_the_party_leader_as_player() {
        let lines = vec![Some(acting_line(false))];
        for start in [None, Some(0)] {
            let (mut world, owner, leader) = owner_and_leader();
            let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
            play_start(&mut world, owner, &mut playing, &lines, start);
            assert_eq!(playing.player, leader);
        }
    }

    /// 0x007F23B5 and 0x007F23C0: `AddParticipant(+0x28)` then `AddParticipant(+0x30)`, before the +0x3C test, so both are
    /// listed in that order and frozen even with no start line; an owner who leads the party is one record.
    #[test]
    fn play_start_line_0x007f2370_adds_the_owner_then_the_player() {
        let (mut world, owner, leader) = owner_and_leader();
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        play_start(&mut world, owner, &mut playing, &[], None);
        assert_eq!(playing.participants.ids(), [owner, leader]);
        assert!(world.frozen.contains(&owner) && world.frozen.contains(&leader));

        let (mut world, owner, _) = owner_and_leader();
        world.party_state.leader = owner;
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        play_start(&mut world, owner, &mut playing, &[], None);
        assert_eq!(playing.participants.ids(), [owner]);
    }

    /// 0x007F23C5 `cmp [esi+0x3C], -1; jz 0x007f2447`: no start line answers false (`xor al, al`) and plays nothing (no
    /// action, no line shown), the participants it added left listed.
    #[test]
    fn play_start_line_0x007f2370_answers_false_with_no_start_line() {
        let (mut world, owner, leader) = owner_and_leader();
        let lines = vec![Some(acting_line(false))];
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        let (answer, ran) = play_start(&mut world, owner, &mut playing, &lines, None);
        assert!(!answer);
        assert!(ran.is_empty(), "no action run");
        assert!(world.journal.conversations.is_empty(), "no line shown");
        assert!(!playing.begun && !playing.begin_due);
        assert_eq!(playing.participants.ids(), [owner, leader]);
    }

    /// 0x007F2431 `call PlayLine(+0x3C)`: the start line is played after the participants are added, and its answer is
    /// `PlayStartLine`'s: an ordinary line is shown (journal, mode begun) and its action run.
    #[test]
    fn play_start_line_0x007f2370_plays_the_start_line_and_answers_its_answer() {
        let (mut world, owner, leader) = owner_and_leader();
        let lines = vec![Some(acting_line(false))];
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        let (answer, ran) = play_start(&mut world, owner, &mut playing, &lines, Some(0));
        assert!(answer);
        assert_eq!(ran, ["act"]);
        assert_eq!(world.journal.conversations.len(), 1, "the line shown");
        assert!(playing.begun && playing.begin_due);
        assert_eq!(playing.line, 0);
        assert_eq!(playing.participants.ids(), [owner, leader]);
    }

    /// `PlayLine`'s ambient switch (0x007F2000..0x007F2033) on the start line: the player `PlayStartLine` just added (+0x30)
    /// is taken back off the list and no longer frozen, the conversation is ambient, and the answer is true, with nothing
    /// shown and the action left to the ambient manager.
    #[test]
    fn play_start_line_0x007f2370_an_ambient_start_line_takes_the_player_back_off() {
        let (mut world, owner, leader) = owner_and_leader();
        let lines = vec![Some(acting_line(true))];
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        let (answer, ran) = play_start(&mut world, owner, &mut playing, &lines, Some(0));
        assert!(answer);
        assert!(playing.ambient);
        assert_eq!(playing.player, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(playing.participants.ids(), [owner]);
        assert!(!world.frozen.contains(&leader));
        assert!(ran.is_empty(), "the action is the manager's");
        assert!(world.journal.conversations.is_empty());
    }

    /// `LineHasCut` (0x007EFC30) true for a line its caller `PlayLine` (0x007F1EF0) finds with no text: an NPC line with a cut
    /// is not passed over, but shown so its cut plays.
    #[test]
    fn line_has_cut_0x007efc30_a_textless_npc_line_with_a_cut_is_not_passed_over() {
        let l = L {
            cutscene: true,
            ..L::default()
        };
        assert!(!crate::conversation::passed_over(true, &l));
    }

    /// `LineHasCut` (0x007EFC30) false (`JZ` at 0x007F1F82): an NPC line with no text and no cut is passed over. One with
    /// text is not, and its cut is not asked for (`JNZ` at 0x007F1F76).
    #[test]
    fn line_has_cut_0x007efc30_a_textless_npc_line_without_a_cut_is_passed_over() {
        let l = L::default();
        assert!(crate::conversation::passed_over(true, &l));
        assert!(!crate::conversation::passed_over(false, &l));
        let with_cut = L {
            cutscene: true,
            ..L::default()
        };
        assert!(!crate::conversation::passed_over(false, &with_cut));
    }

    /// Scripts none of which can be run (RunScript's 0): every action fails.
    struct Missing;

    impl Scripts for Missing {
        fn run(&mut self, _: &mut World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Err("missing".into())
        }
        fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
            None
        }
        fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
    }

    /// A creature tagged "owner" in the area of `o`, at its place: a conversation's owner, which its lines' tags are resolved
    /// from (`ResolveObjectTag` 0x007F2D80).
    fn owner_by(world: &mut World, o: u32) -> u32 {
        let area = world.get(o).unwrap().area;
        world.add(ObjectType::Creature, "owner", "owner", area, Vec3::ZERO)
    }

    /// A world with an area, a creature tagged "o" that speaks and a creature tagged "guard", inactive: (world, o, guard).
    fn guard_world() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let o = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(guard).unwrap().active = false;
        (world, o, guard)
    }

    /// A line spoken by "o": ambient or not, with this text, Visibility 1, the action "s".
    fn said(ambient: bool, text: u32) -> L {
        L {
            speaker: "o".into(),
            ambient,
            text,
            visibility: 1,
            action: C {
                script: "s".into(),
                parameter: 0,
            },
            ..L::default()
        }
    }

    /// `PlayLine` (0x007F1EF0) plays `lines`' line 0 in `playing` (`show_line`), `passed` lines passed over before it: its
    /// answer, the count after, the speakers whose barks it cleared and the scripts run.
    fn play(
        world: &mut World,
        playing: &mut Playing,
        lines: &[Option<L>],
        passed: u32,
    ) -> (bool, u32, Vec<u32>, Vec<String>) {
        let mut scripts = Ran::default();
        let mut cleared = Cleared::default();
        let mut run = run_on(world, &mut scripts, passed);
        let answer = playing.show_line(&mut run, lines, 0, &mut cleared);
        let passed = run.passed;
        (answer, passed, cleared.0, scripts.0)
    }

    /// `PlayLine` (0x007F1EF0) with a start line: its switches at its start (phase 0, 0x007F1FC1) and its speaker added
    /// (`AddParticipant` 0x007F1FEB, so frozen) whatever the line. Here a line not ambient in an ambient conversation, which
    /// then fails (0x007F20BC) with no bark cleared, no marks and no action.
    #[test]
    fn play_line_0x007f1ef0_switches_and_adds_the_speaker_whatever_the_line() {
        let (mut world, o, guard) = guard_world();
        let line = L {
            switches: vec![("guard".into(), 1)],
            ..said(false, 5)
        };
        let owner = owner_by(&mut world, o);
        let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
        playing.ambient = true;
        let (answer, _, cleared, ran) = play(&mut world, &mut playing, &[Some(line)], 0);
        assert!(!answer);
        assert!(world.get(guard).unwrap().active, "switched at its start");
        assert!(playing.participants.ids().contains(&o) && world.frozen.contains(&o));
        assert!(cleared.is_empty() && ran.is_empty() && playing.once.is_empty());
    }

    /// `PlayLine` (0x007F1EF0): an ambient line releases every participant (`ReleaseAllParticipants(0)`, 0x007F2000).
    #[test]
    fn play_line_0x007f1ef0_an_ambient_line_releases_every_participant() {
        let (mut world, o, guard) = guard_world();
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        playing.participants.bind_participant(guard);
        playing.participants.bind_participant(o);
        play(&mut world, &mut playing, &[Some(said(true, 5))], 0);
        assert!(!playing.participants.is_bound(guard) && !playing.participants.is_bound(o));
    }

    /// `PlayLine` (0x007F1EF0): the first ambient line takes the player (+0x30) off the list (`RemoveParticipant` 0x007F1370,
    /// so no longer frozen), sets +0x30 to -1 and the conversation ambient (+0x35, 0x007F2033); a later one has no player
    /// to take off and answers as the first.
    #[test]
    fn play_line_0x007f1ef0_the_first_ambient_line_takes_the_player_off_and_makes_it_ambient() {
        let (mut world, o, _) = guard_world();
        let area = world.get(o).unwrap().area;
        let player = world.add(ObjectType::Creature, "p", "p", area, Vec3::ZERO);
        let mut playing = playing_of(9, player);
        admit(&mut world, &mut playing.participants, player);
        let (answer, ..) = play(&mut world, &mut playing, &[Some(said(true, 5))], 0);
        assert!(answer);
        assert!(playing.ambient);
        assert_eq!(playing.player, crate::scripting::value::OBJECT_INVALID);
        assert!(!playing.participants.ids().contains(&player) && !world.frozen.contains(&player));
        let (again, ..) = play(&mut world, &mut playing, &[Some(said(true, 5))], 0);
        assert!(again && playing.ambient);
    }

    /// `PlayLine` (0x007F1EF0): a dialogue line ends its speaker's barks (`Clear(speaker, 0, 0)`, 0x007F20DD) whether it is
    /// then shown or passed over.
    #[test]
    fn play_line_0x007f1ef0_a_dialogue_line_clears_its_speakers_barks() {
        for text in [5, 0] {
            let (mut world, o, _) = guard_world();
            let owner = owner_by(&mut world, o);
            let mut playing = playing_of(owner, crate::scripting::value::OBJECT_INVALID);
            let (_, _, cleared, _) = play(&mut world, &mut playing, &[Some(said(false, text))], 0);
            assert_eq!(cleared, [o], "text {text}");
        }
    }

    /// `PlayLine` (0x007F1EF0): a dialogue line passed over (no text, no cut) is not shown: dialogue mode not begun, no
    /// journal line, and the count of lines passed over up one (0x007F2139).
    #[test]
    fn play_line_0x007f1ef0_a_dialogue_line_passed_over_is_counted_not_shown() {
        let (mut world, _, _) = guard_world();
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        let (answer, passed, ..) = play(&mut world, &mut playing, &[Some(said(false, 0))], 3);
        assert!(answer);
        assert_eq!(passed, 4);
        assert!(!playing.begun && !playing.begin_due);
        assert!(world.journal.conversations.is_empty());
    }

    /// `PlayLine` (0x007F1EF0): a dialogue line shown begins dialogue mode once (`BeginOnce` 0x007F2109), is shown (`ShowLine`,
    /// its journal line) and sets the count of lines passed over to 0 (0x007F212D).
    #[test]
    fn play_line_0x007f1ef0_a_dialogue_line_shown_begins_the_mode_and_resets_the_count() {
        let (mut world, _, _) = guard_world();
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        let (answer, passed, ..) = play(&mut world, &mut playing, &[Some(said(false, 5))], 3);
        assert!(answer);
        assert_eq!(passed, 0);
        assert!(playing.begun && playing.begin_due);
        assert_eq!(world.journal.conversations[0], [[u32::MAX, 5, 0]]);
    }

    /// `PlayLine` (0x007F1EF0)'s tail, for a line shown and a line passed over alike: marked (Visibility 1,
    /// `MarkLineUsedThisConversation` 0x007F2165), the current line set (+0x38, 0x007F216D) and its action run (0x007F2170).
    #[test]
    fn play_line_0x007f1ef0_its_tail_marks_sets_the_line_and_acts() {
        for text in [5, 0] {
            let (mut world, _, _) = guard_world();
            let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
            playing.line = 7;
            let (answer, _, _, ran) = play(&mut world, &mut playing, &[Some(said(false, text))], 0);
            assert!(answer, "text {text}");
            assert!(playing.once.contains(&0), "text {text}");
            assert_eq!(playing.line, 0, "text {text}");
            assert_eq!(ran, ["s"], "text {text}");
        }
    }

    /// `PlayLine` (0x007F1EF0)'s tail: an action that cannot be run answers false (0x007F2177), after the line's marks.
    #[test]
    fn play_line_0x007f1ef0_a_failed_action_fails_the_line_after_its_marks() {
        let (mut world, _, _) = guard_world();
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        let mut cleared = Cleared::default();
        let lines = [Some(said(false, 5))];
        let mut missing = Missing;
        let mut run = run_on(&mut world, &mut missing, 0);
        assert!(!playing.show_line(&mut run, &lines, 0, &mut cleared));
        assert!(playing.once.contains(&0));
    }

    /// `PlayLine` (0x007F1EF0)'s tail in a dialogue: a line shown is given an empty reply list (`ShowResponses` of an empty
    /// vector, 0x007F21D5) and answers true; a line passed over answers what `OfferReplies` (0x007F21A2) answers, here its
    /// reply with text offered.
    #[test]
    fn play_line_0x007f1ef0_offers_no_reply_at_a_show_and_hands_a_line_passed_over_to_offer_replies() {
        let (mut world, _, _) = guard_world();
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        playing.replies = vec![4];
        let (answer, ..) = play(&mut world, &mut playing, &[Some(said(false, 5))], 0);
        assert!(answer && playing.replies.is_empty());
        let lines = vec![
            Some(L {
                children: vec![1],
                ..said(false, 0)
            }),
            reply(7),
        ];
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        playing.begun = true;
        let mut scripts = Ran::default();
        let mut run = run_on(&mut world, &mut scripts, 0);
        assert!(playing.arrive(&mut run, &lines, 0, &mut Cleared::default()));
        assert_eq!(playing.replies, [1]);
        assert_eq!(playing.passed, 0);
    }

    /// `PlayLine` (0x007F1EF0): an ambient conversation's line offers no replies (0x007F2181 `jnz` past the offer): the
    /// replies stand as they were.
    #[test]
    fn play_line_0x007f1ef0_an_ambient_conversations_line_offers_no_replies() {
        let (mut world, _, _) = guard_world();
        let mut playing = playing_of(9, crate::scripting::value::OBJECT_INVALID);
        playing.replies = vec![4];
        let (answer, ..) = play(&mut world, &mut playing, &[Some(said(true, 5))], 0);
        assert!(answer);
        assert!(playing.ambient);
        assert_eq!(playing.replies, [4]);
    }

    /// `Conversation::Conversation` (0x007F1850): the other party (+0x2C) is none (-1 at 0x007F18A0) until `Open` writes it.
    #[test]
    fn conversation_0x007f1850_a_new_conversation_has_no_other_party() {
        let playing = Playing::new(9, "owner", "c", 0, HashSet::new(), false);
        assert_eq!(playing.other, crate::scripting::value::OBJECT_INVALID);
    }

    /// `Conversation::Conversation` (0x007F1850): the player participant (+0x30) is none (-1 at 0x007F18A3) until the start
    /// line sets it.
    #[test]
    fn conversation_0x007f1850_a_new_conversation_has_no_player() {
        let playing = Playing::new(9, "owner", "c", 0, HashSet::new(), false);
        assert_eq!(playing.player, crate::scripting::value::OBJECT_INVALID);
    }

    /// `Conversation::Conversation` (0x007F1850): dialogue mode is not begun (+0x34 = 0 at 0x007F18A6).
    #[test]
    fn conversation_0x007f1850_a_new_conversation_has_not_begun() {
        let playing = Playing::new(9, "owner", "c", 0, HashSet::new(), false);
        assert!(!playing.begun);
        assert!(!playing.begin_due);
    }

    /// `Conversation::Conversation` (0x007F1850): not ambient (+0x35 = 0 at 0x007F18A9), a slideshow's neither.
    #[test]
    fn conversation_0x007f1850_a_new_conversation_is_not_ambient() {
        for slideshow in [false, true] {
            let playing = Playing::new(9, "owner", "c", 0, HashSet::new(), slideshow);
            assert!(!playing.ambient);
        }
    }

    /// `Conversation::Conversation` (0x007F1850): the participants vector (+0x70) is built empty (0x007F18D1).
    #[test]
    fn conversation_0x007f1850_a_new_conversation_has_no_participants() {
        let playing = Playing::new(9, "owner", "c", 0, HashSet::new(), false);
        assert!(playing.participants.ids().is_empty());
    }

    /// `Conversation::Conversation` (0x007F1850): the camera offset (+0x80..+0x88) is zero (0x007F18D6-0x007F18E6).
    #[test]
    fn conversation_0x007f1850_a_new_conversation_has_a_zero_camera_offset() {
        let playing = Playing::new(9, "owner", "c", 0, HashSet::new(), false);
        assert_eq!(playing.camera_offset, Vec3::ZERO);
    }

    /// `Conversation::Conversation` (0x007F1850): the used-lines vector (+0x60) is built empty (0x007F18C3); the lines spoken
    /// once are only those the caller hands over.
    #[test]
    fn conversation_0x007f1850_a_new_conversation_has_spoken_no_once_lines_of_its_own() {
        let fresh = Playing::new(9, "owner", "c", 0, HashSet::new(), false);
        assert!(fresh.once.is_empty());
        let carried = Playing::new(9, "owner", "c", 0, HashSet::from([3]), false);
        assert_eq!(carried.once, HashSet::from([3]));
    }
}
