//! The interact command (type 37) carried out on a creature's entity (GitHub #360 item 1): its reposition, then the sync
//! animation of sub-action 53 (0x007A6EA0). What is pure, the placement and the phases, is `paragon_core::interact`.
//!
//! The reading (GOG 1.05, two readings reconciled by paragon-agent-2): the start (`Commands::InteractStart` 0x00743690)
//! walks the creature to the placeable's table-123 spot within 0.1 m and turns it to the row's facing, or approaches the
//! partner within 0.1 m and turns it to the partner; sub-action 53 switches the movement controller off (the interaction
//! count 0, +0x778; manual placement, +0x420), plays the phases, and the end handler (0x007472E0) switches it on again
//! and snaps the creature to the ground (`CCCreature::EndManualPlacement` 0x006BA870) whatever ended the command.
//!
//! The clips are timed by their own length (`AnimationStepLength` 0x006957A0 sums a row's node lengths along TransitionTo to the
//! first loop, a loop's `AnimationLength` times the loops); the initiator's Enter clip is placed against the partner
//! (`PlayClipWithPlacement` 0x007A6C10, `ComputeClipPlacement` 0x007A5A30: `paragon_core::sync::clip_placement`) and a creature
//! partner's clip of the other side is played in the same step where the clip was not already playing, placed for the
//! non-initiator in phase 0 (0x007A6EA0); the controller being off is the physics interaction flag
//! (`SetControllerInteractionCount` 0x0069EBB0 into `ApplyControllerInteraction` 0x0069EB60 excludes the creature from
//! the others' sweeps: `INTERACTION_COUNT`, movement/walk.rs); the turn to the partner (sub-action 39) is `TurnToObject`'s
//! (0x007A69E0: the partner's strike point, `paragon_core::turn_goal`); the placeable's direction is its facing (see
//! `paragon_core::interact`).

use super::attack::Body;
use super::install_data::InstallData;
use super::performer::{BLEND, Performer, TRANSITION_BLEND};
use super::{FAILED, ScriptTrace, ScriptWorld};
use crate::creature::clipset::PAUSE_ROW;
use bevy::prelude::*;
use paragon_core::interact::{self, Interaction, Step};
use paragon_core::{CommandData, LOOPING, ObjectType, SUCCESSFUL};
use std::time::Duration;

/// The script world object's state key for the controller's interaction count (`creature+0x778`): absent is 1.
pub use paragon_core::movement::INTERACTION_COUNT;

/// The animation tables' number (anim_base): a row's `Type` bit 0 says it loops.
const TABLE_ANIMATIONS: i32 = 0;

use paragon_core::interact::{Stage, Turn};
/// COMMAND_FAILED_TARGET_DESTROYED and COMMAND_FAILED_INVALID_DATA.
use paragon_core::{INVALID_DATA, TARGET_DESTROYED};

/// An interact command under way on a creature.
pub(super) struct Interacting {
    pub(super) command: u64,
    pub(super) partner: u32,
    /// The walk's goal, kept for the debug line saying where the walk ended against it.
    spot: Option<Vec3>,
    pub(super) stage: Stage,
    turn: Option<Turn>,
    sequence: Interaction,
    /// When the phase playing is over.
    ends: f32,
}

/// The walk a start asks for: its goal, and the range of the partner it stops within (sub-actions 14 and 15, 0.1 m).
pub(super) struct Walk {
    pub(super) goal: Vec3,
}

/// The clips an interact command may play on its creature (for `fetch_clips`).
pub(super) fn clip_rows(world: &paragon_core::World, data: &InstallData, command: &CommandData) -> Vec<i32> {
    let partner_creature = command
        .objects
        .first()
        .and_then(|p| world.get(*p))
        .is_some_and(|p| p.kind == ObjectType::Creature);
    let (id, ..) = interact::asks(command);
    let first = interact::first_side(command.flag(interact::FLAG_INITIATOR), partner_creature);
    interact::clips_of(data, interact::table_of(partner_creature), first, id)
}

/// The start (0x00743690): the command's state and the walk it queues, or the status it ends with at once (a start that
/// finds no partner data completes with success; a partner gone is the approach's or the animation's -7).
pub(super) fn begin(
    world: &paragon_core::World,
    install: &daolib_sys::Index,
    object: u32,
    command: &CommandData,
) -> Result<(Interacting, Option<Walk>), i32> {
    let Some(&partner) = command.objects.first() else {
        return Err(SUCCESSFUL);
    };
    let (Some(p), Some(me)) = (world.get(partner), world.get(object)) else {
        return Err(TARGET_DESTROYED);
    };
    let data = InstallData::new(install, None);
    let (id, ..) = interact::asks(command);
    let row = (p.kind == ObjectType::Placeable)
        .then(|| interact::sync_placement(&data, id))
        .flatten()
        .map(|r| (r, p.position, interact::direction_of(p.facing())));
    let per_space = paragon_core::per_space_of(Some(&data), me.appearance);
    let choice = interact::reposition(command.flag(interact::FLAG_SKIP), row, me.position, per_space);
    let (stage, turn, goal) = interact::plan_start(choice, p.position);
    let walk = goal.map(|goal| Walk {
        goal: Vec3::from_array(goal),
    });
    let st = Interacting {
        command: command.id,
        partner,
        spot: walk.as_ref().map(|w| w.goal),
        stage,
        turn,
        sequence: Interaction::default(),
        ends: 0.0,
    };
    Ok((st, walk))
}

/// Sub-action 53's first run: the controller off (interaction count 0, +0x778; +0x420, manual placement).
pub(super) fn switch_off(world: &mut ScriptWorld, object: u32) {
    controller(world, object, 0);
}

fn controller(world: &mut ScriptWorld, object: u32, count: i32) {
    paragon_core::movement::set_controller_interaction_count(&mut world.0, object, count); // SetControllerInteractionCount 0x0069EBB0
}

/// The walk is done (or none was needed): the turn, then the animation.
pub(super) fn after_walk(
    world: &mut ScriptWorld,
    object: u32,
    performer: &mut Performer,
    walker: &mut crate::world::level::Walker,
    here: Vec3,
    partner_goal: Option<[f32; 3]>,
) {
    let Some(st) = performer.interact.as_mut() else { return };
    match st.stage {
        Stage::Walking => {
            // Debug: where the interaction's walk ended against its spot (the 0.25 m against vanilla's 0.15 m, #376).
            if let Some(spot) = st.spot {
                debug!(
                    "interaction walk ended: object {object} at {:?}, spot {:?}, flat distance {:.3} m, path end {:?}",
                    here,
                    spot,
                    here.truncate().distance(spot.truncate()),
                    walker.path.last()
                );
            }
            // The turn to the partner is `TurnToObject`'s (0x007A69E0): its position for a ranged owner, else its strike point
            // ([`paragon_core::turn_goal`]); none where the partner is gone or the owner dead (-1).
            let partner = partner_goal.map(|g| [g[0], g[1]]);
            let Some(angle) = interact::turn_angle(st.turn, partner, [here.x, here.y]) else {
                // Sub-action 39: the object gone, -1.
                world.0.complete(object, FAILED);
                return;
            };
            match angle {
                Some(a) => {
                    st.stage = Stage::Turning;
                    performer.moving = true;
                    // CommandTurn's way: the standing turn is the movement controller's, the walk done once faced.
                    walker.running = false;
                    walker.turning = Some(a);
                }
                None => {
                    st.stage = Stage::Playing;
                    controller(world, object, 0);
                }
            }
        }
        Stage::Turning => {
            st.stage = Stage::Playing;
            controller(world, object, 0);
        }
        Stage::Playing => {}
    }
}

/// One step of the animation under way (sub-action 53). Whether the command ended (its status given to the world).
pub(super) fn tick(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    object: u32,
    body: &mut Body<'_>,
    now: f32,
    trace_lines: &mut ScriptTrace,
    motions: &mut Vec<super::attack::MotionAsk>,
) -> bool {
    let Some(mut st) = body.performer.interact.take() else {
        return true;
    };
    let Some(command) = world.0.get(object).and_then(|o| o.current.clone()) else {
        return true;
    };
    // The partner gone: -7 (TARGET_DESTROYED).
    let Some(partner_creature) = world.0.get(st.partner).map(|p| p.kind == ObjectType::Creature) else {
        world.0.complete(object, TARGET_DESTROYED);
        return true;
    };
    let (id, pose, loops, play_exit) = interact::asks(&command);
    let table = interact::table_of(partner_creature);
    let first = interact::first_side(command.flag(interact::FLAG_INITIATOR), partner_creature);
    match st.sequence.step(id, pose, loops, play_exit, now >= st.ends) {
        Step::Wait => {}
        Step::Play(phase) => {
            let data = InstallData::new(install, None);
            let row = interact::clip_of(&data, table, first, phase, id, pose);
            if row == 0 {
                world.0.complete(object, INVALID_DATA);
                trace_lines.push(format!(
                    "{now:.2} s: object {object} has no clip for its interaction {id}"
                ));
                return true;
            }
            let looping = paragon_core::Data::m2da_int(&data, TABLE_ANIMATIONS, "Type", row, "").unwrap_or(0) & 1 != 0;
            let clip = body.performer.clips.get(&row).copied();
            // A clip the creature lacks is 0 s long: the phase is over at once.
            let length = clip.map_or(0.0, |c| c.1);
            st.ends = now + interact::phase_seconds(looping, length, length, loops);
            if let Some((node, _)) = clip {
                // The initiator's Enter clip is placed against its partner (`InteractWithObject` 0x007A6EA0 asks
                // `PlayClipWithPlacement` 0x007A6C10 for a placed play where the initiator flag is set and the phase is 0:
                // `ComputeClipPlacement` 0x007A5A30, `PlayClipTimed` 0x007A4D50, which blends at 3.0 from a share of 0.01 and at
                // -1.0 below it); any other is played plain with the blend code -2.0 (a fifth of the clip's length).
                // (`InteractWithObject` calls `PlayClipWithPlacement` at 0x007A7206, which calls `ComputeClipPlacement` at 0x007A6C54,
                // which reads the sync row through `GetSyncPlacement` at 0x007A5B1C.)
                let already = body.transitions.row() == Some(row);
                let placed = (first && phase == interact::ENTER)
                    .then(|| paragon_core::sync::clip_placement(&world.0, &data, object, st.partner, first, table, id)) // 0x007A7206
                    .flatten();
                // (`PlayClipTimed` 0x007A4D83: the share 0.01; `BlendLength` 0x00694FE0 over the clip's milliseconds.)
                use paragon_core::performing::{BLEND_CODE_FIFTH, blend_length};
                let fifth_ms = blend_length((length * 1000.0) as i32, BLEND_CODE_FIFTH); // 0x007A44C2
                let blend = match placed {
                    Some(p) if p.percentage >= 0.01 => TRANSITION_BLEND, // 0x007A4D83
                    Some(_) => Duration::ZERO,
                    None => Duration::from_millis(fifth_ms.max(0) as u64),
                };
                if !already {
                    let played = body.transitions.play(body.player, row, node, blend);
                    if looping {
                        played.repeat();
                    }
                }
                // A creature partner's clip of the other side is played in the same step, where the actor's was not already
                // playing, placed for the non-initiator in phase 0 (0x007A70F5 onward).
                if !already && partner_creature {
                    let other = interact::clip_of(&data, table, !first, phase, id, pose);
                    let other_looping =
                        paragon_core::Data::m2da_int(&data, TABLE_ANIMATIONS, "Type", other, "").unwrap_or(0) & 1 != 0;
                    // (the same `PlayClipWithPlacement` call, 0x007A7206, for the partner's side, played from the initiator's step: 0x007A7213)
                    let placement = (!first && phase == interact::ENTER)
                        .then(|| {
                            paragon_core::sync::clip_placement(&world.0, &data, st.partner, object, !first, table, id) // 0x007A7206
                        })
                        .flatten();
                    if other != 0 {
                        motions.push(super::attack::MotionAsk::PartnerClip {
                            object: st.partner,
                            row: other,
                            looping: other_looping,
                            placement,
                        });
                    }
                }
                if let Some(placement) = placed.filter(|_| !already) {
                    motions.push(super::attack::MotionAsk::Placed {
                        object,
                        row,
                        seconds: length,
                        placement,
                    });
                }
            }
            trace_lines.push(format!(
                "{now:.2} s: object {object} interacts: phase {phase}, animation {row}, {:.2} s",
                st.ends - now
            ));
        }
        Step::End(status) => {
            world.0.complete(object, status);
            trace_lines.push(format!(
                "{now:.2} s: object {object} completes its interaction, {status}"
            ));
            // A held pose is left playing; the other ends go back to the pause.
            if status != LOOPING {
                let pause = body.performer.pause;
                body.transitions.play(body.player, PAUSE_ROW, pause, BLEND).repeat();
            }
            return true;
        }
    }
    body.performer.interact = Some(st);
    false
}

/// The end handler (0x007472E0), for every ending: the controller back on and the creature snapped to the ground
/// (`EndManualPlacement`, which does so only if manual placement was set: the animation had begun).
pub(super) fn finish(
    world: &mut ScriptWorld,
    object: u32,
    at: &mut Transform,
    ground: Option<&crate::movement::ground::Ground>,
    began: bool,
) {
    controller(world, object, 1);
    if began && let Some(g) = ground {
        at.translation.z = g.height(at.translation.to_array());
    }
}

impl Interacting {
    /// Whether sub-action 53 has begun (the controller off, manual placement set).
    pub(super) fn playing(&self) -> bool {
        self.stage == Stage::Playing
    }
}
