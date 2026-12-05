//! The cutscene of a conversation's line: the line followed, its replies held.

use crate::conversation::cutscene::binding::{bind, release};
use crate::conversation::cutscene::loading::read_cut;
use crate::conversation::cutscene::stage::set_stage_by_tag;
use crate::conversation::cutscene::{Cutscenes, LineKey, Playing};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use daolib_sys::Cutscene;
use paragon_core::conversation::participants::{admit, erase, release_effects};
use paragon_formats::conversation::Cut;

/// A conversation line's cut: started as its line is shown, let go as the conversation goes on to
/// another line or ends; the replies held until its timer (`GameModeDialog::Update` 0x0068DDD0 offers them once the cut is
/// finished).
pub(super) fn follow_dialogue(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    time: Res<Time>,
    mut dialogue: ResMut<crate::conversation::dialogue::open_conversation::Dialogue>,
    mut world: ResMut<ScriptWorld>,
    mut cutscenes: ResMut<Cutscenes>,
    shown: Res<crate::world::level::AreaToShow>,
    creatures: Query<(Entity, &ScriptObject, &Transform)>,
    objects: crate::scripting::Objects,
    mut started: Local<Option<LineKey>>,
    mut shown_line: Local<Option<LineKey>>,
) {
    let current = dialogue.current_line();
    let key = current.as_ref().map(|(file, at, ..)| (file.clone(), *at));
    if cutscenes
        .playing
        .as_ref()
        .is_some_and(|p| p.line.is_some() && p.line != key)
        && let Some(old) = cutscenes.playing.take()
    {
        dialogue.set_camera_offset(old.offset);
        release(&mut commands, old, &mut world.0, dialogue.participants_mut(), None);
    }
    if key.is_none() {
        *started = None;
        *shown_line = None;
    }
    let new_line = key.is_some() && *shown_line != key;
    *shown_line = key.clone();
    // A Skip line's cut never plays (PlayLine passes it over first, 0x007F20E5), nor does a slideshow's line stage anything, cut
    // or none (`ShowLine` 0x0068E476, core's `Playing::stages_line`).
    let staged = dialogue.stages_line();
    if let Some((ref file, at, ref line, owner)) = current
        && staged
        && line.cut.is_some()
        && line.skip.unwrap_or(0) == 0
        && cutscenes.playing.is_none()
        && started.as_ref() != key.as_ref()
    {
        *started = key.clone();
        let speaker_tag = line.speaker.as_deref().unwrap_or_default();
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
                .and_then(|b| Cutscene::of_line(&b, at))
        } else {
            let stem = cut_name.strip_suffix(".cut").unwrap_or(cut_name);
            read_cut(&install.0, stem)
        };
        match cut {
            Ok(cut) => {
                let place = |id: u32| world.0.get(id).map(|o| o.position.glam());
                // The party leader (+0x1E8): the stage's nearest entry is measured from it, and a stage at the speaker's place faces it
                // (SetStageByTag 0x007D2AA0).
                let hero = place(paragon_core::game::party::membership::leader(&world.0)).unwrap_or(Vec3::ZERO);
                let speaker = place(paragon_core::conversation::tags::speaker_of(
                    &world.0,
                    owner,
                    speaker_tag,
                ));
                // `GameModeDialog::ShowLine`'s CALL to `SetStageByTag` (0x0068E584).
                let set_stage = set_stage_by_tag(stage_name, at_speaker, shown.0.as_ref(), hero, speaker);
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
                let mut playing = Playing::of_line(name, cut, stage, key, at_speaker);
                playing.incoming = dialogue.camera_offset();
                playing.offset = playing.incoming;
                playing.no_voice = line.no_vo_in_game.unwrap_or(0) != 0;
                dialogue.cut_line_shown(file, at, playing.line_length());
                if !playing.has_voice_action() {
                    dialogue.cut_is_silent(file, at, time.elapsed_secs());
                }
                // The cut's .stg is bound only where SetStageByTag succeeded (0x007D2BBC, the find and the store to +0xC0 after
                // the success path's SetStage); each of its false returns leaves +0xC0 null.
                if set_stage.is_some() && !playing.cut.stage.is_empty() {
                    let file = playing.cut.stage.to_ascii_lowercase();
                    let file = file.strip_suffix(".stg").unwrap_or(&file);
                    playing.stage_file = install
                        .0
                        .read(&format!("{file}.stg"))
                        .and_then(|b| daolib_sys::Stage::parse(&b))
                        .inspect_err(|e| warn!("line cut: stage {file}.stg: {e}"))
                        .ok();
                }
                // MakeLineCutscene (0x007F0960): only a cut that was built (the null test at 0x007F0AFE returns before it)
                // and is staged at the current location (0x007F0B5C) lets go of every participant but the line's speaker and
                // the conversation's player (its +0x30, set by the start line, read at 0x007F0C15; not the leader of now), before
                // its own are bound; a cut that won't load releases no one.
                let speaker = paragon_core::conversation::tags::speaker_of(&world.0, owner, speaker_tag);
                let released = dialogue.make_line_cutscene(at_speaker, speaker); // CALL 0x007F0C29
                if !released.is_empty() {
                    let mut scripts = crate::conversation::dialogue::rules_host::Installed {
                        install: &install.0,
                        cache: &mut cache,
                        talks: talks.as_deref(),
                    };
                    release_effects(&mut world.0, &mut scripts, &released);
                }
                let owner_tag = [("OWNER".to_owned(), owner)];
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
                    &owner_tag,
                    &creatures,
                    &objects,
                    dialogue.participants_mut(),
                );
                // `ShowLine` has the box walkers are kept out of set from the stage as the cut starts (`CutscenePlayer::GetStageBounds`
                // 0x007D2CA0 into +0x2D0/+0x2E0, 0x0068E5B9): its places' and cameras' points turned by the stage's heading and moved
                // to its place, widened by a metre. A stage with no file leaves the box as it was.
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
                    world
                        .0
                        .keep_out
                        .from_stage(paragon_core::conversation::cutscene::actor_list::stage_bounds(
                            &points,
                            at.core(),
                            turn,
                        ));
                }
                cutscenes.playing = Some(playing);
            }
            Err(e) => warn!("line cut of {file} line {at}: {e}"),
        }
    }
    // A line with no cut (or one that would not load, which MakeLineCutscene answers as none): ShowLine's other branch
    // (0x0068E250) adds the line's speaker and the camera partner (GetCameraPartner 0x0068D270), then removes the marked
    // participants and releases all the rest (0x007F12E0, 0x007F0870). The ones it adds are frozen from then.
    if new_line
        && staged
        && cutscenes.playing.is_none()
        && let Some((_, _, line, owner)) = &current
    {
        let speaker =
            paragon_core::conversation::tags::speaker_of(&world.0, *owner, line.speaker.as_deref().unwrap_or_default());
        let partner = paragon_core::game_modes::staging::partner_is(
            paragon_core::game::party::selection::controlled(&world.0),
            *owner,
            world.0.hero(),
            paragon_core::scripting::value::OBJECT_INVALID,
        );
        // The box walkers are kept out of: the speaker's place and the camera partner's, widened by a metre (`ShowLine` 0x0068E250,
        // 0x0068E9C0-0x0068EA77: set where the speaker is there, and the partner).
        if let (Some(speaker), Some(partner)) = (world.0.get(speaker), world.0.get(partner)) {
            let (speaker, partner) = (speaker.position, partner.position);
            world.0.keep_out.around(speaker, partner);
        }
        if let Some(participants) = dialogue.participants_mut() {
            admit(&mut world.0, participants, speaker);
            admit(&mut world.0, participants, partner);
            let (mut released, erased) = participants.remove_marked();
            released.extend(participants.release_all(false));
            let mut scripts = crate::conversation::dialogue::rules_host::Installed {
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
            };
            release_effects(&mut world.0, &mut scripts, &released);
            erase(&mut world.0, &erased);
        }
    }
}

/// A line's cut once it has finished (`CutscenePlayer::IsFinished` 0x007CD290: ended, and for a PlayUntilVo cut with no line
/// still speaking): `GameModeDialog::Update` (0x0068DDD0) offers the replies at once where the line's timer has not (0x0068DE8E)
/// and takes a lone empty continue by itself when no "(Continue.)" is shown (0x0068DED1) (`Dialogue::cut_finished`). Then the
/// conversation's replies are held while the line's cut has them not yet offered.
pub(crate) fn hold_replies(
    time: Res<Time>,
    mut cutscenes: ResMut<Cutscenes>,
    mut held: ResMut<crate::conversation::dialogue::open_conversation::RepliesHeld>,
    mut dialogue: ResMut<crate::conversation::dialogue::open_conversation::Dialogue>,
    mut offer: crate::conversation::dialogue::open_conversation::ReplyWorld,
) {
    let speaking = dialogue.voice_speaking(time.elapsed_secs());
    if let Some(playing) = cutscenes.playing.as_mut()
        && playing.line.is_some()
        && playing.finished(speaking)
        && !playing.continued
    {
        playing.continued = true;
        dialogue.cut_finished(&mut offer, playing.shows_continue());
    }
    let hold = dialogue.cut_holds_replies();
    if held.0 != hold {
        held.0 = hold;
    }
}
