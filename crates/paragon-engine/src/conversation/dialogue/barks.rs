//! Barks as the app plays them: core's bark manager (`paragon_core::conversation::ambient::AmbientDialogs`) run each
//! frame, and what it tells the host played: each line's voice, its text over the speaker, its gesture; each entry's
//! end.

use crate::audio::{Hush, Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::rules_host::talk;
use crate::conversation::dialogue::talks::{Talks, dialog_tags, voice_of};
use crate::scripting::rules as seam;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::conversation::ambient::{AmbientDialogs, BarkEvent, BarkSave};
use paragon_core::world::resources::BarkClears;

/// The bark manager, core's.
#[derive(Resource, Default)]
pub(crate) struct Barks(pub(crate) AmbientDialogs);

/// A bark's line on screen: the entity its voice and its text are kept by, one an entry.
#[derive(Component)]
pub(crate) struct Bark {
    owner: u32,
    speaker: u32,
    /// Raw talk-table text for Flash `FloatyLayer` (`CAmbientDialogManager::PlayLine` 0x006FE4A0), preserving HTML
    /// and designer tags while the fallback Bevy `Text` holds `plain_line`.
    raw_text: String,
    /// `PlayVoice` has answered for the line's voice, or none was asked: the text is shown (or not) only once it has
    /// (`PlayLine` 0x006FE4A0 tests `HasVoice` after the call).
    answered: bool,
}

/// What a bark's line does to its floaty, told to the floaty layer (ui/floaty.rs) as the exe's manager calls it:
/// `Show` a creature's line once `PlayVoice` has answered (`CAmbientDialogManager::PlayLine` 0x006FE4A0), with the
/// speaker's `HasVoice` after it; `Remove` at the line's end (`Update` 0x006FF570) and the entry's (`EndEntry`
/// 0x006FF020).
#[derive(Message, Clone, Debug)]
pub(crate) enum BarkText {
    Show {
        bark: Entity,
        speaker: u32,
        has_voice: bool,
        text: String,
    },
    Remove(Entity),
}

/// What the barks tell the audio and the performers: their voices, their gestures, written once their rules have run.
#[derive(Default)]
struct BarkOut {
    speak: Vec<Speak>,
    hush: Vec<Hush>,
    cancel: Vec<crate::audio::CancelFadeOut>,
    rows: Vec<paragon_core::animation::play::RowPlay>,
    text: Vec<BarkText>,
}

/// The bark manager's frame (`CAmbientDialogManager::Update` 0x006FF570, from the mode's base update, after the
/// dialogue's own): the clears the world asked for, then the entries run; and what it told the host, played. Its
/// seconds are the mode's (`GameMode::Update` 0x00694640 hands its own `dt` on at 0x00694640's call of the manager),
/// the frame clock's and not the world timer's: a line's 7 seconds do not stretch with the game's time scale.
/// Entries can advance into script conditions and actions, so run the core tick before drawing its events.
#[derive(SystemParam)]
pub(super) struct BarkFrame<'w> {
    _scripts: crate::scripting::rules::ScriptResources<'w>,
    _voices: Res<'w, Voices>,
    barks: Res<'w, Barks>,
    time: Res<'w, Time<crate::frame::Frame>>,
    clears: Option<Res<'w, BarkClears>>,
    clock: Option<Res<'w, paragon_core::world::state::timer::WorldClock>>,
    controller: Option<Res<'w, paragon_core::game_modes::game_mode_controller::GameModeController>>,
}

pub(super) fn bark_on(
    frame: Option<BarkFrame>,
    speaking: Query<&crate::audio::VoiceSpeaker, With<crate::audio::Speaking>>,
    faces: Query<&crate::creature::face::FacePlay>,
    drawings: crate::scripting::ObjectDrawings,
    mut commands: Commands,
) {
    let Some(frame) = frame else { return };
    let clear = frame.clears.is_some_and(|clears| !clears.0.is_empty());
    let has_entries = !frame.barks.0.entries().is_empty();
    let has_saved = frame.barks.0.has_saved();
    let gate_was_shut = frame.barks.0.gate_was_shut();
    let gate_open = frame.clock.as_deref().is_none_or(|c| !c.paused())
        && frame.controller.as_deref().is_none_or(|c| c.mode().ambient_barks());
    let gate_changed = gate_open == gate_was_shut;
    let has_events = frame.barks.0.has_events();
    let needs_update = has_entries || clear || (has_saved && gate_open) || gate_changed;
    if !needs_update && !has_events {
        return;
    }
    if needs_update {
        // Keep the voice state from before any entry runs its line actions this frame: an entry whose line is over
        // waits while its speaker's voice, of any source, or the face playing it is not finished (`Update` 0x006FF570:
        // `HasVoice` 0x00A5C9D0 and `IsVoiceFinished` 0x00A5D440 on the speaker's animation), voiced line or not.
        let done: Vec<_> = frame
            .barks
            .0
            .entries()
            .iter()
            .filter_map(|entry| {
                let speaker = entry.speaker();
                let entity = drawings.entity(speaker)?;
                let voicing = speaking.iter().any(|who| who.0 == speaker)
                    || faces
                        .get(entity)
                        .is_ok_and(crate::creature::face::FacePlay::plays_voice);
                Some((entry.owner(), !voicing))
            })
            .collect();
        let dt = frame.time.delta_secs();
        commands.queue(move |world: &mut World| {
            let mut ambient = std::mem::take(&mut world.resource_mut::<Barks>().0);
            talk(world, |talk| {
                if clear {
                    ambient.clear_asked(talk);
                }
                ambient.update(talk, dt, &|owner| {
                    done.iter().find(|(o, _)| *o == owner).map(|(_, d)| *d)
                });
            });
            world.resource_mut::<Barks>().0 = ambient;
        });
    }
    commands.run_system_cached(draw_events);
}

#[derive(SystemParam)]
struct BarkMessages<'w> {
    speak: Option<MessageWriter<'w, Speak>>,
    hush: Option<MessageWriter<'w, Hush>>,
    cancel: Option<MessageWriter<'w, crate::audio::CancelFadeOut>>,
    rows: Option<MessageWriter<'w, paragon_core::animation::play::RowPlay>>,
    text: Option<MessageWriter<'w, BarkText>>,
}

fn draw_events(
    mut commands: Commands,
    mut access: ParamSet<(&World, (ResMut<Barks>, BarkMessages))>,
    talks: Res<Talks>,
    install: Res<crate::world::level::Install>,
    voices: Res<Voices>,
    shown: Query<(Entity, &Bark)>,
    mut tags: Local<Vec<(String, String)>>,
    drawings: crate::scripting::ObjectDrawings,
    reverbs: Query<&crate::audio::creature_sound::BodyReverb>,
    voicing: Query<&crate::audio::VoiceSpeaker, With<crate::audio::Speaking>>,
) {
    let (mut barks, _) = access.p1();
    let events = barks.0.take_events();
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let mut out = BarkOut::default();
    let reverb = |speaker| {
        let preset = drawings.entity(speaker).and_then(|e| reverbs.get(e).ok());
        preset.map_or_else(String::new, |preset| preset.0.clone())
    };
    // `HasVoice` (0x00A5C9D0) of a speaker asked for no voice: one it still gives.
    let has_voice = |speaker: u32| voicing.iter().any(|who| who.0 == speaker);
    play_events(
        &mut commands,
        seam::rules(access.p0()),
        &talks,
        events,
        &voices,
        &mut out,
        &shown,
        &tags,
        &reverb,
        &has_voice,
    );
    let (_, mut messages) = access.p1();
    if !out.speak.is_empty()
        && let Some(writer) = &mut messages.speak
    {
        writer.write_batch(out.speak);
    }
    if !out.text.is_empty()
        && let Some(writer) = &mut messages.text
    {
        writer.write_batch(out.text);
    }
    if !out.hush.is_empty()
        && let Some(writer) = &mut messages.hush
    {
        writer.write_batch(out.hush);
    }
    if !out.cancel.is_empty()
        && let Some(writer) = &mut messages.cancel
    {
        writer.write_batch(out.cancel);
    }
    if !out.rows.is_empty()
        && let Some(writer) = &mut messages.rows
    {
        writer.write_batch(out.rows);
    }
}

/// What the manager told the host, in order: a line played (its entity made where the entry has none, its voice asked
/// for, the manager told whether it started, its gesture played); a line over (its text gone, the speaker's revert); an
/// entry ended (its voice stopped, its face at rest at once with the end's flag, its entity gone).
fn play_events(
    commands: &mut Commands,
    world: &paragon_core::world::World,
    talks: &Talks,
    events: Vec<BarkEvent>,
    voices: &Voices,
    out: &mut BarkOut,
    shown: &Query<(Entity, &Bark)>,
    tags: &[(String, String)],
    reverb: &dyn Fn(u32) -> String,
    has_voice: &dyn Fn(u32) -> bool,
) {
    let mut made: Vec<(u32, Entity)> = Vec::new();
    let mut gone: Vec<Entity> = Vec::new();
    for event in events {
        let entity_of = |owner: u32, made: &[(u32, Entity)]| {
            made.iter()
                .rev()
                .find(|(o, _)| *o == owner)
                .map(|(_, e)| *e)
                .or_else(|| {
                    shown
                        .iter()
                        .find(|(e, b)| b.owner == owner && !gone.contains(e))
                        .map(|(e, _)| e)
                })
        };
        match event {
            BarkEvent::Play(play) => {
                // The voice and the floating text are a creature's (`GetCreatureById` in `PlayLine` 0x006FE4A0); a
                // speaker of another kind plays the gesture alone. Flash `FloatyLayer` takes the raw talk-table text
                // (`MessageFloaty::SetMessage` 0x00765120) so ActionScript expands tags and renders HTML; the Bevy
                // `Text` fallback strips markup with `plain_line`.
                let (raw_text, plain_text) = if play.speaks {
                    let raw = talks.line_text(play.text, play.inline_text.as_deref());
                    let plain = paragon_core::conversation::text::plain_line(tags, world, &raw);
                    (raw, plain)
                } else {
                    (String::new(), String::new())
                };
                let voice = play
                    .speaks
                    .then(|| voice_of(voices, world, &play.voice_bank, play.text, play.no_vo_in_game))
                    .flatten();
                let bark = Bark {
                    owner: play.owner,
                    speaker: play.speaker,
                    raw_text: raw_text.clone(),
                    answered: voice.is_none(),
                };
                let entity = if let Some(entity) = entity_of(play.owner, &made) {
                    commands.entity(entity).insert((bark, Text::new(plain_text)));
                    entity
                } else {
                    let entity = commands.spawn((bark, bark_text(plain_text))).id();
                    made.push((play.owner, entity));
                    entity
                };
                // A creature's line with no voice asked shows now; one asked for waits for `PlayVoice`'s answer
                // ([`bark_voiced`]).
                if play.speaks && voice.is_none() {
                    out.text.push(BarkText::Show {
                        bark: entity,
                        speaker: play.speaker,
                        has_voice: has_voice(play.speaker),
                        text: raw_text,
                    });
                }
                if let Some(clip) = voice {
                    out.speak.push(Speak {
                        slot: VoiceSlot::Bark(entity),
                        clip,
                        speaker: Some(play.speaker),
                        // The speaker's body emitter's preset, PlayVoice's last argument in `PlayLine` 0x006FE4A0
                        // (`&creature->soundEmitter.reverbPreset`), as `PlaySoundSetVoice` 0x0069FE50 passes it.
                        reverb: reverb(play.speaker),
                        keep_previous: Some(true), // the 1 pushed at 0x006FE6F6
                        face_level: Speak::VOICE_LEVEL,
                        actor_entity: None,
                        cut_emitter: None,
                    });
                }
                if let Some(row) = play.animation {
                    out.rows.push(paragon_core::animation::play::RowPlay {
                        blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
                        object: play.speaker,
                        row: row as i32,
                    });
                }
            }
            BarkEvent::LineOver { owner, revert } => {
                if let Some(entity) = entity_of(owner, &made) {
                    commands.entity(entity).insert(Text::new(""));
                    out.text.push(BarkText::Remove(entity));
                }
                if let Some(speaker) = revert {
                    out.rows.push(paragon_core::animation::play::RowPlay {
                        blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
                        object: speaker,
                        row: 1,
                    });
                }
            }
            BarkEvent::Ended { owner, cancel_fade } => {
                let Some(entity) = entity_of(owner, &made) else {
                    continue;
                };
                if cancel_fade {
                    out.cancel.push(crate::audio::CancelFadeOut(VoiceSlot::Bark(entity)));
                }
                out.hush.push(Hush(VoiceSlot::Bark(entity)));
                out.text.push(BarkText::Remove(entity));
                commands.entity(entity).despawn();
                made.retain(|(_, e)| *e != entity);
                gone.push(entity);
            }
        }
    }
}

/// Part of `CAmbientDialogManager::PlayLine` (0x006FE4A0): a line whose voice `AnimBase::PlayVoice` (0x00A5DA60) let
/// through (`audio::speak`'s [`crate::audio::VoiceAnswered`]) keeps 2 seconds and then its voice's length (0x006FE72E),
/// and its text shows only with the subtitles above 1; a refused voice leaves the line its 7 seconds and its text.
/// It runs after the audio's decision in the frame the line was played, so the timer is set before the bark update
/// takes any time off it, as inside the exe's call.
pub(super) fn bark_voiced(
    mut answered: MessageReader<crate::audio::VoiceAnswered>,
    mut shown: Query<&mut Bark>,
    mut texts: MessageWriter<BarkText>,
    barks: Option<ResMut<Barks>>,
) {
    let Some(mut barks) = barks else { return };
    for answer in answered.read() {
        if let VoiceSlot::Bark(entity) = answer.speak.slot
            && let Ok(mut bark) = shown.get_mut(entity)
        {
            bark.answered = true;
            if answer.started {
                barks.0.voice_started(bark.owner);
            }
            texts.write(BarkText::Show {
                bark: entity,
                speaker: bark.speaker,
                has_voice: answer.has_voice,
                text: bark.raw_text.clone(),
            });
        }
    }
}

/// Paragon's own text of a bark, shown where the floaty layer's movie is not played ([`bark_place`]).
fn bark_text(text: String) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::WHITE),
        TextShadow::default(),
        Node {
            position_type: PositionType::Absolute,
            max_width: Val::Px(420.0),
            ..default()
        },
        Visibility::Hidden,
    )
}

/// The barks under way as a save keeps them (`CAmbientDialogManager::WriteToSave` 0x006FE900, list 16530).
pub(crate) fn saved_barks(world: &bevy::ecs::world::World) -> Vec<paragon_formats::save::SavedBark> {
    let Some(barks) = world.get_resource::<Barks>() else {
        return Vec::new();
    };
    barks
        .0
        .write_to_save()
        .into_iter()
        .map(|b| paragon_formats::save::SavedBark {
            owner: b.owner,
            speaker: b.speaker,
            conversation: b.conversation,
            line: b.line_text,
        })
        .collect()
}

/// A save loaded: its barks queued to be made again by the manager's next running update (`ReadFromSave` 0x006FED90),
/// the barks under way let go with the world they ran in.
pub(super) fn restore_barks(
    mut commands: Commands,
    loaded: Option<Res<crate::save::savegame::LoadedGame>>,
    mut barks: ResMut<Barks>,
    shown: Query<(Entity, &Bark)>,
    mut hush: Option<MessageWriter<Hush>>,
    mut cancel: Option<MessageWriter<crate::audio::CancelFadeOut>>,
    mut text: Option<MessageWriter<BarkText>>,
) {
    let Some(loaded) = loaded.filter(DetectChanges::is_changed) else {
        return;
    };
    let saved: Vec<BarkSave> = loaded
        .save
        .campaign
        .ambient_dialogs
        .iter()
        .map(|b| BarkSave {
            owner: b.owner,
            speaker: b.speaker,
            conversation: b.conversation.trim_end_matches(".dlg").to_owned(),
            line_text: b.line,
        })
        .collect();
    barks.0.read_from_save(&saved);
    let events = barks.0.take_events();
    for (entity, bark) in &shown {
        let cancel_fade = events
            .iter()
            .any(|event| matches!(event, BarkEvent::Ended { owner, cancel_fade: true } if *owner == bark.owner));
        if cancel_fade && let Some(writer) = &mut cancel {
            writer.write(crate::audio::CancelFadeOut(VoiceSlot::Bark(entity)));
        }
        if let Some(writer) = &mut hush {
            writer.write(Hush(VoiceSlot::Bark(entity)));
        }
        if let Some(writer) = &mut text {
            writer.write(BarkText::Remove(entity));
        }
        commands.entity(entity).despawn();
    }
}

/// Each bark over its speaker's head: Paragon's own text, where the floaty layer's movie is not played (else its
/// ambient message is the line's, floaty.rs). The exe's floaty has no range of its own: only `Arm` (0x006FF190) asks
/// the speaker's distance, before a line is played.
pub(super) fn bark_place(
    floaty: Option<Res<crate::ui::FloatyLayerPlayed>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    speakers: Query<&GlobalTransform>,
    objects: crate::scripting::ObjectDrawings,
    mut barks: Query<(&Bark, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    for (bark, mut node, mut visibility, computed) in &mut barks {
        // Its text waits for `PlayVoice`'s answer, as `PlayLine` (0x006FE4A0) shows it only after the call.
        if floaty.is_some() || !bark.answered {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        // Over the head: the speaker's place two metres up, in Bevy's axes.
        let head = objects
            .entity(bark.speaker)
            .and_then(|e| speakers.get(e).ok())
            .map(|at| at.translation() + Vec3::Y * 2.1);
        match head.and_then(|head| camera.world_to_viewport(eye, head).ok()) {
            Some(at) => {
                let size = computed.size() * computed.inverse_scale_factor();
                node.left = Val::Px(at.x - size.x / 2.0);
                node.top = Val::Px(at.y - size.y);
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => _ = visibility.set_if_neq(Visibility::Hidden),
        }
    }
}

#[cfg(test)]
mod tests;
