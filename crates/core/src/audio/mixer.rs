//! The mixer's settings, an event's orders and the options' volumes.

use crate::audio::categories::parent_category;
use crate::audio::event_properties::decibels_to_gain;

// --- The mixer's settings, orders and options
// --------------------------------------------------------------------------

/// The sound settings the manager reads from `sound_settings.gda` (table 273, column `Value`) at its start:
/// `Settings::Load` 0x005B5F20 reads rows 0, 1, 9, 14, 15, 17 and 20 into the manager's +0x28 block and no others
/// (DAOLib dev/AUDIO.md section 4: rows 2 to 4 and 7 to 9 are marked "NOT IMPLEMENTED" and never read). Those this
/// mixer uses are kept; a row the table lacks is none, as no setting.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundSettings {
    /// Row 0, "Stealth Ducking" (the manager's +0x28): a stealthed creature's footsteps and movement foley, in dB
    /// (`SetStealthEnabled` 0x006A2400 sets the creature's four movement emitters' volume to it).
    pub stealth_db: Option<f32>,
    /// Row 1, "Max ambient Soundset VO playback" (+0x34, as an int by `ftol`): the resolver (0x005BA66C..0x005BA691)
    /// applies it only when it is 0 or more.
    pub ambient_vo_limit: Option<usize>,
    /// `internal_soundsettings.gda` (table 274) row 1, "Virtual Channels" (+0x44, read by the same loader): the event
    /// system's maxchannels at `EventSystem::init`, FMOD's bound on the sounds playing at once.
    pub virtual_channels: Option<usize>,
    /// Row 14, "Sound radius multiplier for conversations" (+0x2C): what a cutscene's sound's max distance is widened
    /// by (`SoundEventInstance::Start` 0x005BAC80, [`cutscene_start`](crate::audio::sound_manager::cutscene_start)).
    pub conversation_scale: Option<f32>,
    /// Row 17 (+0x38): the share of the way from the controlled creature to the camera the listener stands
    /// (`SoundManager::SetListenerPosition` 0x005B6390, DAOLib dev/AUDIO.md, "The sound manager's forwarders").
    pub listener_blend: Option<f32>,
}

impl SoundSettings {
    /// The rows' `Value`s (`stealth_row`, `vo_row`) as the loader takes them.
    pub fn from_values(
        stealth_row: Option<f64>,
        vo_row: Option<f64>,
        virtual_channels_row: Option<f64>,
        conversation_row: Option<f64>,
        listener_row: Option<f64>,
    ) -> Self {
        Self {
            listener_blend: listener_row.map(|v| v as f32),
            conversation_scale: conversation_row.map(|v| v as f32),
            virtual_channels: virtual_channels_row.and_then(|v| usize::try_from(v as i64).ok()),
            stealth_db: stealth_row.map(|v| v as f32),
            ambient_vo_limit: vo_row.map(|v| v as i32).and_then(|n| usize::try_from(n).ok()),
        }
    }
}

/// The prefix of a duck order in an event's parameter name (the wide string at 0x00AFEC58).
pub const DUCK_PREFIX: &str = "#duck:";
/// The prefix of a pause order (the wide string at 0x00AFEC48).
pub const PAUSE_PREFIX: &str = "#pause:";
/// The prefix of a music order (the wide string at 0x00AFEC38).
pub const MUSIC_PREFIX: &str = "#music:";

/// The rest of a parameter name that holds an order, as `SoundEventInstance::ParseEventParameters` (0x005B9750) takes
/// it: `std::wstring::find` looks for the prefix anywhere in the name (0x005B9802, 0x005B9C01, 0x005B9D4A, `JL` on -1),
/// and the rest is the name less as many characters from its front as the prefix has (`Right(len - prefix len)`,
/// 0x005B9866, 0x005B9C15, 0x005B9D5E), wherever the prefix was found.
pub fn order_rest<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    if !name.contains(prefix) {
        return None;
    }
    let skip = prefix.chars().count();
    Some(name.char_indices().nth(skip).map_or("", |(i, _)| &name[i..]))
}

/// What follows a string's first comma, the whole string where it has none: `Right(len - Find(",") - 1)` (0x005B9994),
/// so with no comma (`Find`'s -1) the string is kept and read again.
pub(super) fn past_comma(s: &str) -> &str {
    s.find(',').map_or(s, |i| &s[i + 1..])
}

/// A string with its spaces removed: `ECString::ReplaceAll(" ", "")` (0x005B9922, 0x005B9C76, 0x005B9DDA). Only the
/// space is removed; other blanks stay.
pub(super) fn without_spaces(s: &str) -> String {
    s.chars().filter(|c| *c != ' ').collect()
}

/// The categories a `#pause:` order names in an event's parameter names (`SoundEventInstance::Start` 0x005B9170 and
/// `OnStop` 0x005B9250 pause and give back each; `ParseEventParameters` 0x005B9750 parses them): the order's rest
/// ([`order_rest`]) with its spaces removed (0x005B9C76), cut before its first comma where the comma is past the first
/// character (`JLE` at 0x005B9CB2: a comma at 0, or none, keeps it all), added to the instance's list at +0x88 where it
/// is not there yet (`VectorIndexOf` 0x005B9CF9, the push at 0x005B9D0A). An empty name is added like any other.
pub fn pause_names<'a>(parameters: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in parameters {
        let Some(rest) = order_rest(name, PAUSE_PREFIX) else {
            continue;
        };
        let mut category = without_spaces(rest);
        if let Some(cut) = category.find(',').filter(|&i| i > 0) {
            category.truncate(cut);
        }
        if !out.contains(&category) {
            out.push(category);
        }
    }
    out
}

/// The categories the options' voice volume sets (ApplyVolumeOptions 0x005BC2F0; the table at 0x00BF9820 and the two
/// named after it), in lower case as a voice's is. The function names every category of `audio_categories.fev` that
/// sits directly under `master` (the effects' footsteps, movement, gui, combat, vfx, placeables, ambient, vfxambient,
/// unducked, cutscene, amb_oneshots and dog_main, and the music's through the music controller; the file holds no
/// other), and the three categories beneath those ([`parent_category`]) take the volume of the one they sit under, as
/// FMOD's category volumes multiply down the tree.
pub const VOICE_CATEGORIES: [&str; 6] = [
    "voconversation",
    "voambient",
    "voambient_ss",
    "vonarration",
    "crambient_ss",
    "hespith_duck",
];

/// A slider's gain (0x005B61B0, 0x005B6110): above 9.99 0 dB, at or below 0.01 -60 dB (the float at 0x00AF7498 against
/// the slider, `TEST AH,0x5; JP` at 0x005B61E7: only a slider above it takes the line), else (10 - x) x -3 dB; that
/// dB's gain ([`decibels_to_gain`]), which at or below 0.001 (-60 dB) is silence.
pub fn slider_gain(x: f32) -> f32 {
    let db = if x > 9.99 {
        0.0
    } else if x <= 0.01 {
        -60.0
    } else {
        (10.0 - x) * -3.0
    };
    decibels_to_gain(db)
}

/// The gain of a voice of a category under the options' volumes (`AudioOptions`): the music's its own, a spoken one's
/// the dialogue's ([`VOICE_CATEGORIES`], or the one it sits under), the rest the effects'.
pub fn voice_category_gain(music: bool, category: &str, music_gain: f32, dialog_gain: f32, effects_gain: f32) -> f32 {
    if music {
        music_gain
    } else if VOICE_CATEGORIES.contains(&parent_category(category).unwrap_or(category)) {
        dialog_gain
    } else {
        effects_gain
    }
}

/// Where a voice is, in ms, as `GetChannelGroupPositionMs` (0x005BF2C0) answers for its one-channel group: its age plus
/// its start less its lead, not below 0, wrapped in its wave's seconds where it has any; `Channel::getPosition(..,
/// FMOD_TIMEUNIT_MS)` (0x005BF2FE) answers milliseconds.
pub fn voice_position_ms(age: f32, start: f32, lead: f32, seconds: f32) -> u32 {
    let at = (age + start - lead).max(0.0);
    let at = if seconds > 0.0 { at % seconds } else { at };
    std::time::Duration::from_secs_f32(at).as_millis() as u32
}

#[cfg(test)]
mod mixer_tests {
    use super::*;

    /// The settings loader's rows 0, 1, 14 and 17: the stealth volume, the conversation scale and the listener's share
    /// as read; the ambient VO limit as an int, applied only from 0 up; no row, no setting (so no limit).
    #[test]
    fn the_sound_settings_are_the_tables_rows() {
        /// Fixture: row 0's stealth volume, dB.
        const STEALTH_DB: f32 = -12.0;
        /// Fixture: row 1's ambient VO limit.
        const VO_LIMIT: usize = 5;
        /// Fixture: internal row 1's virtual channels.
        const CHANNELS: usize = 384;
        /// Fixture: row 14's conversation scale.
        const CONVERSATION: f32 = 1.8;
        /// Fixture: row 17's listener share.
        const LISTENER: f32 = 0.17;
        /// Fixture: a negative ambient VO limit, which sets none.
        const NO_LIMIT: f64 = -1.0;
        /// Fixture: a fractional ambient VO limit, and the int it is cut to.
        const FRACTIONAL: (f64, usize) = (4.9, 4);
        let s = SoundSettings::from_values(
            Some(f64::from(STEALTH_DB)),
            Some(VO_LIMIT as f64),
            Some(CHANNELS as f64),
            Some(f64::from(CONVERSATION)),
            Some(f64::from(LISTENER)),
        );
        assert_eq!(s.conversation_scale, Some(CONVERSATION));
        assert_eq!(s.listener_blend, Some(LISTENER));
        assert_eq!((s.stealth_db, s.ambient_vo_limit), (Some(STEALTH_DB), Some(VO_LIMIT)));
        assert_eq!(s.virtual_channels, Some(CHANNELS));
        assert_eq!(
            SoundSettings::from_values(None, Some(NO_LIMIT), None, None, None),
            SoundSettings::default()
        );
        assert_eq!(
            SoundSettings::from_values(None, Some(FRACTIONAL.0), None, None, None).ambient_vo_limit,
            Some(FRACTIONAL.1)
        );
    }

    #[test]
    fn a_slider_is_three_decibels_a_step_silent_at_its_foot() {
        assert_eq!(slider_gain(10.0), 1.0);
        assert_eq!(slider_gain(9.995), 1.0);
        assert!((slider_gain(5.0) - 10f32.powf(-0.75)).abs() < 1e-6);
        assert_eq!(slider_gain(0.0), 0.0);
        assert!((slider_gain(1.0) - 10f32.powf(-27.0 / 20.0)).abs() < 1e-6);
        // 0x005B61E3..0x005B61EA: only a slider above 0.01 takes the line; at it, -60 dB.
        assert_eq!(slider_gain(0.01), 0.0);
        assert!((slider_gain(0.02) - 10f32.powf(-29.94 / 20.0)).abs() < 1e-6);
    }

    // 0x005BC735: the music's gain goes to the music controller alone, so a music voice takes it whatever its category.
    #[test]
    fn apply_volume_options_gives_the_music_gain_to_the_music_alone() {
        for c in ["voconversation", "footsteps", "music"] {
            assert_eq!(voice_category_gain(true, c, 0.2, 0.3, 0.1), 0.2, "{c}");
            assert_ne!(voice_category_gain(false, c, 0.2, 0.3, 0.1), 0.2, "{c}");
        }
    }

    #[test]
    fn a_voice_takes_the_volume_of_its_category() {
        let of = |music, category| voice_category_gain(music, category, 0.2, 0.3, 0.1);
        assert_eq!(of(true, "music"), 0.2);
        assert_eq!(of(false, "voambient"), 0.3);
        assert_eq!(of(false, "hespith_duck"), 0.3);
        assert_eq!(of(false, "footsteps"), 0.1);
    }

    // ApplyVolumeOptions 0x005BC373..0x005BC40B: the voice gain goes to the table at 0x00BF9820's four and to
    // CRambient_ss and hespith_duck; 0x005BC46B..0x005BC6C9: the effects gain to the twelve named after; neither
    // crosses to the other.
    #[test]
    fn apply_volume_options_gives_the_voice_and_the_effects_gains_their_own_categories() {
        /// Fixture: the music option's gain.
        const MUSIC: f32 = 0.2;
        /// Fixture: the voice option's gain.
        const DIALOG: f32 = 0.3;
        /// Fixture: the effects option's gain.
        const EFFECTS: f32 = 0.1;
        let of = |category: &str| voice_category_gain(false, category, MUSIC, DIALOG, EFFECTS);
        for c in VOICE_CATEGORIES {
            assert_eq!(of(c), DIALOG, "{c}");
        }
        for c in [
            "footsteps",
            "movement",
            "gui",
            "combat",
            "vfx",
            "placeables",
            "ambient",
            "vfxambient",
            "unducked",
            "cutscene",
            "amb_oneshots",
            "dog_main",
        ] {
            assert_eq!(of(c), EFFECTS, "{c}");
        }
        assert_eq!(
            voice_category_gain(true, "voconversation", MUSIC, DIALOG, EFFECTS),
            MUSIC
        );
    }

    // 0x005B9C76 and 0x005B9CB2: the spaceless rest, cut before a comma past its first character; a comma first, or
    // none, keeps it all. Only spaces go (`ReplaceAll(" ", "")`): a tab stays.
    #[test]
    fn a_pause_category_is_its_spaceless_rest_cut_before_a_comma_past_the_first_character() {
        assert_eq!(pause_names(["#pause: mu sic , 0"].into_iter()), ["music"]);
        assert_eq!(pause_names(["#pause:ambient"].into_iter()), ["ambient"]);
        assert_eq!(pause_names(["#pause:,ambient"].into_iter()), [",ambient"]);
        assert_eq!(pause_names(["#pause:\tambient"].into_iter()), ["\tambient"]);
        assert_eq!(pause_names(["#duck:music,1,2,3,-6"].into_iter()), Vec::<String>::new());
    }

    // 0x005B9CF9 and 0x005B9D0A: a name already on the list is not added again (case counts); an empty one is added.
    #[test]
    fn a_pause_category_is_added_once_and_an_empty_one_is_added() {
        let names = pause_names(
            [
                "#pause:music, 0",
                "#pause: music",
                "#pause:Music",
                "#pause:",
                "#pause: ",
            ]
            .into_iter(),
        );
        assert_eq!(names, ["music", "Music", ""]);
    }

    // 0x005B9802, 0x005B9C01, 0x005B9D4A: the prefix is found anywhere in the name; the rest is the name less as many
    // characters as the prefix has, from its front, wherever the prefix stood.
    #[test]
    fn an_order_prefix_is_found_anywhere_and_the_rest_drops_as_many_leading_characters() {
        assert_eq!(order_rest("#pause:music", PAUSE_PREFIX), Some("music"));
        assert_eq!(order_rest("ab#pause:music", PAUSE_PREFIX), Some("e:music"));
        assert_eq!(order_rest("#pause:", PAUSE_PREFIX), Some(""));
        assert_eq!(order_rest("pause:music", PAUSE_PREFIX), None);
        assert_eq!(order_rest("x#duck:a,1", DUCK_PREFIX), Some(":a,1"));
        assert_eq!(pause_names(["ab#pause:music"].into_iter()), ["e:music"]);
    }

    // GetChannelGroupPositionMs 0x005BF2C0 for the one-channel group: the age from its start, wrapped in the wave.
    #[test]
    fn a_voices_position_is_its_age_from_its_start_wrapped_in_its_wave() {
        assert_eq!(voice_position_ms(0.5, 1.0, 0.0, 4.0), 1500);
        assert_eq!(voice_position_ms(3.5, 1.0, 0.0, 4.0), 500);
        assert_eq!(voice_position_ms(0.0, 0.0, 1.0, 0.0), 0);
        assert_eq!(voice_position_ms(2.0, 0.0, 0.5, 0.0), 1500);
    }
}

#[cfg(test)]
mod tests {

    // Init starts the event system with the settings' +0x1C as maxchannels (0x005C5841; the retries read it again,
    // 0x005C5876 and 0x005C58A8): the "Virtual Channels" value whole, and no bound where the table lacks the row.
    #[test]
    fn init_takes_maxchannels_from_the_virtual_channels_row() {
        let with = |row| crate::audio::mixer::SoundSettings::from_values(None, None, row, None, None).virtual_channels;
        assert_eq!(with(Some(64.0)), Some(64));
        assert_eq!(with(Some(1.0)), Some(1));
        assert_eq!(with(None), None, "no row, no bound");
        let others = crate::audio::mixer::SoundSettings::from_values(Some(-6.0), Some(3.0), None, Some(2.0), Some(0.5));
        assert_eq!(others.virtual_channels, None, "no other row gives the bound");
    }
}
