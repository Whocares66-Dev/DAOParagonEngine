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

impl Drawing<'_, '_, '_, '_> {
    /// A figure without a new creature to start (paperdoll, cutscene or redress).
    pub(in crate::world::level) fn animate_figure(&mut self, entity: Entity, at: Vec3, turn: Quat, built: &Creature) {
        self.animate_body(entity, at, turn, built, None);
    }

    pub(in crate::world::level) fn animate_body(
        &mut self,
        entity: Entity,
        at: Vec3,
        turn: Quat,
        built: &Creature,
        start: Option<i32>,
    ) {
        let _phase = paragon_assets::profile::phase("animate_creature (self)");
        let install = self.loader.install;
        // Animated by its trees, a humanoid or not (the rat, the wolves, the wisps), where it has
        // a skeleton and an appearance.
        if built.models.is_empty() || built.appearance.is_none() {
            return;
        }
        // Each clip as Bevy's once, with its length, for the creatures it is made the same for (anim::ClipKey), in the
        // area's cache, which the rows a creature fetches later take theirs from too (`creature::anim::figure_clip`).
        // Made on the pool (a pure function of the clip, the rest and the clip's events file), under a handle reserved
        // now.
        let shared = &self.loader.shared;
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
            let made = self.cache.get_or_make(key, length, || {
                let handle = self.clips.reserve_handle();
                self.names.insert(&handle, name, length);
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
                self.made_clips.push((handle.clone(), waiting));
                handle
            });
            sampled.insert(made.0.id(), sampling);
            Some(made)
        };
        // Each animation's clip from the creature's trees (core's anb::ClipOf): 1 the pause, where its trees have one.
        // A creature with a model plays its rows whatever its trees hold (`CCCreature::AnimationStepLength` 0x006957A0
        // tests only for the model's AnimBase), so one without a pause still has all its other rows
        // (`anim::creature_graph`).
        let appearance = built.appearance.unwrap_or(1);
        // Its movement trees and speeds (apr_base, `MovementAnimController::LoadAppearance` 0x00A6B2B0).
        let moves = paragon_core::ai::movement::load_appearance(
            &crate::scripting::install_data::InstallData::new(install, None),
            appearance,
            built.gender,
            &crate::creature::trees::has_resource(install),
        );
        let clip_of = |id: i32| install.anim_clip(appearance, built.gender, id);
        let pause_file_name = clip_of(1);
        let pause = pause_file_name.as_deref().and_then(&mut make);
        let mut chosen = Vec::new();
        let mut fixed_rows = Vec::with_capacity(DRAWS.len() + UPPER.len() + TRANSITIONS.len());
        // Its combat stance: its combat trees' pause and run (anim_base rows 1 and 70), where they
        // differ from exploring's.
        let combat_of = |id: i32| install.anim_clip_combat(appearance, built.gender, id);
        // The clip of a row in the creature's animation set as its list holds it (`creature::trees`): the first tree of
        // the list that has the row, else core's lookup (the row's Replacement). The weapons' trees (OW.anb, WS.anb,
        // Staff.anb and the rest, with anim_combat's rows: the ready pause, swings and casts) come before the
        // creature's own CombatModelTree (the unarmed one) once the weapons are drawn (`UpdateWeaponTrees` 0x006A56B0),
        // whatever the combat trees.
        let ctree = ClipTree {
            appearance,
            gender: built.gender,
        };
        let tree_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
            crate::scripting::performer::clips::tree_clip(install, set, id)
        };
        // The stamps of the arrangements the list can be in, for the clips made for each.
        let stamps: Vec<u64> = built
            .arrangements
            .iter()
            .map(paragon_core::animation::trees::TreeSet::stamp)
            .collect();
        // The first is the built list; the second the combat trees on with the weapons drawn.
        let (base, fighting) = (&built.arrangements[0], &built.arrangements[1]);
        let combat_pause = tree_in(fighting, 1)
            .or_else(|| combat_of(1))
            .filter(|f| Some(f) != pause_file_name.as_ref())
            .as_deref()
            .and_then(&mut make);
        let combat_run = combat_of(70).as_deref().and_then(&mut make);
        // #34: the run cycle, its trees' runf (anim_base row 70), for the moves that run.
        let run = clip_of(70).as_deref().and_then(&mut make);
        let walk = crate::creature::trees::walk_file(install, &moves.movement_tree)
            .as_deref()
            .and_then(&mut make);
        let mut chosen_files: Vec<(String, usize)> = Vec::new();
        let action_clips =
            crate::creature::trees::action_clips(install, &built.arrangements, pause_file_name.as_deref(), |file| {
                let made = make(file)?;
                let slot = chosen.len();
                chosen_files.push((file.to_owned(), slot));
                chosen.push(made);
                Some(slot)
            });
        // Its draw and its sheathing (anim_combat 100, 101, and 177, 178 while fighting) in the tree of
        // its weapon set, with the events that move its weapons (scripting/performer.rs's `move_weapons`).
        // The moving draw and sheathe use the upper body's equip and unequip rows in the overlay tree.
        let mut draw_events = HashMap::with_capacity(DRAWS.len() + UPPER.len());
        for row in DRAWS.into_iter().chain(UPPER) {
            let Some(file) = tree_in(base, row) else {
                continue;
            };
            if let Some(made) = make(&file) {
                draw_events.insert(row, crate::scripting::performer::weapons::weapon_events(install, &file));
                chosen_files.push((file, chosen.len()));
                chosen.push(made);
                fixed_rows.push((row, chosen.len() - 1));
            }
        }
        let walk_at = walk.map(|w| {
            chosen.push(w);
            chosen.len() - 1
        });
        let combat_pause_at = combat_pause.map(|c| {
            chosen.push(c);
            chosen.len() - 1
        });
        let combat_run_at = combat_run.map(|c| {
            chosen.push(c);
            chosen.len() - 1
        });
        for row in TRANSITIONS {
            if let Some(file) = clip_of(row)
                && let Some(made) = make(&file)
            {
                chosen_files.push((file, chosen.len()));
                chosen.push(made);
                fixed_rows.push((row, chosen.len() - 1));
            }
        }
        let run_at = run.map(|r| {
            chosen.push(r);
            chosen.len() - 1
        });
        // The run's lean clips (0x00A6A9A0 asks the trees for anims 66 and 65).
        let lean_at = match (
            clip_of(66).as_deref().and_then(&mut make),
            clip_of(65).as_deref().and_then(&mut make),
        ) {
            (Some(left), Some(right)) => {
                chosen.push(left);
                chosen.push(right);
                Some((chosen.len() - 2, chosen.len() - 1))
            }
            _ => None,
        };
        // The combat movement tree's strafe leaves (apr_base's CombatMoveTree as `LoadAppearance` names it, a female's
        // `_fem` tree where the install has it; by node name), for the moves it makes facing its target in combat
        // (movement/walk.rs; `paragon_core::ai::strafe`).
        let strafe_at: Option<[usize; 6]> = 'strafe: {
            let Some(tree) = moves.combat_move_tree_file() else {
                break 'strafe None;
            };
            let mut at = [0usize; 6];
            for (slot, name) in ["walkf", "walkfl", "walkfr", "walkb", "walkbl", "walkbr"]
                .into_iter()
                .enumerate()
            {
                let Some(made) = install.tree_node_clip(&tree, name).as_deref().and_then(&mut make) else {
                    break 'strafe None;
                };
                chosen.push(made);
                at[slot] = chosen.len() - 1;
            }
            Some(at)
        };
        let lengths: Vec<f32> = chosen.iter().map(|(_, l)| *l).collect();
        let sampling_of = |h: &Handle<AnimationClip>| sampled.get(&h.id()).copied().unwrap_or_default();
        let pause_length = pause.as_ref().map(|(_, length)| *length);
        let crate::creature::anim::CreatureGraph {
            graph,
            layers,
            pause: pause_node,
            nodes,
            kinds,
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
        let mut player = AnimationPlayer::default();
        let mut transitions = crate::creature::clipset::ClipSet::of_install(&self.loader.shared);
        let mut rows = paragon_core::animation::playing::PlayingRows::default();
        *rows.trees_mut() = base.clone();
        if let Some(row) = start {
            // ChooseAmbientIdle (0x006A26D0) sets next before BuildModel plays it. A saved
            // animation can still take its place before the first world pass.
            rows.set_next(row);
            self.commands
                .entity(entity)
                .insert(crate::scripting::performer::play_rows::StartRow);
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
        // Its speeds (apr_base, as MovementAnimController::LoadAppearance 0x00A6B2B0 read them): it walks at
        // Game_WalkSpeed, its cycle covering Anim_WalkSpeed.
        // The speed with a move target is not `LoadAppearance`'s: `GetSpeed` (0x00A63120) reads Game_CbtStrFSpeed
        // itself.
        let speed_of = |column: &str| {
            built
                .appearance
                .and_then(|a| install.table_number("apr_base.gda", a, column).ok())
                .map(|v| v as f32)
        };
        let walk_speed = moves.walk_speed;
        let clip_speed = moves.anim_walk_speed;
        let run_speed = moves.run_speed;
        let run_clip_speed = moves.anim_run_speed;
        let mut performer = crate::scripting::performer::Performer::new(pause_node, HashMap::default());
        performer.clips.follow(base, |_, _| None);
        if let (Some(file), Some(length)) = (&pause_file_name, pause_length) {
            performer.clips.insert_file(file, (pause_node, length));
        }
        for (file, at) in chosen_files {
            performer.clips.insert_file(&file, (nodes[at], lengths[at]));
        }
        performer.appearance_row = built.appearance.unwrap_or(0);
        performer.layers = Some(layers);
        performer.kinds = kinds;
        performer.events = draw_events;
        performer.set_weapon_set(built.record);
        for (row, stamp, at) in action_clips {
            performer.clips.insert_for(stamp, row, (nodes[at], lengths[at]));
        }
        for &stamp in &stamps {
            if let Some(length) = pause_length {
                performer.clips.insert_for(stamp, 1, (pause_node, length));
            }
            for &(row, at) in &fixed_rows {
                performer.clips.insert_for(stamp, row, (nodes[at], lengths[at]));
            }
        }
        performer.walk = walk_at.map(|i| (nodes[i], walk_speed / clip_speed.max(0.01)));
        performer.run = run_at.map(|i| (nodes[i], run_speed / run_clip_speed.max(0.01)));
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
                combat_run_at.map(|i| nodes[i]),
                (moves.combat_speed, moves.anim_combat_speed),
            )
        });
        self.commands.entity(entity).insert((
            player,
            (transitions, rows),
            AnimationGraphHandle(self.graphs.add(graph)),
            ClipRest(built.rest.clone(), built.animation_scale, built.rest_rotations.clone()),
            EyeBind(built.bind.clone()),
            ctree,
            performer,
            Walker {
                controller: paragon_core::ai::movement::movement_controller::MovementController {
                    walk_speed,
                    clip_speed,
                    run_speed,
                    run_clip_speed,
                    orientation: crate::vector::orientation_of(turn),
                    ..Default::default()
                },
                walk: walk_at.map(|i| nodes[i]),
                pause: Some(pause_node),
                run: run_at.map(|i| nodes[i]),
                run_lean: lean_at.map(|(l, r)| (nodes[l], nodes[r])),
                strafe: strafe_at
                    .zip(speed_of("Game_CbtStrFSpeed").filter(|v| *v > 0.0))
                    .map(|(at, speed)| StrafeClips {
                        nodes: at.map(|i| nodes[i]),
                        speed,
                        clip_speed: moves.anim_strafe_speed,
                    }),
            },
        ));
        // Its head and eyes turned toward what it looks at (lookat.rs), where its trees have the clips.
        let _look_phase = paragon_assets::profile::phase("lookat::make");
        if let Some(look) = crate::creature::lookat::make(
            install,
            appearance,
            built.gender,
            &built.look_bones,
            at.x.to_bits() ^ at.y.to_bits().rotate_left(13),
        ) {
            self.commands.entity(built.figure).insert(look);
        }
        if let Some(face) = built.face.clone() {
            self.commands.entity(built.figure).insert(face);
        }
        // Its batches are the scripts' (creature_core, rules_core, sys_ambient_h's
        // Ambient_DoSomething), given as commands; the clips of those are fetched as they are asked
        // for (scripting/performer.rs's `fetch_clips`).
    }
}
