//! Opening poses, animation transitions, and their sound and crust events.

use super::{PickerClone, clones::Revealed, entries::entry_row};
use crate::creature::anim::{ClipKinds, Layers};
use crate::creature::clip_events::ClipEventCrossed;
use crate::creature::clipset::ClipSet;
use crate::scripting::performer::ClipCache;
use crate::ui::gui::SharedTree;
use crate::ui::stage::{play_on_stage, stage_blend_start};
use crate::world::level::{Install, LevelRoot};
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::animation::play::BLEND_AT_ONCE;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::party::{PartyData, picker_stage::crust_step};
use paragon_core::game::performing::{BLEND_CODE_FIFTH, PAUSE_ROW};
use paragon_core::gui::{Interface, panels::party::PickerView};
use paragon_core::random::Randoms;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::{
    object::{Object, ObjectType},
    object_table::Objects,
};

/// What a clone's poses read of its entry: the blend tree and effect row `BuildEntries` (0x0076C170, core's
/// `build_entries`) gave it, and the animations and sounds [`entry_row`] (`ReadEntryRows` 0x00767830, the module's
/// table) reads, 0 until it has.
#[derive(Clone, Debug, Default)]
struct Row {
    /// BlendTree: the `pp_<name>.anb` holding animations 673 to 676 (none for the player's row).
    blend_tree: String,
    /// AddAnimation and RemoveAnimation: the entry's +0x14 and +0x18.
    add_animation: i32,
    remove_animation: i32,
    /// AddSound and RemoveSound: the entry's +0x1C and +0x20 (soundset entries 47 SS_YES and 54 SS_CUSS).
    add_sound: i32,
    remove_sound: i32,
    /// VFX: the entry's effect row (+0x2C; only Morrigan's 3042 and Wynne's 3043, the crust rows `fxc_mor_gui_c` and
    /// `fxc_wyn_gui_c`), 0 for none.
    vfx: i32,
}

/// The clone's own animation base advances on the animation clock, as the paperdoll's does. Its clips
/// have no connection to the follower's player in the area.
#[derive(Component)]
pub(super) struct PickerPose {
    id: u32,
    /// The entry's state now: 1 chosen, 2 available, 3 unavailable, 7 locked.
    pub(super) state: i32,
    row: Row,
    clips: ClipCache,
    /// +0xCF4 is set: an event 8 has played since the entry's update last took it (0x007658D4).
    crust_flag: bool,
    /// The entry's effect (+0x30): the entity of the placed effect, none for -1.
    effect: Option<Entity>,
    /// Whether the entry was picked at the last effect step; none before the first (the opening poses').
    crust_picked: Option<bool>,
    /// The graph's layers and its clips' lists, where one of the clone's clips is an override clip: [`poses`] then
    /// keeps the override clips' node weights, which the clip set's advance keeps for a performer's graph alone.
    overrides: Option<(Layers, ClipKinds)>,
}

/// A clone's animation graph: the layers a creature's graph has ([`Layers::new_for_creature`]) and each clip a node
/// under the layer of its own flags, in the order given, with the lists of those that are not normal clips. The clone
/// is the creature's model with an animation base of its own (`GameModePartyPicker::StageEntry`), whose sampler puts
/// an additive clip on over the pose and an override clip in its place by its weight as any creature's does (the
/// three lists of `GraphicsStructures::Object` slot 51 0x00549E30), where one flat list under the root would blend
/// all three kinds as poses.
fn clone_graph(
    clips: Vec<(Handle<AnimationClip>, Sampling)>,
) -> (AnimationGraph, Vec<AnimationNodeIndex>, Layers, ClipKinds) {
    let mut graph = AnimationGraph::new();
    let layers = Layers::new_for_creature(&mut graph);
    let mut kinds = ClipKinds::default();
    let nodes = clips
        .into_iter()
        .map(|(clip, sampling)| {
            let node = graph.add_clip(clip, 1.0, layers.parent(sampling));
            kinds.insert(node, sampling);
            node
        })
        .collect();
    (graph, nodes, layers, kinds)
}

impl PickerPose {
    fn play(
        &self,
        install: &paragon_assets::Index,
        random: &mut Randoms,
        rows: &mut PlayingRows,
        player: &mut AnimationPlayer,
        set: &mut ClipSet,
        row: i32,
        blend: f32,
    ) {
        let pause = self.clips.get(&PAUSE_ROW).map(|c| c.0);
        play_on_stage(install, random, &self.clips, pause, rows, player, set, row, blend);
    }
}

/// What [`animate`] reads of the rules for a clone not yet posed: its object's tag, the tag its table row is found by
/// (none where the object is no creature, `GetCreatureById` at 0x00767989), and its state on the stage (core's
/// `picker_state`).
struct CloneState {
    tag: String,
    is_creature: bool,
    blend_tree: String,
    vfx: i32,
    state: i32,
}

/// The module's picker table and the entry data for each clone waiting for its opening pose.
pub(super) struct CloneStates {
    table: String,
    of: std::collections::HashMap<Entity, CloneState>,
}

/// The stage's pose state, with its locked and chosen slots taking precedence over the follower's state.
fn picker_state(party: &PartyData, picker: &PickerView, id: u32) -> i32 {
    use paragon_core::game::party::membership::{ACTIVE, AVAILABLE, LOCKED_ACTIVE, SUSPENDED, UNAVAILABLE};

    if picker.locked.contains(&id) {
        LOCKED_ACTIVE
    } else if picker.chosen.contains(&id) {
        ACTIVE
    } else {
        match party.membership.record(id).map(|follower| follower.state.script()) {
            Some(state @ (UNAVAILABLE | SUSPENDED)) => state,
            _ => AVAILABLE,
        }
    }
}

/// The rules [`animate`] reads, for each clone not yet posed: none while no picker is up.
pub(super) fn clone_states(
    party: Res<PartyData>,
    tree: Res<SharedTree>,
    table: Res<Objects>,
    objects: Query<&Object>,
    interface: Res<Interface>,
    figures: Query<(Entity, &PickerClone), (With<Revealed>, Without<PickerPose>)>,
) -> Option<CloneStates> {
    if figures.is_empty() {
        return None;
    }
    let tree = tree.lock();
    let picker = tree.picker.as_ref()?;
    let of = figures
        .iter()
        .filter_map(|(figure, PickerClone(id))| {
            let object = objects.get(table.entity(*id)?).ok()?;
            let entry = picker.entries.iter().find(|entry| entry.creature == *id);
            Some((
                figure,
                CloneState {
                    tag: object.tag.clone(),
                    is_creature: object.kind == ObjectType::Creature,
                    blend_tree: entry.map_or_else(String::new, |entry| entry.blend_tree.clone()),
                    vfx: entry.map_or(0, |entry| entry.vfx),
                    state: picker_state(&party, picker, *id),
                },
            ))
        })
        .collect();
    Some(CloneStates {
        table: interface.party_picker_table.clone(),
        of,
    })
}

/// The clones' clips and the opening poses (`SetOpeningPoses` 0x00766AB0, core's `set_opening_poses`): the clips of the
/// row's `pp_<name>.anb` and the creature's own pause, the row core picks played at once (blend -1.0). The rules are
/// read by [`clone_states`].
pub(super) fn animate(
    In(read): In<Option<CloneStates>>,
    install: Res<Install>,
    figures: Query<
        (
            Entity,
            &PickerClone,
            &crate::world::level::creature_spawn::ClipTree,
            &crate::world::level::creature_spawn::ClipRest,
        ),
        (With<Revealed>, Without<PickerPose>),
    >,
    mut clips: crate::audio::creature_sound::NamedClips,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut random: ResMut<Randoms>,
    mut commands: Commands,
) {
    let Some(CloneStates { table, mut of }) = read else {
        return;
    };
    for (figure, PickerClone(id), look, rest) in &figures {
        let Some(object) = of.remove(&figure) else { continue };
        // The entry's blend tree (`ApplyAnimationTree` at 0x0076C3FB) and effect row, as `BuildEntries` read them.
        let mut row = Row {
            blend_tree: object.blend_tree,
            vfx: object.vfx,
            ..Row::default()
        };
        // The poses' animations and sounds: `ReadEntryRows` (0x00767830), the creature's tag as it is (none where the
        // id is no creature, `GetCreatureById` at 0x00767989) in the module's table.
        let tag = object.is_creature.then_some(object.tag.as_str());
        if let Some(read) = entry_row(&install.0, &table, tag) {
            row.add_animation = read.add_animation;
            row.remove_animation = read.remove_animation;
            row.add_sound = read.add_sound;
            row.remove_sound = read.remove_sound;
        }
        let mut recorded = PlayingRows::default();
        *recorded.trees_mut() = crate::creature::trees::appearance_set(&install.0, look.appearance, look.gender);
        recorded
            .trees_mut()
            .apply(paragon_core::animation::trees::APPLY_FIRST, &row.blend_tree, None);
        let data = crate::scripting::install_data::InstallData::new(&install.0, None);
        let mut handles = Vec::new();
        let mut rows = Vec::new();
        let mut add = |animation: i32| {
            let Some(file) = crate::scripting::performer::clips::tree_clip(&install.0, recorded.trees(), animation)
            else {
                return;
            };
            let Ok(clip) = paragon_data::animation_clips::read_clip(&install.0, &file) else {
                return;
            };
            let handle = crate::creature::anim::figure_clip(
                &mut clips,
                &install.0,
                &file,
                &clip,
                &rest.0,
                rest.1,
                crate::creature::anim::Marks::Raised,
            );
            handles.push((handle, Sampling::of(clip.additive, clip.is_override)));
            rows.push((animation, clip.length, file));
        };
        // The table can also name the creature's own animations (e.g. 100 in SetOpeningPoses).
        let mut needed = vec![PAUSE_ROW];
        for first in [row.add_animation, row.remove_animation] {
            let mut animation = first;
            while animation > 0 && !needed.contains(&animation) {
                needed.push(animation);
                animation = paragon_core::game::performing::row_transition(&data, animation);
            }
        }
        for animation in needed {
            add(animation);
        }
        if handles.is_empty() {
            continue;
        }
        let has_override = handles.iter().any(|(_, sampling)| *sampling == Sampling::Override);
        let (graph, nodes, layers, kinds) = clone_graph(handles);
        let state = object.state;
        // `SetOpeningPoses` (0x00766AB0, core's `set_opening_poses`).
        let opening = paragon_core::game::party::picker_stage::set_opening_poses(
            &data,
            state,
            row.add_animation,
            row.remove_animation,
        );
        info!(
            "party picker: stage: {} state {state}: opens in row {opening} of {:?}, clips {:?}",
            object.tag,
            row.blend_tree,
            rows.iter().map(|r| r.0).collect::<Vec<_>>()
        );
        let mut cache = ClipCache::default();
        for ((animation, length, file), node) in rows.into_iter().zip(nodes) {
            cache.insert(animation, (node, length));
            cache.insert_file(&file, (node, length));
        }
        let pose = PickerPose {
            id: *id,
            state,
            row,
            clips: cache,
            crust_flag: false,
            effect: None,
            crust_picked: None,
            overrides: has_override.then_some((layers, kinds)),
        };
        let mut player = AnimationPlayer::default();
        let mut set = ClipSet::of_install(&install.0);
        pose.play(
            &install.0,
            &mut random,
            &mut recorded,
            &mut player,
            &mut set,
            opening,
            BLEND_AT_ONCE,
        );
        commands
            .entity(figure)
            .insert((player, AnimationGraphHandle(graphs.add(graph)), pose, recorded, set));
    }
}

/// A line of the entry's soundset on the clone, at most once in 0.1 s (0x00C0D718): the Select (FUN_00766040) and
/// Deselect (FUN_007661B0) functions play the row's AddSound and RemoveSound through ForScript_PlaySoundSet
/// (0x006B5740) with probability 1.0, which the world's sound requests carry to the host. No sound for a refusal
/// (FUN_00768AE0 plays none).
const SOUND_GAP: f64 = 0.1;

/// The posed clones' states on the stage (core's `picker_state`), read over the rules for [`poses`]: none while the
/// picker is closing or not up.
pub(super) fn pose_states(
    party: Res<PartyData>,
    tree: Res<SharedTree>,
    figures: Query<(Entity, &PickerPose)>,
) -> Option<Vec<(Entity, i32)>> {
    let tree = tree.lock();
    // A closing picker's update only waits (`GameModePartyPicker::Update` 0x0076C720, core's `runs`).
    if !tree.picker_phase.runs() {
        return None;
    }
    let picker = tree.picker.as_ref()?;
    Some(
        figures
            .iter()
            .filter_map(|(figure, pose)| {
                let state = picker_state(&party, picker, pose.id);
                (state != pose.state).then_some((figure, state))
            })
            .collect(),
    )
}

/// The poses and their changes: an entry that becomes chosen plays its AddAnimation (673) at blend -2.0 and goes on to
/// its TransitionTo (674) as the clip is done (the Done handler, blend 3.0), with AddSound (SS_YES); one that is let go
/// the RemoveAnimation (675, then 676) and RemoveSound (SS_CUSS). The states are [`pose_states`]'s.
pub(super) fn poses(
    In(states): In<Option<Vec<(Entity, i32)>>>,
    time: Res<Time<Real>>,
    install: Res<Install>,
    mut sounds: MessageWriter<paragon_core::gui::sound::SoundRequest>,
    mut marks: MessageReader<ClipEventCrossed>,
    mut random: ResMut<Randoms>,
    mut figures: Query<(&mut PickerPose, &mut AnimationPlayer, &mut ClipSet, &mut PlayingRows)>,
    (table, creatures): (
        Res<paragon_core::world::state::object_table::Objects>,
        Query<&paragon_core::game::combat::CreatureData>,
    ),
    mut last_sound: Local<f64>,
    (mut graphs, clips, clone_graphs): (
        ResMut<Assets<AnimationGraph>>,
        Res<Assets<AnimationClip>>,
        Query<(Entity, &AnimationGraphHandle), With<PickerPose>>,
    ),
) {
    // The override clips' node weights of a clone that has override clips, from the weights the clip set's advance
    // last gave the clips (`sync_overrides_mix`, which that advance calls for a performer's graph alone). The advance
    // runs after this, with the animation, so the nodes follow their clips' weights a frame behind while they change.
    // The graph's asset is reached untracked: a node's weight is read as it stands, and no change of it threads the
    // graph again.
    for (clone, handle) in &clone_graphs {
        if let Ok((pose, player, ..)) = figures.get(clone)
            && let Some((layers, kinds)) = &pose.overrides
            && let Some(graph) = graphs.bypass_change_detection().get_mut_untracked(&handle.0)
        {
            crate::creature::clipset::sync_overrides_mix(graph, *layers, kinds, player, &clips);
        }
    }
    let Some(states) = states else {
        return;
    };
    // StageEntry::Update (0x00765880) dispatches the clone's events. Sounds are already raised by the clip.
    for mark in marks.read() {
        let Ok((mut pose, _, mut set, rows)) = figures.get_mut(mark.entity) else {
            continue;
        };
        if mark.id == CRUST_EVENT && paragon_core::scripting::strings::wcstol(&mark.text) != 0 {
            pose.crust_flag = true;
        }
        stage_blend_start(mark, &pose.clips, &mut set, &rows);
    }
    let now = time.elapsed_secs_f64();
    for (figure, state) in states {
        let Ok((mut pose, mut player, mut set, mut rows)) = figures.get_mut(figure) else {
            continue;
        };
        let before = std::mem::replace(&mut pose.state, state);
        let picked = |s: i32| matches!(s, 1 | 7);
        let (animation, entry) = match (picked(before), picked(state)) {
            (false, true) => (pose.row.add_animation, pose.row.add_sound),
            (true, false) => (pose.row.remove_animation, pose.row.remove_sound),
            _ => continue,
        };
        pose.play(
            &install.0,
            &mut random,
            &mut rows,
            &mut player,
            &mut set,
            animation,
            BLEND_CODE_FIFTH,
        );
        if now - *last_sound > SOUND_GAP {
            *last_sound = now;
            // The follower's set as the select's `PlaySoundSet` (0x007660F2) reads it.
            let creature = table.entity(pose.id).and_then(|e| creatures.get(e).ok());
            sounds.write(paragon_core::gui::sound::SoundRequest::SoundSet {
                creature: pose.id,
                set: creature.map_or_else(String::new, |c| c.voice.sound_set.clone()),
                entry,
                probability: 1.0,
                force: false,
            });
        }
    }
}

/// The animation event that sets a creature's +0xCF4 (`CCCreature::OnAnimationEvent` 0x006C0BF0, case 8: the event's
/// string to an integer by `ForScript_StringToInt`). The entry's update (`PartyPickerEntry::Update` 0x007658D4) takes a
/// non-zero one and ends its effect.
const CRUST_EVENT: u32 = 8;

/// The crust effects of the clones (`PartyPickerEntry::PlaceEffect` and `EndEffect`): Morrigan's and Wynne's rows (VFX
/// 3042 and
/// 3043) place their crust effect on the clone while it is picked or locked, held unstarted until the pose's event 8
/// starts it at its cast; a clone let go has it removed by the next event 8. Its hooks are the clone's own (a crust row
/// draws on an owner with hooks only, as `start_effects` has it).
pub(super) fn crust(
    mut commands: Commands,
    tree: Res<SharedTree>,
    table: Res<Objects>,
    models: Query<&ModelState>,
    install: Res<Install>,
    definitions: Res<crate::world::level::MaterialDefinitions>,
    mut library: ResMut<crate::render::vfx::asset::EffectLibrary>,
    mut assets: crate::render::vfx::materials::VfxAssets,
    roots: Query<Entity, With<LevelRoot>>,
    children: Query<&Children>,
    hooks: Query<crate::creature::model_parts::EffectHooks>,
    weapon_holders: Query<(), With<crate::creature::model_parts::WeaponHolder>>,
    objects: Query<(), With<crate::scripting::Draws>>,
    physics: crate::render::vfx::start::OwnerParts,
    mut figures: Query<(Entity, &mut PickerPose)>,
    mut effects: Query<&mut crate::render::vfx::playing::VisualEffect>,
) {
    use crate::render::vfx::playing::{end, spawn_visual};
    // The entries are updated only while the picker is open (the loop at 0x0076CB70 is the update's run, core's
    // `runs`).
    if !tree.lock().picker_phase.runs() {
        return;
    }
    let Ok(level_root) = roots.single() else { return };
    for (figure, mut pose) in &mut figures {
        let picked = matches!(pose.state, 1 | 7);
        let opening = pose.crust_picked.is_none();
        let was_picked = pose.crust_picked.unwrap_or(picked);
        pose.crust_picked = Some(picked);
        let flag = std::mem::take(&mut pose.crust_flag);
        let step = crust_step(
            pose.row.vfx > 0,
            opening,
            picked,
            was_picked,
            pose.effect.is_some(),
            flag,
        );
        let mut placed = None;
        if step.place {
            let appearance = table
                .entity(pose.id)
                .and_then(|entity| models.get(entity).ok())
                .map_or(0, |o| o.appearance);
            let size = if appearance > 0 {
                library.space_of(&install.0, appearance)
            } else {
                0.0
            };
            if let Some((asset, scale)) =
                library.effect(&install.0, &definitions.0, &mut assets, i64::from(pose.row.vfx), size)
            {
                let mut owner_hooks = Vec::new();
                crate::creature::model_parts::collect_effect_hooks(
                    &mut owner_hooks,
                    figure,
                    &children,
                    &hooks,
                    &weapon_holders,
                );
                if !(asset.row.crust && owner_hooks.is_empty()) {
                    let mut effect = crate::render::vfx::start::spawn_effect(
                        &mut commands,
                        &mut assets.meshes,
                        asset,
                        figure,
                        &owner_hooks,
                        level_root,
                        None,
                        scale,
                        assets.settings.as_deref(),
                    );
                    // Placed held (`StageEntry::PlaceEffect` 0x00765F90, held mode 1); crust-bound effects attach to the
                    // clone's GOB while non-crust effects follow the clone.
                    let crust_bound = crate::render::vfx::remote::crust_attached(&effect.asset);
                    if crust_bound {
                        crate::render::vfx::start::bind_effect_root(
                            &mut commands,
                            &effect,
                            &children,
                            &physics.names,
                            level_root,
                        );
                    }
                    crate::render::vfx::start::bind_emitter_attachments(
                        &mut effect,
                        &install.0,
                        &owner_hooks,
                        false,
                        &children,
                        &objects,
                        &physics,
                    );
                    effect.life = crate::render::vfx::playing::life_of(&effect.asset, true);
                    effect.follows = (!crust_bound).then_some(effect.asset.row.fixed_orientation);
                    placed = Some(effect);
                }
            }
        }
        // `EndEffect(immediate)` (0x00765400, `SetOpeningPoses`' PUSH 1 at 0x00766BA8): after the start, `AdvancePhase`
        // once more (0x0076545C), past the phase the start gave.
        let immediate = opening && picked;
        if let Some(mut effect) = placed {
            if step.start {
                effect.release_held(immediate);
            }
            let name = Name::new(format!("vfx {} on picker clone {}", pose.row.vfx, pose.id));
            pose.effect = Some(spawn_visual(&mut commands, name, effect));
        } else if let Some(e) = pose.effect {
            if step.remove {
                end(&mut commands, e);
                pose.effect = None;
            } else if step.start
                && let Ok(mut effect) = effects.get_mut(e)
            {
                effect.release_held(immediate);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::creature_sound::ClipSound;
    use crate::scripting::install_data::test_table;
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    use paragon_formats::gda::Cell::{Int, Text};
    use std::sync::Arc;
    use std::time::Duration;

    fn install() -> Arc<paragon_assets::Index> {
        let game = std::env::temp_dir().join("paragon-picker-poses");
        let install = paragon_assets::Index::build(&game, None, None).unwrap();
        install.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(&["ID", "Worksheet"], &[&[Int(0), Text("anim_base".into())]]),
        );
        install.add_virtual_file(
            "test",
            "anim_base.gda",
            test_table(
                &["ID", "AnimName", "TransitionTo", "Type"],
                &[
                    &[Int(1), Text("pause".into()), Int(0), Int(1)],
                    &[Int(640), Text("twitch".into()), Int(0), Int(0)],
                    &[Int(673), Text("select".into()), Int(674), Int(0)],
                    &[Int(674), Text("chosen".into()), Int(0), Int(1)],
                ],
            ),
        );
        Arc::new(install)
    }

    /// SelectEntry / DeselectEntry use the companion's actual blend tree. Its loop rows have their
    /// own TransitionTo values too. Done must stay on a loop until another selection changes it.
    /// When a clone's graph is made, each of its clips shall be a node under the layer of its own flags (a normal clip
    /// under the base blend, an additive one under the additive blend, an override one under the override blend, beside
    /// the base), in the order given, and the graph shall have one set of layers under its root.
    /// [GraphicsStructures::Object slot 51 0x00549E30: the sampler's three lists]
    #[test]
    fn a_clones_clips_hang_under_the_layers_of_their_flags() {
        let lists = [
            Sampling::Normal,
            Sampling::Additive,
            Sampling::Override,
            Sampling::Normal,
        ];
        // Which clip a node plays is not what is asked: every node plays the default handle's.
        let clips = lists
            .iter()
            .map(|&list| (Handle::<AnimationClip>::default(), list))
            .collect();
        let (graph, nodes, layers, kinds) = clone_graph(clips);
        assert_eq!(
            layers.overrides_mix,
            Some(layers.over),
            "a creature's layers weigh their override clips by their nodes"
        );
        let parents = [layers.base, layers.add, layers.over, layers.base];
        assert_eq!(nodes.len(), lists.len());
        for ((&node, &list), parent) in nodes.iter().zip(&lists).zip(parents) {
            assert!(graph.graph.contains_edge(parent, node), "{list:?}");
            assert_eq!(kinds.of(node), list);
        }
        assert_eq!(
            graph.graph.neighbors(graph.root).count(),
            1,
            "one additive blend under the root"
        );
        assert!(graph.graph.contains_edge(graph.root, layers.add));
        assert!(graph.graph.contains_edge(layers.add, layers.over));
        assert!(graph.graph.contains_edge(layers.over, layers.base));
    }

    #[test]
    fn a_shipped_companions_picker_poses_hand_to_their_loops() {
        use paragon_core::gui::panels::party::STAGE_BLEND_TREE_COLUMN;
        use paragon_data::tables::Tables;
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        let tree = install
            .table_rows("partypicker.gda")
            .unwrap()
            .into_iter()
            .find_map(|id| {
                let row = install.table_row("partypicker.gda", id).ok()?;
                let name = row.hashed(STAGE_BLEND_TREE_COLUMN)?.text()?;
                install.anim_clip_in_tree(name, 673).map(|_| name.to_owned())
            })
            .expect("a companion's party_enter tree");
        let mut rows = PlayingRows::default();
        rows.trees_mut()
            .apply(paragon_core::animation::trees::APPLY_FIRST, &tree, None);
        for (action, idle) in [(673, 674), (675, 676)] {
            let mut clips = ClipCache::default();
            for row in [action, idle] {
                let file = crate::scripting::performer::clips::tree_clip(&install, rows.trees(), row).unwrap();
                let clip = paragon_data::animation_clips::read_clip(&install, &file).unwrap();
                clips.insert(row, (AnimationNodeIndex::new(row as usize), clip.length));
            }
            let mut player = AnimationPlayer::default();
            let mut set = ClipSet::of_install(&install);
            play_on_stage(
                &install,
                &mut Randoms::default(),
                &clips,
                None,
                &mut rows,
                &mut player,
                &mut set,
                action,
                BLEND_CODE_FIFTH,
            );
            assert_eq!((rows.current(), rows.next()), (action, idle));
            assert!(rows.play(idle, Some(&data)));
            assert_eq!(rows.next(), idle);
        }
    }

    /// AnimBase::PlayCurrentAnimation 0x00A5F9C0 returns early only for a loop.
    #[test]
    fn clip_sites_picker_restarts_the_same_one_shot() {
        let install = install();
        let mut set = ClipSet::of_install(&install);
        let mut rows = PlayingRows::default();
        let mut player = AnimationPlayer::default();
        let mut random = Randoms::default();
        let first = AnimationNodeIndex::new(1);
        let second = AnimationNodeIndex::new(2);
        let clips = ClipCache::new([(673, (first, 1.0)), (674, (second, 1.0))]);
        for (row, node, seek) in [(673, first, 0.0), (674, second, 0.5)] {
            for _ in 0..2 {
                play_on_stage(
                    &install,
                    &mut random,
                    &clips,
                    None,
                    &mut rows,
                    &mut player,
                    &mut set,
                    row,
                    BLEND_CODE_FIFTH,
                );
                assert_eq!(rows.next(), 674);
                let playing = player.animation_mut(node).unwrap();
                if rows.previous() == row {
                    assert_eq!(playing.seek_time(), seek);
                }
                playing.set_seek_time(0.5);
            }
        }
    }

    /// The stage's actual animation player crosses each mark once and Done hands the play on, even with no
    /// world object. The twitch stays on until its end, the picker selection ends early at its BlendStart.
    #[test]
    fn picker_pose_tick_emits_clip_sounds_on_cross_without_double_firing_at_end() {
        #[derive(Resource, Default)]
        struct Heard(Vec<Entity>);
        let install = install();
        install.add_virtual_file(
            "test",
            "pose.evt",
            crate::scripting::performer::tests_support::event_track(20, &[0.0, 0.07]),
        );
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            AnimationPlugin,
            crate::creature::clipset::ClipSetPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(50)))
        .init_resource::<Heard>()
        .init_resource::<Randoms>()
        .add_message::<ClipEventCrossed>()
        .add_message::<ClipSound>()
        .add_systems(
            Last,
            |mut sounds: MessageReader<ClipSound>, mut heard: ResMut<Heard>| {
                heard.0.extend(sounds.read().filter(|s| s.id == 20).map(|s| s.entity));
            },
        );

        let mut clip = AnimationClip::default();
        clip.set_duration(0.5);
        crate::audio::creature_sound::add_events(&install, "pose.ani", &mut clip);
        let mut rest = AnimationClip::default();
        rest.set_duration(1.0);
        let mut assets = app.world_mut().resource_mut::<Assets<AnimationClip>>();
        let (graph, nodes) = AnimationGraph::from_clips([assets.add(clip), assets.add(rest)]);
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
        let mut clips = ClipCache::new([(640, (nodes[0], 0.5)), (673, (nodes[0], 0.5)), (674, (nodes[1], 1.0))]);
        clips.insert_file("pose.ani", (nodes[0], 0.5));
        let [paper, picker] = [640, 673].map(|row| {
            let mut set = ClipSet::of_install(&install);
            let mut rows = PlayingRows::default();
            let mut player = AnimationPlayer::default();
            play_on_stage(
                &install,
                &mut Randoms::default(),
                &clips,
                Some(nodes[1]),
                &mut rows,
                &mut player,
                &mut set,
                row,
                BLEND_AT_ONCE,
            );
            app.world_mut()
                .spawn((set, rows, player, AnimationGraphHandle(graph.clone())))
                .id()
        });
        for _ in 0..5 {
            app.update();
        }
        let mark = ClipEventCrossed {
            entity: picker,
            id: paragon_core::animation::clip_end::EVENT_BLEND_START as u32,
            clip: "pose.ani".into(),
            text: "".into(),
        };
        let rows = app.world().get::<PlayingRows>(picker).unwrap().clone();
        stage_blend_start(
            &mark,
            &clips,
            &mut app.world_mut().get_mut::<ClipSet>(picker).unwrap(),
            &rows,
        );
        app.update();
        let current = |app: &App, e| app.world().get::<PlayingRows>(e).unwrap().current();
        assert_eq!(current(&app, picker), 674);
        assert_eq!(current(&app, paper), 640);
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(current(&app, paper), PAUSE_ROW);
        assert_eq!(current(&app, picker), 674);
        for e in [paper, picker] {
            assert_eq!(
                app.world().resource::<Heard>().0.iter().filter(|&&id| id == e).count(),
                2
            );
        }
    }
}
