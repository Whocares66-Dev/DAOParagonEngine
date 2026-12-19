use super::{DialogueMode, LineCut, LinePresentation, Reply, Screen};
use crate::conversation::ambient::AmbientDialogs;
use crate::conversation::line_rules::continue_waits_for_click;
use crate::conversation::participants::enters_dialogue;
use crate::conversation::walk::{Conversation, Talk, speaker_name_strref};
use crate::game::combat::is_creature;
use crate::game_modes::staging::{self, EntryStep, LineTimer, Lockout};
use crate::scripting::value::OBJECT_INVALID;

impl Screen {
    /// ShowLine sets NPCLine itself for slides and ordinary lines (including a failed cut load).
    fn show_file_text(&mut self, world: &crate::world::World, conversation: &Conversation, line: u32) {
        let file = conversation.file();
        self.npc_text = (file.text(line), file.inline_text(line).map(str::to_owned));
        // The next cut can retain this text before its first cue. Keep its actor with it.
        self.npc_speaker = world.get(self.speaker).map(|o| o.tag.clone());
        self.has_voice = false;
    }

    #[cfg(test)]
    pub(in crate::conversation) fn reply_state(&self) -> (Option<u32>, &[Reply]) {
        (self.npc_line, &self.replies)
    }

    /// `ShowResponses` (0x00690B70): the replies offered, an empty list until the line's time is up, `continueWaits`
    /// stored into +0x1B4 (cleared where the active line cut does not wait on its voice), and the run told the
    /// interface ([`crate::gui::ResponsesShown`]), whose observers of the replies and the ready flag each run tells.
    pub(in crate::conversation) fn offer(&mut self, world: &mut crate::world::World, replies: Vec<u32>, waits: bool) {
        self.replies.clear();
        self.replies.extend(replies.into_iter().map(Reply::of));
        let cut_play_until_vo = match self.cut {
            LineCut::Playing { play_until_vo } => Some(play_until_vo),
            LineCut::Ordinary | LineCut::Pending => None,
        };
        self.continue_waits_for_click = continue_waits_for_click(waits, cut_play_until_vo);
        world.tell(crate::gui::ResponsesShown);
    }

    /// `PlayLine`'s tail in a dialogue (0x007F2197): the line played, shown or passed over, its action run, is the one
    /// whose replies the mode offers ([`Screen::npc_line`]).
    pub(in crate::conversation) fn played(&mut self, line: u32) {
        self.npc_line = Some(line);
    }

    /// The last line's voice stopped where that line had no cut and its speaker is there (`StopVoice(true, cancelFade)`:
    /// `ShowLine` 0x0068E250 at its head, `TakeReply` 0x0068D8F0 first), told to the host
    /// ([`crate::animation::play::StopVoice`]).
    pub(super) fn stop_voice(&self, world: &mut crate::world::World) {
        if self.cut == LineCut::Ordinary && world.get(self.speaker).is_some() {
            world.tell(crate::animation::play::StopVoice {
                object: self.speaker,
                cancel_fade: self.cancel_fade.resets_face(),
            });
        }
    }

    /// `OfferReplies`'s pass-through writes the line's timer 0 (0x007F1E66).
    pub(in crate::conversation) fn passed_on(&mut self) {
        self.timer = LineTimer::default();
    }

    /// `ResetConversationState` (0x0068F420): no line shown, no reply, the timer 0, no reply queued.
    pub(super) fn reset(&mut self) {
        let (forced, cancel_fade, entry_acts) = (self.forced, self.cancel_fade, std::mem::take(&mut self.entry_acts));
        self.replies.clear();
        *self = Self {
            forced,
            presentation: self.presentation,
            cancel_fade,
            entry_acts,
            replies: std::mem::take(&mut self.replies),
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
pub(in crate::conversation) fn begin_conversation(
    screen: &mut Screen,
    talk: &mut Talk<'_>,
    conversation: &Conversation,
) {
    // BeginConversation initializes ConversationData before the first ShowLine.
    screen.npc_text = (u32::MAX, None);
    screen.npc_speaker = None;
    screen.has_voice = true;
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
                let tables = game.tables;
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
/// participants removed and every one released (0x0068E3F1 to 0x0068E43F); the camera partner turned to the speaker
/// and, where both are creatures, the speaker to the partner, each look-at given its slot 1 (`SetLookAtTarget(id, 1)`
/// 0x0069EAA0), enabled (`LookAt::Enable` 0x006CAB00), its eye offset cleared and kept so (0x0068E60A to 0x0068E6EB);
/// for a speaker that is a creature, event 86 delivered at once to the module (0x0068E7E7); and, for a speaker that
/// exists, whether the line reverts (+0x2C8, read by [`DialogueMode::take_reply`]). A line's cut writes its run time to
/// the timer once the host has made it ([`DialogueMode::resolve_line_cut`]); until then the timer stands at 0. The
/// voice, the gesture and the camera are the host's ([`DialogueMode::take_line_to_voice`]).
pub(in crate::conversation) fn show_line(
    screen: &mut Screen,
    talk: &mut Talk<'_>,
    conversation: &mut Conversation,
    speaker: u32,
    line: u32,
) {
    screen.stop_voice(talk.world);
    let text = conversation.file().text(line);
    let has_cut = conversation.file().line(line).is_some_and(|l| l.cutscene && !l.skip);
    let name = speaker_name_strref(talk.world, speaker);
    talk.world.plots_mut().journal.add_conversation_line(name, text);
    screen.presentation.0 = screen.presentation.0.wrapping_add(1);
    screen.shown = Some(line);
    screen.cut = if has_cut && !screen.forced {
        LineCut::Pending
    } else {
        LineCut::Ordinary
    };
    screen.speaker = speaker;
    screen.unvoiced = true;
    screen.timer_pending = true;
    if screen.cut == LineCut::Ordinary {
        screen.show_file_text(talk.world, conversation, line);
    } else {
        // A successful cut leaves NPCLine and HasVO alone until a SpeakLine action runs.
        screen.voice_until = None;
        screen.voice_over = false;
    }
    if screen.forced {
        return;
    }
    if has_cut {
        screen.timer = LineTimer::default();
        return;
    }
    stage_ordinary(screen, talk, conversation, speaker, line);
}

/// ShowLine's ordinary branch (0x0068E250) also runs when MakeLineCutscene returns null.
fn stage_ordinary(screen: &mut Screen, talk: &mut Talk<'_>, conversation: &mut Conversation, speaker: u32, line: u32) {
    let owner = conversation.owner();
    let controlled = crate::game::party::selection::controlled(talk.world.party_state());
    let partner = staging::partner_is(controlled, owner, talk.world.hero(), OBJECT_INVALID);
    let partner = is_creature(talk.world, partner).then_some(partner);
    conversation.stage_without_cut(talk, speaker, partner);
    if let Some(partner) = partner {
        let speaks = is_creature(talk.world, speaker);
        for (me, other) in std::iter::once((partner, speaker)).chain(speaks.then_some((speaker, partner))) {
            if let Some(look) = talk.world.look_at(me) {
                look.set_conversation_target(Some(other));
                look.enable();
                look.hold_eye_offset();
            }
        }
    }
    if staging::sends_enters_dialogue(false, is_creature(talk.world, speaker)) {
        enters_dialogue(talk.world, talk.scripts, speaker);
    }
    if talk.world.get(speaker).is_some() {
        screen.revert = conversation.file().line(line).is_some_and(|l| l.revert_animation);
    }
}

impl DialogueMode {
    /// The line shown (+0x174).
    pub fn shown_line(&self) -> Option<u32> {
        self.conversation.as_ref().and(self.screen.shown)
    }

    pub fn presentation(&self) -> Option<LinePresentation> {
        self.shown_line().map(|_| self.screen.presentation)
    }

    /// The movie's current NPCLine as a talk-table reference and optional inline text.
    pub fn npc_text(&self) -> (u32, Option<&str>) {
        (self.screen.npc_text.0, self.screen.npc_text.1.as_deref())
    }

    /// The actor whose text a cut is displaying, for the remote and placeholder speaker labels.
    /// Ordinary lines use their normal dialogue speaker lookup.
    pub fn cut_speaker_tag(&self) -> Option<&str> {
        if self.plays_cut() {
            self.screen.npc_speaker.as_deref()
        } else {
            None
        }
    }

    /// The speaker of the line shown (+0x16C).
    pub fn speaker(&self) -> Option<u32> {
        self.shown_line().map(|_| self.screen.speaker)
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

    /// The line shown is staged (`ShowLine` 0x0068E476): not a slideshow's.
    pub fn stages_line(&self) -> bool {
        !self.screen.forced
    }

    /// A pending or loaded cut owns the line. A failed load leaves it to ordinary dialogue.
    pub fn plays_cut(&self) -> bool {
        self.shown_line().is_some() && self.screen.cut != LineCut::Ordinary
    }

    /// The continue waits for its click (+0x1B4): written by `ShowResponses` (0x00690B70) from `OfferReplies`'s
    /// `npc_line` NoVOIngame when offering a lone continue, cleared where the active line cut does not play until its
    /// voice.
    pub fn continue_waits_for_click(&self, cut_runs_on: bool) -> bool {
        continue_waits_for_click(self.screen.continue_waits_for_click, cut_runs_on.then_some(false))
    }

    pub fn has_entry_acts(&self) -> bool {
        !self.screen.entry_acts.is_empty()
    }

    /// The steps of `BeginConversation` (0x006913E0) the host carries out on the creatures: the controlled creature's
    /// controller to state 0, the owner's pause, hard stop and turn.
    pub fn take_entry_acts(&mut self) -> Vec<(u32, EntryStep)> {
        std::mem::take(&mut self.screen.entry_acts)
    }

    pub fn has_line_to_voice(&self) -> bool {
        self.screen.unvoiced
    }

    /// A line shown that the host is to voice now (the rest of `ShowLine`: the last line's voice stopped, this one's
    /// voice, gesture and length), answered once a line.
    pub fn take_line_to_voice(&mut self) -> bool {
        std::mem::take(&mut self.screen.unvoiced)
    }

    /// [`Self::line_voiced_with_barks`] for a test stage that voices its line without its bark manager: one made for
    /// the call is given, so a line of the stage's that passes on into a bark loses the hand-over.
    /// The host played the shown line's voice (or none): who speaks it, whether it has one, and the line's length, the
    /// voice's or 1.0 for a NoVOIngame line (`ShowLine` 0x0068E944, 0x0068E959), none for a slideshow's line or one
    /// whose speaker is gone, whose timer keeps what it held; less the lead (0x0068EC02). The update that showed the
    /// line runs its tail on the new timer, `dt` its seconds (0x0068E1C7), with the bark manager, so an offer passing
    /// on into an ambient line hands the conversation over. A line cut's voice and length are the cut's.
    pub fn line_voiced_with_barks(
        &mut self,
        talk: &mut Talk<'_>,
        barks: &mut AmbientDialogs,
        (speaker, has_voice, length, line_cut): (Option<u32>, bool, Option<f32>, bool),
        dt: f32,
    ) {
        self.screen.voice_speaker = speaker;
        if line_cut {
            // A cue at time zero may already have set the movie's text and started its voice.
            return;
        }
        self.screen.has_voice = has_voice;
        self.screen.voice_over = false;
        self.screen.voice_until = has_voice.then_some(f32::INFINITY);
        if std::mem::take(&mut self.screen.timer_pending) {
            self.screen.timer.show(length);
            if self.screen.timer.tick(dt) {
                self.offer_shown(talk, barks);
            }
        }
    }

    pub fn waiting_for_voice(&self) -> bool {
        self.screen.voice_until == Some(f32::INFINITY)
    }

    /// Resolve a pending start. A cancelled voice has no time left to play.
    pub fn voice_began(&mut self, now: f32, seconds: f32) {
        if self.waiting_for_voice() {
            self.screen.voice_until = Some(now + seconds);
        }
    }

    /// A seek stopped the line cut's voice.
    pub fn cut_voice_until(&mut self, line: LinePresentation, until: f32) {
        if self.presentation() == Some(line) {
            self.screen.voice_until = Some(until);
        }
    }

    /// Part of `EC::Cutscene::Actor::ActionSpeakLine::Update` (0x007CF840): the first run in dialogue
    /// calls GameModeDialog::SetNPCLine (0x0068CED0 at 0x007CFAB7). Only the movie's NPCLine and
    /// HasVO change. The DLG node still owns the speaker, journal entry, timer and replies.
    pub fn set_cut_npc_line(
        &mut self,
        line: LinePresentation,
        text: Option<u32>,
        inline: Option<String>,
        speaker_tag: Option<String>,
        voiced: bool,
    ) {
        if self.presentation() != Some(line) || !matches!(self.screen.cut, LineCut::Playing { .. }) {
            return;
        }
        self.screen.npc_text = (text.unwrap_or(u32::MAX), inline);
        self.screen.npc_speaker = speaker_tag;
        self.screen.has_voice = voiced;
        self.screen.voice_over = false;
        if voiced {
            // Pending until the face starts playback or the voice sounds directly.
            self.screen.voice_until = Some(f32::INFINITY);
        } else if self.screen.voice_until == Some(f32::INFINITY) {
            // A silent cue cannot start the previous pending request. Keep a finite deadline
            // for any voice already sounding across this cue (the player's speakingLines).
            self.screen.voice_until = None;
        }
    }

    /// Whether the conversation's line has a voice playing at `now`.
    pub fn voice_speaking(&self, now: f32) -> bool {
        self.screen.voice_until.is_some_and(|t| now < t)
    }

    /// Resolve the pending load once. A loaded cut supplies its length (0x0068E5BE) and whether it waits on its
    /// voice (`playUntilVoCompletes`, +0x11C), and can have voice only through its speak-line actions.
    pub fn resolve_line_cut(&mut self, length: f32, play_until_vo: bool) {
        if self.screen.cut != LineCut::Pending {
            return;
        }
        self.screen.cut = LineCut::Playing { play_until_vo };
        if std::mem::take(&mut self.screen.timer_pending) {
            self.screen.timer.show(Some(length));
        }
    }

    /// MakeLineCutscene failed. Continue ShowLine from the ordinary branch without logging
    /// the line again or asking for another voice.
    pub fn line_cut_failed(&mut self, talk: &mut Talk<'_>) {
        if self.screen.cut != LineCut::Pending {
            return;
        }
        let (Some(conversation), Some(line)) = (self.conversation.as_mut(), self.screen.shown) else {
            return;
        };
        self.screen.cut = LineCut::Ordinary;
        self.screen.show_file_text(talk.world, conversation, line);
        let speaker = self.screen.speaker;
        stage_ordinary(&mut self.screen, talk, conversation, speaker, line);
    }

    /// The line's cut holds its replies back: it plays, and none are offered yet.
    pub fn cut_holds_replies(&self) -> bool {
        self.plays_cut() && self.screen.replies.is_empty()
    }
}
