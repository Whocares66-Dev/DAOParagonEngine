//! Each creature's current command carried out on its entity, step by step (`carry_out`, over core's
//! `paragon_core::game::carry_out::step_commands`, whose rule it is: moves, turns, waits, a conversation begun, a
//! placeable used, a command a load put back resumed, a deathblow begun); and the creature's combat or exploring stance
//! and its being drawn as active.

use super::attack::Body;
use super::install_data::InstallData;
use super::objects::Draws;
use super::performer::{BLEND, MOVE_BLEND, Performer, combat_moves::play_overlay_for_weapons, weapons::sheathing};
use super::{ScriptTrace, creature_clock, rules, with_world_functions};
use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::vector::{ToCore, ToGlam};
use bevy::animation::graph::AnimationNodeIndex;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::carry_out::{self, Carrying, CommandHost, StepCx, step_commands};
use paragon_core::game::combat::{CreatureData, combat_state};
use paragon_core::game::commands::CommandData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::WorldState;
use paragon_core::world::game::Data;
use paragon_core::world::state::movement_controller::{HardStopped, MovementPathSetUp, PathCleared};
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;

/// The movement paths the rules cleared (told [`PathCleared`]: `MovementPath::Clear` 0x00A62F30, which
/// `CCCreature::RemoveFromArea` 0x006B6E60 runs on a creature's `Movement` at 0x006B6E93): the walker's path and search
/// dropped where it stands, no stop asked (`Walker::clear_path`). A creature with no walker here (not drawn) has no
/// path to clear.
pub(super) fn clear_paths(
    mut cleared: MessageReader<PathCleared>,
    mut creatures: Query<(&Draws, &mut crate::world::level::Walker)>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<u32>>,
) {
    asked.clear();
    asked.extend(cleared.read().map(|c| c.creature));
    if asked.is_empty() {
        return;
    }
    for (draws, mut walker) in &mut creatures {
        if draws.id_in(&ids).is_some_and(|id| asked.contains(&id)) {
            walker.clear_path();
        }
    }
}

/// The movement controllers the rules stopped hard (told [`HardStopped`]: `MovementController::HardStop` 0x00A63AF0,
/// which `GameModeLoading::PlaceParty` 0x006C73C0 runs on each creature of the party pool at 0x006C74C9): idle at once,
/// no stop clip (`performer::hard_stop`). A creature with no walker here (not drawn) has no controller to stop.
pub(super) fn hard_stops(
    mut commands: Commands,
    mut stopped: MessageReader<HardStopped>,
    mut creatures: Query<(Entity, &Draws, &mut crate::world::level::Walker), With<Performer>>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<u32>>,
) {
    asked.clear();
    asked.extend(stopped.read().map(|s| s.creature));
    if asked.is_empty() {
        return;
    }
    for (entity, draws, mut walker) in &mut creatures {
        if draws.id_in(&ids).is_some_and(|id| asked.contains(&id)) {
            super::performer::stops::hard_stop(&mut commands, entity, &mut walker);
        }
    }
}

/// The movement paths the rules set up (told [`MovementPathSetUp`]: `CCCreature::SetupMovementPath` 0x006A2A40, from
/// `CCCreature::SetLocation` 0x006B6BC0): the walker takes the model level read then (0x006A2AB5), the last told where
/// a creature was set up more than once. A creature with no walker here has no movement controller to set up
/// (`Movement` null, 0x006A2A4E).
pub(super) fn setup_movement_paths(
    mut set_up: MessageReader<MovementPathSetUp>,
    mut creatures: Query<(&Draws, &mut crate::world::level::Walker)>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<MovementPathSetUp>>,
) {
    asked.clear();
    asked.extend(set_up.read().copied());
    if asked.is_empty() {
        return;
    }
    for (draws, mut walker) in &mut creatures {
        let Ok(&ObjectId(object)) = ids.get(draws.0) else {
            continue;
        };
        if let Some(last) = asked.iter().rev().find(|s| s.creature == object) {
            walker.model_lod = last.model_level;
        }
    }
}

/// A creature in combat (its combat state set) stands and moves as its combat trees have it: their
/// pause its idle, their run its move at the appearance's Game_CbtSpeed (the engine's combat
/// movement, apr_base); out of combat its exploring pause and walk again. An idle creature takes up
/// the new idle at once; one under way keeps its clip until its command ends. The hero's walk cycle
/// and pause are walk.rs's (its Walker's), swapped the same way.
pub(super) fn stance(
    mut commands: Commands,
    state: Option<ResMut<WorldState>>,
    clock: Option<Res<WorldClock>>,
    pass: Option<Res<super::world_pass::PassCreature>>,
    install: Option<Res<crate::world::level::Install>>,
    mut frame: StanceFrame,
    mut replays: Option<MessageWriter<super::performer::play_rows::ReplayRow>>,
) {
    // Worksheet 1 is the merged abi_base table (core's animation::trees::mode_trees).
    const ABILITIES_WORKSHEET: i32 = 1;

    let (Some(mut state), Some(clock), Some(entity)) = (state, clock, pass.and_then(|p| p.entity)) else {
        return;
    };
    let Ok((draws, mut performer, mut player, mut transitions, mut walker, clip_tree)) = frame.bodies.get_mut(entity)
    else {
        return;
    };
    let (Ok((&ObjectId(object), creature)), Some(mut rows)) = (frame.objects.get(draws.0), frame.rows.of_mut(entity))
    else {
        return;
    };
    let now = clock.now as f32;
    // Consume this creature's requests even when it died before its turn.
    let asked = state.combat_body.extract_if(.., |(id, _)| *id == object);
    let Some(o) = creature.filter(|_| !frame.dead.as_ref().is_some_and(|dead| dead.0)) else {
        asked.for_each(drop);
        return;
    };
    let install = install.as_ref().map(|i| i.0.as_ref());
    let replay = (|| {
        if !performer.stance_known {
            // The creature's load.
            let keeps_drawn = o.combat.keeps_weapons_drawn();
            performer.stance_known = true;
            performer.stance_wanted =
                combat_state::combat_trees_at_load(o.combat.state(), keeps_drawn, o.combat.weapons_drawn());
        }
        for (_, change) in asked {
            match change {
                combat_state::BodyChange::Overlay { row, unless } => {
                    // `CCObject::IsAnimationActive` (0x00694E20): the row's clip has weight, as the playing animation
                    // (`GetPlayingAnimation` 0x006956B8, the recorded +0x13C) or the overlay under way.
                    let playing = Some(rows.current());
                    if !unless
                        .iter()
                        .any(|&r| is_animation_active(playing, performer.drawing, r, now))
                    {
                        let draw = row == combat_state::OVERLAY_DRAW;
                        play_overlay_for_weapons(&mut performer, &mut player, o.combat.weapons_drawn(), draw, now);
                    }
                }
                combat_state::BodyChange::Trees(on) => performer.stance_wanted = on,
            }
        }
        if performer.stance_wanted == performer.in_combat() {
            return None;
        }
        let fighting = performer.stance_wanted;
        let to = if fighting {
            performer.fighting
        } else {
            performer.exploring
        }?;
        // The animation playing (AnimBase +0x13C) and the file its row comes from, before and after the trees' order
        // changes: the exe replays it where the tree it is found in changed (0x006A82DA), whatever the animation is,
        // and not otherwise. The recorded row (`GetPlayingAnimation` 0x006956B8): the movement controller's 0 while it
        // walks, which no tree holds.
        let current = Some(rows.current()); // SetCombatTrees reads +0x13C at 0x006A80FF
        let file_of = |performer: &Performer, row: i32| {
            install
                .zip(clip_tree)
                .and_then(|(i, tree)| super::performer::clips::row_file(i, *tree, performer, row))
                .map(|(file, _)| file)
        };
        let before = current.and_then(|row| file_of(&performer, row));
        // `SetCombatTrees` (0x006A7F30): the list's moves with the creature's modes, and the combat flag. An appearance
        // whose ModelTree or CombatModelTree is empty has its trees left alone and nothing replayed (0x006A82DA is not
        // reached).
        let mut trees_touched = false;
        if let (Some(i), Some(tree)) = (install, clip_tree) {
            let data = InstallData::new(i, None);
            let appearance = paragon_core::animation::trees::AppearanceTrees::of(&data, tree.appearance);
            trees_touched = !appearance.model.is_empty() && !appearance.combat_model.is_empty();
            let modes: Vec<_> = o
                .modal
                .iter()
                .filter_map(|&ability| data.m2da_string(ABILITIES_WORKSHEET, "BlendTree", ability, ""))
                .filter(|tree| !tree.is_empty())
                .collect();
            // The body's list moved (the rows' own, the base's +0x64), and the clips followed.
            rows.trees_mut().set_combat_trees(fighting, &appearance, &modes);
            performer.clips.follow(rows.trees(), |set, row| {
                super::performer::clips::tree_file(i, *tree, set, row)
            });
        }
        performer.clips.set_combat_flag(fighting);
        let after = current.and_then(|row| file_of(&performer, row));
        // The root tree name of the animation playing, before and after (0x006A82DA), for the pause row as for any
        // other: its clip is that of the first tree of the list that has it.
        let replay = current.filter(|_| {
            trees_touched && paragon_core::game::performing::combat_trees_replay(before.as_deref(), after.as_deref()) // SetWeaponState's call of SetCombatTrees, 0x007A5020
        });
        performer.pause = to.pause;
        if performer.walk.is_some() {
            performer.walk = to.walk;
            performer.run = to.run;
        }
        if walker.walk.is_some() {
            walker.walk = to.walk.map(|(node, _)| node);
            walker.run = to.run.map(|(node, _)| node);
            walker.pause = Some(to.pause);
        }
        walker.walk_speed = to.speed;
        walker.clip_speed = to.clip_speed;
        walker.run_speed = to.run_speed;
        walker.run_clip_speed = to.run_clip_speed;
        match replay {
            Some(row) if row == crate::creature::clipset::PAUSE_ROW => {
                let blend =
                    std::time::Duration::from_secs_f32(1.0 / paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND);
                transitions
                    .play(&mut rows, &mut player, PAUSE_ROW, to.pause, blend)
                    .repeat();
                // The replay is `CCCreature::Play(anim, 1.0, 2.5, 1)` (0x006A8301), which lets go of the pair
                // (0x006AA820).
                commands.queue(move |world: &mut World| {
                    paragon_core::animation::sync_align::after_play(rules::rules_mut(world), object, PAUSE_ROW, true);
                });
                None
            }
            other => other,
        }
    })();
    if let (Some(row), Some(replays)) = (replay, replays.as_mut()) {
        replays.write(super::performer::play_rows::ReplayRow { object, row });
    }
}

#[derive(SystemParam)]
pub(super) struct StanceFrame<'w, 's> {
    bodies: Query<
        'w,
        's,
        (
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            Option<&'static crate::world::level::ClipTree>,
        ),
    >,
    objects: Query<'w, 's, (&'static ObjectId, Option<&'static CreatureData>)>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    dead: Option<Res<'w, super::world_pass::StanceDead>>,
}

/// A creature's body held apart from the app's world across a rule over the whole world, at its turn in the world pass
/// (the seam's component scope, `rules::body_scope`, plan-b2c section 4): its performer, player, clip set, the rows its
/// plays record (on its object, `clipset::rows_holder`) and walker, each taken out in place and put back after `call`.
/// None where the creature has no such body. The rules read no body's rows within a creature's step (its own are the
/// host's to answer, [`CommandHost::playing_row`]).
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

/// What the scripts made active (SetObjectActive) is drawn, the inactive hidden; what they
/// destroyed (DestroyObject) hidden too (sf-creatures: the entity is kept, only not drawn).
pub(crate) fn show_active(
    In(wanted): In<Vec<(Entity, Visibility)>>,
    mut objects: Query<(&mut Visibility, Option<&mut crate::creature::update_gate::UpdateGate>)>,
) {
    for (entity, wanted) in wanted {
        let Ok((mut visibility, gate)) = objects.get_mut(entity) else {
            continue;
        };
        if *visibility != wanted {
            // `SetVisible(true)` stores the throttle's wake-up value: the next update runs at once (0x006A5200).
            if wanted == Visibility::Inherited
                && let Some(mut gate) = gate
            {
                gate.wake();
            }
            *visibility = wanted;
        }
    }
}

/// [`show_active`]'s reading of the rules: each drawn object's visibility as the world and its room have it now.
pub(crate) fn active_wanted(
    world: &World,
    rooms: Res<crate::world::rooms::RoomVisibility>,
    objects: Query<
        (
            Entity,
            Option<&Draws>,
            Has<crate::conversation::cutscene::CutHidden>,
            Has<crate::conversation::line_camera::ShotHidden>,
        ),
        (With<Visibility>, super::objects::Drawing),
    >,
) -> Vec<(Entity, Visibility)> {
    if !rules::has_rules(world) {
        return Vec::new();
    }
    let rules = rules::rules(world);
    // Every frame: a cut's ChangeVisibility (CutHidden) comes and goes without the world changing.
    objects
        .iter()
        .map(|(entity, draws, cut_hidden, shot_hidden)| {
            // A drawing of no object (the walked entity before the hero is made) is out of the scene.
            let object = draws
                .and_then(|d| d.id(world))
                .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
            // Out of the scene (the band pass's show distance, or a deactivation, `SetActive` 0x00698CD0 hiding it as
            // the pass does, once its fade is over: `paragon_core::world::objects::scene::drawn`), or hidden by its
            // room, it is not drawn; its scripts and AI run on.
            let wanted = if paragon_core::world::objects::scene::drawn(rules, object)
                && paragon_core::world::creature::room_visibility::shown_in_its_room(rules, &rooms, object)
                && !cut_hidden
                && !shot_hidden
            {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            (entity, wanted)
        })
        .collect()
}

/// The parts of `carry_out` that are not the creature's update, for every creature each frame before the creatures'
/// updates: the living's movement tick, the client pass's (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160's
/// `UpdateMovement` 0x006BB890), which `GameModeController::Update` (0x00641F90) runs before `World_Update`. The tick
/// is the head of `UpdateMovement` (0x006BB8C6-0x006BB909), so it runs before the walk (movement/walk.rs), the
/// controller's update after it (0x006BB9CA): a walk the tick drops is not stepped that frame.
pub(crate) fn carry_out_frame(
    frame: Option<ClientFrame>,
    mut walkers: Option<ResMut<super::world_pass::ClientWalkers>>,
) {
    let released = walkers
        .as_mut()
        .map_or_else(Vec::new, |w| std::mem::take(&mut w.released));
    let Some(ClientFrame {
        time,
        clock,
        mode,
        mut creatures,
        ids,
        mut rows,
        mut trace_lines,
    }) = frame
    else {
        return;
    };
    let now = clock.now as f32;
    let held = !mode.runs_world() || clock.world_held() || clock.paused();
    for (entity, draws, mut performer, mut player, mut transitions, mut walker, gate) in &mut creatures {
        let Ok(&ObjectId(object)) = ids.get(draws.0) else {
            continue;
        };
        if released.contains(&object) {
            performer.carrying.blocked.release();
        }
        if walkers.as_ref().is_some_and(|w| w.dead.contains(&object)) {
            continue;
        }
        // The creature's movement tick (`CCCreature::UpdateMovement` 0x006BB890, `Carrying::movement_tick`), counted in
        // the update's whole milliseconds (`ftol(dt x 1000)` at 0x006BB8B0, which truncates; the dt is the throttle's,
        // `ThrottleUpdate` 0x006A5200: all the time since the last passing frame). Slot 0x160 is the client update of
        // every listed object, so a conversation's participant (`Frozen`), whom `CCCreature::Update` skips, goes on
        // counting; only a held world, a pause or a mode that does not run the world stops it.
        let tick_dt = (!held)
            .then(|| crate::creature::update_gate::UpdateGate::dt(gate, time.delta_secs()))
            .flatten();
        if let Some(dt) = tick_dt
            && performer
                .carrying
                .movement_tick(&mut walker.controller, paragon_core::ai::movement::controller_ms(dt))
        {
            trace_lines.push(format!("{now:.2} s: object {object} waits for a creature in its way"));
            let pause = performer.pause;
            if let Some(mut recorded) = rows.of_mut(entity) {
                transitions
                    .play(&mut recorded, &mut player, PAUSE_ROW, pause, BLEND)
                    .repeat();
            }
        }
    }
}

/// What the client pass's movement tick reads and writes of the app ([`carry_out_frame`]).
#[derive(SystemParam)]
pub(crate) struct ClientFrame<'w, 's> {
    time: Res<'w, Time>,
    clock: Res<'w, WorldClock>,
    mode: Res<'w, GameModeController>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            Option<&'static crate::creature::update_gate::UpdateGate>,
        ),
    >,
    ids: Query<'w, 's, &'static ObjectId>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    trace_lines: ResMut<'w, ScriptTrace>,
}

/// The current command of the creature whose turn it is in the world pass ([`super::world_pass::PassCreature`]) carried
/// out: its update's command step (`CCObject::StepCommands` 0x0073D320, `paragon_core::game::carry_out::step_commands`,
/// the last call of `CCCreature::Update`), after the step's head has ended a finished success
/// (`paragon_core::scripting::events::end_finished_command`, in the turn). The step's rule is core's; this gives it the
/// creature's components ([`CommandBody`]), an attack's and a use's questions of the body answered within it. Then the
/// projectiles the uses launched are made, the root motions the attacks asked for are put on their creatures, and the
/// clips the interactions asked for on their partners.
pub(crate) fn carry_out(world: &mut World, frame: &mut SystemState<StepFrame>, mut output: Local<StepOutput>) {
    if !rules::has_rules(world) || !world.contains_resource::<crate::world::level::Install>() {
        return;
    }
    let (Some(pass), Some(time)) = (
        world.get_resource::<super::world_pass::PassCreature>(),
        world.get_resource::<Time>(),
    ) else {
        return;
    };
    let (pass_id, pass_entity) = (pass.id, pass.entity);
    let frame_ms = time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND;
    let now = creature_clock(rules::rules(world));
    let log = super::script_trace();
    let focus = crate::camera::focus(world);
    let area = super::route::Area::new();
    let scene = area.scene();
    let StepOutput {
        shots,
        motions,
        launched,
    } = &mut *output;
    shots.clear();
    motions.clear();
    launched.clear();
    // What the step queues of the app's world while the rules have the whole world (a clip's root motion, the
    // controller let go), applied once the turn's body is put back, with the partners' clips after it, as the system's
    // commands were.
    let mut queue = CommandQueue::default();
    // A deathblow about to start reads its target's figure (`Commands::DeathblowStart` 0x00745E10: the target's
    // appearance and its playing animation, `GetPlayingAnimation` 0x006956B0), another creature's components: read
    // here, before the turn's own are held. The command at the queue's head is the one the step starts: no script runs
    // between here and the start.
    let blow = rules::rules(world)
        .orders(pass_id)
        .and_then(|o| o.commands.front())
        .filter(|c| c.kind == paragon_core::game::commands::DEATHBLOW)
        .and_then(|c| c.objects.first().copied());
    // The turn's own drawing, as the body query finds it: none where its entity is not of it (no performer).
    let (blow_target, turn) = {
        let Ok(f) = frame.get_mut(world) else {
            return;
        };
        let blow_target = blow.and_then(|target| {
            let drawing = f.objects.entity(target)?;
            let found = f.creatures.get(drawing).ok()?;
            Some(TargetFigure {
                object: target,
                look: found.8.map(|tree| tree.appearance),
                playing: f.rows.of(drawing)?.current(),
            })
        });
        let turn = pass_entity.and_then(|e| f.creatures.get(e).ok()).and_then(
            |(entity, draws, _, _, _, at, _, _, clip_tree, graph, rest)| {
                Some((
                    entity,
                    f.ids.get(draws.0).ok()?.0,
                    *at,
                    clip_tree.copied(),
                    graph.cloned(),
                    rest.is_some(),
                ))
            },
        );
        (blow_target, turn)
    };
    if let Some((entity, object, at, clip_tree, graph, has_rest)) = turn {
        // Its milliseconds are those since its last update (ObjectTimer +8, 0x006FA1D0).
        let update_ms = rules::rules(world).update_ms(object, frame_ms);
        let ground = crate::movement::ground::Ground::walk_of(world).cloned();
        let mut at = at;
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
                            commands: &mut queue,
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
                                ctx: super::route::Area::context(&scene, focus),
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
        super::abilities::projectile_launched_sound(rules, shots, projectile, &launched);
    }
    let Ok(StepFrame {
        install,
        mut creatures,
        mut rows,
        mut projectile_sounds,
        objects,
        ..
    }) = frame.get_mut(world)
    else {
        return;
    };
    // The root motions the attacks asked for: a side turn attack's placement, an interaction partner's clip.
    for ask in motions.drain(..) {
        let object = ask.object();
        if let super::attack::MotionAsk::PartnerClip {
            row,
            blend,
            looping,
            placement,
            ..
        } = ask
        {
            if let Some((entity, _, performer, mut player, mut transitions, at, walker, _, tree, ..)) =
                objects.entity(object).and_then(|e| creatures.get_mut(e).ok())
                && let Some((node, length)) = performer.clips.get(&row).copied()
                && let Some(mut recorded) = rows.of_mut(entity)
            {
                let fade = std::time::Duration::from_secs_f32(blend.seconds(length));
                let played = transitions.play(&mut recorded, &mut player, row, node, fade);
                if looping {
                    played.repeat();
                }
                if let (Some(placement), Some(tree)) = (placement, tree) {
                    queue.push(super::performer::effects::start_motion(
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        row,
                        length,
                        at.translation,
                        walker.orientation,
                        Some(placement),
                    ));
                }
            }
            continue;
        }
        let Some((entity, _, performer, _, _, at, walker, _, tree, ..)) =
            objects.entity(object).and_then(|e| creatures.get(e).ok())
        else {
            continue;
        };
        match ask {
            super::attack::MotionAsk::PartnerClip { .. } => {}
            super::attack::MotionAsk::Placed {
                row,
                seconds,
                placement,
                ..
            } => {
                if let Some(tree) = tree {
                    queue.push(super::performer::effects::start_motion(
                        entity,
                        &install.0,
                        tree,
                        performer,
                        row,
                        seconds,
                        at.translation,
                        walker.orientation,
                        Some(placement),
                    ));
                }
            }
        }
    }
    projectile_sounds.write_batch(shots.drain(..));
    queue.apply(world);
}

#[derive(Default)]
pub(crate) struct StepOutput {
    shots: Vec<crate::audio::creature_sound::ProjectileSound>,
    motions: Vec<super::attack::MotionAsk>,
    launched: Vec<(u32, paragon_core::game::cast::use_ability::Launched)>,
}

/// What the command step reads and writes of the app beside the turn's body ([`carry_out`]).
#[derive(SystemParam)]
pub(crate) struct StepFrame<'w, 's> {
    install: Res<'w, crate::world::level::Install>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut Transform,
            &'static mut crate::world::level::Walker,
            Option<&'static crate::creature::update_gate::UpdateGate>,
            Option<&'static crate::world::level::ClipTree>,
            Option<&'static AnimationGraphHandle>,
            Option<&'static crate::world::level::ClipRest>,
        ),
    >,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    projectile_sounds: MessageWriter<'w, crate::audio::creature_sound::ProjectileSound>,
    objects: super::ObjectDrawings<'w, 's>,
    ids: Query<'w, 's, &'static ObjectId>,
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

/// What a creature's command step asks of its body and the level ([`CommandHost`]): its components for the frame, the
/// install's files and the physics scene. The rule is core's; this plays the clips, places the root motion and the
/// drawing, and asks the level's searches and rays.
struct CommandBody<'a> {
    performer: &'a mut Performer,
    player: &'a mut AnimationPlayer,
    transitions: &'a mut ClipSet,
    /// The rows its plays record (core's `PlayingRows`, held out of its object with the clip set).
    rows: &'a mut PlayingRows,
    /// The creature's place and the bearing of its orientation vector, the rules' as its step began: what its step
    /// reads of where it stands and faces.
    at: &'a mut Transform,
    walker: &'a mut crate::world::level::Walker,
    /// What the step queues of the app's world, applied once the rules let it go.
    commands: &'a mut CommandQueue,
    entity: Entity,
    clip_tree: Option<&'a crate::world::level::ClipTree>,
    install: &'a paragon_assets::Index,
    talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    ground: Option<&'a crate::movement::ground::Ground>,
    focus: Option<paragon_core::math::Vec3>,
    trace: &'a mut ScriptTrace,
    /// PARAGON_SCRIPT_TRACE: the trace's lines logged too.
    log: bool,
    /// What a clip not fetched with the creature's is made with ([`CommandHost::fetch_clips`]): the animation graphs,
    /// the maker of a file's clip for the figure's rest and scale, and the figure's own graph, where it has one and a
    /// rest pose.
    graphs: &'a mut Assets<AnimationGraph>,
    make_clip: &'a mut dyn FnMut(&str, &paragon_assets::Clip) -> Handle<AnimationClip>,
    figure: Option<&'a AnimationGraphHandle>,
    /// The target of the deathblow at its queue's head, as its figure shows it.
    blow_target: Option<TargetFigure>,
    /// What the step asks of another creature's body, done once the turn's own components are let go: an interaction's
    /// clip on its partner.
    motions: &'a mut Vec<super::attack::MotionAsk>,
    /// The projectiles' sounds of the frame (an attack's shot), written once the creatures are done.
    shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    /// The projectiles the uses launched, heard once the turn's components are let go.
    launched: &'a mut Vec<(u32, paragon_core::game::cast::use_ability::Launched)>,
}

/// The carriers' shared host (abilities.rs's `Host`) over a creature's components as the command step's host holds
/// them, `own` what one carrier's own questions need beside, handed to `run`.
macro_rules! carrier_host {
    ($body:ident, $now:expr, $ms:expr, $own:expr, $run:expr) => {{
        let own = $own;
        let mut caster = super::abilities::Caster {
            at: &$body.at,
            tree: $body.clip_tree.copied(),
            walker: &mut *$body.walker,
            performer: Some(&mut *$body.performer),
            player: Some(&mut *$body.player),
            transitions: Some(&mut *$body.transitions),
            rows: Some(&mut *$body.rows),
        };
        let mut host = super::abilities::Host {
            ground: $body.ground,
            focus: $body.focus,
            now: $now,
            ms: $ms,
            install: $body.install,
            talks: $body.talks,
            trace: &mut *$body.trace,
            log: $body.log,
            body: &mut caster,
            own,
        };
        ($run)(&mut host);
    }};
}

/// A deathblow's target as its figure shows it when the attacker's turn begins: its apr_base row and the animation it
/// plays.
#[derive(Clone, Copy)]
struct TargetFigure {
    object: u32,
    look: Option<i32>,
    playing: i32,
}

impl CommandHost<AnimationNodeIndex> for CommandBody<'_> {
    fn parts(&mut self) -> (&mut Carrying, &mut MovementController<AnimationNodeIndex>) {
        (&mut self.performer.carrying, &mut self.walker.controller)
    }

    fn here(&self) -> CoreVec3 {
        self.at.translation.core()
    }

    fn forward(&self) -> CoreVec3 {
        (self.at.rotation * Vec3::Y).core()
    }

    fn posed(&self) -> bool {
        self.performer.pose.is_some()
    }

    fn strafes(&self) -> bool {
        self.walker.strafe.is_some()
    }

    fn has_clip(&self, row: i32) -> bool {
        self.performer.clips.contains_key(&row)
    }

    fn fly_clip(&self, row: i32) -> Option<carry_out::FlyClip> {
        fly_clip(self.install, self.clip_tree, &*self.performer, row)
    }

    fn step_seconds(&self, world: &paragon_core::world::World, object: u32, row: i32) -> f32 {
        super::performer::stepping::step_seconds(self.install, self.talks, world, object, &*self.performer, row)
    }

    fn clip_seconds(&self, row: i32) -> Option<f32> {
        super::performer::stepping::own_clip_seconds(self.install, &*self.performer, row)
    }

    fn played_clip_seconds(&self, row: i32) -> Option<f32> {
        self.performer.clips.get(&row).map(|&(_, seconds)| seconds)
    }

    fn playing_row(&self) -> i32 {
        self.rows.current()
    }

    fn stop_left(&self, world: &paragon_core::world::World, object: u32) -> f32 {
        super::approach::stop_left(
            self.install,
            world,
            object,
            None,
            &*self.walker,
            Some(&*self.performer),
            Some(&*self.player),
        )
    }

    fn use_spot(
        &self,
        grid: &WalkGrid,
        world: &paragon_core::world::World,
        target: u32,
        user: CoreVec3,
        personal_space: f32,
        eye: f32,
        retry: bool,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::math::Vec2> {
        let ground = crate::movement::ground::walk_scene();
        crate::world::doors::use_spot(
            self.install,
            grid,
            world,
            target,
            ground.as_ref(),
            user.glam(),
            personal_space,
            eye,
            retry,
            probe,
        )
        .map(ToCore::core)
    }

    fn jump_spot(
        &self,
        grid: &WalkGrid,
        at: CoreVec3,
        reach: f32,
        reachable: bool,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<CoreVec3> {
        crate::movement::walk::safe_location::safe_spot(grid, at.to_array(), reach, reachable, None, probe)
            .map(CoreVec3::from_array)
    }

    fn sees(&self, ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>, target: u32) -> bool {
        let ground = crate::movement::ground::walk_scene();
        super::attack::shot_sight(ground.as_ref(), ray, target)
    }

    fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        self.ground.is_none_or(|g| g.views(world, a, b))
    }

    fn play_pause(&mut self) {
        let pause = self.performer.pause;
        self.transitions
            .play(self.rows, self.player, PAUSE_ROW, pause, BLEND)
            .repeat();
    }

    fn enter_idle(&mut self) {
        // `EnterIdle` 0x00A6ABF0: the pause over the movement tree (0x00A6AC81).
        if let Some(pause) = self
            .transitions
            .enter_idle(self.rows, self.player, self.performer.pause, MOVE_BLEND)
        {
            pause.repeat();
        }
    }

    fn begin_move(&mut self) {
        self.performer
            .begin_move(self.walker, self.player, self.transitions, self.rows);
    }

    fn set_weapon_state(&mut self, world: &mut paragon_core::world::World, object: u32, mode: i32, now: f32) {
        super::performer::weapons::set_weapon_state(world, self.performer, self.player, object, mode, now);
    }

    fn let_clip_run_out(&mut self, row: Option<i32>) {
        let row = row.unwrap_or_else(|| self.rows.current()); // 0x006956B8
        super::performer::stepping::let_clip_run_out(
            &*self.performer,
            &mut *self.transitions,
            &*self.player,
            self.rows.trees(),
            &InstallData::new(self.install, None),
            row,
        );
    }

    fn play_looping(&mut self, row: i32) {
        if let Some(&(node, _)) = self.performer.clips.get(&row) {
            self.transitions.play(self.rows, self.player, row, node, BLEND).repeat();
        }
    }

    fn play_row(&mut self, row: i32, blend: paragon_core::game::commands::animation::Blend, looping: bool) {
        super::performer::stepping::play_row(
            self.performer,
            self.transitions,
            self.rows,
            self.player,
            row,
            blend,
            looping,
        );
    }

    fn clip_placed(&mut self, row: i32, seconds: f32, placement: paragon_core::game::sync::Placement) {
        // Only a clip with a gob track moves the creature.
        if let Some(tree) = self.clip_tree {
            self.commands.push(super::performer::effects::start_motion(
                self.entity,
                self.install,
                tree,
                &*self.performer,
                row,
                seconds,
                self.at.translation,
                self.walker.orientation,
                Some(placement),
            ));
        }
    }

    fn play_on_partner(
        &mut self,
        partner: u32,
        row: i32,
        blend: paragon_core::game::commands::animation::Blend,
        looping: bool,
        placement: Option<paragon_core::game::sync::Placement>,
    ) {
        self.motions.push(super::attack::MotionAsk::PartnerClip {
            object: partner,
            row,
            blend,
            looping,
            placement,
        });
    }

    fn fetch_clips(&mut self, row: i32) {
        /// The most rows of a chain made ready: a clip and what it hands on to, as far as core's `death_chain_lengths`
        /// walks.
        const CHAIN_ROWS: usize = 6;
        let (Some(graph), Some(tree)) = (self.figure, self.clip_tree) else {
            return;
        };
        let data = InstallData::new(self.install, None);
        let mut at = row;
        for _ in 0..CHAIN_ROWS {
            super::performer::clips::load_row_with(
                self.install,
                self.graphs,
                self.make_clip,
                graph,
                *tree,
                self.performer,
                at,
            );
            at = paragon_core::game::performing::row_transition(&data, at);
            if at <= 0 {
                break;
            }
        }
    }

    fn deathblow_figures(&self, target: u32) -> carry_out::DeathblowFigures {
        let seen = self.blow_target.filter(|figure| figure.object == target);
        carry_out::DeathblowFigures {
            // The gore option taken as on (the game's default; its byte, 0x00838210, is not identified).
            gore: true,
            built_wield: self.performer.wield,
            attacker_look: self.clip_tree.map(|tree| tree.appearance),
            target_look: seen.and_then(|figure| figure.look),
            target_playing: seen.map(|figure| figure.playing),
        }
    }

    fn random(&mut self) -> u32 {
        self.performer.random()
    }

    fn sheathing(
        &mut self,
        world: &mut paragon_core::world::World,
        object: u32,
        command: &CommandData,
        now: f32,
    ) -> Option<f32> {
        sheathing(
            world,
            self.performer,
            self.player,
            self.transitions,
            self.rows,
            object,
            command,
            now,
        )
    }

    fn controller_off_at(&mut self, at: f32) {
        let entity = self.entity;
        self.commands.push(move |world: &mut World| {
            if let Ok(mut drawing) = world.get_entity_mut(entity) {
                drawing.insert(super::death::ControllerOffAt(at));
            }
        });
    }

    fn end_commands(&mut self, world: &mut paragon_core::world::World, object: u32) {
        crate::movement::command_end::apply_ends_of(world, object, self.walker);
    }

    fn pause_at_end(&mut self) {
        Body {
            performer: &mut *self.performer,
            player: &mut *self.player,
            transitions: &mut *self.transitions,
            rows: &mut *self.rows,
            walker: &mut *self.walker,
        }
        .stand_blended(super::attack::PAUSE_ROW);
    }

    fn attacking(
        &mut self,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut dyn paragon_core::game::swing::carry_out::AttackHost),
    ) {
        let own = super::attack::Shown {
            shots: &mut *self.shots,
            motions: &mut *self.motions,
        };
        carrier_host!(self, now, ms, own, |host: &mut super::abilities::Host<
            '_,
            '_,
            super::attack::Shown<'_>,
        >| run(host));
    }

    fn using(
        &mut self,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut dyn paragon_core::game::cast::use_ability::UseHost),
    ) {
        carrier_host!(self, now, ms, (), |host: &mut super::abilities::Host<'_, '_, ()>| run(
            host
        ));
    }

    fn launched(&mut self, projectile: u32, launched: &paragon_core::game::cast::use_ability::Launched) {
        self.launched.push((projectile, launched.clone()));
    }

    fn say(&mut self, line: String) {
        self.trace.push(line);
    }

    fn log(&mut self, line: &str) {
        if self.log {
            info!("{line}");
        }
    }

    fn info(&mut self, line: &str) {
        info!("{line}");
    }

    fn debug(&mut self, line: &str) {
        debug!("{line}");
    }
}

/// A flight clip's events as `CSSubActionHandler::Fly` (0x007A2B60) reads them: the creature's node for the row
/// (`AnimBase::FindNodeByAnimationId`), none where it has none; its first event 0x23 (collision off) and 0x24 (impact)
/// in milliseconds, -1 for none (`AnimBase::ClipEventsEntry::GetEventTimeMs` 0x00A38780, CALLs at 0x007A2F7A and
/// 0x007A2F9D), and its length (`CCCreature::AnimationLength`).
fn fly_clip(
    install: &paragon_assets::Index,
    clip_tree: Option<&crate::world::level::ClipTree>,
    performer: &Performer,
    row: i32,
) -> Option<carry_out::FlyClip> {
    /// `GetEventTimeMs`'s answer for a clip with no such event.
    const NO_EVENT: i32 = -1;
    /// `OnAnimationEvent`'s case 0x23 (0x006C0BF0): the controller turned off.
    const COLLISION_OFF_EVENT: u32 = 0x23;
    /// The flight's impact, whose share of the clip ends the placement's ease (0x007A2F9D).
    const IMPACT_EVENT: u32 = 0x24;
    let &(_, seconds) = performer.clips.get(&row)?;
    let file =
        clip_tree.and_then(|tree| super::performer::clips::row_file(install, *tree, performer, row).map(|(f, _)| f));
    let event = |id: u32| {
        file.as_deref()
            .and_then(|f| super::performer::clips::clip_event_ms(install, f, id))
            .unwrap_or(NO_EVENT)
    };
    Some(carry_out::FlyClip {
        collision_ms: event(COLLISION_OFF_EVENT),
        impact_ms: event(IMPACT_EVENT),
        length_ms: (seconds * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32,
    })
}

/// PARAGON_MOVE="tag,x,y": the creature of that tag is given CommandMoveToLocation to (x, y) in the
/// game's coordinates once the area is up, for trying moves where no script asks for one: ordered to the rules (core's
/// `HostOrders`), which give it at the next frame's head and say what they did.
pub(super) fn test_move(
    mut orders: ResMut<paragon_core::app::host_orders::HostOrders>,
    time: Res<Time>,
    mut done: Local<bool>,
) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    let Ok(spec) = std::env::var("PARAGON_MOVE") else {
        return;
    };
    let Some((tag, x, y)) = carry_out::parse_move(&spec) else {
        warn!("PARAGON_MOVE wants \"tag,x,y\"");
        return;
    };
    orders.test_move(tag, x, y);
}

use paragon_core::game::performing::is_animation_active;

/// The sub-actions a save takes of an object's command under way where the list alone does not say them: an
/// ExecuteEffect's pose, made of the effect shown (`executing_effect_subactions`); every other command's are its
/// list's.
pub(crate) fn live_of(
    world: &bevy::ecs::world::World,
) -> impl Fn(u32, &CommandData) -> Option<Vec<paragon_core::game::commands::Subaction>> + '_ {
    let script = rules::has_rules(world).then(|| rules::rules(world));
    move |object, command| {
        if command.kind != paragon_core::game::commands::EXECUTE_EFFECT {
            return None;
        }
        paragon_core::game::effects::animation::executing_effect_subactions(script?, object) // 0x00743C70, the save's write of the sub-action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::world_pass::PassCreature;
    use paragon_core::world::state::object::ObjectType;

    /// How many of the creatures' bodies read as added, at each run of the check after the step.
    #[derive(Resource, Default)]
    struct AddedSeen(Vec<usize>);

    /// Fixture: a wield the creature's figure was built with, which no default body has.
    const WIELD: i32 = 3;
    /// Fixture: the node of a run cycle its walker holds, which no default walker has.
    const RUN: usize = 7;

    /// When a creature's command step runs at its turn, its body (its performer, player, clip set, walker and drawing)
    /// shall be left on its drawing as the step left it, and no part of it shall read as added to a system after the
    /// step.
    #[test]
    fn a_command_step_leaves_the_creatures_body_in_place_and_not_added() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut made = paragon_core::world::World::default();
        let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
        let id = made.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), made);
        app.insert_resource(crate::world::level::Install(install))
            .init_resource::<Time>()
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<ScriptTrace>()
            .init_resource::<Assets<AnimationGraph>>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<crate::audio::creature_sound::ClipNames>()
            .init_resource::<crate::creature::anim::ClipCache>()
            .init_resource::<AddedSeen>()
            .add_message::<crate::audio::creature_sound::ProjectileSound>();
        let mut performer = Performer::new(AnimationNodeIndex::new(0), Default::default());
        performer.wield = WIELD;
        let walker = crate::world::level::Walker {
            run: Some(AnimationNodeIndex::new(RUN)),
            ..Default::default()
        };
        let creature = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            id,
            (
                performer,
                AnimationPlayer::default(),
                ClipSet::default(),
                Transform::default(),
                walker,
            ),
        );
        app.insert_resource(PassCreature {
            id,
            entity: Some(creature),
            ..Default::default()
        });
        let check = |added: Query<
            (),
            Or<(
                Added<Performer>,
                Added<AnimationPlayer>,
                Added<ClipSet>,
                Added<Transform>,
                Added<crate::world::level::Walker>,
            )>,
        >,
                     mut seen: ResMut<AddedSeen>| seen.0.push(added.iter().count());
        app.add_systems(Update, (carry_out, check).chain());
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<AddedSeen>().0,
            [1, 0],
            "added at the spawn, not by the step"
        );
        let body = app.world().entity(creature);
        assert_eq!(body.get::<Performer>().map(|p| p.wield), Some(WIELD));
        assert_eq!(
            body.get::<crate::world::level::Walker>().and_then(|w| w.run),
            Some(AnimationNodeIndex::new(RUN))
        );
    }

    /// When the rules clear a creature's movement path, stop its movement controller hard and set its path up in a
    /// frame (`MovementPath::Clear` 0x00A62F30, `MovementController::HardStop` 0x00A63AF0,
    /// `CCCreature::SetupMovementPath` 0x006A2A40, each told to the host), its walker shall have each done in that
    /// frame's update, with the model level of the last set-up told.
    #[test]
    fn the_walkers_orders_are_carried_out_in_the_frame_they_are_told() {
        /// Fixture: the model levels of two set-ups told in one frame.
        const FIRST_LEVEL: i32 = 1;
        const LAST_LEVEL: i32 = 2;
        let mut made = paragon_core::world::World::default();
        let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
        let id = made.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), made);
        app.add_systems(Update, (clear_paths, hard_stops, setup_movement_paths).chain());
        let walker = crate::world::level::Walker {
            controller: MovementController {
                path: vec![CoreVec3::ZERO],
                running: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let creature = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            id,
            (Performer::new(AnimationNodeIndex::new(0), Default::default()), walker),
        );
        {
            let w = crate::scripting::rules::rules_mut(app.world_mut());
            w.tell(PathCleared { creature: id });
            w.tell(HardStopped { creature: id });
            for level in [FIRST_LEVEL, LAST_LEVEL] {
                w.tell(MovementPathSetUp {
                    creature: id,
                    model_level: Some(level),
                });
            }
        }
        app.update();
        let walker = app.world().get::<crate::world::level::Walker>(creature).unwrap();
        assert!(walker.path.is_empty(), "its path cleared");
        assert!(!walker.running, "its controller stopped hard");
        assert_eq!(walker.model_lod, Some(LAST_LEVEL), "the last set-up's level");
    }
}
