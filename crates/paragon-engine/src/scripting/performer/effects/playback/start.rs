//! Starting a newly dominant effect pose.

use super::super::{
    Pose, PoseAccess,
    clips::{load_chain, pose_clip},
};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::clips::TABLE_APPEARANCE_ROWS;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::animation::sync_align::SyncRequest;
use paragon_core::animation::trees::NO_TREES;
use paragon_core::game::effects::animation::{PoseClip, TYPE_PARALYZE, pose_start_row};
use paragon_core::world::game::Data;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::{Object, ObjectType};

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
    // The commands wait and go on after the pose; the clip of the effect, for its impacts.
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
            let Some((_, length)) = p
                .assets
                .load_row(install, graph, rest, *tree, &mut performer, animation)
            else {
                return Some(());
            };
            load_chain(data, animation, |r| {
                // 0x007A4D5F
                p.assets.load_row(install, graph, rest, *tree, &mut performer, r);
            });
            Some(length)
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
        Some(length) => {
            // A clear queued by the apply preceded this play and must leave its placement alone.
            access
                .p3()
                .sync
                .0
                .retain(|r| *r != SyncRequest::ClearRootMotionFlags(object));
            // Sub-action 51's play of the row (`ExecuteEffect` 0x007AAC10, Game/CSSubActionHandler.cpp:4012-4048):
            // core's, through the creature's one play, placed where the effect is (0x007A7290).
            commands.queue(move |world: &mut World| {
                rules::with_tables(world, |game| {
                    paragon_core::game::effects::animation::effect_first_tick(
                        game.world,
                        game.tables,
                        object,
                        kind,
                        animation,
                    );
                });
            });
            let mut p = access.p1();
            let Ok((_, _, mut performer, .., tree, _)) = p.creatures.get_mut(entity) else {
                return None;
            };
            let clip = pose_clip(install, *tree, &performer, animation, length, repeat, now);
            performer.pose = Some(Pose {
                kind,
                row: animation,
                step_end: (!repeat).then_some(now + length),
                ending: None,
                clip,
            });
            debug!("{now:.2} s: object {object} shows effect {kind}: row {animation} ({length:.2} s)");
        }
    }
    Some(())
}
