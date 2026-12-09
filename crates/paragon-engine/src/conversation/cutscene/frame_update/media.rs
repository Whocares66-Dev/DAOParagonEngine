//! Animatics, sound actions, voices and script-cut subtitles.

use crate::conversation::cutscene::{CutsceneSound, Playing};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::vector::ToGlam;
use bevy::ecs::system::{InMut, SystemParam};
use bevy::prelude::*;
use paragon_core::conversation::state::ConversationState;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::sound::SoundRequest;
use paragon_core::gui::{GameMode, Interface};

/// The audio and movies that a cutscene step can start or stop.
#[derive(SystemParam)]
pub(super) struct CutMedia<'w, 's> {
    time: Res<'w, Time>,
    movies: ResMut<'w, crate::ui::video::Movies>,
    voices: Res<'w, crate::audio::Voices>,
    speak: MessageWriter<'w, crate::audio::Speak>,
    sounds: MessageWriter<'w, CutsceneSound>,
    speaking: Query<'w, 's, &'static crate::audio::Speaking>,
    shown: Res<'w, crate::world::level::AreaToShow>,
    conversation: ResMut<'w, ConversationState>,
}

#[derive(SystemParam)]
pub(in crate::conversation::cutscene) struct Animatics<'w> {
    interface: ResMut<'w, Interface>,
    modes: ResMut<'w, GameModeController>,
    sounds: MessageWriter<'w, SoundRequest>,
}

impl Animatics<'_> {
    pub(super) fn play(&mut self, name: &str) {
        if self.interface.movie.disabled {
            return;
        }
        // The player includes the movie extension. PlayMovie queues it, files the mode, and starts ducking.
        self.interface.movies.push(name.to_owned());
        if self.modes.set_game_mode(GameMode::Movie, false, None) {
            self.interface.saving_flag = false;
        }
        self.sounds
            .write(SoundRequest::Engine(paragon_core::audio::ducking::ON_MOVIE));
        self.interface.movie.active = true;
    }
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
    for (path, actor) in playing.sound_requests.drain(..) {
        info!(
            "cutscene {}: sound {path} at {:.2} s",
            playing.name,
            playing.player.time()
        );
        f.sounds.write(CutsceneSound::Play { path, actor });
    }
    for start in playing.line_starts.drain(..) {
        let mut voiced = false;
        if let Some((bank, text, speaker)) = start.voice {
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
                    crate::audio::ambience::reverb_preset_at(
                        &area.reverb_preset,
                        area.triggers
                            .iter()
                            .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
                        Vec2::new(at.x, at.y),
                    )
                    .to_owned()
                })
            };
            // A line cut's voice: in the conversation's slot, started in the call of its action's first run
            // (0x007CF9E9, or by the speaker's face), and ending the line's voice then (LineFinished once the voice
            // has played out).
            if let Some(key) = playing.line.as_ref() {
                if playing.no_voice {
                    continue;
                }
                let now = f.time.elapsed_secs();
                let Some(clip) = f.voices.voice(&bank, text, female) else {
                    dialogue.cut_is_silent(&key.0, key.1, now);
                    continue;
                };
                info!(
                    "line cut {}: voice {} ({:.2} s) at {:.2} s",
                    playing.name,
                    clip.name,
                    clip.seconds,
                    playing.player.time()
                );
                // Pending until it sounds: the speaker's face starts it (creature/face.rs), a speaker with none at
                // once.
                dialogue.cut_voice_until(&key.0, key.1, f32::INFINITY);
                f.speak.write(crate::audio::Speak {
                    slot: crate::audio::VoiceSlot::Conversation,
                    clip,
                    speaker,
                    reverb: reverb(),
                    keep_previous: None,
                });
                continue;
            }
            if let Some(clip) = f.voices.voice(&bank, text, female) {
                info!(
                    "cutscene {}: voice {} at {:.2} s",
                    playing.name,
                    clip.name,
                    playing.player.time()
                );
                playing.voiced = Some(text);
                playing.voice_heard = false;
                voiced = true;
                f.speak.write(crate::audio::Speak {
                    slot: crate::audio::VoiceSlot::Cutscene,
                    clip,
                    speaker,
                    reverb: reverb(),
                    keep_previous: None,
                });
            }
        }
        // A script's cut hands the line's text to the cutscene mode (`GameModeCutscene::SetSubtitle` 0x00691FF0,
        // CALL 0x007CFA94), with whether its voice plays; a line's cut hands it to the conversation, which shows
        // its own line.
        if playing.line.is_none() {
            f.conversation.cutscene_mode.subtitle_mut().set(start.text, voiced);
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
