//! `AnimBase::PlayVoice`: a line's voice and its emitter.

use paragon_math::math::Vec3;

/// The suffix of a line's voice for a female party leader (the wide string at 0x00B2466C).
pub const VOICE_SUFFIX_FEMALE: &str = "_f";
/// The suffix of a line's voice otherwise (the wide string at 0x00B23654).
pub const VOICE_SUFFIX_MALE: &str = "_m";

/// What `BuildVoiceOverName` (0x007F2B70) writes: the voice's event path (`outEventPath`, 0x007F2CAA) and the line's
/// name (`outLineName`, 0x007F2CF2), the strref in decimal (`FromUnsignedLong` 0x004C2840) with the same suffix: the
/// name of the line's sample and of its face (`<line>.fxe`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceOverName {
    pub event: String,
    pub line: String,
}

/// `Conversation::BuildVoiceOverName` (0x007F2B70): the voice of a line of a bank, the event `<bank>/VO/<strref>` (the
/// format at 0x007F2BEF) and the line `<strref>`, each with `_f` where the party leader is a woman and the bank has
/// that event (`SoundManager::EventExists`, 0x007F2C5E), else with `_m`, which is not looked for.
pub fn build_voice_over_name(
    bank: &str,
    strref: u32,
    leader_female: bool,
    event_exists: impl Fn(&str) -> bool,
) -> VoiceOverName {
    let base = format!("{bank}/VO/{}", strref.cast_signed());
    let suffix = if leader_female && event_exists(&format!("{base}{VOICE_SUFFIX_FEMALE}")) {
        VOICE_SUFFIX_FEMALE
    } else {
        VOICE_SUFFIX_MALE
    };
    VoiceOverName {
        event: format!("{base}{suffix}"),
        line: format!("{strref}{suffix}"),
    }
}

// --- A line's voice (AnimBase::PlayVO 0x00A5DA60)
// -------------------------------------------------------------------------

/// The metres above a speaker's position that its voice's emitter sits (`PlayVO` 0x00A5DA60 places it at the object's
/// position plus (0, 0, 1.8), the double at 0x00AFEBA0, again whenever the position changes: 0x00A5CD50, 0x00A5CDF0).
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

/// Where `AnimBase::PlayVoice` (0x00A5DA60) puts a model's voice's emitter as it is made: a model whose
/// voice-at-listener byte (+0x1A8, tested at 0x00A5DBD7) is set has it at the listener's position
/// (`SoundManager::GetListenerPosition` 0x005B5E70, CALL at 0x00A5DBEC), any other at its own position plus (0, 0, 1.8)
/// ([`emitter_at`]). The byte is set on a paperdoll's paper creature alone
/// ([`crate::game_modes::chargen::gui_paperdoll::paper_creature_voice_at_listener`]).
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

/// `AnimBase::PlayVoice` (0x00A5DA60): `keep_previous` the caller's argument, `previous_playing` whether the model's
/// voice event plays (`IsPlaying(1)` 0x005B6560, asked only where keeping), `resolves` whether the new event resolves
/// (`SoundEventInstance::Resolve` 0x005BA530). Keeping, a voice that plays refuses the new one with nothing stopped
/// (0x00A5DAC5); otherwise the old voice and the event's instances are stopped only once the new event resolved
/// (0x00A5DB4B.. 0x00A5DB64). Not keeping, they are stopped before the resolve (0x00A5DACC..0x00A5DADD), whether or not
/// it then resolves. An empty event name is not asked whether the old voice plays (0x00A5DAAB), and never resolves: the
/// same answer.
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
    /// The face plays and `PlayVoice` answers true without starting the voice (0x00A5DCDA). With `voice` the face was
    /// handed the voice event and starts it as it begins; without, it was handed none (faceSync clear, 0x00A5DCC0).
    Face { voice: bool },
    /// No face plays: the voice is started at once (`Start(0, false)` 0x00A5DCFB), its answer `PlayVoice`'s.
    Now,
}

/// `AnimBase::PlayVoice` (0x00A5DA60)'s end: `face_played` whether the model's face player took the line's face (its
/// model, player, the manager's animation and `AddModelByName`, 0x00A5DC77..0x00A5DCD8), `face_sync` the caller's.
pub fn play_voice_start(face_played: bool, face_sync: bool) -> VoiceStart {
    if face_played {
        VoiceStart::Face { voice: face_sync }
    } else {
        VoiceStart::Now
    }
}

/// Whether a voice's emitter follows its model as it moves: `AnimBase`'s position setters store the new position plus
/// 1.8 in the emitter only where the voice-at-listener byte (+0x1A8) is clear (0x00A5CD85 in 0x00A5CD50, the same test
/// in 0x00A5CDF0).
pub fn voice_follows_model(voice_at_listener: bool) -> bool {
    !voice_at_listener
}

#[cfg(test)]
mod voice_tests {
    use super::*;
    use crate::music_ducks::stop_sound_matches;

    /// `AnimBase::PlayVoice` 0x00A5DA60's stops and start, a row each (keeping the old voice, it playing, the line
    /// resolving):
    /// - 0x00A5DAC5: keeping, a voice that still plays refuses the new line; nothing is stopped, whether or not it
    ///   resolves;
    /// - 0x00A5DB4B..0x00A5DB6F: keeping, with the old voice silent, a resolved event stops the old voice and the
    ///   event's instances, then becomes the voice;
    /// - 0x00A5DB1E: keeping, an event that does not resolve stops nothing and starts nothing;
    /// - 0x00A5DACC..0x00A5DADD: not keeping, the stops come before the resolve, so they are made whether it resolves
    ///   or not, and whether the old voice plays (IsPlaying is not asked).
    ///
    /// ForScript_StopSound 0x005BA100 of the event's name: another instance of the same event never refuses the line,
    /// it is stopped (every instance whose name is the one asked, case and all), and other events are left.
    #[test]
    fn play_voice_0x00a5da60_refuses_stops_or_starts_the_line() {
        for (keep, playing, resolves, stop_previous, start) in [
            (true, true, false, false, false),
            (true, true, true, false, false),
            (true, false, true, true, true),
            (true, false, false, false, false),
            (false, false, false, true, false),
            (false, true, false, true, false),
            (false, false, true, true, true),
            (false, true, true, true, true),
        ] {
            let want = PlayVoice { stop_previous, start };
            assert_eq!(play_voice(keep, playing, resolves), want, "{keep} {playing} {resolves}");
        }
        assert!(stop_sound_matches("bank/VO/1_m", "bank/VO/1_m"));
        assert!(!stop_sound_matches("bank/VO/2_m", "bank/VO/1_m"));
        assert!(!stop_sound_matches("Bank/VO/1_m", "bank/VO/1_m"));
    }

    /// 0x00A5DBD7..0x00A5DC20: a model with the voice-at-listener byte (+0x1A8) set has its voice's emitter at the
    /// listener's position (GetListenerPosition 0x005B5E70 at 0x00A5DBEC), not at its own; else at its own position
    /// plus (0, 0, 1.8), the double at 0x00AFEBA0, whatever the listener's. PlayVO 0x00A5DC05: in the game's z.
    #[test]
    fn play_voice_0x00a5da60_places_the_emitter_at_the_listener_or_above_the_model() {
        let (model, listener) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(7.0, 8.0, 9.0));
        assert_eq!(play_voice_emitter(model, true, listener), listener);
        let above = Vec3::new(1.0, 2.0, 3.0 + VOICE_EMITTER_HEIGHT);
        assert_eq!(play_voice_emitter(model, false, listener), above);
        assert_eq!(emitter_at(model), Vec3::new(1.0, 2.0, 4.8));
    }

    // 0x00A5DCB2..0x00A5DCDA: a face played answers true without starting the voice; with faceSync it is handed the
    // voice, without it none. 0x00A5DCF1/0x00A5DCFB: no face played, the voice is started at once, whatever faceSync
    // says.
    #[test]
    fn play_voice_0x00a5da60_a_played_face_takes_the_voice_with_face_sync() {
        assert_eq!(play_voice_start(true, true), VoiceStart::Face { voice: true });
        assert_eq!(play_voice_start(true, false), VoiceStart::Face { voice: false });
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

    // AnimBase::SetPosition 0x00A5CD85: the emitter is moved with the model only while the byte is clear.
    #[test]
    fn a_voice_follows_its_model_only_when_not_at_the_listener() {
        assert!(!voice_follows_model(true));
        assert!(voice_follows_model(false));
    }
}
