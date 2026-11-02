//! The interact command (type 37) carried out on a creature's entity (GitHub #360 item 1): its reposition, then the sync
//! animation of sub-action 53 (0x007A6EA0). What is pure, the placement and the phases, is `paragon_script::interact`.
//!
//! The reading (GOG 1.05, two readings reconciled by paragon-agent-2): the start (`Commands::InteractStart` 0x00743690)
//! walks the creature to the placeable's table-123 spot within 0.1 m and turns it to the row's facing, or approaches the
//! partner within 0.1 m and turns it to the partner; sub-action 53 switches the movement controller off (the interaction
//! count 0, +0x778; manual placement, +0x420), plays the phases, and the end handler (0x007472E0) switches it on again
//! and snaps the creature to the ground (`CCCreature::EndManualPlacement` 0x006BA870) whatever ended the command.
//!
//! INFERRED (#169), here: the clips are timed by their own length (`AnimationStepLength`, 0x006957A0, is the clip and what
//! it runs on into); the initiator's Enter clip is played plainly, not placed against the partner (`ComputeClipPlacement`
//! 0x007A5A30 and `PlayClipTimed` are not read for this caller); a creature partner plays its own Sync columns from its own
//! type-37 command (the script gives it one), where the exe's initiator also plays them in the same step unless already
//! playing; the controller being off is modelled as the others' sweeps not meeting the creature
//! (`INTERACTION_COUNT`, movement/walk.rs); the turn to the partner (sub-action 39) is taken to the partner's position;
//! the placeable's direction is its facing (see `paragon_script::interact`).

use super::attack::Body;
use super::install_data::InstallData;
use super::performer::{BLEND, Performer};
use super::{FAILED, ScriptTrace, ScriptWorld};
use bevy::prelude::*;
use paragon_script::interact::{self, Interaction, Reposition, Step};
use paragon_script::{CommandData, LOOPING, ObjectType, SUCCESSFUL};

/// The script world object's state key for the controller's interaction count (`creature+0x778`): absent is 1.
pub const INTERACTION_COUNT: &str = "interaction_count";

/// The animation tables' number (anim_base): a row's `Type` bit 0 says it loops.
const TABLE_ANIMATIONS: i32 = 0;

/// COMMAND_FAILED_TARGET_DESTROYED and COMMAND_FAILED_INVALID_DATA.
const TARGET_DESTROYED: i32 = -7;
const INVALID_DATA: i32 = -3;

/// Where the creature is turned once it has walked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Turn {
    /// To a facing (sub-action 42), radians in the walker's frame.
    Facing(f32),
    /// To the partner (sub-action 39).
    Partner,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Stage {
    Walking,
    Turning,
    Playing,
}

/// An interact command under way on a creature.
pub(super) struct Interacting {
    pub(super) command: u64,
    partner: u32,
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

/// A facing vector (the game's x and y) as the walker's angle: its model looks along +y at 0, as a use takes a front.
fn angle_of(direction: Vec2) -> f32 {
    (-direction.x).atan2(direction.y)
}

/// A placeable's direction in the ground plane (its +0x130; INFERRED: its facing as a use takes it).
fn direction_of(facing_degrees: f32) -> [f32; 2] {
    let f = facing_degrees.to_radians();
    [-f.sin(), f.cos()]
}

/// The clips an interact command may play on its creature (for `fetch_clips`).
pub(super) fn clip_rows(world: &paragon_script::World, data: &InstallData, command: &CommandData) -> Vec<i32> {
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
    world: &paragon_script::World,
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
        .map(|r| (r, p.position, direction_of(p.facing)));
    let per_space = paragon_script::per_space_of(Some(&data), me.appearance);
    let choice = interact::reposition(command.flag(interact::FLAG_SKIP), row, me.position, per_space);
    let (stage, turn, walk) = match choice {
        Reposition::Nothing => (Stage::Playing, None, None),
        Reposition::Spot { spot, facing } => (
            Stage::Walking,
            Some(Turn::Facing(angle_of(Vec2::from_array(facing)))),
            Some(Walk {
                goal: Vec3::from_array(spot),
            }),
        ),
        Reposition::Approach => {
            let there = Vec2::new(p.position[0], p.position[1]);
            (
                Stage::Walking,
                Some(Turn::Partner),
                Some(Walk {
                    goal: there.extend(p.position[2]),
                }),
            )
        }
    };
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
    if let Some(o) = world.0.get_mut(object) {
        o.state.insert(INTERACTION_COUNT, count);
    }
}

/// The walk is done (or none was needed): the turn, then the animation.
pub(super) fn after_walk(
    world: &mut ScriptWorld,
    object: u32,
    performer: &mut Performer,
    walker: &mut crate::world::level::Walker,
    here: Vec3,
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
            let angle = match st.turn {
                None => None,
                Some(Turn::Facing(a)) => Some(a),
                Some(Turn::Partner) => {
                    let Some(p) = world.0.get(st.partner).map(|p| Vec2::new(p.position[0], p.position[1])) else {
                        // Sub-action 39: the object gone, -1.
                        world.0.complete(object, FAILED);
                        return;
                    };
                    Some(angle_of(p - here.truncate()))
                }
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
            let looping =
                paragon_script::Data::m2da_int(&data, TABLE_ANIMATIONS, "Type", row, "").unwrap_or(0) & 1 != 0;
            let clip = body.performer.clips.get(&row).copied();
            // A clip the creature lacks is 0 s long: the phase is over at once.
            let length = clip.map_or(0.0, |c| c.1);
            st.ends = now + interact::phase_seconds(looping, length, length, loops);
            if let Some((node, _)) = clip {
                let played = body.transitions.play(body.player, node, BLEND);
                if looping {
                    played.repeat();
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
                body.transitions.play(body.player, pause, BLEND).repeat();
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
