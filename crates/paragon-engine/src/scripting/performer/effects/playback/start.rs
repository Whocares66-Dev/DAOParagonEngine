//! Starting a newly dominant effect pose.

use super::super::{Pose, PoseAccess, clips::load_chain};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::clips::TABLE_APPEARANCE_ROWS;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::animation::sync_align::SyncRequest;
use paragon_core::game::effects::animation::{TYPE_PARALYZE, effect_start_row};
use paragon_core::world::game::Data;

pub(super) fn start_pose(
    access: &mut PoseAccess,
    commands: &mut Commands,
    install: &paragon_assets::Index,
    data: &InstallData,
    entity: Entity,
    object: u32,
    holder: Entity,
    now: f32,
    replacing_paralysis: bool,
    top: (i32, i32, i32, u32, u32),
) {
    let (kind, animation, ability, partner, creator) = top;
    // ExecuteEffect (0x007AACFD) asks SkipToStateLoop about GetNextAnimation.
    // Also read creator's appearance from rules `ModelState` (`GetCreatureById(creatorId)->GetSyncTreeName`) so
    // offscreen/undrawn creators still lend their `OverrideTree`.
    let (animation, creator_appearance) = {
        let world = paragon_core::world::World::from_ecs(access.p0());
        let next = world.playing_rows(object).map_or(
            paragon_core::game::performing::PAUSE_ROW,
            paragon_core::animation::playing::PlayingRows::next,
        );
        let animation = effect_start_row(world, object, data, next).unwrap_or(animation);
        let creator_appearance = (creator != object)
            .then(|| world.model_state(creator).map(|m| m.appearance))
            .flatten();
        (animation, creator_appearance)
    };
    if replacing_paralysis {
        let mut p = access.p1();
        let Ok((_, _, _, mut player, ..)) = p.creatures.get_mut(entity) else {
            return;
        };
        player.resume_all();
        access.p3().set_paused(commands, holder, false); // 0x0069F590
    }
    // A replacement pose keeps the current command's cast counter. Native paralysis has no cast.
    if kind != TYPE_PARALYZE
        && let Ok(mut creature) = access.p3().creatures.get_mut(holder)
    {
        paragon_core::game::combat::ability::effect_shown(&mut creature.cast, ability, partner);
    }
    {
        let mut p = access.p1();
        let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
            return;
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
        let appearance = creator_appearance.or_else(|| {
            (creator != object)
                .then(|| p.bodies.get(p.objects.entity(creator)?).ok().map(|t| t.appearance))
                .flatten()
        });
        let lent = appearance
            .and_then(|row| data.m2da_string(TABLE_APPEARANCE_ROWS, "OverrideTree", row, ""))
            .filter(|name| !name.is_empty());
        if performer.borrowed != lent {
            let old = performer.borrowed.clone();
            performer.borrowed_clips.clear();
            performer.borrowed.clone_from(&lent);
            if let Some(mut rows) = p.rows.of_mut(entity) {
                if let Some(old_tree) = old.as_deref() {
                    rows.trees_mut()
                        .apply(paragon_core::animation::trees::REMOVE, old_tree, None);
                }
                if let Some(new_tree) = lent.as_deref() {
                    rows.trees_mut()
                        .apply(paragon_core::animation::trees::APPLY_FIRST, new_tree, None);
                }
                performer.clips.follow(rows.trees(), |set, row| {
                    crate::scripting::performer::clips::tree_file(install, set, row)
                });
            }
        }
    }
    // What the sub-action takes of the apply's flags (0x007AB169, 0x007AB252, 0x007AB2C7), so the removal
    // gives back only the rest; not the paralysis's branch, which reaches none of them.
    let repeat = kind != TYPE_PARALYZE && access.p1().loops(data, entity, animation);
    let immediate_sync = kind != TYPE_PARALYZE && access.p3().take_sync_flags(holder, kind, repeat);
    // The commands wait and go on after the pose.
    let shown_clip = {
        let mut p = access.p1();
        let Ok((_, _, mut performer, mut player, _, mut walker, mut graph, rest, tree, _)) =
            p.creatures.get_mut(entity)
        else {
            return;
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
            // No clip of the row: nothing is shown, but record the pose so `effect_poses` does not re-enter every frame.
            let Some((_, length)) = p
                .assets
                .load_row(install, &mut graph, rest, *tree, &mut performer, animation)
            else {
                performer.pose = Some(Pose { kind, ending: false });
                return;
            };
            load_chain(data, animation, |r| {
                // 0x007A4D5F
                p.assets.load_row(install, &mut graph, rest, *tree, &mut performer, r);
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
                return;
            };
            performer.pose = Some(Pose { kind, ending: false });
        }
        Some(length) => {
            // A clear queued by the apply preceded this play and must leave its placement alone.
            access
                .p3()
                .sync
                .0
                .retain(|r| *r != SyncRequest::ClearRootMotionFlags(object));
            // Sub-action 51's play of the row (`ExecuteEffect` 0x007AAC10, Game/CSSubActionHandler.cpp:4012-4048), or
            // `OnSyncEffectApplied` (0x006B9170:10323) `(1.0, -2.0, true)` when `dont_interpolate` carried `Taken::Clip`.
            commands.queue(move |world: &mut World| {
                rules::with_tables(world, |game| {
                    if immediate_sync {
                        paragon_core::animation::play::played(
                            game.world,
                            game.tables,
                            object,
                            animation,
                            1.0,
                            paragon_core::game::performing::BLEND_CODE_FIFTH,
                            true,
                        );
                    } else {
                        paragon_core::game::effects::animation::effect_first_tick(
                            game.world,
                            game.tables,
                            object,
                            kind,
                            animation,
                        );
                    }
                });
            });
            let mut p = access.p1();
            let Ok((_, _, mut performer, ..)) = p.creatures.get_mut(entity) else {
                return;
            };
            performer.pose = Some(Pose { kind, ending: false });
            debug!("{now:.2} s: object {object} shows effect {kind}: row {animation} ({length:.2} s)");
        }
    }
}
