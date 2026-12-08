//! Conversation participant lifecycle, staging without cuts, bark transition, and teardown (`~Conversation`,
//! `AbortConversation`).

use super::{Conversation, Kind, Talk};
use crate::conversation::Scripts;
use crate::conversation::line_rules::run_action;
use crate::conversation::participants::{Released, erase, release_effects};
use crate::game::combat::is_creature;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

impl Conversation {
    /// The mode takes it as its active conversation (+0x1C8, `GameModeDialog::Enter` 0x0068FE40): its participants from
    /// now are the mode's, so frozen.
    pub(in crate::conversation) fn freeze_participants(&mut self, world: &mut World) {
        self.freezes = true;
        for id in self.participants.ids() {
            world.insert_frozen(id);
        }
    }

    /// `AddParticipant` (0x007F19E0): listed, and frozen where the conversation is the mode's.
    pub(super) fn admit(&mut self, world: &mut World, id: u32) {
        self.participants.add_participant(id);
        if self.freezes {
            world.insert_frozen(id);
        }
    }

    /// The participants of a staged line with no cut (`GameModeDialog::ShowLine` 0x0068E3F1 to 0x0068E43F): the speaker
    /// and the camera partner added, the marked participants (the last cut's actors this line did not bind again)
    /// released and taken off the list (`RemoveMarkedParticipants` 0x007F12E0), then every bound one released
    /// (`ReleaseAllParticipants(0)` 0x007F0870).
    pub(in crate::conversation) fn stage_without_cut(
        &mut self,
        talk: &mut Talk<'_>,
        speaker: u32,
        partner: Option<u32>,
    ) {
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

    /// The first ambient line of a dialogue (`PlayLine` 0x007F2019 to 0x007F2033): the player taken off the list
    /// (`RemoveParticipant` 0x007F1370) and forgotten, the conversation a bark. Its participants are no longer the
    /// mode's (`GameModeDialog::EndConversation` 0x0068F640 lets the conversation go), so none of them is frozen by it.
    pub(super) fn become_bark(&mut self, talk: &mut Talk<'_>) {
        let player = std::mem::replace(&mut self.player, OBJECT_INVALID);
        let (released, listed) = self.participants.remove(player);
        release_effects(talk.world, talk.scripts, released.as_slice());
        self.kind = Kind::Bark;
        if std::mem::take(&mut self.freezes) {
            erase(talk.world, &self.participants.ids());
            if listed {
                talk.world.remove_frozen(player);
            }
        }
    }

    /// `Conversation::MakeLineCutscene` (0x007F0960), what it does to the participants once the line's cut is built:
    /// for a StageAtCurrentLocation line (0x007F0B5C) every participant but the line's `speaker` and the conversation's
    /// own player (+0x30, the start line's, none once a bark) is released; any other line's cut releases no one. The
    /// cut itself is the cutscene's.
    pub fn make_line_cutscene(&mut self, stage_at_current_location: bool, speaker: u32) -> Vec<Released> {
        if !stage_at_current_location {
            return Vec::new();
        }
        self.participants.release_others(speaker, self.player)
    }

    /// `~Conversation` (0x007F0F50), the conversation deleted, in its order: the ending byte set (+0x94, so its
    /// participants no longer count as in conversation, `HasParticipant` 0x007F0930); the end action run once (its
    /// answer dropped, 0x007F0FE8), DialogIsAmbient whether it had become a bark; every bound participant released;
    /// every listed creature's look-at put back ([`conversation_end_look_ats`]); dialogue mode left
    /// (`LeaveDialogueMode(false)` 0x007EED70, the CALL at 0x007F10A7): for a conversation that began it (+0x34, tested
    /// at 0x007EED97), the mode's `AbortConversation` ([`abort_conversation`]).
    ///
    /// A fault of the exe's, kept (#530, #563): a conversation that began as a dialogue and became a bark keeps its
    /// +0x34 (`LeaveDialogueMode(true)` at its first ambient line calls `EndConversation` 0x0068F640 at 0x007EED8C and
    /// returns without clearing it), so its delete as a bark aborts whatever the dialogue mode holds by then: with a
    /// newer dialogue open that has shown a line, that one's owner has its effects resumed and the mode is marked
    /// finished, so the newer dialogue ends at the controller's next update.
    pub(in crate::conversation) fn end(mut self, talk: &mut Talk<'_>) {
        // The ending byte is this conversation's own; `IsParticipant` (0x0068CC30) asks it of the mode's conversation
        // alone, the one whose participants it freezes, so only that one's deletion is the world's.
        let modes = self.freezes;
        if modes {
            talk.world.conversation_state_mut().ending = true;
        }
        run_action(
            talk.world,
            talk.scripts,
            self.owner,
            &self.file.end,
            self.kind == Kind::Bark,
        );
        self.let_go(talk);
        if std::mem::take(&mut self.begun) {
            abort_conversation(talk.world, talk.scripts);
        }
        if modes {
            talk.world.conversation_state_mut().ending = false;
        }
    }

    /// The participants given back as the conversation goes, with no end action (`~Conversation`'s release, 0x007F0F94
    /// to 0x007F109E): every bound one released (`ReleaseAllParticipants(0)` 0x007F0870), every listed creature's
    /// look-at put back, and none frozen by it any more.
    pub(in crate::conversation) fn let_go(&mut self, talk: &mut Talk<'_>) {
        let released = self.participants.release_all(false);
        release_effects(talk.world, talk.scripts, &released);
        let listed = self.participants.ids();
        conversation_end_look_ats(talk.world, &listed);
        if std::mem::take(&mut self.freezes) {
            erase(talk.world, &listed);
        }
    }
}

/// What of `GameModeDialog::AbortConversation` (0x0068F470) the world holds, acting on whatever the dialogue mode
/// holds now, not on the conversation being deleted: the mode's owner (+0x170, read at 0x0068F4C9), found as a
/// creature (`GetCreatureById` 0x005D58C0), has its effects resumed inside the call (`CCObject::ResumeEffects`, CALL at
/// 0x0068F4E1), with the install's tables ([`Scripts::with_game`]); the owner reset (`ResetConversationState`
/// 0x0068F420, CALL at 0x0068F5EF); the mode marked finished (`MarkFinished` 0x0068D810, CALL at 0x0068F616,
/// [`World::mark_dialogue_finished`]).
///
/// The cut player's teardown and the telemetry are the host's. The rest of the reset is the line on screen, the
/// dialogue mode's [`crate::conversation::dialogue_mode::Screen`], which a bark's delete does not reach: the mode
/// finished is left at the controller's next update, before its own update runs again, and its leave deletes the
/// conversation it still holds ([`crate::conversation::dialogue_mode::DialogueMode::leave`]); a line the aborted
/// dialogue goes on to show in the same call (the abort made by its own line's clear of its speaker's barks) is shown
/// over the reset in the exe too.
pub fn abort_conversation(world: &mut World, scripts: &mut dyn Scripts) {
    let owner = world.mode_states_mut().dialog.owner.take();
    if let Some(owner) = owner.filter(|&o| is_creature(world, o)) {
        scripts.with_game(world, &mut |game| {
            crate::game::effects::suspend::resume_effects(game, owner);
        });
    }
    world.mark_dialogue_finished();
}

/// The look-ats `~Conversation` (0x007F0F50) puts back for its participants, after `ReleaseAllParticipants(0)` and
/// before `LeaveDialogueMode(0)`: its loop over the whole list (0x007F1000 to 0x007F109E), in list order, for each id
/// that is a creature: the eye offset cleared and no longer kept (0x007F1071, 0x007F1083), the conversation look-at
/// target (slot 1) cleared (`SetLookAtTarget(-1, 1)` 0x0069EAA0) and the look-at resumed (`ResumeLookAt` 0x006A0040):
/// calls on the creature's record of its look-at ([`World::look_at`]).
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

/// The speaker's name strref the journal records (`GameModeDialog::ShowLine` 0x0068E250: the object's name's strref,
/// the template's LocName as `ReadFields` 0x0069AAD0 reads it, which `SetLocName` replaces), 0xFFFFFFFF where it has
/// none.
pub fn speaker_name_strref(world: &World, speaker: u32) -> u32 {
    world
        .get(speaker)
        .and_then(|o| o.name.strref.as_ref())
        .map_or(u32::MAX, |&s| s as u32)
}
