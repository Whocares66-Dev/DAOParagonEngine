//! `GameModeDialog::IsParticipant` and `CClientExoApp::IsObjectInDialogOrCutscene`.

use crate::gui::GameMode;
use crate::world::World;

impl World {
    /// Whether the creature is frozen by a conversation: `CCCreature::Update` returns at its head for it
    /// (`GameModeDialog::IsParticipant`, 0x006BE500-0x006BE51C), before its `ObjectTimer` is read, so its clocks stand
    /// until the first update after, which is given all the time since. The one question every timer gate asks.
    pub fn is_frozen(&self, id: u32) -> bool {
        self.frozen.contains(&id)
    }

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
    /// `CCCreature::Update`'s ask (0x006BE500) in the pass is [`Self::is_frozen`], the list without the two flags: the pass
    /// updates no creature inside the leave or the deletion, both made within one switch. The update a release calls there
    /// itself (`SendAmbientContinue` 0x007F26F0 at 0x007F27B3) asks this, flags included
    /// ([`crate::world_update::update_out_of_turn`]).
    pub fn is_participant(&self, o: u32) -> bool {
        !self.modes.dialog.leaving
            && !self.conversation_ending
            && (self.frozen.contains(&o) || self.scene_bound.contains(&o))
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// `GameModeDialog::IsParticipant` (0x0068CC30) with a conversation open: `Conversation::HasParticipant` (0x007F0930), a
    /// creature on its participant list named, one not on it not.
    #[test]
    fn is_participant_0x0068cc30_names_the_conversations_participants() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.frozen.insert(a);
        assert!(w.is_participant(a));
        assert!(!w.is_participant(b));
        assert!(w.object_in_dialog_or_cutscene(a));
    }

    /// `HasParticipant` (0x007F0930) answers false while the conversation is being deleted (+0x94): a listed creature is not
    /// named then.
    #[test]
    fn is_participant_0x0068cc30_names_none_while_the_conversation_is_deleted() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.frozen.insert(a);
        w.conversation_ending = true;
        assert!(!w.is_participant(a));
        w.conversation_ending = false;
        assert!(w.is_participant(a));
    }

    /// 0x0068CC32: the mode's +0x308, set over all of `Leave` (0x006910D0, 0x006910FE to 0x006913BA): nothing is named while
    /// the dialogue mode is being left, and the answer is back once it is.
    #[test]
    fn is_participant_0x0068cc30_names_none_while_the_mode_is_left() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.frozen.insert(a);
        w.scene_bound.insert(a);
        assert!(w.is_participant(a));
        let mut during = None;
        w.leave_dialogue_with(|w| during = Some((w.is_participant(a), w.object_in_dialog_or_cutscene(a))));
        assert_eq!(during, Some((false, false)));
        assert!(w.is_participant(a));
    }

    /// 0x0068CC4A..0x0068CC56: with no conversation open, an object the dialogue's cutscene player has bound is named
    /// (`CutscenePlayer::IsObjectBound` 0x007D05B0), one it has not is not.
    #[test]
    fn is_participant_0x0068cc30_names_the_dialogues_cut_actors_with_no_conversation() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.scene_bound.insert(a);
        assert!(w.is_participant(a));
        assert!(!w.is_participant(b));
        assert!(w.object_in_dialog_or_cutscene(a));
    }

    /// `GameModeCutscene::HasActor` (0x00691EE0) asks the cutscene's player (`CutscenePlayer::IsObjectBound` 0x007D05B0):
    /// in a cutscene an object it has bound is in it, one it has not is not, and with nothing bound none is.
    #[test]
    fn object_in_dialog_or_cutscene_0x007d05b0_names_the_cutscenes_bound_objects() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert!(!w.object_in_dialog_or_cutscene(a));
        w.scene_bound.insert(a);
        assert!(w.object_in_dialog_or_cutscene(a));
        assert!(!w.object_in_dialog_or_cutscene(b));
    }

    /// `IsObjectInDialogOrCutscene` (0x005D5600) in dialogue mode (mode 4, 0x005D561D) is `GameModeDialog::IsParticipant`'s
    /// answer (tail jump at 0x005D5629): a participant is named, another object not, and nothing while the conversation is
    /// being deleted, as `IsParticipant` (0x0068CC30) answers.
    #[test]
    fn object_in_dialog_or_cutscene_0x005d5600_in_dialogue_is_is_participant() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.frozen.insert(a);
        assert!(w.object_in_dialog_or_cutscene(a));
        assert!(!w.object_in_dialog_or_cutscene(b));
        w.conversation_ending = true;
        assert_eq!(w.object_in_dialog_or_cutscene(a), w.is_participant(a));
        assert!(!w.object_in_dialog_or_cutscene(a));
    }

    /// `IsObjectInDialogOrCutscene` (0x005D5600) in cutscene mode (mode 5, 0x005D561F) asks only the cutscene's bound
    /// objects (`HasActor`, tail jump at 0x005D5624): a dialogue participant list's object that is not bound is not named.
    #[test]
    fn object_in_dialog_or_cutscene_0x005d5600_in_a_cutscene_asks_only_the_bound_objects() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.game_mode_controller.set_mode_for_test(GameMode::Cutscene);
        w.frozen.insert(a);
        w.scene_bound.insert(b);
        assert!(!w.object_in_dialog_or_cutscene(a));
        assert!(w.object_in_dialog_or_cutscene(b));
    }

    /// `IsObjectInDialogOrCutscene` (0x005D5600) in any mode but dialogue and cutscene answers false (`JNZ` at 0x005D5622 to
    /// `XOR AL,AL`), even for an object on a participant list or bound to a cutscene player.
    #[test]
    fn object_in_dialog_or_cutscene_0x005d5600_is_false_in_any_other_mode() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.frozen.insert(a);
        w.scene_bound.insert(a);
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
        ] {
            w.game_mode_controller.set_mode_for_test(mode);
            assert!(!w.object_in_dialog_or_cutscene(a), "{mode:?}");
        }
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        assert!(w.object_in_dialog_or_cutscene(a));
    }

    /// 0x0068CC45: with a conversation open the answer is its list's alone (`HasParticipant` 0x007F0930 over
    /// `FindParticipant` 0x007EF400), so a participant is named from its `AddParticipant` (0x007F19E0) and no longer once its
    /// record is erased (`RemoveMarked` 0x007F12E0), in the same frame.
    #[test]
    fn is_participant_0x0068cc30_follows_the_list_as_a_record_is_erased() {
        use crate::conversation::participants::{Participants, admit, erase};
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Dialog, true);
        let mut list = Participants::default();
        admit(&mut w, &mut list, a);
        admit(&mut w, &mut list, b);
        assert!(w.is_participant(a) && w.is_participant(b));
        erase(&mut w, &[a]);
        assert!(!w.is_participant(a) && !w.object_in_dialog_or_cutscene(a));
        assert!(w.is_participant(b));
    }

    /// `HasParticipant` (0x007F0930) asks `FindParticipant` (0x007EF400) alone, never the record's bound or marked state: a
    /// participant is named once bound, and still once released (`ReleaseParticipant` 0x007F0790 leaves it listed, unbound
    /// and marked), until its record is erased.
    #[test]
    fn has_participant_0x007f0930_names_a_listed_record_bound_or_released() {
        use crate::conversation::participants::{Participants, admit, erase, let_go};
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.switch_mode_at_once(GameMode::Dialog, true);
        let mut list = Participants::default();
        admit(&mut w, &mut list, a);
        assert!(w.is_participant(a));
        assert!(list.bind_participant(a));
        assert!(w.is_participant(a));
        let released = list.release(a).expect("a bound record is released");
        let_go(&mut w, &released);
        assert_eq!(list.ids(), [a]);
        assert!(w.is_participant(a));
        let (_, erased) = list.remove_marked();
        erase(&mut w, &erased);
        assert!(!w.is_participant(a));
    }
}
