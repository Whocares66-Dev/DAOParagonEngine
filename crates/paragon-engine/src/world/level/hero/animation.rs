use super::{StrafeClips, Walker};
use crate::audio::creature_sound::NamedClips;
use crate::creature::anim::ClipKinds;
use crate::scripting::performer::{Performer, Stance};
use crate::world::level::creature_spawn::{ClipRest, ClipTree, Creature, EyeBind};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::animation::trees::TreeSet;
use paragon_data::tables::Tables;
use std::sync::Arc;

/// What the hero's clips are made into: each made as a figure's clip with its marks raised, on the skeleton's rest and
/// the appearance's scale, and hung on its list's layer of the graph (creature::anim::Layers), its node's list recorded
/// (the clips that are not the normal tree's by their own flags).
struct HeroClips<'m, 'w> {
    clips: &'m mut crate::audio::creature_sound::NamedClips<'w>,
    install: &'m paragon_assets::Index,
    rest: &'m HashMap<String, Vec3>,
    scale: Vec3,
    graph: AnimationGraph,
    layers: crate::creature::anim::Layers,
    kinds: ClipKinds,
    files: Vec<(String, (AnimationNodeIndex, f32))>,
    has_additive: bool,
}

impl HeroClips<'_, '_> {
    /// `clip`, read from `file`, as a node of the graph under `parent` (or its override/additive layer if flagged).
    fn node_in(
        &mut self,
        file: &str,
        clip: &paragon_assets::Clip,
        normal_parent: AnimationNodeIndex,
    ) -> AnimationNodeIndex {
        let handle = crate::creature::anim::figure_clip(
            self.clips,
            self.install,
            file,
            clip,
            self.rest,
            self.scale,
            crate::creature::anim::Marks::Raised,
        );
        let sampling = Sampling::of(clip.additive, clip.is_override);
        if sampling == Sampling::Additive {
            self.has_additive = true;
        }
        let parent = match sampling {
            Sampling::Normal => normal_parent,
            Sampling::Override | Sampling::Additive => self.layers.parent(sampling),
        };
        let node = self.graph.add_clip(handle, 1.0, parent);
        self.kinds.insert(node, sampling);
        self.files.push((file.to_owned(), (node, clip.length)));
        node
    }

    /// `clip`, read from `file`, as a node of the graph.
    fn node(&mut self, file: &str, clip: &paragon_assets::Clip) -> AnimationNodeIndex {
        self.node_in(file, clip, self.layers.base)
    }

    /// The clip of `file` as a node of the graph under `normal_parent`, and its length; none where it cannot be read.
    fn read_in(&mut self, file: &str, normal_parent: AnimationNodeIndex) -> Option<(AnimationNodeIndex, f32)> {
        let clip = paragon_data::animation_clips::read_clip(self.install, file).ok()?;
        Some((self.node_in(file, &clip, normal_parent), clip.length))
    }

    /// The clip of `file` as a node of the graph, and its length; none where it cannot be read.
    fn read(&mut self, file: &str) -> Option<(AnimationNodeIndex, f32)> {
        let clip = paragon_data::animation_clips::read_clip(self.install, file).ok()?;
        Some((self.node(file, &clip), clip.length))
    }
}

/// The walked creature's (the hero's) player, graph and what its clips are made by: its ClipRest and, as any placed
/// creature's (`animate_creature`: apr_base's row, 1 when none), its ClipTree. The systems that load a row of its trees
/// when asked (scripting/performer.rs's `deathblow`, `fetch_clips`, `play_rows`, `show_played`, and
/// performer/effects.rs's `effect_poses`) take only creatures that have one: without it the hero's CommandDeathBlow was
/// never carried out, begun again each frame with the hero immortal the while (IsImmortal answers true in a deathblow)
/// and its target never killed (#223: Vaughan at 3.41 HP).
fn walker_clips(
    graph: Handle<AnimationGraph>,
    rest: HashMap<String, Vec3>,
    animation_scale: Vec3,
    rest_rotations: HashMap<String, Quat>,
    appearance: Option<i32>,
    gender: i32,
) -> (AnimationPlayer, AnimationGraphHandle, ClipRest, ClipTree) {
    (
        AnimationPlayer::default(),
        AnimationGraphHandle(graph),
        ClipRest(rest, animation_scale, rest_rotations),
        ClipTree {
            appearance: appearance.unwrap_or(1),
            gender,
        },
    )
}

pub(super) fn animate_hero(
    commands: &mut Commands,
    install: &Arc<Index>,
    clips: &mut NamedClips,
    graphs: &mut Assets<AnimationGraph>,
    walker: Entity,
    mut built: Creature,
    state: &mut Walker,
    walk_override: Option<&str>,
    kept_performer: Option<Mut<Performer>>,
    appearance_override: Option<i32>,
) -> (bool, Option<Stance>) {
    // The appearance's movement trees and speeds (apr_base, `MovementAnimController::LoadAppearance` 0x00A6B2B0):
    // the template's, else PARAGON_APPEARANCE's, else 1, the humanoids'.
    let appearance: i32 = built.appearance.or(appearance_override).unwrap_or(1);
    let moves = paragon_core::ai::movement::load_appearance(
        &crate::scripting::install_data::InstallData::new(install, None),
        appearance,
        built.gender,
        &crate::creature::trees::has_resource(install),
    );
    // The walk cycle and the pause (animation 1 from the creature's trees), each a clip on the
    // skeleton's rest translations as posed (the face's the head's), for their deltas.
    let pause_file = built.appearance.and_then(|a| install.anim_clip(a, built.gender, 1));
    let pause = pause_file
        .as_ref()
        .and_then(|f| paragon_data::animation_clips::read_clip(install, f).ok());
    let mut graph = AnimationGraph::new();
    let layers = crate::creature::anim::Layers::new_for_creature(&mut graph);
    let exploring_groups = crate::creature::anim::MovementTreeGroups::new(&mut graph, layers.base);
    let combat_tree_file = moves.combat_move_tree_file();
    let combat_groups = combat_tree_file
        .as_ref()
        .map(|_| crate::creature::anim::MovementTreeGroups::new(&mut graph, layers.base));
    let mut maker = HeroClips {
        clips,
        install,
        rest: &built.rest,
        scale: built.animation_scale,
        graph,
        layers,
        kinds: ClipKinds::default(),
        files: Vec::new(),
        has_additive: false,
    };
    let mut animated = false;
    let mut exploring_tree = crate::creature::anim::MovementTreeNodes::new(exploring_groups);
    let walk_file = walk_override
        .map(str::to_owned)
        .or_else(|| crate::creature::trees::walk_file(install, &moves.movement_tree));
    if let Some(walk_file) = &walk_file {
        match paragon_data::animation_clips::read_clip(install, walk_file) {
            Ok(clip) => {
                let node = maker.node_in(walk_file, &clip, exploring_groups.walk_forward);
                state.walk = Some(node);
                exploring_tree.walk_forward = Some(node);
                animated = true;
                debug!(
                    "walk cycle {walk_file}: {} s, {} channels",
                    clip.length,
                    clip.channels.len()
                );
            }
            Err(e) => warn!("{walk_file}: {e}"),
        }
    }
    exploring_tree.walk_backward = install
        .tree_node_clip(&moves.movement_tree, "walkb")
        .as_deref()
        .and_then(|f| maker.read_in(f, exploring_groups.walk_backward))
        .map(|(node, _)| node);
    let mut pause_length = None;
    if let (Some(clip), Some(f)) = (&pause, &pause_file) {
        state.pause = Some(maker.node(f, clip));
        pause_length = Some(clip.length);
        animated = true;
    } else if built.appearance.is_some() && !built.models.is_empty() {
        // A hero whose trees have no pause plays its other rows all the same, its pause a row it lacks
        // (`anim::creature_graph`, `CCCreature::AnimationStepLength` 0x006957A0 tests only for the model's
        // AnimBase). The figure a level draws for the hero before the scripts make it has no appearance and so no
        // trees: it is drawn again once they do (#129).
        state.pause = Some(layers.missing_row(&mut maker.graph));
        animated = true;
    }
    // Its swings, casts and death from its trees, as any creature's, for the commands it is given
    // and its death (scripting/death.rs), in the trees of its animation set (animate_creature's).
    let mut own_clips: HashMap<i32, (AnimationNodeIndex, f32)> = HashMap::default();
    let tree_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
        crate::scripting::performer::clips::tree_clip(install, set, id)
    };
    let stamps = built.arrangements.each_ref().map(TreeSet::stamp);
    let (base, fighting) = (&built.arrangements[0], &built.arrangements[1]);
    let action_clips = if built.appearance.is_some() {
        crate::creature::trees::action_clips(install, &built.arrangements, pause_file.as_deref(), |file| {
            maker.read(file)
        })
    } else {
        Vec::new()
    };
    // Draw and sheathe, including upper-body equip and unequip (108, 109) on the move.
    for row in paragon_core::game::performing::DRAWS
        .into_iter()
        .chain(paragon_core::game::performing::UPPER)
    {
        if let Some(file) = tree_in(base, row)
            && let Some(made) = maker.read(&file)
        {
            own_clips.insert(row, made);
        }
    }
    // The exploring movement tree's transition clips (the run's stops and starts, the standing turns).
    for row in paragon_core::game::performing::TRANSITIONS {
        let transition = install
            .anim_clip_in_tree(&moves.movement_tree, row)
            .or_else(|| install.anim_clip(built.appearance.unwrap_or(1), built.gender, row));
        if let Some(file) = transition
            && let Some(made) = maker.read_in(&file, exploring_groups.transition)
        {
            own_clips.insert(row, made);
            exploring_tree.transitions.insert(row, (made.0, file));
        }
    }
    // Its combat stance from its combat trees: their pause and run (anim_base rows 1 and 70).
    let combat_pause = built
        .appearance
        .and_then(|appearance| tree_in(fighting, 1).or_else(|| install.anim_clip_combat(appearance, built.gender, 1)))
        .as_deref()
        .and_then(|file| maker.read(file));
    let combat_run_parent = combat_groups.map_or(exploring_groups.run, |g| g.run);
    let combat_run = combat_tree_file
        .as_deref()
        .and_then(|t| install.tree_node_clip(t, "runf"))
        .or_else(|| {
            built
                .appearance
                .and_then(|a| install.anim_clip_combat(a, built.gender, 70))
        })
        .as_deref()
        .and_then(|file| maker.read_in(file, combat_run_parent))
        .map(|(node, _)| node);
    // #34: its run cycle, its trees' runf (anim_base row 70), for the moves that run; and the run's lean clips
    // (anim_base 66 runleanl, 65 runleanr), where its trees have both, with their marks, as every creature's leans
    // are made (drawing.rs `animate_creature`).
    let row_file = |row| built.appearance.and_then(|a| install.anim_clip(a, built.gender, row));
    let run_file = install
        .tree_node_clip(&moves.movement_tree, "runf")
        .or_else(|| row_file(70));
    state.run = run_file
        .as_deref()
        .and_then(|file| maker.read_in(file, exploring_groups.run))
        .map(|(node, _)| node);
    exploring_tree.run = state.run;
    let mut lean_node = |row| {
        maker
            .read_in(&row_file(row)?, exploring_groups.run)
            .map(|(node, _)| node)
    };
    state.run_lean = lean_node(66).zip(lean_node(65));
    exploring_tree.run_lean = state.run_lean;
    // The combat movement tree's strafe leaves (partial sets supported) and combat transition clips.
    let strafe_speed = install
        .table_number("apr_base.gda", appearance, "Game_CbtStrFSpeed")
        .ok()
        .map(|v| v as f32)
        .filter(|v| *v > 0.0);
    let mut strafe_nodes = [None; 6];
    let combat_tree_nodes = if let (Some(tree_file), Some(groups)) = (combat_tree_file.as_deref(), combat_groups) {
        let mut tree = crate::creature::anim::MovementTreeNodes::new(groups);
        for (slot, name) in ["walkf", "walkfl", "walkfr", "walkb", "walkbl", "walkbr"]
            .into_iter()
            .enumerate()
        {
            if let Some(file) = install.tree_node_clip(tree_file, name) {
                let parent = if slot < 3 {
                    groups.walk_forward
                } else {
                    groups.walk_backward
                };
                if let Some((node, _)) = maker.read_in(&file, parent) {
                    tree.strafe[slot] = Some(node);
                    strafe_nodes[slot] = Some(node);
                }
            }
        }
        tree.walk_forward = tree.strafe[0];
        tree.walk_backward = tree.strafe[3];
        tree.run = combat_run;
        for row in paragon_core::game::performing::TRANSITIONS {
            if let Some(file) = install.anim_clip_in_tree(tree_file, row)
                && let Some((node, _)) = maker.read_in(&file, groups.transition)
            {
                tree.transitions.insert(row, (node, file));
            }
        }
        Some(tree)
    } else {
        None
    };
    state.strafe = match (strafe_nodes, strafe_speed) {
        ([Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)], Some(speed)) => Some(StrafeClips {
            nodes: [a, b, c, d, e, f],
            speed,
            clip_speed: moves.anim_strafe_speed,
        }),
        _ => None,
    };
    let rest_baseline = maker
        .has_additive
        .then(|| {
            crate::creature::anim::rest_baseline_clip(built.rest.keys().cloned(), &built.rest, &built.rest_rotations)
        })
        .flatten()
        .map(|clip| {
            let handle = maker.clips.assets.add(clip);
            maker.graph.add_clip(handle, 1.0, layers.base)
        });
    let HeroClips {
        graph, kinds, files, ..
    } = maker;
    if animated {
        commands.entity(walker).insert((
            walker_clips(
                graphs.add(graph),
                std::mem::take(&mut built.rest),
                built.animation_scale,
                std::mem::take(&mut built.rest_rotations),
                built.appearance,
                built.gender,
            ),
            EyeBind(built.bind),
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
    let mut kept_stance = None;
    if let Some(pause) = state.pause {
        let mut performer = Performer::new(pause, HashMap::default());
        performer.clips.follow(base, |_, _| None);
        for (file, clip) in files {
            performer.clips.insert_file(&file, clip);
        }
        for (idx, &stamp) in stamps.iter().enumerate() {
            if idx == 1
                && let Some(cp) = combat_pause
            {
                performer.clips.insert_for(stamp, 1, cp);
            } else if let Some(length) = pause_length {
                performer.clips.insert_for(stamp, 1, (pause, length));
            }
            for (&row, &clip) in &own_clips {
                performer.clips.insert_for(stamp, row, clip);
            }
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
        for (row, stamp, clip) in action_clips {
            performer.clips.insert_for(stamp, row, clip);
        }
        // Each cycle at its rate: the speed it moves at over the speed it was authored at
        // (animmove: `rate = x / Anim_*Speed`; the game's human row walks at 1.0, runs at 6.0 / 3.62).
        let walk_rate = state.walk_speed / state.clip_speed.max(0.01);
        let run_rate = state.run_speed / state.run_clip_speed.max(0.01);
        performer.walk = state.walk.map(|w| (w, walk_rate));
        performer.run = state.run.map(|r| (r, run_rate));
        performer.exploring = Some(Stance {
            pause,
            walk: performer.walk,
            speed: state.walk_speed,
            clip_speed: state.clip_speed,
            run: performer.run,
            run_speed: state.run_speed,
            run_clip_speed: state.run_clip_speed,
        });
        performer.fighting = performer.exploring.as_ref().map(|exploring| {
            Stance::fighting(
                exploring,
                combat_pause.map(|(node, _)| node),
                combat_run,
                (moves.combat_speed, moves.anim_combat_speed),
            )
        });
        let [base, ..] = built.arrangements;
        let look = built.appearance.and_then(|a| {
            crate::creature::lookat::make_from_trees(
                install,
                &base,
                &built.look_bones,
                built.animation_scale,
                Some((a, built.gender)),
            )
        });
        (shape_changed, kept_stance) =
            super::performer::attach(install, commands, walker, performer, kept_performer, base, pause);
        if let Some(look) = look {
            commands.entity(built.figure).insert(look);
        }
        if let Some(face) = built.face {
            commands.entity(built.figure).insert(face);
        }
    }
    debug!(
        "appearance {appearance}: walks at {} m/s, its cycle covering {} m/s",
        state.walk_speed, state.clip_speed
    );
    debug!(
        "appearance {appearance} clips: pause {:?}, walk {:?}, run {:?}",
        if built.appearance.is_some() {
            pause_file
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

    (shape_changed, kept_stance)
}
#[cfg(test)]
mod walker_clips_tests {
    use super::{ClipRest, ClipTree, walker_clips};
    use bevy::prelude::*;

    /// #223: the walked hero carries what the row-loading systems ask of a creature (scripting/performer.rs's
    /// `deathblow` among them: AnimationGraphHandle, ClipRest and ClipTree), so its deathblow is carried out; its
    /// ClipTree is its appearance's, 1 when it has none, as `animate_creature` gives a placed creature's.
    #[test]
    fn the_walked_hero_has_the_clip_tree_its_deathblow_needs() {
        let mut world = World::new();
        let hero = world
            .spawn(walker_clips(
                Handle::default(),
                Default::default(),
                Vec3::ONE,
                Default::default(),
                Some(15),
                2,
            ))
            .id();
        let stand_in = world
            .spawn(walker_clips(
                Handle::default(),
                Default::default(),
                Vec3::ONE,
                Default::default(),
                None,
                1,
            ))
            .id();
        let mut q = world.query::<(Entity, &AnimationGraphHandle, &ClipRest, &ClipTree)>();
        let trees: Vec<(Entity, i32, i32)> = q.iter(&world).map(|(e, _, _, t)| (e, t.appearance, t.gender)).collect();
        assert!(trees.contains(&(hero, 15, 2)), "{trees:?}");
        assert!(trees.contains(&(stand_in, 1, 1)), "{trees:?}");
    }
}
