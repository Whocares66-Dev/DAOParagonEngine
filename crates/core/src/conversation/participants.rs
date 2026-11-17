//! A conversation's participants: the creatures its line cuts have bound (`Conversation` +0x70, 0x14-byte records, DAOLib
//! dev/CUTSCENES.md and dev/PLOTS.md; the layout of `Conversation::Participant` is LY06's).
//!
//! The engine keeps one list, and the cut and the dialogue mode only ask it:
//!
//! - `AddParticipant` (0x007F19E0) clears the mark of a record that exists, else appends one (unbound, unmarked).
//! - `BindParticipant` (0x007F1E90), from `CutscenePlayer::BindObject` (0x007CF390) when the player has a conversation:
//!   adds, and on the first bind only (the record not bound) does the binding (`BindLookAt` 0x007F2460: the module told
//!   event 86, the creature stopped, its commands cleared); the record is then bound and unmarked. A creature already bound
//!   is not bound again: consecutive line cuts with the same actor do not stop it twice.
//! - `MarkParticipantForRemoval` (0x007F0770), from `CutscenePlayer::UnbindObject` (0x007CF3D0), as a line cut is torn down:
//!   the mark only, the creature stays bound.
//! - `ReleaseParticipant` (0x007F0790) acts only on a bound record (`ReleaseLookAt` 0x007F2800), and leaves it unbound AND
//!   marked. `ReleaseAllParticipants(onlyMarked)` (0x007F0870) releases each record, or each marked one. `RemoveMarked`
//!   (0x007F12E0) releases the marked, then erases them; `RemoveParticipant` (0x007F1370) releases one, then erases it.
//! - The callers: a line without a cut (`ShowLine` 0x0068E250) removes the marked and releases all; a line's cut with
//!   StageAtCurrentLocation (`MakeLineCutscene` 0x007F0960) releases every one but the line's speaker and the conversation's
//!   player (+0x30); a line's cut, once its actors are bound, removes the marked (`CutscenePlayer::Update` state 1, 0x007E4196):
//!   the previous cut's actors it did not bind again are released and erased; the conversation's end and its ambient switch
//!   release all.
//!
//! The list is also who is frozen (#1): `CCCreature::Update` returns at once in dialogue mode for a creature
//! `GameModeDialog::IsParticipant` (0x0068CC30) names, which is `Conversation::HasParticipant` (0x007F0930): a record in the
//! list, bound or not, marked or not, while the conversation is not being deleted (+0x94). So a creature is frozen from its
//! `AddParticipant` (the owner and the party's leader as the start line plays, `PlayStartLine` 0x007F2370; every line's
//! speaker, `PlayLine` 0x007F1EF0; a no-cut line's speaker and camera partner, `ShowLine` 0x0068E250; a line cut's actors)
//! until its record is erased (`RemoveMarked`, `RemoveParticipant`) or the conversation ends. A release leaves it listed, so
//! frozen. [`admit`] and [`erase`] keep `World::frozen` to the list; nothing else puts a participant in or takes it out.
//!
//! This file is the list and its rules, with no world in it: each call answers the creatures whose binding or release is
//! due, for the caller to do (`bind_effects`, `release_effects`).

use crate::world::World;

#[derive(Clone, Debug, PartialEq)]
struct Participant {
    id: u32,
    bound: bool,
    marked: bool,
    /// The record's +0x10: the ambient pattern its cut actor asks the release to restore (CutsceneActorAmbientAnim, written by
    /// `UpdatePoseTransition` 0x007CE490, see [`Participants::set_ambient`]); -1 from the add, the bind (0x007F1E90) and the
    /// release (0x007F0790 writes -1 after its restore).
    ambient: i32,
    /// The record's +8 and +0xC: the pose its last cut actor had and that actor's loop time (`UpdatePoseTransition` 0x007CE490,
    /// `UpdateFollowerAniHack` 0x007D6140); -1 and 0 from the add, the first bind and the release.
    pose: crate::conversation::cutscene::follower_ani_hack::PoseRecord,
}

#[derive(Default, Debug)]
pub struct Participants(Vec<Participant>);

impl Participants {
    fn find(&mut self, id: u32) -> Option<&mut Participant> {
        self.0.iter_mut().find(|p| p.id == id)
    }

    /// `AddParticipant` (0x007F19E0).
    pub fn add_participant(&mut self, id: u32) {
        match self.find(id) {
            Some(p) => p.marked = false,
            None => self.0.push(Participant {
                id,
                bound: false,
                marked: false,
                ambient: -1,
                pose: crate::conversation::cutscene::follower_ani_hack::PoseRecord::default(),
            }),
        }
    }

    /// `BindParticipant` (0x007F1E90): whether the creature is to be bound now, which is on its first bind only. That bind
    /// starts the record's ambient pattern afresh (+0x10 = -1 at 0x007F1ED3); a record already bound keeps its own.
    pub fn bind_participant(&mut self, id: u32) -> bool {
        self.add_participant(id);
        let Some(p) = self.find(id) else { return false };
        p.marked = false;
        if p.bound {
            return false;
        }
        p.bound = true;
        p.ambient = -1;
        p.pose = crate::conversation::cutscene::follower_ani_hack::PoseRecord::default();
        true
    }

    /// `EC::Cutscene::Actor::UpdatePoseTransition` (0x007CE490, the store at 0x007CE4D6), called once from the end of `Actor::Bind`
    /// (0x007E3CF4) for an actor of a line's cut: the record of its creature takes the actor's CutsceneActorAmbientAnim (+0x4EC)
    /// as its +0x10, -1 included. None for a creature without a record.
    pub fn set_ambient(&mut self, id: u32, ambient: i32) {
        if let Some(p) = self.find(id) {
            p.ambient = ambient;
        }
    }

    /// The pose part of a creature's record (+8, +0xC), for its cut actor's bind (`UpdatePoseTransition` 0x007CE490) and its
    /// loop (`UpdateFollowerAniHack` 0x007D6140 writes +0xC, 0x007D6601); none for a creature without a record
    /// (`FindConversationParticipant` 0x007CD250).
    pub fn pose_record(
        &mut self,
        id: u32,
    ) -> Option<&mut crate::conversation::cutscene::follower_ani_hack::PoseRecord> {
        self.find(id).map(|p| &mut p.pose)
    }

    #[cfg(test)]
    pub fn ambient(&self, id: u32) -> Option<i32> {
        self.0.iter().find(|p| p.id == id).map(|p| p.ambient)
    }

    /// `MarkParticipantForRemoval` (0x007F0770).
    pub fn mark(&mut self, id: u32) {
        if let Some(p) = self.find(id) {
            p.marked = true;
        }
    }

    /// Every creature listed, bound or not (`HasParticipant` 0x007F0930's answer), in list order.
    pub fn ids(&self) -> Vec<u32> {
        self.0.iter().map(|p| p.id).collect()
    }

    /// The creatures bound now, in list order.
    pub fn bound_ids(&self) -> Vec<u32> {
        self.0.iter().filter(|p| p.bound).map(|p| p.id).collect()
    }

    #[cfg(test)]
    pub fn is_bound(&self, id: u32) -> bool {
        self.0.iter().any(|p| p.id == id && p.bound)
    }

    /// `ReleaseParticipant` (0x007F0790): the creature to release, if it was bound. It stays in the list, unbound and marked,
    /// so still frozen.
    pub fn release(&mut self, id: u32) -> Option<Released> {
        let p = self.find(id).filter(|p| p.bound)?;
        let ambient = std::mem::replace(&mut p.ambient, -1);
        p.pose = crate::conversation::cutscene::follower_ani_hack::PoseRecord::default();
        p.bound = false;
        p.marked = true;
        Some(Released {
            id,
            froze: false,
            ambient,
        })
    }

    /// `ReleaseAllParticipants` (0x007F0870), in list order.
    pub fn release_all(&mut self, only_marked: bool) -> Vec<Released> {
        let ids: Vec<u32> = self
            .0
            .iter()
            .filter(|p| !only_marked || p.marked)
            .map(|p| p.id)
            .collect();
        ids.into_iter().filter_map(|id| self.release(id)).collect()
    }

    /// `RemoveMarkedParticipants` (0x007F12E0): the marked released, then erased. Answers the released and the erased.
    pub fn remove_marked(&mut self) -> (Vec<Released>, Vec<u32>) {
        let released = self.release_all(true);
        let erased = self.0.iter().filter(|p| p.marked).map(|p| p.id).collect();
        self.0.retain(|p| !p.marked);
        (released, erased)
    }

    /// `RemoveParticipant` (0x007F1370): one released, then erased. Answers the release, and whether it was listed.
    pub fn remove(&mut self, id: u32) -> (Option<Released>, bool) {
        let released = self.release(id);
        let listed = self.0.iter().any(|p| p.id == id);
        self.0.retain(|p| p.id != id);
        (released, listed)
    }

    /// `MakeLineCutscene`'s release for a StageAtCurrentLocation line (0x007F0960): every participant but the line's speaker
    /// and the conversation's player, each as `ReleaseParticipant`.
    pub fn release_others(&mut self, speaker: u32, player: u32) -> Vec<Released> {
        let ids: Vec<u32> = self
            .0
            .iter()
            .map(|p| p.id)
            .filter(|&id| id != speaker && id != player)
            .collect();
        ids.into_iter().filter_map(|id| self.release(id)).collect()
    }
}

/// A creature let go: whether its release gives its update back (a script's cut's actor, which nothing else holds; a
/// conversation's participant stays frozen while it is listed, so never).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Released {
    pub id: u32,
    pub froze: bool,
    /// The record's +0x10 as the release found it, for the restore before it (0x007F07D3); -1 for none.
    pub ambient: i32,
}

/// `AddParticipant` (0x007F19E0) as the world sees it: listed, so frozen.
pub fn admit(world: &mut crate::world::World, list: &mut Participants, id: u32) {
    list.add_participant(id);
    world.frozen.insert(id);
}

/// Records erased from the list: no longer participants, so no longer frozen.
pub fn erase(world: &mut crate::world::World, erased: &[u32]) {
    for id in erased {
        world.frozen.remove(id);
    }
}

/// `CutscenePlayer::BindObject` (0x007CF390): a cut's object bound through the player's conversation when it has one (+0x23C):
/// `BindParticipant` (0x007F1E90) lists it and, on its first bind only, ends its barks (`Clear(id, 0, 0)` at 0x007F1EBA) and
/// binds it ([`bind_effects`]); without one, `BindLookAt` (0x007F2460, at 0x007CF3B8) binds it every time. Whether the bind
/// froze it.
pub fn bind_object(
    world: &mut World,
    scripts: &mut dyn crate::conversation::Scripts,
    participants: Option<&mut Participants>,
    object: u32,
) -> bool {
    if let Some(list) = participants {
        if !list.bind_participant(object) {
            return false;
        }
        world
            .bark_clears
            .push(crate::conversation::ambient::BarkClear::of(object, false));
    }
    bind_effects(world, scripts, object)
}

/// What binding an object does to the world (`Conversation::BindLookAt` 0x007F2460, as far as the world holds it): the object
/// made active (its class's `SetActive(1)`, slot 0x140 at 0x007F24B7) and shown (`SetVisible(1)`, slot 0x13C at 0x007F24C5),
/// whatever its class, its model's levels kept (`SaveLodState`); then, for a creature (its creature cast, slot 0x10 at
/// 0x007F24D5, not null), the module told EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86) at once, so its handler runs before the
/// clear (0x007F25A7), its movement controller turned off, and its commands cleared as `ClearAllCommands(1, 0)` clears them
/// (0x007F25F3 `push 0`, 0x007F25F5 `push 1`, 0x007F25F9 `call 0x0073c930`), so a static command (a death's ExecuteEffect)
/// stays; for a placeable (its cast, slot 0x24 at 0x007F24E0, not null) the same clear (0x007F26C2). Held from its own update
/// whatever it is. Whether it was frozen by this, for the release.
///
/// Left:
/// - The activation's snap (`CreatePhysicsController` 0x006B1ED0 in `CCCreature::SetActive`, its `SnapToGround(1)`): this
///   caller holds no tables to ask the host's ground with ([`World::set_active`]'s own note), so a creature the bind makes
///   active stands where it was deactivated; the controller itself is destroyed again at 0x007F25EE.
/// - The creature's `AnimBase::StopAll` (0x00A5C900: the holder's slot 0x60, `GetAnimation`, at 0x007F2607, its slot 0x68
///   at 0x007F2614) and the placeable's model's `RemoveAllAnimationTrees` (0x0054D4A0: `GetModelObject` at 0x007F26A5,
///   its slot 0x4C `AsAnimatable` at 0x007F26B1, that one's slot 0x60 at 0x007F26BA) act on the animation player, which
///   the app holds: the cut stops every clip of an actor's player and empties its clip set as it prepares it
///   (cutscene.rs, `ClipSet::cleared`). `StopAll` also makes the next animation 1 (+0x140 at 0x00A5C94A), which
///   `ClipSet::cleared` keeps as it was: `AnimBase::StopAll` is not ported.
/// - `HardStop`, the look-at's reset, `StopAllSounds`, the equip events 5 and 6, `SetCombatTrees(0)` and the appearance's
///   snapshot act on what the app holds too (performer.rs `bound_to_cut`, lookat.rs, the cut's weapons).
pub fn bind_effects(world: &mut World, scripts: &mut dyn crate::conversation::Scripts, object: u32) -> bool {
    // The class's `SetActive(1)` (slot 0x140, `CALL EDX` at 0x007F24B7: `CCCreature::SetActive` 0x006B5D90, `CCPlaceable::SetActive`
    // 0x0074F200 over `CCObject::SetActive` 0x00698CD0), then `SetVisible(1)` (slot 0x13C, `CALL EDX` at 0x007F24C5) whatever the
    // activation did with the scene: the bound object is drawn at once. No frame's step is given (as `party::active_changed`).
    world.set_active(object, true);
    crate::world::objects::scene::set_visible(world, object, true, 0.0, 0.0);
    // `CCObject::SaveLodState` (CALL 0x006952A0 at 0x007F24C9), before the module is told.
    let model_level = world.get_model_lod_level(object);
    if let Some(o) = world.get_mut(object) {
        o.save_lod_state(model_level);
    }
    let kind = world.get(object).map(|o| o.kind);
    if kind == Some(crate::world::state::object::ObjectType::Creature) {
        enters_dialogue(world, scripts, object);
        // A creature's movement controller is turned off after the event (`MOV byte ptr [ESI+0xAA5], 0` at 0x007F25BD), so its
        // `IsMoving` (0x00A630E0) answers false until the release.
        world.movement_off.insert(object);
    }
    // The creature's clear (CALL 0x0073C930 at 0x007F25F9), or the placeable's (at 0x007F26C2); an object of neither class has
    // none.
    if matches!(
        kind,
        Some(crate::world::state::object::ObjectType::Creature | crate::world::state::object::ObjectType::Placeable)
    ) {
        world.clear_all_commands_hard(object);
    }
    world.frozen.insert(object)
}

/// EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86) for a creature, told to the module from the creature and delivered at once
/// (`AIMaster::DeliverNow(creature, module, 10, event)`, the module's handler run inside the call): at a cut's bind of it
/// (`BindLookAt` 0x007F2460 at 0x007F25A7), and once for a line with no cut whose speaker is a creature (`ShowLine` 0x0068E250;
/// `crate::game_modes::staging::sends_enters_dialogue`).
pub fn enters_dialogue(world: &mut crate::world::World, scripts: &mut dyn crate::conversation::Scripts, object: u32) {
    let module = world.module();
    let mut e = crate::scripting::events::EventData::new(crate::game_modes::staging::EVENT_CREATURE_ENTERS_DIALOGUE);
    e.target = module;
    e.creator = object;
    e.objects = vec![object];
    scripts.deliver_now(world, module, e);
}

/// What releasing a creature does, inside the call that lets it go (`ReleaseParticipant` 0x007F0790 calls
/// `ReleaseLookAtByObjectId` 0x007F2D50 at 0x007F0839, which jumps to `ReleaseLookAt` 0x007F2800 at 0x007F2D75): its own update
/// back where the bind took it, its looks built again from what it has equipped (RebuildAppearanceFromEquipment, at
/// 0x007F2881: the cut's worn-set dropped), and the rest of the release, core's `release_look_at` through `scripts` (the
/// placement, AMBIENT_CONTINUE or the pause, CREATURE_SPAWN_DEAD, the effect's animation replayed). Answers each release's
/// result; what it plays is in `World::release_shown`, which cutscene.rs `settle` plays.
pub fn release_effects(
    world: &mut crate::world::World,
    scripts: &mut dyn crate::conversation::Scripts,
    released: &[Released],
) -> Vec<(u32, crate::conversation::scene_objects::ReleaseShown)> {
    let mut shown = Vec::new();
    for r in released {
        // ReleaseParticipant (0x007F0790): the ambient restore first (0x007F07D3..0x007F0833), then ReleaseLookAtByObjectId.
        crate::conversation::scene_objects::restore_ambient(world, r.id, r.ambient);
        let_go(world, r);
        if let Some(s) = scripts.release_look_at(world, r.id) {
            shown.push((r.id, s));
        }
    }
    shown
}

/// [`release_effects`] without its ReleaseLookAt: a script cut's release runs core's `release_look_at` itself, in its own
/// order (cutscene.rs `finish`: before the end script).
pub fn let_go(world: &mut crate::world::World, r: &Released) {
    if r.froze {
        world.frozen.remove(&r.id);
    }
    if let Some(o) = world.get_mut(r.id) {
        o.state.remove(crate::animation::character::CUT_WORN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// BindLookAt (0x007F2460) clears with ClearAllCommands(1, 0) (0x007F25F9): the creature's static command under way (a
    /// death) and its queued static ones stay, the rest go.
    #[test]
    fn a_bind_keeps_static_commands() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let command = |is_static| crate::game::commands::CommandData {
            is_static,
            ..Default::default()
        };
        if let Some(o) = world.get_mut(c) {
            o.current = Some(command(true));
            o.commands.extend([command(false), command(true)]);
        }
        bind_effects(&mut world, &mut Bare, c);
        let o = world.get(c).unwrap();
        assert!(
            o.current.as_ref().is_some_and(|c| c.is_static),
            "the static command under way stays"
        );
        assert!(
            o.commands.len() == 1 && o.commands[0].is_static,
            "only the static queued one stays"
        );
    }

    /// BindLookAt (0x007F2460) calls SaveLodState (0x006952A0 at 0x007F24C9) on the object it binds: the level its model is
    /// drawn at in the world is the one kept (+0x428, from GetModelLodLevel 0x00695DE0), and a creature with no model keeps -1.
    #[test]
    fn a_bind_saves_the_model_level_the_world_draws() {
        let mut world = crate::world::World::default();
        let drawn = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let bare = world.add(
            crate::world::state::object::ObjectType::Creature,
            "d",
            "d",
            0,
            Vec3::ZERO,
        );
        world.model_levels.insert(drawn, 2);
        bind_effects(&mut world, &mut Bare, drawn);
        bind_effects(&mut world, &mut Bare, bare);
        assert_eq!(world.get(drawn).unwrap().saved_model_level, 2);
        assert_eq!(
            world.get(bare).unwrap().saved_model_level,
            crate::rendering::model_lod_level::NO_MODEL_LEVEL
        );
    }

    /// `BindLookAt` turns a creature's movement controller off (`MOV byte ptr [ESI+0xAA5], 0` at 0x007F25BD), so its `IsMoving`
    /// (0x00A630E0) answers false, and `ReleaseLookAt` turns it on again (0x007F2A9D); the byte is the creature's, so a
    /// placeable bound has none.
    #[test]
    fn a_bind_turns_the_movement_controller_off_until_the_release() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let chest = world.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            0,
            Vec3::ZERO,
        );
        assert!(world.movement_enabled(c));
        let mut list = Participants::default();
        assert!(list.bind_participant(c));
        bind_effects(&mut world, &mut Bare, c);
        bind_effects(&mut world, &mut Bare, chest);
        assert!(!world.movement_enabled(c));
        assert!(world.movement_enabled(chest));
        let mut walker = crate::ai::movement::movement_controller::MovementController::<()>::default();
        walker.set_state(crate::ai::movement::Motion::Moving);
        assert!(!walker.is_moving(world.movement_enabled(c), true));
        release_effects(&mut world, &mut Bare, &list.release_all(false));
        assert!(world.movement_enabled(c));
        assert!(walker.is_moving(world.movement_enabled(c), true));
    }

    /// `BindLookAt` (0x007F2460) makes the object active through its class's `SetActive(1)` (slot 0x140, CALL at 0x007F24B7):
    /// an inactive creature bound is active after the bind.
    #[test]
    fn bind_look_at_0x007f2460_makes_the_object_active() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        world.get_mut(c).unwrap().active = false;
        bind_effects(&mut world, &mut Bare, c);
        assert!(world.get(c).unwrap().active);
    }

    /// `BindLookAt` (0x007F2460) shows the object (`SetVisible(1)`, slot 0x13C at 0x007F24C5) after `SetActive(1)`, which
    /// leaves a scene-controlled creature to the band pass in explore: the bound creature's visible byte is set and its model
    /// is in the scene's list at once.
    #[test]
    fn bind_look_at_0x007f2460_shows_what_set_active_leaves_to_the_band_pass() {
        let inactive = || {
            let mut world = crate::world::World::default();
            world
                .game_mode_controller
                .set_mode_for_test(crate::gui::GameMode::Cutscene);
            let c = world.add(
                crate::world::state::object::ObjectType::Creature,
                "c",
                "c",
                0,
                Vec3::ZERO,
            );
            // Deactivated outside the fading modes: hidden at once and out of the scene's list.
            world.set_active(c, false);
            assert!(!world.get(c).unwrap().scene.listed(), "fixture: out of the scene");
            world
                .game_mode_controller
                .set_mode_for_test(crate::gui::GameMode::Explore);
            (world, c)
        };
        // What `SetActive(1)` alone does here: the band pass asked, nothing shown.
        let (mut alone, c) = inactive();
        alone.set_active(c, true);
        assert!(
            !alone.get(c).unwrap().scene.shown(),
            "fixture: SetActive alone shows nothing"
        );
        let (mut world, c) = inactive();
        bind_effects(&mut world, &mut Bare, c);
        let scene = &world.get(c).unwrap().scene;
        assert!(scene.shown());
        assert!(scene.listed());
    }

    /// A placeable bound is shown too: `SetActive` and `SetVisible` are called on the object whatever its class
    /// (0x007F24B7, 0x007F24C5, before the creature cast at 0x007F24D5).
    #[test]
    fn bind_look_at_0x007f2460_shows_a_placeable_too() {
        let mut world = crate::world::World::default();
        world
            .game_mode_controller
            .set_mode_for_test(crate::gui::GameMode::Cutscene);
        let chest = world.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            0,
            Vec3::ZERO,
        );
        world.set_active(chest, false);
        assert!(!world.get(chest).unwrap().scene.shown(), "fixture: hidden");
        world
            .game_mode_controller
            .set_mode_for_test(crate::gui::GameMode::Explore);
        bind_effects(&mut world, &mut Bare, chest);
        let o = world.get(chest).unwrap();
        assert!(o.active);
        assert!(o.scene.shown());
    }

    /// For a creature, EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86, `MOV dword ptr [EDI+0x20], 0x56` at 0x007F254D) goes to the
    /// module at once (DeliverNow at 0x007F25A7) from the creature, with the creature as object 0 (SetObject(0, ..) at
    /// 0x007F2568), before its commands are cleared (0x007F25F9): the handler sees them still queued.
    #[test]
    fn bind_look_at_0x007f2460_tells_the_module_before_the_clear() {
        let mut world = crate::world::World::default();
        let c = queued_creature(&mut world);
        let mut hears = Hears::default();
        bind_effects(&mut world, &mut hears, c);
        let module = world.module();
        assert_eq!(hears.0.len(), 1);
        let (receiver, event, queued) = &hears.0[0];
        assert_eq!(*receiver, module);
        assert_eq!(event.kind, crate::game_modes::staging::EVENT_CREATURE_ENTERS_DIALOGUE);
        assert_eq!(event.creator, c);
        assert_eq!(event.target, module);
        assert_eq!(event.objects, [c]);
        assert_eq!(*queued, 1, "the commands are cleared after the handler");
        assert!(world.get(c).unwrap().commands.is_empty());
    }

    /// The event and the movement controller's byte are behind the creature cast (slot 0x10, `JZ` at 0x007F24EA): a placeable
    /// bound tells the module nothing and keeps its byte. Its own cast (slot 0x24, not null, `JZ` at 0x007F26A1) has its
    /// commands cleared as `ClearAllCommands(1, 0)` clears them (0x007F26BC `push 0`, 0x007F26BE `push 1`, CALL 0x0073C930 at
    /// 0x007F26C2): the static queued one stays.
    #[test]
    fn bind_look_at_0x007f2460_clears_a_placeables_commands_and_tells_nothing() {
        let mut world = crate::world::World::default();
        let chest = world.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            0,
            Vec3::ZERO,
        );
        let command = |is_static| crate::game::commands::CommandData {
            is_static,
            ..Default::default()
        };
        world
            .get_mut(chest)
            .unwrap()
            .commands
            .extend([command(false), command(true)]);
        let mut hears = Hears::default();
        bind_effects(&mut world, &mut hears, chest);
        assert!(hears.0.is_empty());
        assert!(world.movement_enabled(chest));
        let o = world.get(chest).unwrap();
        assert!(o.commands.len() == 1 && o.commands[0].is_static);
    }

    /// An object that is neither a creature (slot 0x10) nor a placeable (slot 0x24) gets no event and no clear: both casts are
    /// null, so 0x007F24EA and 0x007F26A1 jump past them. It is still made active and shown (0x007F24B7, 0x007F24C5, before
    /// the casts).
    #[test]
    fn bind_look_at_0x007f2460_clears_nothing_of_another_class() {
        let mut world = crate::world::World::default();
        let item = world.add(crate::world::state::object::ObjectType::Item, "i", "i", 0, Vec3::ZERO);
        world.set_active(item, false);
        assert!(!world.get(item).unwrap().scene.shown(), "fixture: hidden");
        world
            .get_mut(item)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData::default());
        let mut hears = Hears::default();
        bind_effects(&mut world, &mut hears, item);
        assert!(hears.0.is_empty());
        let o = world.get(item).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert!(o.active);
        assert!(o.scene.shown());
    }

    /// Through `CutscenePlayer::BindObject` with a conversation, a participant bound again is not bound again
    /// (`BindParticipant` 0x007F1E90 skips `BindLookAt`): one deactivated since stays inactive.
    #[test]
    fn bind_object_with_a_conversation_activates_on_the_first_bind_only() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        world.get_mut(c).unwrap().active = false;
        let mut list = Participants::default();
        assert!(bind_object(&mut world, &mut Bare, Some(&mut list), c));
        assert!(world.get(c).unwrap().active);
        world.set_active(c, false);
        assert!(!bind_object(&mut world, &mut Bare, Some(&mut list), c));
        assert!(!world.get(c).unwrap().active, "not activated again");
    }

    /// Scripts that note each event delivered: the receiver, the event, and how many commands its creator held then.
    #[derive(Default)]
    struct Hears(Vec<(u32, crate::scripting::events::EventData, usize)>);

    impl crate::conversation::Scripts for Hears {
        fn run(&mut self, _: &mut crate::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(None)
        }
        fn plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(
            &mut self,
            _: &mut crate::world::World,
            _: u32,
        ) -> Option<crate::conversation::scene_objects::ReleaseShown> {
            None
        }
        fn deliver_now(
            &mut self,
            world: &mut crate::world::World,
            receiver: u32,
            event: crate::scripting::events::EventData,
        ) {
            let queued = world.get(event.creator).map_or(0, |o| o.commands.len());
            self.0.push((receiver, event, queued));
        }
    }

    /// Scripts with no install: the release made through core's rule alone.
    struct Bare;

    impl crate::conversation::Scripts for Bare {
        fn run(&mut self, _: &mut crate::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(None)
        }
        fn plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(
            &mut self,
            world: &mut crate::world::World,
            creature: u32,
        ) -> Option<crate::conversation::scene_objects::ReleaseShown> {
            crate::scripting::commands::Functions::new(world).release_look_at(creature, None)
        }
        fn deliver_now(
            &mut self,
            world: &mut crate::world::World,
            receiver: u32,
            event: crate::scripting::events::EventData,
        ) {
            crate::scripting::commands::Functions::new(world).run_event_script(receiver, event);
        }
    }

    /// A participant let go is released inside the call (`ReleaseParticipant` 0x007F0790 → `ReleaseLookAtByObjectId`
    /// 0x007F2D50 → `ReleaseLookAt` 0x007F2800): as `release_effects` returns, an ambient creature's AMBIENT_CONTINUE (the
    /// ENABLED bit, `test al, 1` at 0x007F298A) is already queued and its clip handed over, in the same frame the conversation
    /// lets it go; its worn-set is dropped and no spawn-dead read is left for later.
    #[test]
    fn a_released_participant_is_released_in_the_same_call() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let o = world.get_mut(c).unwrap();
        o.state.insert(crate::animation::character::CUT_WORN, 1);
        o.locals.ints.insert("AMBIENT_SYSTEM_STATE".into(), 1);
        let mut list = Participants::default();
        assert!(list.bind_participant(c));
        let shown = release_effects(&mut world, &mut Bare, &list.release_all(false));
        assert_eq!(shown.len(), 1);
        assert!(!shown[0].1.pause, "handed to its ambient behaviour");
        assert!(
            world
                .take_raised_now()
                .iter()
                .any(|(_, e)| e.kind == crate::conversation::scene_objects::AMBIENT_CONTINUE),
            "AMBIENT_CONTINUE is delivered inside the release"
        );
        assert_eq!(world.release_shown.len(), 1);
        assert!(world.spawn_dead_pending.is_empty());
        assert!(
            !world
                .get(c)
                .unwrap()
                .state
                .contains_key(crate::animation::character::CUT_WORN)
        );
    }

    /// RebuildAppearanceFromEquipment (0x006C1BF0, from ReleaseLookAt at 0x007F2881) does nothing for a creature whose bind
    /// saved no appearance (+0x7B8 null, 0x006C1C31): a creature never bound keeps its state as it is.
    #[test]
    fn a_release_of_a_creature_with_no_saved_look_changes_nothing() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let before = world.get(c).unwrap().state.clone();
        let_go(
            &mut world,
            &Released {
                id: c,
                froze: false,
                ambient: -1,
            },
        );
        assert_eq!(world.get(c).unwrap().state, before);
    }

    /// RebuildAppearanceFromEquipment (0x006C1BF0) clears every slot (ClearSlots 0x00748240) and fills each from an equipped
    /// item (SetSlotFromItem 0x00748DA0): what the cut took off (its worn-set) no longer applies once released, whatever
    /// slots the cut kept.
    #[test]
    fn a_release_wears_every_equipped_item_again() {
        use crate::animation::character::{CUT_WORN, cut_keeps};
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let helmet = world.add(crate::world::state::object::ObjectType::Item, "h", "h", 0, Vec3::ZERO);
        let o = world.get_mut(c).unwrap();
        o.equipped.insert(5, helmet);
        // A cut that keeps everything but the head.
        o.state.insert(CUT_WORN, 0x37);
        assert!(!cut_keeps(0x37, 5));
        let_go(
            &mut world,
            &Released {
                id: c,
                froze: false,
                ambient: -1,
            },
        );
        let o = world.get(c).unwrap();
        assert!(!o.state.contains_key(CUT_WORN), "no cut's worn-set filters the slots");
        assert_eq!(o.equipped.get(&5), Some(&helmet), "the helmet is worn again");
    }

    /// RebuildAppearanceFromEquipment (0x006C1BF0) fills a slot only from an item of no weapon set or of the active one
    /// (0x006C1CE8..0x006C1CF1, against ForScript_GetActiveWeaponSet at 0x006C1C85): the other set's weapon is not what the
    /// released creature holds, and stays in its set.
    #[test]
    fn a_release_wears_the_active_weapon_set_alone() {
        use crate::animation::character::CUT_WORN;
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let sword = world.add(crate::world::state::object::ObjectType::Item, "s", "s", 0, Vec3::ZERO);
        let bow = world.add(crate::world::state::object::ObjectType::Item, "b", "b", 0, Vec3::ZERO);
        let o = world.get_mut(c).unwrap();
        o.equipped.insert(0, sword);
        o.weapon_sets.insert((1, 0), bow);
        // A cut that takes the main hand's weapon off.
        o.state.insert(CUT_WORN, 0xFE);
        let_go(
            &mut world,
            &Released {
                id: c,
                froze: false,
                ambient: -1,
            },
        );
        let o = world.get(c).unwrap();
        assert_eq!(
            o.equipped.values().copied().collect::<Vec<_>>(),
            [sword],
            "the active set's weapon alone"
        );
        assert_eq!(
            o.weapon_sets.get(&(1, 0)),
            Some(&bow),
            "the other set's stays in its set"
        );
    }

    /// RebuildAppearanceFromEquipment (0x006C1BF0) frees the bind's saved appearance and clears +0x7B8 (0x006C1DB6): a second
    /// release finds none and does nothing.
    #[test]
    fn a_second_release_does_nothing() {
        use crate::animation::character::CUT_WORN;
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        world.get_mut(c).unwrap().state.insert(CUT_WORN, 1);
        let r = Released {
            id: c,
            froze: false,
            ambient: -1,
        };
        let_go(&mut world, &r);
        let after = world.get(c).unwrap().state.clone();
        let_go(&mut world, &r);
        assert_eq!(world.get(c).unwrap().state, after);
        assert!(!after.contains_key(CUT_WORN));
    }

    /// The record's pose and loop time (+8, +0xC): -1 and 0 from the add (`AddParticipant` 0x007F19E0), kept across binds of a
    /// creature already bound, written by its cut actors (`UpdatePoseTransition` 0x007CE490, `UpdateFollowerAniHack` 0x007D6140),
    /// and -1 and 0 again from the release (`ReleaseParticipant` 0x007F0790) and the bind after it (`BindParticipant` 0x007F1E90).
    #[test]
    fn a_participants_pose_and_loop_time_last_until_its_release() {
        let mut list = Participants::default();
        list.add_participant(1);
        assert_eq!(
            list.pose_record(1).copied(),
            Some(crate::conversation::cutscene::follower_ani_hack::PoseRecord::default())
        );
        assert!(list.bind_participant(1));
        *list.pose_record(1).unwrap() =
            crate::conversation::cutscene::follower_ani_hack::PoseRecord { pose: 4, time: 2.5 };
        assert!(!list.bind_participant(1), "bound already");
        assert_eq!(
            list.pose_record(1).copied(),
            Some(crate::conversation::cutscene::follower_ani_hack::PoseRecord { pose: 4, time: 2.5 })
        );
        list.release(1);
        assert_eq!(
            list.pose_record(1).copied(),
            Some(crate::conversation::cutscene::follower_ani_hack::PoseRecord::default())
        );
        assert!(list.pose_record(2).is_none());
    }

    /// A cut actor's ambient pattern reaches the participant's release (`UpdatePoseTransition` 0x007CE490 writes the record's
    /// +0x10; `ReleaseParticipant` 0x007F0790 restores it when above 0, then the record is -1 again): a creature the cut gave a
    /// pattern is ambient (ENABLED, that pattern) once released; one the cut gave none, or the add and the bind alone, is not
    /// touched.
    #[test]
    fn a_released_participant_takes_back_the_ambient_pattern_its_cut_gave() {
        let mut world = crate::world::World::default();
        let given = world.add(
            crate::world::state::object::ObjectType::Creature,
            "g",
            "g",
            0,
            Vec3::ZERO,
        );
        let none = world.add(
            crate::world::state::object::ObjectType::Creature,
            "n",
            "n",
            0,
            Vec3::ZERO,
        );
        let zero = world.add(
            crate::world::state::object::ObjectType::Creature,
            "z",
            "z",
            0,
            Vec3::ZERO,
        );
        let mut list = Participants::default();
        for id in [given, none, zero] {
            list.add_participant(id);
            assert_eq!(list.ambient(id), Some(-1), "the add gives -1");
            assert!(list.bind_participant(id));
            assert_eq!(list.ambient(id), Some(-1), "the bind gives -1");
        }
        list.set_ambient(given, 3);
        list.set_ambient(none, -1);
        list.set_ambient(zero, 0);
        release_effects(&mut world, &mut Bare, &list.release_all(false));
        let ints = |id| world.get(id).unwrap().locals.ints.clone();
        assert_eq!(ints(given).get("AMBIENT_ANIM_PATTERN"), Some(&3));
        assert_eq!(ints(given).get("AMBIENT_SYSTEM_STATE").map(|s| s & 1), Some(1));
        for id in [none, zero] {
            assert!(!ints(id).contains_key("AMBIENT_ANIM_PATTERN"));
        }
        assert_eq!(list.ambient(given), Some(-1), "the release writes -1");
    }

    /// Scripts that count the CREATURE_ENTERS_DIALOGUE events told to the module.
    #[derive(Default)]
    struct Told(usize);

    impl crate::conversation::Scripts for Told {
        fn run(&mut self, _: &mut crate::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(None)
        }
        fn plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(
            &mut self,
            _: &mut crate::world::World,
            _: u32,
        ) -> Option<crate::conversation::scene_objects::ReleaseShown> {
            None
        }
        fn deliver_now(&mut self, _: &mut crate::world::World, _: u32, event: crate::scripting::events::EventData) {
            if event.kind == crate::game_modes::staging::EVENT_CREATURE_ENTERS_DIALOGUE {
                self.0 += 1;
            }
        }
    }

    fn queued_creature(world: &mut crate::world::World) -> u32 {
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        world
            .get_mut(c)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData::default());
        c
    }

    /// 0x007CF397..0x007CF3AA: with a conversation, the object is bound through it: listed, bound and unmarked, the module told
    /// event 86, its commands cleared, frozen, and its barks ended (BindParticipant's `Clear(id, 0, 0)` at 0x007F1EBA).
    #[test]
    fn bind_object_with_a_conversation_binds_through_its_participants() {
        let mut world = crate::world::World::default();
        let c = queued_creature(&mut world);
        let mut list = Participants::default();
        let mut told = Told::default();
        assert!(bind_object(&mut world, &mut told, Some(&mut list), c));
        assert!(list.is_bound(c));
        assert_eq!(list.remove_marked(), (Vec::new(), Vec::new()), "unmarked");
        assert_eq!(told.0, 1);
        assert!(world.get(c).unwrap().commands.is_empty());
        assert!(world.frozen.contains(&c));
        assert_eq!(
            world.bark_clears,
            [crate::conversation::ambient::BarkClear::of(c, false)]
        );
    }

    /// BindParticipant (0x007F1E90) binds on the first bind only: a second BindObject of the same creature, even after a cut
    /// marked it, tells nothing, clears nothing and ends no barks, and leaves it bound and unmarked.
    #[test]
    fn bind_object_with_a_conversation_binds_a_creature_once() {
        let mut world = crate::world::World::default();
        let c = queued_creature(&mut world);
        let mut list = Participants::default();
        let mut told = Told::default();
        bind_object(&mut world, &mut told, Some(&mut list), c);
        list.mark(c);
        world.bark_clears.clear();
        world
            .get_mut(c)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData::default());
        assert!(!bind_object(&mut world, &mut told, Some(&mut list), c));
        assert_eq!(told.0, 1, "event 86 once");
        assert_eq!(world.get(c).unwrap().commands.len(), 1, "not cleared again");
        assert!(world.bark_clears.is_empty());
        assert!(list.is_bound(c));
        assert_eq!(list.remove_marked(), (Vec::new(), Vec::new()), "unmarked");
    }

    /// 0x007CF399 → 0x007CF3B8: without a conversation, BindLookAt binds the object directly on every call: event 86 each time,
    /// its commands cleared, frozen, and no barks ended (that is BindParticipant's).
    #[test]
    fn bind_object_without_a_conversation_binds_every_time() {
        let mut world = crate::world::World::default();
        let c = queued_creature(&mut world);
        let mut told = Told::default();
        assert!(bind_object(&mut world, &mut told, None, c));
        assert!(world.get(c).unwrap().commands.is_empty());
        assert!(world.frozen.contains(&c));
        world
            .get_mut(c)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData::default());
        bind_object(&mut world, &mut told, None, c);
        assert_eq!(told.0, 2, "told again");
        assert!(world.get(c).unwrap().commands.is_empty(), "cleared again");
        assert!(world.bark_clears.is_empty());
    }

    /// Scripts that note how many bark clears the world held as each CREATURE_ENTERS_DIALOGUE event was told.
    #[derive(Default)]
    struct ClearsAtEvent(Vec<usize>);

    impl crate::conversation::Scripts for ClearsAtEvent {
        fn run(&mut self, _: &mut crate::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(None)
        }
        fn plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(
            &mut self,
            _: &mut crate::world::World,
            _: u32,
        ) -> Option<crate::conversation::scene_objects::ReleaseShown> {
            None
        }
        fn deliver_now(&mut self, world: &mut crate::world::World, _: u32, event: crate::scripting::events::EventData) {
            if event.kind == crate::game_modes::staging::EVENT_CREATURE_ENTERS_DIALOGUE {
                self.0.push(world.bark_clears.len());
            }
        }
    }

    /// BindParticipant ends the barks (0x007F1EBA) before it binds (0x007F1EC0): the module's handler of event 86 runs with
    /// them ended already.
    #[test]
    fn bind_object_with_a_conversation_ends_barks_before_the_module_is_told() {
        let mut world = crate::world::World::default();
        let c = queued_creature(&mut world);
        let mut list = Participants::default();
        let mut seen = ClearsAtEvent::default();
        bind_object(&mut world, &mut seen, Some(&mut list), c);
        assert_eq!(seen.0, [1]);
    }

    /// A record released is unbound (ReleaseParticipant 0x007F0790), so the next BindObject through the conversation finds +4
    /// clear (0x007F1EA8) and binds afresh: barks ended and event 86 again, the record bound and unmarked.
    #[test]
    fn bind_object_with_a_conversation_binds_afresh_after_a_release() {
        let mut world = crate::world::World::default();
        let c = queued_creature(&mut world);
        let mut list = Participants::default();
        let mut told = Told::default();
        bind_object(&mut world, &mut told, Some(&mut list), c);
        assert_eq!(ids(&list.release_all(false)), [c]);
        world.bark_clears.clear();
        bind_object(&mut world, &mut told, Some(&mut list), c);
        assert_eq!(told.0, 2, "told again");
        assert_eq!(
            world.bark_clears,
            [crate::conversation::ambient::BarkClear::of(c, false)]
        );
        assert!(list.is_bound(c));
        assert_eq!(list.remove_marked(), (Vec::new(), Vec::new()), "unmarked");
    }

    /// Only the direct bind's freeze is the cut's to give back: a participant is frozen from its listing (`admit`,
    /// AddParticipant 0x007F19E0), so its bind through the conversation freezes nothing new, while a direct bind
    /// (0x007CF3B8) of a creature nothing holds reports the freeze.
    #[test]
    fn bind_object_reports_a_freeze_only_where_the_bind_made_it() {
        let mut world = crate::world::World::default();
        let listed = queued_creature(&mut world);
        let free = queued_creature(&mut world);
        let mut list = Participants::default();
        admit(&mut world, &mut list, listed);
        assert!(!bind_object(&mut world, &mut Told::default(), Some(&mut list), listed));
        assert!(list.is_bound(listed), "bound all the same");
        assert!(world.frozen.contains(&listed));
        assert!(bind_object(&mut world, &mut Told::default(), None, free));
        assert!(
            !bind_object(&mut world, &mut Told::default(), None, free),
            "already held"
        );
    }

    /// UnbindObject (0x007CF3D0) with a conversation marks only (MarkParticipantForRemoval 0x007F0770, +5 set at 0x007F077E):
    /// the creature stays bound, listed and frozen, nothing is released, and the next RemoveMarked releases and erases it.
    #[test]
    fn unbind_object_with_a_conversation_marks_only() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let mut list = Participants::default();
        bind_object(&mut world, &mut Told::default(), Some(&mut list), c);
        list.mark(c);
        assert!(list.is_bound(c), "still bound");
        assert_eq!(list.ids(), [c], "still listed");
        assert!(world.frozen.contains(&c), "still frozen");
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [c]);
        assert_eq!(erased, [c]);
        assert!(list.ids().is_empty());
    }

    /// MarkParticipantForRemoval (0x007F0770) finds the record (0x007F0775) and marks nothing when there is none (JZ at
    /// 0x007F077C): no record is made.
    #[test]
    fn unbind_object_of_an_unlisted_object_adds_nothing() {
        let mut list = Participants::default();
        list.mark(7);
        assert!(list.ids().is_empty());
        list.add_participant(8);
        list.mark(7);
        assert_eq!(list.ids(), [8]);
        assert_eq!(
            list.remove_marked(),
            (Vec::new(), Vec::new()),
            "the other record is not marked"
        );
    }

    /// UnbindObject (0x007CF3D0) without a conversation lets the object go (ReleaseLookAt 0x007F2800 at 0x007CF3F8): the
    /// hold its bind put on its update lifted, the cut's worn-set dropped.
    #[test]
    fn unbind_object_without_a_conversation_lets_it_go() {
        use crate::animation::character::CUT_WORN;
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        let froze = bind_object(&mut world, &mut Told::default(), None, c);
        assert!(froze);
        world.get_mut(c).unwrap().state.insert(CUT_WORN, 1);
        let_go(
            &mut world,
            &Released {
                id: c,
                froze,
                ambient: -1,
            },
        );
        assert!(!world.frozen.contains(&c));
        assert!(!world.get(c).unwrap().state.contains_key(CUT_WORN));
    }

    /// MarkParticipantForRemoval (0x007F0770) sets the found record's +5 alone (0x007F077E): it stays listed and bound with
    /// its ambient, the other record is untouched, and RemoveMarked then releases (with that ambient) and erases it only.
    #[test]
    fn mark_participant_for_removal_marks_the_record_alone() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        assert!(list.bind_participant(2));
        list.set_ambient(1, 3);
        list.mark(1);
        assert_eq!(list.ids(), [1, 2]);
        assert!(list.is_bound(1) && list.is_bound(2));
        assert_eq!(list.ambient(1), Some(3));
        let (released, erased) = list.remove_marked();
        assert_eq!(
            released,
            [Released {
                id: 1,
                froze: false,
                ambient: 3,
            }]
        );
        assert_eq!(erased, [1]);
        assert_eq!(list.ids(), [2]);
        assert!(list.is_bound(2));
    }

    /// 0x007F077E tests nothing but the record found: an unbound record is marked too, so RemoveMarked erases it (with
    /// nothing to release).
    #[test]
    fn mark_participant_for_removal_marks_an_unbound_record() {
        let mut list = Participants::default();
        list.add_participant(1);
        list.mark(1);
        assert!(!list.is_bound(1));
        assert_eq!(list.remove_marked(), (Vec::new(), vec![1]));
    }

    /// A second mark stores 1 again (0x007F077E): the record stays marked.
    #[test]
    fn mark_participant_for_removal_twice_keeps_it_marked() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        list.mark(1);
        list.mark(1);
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [1]);
        assert_eq!(erased, [1]);
    }

    /// ReleaseParticipant (0x007F0790) answers false for no record (0x007F07A6) or an unbound one (+4 != 1, 0x007F07B0) and
    /// writes nothing: an unmarked record stays unmarked, a marked one marked.
    #[test]
    fn release_participant_of_an_unbound_record_does_nothing() {
        let mut list = Participants::default();
        assert!(list.release(9).is_none(), "not listed");
        assert!(list.ids().is_empty());
        list.add_participant(1);
        list.add_participant(3);
        list.mark(3);
        assert!(list.release(1).is_none());
        assert!(list.release(3).is_none());
        assert_eq!(
            list.remove_marked(),
            (Vec::new(), vec![3]),
            "1 left unmarked, 3 still marked"
        );
    }

    /// A bound record released (true at 0x007F0858) is left listed, unbound (+4 = 0 at 0x007F084F) and marked (+5 = 1 at
    /// 0x007F0852): a second release does nothing and RemoveMarked erases it with nothing more to release.
    #[test]
    fn release_participant_leaves_the_record_listed_unbound_and_marked() {
        let mut list = Participants::default();
        assert!(list.bind_participant(2));
        assert!(list.release(2).is_some());
        assert_eq!(list.ids(), [2]);
        assert!(!list.is_bound(2));
        assert!(list.release(2).is_none());
        assert_eq!(list.remove_marked(), (Vec::new(), vec![2]));
    }

    /// The restore reaches the variables through the creature cast (slot 0x10 at 0x007F07CD, JZ at 0x007F07D1): a placeable
    /// bound with an ambient pattern gets none written, and is still released.
    #[test]
    fn release_participant_restores_a_creature_only() {
        let mut world = crate::world::World::default();
        let chest = world.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            0,
            Vec3::ZERO,
        );
        let mut list = Participants::default();
        assert!(list.bind_participant(chest));
        list.set_ambient(chest, 3);
        let released = list.release_all(false);
        assert_eq!(ids(&released), [chest]);
        release_effects(&mut world, &mut Told::default(), &released);
        let ints = &world.get(chest).unwrap().locals.ints;
        assert!(!ints.contains_key("AMBIENT_ANIM_PATTERN"));
        assert!(!ints.contains_key("AMBIENT_SYSTEM_STATE"));
        assert!(!list.is_bound(chest));
    }

    /// Scripts whose ReleaseLookAt notes the ambient variables it finds.
    #[derive(Default)]
    struct Sees(Vec<(Option<i32>, Option<i32>)>);

    impl crate::conversation::Scripts for Sees {
        fn run(&mut self, _: &mut crate::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(None)
        }
        fn plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: u32) -> bool {
            false
        }
        fn set_plot_flag(&mut self, _: &mut crate::world::World, _: &str, _: i32, _: bool, _: u32) {}
        fn release_look_at(
            &mut self,
            world: &mut crate::world::World,
            creature: u32,
        ) -> Option<crate::conversation::scene_objects::ReleaseShown> {
            let ints = &world.get(creature)?.locals.ints;
            self.0.push((
                ints.get("AMBIENT_SYSTEM_STATE").copied(),
                ints.get("AMBIENT_ANIM_PATTERN").copied(),
            ));
            None
        }
        fn deliver_now(&mut self, _: &mut crate::world::World, _: u32, _: crate::scripting::events::EventData) {}
    }

    /// The restore (0x007F07D3..0x007F0833) comes before the release (CALL 0x007F2D50 at 0x007F0839), inside the call:
    /// ReleaseLookAt finds the ENABLED bit or-ed in (other bits kept) and the pattern.
    #[test]
    fn release_participant_restores_before_release_look_at() {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO,
        );
        world
            .get_mut(c)
            .unwrap()
            .locals
            .ints
            .insert("AMBIENT_SYSTEM_STATE".into(), 4);
        let mut list = Participants::default();
        assert!(list.bind_participant(c));
        list.set_ambient(c, 2);
        let mut sees = Sees::default();
        release_effects(&mut world, &mut sees, &list.release_all(false));
        assert_eq!(sees.0, [(Some(5), Some(2))]);
    }

    /// The release writes -1 to the record's ambient (0x007F084C): bound again by a cut that gives none, the next release
    /// restores nothing.
    #[test]
    fn release_participant_clears_the_ambient_for_the_next_bind() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        list.set_ambient(1, 3);
        assert_eq!(list.release(1).map(|r| r.ambient), Some(3));
        assert_eq!(list.ambient(1), Some(-1));
        assert!(list.bind_participant(1));
        assert_eq!(list.release(1).map(|r| r.ambient), Some(-1));
    }

    /// ReleaseAllParticipants(false) (0x007F0870) hands every record to ReleaseParticipant (0x007F0911) in list order: the
    /// bound ones released in that order, an unbound one left as it was.
    #[test]
    fn release_all_participants_releases_every_bound_record_in_list_order() {
        let mut list = Participants::default();
        assert!(list.bind_participant(3));
        list.add_participant(1);
        assert!(list.bind_participant(2));
        list.set_ambient(2, 4);
        let released = list.release_all(false);
        assert_eq!(ids(&released), [3, 2]);
        assert_eq!(released[1].ambient, 4);
        assert!(!list.is_bound(3) && !list.is_bound(2));
        // 1 was not released: it is still unmarked.
        assert_eq!(list.remove_marked(), (Vec::new(), vec![3, 2]));
        assert_eq!(list.ids(), [1]);
    }

    /// ReleaseAllParticipants(true) skips a record whose +5 is 0 (JZ at 0x007F08DD): only the marked bound ones are released,
    /// the unmarked one stays bound.
    #[test]
    fn release_all_participants_only_marked_skips_the_unmarked() {
        let mut list = Participants::default();
        for id in [1, 2, 3] {
            assert!(list.bind_participant(id));
        }
        list.mark(3);
        list.mark(1);
        assert_eq!(ids(&list.release_all(true)), [1, 3]);
        assert!(list.is_bound(2));
        assert!(!list.is_bound(1) && !list.is_bound(3));
    }

    /// No record is erased by ReleaseAllParticipants: the released stay listed (so still frozen), unbound and marked.
    #[test]
    fn release_all_participants_erases_no_record() {
        let mut world = crate::world::World::default();
        let a = world.add(
            crate::world::state::object::ObjectType::Creature,
            "a",
            "a",
            0,
            Vec3::ZERO,
        );
        let b = world.add(
            crate::world::state::object::ObjectType::Creature,
            "b",
            "b",
            0,
            Vec3::ZERO,
        );
        let mut list = Participants::default();
        admit(&mut world, &mut list, a);
        admit(&mut world, &mut list, b);
        assert!(list.bind_participant(a));
        assert!(list.bind_participant(b));
        release_effects(&mut world, &mut Told::default(), &list.release_all(false));
        assert_eq!(list.ids(), [a, b]);
        assert!(
            world.frozen.contains(&a) && world.frozen.contains(&b),
            "listed, so still frozen"
        );
        assert_eq!(list.remove_marked().1, [a, b], "both marked");
    }

    /// Every record the first call released is unbound, so ReleaseParticipant skips it: a second call releases nothing.
    #[test]
    fn release_all_participants_twice_releases_nothing_more() {
        let mut list = Participants::default();
        for id in [1, 2] {
            assert!(list.bind_participant(id));
        }
        assert_eq!(ids(&list.release_all(false)), [1, 2]);
        assert!(list.release_all(false).is_empty());
        assert!(list.release_all(true).is_empty());
    }

    /// Each record is released whole before the next (ReleaseParticipant inside the loop): its ambient restored, then its
    /// ReleaseLookAt, in list order.
    #[test]
    fn release_all_participants_releases_each_in_turn() {
        let mut world = crate::world::World::default();
        let a = world.add(
            crate::world::state::object::ObjectType::Creature,
            "a",
            "a",
            0,
            Vec3::ZERO,
        );
        let b = world.add(
            crate::world::state::object::ObjectType::Creature,
            "b",
            "b",
            0,
            Vec3::ZERO,
        );
        let mut list = Participants::default();
        assert!(list.bind_participant(b));
        assert!(list.bind_participant(a));
        list.set_ambient(a, 2);
        list.set_ambient(b, 3);
        let mut sees = Sees::default();
        release_effects(&mut world, &mut sees, &list.release_all(false));
        assert_eq!(sees.0, [(Some(1), Some(3)), (Some(1), Some(2))]);
    }

    fn ids(released: &[Released]) -> Vec<u32> {
        released.iter().map(|r| r.id).collect()
    }

    /// 0x007F1E90: the binding is done on the first bind only; a creature a cut marked and the next cut binds again keeps its
    /// binding (the mark gone).
    #[test]
    fn a_creature_is_bound_once_through_consecutive_cuts() {
        let mut list = Participants::default();
        assert!(list.bind_participant(7));
        assert!(!list.bind_participant(7));
        list.mark(7);
        assert!(
            !list.bind_participant(7),
            "bound again by the next cut: no second binding"
        );
        assert!(list.is_bound(7));
        // Its mark was cleared: nothing is removed.
        assert_eq!(list.remove_marked(), (Vec::new(), Vec::new()));
        assert!(list.is_bound(7));
    }

    /// 0x007F0790: only a bound record is released; it stays, unbound and marked, and is erased by RemoveMarked.
    #[test]
    fn a_release_acts_on_a_bound_record_only_and_leaves_it_marked() {
        let mut list = Participants::default();
        list.add_participant(1);
        assert!(list.release(1).is_none(), "added, never bound");
        assert!(list.bind_participant(2));
        let released = list.release(2).expect("bound");
        assert_eq!(
            released,
            Released {
                id: 2,
                froze: false,
                ambient: -1
            }
        );
        assert!(list.ids().contains(&2), "released, still listed: still frozen");
        assert!(list.release(2).is_none(), "released once");
        assert!(list.bind_participant(2), "released, it binds afresh");
    }

    /// 0x007F12E0 and 0x007F0870: the marked are released and erased; ReleaseAll(false) releases every bound one.
    #[test]
    fn a_line_without_a_cut_removes_the_marked_and_releases_all() {
        let mut list = Participants::default();
        for id in [1, 2, 3] {
            assert!(list.bind_participant(id));
        }
        // A line's cut was torn down: actors 1 and 3 marked, and 2 bound again by the next cut (mark cleared).
        list.mark(1);
        list.mark(2);
        list.mark(3);
        list.add_participant(2);
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [1, 3]);
        assert_eq!(erased, [1, 3]);
        assert!(!list.is_bound(1) && list.is_bound(2));
        assert_eq!(ids(&list.release_all(false)), [2]);
        assert!(list.release_all(false).is_empty());
        // A creature released and erased binds afresh.
        assert!(list.bind_participant(1));
    }

    /// `GameModeDialog::ShowLine` 0x0068E250 (0x0068E614-0x0068E654): a line with no cut adds its speaker and the camera partner
    /// (clearing the mark the last cut's teardown left on one), then removes the marked and releases all the rest: the speaker and
    /// the partner stay listed, so frozen; the last cut's other actors are released and erased.
    #[test]
    fn game_mode_dialog_show_line_keeps_its_speaker_and_partner_listed() {
        let mut world = crate::world::World::default();
        let mut list = Participants::default();
        // The last line's cut, torn down: its actors 1, 2 and 3 bound and marked.
        for id in [1, 2, 3] {
            assert!(list.bind_participant(id));
            list.mark(id);
        }
        // The speaker 1, and the partner 4.
        admit(&mut world, &mut list, 1);
        admit(&mut world, &mut list, 4);
        let (mut released, erased) = list.remove_marked();
        assert_eq!(erased, [2, 3]);
        released.extend(list.release_all(false));
        assert_eq!(ids(&released), [2, 3, 1]);
        assert_eq!(list.ids(), [1, 4]);
        assert!(world.frozen.contains(&1) && world.frozen.contains(&4));
    }

    /// 0x007F12E7: RemoveMarkedParticipants first releases the marked (ReleaseAllParticipants(true) 0x007F0870), in list
    /// order; a bound record not marked is not released.
    #[test]
    fn remove_marked_participants_releases_the_marked_in_list_order() {
        let mut list = Participants::default();
        for id in [5, 6, 7, 8] {
            assert!(list.bind_participant(id));
        }
        list.mark(8);
        list.mark(6);
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [6, 8]);
        assert_eq!(erased, [6, 8]);
        assert!(list.is_bound(5) && list.is_bound(7));
    }

    /// 0x007F1341: only a record with +5 set is erased; the unmarked stay, bound or not, in their order.
    #[test]
    fn remove_marked_participants_keeps_the_unmarked_in_order() {
        let mut list = Participants::default();
        list.add_participant(1);
        assert!(list.bind_participant(2));
        list.add_participant(3);
        assert!(list.bind_participant(4));
        list.mark(2);
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [2]);
        assert_eq!(erased, [2]);
        assert_eq!(list.ids(), [1, 3, 4]);
        assert!(!list.is_bound(1) && !list.is_bound(3) && list.is_bound(4));
    }

    /// 0x007F134F: after an erase the same index is looked at again, so marked records next to each other, the first and
    /// the last included, are all erased.
    #[test]
    fn remove_marked_participants_erases_consecutive_marked_records() {
        let mut list = Participants::default();
        for id in [1, 2, 3, 4, 5] {
            list.add_participant(id);
        }
        for id in [1, 2, 4, 5] {
            list.mark(id);
        }
        assert_eq!(list.remove_marked(), (Vec::new(), vec![1, 2, 4, 5]));
        assert_eq!(list.ids(), [3]);
    }

    /// 0x007F134A: an erased record is no longer a participant (HasParticipant 0x007F0930), so no longer frozen, while one
    /// left in the list stays frozen; a later bind binds the erased creature afresh (BindParticipant 0x007F1E90).
    #[test]
    fn remove_marked_participants_unfreezes_the_erased() {
        let mut world = crate::world::World::default();
        let mut list = Participants::default();
        admit(&mut world, &mut list, 1);
        admit(&mut world, &mut list, 2);
        assert!(list.bind_participant(1));
        list.mark(1);
        let (_, erased) = list.remove_marked();
        erase(&mut world, &erased);
        assert!(!world.frozen.contains(&1));
        assert!(world.frozen.contains(&2));
        assert_eq!(list.ids(), [2]);
        assert!(list.bind_participant(1));
    }

    /// 0x007F12E7 then 0x007F1341: a marked record already unbound (ReleaseParticipant 0x007F0790 left it unbound and
    /// marked) is not released a second time, and is erased all the same.
    #[test]
    fn remove_marked_participants_erases_the_already_released_without_releasing_again() {
        let mut list = Participants::default();
        for id in [1, 2] {
            assert!(list.bind_participant(id));
        }
        assert_eq!(ids(&list.release_all(false)), [1, 2]);
        list.add_participant(2);
        assert_eq!(list.remove_marked(), (Vec::new(), vec![1]));
        assert_eq!(list.ids(), [2]);
        assert!(!list.is_bound(2));
    }

    /// `CutscenePlayer::Update` state 1 (0x007E4196): a line's cut, its actors bound, removes the marked. The last cut's
    /// actors (marked by UnbindObject 0x007CF3D0) that this one binds again have their mark cleared and keep their binding
    /// (BindParticipant 0x007F1E90 answers no new bind); the rest are released and erased, as are those MakeLineCutscene
    /// released before the bind.
    #[test]
    fn a_line_cut_after_another_removes_the_actors_it_did_not_bind_again() {
        let mut list = Participants::default();
        // The last line's cut: actors 1, 2 and 3 bound, then marked at its teardown; 4 the speaker, unbound.
        list.add_participant(4);
        for id in [1, 2, 3] {
            assert!(list.bind_participant(id));
            list.mark(id);
        }
        // This line's cut binds 2 and 4.
        assert!(!list.bind_participant(2));
        assert!(list.bind_participant(4));
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [1, 3]);
        assert_eq!(erased, [1, 3]);
        assert_eq!(list.ids(), [4, 2]);
        assert!(list.is_bound(2) && list.is_bound(4));

        // With StageAtCurrentLocation, MakeLineCutscene releases 1 (neither speaker 2 nor player 3) before the bind, which
        // binds 2 alone: 1 is erased with nothing more to release.
        let mut list = Participants::default();
        for id in [1, 2, 3] {
            assert!(list.bind_participant(id));
        }
        assert_eq!(ids(&list.release_others(2, 3)), [1]);
        assert!(!list.bind_participant(2));
        assert_eq!(list.remove_marked(), (Vec::new(), vec![1]));
        assert_eq!(list.ids(), [2, 3]);
    }

    /// AddParticipant (0x007F19E0): a creature with no record is appended at the end (push_back 0x007F1A1C), unbound and
    /// unmarked: nothing to release, and RemoveMarked leaves it.
    #[test]
    fn add_participant_appends_an_unbound_unmarked_record() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        list.add_participant(2);
        assert_eq!(list.ids(), [1, 2]);
        assert!(!list.is_bound(2));
        assert!(list.release(2).is_none(), "nothing bound to release");
        let mut list = Participants::default();
        list.add_participant(3);
        assert_eq!(list.remove_marked(), (Vec::new(), Vec::new()));
        assert_eq!(list.ids(), [3]);
    }

    /// 0x007F1A04: a new record's +0x10 is -1, so a bind with no actor's pattern then a release restores none.
    #[test]
    fn add_participant_starts_the_ambient_pattern_at_none() {
        let mut list = Participants::default();
        list.add_participant(1);
        assert_eq!(list.ambient(1), Some(-1));
        assert!(list.bind_participant(1));
        assert_eq!(list.release(1).map(|r| r.ambient), Some(-1));
    }

    /// 0x007F1A2A: a listed creature gets no second record, only its mark cleared, so the next RemoveMarked keeps it.
    #[test]
    fn add_participant_of_a_listed_one_clears_its_mark_only() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        assert!(list.bind_participant(2));
        list.mark(1);
        list.mark(2);
        list.add_participant(1);
        assert_eq!(list.ids(), [1, 2], "no second record");
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [2]);
        assert_eq!(erased, [2]);
        assert_eq!(list.ids(), [1]);
    }

    /// 0x007F1A29: the found record has +5 alone written; its binding and ambient pattern stay, and a later bind does not
    /// bind it again (BindParticipant 0x007F1E90).
    #[test]
    fn add_participant_of_a_listed_one_keeps_its_binding_and_ambient() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        list.set_ambient(1, 5);
        list.add_participant(1);
        assert!(list.is_bound(1));
        assert_eq!(list.ambient(1), Some(5));
        assert!(!list.bind_participant(1), "not bound again");
    }

    /// HasParticipant (0x007F0930) finds any record: a creature is frozen from its add, bound or not, and an add of one
    /// already listed changes nothing in the world.
    #[test]
    fn add_participant_freezes_the_creature_from_its_add() {
        let mut world = crate::world::World::default();
        let mut list = Participants::default();
        admit(&mut world, &mut list, 1);
        assert!(world.frozen.contains(&1));
        assert!(!list.is_bound(1));
        admit(&mut world, &mut list, 1);
        assert_eq!(list.ids(), [1]);
        assert!(world.frozen.contains(&1));
    }

    /// BindParticipant (0x007F1E90) adds first (AddParticipant 0x007F19E0 at 0x007F1E99): an unlisted creature is appended
    /// after those already listed, and a listed unbound one keeps its place, its mark cleared, rather than a second record.
    #[test]
    fn bind_participant_lists_the_creature_first() {
        let mut list = Participants::default();
        list.add_participant(1);
        list.add_participant(2);
        list.mark(2);
        assert!(list.bind_participant(3));
        assert_eq!(list.ids(), [1, 2, 3]);
        assert!(list.bind_participant(2));
        assert_eq!(list.ids(), [1, 2, 3], "no second record");
        assert_eq!(list.remove_marked(), (Vec::new(), Vec::new()), "2's mark cleared");
    }

    /// 0x007F1ED3: a first bind writes -1 to the record's +0x10, whatever it held, and leaves it bound and unmarked; a bind of
    /// one already bound (0x007F1EAC) writes nothing, so it keeps the pattern its cut gave.
    #[test]
    fn bind_participant_starts_the_ambient_pattern_afresh_on_a_first_bind() {
        let mut list = Participants::default();
        list.add_participant(1);
        list.set_ambient(1, 4);
        assert!(list.bind_participant(1));
        assert_eq!(list.ambient(1), Some(-1));
        assert!(list.is_bound(1));
        list.set_ambient(1, 6);
        assert!(!list.bind_participant(1));
        assert_eq!(list.ambient(1), Some(6));
        assert_eq!(list.remove_marked(), (Vec::new(), Vec::new()), "unmarked");
    }

    /// RemoveParticipant (0x007F1370): a bound record is released first (ReleaseParticipant 0x007F0790 at 0x007F137B), with
    /// the ambient pattern it held, then erased (0x007F13DC).
    #[test]
    fn remove_participant_releases_a_bound_one_then_erases_it() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        list.set_ambient(1, 4);
        assert_eq!(
            list.remove(1),
            (
                Some(Released {
                    id: 1,
                    froze: false,
                    ambient: 4,
                }),
                true
            )
        );
        assert!(list.ids().is_empty());
    }

    /// 0x007F137B releases nothing for a record that is not bound, but the loop still erases it.
    #[test]
    fn remove_participant_erases_an_unbound_one_without_a_release() {
        let mut list = Participants::default();
        list.add_participant(1);
        assert_eq!(list.remove(1), (None, true));
        assert!(list.ids().is_empty());
        // One released already (unbound and marked) is not released again.
        assert!(list.bind_participant(2));
        assert!(list.release(2).is_some());
        assert_eq!(list.remove(2), (None, true));
        assert!(list.ids().is_empty());
    }

    /// A creature with no record: ReleaseParticipant finds none and the loop matches none, so the list is as it was.
    #[test]
    fn remove_participant_of_an_unlisted_creature_changes_nothing() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        list.add_participant(2);
        list.mark(2);
        assert_eq!(list.remove(9), (None, false));
        assert_eq!(list.ids(), [1, 2]);
        assert!(list.is_bound(1));
        assert_eq!(list.remove_marked(), (Vec::new(), vec![2]), "2 still marked, 1 not");
    }

    /// 0x007F13D5: only the record whose id is the creature's is erased; the others keep their order, binding and mark.
    #[test]
    fn remove_participant_erases_that_record_alone() {
        let mut list = Participants::default();
        assert!(list.bind_participant(1));
        assert!(list.bind_participant(2));
        list.add_participant(3);
        assert!(list.bind_participant(4));
        list.mark(4);
        assert_eq!(ids(&list.remove(2).0.into_iter().collect::<Vec<_>>()), [2]);
        assert_eq!(list.ids(), [1, 3, 4]);
        assert!(list.is_bound(1) && !list.is_bound(3) && list.is_bound(4));
        let (released, erased) = list.remove_marked();
        assert_eq!(ids(&released), [4]);
        assert_eq!(erased, [4]);
    }

    /// An erased record is no longer a participant (HasParticipant 0x007F0930), so no longer frozen, and a later bind binds
    /// it afresh (BindParticipant 0x007F1E90).
    #[test]
    fn remove_participant_unfreezes_and_a_later_bind_binds_afresh() {
        let mut world = crate::world::World::default();
        let mut list = Participants::default();
        admit(&mut world, &mut list, 1);
        admit(&mut world, &mut list, 2);
        assert!(list.bind_participant(1));
        let (_, listed) = list.remove(1);
        assert!(listed);
        erase(&mut world, &[1]);
        assert!(!world.frozen.contains(&1));
        assert!(world.frozen.contains(&2));
        assert!(list.bind_participant(1));
    }

    /// 0x007F0960: a StageAtCurrentLocation cut lets go of every participant but the speaker and the player.
    #[test]
    fn a_stage_at_current_location_cut_keeps_the_speaker_and_the_player() {
        let mut list = Participants::default();
        for id in [10, 11, 12, 13] {
            list.bind_participant(id);
        }
        assert_eq!(ids(&list.release_others(11, 13)), [10, 12]);
        assert!(list.is_bound(11) && list.is_bound(13));
        assert!(!list.is_bound(10) && !list.is_bound(12));
        assert_eq!(
            list.remove(11),
            (
                Some(Released {
                    id: 11,
                    froze: false,
                    ambient: -1
                }),
                true
            )
        );
    }

    /// 0x007F0C29: the release is `ReleaseParticipant` (0x007F0790) on each record, so the released stay listed (still
    /// frozen, `HasParticipant` 0x007F0930) and are marked: the next no-cut line's `RemoveMarked` erases them.
    #[test]
    fn a_stage_at_current_location_release_leaves_the_released_listed_and_marked() {
        let mut list = Participants::default();
        for id in [10, 11, 12] {
            list.bind_participant(id);
        }
        list.release_others(11, 12);
        assert_eq!(list.ids(), [10, 11, 12]);
        assert_eq!(list.remove_marked(), (Vec::new(), vec![10]));
        assert_eq!(list.ids(), [11, 12]);
    }

    /// 0x007F0790 acts only on a bound record: a listed participant no cut has bound (added, as a line's speaker is by
    /// `PlayLine`) is passed over by the release, and its record stays unmarked.
    #[test]
    fn a_stage_at_current_location_release_passes_over_the_unbound() {
        let mut list = Participants::default();
        list.add_participant(10);
        list.bind_participant(11);
        list.bind_participant(12);
        assert_eq!(
            ids(&list.release_others(12, crate::scripting::value::OBJECT_INVALID)),
            [11]
        );
        assert_eq!(list.remove_marked(), (Vec::new(), vec![11]));
        assert_eq!(list.ids(), [10, 12]);
    }

    /// 0x007F0BDC and 0x007F0C15: two separate tests against the record's id, so a player of none (the ambient switch's
    /// OBJECT_INVALID) keeps no one but the speaker, and a speaker who is the player keeps just that one.
    #[test]
    fn a_stage_at_current_location_release_keeps_only_the_speaker_without_a_player() {
        let mut list = Participants::default();
        for id in [10, 11, 12] {
            list.bind_participant(id);
        }
        assert_eq!(
            ids(&list.release_others(11, crate::scripting::value::OBJECT_INVALID)),
            [10, 12]
        );
        assert!(list.is_bound(11));

        let mut list = Participants::default();
        for id in [10, 11, 12] {
            list.bind_participant(id);
        }
        assert_eq!(ids(&list.release_others(12, 12)), [10, 11]);
        assert!(list.is_bound(12));
    }
}
