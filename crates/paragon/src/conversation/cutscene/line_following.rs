//! The cutscene of a conversation's line: the line followed, its replies held.

use crate::conversation::cutscene::binding::{Drawings, bind};
use crate::conversation::cutscene::loading::{read_cut, read_line_cut, release_line};
use crate::conversation::cutscene::stage::set_stage_by_tag;
use crate::conversation::cutscene::{Cutscenes, LineKey, Playing};
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::rules_host::Installed;
use crate::scripting::{ScriptCache, rules as seam};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::conversation::dialog_participant::Frozen;
use paragon_core::conversation::participants::release_effects;
use paragon_core::conversation::state::ConversationState;
use paragon_core::game::party::PartyData;
use paragon_core::world::WorldState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;
use paragon_formats::conversation::Cut;

/// A line's cut made ready to bind, and what its making read of the rules.
struct LineCut {
    playing: Playing,
    owner: u32,
    at_speaker: bool,
    speaker: u32,
    drawn: bevy::platform::collections::HashMap<u32, (Entity, Transform)>,
}

/// A conversation line's cut: started as its line is shown, let go as the conversation goes on to another line or ends;
/// the replies held until its timer (`GameModeDialog::Update` 0x0068DDD0 offers them once the cut is finished).
/// Only a line change needs the legacy bind/release operations and their script callbacks.
pub(super) fn follow_dialogue(
    mut commands: Commands,
    mut started: Local<Option<LineKey>>,
    mut shown_line: Local<Option<LineKey>>,
    ready: Option<(
        Res<WorldState>,
        Res<crate::world::level::Install>,
        Res<ScriptCache>,
        Res<crate::world::level::AreaToShow>,
    )>,
    dialogue: Option<Res<Dialogue>>,
    cutscenes: Option<Res<Cutscenes>>,
    time: Option<Res<Time>>,
) {
    let (Some(_), Some(dialogue), Some(cutscenes)) = (ready, dialogue, cutscenes) else {
        return;
    };
    let current = dialogue.current_line_ref();
    let key = current.map(|(file, at, ..)| (file, at));
    let old_line = cutscenes.playing.as_ref().and_then(|playing| playing.line.as_ref());
    let release_old = old_line.is_some_and(|(file, at)| Some((file.as_str(), *at)) != key);
    let vacant = cutscenes.playing.is_none() || release_old;
    let mut try_cut = false;
    let mut stage_new_line = false;
    if time.is_some() {
        if let Some((file, at, line, _)) = current {
            let new_line = shown_line.as_ref().map(|(file, at)| (file.as_str(), *at)) != key;
            if new_line {
                remember_line(&mut shown_line, file, at);
            }
            let staged = dialogue.stages_line() && vacant;
            try_cut = staged
                && line.cut.is_some()
                && line.skip.unwrap_or(0) == 0
                && started.as_ref().map(|(file, at)| (file.as_str(), *at)) != key;
            if try_cut {
                remember_line(&mut started, file, at);
            }
            stage_new_line = new_line && staged;
        } else {
            *started = None;
            *shown_line = None;
        }
    }
    if release_old || try_cut || stage_new_line {
        commands.queue(move |world: &mut World| {
            let mut later = CommandQueue::default();
            world.resource_scope(|world, mut dialogue: Mut<Dialogue>| {
                world.resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
                    if release_old && let Some(old) = cutscenes.playing.take() {
                        dialogue.set_camera_offset(old.offset);
                        release_line(world, &mut later, old, dialogue.participants_mut());
                    }
                    if try_cut || stage_new_line {
                        follow_with(
                            world,
                            &mut dialogue,
                            &mut cutscenes,
                            &mut later,
                            try_cut,
                            stage_new_line,
                        );
                    }
                });
            });
            later.apply(world);
        });
    }
}

fn remember_line(key: &mut Option<LineKey>, file: &str, at: u32) {
    if let Some((name, line)) = key {
        if name != file {
            file.clone_into(name);
        }
        *line = at;
    } else {
        *key = Some((file.to_owned(), at));
    }
}

fn position(world: &World, id: u32) -> Option<paragon_core::math::Vec3> {
    let entity = world.resource::<Objects>().entity(id)?;
    world.get::<Place>(entity).map(|place| place.position)
}

fn follow_with(
    world: &mut World,
    dialogue: &mut Dialogue,
    cutscenes: &mut Cutscenes,
    later: &mut CommandQueue,
    try_cut: bool,
    stage_new_line: bool,
) {
    let now = world.resource::<Time>().elapsed_secs();
    let Some((file, at, line, owner)) = dialogue.current_line_ref() else {
        return;
    };
    let speaker_tag = line.speaker.as_deref().unwrap_or_default();
    let speaker = paragon_core::conversation::tags::speaker_of(seam::rules(world), owner, speaker_tag);
    let mut line_cut = None;
    if try_cut {
        let install = world.resource::<crate::world::level::Install>();
        let key = (file.to_owned(), at);
        // `GetLineCutResRef` (0x007EFD80): the .cut a CUTR names; "" for a cut of another kind.
        let cut_name = match &line.cut {
            Some(Cut::Named(Some(name))) => name.as_str(),
            _ => "",
        };
        let stage_name = line.stage_name.as_deref().unwrap_or_default();
        let at_speaker = line.stage_at_current_location.unwrap_or(0) != 0;
        let cut = if matches!(line.cut, Some(Cut::InLine)) {
            install
                .0
                .read(&format!("{file}.dlg"))
                .map_err(|e| e.to_string())
                .and_then(|b| read_line_cut(&b, at))
        } else {
            let stem = cut_name.strip_suffix(".cut").unwrap_or(cut_name);
            read_cut(&install.0, stem)
        };
        match cut {
            Ok(cut) => {
                // The party leader (+0x1E8): the stage's nearest entry is measured from it, and a stage at the
                // speaker's place faces it (SetStageByTag 0x007D2AA0).
                let leader = paragon_core::game::party::membership::leader(world.resource::<PartyData>());
                let hero = position(world, leader).unwrap_or_default().glam();
                let speaker_place = position(world, speaker).map(ToGlam::glam);
                // `GameModeDialog::ShowLine`'s CALL to `SetStageByTag` (0x0068E584).
                let set_stage = set_stage_by_tag(
                    &cut.stage,
                    stage_name,
                    at_speaker,
                    world.resource::<crate::world::level::AreaToShow>().0.as_ref(),
                    hero,
                    speaker_place,
                );
                // The player's constructor leaves the identity where the stage was not set (0x007E27A7).
                let stage = set_stage.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
                let name = if cut_name.is_empty() {
                    format!("{file} line {at}")
                } else {
                    cut_name.to_owned()
                };
                info!(
                    "line cut {name} for {file} line {at}: {:.1} s, {} actors, stage {:?}",
                    cut.run_time,
                    cut.actors.len(),
                    stage.0
                );
                let mut playing = Playing::of_line(name, cut, stage, Some(key.clone()), at_speaker);
                playing.incoming = dialogue.camera_offset();
                playing.offset = playing.incoming;
                playing.no_voice = line.no_vo_in_game.unwrap_or(0) != 0;
                dialogue.cut_line_shown(&key.0, at, playing.line_length());
                if !playing.has_voice_action() {
                    dialogue.cut_is_silent(&key.0, at, now);
                }
                // The cut's .stg is bound only where SetStageByTag succeeded (0x007D2BBC, the find and the store to
                // +0xC0 after the success path's SetStage); each of its false returns leaves +0xC0 null.
                if set_stage.is_some() {
                    let file = playing.cut.stage.to_ascii_lowercase();
                    let file = file.strip_suffix(".stg").unwrap_or(&file);
                    playing.stage_file = install
                        .0
                        .read(&format!("{file}.stg"))
                        .map_err(|e| e.to_string())
                        .and_then(|b| paragon_formats::stage::Stage::parse(&b).map_err(|e| e.to_string()))
                        .inspect_err(|e| warn!("line cut: stage {file}.stg: {e}"))
                        .ok();
                }
                line_cut = Some(LineCut {
                    playing,
                    owner,
                    at_speaker,
                    speaker,
                    drawn: world
                        .run_system_cached(|drawings: Drawings| drawings.places())
                        .expect("drawings only queries components"),
                });
            }
            Err(e) => warn!("line cut of {file} line {at}: {e}"),
        }
    }
    if let Some(LineCut {
        mut playing,
        owner,
        at_speaker,
        speaker,
        drawn,
    }) = line_cut
    {
        // MakeLineCutscene (0x007F0960): only a cut that was built (the null test at 0x007F0AFE returns before it) and
        // is staged at the current location (0x007F0B5C) lets go of every participant but the line's speaker and the
        // conversation's player (its +0x30, set by the start line, read at 0x007F0C15; not the leader of now), before
        // its own are bound; a cut that won't load releases no one.
        let released = dialogue.make_line_cutscene(at_speaker, speaker); // CALL 0x007F0C29
        if !released.is_empty() {
            seam::with_scripts(world, |state, install, cache, talks| {
                release_effects(state, &mut Installed { install, cache, talks }, &released);
            });
        }
        let owner_tag = [("OWNER".to_owned(), owner)];
        let ids = world.entity_allocator().build_remote_allocator();
        seam::with_scripts(world, |state, install, cache, talks| {
            let mut scripts = Installed { install, cache, talks };
            bind(
                later,
                &ids,
                &mut playing,
                state,
                &mut scripts,
                &owner_tag,
                &drawn,
                dialogue.participants_mut(),
            );
        });
        // `ShowLine` has the box walkers are kept out of set from the stage as the cut starts
        // (`CutscenePlayer::GetStageBounds` 0x007D2CA0 into +0x2D0/+0x2E0, 0x0068E5B9): its places' and cameras' points
        // turned by the stage's heading and moved to its place, widened by a metre. A stage with no file leaves the box
        // as it was.
        if let Some(file) = &playing.stage_file {
            let points: Vec<paragon_core::math::Vec3> = file
                .places
                .iter()
                .map(|p| p.position)
                .chain(file.cameras.iter().map(|c| c.position))
                .map(paragon_core::math::Vec3::from_array)
                .collect();
            let (at, turn) = playing.stage();
            let turn = paragon_core::math::Quat {
                x: turn.x,
                y: turn.y,
                z: turn.z,
                w: turn.w,
            };
            world.resource_mut::<ConversationState>().keep_out.from_stage(
                paragon_core::conversation::cutscene::actor_list::stage_bounds(&points, at.core(), turn),
            );
        }
        cutscenes.playing = Some(playing);
    }
    // A line with no cut (or one that would not load, which MakeLineCutscene answers as none): ShowLine's other branch
    // (0x0068E250) adds the line's speaker and the camera partner (GetCameraPartner 0x0068D270), then removes the
    // marked participants and releases all the rest (0x007F12E0, 0x007F0870). The ones it adds are frozen from then.
    if stage_new_line && cutscenes.playing.is_none() {
        let partner = paragon_core::game_modes::staging::partner_is(
            paragon_core::game::party::selection::controlled(world.resource::<PartyData>()),
            owner,
            world.resource::<WorldState>().hero(),
            paragon_core::scripting::value::OBJECT_INVALID,
        );
        // The box walkers are kept out of: the speaker's place and the camera partner's, widened by a metre (`ShowLine`
        // 0x0068E250, 0x0068E9C0-0x0068EA77: set where the speaker is there, and the partner).
        if let (Some(speaker), Some(partner)) = (position(world, speaker), position(world, partner)) {
            world
                .resource_mut::<ConversationState>()
                .keep_out
                .around(speaker, partner);
        }
        if let Some(participants) = dialogue.participants_mut() {
            for id in [speaker, partner] {
                participants.add_participant(id);
                if let Some(entity) = world.resource::<Objects>().entity(id)
                    && let Ok(mut entity) = world.get_entity_mut(entity)
                    && !entity.contains::<Frozen>()
                {
                    entity.insert(Frozen);
                }
            }
            let (mut released, erased) = participants.remove_marked();
            released.extend(participants.release_all(false));
            if !released.is_empty() {
                seam::with_scripts(world, |state, install, cache, talks| {
                    release_effects(state, &mut Installed { install, cache, talks }, &released);
                });
            }
            for id in erased {
                if let Some(entity) = world.resource::<Objects>().entity(id)
                    && let Ok(mut entity) = world.get_entity_mut(entity)
                {
                    entity.remove::<Frozen>();
                }
            }
        }
    }
}

/// A line's cut once it has finished (`CutscenePlayer::IsFinished` 0x007CD290: ended, and for a PlayUntilVo cut with no
/// line still speaking): `GameModeDialog::Update` (0x0068DDD0) offers the replies at once where the line's timer has
/// not (0x0068DE8E) and takes a lone empty continue by itself when no "(Continue.)" is shown (0x0068DED1)
/// (`Dialogue::cut_finished`). Then the conversation's replies are held while the line's cut has them not yet offered.
/// Offering the replies can execute their NSS conditions.
pub(crate) fn hold_replies(
    mut commands: Commands,
    time: Option<Res<Time>>,
    cutscenes: Option<Res<Cutscenes>>,
    dialogue: Option<Res<Dialogue>>,
    held: Option<ResMut<RepliesHeld>>,
) {
    let (Some(time), Some(cutscenes), Some(dialogue)) = (time, cutscenes, dialogue) else {
        return;
    };
    let speaking = dialogue.mode.voice_speaking(time.elapsed_secs());
    if cutscenes
        .playing
        .as_ref()
        .is_some_and(|playing| playing.line.is_some() && !playing.continued && playing.finished(speaking))
    {
        commands.queue(offer_cut_replies);
    } else if let Some(mut held) = held
        && held.0 != dialogue.mode.cut_holds_replies()
    {
        held.0 = dialogue.mode.cut_holds_replies();
    }
}

fn offer_cut_replies(world: &mut World) {
    world.resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
        world.resource_scope(|world, mut dialogue: Mut<Dialogue>| {
            if let Some(playing) = cutscenes.playing.as_mut() {
                playing.continued = true;
                dialogue.cut_finished(world, playing.shows_continue());
            }
        });
    });
    let hold = world.resource::<Dialogue>().mode.cut_holds_replies();
    if let Some(mut held) = world.get_resource_mut::<RepliesHeld>()
        && held.0 != hold
    {
        held.0 = hold;
    }
}
