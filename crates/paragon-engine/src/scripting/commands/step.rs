//! Run a creature’s command step and apply its outputs in turn order.

mod host;

use crate::audio::creature_sound::{ClipNames, NamedClips};
use crate::creature::anim::ClipCache;
use crate::creature::clipset::{ClipSet, rows_in};
use crate::scripting::attack::MotionAsk;
use crate::scripting::objects::Draws;
use crate::scripting::objects::drawing_in;
use crate::scripting::performer::Performer;
use crate::scripting::{ScriptTrace, creature_clock, rules, with_world_functions};
use crate::vector::ToGlam;
use crate::world::level::{ClipRest, ClipTree, Install, Walker};
use bevy::ecs::query::QueryData;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use host::{CommandBody, TargetFigure};
use paragon_core::ai::ai_slice::SliceState;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::carry_out::{StepCx, step_commands};
use paragon_core::world::state::object_table::ObjectId;

/// The current command of the creature whose turn it is in the world pass ([`crate::scripting::world_pass::PassCreature`]) carried
/// out: its update's command step (`CCObject::StepCommands` 0x0073D320, `paragon_core::game::carry_out::step_commands`,
/// the last call of `CCCreature::Update`), after the step's head has ended a finished success
/// (`paragon_core::scripting::events::end_finished_command`, in the turn). The step's rule is core's; this gives it the
/// creature's components ([`CommandBody`]), an attack's and a use's questions of the body answered within it. Then the
/// projectiles the uses launched are made, the root motions the attacks asked for are put on their creatures, and the
/// clips the interactions asked for on their partners.
pub(crate) fn carry_out(
    world: &mut World,
    bodies: &mut QueryState<StepBody>,
    clips: &mut SystemState<StepClips<'static, 'static>>,
    mut output: Local<super::StepOutput>,
) {
    if !rules::has_rules(world)
        || !world.contains_resource::<Install>()
        || !world.contains_resource::<Messages<crate::audio::creature_sound::ProjectileSound>>()
    {
        return;
    }
    let (Some(pass), Some(time)) = (
        world.get_resource::<crate::scripting::world_pass::PassCreature>(),
        world.get_resource::<Time>(),
    ) else {
        return;
    };
    let (pass_id, pass_entity) = (pass.id, pass.entity);
    let frame_ms = time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND;
    let now = creature_clock(rules::rules(world));
    let log = crate::settings::Settings::in_world(world).diagnostics.script_trace;
    let focus = crate::camera::focus(world);
    let area = crate::scripting::route::Area::new();
    let scene = area.scene();
    let StepOutput {
        shots,
        motions,
        launched,
        lines,
        queue,
    } = &mut *output;
    shots.clear();
    motions.clear();
    launched.clear();
    lines.clear();
    // A deathblow about to start reads its target's figure (`Commands::DeathblowStart` 0x00745E10: the target's
    // appearance and its playing animation, `GetPlayingAnimation` 0x006956B0), another creature's components: read
    // here, before stepping the queue. The command at its head is the one the step starts: no script runs
    // between here and the start.
    let blow = rules::rules(world)
        .orders(pass_id)
        .filter(|o| o.current.is_none())
        .and_then(|o| o.commands.front())
        .filter(|c| c.kind == paragon_core::game::commands::DEATHBLOW);
    let fetch_clips = blow.is_some();
    let blow_target = blow.and_then(|c| c.objects.first().copied()).and_then(|object| {
        let drawing = drawing_in(world, object)?;
        let body = bodies.get(world, drawing).ok()?;
        Some(TargetFigure {
            object,
            look: body.tree.map(|tree| tree.appearance),
            playing: rows_in(world, drawing)?.current(),
        })
    });
    let turn = pass_entity
        .and_then(|entity| bodies.get(world, entity).ok())
        .and_then(|body| {
            let object = world.get::<ObjectId>(body.draws.0)?.0;
            let holder = crate::creature::clipset::rows_holder(body.entity, Some(body.draws));
            world.get::<PlayingRows>(holder)?;
            Some((body, object, holder))
        });
    if let Some((body, object, holder)) = turn
        && world.contains_resource::<Assets<AnimationGraph>>()
        && world.contains_resource::<Assets<AnimationClip>>()
        && world.contains_resource::<ClipNames>()
        && world.contains_resource::<ClipCache>()
        && world.contains_resource::<ScriptTrace>()
    {
        let StepBodyReadOnlyItem {
            entity,
            at,
            tree,
            graph,
            rest,
            performer,
            walker,
            ..
        } = body;
        let rules = rules::rules(world);
        let stepping = rules.activity(object).is_some_and(|activity| activity.active)
            && performer.pose.is_none()
            && rules.orders(object).is_some_and(|orders| {
                if orders.current.is_some() {
                    !orders.sub_actions.is_empty()
                } else {
                    !orders.commands.is_empty() || !rules.command_ends(object).is_empty()
                }
            });
        let carrying_and_clips = stepping.then(|| {
            let carrying = paragon_core::game::carry_out::Carrying {
                approach_timer: performer.carrying.approach_timer,
                blocked: performer.carrying.blocked,
            };
            let clips = (walker.walk, walker.pause, walker.run, walker.run_lean, walker.strafe);
            (carrying, clips)
        });
        let (mut at, clip_tree) = (*at, tree.copied());
        let (graph, rest) = if fetch_clips {
            (graph.cloned(), rest.cloned())
        } else {
            (None, None)
        };
        // Its milliseconds are those since its last update (ObjectTimer +8, 0x006FA1D0).
        let update_ms = world.resource::<SliceState>().update_ms(object, frame_ms);
        let ground = crate::movement::ground::Ground::walk_of(world).cloned();
        rules::with_scripts(world, |rules, install, cache, talks| {
            // The creature as the rules have it: its step reads its place and facing there (`here`,
            // `forward`), and its controller turns from its orientation vector as the rules last left it (a
            // script's facing set before its turn, #417).
            let began_facing = rules.place(object).map(|place| {
                at.translation = place.position.glam();
                at.rotation = crate::vector::yaw_rotation(place.orientation);
                place.orientation
            });
            let Some((carrying, (walk, pause, run, run_lean, strafe))) = carrying_and_clips else {
                if let Some(facing) = began_facing
                    && let Some(mut walker) = rules.ecs_mut().get_mut::<Walker>(entity)
                    && walker.orientation != facing
                {
                    walker.orientation = facing;
                }
                return;
            };
            let Some(controller) = rules
                .ecs_mut()
                .get_mut::<Walker>(entity)
                .map(|mut w| std::mem::take(&mut w.bypass_change_detection().controller))
            else {
                return;
            };
            let mut walker = Walker {
                controller,
                walk,
                pause,
                run,
                run_lean,
                strafe,
            };
            let mut synced_facing = false;
            if let Some(facing) = began_facing
                && walker.orientation != facing
            {
                walker.orientation = facing;
                synced_facing = true;
            }
            let step_began_facing = walker.orientation;
            let mut host = CommandBody {
                holder,
                carrying,
                carrying_changed: false,
                walker_changed: false,
                at,
                walker,
                commands: queue,
                entity,
                clip_tree: clip_tree.as_ref(),
                install,
                talks,
                ground: ground.as_ref(),
                focus,
                lines,
                log,
                clips,
                figure: graph.as_ref().zip(rest.as_ref()),
                blow_target,
                motions,
                shots,
                launched,
            };
            with_world_functions(rules, install, cache, talks, |f| {
                let mut cx = StepCx {
                    game: &mut f.game,
                    ctx: crate::scripting::route::Area::context(&scene, focus),
                    object,
                    now,
                    frame_ms,
                    update_ms,
                };
                step_commands(&mut cx, &mut host);
            });
            // A turn the step made of its controller's orientation vector is the creature's
            // (`CCObject::SetOrientation` 0x00694CE0); its place is the rules' already (a jump's
            // `SetPositionBase`). If a synchronous script modified `Place::orientation` during
            // `step_commands`, preserve the script's facing instead of overwriting it.
            sync_step_facing(
                rules,
                object,
                began_facing,
                step_began_facing,
                &mut host.walker.controller,
                &mut host.walker_changed,
            );
            if let Some(mut walker) = rules.ecs_mut().get_mut::<Walker>(entity) {
                walker.bypass_change_detection().controller = host.walker.controller;
                if host.walker_changed || synced_facing {
                    walker.set_changed();
                }
            }
            if host.carrying_changed
                && let Some(mut performer) = rules.ecs_mut().get_mut::<Performer>(entity)
            {
                performer.carrying = host.carrying;
            }
        });
        write_trace(world, lines);
    }
    // The projectiles the uses launched, made at their casters' hold nodes by core (`launch_ability_projectile`), heard
    // leaving.
    let rules = rules::rules(world);
    for (projectile, launched) in launched.drain(..) {
        crate::scripting::abilities::projectile_launched_sound(rules, shots, projectile, &launched);
    }
    if !motions.is_empty() {
        let _ = world.run_system_cached_with(apply_motions, (motions, &mut *queue));
    }
    world.write_message_batch(shots.drain(..));
    queue.apply(world);
}

#[derive(Default)]
pub(crate) struct StepOutput {
    shots: Vec<crate::audio::creature_sound::ProjectileSound>,
    motions: Vec<MotionAsk>,
    launched: Vec<(u32, paragon_core::game::cast::use_ability::Launched)>,
    lines: Vec<String>,
    /// Commands recorded during the turn and applied after core releases the world.
    queue: CommandQueue,
}

/// What the command step needs of the drawing, both before the turn and when applying motions.
#[derive(QueryData)]
#[query_data(mutable)]
pub(crate) struct StepBody {
    entity: Entity,
    draws: &'static Draws,
    performer: &'static mut Performer,
    player: &'static mut AnimationPlayer,
    transitions: &'static mut ClipSet,
    at: &'static Transform,
    walker: &'static Walker,
    tree: Option<&'static ClipTree>,
    graph: Option<&'static AnimationGraphHandle>,
    rest: Option<&'static ClipRest>,
}

/// What the command step needs to put clips and root motions on other creatures.
#[derive(SystemParam)]
pub(crate) struct StepFrame<'w, 's> {
    install: Res<'w, Install>,
    creatures: Query<'w, 's, StepBody>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
}

fn apply_motions(
    (InMut(motions), InMut(queue)): (InMut<Vec<MotionAsk>>, InMut<CommandQueue>),
    StepFrame {
        install,
        mut creatures,
        mut rows,
        objects,
    }: super::StepFrame,
) {
    for ask in motions.drain(..) {
        let Some(StepBodyItem {
            entity,
            performer,
            mut player,
            mut transitions,
            at,
            walker,
            tree,
            ..
        }) = objects.entity(ask.object()).and_then(|e| creatures.get_mut(e).ok())
        else {
            continue;
        };
        let (row, seconds, placement) = match ask {
            MotionAsk::PartnerClip {
                row,
                blend,
                looping,
                placement,
                ..
            } => {
                let (Some((node, length)), Some(mut recorded)) =
                    (performer.clips.get(&row).copied(), rows.of_mut(entity))
                else {
                    continue;
                };
                let fade = std::time::Duration::from_secs_f32(blend.seconds(length));
                let played = transitions.play(&mut recorded, &mut player, row, node, fade);
                if looping {
                    played.repeat();
                }
                (row, length, placement)
            }
            MotionAsk::Placed {
                row,
                seconds,
                placement,
                ..
            } => (row, seconds, Some(placement)),
        };
        if let (Some(placement), Some(tree)) = (placement, tree) {
            queue.push(crate::scripting::performer::effects::start_motion(
                entity,
                &install.0,
                tree,
                &performer,
                row,
                seconds,
                at.translation,
                walker.orientation,
                Some(placement),
            ));
        }
    }
}

/// Animation data borrowed together when a deathblow asks for additional rows.
#[derive(SystemParam)]
pub(crate) struct StepClips<'w, 's> {
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clips: NamedClips<'w>,
    performers: Query<'w, 's, &'static mut Performer>,
}

/// Reconciles `Place::orientation` and the movement controller's orientation after `step_commands`:
/// preserves any facing written to `Place` by a synchronous script during the step, otherwise writes
/// back an explicit turn made by the controller.
pub(super) fn sync_step_facing(
    rules: &mut paragon_core::world::World,
    object: u32,
    began_facing: Option<paragon_core::math::Vec3>,
    step_began_facing: paragon_core::math::Vec3,
    walker: &mut paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>,
    walker_changed: &mut bool,
) {
    let after_facing = rules.place(object).map(|place| place.orientation);
    let script_reoriented = began_facing.is_some() && after_facing != began_facing;
    if script_reoriented {
        if let Some(facing) = after_facing
            && walker.orientation != facing
        {
            walker.orientation = facing;
            *walker_changed = true;
        }
    } else if began_facing.is_some() && walker.orientation != step_began_facing {
        rules.move_place(object, None, Some(walker.orientation));
        *walker_changed = true;
    }
}

fn write_trace(world: &mut World, lines: &mut Vec<String>) {
    if lines.is_empty() {
        return;
    }
    if !world.get_resource::<ScriptTrace>().is_some_and(ScriptTrace::is_enabled) {
        lines.clear();
        return;
    }
    let mut trace = world.resource_mut::<ScriptTrace>();
    for line in lines.drain(..) {
        trace.push(line);
    }
}
