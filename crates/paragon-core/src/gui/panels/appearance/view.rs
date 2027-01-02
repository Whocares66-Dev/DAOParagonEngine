//! Movie-facing appearance groups and slider values.

use super::super::openers::{flag, index};

/// The groups, in the engine's order, by their talk-table names: Preset, Skin, Hair, Eyes, Nose, Mouth, Jaw / Cheeks,
/// Neck / Ears, Portrait, Voice (AppearanceSoundSetScene's PRESET_GROUP 0 and SOUNDSET_GROUP 9).
pub const GROUPS: [u32; 10] = [
    374691, 374692, 374704, 374712, 374721, 374731, 374736, 374746, 374750, 374758,
];

/// One slider as the movie reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slider {
    /// The engine's slider id (0x28 the head preset, 0x29 the hair, ...; DAOLib dev/CHARGEN.md's tables).
    pub id: u8,
    pub name: String,
    pub group: u8,
    /// Its value as built from the preset/recipe.
    pub value: f32,
    /// Value last written by the movie (`SetValue("GUICharGen.AppearanceSliders.<n>.Value", ...)`), or `None` if
    /// unmodified since the slider was built.
    pub edited: Option<f32>,
    /// Its value as the editor keeps it (+0x1F8 + 4 * id): a morph slider's target weight, else the value.
    pub stored: f32,
    pub min: f32,
    pub max: f32,
    pub integral: bool,
}

impl Slider {
    /// Current movie-visible value: the movie's edited value when present, else the preset/built value.
    pub fn current_value(&self) -> f32 {
        self.edited.unwrap_or(self.value)
    }
}

/// What the page reads: the groups' names and the sliders for the hero's race and gender.
#[derive(Clone, Debug, Default)]
pub struct AppearanceView {
    pub groups: Vec<String>,
    pub sliders: Vec<Slider>,
    /// The head has a beard: the Mouth and Jaw / Cheeks groups are off (seen in the game: their `.Enabled` 0 with a
    /// beard, 1 again with none).
    pub beard: bool,
    /// `GUICharGen.TempCharName`: character name entered in the Name scene.
    pub temp_char_name: String,
}

/// A path below `GUICharGen`.
pub fn get(view: &AppearanceView, rest: &[&str]) -> Option<String> {
    match rest {
        ["TempCharName"] => Some(view.temp_char_name.clone()),
        ["AppearanceSliderGroups", n, field] => {
            let at = index(n)?;
            let name = view.groups.get(at)?;
            match *field {
                "Name" => Some(name.clone()),
                "Enabled" => Some(flag(!(view.beard && BEARD_GROUPS.contains(&at)))),
                _ => None,
            }
        }
        ["AppearanceSliders", n, field] => {
            let s = view.sliders.get(index(n)?)?;
            match *field {
                "Name" => Some(s.name.clone()),
                "Group" => Some(s.group.to_string()),
                "Value" => Some(s.current_value().to_string()),
                "Min" => Some(s.min.to_string()),
                "Max" => Some(s.max.to_string()),
                "Integral" => Some(flag(s.integral)),
                "Enabled" => Some("1".into()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The lists' sizes (`GetNumMembers`), none for another path.
pub fn count(view: &AppearanceView, path: &str) -> Option<usize> {
    match path {
        "GUICharGen.AppearanceSliderGroups" => Some(view.groups.len()),
        "GUICharGen.AppearanceSliders" => Some(view.sliders.len()),
        _ => None,
    }
}

/// The groups' names, by the talk table.
pub fn groups(name: &dyn Fn(u32) -> String) -> Vec<String> {
    GROUPS.iter().map(|id| name(*id)).collect()
}

/// The groups a beard turns off: Mouth and Jaw / Cheeks (`GUICharGen`'s `CharGenUpdateBeardMessage` handler,
/// 0x00737050: with the Beard slider's value above 1e-6, which `AddAppearanceSlider` 0x00739B10 keeps the place of at
/// +0x114 (-1 with none), groups 5 and 6 are made not enabled, else enabled; the beards list's first entry is empty, so
/// a value above 0 is a beard). [`AppearanceView::beard`] is that test.
pub(super) const BEARD_GROUPS: [usize; 2] = [5, 6];
