//! `GameModeDialog::IsParticipant` and `CClientExoApp::IsObjectInDialogOrCutscene`.

use crate::gui::GameMode;
use crate::world::World;
use crate::world::state::object_table::ObjectId;
use bevy_ecs::entity::Entity;
use bevy_ecs::query::With;

/// An object whose update the engine skips while a conversation plays: its owner and the player's character, or a
/// staged cutscene's actors (`CCCreature::Update` returns at once for them in GM_DIALOG, 0x006BE500, lib-agent-2's
/// reading): no commands, no effect ageing, no regeneration. A marker on the object's entity, put as a conversation
/// lists the object and taken as it lets it go ([`crate::conversation::participants`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Frozen;

/// An object the cutscene player running has bound (`CutscenePlayer::IsObjectBound` 0x007D05B0): in dialogue mode the
/// dialogue's own player's while no conversation is open (`GameModeDialog` +0x208, asked at 0x0068CC56; none while one
/// is, whose participant list, [`Frozen`], answers alone), in a cutscene the cutscene's (`GameModeCutscene::HasActor`).
/// A marker on the object's entity, which the host sets ([`World::set_scene_bound`]); read through
/// [`World::is_participant`] and [`World::object_in_dialog_or_cutscene`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct SceneBound;

impl World {
    /// Whether the creature is frozen by a conversation ([`Frozen`]): `CCCreature::Update` returns at its head for it
    /// (`GameModeDialog::IsParticipant`, 0x006BE500-0x006BE51C), before its `ObjectTimer` is read, so its clocks stand
    /// until the first update after, which is given all the time since. The one question every timer gate asks.
    pub fn is_frozen(&self, id: u32) -> bool {
        self.part::<Frozen>(id).is_some()
    }

    /// The object of id `id` frozen ([`Frozen`]): true where it was not before; false for one frozen already and for an
    /// id naming no object.
    pub fn insert_frozen(&mut self, id: u32) -> bool {
        !self.is_frozen(id) && self.insert_part(id, Frozen).is_some()
    }

    /// The object of id `id` no longer frozen: true where it was.
    pub fn remove_frozen(&mut self, id: u32) -> bool {
        let removed = self.remove_part::<Frozen>(id).is_some();
        if removed {
            // Improvement over the exe (0x006AE100, 0x007E5950): deliver any AOE ENTERs
            // withheld while this participant was bound in dialogue.
            crate::game::combat::aoe::resume_enters(self, id);
        }
        removed
    }

    /// Every frozen object, in ascending id order.
    pub fn frozen_ids(&self) -> Vec<u32> {
        self.ids_holding::<Frozen>()
    }

    /// No object frozen any more.
    #[cfg(test)]
    pub(crate) fn clear_frozen(&mut self) {
        self.remove_from_all::<Frozen>();
    }

    /// Whether the cutscene player running has the object of id `id` bound ([`SceneBound`]).
    pub fn is_scene_bound(&self, id: u32) -> bool {
        self.part::<SceneBound>(id).is_some()
    }

    /// The object of id `id` bound by the cutscene player running ([`SceneBound`]); nothing for an id naming no object.
    pub fn insert_scene_bound(&mut self, id: u32) {
        if !self.is_scene_bound(id) {
            self.insert_part(id, SceneBound);
        }
    }

    /// The objects the cutscene player running has bound, `bound` and no other ([`SceneBound`]): the host's, each
    /// frame.
    pub fn set_scene_bound(&mut self, bound: &[u32]) {
        let ecs = self.ecs();
        let held: Vec<(Entity, u32)> = match ecs.try_query_filtered::<(Entity, &ObjectId), With<SceneBound>>() {
            Some(mut query) => query.iter(ecs).map(|(entity, id)| (entity, id.0)).collect(),
            None => Vec::new(),
        };
        for (entity, id) in held {
            if !bound.contains(&id) {
                self.ecs_mut().entity_mut(entity).remove::<SceneBound>();
                // Improvement over the exe (0x006AE100, 0x007E5950): deliver any AOE ENTERs
                // withheld while this participant was bound in dialogue.
                crate::game::combat::aoe::resume_enters(self, id);
            }
        }
        for &id in bound {
            self.insert_scene_bound(id);
        }
    }

    /// `CClientExoApp::IsObjectInDialogOrCutscene` (0x005D5600), which the band pass and `SetVisible` ask before they
    /// show or hide an object: in dialogue mode `GameModeDialog::IsParticipant` (0x0068CC30, [`Self::is_participant`]),
    /// in a cutscene `GameModeCutscene::HasActor` (`CutscenePlayer::IsObjectBound`, the objects [`SceneBound`]), in any
    /// other mode false.
    pub fn object_in_dialog_or_cutscene(&self, o: u32) -> bool {
        match self.game_mode_controller().mode() {
            GameMode::Dialog => self.is_participant(o),
            GameMode::Cutscene => self.is_scene_bound(o),
            _ => false,
        }
    }

    /// `GameModeDialog::IsParticipant` (0x0068CC30), which its callers ask only in dialogue mode: false while the mode
    /// is being left (its +0x308, `dialog_leaving`, 0x0068CC32). Otherwise, while a conversation is open (+0x1C8), the
    /// conversation's answer (`Conversation::HasParticipant` 0x007F0930): false while it is being deleted (+0x94,
    /// `conversation_ending`), else whether its participant list holds the object, bound or not ([`Frozen`], the list's
    /// own: [`crate::conversation::participants`]). With none open, whether the dialogue's own cutscene player (+0x208)
    /// has the object bound (`CutscenePlayer::IsObjectBound` 0x007D05B0, at 0x0068CC56: [`SceneBound`], which the host
    /// keeps on none while a conversation is open). The list is empty with no conversation, so of the two sets only the
    /// one the exe asks holds anything, and the answer is their union. `CCCreature::Update`'s ask (0x006BE500) in the
    /// pass is [`World::is_frozen`], the list without the two flags: the pass updates no creature inside the leave or
    /// the deletion, both made within one switch. The update a release calls there itself (`SendAmbientContinue`
    /// 0x007F26F0 at 0x007F27B3) asks this, flags included
    /// ([`crate::frame::update_out_of_turn`]).
    pub fn is_participant(&self, o: u32) -> bool {
        !self.mode_states().dialog.leaving
            && !self.conversation_state().ending
            && (self.is_frozen(o) || self.is_scene_bound(o))
    }
}
