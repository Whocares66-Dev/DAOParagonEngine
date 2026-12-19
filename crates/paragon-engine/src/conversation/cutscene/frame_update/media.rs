//! Movie and sound actions, voices and subtitles.

use crate::conversation::cutscene::{CutsceneSound, Playing};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::vector::ToGlam;
use bevy::ecs::system::{InMut, SystemParam};
use bevy::prelude::*;
use paragon_core::conversation::state::ConversationState;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;

/// The audio and movies that a cutscene step can start or stop.
#[derive(SystemParam)]
pub(super) struct CutMedia<'w, 's> {
    commands: Commands<'w, 's>,
    install: Res<'w, crate::world::level::Install>,
    movies: ResMut<'w, crate::ui::video::Movies>,
    voices: Res<'w, crate::audio::Voices>,
    speak: MessageWriter<'w, crate::audio::Speak>,
    sounds: MessageWriter<'w, CutsceneSound>,
    speaking: Query<'w, 's, &'static crate::audio::Speaking>,
    shown: Res<'w, crate::world::level::AreaToShow>,
    conversation: ResMut<'w, ConversationState>,
    table: Res<'w, Objects>,
    objects: Query<'w, 's, &'static Object>,
}

pub(super) fn play_media(
    (InMut(playing), In(female), In(movie_stopped)): (InMut<Playing>, In<bool>, In<bool>),
    mut f: CutMedia,
    mut dialogue: ResMut<Dialogue>,
) {
    if movie_stopped {
        f.movies.skip_cut();
    }
    // Its movies (APBM) go to the player, its spoken lines (ASLN) to the voices.
    for request in playing.movie_requests.drain(..) {
        info!(
            "cutscene {}: movie {} at {:.2} s",
            playing.name,
            request.name,
            playing.player.time()
        );
        f.movies.push(request);
    }
    for path in playing.engine_sounds.drain(..) {
        f.sounds.write(CutsceneSound::Engine { path });
    }
    f.sounds.write_batch(playing.sound_requests.drain(..));
    for start in playing.line_starts.drain(..) {
        let mut voiced = false;
        let actor_entity = playing.actors.get(start.actor).and_then(|a| a.entity);
        if let Some((bank, text, speaker)) = start.voice
            && let Some(clip) = f.voices.voice(&bank, text, female)
        {
            // At the line's start, where the player has an area, the line's event takes the reverb preset of the
            // actor's place (`CCArea::GetReverbPresetAtPoint` CALL 0x007CF906, `SetReverbPresetName` CALL
            // 0x007CF913).
            let reverb = || {
                let at = playing
                    .actors
                    .get(start.actor)
                    .and_then(|a| a.position.glam())
                    .unwrap_or(Vec3::ZERO);
                f.shown.0.as_ref().map_or_else(String::new, |area| {
                    crate::audio::ambience::area_reverb_preset_at(area, Vec2::new(at.x, at.y)).to_owned()
                })
            };
            let slot = if playing.line.is_some() {
                debug!(
                    "line cut {}: voice {} ({:.2} s) at {:.2} s",
                    playing.name,
                    clip.line,
                    clip.seconds,
                    playing.player.time()
                );
                crate::audio::VoiceSlot::Conversation
            } else {
                info!(
                    "cutscene {}: voice {} at {:.2} s",
                    playing.name,
                    clip.line,
                    playing.player.time()
                );
                playing.voice_heard = false;
                crate::audio::VoiceSlot::Cutscene
            };
            playing.voiced = Some(text);
            voiced = true;
            // `ActionSpeakLine::Update` (0x007CF840) hands the voice to the actor's own face player
            // (`actor->GetFacialAnimationPlayer()`, `PlayAnimation(set, group, sound, faHeadMove, false)`), whether the
            // actor is mapped to a script object or is a figure of the cut's: the voice names the actor's drawing and
            // the line's level, and the face begins where every voice's does (`face::begin`).
            f.speak.write(crate::audio::Speak {
                slot,
                clip,
                speaker,
                reverb: reverb(),
                keep_previous: None,
                face_level: start.face_level,
                actor_entity,
            });
        }
        // With no voice event (`sound` 0: the event did not resolve or the bank is empty) the same call still loads
        // the set and plays the face, which then holds no voice.
        if let Some(entity) = actor_entity
            && let Some(text) = start.text.filter(|_| !voiced && !start.no_vo_in_game)
            && let Some(face) = female
                .then(|| crate::creature::face::named(&f.install.0, &format!("{text}_f")))
                .flatten()
                .or_else(|| crate::creature::face::named(&f.install.0, &format!("{text}_m")))
        {
            let level = start.face_level;
            f.commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                crate::creature::face::play_animation(&mut e, face, level);
            });
        }
        // Even an action without a voice replaces the previous text. Dialogue keeps the text
        // until another SetNPCLine. Only a script cut clears its subtitle when the voice ends.
        if let Some(line) = playing.line {
            // A silent action has an actor too. Prefer its bound character's actual tag over
            // aliases such as PLAYER and HENCHMAN, then the mapping for an offscreen actor.
            let mapping = &playing.cut.actors[start.actor].mapping_tag;
            let tag = playing.actors[start.actor]
                .object
                .or_else(|| dialogue.owner().filter(|_| mapping.eq_ignore_ascii_case("OWNER")))
                .and_then(|id| f.table.entity(id))
                .and_then(|entity| f.objects.get(entity).ok())
                .map(|object| &object.tag)
                .filter(|tag| !tag.is_empty())
                .or_else(|| (!mapping.is_empty()).then_some(mapping))
                .cloned();
            dialogue
                .mode
                .set_cut_npc_line(line, start.text, start.inline_text, tag, voiced);
        } else {
            f.conversation
                .cutscene_mode
                .subtitle_mut()
                .set_inline(start.text, start.inline_text, voiced);
        }
    }
    // `ActionSpeakLine`'s update (0x007CFA94): once the line's voice is over, the cutscene mode's text is cleared
    // where it is still that line (`ClearSubtitle` 0x006920B0).
    let sounding = f.speaking.iter().any(|s| s.0 == crate::audio::VoiceSlot::Cutscene);
    if sounding {
        playing.voice_heard = true;
    } else if playing.voice_heard {
        playing.voice_heard = false;
        if playing.line.is_none() {
            f.conversation.cutscene_mode.subtitle_mut().clear(playing.voiced);
        }
    }
}
