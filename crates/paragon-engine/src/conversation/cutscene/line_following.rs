//! The cutscene of a conversation's line: the line followed, its replies held.

use crate::conversation::cutscene::binding::{Drawings, bind};
use crate::conversation::cutscene::loading::{read_cut, read_line_cut, release_line};
use crate::conversation::cutscene::stage::set_stage_by_tag;
use crate::conversation::cutscene::{Cutscenes, FollowedLine, LineKey, Playing};
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::rules_host::Installed;
use crate::scripting::{ScriptCache, rules as seam};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use crate::world::level::{AreaToShow, Install};
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::conversation::dialog_participant::Frozen;
use paragon_core::conversation::participants::{Participants, Released, release_effects};
use paragon_core::conversation::state::ConversationState;
use paragon_core::game::party::PartyData;
use paragon_core::world::ActiveHero;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;
use paragon_formats::conversation::Cut;

/// A line's cut made ready to bind, and what its making read of the rules.
enum StagedLine {
    Cut {
        playing: Box<Playing>,
        owner: u32,
        released: Vec<Released>,
        drawn: bevy::platform::collections::HashMap<u32, (Entity, Transform)>,
    },
    Speakers {
        released: Vec<Released>,
        erased: Vec<u32>,
    },
}

#[derive(Clone, Copy)]
struct StageLine {
    speaker: u32,
    try_cut: bool,
    stage_speakers: bool,
}

fn plan_follow(
    followed: &mut FollowedLine,
    dialogue: &Dialogue,
    cutscenes: &Cutscenes,
    has_time: bool,
) -> (bool, bool, bool) {
    let current = dialogue.current_line_ref();
    let key = current.map(|(file, at, ..)| (file, at));
    let old_line = cutscenes.playing.as_ref().and_then(|playing| playing.line.as_ref());
    let release_old = old_line.is_some_and(|(file, at)| Some((file.as_str(), *at)) != key);
    let vacant = cutscenes.playing.is_none() || release_old;
    let mut try_cut = false;
    let mut stage_new_line = false;
    if has_time {
        if let Some((file, at, line, _)) = current {
            let new_line = followed.shown_line.as_ref().map(|(file, at)| (file.as_str(), *at)) != key;
            if new_line {
                remember_line(&mut followed.shown_line, file, at);
                followed.failed_line = None;
            }
            let staged = dialogue.stages_line() && vacant;
            try_cut = staged
                && line.cut.is_some()
                && line.skip.unwrap_or(0) == 0
                && followed.started.as_ref().map(|(file, at)| (file.as_str(), *at)) != key;
            if try_cut {
                remember_line(&mut followed.started, file, at);
            }
            stage_new_line = new_line && staged;
        } else {
            followed.started = None;
            followed.shown_line = None;
            followed.failed_line = None;
        }
    }
    (release_old, try_cut, stage_new_line)
}

fn apply_follow(world: &mut World, release_old: bool, try_cut: bool, stage_new_line: bool) {
    let mut later = CommandQueue::default();
    if release_old && let Some(old) = world.resource_mut::<Cutscenes>().playing.take() {
        world.resource_mut::<Dialogue>().set_camera_offset(old.offset);
        let mut participants = take_participants(world);
        release_line(world, &mut later, old, participants.as_mut());
        restore_participants(world, participants);
        // Flush the previous line cut's teardown (including restored placeable transforms) before
        // `follow_with` snapshots `drawings.places()` for the next line's `bound_at` records.
        later.apply(world);
    }
    if try_cut || stage_new_line {
        follow_with(world, &mut later, try_cut, stage_new_line);
        later.apply(world);
    }
}

/// A conversation line's cut: started as its line is shown, let go as the conversation goes on to another line or ends;
/// the replies held until its timer (`GameModeDialog::Update` 0x0068DDD0 offers them once the cut is finished).
/// Only a line change needs the legacy bind/release operations and their script callbacks.
pub(super) fn follow_dialogue(
    mut commands: Commands,
    mut followed: Option<ResMut<FollowedLine>>,
    mut fallback: Local<FollowedLine>,
    ready: Option<(Res<Objects>, Res<Install>, Res<ScriptCache>, Res<AreaToShow>)>,
    dialogue: Option<Res<Dialogue>>,
    cutscenes: Option<Res<Cutscenes>>,
    time: Option<Res<Time>>,
) {
    let (Some(_), Some(dialogue), Some(cutscenes)) = (ready, dialogue, cutscenes) else {
        return;
    };
    let tracker: &mut FollowedLine = followed.as_deref_mut().unwrap_or(&mut *fallback);
    let (release_old, try_cut, stage_new_line) = plan_follow(tracker, &dialogue, &cutscenes, time.is_some());
    if release_old || try_cut || stage_new_line {
        commands.queue(move |world: &mut World| {
            apply_follow(world, release_old, try_cut, stage_new_line);
        });
    }
}

/// When `DialogueUpdate` (`choose`) advances to a new line in the same frame, bind, redress, prepare, and step its
/// cutscene immediately before `PostUpdate` renders so the player never sees a one-frame jump or fallback camera.
pub(super) fn follow_dialogue_after_choice(
    mut commands: Commands,
    followed: Option<ResMut<FollowedLine>>,
    ready: Option<(Res<Objects>, Res<Install>, Res<ScriptCache>, Res<AreaToShow>)>,
    dialogue: Option<Res<Dialogue>>,
    cutscenes: Option<Res<Cutscenes>>,
    time: Option<Res<Time>>,
) {
    let (Some(_), Some(dialogue), Some(cutscenes), Some(mut followed)) = (ready, dialogue, cutscenes, followed) else {
        return;
    };
    let (release_old, try_cut, stage_new_line) = plan_follow(&mut followed, &dialogue, &cutscenes, time.is_some());
    if !(release_old || try_cut || stage_new_line) {
        return;
    }
    commands.queue(move |world: &mut World| {
        apply_follow(world, release_old, try_cut, stage_new_line);
        if world.resource::<Cutscenes>().playing.is_none() {
            return;
        }
        // Redress any actor whose `cut_worn` changed and spawn any new cutscene figures before `prepare` runs.
        let _ = world.run_system_cached(crate::world::level::redraw::redraw_worn);
        let _ = world.run_system_cached(crate::world::level::figures::draw_figures);
        let _ = world.run_system_cached(crate::world::level::redraw::redraw_hero);
        let _ = world.run_system_cached(crate::scripting::performer::combat_moves::bound_to_cut);
        let _ = world.run_system_cached(crate::conversation::cutscene::loading::prepare);
        let _ = world.run_system_cached(crate::conversation::cutscene::frame_update::update);
        let _ = world.run_system_cached(crate::conversation::cutscene::actor_drives::drive_links);
        let _ = world.run_system_cached(crate::conversation::cutscene::actor_drives::drive_weapons);
    });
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

fn take_participants(world: &mut World) -> Option<Participants> {
    world.resource_mut::<Dialogue>().participants_mut().map(std::mem::take)
}

fn restore_participants(world: &mut World, participants: Option<Participants>) {
    if let Some(participants) = participants
        && let Some(slot) = world.resource_mut::<Dialogue>().participants_mut()
    {
        *slot = participants;
    }
}

fn follow_with(world: &mut World, later: &mut CommandQueue, try_cut: bool, stage_speakers: bool) {
    let Some((_, _, line, owner)) = world.resource::<Dialogue>().current_line_ref() else {
        return;
    };
    let tag = line.speaker.as_deref().unwrap_or_default();
    let speaker = paragon_core::conversation::tags::speaker_of(seam::rules(world), owner, tag);
    let line = StageLine {
        speaker,
        try_cut,
        stage_speakers,
    };
    match world
        .run_system_cached_with(stage_line, line)
        .expect("line staging resources")
    {
        Some(StagedLine::Cut {
            mut playing,
            owner,
            released,
            drawn,
        }) => {
            let mut participants = take_participants(world);
            let owner_tag = [("OWNER".to_owned(), owner)];
            let ids = world.entity_allocator().build_remote_allocator();
            seam::with_scripts(world, |state, install, cache, talks| {
                let mut scripts = Installed { install, cache, talks };
                if !released.is_empty() {
                    release_effects(state, &mut scripts, &released);
                }
                bind(
                    later,
                    &ids,
                    &mut playing,
                    state,
                    &mut scripts,
                    &owner_tag,
                    &drawn,
                    participants.as_mut(),
                );
            });
            restore_participants(world, participants);
            show_line_cut(&mut world.resource_mut::<ConversationState>(), &playing);
            world.resource_mut::<Cutscenes>().playing = Some(*playing);
        }
        Some(StagedLine::Speakers { released, erased }) => {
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
        None => {}
    }
}

fn stage_line(
    In(StageLine {
        speaker,
        try_cut,
        stage_speakers,
    }): In<StageLine>,
    mut dialogue: ResMut<Dialogue>,
    mut followed: Option<ResMut<FollowedLine>>,
    context: StageContext,
    mut state: ResMut<ConversationState>,
    mut commands: Commands,
) -> Option<StagedLine> {
    let (file, at, line, owner) = dialogue.current_line_ref()?;
    let now = context.time.elapsed_secs();
    let install = &context.install.0;
    if try_cut {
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
                .read(&format!("{file}.dlg"))
                .map_err(|e| e.to_string())
                .and_then(|b| read_line_cut(&b, at))
        } else {
            let stem = cut_name.strip_suffix(".cut").unwrap_or(cut_name);
            read_cut(install, stem)
        };
        match cut {
            Ok(cut) => {
                // The party leader (+0x1E8): the stage's nearest entry is measured from it, and a stage at the
                // speaker's place faces it (SetStageByTag 0x007D2AA0).
                let leader = paragon_core::game::party::membership::leader(&context.party);
                let hero = context.position(leader).unwrap_or_default().glam();
                let speaker_place = context.position(speaker).map(ToGlam::glam);
                // `GameModeDialog::ShowLine`'s CALL to `SetStageByTag` (0x0068E584).
                let set_stage = set_stage_by_tag(
                    &cut.stage,
                    stage_name,
                    at_speaker,
                    context.area.0.as_ref(),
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
                debug!(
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
                        .read(&format!("{file}.stg"))
                        .map_err(|e| e.to_string())
                        .and_then(|b| paragon_formats::stage::Stage::parse(&b).map_err(|e| e.to_string()))
                        .inspect_err(|e| warn!("line cut: stage {file}.stg: {e}"))
                        .ok();
                }
                // MakeLineCutscene releases the other participants only after the cut was made.
                let released = dialogue.make_line_cutscene(at_speaker, speaker);
                return Some(StagedLine::Cut {
                    playing: Box::new(playing),
                    owner,
                    released,
                    drawn: context.drawings.places(),
                });
            }
            Err(e) => {
                warn!("line cut of {file} line {at}: {e}");
                if let Some(followed) = followed.as_mut() {
                    followed.failed_line = Some(key);
                }
            }
        }
    }
    // A line with no cut (or one that would not load, which MakeLineCutscene answers as none): ShowLine's other branch
    // (0x0068E250) adds the line's speaker and the camera partner (GetCameraPartner 0x0068D270), then removes the
    // marked participants and releases all the rest (0x007F12E0, 0x007F0870). The ones it adds are frozen from then.
    if !stage_speakers {
        return None;
    }
    let partner = paragon_core::game_modes::staging::partner_is(
        paragon_core::game::party::selection::controlled(&context.party),
        owner,
        context.hero.0,
        paragon_core::scripting::value::OBJECT_INVALID,
    );
    // ShowLine keeps walkers out of the box around the speaker and the camera partner.
    if let (Some(speaker), Some(partner)) = (context.position(speaker), context.position(partner)) {
        state.keep_out.around(speaker, partner);
    }
    let participants = dialogue.participants_mut()?;
    for id in std::iter::once(speaker).chain((partner != speaker).then_some(partner)) {
        participants.add_participant(id);
        if let Some(entity) = context.objects.entity(id)
            && context.entities.get(entity).is_ok_and(|frozen| !frozen)
        {
            commands.entity(entity).try_insert(Frozen);
        }
    }
    let (mut released, erased) = participants.remove_marked();
    released.extend(participants.release_all(false));
    Some(StagedLine::Speakers { released, erased })
}

#[derive(bevy::ecs::system::SystemParam)]
struct StageContext<'w, 's> {
    time: Res<'w, Time>,
    install: Res<'w, Install>,
    area: Res<'w, AreaToShow>,
    party: Res<'w, PartyData>,
    hero: Res<'w, ActiveHero>,
    objects: Res<'w, Objects>,
    places: Query<'w, 's, &'static Place>,
    entities: Query<'w, 's, Has<Frozen>>,
    drawings: Drawings<'w, 's>,
}

impl StageContext<'_, '_> {
    fn position(&self, id: u32) -> Option<paragon_core::math::Vec3> {
        let entity = self.objects.entity(id)?;
        self.places.get(entity).ok().map(|place| place.position)
    }
}

/// The line cut's keep-out box covers the stage's transformed places and cameras.
fn show_line_cut(state: &mut ConversationState, playing: &Playing) {
    if let Some(file) = &playing.stage_file {
        let points: Vec<_> = file
            .places
            .iter()
            .map(|p| p.position)
            .chain(file.cameras.iter().map(|c| c.position))
            .map(paragon_core::math::Vec3::from_array)
            .collect();
        let (at, turn) = playing.stage();
        state
            .keep_out
            .from_stage(paragon_core::conversation::cutscene::actor_list::stage_bounds(
                &points,
                at.core(),
                turn.core(),
            ));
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
    cutscenes: Option<ResMut<Cutscenes>>,
    dialogue: Option<Res<Dialogue>>,
    held: Option<ResMut<RepliesHeld>>,
) {
    let (Some(time), Some(mut cutscenes), Some(dialogue)) = (time, cutscenes, dialogue) else {
        return;
    };
    let speaking = dialogue.mode.voice_speaking(time.elapsed_secs());
    if cutscenes
        .playing
        .as_ref()
        .is_some_and(|playing| playing.line.is_some() && !playing.continued && playing.finished(speaking))
    {
        let playing = cutscenes.playing.as_mut().expect("finished line cut");
        playing.continued = true;
        let shows_continue = playing.shows_continue();
        commands.queue(move |world: &mut World| offer_cut_replies(world, shows_continue));
    } else if let Some(mut held) = held
        && held.0 != dialogue.mode.cut_holds_replies()
    {
        held.0 = dialogue.mode.cut_holds_replies();
    }
}

fn offer_cut_replies(world: &mut World, shows_continue: bool) {
    let mut dialogue = std::mem::take(&mut *world.resource_mut::<Dialogue>());
    dialogue.cut_finished(world, shows_continue);
    *world.resource_mut::<Dialogue>() = dialogue;
    let hold = world.resource::<Dialogue>().mode.cut_holds_replies();
    if let Some(mut held) = world.get_resource_mut::<RepliesHeld>()
        && held.0 != hold
    {
        held.0 = hold;
    }
}
