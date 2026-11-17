//! A cutscene read, loaded, prepared to play and finished.

use crate::conversation::cutscene::binding::{bind, release};
use crate::conversation::cutscene::playing::{ani_hacks, idle_clip};
use crate::conversation::cutscene::sounds::with_sounds;
use crate::conversation::cutscene::{ANIMATION, Clip, Cutscenes, Figure, Playing, STRIPPED};
use crate::creature::anim::Layers;
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::Cutscene;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::actor::DEFAULT_HEIGHT;
use paragon_core::conversation::cutscene::follower_ani_hack::AniHacks;
use paragon_core::conversation::cutscene::follower_ani_hack::apply_follower_ani_hack;

/// A cut resource read as `CutscenePlayer::CutscenePlayer` (0x007E26E0) reads it: `Resources::Find` of `<stem>.cut`
/// (0x007E29CA), and only data core's [`paragon_core::conversation::cutscene::cut_player::cutscene_player`] does not fail is handed to the load; the rest is an error,
/// the player's state 6.
pub(super) fn read_cut(install: &daolib_sys::Index, stem: &str) -> daolib_sys::Result<Cutscene> {
    let bytes = install.read(&format!("{stem}.cut"));
    if paragon_core::conversation::cutscene::cut_player::cutscene_player(bytes.as_deref().ok())
        == paragon_core::conversation::cutscene::cut_player::STATE_FAILED
    {
        return Err(bytes
            .err()
            .unwrap_or_else(|| daolib_sys::Error("not a GFF V4.0 cut".into())));
    }
    Cutscene::parse(&bytes?)
}

/// A script's LoadCutscene asks (World::ask_cutscene): the player is built before the mode is requested
/// (`GameModeCutsceneData::Create` 0x00692150), so a cut that fails to load, or needs an area when none is current, asks for
/// none and nothing happens (no event 60, #367 review 3.4); one that reads asks for mode 5 (`World::load_cutscene`), at once or
/// on the stack behind the mode playing.
fn take_asked(world: &mut ScriptWorld, install: &daolib_sys::Index, area_shown: bool) {
    for (name, replacements) in std::mem::take(&mut world.0.cutscenes_asked) {
        let stem = name.strip_suffix(".cut").unwrap_or(&name);
        match read_cut(install, stem) {
            Ok(c)
                if paragon_core::conversation::cutscene::cut_player::load_state(c.area_required, area_shown)
                    == paragon_core::conversation::cutscene::cut_player::STATE_FAILED =>
            {
                warn!("cutscene {stem}: no area current")
            }
            Ok(_) => world.0.load_cutscene(name, replacements),
            Err(e) => warn!("cutscene {stem}: {e}"),
        }
    }
}

/// A script's cutscene loaded (LoadCutscene): read and bound, or, where it does not read, ended at
/// once as a skipped one is (its end script run). This is `GameModeCutsceneData::Create` (0x00692150): the player is built first
/// and a cut that fails to load (its state 6) is torn down and gives no data, so no mode is asked for
/// (`World::ask_cutscene`); `GameModeCutscene::AcceptData` (0x00691D20) takes the data's player as the mode's (+0x50) and refuses
/// data with none (`World::take_mode_request`).
pub(crate) fn load(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    (mut cache, talks): (
        ResMut<ScriptCache>,
        Option<Res<crate::conversation::dialogue::talks::Talks>>,
    ),
    mut world: ResMut<ScriptWorld>,
    mut cutscenes: ResMut<Cutscenes>,
    shown: Res<crate::world::level::AreaToShow>,
    creatures: Query<(Entity, &ScriptObject, &Transform)>,
    mut controlled: Query<(
        Entity,
        &ScriptObject,
        &mut crate::scripting::performer::Performer,
        &mut crate::world::level::Walker,
    )>,
) {
    take_asked(&mut world, &install.0, shown.0.is_some());
    let Some(name) = world.0.cutscene.take() else { return };
    let replacements = std::mem::take(&mut world.0.cutscene_replacements);
    let stem = name.strip_suffix(".cut").unwrap_or(&name).to_owned();
    // A line's cut still held by a conversation that has just ended is let go first. A script's cut is never playing here:
    // the take hands a cut over only once the one playing has finished (`World::mode_request_waits`).
    if let Some(old) = cutscenes.playing.take() {
        release(&mut commands, old, &mut world, None);
    }
    let cut = read_cut(&install.0, &stem);
    let cut = match cut {
        // Its area required and none current: the player fails to load and nothing happens.
        Ok(c)
            if paragon_core::conversation::cutscene::cut_player::load_state(c.area_required, shown.0.is_some())
                == paragon_core::conversation::cutscene::cut_player::STATE_FAILED =>
        {
            warn!("cutscene {stem}: no area current");
            world.0.mark_cutscene_finished();
            world.0.switch_mode_now();
            return;
        }
        Ok(c) => c,
        Err(e) => {
            warn!("cutscene {stem}: {e}");
            world.0.mark_cutscene_finished();
            world.0.switch_mode_now();
            return;
        }
    };
    info!(
        "cutscene {stem}: {:.1} s at {} fps, {} actors, tree {}, end script {}",
        cut.run_time,
        cut.fps,
        cut.actors.len(),
        cut.blend_tree,
        if cut.end_script.is_empty() {
            "(none)"
        } else {
            &cut.end_script
        }
    );
    // `GameModeCutscene::Enter` (0x00692980) stops the controlled creature's movement controller (`MovementController::HardStop`
    // 0x00A63AF0 on its +0xA30) before the player starts and binds its actors: a hero walking when the cut began stands
    // through it. HardStop stops the controller alone: its move command stays current (the world held through the cut,
    // its sub-action next runs at the creature's first update after it).
    let hero = paragon_core::game::party::selection::controlled(&world.0);
    for (entity, object, mut performer, mut walker) in &mut controlled {
        if object.0 == hero {
            crate::scripting::performer::stops::hard_stop(&mut commands, entity, &mut performer, &mut walker);
        }
    }
    let mut playing = Playing::new(stem.clone(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
    // LoadCutscene's pairs, each bound to the actor named by its tag (`BindObjectIdToActorByTag` 0x007E3390, the CALL at
    // 0x0066D4CC) once the player is built; a script's cut has no owner (-1, the constructors 0x007E26E0 and 0x007E2A70).
    let names: Vec<&str> = playing.cut.actors.iter().map(|a| a.name.as_str()).collect();
    let mut paired = vec![rules::player::Paired::default(); names.len()];
    for (tag, object) in &replacements {
        rules::player::bind_object_id_to_actor_by_tag(&world.0, &names, tag, *object, &mut paired);
    }
    playing.paired = paired;
    let mut scripts = crate::conversation::dialogue::rules_host::Installed {
        install: &install.0,
        cache: &mut cache,
        talks: talks.as_deref(),
    };
    bind(
        &mut commands,
        &mut playing,
        &mut world,
        &mut scripts,
        &[],
        &creatures,
        None,
    );
    cutscenes.playing = Some(playing);
}

/// A cutscene's end, as `GameModeCutscene::Leave` (0x00692450) makes a script's: the player torn down (its creatures put
/// back and each released, `Conversation::ReleaseLookAt` 0x007F2800: core's `release_look_at`, its clip for `settle`), then
/// its end script run (`CVirtualMachine::RunScript(script, -1, 0, -1)` at 0x006925E9) on no object with the world still
/// held and the mode still 5, then the world let go and the controller's take (`World::mark_cutscene_finished`). So the script sees
/// GetGameMode 5 and a standing clock, and a cut or a conversation it asks for is on the stack by the take and is taken
/// there, with no explore between (one event 60). A line's cut has no end script and is not released here (its
/// participants are, dialogue.rs).
pub(super) fn finish(
    commands: &mut Commands,
    playing: Playing,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    area_shown: bool,
) {
    let script = playing.line.is_none().then(|| playing.cut.end_script.clone());
    let bound: Vec<(u32, Option<i32>)> = playing
        .actors
        .iter()
        .filter(|_| playing.line.is_none())
        .filter_map(|a| Some((a.object?, a.row_before)))
        .collect();
    release(commands, playing, world, None);
    let Some(script) = script else { return };
    for (object, row_before) in bound {
        crate::scripting::with_functions(world, install, cache, talks, |f| f.release_look_at(object, row_before));
    }
    if !script.is_empty() {
        // A LoadCutscene the script makes is resolved now, its cut read, so its request is on the stack for the take.
        if let Err(e) = crate::scripting::run_now(
            world,
            install,
            cache,
            talks,
            &script,
            paragon_core::scripting::value::OBJECT_INVALID,
        ) {
            warn!("cutscene end script {script}: {e}");
        }
        take_asked(world, install, area_shown);
    }
    world.0.mark_cutscene_finished();
    world.0.switch_mode_now();
}

/// A conversation line's cut let go at once, for an area transition (transition.rs): the conversation
/// stopped there would have it let go by `follow_dialogue` a frame later, after the party's arrival,
/// whose places its release would then undo (#63).
pub fn let_go_line(mut commands: Commands, mut cutscenes: ResMut<Cutscenes>, mut world: ResMut<ScriptWorld>) {
    if cutscenes.playing.as_ref().is_some_and(|p| p.line.is_some())
        && let Some(old) = cutscenes.playing.take()
    {
        release(&mut commands, old, &mut world, None);
    }
}

/// Each actor's clips made ready once it is drawn: its animations' clips from the cut's own blend
/// tree, and its pose's, added to its graph; what it was playing stopped, its walk stopped.
pub(super) fn prepare(
    install: Res<crate::world::level::Install>,
    mut cutscenes: ResMut<Cutscenes>,
    mut commands: Commands,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    world: Res<ScriptWorld>,
    mut dialogue: ResMut<crate::conversation::dialogue::open_conversation::Dialogue>,
    mut hacks: Local<Option<AniHacks>>,
    figures: Query<(&ScriptObject, &crate::world::level::ClipTree)>,
    mut actors: Query<(
        Option<&AnimationGraphHandle>,
        Option<&crate::world::level::ClipRest>,
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&mut crate::world::level::Walker>,
        Option<&Figure>,
        Has<Transform>,
        Has<crate::creature::figure::CutPrepared>,
        Option<&crate::world::level::ClipTree>,
    )>,
) {
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    let tree_name = playing.cut.blend_tree.clone();
    // AutoAdjustHeight's constructor reads the leader's height, once for the cut.
    if playing.auto_lift.is_none() {
        let leader = paragon_core::game::party::membership::leader(&world.0);
        playing.auto_lift = Some(figures.iter().find(|(o, _)| o.0 == leader).map_or(0.0, |(_, t)| {
            crate::world::level::appearance_height(&install.0, t.appearance, t.gender) - DEFAULT_HEIGHT
        }));
    }
    for (i, acted) in playing.actors.iter_mut().enumerate() {
        if acted.prepared {
            // Its clips are nodes of the graph they were added to (`CutPrepared`, which goes with that graph when the figure is
            // drawn again): an actor that has lost the mark is prepared again, its old nodes naming other clips on a new graph
            // (a seek past their ends panicked bevy_animation's event step).
            let lost = acted.on_graph && acted.entity.and_then(|e| actors.get(e).ok()).is_some_and(|a| !a.7);
            if !lost {
                continue;
            }
            acted.prepared = false;
            acted.on_graph = false;
            acted.clips.clear();
            acted.pose = None;
            acted.entering = None;
            acted.transition = None;
            acted.sounds.clear();
            acted.heard.clear();
            acted.stop_names.clear();
        }
        let Some(entity) = acted.entity else {
            acted.prepared = true;
            continue;
        };
        let Ok((graph, rest, player, transitions, walker, figure, placed, _, tree)) = actors.get_mut(entity) else {
            continue;
        };
        // A figure is ready once level.rs has drawn it (its transform and clips put on together).
        if figure.is_some_and(|f| !f.drawn) || (figure.is_some() && !placed) {
            continue;
        }
        acted.prepared = true;
        // Its height, and the follower animation hack, at the end of its Bind (0x007E3CED).
        acted.height = tree.map(|t| crate::world::level::appearance_height(&install.0, t.appearance, t.gender));
        let hacks = hacks.get_or_insert_with(|| ani_hacks(&install.0));
        let entry =
            hacks.find_follower_ani_hack_entry(acted.object.and_then(|o| world.0.get(o)).map(|o| o.tag.as_str()));
        let plays_humanoid = tree.map(|t| {
            install
                .0
                .worksheet_cell(2, t.appearance, "PlayHumanoidAnimations")
                .ok()
                .and_then(|c| c.number())
                .is_some_and(|p| p != 0.0)
        });
        let applied = apply_follower_ani_hack(
            entry,
            playing.cut.actors[i].pose.is_some(),
            playing.cut.actors[i].pose_humanoid,
            plays_humanoid,
            playing.cut.actors[i].actions.iter().map(|x| {
                (x.kind_type == ANIMATION)
                    .then(|| install.0.tree_node_clip(&tree_name, &x.animation).unwrap_or_default())
            }),
        );
        if applied.is_some() && !acted.state.pose.stripped {
            // `ApplyFollowerAniHack` (0x007E33C0, at 0x007E3CED) runs before the bind's `UpdatePoseTransition` (0x007E3CF4):
            // the transition is made again from the record as the bind found it, with +0x4DF set.
            let mut found = acted.record_found;
            acted.state.pose.strip();
            acted.state.pose.update_pose_transition(found.as_mut());
            if let (Some(found), Some(object)) = (found, acted.object)
                && let Some(record) = dialogue.participants_mut().and_then(|p| p.pose_record(object))
            {
                *record = found;
            }
        }
        if let Some(applied) = &applied {
            playing.plain = None;
            for (x, &removed) in playing.cut.actors[i].actions.iter_mut().zip(&applied.removed) {
                if removed {
                    x.kind_type = STRIPPED;
                }
            }
        }
        if let Some(mut walker) = walker {
            walker.path.clear();
            walker.next = 0;
            walker.speed = 0.0;
        }
        let (Some(graph), Some(rest), Some(mut player)) = (graph, rest, player) else {
            continue;
        };
        commands.entity(entity).insert(crate::creature::figure::CutPrepared);
        acted.on_graph = true;
        let Some(mut graph) = graphs.get_mut(&graph.0) else {
            continue;
        };
        let mut made: HashMap<String, Option<Clip>> = HashMap::default();
        let mut layers: Option<Layers> = None;
        let mut node_of = |file: String, graph: &mut AnimationGraph| {
            *made.entry(file.clone()).or_insert_with(|| {
                let clip = paragon_data::animation_clips::read_clip(&install.0, &file);
                match clip {
                    Ok(clip) => {
                        // Named, so a stop lets go the sounds it kept by its name (`ReleaseClipAttachments` 0x00A603C0).
                        let handle =
                            clip_assets.add(crate::creature::anim::bevy_clip(&clip, &rest.0), &file, clip.length);
                        // Each clip on its flags' layer (creature::anim::Layers): an additive clip's keys are deltas (an
                        // eye's jitter is a few degrees about the rest, its first key the identity), put on over what the
                        // rest plays, not the pose they would be read as (the eyes rolled white); an override clip (a
                        // face's `cs_f.*`, `mh_o.rct_odmg_v1`) replaces the pose where it keys by its weight. The rest is
                        // blended in the normal layer, as it was under the root.
                        let sampling = Sampling::of(clip.additive, clip.is_override);
                        let parent = layers.get_or_insert_with(|| Layers::new(graph)).parent(sampling);
                        Some(Clip {
                            node: graph.add_clip(handle, 1.0, parent),
                            length: clip.length,
                            sampling,
                        })
                    }
                    Err(e) => {
                        warn!("cutscene clip {file}: {e}");
                        None
                    }
                }
            })
        };
        let actor = &playing.cut.actors[i];
        for (n, x) in actor.actions.iter().enumerate() {
            if x.kind_type != ANIMATION {
                continue;
            }
            // An animation action naming none plays nothing (pre440cs_ogre's player_placeholder has
            // one, its start 1e10 and its speed NaN).
            if x.animation.is_empty() {
                debug!("cutscene {}: actor {i}'s action {n} names no animation", playing.name);
                continue;
            }
            match install.0.tree_node_clip(&tree_name, &x.animation) {
                Some(file) => {
                    let clip = node_of(file.clone(), &mut graph);
                    if let Some(node) = with_sounds(acted, &install.0, clip, &file) {
                        acted.clips.insert(n, node);
                        acted.stop_names.insert(node.node, x.animation.clone());
                    }
                }
                None => warn!("cutscene {}: {tree_name} has no {}", playing.name, x.animation),
            }
        }
        if let Some(applied) = &applied {
            // Its pose gives way to the entry's IdleAnimation, `pause` with none (0x007E360C-0x007E3647).
            let idle = applied.idle.as_str();
            if let Some(file) = tree.and_then(|t| idle_clip(&install.0, t, idle)) {
                let clip = node_of(file.clone(), &mut graph);
                acted.pose = with_sounds(acted, &install.0, clip, &file);
                if let Some(pose) = acted.pose {
                    acted.stop_names.insert(pose.node, idle.to_owned());
                }
            } else {
                acted.pose = None;
            }
        } else if let Some(pose) = actor.pose {
            let name = format!("pose_{pose}");
            match install.0.tree_node_clip(&tree_name, &name) {
                Some(file) => {
                    let clip = node_of(file.clone(), &mut graph);
                    acted.pose = with_sounds(acted, &install.0, clip, &file);
                    if let Some(pose) = acted.pose {
                        acted.stop_names.insert(pose.node, name);
                    }
                }
                None => debug!("cutscene {}: {tree_name} has no pose_{pose}", playing.name),
            }
        }
        // The entering and transition clips the bind named (`UpdatePoseTransition` 0x007CE490), from the cut's tree as the pose's.
        acted.entering = None;
        acted.transition = None;
        let named = [acted.state.pose.entering_clip(), acted.state.pose.transition_clip()];
        for (n, name) in named.into_iter().enumerate() {
            let Some(name) = name else { continue };
            let Some(file) = install.0.tree_node_clip(&tree_name, &name) else {
                debug!("cutscene {}: {tree_name} has no {name}", playing.name);
                continue;
            };
            let clip = node_of(file.clone(), &mut graph);
            let clip = with_sounds(acted, &install.0, clip, &file);
            if let Some(c) = clip {
                acted.stop_names.insert(c.node, name);
            }
            if n == 0 {
                acted.entering = clip;
            } else {
                acted.transition = clip;
            }
        }
        player.stop_all();
        if let Some(mut transitions) = transitions {
            acted.row_before = Some(transitions.row());
            *transitions = transitions.cleared();
        }
        debug!(
            "cutscene {}: actor {} with {} clips",
            playing.name,
            actor.name,
            acted.clips.len()
        );
    }
}
