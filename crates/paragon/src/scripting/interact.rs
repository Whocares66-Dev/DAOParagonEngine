//! The interact command (type 37) carried out on a creature's entity (GitHub #360 item 1): the sync animation of sub-action 53
//! (0x007A6EA0) played, and the end handler's snap to the ground. What is pure, the start, the reposition, the turn, the
//! placement and the phases, is `paragon_core::interact` (its `Interacting`), which core's command step runs.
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
use super::performer::{BLEND, TRANSITION_BLEND};
use super::{ScriptTrace, ScriptWorld};
use crate::creature::clipset::PAUSE_ROW;
use bevy::prelude::*;
use paragon_core::interact::{self, Step};
use paragon_core::{LOOPING, ObjectType};
use std::time::Duration;

/// The animation tables' number (anim_base): a row's `Type` bit 0 says it loops.
const TABLE_ANIMATIONS: i32 = 0;

/// COMMAND_FAILED_TARGET_DESTROYED and COMMAND_FAILED_INVALID_DATA.
use paragon_core::{INVALID_DATA, TARGET_DESTROYED};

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
    let Some(mut st) = body.performer.carrying.interact.take() else {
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
                let already = body.transitions.row() == row;
                let placed = (first && phase == interact::ENTER)
                    .then(|| paragon_core::sync::clip_placement(&world.0, &data, object, st.partner, first, table, id)) // 0x007A7206
                    .flatten();
                // (`PlayClipTimed` 0x007A4D83: the share 0.01; `BlendLength` 0x00694FE0 over the clip's milliseconds.)
                use paragon_core::performing::{BLEND_CODE_FIFTH, blend_length};
                let fifth_ms = blend_length((length * 1000.0) as i32, BLEND_CODE_FIFTH); // 0x007A44C2
                let blend = match placed {
                    Some(p) if paragon_core::sync::placed_clip_fades(&p) => TRANSITION_BLEND, // 0x007A4D83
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
    body.performer.carrying.interact = Some(st);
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
    interact::set_controller(&mut world.0, object, true);
    if began && let Some(g) = ground {
        at.translation.z = g.height(at.translation.to_array());
    }
}
