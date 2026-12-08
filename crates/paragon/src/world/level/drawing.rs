//! The drawing of placed objects: a placeable's model and a creature's figure where they are placed, a creature's
//! clips, and what the scripts make after the load.

use std::sync::Arc;

use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, SceneLights, StaticInstances},
};
use crate::render::render_path::{AreaLight, AreaLook};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::creature_spawn::{
    ClipRest, ClipTree, Creature, DrawnAs, EyeBind, creature_look, spawn_creature,
};
use crate::world::level::hero::{StrafeClips, Walker};
use crate::world::level::lights::{LevelLights, ObjectLighting};
use crate::world::level::loader::{Cache, Loader, static_lamps};
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use crate::world::level::{AreaToShow, Install, LevelRoot, MaterialDefinitions, ShownArea};
use bevy::ecs::system::SystemParam;
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::game::performing::{CASTS, DEATHS, DRAWS, OVERLAYS, TRANSITIONS, TWITCHES, UPPER};
use paragon_core::rendering::lights::node::{Body, RoomLights};
use paragon_core::world::WorldState;
use paragon_core::world::state::object::ObjectType;
use paragon_data::tables::Tables;

/// What drawing a placed object takes: the loader, the commands and assets, the creatures' clips
/// made so far, the level's lights and the root (spawn_area at an area's load, draw_made after).
pub(super) struct Drawing<'l, 'a, 'w, 's> {
    pub(super) loader: &'l mut Loader<'a>,
    pub(super) commands: &'l mut Commands<'w, 's>,
    pub(super) bindposes: &'l mut Assets<SkinnedMeshInverseBindposes>,
    pub(super) clips: &'l mut Assets<AnimationClip>,
    pub(super) names: &'l mut crate::audio::creature_sound::ClipNames,
    pub(super) graphs: &'l mut Assets<AnimationGraph>,
    /// The area's figure clips made so far, shared with what a creature fetches later (`creature::anim::ClipCache`).
    pub(super) cache: &'l mut crate::creature::anim::ClipCache,
    pub(super) lights: Option<&'l LevelLights>,
    pub(super) ambient: Vec3,
    pub(super) fills_from: usize,
    pub(super) root: Entity,
    /// Clips being made on the pool, under handles reserved in `clips` and filled when the drawing ends (issue #93).
    pub(super) made_clips: Vec<(Handle<AnimationClip>, crate::world::pool::Waiting<AnimationClip>)>,
}

/// The clips made on the pool put into the assets when the drawing that asked for them ends, so that a load that
/// returns has them all, as when they were made where they were asked for.
impl Drop for Drawing<'_, '_, '_, '_> {
    fn drop(&mut self) {
        let _phase = paragon_assets::profile::phase("waiting for the pool's clips");
        for (handle, waiting) in std::mem::take(&mut self.made_clips) {
            if let Some(clip) = waiting.wait() {
                _ = self.clips.insert(handle.id(), clip);
            } else {
                warn!("a clip was not made");
            }
        }
    }
}

impl Drawing<'_, '_, '_, '_> {
    pub(super) fn place(&mut self, name: String, at: &crate::world::area::Placed) -> Entity {
        let entity = self.commands.spawn_empty().id();
        self.place_into(entity, name, Transform::from_translation(at.at).with_rotation(at.turn))
    }

    /// An entity made already put where an object is placed, under the root.
    fn place_into(&mut self, entity: Entity, name: String, transform: Transform) -> Entity {
        self.commands
            .entity(entity)
            .insert((Name::new(name), transform, Visibility::default(), ChildOf(self.root)));
        entity
    }

    /// An object's light: the lamps reaching a ball of a metre and a half about its middle (a metre
    /// above its place), its nearest probe, the area's ambient.
    fn lighting_at(&self, at: Vec3) -> ObjectLighting {
        object_lighting(self.loader, self.lights, at, self.ambient)
    }

    /// A placeable drawn as the model named (a body bag's corpse model, `draw_made`).
    ///
    /// Left: the model's light subset. `CCPlaceable::AddToScene` (0x0074F7A0, 0x0074F86C to 0x0074F8EA) hands the model
    /// (its slot 0x38, `AnimBase::SetFlaggedMeshValue` 0x00A61920) the light subset of the walk grid's cell under the
    /// placeable's place (`Pathfinding::World::GetCellData` 0x00A46870, core's `WalkGrid::light_subset`; -1 with no
    /// area or no pathfinding world), which `AnimBase::SetMeshes28` (0x00A61500) writes into each mesh where the
    /// model's Object is flagged 0x10000 (`ObjectLighting::owner_prop`) or the mesh itself 0x4000. Its only reader is
    /// the light manager's choice for a drawn mesh, each frame (`LightSubsetOf` 0x004622C0, from `ChooseForLevel`
    /// 0x00464310 for such an Object and from `ChooseForMoving` 0x00464560): the share of the sun (`SetSunOf`
    /// 0x00462470) and the subset given to the static lights' choice. A placeable here is lit once, as it is drawn
    /// (`lighting_at`, through [`level_choice`]), by a material that holds the whole sun for every object drawn with
    /// it: the state's eased share of the sun is not kept, so the index that would shade it is not either.
    pub(super) fn draw_placeable_as(&mut self, placed: &crate::world::area::Placed, model: &str) -> (Entity, usize) {
        let entity = self.commands.spawn_empty().id();
        self.draw_placeable_into(
            entity,
            &placed.template,
            Transform::from_translation(placed.at).with_rotation(placed.turn),
            model,
        )
    }

    fn draw_placeable_into(
        &mut self,
        entity: Entity,
        template: &str,
        transform: Transform,
        model: &str,
    ) -> (Entity, usize) {
        let entity = self.place_into(entity, format!("placeable {template}"), transform);
        let lighting = self.lighting_at(transform.translation);
        let mut own = Assembly::default();
        // Its nodes animated by it (a door's leaf, a chest's lid: rigid nodes its state's clips move,
        // doors.rs), their rest translations kept for the clips' offsets.
        let _phase = paragon_assets::profile::phase("draw_placeable (self)");
        let drawn = spawn_model_tree(
            self.loader,
            self.commands,
            self.bindposes,
            entity,
            model,
            &lighting,
            Some(entity),
            &mut own,
            true,
        );
        self.commands
            .entity(entity)
            .insert(crate::world::doors::PlaceableRest(own.translations));
        (entity, drawn)
    }

    /// A creature assembled from its template where it is placed.
    pub(super) fn draw_creature(
        &mut self,
        placed: &crate::world::area::Placed,
        look: Option<&paragon_assets::Look>,
    ) -> (Entity, Creature) {
        let entity = self.commands.spawn_empty().id();
        self.draw_creature_into(entity, placed, look)
    }

    /// The same into an entity made already (a cutscene's figure).
    pub(super) fn draw_creature_into(
        &mut self,
        entity: Entity,
        placed: &crate::world::area::Placed,
        look: Option<&paragon_assets::Look>,
    ) -> (Entity, Creature) {
        self.draw_figure(
            entity,
            &placed.template,
            Transform::from_translation(placed.at).with_rotation(placed.turn),
            look,
        )
    }

    pub(super) fn draw_figure(
        &mut self,
        entity: Entity,
        template: &str,
        transform: Transform,
        look: Option<&paragon_assets::Look>,
    ) -> (Entity, Creature) {
        let entity = self.place_into(entity, format!("creature {template}"), transform);
        let at = transform.translation;
        let lighting = match self.lights {
            Some(lights) => lights.for_figure(at + Vec3::Z, self.ambient, self.fills_from),
            None => self.lighting_at(at),
        };
        let built = spawn_creature(
            self.loader,
            self.commands,
            self.bindposes,
            entity,
            template,
            look,
            &lighting,
            Some(entity),
        );
        self.commands
            .entity(entity)
            .insert(DrawnAs(built.appearance.unwrap_or(0)));
        (entity, built)
    }

    /// A creature's clips and its Performer and Walker, for the commands the scripts give it;
    /// whether it plays an ambient pattern.
    pub(super) fn animate_creature(&mut self, entity: Entity, placed: &crate::world::area::Placed, built: &Creature) {
        self.animate_figure(entity, placed.at, placed.turn, built);
    }

    pub(super) fn animate_figure(&mut self, entity: Entity, at: Vec3, turn: Quat, built: &Creature) {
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
        // Its other clips, in the order of their rows in `ids`.
        let swings = crate::scripting::attack::swings(install);
        let row_count =
            swings.len() + CASTS.len() + DEATHS.len() + TWITCHES.len() + OVERLAYS.len() + DRAWS.len() + UPPER.len();
        // Walk, combat pause and run, run, two leans, and six strafes follow the rows.
        let mut chosen = Vec::with_capacity(row_count + TRANSITIONS.len() + 12);
        let mut ids = Vec::with_capacity(row_count);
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
        let file_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
            crate::scripting::performer::clips::tree_file(install, ctree, set, id)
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
        // The walk cycle, for the moves its commands ask: its trees' walkf (anim_base row 56),
        // else the humanoid one; kept apart from the animations by row.
        let walk = clip_of(56)
            .as_deref()
            .and_then(&mut make)
            .or_else(|| make("mov.walkf.ani"));
        // S5: the swings of its attack commands (scripting/attack.rs), anim_combat's Attack v1 and Miss
        // v1; the rows the engine picks by the results (0x0069F530) are not read yet.
        // S5: the conjures and casts of its abilities (scripting/abilities.rs).
        // sf-creatures: and its death (scripting/death.rs, `die`).
        let mut other_files: Vec<(i32, u64, String)> = Vec::new();
        let mut cast_events = HashMap::with_capacity(CASTS.len());
        for id in swings
            .iter()
            .copied()
            .chain(CASTS)
            .chain(DEATHS)
            .chain(TWITCHES)
            .chain(OVERLAYS)
        {
            // An ability's clip is the creature's own: core's lookup falls back to the pause where its trees have
            // none (the rat's and the stone golem's have no cast), and the engine plays nothing then, so no
            // impact comes (the use ends at once, cost paid: seen in Eluvian, a mage in mouse form).
            let file = paragon_core::game::performing::own_clip(id, file_in(base, id), pause_file_name.as_deref());
            // A row several trees have is another clip as the list is moved (`SetCombatTrees` 0x006A7F30,
            // `UpdateWeaponTrees` 0x006A56B0: a dual wielder's die), kept for each arrangement it differs in.
            for (set, &stamp) in built.arrangements[1..].iter().zip(&stamps[1..]) {
                let other = paragon_core::game::performing::own_clip(id, file_in(set, id), pause_file_name.as_deref());
                if other != file
                    && let Some(other) = other
                {
                    other_files.push((id, stamp, other));
                }
            }
            if CASTS.contains(&id)
                && let Some(file) = &file
            {
                cast_events.insert(id, crate::scripting::abilities::cast_events(install, file));
            }
            if let Some(made) = file.as_deref().and_then(&mut make) {
                chosen.push(made);
                ids.push(id);
            }
        }
        // Its draw and its sheathing (anim_combat 100, 101, and 177, 178 while fighting) in the tree of
        // its weapon set, with the events that move its weapons (scripting/performer.rs's `move_weapons`).
        // The moving draw and sheathe use the upper body's equip and unequip rows in the overlay tree.
        let mut draw_events = HashMap::with_capacity(DRAWS.len() + UPPER.len());
        for row in DRAWS.into_iter().chain(UPPER) {
            let Some(file) = tree_in(base, row) else {
                continue;
            };
            if let Some(made) = make(&file) {
                chosen.push(made);
                ids.push(row);
                draw_events.insert(row, crate::scripting::performer::weapons::weapon_events(install, &file));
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
        let mut stop_ids = Vec::with_capacity(TRANSITIONS.len());
        for row in TRANSITIONS {
            if let Some(made) = clip_of(row).as_deref().and_then(&mut make) {
                chosen.push(made);
                stop_ids.push((row, chosen.len() - 1));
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
        // The rows the list's arrangement changes, after every row the figure keeps by its place.
        let mut other_rows = Vec::with_capacity(other_files.len());
        for (id, stamp, file) in other_files {
            if let Some(made) = make(&file) {
                chosen.push(made);
                other_rows.push((id, stamp, chosen.len() - 1));
            }
        }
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
        let mut draw = crate::creature::ambient::Draw((u64::from(at.x.to_bits()) << 32) ^ u64::from(at.y.to_bits()));
        let mut player = AnimationPlayer::default();
        let mut transitions = crate::creature::clipset::ClipSet::of_install(&self.loader.shared);
        // A body's first rows (`AnimBase::AnimBase` 0x00A60B50) with the trees its model was built with (`BuildModel`
        // 0x006BDC70), the pause's play recorded in them; the set brings them to the creature's object (`ClipSet`'s
        // hooks).
        let mut rows = paragon_core::animation::playing::PlayingRows::default();
        *rows.trees_mut() = base.clone();
        // A pause the trees lack has no clip to seek in.
        let start = pause_length.map_or(0.0, |length| {
            let phase = draw.pause_phase();
            if phase < 0.0 { length + phase } else { phase }
        });
        transitions
            .play(
                &mut rows,
                &mut player,
                crate::creature::clipset::PAUSE_ROW,
                pause_node,
                std::time::Duration::ZERO,
            )
            .repeat()
            .seek_to(start.max(0.0));
        // Its clips by animation for the commands it is given: its pause (row 1) where its trees have one, and the
        // others.
        let clips_by_id = pause_length.map(|length| (1, (pause_node, length))).into_iter().chain(
            ids.iter()
                .zip(nodes.iter().zip(&lengths))
                .map(|(&id, (&node, &length))| (id, (node, length))),
        );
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
        // A row the figure was built with is its clip in each arrangement that finds the same file; the rows that
        // differ come after, for theirs.
        for (row, clip) in clips_by_id {
            for &stamp in &stamps {
                performer.clips.insert_for(stamp, row, clip);
            }
        }
        performer.appearance_row = built.appearance.unwrap_or(0);
        performer.layers = Some(layers);
        performer.kinds = kinds;
        performer.events = draw_events;
        performer.cast_events = cast_events;
        performer.set_weapon_set(built.record);
        for (row, stamp, at) in other_rows {
            performer.clips.insert_for(stamp, row, (nodes[at], lengths[at]));
        }
        for (row, at) in stop_ids {
            for &stamp in &stamps {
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
            ClipRest(built.rest.clone(), built.animation_scale),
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
                run: run_at.map(|i| nodes[i]),
                run_lean: lean_at.map(|(l, r)| (nodes[l], nodes[r])),
                strafe: strafe_at
                    .zip(speed_of("Game_CbtStrFSpeed").filter(|v| *v > 0.0))
                    .map(|(at, speed)| StrafeClips {
                        nodes: at.map(|i| nodes[i]),
                        speed,
                        clip_speed: moves.anim_strafe_speed,
                    }),
                ..Walker::default()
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

/// A body bag's model once its corpse has decayed (`InitBodyBagFromCreature` 0x007526F0 names it, 0x0074CB80, and loads
/// it as the bag stops being a body bag, `SetIsBodyBag(0)` at 0x0075276D; a body bag still, +0x600, has none):
/// apr_base's CorpseModel of the appearance cached on it (+0x668), or PLC_BonePile_01_0 where it is empty. The bag is
/// drawn and met (ground.rs `placeable_shapes`: the model's `.phy`, plc_corpsehmn_01_0's Items box) by it.
pub fn corpse_model_of(
    install: &paragon_assets::Index,
    placeable: Option<&paragon_core::world::objects::placeable::Placeable>,
) -> Option<String> {
    let appearance = corpse_appearance(placeable)?;
    Some(
        install
            .worksheet_cell(2, appearance, "CorpseModel")
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| paragon_core::world::doors::BONE_PILE_MODEL.to_owned()),
    )
}

fn corpse_appearance(placeable: Option<&paragon_core::world::objects::placeable::Placeable>) -> Option<i32> {
    let container = &placeable?.container;
    (container.is_body_bag == 0 && container.body_bag_appearance != 0).then_some(container.body_bag_appearance)
}

/// The creatures and placeables the scripts made in the area shown after its load (CreateObject,
/// a body bag): each drawn where the script world has it, with its clips, once.
pub fn draw_made(
    install: Option<Res<Install>>,
    mut tried: Local<TriedModels>,
    mut params: ParamSet<(Option<MadeRead>, Option<MadeDraw>)>,
) {
    let (Some(install), Some(read)) = (install, params.p0()) else {
        return;
    };
    let MadeRead {
        world,
        state,
        shown,
        shown_area,
        roots,
        objects,
        ids,
        table,
    } = read;
    let (Some(_), Some(area_object), Ok(root)) = (&shown.0, shown_area.0, roots.single()) else {
        return;
    };
    let install = &install.0;
    let w = paragon_core::world::World::from_ecs(world);
    let TriedModels {
        root: tried_root,
        models,
        drawn,
        gone,
        made,
    } = &mut *tried;
    drawn.clear();
    gone.clear();
    made.clear();
    // Such a bag drawn as nothing before (no model while its corpse lay there) is drawn again with it.
    for (entity, o, usable) in &objects {
        let Some(id) = o.id_in(&ids) else { continue };
        if !usable && w.get(id).is_some() && corpse_appearance(w.placeable(id)).is_some() {
            gone.push(entity);
        } else {
            drawn.insert(id);
        }
    }
    // An object drawn now is not "tried": when it is let go (redraw_changed: a shape taken, and taken back) it is drawn
    // again. Only an object that came out as nothing stays tried, so as not to be tried every frame.
    models.retain(|id, _| !drawn.contains(id));
    // A level shown again (a new root) has everything to draw anew.
    if *tried_root != Some(root) {
        *tried_root = Some(root);
        models.clear();
    }
    let hero = state.hero();
    made.extend(
        table
            .iter()
            .filter(|(id, _)| *id != hero && !drawn.contains(id))
            .filter_map(|(id, _)| {
                let o = w.get(id)?;
                let place = w.place(id)?;
                if place.area != area_object || o.resref.is_empty() {
                    return None;
                }
                let creature = match o.kind {
                    ObjectType::Creature => true,
                    ObjectType::Placeable => false,
                    _ => return None,
                };
                let model = (!creature).then(|| corpse_model_of(install, w.placeable(id))).flatten();
                let name = model.as_deref().unwrap_or(&o.resref);
                let tried = models.entry(id).or_default();
                if tried.contains(name) {
                    return None;
                }
                tried.insert(name.to_owned());
                Some(MadeObject {
                    id,
                    template: o.resref.clone(),
                    transform: Transform::from_translation(place.position.glam())
                        .with_rotation(Quat::from_rotation_z(place.facing().to_radians())),
                    active: w.activity(id).is_some_and(|a| a.active),
                    creature,
                    model,
                    look: creature.then(|| creature_look(install, w, id)).flatten(),
                })
            }),
    );
    let Some(MadeDraw {
        mut commands,
        definitions,
        defaults,
        light,
        look,
        level_lights,
        mut assets,
        mut bindposes,
        mut clips,
        mut graphs,
    }) = params.p1()
    else {
        return;
    };
    for entity in gone.drain(..) {
        commands.entity(entity).despawn();
    }
    if made.is_empty() {
        return;
    }
    // OnModelReady can deliver scripts. Queue it after all of this pass's drawings and their bindings.
    let mut modelled = Vec::new();
    {
        let (mut loader, fills_from) =
            assets.loader(install, &definitions.0, &defaults, *look, level_lights.as_deref());
        // Each creature's files made ready on the pool while those before it are drawn.
        loader.prepare_creatures(
            made.iter()
                .filter(|object| object.creature)
                .map(|object| (object.template.clone(), object.look.clone())),
        );
        let mut d = Drawing {
            loader: &mut loader,
            commands: &mut commands,
            bindposes: &mut bindposes,
            clips: &mut clips.assets,
            names: &mut clips.names,
            graphs: &mut graphs,
            cache: &mut clips.cache,
            lights: level_lights.as_deref(),
            ambient: light.ambient,
            fills_from,
            root,
            made_clips: Vec::new(),
        };
        for MadeObject {
            id,
            template,
            transform,
            active,
            creature,
            model,
            look,
        } in made.drain(..)
        {
            let entity = d.commands.spawn_empty().id();
            if creature {
                let (_, built) = d.draw_figure(entity, &template, transform, look.as_ref());
                d.animate_figure(entity, transform.translation, transform.rotation, &built);
            } else if let Some(model) = model.or_else(|| crate::world::area::placeable_model(install, &template)) {
                d.draw_placeable_into(entity, &template, transform, &model);
                d.commands.entity(entity).insert(crate::world::interact::Usable);
                modelled.push(id);
            } else {
                // Drawn as nothing, but known, so as not to be tried again.
                d.place_into(entity, format!("placeable {template}"), transform);
            }
            d.commands
                .entity(entity)
                .queue(crate::scripting::objects::drawing_of(id));
            if !active {
                d.commands.entity(entity).insert(Visibility::Hidden);
            }
            info!(
                "drawn as made: {} {}",
                if creature { "creature" } else { "placeable" },
                template
            );
        }
    }
    if !modelled.is_empty() {
        let install = install.clone();
        commands.queue(move |world: &mut World| {
            world.resource_mut::<WorldState>().set_changed();
            crate::scripting::install_data::with_install_data(
                paragon_core::world::World::from_ecs_mut(world),
                &install,
                |f| {
                    for id in modelled {
                        f.on_model_ready(id, false);
                    }
                },
            );
        });
    }
}

/// Each model tried since the current level root was drawn, including those that could not be read.
#[derive(Default)]
pub struct TriedModels {
    root: Option<Entity>,
    models: std::collections::HashMap<u32, std::collections::HashSet<String>>,
    drawn: std::collections::HashSet<u32>,
    gone: Vec<Entity>,
    made: Vec<MadeObject>,
}

struct MadeObject {
    id: u32,
    template: String,
    transform: Transform,
    active: bool,
    creature: bool,
    model: Option<String>,
    look: Option<paragon_assets::Look>,
}

/// What [`draw_made`] reads before it draws: the level shown, its area's object and the objects drawn.
#[derive(SystemParam)]
pub struct MadeRead<'w, 's> {
    world: &'w World,
    state: Res<'w, WorldState>,
    table: Res<'w, paragon_core::world::state::object_table::Objects>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    shown: Res<'w, AreaToShow>,
    shown_area: Res<'w, ShownArea>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    objects: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::scripting::Draws,
            Has<crate::world::interact::Usable>,
        ),
    >,
}

/// What [`draw_made`] draws with: the commands, the install's materials, the level's light and the asset stores.
#[derive(SystemParam)]
pub struct MadeDraw<'w, 's> {
    commands: Commands<'w, 's>,
    definitions: Res<'w, MaterialDefinitions>,
    defaults: Res<'w, DefaultTextures>,
    light: Res<'w, AreaLight>,
    look: Res<'w, AreaLook>,
    level_lights: Option<Res<'w, LevelLights>>,
    assets: DrawAssets<'w>,
    bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    clips: crate::audio::creature_sound::NamedClips<'w>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
}

/// A model drawn whole under its entity once it is added, lit as an object at `at` (the game's space): an arrow's
/// (arrows.rs, prj_base's ModelName), whose mesh an effect's model (render/vfx/start.rs's ModelEffect: its emitters and
/// lights) does not draw.
#[derive(Component, Clone, Debug)]
pub struct DrawModel {
    pub model: String,
    pub at: Vec3,
}

/// Each `DrawModel` added: its model's tree spawned under it, as a placeable's is.
pub fn draw_models(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    level_lights: Option<Res<LevelLights>>,
    mut assets: DrawAssets,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    added: Query<(Entity, &DrawModel), Added<DrawModel>>,
) {
    if added.is_empty() {
        return;
    }
    let (mut loader, _) = assets.loader(&install.0, &definitions.0, &defaults, *look, level_lights.as_deref());
    for (entity, drawn) in &added {
        let lighting = object_lighting(&loader, level_lights.as_deref(), drawn.at, light.ambient);
        let mut own = Assembly::default();
        spawn_model_tree(
            &mut loader,
            &mut commands,
            &mut bindposes,
            entity,
            &drawn.model,
            &lighting,
            None,
            &mut own,
            true,
        );
    }
}

/// Room visibility and the lamp slice of the current level, shared with models drawn after load.
#[derive(Resource)]
pub(crate) struct StaticLevelLamps {
    pub(crate) first: u32,
    pub(super) count: usize,
    pub(super) rooms: RoomLights,
}

fn object_lighting(loader: &Loader<'_>, lights: Option<&LevelLights>, at: Vec3, ambient: Vec3) -> ObjectLighting {
    let centre = at + Vec3::Z;
    let radius = 1.5;
    let mut lighting = lights.map_or_else(
        || ObjectLighting {
            lamps: Vec::new(),
            ambient,
            probe: None,
            owner_prop: false,
        },
        |lights| lights.for_object(centre, radius, ambient),
    );
    if let Some(level) = loader.level_static_lamps.filter(|_| lights.is_some()) {
        let room = crate::movement::ground::walk_scene().map(|g| g.room_at(centre.to_array()));
        lighting.lamps = static_lamps(
            &loader.lamps[..level.count],
            &level.rooms,
            &Body {
                centre: centre.core(),
                radius,
                room,
            },
        );
    }
    lighting
}

/// The asset stores a level's drawing adds to, as one system parameter.
#[derive(bevy::ecs::system::SystemParam)]
pub struct DrawAssets<'w> {
    pub(super) meshes: ResMut<'w, Assets<Mesh>>,
    pub(super) standard: ResMut<'w, Assets<StandardMaterial>>,
    pub(super) statics: ResMut<'w, Assets<DaoStatic>>,
    pub(super) instances: ResMut<'w, StaticInstances>,
    pub(super) scene_lights: ResMut<'w, SceneLights>,
    pub(super) level_static_lamps: Option<Res<'w, StaticLevelLamps>>,
    pub(super) terrains: ResMut<'w, Assets<crate::render::material::terrain::DaoTerrain>>,
    pub(super) skies: ResMut<'w, Assets<crate::render::material::sky::DaoSky>>,
    pub(super) clouds: ResMut<'w, Assets<crate::render::material::sky::DaoClouds>>,
    pub(super) vistas: ResMut<'w, Assets<crate::render::material::terrain::DaoVista>>,
    pub(super) distortions: ResMut<'w, Assets<crate::render::material::distortion::DaoDistortion>>,
    pub(super) waters: ResMut<'w, Assets<crate::render::material::water::DaoWater>>,
    pub(super) flows: ResMut<'w, Assets<crate::render::material::water::DaoFlowingWater>>,
    pub(super) lavas: ResMut<'w, Assets<crate::render::material::water::DaoLava>>,
    pub(super) characters: ResMut<'w, Assets<crate::render::material::character::DaoCharacter>>,
    pub(super) images: ResMut<'w, Assets<Image>>,
    pub(super) picture_stats: ResMut<'w, super::pictures::PictureStats>,
}

impl DrawAssets<'_> {
    /// A loader adding to these stores over `install`'s files, with the level's `look` and, from `lights`, every room's
    /// lamps and fills and its baked probes; and where in the lamps the fills begin (none without lights).
    pub(super) fn loader<'a>(
        &'a mut self,
        install: &'a std::sync::Arc<paragon_assets::Index>,
        definitions: &'a paragon_assets::Materials,
        defaults: &'a DefaultTextures,
        look: AreaLook,
        lights: Option<&LevelLights>,
    ) -> (Loader<'a>, usize) {
        let (lamps, fills_from) = lights.map_or((Vec::new(), 0), LevelLights::lamps_and_fills);
        let loader = Loader {
            install,
            shared: install.clone(),
            definitions,
            meshes: &mut self.meshes,
            standard: &mut self.standard,
            statics: &mut self.statics,
            instances: &mut self.instances,
            scene_lights: &mut self.scene_lights,
            first_scene_light: self.level_static_lamps.as_deref().map(|level| level.first),
            level_static_lamps: self.level_static_lamps.as_deref(),
            terrains: &mut self.terrains,
            skies: &mut self.skies,
            clouds: &mut self.clouds,
            vistas: &mut self.vistas,
            distortions: &mut self.distortions,
            waters: &mut self.waters,
            flows: &mut self.flows,
            lavas: &mut self.lavas,
            characters: &mut self.characters,
            images: &mut self.images,
            picture_stats: &mut self.picture_stats,
            defaults,
            lamps,
            probes: lights.map_or_default(|l| l.probes.clone()),
            look,
            cache: Cache::default(),
            pending: Vec::new(),
        };
        (loader, fills_from)
    }
}
