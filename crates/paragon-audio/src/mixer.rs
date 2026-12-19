//! The mixer's settings, an event's orders and the options' volumes.

use crate::categories::{CategoryTree, category_key};
use crate::event_properties::decibels_to_gain;

// --- The mixer's settings, orders and options
// --------------------------------------------------------------------------

/// The sound settings the manager reads from `sound_settings.gda` (table 273, column `Value`) at its start:
/// `Settings::Load` 0x005B5F20 reads rows 0, 1, 9, 14, 15, 17 and 20 into the manager's +0x28 block and no others
/// (DAOLib dev/AUDIO.md section 4: rows 2 to 4 and 7 to 9 are marked "NOT IMPLEMENTED" and never read). Those this
/// mixer uses are kept; a row the table lacks is none, as no setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundSettings {
    /// Row 0, "Stealth Ducking" (the manager's +0x28): a stealthed creature's footsteps and movement foley, in dB
    /// (`SetStealthEnabled` 0x006A2400 sets the creature's four movement emitters' volume to it).
    pub stealth_db: Option<f32>,
    /// Row 1, "Max ambient Soundset VO playback" (+0x34, as an int by `ftol`): the resolver (0x005BA66C..0x005BA691)
    /// applies it only when it is 0 or more.
    pub ambient_vo_limit: Option<usize>,
    /// `internal_soundsettings.gda` row 0, "Real Channels", passed to setSoftwareChannels.
    pub real_channels: Option<usize>,
    /// `internal_soundsettings.gda` (table 274) row 1, "Virtual Channels" (+0x44, read by the same loader): the event
    /// system's maxchannels at `EventSystem::init`, FMOD's bound on the sounds playing at once.
    pub virtual_channels: Option<usize>,
    /// Row 14, "Sound radius multiplier for conversations" (+0x2C): what a cutscene's sound's max distance is widened
    /// by (`SoundEventInstance::Start` 0x005BAC80, [`cutscene_start`](crate::sound_manager::cutscene_start)).
    pub conversation_scale: Option<f32>,
    /// Row 17 (+0x38): the share of the way from the controlled creature to the camera the listener stands
    /// (`SoundManager::SetListenerPosition` 0x005B6390, DAOLib dev/AUDIO.md, "The sound manager's forwarders").
    pub listener_blend: Option<f32>,
    /// Row 20, "force 7.1 to 5.1" (+0x3C, set to 1 by the settings' constructor, inline in
    /// `SoundManager::SoundManager` 0x005B8DF0, and updated when row 20 is read by `Settings::Load` 0x005B5F20): a 7.1
    /// driver is set to 5.1 (`CContentRenderer_FMOD::Init` 0x005C5636, [`speaker_mode`](crate::voice::speaker_mode)).
    pub limit_surround_51: bool,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            stealth_db: None,
            ambient_vo_limit: None,
            real_channels: None,
            virtual_channels: None,
            conversation_scale: None,
            listener_blend: None,
            // The settings' constructor, inline in `SoundManager::SoundManager` (0x005B8DF0; DAODecomp
            // `include/SoundManager.h:189`), sets `limitSurroundTo51` (+0x3C, row 20's) to 1.
            limit_surround_51: true,
        }
    }
}

/// A playing wave. Gain includes the category and fade, audibility also includes 3D attenuation and occlusion.
#[derive(Debug)]
pub struct Channel {
    pub id: u64,
    pub priority: u32,
    pub gain: f32,
    pub audibility: f32,
}

impl SoundSettings {
    /// The channel budgets set in `CContentRenderer_FMOD::Init` (0x005C54B0). FMOD's scheduler is closed.
    /// Keep the best priorities first, breaking ties by audibility and then age. Of those, mix only the
    /// loudest audible channels (VOL0_BECOMES_VIRTUAL). The rest advance silently until promoted or ended.
    pub fn channels<'a>(&self, channels: &'a mut [Channel]) -> (&'a [Channel], &'a [Channel], &'a [Channel]) {
        let loudest = |a: &Channel, b: &Channel| b.audibility.total_cmp(&a.audibility).then(a.id.cmp(&b.id));
        let keep = self.virtual_channels.unwrap_or(channels.len()).min(channels.len());
        if keep < channels.len() {
            channels.select_nth_unstable_by(keep, |a, b| a.priority.cmp(&b.priority).then_with(|| loudest(a, b)));
        }
        let (alive, stolen) = channels.split_at_mut(keep);
        let real = self.real_channels.unwrap_or(keep).min(keep);
        if real < keep {
            alive.select_nth_unstable_by(real, loudest);
        }
        let mut audible = 0;
        for i in 0..real {
            if alive[i].audibility > 0.0 {
                alive.swap(audible, i);
                audible += 1;
            }
        }
        let (mixed, silent) = alive.split_at(audible);
        (mixed, silent, stolen)
    }

    /// The rows' `Value`s (`stealth_row`, `vo_row`) as the loader takes them.
    pub fn from_values(
        stealth_row: Option<f32>,
        vo_row: Option<f32>,
        real_channels_row: Option<f32>,
        virtual_channels_row: Option<f32>,
        conversation_row: Option<f32>,
        listener_row: Option<f32>,
    ) -> Self {
        Self {
            listener_blend: listener_row,
            conversation_scale: conversation_row,
            real_channels: real_channels_row.and_then(|v| usize::try_from(v as i64).ok()),
            virtual_channels: virtual_channels_row.and_then(|v| usize::try_from(v as i64).ok()),
            stealth_db: stealth_row,
            ambient_vo_limit: vo_row.map(|v| v as i32).and_then(|n| usize::try_from(n).ok()),
            limit_surround_51: true,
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

/// The categories the options' voice volume sets (`ApplyVolumeOptions` 0x005BC2F0; the table at 0x00BF9820 and the two
/// named after it), in lower case as a voice's is. `ApplyVolumeOptions` sets the dialogue slider on these six and the
/// sound-effects slider on the twelve in [`EFFECTS_CATEGORIES`] (and music through the music controller), leaving any
/// other category under `master` (such as `stinger`) unscaled at `1.0`. Categories beneath a named one (the project's
/// [`CategoryTree`]) take the volume of the one they sit under, as FMOD's category volumes multiply down the tree.
pub const VOICE_CATEGORIES: [&str; 6] = [
    "voconversation",
    "voambient",
    "voambient_ss",
    "vonarration",
    "crambient_ss",
    "hespith_duck",
];

/// The categories the options' sound-effects volume sets (`ApplyVolumeOptions` 0x005BC2F0, 0x005BC46B..0x005BC6C9),
/// in lower case as a voice's is.
pub const EFFECTS_CATEGORIES: [&str; 12] = [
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
];

/// A slider's gain (0x005B61B0, 0x005B6110): above 9.99 0 dB, at or below 0.01 -60 dB (the float at 0x00AF7498 against
/// the slider, `TEST AH,0x5; JP` at 0x005B61E7: only a slider above it takes the line), else (10 - x) x -3 dB; that
/// dB's gain ([`decibels_to_gain`]), which at or below 0.001 (-60 dB) is silence.
pub fn slider_gain(x: f32) -> f32 {
    let db = if x > 9.99 {
        0.0
    } else if x > 0.01 {
        (10.0 - x) * -3.0
    } else {
        -60.0
    };
    decibels_to_gain(db)
}

/// The gain of a voice of a category under the options' volumes (`AudioOptions`): the music's its own, a spoken one's
/// the dialogue's ([`VOICE_CATEGORIES`], or the one it sits under), a sound-effects one's the effects'
/// ([`EFFECTS_CATEGORIES`], or the one it sits under), and any unlisted category (such as `stinger`) unscaled at `1.0`.
pub fn voice_category_gain(
    music: bool,
    category: &str,
    tree: &CategoryTree,
    music_gain: f32,
    dialog_gain: f32,
    effects_gain: f32,
) -> f32 {
    if music {
        return music_gain;
    }
    let key = category_key(category);
    let parent = tree.parent(&key);
    let in_list = |list: &[&str]| {
        list.iter()
            .any(|&v| v == key.as_ref() || parent.is_some_and(|p| v == p))
    };
    if in_list(&VOICE_CATEGORIES) {
        dialog_gain
    } else if in_list(&EFFECTS_CATEGORIES) {
        effects_gain
    } else {
        1.0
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

    // Settings::Load 0x005B5F20 converts the limits to integers. Init 0x005C5841
    // takes maxchannels from the internal table, independently of the ambient limit.
    #[test]
    fn sound_settings_keep_the_two_limits_independent() {
        for (ambient, channels, expected_ambient, expected_channels) in [
            (Some(5.0), Some(384.0), Some(5), Some(384)),
            (Some(-1.0), None, None, None),
            (Some(4.9), None, Some(4), None),
            (None, Some(64.0), None, Some(64)),
            (None, Some(1.0), None, Some(1)),
            (None, None, None, None),
            (Some(3.0), None, Some(3), None),
        ] {
            let settings =
                SoundSettings::from_values(Some(-12.0), ambient, Some(64.0), channels, Some(1.8), Some(0.17));
            assert_eq!(settings.real_channels, Some(64));
            assert_eq!(
                (settings.ambient_vo_limit, settings.virtual_channels),
                (expected_ambient, expected_channels)
            );
            assert_eq!(
                (
                    settings.stealth_db,
                    settings.conversation_scale,
                    settings.listener_blend
                ),
                (Some(-12.0), Some(1.8), Some(0.17))
            );
        }
        assert_eq!(
            SoundSettings::from_values(None, Some(-1.0), None, None, None, None),
            SoundSettings::default()
        );
        assert!(SoundSettings::default().limit_surround_51);
    }

    // VolumeSliderToDecibels 0x005B61B0 and DecibelsToGain 0x005B6110.
    #[test]
    fn a_slider_is_three_decibels_a_step_silent_at_its_foot() {
        for slider in [0.0, 0.01, -1.0, f32::NAN] {
            assert_eq!(slider_gain(slider), 0.0, "{slider}");
        }
        for slider in [9.995, 10.0] {
            assert_eq!(slider_gain(slider), 1.0, "{slider}");
        }
        for (slider, gain) in [
            (0.02, 0.031_841_99),
            (1.0, 0.044_668_358),
            (5.0, 0.177_827_94),
            (9.99, 0.996_552_1),
        ] {
            assert!((slider_gain(slider) - gain).abs() < 1e-6, "{slider}");
        }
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

    /// `ApplyVolumeOptions` 0x005BC2F0: the music's gain goes to the music controller alone (0x005BC735), so a music
    /// voice takes it whatever its category; the voice gain goes to the table at 0x00BF9820's four and to CRambient_ss
    /// and hespith_duck (0x005BC373..0x005BC40B), the effects gain to the twelve named after (0x005BC46B..0x005BC6C9),
    /// neither crossing to the other; a category beneath one named takes its parent's (`rat_ambient` under
    /// CRambient_ss, `vfxamb_combat` and `dog_ambient` under effects categories).
    #[test]
    fn apply_volume_options_gives_each_gain_its_own_categories() {
        const MUSIC: f32 = 0.2;
        const DIALOG: f32 = 0.3;
        const EFFECTS: f32 = 0.1;
        let of = |music, category: &str| {
            voice_category_gain(
                music,
                category,
                &crate::tests_support::categories(),
                MUSIC,
                DIALOG,
                EFFECTS,
            )
        };
        for c in ["voconversation", "footsteps", "music"] {
            assert_eq!(of(true, c), MUSIC, "{c}");
            assert_ne!(of(false, c), MUSIC, "{c}");
        }
        for c in VOICE_CATEGORIES
            .into_iter()
            .chain(["voambient", "hespith_duck", "rat_ambient", "Rat_Ambient"])
        {
            assert_eq!(of(false, c), DIALOG, "{c}");
        }
        for c in EFFECTS_CATEGORIES.into_iter().chain(["vfxamb_combat", "dog_ambient"]) {
            assert_eq!(of(false, c), EFFECTS, "{c}");
        }
    }

    /// `ApplyVolumeOptions` 0x005BC2F0 only scales the 6 voice categories and 12 effects categories; unlisted categories
    /// under `master` such as `stinger` stay at `1.0` even when effects are muted (`0.0`).
    #[test]
    fn apply_volume_options_leaves_stinger_and_unlisted_categories_unscaled() {
        let mut tree = crate::tests_support::categories();
        tree.add("master", "stinger");
        let of = |category: &str| voice_category_gain(false, category, &tree, 0.0, 0.0, 0.0);
        for c in ["stinger", "Stinger", "music", "master"] {
            assert_eq!(of(c), 1.0, "{c}");
        }
        for c in ["combat", "vfx", "VFX", "vfxamb_combat", "dog_ambient"] {
            assert_eq!(of(c), 0.0, "{c}");
        }
    }
}
