//! Run a creature’s command step and apply its outputs in turn order.

mod host;

use crate::creature::clipset::{ClipSet, rows_in};
use crate::scripting::attack::MotionAsk;
use crate::scripting::objects::Draws;
use crate::scripting::objects::drawing_in;
use crate::scripting::performer::Performer;
use crate::scripting::{ScriptTrace, creature_clock, rules, with_world_functions};
use crate::vector::ToGlam;
use crate::world::level::{ClipRest, ClipTree, Install, Walker};
use bevy::animation::graph::AnimationNodeIndex;
use bevy::ecs::query::QueryData;
use bevy::ecs::system::SystemParam;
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
pub(crate) fn carry_out(world: &mut World, bodies: &mut QueryState<StepBody>, mut output: Local<super::StepOutput>) {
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
    let log = crate::scripting::script_trace();
    let focus = crate::camera::focus(world);
    let area = crate::scripting::route::Area::new();
    let scene = area.scene();
    let StepOutput {
        shots,
        motions,
        launched,
        queue,
    } = &mut *output;
    shots.clear();
    motions.clear();
    launched.clear();
    // A deathblow about to start reads its target's figure (`Commands::DeathblowStart` 0x00745E10: the target's
    // appearance and its playing animation, `GetPlayingAnimation` 0x006956B0), another creature's components: read
    // here, before the turn's own are held. The command at the queue's head is the one the step starts: no script runs
    // between here and the start.
    let blow = rules::rules(world)
        .orders(pass_id)
        .and_then(|o| o.commands.front())
        .filter(|c| c.kind == paragon_core::game::commands::DEATHBLOW)
        .and_then(|c| c.objects.first().copied());
    let blow_target = blow.and_then(|object| {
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
            Some((body, object))
        });
    if let Some((body, object)) = turn {
        let StepBodyReadOnlyItem {
            entity,
            at,
            tree,
            graph,
            rest,
            ..
        } = body;
        let (mut at, clip_tree, graph, has_rest) = (*at, tree.copied(), graph.cloned(), rest.is_some());
        // Its milliseconds are those since its last update (ObjectTimer +8, 0x006FA1D0).
        let update_ms = world.resource::<SliceState>().update_ms(object, frame_ms);
        let ground = crate::movement::ground::Ground::walk_of(world).cloned();
        with_body(world, entity, |world, performer, player, transitions, rows, walker| {
            with_rest(world, entity, has_rest, |world, rest| {
                with_clips(world, |world, clips| {
                    let ClipsHeld {
                        graphs,
                        assets,
                        names,
                        cache: made,
                        trace,
                    } = clips;
                    rules::with_scripts(world, |rules, install, cache, talks| {
                        // The creature as the rules have it: its step reads its place and facing there (`here`,
                        // `forward`), and its controller turns from its orientation vector as the rules last left it (a
                        // script's facing set before its turn, #417).
                        let began_facing = rules.place(object).map(|place| {
                            at.translation = place.position.glam();
                            at.rotation = crate::vector::yaw_rotation(place.orientation);
                            place.orientation
                        });
                        if let Some(facing) = began_facing {
                            walker.orientation = facing;
                        }
                        // A clip not fetched with the creature's is made for its figure's rest and scale.
                        let mut make = |file: &str, clip: &paragon_assets::Clip| {
                            let rest = rest.expect("a figure with its rest");
                            crate::creature::anim::figure_clip_in(
                                &mut &mut *assets,
                                &mut &mut *names,
                                &mut &mut *made,
                                install,
                                file,
                                clip,
                                &rest.0,
                                rest.1,
                                crate::creature::anim::Marks::Raised,
                            )
                        };
                        let mut host = CommandBody {
                            performer,
                            player,
                            transitions,
                            rows,
                            at: &mut at,
                            walker,
                            commands: queue,
                            entity,
                            clip_tree: clip_tree.as_ref(),
                            install,
                            talks,
                            ground: ground.as_ref(),
                            focus,
                            trace,
                            log,
                            graphs,
                            make_clip: &mut make,
                            figure: graph.as_ref().filter(|_| rest.is_some()),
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
                        // `SetPositionBase`). The drawing follows both (performer/places.rs `draw_places`).
                        if began_facing.is_some_and(|began| began != host.walker.orientation) {
                            rules.move_place(object, None, Some(host.walker.orientation));
                        }
                    })
                })
            })
        });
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
    /// Commands recorded while core owns the world, applied after the body is put back.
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

/// The figure's rest pose held apart from the app's world beside its body ([`with_body`]), where it has one: what a
/// clip fetched within the step is made for.
fn with_rest<T>(
    world: &mut World,
    entity: Entity,
    has_rest: bool,
    call: impl FnOnce(&mut World, Option<&crate::world::level::ClipRest>) -> T,
) -> Option<T> {
    if !has_rest {
        return Some(call(world, None));
    }
    // A rest pose has no default: an empty one is left in its place for the call.
    let placeholder = crate::world::level::ClipRest(Default::default(), Vec3::ONE);
    rules::body_scope_or(world, entity, placeholder, |world, rest| call(world, Some(&*rest)))
}

/// What a clip made within the step is put in, and the trace its lines go to, held apart from the app's world for the
/// step.
struct ClipsHeld<'a> {
    graphs: &'a mut Assets<AnimationGraph>,
    assets: &'a mut Assets<AnimationClip>,
    names: &'a mut crate::audio::creature_sound::ClipNames,
    cache: &'a mut crate::creature::anim::ClipCache,
    trace: &'a mut ScriptTrace,
}

/// [`ClipsHeld`] scoped out of the app's world for `call`, and put back after; none where one is missing.
fn with_clips<T>(world: &mut World, call: impl FnOnce(&mut World, ClipsHeld<'_>) -> T) -> Option<T> {
    world
        .try_resource_scope(|world, mut graphs: Mut<Assets<AnimationGraph>>| {
            world.try_resource_scope(|world, mut assets: Mut<Assets<AnimationClip>>| {
                world.try_resource_scope(|world, mut names: Mut<crate::audio::creature_sound::ClipNames>| {
                    world.try_resource_scope(|world, mut cache: Mut<crate::creature::anim::ClipCache>| {
                        world.try_resource_scope(|world, mut trace: Mut<ScriptTrace>| {
                            let held = ClipsHeld {
                                graphs: &mut graphs,
                                assets: &mut assets,
                                names: &mut names,
                                cache: &mut cache,
                                trace: &mut trace,
                            };
                            call(world, held)
                        })
                    })
                })
            })
        })
        .flatten()
        .flatten()
        .flatten()
        .flatten()
}

/// A creature's body held apart from the app's world across a rule over the whole world, at its turn in the world pass
/// (the seam's component scope, `rules::body_scope`, plan-b2c section 4): its performer, player, clip set, the rows its
/// plays record (on its object, `clipset::rows_holder`) and walker, each taken out in place and put back after `call`.
/// None where the creature has no such body. The rules read no body's rows within a creature's step (its own are the
/// host's to answer, [`paragon_core::game::carry_out::CommandHost::playing_row`]).
fn with_body<T>(
    world: &mut World,
    entity: Entity,
    call: impl FnOnce(
        &mut World,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut PlayingRows,
        &mut crate::world::level::Walker,
    ) -> T,
) -> Option<T> {
    // A performer has no default: the one held is replaced by a bare one for the call.
    let placeholder = Performer::new(AnimationNodeIndex::default(), Default::default());
    let holder = crate::creature::clipset::rows_holder(entity, world.get::<Draws>(entity));
    // The rows held out leave the body's trees in their place, which the rules ask whether a row of the object loops.
    let rows_left = world.get::<PlayingRows>(holder).map_or_default(PlayingRows::held_out);
    rules::body_scope_or(world, entity, placeholder, |world, performer| {
        rules::body_scope(world, entity, |world, player: &mut AnimationPlayer| {
            rules::body_scope(world, entity, |world, transitions: &mut ClipSet| {
                rules::body_scope_or(world, holder, rows_left, |world, rows: &mut PlayingRows| {
                    rules::body_scope(world, entity, |world, walker: &mut crate::world::level::Walker| {
                        call(world, performer, player, transitions, rows, walker)
                    })
                })
            })
        })
    })
    .flatten()
    .flatten()
    .flatten()
    .flatten()
}
