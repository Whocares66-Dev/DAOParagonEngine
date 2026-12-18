//! A cutscene read, loaded, prepared to play and finished.

use crate::conversation::cutscene::binding::{Drawings, bind, release, take_drawing};
use crate::conversation::cutscene::playing::{ani_hacks, idle_clip};
use crate::conversation::cutscene::sounds::with_sounds;
use crate::conversation::cutscene::{ANIMATION, Clip, Cutscenes, Figure, Playing, kind_number};
use crate::creature::anim::Layers;
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptCache, rules as seam};
use crate::world::level::{AreaToShow, Install};
use bevy::ecs::system::{InMut, SystemParam};
use bevy::ecs::world::CommandQueue;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::actor::DEFAULT_HEIGHT;
use paragon_core::conversation::cutscene::cutscene_player::loads;
use paragon_core::conversation::cutscene::follower_ani_hack::AniHacks;
use paragon_core::conversation::cutscene::follower_ani_hack::apply_follower_ani_hack;
use paragon_core::conversation::participants::Participants;
use paragon_core::conversation::scene_objects;
use paragon_core::conversation::state::ConversationState;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::FrameHost;
use paragon_core::world::World as ScriptWorld;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;
use paragon_formats::cutscene::{Cutscene, Kind};

/// A cut resource read as `CutscenePlayer::CutscenePlayer` (0x007E26E0) reads it: `Resources::Find` of `<stem>.cut`
/// (0x007E29CA), and only a GFF V4.0 file (core's [`loads`]) is parsed; the rest is an error, the player's state 6.
pub(super) fn read_cut(install: &paragon_assets::Index, stem: &str) -> Result<Cutscene, String> {
    let bytes = install.read(&format!("{stem}.cut")).map_err(|e| e.to_string());
    if !loads(bytes.as_deref().ok(), || false, true) {
        return Err(bytes.err().unwrap_or_else(|| "not a GFF V4.0 cut".to_owned()));
    }
    Cutscene::parse(&bytes?).map_err(|e| e.to_string())
}

/// The cut a conversation's line holds in its own file (`Conversation::GetLineCut` 0x007EFCC0 of the line of that
/// index, `Conversation::GetLine` 0x0068D840), read as a `.cut`'s top struct is, from the conversation's bytes; an
/// error for a file that is no GFF4 and for a line that holds no `CUT`.
pub(super) fn read_line_cut(conversation: &[u8], line: u32) -> Result<Cutscene, String> {
    let file = paragon_formats::gff4::File::parse(conversation).map_err(|e| e.to_string())?;
    usize::try_from(line)
        .ok()
        .and_then(|line| Cutscene::of_line(&file, line))
        .ok_or_else(|| format!("line {line} holds no cutscene"))
}

/// What the cutscene mode's enter reads of the app beside the rules: the drawings its actors are bound to, the
/// controlled creature's walker it stops, and the commands that stop it.
#[derive(SystemParam)]
pub(crate) struct EnterFrame<'w, 's> {
    commands: Commands<'w, 's>,
    drawings: Drawings<'w, 's>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    controlled:
        Query<'w, 's, (Entity, &'static mut crate::world::level::Walker), With<crate::scripting::performer::Performer>>,
}

/// Take the request accepted by `GameModeCutscene::Enter` (0x00692980).
pub(crate) fn load(
    mut commands: Commands,
    install: Option<Res<Install>>,
    cache: Option<Res<ScriptCache>>,
    shown: Option<Res<AreaToShow>>,
    conversation: Option<ResMut<ConversationState>>,
    cutscenes: Option<ResMut<Cutscenes>>,
) {
    let (Some(install), Some(_), Some(_), Some(mut conversation), Some(mut cutscenes)) =
        (install, cache, shown, conversation, cutscenes)
    else {
        return;
    };
    let Some(request) = conversation.bypass_change_detection().cutscene_mode.take_request() else {
        return;
    };
    conversation.set_changed();
    // A line's cut still held by a conversation that has just ended is let go first. The controller only
    // takes a new script cut after the one playing has finished.
    let old = cutscenes.playing.take();
    let stem = request.name.strip_suffix(".cut").unwrap_or(&request.name);
    match read_cut(&install.0, stem) {
        Ok(cut) => {
            let stem = stem.to_owned();
            commands.queue(move |world: &mut World| {
                let mut later = CommandQueue::default();
                if let Some(old) = old {
                    release_line(world, &mut later, old, None);
                }
                bind_requested(world, stem, request.pairs, cut, &mut later);
                later.apply(world);
            });
        }
        Err(e) => {
            warn!("cutscene {stem}: {e}");
            if let Some(old) = old {
                // Complete the transition after releasing the old line.
                commands.queue(move |world: &mut World| {
                    let mut later = CommandQueue::default();
                    release_line(world, &mut later, old, None);
                    seam::rules_mut(world).mark_cutscene_finished();
                    later.apply(world);
                });
            } else {
                commands.queue(|world: &mut World| _ = seam::rules_mut(world).mark_cutscene_finished());
            }
        }
    }
}

/// Bind the accepted cut. Core's bind can run scripts.
fn bind_requested(world: &mut World, stem: String, pairs: Vec<(String, u32)>, cut: Cutscene, later: &mut CommandQueue) {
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
    // `GameModeCutscene::Enter` (0x00692980) stops the controlled creature's movement controller
    // (`MovementController::HardStop` 0x00A63AF0 on its +0xA30) before the player starts and binds its actors: a hero
    // walking when the cut began stands through it. HardStop stops the controller alone: its move command stays current
    // (the world held through the cut, its sub-action next runs at the creature's first update after it).
    let Ok(drawn) = world.run_system_cached_with(enter_drawings, &mut *later) else {
        return;
    };
    let mut playing = Playing::new(stem, cut, (Vec3::ZERO, Quat::IDENTITY), None);
    // LoadCutscene's pairs, each bound to the actor named by its tag (`BindObjectIdToActorByTag` 0x007E3390, the CALL
    // at 0x0066D4CC) once the player is built; a script's cut has no owner (-1, the constructors 0x007E26E0 and
    // 0x007E2A70).
    let ids = world.entity_allocator().build_remote_allocator();
    seam::with_scripts(world, |state, install, cache, talks| {
        let names: Vec<&str> = playing.cut.actors.iter().map(|a| a.name.as_str()).collect();
        let mut paired = vec![rules::player::Paired::default(); names.len()];
        for (tag, object) in &pairs {
            rules::player::bind_object_id_to_actor_by_tag(state, &names, tag, *object, &mut paired);
        }
        playing.paired = paired;
        let mut scripts = crate::conversation::dialogue::rules_host::Installed { install, cache, talks };
        bind(later, &ids, &mut playing, state, &mut scripts, &[], &drawn, None);
    });
    world.resource_mut::<Cutscenes>().playing = Some(playing);
}

fn enter_drawings(
    InMut(later): InMut<CommandQueue>,
    mut frame: EnterFrame,
    party: Res<PartyData>,
) -> HashMap<u32, (Entity, Transform)> {
    let hero = paragon_core::game::party::selection::controlled(&party);
    if let Some((entity, mut walker)) = frame
        .objects
        .entity(hero)
        .and_then(|e| frame.controlled.get_mut(e).ok())
    {
        crate::scripting::performer::stops::hard_stop(&mut frame.commands.rebound_to(later), entity, &mut walker);
    }
    frame.drawings.places()
}

/// A script's cut at its end (`GameModeCutscene::Update` 0x00692C60 answering false): the mode marked finished
/// (`MarkFinished` 0x00691F40) and the player held in `finished` until the controller's next update leaves the mode,
/// whose leave runs [`CutsceneEnd`] ([`crate::conversation::mode_host::ModeHost`]). Where the mode is no longer 5 there
/// is no leave to come, and the cut is ended now.
pub(super) fn finish(queue: &mut CommandQueue, playing: Playing, world: &mut World) {
    if seam::rules_mut(world).mark_cutscene_finished() {
        world.resource_mut::<Cutscenes>().finished = Some(playing);
        return;
    }
    seam::with_scripts(world, |world, install, cache, talks| {
        CutsceneEnd {
            queue,
            playing: Some(playing),
            install,
            cache,
            talks,
        }
        .end_cutscene(world);
    });
}

/// `GameModeCutscene::Leave` (0x00692450) from the player's teardown to its end script, as the controller's switch
/// calls it ([`FrameHost::end_cutscene`]): the mode still 5 and the world held, each bound creature placed and released
/// in turn (`ReleaseObjectFromScene` 0x007F2800, core's `release_look_at`, its clip for `settle`), then the end script
/// run on no object (`CVirtualMachine::RunScript(script, -1, 0, -1)` at 0x006925E9). A LoadCutscene the script makes
/// asks for its mode in the call, so its request is on the queue for the switch's second take, with no explore between
/// (one event 60). Its writes to the app go to `queue`, applied after the rule.
pub(crate) struct CutsceneEnd<'a> {
    pub queue: &'a mut CommandQueue,
    pub playing: Option<Playing>,
    pub install: &'a paragon_assets::Index,
    pub cache: &'a mut ScriptCache,
    pub talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
}

impl FrameHost for CutsceneEnd<'_> {
    fn end_cutscene(&mut self, world: &mut paragon_core::world::World) {
        let Some(playing) = self.playing.take() else {
            return;
        };
        let script = playing.player.end_script().map(str::to_owned);
        let (install, talks) = (self.install, self.talks);
        let cache = &mut *self.cache;
        let mut release_from_scene = |w: &mut paragon_core::world::World, object: u32, row_before: Option<i32>| {
            crate::scripting::with_world_functions(w, install, cache, talks, |f| {
                scene_objects::release_look_at(&mut f.game, object, row_before)
            });
        };
        release(self.queue, playing, world, None, Some(&mut release_from_scene));
        let Some(script) = script else { return };
        if let Err(e) = crate::scripting::run_now_in(
            world,
            install,
            self.cache,
            talks,
            &script,
            paragon_core::scripting::value::OBJECT_INVALID,
        ) {
            warn!("cutscene end script {script}: {e}");
        }
    }
}

/// A conversation line's cut let go at once, for an area transition (transition.rs): the conversation
/// stopped there would have it let go by `follow_dialogue` a frame later, after the party's arrival,
/// whose places its release would then undo (#63).
pub fn let_go_line(mut commands: Commands, cutscenes: Option<ResMut<Cutscenes>>, object_table: Option<Res<Objects>>) {
    let (Some(mut cutscenes), Some(_)) = (cutscenes, object_table) else {
        return;
    };
    if cutscenes.playing.as_ref().is_some_and(|p| p.line.is_some())
        && let Some(old) = cutscenes.playing.take()
    {
        queue_release(&mut commands, old);
    }
}

/// The line's cut the dialogue mode holds, let go in the call that ends its conversation, as the exe deletes it there:
/// `~Conversation` (0x007F0F50) releases its participants (`ReleaseAllParticipants(0)`) and puts back their look-ats,
/// then `LeaveDialogueMode(0)` (0x007EED70) calls `GameModeDialog::AbortConversation` (0x0068F470), whose first act
/// deletes the mode's line cut (+lineCutscene, `~CutscenePlayer` 0x007E10A0 placing each bound object). No creature
/// update comes between, so a creature the conversation has just released still stands as the cut's bind recorded it,
/// and the cut sends it to its stage end place (`Vector3::Equals` 0x004D4EB0 is exact). Let go a frame later, by
/// `follow_dialogue`, the released creatures had been placed by their capsules in between (a turn back to their
/// look-at moves a creature, its z the floor its capsule stands on), so the cut found them moved and left them on its
/// stage: Redcliffe's arrival talk kept the party on its stage above the road (#606).
pub fn let_go_line_with_conversation(world: &mut World) {
    let mut later = CommandQueue::default();
    if let_go_line_into(world, &mut later) {
        later.apply(world);
    }
}

/// Release any active conversation line cutscene into `later`, returning whether one was held.
pub(crate) fn let_go_line_into(world: &mut World, later: &mut CommandQueue) -> bool {
    let Some(old) = world
        .get_resource_mut::<Cutscenes>()
        .and_then(|mut c| c.playing.take_if(|p| p.line.is_some()))
    else {
        return false;
    };
    release_line(world, later, old, None);
    true
}

/// Restoring visibility and moving bound actors can call script-side effects.
fn queue_release(commands: &mut Commands, old: Playing) {
    commands.queue(move |world: &mut World| {
        let mut later = CommandQueue::default();
        release_line(world, &mut later, old, None);
        later.apply(world);
    });
}

pub(super) fn release_line(
    world: &mut World,
    later: &mut CommandQueue,
    playing: Playing,
    participants: Option<&mut Participants>,
) {
    release(later, playing, ScriptWorld::from_ecs_mut(world), participants, None);
}

/// Each actor's clips made ready once it is drawn: its animations' clips from the cut's own blend
/// tree, and its pose's, added to its graph; what it was playing stopped, its walk stopped.
pub(super) fn prepare(
    install: Res<crate::world::level::Install>,
    mut cutscenes: ResMut<Cutscenes>,
    mut commands: Commands,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    table: Res<Objects>,
    party: Res<PartyData>,
    creatures: Query<&CreatureData>,
    tags: Query<&Object>,
    mut dialogue: ResMut<crate::conversation::dialogue::open_conversation::Dialogue>,
    mut hacks: Local<Option<AniHacks>>,
    figures: Query<&crate::world::level::ClipTree>,
    objects: crate::scripting::ObjectDrawings,
    mut actors: Query<(
        Option<&mut AnimationGraphHandle>,
        (
            Option<&crate::world::level::ClipRest>,
            Option<&crate::world::doors::PlaceableRest>,
        ),
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&mut crate::world::level::Walker>,
        Option<&Figure>,
        Option<&Transform>,
        Has<crate::creature::figure::CutPrepared>,
        Option<&crate::world::level::ClipTree>,
        Has<crate::render::vfx::CutsceneVfxDrive>,
    )>,
    bodies: crate::creature::clipset::Rows,
) {
    if cutscenes.playing.is_none() {
        return;
    }
    let Some(playing) = cutscenes.bypass_change_detection().playing.as_mut() else {
        return;
    };
    let tree_name = &playing.cut.blend_tree;
    // The height a creature's appearance keeps (+0x64, core's `appearance::height`): what its sizing stored, else its
    // figure's row's at its gender.
    let height_of = |object: Option<u32>, t: &crate::world::level::ClipTree| {
        object
            .and_then(|id| creatures.get(table.entity(id)?).ok())
            .and_then(|c| c.appearance_height)
            .unwrap_or_else(|| crate::world::level::appearance_height(&install.0, t.appearance, t.gender))
    };
    // AutoAdjustHeight's constructor reads the leader's height, once for the cut.
    if playing.auto_lift.is_none() {
        let leader = paragon_core::game::party::membership::leader(&party);
        let figure = objects.entity(leader).and_then(|e| figures.get(e).ok());
        playing.auto_lift = Some(figure.map_or(0.0, |t| height_of(Some(leader), t) - DEFAULT_HEIGHT));
    }
    for (i, acted) in playing.actors.iter_mut().enumerate() {
        // BindLookAt can activate an object before the host has built its drawing. Attach that
        // drawing without binding the participant again or changing its original return position.
        if acted.entity.is_none()
            && let Some(object) = acted.object
            && let Some(entity) = objects.entity(object)
            && let Some(&at) = actors.get(entity).ok().and_then(|a| a.6)
        {
            let placeable = table
                .entity(object)
                .and_then(|id| tags.get(id).ok())
                .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Placeable);
            acted.bind_drawing(entity, object, at);
            acted.prepared = false;
            commands
                .entity(entity)
                .queue(take_drawing(at, playing.cut.actors[i].scale, placeable));
            if placeable {
                // The queued bind must swap graphs before the cut adds its clips.
                continue;
            }
        }
        if acted.prepared {
            // Its clips are nodes of the graph they were added to (`CutPrepared`, which goes with that graph when the
            // figure is drawn again): an actor that has lost the mark is prepared again, its old nodes naming other
            // clips on a new graph (a seek past their ends panicked bevy_animation's event step).
            let lost = acted.on_graph && acted.entity.and_then(|e| actors.get(e).ok()).is_some_and(|a| !a.7);
            if !lost {
                continue;
            }
            acted.prepared = false;
            acted.on_graph = false;
            acted.clips.clear();
            acted.vfx_clips.clear();
            acted.bursts.clear();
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
        let Ok((graph, (rest, placeable), player, transitions, walker, figure, placed, _, tree, has_vfx_drive)) =
            actors.get_mut(entity)
        else {
            continue;
        };
        // A figure is ready once level.rs has drawn it (its transform and clips put on together).
        if figure.is_some_and(|f| !f.drawn || placed.is_none()) {
            continue;
        }
        acted.prepared = true;
        // Its height, and the follower animation hack, at the end of its Bind (0x007E3CED).
        let object = acted.object;
        acted.height = tree.map(|t| height_of(object, t));
        let hacks = hacks.get_or_insert_with(|| ani_hacks(&install.0));
        let tag = acted
            .object
            .and_then(|id| tags.get(table.entity(id)?).ok())
            .map(|o| o.tag.as_str());
        let entry = hacks.find_follower_ani_hack_entry(tag);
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
            playing.cut.actors[i].actions.iter().map(|x| match &x.kind {
                Kind::PlayAnimation(animation) => Some(
                    install
                        .0
                        .tree_node_clip(tree_name, &animation.animation)
                        .unwrap_or_default(),
                ),
                _ => None,
            }),
        );
        if applied.is_some() && !acted.state.pose.stripped {
            // `ApplyFollowerAniHack` (0x007E33C0, at 0x007E3CED) runs before the bind's `UpdatePoseTransition`
            // (0x007E3CF4): the transition is made again from the record as the bind found it, with +0x4DF set.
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
            // Taken off once, never put back: a prepare made again strips what it strips again.
            acted.stripped.resize(applied.removed.len(), false);
            for (stripped, &removed) in acted.stripped.iter_mut().zip(&applied.removed) {
                *stripped |= removed;
            }
        }
        if let Some(mut walker) = walker {
            walker.path.clear();
            walker.next = 0;
            walker.speed = 0.0;
        }
        if has_vfx_drive {
            let actor = &playing.cut.actors[i];
            for (n, x) in actor.actions.iter().enumerate() {
                if kind_number(x, Some(&*acted), n) != ANIMATION {
                    continue;
                }
                let Kind::PlayAnimation(animation) = &x.kind else {
                    continue;
                };
                if animation.animation.is_empty() {
                    continue;
                }
                if let Some(file) = install.0.tree_node_clip(tree_name, &animation.animation) {
                    let events = crate::scripting::performer::clips::clip_events(&install.0, &file).unwrap_or_default();
                    acted.vfx_clips.insert(n, super::actor::VfxClip { file, events });
                }
            }
        }
        let (Some(mut handle), Some(mut player)) = (graph, player) else {
            continue;
        };
        let (translations, scale) = match (rest, placeable) {
            (Some(rest), _) => (&rest.0, rest.1),
            (_, Some(rest)) => (&rest.0, Vec3::ONE),
            _ => continue,
        };
        commands.entity(entity).insert(crate::creature::figure::CutPrepared);
        acted.on_graph = true;
        let Some(graph) = graphs.get_mut_untracked(handle.id()) else {
            continue;
        };
        let mut made: HashMap<String, Option<Clip>> = HashMap::default();
        let mut layers: Option<Layers> = None;
        let mut additive_bones: Vec<String> = Vec::new();
        let mut node_of = |file: String| {
            *made.entry(file.clone()).or_insert_with(|| {
                let clip = paragon_data::animation_clips::read_clip(&install.0, &file);
                match clip {
                    Ok(clip) => {
                        if clip.additive {
                            additive_bones.extend(
                                clip.channels
                                    .iter()
                                    .filter(|c| !c.keys.is_empty())
                                    .map(|c| c.node.clone()),
                            );
                        }
                        // Named, so a stop lets go the sounds it kept by its name (`ReleaseClipAttachments`
                        // 0x00A603C0); its marks are the cut's own seeks' (`ClipSounds`), not Bevy's player's. The one
                        // another actor of the same rest and scale made is shared (the area's cache).
                        let handle = crate::creature::anim::figure_clip(
                            &mut clip_assets,
                            &install.0,
                            &file,
                            &clip,
                            translations,
                            scale,
                            crate::creature::anim::Marks::Left,
                        );
                        // Each clip on its flags' layer (creature::anim::Layers): an additive clip's keys are deltas
                        // (an eye's jitter is a few degrees about the rest, its first key the identity), put on over
                        // what the rest plays, not the pose they would be read as (the eyes rolled white); an override
                        // clip (a face's `cs_f.*`, `mh_o.rct_odmg_v1`) replaces the pose where it keys by its weight.
                        // The rest is blended in the normal layer, as it was under the root.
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
            if kind_number(x, Some(&*acted), n) != ANIMATION {
                continue;
            }
            let Kind::PlayAnimation(animation) = &x.kind else {
                continue;
            };
            // An animation action naming none plays nothing (pre440cs_ogre's player_placeholder has
            // one, its start 1e10 and its speed NaN).
            if animation.animation.is_empty() {
                debug!("cutscene {}: actor {i}'s action {n} names no animation", playing.name);
                continue;
            }
            if let Some(file) = install.0.tree_node_clip(tree_name, &animation.animation) {
                let clip = node_of(file.clone());
                if let Some(node) = with_sounds(acted, &install.0, clip, &file) {
                    acted.clips.insert(n, node);
                    acted.stop_names.insert(node.node, animation.animation.clone());
                }
            } else {
                warn!("cutscene {}: {tree_name} has no {}", playing.name, animation.animation);
            }
        }
        if let Some(applied) = &applied {
            // Its pose gives way to the entry's IdleAnimation, `pause` with none (0x007E360C-0x007E3647).
            let idle = applied.idle.as_str();
            if let Some(file) = tree.and_then(|t| idle_clip(&install.0, *t, idle)) {
                let clip = node_of(file.clone());
                acted.pose = with_sounds(acted, &install.0, clip, &file);
                if let Some(pose) = acted.pose {
                    acted.stop_names.insert(pose.node, idle.to_owned());
                }
            } else {
                acted.pose = None;
            }
        } else if let Some(pose) = actor.pose {
            let name = format!("pose_{pose}");
            if let Some(file) = install.0.tree_node_clip(tree_name, &name) {
                let clip = node_of(file.clone());
                acted.pose = with_sounds(acted, &install.0, clip, &file);
                if let Some(pose) = acted.pose {
                    acted.stop_names.insert(pose.node, name);
                }
            } else {
                debug!("cutscene {}: {tree_name} has no pose_{pose}", playing.name);
            }
        }
        // The entering and transition clips the bind named (`UpdatePoseTransition` 0x007CE490), from the cut's tree as
        // the pose's.
        acted.entering = None;
        acted.transition = None;
        let named = [acted.state.pose.entering_clip(), acted.state.pose.transition_clip()];
        for (n, name) in named.into_iter().enumerate() {
            let Some(name) = name else { continue };
            let Some(file) = install.0.tree_node_clip(tree_name, &name) else {
                debug!("cutscene {}: {tree_name} has no {name}", playing.name);
                continue;
            };
            let clip = node_of(file.clone());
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
        drop(node_of);
        acted.rest_baseline = if !additive_bones.is_empty()
            && let Some(layers) = layers
            && let Some(rest) = rest
            && let Some(baseline) = crate::creature::anim::rest_baseline_clip(additive_bones, &rest.0, &rest.2)
        {
            let handle = clip_assets.assets.add(baseline);
            Some(graph.add_clip(handle, 1.0, layers.base))
        } else {
            None
        };
        if layers.is_some() {
            // Let prime_new_animation_graphs thread these nodes before the first pose.
            // Normal asset notifications arrive after this frame's animation pass.
            handle.set_changed();
        }
        player.stop_all();
        if let Some(mut transitions) = transitions {
            acted.row_before = bodies
                .of(entity)
                .map(paragon_core::animation::playing::PlayingRows::current);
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
