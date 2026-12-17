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
}

impl HeroClips<'_, '_> {
    /// `clip`, read from `file`, as a node of the graph.
    fn node(&mut self, file: &str, clip: &paragon_assets::Clip) -> AnimationNodeIndex {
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
        let node = self.graph.add_clip(handle, 1.0, self.layers.parent(sampling));
        self.kinds.insert(node, sampling);
        self.files.push((file.to_owned(), (node, clip.length)));
        node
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
    let layers = crate::creature::anim::Layers::new(&mut graph);
    let mut maker = HeroClips {
        clips,
        install,
        rest: &built.rest,
        scale: built.animation_scale,
        graph,
        layers,
        kinds: ClipKinds::default(),
        files: Vec::new(),
    };
    let mut animated = false;
    let walk_file = walk_override
        .map(str::to_owned)
        .or_else(|| crate::creature::trees::walk_file(install, &moves.movement_tree));
    if let Some(walk_file) = &walk_file {
        match paragon_data::animation_clips::read_clip(install, walk_file) {
            Ok(clip) => {
                state.walk = Some(maker.node(walk_file, &clip));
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
    if let (Some(clip), Some(f)) = (&pause, &pause_file) {
        state.pause = Some(maker.node(f, clip));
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
    let mut other_clips: Vec<(i32, u64, (AnimationNodeIndex, f32))> = Vec::new();
    let file_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
        crate::scripting::performer::clips::tree_file(install, set, id)
    };
    let tree_in = |set: &paragon_core::animation::trees::TreeSet, id: i32| {
        crate::scripting::performer::clips::tree_clip(install, set, id)
    };
    let stamps = built.arrangements.each_ref().map(TreeSet::stamp);
    let (base, fighting) = (&built.arrangements[0], &built.arrangements[1]);
    let mut cast_events = HashMap::default();
    if built.appearance.is_some() {
        let swings = crate::scripting::attack::swings(install);
        for id in swings
            .iter()
            .copied()
            .chain(paragon_core::game::performing::CASTS)
            .chain(paragon_core::game::performing::DEATHS)
            .chain(paragon_core::game::performing::TWITCHES)
            .chain(paragon_core::game::performing::OVERLAYS)
        {
            // An ability's clip is the creature's own, not core's fallback to the pause (see animate_creature).
            let file = paragon_core::game::performing::own_clip(id, file_in(base, id), pause_file.as_deref());
            // A row several trees have is another clip as the list is moved (`SetCombatTrees` 0x006A7F30,
            // `UpdateWeaponTrees` 0x006A56B0), kept for each arrangement it differs in.
            for (set, &stamp) in built.arrangements[1..].iter().zip(&stamps[1..]) {
                let other = paragon_core::game::performing::own_clip(id, file_in(set, id), pause_file.as_deref());
                if other != file
                    && let Some(made) = other.as_deref().and_then(|off| maker.read(off))
                {
                    other_clips.push((id, stamp, made));
                }
            }
            if paragon_core::game::performing::CASTS.contains(&id)
                && let Some(file) = &file
            {
                cast_events.insert(id, crate::scripting::abilities::cast_events(install, file));
            }
            if let Some(made) = file.as_deref().and_then(|f| maker.read(f)) {
                own_clips.insert(id, made);
            }
        }
    }
    // Its draw and its sheathing from the tree of its weapon style, with their events; and the upper body's equip
    // and unequip (108, 109) of its weapon set's overlay tree, for a draw on the move.
    let mut draw_events = HashMap::default();
    for row in paragon_core::game::performing::DRAWS
        .into_iter()
        .chain(paragon_core::game::performing::UPPER)
    {
        let Some(file) = tree_in(base, row) else {
            continue;
        };
        if let Some(made) = maker.read(&file) {
            own_clips.insert(row, made);
            draw_events.insert(row, crate::scripting::performer::weapons::weapon_events(install, &file));
        }
    }
    // The movement tree's transition clips (the run's stops and starts, the standing turns).
    for row in paragon_core::game::performing::TRANSITIONS {
        let transition = install.anim_clip(built.appearance.unwrap_or(1), built.gender, row);
        if let Some(made) = transition.as_deref().and_then(|f| maker.read(f)) {
            own_clips.insert(row, made);
        }
    }
    // Its combat stance from its combat trees: their pause and run (anim_base rows 1 and 70).
    let mut combat_node = |id: i32| -> Option<AnimationNodeIndex> {
        let appearance = built.appearance?;
        // The pause is the weapons' drawn, the combat trees on; the run is the movement controller's own combat
        // tree's.
        let file = (id == 1)
            .then(|| tree_in(fighting, id))
            .flatten()
            .or_else(|| install.anim_clip_combat(appearance, built.gender, id))?;
        maker.read(&file).map(|(node, _)| node)
    };
    let combat_pause = combat_node(1);
    let combat_run = combat_node(70);
    // #34: its run cycle, its trees' runf (anim_base row 70), for the moves that run; and the run's lean clips
    // (anim_base 66 runleanl, 65 runleanr), where its trees have both, with their marks, as every creature's leans
    // are made (drawing.rs `animate_creature`).
    let row_file = |row| built.appearance.and_then(|a| install.anim_clip(a, built.gender, row));
    let run_file = row_file(70);
    state.run = run_file
        .as_deref()
        .and_then(|file| maker.read(file))
        .map(|(node, _)| node);
    let mut lean_node = |row| maker.read(&row_file(row)?).map(|(node, _)| node);
    state.run_lean = lean_node(66).zip(lean_node(65));
    // The combat movement tree's strafe leaves (the tree as `LoadAppearance` names it, by node name) and its strafe
    // speeds.
    state.strafe = {
        let tree = moves.combat_move_tree_file();
        // The speed with a move target is `GetSpeed`'s own read (0x00A63120), not `LoadAppearance`'s.
        let number = |column: &str| {
            install
                .table_number("apr_base.gda", appearance, column)
                .ok()
                .map(|v| v as f32)
                .filter(|v| *v > 0.0)
        };
        let leaf = |name: &str| -> Option<AnimationNodeIndex> {
            let file = install.tree_node_clip(tree.as_deref()?, name)?;
            maker.read(&file).map(|(node, _)| node)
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
        performer.set_weapon_set(built.record);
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
                combat_pause,
                combat_run,
                (moves.combat_speed, moves.anim_combat_speed),
            )
        });
        let [base, ..] = built.arrangements;
        (shape_changed, kept_stance) =
            super::performer::attach(install, commands, walker, performer, kept_performer, base, pause);
        if let Some(look) = built
            .appearance
            .and_then(|a| crate::creature::lookat::make(install, a, built.gender, &built.look_bones, 0x4A31_77C5))
        {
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
