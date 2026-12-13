//! Starting a newly dominant effect pose.

use super::super::{
    Pose, PoseAccess, clip_step_seconds,
    clips::{load_chain_lengths, pose_clip},
    start_motion,
    sync::SyncPose,
};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{
    BLEND, TRANSITION_BLEND,
    clips::{TABLE_APPEARANCE_ROWS, load_row},
};
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::animation::sync_align::SyncRequest;
use paragon_core::animation::trees::NO_TREES;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::effects::animation::{EFFECT_KNOCKDOWN, PoseClip, TYPE_PARALYZE, pose_start_row};
use paragon_core::world::game::Data;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use std::collections::HashMap;
use std::time::Duration;

fn effects_flags_of(object: Option<&Object>, model: Option<&ModelState>, effects: &Effects, data: &InstallData) -> i32 {
    let Some(object) = object.filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module)) else {
        return 0;
    };
    let default_flags = (object.kind == ObjectType::Creature)
        .then(|| {
            model.and_then(|m| data.m2da_int(paragon_core::TABLE_APPEARANCE, "DefaultEffectFlags", m.appearance, ""))
        })
        .flatten()
        .unwrap_or(0);
    effects.valid().fold(default_flags, |flags, e| flags | e.flags)
}

fn killer_rows_of(access: &mut PoseAccess, holder: Entity) -> Option<(i32, i32)> {
    const TYPE_DEATH: i32 = 7;
    let world = access.p0();
    let own = world.get::<CreatureData>(holder)?;
    let effects = world.get::<Effects>(holder)?;
    let objects = world.resource::<Objects>();
    let killer = effects
        .with_invalid()
        .iter()
        .find(|e| e.kind == TYPE_DEATH)
        .and_then(|e| objects.entity(e.creator))
        .and_then(|entity| world.get::<CreatureData>(entity));
    Some((
        paragon_core::animation::get_deathblow_attack_animation_id(own.combat.weapon_set()),
        killer.map_or(0, |k| {
            paragon_core::animation::get_killer_death_animation(k.combat.weapon_set())
        }),
    ))
}

/// The fade into an effect's pose as it begins: a knockdown's fall at 3.0 (seen in play, Eluvian's animation.played:
/// 148 at blend 3.0), the rest at the commands' 2.5 (a stun's dazed loop was seen at -2.0, a fifth of its step: not
/// done).
fn start_blend(kind: i32) -> Duration {
    if kind == EFFECT_KNOCKDOWN {
        TRANSITION_BLEND
    } else {
        BLEND
    }
}

pub(super) fn start_pose(
    access: &mut PoseAccess,
    commands: &mut Commands,
    install: &paragon_assets::Index,
    data: &InstallData,
    entity: Entity,
    object: u32,
    holder: Entity,
    now: f32,
    playing_row: i32,
    replacing_paralysis: bool,
    top: (i32, i32, i32, u32, u32),
    lengths: &mut HashMap<i32, i32>,
) -> Option<()> {
    let (kind, animation, ability, partner, creator) = top;
    // The row sub-action 51 starts with: through SkipToStateLoop from the row shown now where the effect's
    // flag 0 is 0 (0x007AACFD).
    let animation = {
        let world = access.p0();
        let object_data = world.get::<Object>(holder);
        let model = world.get::<ModelState>(holder);
        let trees = object_data
            .zip(model)
            .map(|_| world.get::<PlayingRows>(holder).map_or(&*NO_TREES, PlayingRows::trees));
        world
            .get::<Effects>(holder)
            .and_then(|effects| {
                pose_start_row(
                    effects,
                    data,
                    playing_row,
                    |row| paragon_core::animation::body_animation_loops(data, trees, row),
                    || effects_flags_of(object_data, model, effects, data),
                )
            })
            .unwrap_or(animation)
    };
    if replacing_paralysis {
        let mut p = access.p1();
        let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
            return None;
        };
        player.resume_all();
        access.p3().set_paused(commands, holder, false); // 0x0069F590
    }
    // A replacement pose keeps the current command's cast counter. Native paralysis has no cast.
    if kind != TYPE_PARALYZE
        && ability != 0
        && let Ok(mut creature) = access.p3().creatures.get_mut(holder)
    {
        creature.cast.ability = ability;
        creature.cast.target = partner;
    }
    {
        let mut p = access.p1();
        let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
            return None;
        };
        performer.pose = None;
        // The effect's creator, another creature, lends its override tree: sub-action 51 (`ExecuteEffect`
        // 0x007AAC10, a creature other than the holder, once per effect: the effect's flag 1) and
        // `CCCreature::vfunction29` 0x006B9170 answer the name with `GetSyncTreeName` (0x006A51C0: the
        // appearance record's OverrideTree 0xD56E6E09 at +0x60 of the cache entry
        // `AppearanceCache::AppearanceEntry` 0x007483E0) and `ApplyAnimationTree` (0x006B5B30) kind 1 loads
        // it into this creature's trees at position
        // 0. Only a tree lent by the apply whose flag 1 no sub-action took is released by the effect's
        //    removal (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, above); one the sub-action took
        //    stays lent until another pose lends another.
        let lent = (creator != object)
            .then(|| {
                p.bodies
                    .get(p.objects.entity(creator)?)
                    .ok()
                    .and_then(|t| data.m2da_string(TABLE_APPEARANCE_ROWS, "OverrideTree", t.appearance, ""))
            })
            .flatten()
            .filter(|name| !name.is_empty());
        if performer.borrowed != lent {
            performer.borrowed_clips.clear();
            performer.borrowed = lent;
        }
    }
    // What the sub-action takes of the apply's flags (0x007AB169, 0x007AB252, 0x007AB2C7), so the removal
    // gives back only the rest; not the paralysis's branch, which reaches none of them.
    let repeat = kind != TYPE_PARALYZE && access.p1().loops(data, entity, animation);
    if kind != TYPE_PARALYZE {
        access.p3().take_sync_flags(holder, kind, repeat);
    }
    // The killer's rows the one-shot's step adds (`AnimationStepLength` 0x006957A0), as the world has them
    // now.
    let killer = killer_rows_of(access, holder);
    // The commands wait and go on after the pose; the clip of the effect and its step.
    let shown_clip = {
        let mut p = access.p1();
        let Ok((_, _, mut performer, mut player, _, mut walker, graph, rest, tree, _)) = p.creatures.get_mut(entity)
        else {
            return None;
        };
        walker.stop_movement(true);
        walker.stop_pending = false;
        walker.speed = 0.0;
        walker.running = false;
        walker.turning = None;
        if kind == TYPE_PARALYZE {
            player.pause_all();
            None
        } else {
            // No clip of the row: nothing is shown.
            let Some((node, length)) = load_row(
                install,
                &mut p.graphs,
                &mut p.clip_assets,
                graph,
                rest,
                *tree,
                &mut performer,
                animation,
            ) else {
                return Some(());
            };
            load_chain_lengths(lengths, data, animation, |r| {
                // 0x007A4D5F
                load_row(
                    install,
                    &mut p.graphs,
                    &mut p.clip_assets,
                    graph,
                    rest,
                    *tree,
                    &mut performer,
                    r,
                )
                .map(|c| c.1)
            });
            let step_seconds = clip_step_seconds(
                // 0x007A72E8
                install,
                data,
                *tree,
                p.rows.of(entity).map_or(
                    &paragon_core::animation::trees::NO_TREES,
                    paragon_core::animation::playing::PlayingRows::trees,
                ),
                &performer,
                killer,
                animation,
                lengths,
            );
            Some((node, length, step_seconds))
        }
    };
    match shown_clip {
        None => {
            // SetAnimationPaused also disables the look-at (`LookAt::Disable` 0x006C9E60 from 0x0069F590):
            // its mode goes to returning, and the creature's look-at byte (+0x76C, SetLookAtEnabled's) is
            // left as it was.
            access.p3().set_paused(commands, holder, true);
            let mut p = access.p1();
            let Ok(mut performer) = p.creatures.get_mut(entity).map(|(_, _, performer, ..)| performer) else {
                return None;
            };
            performer.pose = Some(Pose {
                kind,
                row: 0,
                step_end: None,
                ending: None,
                clip: PoseClip::default(),
            });
        }
        Some((node, length, step_seconds)) => {
            // A one-shot's holder is placed by its partner as the clip begins (sub-action 51's 0x007A7290,
            // its effect's int 3 and flag 0 both 0; DAOLib dev/ANIMATION.md, "Sync abilities"): its
            // partner's facing is the root motion's target yaw (0x00695750), and its place is the
            // root-motion object's target (0x00695720: AnimBase+0x80, +0x50, with its flag +0x68), which
            // the update 0x00A65ED0 (from CCCreature 0x006A3150) lerps to over `ApplyAnimationPlacement`'s
            // end time for a clip holding a gob track (field 4008, 0x00A38F20): the knockdown's fall has
            // one, so the victim is pushed (a Glyph of Repulsion's 3 m, the clip's 2.65 m more) through the
            // movement controller, as a creature is moved, where a wall stops it (#402; #298's "no
            // knockdown clip has one" missed the entry clip). Shown as sub-action 51 shows it: a sync
            // effect binds its holder to its partner (0x007AB181-0x007AB186), and the placement's record
            // side (0x007A6DA0) is made.
            let (placed_play, sync) = {
                let world = rules::rules(access.p0());
                let effect = world
                    .effects(object)
                    .and_then(|effects| effects.valid().find(|e| e.kind == kind));
                let placed = effect
                    .filter(|_| !repeat)
                    .and_then(|e| paragon_core::game::sync::play_effect_one_shot_placed(world, data, object, e));
                (placed, effect.map(|e| SyncPose::of(world, data, object, e, repeat)))
            };
            let mut rules = access.p3();
            if let Some(sync) = sync {
                sync.apply(commands, &mut rules.align, holder, object);
            }
            // A clear queued by the apply preceded this play and must leave its placement alone.
            rules.sync.0.retain(|r| *r != SyncRequest::ClearRootMotionFlags(object));
            let placed = placed_play.and_then(|p| p.placement);
            // A clip played placed (`PlayClipTimed` 0x007A4D50, at 0x007A4D83) is played at blend 3.0 when
            // its record's share is 0.01 or more and at -1.0, no fade in, below it (a grab's 0.001): the
            // share decides, not the effect's kind, nor whether the record placed its holder.
            let blend = match placed_play {
                Some(p) if p.fades => TRANSITION_BLEND,
                Some(_) => Duration::ZERO,
                None => start_blend(kind),
            };
            let mut p = access.p1();
            let Ok((_, _, mut performer, mut player, mut transitions, walker, _, _, tree, at)) =
                p.creatures.get_mut(entity)
            else {
                return None;
            };
            let mut recorded = p.rows.of_mut(entity)?;
            let play = transitions.play(&mut recorded, &mut player, animation, node, blend);
            if repeat {
                play.repeat();
            }
            // The partner's facing is not turned to at once: `SetRootMotionTargetYaw` (0x00695750, called
            // from the sub-action 0x007A7290) only stores it as the root motion's target yaw with its ease
            // flag (AnimBase +0xE0 and +0xE9, at 0x00695763); it does not call
            // `MovementController::SetDesiredFacing` (0x00A638B0). `RootMotion::Update` (0x00A65ED0) eases
            // the creature's yaw to it over the clip's end time. That is `start_motion`'s `placed` below
            // (the lerp's yaw), which runs for a clip holding a gob track, as the update does; a clip
            // without one never turns the creature.
            commands.queue(start_motion(
                entity,
                install,
                tree,
                &performer,
                animation,
                step_seconds,
                at.translation,
                walker.orientation,
                placed,
            ));
            performer.pose = Some(Pose {
                kind,
                row: animation,
                step_end: (!repeat).then_some(now + length),
                ending: None,
                clip: pose_clip(install, *tree, &performer, animation, length, repeat, now),
            });
            debug!("{now:.2} s: object {object} shows effect {kind}: row {animation} ({length:.2} s)");
        }
    }
    Some(())
}
