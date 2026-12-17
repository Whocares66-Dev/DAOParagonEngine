//! An object given back by a scene: what a conversation's line cut, or a script's cut, does as it lets a creature or a
//! placeable go (`Conversation::ReleaseObjectFromScene` 0x007F2800, the undoing of `BindObjectForScene` 0x007F2460,
//! which is [`crate::conversation::participants::bind_effects`]).
//!
//! In order, for a creature: its level of detail put back; placed again (a party member at a safe place near where it
//! stands, any other on the ground under it); handed back to its ambient behaviour (`AMBIENT_CONTINUE` delivered at
//! once, [`send_ambient_continue`]) where its ambient system is enabled and it is not in the party pool, else put in
//! its pause; its movement controller on again; its timer set to now; a spawn-dead creature laid down and its effect's
//! animation played again. A placeable has its timer set and is snapped to the state it holds. What it plays is handed
//! to the host ([`ReleaseShown`]).
//!
//! Before that, a participant a line's cut had bound with an ambient pattern has its ambient behaviour restored
//! ([`restore_ambient`], `Conversation::ReleaseParticipant` 0x007F0790).

use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::frame;
use crate::game::Game;
use crate::game::effects::{animation, death};
use crate::game::party::{membership, player};
use crate::math::Vec3;
use crate::scripting::event_types::ambient_continue;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::objects::placeable::snap_to_current_state;
use crate::world::objects::script_commands::GET_SAFE_LOCATION_RADIUS;
use crate::world::placement;
use crate::world::state::object::ObjectType;

/// `Conversation::SendAmbientContinue` (0x007F26F0): the creature is told its ambient behaviour may go on, event 0x402
/// with itself as target, creator and object 0, at the end of a conversation or a staged scene (`ReleaseLookAt`
/// 0x007F2800). The exe delivers it at once (`AIMaster::DeliverNow`, 0x007F27A4, which processes it before it returns,
/// 0x0064ADD0): the creature's ambient handler runs inside the call, before the slot 0x15C call that follows (a
/// creature without ENABLED is put back on pause, DAOLib AI.md).
///
/// That call (0x007F27B3) is the creature's own update, `CCCreature::Update` 0x006BE4B0 (slot 0x15C of the creature,
/// the one the world pass runs; `ReleaseLookAt` sends this to creatures only), out of the pass's order
/// ([`crate::frame::update_out_of_turn`]): where the release is a conversation's end (`~Conversation` 0x007F0F50 has
/// set +0x94, so the creature is no longer a participant) it runs with all the time the conversation held the creature,
/// before `ReleaseLookAt` sets the timer again (0x007F2B0B); where the creature is still a participant (a release
/// between two lines) it returns at its head.
///
/// Left out: the returns with no application or no AIMaster (0x007F2729, 0x007F2737), which a running game always has.
/// The update is not run inside this call but at the head of the next world pass, whose hosts hold its parts.
pub fn send_ambient_continue(game: &mut Game<'_>, creature: u32) {
    if creature == OBJECT_INVALID {
        return;
    }
    let event = ambient_continue::event(creature, creature);
    crate::scripting::delivery::run_event_script(game, creature, event);
    frame::update_out_of_turn(game.world, creature); // CALL EDX at 0x007F27B3
}

/// `AMBIENT_SYSTEM_STATE`, the engine's well-known variable 1 (`ScriptVariableNames::RegisterWellKnown` 0x004E85C0, at
/// 0x004E85F2, registers it with key 1; `ReleaseLookAt` reads key {0, 1} at 0x007F297D), and its ENABLED bit (`test al,
/// 1` at 0x007F298A).
pub(super) const AMBIENT_SYSTEM_STATE: &str = "AMBIENT_SYSTEM_STATE";
pub(super) const AMBIENT_ENABLED: i32 = 0x01;
/// `AMBIENT_ANIM_PATTERN`, well-known variable 3 (`ReleaseParticipant` 0x007F0790 writes key {0, 3} at 0x007F0820).
pub(super) const AMBIENT_ANIM_PATTERN: &str = "AMBIENT_ANIM_PATTERN";

/// The ambient restore of `Conversation::ReleaseParticipant` (0x007F0790, 0x007F07D3..0x007F0833), run before the
/// release when the participant record's +0x10 (`ambient`: the cut actor's CutsceneActorAmbientAnim, written by
/// `UpdatePoseTransition` 0x007CE490, -1 where none) is above 0: the creature's AMBIENT_SYSTEM_STATE gets ENABLED (read
/// as `GetLocalInt` key {0, 1}, 0 where unset, set back with the bit or-ed in) and its AMBIENT_ANIM_PATTERN is that
/// value (key {0, 3}). Answers whether it restored; it does nothing for an object the world lacks (`GetGameObjectById`
/// null, 0x007F07C4) or one that is not a creature (its creature cast, slot 0x10 at 0x007F07CD, null: JZ at
/// 0x007F07D1), whose variables are the creature's (+0x2E0).
pub fn restore_ambient(world: &mut World, creature: u32, ambient: i32) -> bool {
    if ambient <= 0 {
        return false;
    }
    if !crate::game::combat::is_creature(world, creature) {
        return false;
    }
    let Some(s) = world.script_state_mut(creature) else {
        return false;
    };
    let state = s.locals.ints.get(AMBIENT_SYSTEM_STATE).copied().unwrap_or(0) | AMBIENT_ENABLED;
    s.locals.ints.insert(AMBIENT_SYSTEM_STATE.into(), state);
    s.locals.ints.insert(AMBIENT_ANIM_PATTERN.into(), ambient);
    true
}

/// What `Conversation::ReleaseLookAt` (0x007F2800) plays on a creature it lets go, for the host to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseShown {
    /// The pause made the creature's current animation at blend 2.5 (`AnimBase::SetCurrentAnimation(1, 1.0,
    /// [0x00B03B08], 0.0, "", "", loop 1)`, 0x007F29E0..0x007F2A10), where the creature was not handed to its ambient
    /// behaviour. Either way the current animation is then applied again (`ReapplyCurrentAnimation` 0x00A5FDA0).
    pub pause: bool,
    /// The row `ReplayEffectAnimation` (0x006964D0, at 0x007F2B22) then plays at once, if any.
    pub replay: Option<i32>,
}

/// `Conversation::ReleaseLookAt` (0x007F2800): `CCObject::RestoreLodState` (0x006952C0) for any object, then the
/// release of a creature (slot 0x10's cast) or a placeable (slot 0x24's, 0x007F2850); any other object has nothing more
/// (0x007F285C).
///
/// A placeable (0x007F2B2E..0x007F2B57) has its `ObjectTimer` set to now (0x007F2B50) and is snapped to the state it
/// holds (`CCPlaceable::SnapToCurrentState` 0x0074FBC0,
/// [`crate::world::objects::placeable::snap_to_current_state`]); it answers none. Left to the host: its
/// animation's slot 0x68 and its model put at its place and facing (0x007F2A71..0x007F2A8A), which act on the drawn
/// model.
///
/// A creature, as far as the world holds it (the look-at, the light subset and the appearance's rebuild at 0x007F2881
/// are the host's; a creature with no `AnimBase`, 0x007F2871, would skip the placing and the ambient choice, and every
/// creature the world holds has one):
/// - With a controlled creature's area (0x005D6B30 at 0x007F288C): a party-pool member (`CCParty::IsInPartyPool`
///   0x006316F0) is put at `CCArea::GetSafeLocation(its place, 20.0 [0x00AE72FC], its mover, reachable 1, &out, snap 1,
///   creatureCheck 0, 0.0)` (0x007F28B8..0x007F2902), and left where it stands when none is found (`cmp eax, 1`); any
///   other is put on the ground under its own place (`CCCreature::SnapToGround` 0x006A5DE0 from its own +0x120..+0x128,
///   whose guard against a far ground compares with the ground cached under that same place, `RefreshGroundCache`
///   0x006954C0, so it does not bite here; nothing for a creature in no area of its own, its slot 0xA0 `GetArea`
///   0x00695CD0, the JZ at 0x006A5E1F). Both through `SetPosition(p, 0)` (0x00695540), whose snap does nothing: the
///   bind destroyed the creature's physics controller ([`placement::has_controller`]), and it is not yet made again.
/// - The ambient choice (0x007F294D..0x007F2A35): a creature whose AMBIENT_SYSTEM_STATE has ENABLED and which is not in
///   the party pool is sent AMBIENT_CONTINUE (`SendAmbientContinue` 0x007F26F0); any other has the pause made current
///   ([`ReleaseShown::pause`]). The pool test is skipped with no party (`GetParty` null, 0x007F298E), which a game
///   always has.
/// - The movement controller on again (0x007F2A9D) and the physics controller made again (`CreatePhysicsController`
///   0x006B1ED0 at 0x007F2B00), with its snap: forced outside the loading mode, so a creature left where it is not safe
///   is moved to the nearest place that is ([`crate::world::placement::snap_placement_forced`]).
/// - The creature's `ObjectTimer` set to now (`ObjectTimer::Update` 0x006FA1D0 at 0x007F2B0B,
///   [`crate::world::World::update_object_timer`]): the time it was held is not handed to its next update
///   in the pass (the update `SendAmbientContinue` calls has read it first, for the creature sent AMBIENT_CONTINUE).
/// - `ApplySpawnDead` (0x006BF710, at 0x007F2B12), then `ReplayEffectAnimation` with its answer (0x007F2B22).
///
/// What it plays is told to the host, a [`ReleasePlay`] with `current`, the creature's row before the release where the
/// caller knows it (the row `ReapplyCurrentAnimation` 0x00A5FDA0 applies again when the pause was not made current).
pub fn release_look_at(game: &mut Game<'_>, creature: u32, current: Option<i32>) -> Option<ReleaseShown> {
    // `CCObject::RestoreLodState` first, for any object (0x007F2839, before the creature test).
    game.world.restore_lod_state(creature);
    if game.world.get(creature)?.kind == ObjectType::Placeable {
        game.world.update_object_timer(creature); // 0x007F2B50
        snap_to_current_state(game, creature); // 0x007F2B57
        return None;
    }
    game.world.get(creature).filter(|o| o.kind == ObjectType::Creature)?;
    let (place, state) = (
        game.world.place(creature)?.position,
        game.world
            .script_state(creature)?
            .locals
            .ints
            .get(AMBIENT_SYSTEM_STATE)
            .copied()
            .unwrap_or(0),
    );
    let Vec3 { x, y, z } = place;
    let pooled = membership::in_pool(game.world, creature);
    let area = player::controlled_area(game.world);
    if game.world.get(area).is_some() {
        let to = if pooled {
            let probe = placement::safe_probe(game.world, game.tables, creature, false);
            let ask = SafeLocationAsk {
                min_radius: 0.0,
                max_radius: GET_SAFE_LOCATION_RADIUS,
                reachable: true,
                snap: true,
            };
            match game
                .tables
                .get_safe_location(game.world.area_grids().get(area), place, ask, &probe)
            {
                Some(placement::SafeSearch::Found(spot)) => Some(spot),
                _ => None,
            }
        } else if game.world.area(creature).is_some() {
            Some(Vec3::new(x, y, game.tables.ground_height(place).unwrap_or(z)))
        } else {
            // SnapToGround leaves the place as it is for a creature in no area of its own (its slot 0xA0 `GetArea`
            // 0x00695CD0, the JZ at 0x006A5E1F): SetPosition then finds it unmoved.
            None
        };
        if let Some(to) = to {
            placement::set_position(game.world, game.tables, creature, to, false);
        }
    }
    let ambient = state & AMBIENT_ENABLED != 0 && !pooled;
    if ambient {
        send_ambient_continue(game, creature);
    }
    // A cut remembers the row from before binding. For a dialogue participant read it off the body
    // now, before ReplayEffectAnimation can replace it (0x007F2B22).
    let current = current.or_else(|| game.world.playing(creature));
    if let Some(e) = game.world.entity_of(creature)
        && let Some(mut rows) = game
            .world
            .ecs_mut()
            .get_mut::<crate::animation::playing::PlayingRows>(e)
    {
        if !ambient {
            rows.play(crate::animation::playing::PAUSE, Some(game.tables)); // 0x007F29E0
        }
        let row = if ambient {
            current.unwrap_or_else(|| rows.current())
        } else {
            rows.current()
        };
        rows.reapply(row, Some(game.tables));
        // ReapplyCurrentAnimation's final argument starts the row's root motion at the new placement.
        if row != crate::animation::playing::MOVEMENT_TREE
            && game.tables.has_animation(game.world, creature, row) != Some(false)
        {
            let clip = game.tables.row_root_clip(game.world, creature, row);
            crate::animation::play::begin_root_motion(game.world, creature, row, clip, 1.0);
        }
    }
    // The movement controller is on again (`MOV byte ptr [ESI+0xAA5], 1` at 0x007F2A9D), after the placing above, which
    // found no physics controller to snap, and stopped hard (`MovementController::HardStop` 0x00A63AF0, the host's).
    game.world.set_movement_enabled(creature, true);
    game.world
        .tell(crate::world::state::movement_controller::HardStopped { creature });
    if let Some(look) = game.world.look_at(creature) {
        look.release_from_scene();
    }
    // The physics controller made again (`CreatePhysicsController(-1, -1)`, CALL 0x006B1ED0 at 0x007F2B00), after the
    // look-at's resets the host makes: the bind destroyed it (0x007F25EE).
    let tables = game.tables;
    game.world.create_physics_controller(tables, creature);
    // `ObjectTimer::Update` on the creature's timer (+0x2B8, 0x007F2B0B), just before `ApplySpawnDead`: its next update
    // counts from the release, not from before it was held.
    game.world.update_object_timer(creature);
    let play_pause = death::spawn_dead(game, creature);
    let replay = animation::replay_effect_animation(game.world, game.tables, creature, play_pause)
        .and_then(|row| crate::animation::play::played(game.world, game.tables, creature, row, 1.0, -1.0, true));
    let shown = ReleaseShown {
        pause: !ambient,
        replay: replay.map(|played| played.row),
    };
    game.world.tell(ReleasePlay {
        creature,
        shown,
        current,
    });
    Some(shown)
}

/// What a release of a creature from a scene ([`release_look_at`], inside the call that lets it go) asks its model to
/// play, told to the host ([`crate::world::World::tell`]) for its body, in the order of the releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct ReleasePlay {
    /// The creature let go.
    pub creature: u32,
    /// What the release plays on it.
    pub shown: ReleaseShown,
    /// Its row before the release, where the caller knows it.
    pub current: Option<i32>,
}
