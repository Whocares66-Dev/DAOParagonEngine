//! Per-frame effect pose playback in drawing order.

mod start;

use super::{Pose, PoseAccess, sync::release_pose};
use crate::scripting::install_data::InstallData;
use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use paragon_core::game::effects::animation::{TYPE_PARALYZE, top_pose};
use paragon_core::game::effects::sync_pair::Released;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

/// The effects' poses (lib-agent-2, cbt-kd, sub-action 51), read each tick from the creature's effects and its
/// execute-effect command. Each tick the creature shows the animation of its top-priority effect: a loop (stun, spell
/// sleep: dazed) or a one-shot whose TransitionTo follows (a knockdown: talent_chargereaction 148, 1.37 s, then the
/// loop 151 while the effect stands); paralysis shows no clip, the animation paused where it is and resumed at removal.
/// When the effect is gone the engine plays TransitionTo of the clip shown (and once more if that is a loop), the pause
/// where there is none: a knockdown 151 to the getup 152 (2.13 s), a stun or a slip to the pause, crossfaded over a
/// fifth of its length. While the pose lasts the creature's commands wait (their host state is dropped, so a move or an
/// attack begins again after it); the effects' rules are not touched. A creature whose trees lack the row shows
/// nothing. The exe's calls it follows: the release of the lent tree by `ApplyAnimationTree` kind 2 (0x006B93B1), whose
/// replay plays at blend -2.0 (0x006B5C70); a one-shot's timing by `AnimationStepLength` (0x007A4D5F) in
/// `PlayClipTimed`, which the effect's sub-action reaches from `PlayEffectOneShotPlaced` (0x007A72E8).
///
/// Animation marks are handled in the client pass, before effects can expire here.
pub(in crate::scripting) fn effect_poses(
    install: Option<Res<crate::world::level::Install>>,
    clock: Option<Res<WorldClock>>,
    table: Option<Res<Objects>>,
    If((mut cursor, removed)): If<(Local<MessageCursor<Released>>, Res<Messages<Released>>)>,
    mut commands: Commands,
    mut creatures: Local<Vec<(Entity, u32)>>,
    If(mut access): If<PoseAccess>,
) {
    let (Some(install), Some(clock), Some(table)) = (install, clock, table) else {
        return;
    };
    let install = &install.0;
    // A removal for a holder with no drawing is discarded once read.
    let first_unread = cursor.clone();
    let has_releases = !first_unread.is_empty(&removed);
    cursor.clear(&removed);
    let world_runs = paragon_core::world::World::from_ecs(access.p0()).world_runs();
    if !world_runs && !has_releases {
        return;
    }
    let data = InstallData::new(install, None);
    creatures.clear();
    {
        let p = access.p1();
        for (entity, draws, ..) in &p.creatures {
            if let Some(object) = draws.id_in(&p.ids) {
                creatures.push((entity, object));
            }
        }
    }
    for &(entity, object) in &*creatures {
        let Some(holder) = table.entity(object) else { continue };
        if has_releases
            && release_pose(
                &mut access,
                &mut commands,
                install,
                &data,
                entity,
                object,
                first_unread.clone().read(&removed),
            )
            .is_none()
        {
            continue;
        }
        if !world_runs {
            continue;
        }
        // The update's own 32 for a standing effect and the death's hold are the creature's update's
        // (`paragon_core::game::effects::animation::pending_effect`, in the world pass), and a 32 in front is begun by
        // its step ([`begin_effect_command`]).
        let (executing, exiting) = {
            let rules = access.p3();
            let orders = rules.orders.get(holder).ok().filter(|orders| {
                orders
                    .current
                    .as_ref()
                    .is_some_and(|cmd| cmd.kind == paragon_core::game::commands::EXECUTE_EFFECT)
            });
            let exiting = orders
                .and_then(|orders| orders.sub_actions.kept_effect())
                .and_then(|step| {
                    step.data
                        .is_flag_set(0)
                        .then(|| step.data.ints().first().copied().unwrap_or_default())
                });
            (orders.is_some_and(|o| !o.sub_actions.is_empty()), exiting)
        };
        let shown = access
            .p1()
            .creatures
            .get(entity)
            .ok()
            .and_then(|(_, _, performer, ..)| performer.pose.as_ref())
            .map(|p| (p.kind, p.ending));
        if shown.is_none() && !executing {
            continue;
        }
        let world = paragon_core::world::World::from_ecs(access.p0());
        let dead = world.creature_dead(object);
        // An ended 32 resumes the body here and the rules-side animation in command completion.
        // A creature that died during the pose must also release its rules-side pause here.
        if dead || !executing {
            let mut p = access.p1();
            let Ok((_, _, mut performer, mut player, ..)) = p.creatures.get_mut(entity) else {
                continue;
            };
            if performer.pose.take().is_some_and(|p| p.kind == TYPE_PARALYZE) {
                player.resume_all();
                if dead {
                    access.p3().set_paused(&mut commands, holder, false); // 0x0069F590
                }
            }
            continue;
        }
        if world.playing(object).is_none() {
            continue;
        }
        // The command plays its own exit. Release a paralyzed body once at the transition.
        if let Some(kind) = exiting {
            if shown != Some((kind, true))
                && let Ok((_, _, mut performer, mut player, ..)) = access.p1().creatures.get_mut(entity)
            {
                if kind == TYPE_PARALYZE {
                    player.resume_all();
                }
                performer.pose = Some(Pose { kind, ending: true });
            }
            continue;
        }
        // Done can hand a one-shot on to its loop without starting a new effect.
        let top = access
            .p3()
            .effects
            .get(holder)
            .ok()
            .and_then(|effects| top_pose(&effects.0));
        match top {
            Some(top) if shown != Some((top.0, false)) => start::start_pose(
                &mut access,
                &mut commands,
                install,
                &data,
                entity,
                object,
                holder,
                clock.now as f32,
                shown.is_some_and(|p| p.0 == TYPE_PARALYZE),
                top,
            ),
            // The paralysis still stands. The exe's pause is the animation's time scale (`AnimBase::SetAnimationPaused`
            // 0x00A5D820), which holds whatever the body plays afterwards: the row `ExecuteEffect` (0x007AAC10) plays
            // right after it pauses, and the model built anew for a creature drawn again. A Bevy player pauses only
            // the animations it has when asked, so those begun since stand still from here, while the rules hold the
            // creature paused.
            Some((TYPE_PARALYZE, ..)) if access.p3().animation_paused(holder) => {
                if let Ok((_, _, _, mut player, ..)) = access.p1().creatures.get_mut(entity) {
                    hold_paused(&mut player);
                }
            }
            _ => {}
        }
    }
}

/// Every animation of a body paused, the player written only where one of them still runs.
fn hold_paused(player: &mut Mut<AnimationPlayer>) {
    if player.playing_animations().any(|(_, active)| !active.is_paused()) {
        player.pause_all();
    }
}

#[cfg(test)]
mod tests {
    use super::hold_paused;
    use bevy::prelude::*;

    /// While a paralysis stands, the body's player shall have every animation paused, one begun after the pause was
    /// made too (the clip the command plays next, a figure drawn again), and a player already still shall not be
    /// written. [AnimBase::SetAnimationPaused 0x00A5D820 holds the animation's time scale, whatever plays]
    #[test]
    fn a_held_pause_takes_in_the_animations_begun_after_it() {
        let (paused_before, begun_since) = (AnimationNodeIndex::new(1), AnimationNodeIndex::new(2));
        let mut player = AnimationPlayer::default();
        player.start(paused_before);
        player.pause_all();
        player.start(begun_since);
        assert!(!player.all_paused(), "the clip begun since runs");
        let mut world = World::new();
        let body = world.spawn(player).id();

        hold_paused(&mut world.get_mut::<AnimationPlayer>(body).unwrap());
        assert!(world.get::<AnimationPlayer>(body).unwrap().all_paused());

        world.clear_trackers();
        let mut still = world.get_mut::<AnimationPlayer>(body).unwrap();
        hold_paused(&mut still);
        assert!(!still.is_changed(), "a still player is left unwritten");
    }
}
