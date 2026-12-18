//! The cutscene of a conversation's line: the line followed, its replies held.

use crate::conversation::cutscene::binding::{Drawings, bind};
use crate::conversation::cutscene::loading::{read_cut, read_line_cut, release_line};
use crate::conversation::cutscene::stage::set_stage_by_tag;
use crate::conversation::cutscene::{Cutscenes, FollowedLine, Playing};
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
    FailedCut,
    Speakers {
        released: Vec<Released>,
        erased: Vec<u32>,
    },
}

#[derive(bevy::ecs::system::SystemParam)]
pub(in crate::conversation) struct Follow<'w> {
    followed: ResMut<'w, FollowedLine>,
    dialogue: Res<'w, Dialogue>,
    cutscenes: Res<'w, Cutscenes>,
    _ready: (
        Res<'w, Objects>,
        Res<'w, Install>,
        Res<'w, ScriptCache>,
        Res<'w, AreaToShow>,
    ),
}

impl Follow<'_> {
    fn queue(mut self, mut commands: Commands, after_choice: bool) {
        // MarkFinished (0x0068D810) only flags the end. Leave (0x006910D0)
        // tears down the last shot before the next conversation.
        if !self.dialogue.is_playing() && self.dialogue.mode.holds_conversation() {
            return;
        }
        let current = self.dialogue.mode.presentation();
        let old = self.cutscenes.playing.as_ref();
        let release = old.and_then(|p| p.line).is_some_and(|line| Some(line) != current);
        let stage = current.is_some()
            && self.followed.0 != current
            && (old.is_none() || release)
            && self.dialogue.stages_line();
        if stage || current.is_none() {
            self.followed.set_if_neq(FollowedLine(current));
        }
        if release || stage {
            commands.queue(move |world: &mut World| {
                apply_follow(world, release, stage);
                if after_choice && world.resource::<Cutscenes>().playing.is_some() {
                    step_after_choice(world);
                }
            });
        }
    }
}

fn apply_follow(world: &mut World, release_old: bool, stage: bool) {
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
    if stage {
        follow_with(world, &mut later);
        later.apply(world);
    }
}

/// A conversation line's cut: started as its line is shown, let go as the conversation goes on to another line or ends;
/// the replies held until its timer (`GameModeDialog::Update` 0x0068DDD0 offers them once the cut is finished).
/// Only a line change needs the legacy bind/release operations and their script callbacks.
pub(super) fn follow_dialogue(commands: Commands, frame: Option<Follow>) {
    if let Some(frame) = frame {
        frame.queue(commands, false);
    }
}

/// Resolve a choice's new presentation before the ordinary voice pass consumes its work.
pub(in crate::conversation) fn follow_dialogue_after_choice(commands: Commands, frame: Option<Follow>) {
    if let Some(frame) = frame {
        frame.queue(commands, true);
    }
}

/// A cut bound after the scheduled step still needs its initial pose before PostUpdate renders.
fn step_after_choice(world: &mut World) {
    // Redress any actor whose `cut_worn` changed and spawn any new cutscene figures before `prepare` runs.
    let _ = world.run_system_cached(crate::world::level::redraw::redraw_worn);
    let _ = world.run_system_cached(crate::world::level::figures::draw_figures);
    let _ = world.run_system_cached(crate::world::level::redraw::redraw_hero);
    let _ = world.run_system_cached(crate::scripting::performer::combat_moves::bound_to_cut);
    let _ = world.run_system_cached(crate::conversation::cutscene::loading::prepare);
    let _ = world.run_system_cached(crate::conversation::cutscene::frame_update::update);
    let _ = world.run_system_cached(crate::conversation::cutscene::actor_drives::drive_links);
    let _ = world.run_system_cached(crate::conversation::cutscene::actor_drives::drive_weapons);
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

fn follow_with(world: &mut World, later: &mut CommandQueue) {
    let Some(speaker) = world.resource::<Dialogue>().speaker() else {
        return;
    };
    match world
        .run_system_cached_with(stage_line, speaker)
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
        Some(StagedLine::FailedCut) => {
            crate::conversation::mode_host::with_dialogue_mode(world, |mode, world| {
                crate::conversation::dialogue::rules_host::talk(world, |talk| mode.line_cut_failed(talk));
            });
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
    In(speaker): In<u32>,
    mut dialogue: ResMut<Dialogue>,
    context: StageContext,
    mut state: ResMut<ConversationState>,
    mut commands: Commands,
) -> Option<StagedLine> {
    let (file, at, line, owner) = dialogue.current_line_ref()?;
    let install = &context.install.0;
    if dialogue.mode.plays_cut() {
        let key = dialogue.mode.presentation()?;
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
                let mut playing = Playing::of_line(name, cut, stage, Some(key), at_speaker);
                playing.incoming = dialogue.camera_offset();
                playing.offset = playing.incoming;
                playing.no_voice = line.no_vo_in_game.unwrap_or(0) != 0;
                dialogue.mode.resolve_line_cut(playing.line_length());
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
            }
        }
    }
    // A line with no cut (or one that would not load, which MakeLineCutscene answers as none): ShowLine's other branch
    // (0x0068E250) adds the line's speaker and the camera partner (GetCameraPartner 0x0068D270), then removes the
    // marked participants and releases all the rest (0x007F12E0, 0x007F0870). The ones it adds are frozen from then.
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
    if dialogue.mode.plays_cut() {
        // The failed load still owns its pending line. Core stages its participants and
        // delivers the speaker's module event together, before the ordinary voice pass.
        return Some(StagedLine::FailedCut);
    }
    let participants = dialogue.participants_mut()?;
    for id in std::iter::once(speaker).chain((partner != speaker).then_some(partner)) {
        participants.add_participant(id, None);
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
