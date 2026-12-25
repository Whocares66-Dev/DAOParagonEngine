//! Clip loading and animation setup for a newly drawn creature.

use super::Drawing;
use crate::world::level::creature_spawn::{ClipRest, ClipTree, Creature, EyeBind};
use crate::world::level::hero::{StrafeClips, Walker};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::game::performing::{DRAWS, TRANSITIONS, UPPER};
use paragon_data::tables::Tables;
use std::sync::Arc;

/// Options for [`build_creature_body`]: facing rotation, hero-only startup overrides, bare-model fallback, and initial row.
#[derive(Default)]
pub(in crate::world::level) struct BodyOptions<'a> {
    pub(in crate::world::level) turn: Quat,
    pub(in crate::world::level) walk_override: Option<&'a str>,
    pub(in crate::world::level) appearance_override: Option<i32>,
    pub(in crate::world::level) allow_missing_pause: bool,
    pub(in crate::world::level) start: Option<i32>,
}

/// Animation graph, playback state, movement controller, and look-at rig built for a creature's figure.
pub(in crate::world::level) struct BuiltBody {
    pub(in crate::world::level) graph: Handle<AnimationGraph>,
    pub(in crate::world::level) player: AnimationPlayer,
    pub(in crate::world::level) clip_tree: ClipTree,
    pub(in crate::world::level) animated: bool,
    pub(in crate::world::level) performer: Option<crate::scripting::performer::Performer>,
    pub(in crate::world::level) walker: Walker,
    pub(in crate::world::level) clipset: Option<crate::creature::clipset::ClipSet>,
    pub(in crate::world::level) rows: Option<paragon_core::animation::playing::PlayingRows>,
    pub(in crate::world::level) look: Option<crate::creature::lookat::LookAt>,
}

impl BuiltBody {
    /// Attaches the built body components onto `entity` (and `LookAt` / `FaceRig` onto `built.figure`).
    pub(in crate::world::level) fn insert_onto(
        self,
        commands: &mut Commands,
        entity: Entity,
        built: &Creature,
        start: bool,
    ) {
        if start {
            commands
                .entity(entity)
                .insert(crate::scripting::performer::play_rows::StartRow::New);
        }
        if let (Some(performer), Some(clipset), Some(rows)) = (self.performer, self.clipset, self.rows) {
            commands.entity(entity).insert((
                self.player,
                (clipset, rows),
                AnimationGraphHandle(self.graph),
                ClipRest(built.rest.clone(), built.animation_scale, built.rest_rotations.clone()),
                EyeBind(built.bind.clone()),
                self.clip_tree,
                performer,
                self.walker,
            ));
            if let Some(look) = self.look {
                commands.entity(built.figure).insert(look);
            }
            if let Some(face) = built.face.clone() {
                commands.entity(built.figure).insert(face);
            }
        } else {
            if self.animated {
                commands.entity(entity).insert((
                    self.player,
                    AnimationGraphHandle(self.graph),
                    ClipRest(built.rest.clone(), built.animation_scale, built.rest_rotations.clone()),
                    EyeBind(built.bind.clone()),
                    self.clip_tree,
                ));
            }
            commands.entity(entity).insert(self.walker);
        }
    }
}

/// Part of `CCCreature::BuildModel` (0x006BDC70): builds the animation graph, movement trees, combat stance, look-at
/// rig, and initial pause play for any creature (hero or NPC).
pub(in crate::world::level) fn build_creature_body(
    d: &mut Drawing<'_, '_, '_, '_>,
    built: &Creature,
    opts: BodyOptions<'_>,
) -> Option<BuiltBody> {
    let _phase = paragon_assets::profile::phase("animate_creature (self)");
    let install = d.loader.install;
    // Animated by its trees, a humanoid or not (the rat, the wolves, the wisps), where it has
    // a skeleton and an appearance; the hero's initial placeholder figure before scripts run (#129)
    // still builds its movement speeds and optional walk clip via `allow_missing_pause`.
    if !opts.allow_missing_pause && (built.models.is_empty() || built.appearance.is_none()) {
        return None;
    }
    // Each clip as Bevy's once, with its length, for the creatures it is made the same for (anim::ClipKey), in the
    // area's cache, which the rows a creature fetches later take theirs from too (`creature::anim::figure_clip`).
    // Made on the pool (a pure function of the clip, the rest and the clip's events file), under a handle reserved
    // now.
    let shared = &d.loader.shared;
    let mut clip_rest = None;
    // The clips that are not the normal tree's by their own flags (AnimationIsAdditive, AnimationIsOverride): the
    // additive and override layers' (creature::anim::Layers).
    let mut sampled: HashMap<AssetId<AnimationClip>, Sampling> = HashMap::default();
    let mut make = |name: &str| -> Option<(Handle<AnimationClip>, f32)> {
        let clip = paragon_data::animation_clips::read_clip(install, name).ok()?;
        let sampling = Sampling::of(clip.additive, clip.is_override);
        let key = crate::creature::anim::ClipKey::new(
            name,
            &clip,
            &built.rest,
            built.animation_scale,
            crate::creature::anim::Marks::Raised,
        );
        let length = clip.length;
        let made = d.cache.get_or_make(key, length, || {
            let handle = d.clips.reserve_handle();
            d.names.insert(&handle, name, length);
            let name = name.to_owned();
            let rest = Arc::clone(clip_rest.get_or_insert_with(|| Arc::new(built.rest.clone())));
            let install = Arc::clone(shared);
            let scale = built.animation_scale;
            let waiting = crate::world::pool::spawn(move || {
                paragon_assets::profile::on_pool(|| {
                    let mut c = {
                        let _phase = paragon_assets::profile::phase("anim::bevy_clip");
                        crate::creature::anim::bevy_clip_scaled(&clip, &rest, scale)
                    };
                    let _phase = paragon_assets::profile::phase("creature_sound::add_events");
                    crate::audio::creature_sound::add_events(&install, &name, &mut c);
                    c
                })
            });
            d.made_clips.push((handle.clone(), waiting));
            handle
        });
        sampled.insert(made.0.id(), sampling);
        Some(made)
    };
    // Each animation's clip from the creature's trees (core's anb::ClipOf): 1 the pause, where its trees have one.
    // A creature with a model plays its rows whatever its trees hold (`CCCreature::AnimationStepLength` 0x006957A0
    // tests only for the model's AnimBase), so one without a pause still has all its other rows
    // (`anim::creature_graph`).
    let appearance = built.appearance.or(opts.appearance_override).unwrap_or(1);
    // Its movement trees and speeds (apr_base, `MovementAnimController::LoadAppearance` 0x00A6B2B0).
    let moves = paragon_core::ai::movement::load_appearance(
        &crate::scripting::install_data::InstallData::new(install, None),
        appearance,
        built.gender,
        &crate::creature::trees::has_resource(install),
    );
    let clip_of = |id: i32| built.appearance.and_then(|a| install.anim_clip(a, built.gender, id));
    let pause_file_name = clip_of(1);
    let pause = pause_file_name.as_deref().and_then(&mut make);
    let has_pause = pause.is_some() || (built.appearance.is_some() && !built.models.is_empty());
    let mut chosen = Vec::new();
    // Its combat stance: its combat trees' pause and run (anim_base rows 1 and 70), where they
    // differ from exploring's.
    let combat_of = |id: i32| {
        built
            .appearance
            .and_then(|a| install.anim_clip_combat(a, built.gender, id))
    };
    // The clip of a row in the creature's animation set as its list holds it (`creature::trees`): the first tree of
    // the list that has the row, else core's lookup (the row's Replacement). The weapons' trees (OW.anb, WS.anb,
    // Staff.anb and the rest, with anim_combat's rows: the ready pause, swings and casts) come before the
    // creature's own CombatModelTree (the unarmed one) once the weapons are drawn (`UpdateWeaponTrees` 0x006A56B0),
    // whatever the combat trees.
    let ctree = ClipTree {
        appearance: built.appearance.unwrap_or(1),
        gender: built.gender,
    };
    let tree_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
        crate::scripting::performer::clips::tree_clip(install, set, id)
    };
    let (base, fighting) = (&built.arrangements[0], &built.arrangements[1]);
    let combat_pause_file_name = built
        .appearance
        .and_then(|_| tree_in(fighting, 1).or_else(|| combat_of(1)))
        .filter(|f| Some(f) != pause_file_name.as_ref());
    let combat_pause = combat_pause_file_name.as_deref().and_then(&mut make);
    let movement_tree_file = moves.movement_tree_file();
    let combat_tree_file = moves.combat_move_tree_file();
    let combat_run = combat_tree_file
        .as_deref()
        .and_then(|t| install.tree_node_clip(t, "runf"))
        .or_else(|| combat_of(70))
        .as_deref()
        .and_then(&mut make);
    // #34: the run cycle, its trees' runf (anim_base row 70), for the moves that run.
    let run_file = movement_tree_file
        .as_deref()
        .and_then(|t| install.tree_node_clip(t, "runf"))
        .or_else(|| clip_of(70));
    let run = run_file.as_deref().and_then(&mut make);
    let walk_file = opts
        .walk_override
        .map(str::to_owned)
        .or_else(|| crate::creature::trees::walk_file(install, &moves.movement_tree));
    let walk = walk_file.as_deref().and_then(&mut make);
    let walk_back = movement_tree_file
        .as_deref()
        .and_then(|t| install.tree_node_clip(t, "walkb"))
        .as_deref()
        .and_then(&mut make);
    let mut chosen_files: Vec<(String, usize)> = Vec::new();
    let action_clips = if built.appearance.is_some() {
        crate::creature::trees::action_clips(install, &built.arrangements, pause_file_name.as_deref(), |file| {
            let made = make(file)?;
            let slot = chosen.len();
            chosen_files.push((file.to_owned(), slot));
            chosen.push(made);
            Some(slot)
        })
    } else {
        Vec::new()
    };
    // Draw and sheathe, including upper-body equip and unequip (108, 109) on the move: preload each unique `.ani`
    // across arrangements into `chosen_files` (never stamped onto rows of another arrangement).
    let mut draw_rows: Vec<i32> = Vec::new();
    for row in DRAWS.into_iter().chain(UPPER) {
        for set in &built.arrangements {
            let Some(file) = tree_in(set, row) else {
                continue;
            };
            if !draw_rows.contains(&row) {
                draw_rows.push(row);
            }
            if pause_file_name.as_deref() == Some(file.as_str())
                || chosen_files.iter().any(|(existing, _)| existing == &file)
            {
                continue;
            }
            if let Some(made) = make(&file) {
                let slot = chosen.len();
                chosen_files.push((file, slot));
                chosen.push(made);
            }
        }
    }
    let combat_pause_at = combat_pause.map(|c| {
        let slot = chosen.len();
        if let Some(file) = &combat_pause_file_name {
            chosen_files.push((file.clone(), slot));
        }
        chosen.push(c);
        slot
    });
    // Transition clips for exploring (`MovementTree`) and combat (`CombatMoveTree`, e.g. Dragons / Desire Demon).
    // `MovementAnimController::PlayTransition` (0x00A6A300, `MovementAnimController.cpp:372-382`) only plays a row
    // whose exact node belongs to the active movement tree that owns `"Transition"` (`transitionTree == clipTree`),
    // never `anim_base.gda` `Replacement` fallbacks (which would populate transitions for creatures without them, such
    // as Mabari dogs, with looping `rnf`/`wkf` or idle `p` clips).
    let mut tree_transitions = |tree_file: &str| -> Vec<(i32, String, Handle<AnimationClip>, f32)> {
        if !install
            .animation_tree(tree_file)
            .is_some_and(|tree| tree.find("Transition").is_some())
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        for row in TRANSITIONS {
            if let Some(file) = install.anim_clip_in_tree(tree_file, row)
                && let Some((handle, length)) = make(&file)
            {
                out.push((row, file, handle, length));
            }
        }
        out
    };
    let explore_transitions = movement_tree_file
        .as_deref()
        .map_or_else(Vec::new, &mut tree_transitions);
    let combat_transitions = combat_tree_file.as_deref().map_or_else(Vec::new, &mut tree_transitions);
    // The run's lean clips (`MovementAnimController::ComputeRunLean` 0x00A6A9A0 asks the active movement tree for
    // exact `RunLeanLeft` = 66 and `RunLeanRight` = 65 without `Replacement` fallback).
    let lean_clips = movement_tree_file.as_deref().and_then(|tree| {
        let left = install.anim_clip_in_tree(tree, 66).as_deref().and_then(&mut make)?;
        let right = install.anim_clip_in_tree(tree, 65).as_deref().and_then(&mut make)?;
        Some((left, right))
    });
    // The combat movement tree's strafe leaves (partial sets supported: Bears/Spiders/Ogres/Dragons/Golems).
    let strafe_handles: [Option<(Handle<AnimationClip>, f32)>; 6] = match combat_tree_file.as_deref() {
        Some(tree) => ["walkf", "walkfl", "walkfr", "walkb", "walkbl", "walkbr"]
            .map(|name| install.tree_node_clip(tree, name).as_deref().and_then(&mut make)),
        None => [None, None, None, None, None, None],
    };
    let lengths: Vec<f32> = chosen.iter().map(|(_, l)| *l).collect();
    let sampling_of = |h: &Handle<AnimationClip>| sampled.get(&h.id()).copied().unwrap_or_default();
    let pause_length = pause.as_ref().map(|(_, length)| *length);
    let crate::creature::anim::CreatureGraph {
        mut graph,
        layers,
        pause: pause_node,
        nodes,
        mut kinds,
    } = crate::creature::anim::creature_graph(
        pause.map(|(h, _)| {
            let sampling = sampling_of(&h);
            (h, sampling)
        }),
        chosen.into_iter().map(|(h, _)| {
            let sampling = sampling_of(&h);
            (h, sampling)
        }),
    );
    // Build real Bevy `AnimationNodeType::Blend` movement trees mirroring `.anb` groups.
    let hang_in = |graph: &mut AnimationGraph,
                   kinds: &mut crate::creature::anim::ClipKinds,
                   parent: AnimationNodeIndex,
                   handle: Handle<AnimationClip>|
     -> AnimationNodeIndex {
        let sampling = sampling_of(&handle);
        let target = match sampling {
            Sampling::Normal => parent,
            Sampling::Override | Sampling::Additive => layers.parent(sampling),
        };
        let node = graph.add_clip(handle, 1.0, target);
        kinds.insert(node, sampling);
        node
    };
    let exploring_groups = crate::creature::anim::MovementTreeGroups::new(&mut graph, layers.base);
    let mut exploring_tree = crate::creature::anim::MovementTreeNodes::new(exploring_groups);
    let walk_node = walk.map(|(h, _)| hang_in(&mut graph, &mut kinds, exploring_groups.walk_forward, h));
    exploring_tree.walk_forward = walk_node;
    exploring_tree.walk_backward =
        walk_back.map(|(h, _)| hang_in(&mut graph, &mut kinds, exploring_groups.walk_backward, h));
    let run_node = run.map(|(h, _)| hang_in(&mut graph, &mut kinds, exploring_groups.run, h));
    exploring_tree.run = run_node;
    let lean_nodes = lean_clips.map(|((lh, _), (rh, _))| {
        (
            hang_in(&mut graph, &mut kinds, exploring_groups.run, lh),
            hang_in(&mut graph, &mut kinds, exploring_groups.run, rh),
        )
    });
    exploring_tree.run_lean = lean_nodes;
    // Transition nodes hang under `groups.transition` inside the movement blend tree and are looked up via
    // `Performer::active_transition`; keep them out of `performer.clips` so a transition clip that shares an `.ani`
    // filename with `PAUSE_ROW` (e.g. `c_rat_mvt.anb`) or an action row can never overwrite a `layers.base` node.
    for (row, file, h, _length) in explore_transitions {
        let node = hang_in(&mut graph, &mut kinds, exploring_groups.transition, h);
        exploring_tree.transitions.insert(row, (node, file));
    }
    let mut strafe_nodes_opt: [Option<AnimationNodeIndex>; 6] = [None; 6];
    let (combat_tree_nodes, combat_run_node) = if combat_tree_file.is_some() {
        let combat_groups = crate::creature::anim::MovementTreeGroups::new(&mut graph, layers.base);
        let mut tree = crate::creature::anim::MovementTreeNodes::new(combat_groups);
        for (slot, maybe) in strafe_handles.into_iter().enumerate() {
            if let Some((h, _)) = maybe {
                let parent = if slot < 3 {
                    combat_groups.walk_forward
                } else {
                    combat_groups.walk_backward
                };
                let node = hang_in(&mut graph, &mut kinds, parent, h);
                tree.strafe[slot] = Some(node);
                strafe_nodes_opt[slot] = Some(node);
            }
        }
        tree.walk_forward = tree.strafe[0];
        tree.walk_backward = tree.strafe[3];
        let run = combat_run.map(|(h, _)| hang_in(&mut graph, &mut kinds, combat_groups.run, h));
        tree.run = run;
        for (row, file, h, _length) in combat_transitions {
            let node = hang_in(&mut graph, &mut kinds, combat_groups.transition, h);
            tree.transitions.insert(row, (node, file));
        }
        (Some(tree), run)
    } else {
        let run = combat_run.map(|(h, _)| hang_in(&mut graph, &mut kinds, exploring_groups.run, h));
        (None, run)
    };
    // Rest-pose baseline clip under `layers.base` whenever any initial clip is additive (A27-05).
    let rest_baseline = sampled
        .values()
        .any(|&s| s == Sampling::Additive)
        .then(|| {
            crate::creature::anim::rest_baseline_clip(built.rest.keys().cloned(), &built.rest, &built.rest_rotations)
        })
        .flatten()
        .map(|clip| graph.add_clip(d.clips.add(clip), 1.0, layers.base));
    // Its speeds (apr_base, as MovementAnimController::LoadAppearance 0x00A6B2B0 read them): it walks at
    // Game_WalkSpeed, its cycle covering Anim_WalkSpeed.
    // The speed with a move target is not `LoadAppearance`'s: `GetSpeed` (0x00A63120) reads Game_CbtStrFSpeed
    // itself.
    let walk_speed = moves.walk_speed;
    let clip_speed = moves.anim_walk_speed;
    let run_speed = moves.run_speed;
    let run_clip_speed = moves.anim_run_speed;
    let strafe_speed = install
        .table_number("apr_base.gda", appearance, "Game_CbtStrFSpeed")
        .ok()
        .map(|v| v as f32)
        .filter(|v| *v > 0.0);
    let legacy_strafe = match (strafe_nodes_opt, strafe_speed) {
        ([Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)], Some(speed)) => Some(StrafeClips {
            nodes: [a, b, c, d, e, f],
            speed,
            clip_speed: moves.anim_strafe_speed,
        }),
        _ => None,
    };
    let animated = walk_node.is_some() || has_pause;
    let mut player = AnimationPlayer::default();
    let (performer, clipset, rows, look) = if has_pause {
        let mut transitions = crate::creature::clipset::ClipSet::of_install(&d.loader.shared);
        let mut rows = paragon_core::animation::playing::PlayingRows::default();
        *rows.trees_mut() = base.clone();
        rows.set_appearance(appearance);
        let mut performer = crate::scripting::performer::Performer::new(pause_node, HashMap::default());
        if let (Some(file), Some(length)) = (&pause_file_name, pause_length) {
            performer.clips.insert_file(file, (pause_node, length));
        }
        for (file, at) in chosen_files {
            performer.clips.insert_file(&file, (nodes[at], lengths[at]));
        }
        performer.clips.know(crate::creature::clipset::PAUSE_ROW);
        for (row, _, _) in action_clips {
            performer.clips.know(row);
        }
        for row in draw_rows {
            performer.clips.know(row);
        }
        crate::scripting::performer::clips::follow_trees(Some(install), &mut performer, base);
        performer
            .clips
            .refresh(|set, row| crate::scripting::performer::clips::own_tree_file(install, set, row));
        if built.appearance.is_none()
            && !performer.clips.contains_key(&crate::creature::clipset::PAUSE_ROW)
            && let Some(length) = pause_length
        {
            performer
                .clips
                .insert(crate::creature::clipset::PAUSE_ROW, (pause_node, length));
        }
        if let Some((_, _, tree_name)) = crate::scripting::performer::clips::row_file_with_tree(
            install,
            &performer,
            crate::creature::clipset::PAUSE_ROW,
        ) {
            transitions.set_node_tree(pause_node, tree_name);
        }
        if let Some(row) = opts.start {
            // ChooseAmbientIdle (0x006A26D0) sets next before BuildModel plays it. A saved
            // animation can still take its place before the first world pass.
            rows.set_next(row);
        } else {
            transitions
                .play(
                    &mut rows,
                    &mut player,
                    crate::creature::clipset::PAUSE_ROW,
                    pause_node,
                    std::time::Duration::ZERO,
                )
                .repeat();
        }
        performer.appearance_row = appearance;
        performer.layers = Some(layers);
        performer.kinds = kinds;
        performer.movement = Some(crate::creature::anim::MovementGraph {
            exploring: exploring_tree,
            combat: combat_tree_nodes,
            strafe_speed,
            strafe_clip_speed: moves.anim_strafe_speed,
        });
        performer.rest_baseline = rest_baseline;
        performer.walk = walk_node.map(|n| (n, walk_speed / clip_speed.max(0.01)));
        performer.run = run_node.map(|n| (n, run_speed / run_clip_speed.max(0.01)));
        performer.exploring = Some(crate::scripting::performer::Stance {
            pause: pause_node,
            walk: performer.walk,
            speed: walk_speed,
            clip_speed,
            run: performer.run,
            run_speed,
            run_clip_speed,
        });
        performer.fighting = performer.exploring.as_ref().map(|exploring| {
            crate::scripting::performer::Stance::fighting(
                exploring,
                combat_pause_at.map(|i| nodes[i]),
                combat_run_node,
                (moves.combat_speed, moves.anim_combat_speed),
            )
        });
        // Its head and eyes turned toward what it looks at (lookat.rs), resolved from its live playable trees.
        let _look_phase = paragon_assets::profile::phase("lookat::make");
        let look = crate::creature::lookat::make_from_trees(
            install,
            performer.clips.trees(),
            &built.look_bones,
            built.animation_scale,
            Some((appearance, built.gender)),
        );
        (Some(performer), Some(transitions), Some(rows), look)
    } else {
        (None, None, None, None)
    };
    let graph = if animated {
        d.graphs.add(graph)
    } else {
        Handle::default()
    };
    let walker = Walker {
        controller: paragon_core::ai::movement::movement_controller::MovementController {
            walk_speed,
            clip_speed,
            run_speed,
            run_clip_speed,
            orientation: crate::vector::orientation_of(opts.turn),
            ..Default::default()
        },
        walk: walk_node,
        pause: has_pause.then_some(pause_node),
        run: run_node,
        run_lean: lean_nodes,
        strafe: legacy_strafe,
    };
    debug!(
        "appearance {appearance}: walks at {} m/s, its cycle covering {} m/s",
        walker.walk_speed, walker.clip_speed
    );
    debug!(
        "appearance {appearance} clips: pause {:?}, walk {:?}, run {:?}",
        if built.appearance.is_some() {
            pause_file_name
        } else {
            install.anim_clip(appearance, built.gender, 1)
        },
        walk_file,
        if built.appearance.is_some() {
            run_file
        } else {
            install.anim_clip(appearance, built.gender, 70)
        }
    );
    Some(BuiltBody {
        graph,
        player,
        clip_tree: ctree,
        animated,
        performer,
        walker,
        clipset,
        rows,
        look,
    })
}

impl Drawing<'_, '_, '_, '_> {
    /// A figure without a new creature to start (paperdoll, cutscene or redress).
    pub(in crate::world::level) fn animate_figure(&mut self, entity: Entity, at: Vec3, turn: Quat, built: &Creature) {
        self.animate_body(entity, at, turn, built, None);
    }

    pub(in crate::world::level) fn animate_body(
        &mut self,
        entity: Entity,
        _at: Vec3,
        turn: Quat,
        built: &Creature,
        start: Option<i32>,
    ) {
        let Some(body) = build_creature_body(
            self,
            built,
            BodyOptions {
                turn,
                start,
                ..Default::default()
            },
        ) else {
            return;
        };
        body.insert_onto(self.commands, entity, built, start.is_some());
        // Replay stored statue state when a creature's drawing is created or rebuilt (matching the
        // exe's replay at 0x006C062B): `statues` drains `StatueChange` in `WorldPassSet` before
        // `draw_made` runs, and `redraw_changed` despawns/rebuilds without emitting a new message.
        let expect_draws = start.is_some();
        self.commands.queue(move |world: &mut World| {
            sync_statue_on_spawn(world, entity, expect_draws);
        });
        // Its batches are the scripts' (creature_core, rules_core, sys_ambient_h's
        // Ambient_DoSomething), given as commands; the clips of those are fetched as they are asked
        // for (scripting/performer.rs's `fetch_clips`).
    }
}

/// Replays `CreatureData::statue.is_statue` onto a newly animated drawing, or installs a one-shot
/// observer when `Draws` will be attached later in the same command batch (`draw_made`).
fn sync_statue_on_spawn(world: &mut World, entity: Entity, expect_draws: bool) {
    if let Some(&crate::scripting::Draws(object)) = world.get::<crate::scripting::Draws>(entity) {
        apply_stored_statue(world, entity, object);
    } else if expect_draws && let Ok(mut e) = world.get_entity_mut(entity) {
        e.observe(replay_statue_on_draws_insert);
    }
}

fn apply_stored_statue(world: &mut World, entity: Entity, object: Entity) {
    let is_statue = world
        .get::<paragon_core::game::combat::CreatureData>(object)
        .is_some_and(|c| c.statue.is_statue);
    if !is_statue {
        return;
    }
    if let Ok(mut e) = world.get_entity_mut(entity) {
        e.insert(crate::scripting::performer::play_rows::Statue);
        if let Some(mut player) = e.get_mut::<AnimationPlayer>() {
            player.pause_all();
        }
    }
}

fn replay_statue_on_draws_insert(
    insert: On<Insert<crate::scripting::Draws>>,
    mut commands: Commands,
    mut drawings: Query<(&crate::scripting::Draws, Option<&mut AnimationPlayer>)>,
    creatures: Query<&paragon_core::game::combat::CreatureData>,
) {
    let entity = insert.entity;
    commands.entity(insert.observer()).despawn();
    let Ok((draws, player)) = drawings.get_mut(entity) else {
        return;
    };
    if creatures.get(draws.0).is_ok_and(|c| c.statue.is_statue) {
        commands
            .entity(entity)
            .insert(crate::scripting::performer::play_rows::Statue);
        if let Some(mut player) = player {
            player.pause_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::creature_sound::ClipNames;
    use crate::creature::anim::ClipCache;
    use crate::creature::clipset::{ClipSet, ClipSetPlugin, PAUSE_ROW};
    use crate::render::material::DefaultTextures;
    use crate::render::material::character::DaoCharacter;
    use crate::render::material::distortion::DaoDistortion;
    use crate::render::material::sky::{DaoClouds, DaoSky};
    use crate::render::material::static_mesh::{DaoStatic, SceneLights, StaticInstances};
    use crate::render::material::terrain::{DaoTerrain, DaoVista};
    use crate::render::material::water::{DaoFlowingWater, DaoLava, DaoWater};
    use crate::render::render_path::{AreaLight, AreaLook};
    use crate::scripting::objects::drawing_in;
    use crate::scripting::performer::Performer;
    use crate::scripting::performer::play_rows::Statue;
    use crate::scripting::{ScriptPlugin, rules};
    use crate::world::area::Area;
    use crate::world::level::drawing::DrawBatch;
    use crate::world::level::loader::AreaRenderCache;
    use crate::world::level::pictures::PictureStats;
    use crate::world::level::{AreaToShow, Install, LevelRoot, MaterialDefinitions, ShownArea};
    use bevy::ecs::system::SystemState;
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    use paragon_core::animation::trees::TreeSet;
    use paragon_core::world::creature::setters::set_is_statue;
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::object::model_state::ModelState;
    use paragon_core::world::state::object_table::Objects;
    use std::time::Duration;

    fn empty_erf_v20() -> Vec<u8> {
        let mut bytes = vec![0u8; 32];
        for (i, &b) in b"ERF V2.0".iter().enumerate() {
            bytes[i * 2] = b;
        }
        bytes
    }

    fn synthetic_materials(tag: &str) -> Arc<paragon_assets::Materials> {
        let root = std::env::temp_dir().join(format!("paragon-anim-test-{tag}-{}", std::process::id()));
        let data = root.join("packages").join("core").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("materials.erf"), empty_erf_v20()).unwrap();
        let mats = paragon_assets::Materials::open(&root).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        Arc::new(mats)
    }

    fn synthetic_install(tag: &str) -> Arc<paragon_assets::Index> {
        use crate::scripting::install_data::test_table;
        use paragon_formats::gda::Cell::{Float, Int, Text};
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec, Writer};

        let root = std::env::temp_dir().join(format!("paragon-anim-idx-{tag}-{}", std::process::id()));
        let index = paragon_assets::Index::build(&root, None, None).unwrap();
        index.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(
                &["ID", "Worksheet"],
                &[&[Int(0), Text("anim_base".into())], &[Int(2), Text("apr_base".into())]],
            ),
        );
        index.add_virtual_file(
            "test",
            "anim_base.gda",
            test_table(
                &["ID", "AnimName", "Type", "TransitionTo", "State", "Replacement"],
                &[
                    &[Int(1), Text("pause".into()), Int(1), Int(0), Int(0), Int(0)],
                    &[Int(107), Text("swing".into()), Int(0), Int(0), Int(0), Int(0)],
                ],
            ),
        );
        index.add_virtual_file(
            "test",
            "apr_base.gda",
            test_table(
                &[
                    "ID",
                    "ModelType",
                    "ModelName",
                    "ModelTree",
                    "CombatModelTree",
                    "MovementTree",
                    "CombatMoveTree",
                    "Game_WalkSpeed",
                    "Anim_WalkSpeed",
                    "Game_RunSpeed",
                    "Anim_RunSpeed",
                    "Game_CbtSpeed",
                    "Anim_CbtSpeed",
                ],
                &[
                    &[
                        Int(1),
                        Text("c".into()),
                        Text("statue_body".into()),
                        Text("hm_base.anb".into()),
                        Text("mh_o_cbt.anb".into()),
                        Text(String::new()),
                        Text(String::new()),
                        Float(1.5),
                        Float(1.5),
                        Float(5.0),
                        Float(5.0),
                        Float(4.0),
                        Float(4.0),
                    ],
                    &[
                        Int(2),
                        Text("c".into()),
                        Text("statue_body".into()),
                        Text("hm_base.anb".into()),
                        Text("mh_o_cbt.anb".into()),
                        Text(String::new()),
                        Text(String::new()),
                        Float(1.5),
                        Float(1.5),
                        Float(5.0),
                        Float(5.0),
                        Float(4.0),
                        Float(4.0),
                    ],
                ],
            ),
        );
        let anb = |nodes: &[(&str, &str)]| {
            let mut tree = Writer::new("ANBT", "V1.0");
            let node = tree.add_template(
                "NODE",
                &[
                    FieldSpec::scalar(4024, Type::String),
                    FieldSpec::scalar(4025, Type::String),
                    FieldSpec::scalar(4027, Type::U32),
                ],
            );
            let root = tree.root("TREE", &[FieldSpec::of_struct(4021, node, LIST)]);
            for (at, &(name, file)) in tree.structs(root, 4021, nodes.len()).into_iter().zip(nodes) {
                tree.string(at, 4024, name);
                tree.string(at, 4025, file);
                tree.u32(at, 4027, 1);
            }
            tree.save()
        };
        index.add_virtual_file("test", "hm_base.anb", anb(&[("pause", "pause.ani")]));
        index.add_virtual_file("test", "mh_o_cbt.anb", anb(&[("swing", "swing.ani")]));
        for name in ["pause", "swing"] {
            let mut clip = Writer::new("ANI", "V1.0");
            let root = clip.root("ANI", &[FieldSpec::scalar(4009, Type::F32)]);
            clip.f32(root, 4009, 1.0);
            index.add_virtual_file("test", &format!("{name}.ani"), clip.save());
        }
        index.add_virtual_file("test", "statue_body.mmh", Vec::new());
        Arc::new(index)
    }

    fn init_draw_resources(
        app: &mut App,
        install: Arc<paragon_assets::Index>,
        materials: Arc<paragon_assets::Materials>,
    ) {
        macro_rules! assets {
            ($($asset:ty),+) => { $(app.init_resource::<Assets<$asset>>();)+ };
        }
        assets!(
            DaoStatic,
            DaoTerrain,
            DaoCharacter,
            DaoWater,
            DaoFlowingWater,
            DaoLava,
            DaoSky,
            DaoClouds,
            DaoDistortion,
            DaoVista,
            StandardMaterial,
            Image,
            Mesh,
            SkinnedMeshInverseBindposes,
            AnimationClip,
            AnimationGraph
        );
        app.init_resource::<StaticInstances>()
            .init_resource::<SceneLights>()
            .init_resource::<PictureStats>()
            .init_resource::<AreaRenderCache>()
            .init_resource::<AreaLight>()
            .init_resource::<AreaLook>()
            .init_resource::<ClipNames>()
            .init_resource::<ClipCache>()
            .insert_resource(Install(install))
            .insert_resource(MaterialDefinitions(materials))
            .insert_resource(DefaultTextures {
                black: default(),
                black_zero: default(),
                gray50: default(),
                white: default(),
                flat_normal: default(),
                specular_mask: default(),
                black_cube: default(),
                missing: default(),
                gore: default(),
            });
    }

    /// Normal figure spawn in `Drawing::animate_body` must register `pause_node`'s root animation tree on
    /// `ClipSet`, so a subsequent `pause -> combat` cross-tree transition fades the base tree root as well
    /// as the leaf (`(1 - t)^2` rather than `1 - t`).
    #[test]
    fn pause_node_registers_its_root_animation_tree_on_normal_spawn() {
        let install = synthetic_install("pause_tree");
        let materials = synthetic_materials("pause_tree");
        let mut app = App::new();
        app.init_resource::<Time>().add_plugins(ClipSetPlugin);
        init_draw_resources(&mut app, install.clone(), materials);

        let root = app.world_mut().spawn(LevelRoot).id();
        let entity = app.world_mut().spawn_empty().id();
        let figure = app.world_mut().spawn_empty().id();
        let mut base = TreeSet::default();
        base.add("hm_base");
        let mut fighting = TreeSet::default();
        fighting.add("mh_o_cbt");
        fighting.add("hm_base");
        let built = Creature {
            figure,
            models: vec!["statue_body".into()],
            appearance: Some(1),
            gender: 1,
            drawn: 0,
            rest: default(),
            rest_rotations: default(),
            animation_scale: Vec3::ONE,
            bind: default(),
            arrangements: [base.clone(), fighting, base.clone(), base.clone(), base],
            look_bones: default(),
            face: None,
        };

        {
            let mut state = SystemState::<DrawBatch>::new(app.world_mut());
            {
                let mut batch = state.get_mut(app.world_mut()).unwrap();
                batch.with_drawing(&install, root, |d| {
                    d.animate_figure(entity, Vec3::ZERO, Quat::IDENTITY, &built);
                });
            }
            state.apply(app.world_mut());
        }

        let pause_node = app.world().get::<Performer>(entity).unwrap().pause;
        assert_eq!(app.world().get::<ClipSet>(entity).unwrap().main(), Some(pause_node));

        // Add a combat swing clip belonging to a different root tree (`mh_o_cbt`) and crossfade over 1.0 s.
        let combat_node = {
            let graph_handle = app.world().get::<AnimationGraphHandle>(entity).unwrap().0.clone();
            let clip = app
                .world_mut()
                .resource_mut::<Assets<AnimationClip>>()
                .add(AnimationClip::default());
            app.world_mut()
                .resource_mut::<Assets<AnimationGraph>>()
                .get_mut(&graph_handle)
                .unwrap()
                .add_clip(clip, 1.0, AnimationNodeIndex::new(0))
        };
        {
            let mut rows = app
                .world()
                .get::<paragon_core::animation::playing::PlayingRows>(entity)
                .unwrap()
                .clone();
            let mut set = app.world().get::<ClipSet>(entity).unwrap().clone();
            let mut player = app.world().get::<AnimationPlayer>(entity).unwrap().clone();
            set.set_node_tree(combat_node, "mh_o_cbt");
            set.play(&mut rows, &mut player, 107, combat_node, Duration::from_secs(1));
            app.world_mut().entity_mut(entity).insert((set, rows, player));
        }

        // Advance ClipSet by 0.5 s: with `pause_node`'s base tree (`hm_base`) registered, both the leaf
        // weight (0.5) and the `hm_base` tree root weight (0.5) fade, giving 0.25 instead of 0.50.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(500));
        app.world_mut().run_schedule(PostUpdate);

        let weight = app
            .world()
            .get::<AnimationPlayer>(entity)
            .unwrap()
            .animation(pause_node)
            .expect("outgoing pause clip still fading at t = 0.5")
            .weight();
        assert!(
            (weight - 0.25).abs() < 1e-4,
            "expected cross-tree faded pause weight 0.25 ((1 - 0.5)^2), got {weight}"
        );
    }

    /// Regression (INV46-01):
    /// (a) A creature created and made a statue in the same `world_frame` has its `StatueChange` drained
    ///     before `draw_made` spawns the drawing; `draw_made` must replay stored `is_statue` onto the new
    ///     drawing and leave its `AnimationPlayer` paused.
    /// (b) Redrawing that statue (`redraw_changed` on `SetAppearanceType`) must preserve `Statue` and
    ///     paused playback on the replacement drawing.
    #[test]
    fn created_and_redrawn_statue_preserves_statue_component_and_paused_playback() {
        #[derive(Resource, Default)]
        struct SpawnInWorldPass {
            area: u32,
            created: Option<u32>,
        }

        let install = synthetic_install("statue_draw_made");
        let materials = synthetic_materials("statue_draw_made");
        let mut app = App::new();
        app.init_schedule(crate::scripting::world_pass::FrameSwitched)
            .init_resource::<crate::world::rooms::RoomVisibility>()
            .add_plugins((
                MinimalPlugins,
                bevy::state::app::StatesPlugin,
                crate::frame::FrameOrderPlugin,
                ScriptPlugin,
                crate::world::transition::TransitionPlugin,
            ))
            .insert_state(paragon_core::gui::GameMode::Explore);
        init_draw_resources(&mut app, install, materials);

        let area = {
            let mut rules_world = paragon_core::world::World::default();
            rules_world
                .game_mode_controller_mut()
                .set_mode_for_test(paragon_core::gui::GameMode::Explore);
            let area = rules_world.add(
                ObjectType::Area,
                "yard",
                "yard",
                rules_world.module(),
                Default::default(),
            );
            rules::rules_into(app.world_mut(), rules_world);
            area
        };
        app.insert_resource(AreaToShow(Some(Area {
            tag: "yard".into(),
            ..Default::default()
        })))
        .insert_resource(ShownArea(Some(area)))
        .insert_resource(SpawnInWorldPass { area, created: None });
        app.world_mut().spawn(LevelRoot);

        // Create a creature and call `SetCreatureIsStatue(c, TRUE)` inside `WorldPassSet` before
        // `ScriptPlugin`'s `statues` system drains `StatueChange` (finding no drawing yet).
        let spawn_statue_in_world_frame = |world: &mut World| {
            let task = world.resource::<SpawnInWorldPass>();
            if task.created.is_some() {
                return;
            }
            let area = task.area;
            let w = rules::rules_mut(world);
            let id = w.add(
                ObjectType::Creature,
                "golem_statue",
                "golem_statue",
                area,
                Default::default(),
            );
            w.model_state_mut(id).unwrap().appearance = 1;
            w.creature_mut(id).unwrap().identity.gender = 1;
            set_is_statue(w, &paragon_core::game::NoTables, id, true);
            world.resource_mut::<SpawnInWorldPass>().created = Some(id);
        };
        app.add_systems(
            Update,
            spawn_statue_in_world_frame
                .in_set(crate::frame::WorldPassSet)
                .before(crate::scripting::world_pass::world_frame),
        );

        // Frame 1: created + made statue in `WorldPassSet` (`statues` drains `StatueChange` with no
        // drawing yet), then `draw_made` builds the drawing and `start_drawn_bodies` starts its clip.
        app.update();
        let creature_id = app
            .world()
            .resource::<SpawnInWorldPass>()
            .created
            .expect("creature spawned");
        let drawing_1 = drawing_in(app.world(), creature_id).expect("draw_made spawned drawing");
        assert!(
            app.world().get::<Statue>(drawing_1).is_some(),
            "statue created in world_frame must receive Statue component after draw_made"
        );
        {
            let player = app.world().get::<AnimationPlayer>(drawing_1).unwrap();
            let playing: Vec<_> = player.playing_animations().collect();
            assert!(!playing.is_empty(), "start_drawn_bodies must have started the clip");
            assert!(
                playing.iter().all(|(_, anim)| anim.is_paused()),
                "statue AnimationPlayer must be paused immediately after draw_made"
            );
        }

        // Frame 2: `SetAppearanceType` (1 -> 2) triggers `redraw_changed` -> despawn -> `draw_made`
        // without emitting any new `StatueChange`.
        let obj_entity = app.world().resource::<Objects>().entity(creature_id).unwrap();
        app.world_mut().get_mut::<ModelState>(obj_entity).unwrap().appearance = 2;
        app.update();

        let drawing_2 = drawing_in(app.world(), creature_id).expect("draw_made rebuilt drawing");
        assert_ne!(drawing_2, drawing_1, "redraw_changed must have replaced the drawing");
        assert!(
            app.world().get::<Statue>(drawing_2).is_some(),
            "redrawing a statue must preserve the Statue component"
        );
        {
            let player = app.world().get::<AnimationPlayer>(drawing_2).unwrap();
            let playing: Vec<_> = player.playing_animations().collect();
            assert!(!playing.is_empty(), "rebuilt drawing must have started its clip");
            assert!(
                playing.iter().all(|(_, anim)| anim.is_paused()),
                "rebuilt statue AnimationPlayer must stay paused"
            );
        }

        // Frame 3: awakening the redrawn statue (`SetCreatureIsStatue(FALSE)`) removes `Statue` and
        // resumes playback cleanly.
        set_is_statue(
            rules::rules_mut(app.world_mut()),
            &paragon_core::game::NoTables,
            creature_id,
            false,
        );
        app.update();
        assert!(
            app.world().get::<Statue>(drawing_2).is_none(),
            "awakening statue must remove Statue"
        );
        let player = app.world().get::<AnimationPlayer>(drawing_2).unwrap();
        assert!(
            player.playing_animations().all(|(_, anim)| !anim.is_paused()),
            "awakened statue AnimationPlayer must resume"
        );
        assert_eq!(
            rules::rules(app.world()).playing(creature_id),
            Some(PAUSE_ROW),
            "statue played its start pause row"
        );
    }

    /// #223: the walked hero carries what the row-loading systems ask of a creature (scripting/performer.rs's
    /// `deathblow` among them: AnimationGraphHandle, ClipRest and ClipTree), so its deathblow is carried out; its
    /// ClipTree is its appearance's, 1 when it has none, as `animate_body` gives a placed creature's.
    #[test]
    fn the_walked_hero_has_the_clip_tree_its_deathblow_needs() {
        let install = synthetic_install("hero_clip_tree");
        let materials = synthetic_materials("hero_clip_tree");
        let mut app = App::new();
        init_draw_resources(&mut app, install.clone(), materials);

        let root = app.world_mut().spawn(LevelRoot).id();
        let hero = app.world_mut().spawn_empty().id();
        let hero_figure = app.world_mut().spawn_empty().id();
        let fallback = app.world_mut().spawn_empty().id();
        let fallback_figure = app.world_mut().spawn_empty().id();
        let mut base = TreeSet::default();
        base.add("hm_base");
        let make_creature = |figure, appearance, gender| Creature {
            figure,
            models: vec!["statue_body".into()],
            appearance,
            gender,
            drawn: 0,
            rest: default(),
            rest_rotations: default(),
            animation_scale: Vec3::ONE,
            bind: default(),
            arrangements: [base.clone(), base.clone(), base.clone(), base.clone(), base.clone()],
            look_bones: default(),
            face: None,
        };
        let hero_built = make_creature(hero_figure, Some(15), 2);
        let fallback_built = make_creature(fallback_figure, None, 1);

        {
            let mut state = SystemState::<DrawBatch>::new(app.world_mut());
            {
                let mut batch = state.get_mut(app.world_mut()).unwrap();
                batch.with_drawing(&install, root, |d| {
                    let body = build_creature_body(
                        d,
                        &hero_built,
                        BodyOptions {
                            allow_missing_pause: true,
                            ..Default::default()
                        },
                    )
                    .expect("hero body built");
                    assert_eq!(body.clip_tree.appearance, 15);
                    assert_eq!(body.clip_tree.gender, 2);
                    body.insert_onto(d.commands, hero, &hero_built, false);

                    let fallback_body = build_creature_body(
                        d,
                        &fallback_built,
                        BodyOptions {
                            walk_override: Some("pause.ani"),
                            allow_missing_pause: true,
                            ..Default::default()
                        },
                    )
                    .expect("fallback hero body built");
                    assert_eq!(fallback_body.clip_tree.appearance, 1);
                    assert_eq!(fallback_body.clip_tree.gender, 1);
                    fallback_body.insert_onto(d.commands, fallback, &fallback_built, false);
                });
            }
            state.apply(app.world_mut());
        }

        let mut q = app
            .world_mut()
            .query::<(Entity, &AnimationGraphHandle, &ClipRest, &ClipTree)>();
        let trees: Vec<(Entity, i32, i32)> = q
            .iter(app.world())
            .map(|(e, _, _, t)| (e, t.appearance, t.gender))
            .collect();
        assert!(trees.contains(&(hero, 15, 2)), "{trees:?}");
        assert!(trees.contains(&(fallback, 1, 1)), "{trees:?}");
    }

    /// Hero spawn through `build_creature_body` (Part of `CCCreature::BuildModel` 0x006BDC70) must:
    /// (a) register `pause_node`'s root animation tree (`hm_base`) on `ClipSet` immediately for cross-tree fades,
    /// (b) start `pause_node` looping immediately on `AnimationPlayer`, and
    /// (c) deduplicate `combat_pause` when the combat tree uses the same file as normal pause (while still creating
    ///     a distinct node when the combat pause file differs).
    #[test]
    fn hero_body_registers_pause_tree_starts_pause_and_deduplicates_combat_pause() {
        use bevy::animation::RepeatAnimation;
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec, Writer};

        let anb = |nodes: &[(&str, &str)]| {
            let mut tree = Writer::new("ANBT", "V1.0");
            let node = tree.add_template(
                "NODE",
                &[
                    FieldSpec::scalar(4024, Type::String),
                    FieldSpec::scalar(4025, Type::String),
                    FieldSpec::scalar(4027, Type::U32),
                ],
            );
            let root = tree.root("TREE", &[FieldSpec::of_struct(4021, node, LIST)]);
            for (at, &(name, file)) in tree.structs(root, 4021, nodes.len()).into_iter().zip(nodes) {
                tree.string(at, 4024, name);
                tree.string(at, 4025, file);
                tree.u32(at, 4027, 1);
            }
            tree.save()
        };

        let install = synthetic_install("hero_unify");
        // Same-file combat pause (`pause.ani`) vs distinct-file combat pause (`cbt_pause.ani`).
        install.add_virtual_file(
            "test",
            "same_cbt.anb",
            anb(&[("pause", "pause.ani"), ("swing", "swing.ani")]),
        );
        install.add_virtual_file(
            "test",
            "diff_cbt.anb",
            anb(&[("pause", "cbt_pause.ani"), ("swing", "swing.ani")]),
        );
        {
            let mut clip = Writer::new("ANI", "V1.0");
            let root = clip.root("ANI", &[FieldSpec::scalar(4009, Type::F32)]);
            clip.f32(root, 4009, 1.0);
            install.add_virtual_file("test", "cbt_pause.ani", clip.save());
        }
        let materials = synthetic_materials("hero_unify");
        let mut app = App::new();
        app.init_resource::<Time>().add_plugins(ClipSetPlugin);
        init_draw_resources(&mut app, install.clone(), materials);

        let root = app.world_mut().spawn(LevelRoot).id();
        let make_hero = |app: &mut App, combat_tree: &str| {
            let entity = app.world_mut().spawn_empty().id();
            let figure = app.world_mut().spawn_empty().id();
            let mut base = TreeSet::default();
            base.add("hm_base");
            let mut fighting = TreeSet::default();
            fighting.add(combat_tree);
            fighting.add("hm_base");
            let built = Creature {
                figure,
                models: vec!["statue_body".into()],
                appearance: Some(1),
                gender: 1,
                drawn: 0,
                rest: default(),
                rest_rotations: default(),
                animation_scale: Vec3::ONE,
                bind: default(),
                arrangements: [base.clone(), fighting, base.clone(), base.clone(), base],
                look_bones: default(),
                face: None,
            };
            let mut state = SystemState::<DrawBatch>::new(app.world_mut());
            {
                let mut batch = state.get_mut(app.world_mut()).unwrap();
                batch.with_drawing(&install, root, |d| {
                    let body = build_creature_body(
                        d,
                        &built,
                        BodyOptions {
                            allow_missing_pause: true,
                            ..Default::default()
                        },
                    )
                    .expect("hero body");
                    body.insert_onto(d.commands, entity, &built, false);
                });
            }
            state.apply(app.world_mut());
            entity
        };

        let same_hero = make_hero(&mut app, "same_cbt");
        let diff_hero = make_hero(&mut app, "diff_cbt");

        // (c) Combat pause deduplication: same file reuses `performer.pause` with one fewer graph node.
        let same_perf = app.world().get::<Performer>(same_hero).unwrap();
        let diff_perf = app.world().get::<Performer>(diff_hero).unwrap();
        assert_eq!(same_perf.fighting.unwrap().pause, same_perf.pause);
        assert_ne!(diff_perf.fighting.unwrap().pause, diff_perf.pause);
        let graphs = app.world().resource::<Assets<AnimationGraph>>();
        let same_nodes = graphs
            .get(&app.world().get::<AnimationGraphHandle>(same_hero).unwrap().0)
            .unwrap()
            .nodes()
            .count();
        let diff_nodes = graphs
            .get(&app.world().get::<AnimationGraphHandle>(diff_hero).unwrap().0)
            .unwrap()
            .nodes()
            .count();
        assert_eq!(
            same_nodes + 1,
            diff_nodes,
            "identical normal and combat pause files must share one graph node"
        );

        // (b) Pause starts immediately and loops on `AnimationPlayer`.
        let pause_node = same_perf.pause;
        assert_eq!(app.world().get::<ClipSet>(same_hero).unwrap().main(), Some(pause_node));
        let active = app
            .world()
            .get::<AnimationPlayer>(same_hero)
            .unwrap()
            .animation(pause_node)
            .expect("hero pause must start immediately");
        assert_eq!(active.repeat_mode(), RepeatAnimation::Forever);

        // (a) `pause_node`'s root tree (`hm_base`) is registered on `ClipSet`: crossfade to `same_cbt`
        // fades both leaf and `hm_base` root, giving `(1 - 0.5)^2 = 0.25`.
        let combat_node = {
            let graph_handle = app.world().get::<AnimationGraphHandle>(same_hero).unwrap().0.clone();
            let clip = app
                .world_mut()
                .resource_mut::<Assets<AnimationClip>>()
                .add(AnimationClip::default());
            app.world_mut()
                .resource_mut::<Assets<AnimationGraph>>()
                .get_mut(&graph_handle)
                .unwrap()
                .add_clip(clip, 1.0, AnimationNodeIndex::new(0))
        };
        {
            let mut rows = app
                .world()
                .get::<paragon_core::animation::playing::PlayingRows>(same_hero)
                .unwrap()
                .clone();
            let mut set = app.world().get::<ClipSet>(same_hero).unwrap().clone();
            let mut player = app.world().get::<AnimationPlayer>(same_hero).unwrap().clone();
            set.set_node_tree(combat_node, "same_cbt");
            set.play(&mut rows, &mut player, 107, combat_node, Duration::from_secs(1));
            app.world_mut().entity_mut(same_hero).insert((set, rows, player));
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(500));
        app.world_mut().run_schedule(PostUpdate);

        let weight = app
            .world()
            .get::<AnimationPlayer>(same_hero)
            .unwrap()
            .animation(pause_node)
            .expect("outgoing hero pause still fading at t = 0.5")
            .weight();
        assert!(
            (weight - 0.25).abs() < 1e-4,
            "expected cross-tree faded hero pause weight 0.25 ((1 - 0.5)^2), got {weight}"
        );
    }

    #[test]
    fn combat_sheathed_arrangement_does_not_cache_non_combat_standing_pause() {
        use crate::creature::clipset::ClipSetPlugin;
        use crate::scripting::performer::Performer;
        use bevy::ecs::system::SystemState;
        use paragon_core::animation::trees::TreeSet;
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec, Writer};

        let anb = |nodes: &[(&str, &str)]| {
            let mut tree = Writer::new("ANBT", "V1.0");
            let node = tree.add_template(
                "NODE",
                &[
                    FieldSpec::scalar(4024, Type::String),
                    FieldSpec::scalar(4025, Type::String),
                    FieldSpec::scalar(4027, Type::U32),
                ],
            );
            let root = tree.root("TREE", &[FieldSpec::of_struct(4021, node, LIST)]);
            for (at, &(name, file)) in tree.structs(root, 4021, nodes.len()).into_iter().zip(nodes) {
                tree.string(at, 4024, name);
                tree.string(at, 4025, file);
                tree.u32(at, 4027, 1);
            }
            tree.save()
        };

        let install = synthetic_install("combat_sheathed_pause");
        install.add_virtual_file("test", "dw.anb", anb(&[("pause", "dw_rdy.ani")]));
        install.add_virtual_file("test", "combat_humanoid.anb", anb(&[("pause", "ua_rdy.ani")]));
        for file in ["dw_rdy.ani", "ua_rdy.ani"] {
            let mut clip = Writer::new("ANI", "V1.0");
            let root = clip.root("ANI", &[FieldSpec::scalar(4009, Type::F32)]);
            clip.f32(root, 4009, 1.6);
            install.add_virtual_file("test", file, clip.save());
        }

        let materials = synthetic_materials("combat_sheathed_pause");
        let mut app = App::new();
        app.init_resource::<Time>().add_plugins(ClipSetPlugin);
        init_draw_resources(&mut app, install.clone(), materials);

        let root = app.world_mut().spawn(LevelRoot).id();
        let entity = app.world_mut().spawn_empty().id();
        let figure = app.world_mut().spawn_empty().id();
        let tree_set = |names: &[&str]| {
            let mut set = TreeSet::default();
            for &name in names {
                set.add(name);
            }
            set
        };
        let base = tree_set(&["hm_base", "combat_humanoid", "dw"]);
        let combat_drawn = tree_set(&["dw", "combat_humanoid", "hm_base"]);
        let combat_sheathed = tree_set(&["combat_humanoid", "dw", "hm_base"]);
        let drawn = tree_set(&["dw", "hm_base", "combat_humanoid"]);
        let sheathed = tree_set(&["hm_base", "combat_humanoid", "dw"]);
        let built = Creature {
            figure,
            models: vec!["statue_body".into()],
            appearance: Some(1),
            gender: 1,
            drawn: 0,
            rest: default(),
            rest_rotations: default(),
            animation_scale: Vec3::ONE,
            bind: default(),
            arrangements: [
                base.clone(),
                combat_drawn.clone(),
                combat_sheathed.clone(),
                drawn.clone(),
                sheathed,
            ],
            look_bones: default(),
            face: None,
        };
        let mut state = SystemState::<DrawBatch>::new(app.world_mut());
        {
            let mut batch = state.get_mut(app.world_mut()).unwrap();
            batch.with_drawing(&install, root, |d| {
                let body = build_creature_body(
                    d,
                    &built,
                    BodyOptions {
                        allow_missing_pause: true,
                        ..Default::default()
                    },
                )
                .expect("hero body");
                body.insert_onto(d.commands, entity, &built, false);
            });
        }
        state.apply(app.world_mut());

        let (exploring_pause, fighting_pause) = {
            let mut perf = app.world_mut().get_mut::<Performer>(entity).unwrap();
            let exploring_pause = perf.pause;
            let fighting_pause = perf.fighting.unwrap().pause;
            assert_ne!(fighting_pause, exploring_pause);

            crate::scripting::performer::clips::follow_trees(Some(&install), &mut perf, &base);
            assert_eq!(perf.clips.get(&1).map(|&(n, _)| n), Some(exploring_pause));

            crate::scripting::performer::clips::follow_trees(Some(&install), &mut perf, &combat_drawn);
            assert_eq!(perf.clips.get(&1).map(|&(n, _)| n), Some(fighting_pause));

            crate::scripting::performer::clips::follow_trees(Some(&install), &mut perf, &drawn);
            assert_eq!(perf.clips.get(&1).map(|&(n, _)| n), Some(fighting_pause));

            // Combat-sheathed (the arrangement entered when swapping weapons mid-combat) must NOT
            // inherit the non-combat standing `hm_base` pause node; it stays uncached until loaded
            // on demand by `resolve_pause_node_in_world` / `load_row_into`.
            crate::scripting::performer::clips::follow_trees(Some(&install), &mut perf, &combat_sheathed);
            assert_eq!(perf.clips.get(&1), None);
            (exploring_pause, fighting_pause)
        };

        app.insert_resource(crate::world::level::Install(install));
        // Simulate leaving locomotion while in `combat_sheathed` before `ua_rdy.ani` has ever been loaded:
        // `enter_idle_in_world` must load and play `combat_humanoid.anb`'s `ua_rdy.ani`, never falling back
        // to `exploring_pause` or `fighting_pause`.
        {
            let mut rows = app
                .world_mut()
                .get_mut::<paragon_core::animation::playing::PlayingRows>(entity)
                .unwrap();
            *rows.trees_mut() = combat_sheathed;
            rows.reapply(crate::creature::clipset::MOVEMENT_ANIMATION, None);
        }
        crate::scripting::performer::clips::enter_idle_in_world(app.world_mut(), entity);
        let sheathed_combat_pause = app
            .world()
            .get::<crate::creature::clipset::ClipSet>(entity)
            .unwrap()
            .main()
            .expect("combat_sheathed idle started");
        assert_ne!(sheathed_combat_pause, exploring_pause);
        assert_ne!(sheathed_combat_pause, fighting_pause);
        let perf = app.world().get::<Performer>(entity).unwrap();
        assert_eq!(
            perf.clips.file_clip("ua_rdy.ani").map(|&(n, _)| n),
            Some(sheathed_combat_pause)
        );
        assert_eq!(perf.clips.get(&1).map(|&(n, _)| n), Some(sheathed_combat_pause));
    }

    /// `MovementAnimController::PlayTransition` (0x00A6A300) and `ComputeRunLean` (0x00A6A9A0): a creature whose
    /// `MovementTree` has no `Transition` node (such as a Mabari dog) must never populate `exploring.transitions` or
    /// `run_lean` via `anim_base.gda` `Replacement` fallbacks, and a legitimate movement transition that shares an
    /// `.ani` filename with `PAUSE_ROW` (such as `c_rat_mvt.anb`) must never overwrite `PAUSE_ROW`'s `layers.base`
    /// node in `performer.clips`.
    #[test]
    fn movement_transitions_ignore_replacements_and_preserve_base_pause_node() {
        use crate::creature::clipset::ClipSetPlugin;
        use crate::scripting::install_data::test_table;
        use crate::scripting::performer::Performer;
        use bevy::ecs::system::SystemState;
        use paragon_core::animation::trees::TreeSet;
        use paragon_formats::gda::Cell::{Float, Int, Text};
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec, Writer};

        let anb = |nodes: &[(&str, &str)]| {
            let mut tree = Writer::new("ANBT", "V1.0");
            let node = tree.add_template(
                "NODE",
                &[
                    FieldSpec::scalar(4024, Type::String),
                    FieldSpec::scalar(4025, Type::String),
                    FieldSpec::scalar(4027, Type::U32),
                ],
            );
            let root = tree.root("TREE", &[FieldSpec::of_struct(4021, node, LIST)]);
            for (at, &(name, file)) in tree.structs(root, 4021, nodes.len()).into_iter().zip(nodes) {
                tree.string(at, 4024, name);
                tree.string(at, 4025, file);
                tree.u32(at, 4027, 1);
            }
            tree.save()
        };
        let ani = |length: f32| {
            let mut clip = Writer::new("ANI", "V1.0");
            let root = clip.root("ANI", &[FieldSpec::scalar(4009, Type::F32)]);
            clip.f32(root, 4009, length);
            clip.save()
        };

        let root_dir = std::env::temp_dir().join(format!("paragon-anim-idx-mabari-{}", std::process::id()));
        let install = Arc::new(paragon_assets::Index::build(&root_dir, None, None).unwrap());
        install.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(
                &["ID", "Worksheet"],
                &[&[Int(0), Text("anim_base".into())], &[Int(2), Text("apr_base".into())]],
            ),
        );
        install.add_virtual_file(
            "test",
            "anim_base.gda",
            test_table(
                &["ID", "AnimName", "Type", "TransitionTo", "State", "Replacement"],
                &[
                    &[Int(1), Text("pause".into()), Int(1), Int(0), Int(0), Int(0)],
                    &[Int(56), Text("walkf".into()), Int(1), Int(0), Int(0), Int(0)],
                    &[Int(59), Text("turnr90".into()), Int(0), Int(0), Int(0), Int(56)],
                    &[Int(65), Text("runleanr".into()), Int(1), Int(0), Int(0), Int(70)],
                    &[Int(66), Text("runleanl".into()), Int(1), Int(0), Int(0), Int(70)],
                    &[Int(70), Text("runf".into()), Int(1), Int(0), Int(0), Int(0)],
                    &[Int(74), Text("runpausefl".into()), Int(0), Int(0), Int(0), Int(1)],
                    &[Int(75), Text("runpausefr".into()), Int(0), Int(0), Int(0), Int(1)],
                    &[Int(84), Text("pauserunf".into()), Int(0), Int(0), Int(0), Int(70)],
                ],
            ),
        );
        install.add_virtual_file(
            "test",
            "apr_base.gda",
            test_table(
                &[
                    "ID",
                    "ModelType",
                    "ModelName",
                    "ModelTree",
                    "CombatModelTree",
                    "MovementTree",
                    "CombatMoveTree",
                    "Game_WalkSpeed",
                    "Anim_WalkSpeed",
                    "Game_RunSpeed",
                    "Anim_RunSpeed",
                    "Game_CbtSpeed",
                    "Anim_CbtSpeed",
                ],
                &[
                    &[
                        Int(34),
                        Text("c".into()),
                        Text("c_dog".into()),
                        Text("c_doga_base.anb".into()),
                        Text(String::new()),
                        Text("c_doga_expmvt.anb".into()),
                        Text(String::new()),
                        Float(1.5),
                        Float(1.5),
                        Float(5.0),
                        Float(5.0),
                        Float(4.0),
                        Float(4.0),
                    ],
                    &[
                        Int(56),
                        Text("c".into()),
                        Text("c_rat".into()),
                        Text("c_rat_base.anb".into()),
                        Text(String::new()),
                        Text("c_rat_mvt.anb".into()),
                        Text(String::new()),
                        Float(1.5),
                        Float(1.5),
                        Float(4.0),
                        Float(4.0),
                        Float(4.0),
                        Float(4.0),
                    ],
                ],
            ),
        );
        install.add_virtual_file("test", "c_doga_base.anb", anb(&[("pause", "c_dog.p.ani")]));
        install.add_virtual_file(
            "test",
            "c_doga_expmvt.anb",
            anb(&[("walkf", "c_dog.wkf.ani"), ("runf", "c_dog.rnf.ani")]),
        );
        install.add_virtual_file("test", "c_rat_base.anb", anb(&[("pause", "c_rat.pause.ani")]));
        install.add_virtual_file(
            "test",
            "c_rat_mvt.anb",
            anb(&[
                ("Transition", ""),
                ("walkf", "c_rat.run.ani"),
                ("runf", "c_rat.run.ani"),
                ("runpausefl", "c_rat.pause.ani"),
            ]),
        );
        for file in [
            "c_dog.p.ani",
            "c_dog.wkf.ani",
            "c_dog.rnf.ani",
            "c_rat.pause.ani",
            "c_rat.run.ani",
        ] {
            install.add_virtual_file("test", file, ani(1.0));
        }

        let materials = synthetic_materials("mabari_transitions");
        let mut app = App::new();
        app.init_resource::<Time>().add_plugins(ClipSetPlugin);
        init_draw_resources(&mut app, install.clone(), materials);

        let root = app.world_mut().spawn(LevelRoot).id();
        let build_entity = |app: &mut App, appearance: i32, base_tree: &str| {
            let entity = app.world_mut().spawn_empty().id();
            let figure = app.world_mut().spawn_empty().id();
            let mut base = TreeSet::default();
            base.add(base_tree);
            let built = Creature {
                figure,
                models: vec!["body".into()],
                appearance: Some(appearance),
                gender: 0,
                drawn: 0,
                rest: default(),
                rest_rotations: default(),
                animation_scale: Vec3::ONE,
                bind: default(),
                arrangements: [base.clone(), base.clone(), base.clone(), base.clone(), base],
                look_bones: default(),
                face: None,
            };
            let mut state = SystemState::<DrawBatch>::new(app.world_mut());
            {
                let mut batch = state.get_mut(app.world_mut()).unwrap();
                batch.with_drawing(&install, root, |d| {
                    let body = build_creature_body(
                        d,
                        &built,
                        BodyOptions {
                            allow_missing_pause: true,
                            ..Default::default()
                        },
                    )
                    .expect("creature body");
                    body.insert_onto(d.commands, entity, &built, false);
                });
            }
            state.apply(app.world_mut());
            entity
        };

        // 1. Mabari-like creature: no Transition node -> zero transitions, no fabricated leans, base pause intact.
        let dog = build_entity(&mut app, 34, "c_doga_base");
        let dog_perf = app.world().get::<Performer>(dog).unwrap();
        let dog_mvt = dog_perf.movement.as_ref().unwrap();
        assert!(
            dog_mvt.exploring.transitions.is_empty(),
            "movement tree without Transition node must not fabricate replacement transitions: {:?}",
            dog_mvt.exploring.transitions
        );
        assert_eq!(
            dog_mvt.exploring.run_lean, None,
            "missing runleanl/runleanr must not fabricate replacement lean clips"
        );
        assert_eq!(
            dog_perf.clips.get(&1).map(|&(n, _)| n),
            Some(dog_perf.pause),
            "PAUSE_ROW must remain bound to layers.base pause_node"
        );

        // 2. Rat-like creature: real Transition node sharing `c_rat.pause.ani` with PAUSE_ROW must keep them distinct.
        let rat = build_entity(&mut app, 56, "c_rat_base");
        let rat_perf = app.world().get::<Performer>(rat).unwrap();
        let rat_mvt = rat_perf.movement.as_ref().unwrap();
        let (trans_node, _) = rat_mvt
            .exploring
            .transitions
            .get(&74)
            .expect("explicit Transition node row 74 loaded");
        assert_ne!(
            *trans_node, rat_perf.pause,
            "transition node under groups.transition must be separate from layers.base pause_node"
        );
        assert_eq!(
            rat_perf.clips.get(&1).map(|&(n, _)| n),
            Some(rat_perf.pause),
            "PAUSE_ROW must stay bound to layers.base pause_node even when Transition uses the same .ani file"
        );
    }
}
