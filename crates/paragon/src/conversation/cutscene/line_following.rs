//! The cutscene of a conversation's line: the line followed, its replies held.

use crate::conversation::cutscene::binding::{Drawings, bind, release};
use crate::conversation::cutscene::loading::{read_cut, read_line_cut};
use crate::conversation::cutscene::stage::set_stage_by_tag;
use crate::conversation::cutscene::{Cutscenes, LineKey, Playing};
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::rules_host::Installed;
use crate::scripting::{ScriptCache, rules as seam};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::conversation::participants::{admit, erase, release_effects};
use paragon_core::conversation::state::ConversationState;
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
/// Exclusive: the release, the bind and the participants' changes are rules over the whole world (they run scripts);
/// the app's writes are queued beside them and applied after, in the order made.
pub(super) fn follow_dialogue(
    world: &mut World,
    mut started: Local<Option<LineKey>>,
    mut shown_line: Local<Option<LineKey>>,
) {
    if !seam::has_rules(world)
        || !world.contains_resource::<crate::world::level::Install>()
        || !world.contains_resource::<ScriptCache>()
        || !world.contains_resource::<crate::world::level::AreaToShow>()
    {
        return;
    }
    let mut later = CommandQueue::default();
    world.try_resource_scope(|world, mut dialogue: Mut<Dialogue>| {
        world.try_resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
            follow_with(
                world,
                &mut started,
                &mut shown_line,
                &mut dialogue,
                &mut cutscenes,
                &mut later,
            );
        });
    });
    later.apply(world);
}

/// [`follow_dialogue`] with the dialogue and the cutscenes held out of the world.
fn follow_with(
    world: &mut World,
    started: &mut Option<LineKey>,
    shown_line: &mut Option<LineKey>,
    dialogue: &mut Mut<Dialogue>,
    cutscenes: &mut Mut<Cutscenes>,
    later: &mut CommandQueue,
) {
    let key = dialogue.current_line_ref().map(|(file, at, ..)| (file, at));
    if cutscenes.playing.as_ref().is_some_and(|p| {
        p.line
            .as_ref()
            .is_some_and(|(file, at)| Some((file.as_str(), *at)) != key)
    }) && let Some(old) = cutscenes.playing.take()
    {
        dialogue.set_camera_offset(old.offset);
        release(later, old, seam::rules_mut(world), dialogue.participants_mut(), None);
    }
    let Some(now) = world.get_resource::<Time>().map(Time::elapsed_secs) else {
        return;
    };
    let Some((file, at, line, owner)) = dialogue.current_line_ref() else {
        *started = None;
        *shown_line = None;
        return;
    };
    let new_line = shown_line.as_ref().map(|(file, at)| (file.as_str(), *at)) != Some((file, at));
    if new_line {
        *shown_line = Some((file.to_owned(), at));
    }
    // A Skip line's cut never plays (PlayLine passes it over first, 0x007F20E5), nor does a slideshow's line stage
    // anything, cut or none (`ShowLine` 0x0068E476, core's `Playing::stages_line`).
    let staged = dialogue.stages_line();
    let try_cut = staged
        && line.cut.is_some()
        && line.skip.unwrap_or(0) == 0
        && cutscenes.playing.is_none()
        && started.as_ref().map(|(file, at)| (file.as_str(), *at)) != Some((file, at));
    let stage_new_line = new_line && staged && cutscenes.playing.is_none();
    if !(try_cut || stage_new_line) {
        return;
    }
    let speaker_tag = line.speaker.as_deref().unwrap_or_default();
    let rules = seam::rules(world);
    let speaker = paragon_core::conversation::tags::speaker_of(rules, owner, speaker_tag);
    let mut line_cut = None;
    if try_cut {
        let install = world.resource::<crate::world::level::Install>();
        let key = started.insert((file.to_owned(), at));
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
                let place = |id: u32| rules.place(id).map(|o| o.position.glam());
                // The party leader (+0x1E8): the stage's nearest entry is measured from it, and a stage at the
                // speaker's place faces it (SetStageByTag 0x007D2AA0).
                let hero =
                    place(paragon_core::game::party::membership::leader(rules.party_state())).unwrap_or(Vec3::ZERO);
                let speaker_place = place(speaker);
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
        let state = seam::rules(world);
        let partner = paragon_core::game_modes::staging::partner_is(
            paragon_core::game::party::selection::controlled(state.party_state()),
            owner,
            state.hero(),
            paragon_core::scripting::value::OBJECT_INVALID,
        );
        // The box walkers are kept out of: the speaker's place and the camera partner's, widened by a metre (`ShowLine`
        // 0x0068E250, 0x0068E9C0-0x0068EA77: set where the speaker is there, and the partner).
        if let (Some(speaker), Some(partner)) = (state.place(speaker), state.place(partner)) {
            let (speaker, partner) = (speaker.position, partner.position);
            world
                .resource_mut::<ConversationState>()
                .keep_out
                .around(speaker, partner);
        }
        if let Some(participants) = dialogue.participants_mut() {
            let state = seam::rules_mut(world);
            admit(state, participants, speaker);
            admit(state, participants, partner);
            let (mut released, erased) = participants.remove_marked();
            released.extend(participants.release_all(false));
            seam::with_scripts(world, |state, install, cache, talks| {
                release_effects(state, &mut Installed { install, cache, talks }, &released);
                erase(state, &erased);
            });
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
