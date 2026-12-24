//! A conversation's participants: the creatures its line cuts have bound (`Conversation` +0x70, 0x14-byte records,
//! DAOLib dev/CUTSCENES.md and dev/PLOTS.md; the layout of `Conversation::Participant` is LY06's).
//!
//! The engine keeps one list, and the cut and the dialogue mode only ask it:
//!
//! - `AddParticipant` (0x007F19E0) clears the mark of a record that exists, else appends one (unbound, unmarked).
//! - `BindParticipant` (0x007F1E90), from `CutscenePlayer::BindObject` (0x007CF390) when the player has a conversation:
//!   adds, and on the first bind only (the record not bound) does the binding (`BindLookAt` 0x007F2460: the module told
//!   event 86, the creature stopped, its commands cleared); the record is then bound and unmarked. A creature already
//!   bound is not bound again: consecutive line cuts with the same actor do not stop it twice.
//! - `MarkParticipantForRemoval` (0x007F0770), from `CutscenePlayer::UnbindObject` (0x007CF3D0), as a line cut is torn
//!   down: the mark only, the creature stays bound.
//! - `ReleaseParticipant` (0x007F0790) acts only on a bound record (`ReleaseLookAt` 0x007F2800), and leaves it unbound
//!   AND marked. `ReleaseAllParticipants(onlyMarked)` (0x007F0870) releases each record, or each marked one.
//!   `RemoveMarked` (0x007F12E0) releases the marked, then erases them; `RemoveParticipant` (0x007F1370) releases one,
//!   then erases it.
//! - The callers: a line without a cut (`ShowLine` 0x0068E250) removes the marked and releases all; a line's cut with
//!   StageAtCurrentLocation (`MakeLineCutscene` 0x007F0960) releases every one but the line's speaker and the
//!   conversation's player (+0x30); a line's cut, once its actors are bound, removes the marked
//!   (`CutscenePlayer::Update` state 1, 0x007E4196): the previous cut's actors it did not bind again are released and
//!   erased; the conversation's end and its ambient switch release all.
//!
//! The list is also who is frozen (#1): `CCCreature::Update` returns at once in dialogue mode for a creature
//! `GameModeDialog::IsParticipant` (0x0068CC30) names, which is `Conversation::HasParticipant` (0x007F0930): a record
//! in the list, bound or not, marked or not, while the conversation is not being deleted (+0x94). So a creature is
//! frozen from its `AddParticipant` (the owner and the party's leader as the start line plays, `PlayStartLine`
//! 0x007F2370; every line's speaker, `PlayLine` 0x007F1EF0; a no-cut line's speaker and camera partner, `ShowLine`
//! 0x0068E250; a line cut's actors) until its record is erased (`RemoveMarked`, `RemoveParticipant`) or the
//! conversation ends. A release leaves it listed, so frozen. [`Participants::add_participant`] and [`erase`] keep `World::frozen` to the list;
//! nothing else puts a participant in or takes it out.
//!
//! The list answers the creatures whose binding or release is due, for the caller to do (`bind_effects`, `release_effects`).

use super::Scripts;
use super::ambient::BarkClear;
use super::cutscene::follower_ani_hack::PoseRecord;
use super::scene_objects::{ReleaseShown, restore_ambient};
use crate::world::World;
use crate::world::state::object::ObjectType;

#[derive(Clone, Debug, PartialEq)]
struct Participant {
    id: u32,
    bound: bool,
    marked: bool,
    /// The record's +0x10: the ambient pattern its cut actor asks the release to restore (CutsceneActorAmbientAnim,
    /// written by `UpdatePoseTransition` 0x007CE490, see [`Participants::set_ambient`]); -1 from the add, the bind
    /// (0x007F1E90) and the release (0x007F0790 writes -1 after its restore).
    ambient: i32,
    /// The record's +8 and +0xC: the pose its last cut actor had and that actor's loop time (`UpdatePoseTransition`
    /// 0x007CE490, `UpdateFollowerAniHack` 0x007D6140); -1 and 0 from the add, the first bind and the release.
    pose: PoseRecord,
}

impl Participant {
    fn release(&mut self) -> Option<Released> {
        if !self.bound {
            return None;
        }
        let ambient = std::mem::replace(&mut self.ambient, -1);
        self.pose = PoseRecord::default();
        self.bound = false;
        self.marked = true;
        Some(Released {
            id: self.id,
            froze: false,
            ambient,
        })
    }
}

#[derive(Default, Debug)]
pub struct Participants(Vec<Participant>);

impl Participants {
    fn find(&mut self, id: u32) -> Option<&mut Participant> {
        self.0.iter_mut().find(|p| p.id == id)
    }

    /// `AddParticipant` (0x007F19E0) reuses an existing record and clears its removal mark.
    /// Only the active dialogue supplies a world to freeze. A cut binding freezes in bind_effects.
    pub fn add_participant(&mut self, id: u32, freeze_in: Option<&mut World>) -> usize {
        let index = if let Some(index) = self.0.iter().position(|p| p.id == id) {
            self.0[index].marked = false;
            index
        } else {
            self.0.push(Participant {
                id,
                bound: false,
                marked: false,
                ambient: -1,
                pose: PoseRecord::default(),
            });
            self.0.len() - 1
        };
        if let Some(world) = freeze_in {
            world.insert_frozen(id);
        }
        index
    }

    /// `BindParticipant` (0x007F1E90): whether the creature is to be bound now, which is on its first bind only. That
    /// bind starts the record's ambient pattern afresh (+0x10 = -1 at 0x007F1ED3); a record already bound keeps its
    /// own.
    pub fn bind_participant(&mut self, id: u32) -> bool {
        let index = self.add_participant(id, None);
        let p = &mut self.0[index];
        if p.bound {
            return false;
        }
        p.bound = true;
        p.ambient = -1;
        p.pose = PoseRecord::default();
        true
    }

    /// Part of `EC::Cutscene::Actor::UpdatePoseTransition` (0x007CE490, the store at 0x007CE4D6), called once from the
    /// end of `Actor::Bind` (0x007E3CF4) for an actor of a line's cut: the record of its creature takes the actor's
    /// CutsceneActorAmbientAnim (+0x4EC) as its +0x10, -1 included. None for a creature without a record.
    pub fn set_ambient(&mut self, id: u32, ambient: i32) {
        if let Some(p) = self.find(id) {
            p.ambient = ambient;
        }
    }

    /// The pose part of a creature's record (+8, +0xC), for its cut actor's bind (`UpdatePoseTransition` 0x007CE490)
    /// and its loop (`UpdateFollowerAniHack` 0x007D6140 writes +0xC, 0x007D6601); none for a creature without a record
    /// (`FindConversationParticipant` 0x007CD250).
    pub fn pose_record(&mut self, id: u32) -> Option<&mut PoseRecord> {
        self.find(id).map(|p| &mut p.pose)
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

    /// `ReleaseParticipant` (0x007F0790): the creature to release, if it was bound. It stays in the list, unbound and
    /// marked, so still frozen.
    pub fn release(&mut self, id: u32) -> Option<Released> {
        self.find(id).and_then(Participant::release)
    }

    /// Each chosen record released as `ReleaseParticipant`, in list order.
    fn release_each(&mut self, chosen: impl Fn(&Participant) -> bool) -> Vec<Released> {
        self.0
            .iter_mut()
            .filter(|p| chosen(p))
            .filter_map(Participant::release)
            .collect()
    }

    /// `ReleaseAllParticipants` (0x007F0870), in list order.
    pub fn release_all(&mut self, only_marked: bool) -> Vec<Released> {
        self.release_each(|p| !only_marked || p.marked)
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
        let Some(pos) = self.0.iter().position(|p| p.id == id) else {
            return (None, false);
        };
        let mut p = self.0.remove(pos);
        (p.release(), true)
    }

    /// `MakeLineCutscene`'s release for a StageAtCurrentLocation line (0x007F0960): every participant but the line's
    /// speaker and the conversation's player, each as `ReleaseParticipant`.
    pub fn release_others(&mut self, speaker: u32, player: u32) -> Vec<Released> {
        self.release_each(|p| p.id != speaker && p.id != player)
    }
}

/// A creature let go: whether its release gives its update back (a script's cut's actor, which nothing else holds; a
/// conversation's participant stays frozen while it is listed, so never).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Released {
    pub id: u32,
    pub froze: bool,
    /// The record's +0x10 as the release found it, for the restore before it (0x007F07D3); -1 for none.
    pub ambient: i32,
}

/// Records erased from the list: no longer participants, so no longer frozen.
pub fn erase(world: &mut World, erased: &[u32]) {
    for &id in erased {
        world.remove_frozen(id);
    }
}

/// `CutscenePlayer::BindObject` (0x007CF390): a cut's object bound through the player's conversation when it has one
/// (+0x23C): `BindParticipant` (0x007F1E90) lists it and, on its first bind only, ends its barks (`Clear(id, 0, 0)` at
/// 0x007F1EBA) and binds it ([`bind_effects`]); without one, `BindLookAt` (0x007F2460, at 0x007CF3B8) binds it every
/// time. Whether the bind froze it.
pub fn bind_object(
    world: &mut World,
    scripts: &mut dyn Scripts,
    participants: Option<&mut Participants>,
    object: u32,
) -> bool {
    if let Some(list) = participants {
        if !list.bind_participant(object) {
            return false;
        }
        world.bark_clears_mut().0.push(BarkClear::of(object, false));
    }
    bind_effects(world, scripts, object)
}

/// What binding an object does to the world (`Conversation::BindLookAt` 0x007F2460, as far as the world holds it): the
/// object made active (its class's `SetActive(1)`, slot 0x140 at 0x007F24B7) and shown (`SetVisible(1)`, slot 0x13C at
/// 0x007F24C5), whatever its class, its model's levels kept (`SaveLodState`); then, for a creature (its creature cast,
/// slot 0x10 at 0x007F24D5, not null), the module told EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86) at once, so its handler
/// runs before the clear (0x007F25A7), its movement controller turned off, and its commands cleared as
/// `ClearAllCommands(1, 0)` clears them (0x007F25F3 `push 0`, 0x007F25F5 `push 1`, 0x007F25F9 `call 0x0073c930`), so a
/// static command (a death's ExecuteEffect) stays; for a placeable (its cast, slot 0x24 at 0x007F24E0, not null) the
/// same clear (0x007F26C2). Held from its own update whatever it is. Whether it was frozen by this, for the release.
///
/// The activation and the show run inside the call over a game with the install's tables
/// ([`crate::conversation::Scripts::with_game`]): the effects resumed and applied again, and the activation's snap
/// (`CreatePhysicsController` 0x006B1ED0 in `CCCreature::SetActive`, its `SnapToGround(1)`) made against the host's
/// ground; the controller itself is destroyed again at 0x007F25EE.
///
/// Left:
/// - The creature's `AnimBase::StopAll` (0x00A5C900: the holder's slot 0x60, `GetAnimation`, at 0x007F2607, its slot
///   0x68 at 0x007F2614) and the placeable's model's `RemoveAllAnimationTrees` (0x0054D4A0: `GetModelObject` at
///   0x007F26A5, its slot 0x4C `AsAnimatable` at 0x007F26B1, that one's slot 0x60 at 0x007F26BA) act on the animation
///   player, which the app holds: the cut stops every clip of an actor's player and empties its clip set as it prepares
///   it (cutscene.rs, `ClipSet::cleared`). `StopAll` also makes the next animation 1 (+0x140 at 0x00A5C94A), which
///   `ClipSet::cleared` keeps as it was: `AnimBase::StopAll` is not ported.
/// - `HardStop`, the look-at's reset, `StopAllSounds`, the equip events 5 and 6, `SetCombatTrees(0)` and the
///   appearance's snapshot act on what the app holds too: the creature is told to the host as [`BoundForScene`]
///   (performer.rs `bound_to_cut`), the look-at is lookat.rs', the weapons the cut's.
pub fn bind_effects(world: &mut World, scripts: &mut dyn Scripts, object: u32) -> bool {
    // The class's `SetActive(1)` (slot 0x140, `CALL EDX` at 0x007F24B7: `CCCreature::SetActive` 0x006B5D90,
    // `CCPlaceable::SetActive` 0x0074F200 over `CCObject::SetActive` 0x00698CD0), then `SetVisible(1)` (slot 0x13C,
    // `CALL EDX` at 0x007F24C5) whatever the activation did with the scene: the bound object is drawn at once. No
    // frame's step is given (as `party::active_changed`).
    scripts.with_game(world, &mut |game| {
        crate::world::objects::script_commands::set_active(game, object, true);
        crate::world::objects::scene::set_visible(game, object, true, 0.0);
    });
    // `CCObject::SaveLodState` (CALL 0x006952A0 at 0x007F24C9), before the module is told.
    let model_level = world.get_model_lod_level(object);
    if let Some(m) = world.model_state_mut(object) {
        m.save_lod_state(model_level);
    }
    let kind = world.get(object).map(|o| o.kind);
    if kind == Some(ObjectType::Creature) {
        world.tell(BoundForScene { creature: object });
        enters_dialogue(world, scripts, object);
        // BindLookAt hard-stops the controller before disabling it (0x007F25BD). The drawn walker
        // stops in bound_to_cut. Clear the rules' last motion sample here too, since ReleaseLookAt
        // can recreate the physics controller and choose a placement search before another walk tick.
        world.set_moving(object, false);
        world.remove_move_direction(object);
        // A creature's movement controller is turned off after the event (`MOV byte ptr [ESI+0xAA5], 0` at 0x007F25BD),
        // so its `IsMoving` (0x00A630E0) answers false until the release.
        world.set_movement_enabled(object, false);
        world.destroy_physics_controller(object); // 0x007F25EE
    }
    // The creature's clear (CALL 0x0073C930 at 0x007F25F9), or the placeable's (at 0x007F26C2); an object of neither
    // class has none. For a creature, `BindLookAt` then raises `HandleEquipAnimationEvent(5)` (0x007F2645) and `(6)`
    // (0x007F264E) to sheathe both hands and reorder weapon trees, followed by `SetCombatTrees(0)` (0x007F2657) so
    // `ModelTree` moves back ahead of any combat or modal `BlendTree` (such as Shield Wall).
    if matches!(kind, Some(ObjectType::Creature | ObjectType::Placeable)) {
        scripts.with_game(world, &mut |game| {
            let tables = game.tables;
            game.world.clear_all_commands_hard(tables, object);
            if kind == Some(ObjectType::Creature) {
                if let Some(c) = game.world.creature_mut(object) {
                    crate::world::creature::drawn_weapons::equip_animation_event(c, 5);
                    crate::world::creature::drawn_weapons::equip_animation_event(c, 6);
                }
                crate::animation::body_trees::drain_tree_orders(game.world, tables, object);
                crate::animation::body_trees::set_combat_trees(game.world, tables, object, false);
            }
        });
    }
    world.insert_frozen(object)
}

/// A creature bound for a scene (`Conversation::BindLookAt` 0x007F2460, its creature branch), told to the host for what
/// the bind does to its body: `HardStop`, `StopAllSounds` (0x0069E590) and `SetCombatTrees(0)` (0x006A7F30). A line
/// cut's participant is bound on its first bind only (`BindParticipant` 0x007F1E90), so it is told once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct BoundForScene {
    pub creature: u32,
}

/// EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86) for a creature, told to the module from the creature and delivered at once
/// (`AIMaster::DeliverNow(creature, module, 10, event)`, the module's handler run inside the call): at a cut's bind of
/// it (`BindLookAt` 0x007F2460 at 0x007F25A7), and once for a line with no cut whose speaker is a creature (`ShowLine`
/// 0x0068E250; `crate::game_modes::staging::sends_enters_dialogue`).
pub fn enters_dialogue(world: &mut World, scripts: &mut dyn Scripts, object: u32) {
    let module = world.module();
    let event = crate::scripting::event_types::creature_enters_dialogue::participant(object, module);
    scripts.deliver_now(world, module, event);
}

/// What releasing a creature does, inside the call that lets it go (`ReleaseParticipant` 0x007F0790 calls
/// `ReleaseLookAtByObjectId` 0x007F2D50 at 0x007F0839, which jumps to `ReleaseLookAt` 0x007F2800 at 0x007F2D75): its
/// own update back where the bind took it, its looks built again from what it has equipped
/// (RebuildAppearanceFromEquipment, at 0x007F2881: the cut's worn-set dropped), and the rest of the release, core's
/// `release_look_at` through `scripts` (the placement, AMBIENT_CONTINUE or the pause, CREATURE_SPAWN_DEAD, the effect's
/// animation replayed). Answers each release's result; what it plays is told to the host
/// ([`crate::conversation::scene_objects::ReleasePlay`]), which cutscene.rs `settle` plays.
pub fn release_effects(
    world: &mut World,
    scripts: &mut dyn Scripts,
    released: &[Released],
) -> Vec<(u32, ReleaseShown)> {
    let mut shown = Vec::new();
    for r in released {
        // ReleaseParticipant (0x007F0790): the ambient restore first (0x007F07D3..0x007F0833), then
        // ReleaseLookAtByObjectId.
        restore_ambient(world, r.id, r.ambient);
        let_go(world, r);
        if let Some(s) = scripts.release_look_at(world, r.id) {
            shown.push((r.id, s));
        }
    }
    shown
}

/// [`release_effects`] without its ReleaseLookAt: a script cut's release runs core's `release_look_at` itself, in its
/// own order (cutscene.rs `finish`: before the end script).
pub fn let_go(world: &mut World, r: &Released) {
    if r.froze {
        world.remove_frozen(r.id);
    }
    if let Some(c) = world.creature_mut(r.id) {
        c.cut_worn = None;
    }
}
