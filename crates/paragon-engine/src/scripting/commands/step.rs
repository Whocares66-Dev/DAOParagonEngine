//! Run a creature’s command step and apply its outputs in turn order.

mod host;

use crate::audio::creature_sound::ClipNames;
use crate::creature::anim::ClipCache;
use crate::creature::clipset::{ClipSet, rows_in};
use crate::scripting::objects::Draws;
use crate::scripting::objects::drawing_in;
use crate::scripting::performer::Performer;
use crate::scripting::{ScriptTrace, creature_clock, rules, with_world_functions};
use crate::vector::ToGlam;
use crate::world::level::creature_spawn::DrawnAs;
use crate::world::level::{ClipTree, Install, Player, Walker};
use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use host::{CommandBody, TargetFigure};
use paragon_core::ai::ai_slice::SliceState;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::carry_out::{Carrying, StepCx, step_commands};
use paragon_core::game::commands::{MOVE_TO_LOCATION, MOVE_TO_OBJECT};
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::object_table::ObjectId;

/// Movement and carrying state kept on an undrawn creature's rules entity so `CCObject::StepCommands` (0x0073D320)
/// executes multi-tick movement, turns, jumps, talks, uses, and animations without a Bevy drawing.
#[derive(Component, Default)]
pub(in crate::scripting) struct UndrawnBody {
    pub(super) carrying: Carrying,
    pub(super) controller: MovementController<AnimationNodeIndex>,
}

/// The current command of the creature whose turn it is in the world pass ([`crate::scripting::world_pass::PassCreature`]) carried
/// out: its update's command step (`CCObject::StepCommands` 0x0073D320, `paragon_core::game::carry_out::step_commands`,
/// the last call of `CCCreature::Update`), after the step's head has ended a finished success
/// (`paragon_core::scripting::events::end_finished_command`, in the turn). The step's rule is core's; this gives it the
/// creature's components ([`CommandBody`]), an attack's and a use's questions of the body answered within it.
pub(crate) fn carry_out(
    world: &mut World,
    bodies: &mut QueryState<StepBody, (With<AnimationPlayer>, With<ClipSet>)>,
    mut lines: Local<Vec<String>>,
) {
    if !rules::has_rules(world) || !world.contains_resource::<Install>() {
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
    let show_gore = rules::rules(world).interface().show_gore;
    let log = crate::settings::Settings::in_world(world).diagnostics.script_trace;
    let focus = crate::camera::focus(world);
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
        let StepBodyItem {
            entity,
            at,
            tree,
            performer,
            walker,
            ..
        } = body;
        let rules = rules::rules(world);
        let mut move_after_redraw = false;
        let stepping = rules.activity(object).is_some_and(|activity| activity.active)
            && (performer.pose.is_none() || paragon_core::game::effects::animation::executing_effect(rules, object))
            && rules.orders(object).is_some_and(|orders| {
                if orders.current.is_some() {
                    !orders.sub_actions.is_empty()
                } else if let Some(next) = orders.commands.front() {
                    // BuildModel (0x006BDC70) changes appearance or gender before the next move. A path
                    // started here would be lost when redraw_changed replaces this Walker.
                    let gender_changed = tree.is_some_and(|t| {
                        let g = paragon_core::world::creature::appearance::gender(rules.creature(object));
                        g > 0 && t.gender > 0 && g != t.gender
                    });
                    move_after_redraw = matches!(next.kind, MOVE_TO_LOCATION | MOVE_TO_OBJECT)
                        && world.get::<Player>(entity).is_none()
                        && (gender_changed
                            || world.get::<DrawnAs>(entity).is_some_and(|drawn| {
                                rules
                                    .model_state(object)
                                    .is_some_and(|m| drawn.needs_redraw(m.appearance))
                            }));
                    !move_after_redraw
                } else {
                    !rules.command_ends(object).is_empty()
                }
            });
        let carrying_and_clips = stepping.then(|| {
            let carrying = performer.carrying;
            let clips = (walker.walk, walker.pause, walker.run, walker.run_lean, walker.strafe);
            (carrying, clips)
        });
        let at = *at;
        let clip_tree = tree.copied();
        if move_after_redraw {
            world
                .entity_mut(entity)
                .insert(crate::world::level::redraw::MoveAfterRedraw);
        }
        if world.get::<UndrawnBody>(holder).is_some() {
            world.entity_mut(holder).remove::<UndrawnBody>();
        }
        // Its milliseconds are those since its last update (ObjectTimer +8, 0x006FA1D0).
        let update_ms = world.resource::<SliceState>().update_ms(object, frame_ms);
        let area = crate::scripting::route::Area::new(world);
        let scene = area.scene();
        rules::with_scripts(world, |rules, install, cache, talks| {
            let Some((carrying, (walk, pause, run, run_lean, strafe))) = carrying_and_clips else {
                if let Some(facing) = rules.place(object).map(|place| place.orientation)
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
            let outcome = run_creature_step(
                rules,
                install,
                cache,
                talks,
                &mut lines,
                StepInputs {
                    object,
                    holder,
                    entity: Some(entity),
                    at,
                    carrying,
                    walker: Walker {
                        controller,
                        walk,
                        pause,
                        run,
                        run_lean,
                        strafe,
                    },
                    clip_tree: clip_tree.as_ref(),
                    scene,
                    focus,
                    now,
                    frame_ms,
                    update_ms,
                    log,
                    blow_target,
                    show_gore,
                },
            );
            if let Some(mut walker) = rules.ecs_mut().get_mut::<Walker>(entity) {
                walker.bypass_change_detection().controller = outcome.controller;
                if outcome.walker_changed || outcome.synced_facing {
                    walker.set_changed();
                }
            }
            if outcome.carrying_changed
                && let Some(mut performer) = rules.ecs_mut().get_mut::<Performer>(entity)
            {
                performer.carrying = outcome.carrying;
            }
        });
        write_trace(world, &mut lines);
    } else if let Some(holder) = {
        let rules = rules::rules(world);
        rules
            .get(pass_id)
            .filter(|o| o.kind == ObjectType::Creature)
            .and_then(|_| rules.entity_of(pass_id))
    } {
        let stepping = {
            let rules = rules::rules(world);
            rules.activity(pass_id).is_some_and(|activity| activity.active)
                && rules.orders(pass_id).is_some_and(|orders| {
                    if orders.current.is_some() {
                        !orders.sub_actions.is_empty()
                    } else {
                        !orders.commands.is_empty() || !rules.command_ends(pass_id).is_empty()
                    }
                })
        };
        if !stepping {
            return;
        }
        let update_ms = world.resource::<SliceState>().update_ms(pass_id, frame_ms);
        let in_shown_area = world
            .get_resource::<crate::world::level::ShownArea>()
            .and_then(|s| s.0)
            .is_none_or(|shown| rules::rules(world).place(pass_id).is_some_and(|p| p.area == shown));
        let area = in_shown_area.then(|| crate::scripting::route::Area::new(world));
        let scene = area.as_ref().map_or(
            crate::movement::walkgrid::SceneOf(None),
            crate::scripting::route::Area::scene,
        );
        rules::with_scripts(world, |rules, install, cache, talks| {
            let had_body = rules.ecs().get::<UndrawnBody>(holder).is_some();
            let (carrying, controller) = rules
                .ecs_mut()
                .get_mut::<UndrawnBody>(holder)
                .map_or_else(Default::default, |mut b| {
                    (std::mem::take(&mut b.carrying), std::mem::take(&mut b.controller))
                });
            let outcome = run_creature_step(
                rules,
                install,
                cache,
                talks,
                &mut lines,
                StepInputs {
                    object: pass_id,
                    holder,
                    entity: None,
                    at: Transform::IDENTITY,
                    carrying,
                    walker: Walker {
                        controller,
                        ..Walker::default()
                    },
                    clip_tree: None,
                    scene,
                    focus,
                    now,
                    frame_ms,
                    update_ms,
                    log,
                    blow_target,
                    show_gore,
                },
            );
            if had_body || outcome.carrying_changed || outcome.walker_changed {
                if let Some(mut body) = rules.ecs_mut().get_mut::<UndrawnBody>(holder) {
                    body.carrying = outcome.carrying;
                    body.controller = outcome.controller;
                } else if let Ok(mut entity) = rules.ecs_mut().get_entity_mut(holder) {
                    entity.insert(UndrawnBody {
                        carrying: outcome.carrying,
                        controller: outcome.controller,
                    });
                }
            }
        });
        write_trace(world, &mut lines);
    } else if rules::rules(world)
        .orders(pass_id)
        .is_some_and(|orders| orders.current.is_some() || !orders.commands.is_empty())
    {
        let update_ms = world.resource::<SliceState>().update_ms(pass_id, frame_ms);
        rules::with_game(world, |f| {
            paragon_core::game::carry_out::step_object_commands(&mut f.game, pass_id, update_ms);
        });
    }
}

/// The drawing at the start of a creature's command step.
#[derive(QueryData)]
pub(crate) struct StepBody {
    entity: Entity,
    draws: &'static Draws,
    performer: &'static Performer,
    at: &'static Transform,
    walker: &'static Walker,
    tree: Option<&'static ClipTree>,
}

struct StepInputs<'a> {
    object: u32,
    holder: Entity,
    entity: Option<Entity>,
    at: Transform,
    carrying: Carrying,
    walker: Walker,
    clip_tree: Option<&'a ClipTree>,
    scene: crate::movement::walkgrid::SceneOf<'a>,
    focus: Option<paragon_core::math::Vec3>,
    now: f32,
    frame_ms: f32,
    update_ms: f32,
    log: bool,
    blow_target: Option<TargetFigure>,
    show_gore: bool,
}

struct StepOutcome {
    carrying: Carrying,
    carrying_changed: bool,
    controller: MovementController<AnimationNodeIndex>,
    walker_changed: bool,
    synced_facing: bool,
}

/// Shared step setup and facing reconciliation for both drawn and undrawn creatures.
fn run_creature_step(
    rules: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    lines: &mut Vec<String>,
    mut inputs: StepInputs<'_>,
) -> StepOutcome {
    // The creature as the rules have it: its step reads its place and facing there (`here`,
    // `forward`), and its controller turns from its orientation vector as the rules last left it (a
    // script's facing set before its turn, #417).
    let began_facing = rules.place(inputs.object).map(|place| {
        inputs.at.translation = place.position.glam();
        inputs.at.rotation = crate::vector::yaw_rotation(place.orientation);
        place.orientation
    });
    let mut synced_facing = false;
    if let Some(facing) = began_facing
        && inputs.walker.orientation != facing
    {
        inputs.walker.orientation = facing;
        synced_facing = true;
    }
    let step_began_facing = inputs.walker.orientation;
    let mut host = CommandBody {
        holder: inputs.holder,
        carrying: inputs.carrying,
        carrying_changed: false,
        walker_changed: false,
        at: inputs.at,
        walker: inputs.walker,
        entity: inputs.entity,
        clip_tree: inputs.clip_tree,
        install,
        talks,
        ground: inputs.scene.0,
        lines,
        log: inputs.log,
        blow_target: inputs.blow_target,
        show_gore: inputs.show_gore,
    };
    with_world_functions(rules, install, cache, talks, |f| {
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::scripting::route::Area::context(&inputs.scene, inputs.focus),
            object: inputs.object,
            now: inputs.now,
            frame_ms: inputs.frame_ms,
            update_ms: inputs.update_ms,
        };
        step_commands(&mut cx, &mut host);
    });
    // A turn the step made of its controller's orientation vector is the creature's
    // (`CCObject::SetOrientation` 0x00694CE0); its place is the rules' already (a jump's
    // `SetPositionBase`). If a synchronous script modified `Place::orientation` during
    // `step_commands`, preserve the script's facing instead of overwriting it.
    sync_step_facing(
        rules,
        inputs.object,
        began_facing,
        step_began_facing,
        &mut host.walker.controller,
        &mut host.walker_changed,
    );
    StepOutcome {
        carrying: host.carrying,
        carrying_changed: host.carrying_changed,
        controller: host.walker.controller,
        walker_changed: host.walker_changed,
        synced_facing,
    }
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
