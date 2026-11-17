//! `AnimBase::PlayVoice`: a line's voice and its emitter.

use crate::math::Vec3;

// --- A line's voice (AnimBase::PlayVO 0x00A5DA60) -------------------------------------------------------------------------

/// The metres above a speaker's position that its voice's emitter sits (`PlayVO` 0x00A5DA60 places it at the object's position
/// plus (0, 0, 1.8), the double at 0x00AFEBA0, again whenever the position changes: 0x00A5CD50, 0x00A5CDF0).
pub const VOICE_EMITTER_HEIGHT: f32 = 1.8;

/// The voice event of a clip, `<bank>/VO/<line>` for the clip `<bank>/<line>.wav`.
pub fn voice_event_path(clip: &str) -> Option<String> {
    let (bank, line) = clip.trim_end_matches(".wav").split_once('/')?;
    Some(format!("{bank}/VO/{line}"))
}

/// Where a speaker's voice is heard from: its position plus (0, 0, 1.8) (`PlayVO` 0x00A5DC05), in the game's z.
pub fn emitter_at(position: Vec3) -> Vec3 {
    Vec3::new(position.x, position.y, position.z + VOICE_EMITTER_HEIGHT)
}

/// Where `AnimBase::PlayVoice` (0x00A5DA60) puts a model's voice's emitter as it is made: a model whose voice-at-listener
/// byte (+0x1A8, tested at 0x00A5DBD7) is set has it at the listener's position (`SoundManager::GetListenerPosition`
/// 0x005B5E70, CALL at 0x00A5DBEC), any other at its own position plus (0, 0, 1.8) ([`emitter_at`]). The byte is set on a
/// paperdoll's paper creature alone ([`crate::game_modes::chargen::gui_paperdoll::paper_creature_voice_at_listener`]).
pub fn play_voice_emitter(position: Vec3, voice_at_listener: bool, listener: Vec3) -> Vec3 {
    if voice_at_listener {
        listener
    } else {
        emitter_at(position)
    }
}

/// What `AnimBase::PlayVoice` (0x00A5DA60) does with a model's voice before its new event sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayVoice {
    /// The model's voice is stopped (`StopVoice(false, false)` 0x00A5D360) and every instance of the new event playing,
    /// whoever started it, with it (`ForScript_StopSound` 0x005BA100 of the event's name).
    pub stop_previous: bool,
    /// The new event becomes the model's voice and is started (or handed to the face).
    pub start: bool,
}

/// `AnimBase::PlayVoice` (0x00A5DA60): `keep_previous` the caller's argument, `previous_playing` whether the model's voice
/// event plays (`IsPlaying(1)` 0x005B6560, asked only where keeping), `resolves` whether the new event resolves
/// (`SoundEventInstance::Resolve` 0x005BA530). Keeping, a voice that plays refuses the new one with nothing stopped
/// (0x00A5DAC5); otherwise the old voice and the event's instances are stopped only once the new event resolved (0x00A5DB4B..
/// 0x00A5DB64). Not keeping, they are stopped before the resolve (0x00A5DACC..0x00A5DADD), whether or not it then resolves.
/// An empty event name is not asked whether the old voice plays (0x00A5DAAB), and never resolves: the same answer.
///
/// The reverb preset the caller gives (non-null, 0x00A5DB75) is the new instance's (`SetReverbPresetName` 0x005B69A0 at
/// 0x00A5DB7A); with none it keeps the empty one it was made with, so the host hands the name, empty for none.
///
/// Left: the host keeps a voice by the slot that asked for it (the conversation, a bark, a creature), not by its model,
/// so `previous_playing` and the old voice stopped are the slot's: a model's voice from another slot (a creature's cry
/// as its ambient line begins, 0x006FE71B, or as it speaks in a conversation, 0x0068E916) neither refuses the line nor
/// is stopped by it. The emitter made once and left where it was put for a model at the listener (0x00A5DB86,
/// 0x00A5DBD7): the host places each voice anew ([`play_voice_emitter`]), the same while the paperdoll's listener
/// stays where it is. The emitter's facing (0x00A5DBD2) aims a cone, and the mixer has none. The empty face names
/// (0x00A5DC5B, 0x00A5DC69): each caller's are a line's `<strref>_m` or a sound set's name it has tested (0x0069FE82).
pub fn play_voice(keep_previous: bool, previous_playing: bool, resolves: bool) -> PlayVoice {
    if keep_previous && previous_playing {
        return PlayVoice {
            stop_previous: false,
            start: false,
        };
    }
    PlayVoice {
        stop_previous: !keep_previous || resolves,
        start: resolves,
    }
}

/// Who starts a voice `AnimBase::PlayVoice` (0x00A5DA60) made: its face, or the call itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceStart {
    /// The face plays and `PlayVoice` answers true without starting the voice (0x00A5DCDA). With `voice` the face was handed
    /// the voice event and starts it as it begins; without, it was handed none (faceSync clear, 0x00A5DCC0).
    Face { voice: bool },
    /// No face plays: the voice is started at once (`Start(0, false)` 0x00A5DCFB), its answer `PlayVoice`'s.
    Now,
}

/// `AnimBase::PlayVoice` (0x00A5DA60)'s end: `face_played` whether the model's face player took the line's face (its model,
/// player, the manager's animation and `AddModelByName`, 0x00A5DC77..0x00A5DCD8), `face_sync` the caller's.
pub fn play_voice_start(face_played: bool, face_sync: bool) -> VoiceStart {
    if face_played {
        VoiceStart::Face { voice: face_sync }
    } else {
        VoiceStart::Now
    }
}

/// Whether a voice's emitter follows its model as it moves: `AnimBase`'s position setters store the new position plus 1.8
/// in the emitter only where the voice-at-listener byte (+0x1A8) is clear (0x00A5CD85 in 0x00A5CD50, the same test in
/// 0x00A5CDF0).
pub fn voice_follows_model(voice_at_listener: bool) -> bool {
    !voice_at_listener
}

#[cfg(test)]
mod voice_tests {
    use super::*;
    use crate::audio::music_ducks::stop_sound_matches;

    // 0x00A5DAC5: keeping, a voice that still plays refuses the new line; nothing is stopped, whether or not it resolves.
    #[test]
    fn play_voice_0x00a5da60_keeping_a_playing_voice_refuses_the_line() {
        for resolves in [false, true] {
            assert_eq!(
                play_voice(true, true, resolves),
                PlayVoice {
                    stop_previous: false,
                    start: false
                }
            );
        }
    }

    // 0x00A5DB4B..0x00A5DB6F: keeping, with the old voice silent, a resolved event stops the old voice and the event's
    // instances, then becomes the voice.
    #[test]
    fn play_voice_0x00a5da60_keeping_a_silent_voice_stops_it_once_the_line_resolves() {
        assert_eq!(
            play_voice(true, false, true),
            PlayVoice {
                stop_previous: true,
                start: true
            }
        );
    }

    // 0x00A5DB1E: keeping, an event that does not resolve stops nothing and starts nothing.
    #[test]
    fn play_voice_0x00a5da60_keeping_an_unresolved_line_stops_nothing() {
        assert_eq!(
            play_voice(true, false, false),
            PlayVoice {
                stop_previous: false,
                start: false
            }
        );
    }

    // 0x00A5DACC..0x00A5DADD: not keeping, the stops come before the resolve, so they are made whether it resolves or not,
    // and whether the old voice plays (IsPlaying is not asked).
    #[test]
    fn play_voice_0x00a5da60_not_keeping_stops_before_the_resolve() {
        for playing in [false, true] {
            assert_eq!(
                play_voice(false, playing, false),
                PlayVoice {
                    stop_previous: true,
                    start: false
                }
            );
            assert_eq!(
                play_voice(false, playing, true),
                PlayVoice {
                    stop_previous: true,
                    start: true
                }
            );
        }
    }

    // ForScript_StopSound 0x005BA100 of the event's name: another instance of the same event never refuses the line, it is
    // stopped (every instance whose name is the one asked, case and all), and other events are left.
    #[test]
    fn play_voice_0x00a5da60_stops_the_events_other_instances_instead_of_refusing() {
        assert!(play_voice(false, false, true).start);
        assert!(play_voice(true, false, true).stop_previous);
        assert!(stop_sound_matches("bank/VO/1_m", "bank/VO/1_m"));
        assert!(!stop_sound_matches("bank/VO/2_m", "bank/VO/1_m"));
        assert!(!stop_sound_matches("Bank/VO/1_m", "bank/VO/1_m"));
    }

    // 0x00A5DBD7..0x00A5DC20: the emitter is at the listener for a model with the voice-at-listener byte, else at its own
    // position plus (0, 0, 1.8), the double at 0x00AFEBA0.
    #[test]
    fn play_voice_0x00a5da60_places_the_emitter_at_the_listener_or_above_the_model() {
        let (model, listener) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(7.0, 8.0, 9.0));
        assert_eq!(play_voice_emitter(model, true, listener), listener);
        assert_eq!(
            play_voice_emitter(model, false, listener),
            Vec3::new(1.0, 2.0, 3.0 + VOICE_EMITTER_HEIGHT)
        );
    }

    // 0x00A5DCB2..0x00A5DCDA: a face played answers true without starting the voice; with faceSync it is handed the voice,
    // without it none.
    #[test]
    fn play_voice_0x00a5da60_a_played_face_takes_the_voice_with_face_sync() {
        assert_eq!(play_voice_start(true, true), VoiceStart::Face { voice: true });
        assert_eq!(play_voice_start(true, false), VoiceStart::Face { voice: false });
    }

    // 0x00A5DCF1/0x00A5DCFB: no face played, the voice is started at once, whatever faceSync says.
    #[test]
    fn play_voice_0x00a5da60_with_no_face_the_voice_starts_at_once() {
        assert_eq!(play_voice_start(false, true), VoiceStart::Now);
        assert_eq!(play_voice_start(false, false), VoiceStart::Now);
    }

    // PlayVO 0x00A5DA60 plays the event `<bank>/VO/<strref>_m` of a clip `<bank>/<strref>_m.wav`.
    #[test]
    fn a_clips_voice_event_is_its_banks_vo_group() {
        assert_eq!(
            voice_event_path("bhm100_jowan/36451_m.wav").as_deref(),
            Some("bhm100_jowan/VO/36451_m")
        );
        assert_eq!(voice_event_path("36667_m (tone)"), None);
    }

    // PlayVO 0x00A5DC05: the emitter is 1.8 m above the speaker (the double at 0x00AFEBA0), in the game's z.
    #[test]
    fn a_voices_emitter_sits_1_8_metres_above_its_speaker() {
        assert_eq!(emitter_at(Vec3::new(1.0, 2.0, 3.0)), Vec3::new(1.0, 2.0, 4.8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AnimBase::PlayVoice 0x00A5DBD7: a model with the voice-at-listener byte (+0x1A8) set has its voice's emitter at the
    // listener's position (GetListenerPosition 0x005B5E70 at 0x00A5DBEC), not at its own.
    #[test]
    fn a_voice_at_the_listener_is_put_where_the_listener_is() {
        assert_eq!(
            play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), true, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(4.0, 5.0, 6.0)
        );
    }

    // PlayVoice 0x00A5DBF4 on: with the byte clear the emitter is the model's position plus (0, 0, 1.8), whatever the
    // listener's.
    #[test]
    fn a_voice_not_at_the_listener_is_above_its_speaker() {
        assert_eq!(
            play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), false, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(1.0, 2.0, 3.0 + VOICE_EMITTER_HEIGHT)
        );
    }

    // AnimBase::SetPosition 0x00A5CD85: the emitter is moved with the model only while the byte is clear.
    #[test]
    fn a_voice_follows_its_model_only_when_not_at_the_listener() {
        assert!(!voice_follows_model(true));
        assert!(voice_follows_model(false));
    }
}
