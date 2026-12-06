//! The creature walked: the hero's spawn at the start, its walker and its clips.

use crate::creature::anim::ClipKinds;
use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::scripting::rules;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use crate::world::level::creature_spawn::{ClipRest, ClipTree, EyeBind, spawn_creature};
use crate::world::level::drawing::DrawAssets;
use crate::world::level::lights::{LevelLights, ObjectLighting};
use crate::world::level::loader::{Cache, Loader};
use crate::world::level::redraw::{HeroDrawnFrom, Redraw};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions, ShownArea, StartAt};
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_data::tables::Tables;

/// The creature walked from clicks (spawn_character's), apart from the area's creatures, who
/// walk as their commands say.
#[derive(Component)]
pub struct Player;

/// A creature walking the level: its movement controller's state (core's
/// [`MovementController`](paragon_core::ai::movement::movement_controller::MovementController): its path and where it is along
/// it, its speeds, its orientation vector, its state, the transition clip it holds) and the handles of its clips in its
/// animation graph: its walk cycle, its pause (animation 1 from its trees, looped while it stands), its run cycle (#34:
/// anim_base row 70, runf), its run's lean clips left and right (anim_base rows 66 runleanl and 65 runleanr, where its trees
/// have both) and the combat movement tree's strafe leaves.
#[derive(Component, Default)]
pub struct Walker {
    pub controller: paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>,
    pub walk: Option<AnimationNodeIndex>,
    pub pause: Option<AnimationNodeIndex>,
    pub run: Option<AnimationNodeIndex>,
    pub run_lean: Option<(AnimationNodeIndex, AnimationNodeIndex)>,
    pub strafe: Option<StrafeClips>,
}

impl std::ops::Deref for Walker {
    type Target = paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>;

    fn deref(&self) -> &Self::Target {
        &self.controller
    }
}

impl std::ops::DerefMut for Walker {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controller
    }
}

/// The six leaves of the combat movement tree (`walkf`, `walkfl`, `walkfr`, `walkb`, `walkbl`, `walkbr`), apr_base's
/// `Game_CbtStrFSpeed` (the speed with a move target, `GetSpeed` 0x00A63120) and `Anim_CbtStrFSpeed` (the speed the leaves were
/// authored at, `UpdatePlayRate` 0x00A6B5D0: the rate is the speed over it).
#[derive(Clone, Copy, Debug)]
pub struct StrafeClips {
    pub nodes: [AnimationNodeIndex; 6],
    pub speed: f32,
    pub clip_speed: f32,
}

impl Walker {
    /// A figure drawn again (`redraw_hero`): the new figure's cycles and their speeds, the walk under way kept (its path, its
    /// facing, its speed now); a transition clip of the old graph's is dropped.
    pub(super) fn refigure(&mut self, figure: Walker) {
        self.walk = figure.walk;
        self.pause = figure.pause;
        self.walk_speed = figure.walk_speed;
        self.clip_speed = figure.clip_speed;
        self.run = figure.run;
        self.run_speed = figure.run_speed;
        self.run_clip_speed = figure.run_clip_speed;
        self.run_lean = figure.run_lean;
        self.strafe = figure.strafe;
        // A clip of the old graph's is dropped (its root motion runs out on its own): a start to the loops, a stop or a
        // turn to the pause.
        self.anim.let_go();
        self.anim.lean_mut().reset();
    }
}

/// A clip hung on its list's layer of the graph (creature::anim::Layers), its node's list recorded.
fn layered(
    graph: &mut AnimationGraph,
    layers: crate::creature::anim::Layers,
    kinds: &mut ClipKinds,
    clip: Handle<AnimationClip>,
    sampling: Sampling,
) -> AnimationNodeIndex {
    let node = graph.add_clip(clip, 1.0, layers.parent(sampling));
    kinds.insert(node, sampling);
    node
}

/// The walked creature's (the hero's) player, graph and what its clips are made by: its ClipRest and, as any placed
/// creature's (`animate_creature`: apr_base's row, 1 when none), its ClipTree. The systems that load a row of its trees
/// when asked (scripting/performer.rs's `deathblow`, `fetch_clips`, `play_rows`, `appear_clips`, and performer/effects.rs's `effect_poses`) take only creatures
/// that have one: without it the hero's CommandDeathBlow was never carried out, begun again each frame with the hero
/// immortal the while (IsImmortal answers true in a deathblow) and its target never killed (#223: Vaughan at 3.41 HP).
fn walker_clips(
    graph: Handle<AnimationGraph>,
    rest: &bevy::platform::collections::HashMap<String, Vec3>,
    animation_scale: Vec3,
    appearance: Option<i32>,
    gender: i32,
) -> (AnimationPlayer, AnimationGraphHandle, ClipRest, ClipTree) {
    (
        AnimationPlayer::default(),
        AnimationGraphHandle(graph),
        ClipRest(rest.clone(), animation_scale),
        ClipTree {
            appearance: appearance.unwrap_or(1),
            gender,
        },
    )
}

/// A creature to walk the level with, at the start: PARAGON_CHARACTER's model (a man in heavy
/// armour, hm_arm_hvya_0, unless said), at PARAGON_START ("x,y" in the level) or the walkable cell
/// nearest the grid's middle, with PARAGON_WALK's clip as its walk cycle (mov.walkf.ani, the
/// humanoid walk, unless said; the ogre's own are in enciphered add-in archives).
pub fn spawn_character(world: &mut World, params: &mut SystemState<HeroDraw>) {
    // What the rules give the drawing, read first: the walk grid of the area shown and the start on it, the hero, its looks
    // and its model's level.
    let Some(w) = rules::has_rules(world).then(|| rules::rules(world)) else {
        return;
    };
    let Some(grid) = crate::movement::walk::shown_grid(w, world.get_resource::<ShownArea>()) else {
        return;
    };
    let _phase = daolib_sys::profile::phase("spawn_character (self)");
    let start_at = world.get_resource::<StartAt>();
    let turn = start_at.and_then(|s| s.1);
    let start = start_at.and_then(|s| s.0).or_else(|| {
        std::env::var("PARAGON_START")
            .ok()
            .and_then(|s| {
                let v: Vec<f32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
                (v.len() == 2).then(|| Vec2::new(v[0], v[1]))
            })
            .or_else(|| {
                let middle = (grid.rows / 2, grid.columns / 2);
                (0..grid.rows)
                    .flat_map(|r| (0..grid.columns).map(move |c| (r, c)))
                    .filter(|&(r, c)| grid.walkable(r, c))
                    .min_by_key(|&(r, c)| (r - middle.0).pow(2) + (c - middle.1).pow(2))
                    .map(|(r, c)| grid.centre(r, c).xy().glam())
            })
    });
    let Some(start) = start else { return };
    let (row, column) = grid.cell_of(start.core());
    let mut at = start.extend(grid.height(row, column));
    if let Some(ground) = world.get_resource::<crate::movement::ground::Ground>() {
        at.z = ground.height(at.to_array());
    }
    let hero = w.hero();
    let current_look = crate::creature::character::hero_look(w);
    // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): a figure drawn again gives its controller the model's level.
    let model_lod =
        paragon_core::rendering::model_node::lod_of_band(paragon_core::rendering::lod_band::band(w, hero)) as i32;
    // Where a hero drawn anew is put and how it faces, for the rules' place once it is drawn.
    let mut started = None;
    // The loader holds the asset stores until it is dropped, at this scope's end, before the commands are applied.
    {
        let Ok(HeroDraw {
            mut commands,
            install,
            definitions,
            defaults,
            area,
            look,
            roots,
            mut assets,
            level_lights,
            mut bindposes,
            mut clips,
            mut graphs,
            redraw,
            mut drawn,
        }) = params.get_mut(world)
        else {
            return;
        };
        let Ok(root) = roots.single() else {
            return;
        };
        let redraw = redraw.map(|r| r.0);
        // Drawn again where it stands.
        if let Some(Ok((placed, ..))) = redraw.map(|e| drawn.get(e)) {
            at = placed.translation;
        }
        // PARAGON_CHARACTER's model or template, else the hero as character creation made it, else a
        // placeholder model.
        let chosen = std::env::var("PARAGON_CHARACTER").ok();
        let hero_look = chosen.is_none().then(|| current_look.clone()).flatten();
        let file = chosen.unwrap_or_else(|| {
            if hero_look.is_some() {
                "hero".into()
            } else {
                "hm_arm_hvya_0".into()
            }
        });
        let walk_file = std::env::var("PARAGON_WALK").unwrap_or_else(|_| "mov.walkf.ani".into());
        let walk = paragon_data::animation_clips::read_clip(&install.0, &walk_file);
        let (lamps, fills_from) = level_lights
            .as_ref()
            .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
        let mut loader = Loader {
            install: &install.0,
            shared: install.0.clone(),
            definitions: &definitions.0,
            meshes: &mut assets.meshes,
            standard: &mut assets.standard,
            statics: &mut assets.statics,
            instances: &mut assets.instances,
            terrains: &mut assets.terrains,
            skies: &mut assets.skies,
            clouds: &mut assets.clouds,
            vistas: &mut assets.vistas,
            distortions: &mut assets.distortions,
            waters: &mut assets.waters,
            flows: &mut assets.flows,
            lavas: &mut assets.lavas,
            characters: &mut assets.characters,
            images: &mut assets.images,
            defaults: &defaults,
            lamps,
            probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
            look: *look,
            cache: Cache::default(),
            pending: Vec::new(),
        };
        let walker = match redraw {
            Some(entity) => {
                commands
                    .entity(entity)
                    .insert((Name::new(format!("character {file}")), HeroDrawnFrom(current_look)));
                entity
            }
            None => commands
                .spawn((
                    Name::new(format!("character {file}")),
                    Player,
                    HeroDrawnFrom(current_look),
                    Transform::from_translation(at),
                    Visibility::default(),
                    ChildOf(root),
                ))
                .id(),
        };
        // The creature walked is the scripts' hero (GetHero, the party, the player conversations speak
        // to), its place theirs.
        commands
            .entity(walker)
            .queue(crate::scripting::objects::drawing_of(hero));
        let lighting = match &level_lights {
            Some(lights) => lights.for_figure(at + Vec3::Z, area.ambient, fills_from),
            None => ObjectLighting {
                lamps: Vec::new(),
                ambient: area.ambient,
                probe: None,
                owner_prop: false,
            },
        };
        let built = spawn_creature(
            &mut loader,
            &mut commands,
            &mut bindposes,
            walker,
            &file,
            hero_look.as_ref(),
            &lighting,
            Some(walker),
        );
        let mut state = Walker::default();
        // Turned as the waypoint it arrives at is, as a creature an area places is (not one drawn again: it keeps its turn).
        if let Some(turn) = turn.filter(|_| redraw.is_none()) {
            state.orientation = crate::vector::orientation_of(turn);
            commands
                .entity(walker)
                .insert(Transform::from_translation(at).with_rotation(crate::vector::yaw_rotation(state.orientation)));
        }
        // PARAGON_FACING: the game's facing in degrees (0 along -y, 90 along -x, as Eluvian reads a
        // creature's); the model looks along its +y at a bearing of 0, so the bearing is 180 less it.
        if let Some(facing) = std::env::var("PARAGON_FACING")
            .ok()
            .and_then(|f| f.trim().parse::<f32>().ok())
        {
            state.orientation = paragon_core::math::Vec3::from_angle(paragon_core::math::angle::HALF_TURN - facing);
            commands
                .entity(walker)
                .insert(Transform::from_translation(at).with_rotation(crate::vector::yaw_rotation(state.orientation)));
        }
        // The walk cycle and the pause (animation 1 from the creature's trees), each a clip on the
        // skeleton's rest translations as posed (the face's the head's), for their deltas.
        let pause_file = built.appearance.and_then(|a| install.0.anim_clip(a, built.gender, 1));
        let pause = pause_file
            .as_ref()
            .and_then(|f| paragon_data::animation_clips::read_clip(&install.0, f).ok());
        let mut graph = AnimationGraph::new();
        let layers = crate::creature::anim::Layers::new(&mut graph);
        // The clips that are not the normal tree's by their own flags (creature::anim::Layers).
        let mut kinds = ClipKinds::default();
        let mut animated = false;
        match walk {
            Ok(clip) => {
                let handle = crate::creature::anim::figure_clip(
                    &mut clips,
                    &install.0,
                    &walk_file,
                    &clip,
                    &built.rest,
                    built.animation_scale,
                    crate::creature::anim::Marks::Raised,
                );
                state.walk = Some(layered(
                    &mut graph,
                    layers,
                    &mut kinds,
                    handle,
                    Sampling::of(clip.additive, clip.is_override),
                ));
                animated = true;
                info!(
                    "walk cycle {walk_file}: {} s, {} channels",
                    clip.length,
                    clip.channels.len()
                );
            }
            Err(e) => warn!("{walk_file}: {e}"),
        }
        if let (Some(clip), Some(f)) = (&pause, &pause_file) {
            let handle = crate::creature::anim::figure_clip(
                &mut clips,
                &install.0,
                f,
                clip,
                &built.rest,
                built.animation_scale,
                crate::creature::anim::Marks::Raised,
            );
            state.pause = Some(layered(
                &mut graph,
                layers,
                &mut kinds,
                handle,
                Sampling::of(clip.additive, clip.is_override),
            ));
            animated = true;
        } else if built.appearance.is_some() && !built.models.is_empty() {
            // A hero whose trees have no pause plays its other rows all the same, its pause a row it lacks (`anim::creature_graph`,
            // `CCCreature::AnimationStepLength` 0x006957A0 tests only for the model's AnimBase). The figure a level draws for the
            // hero before the scripts make it has no appearance and so no trees: it is drawn again once they do (#129).
            state.pause = Some(layers.missing_row(&mut graph));
            animated = true;
        }
        // Its swings, casts and death from its trees, as any creature's, for the commands it is given
        // and its death (scripting/death.rs), in the trees of its animation set (animate_creature's).
        let mut own_clips: HashMap<i32, (AnimationNodeIndex, f32)> = HashMap::default();
        let mut other_clips: Vec<(i32, u64, (AnimationNodeIndex, f32))> = Vec::new();
        let ctree = ClipTree {
            appearance: built.appearance.unwrap_or(1),
            gender: built.gender,
        };
        let file_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
            crate::scripting::performer::clips::tree_file(&install.0, &ctree, set, id)
        };
        let tree_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
            crate::scripting::performer::clips::tree_clip(&install.0, set, id)
        };
        let stamps: Vec<u64> = built.arrangements.iter().map(|s| s.stamp()).collect();
        let (base, fighting) = (&built.arrangements[0], &built.arrangements[1]);
        let mut cast_events = HashMap::default();
        if built.appearance.is_some() {
            for id in crate::scripting::attack::swings(&install.0)
                .iter()
                .copied()
                .chain(paragon_core::game::performing::CASTS)
                .chain(paragon_core::game::performing::DEATHS)
                .chain(paragon_core::game::performing::TWITCHES)
                .chain(paragon_core::game::performing::OVERLAYS)
            {
                // An ability's clip is the creature's own, not core's fallback to the pause (see animate_creature).
                let file = paragon_core::game::performing::own_clip(id, file_in(base, id), pause_file.as_deref());
                // A row several trees have is another clip as the list is moved (`SetCombatTrees` 0x006A7F30, `UpdateWeaponTrees`
                // 0x006A56B0), kept for each arrangement it differs in.
                for set in &built.arrangements[1..] {
                    let other = paragon_core::game::performing::own_clip(id, file_in(set, id), pause_file.as_deref());
                    if other != file
                        && let Some(off) = &other
                        && let Ok(clip) = paragon_data::animation_clips::read_clip(&install.0, off)
                    {
                        let handle = crate::creature::anim::figure_clip(
                            &mut clips,
                            &install.0,
                            off,
                            &clip,
                            &built.rest,
                            built.animation_scale,
                            crate::creature::anim::Marks::Raised,
                        );
                        let node = layered(
                            &mut graph,
                            layers,
                            &mut kinds,
                            handle,
                            Sampling::of(clip.additive, clip.is_override),
                        );
                        other_clips.push((id, set.stamp(), (node, clip.length)));
                    }
                }
                if paragon_core::game::performing::CASTS.contains(&id)
                    && let Some(file) = &file
                {
                    cast_events.insert(id, crate::scripting::abilities::cast_events(&install.0, file));
                }
                let clip = file.as_ref().and_then(|f| {
                    paragon_data::animation_clips::read_clip(&install.0, f)
                        .ok()
                        .map(|clip| (f, clip))
                });
                if let Some((f, clip)) = clip {
                    let handle = crate::creature::anim::figure_clip(
                        &mut clips,
                        &install.0,
                        f,
                        &clip,
                        &built.rest,
                        built.animation_scale,
                        crate::creature::anim::Marks::Raised,
                    );
                    let node = layered(
                        &mut graph,
                        layers,
                        &mut kinds,
                        handle,
                        Sampling::of(clip.additive, clip.is_override),
                    );
                    own_clips.insert(id, (node, clip.length));
                }
            }
        }
        // Its draw and its sheathing from the tree of its weapon style, with their events.
        let mut draw_events = HashMap::default();
        for row in paragon_core::game::performing::DRAWS {
            let Some(file) = tree_in(base, row) else {
                continue;
            };
            if let Ok(clip) = paragon_data::animation_clips::read_clip(&install.0, &file) {
                let handle = crate::creature::anim::figure_clip(
                    &mut clips,
                    &install.0,
                    &file,
                    &clip,
                    &built.rest,
                    built.animation_scale,
                    crate::creature::anim::Marks::Raised,
                );
                own_clips.insert(
                    row,
                    (
                        layered(
                            &mut graph,
                            layers,
                            &mut kinds,
                            handle,
                            Sampling::of(clip.additive, clip.is_override),
                        ),
                        clip.length,
                    ),
                );
                draw_events.insert(
                    row,
                    crate::scripting::performer::weapons::weapon_events(&install.0, &file),
                );
            }
        }
        // The upper body's equip and unequip (108, 109) of its weapon set's overlay tree, for a draw on the move.
        for row in paragon_core::game::performing::UPPER {
            let Some(file) = tree_in(base, row) else {
                continue;
            };
            if let Ok(clip) = paragon_data::animation_clips::read_clip(&install.0, &file) {
                let handle = crate::creature::anim::figure_clip(
                    &mut clips,
                    &install.0,
                    &file,
                    &clip,
                    &built.rest,
                    built.animation_scale,
                    crate::creature::anim::Marks::Raised,
                );
                own_clips.insert(
                    row,
                    (
                        layered(
                            &mut graph,
                            layers,
                            &mut kinds,
                            handle,
                            Sampling::of(clip.additive, clip.is_override),
                        ),
                        clip.length,
                    ),
                );
                draw_events.insert(
                    row,
                    crate::scripting::performer::weapons::weapon_events(&install.0, &file),
                );
            }
        }
        // The movement tree's transition clips (the run's stops and starts, the standing turns).
        for row in paragon_core::game::performing::TRANSITIONS {
            let transition = install.0.anim_clip(built.appearance.unwrap_or(1), built.gender, row);
            let clip = transition.as_ref().and_then(|f| {
                paragon_data::animation_clips::read_clip(&install.0, f)
                    .ok()
                    .map(|clip| (f, clip))
            });
            if let Some((f, clip)) = clip {
                let handle = crate::creature::anim::figure_clip(
                    &mut clips,
                    &install.0,
                    f,
                    &clip,
                    &built.rest,
                    built.animation_scale,
                    crate::creature::anim::Marks::Raised,
                );
                own_clips.insert(
                    row,
                    (
                        layered(
                            &mut graph,
                            layers,
                            &mut kinds,
                            handle,
                            Sampling::of(clip.additive, clip.is_override),
                        ),
                        clip.length,
                    ),
                );
            }
        }
        // Its combat stance from its combat trees: their pause and run (anim_base rows 1 and 70).
        let mut combat_node = |id: i32| -> Option<AnimationNodeIndex> {
            let appearance = built.appearance?;
            // The pause is the weapons' drawn, the combat trees on; the run is the movement controller's own combat tree's.
            let file = (id == 1)
                .then(|| tree_in(fighting, id))
                .flatten()
                .or_else(|| install.0.anim_clip_combat(appearance, built.gender, id))?;
            let clip = paragon_data::animation_clips::read_clip(&install.0, &file).ok()?;
            let handle = crate::creature::anim::figure_clip(
                &mut clips,
                &install.0,
                &file,
                &clip,
                &built.rest,
                built.animation_scale,
                crate::creature::anim::Marks::Raised,
            );
            Some(layered(
                &mut graph,
                layers,
                &mut kinds,
                handle,
                Sampling::of(clip.additive, clip.is_override),
            ))
        };
        let combat_pause = combat_node(1);
        let combat_run = combat_node(70);
        // #34: its run cycle, its trees' runf (anim_base row 70), for the moves that run.
        let run_file = built.appearance.and_then(|a| install.0.anim_clip(a, built.gender, 70));
        if let Some((f, clip)) = run_file.as_ref().and_then(|f| {
            paragon_data::animation_clips::read_clip(&install.0, f)
                .ok()
                .map(|clip| (f, clip))
        }) {
            let handle = crate::creature::anim::figure_clip(
                &mut clips,
                &install.0,
                f,
                &clip,
                &built.rest,
                built.animation_scale,
                crate::creature::anim::Marks::Raised,
            );
            state.run = Some(layered(
                &mut graph,
                layers,
                &mut kinds,
                handle,
                Sampling::of(clip.additive, clip.is_override),
            ));
        }
        // The run's lean clips (anim_base 66 runleanl, 65 runleanr), where its trees have both.
        let mut lean_node = |row: i32| -> Option<AnimationNodeIndex> {
            let file = built
                .appearance
                .and_then(|a| install.0.anim_clip(a, built.gender, row))?;
            let clip = paragon_data::animation_clips::read_clip(&install.0, &file).ok()?;
            // With its marks, as every creature's leans are made (drawing.rs `animate_creature`).
            let handle = crate::creature::anim::figure_clip(
                &mut clips,
                &install.0,
                &file,
                &clip,
                &built.rest,
                built.animation_scale,
                crate::creature::anim::Marks::Raised,
            );
            Some(layered(
                &mut graph,
                layers,
                &mut kinds,
                handle,
                Sampling::of(clip.additive, clip.is_override),
            ))
        };
        state.run_lean = lean_node(66).zip(lean_node(65));
        // The appearance's movement trees and speeds (apr_base, `MovementAnimController::LoadAppearance` 0x00A6B2B0): the
        // template's, else PARAGON_APPEARANCE's, else 1, the humanoids'.
        let appearance: i32 = built
            .appearance
            .or_else(|| std::env::var("PARAGON_APPEARANCE").ok().and_then(|s| s.parse().ok()))
            .unwrap_or(1);
        let moves = paragon_core::ai::movement::load_appearance(
            &crate::scripting::install_data::InstallData::new(&install.0, None),
            appearance,
            built.gender,
            &crate::creature::trees::has_resource(&install.0),
        );
        // The combat movement tree's strafe leaves (the tree as `LoadAppearance` names it, by node name) and its strafe speeds.
        state.strafe = {
            let tree = moves.combat_move_tree_file();
            // The speed with a move target is `GetSpeed`'s own read (0x00A63120), not `LoadAppearance`'s.
            let number = |column: &str| {
                install
                    .0
                    .table_number("apr_base.gda", appearance, column)
                    .ok()
                    .map(|v| v as f32)
                    .filter(|v| *v > 0.0)
            };
            let leaf = |name: &str| -> Option<AnimationNodeIndex> {
                let file = install.0.tree_node_clip(tree.as_deref()?, name)?;
                let clip = paragon_data::animation_clips::read_clip(&install.0, &file).ok()?;
                let handle = crate::creature::anim::figure_clip(
                    &mut clips,
                    &install.0,
                    &file,
                    &clip,
                    &built.rest,
                    built.animation_scale,
                    crate::creature::anim::Marks::Raised,
                );
                Some(layered(
                    &mut graph,
                    layers,
                    &mut kinds,
                    handle,
                    Sampling::of(clip.additive, clip.is_override),
                ))
            };
            let nodes = ["walkf", "walkfl", "walkfr", "walkb", "walkbl", "walkbr"].map(leaf);
            match (nodes, number("Game_CbtStrFSpeed")) {
                ([Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)], Some(speed)) => Some(StrafeClips {
                    nodes: [a, b, c, d, e, f],
                    speed,
                    clip_speed: moves.anim_strafe_speed,
                }),
                _ => None,
            }
        };
        if animated {
            commands.entity(walker).insert((
                walker_clips(
                    graphs.add(graph),
                    &built.rest,
                    built.animation_scale,
                    built.appearance,
                    built.gender,
                ),
                EyeBind(built.bind.clone()),
            ));
        }
        // The appearance's speeds, as `LoadAppearance` read them.
        state.walk_speed = moves.walk_speed;
        state.clip_speed = moves.anim_walk_speed;
        state.run_speed = moves.run_speed;
        state.run_clip_speed = moves.anim_run_speed;
        // The commands the scripts (and the remote control) give the hero are carried out as any
        // creature's: its pause between them; its walk cycle is walk's, as for a click. Its stances,
        // exploring's and combat's (scripting/commands.rs's `stance` swaps them).
        let mut shape_changed = false;
        if let Some(pause) = state.pause {
            let mut performer = crate::scripting::performer::Performer::new(pause, HashMap::default());
            performer.clips.follow(base, |_, _| None);
            for (&row, &clip) in &own_clips {
                for &stamp in &stamps {
                    performer.clips.insert_for(stamp, row, clip);
                }
            }
            performer.appearance_row = appearance;
            performer.layers = Some(layers);
            performer.kinds = kinds;
            for (row, stamp, clip) in other_clips {
                performer.clips.insert_for(stamp, row, clip);
            }
            performer.events = draw_events;
            performer.cast_events = cast_events;
            performer.dual_wield = built.record == paragon_core::game::combat::combat_data::WeaponSet::DualWield;
            performer.wield = match built.record {
                paragon_core::game::combat::combat_data::WeaponSet::DualWield => 2,
                paragon_core::game::combat::combat_data::WeaponSet::TwoHanded => 3,
                _ => 1,
            };
            // Each cycle at its rate: the speed it moves at over the speed it was authored at
            // (animmove: `rate = x / Anim_*Speed`; the game's human row walks at 1.0, runs at 6.0 / 3.62).
            let walk_rate = state.walk_speed / state.clip_speed.max(0.01);
            let run_rate = state.run_speed / state.run_clip_speed.max(0.01);
            performer.walk = state.walk.map(|w| (w, walk_rate));
            performer.run = state.run.map(|r| (r, run_rate));
            performer.exploring = Some(crate::scripting::performer::Stance {
                pause,
                walk: performer.walk,
                speed: state.walk_speed,
                clip_speed: state.clip_speed,
                run: performer.run,
                run_speed: state.run_speed,
                run_clip_speed: state.run_clip_speed,
            });
            let combat_speed = moves.combat_speed;
            let combat_clip_speed = moves.anim_combat_speed;
            let (fighting_speed, fighting_clip_speed) = if combat_run.is_some() {
                (combat_speed, combat_clip_speed)
            } else {
                (state.walk_speed, state.clip_speed)
            };
            let fighting_walk = combat_run.or(state.walk).map(|w| (w, 1.0));
            performer.fighting = Some(crate::scripting::performer::Stance {
                pause: combat_pause.unwrap_or(pause),
                walk: fighting_walk,
                speed: fighting_speed,
                clip_speed: fighting_clip_speed,
                run: fighting_walk,
                run_speed: fighting_speed,
                run_clip_speed: fighting_clip_speed,
            });
            // A figure drawn again keeps what the creature is doing; only its figure's clips are new.
            match redraw.and_then(|e| drawn.get_mut(e).ok()).and_then(|(_, p, _)| p) {
                Some(mut kept) => {
                    shape_changed = kept.refigure(performer, |set, row| {
                        crate::scripting::performer::clips::tree_file(&install.0, &ctree, set, row)
                    });
                    // The new figure's player starts in its pause: the kept Performer is not new, so nothing else would start a
                    // clip on it, and the figure stood in its rest pose until the next command's clip.
                    let mut player = AnimationPlayer::default();
                    let mut transitions = crate::creature::clipset::ClipSet::of_install(&install.0);
                    // The new figure's body begins its rows (`AnimBase::AnimBase` 0x00A60B50), with the trees the kept
                    // performer's clips are found in (the set it had, or the new figure's), which the set brings to the
                    // hero's object.
                    let mut rows = paragon_core::animation::playing::PlayingRows::default();
                    *rows.trees_mut() = kept.clips.trees().clone();
                    transitions
                        .play(
                            &mut rows,
                            &mut player,
                            crate::creature::clipset::PAUSE_ROW,
                            pause,
                            std::time::Duration::ZERO,
                        )
                        .repeat();
                    commands.entity(walker).insert((player, transitions, rows));
                }
                None => {
                    // The body's first rows with the trees its model was built with (`BuildModel` 0x006BDC70).
                    let mut rows = paragon_core::animation::playing::PlayingRows::default();
                    *rows.trees_mut() = base.clone();
                    commands.entity(walker).insert((
                        performer,
                        crate::creature::clipset::ClipSet::of_install(&install.0),
                        rows,
                    ));
                }
            }
            if let Some(look) = built.appearance.and_then(|a| {
                crate::creature::lookat::make(&install.0, a, built.gender, &built.look_bones, 0x4A31_77C5)
            }) {
                commands.entity(built.figure).insert(look);
            }
            if let Some(face) = built.face.clone() {
                commands.entity(built.figure).insert(face);
            }
        }
        info!(
            "appearance {appearance}: walks at {} m/s, its cycle covering {} m/s",
            state.walk_speed, state.clip_speed
        );
        info!(
            "appearance {appearance} clips: pause {:?}, walk {:?}, run {:?}",
            install.0.anim_clip(appearance, built.gender, 1),
            install.0.anim_clip(appearance, built.gender, 56),
            install.0.anim_clip(appearance, built.gender, 70)
        );
        if redraw.is_none() {
            started = Some((at, state.orientation));
        }
        match redraw.and_then(|e| drawn.get_mut(e).ok()) {
            Some((_, performer, Some(mut kept))) => {
                kept.refigure(state);
                // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): the controller takes the model's level now.
                kept.model_lod = Some(model_lod);
                // A new appearance row stops the movement controller hard (`SetAppearanceType` 0x00A63D10 → `HardStop`
                // 0x00A63AF0): a shape taken ends the walk; a new figure of the same row walks on.
                if shape_changed && performer.is_some() {
                    crate::scripting::performer::stops::hard_stop(&mut commands, walker, &mut kept);
                }
            }
            _ => {
                commands.entity(walker).insert(state);
            }
        }
        info!(
            "character {file} at {at:?}: {} models, {} meshes",
            built.models.len(),
            built.drawn
        );
    }
    params.apply(world);
    // The hero's place is the rules', which its drawing follows from now on (scripting/performer/places.rs `draw_places`):
    // a hero drawn anew is put there where it was drawn and facing as its walker does (the start's place, a load's, an
    // arrival's), as the transition puts it (`put_hero`). One drawn again stands where it is.
    if let Some((at, orientation)) = started {
        paragon_core::world::transition::put_hero(rules::rules_mut(world), at.core(), orientation.to_angle());
    }
}

/// What the hero's drawing reads and makes: the install's files and the level's light, the asset stores, where it stands
/// when drawn again and what it is doing then.
#[derive(SystemParam)]
pub struct HeroDraw<'w, 's> {
    commands: Commands<'w, 's>,
    install: Res<'w, Install>,
    definitions: Res<'w, MaterialDefinitions>,
    defaults: Res<'w, DefaultTextures>,
    area: Res<'w, AreaLight>,
    look: Res<'w, AreaLook>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    assets: DrawAssets<'w>,
    level_lights: Option<Res<'w, LevelLights>>,
    bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    clips: crate::audio::creature_sound::NamedClips<'w>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    /// The hero's entity where it is drawn again (`redraw_hero`).
    redraw: Option<Res<'w, Redraw>>,
    drawn: Query<
        'w,
        's,
        (
            &'static Transform,
            Option<&'static mut crate::scripting::performer::Performer>,
            Option<&'static mut Walker>,
        ),
    >,
}

#[cfg(test)]
mod walker_clips_tests {
    use super::{ClipRest, ClipTree, walker_clips};
    use bevy::prelude::*;

    /// #223: the walked hero carries what the row-loading systems ask of a creature (scripting/performer.rs's `deathblow` among
    /// them: AnimationGraphHandle, ClipRest and ClipTree), so its deathblow is carried out; its ClipTree is its appearance's,
    /// 1 when it has none, as `animate_creature` gives a placed creature's.
    #[test]
    fn the_walked_hero_has_the_clip_tree_its_deathblow_needs() {
        let mut world = World::new();
        let rest = bevy::platform::collections::HashMap::default();
        let hero = world
            .spawn(walker_clips(Handle::default(), &rest, Vec3::ONE, Some(15), 2))
            .id();
        let stand_in = world
            .spawn(walker_clips(Handle::default(), &rest, Vec3::ONE, None, 1))
            .id();
        let mut q = world.query::<(Entity, &AnimationGraphHandle, &ClipRest, &ClipTree)>();
        let trees: Vec<(Entity, i32, i32)> = q.iter(&world).map(|(e, _, _, t)| (e, t.appearance, t.gender)).collect();
        assert!(trees.contains(&(hero, 15, 2)), "{trees:?}");
        assert!(trees.contains(&(stand_in, 1, 1)), "{trees:?}");
    }
}
