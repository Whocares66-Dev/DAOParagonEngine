//! `GameModeDialog::IsParticipant` and `CClientExoApp::IsObjectInDialogOrCutscene`.

use crate::gui::GameMode;
use crate::world::World;

impl crate::world::WorldState {
    /// Whether the creature is frozen by a conversation: `CCCreature::Update` returns at its head for it
    /// (`GameModeDialog::IsParticipant`, 0x006BE500-0x006BE51C), before its `ObjectTimer` is read, so its clocks stand
    /// until the first update after, which is given all the time since. The one question every timer gate asks.
    pub fn is_frozen(&self, id: u32) -> bool {
        self.frozen.contains(&id)
    }
}

impl World {
    /// `CClientExoApp::IsObjectInDialogOrCutscene` (0x005D5600), which the band pass and `SetVisible` ask before they show or
    /// hide an object: in dialogue mode `GameModeDialog::IsParticipant` (0x0068CC30, [`Self::is_participant`]), in a cutscene
    /// `GameModeCutscene::HasActor` (`CutscenePlayer::IsObjectBound`, the objects in `scene_bound`), in any other mode false.
    pub fn object_in_dialog_or_cutscene(&self, o: u32) -> bool {
        match self.game_mode_controller.mode() {
            GameMode::Dialog => self.is_participant(o),
            GameMode::Cutscene => self.scene_bound.contains(&o),
            _ => false,
        }
    }

    /// `GameModeDialog::IsParticipant` (0x0068CC30), which its callers ask only in dialogue mode: false while the mode is being
    /// left (its +0x308, `dialog_leaving`, 0x0068CC32). Otherwise, while a conversation is open (+0x1C8), the conversation's
    /// answer (`Conversation::HasParticipant` 0x007F0930): false while it is being deleted (+0x94, `conversation_ending`), else
    /// whether its participant list holds the object, bound or not (`frozen`, the list's own: [`crate::conversation::participants`]).
    /// With none open, whether the dialogue's own cutscene player (+0x208) has the object bound (`CutscenePlayer::IsObjectBound`
    /// 0x007D05B0, at 0x0068CC56: `scene_bound`, which the host keeps empty while a conversation is open). The list is empty
    /// with no conversation, so of the two sets only the one the exe asks holds anything, and the answer is their union.
    /// `CCCreature::Update`'s ask (0x006BE500) in the pass is
    /// [`WorldState::is_frozen`](crate::world::WorldState::is_frozen), the list without the two flags: the pass updates no
    /// creature inside the leave or the deletion, both made within one switch. The update a release calls there
    /// itself (`SendAmbientContinue` 0x007F26F0 at 0x007F27B3) asks this, flags included
    /// ([`crate::world_update::update_out_of_turn`](crate::frame::update_out_of_turn)).
    pub fn is_participant(&self, o: u32) -> bool {
        !self.modes.dialog.leaving
            && !self.conversation_ending
            && (self.frozen.contains(&o) || self.scene_bound.contains(&o))
    }
}
